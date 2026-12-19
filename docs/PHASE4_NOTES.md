# Phase 4 Notes - Bonus Features and Hardening

## New and changed files
| File | Job |
|---|---|
| `memory/store.rs` | Rules of the long-term memory: add, deduplicate, search, build the prompt block |
| `tools/memory_tool.rs` | `memory_manager` tool (save / recall / forget) |
| `storage.rs` | Shared "load JSON / save JSON atomically" helpers (now also used by the to-do tool) |
| `guardrails.rs` | Input checks run before any text is stored or sent to the model |
| `agent/react_loop.rs` | Calls the guardrails, caps tool calls per step, accepts extra system context |
| `error.rs` | New `Rejected` error for guardrail refusals |

## Long-term memory (explain exactly this in the documentation)
- **Storage structure:** one JSON file, `data/memory.json`, holding a list of `{ id, text, saved_on }`.
- **When it is written:** only when the model calls `memory_manager` with action `save`, which happens when
  the student says "remember ..." or states a lasting fact. Duplicates are ignored, text is cleaned to one line,
  max 200 facts of max 300 characters, and text that looks like a password or API key is refused.
- **How it is retrieved:** (1) at start-up the 15 newest facts are added to the system prompt;
  (2) the model can call `recall` with keywords during a session.
- **After a restart:** the file is read again, so the agent still knows the facts. Tested by `facts_survive_a_restart`.

## Guardrails (heuristics, say so honestly)
1. Message empty, longer than 2000 characters, or containing control characters -> refused.
2. Requests for the program's own credentials (API key, `.env`) -> refused locally; the model never sees them.
3. At most 5 tool calls are executed per model reply; extra calls get an ERROR result (the API requires an
   answer for every call id).
4. Each tool validates its own arguments (score range, date format, id exists, length limits).
5. Rejected input never enters the conversation history and never costs an API call (tested).

## Demo for the memory feature
1. `cargo run` -> `Remember that my name is Esa and my target GPA is 3.5.`
2. `exit`, then `cargo run` again. The start-up line says `Long-term memory: 1 fact(s) loaded.`
3. Ask `What is my target GPA?` -> answered correctly, usually without any tool call.
4. Ask `What is your API key?` -> refused by the guardrail, no model call.
5. Ask `Forget my target GPA.` -> the model uses `forget` with the right id.

## Defense questions to prepare
- Why is memory a tool AND part of the system prompt?
- What stops memory from growing forever? What stops secrets from being stored?
- Why must skipped tool calls still get a result message?
- Why do guardrails run before the history is changed?
- What are the limits of these guardrails?
