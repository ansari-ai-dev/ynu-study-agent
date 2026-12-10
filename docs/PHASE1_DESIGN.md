# Phase 1 - Design Page (YNU Study Agent)

## 1. What the agent does
The user types a question. The program asks the LLM (DeepSeek). The LLM either answers
directly or asks for a tool. We run the tool, give the result back, and ask again.
We stop when the LLM answers in plain text, or when we hit the iteration limit.
This loop is **ReAct (Reason -> Act -> Observe)** and it is the core of the project.

```
 user --question--> [ Agent loop ] --messages + tool list--> [ DeepSeek API ]
                        ^   |                                     |
                        |   |<---- reply: text  OR  tool_calls ---+
                        |   |
                        |   +-- tool_calls? --> [ Tool registry ] --> tool runs
                        |                              |
                        +---- tool result as a "tool" message <--+
 stop when: plain-text answer, or max_iterations (6), or timeout
```

## 2. Module map (matches the folders already in your repo)
| File | Job | Phase |
|---|---|---|
| `config.rs` | read key / model / limits from `.env` | 1 (done) |
| `error.rs` | one `AgentError` type, `?` everywhere | 1 (done) |
| `llm/types.rs` | JSON shapes of requests and replies (serde) | 1 (done) |
| `llm/client.rs` | send HTTP request, timeout, status check | 1 (done) |
| `tools/gpa.rs` | YNU GPA maths (pure functions + tests) | 1 (done) |
| `agent/message.rs` | 5 message kinds (system, user, assistant, tool call, tool result) | 2 |
| `tools/registry.rs` | `Tool` trait + lookup by name | 2 |
| `agent/react_loop.rs` | the loop | 2 |
| `tools/todo.rs`, `notes.rs`, `calc.rs` | other tools | 2-3 |
| `memory/`, `guardrails.rs` | bonus features | 4 |

## 3. The four tools (what the model will see)
| Tool name | Arguments (JSON) | Returns | Failure the model must handle |
|---|---|---|---|
| `calculate` | `expression: string` | number as text | bad syntax, division by zero |
| `gpa_calculator` | `courses: [{credits, score}]` | per-course GPA + weighted GPA | score outside 0-100, credits <= 0 |
| `todo_manager` | `action: add/list/done`, `title`, `due` (YYYY-MM-DD), `priority` | list or confirmation | wrong date format (our planned demo of self-correction) |
| `note_search` | `query: string` | matching paragraphs + file name | no match |

Tool **descriptions** are read by the model when it chooses, so they are part of the design.

## 4. YNU GPA rule (from the official table)
| Score | GPA |
|---|---|
| 90-100 | 4.0 |
| 60-89 | score / 10 - 5 (85 -> 3.5, 67 -> 1.7, 60 -> 1.0) |
| below 60 | 0 |

Average GPA = sum(GPA x credits) / sum(credits). A failed course still counts its credits.
`tools/gpa.rs` reproduces your official numbers: semesters 2.89 / 3.28 / 3.02 / 3.42 and total 3.19.
The tests store only (credits, score) pairs - no course names.

## 5. Key decisions (write these in your final development doc)
1. **No agent framework.** Only generic crates: tokio, reqwest, serde, serde_json, thiserror, dotenvy.
2. **Thinking mode disabled** (`"thinking": {"type": "disabled"}`). DeepSeek's thinking mode
   is on by default, and with tools it requires passing `reasoning_content` back on every later
   request or the API returns 400. Non-thinking mode is simpler and more predictable for the
   graded loop. (Possible bonus later.)
3. **`arguments` is a string, not an object.** The model sends tool arguments as JSON text that
   may be malformed. Every tool must parse it and turn problems into a readable error.
4. **Errors become observations.** A failing tool does not crash the agent; its error text is
   sent back to the model, which can retry with corrected arguments.
5. **Secrets only in `.env`.** `Config` has no `Debug` derive so the key cannot be printed by accident.

Answer 5: what ends the loop (corrected)

A plain-text reply. The model answers with no tool call. That is the normal ending.
The step limit. After 6 model calls with no final answer, we stop and show a friendly message.
A permanent API error. A wrong key or no balance fails the same way every time, so retrying is pointless.
Temporary errors come first. A timeout, a rate limit or a server error is retried up to 2 more times before we give up.