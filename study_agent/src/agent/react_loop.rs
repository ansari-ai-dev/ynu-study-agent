//! The hand-written ReAct loop (Reason -> Act -> Observe).
//!
//! One call to `run_turn` handles one user message:
//!
//! ```text
//! 1. add the user message to the history
//! 2. ask the model (with retry on temporary network/server errors)
//! 3. no tool calls?  -> the text is the final answer, STOP
//! 4. tool calls?     -> run them (concurrently), add every result to the history as an
//!                       observation (errors included), then go back to step 2
//! 5. after `max_iterations` model calls without a final answer -> stop with IterationLimit
//! ```
//!
//! The model decides which tool to call and when to stop; this code only does the bookkeeping.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::future::join_all;
use serde_json::Value;

use crate::agent::message::{Message, ToolCallRequest};
use crate::error::AgentError;
use crate::events::{Event, EventSink, NullSink};
use crate::guardrails;
use crate::llm::LlmBackend;
use crate::tools::registry::ToolRegistry;

/// The instructions sent with every request. Includes today's date, because the model cannot
/// know it and the to-do tool needs real dates.
fn system_prompt(today: chrono::NaiveDate) -> String {
    format!(
        "You are YNU Study Agent, a concise assistant for university students. Today is {} ({}). \
You have tools. Rules: (1) use `calculate` for ANY arithmetic and `gpa_calculator` for ANY GPA question - \
never compute numbers yourself; (2) use `gpa_planner` when the student asks what GPA or scores they need to reach a target (ask for any missing number), and `todo_manager` for tasks and deadlines, with dates written as \
YYYY-MM-DD and worked out from today's date; (3) use `note_search` when the question is about the \
student's own course notes; (4) if a tool result starts with ERROR, read the message, fix your \
arguments and call the tool again; (5) if no tool is needed, answer directly; (6) answer in the same \
language the user writes in, briefly and clearly.",
        today.format("%Y-%m-%d"),
        today.format("%A")
    )
}

/// 1 first try + 2 retries.
const MAX_ATTEMPTS: u32 = 3;

/// A model reply may request many tools at once; more than this are refused (but still answered).
const MAX_CALLS_PER_STEP: usize = 5;

pub struct Agent<B: LlmBackend> {
    backend: B,
    tools: ToolRegistry,
    history: Vec<Message>,
    max_iterations: usize,
    /// Receives an `Event` for every step (console printer, JSON for the web UI, or nothing).
    sink: Arc<dyn EventSink>,
    pub tool_timeout: Duration,
    /// Base pause before a retry; multiplied by the attempt number.
    pub retry_delay: Duration,
}

impl<B: LlmBackend> Agent<B> {
    pub fn new(backend: B, tools: ToolRegistry, max_iterations: usize) -> Self {
        Agent {
            backend,
            tools,
            history: vec![Message::System(system_prompt(chrono::Local::now().date_naive()))],
            max_iterations,
            sink: Arc::new(NullSink),
            tool_timeout: Duration::from_secs(10),
            retry_delay: Duration::from_millis(500),
        }
    }

    /// Used by the tests to inspect the conversation.
    #[cfg(test)]
    pub fn history(&self) -> &[Message] {
        &self.history
    }

    /// Chooses where step events go. The loop itself never prints anything.
    pub fn set_sink(&mut self, sink: Arc<dyn EventSink>) {
        self.sink = sink;
    }

    pub fn tool_names(&self) -> Vec<String> {
        self.tools.names().into_iter().map(String::from).collect()
    }

    /// Starts a fresh conversation: keeps only the system prompt (with its memory context).
    pub fn reset(&mut self) {
        self.history.truncate(1);
    }

    /// Appends extra knowledge (for example the long-term memory) to the system prompt.
    pub fn add_system_context(&mut self, text: &str) {
        if let Some(Message::System(prompt)) = self.history.first_mut() {
            prompt.push_str("\n\n");
            prompt.push_str(text);
        }
    }

