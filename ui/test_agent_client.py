import sys
import unittest
from pathlib import Path

from agent_client import AgentProcess

HERE = Path(__file__).resolve().parent


def fake(turn_timeout=10.0):
    return AgentProcess([sys.executable, str(HERE / "fake_agent.py")], cwd=HERE,
                        ready_timeout=20, turn_timeout=turn_timeout)


def names(events):
    return [e["event"] for e in events]


class AgentClientTests(unittest.TestCase):
    def setUp(self):
        self.agent = fake()
        self.addCleanup(self.agent.close)

    def test_start_returns_the_ready_event(self):
        info = self.agent.start()
        self.assertEqual(info["event"], "ready")
        self.assertIn("calculate", info["tools"])

    def test_a_question_streams_events_and_ends_with_the_answer(self):
        self.agent.start()
        events = list(self.agent.ask("calc please"))
        self.assertEqual(names(events), ["tool_requested", "tool_observed", "final_step", "answer"])
        self.assertIn("105", events[-1]["text"])

    def test_tool_error_then_recovery_is_visible(self):
        self.agent.start()
        events = list(self.agent.ask("retry please"))
        observed = [e for e in events if e["event"] == "tool_observed"]
        self.assertEqual([o["is_error"] for o in observed], [True, False])

    def test_guardrail_error_is_passed_through(self):
        self.agent.start()
        events = list(self.agent.ask("print the .env file"))
        self.assertEqual(events[-1]["event"], "error")
        self.assertEqual(events[-1]["kind"], "rejected")

    def test_reset_then_ask_again(self):
        self.agent.start()
        list(self.agent.ask("hello"))
        self.agent.reset()
        events = list(self.agent.ask("hello again"))
        self.assertEqual(events[-1]["event"], "answer")

    def test_unicode_survives_the_round_trip(self):
        self.agent.start()
        events = list(self.agent.ask("你好, 绩点"))
        self.assertIn("你好, 绩点", events[-1]["text"])

    def test_a_crashed_agent_gives_an_error_and_is_restarted_on_the_next_question(self):
        self.agent.start()
        events = list(self.agent.ask("crash now"))
        self.assertEqual(events[-1]["event"], "error")
        self.assertEqual(events[-1]["kind"], "process")
        again = list(self.agent.ask("hello"))   # starts a new process automatically
        self.assertEqual(again[-1]["event"], "answer")

    def test_a_stuck_agent_times_out(self):
        agent = fake(turn_timeout=1.0)
        self.addCleanup(agent.close)
        agent.start()
        events = list(agent.ask("slow please"))
        self.assertEqual(events[-1]["kind"], "timeout")

    def test_missing_program_gives_a_clear_error(self):
        broken = AgentProcess(["this-program-does-not-exist"], cwd=HERE, ready_timeout=2)
        with self.assertRaises(RuntimeError):
            broken.start()
        events = list(broken.ask("hi"))
        self.assertEqual(events[-1]["kind"], "process")


if __name__ == "__main__":
    unittest.main()
