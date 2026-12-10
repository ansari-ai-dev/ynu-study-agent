# Phase 2 Notes - How the Agent Works (read before the defense)

## 1. The files and their one job
| File | Job |
|---|---|
| `agent/message.rs` | The 5 message kinds (`System`, `User`, `Assistant`, `ToolCall`, `ToolResult`) + conversion to/from the API's JSON |
| `agent/react_loop.rs` | The loop: ask model -> run tools -> give results back -> repeat |
| `llm/mod.rs` | `LlmBackend` trait: "give me the model's next messages" (real API or fake) |
| `llm/client.rs` | Real DeepSeek implementation of `LlmBackend` |
| `tools/mod.rs` | `Tool` trait (object safe), `TypedTool` trait (typed `Args`), `Typed<T>` adapter |
| `tools/registry.rs` | Finds a tool by name, parses arguments, applies a timeout |
| `tools/calc.rs` | Calculator with our own recursive-descent parser |
| `tools/gpa_tool.rs` + `gpa.rs` | GPA tool (JSON side) + pure YNU GPA maths |
| `error.rs` | `AgentError` (stops a request) and `ToolError` (becomes an observation) |

## 2. One request, step by step
User: "What is 12.5% of 840?"
1. `run_turn` adds `User(...)` to the history.
2. Model replies with a tool call -> history gets `ToolCall(calculate, {"expression":"840*0.125"})`.
3. Registry parses the JSON text, `Typed` turns it into `CalcArgs`, the parser returns 105.
4. History gets `ToolResult("105")`.
5. Model is asked again, now sees the result, replies with text -> history gets `Assistant("It is 105.")`.
6. No tool call in that reply -> loop ends, text is returned.

## 3. The self-correction moment (required in the demo)
If the model writes `"12.5% of 840"`, the calculator returns
`ERROR: cannot evaluate ...: unexpected character 'o'`. That text goes back as a `ToolResult`
with `is_error = true`. The model reads it and calls the tool again with `840*12.5%`.
The loop never crashes and never "breaks": errors are information for the model.

## 4. What stops the loop
1. A reply with no tool calls (normal end).
2. `max_iterations` model calls without a final answer -> `IterationLimit`.
3. A permanent API error (401 bad key, 400 bad request, 402 no balance) -> returned immediately.
4. Temporary errors (timeout, 429, 5xx) are retried up to 2 more times first.
Tool failures and malformed arguments do NOT stop the loop.

## 5. Why these design choices (defense answers)
- **Why `Box::pin` futures instead of `async fn` in the trait?** `Box<dyn Tool>` needs one fixed
  return type per method; each `async fn` has its own anonymous type, so we box it.
- **Why two traits (`Tool` and `TypedTool`)?** `Tool` is object safe so the registry can hold a
  mixed list. `TypedTool` has an associated type `Args` so each tool's `run` gets a real struct,
  not loose JSON. `Typed<T>` converts one into the other.
- **Why `join_all`?** If the model asks for several independent tools in one reply they run
  concurrently, and the results keep the original order.
- **Why `tokio::time::timeout` around tools?** A hung tool must not freeze the agent.
- **Why does `Config` not derive `Debug`?** So the API key can never be printed by accident.
- **Why a `LlmBackend` trait?** So tests use a scripted fake model: deterministic, free, offline.

## 6. Demo prompts for your week-17 presentation
1. `What is 12.5% of 840?`  (one tool)
2. `My scores: Rust 3 credits 90, Math 5 credits 70, English 2 credits 85. What is my GPA?`  (GPA tool)
3. `If I get 95 in the Rust course instead of 90, how much does my GPA change?`  (several tool calls, uses history)
4. `Say hello in one sentence.`  (no tool - proves the model decides)
Run with `cargo run` (interactive). Save the output for `demo/terminal_logs/`.
