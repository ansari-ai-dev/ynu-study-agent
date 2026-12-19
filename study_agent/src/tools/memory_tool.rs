//! The tool that lets the model read and write the long-term memory.
//! Same structure as the to-do tool: pure `apply`, then load -> apply -> save under a lock.

use std::path::PathBuf;

use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::memory::store::{add_fact, find, Fact};
use crate::storage;
use crate::tools::TypedTool;

const MAX_LISTED: usize = 50;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryAction {
    Save,
    Recall,
    Forget,
}

#[derive(Debug, Deserialize)]
pub struct MemoryArgs {
    pub action: MemoryAction,
    pub text: Option<String>,
    pub query: Option<String>,
    pub id: Option<u32>,
}

fn line(f: &Fact) -> String {
    format!("#{} {} (saved {})", f.id, f.text, f.saved_on)
}

/// Applies one action. Returns the answer text and whether the list changed.
pub fn apply(facts: &mut Vec<Fact>, args: MemoryArgs, today: NaiveDate) -> Result<(String, bool), ToolError> {
    match args.action {
        MemoryAction::Save => {
            let text = args.text.unwrap_or_default();
            add_fact(facts, &text, today).map_err(ToolError::Failed)
        }
        MemoryAction::Recall => {
            if facts.is_empty() {
                return Ok(("Long-term memory is empty.".to_string(), false));
            }
            let found = find(facts, args.query.as_deref().unwrap_or(""));
            if found.is_empty() {
                return Ok(("Nothing in long-term memory matches that query.".to_string(), false));
            }
            let lines: Vec<String> = found.into_iter().take(MAX_LISTED).map(line).collect();
            Ok((lines.join("\n"), false))
        }
        MemoryAction::Forget => {
            let id = args
                .id
                .ok_or_else(|| ToolError::Failed("`id` is required for action `forget`".to_string()))?;
            let ids: Vec<String> = facts.iter().map(|f| f.id.to_string()).collect();
            let before = facts.len();
            facts.retain(|f| f.id != id);
            if facts.len() == before {
                let existing = if ids.is_empty() { "none".to_string() } else { ids.join(", ") };
                return Err(ToolError::Failed(format!("there is no fact with id {id}. Existing ids: {existing}")));
            }
            Ok((format!("Forgot #{id}."), true))
        }
    }
}

pub struct MemoryTool {
    path: PathBuf,
    lock: tokio::sync::Mutex<()>,
}

impl MemoryTool {
    pub fn new(path: PathBuf) -> Self {
        MemoryTool { path, lock: tokio::sync::Mutex::new(()) }
    }
}

impl TypedTool for MemoryTool {
    type Args = MemoryArgs;

    fn name(&self) -> &str {
        "memory_manager"
    }

    fn description(&self) -> &str {
        "Long-term memory that is kept between sessions. Use `save` when the student asks you to remember \
         something or tells you a lasting fact about themselves (name, major, goals, target GPA); give `text` \
         as one short sentence. Use `recall` to look facts up (`query` keywords; an empty query lists all). \
         Use `forget` with an `id` to delete a fact. Never save passwords or keys."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["save", "recall", "forget"], "description": "What to do" },
                "text": { "type": "string", "description": "The fact to remember (for save)" },
                "query": { "type": "string", "description": "Keywords to look for (for recall)" },
                "id": { "type": "integer", "description": "Fact number (for forget)" }
            },
            "required": ["action"]
        })
    }

    fn run<'a>(&'a self, args: MemoryArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            let _guard = self.lock.lock().await; // one load -> change -> save at a time
            let mut facts: Vec<Fact> = storage::load_json(&self.path).await.map_err(ToolError::Failed)?;
            let (text, changed) = apply(&mut facts, args, chrono::Local::now().date_naive())?;
            if changed {
                storage::save_json(&self.path, &facts).await.map_err(ToolError::Failed)?;
            }
            Ok(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Tool, Typed};

    fn temp_file(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("study_agent_mem_{tag}_{}_{nanos}", std::process::id())).join("memory.json")
    }

    #[tokio::test]
    async fn facts_survive_a_restart() {
        let path = temp_file("persist");
        let first = Typed(MemoryTool::new(path.clone()));
        first.call(json!({"action": "save", "text": "My target GPA is 3.5"})).await.unwrap();
        drop(first);
        // a brand-new tool object = a new program run, reading the same file
        let second = Typed(MemoryTool::new(path.clone()));
        let out = second.call(json!({"action": "recall", "query": "gpa"})).await.unwrap();
        assert!(out.contains("target GPA is 3.5"), "{out}");
        // and the start-up loader sees it too
        let loaded = crate::memory::store::load_at_startup(&path);
        assert_eq!(loaded.len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn forget_and_unknown_id() {
        let path = temp_file("forget");
        let tool = Typed(MemoryTool::new(path.clone()));
        tool.call(json!({"action": "save", "text": "fact one"})).await.unwrap();
        let err = tool.call(json!({"action": "forget", "id": 9})).await.unwrap_err().to_string();
        assert!(err.contains("Existing ids: 1"), "{err}");
        assert!(tool.call(json!({"action": "forget", "id": 1})).await.unwrap().contains("Forgot"));
        assert!(tool.call(json!({"action": "recall"})).await.unwrap().contains("empty"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn concurrent_saves_do_not_lose_facts() {
        let path = temp_file("concurrent");
        let tool = Typed(MemoryTool::new(path.clone()));
        let calls = (0..8).map(|i| tool.call(json!({"action": "save", "text": format!("fact number {i}")})));
        for r in futures::future::join_all(calls).await {
            r.unwrap();
        }
        let out = tool.call(json!({"action": "recall"})).await.unwrap();
        assert_eq!(out.lines().count(), 8, "{out}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn bad_action_and_secret_are_rejected_readably() {
        let tool = Typed(MemoryTool::new(temp_file("bad")));
        assert!(matches!(tool.call(json!({"action": "wipe"})).await.unwrap_err(), ToolError::BadArguments(_)));
        let err = tool.call(json!({"action": "save", "text": "my password is abc"})).await.unwrap_err().to_string();
        assert!(err.contains("refusing"), "{err}");
    }
}
