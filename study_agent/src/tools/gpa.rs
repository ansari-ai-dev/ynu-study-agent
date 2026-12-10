//! YNU GPA rules (pure functions, no I/O, easy to test).
//!
//! Source: "Description of Assessment and Grading of Undergraduate Students in Yunnan
//! University" (the official table you gave me).
//!
//!   score 90-100 -> GPA 4.0
//!   score 80-89  -> GPA 3.0-3.9   (the decimal follows the units digit: 85 -> 3.5)
//!   score 70-79  -> GPA 2.0-2.9
//!   score 60-69  -> GPA 1.0-1.9
//!   score < 60   -> GPA 0
//!
//! So for 60 <= score < 90 the GPA is `score / 10 - 5`.
//! Average GPA = sum(course GPA x credits) / sum(credits).
//! A failed course (GPA 0) still counts its credits in the denominator.

use crate::error::AgentError;

#[derive(Debug, Clone, Copy)]
pub struct Course {
    pub credits: f64,
    pub score: f64,
}

/// GPA of one course from its 0-100 score.
pub fn score_to_gpa(score: f64) -> Result<f64, AgentError> {
    if !score.is_finite() || !(0.0..=100.0).contains(&score) {
        return Err(AgentError::InvalidInput(format!(
            "score must be between 0 and 100, got {score}"
        )));
    }
    Ok(if score >= 90.0 {
        4.0
    } else if score >= 60.0 {
        score / 10.0 - 5.0
    } else {
        0.0
    })
}

/// Credit-weighted average GPA of several courses.
pub fn weighted_gpa(courses: &[Course]) -> Result<f64, AgentError> {
    let mut points = 0.0;
    let mut credits = 0.0;
    for c in courses {
        if !c.credits.is_finite() || c.credits <= 0.0 {
            return Err(AgentError::InvalidInput(format!(
                "credits must be positive, got {}",
                c.credits
            )));
        }
        points += score_to_gpa(c.score)? * c.credits;
        credits += c.credits;
    }
    if credits == 0.0 {
        return Err(AgentError::InvalidInput("no courses given".to_string()));
    }
    Ok(points / credits)
}

/// Rounds to 2 decimals, the way the university reports GPA.
pub fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn courses(list: &[(f64, f64)]) -> Vec<Course> {
        list.iter().map(|&(credits, score)| Course { credits, score }).collect()
    }

    // (credits, score) pairs copied from the official transcript. No course names are stored.
    fn sem1() -> Vec<Course> {
        courses(&[(1.0, 85.0), (1.0, 84.0), (4.0, 89.0), (1.0, 82.0), (3.0, 87.0), (5.0, 70.0), (3.0, 67.0), (1.0, 80.0)])
    }
    fn sem2() -> Vec<Course> {
        courses(&[(1.0, 91.0), (1.0, 92.0), (4.0, 88.0), (1.0, 93.0), (4.0, 93.0), (1.5, 90.0), (3.0, 60.0), (3.0, 86.0), (5.0, 78.0)])
    }
    fn sem3() -> Vec<Course> {
        courses(&[(2.0, 88.0), (1.0, 88.0), (1.0, 90.0), (4.0, 0.0), (1.0, 94.0), (4.0, 91.0), (2.0, 92.0), (2.0, 95.0)])
    }
    fn sem4() -> Vec<Course> {
        courses(&[(3.0, 88.0), (3.0, 91.0), (2.0, 87.0), (2.0, 92.0), (1.0, 87.0), (1.0, 86.0), (4.0, 80.0), (1.0, 82.0), (4.0, 72.0), (3.0, 91.0), (4.0, 84.0)])
    }

    #[test]
    fn single_course_boundaries() {
        assert!(close(score_to_gpa(100.0).unwrap(), 4.0));
        assert!(close(score_to_gpa(90.0).unwrap(), 4.0));
        assert!((score_to_gpa(89.0).unwrap() - 3.9).abs() < 1e-9);
        assert!((score_to_gpa(80.0).unwrap() - 3.0).abs() < 1e-9);
        assert!((score_to_gpa(79.0).unwrap() - 2.9).abs() < 1e-9);
        assert!((score_to_gpa(70.0).unwrap() - 2.0).abs() < 1e-9);
        assert!((score_to_gpa(60.0).unwrap() - 1.0).abs() < 1e-9);
        assert!(close(score_to_gpa(59.0).unwrap(), 0.0));
        assert!(close(score_to_gpa(0.0).unwrap(), 0.0));
    }

    #[test]
    fn invalid_scores_are_rejected() {
        assert!(score_to_gpa(-1.0).is_err());
        assert!(score_to_gpa(100.5).is_err());
        assert!(score_to_gpa(f64::NAN).is_err());
    }

    #[test]
    fn invalid_credits_and_empty_list_are_rejected() {
        assert!(weighted_gpa(&[]).is_err());
        assert!(weighted_gpa(&courses(&[(0.0, 80.0)])).is_err());
        assert!(weighted_gpa(&courses(&[(-1.0, 80.0)])).is_err());
    }

    #[test]
    fn reproduces_each_official_semester_gpa() {
        assert!(close(round2(weighted_gpa(&sem1()).unwrap()), 2.89));
        assert!(close(round2(weighted_gpa(&sem2()).unwrap()), 3.28));
        assert!(close(round2(weighted_gpa(&sem3()).unwrap()), 3.02));
        assert!(close(round2(weighted_gpa(&sem4()).unwrap()), 3.42));
    }

    #[test]
    fn reproduces_official_total_gpa_3_19() {
        let mut all = sem1();
        all.extend(sem2());
        all.extend(sem3());
        all.extend(sem4());
        assert!(close(round2(weighted_gpa(&all).unwrap()), 3.19));
    }
}
