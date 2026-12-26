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
                            "rustc_version": "rustc 1.99.1",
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
                                "provenance": {"rustc_version": "rustc 1.100.1"},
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
            self.assertIn("rustc=1.100.1", next(ln for ln in out.splitlines() if "SUITE m4b:" in ln))
            self.assertIn("rustc=?", next(ln for ln in out.splitlines() if ln.startswith("PROVENANCE:")))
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

    def test_reporting_counters_shown_only_when_present(self) -> None:
        cc = {"max_nodes_block_masked": 4, "lock_guard_short_buffer": 2}
        out = ivj._fmt_bound_counters(cc)
        self.assertIn("masked=4 short_buf=2", out)
        self.assertNotIn("guard_block", out)
        self.assertNotIn("masked", ivj._fmt_bound_counters({}))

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

    def test_failed_gates_and_generic_task_filter_across_m3_m4b_m4c(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            m4b_path = Path(td) / "probe_m4b.json"
            m4b_path.write_text(
                json.dumps(
                    {
                        "overall_passed": False,
                        "excluded_cases": 0,
                        "cliff_counters": {"sprout_blocked_max_nodes": 0, "sprout_budget_exhausted": 0},
                        "gates": [
                            {
                                "gate": "G4B.3",
                                "passed": False,
                                "excluded_cases": 0,
                                "passed_cases": 22,
                                "total_cases": 60,
                                "failures": [
                                    "G4B.3 specificity violation on SP:Period6_LagRedundancy:k2:clean: installed_macros=20",
                                    "G4B.3 failed on SP:MV_Periodic:k2:noisy: qual_h7=false",
                                ],
                            }
                        ],
                        "tasks": [
                            {
                                "task_id": "SP:Period6_LagRedundancy:k2:clean",
                                "seeds_total": 20,
                                "g4b1": {"raw_parity_pass_episodes": 20},
                                "g4b2": {"installed_macros_total": 20, "total_certificate_failures": 0},
                                "g4b3": {"qualifying_h7_pass_episodes": 20},
                                "g4b4": {
                                    "delta_ac_total_bits": {"mean": -476.7},
                                    "delta_bc_total_bits": {"mean": 12.5},
                                    "target_kt_regret_ca_bits": {"mean": 0.0},
                                },
                            },
                            {
                                "task_id": "SP:MV_Periodic:k2:noisy",
                                "seeds_total": 20,
                                "g4b1": {"raw_parity_pass_episodes": 20},
                                "g4b2": {"installed_macros_total": 0, "total_certificate_failures": 0},
                                "g4b3": {"qualifying_h7_pass_episodes": 0},
                                "g4b4": {
                                    "delta_ac_total_bits": {"mean": 93.0},
                                    "delta_bc_total_bits": {"mean": 0.0},
                                    "target_kt_regret_ca_bits": {"mean": 1.65},
                                },
                            },
                        ],
                    }
                ),
                encoding="utf-8",
            )
            out_fg = ivj.summarize_artifact(m4b_path, failed_gates=True)
            self.assertIn("FAILURES G4B.3 (2 matched / 2 total):", out_fg)
            self.assertIn("TASK SP:Period6_LagRedundancy:k2:clean: G4B1=20/20 Inst=20", out_fg)
            self.assertIn("dAC=-476.70", out_fg)
            self.assertIn("TASK SP:MV_Periodic:k2:noisy: G4B1=20/20 Inst=0", out_fg)

            out_tf = ivj.summarize_artifact(m4b_path, task_filter="Period6")
            self.assertIn("SP:Period6_LagRedundancy:k2:clean", out_tf)
            self.assertNotIn("SP:MV_Periodic:k2:noisy", out_tf)

    def test_summarizes_explore_m5_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            m5_path = Path(td) / "explore_m5.json"
            m5_path.write_text(
                json.dumps(
                    {
                        "provenance": {
                            "git_commit_sha": "0699f94abcdef0",
                            "git_dirty": False,
                            "source_tree_fnv1a128": "12345678",
                            "cargo_lock_fnv1a128": "87654321",
                        },
                        "mode": "all",
                        "seed_offset": 0,
                        "banks": 1,
                        "seeds_per_bank": 20,
                        "wall_clock_seconds": 15.0,
                        "t_20_seconds": 15.0,
                        "common_stream_digest_all_identical": True,
                        "max_tick_diff": 0,
                        "max_conservation_err": 1.2e-14,
                        "cliff_counters": {
                            "sprout_blocked_max_nodes": 0,
                            "sprout_budget_exhausted": 0,
                        },
                        "accounting_audit": {"status": "Clear"},
                        "before_after": {
                            "cells": 2,
                            "total_lock_wtl_preq_vs_legacy": {
                                "a_wins": 10,
                                "ties": 8,
                                "b_wins": 2,
                                "both_never_locked": 1,
                            },
                            "rows": [
                                {
                                    "task_id": "BA:M4cCounter:k4:q=0.01",
                                    "legacy_lock_rate": 0.5,
                                    "legacy_median_t_lock": 300,
                                    "prequential_lock_rate": 1.0,
                                    "prequential_median_t_lock": 210,
                                }
                            ],
                        },
                        "w1_factorial": {
                            "cells": 2,
                            "clean_lock_wtl_native_vs_bitsliced": {"a_wins": 18, "ties": 2, "b_wins": 0},
                            "noisy_lock_wtl_native_vs_bitsliced": {"a_wins": 15, "ties": 4, "b_wins": 1},
                            "clean_mdl_wtl_native_vs_bitsliced": {"a_wins": 19, "ties": 1, "b_wins": 0},
                            "noisy_mdl_wtl_native_vs_bitsliced": {"a_wins": 16, "ties": 3, "b_wins": 1},
                            "rows": [],
                        },
                        "g53b_ablation": {
                            "cells": 1,
                            "total_lock_wtl_graded_vs_binary": {"a_wins": 7, "ties": 10, "b_wins": 3},
                            "total_mdl_wtl_graded_vs_binary": {"a_wins": 9, "ties": 9, "b_wins": 2},
                            "rows": [],
                        },
                        "k8_audit": {
                            "tasks": 4,
                            "exact_all_deterministic": True,
                            "sampled_all_deterministic": True,
                            "max_learner_conservation_err": 2.0e-15,
                            "max_probe_exact_eqz_err": 1.0e-16,
                            "max_probe_sampled_eqz_err": 0.12,
                            "total_exact_runtime_us": 400,
                            "total_sampled_runtime_us": 250,
                        },
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(m5_path, task_filter="M4cCounter")
            self.assertIn("EXPLORE_M5: mode=all seeds=0+1x20 wall=15.00s t_20=15.00s digest_ok=True", out)
            self.assertIn("BEFORE_AFTER: cells=2 preq_vs_legacy_wtl=10/8/2 (both_never=1)", out)
            self.assertIn("BA BA:M4cCounter:k4:q=0.01: leg=0.50(300) preq=1.00(210)", out)
            self.assertIn("W1_FACTORIAL: cells=2 clean_lock_wtl=18/2/0", out)
            self.assertIn("G53B_ABLATION: cells=1 lock_wtl=7/10/3", out)
            self.assertIn("K8_AUDIT: tasks=4 exact_det=True sampled_det=True", out)

    def test_summarizes_verify_m5_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            v5_path = Path(td) / "verify_m5.json"
            v5_path.write_text(
                json.dumps(
                    {
                        "provenance": {
                            "git_commit_sha": "46c6dcfabcdef0",
                            "git_dirty": False,
                            "source_tree_fnv1a128": "aaaaaaaa",
                            "cargo_lock_fnv1a128": "bbbbbbbb",
                        },
                        "overall_passed": True,
                        "seed_offset": 4200,
                        "banks": 10,
                        "seeds_per_bank": 20,
                        "excluded_cases": 0,
                        "wall_clock_seconds": 120.5,
                        "cliff_counters": {
                            "sprout_blocked_max_nodes": 0,
                            "sprout_budget_exhausted": 0,
                            "candidate_list_truncated": 10,
                            "lag_horizon_bound": 0,
                            "ring_period_bound": 0,
                            "consolidation_budget_exhausted": 0,
                            "replay_budget_exhausted": 0,
                            "eval_cap_exhausted": 0,
                            "episode_envelope_exhausted": 0,
                            "surgery_cap_exhausted": 0,
                        },
                        "gates": [
                            {
                                "gate": "G5.1",
                                "passed": True,
                                "excluded_cases": 0,
                                "passed_cases": 11400,
                                "total_cases": 11400,
                                "stratified": {
                                    "clean": {
                                        "passed": True,
                                        "tasks": [
                                            {
                                                "task_label": "W1:T1_Affine:k4:clean",
                                                "passed": True,
                                                "tail_metrics": {
                                                    "g51_max_tick_diff": 0.0,
                                                    "g51_max_conservation_err": 1e-13,
                                                    "consolidation_budget_exhausted": 0.0,
                                                },
                                            }
                                        ],
                                    }
                                },
                            }
                        ],
                        "paired_effect_audit": {
                            "passed": True,
                            "clean": {
                                "passed": True,
                                "superiority": [
                                    {
                                        "hypothesis_id": "G5.3a:t_lock:W1:T1_Affine:k4:clean",
                                        "passed": True,
                                        "wins": 200,
                                        "ties": 0,
                                        "losses": 0,
                                        "sign_test_p_value": 1e-10,
                                        "hl_lcb": 50.0,
                                    }
                                ],
                                "non_inferiority": [
                                    {
                                        "hypothesis_id": "G5.3a:kt_ni:W1:T1_Affine:k4:clean",
                                        "passed": True,
                                        "failures": 0,
                                        "n_units": 200,
                                        "cp_upper_bound": 0.02,
                                    }
                                ],
                            },
                        },
                        "source_accounting_audit": {
                            "status": "Clear",
                            "coverage_complete": True,
                            "telemetry_complete": True,
                            "stop": False,
                        },
                    }
                ),
                encoding="utf-8",
            )
            out = ivj.summarize_artifact(v5_path, show_tails=True)
            self.assertIn("overall_passed=True seeds=4200+10x20 excl=0 blocked_max_nodes=0", out)
            self.assertIn("consol_exh=0", out)
            self.assertIn("GATE G5.1: PASS (11400/11400, excl=0)", out)
            self.assertIn("PAIRED_EFFECT_AUDIT: passed=True Clean[sup=1/1 ni=1/1 passed=True]", out)
            self.assertIn("SOURCE_ACCOUNTING: status=Clear cov=True tel=True stop=False", out)
            self.assertIn("TAIL_METRICS: ALL_FINITE", out)

    def test_summarizes_explore_m6_report_with_per_cell_f1_to_f4_table(self) -> None:
        cell = {
            "task": "C1",
            "width_bits": 2,
            "regime": "clean",
            "seeds": 20,
            "f1": {"rate_wake": 1.0, "rate_sleep_a": 0.9, "rate_sleep_b": 0.95, "rate_pooled": 0.95},
            "f2": {"mean_bits_per_symbol": 1.985, "p95_bits_per_symbol": 2.01},
            "f3": {
                "schedules": [
                    {"schedule": "X-U", "runs": 18, "recovered": 9, "rate": 0.5, "mean_causal_regret": 0.4},
                    {"schedule": "X-O", "runs": 18, "recovered": 12, "rate": 0.667, "mean_causal_regret": 0.2},
                ],
                "x_runs": 18,
                "x_censored": 2,
                "any_schedule_rate": 0.7,
            },
            "f4": {"mean_x": 1.5, "max_x": 3, "mean_passive": 1.0},
            "sprout_blocked_max_nodes": 0,
            "cliff": {},
            "wall_seconds": 12.0,
        }
        other = dict(cell, task="C3", f3={"schedules": [], "x_runs": 0, "x_censored": 20, "any_schedule_rate": None})
        report = {
            "suite": "explore-m6",
            "mode": "feasibility",
            "horizon": 2000,
            "seed_offset": 0,
            "seeds_per_bank": 20,
            "banks": 1,
            "threads_used": 4,
            "cells": [cell, other],
            "totals": {
                "seeds": 20,
                "cells": 2,
                "sprout_blocked_max_nodes": 0,
                "cliff": {"sprout_blocked_max_nodes": 0},
                "cpu_seconds": 24.0,
                "wall_clock_seconds": 6.0,
                "t_20_projection_seconds": 6.0,
                "t_20_within_gate": True,
            },
            "records": [],
        }
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "explore_m6.json"
            path.write_text(json.dumps(report), encoding="utf-8")
            out = ivj.summarize_artifact(path)
            self.assertIn("EXPLORE_M6: mode=feasibility seeds=0+1x20 horizon=2000", out)
            self.assertIn("t20=6.0s within_gate=True", out)
            self.assertIn("CELL C1/k2/clean n=20", out)
            self.assertIn("F1[W=1.00 A=0.90 B=0.95 pooled=0.95]", out)
            self.assertIn("F2[mean=1.985 p95=2.010]", out)
            self.assertIn("F3[X-U=9/18 X-O=12/18 any=0.70 censored=2]", out)
            self.assertIn("F4[mean=1.50 max=3]", out)
            self.assertIn("CELL C3/k2/clean", out)
            self.assertIn("any=n/a censored=20", out)
            filtered = ivj.summarize_artifact(path, task_filter="C3")
            self.assertNotIn("CELL C1/", filtered)
            self.assertNotIn("ACTIVE", out)

            report["mode"] = "active"
            report["active"] = self._explore_m6_active()
            path.write_text(json.dumps(report), encoding="utf-8")
            out = ivj.summarize_artifact(path)
            self.assertIn("promotions=not exercised hard_check_violations=1", out)
            self.assertIn("VIOLATION C3/k2/clean seed=3 arm=I: clean_c3_refutation", out)
            self.assertIn("ACTIVE_CELL C3/k4/noisy_q0.025 N=20 eligible=4/20", out)
            self.assertIn("NON-GATING", out)
            self.assertIn("EARLY seed=7 arm=I first_action=12 twin_lock=None", out)
            self.assertIn("cliff: lag_deepening_steps=6", out)
            self.assertIn("not_probed[no_lock=1 no_budget=2 other=0]", out)
            self.assertIn("latency[obs=3 cens=14 med=n/a max=9]", out)
            self.assertIn("split_only=1", out)
            self.assertIn("false_refutations=1 units=1 L_min=10.00 bound=9.8e-04", out)
            self.assertIn("I-P-S(S-A) n=20 causal[mean=-0.500 med=-0.400 worst=0.100@5] passive[n/a]", out)
            self.assertIn("I-X-U* n=0 causal[n/a]", out)

    def test_summarizes_c4_tests_x_db_periods_and_promotion_safety(self) -> None:
        active = self._explore_m6_active()
        cell = active["cells"][0]
        cell["task"] = "C4"
        cell["active_arms"][0]["query_tests_started"] = [{"port": 0, "tests": 25, "units": 7}]
        active["promotion_safety"] = {
            "cells": [
                {"task": "C1", "width_bits": 1, "regime": "clean", "schedule": "S-B", "arm": "I",
                 "runs": 20, "counts": {"gate_calls": 0, "promotions_committed": 0}, "violations": 0}
            ],
            "records": [],
        }
        report = {
            "suite": "explore-m6",
            "cells": [
                {"task": "C4", "width_bits": 4, "regime": "clean", "seeds": 2,
                 "x_db_by_period": [{"period": 3, "runs": 2, "recovered": 0, "rotated_recovered": 1}]}
            ],
            "active": active,
        }
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "explore_m6.json"
            path.write_text(json.dumps(report), encoding="utf-8")
            out = ivj.summarize_artifact(path)
        self.assertIn("P=3:0|1/2", out)
        self.assertIn("query_tests_started=25 units=7", out)
        self.assertIn("PROMO C1/k1/clean S-B I", out)
        self.assertIn("gate[calls=0 ", out)

    def test_summarizes_dr71_eligibility_and_cone_replays(self) -> None:
        active = self._explore_m6_active()
        cell = active["cells"][0]
        cell.update(
            n_eligible_acted=3,
            eligibility_changed=[5],
            rand_early_seeds=[],
            g63b=[{"without_rand_early": False, "guided_latency": {"median": 2.0},
                   "random_latency": {"median": None}, "paired": {"n": 4, "causal": None}}],
        )
        unit = {k: cell[k] for k in ("task", "width_bits", "regime")}
        unit["guided"] = {
            "judgements": [[2, 2, 1]],
            "refuted_cones": [
                {"port": 2, "replay": {"wrongful": True}},
                {"port": 2, "replay": {"wrongful": None}},
            ],
        }
        active["records"] = [unit]
        report = {"suite": "explore-m6", "cells": [], "active": active}
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "explore_m6.json"
            path.write_text(json.dumps(report), encoding="utf-8")
            out = ivj.summarize_artifact(path)
        self.assertIn("eligible_acted=3 eligibility_changed=[5] rand_early=[]", out)
        self.assertIn("G6.3b without_rand_early=False n=4 latency_med[I=2.0 I-Rand=n/a]", out)
        self.assertIn("CONES I port=2 refuted=2 corroborated=1 wrongful=1 correct=0 unscorable=1", out)

    @staticmethod
    def _explore_m6_active() -> dict:
        diff = {"mean": -0.5, "median": -0.4, "worst": 0.1, "worst_seed": 5}
        probe = {
            "arm": "I",
            "target_refuted_units": 3,
            "target_refutations": 4,
            "not_probed_no_lock": 1,
            "not_probed_no_budget": 2,
            "not_probed_other": 0,
            "latency": {"observed": 3, "censored": 14, "median": None, "max_observed": 9},
            "ports": [
                {"port": 1, "refutations": 1, "units": 1, "min_tested_bits": 10.0,
                 "false_refutation_bound": 2.0**-10}
            ],
            "refutation_cones_lost": 2,
            "refutation_cones_lost_split": 1,
        }
        cell = {
            "task": "C3",
            "width_bits": 4,
            "regime": "noisy_q0.025",
            "seeds": 20,
            "non_gating": True,
            "n_eligible": 4,
            "spurious_absent": 16,
            "early_actions": [{"seed": 7, "arm": "I", "first_action_tick": 12, "twin_t_lock_trigger": None}],
            "arms": [{"arm": "I", "runs": 20, "cliff": {"lag_deepening_steps": 6, "ring_period_bound": 0}}],
            "active_arms": [probe],
            "paired": [{"comparator": "P-S(S-A)", "n": 20, "causal": diff, "passive": None}],
            "versus_x": [{"comparator": "X-U", "n": 0, "causal": None, "passive": None, "is_x_star": True}],
        }
        return {
            "promotions": "not exercised",
            "hard_check_violations": ["C3/k2/clean seed=3 arm=I: clean_c3_refutation"],
            "cells": [cell],
            "records": [],
        }

    def test_summarizes_verify_m6_verdicts_stop_rule_and_bindings(self) -> None:
        doc = {
            "suite": "verify-m6",
            "passed": False,
            "seed_offset": 0,
            "banks": 1,
            "seeds_per_bank": 20,
            "stop_rule_triggered": True,
            "stop_rule_failures": ["C3/k1/clean seed=4"],
            "controls": [{"id": "ADV-ACT-1", "passed": False}],
            "bindings_requiring_disposition": {"lag_horizon_bound": 3},
            "gates": [
                {
                    "hypothesis_id": "G6.4",
                    "verdict": "no ruled limit",
                    "cells": [
                        {"task": "C3/k1/noisy_q0.025", "role": "gated", "verdict": "no ruled limit",
                         "failures": [], "missing_keys": [], "notes": ["no ruled limit at 20 seeds"],
                         "tail_metrics": {"g64_invariant_preserved_rate": 1.0}},
                        {"task": "C3/k4/clean", "role": "characterisation", "verdict": None},
                    ],
                }
            ],
        }
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "verify_m6.json"
            path.write_text(json.dumps(doc), encoding="utf-8")
            out = ivj.summarize_artifact(path)
            detail = ivj.summarize_artifact(path, task_filter="noisy")
        self.assertIn("stop_rule_triggered=True failing_clean_seeds=1", out)
        self.assertIn("failed=['ADV-ACT-1']", out)
        self.assertIn("GATE G6.4: no ruled limit", out)
        self.assertIn("'characterisation': 1", out)
        self.assertIn("lag_horizon_bound=3", out)
        self.assertIn("NOTE no ruled limit at 20 seeds", detail)

    def test_prints_verify_m6_g62b_rows_without_a_verdict(self) -> None:
        doc = {
            "suite": "verify-m6",
            "gates": [{"hypothesis_id": "G6.2a", "verdict": "passed", "cells": []}],
            "g62b": [
                {"task": "C1/k1/clean", "completed_judgements": 4, "excluded_twin": 1,
                 "excluded_i": 2, "exercise": "exercised"},
                {"task": "C2/k2/noisy", "completed_judgements": 0, "excluded_twin": 0,
                 "excluded_i": 0, "exercise": "not exercised"},
            ],
        }
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "verify_m6.json"
            path.write_text(json.dumps(doc), encoding="utf-8")
            out = ivj.summarize_artifact(path)
            detail = ivj.summarize_artifact(path, task_filter="C2")
        self.assertIn("GATE G6.2a: passed", out)
        self.assertIn("G6.2b (reported, never gates):", out)
        self.assertIn("C1/k1/clean: exercised completed_judgements=4 excluded_twin=1 excluded_i=2", out)
        self.assertIn("C2/k2/noisy: not exercised completed_judgements=0", out)
        self.assertNotIn("G6.2b: passed", out)
        self.assertNotIn("C1/k1/clean", detail)
        self.assertIn("C2/k2/noisy", detail)

    def test_verify_m6_tails_judge_only_cell_tail_metrics(self) -> None:
        def report() -> dict:
            cells = [
                {"task": "C1/k1/clean", "role": "gated", "verdict": "passed", "missing_keys": [],
                 "tail_metrics": {"rate": 1.0, "ticks": 3}},
                {"task": "C2/k2/noisy", "role": "gated", "verdict": "failed", "missing_keys": ["a", "b"],
                 "tail_metrics": {"rate": 0.5}},
            ]
            return {"suite": "verify-m6", "gates": [{"hypothesis_id": "G6.1", "verdict": "passed", "cells": cells}]}

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "verify_m6.json"

            def run(doc: dict, **kwargs: object) -> str:
                path.write_text(json.dumps(doc), encoding="utf-8")
                return ivj.summarize_artifact(path, show_tails=True, **kwargs)

            def tails_line(doc: dict, **kwargs: object) -> str:
                return next(x for x in run(doc, **kwargs).splitlines() if x.startswith("  TAILS:"))

            self.assertEqual(tails_line(report()), "  TAILS: ALL_FINITE (2 cells, 3 values, missing_keys=2)")

            for invalid in (float("nan"), float("inf"), None, True, "text"):
                with self.subTest(invalid=invalid):
                    doc = report()
                    doc["gates"][0]["cells"][1]["tail_metrics"]["rate"] = invalid
                    self.assertEqual(
                        tails_line(doc), f"  TAILS: NON-FINITE/NULL (1): G6.1:C2/k2/noisy.rate={invalid!r}"
                    )

            for invalid in ("absent", None, {}, [1.0]):
                with self.subTest(tail_metrics=invalid):
                    doc = report()
                    cell = doc["gates"][0]["cells"][1]
                    if invalid == "absent":
                        del cell["tail_metrics"]
                    else:
                        cell["tail_metrics"] = invalid
                    self.assertIn(
                        "NON-FINITE/NULL (1): G6.1:C2/k2/noisy.tail_metrics=", tails_line(doc)
                    )
                    run(doc, task_filter="noisy")

            doc = report()
            first, last = doc["gates"][0]["cells"]
            first["tail_metrics"] = {f"k{i}": None for i in range(5)}
            last["tail_metrics"]["rate"] = None
            line = tails_line(doc)
            self.assertIn("NON-FINITE/NULL (6):", line)
            self.assertNotIn("C2/k2/noisy", line)

            for gates in ([], [{"hypothesis_id": "G6.1", "cells": []}]):
                with self.subTest(gates=gates):
                    self.assertEqual(tails_line({"suite": "verify-m6", "gates": gates}), "  TAILS: MISSING")
            self.assertEqual(tails_line({"suite": "verify-m6"}), "  TAILS: MISSING")

            for invalid in (None, "text"):
                with self.subTest(task_value=invalid):
                    doc = report()
                    doc["gates"][0]["cells"][1]["tail_metrics"]["rate"] = invalid
                    self.assertIn(f"TAILS rate={invalid}", run(doc, task_filter="noisy"))


if __name__ == "__main__":
    unittest.main()
