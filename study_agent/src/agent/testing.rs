//! Test helpers shared by several test modules (compiled only for `cargo test`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::agent::message::{Message, ToolCallRequest};
use crate::async_util::BoxFuture;
use crate::error::AgentError;
use crate::events::{Event, EventSink};
use crate::llm::LlmBackend;

/// A fake model that plays back a prepared script, one reply per call.
pub struct ScriptedBackend {
    script: Mutex<VecDeque<Result<Vec<Message>, AgentError>>>,
    /// How many times the model was asked. Shared, so a test can keep a handle to it.
    pub calls: Arc<AtomicUsize>,
}

impl ScriptedBackend {
    pub fn new(script: Vec<Result<Vec<Message>, AgentError>>) -> Self {
        ScriptedBackend { script: Mutex::new(script.into()), calls: Arc::new(AtomicUsize::new(0)) }
    }
}

impl LlmBackend for ScriptedBackend {
    fn complete<'a>(&'a self, _h: &'a [Message], _t: &'a [Value]) -> BoxFuture<'a, Result<Vec<Message>, AgentError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let next = self.script.lock().unwrap().pop_front();
            next.unwrap_or(Err(AgentError::EmptyReply))
        })
    }
}

pub fn tool_call(id: &str, name: &str, args: &str) -> Message {
    Message::ToolCall(ToolCallRequest { id: id.into(), name: name.into(), arguments: args.into() })
}

pub fn say(text: &str) -> Result<Vec<Message>, AgentError> {
    Ok(vec![Message::Assistant(text.to_string())])
}

/// Remembers every event so a test can inspect them.
#[derive(Default)]
pub struct CollectSink(pub Mutex<Vec<Event>>);

impl EventSink for CollectSink {
    fn emit(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}
