# Phase 3 Notes - To-do Tool and Note Search

## New files
| File | Job |
|---|---|
| `tools/todo.rs` | To-do list saved in `data/todos.json`. Actions: add, list, done, remove |
| `tools/notes.rs` | Searches your `.md` notes: split into paragraphs, score by keyword matches |
| `agent/react_loop.rs` | System prompt now contains **today's date** (the model cannot know it) |
| `config.rs` | Two new optional settings: `TODO_FILE`, `NOTES_DIR` (defaults are fine) |

## Design points you must be able to explain
1. **`apply` is separate from file I/O.** All rules live in a pure function, so tests need no files.
2. **Why a `tokio::sync::Mutex` in `TodoTool`?** The model can request two todo calls in one reply and
   `join_all` runs them at the same time. Without the lock both read the file, and the second save erases the
   first change. There is a test for exactly this (`concurrent_adds_do_not_lose_updates`).
3. **Why write a temp file and rename it?** A crash in the middle of writing can never leave a half-written list.
4. **Why is `due` a text field in the arguments?** If a date is wrong, we can reply "use YYYY-MM-DD, for example
   2026-12-21" instead of a raw parser error. That message is what lets the model fix itself.
5. **Why is `Action` an enum?** Any word outside add/list/done/remove fails at deserialization, and the
   model is shown the schema. Invalid states cannot even be represented.
6. **Notes search is deliberately simple** (keyword score) - state this honestly in the Limitations section.

## Write your own notes (this is YOUR work - the teacher grades it as yours)
Create three files in `study_agent/data/notes/`: `ownership.md`, `traits.md`, `threads.md`.
Use your lecture slides, but write the sentences in your own words. Each file: 6-10 lines, like this shape:

    # Ownership
    ## The rules
    (2-3 sentences: who owns a value, what happens when the owner leaves scope)
    ## Borrowing
    (2-3 sentences: shared vs mutable references)
    ## My example
    (one small example you understood, described in words)

Use `## headings`; the search reports the nearest heading with each result.

## Demo prompts (type them in `cargo run`)
1. `Add a to-do called Submit report with the due date written exactly as "next Friday"`
   -> expect `ERROR: ... YYYY-MM-DD ...` then a corrected second call. **This is your error-recovery log.**
2. `Show my to-do list.`
3. `My scores: Rust 3 credits 90, Math 5 credits 70, English 2 credits 85. Calculate my GPA, then add a to-do to improve my weakest course, due in one week.`
   -> gpa_calculator THEN todo_manager in one task (rubric: two tool types chained).
4. `What do my notes say about ownership?`
5. `exit`, run `cargo run` again, type `Show my to-do list.` -> items are still there (persistence).
