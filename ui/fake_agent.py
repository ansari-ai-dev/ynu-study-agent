"""A tiny stand-in for the Rust agent that speaks the same JSON-lines protocol.
Used ONLY for testing the web page without API cost (`python app.py --fake`) and in unit tests.
It contains no real agent logic."""

import json
import sys
import time

# The protocol is always UTF-8. On Windows the default console code page is different, which
# garbles Chinese text, so the streams are set to UTF-8 explicitly.
sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")


def out(obj):
    print(json.dumps(obj), flush=True)


def tool(step, call_id, name, args, result, is_error=False):
    out({"event": "tool_requested", "step": step, "id": call_id, "name": name, "arguments": json.dumps(args)})
    time.sleep(0.05)
    out({"event": "tool_observed", "step": step, "id": call_id, "name": name,
         "content": result, "is_error": is_error, "millis": 12})


out({"event": "ready", "model": "fake-model", "tools": ["calculate", "todo_manager"], "memory_facts": 1})
for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    try:
        req = json.loads(raw)
    except ValueError:
        out({"event": "error", "kind": "protocol", "message": "invalid request line"})
        continue
    if req.get("type") == "reset":
        out({"event": "reset_done"})
        continue
    text = req.get("text", "")
    low = text.lower()
    if ".env" in low:
        out({"event": "error", "kind": "rejected", "message": "I cannot share or discuss my credentials."})
    elif "crash" in low:
        sys.exit(3)
    elif "slow" in low:
        time.sleep(5)
        out({"event": "answer", "text": "too late"})
    elif "retry" in low:
        tool(1, "c1", "todo_manager", {"action": "add", "title": "x", "due": "next Friday"},
             "ERROR: `due` must be written as YYYY-MM-DD", True)
        tool(2, "c2", "todo_manager", {"action": "add", "title": "x", "due": "2027-01-15"}, "Added #1: x")
        out({"event": "final_step", "step": 3})
        out({"event": "answer", "text": "Added your to-do for **2027-01-15**."})
    elif "calc" in low or "%" in low:
        tool(1, "c1", "calculate", {"expression": "840 * 0.125"}, "105")
        out({"event": "final_step", "step": 2})
        out({"event": "answer", "text": "12.5% of 840 is **105**."})
    else:
        out({"event": "final_step", "step": 1})
        out({"event": "answer", "text": f"(fake agent) You said: {text}"})
