//! To-do scheduler tool. The list is kept in a JSON file, so it survives restarts.
//!
//! Layout: `apply` holds ALL the rules and touches no files (easy to test);
//! `TodoTool::run` only loads the file, calls `apply`, and saves.
//!
//! Why a mutex? The agent may run two todo calls of one model reply at the same time
//! (`join_all`). Both would read the file, change their own copy, and the second save would
//! erase the first change. The lock makes load -> change -> save one uninterrupted step.
//! It is a `tokio::sync::Mutex` because the guard is held across `.await` points.

use std::cmp::Reverse;
use std::io::ErrorKind;
use std::path::PathBuf;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::tools::TypedTool;

const MAX_TODOS: usize = 500;
const MAX_TITLE_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Medium,
    High,
}

impl Priority {
    fn as_str(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Todo {
    pub id: u32,
    pub title: String,
    pub due: Option<NaiveDate>,
    pub priority: Priority,
    pub done: bool,
}

/// `rename_all` makes the JSON values "add", "list", "done", "remove". Any other word fails
/// to deserialize, and the model receives the schema in the error message.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Add,
    List,
    Done,
    Remove,
}

#[derive(Debug, Deserialize)]
pub struct TodoArgs {
    pub action: Action,
    pub title: Option<String>,
    /// Kept as text here so a wrong format gives a helpful message instead of a serde error.
    pub due: Option<String>,
    pub priority: Option<Priority>,
    pub id: Option<u32>,
}

fn fail(msg: impl Into<String>) -> ToolError {
    ToolError::Failed(msg.into())
}

/// Applies one action to the list. Returns the answer text and whether the list changed.
pub fn apply(todos: &mut Vec<Todo>, args: TodoArgs, today: NaiveDate) -> Result<(String, bool), ToolError> {
    match args.action {
        Action::Add => {
            let title = args
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| fail("`title` is required for action `add`"))?;
            if title.chars().count() > MAX_TITLE_CHARS {
                return Err(fail(format!("`title` is longer than {MAX_TITLE_CHARS} characters")));
            }
            if todos.len() >= MAX_TODOS {
                return Err(fail(format!("the list already has {MAX_TODOS} items; remove some first")));
            }
            let due = match args.due.as_deref() {
                None => None,
                Some(text) => Some(NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|_| {
                    fail(format!(
                        "`due` must be a calendar date written as YYYY-MM-DD (for example {today}), but got `{text}`"
                    ))
                })?),
            };
            let id = todos.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let priority = args.priority.unwrap_or(Priority::Medium);
            todos.push(Todo { id, title: title.to_string(), due, priority, done: false });
            let due_text = due.map(|d| format!(", due {d}")).unwrap_or_default();
            Ok((format!("Added #{id}: {title} (priority {}{due_text})", priority.as_str()), true))
        }
        Action::List => {
            if todos.is_empty() {
                return Ok(("The to-do list is empty.".to_string(), false));
            }
            let mut sorted: Vec<&Todo> = todos.iter().collect();
            // open items first, then earliest deadline (no deadline last), then highest priority
            sorted.sort_by_key(|t| (t.done, t.due.is_none(), t.due, Reverse(t.priority), t.id));
            let lines: Vec<String> = sorted
                .iter()
                .map(|t| {
                    let due = match t.due {
                        Some(d) if !t.done && d < today => format!(" | due {d} (OVERDUE)"),
                        Some(d) => format!(" | due {d}"),
                        None => String::new(),
                    };
                    format!("#{} [{}] {}{} | priority {}", t.id, if t.done { "x" } else { " " }, t.title, due, t.priority.as_str())
                })
                .collect();
            Ok((lines.join("\n"), false))
        }
        Action::Done => {
            let id = args.id.ok_or_else(|| fail("`id` is required for action `done`"))?;
            let ids = todos_ids(todos);
            let item = todos.iter_mut().find(|t| t.id == id).ok_or_else(|| unknown_id(ids, id))?;
            if item.done {
                return Ok((format!("#{id} was already done."), false));
            }
            item.done = true;
            Ok((format!("Marked #{id} as done: {}", item.title), true))
        }
        Action::Remove => {
            let id = args.id.ok_or_else(|| fail("`id` is required for action `remove`"))?;
            let before = todos.len();
            let ids = todos_ids(todos);
            todos.retain(|t| t.id != id);
            if todos.len() == before {
                return Err(unknown_id(ids, id));
            }
            Ok((format!("Removed #{id}."), true))
        }
    }
}

