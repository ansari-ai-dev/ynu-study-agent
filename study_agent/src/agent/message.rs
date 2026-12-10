//! The five kinds of message the agent works with, and the conversion to/from the API's JSON.

use crate::llm::types::{ChatMessage, FunctionCall, ToolCall};

/// The model's request to run one tool (what the API calls a "tool call").
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    /// Raw JSON text written by the model. May be malformed - tools must cope.
    pub arguments: String,
}

/// One entry of the conversation history.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Instructions for the model (role, rules).
    System(String),
    /// What the person typed.
    User(String),
    /// Text written by the model.
    Assistant(String),
    /// The model asking us to run a tool.
    ToolCall(ToolCallRequest),
    /// What the tool returned (the "observation"). `is_error` marks failures.
    ToolResult {
        tool_call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

/// Our history -> the list of JSON messages the API expects.
///
/// The API wants all tool calls of one turn inside ONE assistant message, so consecutive
/// `ToolCall`s (optionally after an `Assistant` text) are merged into the previous assistant message.
pub fn to_wire(history: &[Message]) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = Vec::new();
    for message in history {
        match message {
            Message::System(text) => out.push(ChatMessage::system(text)),
            Message::User(text) => out.push(ChatMessage::user(text)),
            Message::Assistant(text) => out.push(ChatMessage::assistant(text)),
            Message::ToolCall(call) => {
                let wire_call = ToolCall {
                    id: call.id.clone(),
                    kind: "function".to_string(),
                    function: FunctionCall {
                        name: call.name.clone(),
                        arguments: call.arguments.clone(),
                    },
                };
                match out.last_mut() {
                    Some(last) if last.role == "assistant" => {
                        last.tool_calls.get_or_insert_with(Vec::new).push(wire_call);
                    }
                    _ => out.push(ChatMessage {
                        role: "assistant".to_string(),
                        content: Some(String::new()),
                        tool_calls: Some(vec![wire_call]),
                        tool_call_id: None,
                    }),
                }
            }
            Message::ToolResult { tool_call_id, content, .. } => {
                out.push(ChatMessage::tool(tool_call_id, content));
            }
        }
    }
    out
}

/// The model's reply (JSON) -> our messages.
pub fn from_reply(reply: ChatMessage) -> Vec<Message> {
    let text = reply.content.unwrap_or_default();
    let calls = reply.tool_calls.unwrap_or_default();

    if calls.is_empty() {
        return vec![Message::Assistant(text)];
    }
    let mut out = Vec::new();
    if !text.trim().is_empty() {
        out.push(Message::Assistant(text));
    }
    for call in calls {
        out.push(Message::ToolCall(ToolCallRequest {
            id: call.id,
            name: call.function.name,
            arguments: call.function.arguments,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str) -> Message {
        Message::ToolCall(ToolCallRequest {
            id: id.to_string(),
            name: "calculate".to_string(),
            arguments: "{\"expression\":\"1+1\"}".to_string(),
        })
    }

    #[test]
    fn two_tool_calls_are_merged_into_one_assistant_message() {
        let history = vec![
            Message::System("s".into()),
            Message::User("u".into()),
            call("a"),
            call("b"),
            Message::ToolResult { tool_call_id: "a".into(), name: "calculate".into(), content: "2".into(), is_error: false },
            Message::ToolResult { tool_call_id: "b".into(), name: "calculate".into(), content: "2".into(), is_error: false },
        ];
        let wire = to_wire(&history);
        let roles: Vec<&str> = wire.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool", "tool"]);
        assert_eq!(wire[2].tool_calls.as_ref().unwrap().len(), 2);
        assert_eq!(wire[3].tool_call_id.as_deref(), Some("a"));
    }

    #[test]
    fn assistant_text_before_tool_call_is_merged_too() {
        let history = vec![Message::User("u".into()), Message::Assistant("let me check".into()), call("a")];
        let wire = to_wire(&history);
        assert_eq!(wire.len(), 2);
        assert_eq!(wire[1].content.as_deref(), Some("let me check"));
        assert_eq!(wire[1].tool_calls.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn reply_with_tool_calls_becomes_tool_call_messages() {
        let reply = ChatMessage {
            role: "assistant".into(),
            content: Some(String::new()),
            tool_calls: Some(vec![ToolCall {
                id: "x".into(),
                kind: "function".into(),
                function: FunctionCall { name: "calculate".into(), arguments: "{}".into() },
            }]),
            tool_call_id: None,
        };
        let messages = from_reply(reply);
        assert_eq!(messages.len(), 1);
        assert!(matches!(&messages[0], Message::ToolCall(c) if c.id == "x"));
    }

    #[test]
    fn plain_reply_becomes_assistant_message() {
        let messages = from_reply(ChatMessage::assistant("hello"));
        assert_eq!(messages, vec![Message::Assistant("hello".to_string())]);
    }
}
