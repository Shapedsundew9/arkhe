#!/usr/bin/env python3
"""Unit tests for the Antigravity adapter and report (scripts/swarm_audit/adapters/antigravity*.py)."""

from __future__ import annotations

import json
import sys
import tempfile
import types
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit import antigravity_report as _report  # noqa: E402
from swarm_audit import cli as _cli  # noqa: E402
from swarm_audit import ledger as _ledger  # noqa: E402
from swarm_audit.adapters import antigravity as _adapter  # noqa: E402
from swarm_audit.adapters import antigravity_ledger as _aledger  # noqa: E402
from swarm_audit.adapters import antigravity_quota as _quota  # noqa: E402

az = types.SimpleNamespace(
    analyze_swarm=lambda brain, sid, repo_dir: _cli._ag_analyze(Path(brain), sid, repo_dir)[0], compute_weekly_budget=_quota.compute_weekly_budget,
    normalize_read_path=_adapter.normalize_read_path, parse_models_quota_sample=_quota.parse_models_quota_sample,
    render_markdown=_report.render_markdown, render_timeline=_report.render_timeline,
    scan_repo_structure=_adapter.scan_repo_structure,
)


class AnalyzeSwarmTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.brain = Path(self.tmp.name) / "brain"
        self.repo = Path(self.tmp.name) / "repo"
        self.repo.mkdir(parents=True)
        (self.repo / "src").mkdir()
        (self.repo / "src" / "big.rs").write_text(
            "fn x() {}\n" * 500 + "#[cfg(test)]\nmod tests {\n" + "fn t() {}\n" * 450 + "}\n",
            encoding="utf-8",
        )
        (self.repo / "src" / "lib.rs").write_text("pub enum Commands { ExploreM4a, VerifyM4a }\n", encoding="utf-8")
        (self.repo / "docs").mkdir()
        (self.repo / "docs" / "huge.md").write_text(("wide table row " * 40 + "\n") * 100, encoding="utf-8")

        self.swarm_id = "coord-test-1"
        sw_dir = self.brain / self.swarm_id / ".system_generated" / "swarm"
        sw_dir.mkdir(parents=True)
        msg_dir = self.brain / self.swarm_id / ".system_generated" / "messages"
        msg_dir.mkdir(parents=True)

        (sw_dir / "members.json").write_text(
            json.dumps(
                {
                    "title": "Synthetic Audit Swarm",
                    "members": {
                        "coordinator": {
                            "conversation_id": self.swarm_id,
                            "role": "coordinator",
                            "applied_model": "gemini-4-neon-xhigh",
                            "phase": "RUNNING",
                            "killed": False,
                        },
                        "chief-scientist": {
                            "conversation_id": "cs-1",
                            "role": "worker",
                            "applied_model": "gemini-4-carbon-high",
                            "phase": "KILLED",
                            "killed": True,
                        },
                        "worker1": {
                            "conversation_id": "w-1",
                            "role": "worker",
                            "applied_model": "gemini-4-hydrogen-high",
                            "phase": "KILLED",
                            "killed": True,
                        },
                        "monitor": {
                            "conversation_id": "mon-1",
                            "role": "worker",
                            "applied_model": "gemini-4-hydrogen-high",
                            "phase": "RUNNING",
                            "killed": False,
                        },
                    },
                }
            ),
            encoding="utf-8",
        )

        # Board with direct mention, casual mid-body @chief-scientist, oversized post, and [done]
        board_rows = [
            {"seq": 1, "agent": "coordinator", "text": "@worker1 Start task per `@chief-scientist` spec.\n" + ("x" * 3500)},
            {"seq": 2, "agent": "coordinator", "text": "[done] Milestone closed."},
        ]
        (sw_dir / "board.jsonl").write_text("\n".join(json.dumps(r) for r in board_rows) + "\n", encoding="utf-8")

        # 429 error message at 02:00Z resetting in 2h0m0s (-> 04:00Z)
        (msg_dir / "err429.json").write_text(
            json.dumps(
                {
                    "timestamp": "2026-11-25T02:00:00Z",
                    "renderDetails": {"messageTitle": "Error from worker1"},
                    "content": "RESOURCE_EXHAUSTED (code 429): Individual quota reached. Resets in 2h0m0s.",
                }
            ),
            encoding="utf-8",
        )

        # Coordinator transcript: active 01:00 -> 02:00 (with normal 35m benchmark gap 01:10 -> 01:45),
        # then crashed at 02:00 and resumed manually at 06:00 (2h cooldown + 2h post-reset dead wait!)
        self._write_t(
            self.swarm_id,
            [
                {"step_index": 1, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:00:00Z", "model": "gemini-4-neon-xhigh", "input_tokens": 10000, "cache_read_tokens": 0, "output_tokens": 500, "tool_calls": []},
                {"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:45:00Z", "model": "gemini-4-neon-xhigh", "input_tokens": 2000, "cache_read_tokens": 10000, "output_tokens": 200, "tool_calls": []},
                {"step_index": 3, "type": "SYSTEM_MESSAGE", "created_at": "2026-11-25T01:50:00Z", "content": "[quota] model gemini-4-neon-xhigh is low on quota (15% remaining, resets at 2026-11-25T04:00:00Z)"},
                {"step_index": 4, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T02:00:00Z", "model": "gemini-4-neon-xhigh", "input_tokens": 5000, "cache_read_tokens": 12000, "output_tokens": 300, "tool_calls": []},
                {"step_index": 5, "type": "USER_INPUT", "created_at": "2026-11-25T06:00:00Z", "content": "resume"},
                {"step_index": 6, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T06:00:05Z", "model": "gemini-4-neon-xhigh", "input_tokens": 15000, "cache_read_tokens": 0, "output_tokens": 400, "tool_calls": []},
            ],
        )

        # Chief scientist with 1 no-op wake (100K uncached!)
        self._write_t(
            "cs-1",
            [
                {"step_index": 1, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:10:00Z", "model": "gemini-4-carbon-high", "input_tokens": 100000, "cache_read_tokens": 0, "output_tokens": 100, "tool_calls": [{"name": "read_board", "arguments": {}}]},
                {"step_index": 2, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:10:05Z", "model": "gemini-4-carbon-high", "input_tokens": 2000, "cache_read_tokens": 100000, "output_tokens": 50, "tool_calls": [{"name": "swarm_wait", "arguments": {"mentions_only": True}}]},
            ],
        )

        # Worker with 2-strike Rust test grind, 1 compaction, and repeated file read
        self._write_t(
            "w-1",
            [
                {"step_index": 1, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:05:00Z", "model": "gemini-4-hydrogen-high", "input_tokens": 20000, "cache_read_tokens": 0, "output_tokens": 1000, "tool_calls": [{"name": "read_file", "arguments": {"Path": str(self.repo / "src/big.rs")}}, {"name": "edit_file", "arguments": {}}]},
                {"step_index": 2, "type": "GENERIC", "created_at": "2026-11-25T01:06:00Z", "content": "test my_rust_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 3, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:07:00Z", "model": "gemini-4-hydrogen-high", "input_tokens": 5000, "cache_read_tokens": 20000, "output_tokens": 1000, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 4, "type": "SYSTEM_MESSAGE", "created_at": "2026-11-25T01:08:00Z", "content": "finished with result:\ntest my_rust_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 5, "type": "PLANNER_RESPONSE", "created_at": "2026-11-25T01:08:30Z", "model": "gemini-4-hydrogen-high", "input_tokens": 1000, "cache_read_tokens": 25000, "output_tokens": 500, "tool_calls": [{"name": "edit_file", "arguments": {}}]},
                {"step_index": 6, "type": "SYSTEM_MESSAGE", "created_at": "2026-11-25T01:08:45Z", "content": "finished with result:\ntest my_rust_test ... FAILED\nCommand exited with code 101."},
                {"step_index": 7, "type": "CHECKPOINT", "created_at": "2026-11-25T01:09:00Z", "input_tokens": 1000, "cache_read_tokens": 25000, "output_tokens": 500},
            ],
        )

        # Monitor still running after [done]: 1 productive watchdog wake + 1 pure no-op wake
        self._write_t(
            "mon-1",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:00:30Z",
                    "model": "gemini-4-hydrogen-high",
                    "input_tokens": 8000,
                    "cache_read_tokens": 0,
                    "output_tokens": 150,
                    "tool_calls": [
                        {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/swarm_watchdog.py --init"}},
                        {"name": "swarm_wait", "arguments": {"mentions_only": True}},
                    ],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:01:00Z",
                    "model": "gemini-4-hydrogen-high",
                    "input_tokens": 12000,
                    "cache_read_tokens": 0,
                    "output_tokens": 200,
                    "tool_calls": [{"name": "swarm_wait", "arguments": {}}],
                },
            ],
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _write_t(self, cid: str, rows: list[dict]) -> None:
        p = self.brain / cid / ".system_generated" / "logs" / "transcript.jsonl"
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

    def test_analyze_swarm_quantifies_stalls_noop_mentions_grind_and_markdown(self) -> None:
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        wc = rep["wall_clock"]
        self.assertEqual(len(wc["stalls"]), 1)
        self.assertEqual(wc["stalls"][0]["cooldown_s"], 7200)
        self.assertEqual(wc["stalls"][0]["post_reset_wait_s"], 7205)
        self.assertTrue(wc["stalls"][0]["had_429"])

        # Burn rate: 15% -> 0% in 10 min = 1.5%/min
        self.assertEqual(rep["quota"]["burn_rates"][0]["pct_per_min"], 1.5)

        # Casual mid-body mention + oversized post
        self.assertEqual(rep["board"]["casual_midbody_mentions"], {"chief-scientist": 1})
        self.assertEqual(len(rep["board"]["oversized_over_3kb"]), 1)

        # Chief scientist + monitor no-op wakes quantified (monitor watchdog_cmd wake excluded from waste)
        cs = next(a for a in rep["agents"] if a["name"] == "chief-scientist")
        self.assertEqual(cs["noop_wakes"], 1)
        self.assertEqual(cs["noop_unc"], 102000)
        mon = next(a for a in rep["agents"] if a["name"] == "monitor")
        self.assertEqual(mon["wakes"], 2)
        self.assertEqual(mon["noop_wakes"], 1)
        self.assertEqual(mon["noop_unc"], 12000)

        # Worker compaction tokens attributed per agent and rendered in markdown
        w1 = next(a for a in rep["agents"] if a["name"] == "worker1")
        self.assertEqual(w1["cp_unc_in"], 1000)
        self.assertEqual(w1["peak_ctx"], 26000)
        self.assertEqual(w1["pre_first_edit_ctx"], 20000)

        # Grind + compaction + unkilled monitor + file size
        self.assertEqual(len(rep["friction"]["grind_events"]), 1)
        self.assertEqual(rep["friction"]["grind_events"][0]["test"], "my_rust_test")
        self.assertEqual(rep["friction"]["still_running_after_done"], ["monitor"])
        self.assertEqual(rep["friction"]["top_read_files"][0]["lines"], 953)
        self.assertEqual(rep["repo_structure"]["exploratory_clis"], ["ExploreM4a"])
        self.assertEqual(rep["repo_structure"]["truncating_docs"][0]["path"], "docs/huge.md")

        md = az.render_markdown(rep)
        self.assertIn("Synthetic Audit Swarm", md)
        self.assertIn("2h 00m", md)
        self.assertIn("my_rust_test", md)
        self.assertIn("(+1,000 CP)", md)
        self.assertIn("[CHECKPOINT compactions]", md)
        self.assertIn("## 5. Repo Structural, Duplication & Doc Token-Drag Scan", md)

    def test_watchdog_alerts_are_counted_and_pre_edit_context_is_reported(self) -> None:
        swarm_dir = self.brain / self.swarm_id / ".system_generated" / "swarm"
        board_path = swarm_dir / "board.jsonl"
        rows = [json.loads(line) for line in board_path.read_text(encoding="utf-8").splitlines()]
        rows.append(
            {
                "seq": 3,
                "agent": "monitor",
                "text": "[W10_PROGRESS] worker1 +130,000 tok since last first edit (limit 120,000). ACTION=HALT_WORKER",
            }
        )
        board_path.write_text("\n".join(json.dumps(row) for row in rows) + "\n", encoding="utf-8")
        transcript = self.brain / "w-1" / ".system_generated" / "logs" / "transcript.jsonl"
        worker_rows = [json.loads(line) for line in transcript.read_text(encoding="utf-8").splitlines()]
        worker_rows[0]["input_tokens"] = 130_000
        transcript.write_text("\n".join(json.dumps(row) for row in worker_rows) + "\n", encoding="utf-8")
        with transcript.open("a", encoding="utf-8") as handle:
            handle.write(
                json.dumps(
                    {
                        "step_index": 6,
                        "type": "SYSTEM_MESSAGE",
                        "content": "[W11_PREFLIGHT] worker1 has worker preflight status MISSING. ACTION=KILL_WORKER",
                    }
                )
                + "\n"
            )
            handle.write(
                json.dumps(
                    {
                        "step_index": 7,
                        "type": "SYSTEM_MESSAGE",
                        "content": "[W12_BUDGET] main size-budget range failed. ACTION=NOTIFY_COORDINATOR",
                    }
                )
                + "\n"
            )
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        counts = rep["friction"]["watchdog_alert_counts"]
        self.assertEqual(counts, {"W10_PROGRESS": 1, "W11_PREFLIGHT": 1, "W12_BUDGET": 1})
        self.assertEqual(rep["friction"]["watchdog_alert_total"], 3)
        md = az.render_markdown(rep)
        self.assertIn("Watchdog W1-W12 alerts", md)
        self.assertIn("Pre-First-Edit Context >120K Cap", md)

    def test_worktree_normalization_named_cfg_test_manual_pause_and_pre_refactor_receipt(self) -> None:
        # Add Rust file with named #[cfg(test)] mod phase2a_tests + canonical pre_m4c refactor receipt
        (self.repo / "src" / "named_tests.rs").write_text(
            "pub fn f() {}\n" * 600
            + "#[cfg(test)]\nmod phase2a_tests {\n"
            + "    fn t() {}\n" * 450
            + "}\n",
            encoding="utf-8",
        )
        ev = self.repo / "docs" / "evidence" / "m4b"
        ev.mkdir(parents=True, exist_ok=True)
        (ev / "retained_baselines_pre_m4c_refactor.json").write_text("{}", encoding="utf-8")

        rs = az.scan_repo_structure(self.repo)
        self.assertIsNotNone(rs)
        assert rs is not None
        # Named #[cfg(test)] module must be counted accurately (not 0L!)
        nt = next(m for m in rs["monolith_rs"] if m["path"] == "src/named_tests.rs")
        self.assertEqual(nt["prod_lines"], 600)
        self.assertGreaterEqual(nt["inline_test_lines"], 450)
        # Canonical pre-milestone refactor receipt must NOT be flagged prunable
        self.assertEqual(rs["deletable_evidence_jsons"], 0)

        # Worktree path normalization strips /worktrees/<id>/swarm-<worker>/ and quotes
        self.assertEqual(
            az.normalize_read_path(
                '"/home/vscode/.gemini/antigravity-cli/worktrees/fdd64ebf/swarm-phase3c-abc/src/harness/t4_tasks.rs"',
                self.repo,
            ),
            "src/harness/t4_tasks.rs",
        )

        # Manual-pause stall reset extracted from coordinator schedule prompt when no [quota] warning fired
        self._write_t(
            self.swarm_id,
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-12-05T06:12:35Z",
                    "model": "gemini-4-neon-xhigh",
                    "input_tokens": 5000,
                    "cache_read_tokens": 10000,
                    "output_tokens": 200,
                    "tool_calls": [
                        {
                            "name": "schedule",
                            "arguments": {
                                "DurationSeconds": 10597,
                                "Prompt": "[quota-resume] 5h quota window refreshed (2026-12-05T09:06:13Z).",
                            },
                        }
                    ],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-12-05T09:09:26Z",
                    "model": "gemini-4-neon-xhigh",
                    "input_tokens": 15000,
                    "cache_read_tokens": 0,
                    "output_tokens": 200,
                    "tool_calls": [],
                },
            ],
        )
        # Clear 429 file so stall relies solely on schedule reset hint
        for mp in (self.brain / self.swarm_id / ".system_generated" / "messages").glob("*.json"):
            mp.unlink()
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        st = rep["wall_clock"]["stalls"][-1]
        self.assertEqual(st["reset_utc"], "2026-12-05T09:06:13Z")
        self.assertGreater(st["cooldown_s"], 9000)
        self.assertLess(st["post_reset_wait_s"], 300)

    def test_models_quota_timeline_weekly_cap_and_cross_swarm_budget(self) -> None:
        self._write_t(
            self.swarm_id,
            [
                {
                    "step_index": 1,
                    "type": "GENERIC",
                    "created_at": "2026-12-10T02:00:00Z",
                    "content": json.dumps(
                        {
                            "models": ["gemini-4-hydrogen-medium"],
                            "quotas": {
                                "gemini-4-hydrogen-medium": {
                                    "quota_remaining": "100%",
                                    "quota_resets": "2026-12-10T07:00:00Z",
                                }
                            },
                        }
                    ),
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-12-10T02:10:00Z",
                    "model": "gemini-4-hydrogen-high",
                    "input_tokens": 1_000_000,
                    "cache_read_tokens": 20_000_000,
                    "output_tokens": 100_000,
                    "tool_calls": [],
                },
                {
                    "step_index": 3,
                    "type": "GENERIC",
                    "created_at": "2026-12-10T02:20:00Z",
                    "content": json.dumps(
                        {
                            "models": ["gemini-4-hydrogen-medium"],
                            "quotas": {
                                "gemini-4-hydrogen-medium": {
                                    "quota_remaining": "89%",
                                    "quota_resets": "2026-12-10T07:00:00Z",
                                }
                            },
                        }
                    ),
                },
                {
                    "step_index": 4,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-12-10T02:25:00Z",
                    "model": "gemini-4-carbon-high",
                    "input_tokens": 200_000,
                    "cache_read_tokens": 4_000_000,
                    "output_tokens": 100_000,
                    "tool_calls": [],
                },
                {
                    "step_index": 5,
                    "type": "GENERIC",
                    "created_at": "2026-12-10T02:35:00Z",
                    "content": json.dumps(
                        {
                            "models": ["gemini-4-carbon-high"],
                            "quotas": {
                                "gemini-4-carbon-high": {
                                    "quota_remaining": "53%",
                                    "quota_resets": "2026-12-10T07:00:00Z",
                                }
                            },
                        }
                    ),
                },
                {
                    "step_index": 6,
                    "type": "GENERIC",
                    "created_at": "2026-12-10T07:02:00Z",
                    "content": json.dumps(
                        {
                            "models": ["gemini-4-hydrogen-medium"],
                            "quotas": {
                                "gemini-4-hydrogen-medium": {
                                    "quota_remaining": "9%",
                                    "quota_resets": "2026-12-13T16:41:07Z",
                                }
                            },
                        }
                    ),
                },
            ],
        )
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        self.assertEqual(len(rep["quota"]["models_samples"]), 4)
        self.assertEqual(len(rep["quota"]["weekly_caps"]), 1)
        self.assertEqual(rep["quota"]["weekly_caps"][0]["pct"], 9)
        cfit = rep["quota"]["calibration_fit"]
        self.assertIsNotNone(cfit)
        self.assertGreater(cfit["carbon_to_hydrogen_ratio"], 8.0)
        md = az.render_markdown(rep)
        self.assertIn("WEEKLY_CAP detected", md)
        self.assertIn("Empirical fit", md)

        wk = az.compute_weekly_budget(self.brain, "2026-12-10T00:00:00Z", repo_dir=self.repo)
        self.assertEqual(len(wk["swarms"]), 1)
        self.assertGreater(wk["total_pts"], 40.0)

        # Unrelated gemini-4-argon-high must be ignored in parse_models_quota_sample
        argon_json = json.dumps(
            {
                "models": ["gemini-4-argon-high", "gemini-4-hydrogen-medium"],
                "quotas": {
                    "gemini-4-argon-high": {"quota_remaining": "40%", "quota_resets": "2026-12-20T00:00:00Z"},
                    "gemini-4-hydrogen-medium": {"quota_remaining": "92%", "quota_resets": "2026-12-10T07:00:00Z"},
                },
            }
        )
        self.assertEqual(
            az.parse_models_quota_sample(argon_json),
            (92, "2026-12-10T07:00:00Z", "gemini-4-hydrogen-medium"),
        )

    def test_ledger_totals_match_the_report_and_round_trip(self) -> None:
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        run = _aledger.build_ledger(self.brain, self.swarm_id)
        self.assertEqual((run.harness, run.run_id, run.cache_model), ("antigravity", self.swarm_id, "soft"))
        self.assertTrue({"message_bus", "live_quota"} <= _adapter.CAPABILITIES)
        for a in rep["agents"]:
            calls = [c for c in run.calls if c.agent_id == a["name"]]
            self.assertEqual(len(calls), a["calls"], a["name"])
            self.assertEqual(sum(c.in_ for c in calls), a["unc_in"], a["name"])
            self.assertEqual(sum(c.cr for c in calls), a["cache"], a["name"])
            self.assertEqual(sum(c.out for c in calls), a["out"], a["name"])
            self.assertEqual(len([s for s in run.signals if s.agent_id == a["name"] and s.type == "compaction"]),
                             a["compactions"], a["name"])
        self.assertEqual(len(run.messages), rep["board"]["posts"])
        self.assertEqual(sum(m.bytes for m in run.messages), rep["board"]["total_bytes"])
        self.assertEqual(sum(len(m.midbody_mentions) for m in run.messages),
                         sum(rep["board"]["casual_midbody_mentions"].values()))
        path = _ledger.write_ledger(run, Path(self.tmp.name) / "rt.json.gz")
        self.assertEqual(_ledger.read_ledger(path), run)

    def test_ledger_populates_tool_event_end_for_sync_and_background_tools(self) -> None:
        self._write_t(
            "w-1",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:05:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 10000,
                    "cache_read_tokens": 0,
                    "output_tokens": 200,
                    "tool_calls": [
                        {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/check_strategy_tables.py"}},
                        {"name": "run_command", "arguments": {"CommandLine": "cargo test --lib foo"}},
                    ],
                },
                {
                    "step_index": 2,
                    "type": "GENERIC",
                    "created_at": "2026-11-25T01:05:04Z",
                    "content": "Created At: 2026-11-25T01:05:04Z\nCompleted At: 2026-11-25T01:05:11Z\nCommand exited with code 0.",
                },
                {
                    "step_index": 3,
                    "type": "GENERIC",
                    "created_at": "2026-11-25T01:05:05Z",
                    "content": (
                        "Created At: 2026-11-25T01:05:05Z\n"
                        "Tool is running as a background task with task id: w-1/task-3\n"
                        "Task Description: cargo test --lib foo"
                    ),
                },
                {
                    "step_index": 4,
                    "type": "SYSTEM_MESSAGE",
                    "created_at": "2026-11-25T01:06:28Z",
                    "content": (
                        "[Message] timestamp=2026-11-25T01:06:28Z sender=w-1/task-3 priority=MESSAGE_PRIORITY_HIGH\n"
                        "Task w-1/task-3 finished with result:\nCommand exited with code 0."
                    ),
                },
            ],
        )
        run = _aledger.build_ledger(self.brain, self.swarm_id)
        w1_events = [e for e in run.tool_events if e.agent_id == "worker1"]
        self.assertEqual(len(w1_events), 2)
        sync_ev, bg_ev = w1_events
        self.assertIsNotNone(sync_ev.end)
        self.assertAlmostEqual((sync_ev.end or 0.0) - (sync_ev.ts or 0.0), 7.0, places=2)
        self.assertIsNotNone(bg_ev.end)
        self.assertAlmostEqual((bg_ev.end or 0.0) - (bg_ev.ts or 0.0), 83.0, places=2)

    def test_timeline_renders_member_prefix_and_board_and_rejects_unknown(self) -> None:
        tl = az.render_timeline(self.brain, self.swarm_id, "work")
        self.assertIn("`worker1`", tl)
        self.assertIn("CHECKPOINT", tl)
        self.assertIn("Command exited with code 101", tl)
        board_tl = az.render_timeline(self.brain, self.swarm_id, "board")
        self.assertIn("#1", board_tl)
        self.assertIn("[done] Milestone closed.", board_tl)
        with self.assertRaises(SystemExit) as ctx:
            az.render_timeline(self.brain, self.swarm_id, "nonexistent")
        self.assertIn("AUDIT_FAIL", str(ctx.exception))

    def test_w1_to_w12_alerts_and_parity_anomalies_are_detected(self) -> None:
        # Coordinator reads src/, merges without a subsequent verifier, and monitor posts W8/W9 alerts.
        swarm_dir = self.brain / self.swarm_id / ".system_generated" / "swarm"
        board_path = swarm_dir / "board.jsonl"
        board_rows = [json.loads(line) for line in board_path.read_text(encoding="utf-8").splitlines()]
        board_rows.append({"seq": 3, "agent": "monitor", "text": "[W8_PAUSE] Gemini quota at 22%."})
        board_rows.append({"seq": 4, "agent": "monitor", "text": "[W9_MONITOR_RESET] monitor hit 42,000 ctx."})
        board_path.write_text("\n".join(json.dumps(r) for r in board_rows) + "\n", encoding="utf-8")

        self._write_t(
            self.swarm_id,
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:00:00Z",
                    "model": "gemini-4-neon-xhigh",
                    "input_tokens": 10000,
                    "cache_read_tokens": 0,
                    "output_tokens": 200,
                    "tool_calls": [
                        {"name": "read_file", "arguments": {"Path": str(self.repo / "src/big.rs")}},
                        {"name": "run_command", "arguments": {"CommandLine": "python3 scripts/swarm_merge.py branch-a"}},
                    ],
                },
            ],
        )
        # Worker runs unscoped `cargo test`, exceeds 300K ceiling, and hits a mid-session cache miss after 5m wait.
        self._write_t(
            "w-1",
            [
                {
                    "step_index": 1,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:05:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 100_000,
                    "cache_read_tokens": 0,
                    "output_tokens": 500,
                    "tool_calls": [{"name": "run_command", "arguments": {"CommandLine": "cargo test --locked"}}],
                },
                {
                    "step_index": 2,
                    "type": "PLANNER_RESPONSE",
                    "created_at": "2026-11-25T01:11:00Z",
                    "model": "gemini-helium-high",
                    "input_tokens": 300_000,
                    "cache_read_tokens": 10_000,
                    "output_tokens": 500,
                    "tool_calls": [],
                },
            ],
        )
        rep = az.analyze_swarm(self.brain, self.swarm_id, repo_dir=self.repo)
        self.assertEqual(rep["friction"]["watchdog_alert_counts"].get("W8_PAUSE"), 1)
        self.assertEqual(rep["friction"]["watchdog_alert_counts"].get("W9_MONITOR_RESET"), 1)
        codes = {(a["code"], a["agent"]) for a in rep["findings"]}
        self.assertIn(("MODEL_DRIFT", "coordinator"), codes)
        self.assertIn(("CTX_OVER_MAX", "worker1"), codes)
        self.assertIn(("CACHE_MISS", "worker1"), codes)
        self.assertIn(("WORKER_FULL_SUITE", "worker1"), codes)
        self.assertIn(("COORD_CONTRACT_READ", "coordinator"), codes)
        self.assertIn(("NO_VERIFIER", "coordinator"), codes)
        md = az.render_markdown(rep)
        self.assertIn("Anomalies (ranked", md)
        self.assertIn("CACHE_MISS", md)


if __name__ == "__main__":
    unittest.main()
