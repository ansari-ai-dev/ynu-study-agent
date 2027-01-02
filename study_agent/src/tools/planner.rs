//! GPA planner: "what do I need next semester to reach my target GPA?"
//! It is the YNU grading rule used in reverse.
//!
//! Cumulative GPA after the next semester = (current x done + semester GPA x planned) / (done + planned)
//! so the semester GPA that is REQUIRED is
//!     required = (target x (done + planned) - current x done) / planned
//! * required <= 0   -> the target is already safe
//! * required > 4.0  -> impossible in one semester (4.0 is the maximum)
//! * otherwise       -> possible; the lowest score that gives that GPA in every course is
//!   (required + 5) x 10, limited to the range 60..=90 of the YNU rule.


use serde::Deserialize;
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::tools::gpa::round2;
use crate::tools::TypedTool;

#[derive(Debug, Deserialize)]
pub struct PlannerArgs {
    pub current_gpa: f64,
    pub credits_done: f64,
    pub planned_credits: f64,
    pub target_gpa: f64,
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Even a semester of failed courses (GPA 0) would keep the cumulative GPA at or above the target.
    Secured,
    Possible { required_gpa: f64, min_uniform_score: f64 },
    Impossible {
        /// Cumulative GPA after a perfect 4.0 semester.
        best_reachable: f64,
        /// Total credits of straight 4.0 needed to reach the target (None if the target is 4.0).
        perfect_credits_needed: Option<f64>,
    },
}

/// Lowest score that gives at least `gpa` in the YNU rule when every course has the same score.
pub fn min_score_for_gpa(gpa: f64) -> f64 {
    if gpa <= 0.0 {
        0.0
    } else {
        ((gpa + 5.0) * 10.0).clamp(60.0, 90.0)
    }
}

pub fn plan(current_gpa: f64, credits_done: f64, planned: f64, target: f64) -> Result<Plan, String> {
    let numbers = [current_gpa, credits_done, planned, target];
    if numbers.iter().any(|x| !x.is_finite()) {
        return Err("all numbers must be finite".to_string());
    }
    if !(0.0..=4.0).contains(&current_gpa) {
        return Err(format!("current_gpa must be between 0 and 4.0, got {current_gpa}"));
    }
    if credits_done < 0.0 {
        return Err(format!("credits_done cannot be negative, got {credits_done}"));
    }
    if planned <= 0.0 {
        return Err(format!("planned_credits must be greater than 0, got {planned}"));
    }
    if target <= 0.0 || target > 4.0 {
        return Err(format!("target_gpa must be greater than 0 and at most 4.0, got {target}"));
    }

    let total = credits_done + planned;
    let required = (target * total - current_gpa * credits_done) / planned;

    if required <= 0.0 {
        return Ok(Plan::Secured);
    }
    if required > 4.0 + 1e-9 {
        let best_reachable = (current_gpa * credits_done + 4.0 * planned) / total;
        // x credits of 4.0 in total: (current*done + 4x) / (done + x) >= target  =>  x >= done*(target-current)/(4-target)
        let perfect_credits_needed = if target < 4.0 && credits_done > 0.0 && current_gpa < target {
            Some(credits_done * (target - current_gpa) / (4.0 - target))
        } else {
            None
        };
        return Ok(Plan::Impossible { best_reachable, perfect_credits_needed });
    }
    let required = required.min(4.0);
    Ok(Plan::Possible { required_gpa: required, min_uniform_score: min_score_for_gpa(required) })
}

fn describe(args: &PlannerArgs, plan: &Plan) -> String {
    let header = format!(
        "Current cumulative GPA {} over {} credits; planned {} credits; target {}.",
        round2(args.current_gpa),
        args.credits_done,
        args.planned_credits,
        round2(args.target_gpa)
    );
    let body = match plan {
        Plan::Secured => format!(
            "The target is already secured: even if every planned course scored below 60 (GPA 0), \
             the cumulative GPA would stay at or above {}.",
            round2(args.target_gpa)
        ),
        Plan::Possible { required_gpa, min_uniform_score } => format!(
            "Possible. Required average GPA next semester: {:.2}. With the same score in every course \
             that means at least {:.1} per course (a score of 90 or more gives GPA 4.0).",
            required_gpa, min_uniform_score
        ),
        Plan::Impossible { best_reachable, perfect_credits_needed } => {
            let extra = match perfect_credits_needed {
                Some(x) => format!(
                    " To reach {} you would need at least {} credits of straight 4.0 in total \
                     (including the planned ones), so it takes several semesters.",
                    round2(args.target_gpa),
                    x.ceil()
                ),
                None => " A cumulative 4.0 is only reachable if the current GPA is already 4.0.".to_string(),
            };
            format!(
                "Not possible in one semester: even a perfect 4.0 in all {} planned credits gives a \
                 cumulative GPA of only {:.2}.{}",
                args.planned_credits, best_reachable, extra
            )
        }
    };
    format!("{header}\n{body}")
}

pub struct GpaPlannerTool;

impl TypedTool for GpaPlannerTool {
    type Args = PlannerArgs;

    fn name(&self) -> &str {
        "gpa_planner"
    }

