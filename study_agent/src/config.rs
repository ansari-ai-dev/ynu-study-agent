//! Configuration, read from environment variables (and from the `.env` file).
//! Nothing secret is ever written in the source code.

use crate::error::AgentError;
use std::env;
use std::path::PathBuf;

#[derive(Clone)]
pub struct Config {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub max_iterations: usize,
    pub timeout_secs: u64,
    /// JSON file where the to-do list is stored.
    pub todo_file: PathBuf,
    /// Folder with your Markdown course notes.
    pub notes_dir: PathBuf,
    /// JSON file for the long-term memory.
    pub memory_file: PathBuf,
}

// Note: we deliberately do NOT derive `Debug` for Config, so the API key can never be
// printed by accident with `{:?}`.

impl Config {
    pub fn from_env() -> Result<Self, AgentError> {
        // Load `.env` into the process environment. `.ok()` = it is fine if the file is absent
        // (real environment variables still work).
        dotenvy::dotenv().ok();

        Ok(Config {
            api_key: required("DEEPSEEK_API_KEY")?,
            base_url: optional("DEEPSEEK_BASE_URL", "https://api.deepseek.com"),
            model: optional("DEEPSEEK_MODEL", "deepseek-flash"),
            max_iterations: parse_or("MAX_ITERATIONS", 6)?,
            timeout_secs: parse_or("REQUEST_TIMEOUT_SECS", 30)?,
            todo_file: PathBuf::from(optional("TODO_FILE", "data/todos.json")),
            notes_dir: PathBuf::from(optional("NOTES_DIR", "data/notes")),
            memory_file: PathBuf::from(optional("MEMORY_FILE", "data/memory.json")),
        })
    }
}

fn required(name: &str) -> Result<String, AgentError> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() && !v.contains("your-key-here") => Ok(v.trim().to_string()),
        _ => Err(AgentError::MissingEnv(name.to_string())),
    }
}

fn optional(name: &str, default: &str) -> String {
    env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn parse_or<T: std::str::FromStr>(name: &str, default: T) -> Result<T, AgentError> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() => v.trim().parse::<T>().map_err(|_| AgentError::InvalidEnv {
            name: name.to_string(),
            reason: format!("`{}` is not a valid number", v.trim()),
        }),
        _ => Ok(default),
    }
}
