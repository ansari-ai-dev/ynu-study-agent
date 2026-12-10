//! Wire types: the exact JSON shapes the chat-completions API sends and receives.
//! `serde` turns these structs to/from JSON for us (derive Serialize / Deserialize).
//!
//! Phase 2 will add a richer `Message` enum for the agent itself; these types stay as the
//! thin "wire" layer.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One message in the conversation. `role` is "system", "user", "assistant" or "tool".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    /// Text. It is `null` when an assistant message only contains tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Present when the model asks us to run tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Only for role "tool": which tool call this message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(text: &str) -> Self {
        Self::plain("system", text)
    }
    pub fn user(text: &str) -> Self {
        Self::plain("user", text)
    }
    pub fn assistant(text: &str) -> Self {
        Self::plain("assistant", text)
    }
    /// A tool result: `tool_call_id` links it to the call it answers.
    pub fn tool(tool_call_id: &str, text: &str) -> Self {
        ChatMessage {
            role: "tool".to_string(),
            content: Some(text.to_string()),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.to_string()),
        }
    }
    fn plain(role: &str, text: &str) -> Self {
        ChatMessage {
            role: role.to_string(),
            content: Some(text.to_string()),
            tool_calls: None,
            tool_call_id: None,
        }
    }
}

/// The model's request to run one tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    /// NOTE: this is a JSON *string* (e.g. "{\"expression\":\"840*0.125\"}"), not an object.
    /// A tool must parse it itself and cope with malformed text.
    pub arguments: String,
}

/// What we send to `POST {base_url}/chat/completions`.
#[derive(Debug, Serialize)]
pub struct ChatRequest<'a> {
    pub model: &'a str,
    pub messages: &'a [ChatMessage],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<&'a [Value]>,
    pub stream: bool,
    /// DeepSeek thinking switch. We send {"type":"disabled"}: with thinking ON, every later
    /// request must pass back `reasoning_content` or the API answers 400 (see docs/DESIGN).
    pub thinking: Value,
}

impl<'a> ChatRequest<'a> {
    pub fn new(model: &'a str, messages: &'a [ChatMessage], tools: Option<&'a [Value]>) -> Self {
        ChatRequest {
            model,
            messages,
            tools,
            stream: false,
            thinking: json!({ "type": "disabled" }),
        }
    }
}

/// What the API sends back.
#[derive(Debug, Deserialize)]
pub struct ChatResponse {
    pub choices: Vec<Choice>,
    #[serde(default)]
    pub usage: Usage,
}

#[derive(Debug, Deserialize)]
pub struct Choice {
    pub message: ChatMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

/// Helper that builds one tool declaration in the format the API expects.
pub fn tool_spec(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": parameters
        }
    })
}
