# Async Rust Primer (for someone who knows threads, Arc and channels)

## Why async at all?
Calling the LLM takes seconds, and the program just waits for the network. With threads you
would block one OS thread per waiting call. With async, a waiting task *gives the CPU back*
and many tasks can wait on a handful of threads. The rubric asks for async, and later we run
independent tool calls at the same time.

## Six ideas
| Idea | Thread world you know | Async world |
|---|---|---|
| A unit of work | `thread::spawn(closure)` | `tokio::spawn(async { ... })` (a *task*) |
| Something that takes time | blocking call | `async fn` returns a **future** (a paused computation) |
| Wait for it | `join()` / blocking | `.await` - pauses this task, lets others run |
| Who runs it | the OS | the **tokio runtime** (`#[tokio::main]` starts it) |
| Shared data | `Arc<Mutex<T>>` | same `Arc`, but `tokio::sync::Mutex` if you hold it across `.await` |
| Channels | `std::sync::mpsc` | `tokio::sync::mpsc` (same idea, awaited) |

Two rules that cover 90% of beginner errors:
1. A future does **nothing** until you `.await` it (or spawn it).
2. `.await` is only allowed inside an `async fn` / `async` block.

## Read our code with this lens (`llm/client.rs`)
```rust
pub async fn chat_raw(&self, ...) -> Result<String, AgentError> {   // async fn -> returns a future
    let response = self.http.post(url).bearer_auth(..).json(&body)
        .send()          // builds the request; still just a future
        .await?;         // pause here until headers arrive; `?` returns the error early
    let text = response.text().await?;   // pause again until the body arrives
    ...
}
```
`#[tokio::main] async fn main()` in `main.rs` creates the runtime and runs `run().await`.

## Coming in Phase 2 (just so the names are familiar)
- `futures::future::join_all` or `tokio::join!`: run several tool calls **concurrently**.
- `tokio::time::timeout(dur, fut)`: cancel a future that takes too long.
- `async` in a trait method: we will box the future so `Box<dyn Tool>` works.

## Your homework (5 lines, in your own words)
Write 5 lines answering: (1) what does the agent loop do, step by step? (2) why is
`tool_calls[].function.arguments` a *string*? (3) what does `.await` do?
(4) why do we reuse one `reqwest::Client`? (5) what ends the loop?
These are exactly the questions the teacher can ask in the defense.
