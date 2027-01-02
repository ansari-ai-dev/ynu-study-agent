# Step 3 Notes - GPA Planner and Evaluation Mode

## GPA planner (`tools/planner.rs`)
The YNU rule used in reverse. With current GPA c over d credits, p planned credits and target t:

    required semester GPA = (t * (d + p) - c * d) / p

| Result | Meaning |
|---|---|
| required <= 0 | target already secured (even a failed semester keeps it) |
| 0 < required <= 4.0 | possible; minimum score in every course = (required + 5) * 10, limited to 60..90 |
| required > 4.0 | impossible in one semester; reports the best reachable GPA and how many credits of straight 4.0 are needed in total: d * (t - c) / (4 - t) |

Example (public demo numbers): GPA 3.0 over 60 credits, 20 planned, target 3.2 -> required 3.80 -> at least 88 per course.
Example (impossible): GPA 3.19 over 87.5 credits, 20 planned, target 3.5 -> best reachable 3.34; at least 55 credits of straight 4.0 needed.

Defense points: why a pure function `plan()` separate from the tool; why `Impossible` carries numbers instead of just
"no"; the floating-point tolerance at exactly 4.0; input validation.

## Evaluation mode (`eval.rs`)
`cargo run -- --eval ../docs/EVAL_REPORT.md` runs 12 scripted cases on the REAL model and writes a Markdown report.
- Each case: fresh agent, temporary to-do and memory files (your real data is never touched).
- `check()` is a pure function judging which tools were called and whether key facts are in the answer (lenient on wording).
- The runner itself is tested offline with the scripted fake model.
- Honest limits (write them in the documentation): 12 cases are a smoke test, not proof of correctness; model output
  varies between runs; the report is a snapshot of one run.

## Events (`events.rs`)
`RecordingSink` keeps events in memory; the eval runner uses it to find out which tools were called.
