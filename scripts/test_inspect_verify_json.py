#!/usr/bin/env python3
"""Unit tests for scripts/inspect_verify_json.py."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import inspect_verify_json as ivj  # noqa: E402


class InspectVerifyJsonTests(unittest.TestCase):
    def test_summarizes_verify_report_and_flags_null_tail_metrics(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            vpath = Path(td) / "verify_sample.json"
            vpath.write_text(
                json.dumps(
                    {
                        "provenance": {
                            "git_commit_sha": "abcdef1234567890",
                            "git_dirty": False,
                            "source_tree_fnv1a128": "deadbeef",
                            "cargo_lock_fnv1a128": "cafebabe",
                        },
                        "overall_passed": True,
                        "seed_offset": 60100,
                        "banks": 5,
                        "seeds_per_bank": 20,
                        "excluded_cases": 0,
                        "wall_clock_seconds": 12.5,
                        "cliff_counters": {"sprout_blocked_max_nodes": 0, "sprout_budget_exhausted": 3},
                        "gates": [
                            {
                                "gate": "G4B.1",
                                "passed": True,
                                "excluded_cases": 0,
                                "passed_cases": 1600,
                                "total_cases": 1600,
                                "stratified": {
                                    "clean": {
                                        "passed": True,
                                        "pooled_multi_bank": {
                                            "pooled": {
                                                "total_trials": 800,
                                                "total_successes": 800,
                                                "lower_bound_99": 0.9943,
                                            }
                                        },
                                    },
                                    "noisy": {
                                        "passed": True,
                                        "pooled_multi_bank": {
                                            "pooled": {
                                                "total_trials": 800,
                                                "total_successes": 798,
                                                "lower_bound_99": 0.9895,
                                            }
                                        },
                                    },
                                },
                            }
                        ],
                        "strata": [
                            {"stratum": "clean", "tail_metrics": {"p99_regret": 0.0, "max_tick_diff": 0}},
                        ],
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(vpath, show_tails=True)
            self.assertIn("commit=abcdef123456 git_dirty=False src_fnv1a128=deadbeef", out)
            self.assertIn("overall_passed=True seeds=60100+5x20 excl=0 blocked_max_nodes=0", out)
            self.assertIn("GATE G4B.1: PASS (1600/1600, excl=0) | Clean[800/800 CP99=0.9943 PASS]", out)
            self.assertIn("TAIL_METRICS: ALL_FINITE", out)
            self.assertIn("TAIL [stratum:clean]: p99_regret=0, max_tick_diff=0", out)

            # Inject a null tail_metric and confirm non-finite detection
            bad_doc = json.loads(vpath.read_text(encoding="utf-8"))
            bad_doc["strata"][0]["tail_metrics"]["bad_metric"] = None
            vpath.write_text(json.dumps(bad_doc), encoding="utf-8")
            out_bad = ivj.summarize_artifact(vpath)
            self.assertIn("TAIL_METRICS: NON-FINITE/NULL", out_bad)
            self.assertIn("bad_metric", out_bad)

    def test_summarizes_retained_baselines_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            rbpath = Path(td) / "retained_baselines.json"
            rbpath.write_text(
                json.dumps(
                    {
                        "passed": True,
                        "tier": "standard",
                        "require_clean": True,
                        "live_provenance": {
                            "git_commit_sha": "2022f8b000000000",
                            "git_dirty": False,
                            "source_tree_fnv1a128": "504b7e13",
                            "cargo_lock_fnv1a128": "8d29cd24",
                        },
                        "golden_traces": {"skipped": False, "passed": True},
                        "errors": [],
                        "suites": {
                            "m4b": {
                                "passed": True,
                                "excluded_cases": 0,
                                "cliff_counters": {"sprout_blocked_max_nodes": 0, "sprout_budget_exhausted": 10},
                                "gates": [{"gate": "G4B.1", "passed": True}],
                                "tail_metrics": {"max_ratio": 1.0},
                            }
                        },
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(rbpath)
            self.assertIn("BASELINES: passed=True tier=standard require_clean=True golden_traces=PASS", out)
            self.assertIn("SUITE m4b: passed=True excl=0 blocked_max_nodes=0 budget_exhausted=10 gates=1/1", out)
            self.assertIn("TAIL_METRICS: ALL_FINITE", out)

    def test_missing_counters_reported_as_missing_not_zero(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            vpath = Path(td) / "verify_old_receipt.json"
            vpath.write_text(
                json.dumps(
                    {
                        "overall_passed": True,
                        "cliff_counters": {"sprout_blocked_max_nodes": 0, "lag_horizon_bound": 0},
                        "gates": [{"gate": "G2A.1", "passed": True}],
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(vpath)
            self.assertIn("excl=missing blocked_max_nodes=0 budget_exhausted=missing", out)
            self.assertIn("BOUNDS: cand_trunc=missing lag_bound=0 ring_bound=missing", out)
            self.assertIn("split=missing", out)
            self.assertIn("GATE G2A.1: PASS (-, excl=missing)", out)

            rbpath = Path(td) / "retained_baselines.json"
            rbpath.write_text(
                json.dumps(
                    {
                        "passed": True,
                        "golden_traces": {"skipped": True},
                        "suites": {
                            "m2a": {
                                "passed": True,
                                "excluded_cases": 0,
                                "cliff_counters": {
                                    "sprout_blocked_max_nodes": 0,
                                    "sprout_budget_exhausted": 5,
                                    "replay_budget_exhausted": 2,
                                },
                            },
                            "m2b": {
                                "passed": True,
                                "excluded_cases": 0,
                                "cliff_counters": {"sprout_blocked_max_nodes": 0},
                            },
                        },
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(rbpath)
            self.assertIn("SUITE m2b: passed=True excl=0 blocked_max_nodes=0 budget_exhausted=missing", out)
            self.assertIn("split[replay=2 eval=missing episode=missing surgery=missing]", out)
            self.assertIn("sprout_blocked_max_nodes=0 ", out)
            self.assertIn("sprout_budget_exhausted=5 (partial: 1 missing)", out)
            self.assertIn("candidate_list_truncated=missing", out)

    def test_inspects_nested_task_and_arm_tail_metrics(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            vpath = Path(td) / "verify_sample.json"
            task = {"task_label": "clean-task", "tail_metrics": {"max_error": 1.0}}
            arm_task = {"task_label": "arm-task", "tail_metrics": {"min_gain": 2.0}}
            report = {
                "gates": [{
                    "gate": "G4A.5",
                    "stratified": {"clean": {"tasks": [task]}},
                    "sa_audit": {"stratified": {"noisy": {"tasks": [arm_task]}}},
                }],
            }
            vpath.write_text(json.dumps(report), encoding="utf-8")
            out = ivj.summarize_artifact(vpath, show_tails=True)
            self.assertIn("TAIL_METRICS: ALL_FINITE (2 map(s), 2 top-level keys)", out)
            self.assertIn("max_error=1", out)
            self.assertIn("min_gain=2", out)

            for invalid in (None, True, "not numeric"):
                with self.subTest(invalid=invalid):
                    arm_task["tail_metrics"]["min_gain"] = invalid
                    vpath.write_text(json.dumps(report), encoding="utf-8")
                    out_bad = ivj.summarize_artifact(vpath)
                    self.assertIn("TAIL_METRICS: NON-FINITE/NULL", out_bad)
                    self.assertIn("min_gain", out_bad)

            arm_task["tail_metrics"] = None
            vpath.write_text(json.dumps(report), encoding="utf-8")
            out_bad = ivj.summarize_artifact(vpath)
            self.assertIn("TAIL_METRICS: NON-FINITE/NULL", out_bad)
            self.assertIn("tail_metrics=None", out_bad)


if __name__ == "__main__":
    unittest.main()
