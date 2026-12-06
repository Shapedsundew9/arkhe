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

    def test_summarizes_m4c_char_and_census_reports_with_task_filter(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            cpath = Path(td) / "m4c_char.json"
            cpath.write_text(
                json.dumps(
                    {
                        "seed_offset": 3000,
                        "seeds": 200,
                        "wall_clock_seconds": 702.32,
                        "projected_200_seed_seconds": 702.32,
                        "total_excluded_cases": 0,
                        "total_cert_failures": 0,
                        "total_atomic_mismatches": 0,
                        "total_dag_violations": 0,
                        "total_aliasing_violations": 0,
                        "max_conservation_err": 1.2e-14,
                        "summaries": [
                            {
                                "task_id": "T4_Level2Composite:k2:clean",
                                "seeds": 200,
                                "excluded_cases": 0,
                                "g4c1_pass_count": 200,
                                "g4c2_pass_count": 200,
                                "source_promoted_episodes": 200,
                                "target_wake_macro_calls_episodes": 198,
                                "arm_a_locked_count": 190,
                                "arm_b_locked_count": 188,
                                "arm_c_locked_count": 200,
                                "strict_beat_ab_count": 196,
                                "level2_promoted_episodes": 195,
                                "arm_b_unrelated_retired_count": 180,
                                "arm_c_unrelated_retired_count": 0,
                                "dr58_totals": {"sprout_blocked_max_nodes": 0, "sprout_budget_exhausted": 4},
                                "total_consolidation_budget_exhausted": 0,
                                "tail_metrics": {"g4c4_speedup_ac_median_ticks": 128.0},
                            },
                            {
                                "task_id": "T4_SpatialCA:k1:clean",
                                "seeds": 200,
                                "excluded_cases": 0,
                                "g4c1_pass_count": 200,
                                "g4c2_pass_count": 200,
                                "source_promoted_episodes": 200,
                                "target_wake_macro_calls_episodes": 200,
                                "arm_a_locked_count": 200,
                                "arm_b_locked_count": 200,
                                "arm_c_locked_count": 200,
                                "strict_beat_ab_count": 200,
                                "level2_promoted_episodes": 0,
                                "arm_b_unrelated_retired_count": 195,
                                "arm_c_unrelated_retired_count": 0,
                                "dr58_totals": {"sprout_blocked_max_nodes": 0, "sprout_budget_exhausted": 0},
                                "total_consolidation_budget_exhausted": 0,
                                "tail_metrics": {"g4c3_speedup_ac_median_ticks": 96.0},
                            },
                        ],
                    }
                ),
                encoding="utf-8",
            )
            out_all = ivj.summarize_artifact(cpath)
            self.assertIn("M4C_CHAR: seeds=3000+200 wall=702.32s proj200=11.71m excl=0", out_all)
            self.assertIn("TASK T4_Level2Composite:k2:clean: G4C1=200/200", out_all)
            self.assertIn("BeatAB=196/200 L2=195", out_all)
            self.assertIn("TASK T4_SpatialCA:k1:clean:", out_all)
            self.assertIn("TAIL_METRICS: ALL_FINITE (2 map(s), 2 top-level keys)", out_all)

            out_filt = ivj.summarize_artifact(cpath, task_filter="Level2")
            self.assertIn("TASK T4_Level2Composite:k2:clean:", out_filt)
            self.assertNotIn("TASK T4_SpatialCA:k1:clean:", out_filt)

            cen_path = Path(td) / "m4c_census.json"
            cen_path.write_text(
                json.dumps(
                    {
                        "seed_offset": 0,
                        "seeds": 20,
                        "wall_clock_seconds": 14.5,
                        "projected_200_seed_seconds": 145.0,
                        "total_sprout_blocked_max_nodes": 0,
                        "source_zero_yield_tasks": [],
                        "rows": [{"task_id": "T4_SpatialCA:k1:clean", "yield": 20}],
                    }
                ),
                encoding="utf-8",
            )
            out_cen = ivj.summarize_artifact(cen_path)
            self.assertIn("M4C_CENSUS: seeds=0+20 wall=14.50s proj200=2.42m blocked_max_nodes=0 zero_yield=0", out_cen)
            self.assertIn("ROW T4_SpatialCA:k1:clean: yield=20", out_cen)

    def test_summarizes_pre_m5_diagnostic_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            dpath = Path(td) / "pre_m5_diag.json"
            dpath.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "validation_only": False,
                        "scientific_results": True,
                        "elapsed_seconds": 148.85,
                        "provenance": {
                            "source_commit": "2dc2db4f6a1bae39e988204d0b277d2b642e2311",
                            "git_dirty": False,
                        },
                        "seeds": {"owner": "budget", "seed_offset": 3400, "seeds": 20},
                        "manifest": {"manifest_id": "PRE_M5_WP0B_DIAGNOSTIC_V1", "fnv1a128": "6e0b896cd4116c5fb243d7463788944d"},
                        "points": [
                            {
                                "point_id": "budget_factor_1",
                                "elapsed_seconds": 0.01,
                                "analysis_allowed": True,
                                "case_errors": [],
                                "source_accounting_audit": {
                                    "status": "Failed",
                                    "stop": False,
                                    "source_totals": {
                                        "sprout_blocked_max_nodes": 0,
                                        "sprout_budget_exhausted": 0,
                                        "candidate_list_truncated": 5384,
                                        "lag_horizon_bound": 0,
                                        "ring_period_bound": 0,
                                        "replay_budget_exhausted": 0,
                                        "eval_cap_exhausted": 0,
                                        "episode_envelope_exhausted": 0,
                                        "surgery_cap_exhausted": 0,
                                    },
                                    "target_totals": {
                                        "sprout_blocked_max_nodes": 0,
                                        "sprout_budget_exhausted": 845,
                                        "candidate_list_truncated": 14594,
                                        "lag_horizon_bound": 0,
                                        "ring_period_bound": 0,
                                        "replay_budget_exhausted": 0,
                                        "eval_cap_exhausted": 798,
                                        "episode_envelope_exhausted": 38,
                                        "surgery_cap_exhausted": 9,
                                    },
                                },
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(dpath)
            self.assertIn("commit=2dc2db4f6a1b git_dirty=False", out)
            self.assertIn("PRE_M5_DIAG: owner=budget seeds=3400+20 validation_only=False sci=True wall=148.85s", out)
            self.assertIn("POINT budget_factor_1: audit=Failed stop=False analysis_allowed=True errors=0 wall=0.01s", out)
            self.assertIn("SRC: blocked_max_nodes=0 budget_exhausted=0 cand_trunc=5384", out)
            self.assertIn("TGT: blocked_max_nodes=0 budget_exhausted=845 cand_trunc=14594", out)
            self.assertIn("split[replay=0 eval=798 episode=38 surgery=9]", out)


if __name__ == "__main__":
    unittest.main()
