//! Events: what the agent loop REPORTS while it works.
//!
//! The loop never prints. It sends an `Event` to an `EventSink` and does not care who listens:
//!   * `ConsoleSink` - prints readable lines (the command-line mode)
//!   * `JsonSink`    - writes one JSON line per event (the `--serve` mode used by the web UI)
//!   * `NullSink`    - ignores everything (quiet runs)
//!   * `RecordingSink` - keeps the events in memory (the `--eval` mode and the tests)
//!
//! One loop, several front ends - that is the point of this design.

use std::io::Write;
use std::sync::Mutex;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The model asked for a tool.
    ToolRequested { step: usize, id: String, name: String, arguments: String },
    /// A tool finished (or failed: `is_error`). `millis` = how long it took.
    ToolObserved { step: usize, id: String, name: String, content: String, is_error: bool, millis: u64 },
    /// A temporary error happened and the request will be repeated.
    Retry { attempt: u32, max_retries: u32, reason: String },
    /// The model gave its final answer in this step.
    FinalStep { step: usize },
}

pub trait EventSink: Send + Sync {
    fn emit(&self, event: Event);
}

pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: Event) {}
}

/// Remembers every event, so a caller (the `--eval` mode, or a test) can inspect them afterwards.
#[derive(Default)]
pub struct RecordingSink {
    events: Mutex<Vec<Event>>,
}

impl RecordingSink {
    pub fn events(&self) -> Vec<Event> {
        self.events.lock().map(|e| e.clone()).unwrap_or_default()
    }
}

impl EventSink for RecordingSink {
    fn emit(&self, event: Event) {
        if let Ok(mut events) = self.events.lock() {
            events.push(event);
        }
    }
}

/// Prints the step lines you see in the terminal.
pub struct ConsoleSink;

impl EventSink for ConsoleSink {
    fn emit(&self, event: Event) {
        match event {
            Event::ToolRequested { step, name, arguments, .. } => {
                println!("[step {step}] model requested tool: {name}({arguments})")
            }
            Event::ToolObserved { step, name, content, .. } => {
                println!("[step {step}] observation from {name}: {}", content.replace('\n', " | "))
            }
            Event::Retry { attempt, max_retries, reason } => {
                println!("[retry {attempt}/{max_retries}] temporary error: {reason}")
            }
            Event::FinalStep { step } => println!("[step {step}] final answer"),
        }
    }
}

/// Writes one JSON object per line. The mutex keeps lines from different tasks from mixing.
pub struct JsonSink<W: Write + Send> {
    out: Mutex<W>,
}

impl<W: Write + Send> JsonSink<W> {
    pub fn new(out: W) -> Self {
        JsonSink { out: Mutex::new(out) }
    }

    /// Serializes any value as one line. Write errors are ignored on purpose: if the reader
    /// (the web page) has gone away there is nobody left to report the problem to.
    pub fn send<T: Serialize>(&self, value: &T) {
        if let Ok(line) = serde_json::to_string(value) {
            if let Ok(mut out) = self.out.lock() {
                let _ = writeln!(out, "{line}");
                let _ = out.flush();
            }
        }
    }
}

impl<W: Write + Send + 'static> EventSink for JsonSink<W> {
    fn emit(&self, event: Event) {
        self.send(&event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_serialize_with_a_flat_event_tag() {
        let e = Event::ToolObserved {
            step: 1,
            id: "c1".into(),
            name: "calculate".into(),
            content: "105".into(),
            is_error: false,
            millis: 3,
        };
        let v: serde_json::Value = serde_json::to_value(&e).unwrap();
        assert_eq!(v["event"], "tool_observed");
        assert_eq!(v["name"], "calculate");
        assert_eq!(v["is_error"], false);
        assert_eq!(v["millis"], 3);
        let f = serde_json::to_value(Event::FinalStep { step: 2 }).unwrap();
        assert_eq!(f["event"], "final_step");
    }
}
