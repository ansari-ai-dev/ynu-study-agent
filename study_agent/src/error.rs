//! One error type for the whole agent.
//!
//! Every fallible function returns `Result<T, AgentError>`. The `?` operator converts
//! library errors (reqwest, serde_json) into `AgentError` automatically via `#[from]`,
//! so errors travel up to `main` instead of crashing with `unwrap()`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    /// A required setting is missing from the environment / `.env` file.
    #[error("missing environment variable `{0}` (copy .env.example to .env and fill it in)")]
    MissingEnv(String),

    /// A setting exists but its value cannot be used (e.g. not a number).
    #[error("invalid value for `{name}`: {reason}")]
    InvalidEnv { name: String, reason: String },

    /// The network request itself failed (DNS, timeout, connection reset ...).
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    /// The server answered, but with an error status (401 bad key, 402 no balance, 400 bad request ...).
    #[error("API returned HTTP {status}: {body}")]
    Api { status: u16, body: String },

    /// The reply was not the JSON shape we expected.
    #[error("could not parse the model reply: {0}")]
    Parse(#[from] serde_json::Error),

    /// The reply parsed but contained no answer.
    #[error("the model reply contained no choices")]
    EmptyReply,

    /// Input given to a tool is outside the allowed range (used by the GPA tool now, all tools later).
    #[error("invalid input: {0}")]
    InvalidInput(String),
}
