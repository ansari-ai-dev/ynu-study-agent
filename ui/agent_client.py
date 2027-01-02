"""Talks to the Rust agent running in `--serve` mode.

This file contains NO agent logic. It starts the Rust program, sends it one JSON line per
request and turns the JSON lines it prints back into Python dictionaries. The ReAct loop, the
tools, the memory and the guardrails all live in the Rust program.

Protocol (see study_agent/src/serve.rs):
  send:    {"type": "message", "text": "..."}   or   {"type": "reset"}
  receive: {"event": "ready" | "tool_requested" | "tool_observed" | "retry" | "final_step"
                   | "answer" | "error" | "reset_done", ...}
"""

import json
import queue
import subprocess
import threading
from collections import deque
from typing import Iterator, Optional

TERMINAL_EVENTS = ("answer", "error", "reset_done")


class AgentProcess:
    def __init__(self, command, cwd, ready_timeout=240.0, turn_timeout=300.0):
        self.command = list(command)
        self.cwd = str(cwd)
        self.ready_timeout = ready_timeout   # first start may have to compile the Rust program
        self.turn_timeout = turn_timeout     # longest we wait for one answer
        self.ready_info: dict = {}
        self._proc: Optional[subprocess.Popen] = None
        self._lines: "queue.Queue[Optional[str]]" = queue.Queue()
        self._stderr_tail: deque = deque(maxlen=40)
        self._lock = threading.Lock()        # one conversation turn at a time
        self._ended = False                  # True once the program's output has ended

    # ---------------------------------------------------------------- process handling
    def start(self) -> dict:
        """Starts the Rust program and waits for its `ready` line. Raises RuntimeError on failure."""
        self.close()
        self._lines = queue.Queue()
        self._stderr_tail.clear()
        self._ended = False
        try:
            self._proc = subprocess.Popen(
                self.command,
                cwd=self.cwd,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                errors="replace",
                bufsize=1,
            )
        except OSError as e:
            raise RuntimeError(f"Could not start the agent ({' '.join(self.command)}): {e}") from e
        threading.Thread(target=self._read_stdout, args=(self._proc, self._lines), daemon=True).start()
        threading.Thread(target=self._read_stderr, args=(self._proc,), daemon=True).start()

        event = self._next_event(self.ready_timeout)
        if event is None or event.get("event") != "ready":
            detail = self._stderr_text() or "no error text was printed"
            self.close()
            raise RuntimeError(f"The agent did not become ready. Details: {detail}")
        self.ready_info = event
        return event

    def is_alive(self) -> bool:
        return self._proc is not None and self._proc.poll() is None

    def close(self) -> None:
        proc, self._proc = self._proc, None
        if proc is None:
            return
        try:
            if proc.stdin:
                proc.stdin.close()
            proc.wait(timeout=3)
        except Exception:
            proc.kill()
            proc.wait()
        for pipe in (proc.stdout, proc.stderr):
            try:
                if pipe:
                    pipe.close()
            except Exception:
                pass

    def _read_stdout(self, proc, out_queue) -> None:
        for line in proc.stdout:
            out_queue.put(line)
        out_queue.put(None)  # marks "the program has ended"

    def _read_stderr(self, proc) -> None:
        for line in proc.stderr:
            self._stderr_tail.append(line.rstrip())

    def _stderr_text(self) -> str:
        return " | ".join(x for x in self._stderr_tail if x)

    def _next_event(self, timeout) -> Optional[dict]:
        """Next JSON event, or None if the program ended or nothing arrived in time."""
        while True:
            try:
                line = self._lines.get(timeout=timeout)
            except queue.Empty:
                return None
            if line is None:
                self._ended = True
                return None
            line = line.strip()
            if not line:
                continue
            try:
                return json.loads(line)
            except json.JSONDecodeError:
                continue  # ignore anything that is not a protocol line

    def _send(self, request: dict) -> None:
        assert self._proc and self._proc.stdin
        self._proc.stdin.write(json.dumps(request, ensure_ascii=False) + "\n")
        self._proc.stdin.flush()

    # ---------------------------------------------------------------- public API
    def ask(self, text: str) -> Iterator[dict]:
        """Sends one message and yields every event until the answer (or an error) arrives."""
        with self._lock:
            try:
                if not self.is_alive():
                    self.start()  # the agent died earlier: start it again (conversation starts fresh)
                self._send({"type": "message", "text": text})
            except (RuntimeError, OSError) as e:
                yield {"event": "error", "kind": "process", "message": str(e)}
                return
            yield from self._read_turn()

    def reset(self) -> None:
        """Starts a fresh conversation (long-term memory stays)."""
        with self._lock:
            if not self.is_alive():
                return
            try:
                self._send({"type": "reset"})
                self._next_event(10.0)
            except OSError:
                pass

    def _read_turn(self) -> Iterator[dict]:
        while True:
            event = self._next_event(self.turn_timeout)
            if event is None:
                if self._ended:
                    # the program's output ended: it exited or crashed
                    self.close()
                    detail = self._stderr_text()
                    suffix = f" Details: {detail}" if detail else ""
                    yield {"event": "error", "kind": "process",
                           "message": "The Rust agent stopped unexpectedly." + suffix}
                else:
                    self.close()  # still running but silent: it is stuck, so stop it
                    yield {"event": "error", "kind": "timeout",
                           "message": f"No answer within {int(self.turn_timeout)} seconds. "
                                      "The agent was stopped and will restart on your next message."}
                return
            yield event
            if event.get("event") in TERMINAL_EVENTS:
                return
