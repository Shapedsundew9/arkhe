#!/usr/bin/env python3
"""M5 retained-baseline schema and Option D tail self-tests."""

from __future__ import annotations

from typing import Any

from check_retained_baselines import (
    ValidationError,
    clopper_pearson_lower_bound,
    validate_suite_report,
)


def _zero_cliffs() -> dict[str, int]:
    return {
        "sprout_blocked_max_nodes": 0,
        "sprout_budget_exhausted": 0,
        "candidate_list_truncated": 0,
        "lag_horizon_bound": 0,
        "ring_period_bound": 0,
    }


def _m5_task(
    label: str,
    regime: str,
    target_rate: float,
    tail_metrics: dict[str, Any],
) -> dict[str, Any]:
    return {
        "task_label": label,
        "regime": regime,
        "total_successes": 100,
        "total_trials": 100,
        "empirical_rate": 1.0,
        "lower_bound_99": clopper_pearson_lower_bound(100, 100, 0.99),
        "binomial_lower_tail_p": 1.0,
        "fwer_alpha": 0.01,
        "passes_fwer_binomial": True,
        "distribution": {
            "bank_count": 5,
            "mean": 1.0,
            "std_dev": 0.0,
            "percentile_5th": 1.0,
            "chi_squared": 0.0,
            "df": 4,
            "p_value": 0.85,
            "passes_homogeneity": True,
        },
        "passed": True,
        "tail_metrics": tail_metrics,
    }


def _m5_stratum(tasks: list[dict[str, Any]], regime: str, target_rate: float) -> dict[str, Any]:
    lb99 = clopper_pearson_lower_bound(100, 100, 0.99)
    mb = {
        "pooled": {
            "total_trials": 100,
            "total_successes": 100,
            "pooled_rate": 1.0,
            "lower_bound_99": lb99,
            "target_rate": target_rate,
            "passes_pooled": lb99 >= target_rate,
        },
        "distribution": {
            "bank_count": 5,
            "mean": 1.0,
            "std_dev": 0.0,
            "percentile_5th": 1.0,
            "chi_squared": 0.0,
            "df": 4,
            "p_value": 0.85,
            "passes_homogeneity": True,
        },
        "passed": lb99 >= target_rate,
    }
    return {
        "regime": regime,
        "passed": True,
        "task_count": len(tasks),
        "target_rate": target_rate,
        "fwer_alpha": 0.01 / len(tasks),
        "worst_task_label": tasks[0]["task_label"],
        "worst_task_rate": 1.0,
        "pooled_multi_bank": mb,
        "seed_conjunction_multi_bank": mb if regime == "clean" else None,
        "tasks": tasks,
    }


