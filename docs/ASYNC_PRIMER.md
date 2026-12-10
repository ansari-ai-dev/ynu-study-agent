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

Agent loop step-by-step: The loop sends the conversation history and available tools to the DeepSeek API, receives the response, and checks if the model wants to call a tool. If it does, the loop parses the tool arguments, executes the corresponding local Rust function, appends the tool's result back into the message history, and repeats. If the model returns a final text answer instead, the loop ends.

Why tool_calls[].function.arguments is a string: Because the API returns a JSON-encoded string representing the arguments (e.g., "{\"query\":\"rust\"}"), not a pre-parsed object. This allows the model to generate arguments incrementally during streaming and lets the client validate the JSON before deserializing it into a strongly-typed Rust struct. You must explicitly serde_json::from_str it.

What .await does: It suspends the current async task (without blocking the OS thread) until the future completes—such as an HTTP request finishing or a file being read. The Rust runtime can run other tasks in the meantime, and execution resumes at that point once the result is ready.

Why reuse one reqwest::Client: A reqwest::Client holds an internal connection pool and TLS session cache. Creating a new client for every request would force new TCP/TLS handshakes, wasting time and resources. Reusing one client enables HTTP keep-alive and connection reuse across all API calls, which is critical for performance in a loop.

What ends the loop: The loop ends when the model's response contains no tool_calls (i.e., it returns a plain assistant message) or when a safety limit like MAX_ITERATIONS is reached. You must also break on API errors or malformed tool arguments to prevent infinite loops.