fn todos_ids(todos: &[Todo]) -> String {
    if todos.is_empty() {
        "none".to_string()
    } else {
        todos.iter().map(|t| t.id.to_string()).collect::<Vec<_>>().join(", ")
    }
}

fn unknown_id(existing: String, id: u32) -> ToolError {
    fail(format!("there is no to-do with id {id}. Existing ids: {existing}"))
}

pub struct TodoTool {
    path: PathBuf,
    lock: tokio::sync::Mutex<()>,
}

impl TodoTool {
    pub fn new(path: PathBuf) -> Self {
        TodoTool { path, lock: tokio::sync::Mutex::new(()) }
    }

    async fn load(&self) -> Result<Vec<Todo>, ToolError> {
        match tokio::fs::read_to_string(&self.path).await {
            Ok(text) if text.trim().is_empty() => Ok(Vec::new()),
            Ok(text) => serde_json::from_str(&text).map_err(|e| {
                fail(format!("the to-do file {} is damaged ({e}); the user must fix or delete it", self.path.display()))
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(fail(format!("cannot read the to-do file: {e}"))),
        }
    }

    async fn save(&self, todos: &[Todo]) -> Result<(), ToolError> {
        let text = serde_json::to_string_pretty(todos).map_err(|e| fail(format!("cannot encode the to-do list: {e}")))?;
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await.map_err(|e| fail(format!("cannot create the data folder: {e}")))?;
        }
        // Write a temporary file, then rename it over the real one: a crash in the middle
        // can never leave a half-written list.
        let tmp = self.path.with_extension("json.tmp");
        tokio::fs::write(&tmp, text).await.map_err(|e| fail(format!("cannot write the to-do file: {e}")))?;
        tokio::fs::rename(&tmp, &self.path).await.map_err(|e| fail(format!("cannot save the to-do file: {e}")))?;
        Ok(())
    }
}

impl TypedTool for TodoTool {
    type Args = TodoArgs;

    fn name(&self) -> &str {
        "todo_manager"
    }

