//! The registry: finds a tool by the name the model used and runs it safely.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::error::ToolError;
use crate::llm::types::tool_spec;
use crate::tools::Tool;

#[derive(Default)]
pub struct ToolRegistry {
    // BTreeMap keeps tools sorted by name, so the list sent to the model is always identical.
    tools: BTreeMap<String, Box<dyn Tool>>,
}

impl ToolRegistry {
    pub fn register(&mut self, tool: Box<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn names(&self) -> Vec<&str> {
        self.tools.keys().map(|k| k.as_str()).collect()
    }

    /// The tool declarations sent to the model with every request.
    pub fn specs(&self) -> Vec<Value> {
        self.tools
            .values()
            .map(|t| tool_spec(t.name(), t.description(), t.parameters()))
            .collect()
    }

    /// Runs one tool call. `raw_args` is the JSON *text* written by the model.
    /// Every failure is returned as a `ToolError` with a message the model can act on.
    pub async fn execute(&self, name: &str, raw_args: &str, limit: Duration) -> Result<String, ToolError> {
        let tool = self.tools.get(name).ok_or_else(|| ToolError::UnknownTool {
            name: name.to_string(),
            available: self.names().join(", "),
        })?;

        let args: Value = if raw_args.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(raw_args).map_err(|e| {
                ToolError::BadArguments(format!("the arguments are not valid JSON ({e}). Send a JSON object."))
            })?
        };

        // A tool that hangs must not freeze the whole agent.
        match tokio::time::timeout(limit, tool.call(args)).await {
            Ok(result) => result,
            Err(_) => Err(ToolError::Failed(format!(
                "tool `{name}` did not finish within {} seconds",
                limit.as_secs_f32()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::async_util::BoxFuture;
    use crate::tools::calc::CalculatorTool;
    use crate::tools::Typed;

    struct SlowTool;
    impl Tool for SlowTool {
        fn name(&self) -> &str {
            "slow"
        }
        fn description(&self) -> &str {
            "sleeps"
        }
        fn parameters(&self) -> Value {
            json!({"type": "object", "properties": {}})
        }
        fn call<'a>(&'a self, _args: Value) -> BoxFuture<'a, Result<String, ToolError>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                Ok("done".to_string())
            })
        }
    }

    fn registry() -> ToolRegistry {
        let mut r = ToolRegistry::default();
        r.register(Box::new(Typed(CalculatorTool)));
        r.register(Box::new(SlowTool));
        r
    }

    const LIMIT: Duration = Duration::from_secs(2);

    #[tokio::test]
    async fn runs_a_known_tool() {
        let out = registry().execute("calculate", r#"{"expression":"2+3"}"#, LIMIT).await.unwrap();
        assert_eq!(out, "5");
    }

    #[tokio::test]
    async fn unknown_tool_lists_the_available_ones() {
        let err = registry().execute("nope", "{}", LIMIT).await.unwrap_err().to_string();
        assert!(err.contains("calculate") && err.contains("slow"), "{err}");
    }

    #[tokio::test]
    async fn malformed_json_arguments_are_reported() {
        let err = registry().execute("calculate", "{expression: 1+1", LIMIT).await.unwrap_err();
        assert!(matches!(err, ToolError::BadArguments(_)));
    }

    #[tokio::test]
    async fn missing_field_error_explains_the_schema() {
        let err = registry().execute("calculate", "{}", LIMIT).await.unwrap_err().to_string();
        assert!(err.contains("expression"), "{err}");
    }

    #[tokio::test]
    async fn slow_tool_times_out() {
        let err = registry().execute("slow", "{}", Duration::from_millis(30)).await.unwrap_err().to_string();
        assert!(err.contains("did not finish"), "{err}");
    }

    #[test]
    fn specs_are_sorted_and_complete() {
        let specs = registry().specs();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0]["function"]["name"], "calculate");
    }
}