def make_valid_m5_report(prov: dict[str, Any], git_dirty: bool = False) -> dict[str, Any]:
    """Construct a valid synthetic M5 verification report matching retained_baselines.json."""
    g51_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "consolidation_budget_exhausted": 0.0,
        "g51_max_tick_diff": 0.0,
        "g51_max_conservation_err": 1.13e-13,
        "g51_raw_ratio_c_max": 1.0,
        "g51_raw_ratio_c_p95": 1.0,
        "g51_excess_over_max_ab_max": 0.0,
        "g51_max_width_type_violations": 0.0,
        "g51_k8_sensitivity_max_drift": 0.0,
        "g51_stream_digest_mismatches": 0.0,
    }
    g52_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "consolidation_budget_exhausted": 0.0,
        "g52_max_cert_failures": 0.0,
        "g52_max_atomic_mismatches": 0.0,
        "g52_max_resat_steps": 0.0,
        "g52_eqz_ext_rejections_missed": 0.0,
        "g52_lifted_axioms_verified": 100.0,
    }
    g53a_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g53a_lock_rate_native": 1.0,
        "g53a_lock_rate_k1_sliced": 1.0,
        "g53a_speedup_frames_hl_lcb": 50.0,
        "g53a_delta_l_total_ext_hl_lcb": 200.0,
        "g53a_regret_vs_oracle_p95": 0.0,
        "g53a_wins_ties_losses_rate": 1.0,
        "g53a_bitops_ratio_median": 0.5,
        "g53a_delta_l_struct_median": -10.0,
        "g53a_delta_l_data_ext_median": -190.0,
        "g53a_h_ch_bits": 0.0,
        "g53a_h_react_port_bits": 0.0,
    }
    g53b_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g53b_lock_rate_graded": 1.0,
        "g53b_lock_rate_binary_res": 0.25,
        "g53b_speedup_frames_hl_lcb": 25.0,
        "g53b_regret_diff_p95": 0.0,
        "g53b_paired_p_value": 1e-12,
        "g53b_wins_ties_losses_rate": 0.95,
        "g53b_delta_l_total_ext_median": -150.0,
    }
    g54_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "consolidation_budget_exhausted": 0.0,
        "g54_source_ring_promoted_episodes": 100.0,
        "g54_trunc_lifted_calls_episodes": 100.0,
        "g54_beat_ab_clusters": 100.0,
        "g54_speedup_ac_hl_lcb": 36.0,
        "g54_speedup_bc_hl_lcb": 36.0,
        "g54_regret_ca_p95": 0.0,
        "g54_unrelated_retired_episodes": 100.0,
    }
    g55_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g55_delta_l_total_ext_hl_lcb": 25.0,
        "g55_kt_regret_het_vs_hom_p95": 0.0,
        "g55_kt_regret_het_vs_hom_max": 0.0,
        "g55_width_tag_and_conv_bits_max": 24.0,
        "g55_trunc_ext_nodes_max": 2.0,
        "g55_delta_l_struct_het_vs_hom_median": -12.0,
        "g55_delta_l_data_ext_het_vs_hom_median": -13.0,
    }

    gates = [
        {
            "gate": "G5.1",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("W1:T1:k4:clean", "clean", 1.0, dict(g51_tails))], "clean", 1.0
                ),
                "noisy": _m5_stratum(
                    [_m5_task("W1:T1:k4:noisy", "noisy", 1.0, dict(g51_tails))], "noisy", 1.0
                ),
            },
        },
        {
            "gate": "G5.2",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("TRUNC:RhythmRecombination:k4->k1:clean", "clean", 1.0, dict(g52_tails))],
                    "clean",
                    1.0,
                ),
            },
        },
        {
            "gate": "G5.3a",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("W1:T1:k4:clean", "clean", 0.95, dict(g53a_tails))], "clean", 0.95
                ),
                "noisy": _m5_stratum(
                    [_m5_task("W1:T1:k4:noisy", "noisy", 0.90, dict(g53a_tails))], "noisy", 0.90
                ),
            },
        },
        {
            "gate": "G5.3b",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("G53b:T1:k4:clean", "clean", 0.95, dict(g53b_tails))], "clean", 0.95
                ),
                "noisy": _m5_stratum(
                    [_m5_task("G53b:T1:k4:noisy", "noisy", 0.90, dict(g53b_tails))], "noisy", 0.90
                ),
            },
        },
        {
            "gate": "G5.4",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("TRUNC:RhythmRecombination:k4->k1:clean", "clean", 0.95, dict(g54_tails))],
                    "clean",
                    0.95,
                ),
            },
        },
        {
            "gate": "G5.5",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _m5_stratum(
                    [_m5_task("W2:ext_coupling:k2_k8:clean", "clean", 0.95, dict(g55_tails))],
                    "clean",
                    0.95,
                ),
                "noisy": _m5_stratum(
                    [_m5_task("W2:ext_coupling:k2_k8:noisy", "noisy", 0.90, dict(g55_tails))],
                    "noisy",
                    0.90,
                ),
            },
        },
    ]

    return {
        "provenance": {
            "git_commit_sha": prov["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": prov["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": prov["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "all_passed": True,
        "overall_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliffs(),
        "gates": gates,
    }


def run_m5_self_tests(
    expect_pass: Any,
    expect_reject: Any,
    manifest_req_tails: dict[str, Any] | None,
    prov: dict[str, Any],
) -> None:
    """Register M5 valid and adversarial rejection self-tests."""
    m5_gates = ["G5.1", "G5.2", "G5.3a", "G5.3b", "G5.4", "G5.5"]
    expect_pass(
        "13a. valid m5 (require_clean=True, matching expected_provenance)",
        lambda: validate_suite_report(
            "m5",
            make_valid_m5_report(prov, git_dirty=False),
            m5_gates,
            True,
            expected_provenance=prov,
            required_tail_metrics=manifest_req_tails,
            require_overall_passed=True,
        ),
    )

    def m5_overall_false() -> dict[str, Any]:
        rep = make_valid_m5_report(prov)
        rep["overall_passed"] = False
        return rep

    def m5_missing_gate() -> dict[str, Any]:
        rep = make_valid_m5_report(prov)
        rep["gates"] = [g for g in rep["gates"] if g["gate"] != "G5.5"]
        return rep

    def m5_missing_g51_tail() -> dict[str, Any]:
        rep = make_valid_m5_report(prov)
        del rep["gates"][0]["stratified"]["clean"]["tasks"][0]["tail_metrics"][
            "g51_k8_sensitivity_max_drift"
        ]
        return rep

    def m5_missing_g54_tail() -> dict[str, Any]:
        rep = make_valid_m5_report(prov)
        del rep["gates"][4]["stratified"]["clean"]["tasks"][0]["tail_metrics"][
            "g54_beat_ab_clusters"
        ]
        return rep

    def m5_nonzero_blocked() -> dict[str, Any]:
        rep = make_valid_m5_report(prov)
        rep["cliff_counters"]["sprout_blocked_max_nodes"] = 1
        return rep

    expect_reject(
        "13b. m5 overall_passed=False rejected",
        lambda: validate_suite_report(
            "m5", m5_overall_false(), m5_gates, False, require_overall_passed=True
        ),
        ValidationError,
    )
    expect_reject(
        "13c. m5 missing G5.5 gate rejected",
        lambda: validate_suite_report(
            "m5", m5_missing_gate(), m5_gates, False, require_overall_passed=True
        ),
        ValidationError,
    )
    expect_reject(
        "13d. m5 nonzero sprout_blocked_max_nodes rejected",
        lambda: validate_suite_report(
            "m5", m5_nonzero_blocked(), m5_gates, False, require_overall_passed=True
        ),
        ValidationError,
    )
    if manifest_req_tails is not None:
        expect_reject(
            "13e. m5 missing G5.1 required tail metric rejected",
            lambda: validate_suite_report(
                "m5",
                m5_missing_g51_tail(),
                m5_gates,
                False,
                required_tail_metrics=manifest_req_tails,
                require_overall_passed=True,
            ),
            ValidationError,
        )
        expect_reject(
            "13f. m5 missing G5.4 required tail metric rejected",
            lambda: validate_suite_report(
                "m5",
                m5_missing_g54_tail(),
                m5_gates,
                False,
                required_tail_metrics=manifest_req_tails,
                require_overall_passed=True,
            ),
            ValidationError,
        )
