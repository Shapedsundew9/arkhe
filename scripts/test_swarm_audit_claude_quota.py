#!/usr/bin/env python3
"""Tests for the Claude adapter's quota evidence (scripts/swarm_audit/adapters/claude_quota.py)."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit.adapters import claude_quota as cq  # noqa: E402
from swarm_audit.common import idle_split  # noqa: E402
from watchdog import quota_history  # noqa: E402

R1, R2 = 20_000.0, 38_000.0  # two consecutive 5-hour resets
WEEK = 500_000.0


def row(ts: float, five: float | None, seven: float, reset: float = R1) -> dict[str, Any]:
    out: dict[str, Any] = {"ts": ts, "seven_day": {"used": seven, "resets_at": WEEK}}
    if five is not None:
        out["five_hour"] = {"used": five, "resets_at": reset}
    return out


class LiveRowsTest(unittest.TestCase):
    def kept(self, rows: list[dict[str, Any]]) -> list[float]:
        return [r["ts"] for r in cq.live_rows(rows)]

    def test_readings_reposted_by_an_idle_session_are_dropped(self) -> None:
        # Run 92cd0118: 68% at 18:54, a stale 24% at 19:06:12, 71% at 19:06:46.
        self.assertEqual(self.kept([row(1, 24, 13), row(2, 68, 18), row(3, 24, 13), row(4, 71, 19)]), [1, 2, 4])

    def test_a_stale_row_of_an_older_window_is_dropped_after_the_reset(self) -> None:
        self.assertEqual(self.kept([row(1, 72, 19), row(2, 0, 19, R2), row(3, 72, 19), row(4, 4, 19, R2)]), [1, 2, 4])

    def test_rounding_jitter_and_reset_drift_are_kept(self) -> None:
        self.assertEqual(self.kept([row(1, 9, 20), row(2, 8, 20), row(3, 9, 20, R1 + 60)]), [1, 2, 3])

    def test_a_weekly_counter_that_falls_by_itself_is_live(self) -> None:
        # 2026-12-25: the weekly figure went from 73% to 0% with an unchanged reset time.
        self.assertEqual(self.kept([row(1, 42, 73), row(2, 2, 0, R2), row(3, 5, 1, R2)]), [1, 2, 3])

    def test_without_a_five_hour_window_the_weekly_figure_decides(self) -> None:
        after = R1 + 1  # the 5-hour window has ended
        self.assertEqual(self.kept([row(1, 72, 19), row(after, None, 13), row(after + 1, None, 19)]), [1, after + 1])

    def test_a_weekly_only_row_inside_a_running_window_is_stale(self) -> None:
        # 2026-12-25 02:19: an idle session posted 60% weekly after the figure had been reset to 0%.
        self.assertEqual(self.kept([row(1, 2, 0), row(2, None, 60), row(3, 5, 1)]), [1, 3])

    def test_weekly_ratio_skips_windows_that_whole_points_would_decide(self) -> None:
        rows = [row(1, 0, 10), row(2, 72, 19), row(3, 0, 19, R2), row(4, 6, 20, R2)]
        self.assertEqual(quota_history.weekly_ratio(rows), {"windows": 1, "pooled": 7.8, "median": 8.0, "min": 8.0, "max": 8.0})
        self.assertIsNone(quota_history.weekly_ratio(rows[2:]))

    def test_input_order_does_not_matter(self) -> None:
        self.assertEqual(self.kept([row(3, 30, 5), row(1, 10, 4), row(2, 20, 4)]), [1, 2, 3])


class PointsUsedTest(unittest.TestCase):
    def test_points_add_up_across_a_reset(self) -> None:
        rows = [row(1, 24, 13), row(2, 72, 19), row(3, 0, 19, R2), row(4, 23, 22, R2)]
        self.assertEqual(cq.points_used(rows, "five_hour"), (48 + 23, True))
        self.assertEqual(cq.points_used(rows, "seven_day"), (9, False))

    def test_jitter_is_not_counted_twice(self) -> None:
        rows = [row(1, 8, 20), row(2, 9, 20), row(3, 8, 20), row(4, 9, 20)]
        self.assertEqual(cq.points_used(rows, "five_hour"), (1, False))


class QuotaDirTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.qdir = Path(tmp.name)

    def history(self, *rows: dict[str, Any]) -> None:
        (self.qdir / "quota_history.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")

    def test_window_reports_live_use_and_the_stale_count(self) -> None:
        self.history(row(100, 52, 6), row(500, 73, 9), row(600, 51, 6), row(900, 80, 10), row(950, 51, 6))
        q = cq.quota_window(self.qdir, 100, 800)
        assert q is not None
        self.assertEqual((q["samples"], q["stale_dropped"], q["max_gap_secs"]), (3, 1, 400))
        self.assertEqual(q["five_hour"], {"start_used": 52, "end_used": 80, "delta": 28, "reset_crossed": False})
        self.assertEqual(q["seven_day"]["delta"], 4)
        self.assertIsNone(cq.quota_window(self.qdir, 100, 2000))

    def test_rates_prefer_the_live_calibration(self) -> None:
        priors, none = cq.quota_rates(self.qdir)
        self.assertEqual(none, [])
        (self.qdir / "state.json").write_text(json.dumps({"calibration": {
            "latest": {"opus": "claude-opus-5-6"},
            "models": {"claude-opus-5-6|medium": {"n": 9, "pts_per_mwtok": priors["opus"] + 1}}}}), encoding="utf-8")
        rates, calibrated = cq.quota_rates(self.qdir)
        self.assertEqual((rates["opus"], rates["sonnet"], calibrated), (priors["opus"] + 1, priors["sonnet"], ["opus"]))

    @staticmethod
    def event(ts: float, name: str = "Bash", cmd: str = "", text: str = "", error: bool = False) -> dict[str, Any]:
        return {"ts": ts, "name": name, "input": {"command": cmd}, "text": text, "error": error}

    def test_a_quota_timer_pauses_until_the_reset_margin(self) -> None:
        self.history(row(10, 72, 19), row(15, 24, 13, R1 - 5000))  # the second row is another session's
        wait = self.event(1000, cmd="python3 scripts/claude_watchdog.py quota --role senior-scientist --wait")
        self.assertEqual(cq.quota_pauses([wait], self.qdir), [(1000, R1 + 180)])
        self.assertEqual(cq.quota_pauses([wait], None), [])
        looked = self.event(1000, cmd="python3 scripts/claude_watchdog.py quota --help; echo --wait")
        self.assertEqual(cq.quota_pauses([looked], self.qdir), [])

    def test_a_pause_verdict_carries_its_own_resume_time(self) -> None:
        at = datetime(2026, 12, 26, 12, 53, tzinfo=timezone.utc).timestamp()
        said = self.event(at - 900, text="STATUS QUOTA_PAUSE 5h=21% left reason=x resume_at=2026-12-26T12:53Z")
        self.assertEqual(cq.quota_pauses([said], self.qdir), [(at - 900, at)])

    def test_the_next_dispatch_ends_a_pause_but_a_denied_one_does_not(self) -> None:
        self.history(row(10, 72, 19))
        wait = self.event(1000, cmd="python3 scripts/claude_watchdog.py quota --wait")
        denied, ran = self.event(1500, "Agent", error=True), self.event(2000, "Agent")
        self.assertEqual(cq.quota_pauses([wait, denied, ran], self.qdir), [(1000, 2000)])


class IdleSplitTest(unittest.TestCase):
    def test_gaps_split_into_agents_quota_and_idle(self) -> None:
        # Gap 0-1000: an agent runs to 300, a pause covers 200-700, and 700-1000 is free. The 50 s gap is ignored.
        self.assertEqual(idle_split([0, 1000, 1050], [(0, 300)], [(200, 600), (500, 700)], 60), (300, 400, 300))


if __name__ == "__main__":
    unittest.main()
