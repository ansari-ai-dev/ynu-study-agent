# YNU Study Agent

A hand-written ReAct AI agent in Rust (no agent framework). The model is DeepSeek; the loop,
tools, error handling, memory and guardrails are written from scratch.

Student: ANSARI MOHAMMAD ESA (20243120082), Yunnan University - Rust Programming and Practice, Final Project Part A (individual).

## What it can do
| Tool | Purpose |
|---|---|
| `calculate` | Exact arithmetic with its own expression parser |
| `gpa_calculator` | GPA with the official Yunnan University rule |
| `gpa_planner` | What average GPA / score is needed next semester to reach a target cumulative GPA (the YNU rule in reverse) |
| `todo_manager` | To-do list saved in a file (add, list, done, remove) |
| `note_search` | Keyword search in your Markdown course notes |
| `memory_manager` | Long-term memory that survives restarts |

Bonus features: interactive multi-turn mode, long-term memory, input guardrails, tool-call cap,
retry with back-off, 3-tool chained tasks, a Gradio web page (display only; all logic is Rust), and a
scripted `--eval` mode.

## Run it
1. Install Rust from https://rustup.rs (developed with Rust 1.100).
2. Get a DeepSeek API key at https://platform.deepseek.com (API keys page) and top up a few yuan.
3. In the `study_agent` folder copy `.env.example` to `.env` (PowerShell: `copy .env.example .env`)
   and put your key after `DEEPSEEK_API_KEY=`.
4. Start the interactive agent:  `cargo run`
   One question only:           `cargo run -- "What is 12.5% of 840?"`
   Web page (Gradio):           `pip install -r ui/requirements.txt`, then `python ui/app.py` from the project root
5. Run the tests (no internet or key needed):  `cargo test`   (and `python -m unittest` inside `ui/`)
6. Check code quality:                          `cargo clippy --all-targets`
7. Scripted evaluation on the real model (writes a report): `cargo run -- --eval ../docs/EVAL_REPORT.md`

Type `exit` to quit. Always start the program from inside the `study_agent` folder: the data
files (`data/notes`, `data/todos.json`, `data/memory.json`) are found relative to it.

## Example questions
- `What is 12.5% of 840?`
- `My scores: Rust 3 credits 90, Math 5 credits 70, English 2 credits 85. Calculate my GPA, then add a to-do to improve my weakest course, due in one week.`
- `What do my notes say about ownership?`
- `Remember that my target GPA is 3.5.`  (then quit, restart and ask `What is my target GPA?`)

## Folder map
| Path | Content |
|---|---|
| `study_agent/src/agent` | message types and the ReAct loop |
| `study_agent/src/llm` | DeepSeek client and API types |
| `study_agent/src/tools` | `Tool` trait, registry and the six tools |
| `study_agent/src/events.rs`, `serve.rs` | event system and the JSON-lines server used by the web page |
| `study_agent/src/eval.rs` | scripted evaluation on the real model |
| `ui/` | Gradio page (Python, display only) |
| `study_agent/src/memory` | long-term memory rules |
| `study_agent/src/guardrails.rs` | input checks |
| `docs/` | development documentation, notes, demo script |
| `demo/` | real terminal logs and recordings |
