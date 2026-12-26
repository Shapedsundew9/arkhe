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
from unittest import mock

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
        # .claude/settings.json exports BASH_MAX_TIMEOUT_MS into Claude Code sessions; isolate tests from it.
        self._saved_max = os.environ.pop("BASH_MAX_TIMEOUT_MS", None)
        self._saved_floor = os.environ.pop("ARKHE_QUOTA_FLOOR_PCT", None)

    def tearDown(self) -> None:
        if self._saved_max is not None:
            os.environ["BASH_MAX_TIMEOUT_MS"] = self._saved_max
        if self._saved_floor is not None:
            os.environ["ARKHE_QUOTA_FLOOR_PCT"] = self._saved_floor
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

    def test_hard_five_minute_ttl_uses_one_tier_on_the_slowest_recent_run(self) -> None:
        cfg, _ = cw.config_for({"name": "arkhe-claude-worker", "role": "implementation-worker", "ttl": "5m"}, self.root)
        key = cw.duration_key("cd /x && cargo test --release --out /tmp/a.json 2>&1 | tail -20")
        self.assertEqual(key, "cmd:cargo test --release")
        cases = (([200.0], "green"), ([100.0, 95.0, 5.0], "green"), ([220.0], "red"), ([5.0, 10.0, 230.0], "red"))
        for recent, tier in cases:
            with self.subTest(recent=recent):
                got = cw.classify_cmd("cargo test --release", {key: {"recent": recent}}, cfg, tail_max=True)[0]
                self.assertEqual(got, tier)
        self.assertEqual(cfg.amber_cmd_runtime_secs, cfg.slow_cmd_runtime_secs)

    def test_soft_or_one_hour_cache_tiers_need_two_slow_runs(self) -> None:
        cfg, _ = cw.config_for({"name": "arkhe-claude-worker", "role": "implementation-worker", "ttl": "1h"}, self.root)
        key = cw.duration_key("cargo test --release")
        for recent, tier in (([200.0], "green"), ([200.0, 10.0], "green"), ([200.0, 190.0], "red"), ([130.0, 125.0, 5.0], "amber")):
            with self.subTest(recent=recent):
                self.assertEqual(cw.classify_cmd("cargo test --release", {key: {"recent": recent}}, cfg)[0], tier)
        self.assertEqual(cw.classify_cmd("cargo test --release foo", {key: {"recent": [200.0, 200.0]}}, cfg)[0], "green")

    def test_worker_role_requests_one_hour_cache_and_is_never_gated(self) -> None:
        inst = {"name": "arkhe-claude-worker", "role": "implementation-worker"}
        self.assertEqual(cw.effective_ttl(inst), "1h")
        _, bounds = cw.config_for(inst, self.root)
        self.assertEqual(bounds["max_ctx"], 305000)
        self.row(self.sub, 150_000, ttl="1h")
        self.hook("PostToolUse", "e1", tool="Edit", tool_input={"file_path": str(self.root / "src/lib.rs")})
        out = self.hook("PreToolUse", "t1", cmd=RETAINED)["hookSpecificOutput"]
        self.assertNotIn("permissionDecision", out)
        self.assertEqual(out["updatedInput"]["timeout"], 600_000)

    def test_price_step_alerts_once_at_the_profile_cap(self) -> None:
        self.row(self.main, 96_000, ttl="1h", model="claude-haiku-5-5")
        self.hook("PostToolUse", "p1", tool="Read", agent=None, name="arkhe-claude-coordinator", tool_input={"file_path": "x"})
        self.hook("PostToolUse", "p2", tool="Read", agent=None, name="arkhe-claude-coordinator", tool_input={"file_path": "y"})
        self.assertEqual(self.alerts().count("[W9_PRICE_STEP]"), 1)

    def precompact_state(self) -> object:
        return self.state()["agents"]["a1"].get("halted")

    def test_precompact_below_the_ceiling_blocks_without_halting_every_time(self) -> None:
        self.row(self.sub, 215_000, ttl="1h")
        for tid in ("c1", "c2"):  # the second lands inside the dedupe window and must still block
            out = self.hook("PreCompact", tid, trigger="auto")
            self.assertEqual(out["decision"], "block")
            self.assertIn("305,000 ceiling", out["reason"])
        self.assertFalse(self.precompact_state())
        self.assertNotIn("[W9_COMPACT]", self.alerts())

    def test_precompact_at_the_ceiling_or_unknown_context_halts(self) -> None:
        for label, ctx in (("at ceiling", 304_995), ("unknown context", 0)):
            with self.subTest(label):
                self.tearDown()
                self.setUp()
                if ctx:
                    self.row(self.sub, ctx, ttl="1h")  # plus 5 uncached tokens: exactly 305K
                self.assertIn("Arkhe compaction", self.hook("PreCompact", "c1", trigger="auto"))
                self.assertEqual(self.precompact_state()["mode"], "checkpoint")
                self.assertEqual(self.alerts().count("[W9_COMPACT]"), 1)

    def test_manual_and_coordinator_compaction_are_never_blocked(self) -> None:
        self.row(self.sub, 100_000, ttl="1h")
        self.assertIn("Arkhe compaction", self.hook("PreCompact", "c1", trigger="manual"))
        self.row(self.main, 50_000, ttl="1h", model="claude-haiku-5-5")
        out = self.hook("PreCompact", "c2", agent=None, name="arkhe-claude-coordinator", trigger="auto")
        self.assertIn("Arkhe coordinator compaction", out)

    def test_coordinator_eoq_alert_leaves_room_to_hand_over_before_the_price_step(self) -> None:
        for ctx, tid in ((84_000, "p1"), (86_000, "p2")):
            self.row(self.main, ctx, ttl="1h", model="claude-haiku-5-5")
            self.hook("PostToolUse", tid, tool="Read", agent=None, name="arkhe-claude-coordinator",
                      tool_input={"file_path": tid})
            self.assertEqual(self.alerts().count("[W9_EOQ]"), int(ctx >= 85_000))
        self.assertIn("refresh the Resume Checkpoint", self.alerts())
        self.assertIn("stop dispatching", self.alerts())
        self.assertNotIn("[W9_PRICE_STEP]", self.alerts())

    def test_worker_eoq_alert_does_not_ask_it_to_stop_dispatching(self) -> None:
        self.row(self.sub, 231_000, ttl="1h")
        self.hook("PostToolUse", "p1", tool="Read", tool_input={"file_path": "x"})
        self.assertIn("hand off at the next clean commit", self.alerts())
        self.assertNotIn("stop dispatching", self.alerts())

    def test_quota_burn_prices_cache_reads_by_each_calls_model(self) -> None:
        self.row(self.sub, 0, cr=100_000, model="claude-sonnet-5-6")
        self.row(self.sub, 0, cr=100_000, model="claude-haiku-5-5")
        self.hook("PostToolUse", "p1", tool="Read", tool_input={"file_path": "x"})
        burn = self.state()["wtok_since_quota"]
        other = 5 + 5 * 100  # uncached input and output of one row
        self.assertEqual(burn["sonnet"], other + 5_000)
        self.assertEqual(burn["haiku"], other + 10_000)

    def test_statusline_derives_auto_compact_window_and_flags_a_low_one(self) -> None:
        payload = {"model": {"id": "claude-opus-5-5"}, "context_window": {
            "context_window_size": 1_000_000, "used_percentage": 50,
            "current_usage": {"input_tokens": 5, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 99_000}}}
        cw.record_statusline(payload, self.sdir, NOW)
        self.assertEqual(self.state()["context_window"]["auto_compact_window"], 200_000)
        self.assertIn("[W9_COMPACT_WINDOW]", self.alerts())
        payload["context_window"]["used_percentage"] = 25
        cw.record_statusline(payload, self.sdir, NOW + 1)
        self.assertEqual(self.alerts().count("[W9_COMPACT_WINDOW]"), 1)

    def test_repeated_identical_failures_halt_the_worker_via_additional_context_and_pre_tool_deny(self) -> None:
        self.row(self.sub, 30_000)
        error = "Exit code 101\ntest foo::bar ... FAILED\nfailures:\n    foo::bar\ntest result: FAILED. 0 passed; 1 failed"
        outs = []
        for i in range(3):
            self.hook("PostToolUse", f"e{i}", tool="Edit", tool_input={"file_path": "src/lib.rs"})
            outs.append(self.hook("PostToolUseFailure", f"f{i}", cmd="cargo test foo", error=error, duration_ms=5000))
        # PostToolUseFailure must deliver halt via hookSpecificOutput.additionalContext (not bare decision="block").
        self.assertNotIn("decision", outs[-1])
        spec = outs[-1]["hookSpecificOutput"]
        self.assertEqual(spec["hookEventName"], "PostToolUseFailure")
        self.assertIn("[W2_GRIND]", spec["additionalContext"])
        # Subsequent Edit on src/ and Bash test calls are deterministically denied; scratch Write and git status pass.
        edit_deny = self.hook("PreToolUse", "e_after", tool="Edit", tool_input={"file_path": "src/lib.rs"})
        self.assertEqual(edit_deny["hookSpecificOutput"]["permissionDecision"], "deny")
        bash_deny = self.hook("PreToolUse", "b_after", cmd="cargo test foo")
        self.assertEqual(bash_deny["hookSpecificOutput"]["permissionDecision"], "deny")
        self.assertEqual(self.hook("PreToolUse", "g_after", cmd="git status"), "")
        self.assertEqual(self.hook("PreToolUse", "s_after", tool="Write", tool_input={"file_path": "/tmp/scratch/handoff.md"}), "")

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
        # Opus roles use prior projection 15 pts -> min_pct = 37%; 73% used (27% left) freezes both scientists.
        self.assertEqual(verdict(73, role="chief-scientist"), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(65, role="senior-scientist"), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(60, role="chief-scientist"), "QUOTA_OK")
        self.assertEqual(verdict(78), "QUOTA_PAUSE")
        self.assertEqual(verdict(10, seven=90), "QUOTA_WEEKLY_CAP")
        self.assertEqual(verdict(10, seven=90, seven_reset=NOW + 7200), "QUOTA_PAUSE")
        self.assertEqual(verdict(10, seven=90, seven_reset=NOW - 1), "QUOTA_OK")
        # The cap is 10% of the week, and the spawn margin above it is converted, so 11-22% stays usable.
        self.assertEqual(verdict(10, seven=80), "QUOTA_OK")
        self.assertEqual(verdict(10, seven=80, role="senior-scientist"), "QUOTA_OK")
        self.assertEqual(verdict(10, seven=89), "QUOTA_OK")
        self.assertEqual(verdict(10, seven=89.7), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(10, seven=88.5, role="senior-scientist"), "QUOTA_SPAWN_FREEZE")
        self.assertEqual(verdict(78, seven=80), "QUOTA_PAUSE")  # the 5-hour line has not moved

    def test_user_quota_floor_moves_every_five_hour_line_and_not_the_weekly_cap(self) -> None:
        def verdict(five: float, role: str, seven: float = 20.0) -> str:
            state = cw._init_state({"quota": {
                "ts": NOW, "five_hour": {"used": five, "resets_at": NOW + 3600},
                "seven_day": {"used": seven, "resets_at": NOW + 3 * 86400}}})
            return cw.quota_status(state, NOW, role)["verdict"]

        self.assertEqual(verdict(79, "verifier"), "QUOTA_PAUSE")
        with mock.patch.dict(os.environ, {"ARKHE_QUOTA_FLOOR_PCT": "10"}):
            for role in ("verifier", "implementation-worker", "senior-scientist", "chief-scientist"):
                self.assertEqual(verdict(70, role), "QUOTA_OK", role)
            self.assertEqual(verdict(91, "verifier"), "QUOTA_PAUSE")
            self.assertEqual(verdict(10, "verifier", seven=90), "QUOTA_WEEKLY_CAP")
        for bad in ("", "0", "100", "ten", "-5"):
            with mock.patch.dict(os.environ, {"ARKHE_QUOTA_FLOOR_PCT": bad}):
                self.assertEqual(verdict(79, "verifier"), "QUOTA_PAUSE", bad)

    def test_rate_limit_pauses_until_the_next_reset_and_detects_weekly_cap(self) -> None:
        state = cw._init_state({"quota": {"ts": NOW, "five_hour": {"used": 40, "resets_at": NOW + 600}}})
        self.sdir.mkdir()
        (self.sdir / "state.json").write_text(json.dumps(state))
        self.hook("StopFailure", error="rate_limit")
        state = self.state()
        self.assertEqual(state["rate_limited"]["resume_at"], NOW + 600 + cw.QUOTA_RESUME_MARGIN_SECS)
        self.assertFalse(state["rate_limited"]["weekly_cap"])
        self.assertEqual(cw.quota_status(state, NOW, None)["verdict"], "QUOTA_PAUSE")
        later = NOW + 600 + cw.QUOTA_RESUME_MARGIN_SECS
        self.assertEqual(cw.quota_status(state, later, None)["verdict"], "QUOTA_OK")
        # When 7-day window is exhausted, a 429 must classify as QUOTA_WEEKLY_CAP using the 7-day reset.
        weekly_state = cw._init_state({
            "quota": {
                "ts": NOW,
                "five_hour": {"used": 10, "resets_at": NOW + 600},
                "seven_day": {"used": 99, "resets_at": NOW + 3 * 86400},
            }
        })
        (self.sdir / "state.json").write_text(json.dumps(weekly_state))
        self.hook("StopFailure", error="rate_limit", agent="a2")
        self.assertEqual(cw.quota_status(self.state(), NOW, None)["verdict"], "QUOTA_WEEKLY_CAP")
        self.assertEqual(self.state()["rate_limited"]["resume_at"], NOW + 3 * 86400 + cw.QUOTA_RESUME_MARGIN_SECS)

    def test_statusline_unchanged_redraw_preserves_wtok_burn_and_calibrates_on_change(self) -> None:
        first = {"rate_limits": {"five_hour": {"used_percentage": 40, "resets_at": NOW + 3600},
                                 "seven_day": {"used_percentage": 10, "resets_at": NOW + 4 * 86400}},
                 "context_window": {"total_input_tokens": 999_999,
                                    "current_usage": {"input_tokens": 1000, "cache_creation_input_tokens": 2000, "cache_read_input_tokens": 47000}}}
        line = cw.record_statusline(first, self.sdir, NOW)
        self.assertIn("ctx 50K", line)
        # Simulate subagent burning 1M weighted sonnet tokens (8 pts prior) while UI redraws with unchanged rate_limits.
        with cw.locked_state(self.sdir, NOW + 30) as st:
            st["wtok_since_quota"]["sonnet"] = 1_000_000.0
        cw.record_statusline(first, self.sdir, NOW + 60)
        st = self.state()
        self.assertEqual(st["quota"]["ts"], NOW)
        self.assertEqual(st["wtok_since_quota"]["sonnet"], 1_000_000.0)
        q = cw.quota_status(st, NOW + 60, None)
        self.assertEqual(q["windows"]["five_hour"]["est_remaining"], 52.0)
        self.assertLess(q["windows"]["seven_day"]["est_remaining"], 90.0)
        # A genuine change clears wtok_since_quota and updates quota.ts.
        second = {**first, "rate_limits": {"five_hour": {"used_percentage": 48, "resets_at": NOW + 3600},
                                           "seven_day": {"used_percentage": 12, "resets_at": NOW + 4 * 86400}}}
        cw.record_statusline(second, self.sdir, NOW + 120)
        st2 = self.state()
        self.assertEqual(st2["quota"]["ts"], NOW + 120)
        self.assertEqual(st2["wtok_since_quota"], {})

    def test_an_idle_sessions_old_reading_changes_nothing(self) -> None:
        def post(used: float, week: float, at: float, session: str, reset: float = NOW + 3600) -> None:
            cw.record_statusline({"session_id": session, "rate_limits": {
                "five_hour": {"used_percentage": used, "resets_at": reset},
                "seven_day": {"used_percentage": week, "resets_at": NOW + 4 * 86400}}}, self.sdir, at)

        post(24, 13, NOW, "idle-session")
        post(68, 18, NOW + 10, "live-session")
        with cw.locked_state(self.sdir, NOW + 11) as st:
            st["wtok_since_quota"]["sonnet"] = 1_000_000.0
        post(24, 13, NOW + 400, "idle-session")  # past the heartbeat too: no history row either
        st = self.state()
        self.assertEqual((st["quota"]["five_hour"]["used"], st["wtok_since_quota"]["sonnet"]), (68.0, 1_000_000.0))
        rows = [json.loads(x) for x in (self.sdir / "quota_history.jsonl").read_text().splitlines()]
        self.assertEqual([(r["five_hour"]["used"], r["session"]) for r in rows], [(24.0, "idle-ses"), (68.0, "live-ses")])
        post(1, 18, NOW + 3700, "live-session", reset=NOW + 21_600)  # a new window starts low and counts
        self.assertEqual(self.state()["quota"]["five_hour"]["used"], 1.0)

    def test_pre_tool_edit_integrity_w3_w4_w12_and_authorize(self) -> None:
        self.row(self.sub, 30_000)
        g_deny = self.hook("PreToolUse", "g1", tool="Edit", tool_input={"file_path": "tests/golden_traces.rs", "old_string": "a", "new_string": "b"})
        self.assertEqual(g_deny["hookSpecificOutput"]["permissionDecision"], "deny")
        self.assertIn("[W3_GOLDEN]", g_deny["hookSpecificOutput"]["permissionDecisionReason"])
        h_deny = self.hook("PreToolUse", "h1", tool="Edit", tool_input={"file_path": "src/stats.rs", "old_string": "allow_with_flag: false", "new_string": "allow_with_flag: true"})
        self.assertIn("[W3_HOLDOUT]", h_deny["hookSpecificOutput"]["permissionDecisionReason"])
        m_deny = self.hook("PreToolUse", "m1", tool="Edit", tool_input={"file_path": "src/learner.rs", "old_string": "return SproutBlockedMaxNodes;", "new_string": "return Rejected;"})
        self.assertIn("[W4_GUARDRAIL]", m_deny["hookSpecificOutput"]["permissionDecisionReason"])
        b_deny = self.hook("PreToolUse", "b1", tool="Edit", tool_input={"file_path": "docs/size_budgets.json", "old_string": "1400", "new_string": "2000"})
        self.assertIn("[W12_BUDGET]", b_deny["hookSpecificOutput"]["permissionDecisionReason"])
        # Authorizing golden_traces permits the edit.
        with cw.locked_state(self.sdir, NOW) as st:
            st["authorized_tokens"] = ["golden_traces"]
        self.assertEqual(self.hook("PreToolUse", "g2", tool="Edit", tool_input={"file_path": "tests/golden_traces.rs", "old_string": "a", "new_string": "b"}), "")

    def test_w1_model_mismatch_w7_evidence_w8_opus_freeze_and_precompact_checkpoint(self) -> None:
        # Worker running a model it does not register triggers W1_MODEL (opus is its registered opt-in).
        self.row(self.sub, 30_000, model="claude-haiku-4-5")
        self.hook("PostToolUse", "m1", cmd="ls", tool_response={"stdout": ""}, duration_ms=10)
        self.assertIn("[W1_MODEL]", self.alerts())
        # PreCompact at the ceiling locks the worker into checkpoint mode (blocks src/ edit, allows git commit).
        self.row(self.sub, 240_000, model="claude-opus-4-6")
        guide = self.hook("PreCompact", "c1")
        self.assertIn("Arkhe compaction", guide)
        self.assertEqual(self.hook("PreToolUse", "e_cp", tool="Edit", tool_input={"file_path": "src/lib.rs"})["hookSpecificOutput"]["permissionDecision"], "deny")
        self.assertEqual(self.hook("PreToolUse", "git_cp", cmd="git commit -m wip"), "")
        # SubagentStop flags W7_BASELINE and W7_EXCLUDED.
        self.hook("SubagentStop", agent_transcript_path=str(self.sub), last_assistant_message="Requesting S3 authorization; excluded_cases = 2")
        self.assertIn("[W7_BASELINE]", self.alerts())
        self.assertIn("[W7_EXCLUDED]", self.alerts())
        # Running opus scientist at <=30% remaining triggers W8_OPUS_FREEZE and halts subsequent edits.
        sub2 = self.root / "sess" / "subagents" / "agent-a2.jsonl"
        self.row(sub2, 30_000, model="claude-opus-4-6")
        with cw.locked_state(self.sdir, NOW) as st:
            st["quota"] = {"ts": NOW, "five_hour": {"used": 72.0, "resets_at": NOW + 3600}}
        out = self.hook("PostToolUse", "op1", agent="a2", name="arkhe-claude-senior-scientist", cmd="ls", tool_response={"stdout": ""}, duration_ms=10)
        self.assertEqual(out["decision"], "block")
        self.assertIn("[W8_OPUS_FREEZE]", out["reason"])
        self.assertEqual(
            self.hook("PreToolUse", "op2", agent="a2", name="arkhe-claude-senior-scientist", tool="Edit", tool_input={"file_path": "src/lib.rs"})["hookSpecificOutput"]["permissionDecision"],
            "deny",
        )

    def test_bash_max_timeout_env_and_worktree_path_normalization(self) -> None:
        from watchdog.transcript_checks import normalize_read_path

        self.assertEqual(normalize_read_path("/repo/.claude/worktrees/w1/src/lib.rs", Path("/repo")), "src/lib.rs")
        self.row(self.sub, 50_000)
        old = os.environ.get("BASH_MAX_TIMEOUT_MS")
        os.environ["BASH_MAX_TIMEOUT_MS"] = "10800000"
        try:
            out = self.hook("PreToolUse", "r1", cmd=RETAINED)["hookSpecificOutput"]
            self.assertEqual(out["updatedInput"]["timeout"], 10_800_000)
            # Run 71d8078e: the retained-baseline pass outgrew a 1 h cap. Never clamp below 3 h,
            # and never above the watchdog's hard cap.
            self.assertEqual(cw.bash_target_timeout_ms("red"), 10_800_000)
            os.environ["BASH_MAX_TIMEOUT_MS"] = "99999999"
            self.assertEqual(cw.bash_target_timeout_ms("red"), cw.BASH_HARD_CAP_MS)
        finally:
            if old is None:
                os.environ.pop("BASH_MAX_TIMEOUT_MS", None)
            else:
                os.environ["BASH_MAX_TIMEOUT_MS"] = old

    def test_claude_preflight_enforces_budget_and_indexed_head(self) -> None:
        repo = self.root / "repo"
        repo.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "main"], cwd=repo, check=True)
        subprocess.run(["git", "config", "user.email", "t@example.com"], cwd=repo, check=True)
        subprocess.run(["git", "config", "user.name", "Test"], cwd=repo, check=True)
        (repo / ".gitignore").write_text(".codegraph/\n", encoding="utf-8")
        (repo / "README.md").write_text("hi\n", encoding="utf-8")
        subprocess.run(["git", "add", ".gitignore", "README.md"], cwd=repo, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "init"], cwd=repo, check=True)
        (repo / ".codegraph").mkdir()
        (repo / ".codegraph" / "codegraph.db").write_text("", encoding="utf-8")
        env = {**os.environ, "ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}
        script = Path(__file__).resolve().parent / "claude_watchdog.py"
        brief = self.root / "brief_p1.md"
        brief.write_text("requires-auth: none\n", encoding="utf-8")
        # Stamp index and run 3 counted worker spawns -> 4th fails unless --lifecycle w9 or --budget-override.
        self.assertEqual(subprocess.run([sys.executable, str(script), "stamp-index", "--repo", str(repo)], env=env, capture_output=True).returncode, 0)
        for _ in range(3):
            p = subprocess.run([sys.executable, str(script), "preflight", "--role", "implementation-worker", "--subphase", "p1", "--brief", str(brief), "--repo", str(repo)], env=env, capture_output=True, text=True)
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        p4 = subprocess.run([sys.executable, str(script), "preflight", "--role", "implementation-worker", "--subphase", "p1", "--brief", str(brief), "--repo", str(repo)], env=env, capture_output=True, text=True)
        self.assertEqual(p4.returncode, 1)
        self.assertIn("respawn_budget", p4.stdout)
        pw9 = subprocess.run([sys.executable, str(script), "preflight", "--role", "implementation-worker", "--subphase", "p1", "--brief", str(brief), "--lifecycle", "w9", "--repo", str(repo)], env=env, capture_output=True, text=True)
        self.assertEqual(pw9.returncode, 0, pw9.stdout)
        pdr = subprocess.run([sys.executable, str(script), "preflight", "--role", "implementation-worker", "--subphase", "p1", "--brief", str(brief), "--budget-override", "DR #99", "--repo", str(repo)], env=env, capture_output=True, text=True)
        self.assertEqual(pdr.returncode, 0, pdr.stdout)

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
        self.assertEqual(result["roles"], {"verifier|claude-sonnet-4-6|?": {"n": 3, "median_pts": 4.0}})
        self.assertEqual(result["models"], {"claude-sonnet-4-6|?": {"n": 3, "pts_per_mwtok": 2.0}})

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
