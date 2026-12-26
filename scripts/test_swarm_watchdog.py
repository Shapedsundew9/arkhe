#!/usr/bin/env python3
"""Unit tests for scripts/swarm_watchdog.py covering W1-W9 and quota pause."""

from __future__ import annotations

import contextlib
import io
import json
import sys
import subprocess
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import swarm_watchdog as sw  # noqa: E402
from watchdog import transcript_checks  # noqa: E402


class SwarmWatchdogTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.brain = Path(self.tmp.name) / "brain"
        self.repo = Path(self.tmp.name) / "repo"
        self.repo.mkdir(parents=True)
        self.swarm_id = "coord-0001"
        self.state_file = Path(self.tmp.name) / "state.json"
        self.now = datetime(2026, 11, 25, 22, 40, 0, tzinfo=timezone.utc)

        self._write_members(
            {
                "coordinator": {
                    "conversation_id": self.swarm_id,
                    "role": "coordinator",
                    "applied_model": "gemini-4-neon-xhigh",
                    "phase": "RUNNING",
                    "wake_mode": "mentions",
                    "last_read_seq": 1,
                    "killed": False,
                },
                "monitor": {
                    "conversation_id": "mon-0001",
                    "role": "worker",
                    "applied_model": "gemini-helium-high",
                    "phase": "RUNNING",
                    "wake_mode": "mentions",
                    "last_read_seq": 1,
                    "killed": False,
                },
                "phase1": {
                    "conversation_id": "w-0001",
                    "role": "worker",
                    "applied_model": "gemini-helium-high",
                    "phase": "RUNNING",
                    "wake_mode": "working",
                    "last_read_seq": 1,
                    "killed": False,
                },
                "chief-scientist": {
                    "conversation_id": "cs-0001",
                    "role": "worker",
                    "applied_model": "gemini-4-carbon-high",
                    "phase": "RUNNING",
                    "wake_mode": "mentions",
                    "last_read_seq": 1,
                    "killed": False,
                },
                "verifier": {
                    "conversation_id": "ver-0001",
                    "role": "worker",
                    "applied_model": "gemini-helium-high",
                    "phase": "RUNNING",
                    "wake_mode": "mentions",
                    "last_read_seq": 1,
                    "killed": False,
                },
            }
        )
        self._write_board([{"seq": 1, "agent": "coordinator", "text": "@phase1 Start phase 1."}])

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _write_members(self, members: dict) -> None:
        p = self.brain / self.swarm_id / ".system_generated" / "swarm" / "members.json"
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(json.dumps({"title": "Test", "members": members}), encoding="utf-8")

    def _write_board(self, rows: list[dict]) -> None:
        p = self.brain / self.swarm_id / ".system_generated" / "swarm" / "board.jsonl"
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

    def _append_transcript(self, cid: str, rows: list[dict]) -> None:
        p = self.brain / cid / ".system_generated" / "logs" / "transcript.jsonl"
        p.parent.mkdir(parents=True, exist_ok=True)
        with p.open("a", encoding="utf-8") as fh:
            for r in rows:
                fh.write(json.dumps(r) + "\n")

    def _cfg(self) -> sw.WatchdogConfig:
        return sw.WatchdogConfig(
            brain_dir=self.brain,
            repo_dir=self.repo,
            swarm_id=self.swarm_id,
            state_file=self.state_file,
            now_override=self.now,
        )

    def test_w8_preemptive_quota_pause_triggers_from_any_member_transcript(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Worker receives [quota] 14% remaining with future reset timestamp
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 5,
                    "type": "SYSTEM_MESSAGE",
                    "created_at": "2026-11-25T22:39:51Z",
                    "content": "[quota] model gemini-helium-high is low on quota (14% remaining, resets at 2026-11-26T02:14:58Z) — check swarm.",
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(res.quota_pause_triggered)
        self.assertTrue(any("[W8_PAUSE]" in a and "14%" in a for a in res.alerts))

        # Second tick at same % does not spam duplicate pause alert
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W8_PAUSE]" in a for a in res2.alerts))

    def test_w2_catches_two_strike_rust_test_grind_and_ignores_rg_exit_1(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Harmless rg exit code 1 must NOT trigger W2
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "tool_calls": [{"name": "edit_file", "arguments": {}}],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "tool_calls": [{"name": "run_command", "arguments": {"CommandLine": "rg nonexistent src/"}}],
                },
                {
                    "step_index": 3,
                    "type": "GENERIC",
                    "content": "Command exited with code 1.",
                },
            ],
        )
        res_rg = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W2_" in a for a in res_rg.alerts))

        # Baseline failure + 2 failed fix attempts on identical Rust test signature MUST trigger W2_GRIND
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 4, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 5, "type": "GENERIC", "content": "test i4_mdl_conservation ... FAILED\nCommand exited with code 101."},
                {"step_index": 6, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 7, "type": "GENERIC", "content": "test i4_mdl_conservation ... FAILED\nCommand exited with code 101."},
                {"step_index": 8, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 9, "type": "GENERIC", "content": "test i4_mdl_conservation ... FAILED\nCommand exited with code 101."},
            ],
        )
        res_fail = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W2_GRIND]" in a and "i4_mdl_conservation" in a for a in res_fail.alerts))

    def test_w2_catches_async_system_message_and_truncated_cargo_test_failures(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Write untruncated content to transcript_full.jsonl for step 11
        full_p = self.brain / "w-0001" / ".system_generated" / "logs" / "transcript_full.jsonl"
        full_p.parent.mkdir(parents=True, exist_ok=True)
        full_p.write_text(
            json.dumps(
                {
                    "step_index": 11,
                    "type": "SYSTEM_MESSAGE",
                    "content": (
                        "Task id 'w-0001/task-10' finished with result:\nCommand exited with code 101.\n"
                        "test golden_traces ... ok\ntest result: ok. 1 passed; 0 failed;\n"
                        "test async_sleep_check ... FAILED\ntest result: FAILED. 0 passed; 1 failed;"
                    ),
                }
            )
            + "\n",
            encoding="utf-8",
        )
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 10, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {
                    "step_index": 11,
                    "type": "SYSTEM_MESSAGE",
                    "truncated_fields": ["content"],
                    "content": "Task id 'w-0001/task-10' finished with result:\nCommand exited with code 101.\ntest result: ok. 1 passed; 0 failed;",
                },
                {"step_index": 12, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {
                    "step_index": 13,
                    "type": "SYSTEM_MESSAGE",
                    "content": "Task id 'w-0001/task-12' finished with result:\nCommand exited with code 101.\ntest async_sleep_check ... FAILED",
                },
                {"step_index": 14, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {
                    "step_index": 15,
                    "type": "SYSTEM_MESSAGE",
                    "content": "Task id 'w-0001/task-14' finished with result:\nCommand exited with code 101.\ntest async_sleep_check ... FAILED",
                },
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W2_GRIND]" in a and "async_sleep_check" in a for a in res.alerts))

    def test_w1_detects_non_helium_worker_wrong_cs_model_and_midbody_mentions(self) -> None:
        members_path = self.brain / self.swarm_id / ".system_generated" / "swarm" / "members.json"
        doc = json.loads(members_path.read_text(encoding="utf-8"))
        doc["members"]["phase1"]["applied_model"] = "gemini-4-carbon-high"
        doc["members"]["chief-scientist"]["applied_model"] = "gemini-helium-high"
        doc["members"]["chief-scientist"]["wake_mode"] = "all"
        members_path.write_text(json.dumps(doc), encoding="utf-8")

        self._write_board(
            [
                {"seq": 1, "agent": "coordinator", "text": "@phase1 Start"},
                {
                    "seq": 4,
                    "agent": "phase1",
                    "text": "@coordinator Ready after `@verifier`-approved check per `@chief-scientist`.",
                },
            ]
        )
        state = sw.init_state_dict({"last_board_seq": 1})
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W1_MODEL]" in a and "phase1" in a for a in res.alerts))
        self.assertTrue(any("[W1_MODEL]" in a and "chief-scientist" in a for a in res.alerts))
        self.assertTrue(any("[W1_WAKE]" in a and "chief-scientist" in a for a in res.alerts))
        mention_alert = next(a for a in res.alerts if "[W1_MENTION]" in a and "verifier" in a)
        self.assertTrue(mention_alert.endswith("ACTION=NOTIFY_COORDINATOR"), mention_alert)

    def test_w9_detects_compaction_and_verifier_context_ceiling(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        self._append_transcript(
            "w-0001",
            [{"step_index": 200, "type": "CHECKPOINT", "content": "# Resuming from a compaction"}],
        )
        self._append_transcript(
            "ver-0001",
            [{"step_index": 80, "type": "PLANNER_RESPONSE", "input_tokens": 12_000, "cache_read_tokens": 148_000}],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W9_COMPACT]" in a and "phase1" in a for a in res.alerts))
        self.assertTrue(any("[W9_CTX]" in a and "verifier" in a for a in res.alerts))

        # Worker posting [escalation] must NOT reset its cumulative compaction counter
        self._write_board([{"seq": 2, "agent": "phase1", "text": "@coordinator [escalation] Need ruling."}])
        self._append_transcript(
            "w-0001",
            [{"step_index": 250, "type": "CHECKPOINT", "content": "# Second compaction"}],
        )
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W9_COMPACT]" in a and "compaction #2" in a for a in res2.alerts))

    def test_w7_and_w3_and_w6_and_w8_429(self) -> None:
        state = sw.init_state_dict({"last_board_seq": 1})
        self._write_board(
            [
                {"seq": 1, "agent": "coordinator", "text": "@phase1 Start"},
                {"seq": 2, "agent": "coordinator", "text": "@chief-scientist S3 sign-off request. Everything looks good."},
            ]
        )
        msg_dir = self.brain / self.swarm_id / ".system_generated" / "messages"
        msg_dir.mkdir(parents=True, exist_ok=True)
        (msg_dir / "err1.json").write_text(
            json.dumps(
                {
                    "content": "RESOURCE_EXHAUSTED (code 429): Individual quota reached. Resets in 2h30m0s."
                }
            ),
            encoding="utf-8",
        )
        res = sw.inspect_once(
            self._cfg(),
            state,
            procs_override=[(9999, 1900, 99.0, "./target/release/arkhe explore-m4a")],
            diff_files_override=["tests/golden_traces.rs"],
            diff_text_override="+allow_with_flag: true\n-SproutBlockedMaxNodes\n",
        )
        joined = "\n".join(res.alerts)
        self.assertIn("[W7_BASELINE]", joined)
        self.assertIn("[W8_429]", joined)
        self.assertIn("9180s", joined)  # 2h30m = 9000s + 180s buffer
        self.assertIn("[W3_GOLDEN]", joined)
        self.assertIn("[W3_HOLDOUT]", joined)
        self.assertIn("[W4_GUARDRAIL]", joined)
        self.assertIn("[W6_RUNAWAY]", joined)

    def test_swarm_done_line1_precision_and_no_false_positive_on_briefs(self) -> None:
        state = sw.init_state_dict({"last_board_seq": 1})
        self._write_board(
            [
                {"seq": 1, "agent": "coordinator", "text": "@phase1 Start"},
                {
                    "seq": 4,
                    "agent": "coordinator",
                    "text": (
                        "@chief-scientist You are Level 2 Chief Scientist for Milestone M4b.\n"
                        "Reply with `@coordinator [done]` on line 1; holdout `60000..=60099` stays permanently closed."
                    ),
                },
                {
                    "seq": 28,
                    "agent": "coordinator",
                    "text": "@verifier You verify Milestone M4b; post `[done]` and check closed banks.",
                },
            ]
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(res.swarm_done)
        self.assertFalse(any("[SWARM_DONE]" in a for a in res.alerts))

        # Actual line-1 [done] Milestone completed post MUST trigger swarm_done
        self._write_board(
            [
                {
                    "seq": 62,
                    "agent": "coordinator",
                    "text": "[done] Milestone M4b completed at commit ddf9c74: holdout passed all gates.",
                }
            ]
        )
        res_done = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(res_done.swarm_done)
        self.assertTrue(any("[SWARM_DONE]" in a for a in res_done.alerts))

    def test_w7_baseline_precision_and_w1_size_alert(self) -> None:
        state = sw.init_state_dict({"last_board_seq": 1})
        self._write_board(
            [
                {"seq": 1, "agent": "coordinator", "text": "@phase1 Start"},
                {
                    "seq": 5,
                    "agent": "chief-scientist",
                    "text": "@coordinator [done] Binding Ruling: M4a S4 Sign-Off Approved (`retained_baselines_closeout.json`, `require_clean=true`).",
                },
                {
                    "seq": 6,
                    "agent": "coordinator",
                    "text": "@phase1 Oversized brief\n" + ("a" * 4500),
                },
                {
                    "seq": 47,
                    "agent": "phase1",
                    "text": "@coordinator [done] Phase 4 complete; ready for pre-S3 verifier and S3 authorization request.",
                },
                {
                    "seq": 52,
                    "agent": "coordinator",
                    "text": "@chief-scientist Formal S3 Authorization Request: `docs/evidence/m4b/retained_baselines_pre_s3.json` (`git_dirty=false`).",
                },
                {
                    "seq": 60,
                    "agent": "coordinator",
                    "text": "@phase1 Record final DR #57 Milestone M4b S4 Closeout & Progression Sign-Off in docs.",
                },
            ]
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        joined = "\n".join(res.alerts)
        self.assertNotIn("[W7_BASELINE]", joined)
        self.assertIn("[W1_SIZE] #6 (coordinator)", joined)

    def test_watch_sleeps_min_watch_secs_before_first_inspect_to_prevent_swallowed_alerts(self) -> None:
        # Queue an immediate W9 compaction alert before launching --watch
        self._append_transcript(
            "w-0001",
            [{"step_index": 10, "type": "CHECKPOINT", "content": "# Compaction"}],
        )
        sleeps: list[float] = []
        buf = io.StringIO()
        with mock.patch.object(sw.time, "sleep", side_effect=lambda s: sleeps.append(s)), contextlib.redirect_stdout(buf):
            rc = sw.main(
                [
                    "--brain-dir",
                    str(self.brain),
                    "--repo",
                    str(self.repo),
                    "--swarm-id",
                    self.swarm_id,
                    "--state-file",
                    str(self.state_file),
                    "--watch",
                ]
            )
        self.assertEqual(rc, 0)
        self.assertGreaterEqual(len(sleeps), 1)
        # Must exceed Antigravity's 10,000ms max WaitMsBeforeAsync so swarm_wait never swallows synchronous exit
        self.assertGreater(sleeps[0], 10.0)

    def test_cli_help_exits_zero_without_percent_format_error(self) -> None:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            with self.assertRaises(SystemExit) as cm:
                sw.main(["--help"])
        self.assertEqual(cm.exception.code, 0)
        self.assertIn("--record-quota", buf.getvalue())
        self.assertIn("--monitor-ctx-warn", buf.getvalue())

    def test_w8_passive_models_scraping_updates_quota_and_triggers_22pct_pause(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Coordinator runs swarm{action:'models'} whose truncated JSON lives in transcript_full.jsonl
        full_p = self.brain / self.swarm_id / ".system_generated" / "logs" / "transcript_full.jsonl"
        full_p.parent.mkdir(parents=True, exist_ok=True)
        models_payload = json.dumps(
            {
                "models": ["gemini-helium-high", "gemini-4-carbon-high"],
                "quotas": {
                    "gemini-helium-high": {
                        "quota_remaining": "26%",
                        "quota_resets": "2026-11-26T02:14:58Z",
                    },
                    "gemini-4-carbon-high": {
                        "quota_remaining": "26%",
                        "quota_resets": "2026-11-26T02:14:58Z",
                    },
                },
            }
        )
        full_p.write_text(
            json.dumps(
                {
                    "step_index": 50,
                    "type": "GENERIC",
                    "created_at": "2026-11-25T22:39:50Z",
                    "content": "Completed At: 2026-11-25T22:39:50Z\n" + models_payload,
                }
            )
            + "\n",
            encoding="utf-8",
        )
        self._append_transcript(
            self.swarm_id,
            [
                {
                    "step_index": 50,
                    "type": "GENERIC",
                    "created_at": "2026-11-25T22:39:50Z",
                    "truncated_fields": ["content"],
                    "content": '{"models":["gemini-helium-high","gemini-4-carbon-high"]',
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(res.quota_pause_triggered)
        self.assertEqual(state["last_quota"]["pct"], 26)
        self.assertEqual(state["last_quota"]["source"], "coordinator:models")
        self.assertEqual(state["window_weighted_since_hb"], 0)
        # At 26% (<=30% carbon freeze) with live chief-scientist, emits W8_CARBON_FREEZE
        self.assertTrue(any("[W8_CARBON_FREEZE]" in a for a in res.alerts))

        # Now quota drops to 22% via another passive models check -> triggers W8_PAUSE at default 22%
        models_22 = models_payload.replace("26%", "22%")
        self._append_transcript(
            self.swarm_id,
            [
                {
                    "step_index": 55,
                    "type": "GENERIC",
                    "created_at": "2026-11-25T22:39:55Z",
                    "content": models_22,
                }
            ],
        )
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(res2.quota_pause_triggered)
        self.assertTrue(any("[W8_PAUSE]" in a and "22%" in a for a in res2.alerts))

    def test_w8_adaptive_heartbeat_and_weighted_token_trigger_on_low_quota_burst(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        state["last_quota"] = {
            "pct": 35,
            "resets": "2026-11-26T02:14:58Z",
            "ts": "2026-11-25T22:38:00Z",
            "source": "coordinator:models",
            "model": "gemini-4-carbon-high",
        }
        state["last_quota_ts"] = datetime(2026, 11, 25, 22, 38, 0, tzinfo=timezone.utc).timestamp()
        state["last_heartbeat_ts"] = state["last_quota_ts"]
        # ~5.1 pts burn on carbon-high at <=40% exceeds tightened 4.0-pt heartbeat threshold without hitting <=22% pause
        self._append_transcript(
            "cs-0001",
            [
                {
                    "step_index": 10,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:39:50Z",
                    "input_tokens": 50_000,
                    "cache_read_tokens": 400_000,
                    "output_tokens": 10_000,
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W8_HEARTBEAT]" in a and "last_q=35%" in a for a in res.alerts), res.alerts)

    def test_w9_monitor_self_reset_and_near_strike_fast_poll(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Monitor grows to 42K tokens -> emits W9_MONITOR_RESET once
        self._append_transcript(
            "mon-0001",
            [
                {
                    "step_index": 40,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 42_000,
                    "cache_read_tokens": 0,
                    "output_tokens": 200,
                }
            ],
        )
        # Worker hits baseline fail + 1st failed fix attempt (near-strike) -> res.has_near_strike must be True
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 20, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 21, "type": "GENERIC", "content": "test tricky_gate ... FAILED\nCommand exited with code 101."},
                {"step_index": 22, "type": "PLANNER_RESPONSE", "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 23, "type": "GENERIC", "content": "test tricky_gate ... FAILED\nCommand exited with code 101."},
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W9_MONITOR_RESET]" in a and "42,000" in a for a in res.alerts))
        self.assertTrue(res.has_near_strike)
        # Second pass does not re-emit W9_MONITOR_RESET for same monitor cid
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W9_MONITOR_RESET]" in a for a in res2.alerts))

    def test_w10_audit_replay_flags_context_and_persists_read_heat(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        calls = [
            {
                "name": "read_file",
                "arguments": {"Path": str(self.repo / "src/harness/t4_tasks.rs")},
            }
            for _ in range(78)
        ]
        calls.append({"name": "edit_file", "arguments": {"Path": "src/harness/t4_tasks.rs"}})
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 308_000,
                    "cache_read_tokens": 0,
                    "tool_calls": calls,
                }
            ],
        )
        state_dir = Path(self.tmp.name) / "arkhe_swarm"
        with mock.patch.object(sw, "swarm_state_dir", return_value=state_dir):
            res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        progress = next(alert for alert in res.alerts if "[W10_PROGRESS]" in alert)
        self.assertIn("+308,000 tok", progress)
        self.assertTrue(progress.endswith("ACTION=HALT_WORKER"))
        reread = next(alert for alert in res.alerts if "[W10_REREAD]" in alert)
        self.assertTrue(reread.endswith("ACTION=WARN_ONLY"))
        self.assertTrue(any("[W11_PREFLIGHT]" in alert for alert in res.alerts))
        self.assertEqual(state["read_counts_by_phase"]["current"]["src/harness/t4_tasks.rs"], 78)

    def test_w10_uses_100k_limit_between_worker_progress_events(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 119_000,
                    "tool_calls": [{"name": "edit_file", "arguments": {}}],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 219_000,
                    "tool_calls": [],
                },
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        progress = next(alert for alert in res.alerts if "[W10_PROGRESS]" in alert)
        self.assertIn("+100,000 tok", progress)
        self.assertIn("limit 100,000", progress)

    def test_w12_checks_each_new_main_commit(self) -> None:
        scripts = self.repo / "scripts"
        scripts.mkdir()
        checker = scripts / "check_size_budgets.py"
        checker.write_text("#!/usr/bin/env python3\nraise SystemExit(1)\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.repo), "init", "-q", "-b", "main"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.name", "Test"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.email", "test@example.invalid"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "base"], check=True)
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        (self.repo / "too-large.rs").write_text("new\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "bypass hook"], check=True)
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        alert = next(alert for alert in res.alerts if "[W12_BUDGET]" in alert)
        self.assertTrue(alert.endswith("ACTION=NOTIFY_COORDINATOR"))

    def test_w12_requires_size_budget_authorization_for_raises(self) -> None:
        scripts = self.repo / "scripts"
        docs = self.repo / "docs"
        scripts.mkdir()
        docs.mkdir()
        (scripts / "check_size_budgets.py").write_text(
            "#!/usr/bin/env python3\nprint('SIZE_BUDGET_OK')\n", encoding="utf-8"
        )
        budget_file = docs / "size_budgets.json"
        budget_file.write_text(
            json.dumps({"rules": [{"pattern": "src/**/*.rs", "max_lines": 10}]}),
            encoding="utf-8",
        )
        subprocess.run(["git", "-C", str(self.repo), "init", "-q", "-b", "main"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.name", "Test"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.email", "test@example.invalid"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "base"], check=True)
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        old_head = state["last_budget_head"]
        budget_file.write_text(
            json.dumps({"rules": [{"pattern": "src/**/*.rs", "max_lines": 11}]}),
            encoding="utf-8",
        )
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "raise size budget"], check=True)
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        alert = next(alert for alert in res.alerts if "[W12_BUDGET]" in alert)
        self.assertIn("rules.0.max_lines", alert)

        authorized_state = sw.init_state_dict(
            {"last_budget_head": old_head, "authorized_tokens": ["size-budget"]}
        )
        authorized = sw.inspect_once(
            self._cfg(),
            authorized_state,
            procs_override=[],
            diff_files_override=[],
        )
        self.assertFalse(any("[W12_BUDGET]" in alert for alert in authorized.alerts))

    def test_w10_reread_scoped_per_agent_and_exempts_instructions_and_disjoint_slices(self) -> None:
        members_path = self.brain / self.swarm_id / ".system_generated" / "swarm" / "members.json"
        members_doc = json.loads(members_path.read_text(encoding="utf-8"))
        members_doc["members"]["wp2-verifier"] = {
            "conversation_id": "v-0002",
            "model": "gemini-helium-medium",
            "wake_mode": "mentions_only",
        }
        members_path.write_text(json.dumps(members_doc), encoding="utf-8")
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # 3 reads by worker1 + 3 reads by wp2-verifier (6 total, <=3 each) + 6 instruction reads + 6 disjoint slices
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 20_000,
                    "tool_calls": [
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "docs/instructions/repo-common.md")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "docs/instructions/repo-common.md")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "docs/instructions/repo-common.md")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "docs/instructions/repo-common.md")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "docs/instructions/repo-common.md")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/long.rs"), "StartLine": 1, "EndLine": 50}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/long.rs"), "StartLine": 51, "EndLine": 100}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/long.rs"), "StartLine": 101, "EndLine": 150}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/long.rs"), "StartLine": 151, "EndLine": 200}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/long.rs"), "StartLine": 201, "EndLine": 250}},
                    ],
                }
            ],
        )
        self._append_transcript(
            "v-0002",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 20_000,
                    "tool_calls": [
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/shared.rs")}},
                    ],
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W10_REREAD]" in a for a in res.alerts), res.alerts)
        self.assertTrue(sw._is_verifier("wp2-verifier"))

    def test_w10_progress_defers_for_active_compute_and_allows_cs_180k(self) -> None:
        members_path = self.brain / self.swarm_id / ".system_generated" / "swarm" / "members.json"
        members_doc = json.loads(members_path.read_text(encoding="utf-8"))
        members_doc["members"]["chief-scientist"] = {
            "conversation_id": "cs-0001",
            "model": "gemini-4-carbon-high",
            "wake_mode": "mentions_only",
        }
        members_path.write_text(json.dumps(members_doc), encoding="utf-8")
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        self._append_transcript(
            "w-0001",
            [{"step_index": 1, "type": "PLANNER_RESPONSE", "input_tokens": 135_000, "tool_calls": []}],
        )
        self._append_transcript(
            "cs-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 157_000,
                    "tool_calls": [{"name": "write_file", "arguments": {"Path": str(self.repo / "docs/memo.md")}}],
                }
            ],
        )
        res = sw.inspect_once(
            self._cfg(),
            state,
            procs_override=[(99999, 60, 400.0, "target/release/arkhe pre-m5-diagnostic")],
            diff_files_override=[],
        )
        self.assertFalse(any("[W10_PROGRESS]" in a for a in res.alerts), res.alerts)

    def test_w2_signature_change_and_pass_suppression_prevent_false_positives(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # 3 sequential DIFFERENT panic assertions while authoring a new test -> 0 W2 alerts!
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 10, "type": "PLANNER_RESPONSE", "input_tokens": 10_000, "output_tokens": 2_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 11, "type": "GENERIC", "content": "test k8_diamond ... FAILED\n---- k8_diamond stdout ----\nthread 'k8_diamond' (11111) panicked at src/t.rs:10:\nIllegalFanOut { count: 2 }\nCommand exited with code 101."},
                {"step_index": 12, "type": "PLANNER_RESPONSE", "input_tokens": 12_000, "output_tokens": 3_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 13, "type": "GENERIC", "content": "test k8_diamond ... FAILED\n---- k8_diamond stdout ----\nthread 'k8_diamond' (22222) panicked at src/t.rs:25:\ngot 0.996078431372549, exp 0.9960784313725459\nCommand exited with code 101."},
                {"step_index": 14, "type": "PLANNER_RESPONSE", "input_tokens": 14_000, "output_tokens": 3_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 15, "type": "GENERIC", "content": "test k8_diamond ... FAILED\n---- k8_diamond stdout ----\nthread 'k8_diamond' (33333) panicked at src/t.rs:40:\ndiamond share sum=3.97\nCommand exited with code 101."},
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W2_" in a for a in res.alerts), res.alerts)

        # Expensive single-attempt same-signature stuck failure (>=45K unc) DOES fire W2_GRIND
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 20, "type": "PLANNER_RESPONSE", "input_tokens": 10_000, "output_tokens": 2_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 21, "type": "GENERIC", "content": "test g35a_vle ... FAILED\n---- g35a_vle stdout ----\nthread 'g35a_vle' (44444) panicked at tests/m3.rs:420:\nassertion `left == right` failed\n  left: 6\n right: 0\nCommand exited with code 101."},
                {"step_index": 22, "type": "PLANNER_RESPONSE", "input_tokens": 60_000, "output_tokens": 20_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 23, "type": "GENERIC", "content": "test g35a_vle ... FAILED\n---- g35a_vle stdout ----\nthread 'g35a_vle' (55555) panicked at tests/m3.rs:420:\nassertion `left == right` failed\n  left: 6\n right: 0\nCommand exited with code 101."},
            ],
        )
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W2_GRIND]" in a and "g35a_vle" in a for a in res2.alerts), res2.alerts)

        # Stale alert suppressed if test passes later in the same poll batch
        self._append_transcript(
            "w-0001",
            [
                {"step_index": 30, "type": "PLANNER_RESPONSE", "input_tokens": 5_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 31, "type": "GENERIC", "content": "test stale_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 32, "type": "PLANNER_RESPONSE", "input_tokens": 5_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 33, "type": "GENERIC", "content": "test stale_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 34, "type": "PLANNER_RESPONSE", "input_tokens": 5_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 35, "type": "GENERIC", "content": "test stale_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 36, "type": "PLANNER_RESPONSE", "input_tokens": 5_000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 37, "type": "GENERIC", "content": "test result: ok. 1 passed; 0 failed;\nCommand exited with code 0."},
            ],
        )
        res3 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("stale_test" in a for a in res3.alerts), res3.alerts)

    def test_role_aware_monitor3_chief_underscore_diag_and_senior_scientist(self) -> None:
        members_path = self.brain / self.swarm_id / ".system_generated" / "swarm" / "members.json"
        doc = json.loads(members_path.read_text(encoding="utf-8"))
        doc["members"]["monitor-3"] = {
            "conversation_id": "mon-0003",
            "applied_model": "gemini-helium-medium",
            "wake_mode": "mentions",
            "killed": False,
        }
        doc["members"]["chief_scientist"] = {
            "conversation_id": "cs-0002",
            "applied_model": "gemini-4-carbon-high",
            "wake_mode": "mentions",
            "killed": False,
        }
        doc["members"]["phase1-diag-worker"] = {
            "conversation_id": "diag-0001",
            "applied_model": "gemini-helium-high",
            "wake_mode": "working",
            "killed": False,
        }
        doc["members"]["senior-scientist-p2"] = {
            "conversation_id": "ss-0001",
            "applied_model": "gemini-4-neon-medium",
            "wake_mode": "mentions",
            "killed": False,
        }
        members_path.write_text(json.dumps(doc), encoding="utf-8")

        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        self._append_transcript("mon-0003", [{"step_index": 5, "type": "PLANNER_RESPONSE", "input_tokens": 43_000, "cache_read_tokens": 0}])
        self._append_transcript("cs-0002", [{"step_index": 5, "type": "PLANNER_RESPONSE", "input_tokens": 110_000, "cache_read_tokens": 0}])
        self._append_transcript("diag-0001", [{"step_index": 5, "type": "PLANNER_RESPONSE", "input_tokens": 165_000, "cache_read_tokens": 0}])
        self._append_transcript("ss-0001", [{"step_index": 5, "type": "PLANNER_RESPONSE", "input_tokens": 240_000, "cache_read_tokens": 0}])

        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W9_MONITOR_RESET]" in a and "monitor-3" in a for a in res.alerts), res.alerts)
        self.assertTrue(any("[W9_CTX]" in a and "senior-scientist-p2" in a for a in res.alerts), res.alerts)
        self.assertTrue(any("[W9_CTX]" in a and "phase1-diag-worker" in a and "150,000" in a for a in res.alerts), res.alerts)
        self.assertTrue(any("[W8_HEARTBEAT]" in a and "carbon_cold_burst" in a for a in res.alerts), res.alerts)
        self.assertFalse(any("[W10_PROGRESS]" in a and "chief_scientist" in a for a in res.alerts), res.alerts)
        self.assertFalse(any("[W10_PROGRESS]" in a and "phase1-diag-worker" in a for a in res.alerts), res.alerts)

    def test_w8_calibrated_est_quota_pause_and_weekly_cap(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Authoritative quota at 47%, 5h window reset
        state["last_quota"] = {
            "pct": 47,
            "resets": "2026-11-26T02:40:00Z",
            "ts": "2026-11-25T22:30:00Z",
            "source": "coordinator:models",
            "model": "gemini-4-carbon-high",
        }
        state["last_quota_ts"] = datetime(2026, 11, 25, 22, 30, 0, tzinfo=timezone.utc).timestamp()
        state["last_heartbeat_ts"] = state["last_quota_ts"]
        # Chief Scientist burns ~26 pts on carbon-high (est_q drops 47 -> 21 <= 22)
        self._append_transcript(
            "cs-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:35:00Z",
                    "model": "gemini-4-carbon-high",
                    "input_tokens": 200_000,
                    "cache_read_tokens": 2_000_000,
                    "output_tokens": 70_000,
                    "tool_calls": [],
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(res.quota_pause_triggered, res.alerts)
        self.assertTrue(any("[W8_PAUSE]" in a and "est=" in a for a in res.alerts), res.alerts)

        # Weekly cap: quota at 9% resetting >6h in future (+80h) emits W8_WEEKLY_CAP
        state2 = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state2, init_only=True, procs_override=[], diff_files_override=[])
        state2["last_quota"] = {
            "pct": 9,
            "resets": "2026-11-29T06:40:00Z",
            "ts": "2026-11-25T22:40:00Z",
            "source": "coordinator:models",
            "model": "gemini-helium-medium",
        }
        res_wk = sw.inspect_once(self._cfg(), state2, procs_override=[], diff_files_override=[])
        self.assertTrue(res_wk.quota_pause_triggered, res_wk.alerts)
        wk = next(a for a in res_wk.alerts if "[W8_WEEKLY_CAP]" in a)
        self.assertTrue(wk.endswith("ACTION=PAUSE_SWARM"), wk)

    def test_chief_wrap_calls_reads_and_verify_only_worker_progress(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        # Chief makes 11 calls in one wake with 13 src/ reads and reaches 160K -> W10_CHIEF_CALLS, W10_CHIEF_READS, W9_CHIEF_WRAP (not hard W9_CTX)
        cs_rows = []
        for i in range(1, 12):
            cs_rows.append(
                {
                    "step_index": i,
                    "type": "PLANNER_RESPONSE",
                    "model": "gemini-4-neon-high",
                    "input_tokens": 10_000,
                    "cache_read_tokens": 150_000 if i == 11 else 50_000,
                    "output_tokens": 500,
                    "tool_calls": [
                        {"name": "read_file", "arguments": {"Path": str(self.repo / f"src/mod_{i}.rs")}},
                        {"name": "read_file", "arguments": {"Path": str(self.repo / f"src/extra_{i}.rs")}},
                    ]
                    if i <= 7
                    else [],
                }
            )
        self._append_transcript("cs-0001", cs_rows)

        # Verification-only continuation worker runs verify-m4c before any edit at 100K, then reaches 185K -> NO W10_PROGRESS halt
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 100_000,
                    "tool_calls": [
                        {"name": "run_command", "arguments": {"CommandLine": "target/release/arkhe verify-m4c --banks 1"}}
                    ],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "input_tokens": 185_000,
                    "tool_calls": [],
                },
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W10_CHIEF_CALLS]" in a and a.endswith("ACTION=WARN_CHIEF") for a in res.alerts), res.alerts)
        self.assertTrue(any("[W10_CHIEF_READS]" in a and a.endswith("ACTION=WARN_CHIEF") for a in res.alerts), res.alerts)
        self.assertTrue(any("[W9_CHIEF_WRAP]" in a for a in res.alerts), res.alerts)
        self.assertFalse(any("[W9_CTX] chief-scientist" in a for a in res.alerts), res.alerts)
        self.assertFalse(any("[W10_PROGRESS] phase1" in a for a in res.alerts), res.alerts)

        # Pushing Chief to 225K triggers hard W9_CTX
        self._append_transcript(
            "cs-0001",
            [{"step_index": 12, "type": "PLANNER_RESPONSE", "model": "gemini-4-neon-high", "input_tokens": 225_000, "tool_calls": []}],
        )
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W9_CTX] chief-scientist" in a and "220,000" in a for a in res2.alerts), res2.alerts)

    def test_models_quota_ignores_unrelated_argon_and_weekly_cap_dedups_once(self) -> None:
        # Unrelated gemini-4-argon-high (50%, weekly reset) must NOT shadow active helium/neon/carbon pool
        models_payload = json.dumps(
            {
                "models": ["gemini-4-argon-high", "gemini-helium-high"],
                "quotas": {
                    "gemini-4-argon-high": {
                        "quota_remaining": "50%",
                        "quota_resets": "2026-12-02T14:00:00Z",
                    },
                    "gemini-helium-high": {
                        "quota_remaining": "88%",
                        "quota_resets": "2026-11-26T02:40:00Z",
                    },
                },
            }
        )
        parsed = sw.parse_models_quota(models_payload)
        self.assertEqual(parsed, (88, "2026-11-26T02:40:00Z", "gemini-helium-high"))

        # Newer 5h-window reading MUST override an older weekly-reset reading
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        state["last_quota"] = {
            "pct": 50,
            "resets": "2026-12-02T14:00:00Z",
            "ts": "2026-11-25T22:00:00Z",
            "source": "old",
            "model": "gemini-helium-high",
        }
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 2,
                    "type": "SYSTEM_MESSAGE",
                    "created_at": "2026-11-25T22:35:00Z",
                    "content": "[quota] model gemini-helium-high is low on quota (18% remaining, resets at 2026-11-26T02:40:00Z)",
                }
            ],
        )
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W8_PAUSE]" in a for a in res.alerts), res.alerts)
        self.assertFalse(any("[W8_WEEKLY_CAP]" in a for a in res.alerts), res.alerts)

        # True weekly cap fires ONCE per reset timestamp even as pct drops from 9% -> 1%
        state_wk = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state_wk, init_only=True, procs_override=[], diff_files_override=[])
        state_wk["last_quota"] = {
            "pct": 9,
            "resets": "2026-12-02T14:00:00Z",
            "ts": "2026-11-25T22:30:00Z",
            "source": "coordinator:models",
            "model": "gemini-helium-medium",
        }
        r1 = sw.inspect_once(self._cfg(), state_wk, procs_override=[], diff_files_override=[])
        self.assertTrue(any("[W8_WEEKLY_CAP]" in a for a in r1.alerts), r1.alerts)
        state_wk["last_quota"]["pct"] = 1
        state_wk["last_quota"]["ts"] = "2026-11-25T22:39:00Z"
        r2 = sw.inspect_once(self._cfg(), state_wk, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W8_WEEKLY_CAP]" in a for a in r2.alerts), r2.alerts)

    def test_only_a_lone_fast_m4b_or_m4c_run_is_a_short_retained_suite(self) -> None:
        base = "python3 scripts/check_retained_baselines.py"
        fast = f"{base} --fast --skip-golden --suite"
        for suite in ("m4b", "m4c"):
            cmd = f"cd /w && {fast} {suite} 2>&1 | tail -5"
            self.assertFalse(transcript_checks.is_known_long_cmd(cmd), cmd)
            self.assertEqual(transcript_checks.normalize_cmd_key(cmd), f"check_retained_baselines {suite}")
        for cmd in (base, f"{base} --fast --skip-golden", f"{fast} m5", f"{base} --suite m4c", f"{base} --fast --suite m4c",
                    f"{fast} m4c --rebuild", f"cargo build --release && {fast} m4c", f"{fast} m4b && {fast} m4c",
                    f"{base} --require-clean"):
            self.assertTrue(transcript_checks.is_known_long_cmd(cmd), cmd)
            self.assertEqual(transcript_checks.normalize_cmd_key(cmd), "check_retained_baselines")

    def test_w9_long_cmd_gate_and_active_cache_miss_tracking(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])

        # 1. Turn-1 long command at low context (18K < 80K) must NOT trigger W9_LONG_CMD.
        #    Narrow <=20-seed verify probe, a lone fast m4c run and read-only rg/inspect at 120K also stay clean.
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:00:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 18000,
                    "cache_read_tokens": 0,
                    "output_tokens": 400,
                    "tool_calls": [
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "python3 scripts/check_retained_baselines.py --require-clean"},
                        }
                    ],
                },
                {
                    "step_index": 3,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:01:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 2000,
                    "cache_read_tokens": 118000,
                    "output_tokens": 400,
                    "tool_calls": [
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "cargo run --release -- verify-m5 --seeds 20"},
                        },
                        {
                            "name": "run_command",
                            "arguments": {
                                "CommandLine": "python3 scripts/check_retained_baselines.py --fast --skip-golden --suite m4c"
                            },
                        },
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "rg -n verify-m5 src/"},
                        },
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "python3 scripts/inspect_verify_json.py /tmp/verify_m5.json"},
                        },
                    ],
                },
            ],
        )
        res1 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W9_LONG_CMD]" in a for a in res1.alerts), res1.alerts)
        self.assertFalse(any("[W9_CACHE_MISS]" in a for a in res1.alerts), res1.alerts)

        # 2. Launching a full slow suite at >=80K context triggers W9_LONG_CMD (WARN_ONLY).
        #    Waiting 600s and suffering a 0% cache hit triggers W9_CACHE_MISS (WARN_ONLY)
        #    and records the empirically slow command key.
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 4,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:02:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 3000,
                    "cache_read_tokens": 150000,
                    "output_tokens": 500,
                    "tool_calls": [
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "cargo run --release -- verify-m5 --all-banks"},
                        }
                    ],
                },
                {
                    "step_index": 5,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:02:12Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 1000,
                    "cache_read_tokens": 153000,
                    "output_tokens": 50,
                    "tool_calls": [],
                },
                {
                    "step_index": 6,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:12:12Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 156000,
                    "cache_read_tokens": 0,
                    "output_tokens": 600,
                    "tool_calls": [],
                },
            ],
        )
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        long_alerts = [a for a in res2.alerts if "[W9_LONG_CMD]" in a]
        miss_alerts = [a for a in res2.alerts if "[W9_CACHE_MISS]" in a]
        self.assertEqual(len(long_alerts), 1, res2.alerts)
        self.assertIn("ACTION=WARN_ONLY", long_alerts[0])
        self.assertEqual(len(miss_alerts), 1, res2.alerts)
        self.assertIn("ACTION=WARN_ONLY", miss_alerts[0])
        self.assertIn("verify-m5", state["slow_cmd_keys"])

        # 3. Two empirical slow observations (>=180s) promote a custom cargo test suite into
        #    W9_LONG_CMD for a fresh worker/verifier at >=80K, while swarm_wait sleep gaps never trigger W9_CACHE_MISS.
        state["slow_cmd_keys"]["cargo test --test slow_suite"] = {"count": 2, "max_secs": 240.0}
        state["alerted_keys"].pop("w9_long_cmd:w-0001", None)
        self._append_transcript(
            "w-0001",
            [
                {
                    "step_index": 7,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:13:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 2000,
                    "cache_read_tokens": 156000,
                    "output_tokens": 200,
                    "tool_calls": [
                        {
                            "name": "run_command",
                            "arguments": {"CommandLine": "cargo test --locked --test slow_suite"},
                        }
                    ],
                },
                {
                    "step_index": 8,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:13:30Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 1000,
                    "cache_read_tokens": 160000,
                    "output_tokens": 100,
                    "tool_calls": [{"name": "swarm_wait", "arguments": {"since": 1}}],
                },
                {
                    "step_index": 9,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T22:40:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 162000,
                    "cache_read_tokens": 0,
                    "output_tokens": 100,
                    "tool_calls": [],
                },
            ],
        )
        res3 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertTrue(
            any("[W9_LONG_CMD]" in a and "slow_suite" in a for a in res3.alerts),
            res3.alerts,
        )
        self.assertFalse(any("[W9_CACHE_MISS]" in a for a in res3.alerts), res3.alerts)

    def test_swarm_id_prefix_resolution_and_fail_loudly(self) -> None:
        # Unique 8-char prefix resolves to full UUID and succeeds on --init
        full_id = "2f5b9ad5-036a-44bb-8931-94735273db5d"
        mpath = self.brain / full_id / ".system_generated" / "swarm" / "members.json"
        mpath.parent.mkdir(parents=True, exist_ok=True)
        mpath.write_text(json.dumps({"members": {}}), encoding="utf-8")
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = sw.main(["--brain-dir", str(self.brain), "--repo", str(self.repo), "--swarm-id", "2f5b9ad5", "--init"])
        self.assertEqual(rc, 0)
        self.assertIn(f"INIT swarm={full_id}", out.getvalue())

        # Missing swarm_id must fail loudly (exit code 2, WATCHDOG_FAIL) — never OK NO_ALERT
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc_miss = sw.main(["--brain-dir", str(self.brain), "--repo", str(self.repo), "--swarm-id", "deadbeef", "--init"])
        self.assertEqual(rc_miss, 2)
        self.assertIn("WATCHDOG_FAIL", err.getvalue())

        # Ambiguous prefix fails loudly
        dup_id = "2f5b9ad5-9999-44bb-8931-94735273db5d"
        dmpath = self.brain / dup_id / ".system_generated" / "swarm" / "members.json"
        dmpath.parent.mkdir(parents=True, exist_ok=True)
        dmpath.write_text(json.dumps({"members": {}}), encoding="utf-8")
        err2 = io.StringIO()
        with contextlib.redirect_stderr(err2):
            rc_amb = sw.main(["--brain-dir", str(self.brain), "--repo", str(self.repo), "--swarm-id", "2f5b9ad5", "--init"])
        self.assertEqual(rc_amb, 2)
        self.assertIn("ambiguous", err2.getvalue())

    def test_w10_no_codegraph_warns_after_15_src_reads_without_cg(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        rows = []
        for idx in range(15):
            rows.append(
                {
                    "step_index": idx + 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": f"2026-11-25T22:00:{idx:02d}Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 1000,
                    "cache_read_tokens": 20000 + idx * 1000,
                    "output_tokens": 100,
                    "tool_calls": [
                        {
                            "name": "read_file",
                            "arguments": {"Path": str(self.repo / f"src/file_{idx}.rs"), "StartLine": 1, "EndLine": 50},
                        }
                    ],
                }
            )
        self._append_transcript("w-0001", rows)
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        cg_alerts = [a for a in res.alerts if "[W10_NO_CODEGRAPH]" in a]
        self.assertEqual(len(cg_alerts), 1, res.alerts)
        self.assertIn("ACTION=WARN_ONLY", cg_alerts[0])

    def test_w10_no_codegraph_counts_shell_reads_of_src_only(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])

        def rows(start: int, command: str) -> list[dict]:
            return [
                {
                    "step_index": start + idx,
                    "type": "PLANNER_RESPONSE",
                    "created_at": f"2026-11-25T22:00:{(start + idx) % 60:02d}Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 1000,
                    "cache_read_tokens": 20000,
                    "output_tokens": 100,
                    "tool_calls": [{"name": "run_command", "arguments": {"CommandLine": command.format(idx)}}],
                }
                for idx in range(15)
            ]

        self._append_transcript("w-0001", rows(2, "cat docs/file_{}.md"))
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertEqual([a for a in res.alerts if "[W10_NO_CODEGRAPH]" in a], [])
        self._append_transcript("w-0001", rows(20, "sed -n 1,50p src/file_{}.rs"))
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertEqual(len([a for a in res.alerts if "[W10_NO_CODEGRAPH]" in a]), 1, res.alerts)

    def test_w10_no_codegraph_counts_codegraph_node_cli(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        rows = [
            {
                "step_index": 2,
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-11-25T22:00:00Z",
                "model": "gemini-helium-high",
                "input_tokens": 1000,
                "cache_read_tokens": 20000,
                "output_tokens": 100,
                "tool_calls": [
                    {
                        "name": "run_command",
                        "arguments": {"CommandLine": "codegraph node diagnose_residual"},
                    }
                ],
            }
        ]
        for idx in range(15):
            rows.append(
                {
                    "step_index": idx + 3,
                    "type": "PLANNER_RESPONSE",
                    "created_at": f"2026-11-25T22:00:{idx + 1:02d}Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 1000,
                    "cache_read_tokens": 21000 + idx * 1000,
                    "output_tokens": 100,
                    "tool_calls": [
                        {
                            "name": "read_file",
                            "arguments": {"Path": str(self.repo / f"src/file_{idx}.rs"), "StartLine": 1, "EndLine": 50},
                        }
                    ],
                }
            )
        self._append_transcript("w-0001", rows)
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        cg_alerts = [a for a in res.alerts if "[W10_NO_CODEGRAPH]" in a]
        self.assertEqual(cg_alerts, [], res.alerts)

    def test_w10_coord_read_alerts_and_dedups_per_member_target(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        coord_calls = [
            {"name": "read_file", "arguments": {"Path": str(self.repo / "src/lib.rs")}},
            {"name": "read_file", "arguments": {"Path": str(self.repo / "src/lib.rs")}},
            {"name": "edit_file", "arguments": {"Path": str(self.repo / "tests/t.rs")}},
            {"name": "run_command", "arguments": {"CommandLine": "cat docs/milestone_m5.md"}},
            {"name": "run_command", "arguments": {"CommandLine": "git diff src/lib.rs"}},
        ]
        self._append_transcript(self.swarm_id, [{"step_index": 2, "type": "PLANNER_RESPONSE", "input_tokens": 1000, "tool_calls": coord_calls}])
        self._append_transcript("w-0001", [{"step_index": 2, "type": "PLANNER_RESPONSE", "input_tokens": 1000, "tool_calls": [{"name": "read_file", "arguments": {"Path": str(self.repo / "src/lib.rs")}}]}])
        res = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        cr_alerts = [a for a in res.alerts if "[W10_COORD_READ]" in a]
        self.assertEqual(len(cr_alerts), 3, cr_alerts)
        self.assertTrue(all("ACTION=WARN_ONLY" in a for a in cr_alerts), cr_alerts)
        for needle in ("src/lib.rs", "tests/t.rs", "shell read"):
            self.assertTrue(any(needle in a for a in cr_alerts), cr_alerts)

    def test_w10_worker_gate_flags_unscoped_cargo_test_and_post_edit_retained_baselines(self) -> None:
        state = sw.init_state_dict({})
        sw.inspect_once(self._cfg(), state, init_only=True, procs_override=[], diff_files_override=[])
        allowed_calls = [
            {"name": "run_command", "arguments": {"CommandLine": "cargo test --locked --lib"}},
            {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/check_retained_baselines.py --require-clean"}},
            {"name": "run_command", "arguments": {"CommandLine": "rg 'cargo test' docs/"}},
        ]
        ver_calls = [
            {"name": "edit_file", "arguments": {"Path": str(self.repo / "src/a.rs")}},
            {"name": "run_command", "arguments": {"CommandLine": "cargo test"}},
            {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/check_retained_baselines.py --require-clean"}},
        ]
        self._append_transcript("w-0001", [{"step_index": 2, "type": "PLANNER_RESPONSE", "input_tokens": 1000, "tool_calls": allowed_calls}])
        self._append_transcript("ver-0001", [{"step_index": 2, "type": "PLANNER_RESPONSE", "input_tokens": 1000, "tool_calls": ver_calls}])
        res1 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        self.assertFalse(any("[W10_WORKER_GATE]" in a for a in res1.alerts), res1.alerts)

        blocked_calls = [
            {"name": "run_command", "arguments": {"CommandLine": "cargo test --locked"}},
            {"name": "run_command", "arguments": {"CommandLine": "cargo test"}},
            {"name": "edit_file", "arguments": {"Path": str(self.repo / "src/lib.rs")}},
            {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/check_retained_baselines.py --require-clean"}},
        ]
        self._append_transcript("w-0001", [{"step_index": 3, "type": "PLANNER_RESPONSE", "input_tokens": 1000, "tool_calls": blocked_calls}])
        res2 = sw.inspect_once(self._cfg(), state, procs_override=[], diff_files_override=[])
        wg_alerts = [a for a in res2.alerts if "[W10_WORKER_GATE]" in a]
        self.assertEqual(len(wg_alerts), 2, wg_alerts)
        self.assertTrue(all("ACTION=WARN_ONLY" in a for a in wg_alerts), wg_alerts)
        for needle in ("unscoped `cargo test`", "check_retained_baselines.py --require-clean"):
            self.assertTrue(any(needle in a for a in wg_alerts), wg_alerts)

    def test_replay_watchdog_history_smoke(self) -> None:
        import replay_watchdog_history as rwh

        out = rwh.replay_swarm(self.brain, self.swarm_id, self.repo)
        self.assertIsNone(out["error"])
        self.assertEqual(out["members"], 5)


if __name__ == "__main__":
    unittest.main()
