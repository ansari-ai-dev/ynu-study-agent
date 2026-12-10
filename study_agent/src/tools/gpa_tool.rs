//! The GPA tool the model can call. The maths lives in `gpa.rs`; this file only translates
//! between the model's JSON arguments and those pure functions.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::tools::gpa::{round2, score_to_gpa, weighted_gpa, Course};
use crate::tools::TypedTool;

#[derive(Debug, Deserialize)]
pub struct CourseArg {
    /// Optional label used only in the answer text.
    pub name: Option<String>,
    pub credits: f64,
    pub score: f64,
}

#[derive(Debug, Deserialize)]
pub struct GpaArgs {
    pub courses: Vec<CourseArg>,
}

pub struct GpaTool;

impl TypedTool for GpaTool {
    type Args = GpaArgs;

    fn name(&self) -> &str {
        "gpa_calculator"
    }

    fn description(&self) -> &str {
        "Calculate GPA with the official Yunnan University (YNU) rule: score 90-100 is GPA 4.0, \
         60-89 is score/10 - 5, below 60 is 0. Give every course's credits and its 0-100 score. \
         Returns each course's GPA and the credit-weighted average GPA. \
         Use this tool for any GPA question instead of calculating yourself."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "courses": {
                    "type": "array",
                    "description": "The courses to include.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Course name (optional)" },
                            "credits": { "type": "number", "description": "Credit value, greater than 0" },
                            "score": { "type": "number", "description": "Score from 0 to 100" }
                        },
                        "required": ["credits", "score"]
                    }
                }
            },
            "required": ["courses"]
        })
    }

    fn run<'a>(&'a self, args: GpaArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            let fail = |e: crate::error::AgentError| ToolError::Failed(e.to_string());

            let mut lines = Vec::new();
            let mut courses = Vec::new();
            for (i, c) in args.courses.iter().enumerate() {
                let gpa = score_to_gpa(c.score).map_err(fail)?;
                let label = c.name.clone().unwrap_or_else(|| format!("Course {}", i + 1));
                lines.push(format!("{label}: score {} -> GPA {} ({} credits)", c.score, round2(gpa), c.credits));
                courses.push(Course { credits: c.credits, score: c.score });
            }
            let average = weighted_gpa(&courses).map_err(fail)?;
            let total_credits: f64 = courses.iter().map(|c| c.credits).sum();
            lines.push(format!("Weighted GPA: {} (total credits {})", round2(average), total_credits));
            Ok(lines.join("\n"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Tool, Typed};

    #[tokio::test]
    async fn computes_weighted_gpa_through_the_json_interface() {
        let tool = Typed(GpaTool);
        let args = json!({"courses": [
            {"name": "A", "credits": 3, "score": 87},
            {"credits": 5, "score": 70}
        ]});
        let out = tool.call(args).await.unwrap();
        assert!(out.contains("A: score 87 -> GPA 3.7"), "{out}");
        assert!(out.contains("Weighted GPA: 2.64"), "{out}"); // (3*3.7 + 5*2.0) / 8 = 2.6375
    }

    #[tokio::test]
    async fn out_of_range_score_gives_a_readable_error() {
        let tool = Typed(GpaTool);
        let err = tool.call(json!({"courses": [{"credits": 3, "score": 120}]})).await.unwrap_err();
        assert!(err.to_string().contains("between 0 and 100"), "{err}");
    }

    #[tokio::test]
    async fn wrong_argument_shape_is_a_bad_arguments_error() {
        let tool = Typed(GpaTool);
        let err = tool.call(json!({"courses": "all of them"})).await.unwrap_err();
        assert!(matches!(err, ToolError::BadArguments(_)));
    }
}
