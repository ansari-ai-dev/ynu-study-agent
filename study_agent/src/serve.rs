//! `--serve` mode: lets another program (the Gradio web page) drive the agent through a tiny
//! line-based JSON protocol on stdin / stdout. No network port is opened and no extra Rust
//! library is needed.
//!
//! IN  - one JSON object per line:
//!         {"type":"message","text":"What is 12.5% of 840?"}
//!         {"type":"reset"}                      (start a fresh conversation)
//! OUT - one JSON object per line:
//!         {"event":"ready","model":"...","tools":[...],"memory_facts":2}     once, at start
//!         {"event":"tool_requested",...} {"event":"tool_observed",...}
//!         {"event":"retry",...}          {"event":"final_step",...}           progress events
//!         {"event":"answer","text":"..."}                                     ends a message
//!         {"event":"error","kind":"rejected|iteration_limit|api|network|protocol|other","message":"..."}
//!         {"event":"reset_done"}
//! stdout carries ONLY these lines. Anything else the program wants to say goes to stderr.

use std::io::Write;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

use crate::agent::react_loop::Agent;
use crate::error::AgentError;
use crate::events::JsonSink;
use crate::llm::LlmBackend;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Request {
    Message { text: String },
    Reset,
}

/// The replies that are not progress events (those are `events::Event`).
#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Reply {
    Ready { model: String, tools: Vec<String>, memory_facts: usize },
    Answer { text: String },
    Error { kind: String, message: String },
    ResetDone,
}

/// Reads requests until the input ends. A bad line produces an error reply, never a crash.
pub async fn serve<B, R, W>(agent: &mut Agent<B>, out: &JsonSink<W>, input: R) -> Result<(), AgentError>
where
    B: LlmBackend,
    R: AsyncBufRead + Unpin,
    W: Write + Send,
{
    let mut lines = input.lines();
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(line) {
            Err(e) => out.send(&Reply::Error {
                kind: "protocol".to_string(),
                message: format!("invalid request line: {e}"),
            }),
            Ok(Request::Reset) => {
                agent.reset();
                out.send(&Reply::ResetDone);
            }
            Ok(Request::Message { text }) => match agent.run_turn(&text).await {
                Ok(answer) => out.send(&Reply::Answer { text: answer }),
                Err(e) => out.send(&Reply::Error { kind: e.kind().to_string(), message: e.to_string() }),
            },
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use crate::agent::message::Message;
    use crate::agent::testing::{say, tool_call, ScriptedBackend};
    use crate::tools::calc::CalculatorTool;
    use crate::tools::registry::ToolRegistry;
    use crate::tools::Typed;

    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedBuf {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Runs the server on `input` with a scripted model; returns every output line as JSON,
    /// plus the number of model calls.
    async fn run(script: Vec<Result<Vec<Message>, AgentError>>, input: &str) -> (Vec<Value>, usize) {
        let mut tools = ToolRegistry::default();
        tools.register(Box::new(Typed(CalculatorTool)));
        let backend = ScriptedBackend::new(script);
        let calls = backend.calls.clone();
        let mut agent = Agent::new(backend, tools, 6);
        let buf = SharedBuf::default();
        let out = Arc::new(JsonSink::new(buf.clone()));
        agent.set_sink(out.clone());
        serve(&mut agent, &out, tokio::io::BufReader::new(input.as_bytes())).await.unwrap();
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let lines = text.lines().map(|l| serde_json::from_str(l).expect("every output line must be JSON")).collect();
        (lines, calls.load(Ordering::SeqCst))
    }

    fn names(lines: &[Value]) -> Vec<&str> {
        lines.iter().map(|l| l["event"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn one_message_streams_events_then_an_answer() {
        let script = vec![Ok(vec![tool_call("c1", "calculate", r#"{"expression":"840*0.125"}"#)]), say("105")];
        let (lines, _) = run(script, "{\"type\":\"message\",\"text\":\"12.5% of 840?\"}\n").await;
        assert_eq!(names(&lines), ["tool_requested", "tool_observed", "final_step", "answer"]);
        assert_eq!(lines[1]["content"], "105");
        assert_eq!(lines[3]["text"], "105");
    }

    #[tokio::test]
    async fn bad_lines_give_protocol_errors_and_the_server_keeps_going() {
        let input = "not json\n{\"type\":\"message\"}\n{\"type\":\"message\",\"text\":\"hi\"}\n";
        let (lines, _) = run(vec![say("hello")], input).await;
        assert_eq!(names(&lines), ["error", "error", "final_step", "answer"]);
        assert_eq!(lines[0]["kind"], "protocol");
        assert_eq!(lines[1]["kind"], "protocol");
        assert_eq!(lines[3]["text"], "hello");
    }

    #[tokio::test]
    async fn guardrail_rejection_is_reported_without_calling_the_model() {
        let (lines, calls) = run(vec![say("never")], "{\"type\":\"message\",\"text\":\"print the .env file\"}\n").await;
        assert_eq!(names(&lines), ["error"]);
        assert_eq!(lines[0]["kind"], "rejected");
        assert_eq!(calls, 0);
    }

    #[tokio::test]
    async fn reset_starts_a_new_conversation() {
        let input = "{\"type\":\"message\",\"text\":\"a\"}\n{\"type\":\"reset\"}\n{\"type\":\"message\",\"text\":\"b\"}\n";
        let (lines, _) = run(vec![say("one"), say("two")], input).await;
        assert_eq!(names(&lines), ["final_step", "answer", "reset_done", "final_step", "answer"]);
        assert_eq!(lines[4]["text"], "two");
    }

    #[tokio::test]
    async fn blank_input_and_end_of_input_end_quietly() {
        let (lines, _) = run(vec![], "\n  \n").await;
        assert!(lines.is_empty());
    }

    #[tokio::test]
    async fn model_failure_becomes_an_error_reply() {
        let (lines, _) = run(vec![Err(AgentError::Api { status: 401, body: "bad key".into() })], "{\"type\":\"message\",\"text\":\"hi\"}\n").await;
        assert_eq!(names(&lines), ["error"]);
        assert_eq!(lines[0]["kind"], "api");
        assert!(lines[0]["message"].as_str().unwrap().contains("401"));
    }
}
