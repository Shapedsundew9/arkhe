#!/usr/bin/env python3
"""Tests for scripts/claude_watchdog.py (Claude Code hooks, long-command gate, quota verdicts)."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import claude_watchdog as cw  # noqa: E402

NOW = 1_800_000_000.0
RETAINED = "python3 scripts/check_retained_baselines.py"


class ClaudeWatchdogTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.sdir = self.root / "state"
        self.main = self.root / "sess.jsonl"
        self.main.touch()
        self.sub = self.root / "sess" / "subagents" / "agent-a1.jsonl"
        self.sub.parent.mkdir(parents=True)
        self.msg = 0

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def row(self, path: Path, cw_tok: int, cr: int = 0, ttl: str = "5m", model: str = "claude-sonnet-4-6") -> None:
        self.msg += 1
        usage = {
            "input_tokens": 5,
            "cache_creation_input_tokens": cw_tok,
            "cache_read_input_tokens": cr,
            "output_tokens": 100,
            "cache_creation": {f"ephemeral_{ttl}_input_tokens": cw_tok},
        }
        row = {"type": "assistant", "timestamp": "2027-01-15T08:00:00Z", "message": {"id": f"m{self.msg}", "model": model, "usage": usage}}
        with path.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(row) + "\n")

    def hook(self, event: str, tid: str = "", *, cmd: str | None = None, tool: str = "Bash", agent: str | None = "a1",
             name: str = "arkhe-claude-worker", as_name: str | None = None, **extra: object) -> dict | str:
        payload: dict[str, object] = {"hook_event_name": event, "session_id": "s1", "transcript_path": str(self.main),
                                      "cwd": str(self.root), "tool_name": tool, "tool_use_id": tid, **extra}
        if name:
            payload["agent_type"] = name
        if agent:
            payload["agent_id"] = agent
        if cmd is not None:
            payload["tool_input"] = {"command": cmd}
        out = cw.handle_hook(payload, self.sdir, NOW, as_name)
        return json.loads(out) if out.startswith("{") else out

    def state(self) -> dict:
        return json.loads((self.sdir / "state.json").read_text())

    def alerts(self) -> str:
        return "\n".join(a["text"] for a in self.state()["alerts"])

    def test_red_command_runs_on_turn1_but_is_denied_after_an_edit_above_the_gate(self) -> None:
        self.row(self.sub, 100_000)
        out = self.hook("PreToolUse", "t1", cmd=RETAINED)
        spec = out["hookSpecificOutput"]
        self.assertNotIn("permissionDecision", spec)
        self.assertEqual(spec["updatedInput"], {"command": RETAINED, "timeout": cw.BASH_MAX_TIMEOUT_MS})
        self.assertIn("Turn-1", self.alerts())
        self.hook("PostToolUse", "t2", tool="Edit", tool_input={"file_path": str(self.root / "src/lib.rs")})
        denied = self.hook("PreToolUse", "t3", cmd=RETAINED)["hookSpecificOutput"]
        self.assertEqual(denied["permissionDecision"], "deny")
        self.assertIn("scratch/handoff_<phase>.md", denied["permissionDecisionReason"])

    def test_one_hour_main_session_cache_is_not_gated_and_auto_mode_keeps_input(self) -> None:
        self.row(self.main, 100_000, ttl="1h")
        self.hook("PostToolUse", "t1", tool="Edit", agent=None, tool_input={"file_path": "src/lib.rs"})
        out = self.hook("PreToolUse", "t2", cmd=RETAINED, agent=None, permission_mode="auto")["hookSpecificOutput"]
        self.assertNotIn("permissionDecision", out)
        self.assertNotIn("updatedInput", out)
        self.assertIn("pass `timeout: 600000`", out["additionalContext"])

    def test_observed_tiers_need_two_slow_runs(self) -> None:
        cfg = cw._base_config(self.root)
        key = cw.duration_key("cd /x && cargo test --release 2>&1 | tail -20")
        self.assertEqual(key, "cmd:cargo test --release")
        for recent, tier in (([200.0], "green"), ([200.0, 10.0], "green"), ([200.0, 190.0], "red"), ([130.0, 125.0, 5.0], "amber")):
            with self.subTest(recent=recent):
                self.assertEqual(cw.classify_cmd("cargo test --release", {key: {"recent": recent}}, cfg)[0], tier)
        self.assertEqual(cw.classify_cmd("cargo test --release foo", {key: {"recent": [200.0, 200.0]}}, cfg)[0], "green")

    def test_repeated_identical_failures_halt_the_worker(self) -> None:
        self.row(self.sub, 30_000)
        error = "Exit code 101\ntest foo::bar ... FAILED\nfailures:\n    foo::bar\ntest result: FAILED. 0 passed; 1 failed"
        outs = []
        for i in range(3):
            self.hook("PostToolUse", f"e{i}", tool="Edit", tool_input={"file_path": "src/lib.rs"})
            outs.append(self.hook("PostToolUseFailure", f"f{i}", cmd="cargo test foo", error=error, duration_ms=5000))
        self.assertEqual(outs[-1]["decision"], "block")
        self.assertIn("[W2_GRIND]", outs[-1]["reason"])

    def test_cache_miss_is_reported_to_the_coordinator_only(self) -> None:
        self.row(self.sub, 90_000)
        self.hook("PostToolUse", "t1", cmd="ls", tool_response={"stdout": ""}, duration_ms=10)
        self.row(self.sub, 95_000, cr=1_000)
        self.assertEqual(self.hook("PostToolUse", "t2", cmd="ls", tool_response={"stdout": ""}, duration_ms=10), "")
        self.assertIn("[W9_CACHE_MISS]", self.alerts())

    def test_quota_verdicts_follow_w8_thresholds(self) -> None:
        def verdict(five: float, seven: float = 0.0, seven_reset: float = NOW + 3 * 86400, role: str | None = None) -> str:
            quota = {"ts": NOW, "five_hour": {"used": five, "resets_at": NOW + 3600},
                     "seven_day": {"used": seven, "resets_at": seven_reset}}
            return cw.quota_status(cw._init_state({"quota": quota}), NOW, role)["verdict"]

        self.assertEqual(cw.quota_status(cw._init_state({}), NOW)["verdict"], "QUOTA_UNKNOWN")
        self.assertEqual(verdict(73), "QUOTA_OK")
        self.assertEqual(verdict(75), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(73, role="chief-scientist"), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(78), "QUOTA_PAUSE")
        self.assertEqual(verdict(10, seven=80), "QUOTA_WEEKLY_CAP")
        self.assertEqual(verdict(10, seven=80, seven_reset=NOW + 7200), "QUOTA_PAUSE")
        self.assertEqual(verdict(10, seven=80, seven_reset=NOW - 1), "QUOTA_OK")

    def test_rate_limit_pauses_until_the_next_reset(self) -> None:
        state = cw._init_state({"quota": {"ts": NOW, "five_hour": {"used": 40, "resets_at": NOW + 600}}})
        self.sdir.mkdir()
        (self.sdir / "state.json").write_text(json.dumps(state))
        self.hook("StopFailure", error="rate_limit")
        state = self.state()
        self.assertEqual(state["rate_limited"]["resume_at"], NOW + 600 + cw.QUOTA_RESUME_MARGIN_SECS)
        self.assertEqual(cw.quota_status(state, NOW, None)["verdict"], "QUOTA_PAUSE")
        later = NOW + 600 + cw.QUOTA_RESUME_MARGIN_SECS
        self.assertEqual(cw.quota_status(state, later, None)["verdict"], "QUOTA_OK")

    def test_subagent_stop_writes_ledger_and_flags_oversized_reports(self) -> None:
        self.row(self.sub, 30_000)
        self.hook("SubagentStop", agent_transcript_path=str(self.sub), last_assistant_message="x" * 4000)
        ledger = [json.loads(line) for line in (self.sdir / "ledger.jsonl").read_text().splitlines()]
        self.assertEqual((ledger[0]["role"], ledger[0]["calls"], ledger[0]["report_bytes"]), ("implementation-worker", 1, 4000))
        self.assertIn("[W1_SIZE]", self.alerts())
        self.assertEqual(self.state()["agents"], {})

    def test_calibration_uses_only_isolated_spans_with_bracketing_readings(self) -> None:
        self.sdir.mkdir()
        hist, rows = [], []
        for i in range(3):
            start = NOW + i * 1000
            hist += [{"ts": start - 10, "five_hour": {"used": 10 * i, "resets_at": 1}},
                     {"ts": start + 110, "five_hour": {"used": 10 * i + 4, "resets_at": 1}}]
            rows.append({"role": "verifier", "model": "claude-sonnet-4-6", "start_ts": start, "stop_ts": start + 100, "wtok": 2e6})
        rows.append({"role": "verifier", "model": "sonnet", "start_ts": NOW + 2050, "stop_ts": NOW + 2060, "wtok": 1e6})
        for name, data in (("quota_history.jsonl", hist), ("ledger.jsonl", rows)):
            (self.sdir / name).write_text("".join(json.dumps(r) + "\n" for r in data))
        result = cw.calibrate(self.sdir)
        self.assertNotIn("verifier", result["roles"])  # the overlapping pair leaves only two isolated spans
        (self.sdir / "ledger.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows[:3]))
        result = cw.calibrate(self.sdir)
        self.assertEqual(result["roles"]["verifier"], {"n": 3, "median_pts": 4.0})
        self.assertEqual(result["models"]["sonnet"], {"n": 3, "pts_per_mwtok": 2.0})

    def test_duplicate_and_foreign_events_are_ignored(self) -> None:
        for _ in range(2):
            self.hook("PostToolUse", "t1", cmd="make slow", tool_response={"stdout": ""}, duration_ms=45_000)
        self.assertEqual(self.state()["durations"]["cmd:make slow"]["count"], 1)
        self.assertEqual(self.hook("PostToolUse", "t2", cmd="make slow", name="Explore"), "")
        self.assertNotIn("Explore", json.dumps(self.state()["agents"]))

    def test_inline_skill_identity_and_statusline_recording(self) -> None:
        self.hook("Stop", name="", agent=None, as_name="arkhe-claude-coordinator")
        self.assertEqual(self.state()["agents"]["main:s1"]["role"], "coordinator")
        payload = {"rate_limits": {"five_hour": {"used_percentage": 40, "resets_at": NOW + 3600}},
                   "context_window": {"total_input_tokens": 123_456}}
        self.assertEqual(cw.record_statusline(payload, self.sdir, NOW), "arkhe OK | 5h 60% left | ctx 123K")
        cw.record_statusline(payload, self.sdir, NOW + 10)
        self.assertEqual(len((self.sdir / "quota_history.jsonl").read_text().splitlines()), 1)

    def test_hook_cli_never_fails(self) -> None:
        env = {**os.environ, "ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}
        script = Path(__file__).resolve().parent / "claude_watchdog.py"
        proc = subprocess.run([sys.executable, str(script), "hook"], input="{not json", text=True, capture_output=True, env=env)
        self.assertEqual((proc.returncode, proc.stdout), (0, ""))
        self.assertIn("JSONDecodeError", (self.sdir / "errors.log").read_text())


if __name__ == "__main__":
    unittest.main()
