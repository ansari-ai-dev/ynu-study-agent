"""Turns agent events into chat messages for Gradio. Pure Python, no Gradio import,
so it can be unit-tested without a browser.

Each tool call becomes a collapsible "thought" bubble (Gradio shows a message with
`metadata={"title": ...}` as a collapsible box). It first appears as PENDING when the model
asks for the tool, and is updated in place when the tool result arrives.
"""

import json

FRIENDLY_ERRORS = {
    "rejected": "🛡️ **Guardrail:** {message}",
    "iteration_limit": "⚠️ The agent stopped because it needed too many steps. Please try a simpler request.",
    "api": "⚠️ The language model service returned an error: {message}",
    "network": "⚠️ Could not reach the language model service: {message}",
    "timeout": "⏱️ {message}",
    "process": "⚠️ {message}",
}


def _code(text: str, lang: str = "text") -> str:
    return f"```{lang}\n{text}\n```"


def _pretty_arguments(raw: str) -> str:
    try:
        return _code(json.dumps(json.loads(raw), indent=2, ensure_ascii=False), "json")
    except (ValueError, TypeError):
        return _code(str(raw))


def user_message(text: str) -> dict:
    return {"role": "user", "content": text}


def _find_tool_message(history: list, call_id: str):
    for i in range(len(history) - 1, -1, -1):
        meta = history[i].get("metadata") or {}
        if meta.get("id") == call_id:
            return i
    return None


def apply_event(history: list, event: dict) -> None:
    """Changes `history` (a list of Gradio message dicts) according to one agent event."""
    kind = event.get("event")

    if kind == "tool_requested":
        history.append({
            "role": "assistant",
            "content": _pretty_arguments(event.get("arguments", "")),
            "metadata": {"title": f"🛠️ Calling {event['name']}", "id": event["id"], "status": "pending"},
        })

    elif kind == "tool_observed":
        failed = bool(event.get("is_error"))
        title = (f"⚠️ {event['name']} failed ({event['millis']} ms) - the model will read the error and retry"
                 if failed else f"✅ {event['name']} ({event['millis']} ms)")
        message = {
            "role": "assistant",
            "content": _code(event.get("content", "")),
            "metadata": {"title": title, "id": event["id"], "status": "done"},
        }
        index = _find_tool_message(history, event["id"])
        if index is None:
            history.append(message)
        else:
            # keep what the model sent, add what the tool answered
            message["content"] = history[index]["content"] + "\n\n**Result:**\n" + message["content"]
            history[index] = message

    elif kind == "retry":
        history.append({
            "role": "assistant",
            "content": _code(event.get("reason", "")),
            "metadata": {"title": f"⏳ Temporary error, retrying ({event['attempt']}/{event['max_retries']})",
                         "status": "done"},
        })

    elif kind == "answer":
        history.append({"role": "assistant", "content": event.get("text", "")})

    elif kind == "error":
        template = FRIENDLY_ERRORS.get(event.get("kind"), "⚠️ {message}")
        history.append({"role": "assistant", "content": template.format(message=event.get("message", ""))})
    # "final_step", "ready" and "reset_done" need no chat message
