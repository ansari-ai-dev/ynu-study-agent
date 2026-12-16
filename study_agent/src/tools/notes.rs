//! Note search tool: finds passages in YOUR Markdown course notes (`data/notes/*.md`).
//!
//! No database and no search library: each file is split into paragraphs, and a paragraph
//! scores one point per distinct query word it contains. The best few are returned together
//! with the file name and the nearest heading above them, so the model can quote and cite.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::tools::TypedTool;

const MAX_RESULTS: usize = 3;
const MAX_PASSAGE_CHARS: usize = 500;
const MAX_QUERY_CHARS: usize = 200;

#[derive(Debug, Deserialize)]
pub struct NoteArgs {
    pub query: String,
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub file: String,
    pub heading: String,
    pub text: String,
    pub score: usize,
}

/// Lower-case words. One-letter English words are ignored; any non-ASCII character (e.g. Chinese) counts.
fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        let word = word.to_lowercase();
        if (word.chars().count() >= 2 || word.chars().any(|c| !c.is_ascii())) && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// Splits Markdown into (nearest heading, paragraph text) pairs.
fn paragraphs(content: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut current: Vec<&str> = Vec::new();

    let flush = |current: &mut Vec<&str>, heading: &str, out: &mut Vec<(String, String)>| {
        if !current.is_empty() {
            out.push((heading.to_string(), current.join(" ")));
            current.clear();
        }
    };

    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            flush(&mut current, &heading, &mut out);
            heading = line.trim_start_matches('#').trim().to_string();
        } else if line.is_empty() {
            flush(&mut current, &heading, &mut out);
        } else {
            current.push(line);
        }
    }
    flush(&mut current, &heading, &mut out);
    out
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_PASSAGE_CHARS {
        text.to_string()
    } else {
        let cut: String = text.chars().take(MAX_PASSAGE_CHARS).collect();
        format!("{cut}...")
    }
}

/// Pure search over (file name, file content) pairs.
pub fn search(files: &[(String, String)], query: &str, limit: usize) -> Vec<Hit> {
    let wanted = tokens(query);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (file, content) in files {
        for (heading, text) in paragraphs(content) {
            let haystack = format!("{heading} {text}").to_lowercase();
            let score = wanted.iter().filter(|w| haystack.contains(w.as_str())).count();
            if score > 0 {
                hits.push(Hit { file: file.clone(), heading, text: shorten(&text), score });
            }
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score)); // stable: equal scores keep file order
    hits.truncate(limit);
    hits
}

pub struct NoteSearchTool {
    dir: PathBuf,
}

impl NoteSearchTool {
    pub fn new(dir: PathBuf) -> Self {
        NoteSearchTool { dir }
    }

    async fn read_notes(&self) -> Result<Vec<(String, String)>, ToolError> {
        let mut entries = tokio::fs::read_dir(&self.dir).await.map_err(|e| {
            ToolError::Failed(format!("cannot open the notes folder {}: {e}", self.dir.display()))
        })?;
        let mut files = Vec::new();
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| ToolError::Failed(format!("cannot read the notes folder: {e}")))?
        {
            let path = entry.path();
            let is_md = path.extension().map(|x| x.eq_ignore_ascii_case("md")).unwrap_or(false);
            if !is_md {
                continue;
            }
            // An unreadable single file is skipped, it must not break the whole search.
            if let Ok(content) = tokio::fs::read_to_string(&path).await {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                files.push((name, content));
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0)); // same order on every run
        Ok(files)
    }
}

impl TypedTool for NoteSearchTool {
    type Args = NoteArgs;

    fn name(&self) -> &str {
        "note_search"
    }

