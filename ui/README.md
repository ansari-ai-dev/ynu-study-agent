# Gradio page (UI only)

`app.py` is a window on the Rust agent. It starts `cargo run --quiet -- --serve`, sends each
message as one JSON line and draws the events that come back. **No agent logic is written in
Python**: the ReAct loop, the five tools, the long-term memory and the guardrails are all in
`study_agent/` (Rust).

| File | Job |
|---|---|
| `app.py` | The Gradio page: chat box, example questions, "New conversation" button |
| `agent_client.py` | Starts the Rust program, exchanges JSON lines, handles crashes and time-outs |
| `chat_view.py` | Turns agent events into chat messages (collapsible tool steps) |
| `fake_agent.py` | Stand-in that speaks the same protocol, used only for tests and `--fake` |
| `test_*.py` | 17 Python tests (no API key needed) |

## Run
```
pip install -r ui/requirements.txt
python ui/app.py            # real agent: needs study_agent/.env with your DeepSeek key
python ui/app.py --fake     # try the page without Rust or API cost
```
The first start compiles the Rust program and can take a minute. The page opens at
http://127.0.0.1:7860 and is reachable only from your own computer, so nobody else can use
your API balance. Press Ctrl+C in the terminal to stop it.

## Tests
```
cd ui
python -m unittest test_chat_view test_agent_client test_app_smoke -v
```
Tested with Gradio 6.34.0 on Python 3.12. `app.py` also contains a fallback for Gradio 5.