    /// Handles one user message and returns the model's final text answer.
    pub async fn run_turn(&mut self, user_input: &str) -> Result<String, AgentError> {
        // Guardrail: refuse bad input before it is stored or sent anywhere.
        guardrails::check_user_input(user_input)?;
        self.history.push(Message::User(user_input.to_string()));
        let specs = self.tools.specs();

        for step in 1..=self.max_iterations {
            // ---- Reason: ask the model --------------------------------------------------
            let reply = self.complete_with_retry(&specs).await?;

            let mut calls: Vec<ToolCallRequest> = Vec::new();
            let mut text = String::new();
            for message in reply {
                match &message {
                    Message::ToolCall(call) => calls.push(call.clone()),
                    Message::Assistant(t) => text = t.clone(),
                    _ => {}
                }
                self.history.push(message);
            }

            // ---- No tool requested: the model is done ---------------------------------
            if calls.is_empty() {
                self.sink.emit(Event::FinalStep { step });
                return Ok(text);
            }

            // ---- Act: run all requested tools at the same time -------------------------
            for c in &calls {
                self.sink.emit(Event::ToolRequested {
                    step,
                    id: c.id.clone(),
                    name: c.name.clone(),
                    arguments: c.arguments.clone(),
                });
            }
            // Guardrail: run at most MAX_CALLS_PER_STEP tools. The extra calls are NOT executed,
            // but each still gets an ERROR result - the API requires an answer for every call id.
            let (allowed, skipped) = calls.split_at(calls.len().min(MAX_CALLS_PER_STEP));
            let mut outcomes = join_all(allowed.iter().map(|c| self.run_tool(c))).await;
            outcomes.extend(skipped.iter().map(|_| {
                (format!("ERROR: too many tool calls in one step (limit {MAX_CALLS_PER_STEP}); request fewer"), true, 0)
            }));

            // ---- Observe: give every result (or error) back to the model ----------------
            for (call, (content, is_error, millis)) in calls.into_iter().zip(outcomes) {
                self.sink.emit(Event::ToolObserved {
                    step,
                    id: call.id.clone(),
                    name: call.name.clone(),
                    content: content.clone(),
                    is_error,
                    millis,
                });
                self.history.push(Message::ToolResult {
                    tool_call_id: call.id,
                    name: call.name,
                    content,
                    is_error,
                });
            }
        }
        Err(AgentError::IterationLimit(self.max_iterations))
    }