    fn description(&self) -> &str {
        "Plan a target cumulative GPA with the Yunnan University (YNU) rule. Give the current cumulative \
         GPA, the credits already completed, the credits planned for the next semester and the target \
         cumulative GPA. It returns the average GPA and the minimum score per course needed next semester, \
         or says that the target is impossible in one semester and how many perfect credits would be needed. \
         Use it for questions like 'what do I need to reach a GPA of 3.5?'. If the student has not given \
         all four numbers, ask for the missing ones instead of guessing."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "current_gpa": { "type": "number", "description": "Current cumulative GPA, 0 to 4.0" },
                "credits_done": { "type": "number", "description": "Credits completed so far (0 if none)" },
                "planned_credits": { "type": "number", "description": "Credits planned for the next semester, greater than 0" },
                "target_gpa": { "type": "number", "description": "Target cumulative GPA, greater than 0 and at most 4.0" }
            },
            "required": ["current_gpa", "credits_done", "planned_credits", "target_gpa"]
        })
    }

    fn run<'a>(&'a self, args: PlannerArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            let result = plan(args.current_gpa, args.credits_done, args.planned_credits, args.target_gpa)
                .map_err(ToolError::Failed)?;
            Ok(describe(&args, &result))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Tool, Typed};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn possible_case_gives_required_gpa_and_score() {
        // (3.2 * 80 - 3.0 * 60) / 20 = 3.8  ->  score 88
        match plan(3.0, 60.0, 20.0, 3.2).unwrap() {
            Plan::Possible { required_gpa, min_uniform_score } => {
                assert!(close(required_gpa, 3.8), "{required_gpa}");
                assert!(close(min_uniform_score, 88.0), "{min_uniform_score}");
            }
            other => panic!("expected Possible, got {other:?}"),
        }
    }

    #[test]
    fn exactly_four_point_zero_is_still_possible() {
        match plan(3.0, 10.0, 10.0, 3.5).unwrap() {
            Plan::Possible { required_gpa, min_uniform_score } => {
                assert!(close(required_gpa, 4.0));
                assert!(close(min_uniform_score, 90.0));
            }
            other => panic!("expected Possible, got {other:?}"),
        }
    }

    #[test]
    fn impossible_case_reports_best_reachable_and_perfect_credits() {
        // 3.19 over 87.5 credits, 20 more credits, target 3.5: required 4.86 -> impossible
        match plan(3.19, 87.5, 20.0, 3.5).unwrap() {
            Plan::Impossible { best_reachable, perfect_credits_needed } => {
                assert!((best_reachable - 3.3407).abs() < 1e-3, "{best_reachable}");
                let x = perfect_credits_needed.expect("a finite answer exists for target 3.5");
                assert!((x - 54.25).abs() < 1e-6, "{x}"); // 87.5 * 0.31 / 0.5
            }
            other => panic!("expected Impossible, got {other:?}"),
        }
    }

    #[test]
    fn target_of_four_has_no_finite_credit_answer() {
        match plan(3.5, 50.0, 10.0, 4.0).unwrap() {
            Plan::Impossible { perfect_credits_needed, .. } => assert_eq!(perfect_credits_needed, None),
            other => panic!("expected Impossible, got {other:?}"),
        }
    }

    #[test]
    fn secured_when_even_a_zero_semester_keeps_the_target() {
        assert_eq!(plan(3.8, 80.0, 10.0, 2.0).unwrap(), Plan::Secured);
    }

    #[test]
    fn first_semester_needs_exactly_the_target() {
        match plan(0.0, 0.0, 20.0, 3.2).unwrap() {
            Plan::Possible { required_gpa, .. } => assert!(close(required_gpa, 3.2)),
            other => panic!("expected Possible, got {other:?}"),
        }
    }

    #[test]
    fn score_mapping_is_the_inverse_of_the_ynu_rule() {
        use crate::tools::gpa::score_to_gpa;
        for gpa in [1.0, 2.0, 2.9, 3.5, 3.9, 4.0] {
            let score = min_score_for_gpa(gpa);
            assert!(score_to_gpa(score).unwrap() >= gpa - 1e-9, "gpa {gpa} score {score}");
        }
        assert!(close(min_score_for_gpa(0.5), 60.0));
        assert!(close(min_score_for_gpa(0.0), 0.0));
    }

    #[test]
    fn bad_inputs_are_rejected_with_a_reason() {
        assert!(plan(4.5, 10.0, 10.0, 3.0).is_err());
        assert!(plan(3.0, -1.0, 10.0, 3.0).is_err());
        assert!(plan(3.0, 10.0, 0.0, 3.0).is_err());
        assert!(plan(3.0, 10.0, 10.0, 0.0).is_err());
        assert!(plan(3.0, 10.0, 10.0, 4.5).is_err());
        assert!(plan(f64::NAN, 10.0, 10.0, 3.0).is_err());
    }

    #[tokio::test]
    async fn tool_gives_readable_text_and_errors() {
        let tool = Typed(GpaPlannerTool);
        let out = tool
            .call(json!({"current_gpa": 3.0, "credits_done": 60, "planned_credits": 20, "target_gpa": 3.2}))
            .await
            .unwrap();
        assert!(out.contains("3.80") && out.contains("88.0"), "{out}");
        let no = tool
            .call(json!({"current_gpa": 3.19, "credits_done": 87.5, "planned_credits": 20, "target_gpa": 3.5}))
            .await
            .unwrap();
        assert!(no.contains("Not possible") && no.contains("3.34") && no.contains("55 credits"), "{no}");
        let err = tool
            .call(json!({"current_gpa": 9, "credits_done": 1, "planned_credits": 1, "target_gpa": 3}))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("current_gpa"), "{err}");
        let missing = tool.call(json!({"current_gpa": 3.0})).await.unwrap_err();
        assert!(matches!(missing, ToolError::BadArguments(_)));
    }
}
