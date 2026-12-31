//! Error types.
//!
//! * `AgentError` - problems that stop a whole request (network, API status, bad config ...).
//! * `ToolError`  - problems inside ONE tool call. These never stop the agent: the loop turns
//!   them into a text "observation" so the model can read the message and try again.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("missing environment variable `{0}` (copy .env.example to .env and fill it in)")]
    MissingEnv(String),

    #[error("invalid value for `{name}`: {reason}")]
    InvalidEnv { name: String, reason: String },

    /// The network request itself failed (DNS, timeout, connection reset ...).
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    /// The server answered with an error status (401 bad key, 402 no balance, 429, 5xx ...).
    #[error("API returned HTTP {status}: {body}")]
    Api { status: u16, body: String },

    #[error("could not parse the model reply: {0}")]
    Parse(#[from] serde_json::Error),

    #[error("the model reply contained no choices")]
    EmptyReply,

    /// Input outside the allowed range (used by the GPA maths).
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// The loop used all its steps without the model giving a final answer.
    #[error("stopped after {0} steps without a final answer")]
    IterationLimit(usize),

    #[error("input/output error: {0}")]
    Io(#[from] std::io::Error),

    /// A guardrail refused the user's message before it reached the model.
    #[error("{0}")]
    Rejected(String),
}

impl AgentError {
    /// A short machine-readable label, used by the web UI protocol.
    pub fn kind(&self) -> &'static str {
        match self {
            AgentError::Rejected(_) => "rejected",
            AgentError::IterationLimit(_) => "iteration_limit",
            AgentError::Api { .. } => "api",
            AgentError::Network(_) => "network",
            _ => "other",
        }
    }

    /// Is it worth trying the same request again? Timeouts, connection problems,
    /// rate limits (429) and server errors (5xx) are temporary. A wrong key (401) or a
    /// bad request (400) will fail the same way every time, so we do NOT retry those.
    pub fn is_retryable(&self) -> bool {
        match self {
            AgentError::Network(e) => e.is_timeout() || e.is_connect(),
            AgentError::Api { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        }
    }
}

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("unknown tool `{name}`. Available tools: {available}")]
    UnknownTool { name: String, available: String },

    #[error("bad arguments: {0}")]
    BadArguments(String),

    /// The tool ran but could not do what was asked. The text is written for the model to read.
    #[error("{0}")]
    Failed(String),
}
