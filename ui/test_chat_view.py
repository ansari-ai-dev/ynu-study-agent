import unittest

from chat_view import apply_event, user_message


def tool_requested(call_id="c1", name="calculate", args='{"expression": "1+1"}'):
    return {"event": "tool_requested", "step": 1, "id": call_id, "name": name, "arguments": args}


def tool_observed(call_id="c1", name="calculate", content="2", is_error=False):
    return {"event": "tool_observed", "step": 1, "id": call_id, "name": name,
            "content": content, "is_error": is_error, "millis": 7}


class ChatViewTests(unittest.TestCase):
    def test_tool_request_creates_a_pending_collapsible_message(self):
        h = [user_message("hi")]
        apply_event(h, tool_requested())
        self.assertEqual(len(h), 2)
        self.assertEqual(h[1]["metadata"]["status"], "pending")
        self.assertIn("Calling calculate", h[1]["metadata"]["title"])
        self.assertIn('"expression"', h[1]["content"])

    def test_observation_updates_the_same_message_in_place(self):
        h = []
        apply_event(h, tool_requested())
        apply_event(h, tool_observed())
        self.assertEqual(len(h), 1)
        self.assertEqual(h[0]["metadata"]["status"], "done")
        self.assertIn("✅ calculate (7 ms)", h[0]["metadata"]["title"])
        self.assertIn("**Result:**", h[0]["content"])
        self.assertIn("2", h[0]["content"])

    def test_failed_tool_is_marked_and_keeps_the_arguments(self):
        h = []
        apply_event(h, tool_requested(args='{"due": "next Friday"}'))
        apply_event(h, tool_observed(content="ERROR: bad date", is_error=True))
        self.assertIn("failed", h[0]["metadata"]["title"])
        self.assertIn("next Friday", h[0]["content"])
        self.assertIn("ERROR: bad date", h[0]["content"])

    def test_two_parallel_calls_are_matched_by_id(self):
        h = []
        apply_event(h, tool_requested("a", "calculate"))
        apply_event(h, tool_requested("b", "todo_manager", "{}"))
        apply_event(h, tool_observed("b", "todo_manager", "listed"))
        apply_event(h, tool_observed("a", "calculate", "2"))
        self.assertEqual(len(h), 2)
        self.assertTrue(all(m["metadata"]["status"] == "done" for m in h))
        self.assertIn("todo_manager", h[1]["metadata"]["title"])

    def test_broken_arguments_do_not_crash(self):
        h = []
        apply_event(h, tool_requested(args="{not json"))
        self.assertIn("not json", h[0]["content"])

    def test_answer_and_errors(self):
        h = []
        apply_event(h, {"event": "answer", "text": "done"})
        apply_event(h, {"event": "error", "kind": "rejected", "message": "no secrets"})
        apply_event(h, {"event": "error", "kind": "iteration_limit", "message": "x"})
        apply_event(h, {"event": "error", "kind": "unknown_kind", "message": "boom"})
        self.assertEqual(h[0], {"role": "assistant", "content": "done"})
        self.assertIn("Guardrail", h[1]["content"])
        self.assertIn("no secrets", h[1]["content"])
        self.assertIn("too many steps", h[2]["content"])
        self.assertIn("boom", h[3]["content"])

    def test_retry_is_shown_and_silent_events_add_nothing(self):
        h = []
        apply_event(h, {"event": "retry", "attempt": 1, "max_retries": 2, "reason": "HTTP 503"})
        apply_event(h, {"event": "final_step", "step": 2})
        apply_event(h, {"event": "reset_done"})
        self.assertEqual(len(h), 1)
        self.assertIn("retrying (1/2)", h[0]["metadata"]["title"])


if __name__ == "__main__":
    unittest.main()
