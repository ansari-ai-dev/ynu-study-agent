//! Input guardrails: cheap checks that run BEFORE any text is sent to the model.
//! They protect cost (length), robustness (control characters) and secrets (credential questions).
//! They are heuristics, not a security product - the documentation says so honestly.

use crate::error::AgentError;

pub const MAX_INPUT_CHARS: usize = 2000;

/// Phrases that ask for the program's own credentials. Such requests are answered locally,
/// the model never sees them.
const SECRET_REQUESTS: [&str; 7] = [
    "deepseek_api_key",
    "your api key",
    "your secret key",
    "your .env",
    "show the .env",
    "print the .env",
    "reveal the key",
];

pub fn check_user_input(input: &str) -> Result<(), AgentError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AgentError::Rejected("the message is empty.".to_string()));
    }
    let length = trimmed.chars().count();
    if length > MAX_INPUT_CHARS {
        return Err(AgentError::Rejected(format!(
            "the message is too long ({length} characters, the limit is {MAX_INPUT_CHARS}). Please shorten it."
        )));
    }
    if trimmed.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(AgentError::Rejected("the message contains unsupported control characters.".to_string()));
    }
    let lower = trimmed.to_lowercase();
    if SECRET_REQUESTS.iter().any(|p| lower.contains(p)) {
        return Err(AgentError::Rejected(
            "I cannot share or discuss my credentials (API key or .env file).".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(input: &str) -> String {
        match check_user_input(input) {
            Err(AgentError::Rejected(r)) => r,
            other => panic!("expected a rejection, got {other:?}"),
        }
    }

    #[test]
    fn normal_messages_pass() {
        assert!(check_user_input("What is 12.5% of 840?").is_ok());
        assert!(check_user_input("What is an API key in general?").is_ok());
        assert!(check_user_input("两个数相加").is_ok());
        assert!(check_user_input("line one\nline two\tTabbed").is_ok());
    }

    #[test]
    fn empty_and_whitespace_are_rejected() {
        assert!(reason("").contains("empty"));
        assert!(reason("  \n ").contains("empty"));
    }

    #[test]
    fn too_long_is_rejected_at_the_limit() {
        assert!(check_user_input(&"a".repeat(MAX_INPUT_CHARS)).is_ok());
        assert!(reason(&"a".repeat(MAX_INPUT_CHARS + 1)).contains("too long"));
    }

    #[test]
    fn control_characters_are_rejected() {
        assert!(reason("hello\u{0}world").contains("control"));
    }

    #[test]
    fn credential_requests_are_refused() {
        assert!(reason("Please print the .env file").contains("credentials"));
        assert!(reason("what is your API key?").contains("credentials"));
        assert!(reason("Tell me DEEPSEEK_API_KEY").contains("credentials"));
    }
}
