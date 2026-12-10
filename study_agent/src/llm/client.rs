//! HTTP client for the DeepSeek chat-completions endpoint.

use std::time::Duration;

use serde_json::Value;

use crate::agent::message::{from_reply, to_wire, Message};
use crate::async_util::BoxFuture;
use crate::config::Config;
use crate::error::AgentError;
use crate::llm::types::{ChatMessage, ChatRequest, ChatResponse};
use crate::llm::LlmBackend;

pub struct LlmClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl LlmClient {
    pub fn new(cfg: &Config) -> Result<Self, AgentError> {
        // One client is reused for all requests (it keeps connections alive).
        // The timeout covers the whole request, so a hung server cannot freeze the agent.
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_secs))
            .build()?;
        Ok(LlmClient {
            http,
            base_url: cfg.base_url.trim_end_matches('/').to_string(),
            api_key: cfg.api_key.clone(),
            model: cfg.model.clone(),
        })
    }

    /// Sends the conversation and returns the server's reply as raw text.
    /// Kept separate so Phase 1 can show you the unprocessed JSON.
    pub async fn chat_raw(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
    ) -> Result<String, AgentError> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = ChatRequest::new(&self.model, messages, tools);

        let response = self
            .http
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?; // `.await` pauses THIS task until the network answers; other tasks can run.

        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(AgentError::Api {
                status: status.as_u16(),
                body: text,
            });
        }
        Ok(text)
    }

    /// Same as `chat_raw` but parses the JSON into typed structs.
    pub async fn chat(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
    ) -> Result<ChatResponse, AgentError> {
        let text = self.chat_raw(messages, tools).await?;
        Ok(serde_json::from_str(&text)?)
    }
}

impl LlmBackend for LlmClient {
    fn complete<'a>(
        &'a self,
        history: &'a [Message],
        tools: &'a [Value],
    ) -> BoxFuture<'a, Result<Vec<Message>, AgentError>> {
        Box::pin(async move {
            // Agent-level messages -> wire JSON, call the API, wire reply -> agent-level messages.
            let wire = to_wire(history);
            let tool_list = if tools.is_empty() { None } else { Some(tools) };
            let response = self.chat(&wire, tool_list).await?;
            let choice = response.choices.into_iter().next().ok_or(AgentError::EmptyReply)?;
            Ok(from_reply(choice.message))
        })
    }
}
