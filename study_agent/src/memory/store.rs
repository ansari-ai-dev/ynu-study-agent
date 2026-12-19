//! Pure rules for the long-term memory (no file access here, so everything is easy to test).

use std::cmp::Reverse;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::tools::notes::tokens;

pub const MAX_FACTS: usize = 200;
pub const MAX_FACT_CHARS: usize = 300;
/// How many of the newest facts are placed in the system prompt at start-up.
const PROMPT_FACTS: usize = 15;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub id: u32,
    pub text: String,
    pub saved_on: NaiveDate,
}

/// Adds a fact. Returns the answer text and whether the list changed.
pub fn add_fact(facts: &mut Vec<Fact>, text: &str, today: NaiveDate) -> Result<(String, bool), String> {
    // Collapse line breaks and repeated spaces: a fact is always ONE clean line. This also
    // stops stored text from adding extra lines to the system prompt later.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("`text` is required for action `save`".to_string());
    }
    if text.chars().count() > MAX_FACT_CHARS {
        return Err(format!("the fact is longer than {MAX_FACT_CHARS} characters; save a shorter sentence"));
    }
    if looks_like_secret(&text) {
        return Err("refusing to store text that looks like a password or an API key".to_string());
    }
    if facts.iter().any(|f| f.text.eq_ignore_ascii_case(&text)) {
        return Ok((format!("Already remembered: {text}"), false));
    }
    if facts.len() >= MAX_FACTS {
        return Err(format!("memory is full ({MAX_FACTS} facts); forget some first"));
    }
    let id = facts.iter().map(|f| f.id).max().unwrap_or(0) + 1;
    facts.push(Fact { id, text: text.clone(), saved_on: today });
    Ok((format!("Saved #{id}: {text}"), true))
}

/// Heuristic guard: memory must never become a place where secrets are copied to.
fn looks_like_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("password")
        || lower.contains("api_key")
        || lower
            .split(|c: char| c.is_whitespace() || ",;:=\"'()".contains(c))
            .any(|w| w.starts_with("sk-") && w.len() >= 20)
}

/// Keyword search. An empty query returns everything.
pub fn find<'a>(facts: &'a [Fact], query: &str) -> Vec<&'a Fact> {
    let wanted = tokens(query);
    if wanted.is_empty() {
        return facts.iter().collect();
    }
    facts
        .iter()
        .filter(|f| {
            let haystack = f.text.to_lowercase();
            wanted.iter().any(|w| haystack.contains(w.as_str()))
        })
        .collect()
}

/// The block added to the system prompt at start-up (newest facts first). `None` if memory is empty.
pub fn prompt_context(facts: &[Fact]) -> Option<String> {
    if facts.is_empty() {
        return None;
    }
    let mut recent: Vec<&Fact> = facts.iter().collect();
    recent.sort_by_key(|f| Reverse(f.id));
    recent.truncate(PROMPT_FACTS);
    let lines: Vec<String> = recent.iter().map(|f| format!("- {} (saved {})", f.text, f.saved_on)).collect();
    Some(format!(
        "Long-term memory - facts you already know about this student (use them when relevant):\n{}",
        lines.join("\n")
    ))
}

/// Reads the memory file when the program starts. A problem is reported but never stops the program.
pub fn load_at_startup(path: &Path) -> Vec<Fact> {
    crate::storage::load_json_blocking::<Vec<Fact>>(path).unwrap_or_else(|e| {
        eprintln!("warning: long-term memory was not loaded: {e}");
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    }

    #[test]
    fn saves_cleans_and_deduplicates() {
        let mut f = Vec::new();
        let (msg, changed) = add_fact(&mut f, "  My target GPA\n is   3.5 ", today()).unwrap();
        assert!(changed && msg.contains("#1") && msg.contains("My target GPA is 3.5"), "{msg}");
        let (msg, changed) = add_fact(&mut f, "my target gpa is 3.5", today()).unwrap();
        assert!(!changed && msg.contains("Already"), "{msg}");
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn rejects_empty_long_and_secret_text() {
        let mut f = Vec::new();
        assert!(add_fact(&mut f, "   ", today()).is_err());
        assert!(add_fact(&mut f, &"x".repeat(MAX_FACT_CHARS + 1), today()).is_err());
        assert!(add_fact(&mut f, "my password is hunter2", today()).is_err());
        assert!(add_fact(&mut f, "my key is sk-abcdefghijklmnopqrstuvwxyz123456", today()).is_err());
        assert!(add_fact(&mut f, "I like skiing and ski-lifts", today()).is_ok());
    }

    #[test]
    fn memory_has_a_size_limit() {
        let mut f: Vec<Fact> = (1..=MAX_FACTS as u32)
            .map(|i| Fact { id: i, text: format!("fact {i}"), saved_on: today() })
            .collect();
        assert!(add_fact(&mut f, "one more", today()).is_err());
    }

    #[test]
    fn find_filters_by_keyword_and_empty_query_returns_all() {
        let mut f = Vec::new();
        add_fact(&mut f, "My name is Esa", today()).unwrap();
        add_fact(&mut f, "I study Artificial Intelligence at YNU", today()).unwrap();
        assert_eq!(find(&f, "name").len(), 1);
        assert_eq!(find(&f, "ynu").len(), 1);
        assert_eq!(find(&f, "").len(), 2);
        assert!(find(&f, "football").is_empty());
    }

    #[test]
    fn prompt_context_lists_newest_first_and_is_none_when_empty() {
        assert!(prompt_context(&[]).is_none());
        let mut f = Vec::new();
        add_fact(&mut f, "first fact", today()).unwrap();
        add_fact(&mut f, "second fact", today()).unwrap();
        let text = prompt_context(&f).unwrap();
        assert!(text.find("second fact").unwrap() < text.find("first fact").unwrap(), "{text}");
    }

    #[test]
    fn missing_file_means_empty_memory() {
        let path = std::env::temp_dir().join("study_agent_no_such_memory_file.json");
        assert!(load_at_startup(&path).is_empty());
    }
}