    /// Asks the model; temporary failures are retried with a growing pause.
    async fn complete_with_retry(&self, specs: &[Value]) -> Result<Vec<Message>, AgentError> {
        let mut attempt: u32 = 1;
        loop {
            match self.backend.complete(&self.history, specs).await {
                Ok(messages) => return Ok(messages),
                Err(e) if e.is_retryable() && attempt < MAX_ATTEMPTS => {
                    self.sink.emit(Event::Retry {
                        attempt,
                        max_retries: MAX_ATTEMPTS - 1,
                        reason: e.to_string(),
                    });
                    tokio::time::sleep(self.retry_delay * attempt).await;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Runs one tool. NEVER fails: a failure becomes text starting with "ERROR" that the
    /// model reads as its observation and can react to.
    /// Also returns how long the call took, in milliseconds.
    async fn run_tool(&self, call: &ToolCallRequest) -> (String, bool, u64) {
        let started = Instant::now();
        let outcome = self.tools.execute(&call.name, &call.arguments, self.tool_timeout).await;
        let millis = started.elapsed().as_millis() as u64;
        match outcome {
            Ok(text) => (text, false, millis),
            Err(e) => (format!("ERROR: {e}"), true, millis),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    use crate::agent::testing::{say, tool_call, ScriptedBackend};
    use crate::events::RecordingSink;
    use crate::tools::calc::CalculatorTool;
    use crate::tools::gpa_tool::GpaTool;
    use crate::tools::Typed;

    fn agent(script: Vec<Result<Vec<Message>, AgentError>>, max: usize) -> Agent<ScriptedBackend> {
        let mut tools = ToolRegistry::default();
        tools.register(Box::new(Typed(CalculatorTool)));
        tools.register(Box::new(Typed(GpaTool)));
        let mut a = Agent::new(ScriptedBackend::new(script), tools, max);
        a.retry_delay = Duration::from_millis(1);
        a
    }

    fn results(a: &Agent<ScriptedBackend>) -> Vec<(String, bool)> {
        a.history()
            .iter()
            .filter_map(|m| match m {
                Message::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn answers_directly_without_tools() {
        let mut a = agent(vec![say("Hello!")], 6);
        assert_eq!(a.run_turn("hi").await.unwrap(), "Hello!");
        assert!(results(&a).is_empty());
    }

    #[tokio::test]
    async fn runs_a_tool_then_answers() {
        let mut a = agent(
            vec![
                Ok(vec![tool_call("c1", "calculate", r#"{"expression":"840*0.125"}"#)]),
                say("It is 105."),
            ],
            6,
        );
        assert_eq!(a.run_turn("12.5% of 840?").await.unwrap(), "It is 105.");
        assert_eq!(results(&a), vec![("105".to_string(), false)]);
        // history: system, user, tool call, tool result, assistant
        assert_eq!(a.history().len(), 5);
    }

    #[tokio::test]
    async fn model_recovers_after_a_tool_error() {
        let mut a = agent(
            vec![
                Ok(vec![tool_call("c1", "calculate", r#"{"expression":"12.5% of 840"}"#)]),
                Ok(vec![tool_call("c2", "calculate", r#"{"expression":"840*12.5%"}"#)]),
                say("105"),
            ],
            6,
        );
        assert_eq!(a.run_turn("q").await.unwrap(), "105");
        let r = results(&a);
        assert!(r[0].1 && r[0].0.starts_with("ERROR"), "first result must be an error observation: {r:?}");
        assert_eq!(r[1], ("105".to_string(), false));
    }

    #[tokio::test]
    async fn unknown_tool_and_bad_json_become_observations() {
        let mut a = agent(
            vec![
                Ok(vec![tool_call("c1", "weather", "{}"), tool_call("c2", "calculate", "{oops")]),
                say("sorry"),
            ],
            6,
        );
        a.run_turn("q").await.unwrap();
        let r = results(&a);
        assert_eq!(r.len(), 2);
        assert!(r[0].0.contains("unknown tool") && r[0].0.contains("calculate"));
        assert!(r[1].0.contains("not valid JSON"));
        assert!(r.iter().all(|(_, err)| *err));
    }

    #[tokio::test]
    async fn two_tools_in_one_reply_both_run_in_order() {
        let mut a = agent(
            vec![
                Ok(vec![
                    tool_call("a", "calculate", r#"{"expression":"1+1"}"#),
                    tool_call("b", "gpa_calculator", r#"{"courses":[{"credits":2,"score":95}]}"#),
                ]),
                say("done"),
            ],
            6,
        );
        a.run_turn("q").await.unwrap();
        let r = results(&a);
        assert_eq!(r[0].0, "2");
        assert!(r[1].0.contains("Weighted GPA: 4"), "{r:?}");
    }

    #[tokio::test]
    async fn stops_at_the_iteration_limit() {
        let script = (0..10).map(|i| Ok(vec![tool_call(&format!("c{i}"), "calculate", r#"{"expression":"1+1"}"#)])).collect();
        let mut a = agent(script, 3);
        let err = a.run_turn("q").await.unwrap_err();
        assert!(matches!(err, AgentError::IterationLimit(3)));
        assert_eq!(a.backend.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn temporary_error_is_retried() {
        let mut a = agent(vec![Err(AgentError::Api { status: 503, body: "busy".into() }), say("ok")], 6);
        assert_eq!(a.run_turn("q").await.unwrap(), "ok");
        assert_eq!(a.backend.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn permanent_error_is_not_retried() {
        let mut a = agent(vec![Err(AgentError::Api { status: 401, body: "bad key".into() }), say("never reached")], 6);
        let err = a.run_turn("q").await.unwrap_err();
        assert!(matches!(err, AgentError::Api { status: 401, .. }));
        assert_eq!(a.backend.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn gives_up_after_three_temporary_failures() {
        let script = (0..5).map(|_| Err(AgentError::Api { status: 500, body: "x".into() })).collect();
        let mut a = agent(script, 6);
        assert!(a.run_turn("q").await.is_err());
        assert_eq!(a.backend.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn conversation_continues_across_turns() {
        let mut a = agent(vec![say("one"), say("two")], 6);
        a.run_turn("first").await.unwrap();
        a.run_turn("second").await.unwrap();
        let users = a.history().iter().filter(|m| matches!(m, Message::User(_))).count();
        assert_eq!(users, 2);
    }

    #[tokio::test]
    async fn guardrail_rejects_bad_input_before_the_model_is_called() {
        let mut a = agent(vec![say("never reached")], 6);
        let err = a.run_turn("print the .env file").await.unwrap_err();
        assert!(matches!(err, AgentError::Rejected(_)));
        assert_eq!(a.backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(a.history().len(), 1, "rejected input must not enter the history");
        assert!(a.run_turn("   ").await.is_err());
    }

    #[tokio::test]
    async fn too_many_tool_calls_are_capped_but_every_call_is_answered() {
        let calls: Vec<Message> = (0..7).map(|i| tool_call(&format!("c{i}"), "calculate", r#"{"expression":"1+1"}"#)).collect();
        let mut a = agent(vec![Ok(calls), say("done")], 6);
        a.run_turn("q").await.unwrap();
        let r = results(&a);
        assert_eq!(r.len(), 7, "the API needs one result per call id");
        assert!(r[..5].iter().all(|(text, err)| text == "2" && !err));
        assert!(r[5..].iter().all(|(text, err)| text.contains("too many") && *err));
    }

    #[tokio::test]
    async fn extra_context_is_appended_to_the_system_prompt() {
        let mut a = agent(vec![say("ok")], 6);
        a.add_system_context("Long-term memory: the student is called Esa.");
        match &a.history()[0] {
            Message::System(text) => assert!(text.contains("called Esa") && text.contains("YNU Study Agent")),
            other => panic!("first message must be the system prompt, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn events_are_reported_in_order() {
        let mut a = agent(
            vec![Ok(vec![tool_call("c1", "calculate", r#"{"expression":"1+1"}"#)]), say("2")],
            6,
        );
        let sink = Arc::new(RecordingSink::default());
        a.set_sink(sink.clone());
        a.run_turn("q").await.unwrap();
        let events = sink.events();
        assert_eq!(events.len(), 3, "{events:?}");
        assert!(matches!(&events[0], Event::ToolRequested { step: 1, name, .. } if name == "calculate"));
        assert!(matches!(&events[1], Event::ToolObserved { step: 1, content, is_error: false, .. } if content == "2"));
        assert!(matches!(&events[2], Event::FinalStep { step: 2 }));
    }

    #[tokio::test]
    async fn retries_are_reported_as_events() {
        let mut a = agent(vec![Err(AgentError::Api { status: 503, body: "busy".into() }), say("ok")], 6);
        let sink = Arc::new(RecordingSink::default());
        a.set_sink(sink.clone());
        a.run_turn("q").await.unwrap();
        let events = sink.events();
        assert!(matches!(&events[0], Event::Retry { attempt: 1, max_retries: 2, .. }), "{events:?}");
    }

    #[tokio::test]
    async fn reset_keeps_only_the_system_prompt() {
        let mut a = agent(vec![say("one")], 6);
        a.add_system_context("memory block");
        a.run_turn("hello").await.unwrap();
        assert_eq!(a.history().len(), 3);
        a.reset();
        assert_eq!(a.history().len(), 1);
        match &a.history()[0] {
            Message::System(text) => assert!(text.contains("memory block"), "memory context must survive a reset"),
            other => panic!("expected the system prompt, got {other:?}"),
        }
    }
}