    fn description(&self) -> &str {
        "Manage the student's to-do list, which is saved between sessions. Actions: `add` (needs title; \
         optional due date as YYYY-MM-DD and priority low/medium/high), `list` (shows all items, sorted by \
         deadline), `done` (needs id), `remove` (needs id). Work out due dates from today's date given in \
         the system message and always write them as YYYY-MM-DD. Use `list` first if you need an id."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["add", "list", "done", "remove"], "description": "What to do" },
                "title": { "type": "string", "description": "Task text (for add)" },
                "due": { "type": "string", "description": "Deadline as YYYY-MM-DD (for add)" },
                "priority": { "type": "string", "enum": ["low", "medium", "high"], "description": "Default medium (for add)" },
                "id": { "type": "integer", "description": "To-do number (for done and remove)" }
            },
            "required": ["action"]
        })
    }

    fn run<'a>(&'a self, args: TodoArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            let _guard = self.lock.lock().await; // one load -> change -> save at a time
            let mut todos = self.load().await?;
            let (text, changed) = apply(&mut todos, args, chrono::Local::now().date_naive())?;
            if changed {
                self.save(&todos).await?;
            }
            Ok(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Tool, Typed};

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    }

    fn args(v: Value) -> TodoArgs {
        serde_json::from_value(v).unwrap()
    }

    fn run(todos: &mut Vec<Todo>, v: Value) -> Result<String, ToolError> {
        apply(todos, args(v), today()).map(|(text, _)| text)
    }

    #[test]
    fn add_assigns_increasing_ids_and_defaults() {
        let mut t = Vec::new();
        assert!(run(&mut t, json!({"action":"add","title":"Write report"})).unwrap().contains("#1"));
        let out = run(&mut t, json!({"action":"add","title":"Study","due":"2026-12-25","priority":"high"})).unwrap();
        assert!(out.contains("#2") && out.contains("due 2026-12-25") && out.contains("high"), "{out}");
        assert_eq!(t[0].priority, Priority::Medium);
    }

    #[test]
    fn natural_language_date_is_rejected_with_a_hint() {
        let mut t = Vec::new();
        let err = run(&mut t, json!({"action":"add","title":"x","due":"next Friday"})).unwrap_err().to_string();
        assert!(err.contains("YYYY-MM-DD") && err.contains("next Friday") && err.contains("2026-12-21"), "{err}");
        assert!(t.is_empty());
    }

    #[test]
    fn impossible_date_and_missing_title_are_rejected() {
        let mut t = Vec::new();
        assert!(run(&mut t, json!({"action":"add","title":"x","due":"2026-02-30"})).is_err());
        assert!(run(&mut t, json!({"action":"add"})).is_err());
        assert!(run(&mut t, json!({"action":"add","title":"   "})).is_err());
    }

    #[test]
    fn list_sorts_open_items_by_deadline_and_marks_overdue() {
        let mut t = Vec::new();
        run(&mut t, json!({"action":"add","title":"later","due":"2026-12-30"})).unwrap();
        run(&mut t, json!({"action":"add","title":"nodate"})).unwrap();
        run(&mut t, json!({"action":"add","title":"late","due":"2026-12-20"})).unwrap();
        run(&mut t, json!({"action":"add","title":"finished","due":"2026-12-01"})).unwrap();
        run(&mut t, json!({"action":"done","id":4})).unwrap();
        let out = run(&mut t, json!({"action":"list"})).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].contains("late") && lines[0].contains("OVERDUE"), "{out}");
        assert!(lines[1].contains("later"));
        assert!(lines[2].contains("nodate"));
        assert!(lines[3].contains("[x] finished") && !lines[3].contains("OVERDUE"));
    }

    #[test]
    fn done_and_remove_work_and_unknown_ids_list_the_real_ones() {
        let mut t = Vec::new();
        run(&mut t, json!({"action":"add","title":"a"})).unwrap();
        run(&mut t, json!({"action":"add","title":"b"})).unwrap();
        assert!(run(&mut t, json!({"action":"done","id":1})).unwrap().contains("done"));
        assert!(run(&mut t, json!({"action":"done","id":1})).unwrap().contains("already"));
        let err = run(&mut t, json!({"action":"done","id":9})).unwrap_err().to_string();
        assert!(err.contains("1, 2"), "{err}");
        assert!(run(&mut t, json!({"action":"remove","id":2})).unwrap().contains("Removed"));
        assert_eq!(t.len(), 1);
        assert!(run(&mut t, json!({"action":"remove","id":2})).is_err());
        assert!(run(&mut t, json!({"action":"done"})).is_err());
    }

    #[test]
    fn unknown_action_is_a_schema_error() {
        let tool = Typed(TodoTool::new(PathBuf::from("unused.json")));
        let err = futures::executor::block_on(tool.call(json!({"action":"delete_everything"}))).unwrap_err();
        assert!(matches!(err, ToolError::BadArguments(_)));
    }

    fn temp_file(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("study_agent_test_{tag}_{}_{nanos}", std::process::id())).join("todos.json")
    }

    #[tokio::test]
    async fn list_survives_a_restart() {
        let path = temp_file("persist");
        let first = Typed(TodoTool::new(path.clone()));
        first.call(json!({"action":"add","title":"keep me","due":"2027-01-10"})).await.unwrap();
        drop(first);
        let second = Typed(TodoTool::new(path.clone())); // a "new program run"
        let out = second.call(json!({"action":"list"})).await.unwrap();
        assert!(out.contains("keep me") && out.contains("2027-01-10"), "{out}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn concurrent_adds_do_not_lose_updates() {
        let path = temp_file("concurrent");
        let tool = Typed(TodoTool::new(path.clone()));
        let calls = (0..10).map(|i| tool.call(json!({"action":"add","title":format!("task {i}")})));
        for r in futures::future::join_all(calls).await {
            r.unwrap();
        }
        let out = tool.call(json!({"action":"list"})).await.unwrap();
        assert_eq!(out.lines().count(), 10, "{out}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn damaged_file_gives_an_error_not_a_crash() {
        let path = temp_file("damaged");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let tool = Typed(TodoTool::new(path.clone()));
        let err = tool.call(json!({"action":"list"})).await.unwrap_err().to_string();
        assert!(err.contains("damaged"), "{err}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
