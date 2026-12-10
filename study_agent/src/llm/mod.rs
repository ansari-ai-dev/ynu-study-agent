//! LLM module.
//!
//! `LlmBackend` is the ONE thing the agent loop needs from a model: "here is the conversation
//! and the tool list, give me the model's next messages". `LlmClient` (real DeepSeek) and the
//! scripted fake used in tests both implement it, so the loop can be tested without internet.

pub mod client;
pub mod types;

use serde_json::Value;

use crate::agent::message::Message;
use crate::async_util::BoxFuture;
use crate::error::AgentError;

pub trait LlmBackend: Send + Sync {
    fn complete<'a>(
        &'a self,
        history: &'a [Message],
        tools: &'a [Value],
    ) -> BoxFuture<'a, Result<Vec<Message>, AgentError>>;
}