    fn description(&self) -> &str {
        "Search the student's own Markdown course notes for passages that match some keywords. \
         Use it whenever the question is about what the student's notes say (for example Rust \
         ownership, traits or threads). Returns up to 3 passages with file name and heading. \
         Use short English keywords, not a full sentence."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Keywords, e.g. \"ownership borrowing\"" }
            },
            "required": ["query"]
        })
    }

    fn run<'a>(&'a self, args: NoteArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            if args.query.chars().count() > MAX_QUERY_CHARS {
                return Err(ToolError::Failed(format!("`query` is longer than {MAX_QUERY_CHARS} characters; use a few keywords")));
            }
            if tokens(&args.query).is_empty() {
                return Err(ToolError::Failed("`query` contains no usable keywords".to_string()));
            }
            let files = self.read_notes().await?;
            if files.is_empty() {
                return Ok("The notes folder has no .md files yet.".to_string());
            }
            let hits = search(&files, &args.query, MAX_RESULTS);
            if hits.is_empty() {
                return Ok(format!("No notes matched `{}`. Try different keywords.", args.query));
            }
            let mut out = format!("Found {} matching passage(s):", hits.len());
            for (i, h) in hits.iter().enumerate() {
                let place = if h.heading.is_empty() { h.file.clone() } else { format!("{} > {}", h.file, h.heading) };
                out.push_str(&format!("\n{}) {}: {}", i + 1, place, h.text));
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Tool, Typed};

    fn files() -> Vec<(String, String)> {
        vec![
            (
                "ownership.md".to_string(),
                "# Ownership\n\n## Rules\nEach value has one owner.\nWhen the owner goes out of scope the value is dropped.\n\n## Borrowing\nYou may have many shared references or one mutable reference.".to_string(),
            ),
            (
                "threads.md".to_string(),
                "# Threads\n\nUse Arc and Mutex to share data between threads. A channel sends messages.".to_string(),
            ),
        ]
    }

    #[test]
    fn finds_the_best_paragraph_with_file_and_heading() {
        let hits = search(&files(), "borrowing mutable reference", 3);
        assert_eq!(hits[0].file, "ownership.md");
        assert_eq!(hits[0].heading, "Borrowing");
        assert_eq!(hits[0].score, 3);
    }

    #[test]
    fn search_is_case_insensitive_and_ranks_by_score() {
        let hits = search(&files(), "ARC mutex channel", 3);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file, "threads.md");
        assert_eq!(hits[0].score, 3);
    }

    #[test]
    fn no_match_and_empty_query_give_no_hits() {
        assert!(search(&files(), "kubernetes", 3).is_empty());
        assert!(search(&files(), "   ", 3).is_empty());
        assert!(search(&files(), "a b", 3).is_empty());
    }

    #[test]
    fn limit_and_long_passages_are_enforced() {
        let long = format!("# T\n\nword {}", "x ".repeat(1000));
        let hits = search(&[("l.md".to_string(), long)], "word", 3);
        assert!(hits[0].text.chars().count() <= MAX_PASSAGE_CHARS + 3);
        let many: Vec<(String, String)> = (0..5).map(|i| (format!("{i}.md"), "match here".to_string())).collect();
        assert_eq!(search(&many, "match", 3).len(), 3);
    }

    #[tokio::test]
    async fn tool_reads_real_files_and_reports_problems() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("study_agent_notes_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "# Traits\n\nA trait defines shared behaviour.").unwrap();
        std::fs::write(dir.join("ignore.txt"), "trait trait trait").unwrap();

        let tool = Typed(NoteSearchTool::new(dir.clone()));
        let out = tool.call(json!({"query": "trait behaviour"})).await.unwrap();
        assert!(out.contains("a.md > Traits") && !out.contains("ignore.txt"), "{out}");
        let none = tool.call(json!({"query": "zzzz"})).await.unwrap();
        assert!(none.contains("No notes matched"), "{none}");
        let _ = std::fs::remove_dir_all(&dir);

        let missing = Typed(NoteSearchTool::new(dir.join("nope")));
        let err = missing.call(json!({"query": "trait"})).await.unwrap_err().to_string();
        assert!(err.contains("cannot open the notes folder"), "{err}");
    }
}
