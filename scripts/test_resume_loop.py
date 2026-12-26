#!/usr/bin/env python3
"""Tests for restarting a run mid-phase (run fd5065d9): one legal next action, the resume note and the quota timer."""

from __future__ import annotations

import os
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_steward_56fd7404 import ResumeChecksTest as _Resume  # noqa: E402
from watchdog import claude_coord as cc  # noqa: E402
from watchdog import verifier_gate as vg  # noqa: E402
from watchdog.quota_wait import quota_wait  # noqa: E402

RESET = 10_000.0


class RestartTest(_Resume):
    def handover(self, name: str, text: str, offset: float) -> None:
        path = self.repo / "scratchpad" / "m6" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        os.utime(path, (self.committed + offset, self.committed + offset))

    def resume(self, *rows: dict, **state: object) -> str:
        return cc.resume_section(self.repo, state={"spawn_history": list(rows), **state})[0]

    def test_an_unverified_merge_gives_one_action_that_the_gate_allows(self) -> None:
        self.handover("brief_p1_verifier.md", "x", 30)
        state = {"pending_verifier": {"head": "abc", "ts": self.committed + 90}}
        text = self.resume(self.row(60), **state)
        action = [ln for ln in text.splitlines() if ln.startswith("RESUME_ACTION")]
        self.assertEqual(len(action), 1)
        self.assertIn("dispatch that verifier now", action[0])
        self.assertIn("scratchpad/m6/brief_p1_verifier.md", text)
        self.assertIsNone(vg.claude_blocker(state, "verifier", self.committed + 100, 60))
        self.assertIsNotNone(vg.claude_blocker(state, "senior-scientist", self.committed + 100, 60))

    def test_a_note_covers_the_dispatches_before_it(self) -> None:
        self.handover("resume_note.md", "next: census record", 120)
        text = self.resume(self.row(60))
        self.assertIn("next: census record", text)
        self.assertNotIn("RESUME_STALE", text)
        self.assertIn("RESUME_ACTION carry on", text)
        self.assertIn("RESUME_STALE", self.resume(self.row(60), self.row(180)))

    def test_a_note_older_than_the_checkpoint_is_ignored(self) -> None:
        self.handover("resume_note.md", "old news", -60)
        self.assertNotIn("RESUME_", self.resume(self.row(-90)))


class QuotaWaitTest(unittest.TestCase):
    def run_wait(self, before: str, after: str = "QUOTA_OK", reset: float | None = RESET) -> tuple[str, float]:
        clock = [0.0]

        def status(now: float) -> dict:
            return {"verdict": after if now >= RESET else before, "windows": {"five_hour": {"resets_at": reset}}}

        def sleep(secs: float) -> None:
            clock[0] += secs

        return quota_wait(status, clock=lambda: clock[0], sleep=sleep), clock[0]

    def test_a_pause_or_freeze_ends_after_the_reset(self) -> None:
        for verdict in ("QUOTA_PAUSE", "QUOTA_SPAWN_FREEZE"):
            line, waited = self.run_wait(verdict)
            self.assertTrue(line.startswith("QUOTA_RESUME"), line)
            self.assertEqual(waited, RESET + 180)

    def test_it_returns_at_once_when_there_is_nothing_to_wait_for(self) -> None:
        cases = {"QUOTA_OK": "QUOTA_RESUME", "QUOTA_WEEKLY_CAP": "QUOTA_WAIT_NONE"}
        for verdict, expected in cases.items():
            line, waited = self.run_wait(verdict)
            self.assertTrue(line.startswith(expected), line)
            self.assertEqual(waited, 0)
        self.assertTrue(self.run_wait("QUOTA_PAUSE", reset=None)[0].startswith("QUOTA_WAIT_NONE"))

    def test_a_pause_that_outlives_the_reset_goes_to_the_user(self) -> None:
        self.assertTrue(self.run_wait("QUOTA_PAUSE", "QUOTA_PAUSE")[0].startswith("QUOTA_WAIT_NONE"))


del _Resume  # run its own tests in their own module only

if __name__ == "__main__":
    unittest.main()
