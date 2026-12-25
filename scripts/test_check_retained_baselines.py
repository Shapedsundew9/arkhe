#!/usr/bin/env python3
"""Unit tests for scripts/check_retained_baselines.py."""

from __future__ import annotations

import contextlib
import copy
import io
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_retained_baselines import (  # noqa: E402
    _validate_provenance,
    DEFAULT_MANIFEST,
    M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
    M3_G35B_MIN_SPLIT_TAX_BITS,
    EXPECTED_BINDING_COUNTERS,
    M3_TARGET_RATES,
    ValidationError,
    bindings_requiring_disposition,
    binomial_lower_tail_p_value,
    build_parser,
    cargo_lock_fnv1a128,
    clopper_pearson_lower_bound,
    fnv1a_128_hex,
    load_manifest,
    main,
    parse_json_strict,
    source_tree_fnv1a128,
    validate_cli_args,
    validate_suite_report,
)


def _zero_cliff_counters() -> dict[str, int]:
    return {counter: 0 for counter in EXPECTED_BINDING_COUNTERS}


def _make_multi_bank(
    successes: int,
    trials: int,
    target_rate: float = 0.9,
    bank_count: int = 5,
    p_value: float = 0.85,
) -> dict[str, Any]:
    lb99 = clopper_pearson_lower_bound(successes, trials, 0.99)
    passes_pooled = lb99 >= target_rate
    passes_homogeneity = True if bank_count <= 1 else (p_value >= 0.01)
    return {
        "pooled": {
            "total_trials": trials,
            "total_successes": successes,
            "pooled_rate": successes / trials if trials else 0.0,
            "lower_bound_99": lb99,
            "target_rate": target_rate,
            "passes_pooled": passes_pooled,
        },
        "distribution": {
            "bank_count": bank_count,
            "mean": successes / trials if trials else 0.0,
            "std_dev": 0.0,
            "percentile_5th": successes / trials if trials else 0.0,
            "chi_squared": 0.0,
            "df": max(0, bank_count - 1),
            "p_value": 1.0 if bank_count <= 1 else p_value,
            "passes_homogeneity": passes_homogeneity,
        },
        "passed": passes_pooled and passes_homogeneity,
    }


def _make_task(
    label: str,
    regime: str = "clean",
    successes: int = 100,
    trials: int = 100,
    target_rate: float = 0.9,
    task_count: int = 2,
    bank_count: int = 5,
    homog_p_value: float = 0.85,
    tail_metrics: dict[str, Any] | None = None,
) -> dict[str, Any]:
    fwer_alpha = 0.01 / task_count
    binom_p = binomial_lower_tail_p_value(successes, trials, target_rate)
    passes_fwer = (successes == trials) if target_rate >= 1.0 else (binom_p >= fwer_alpha)
    passes_homog = True if bank_count <= 1 else (homog_p_value >= fwer_alpha)
    return {
        "task_label": label,
        "regime": regime,
        "total_successes": successes,
        "total_trials": trials,
        "empirical_rate": successes / trials if trials else 0.0,
        "lower_bound_99": clopper_pearson_lower_bound(successes, trials, 0.99),
        "binomial_lower_tail_p": binom_p,
        "fwer_alpha": fwer_alpha,
        "passes_fwer_binomial": passes_fwer,
        "distribution": {
            "bank_count": bank_count,
            "mean": successes / trials if trials else 0.0,
            "std_dev": 0.0,
            "percentile_5th": successes / trials if trials else 0.0,
            "chi_squared": 0.0,
            "df": max(0, bank_count - 1),
            "p_value": 1.0 if bank_count <= 1 else homog_p_value,
            "passes_homogeneity": passes_homog,
        },
        "passed": passes_fwer and passes_homog,
        "tail_metrics": (
            tail_metrics
            if tail_metrics is not None
            else {"max_target_kt_bits": 0.5}
        ),
    }


def _make_stratum(
    tasks: list[dict[str, Any]],
    regime: str = "clean",
    passed: bool = True,
    target_rate: float = 0.9,
    bank_count: int = 5,
    pooled_mb: dict[str, Any] | None = None,
    conj_mb: dict[str, Any] | None = None,
) -> dict[str, Any]:
    sum_succ = sum(t["total_successes"] for t in tasks)
    sum_trials = sum(t["total_trials"] for t in tasks)
    worst = min(tasks, key=lambda t: (t["empirical_rate"], t["task_label"]))
    if pooled_mb is None:
        pooled_mb = _make_multi_bank(
            sum_succ, sum_trials, target_rate=target_rate, bank_count=bank_count
        )
    if regime == "clean" and conj_mb is None:
        conj_trials = tasks[0]["total_trials"]
        conj_succ = min(t["total_successes"] for t in tasks)
        conj_mb = _make_multi_bank(
            conj_succ, conj_trials, target_rate=target_rate, bank_count=bank_count
        )
    return {
        "regime": regime,
        "passed": passed,
        "task_count": len(tasks),
        "target_rate": target_rate,
        "fwer_alpha": 0.01 / len(tasks),
        "worst_task_label": worst["task_label"],
        "worst_task_rate": worst["empirical_rate"],
        "pooled_multi_bank": pooled_mb,
        "seed_conjunction_multi_bank": conj_mb,
        "tasks": tasks,
    }


_SELF_TEST_PROV_A = {
    "git_commit_sha": "deadbeef" * 5,
    "git_dirty": False,
    "source_tree_fnv1a128": "0123456789abcdef0123456789abcdef",
    "cargo_lock_fnv1a128": "fedcba9876543210fedcba9876543210",
    "rustc_pin": "1.99.1",
}

_SELF_TEST_PROV_B = {
    "git_commit_sha": "cafebabe" * 5,
    "git_dirty": False,
    "source_tree_fnv1a128": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "cargo_lock_fnv1a128": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "rustc_pin": "1.99.1",
}


def _make_valid_m2a_report(git_dirty: bool = False) -> dict[str, Any]:
    gate_tails = {
        "G2A.1": {"max_target_kt_bits": 0.12},
        "G2A.2": {"max_target_kt_bits": 0.15},
        "G2A.3": {"max_multi_lock_tick": 142.0},
        "G2A.5": {"min_kt_advantage": 0.35},
    }
    gates = []
    for gate_name in ("G2A.1", "G2A.2", "G2A.3", "G2A.5"):
        target = 0.85 if gate_name == "G2A.5" else 0.90
        tasks = [
            _make_task(
                f"{gate_name}:T1",
                regime="clean",
                target_rate=target,
                task_count=2,
                tail_metrics=dict(gate_tails[gate_name]),
            ),
            _make_task(
                f"{gate_name}:T2",
                regime="clean",
                target_rate=target,
                task_count=2,
                tail_metrics=dict(gate_tails[gate_name]),
            ),
        ]
        gates.append(
            {
                "gate": gate_name,
                "passed": True,
                "excluded_cases": 0,
                "stratified": {
                    "passed": True,
                    "clean": _make_stratum(tasks, regime="clean", passed=True, target_rate=target),
                },
            }
        )

    noisy_tasks = [
        _make_task(
            "G2A.4a:Noisy_T1",
            regime="noisy",
            target_rate=0.85,
            task_count=2,
            tail_metrics={"max_target_kt_bits": 0.55, "max_paired_regret": 0.01},
        ),
        _make_task(
            "G2A.4b:Noisy_T2",
            regime="noisy",
            target_rate=0.85,
            task_count=2,
            tail_metrics={
                "max_target_kt_bits": 0.52,
                "max_abs_kt_diff": 0.02,
                "max_h_reactive_dev": 0.01,
            },
        ),
    ]
    gates.append(
        {
            "gate": "G2A.4",
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "noisy": _make_stratum(noisy_tasks, regime="noisy", passed=True, target_rate=0.85),
            },
        }
    )
    return {
        "provenance": {
            "git_commit_sha": _SELF_TEST_PROV_A["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": _SELF_TEST_PROV_A["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": _SELF_TEST_PROV_A["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "all_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliff_counters(),
        "gates": gates,
    }


def _make_valid_m2b_report(git_dirty: bool = False) -> dict[str, Any]:
    gates = []
    for gate_name in ("G2B.1", "G2B.2", "G2B.3", "G2B.4", "G2B.5"):
        target = {"G2B.1": 0.90, "G2B.2": 0.90, "G2B.3": 0.95, "G2B.4": 0.85, "G2B.5": 0.90}[
            gate_name
        ]
        if gate_name == "G2B.1":
            clean_tasks = [
                _make_task(
                    "G2B.1a:epistemic_mdl",
                    regime="clean",
                    target_rate=target,
                    task_count=3,
                    tail_metrics={"max_epistemic_mdl_err": 0.001},
                ),
                _make_task(
                    "G2B.1a:starvation",
                    regime="clean",
                    target_rate=target,
                    task_count=3,
                    tail_metrics={"max_starved_energy": 0.0},
                ),
                _make_task(
                    "G2B.1b:invariance",
                    regime="clean",
                    target_rate=target,
                    task_count=3,
                    tail_metrics={"max_target_kt_bits": 0.25},
                ),
            ]
        elif gate_name == "G2B.2":
            clean_tasks = [
                _make_task(
                    "G2B.2:T1",
                    regime="clean",
                    target_rate=target,
                    task_count=2,
                    tail_metrics={"min_target_comps": 1.0, "min_settled_comp_ticks": 64.0},
                ),
                _make_task(
                    "G2B.2:T2",
                    regime="clean",
                    target_rate=target,
                    task_count=2,
                    tail_metrics={"min_target_comps": 2.0, "min_settled_comp_ticks": 96.0},
                ),
            ]
        elif gate_name == "G2B.3":
            clean_tasks = [
                _make_task(
                    "G2B.3a:T1",
                    regime="clean",
                    target_rate=target,
                    task_count=2,
                    tail_metrics={
                        "max_loopback_disagreement_ticks": 3.0,
                        "max_circular_discrepancy": 0.0,
                    },
                ),
                _make_task(
                    "G2B.3b:T2",
                    regime="clean",
                    target_rate=target,
                    task_count=2,
                    tail_metrics={
                        "max_loopback_disagreement_ticks": 2.0,
                        "max_circular_discrepancy": 0.0,
                    },
                ),
            ]
        elif gate_name == "G2B.4":
            clean_tasks = [
                _make_task(
                    "G2B.4:Clean_T1",
                    regime="clean",
                    target_rate=target,
                    task_count=1,
                    tail_metrics={"max_abs_kt_diff": 0.015},
                ),
            ]
        else:
            clean_tasks = [
                _make_task(
                    "G2B.5:T1",
                    regime="clean",
                    target_rate=target,
                    task_count=1,
                    tail_metrics={"min_post_fault_kt_advantage": 0.42},
                ),
            ]

        stratified: dict[str, Any] = {
            "passed": True,
            "clean": _make_stratum(clean_tasks, regime="clean", passed=True, target_rate=target),
        }
        if gate_name == "G2B.4":
            stratified["noisy"] = _make_stratum(
                [
                    _make_task(
                        "G2B.4:Noisy",
                        regime="noisy",
                        target_rate=target,
                        task_count=1,
                        tail_metrics={"max_abs_kt_diff": 0.02},
                    )
                ],
                regime="noisy",
                passed=True,
                target_rate=target,
            )
        gates.append(
            {
                "gate": gate_name,
                "passed": True,
                "excluded_cases": 0,
                "stratified": stratified,
            }
        )
    return {
        "provenance": {
            "git_commit_sha": _SELF_TEST_PROV_B["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": _SELF_TEST_PROV_B["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": _SELF_TEST_PROV_B["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "all_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliff_counters(),
        "gates": gates,
    }


_M3_GATES = ["G3.1", "G3.2", "G3.3", "G3.4", "G3.5a", "G3.5b"]


def _make_valid_m3_report(
    git_dirty: bool = False,
    multi_bank: bool = True,
) -> dict[str, Any]:
    targets = M3_TARGET_RATES.copy()
    g31_cons_tails = {"max_epistemic_mdl_err": 0.0}
    g31_transparency_tails = {
        "max_post_edit_nodes": 8.0,
        "max_spec_transp_failed": 0.0,
    }
    excision_tails = {
        "max_excise_dt": 339.0,
        "max_paired_kt_diff": 0.0,
        "max_post_exc_kt_excess": 0.0,
        "p95_excise_dt": 320.0,
    }
    juvenile_tails = {
        "max_excise_dt": 513.0,
        "max_paired_kt_diff": 0.0,
        "max_post_exc_kt_excess": 0.0,
        "p95_excise_dt": 500.0,
    }
    spontaneous_tails = {
        "max_comp_per_port_8000": 1.0,
        "max_n_primary_8000": 3.0,
        "max_t_lock": 1024.0,
        "p95_n_primary_8000": 3.0,
    }
    vle_tails = {
        "max_vle_final_code_bits": 32.0,
        "min_vle_code_bits_advantage": 1.0,
    }
    split_tails = {
        "max_split_count_delta": 0.0,
        "min_split_tax_bits": 7.491853096329675,
    }
    task_specs = {
        "G3.1": [
            (
                "clean",
                "G3.1:Cons(T1,k=1,eps=0,Established,D0Dead)",
                g31_cons_tails,
            ),
            (
                "clean",
                "G3.1:SpecTransp(k=1,Combinational,D0Dead)",
                g31_transparency_tails,
            ),
            (
                "noisy",
                "G3.1:Cons(T1,k=1,eps=0.05,Established,D0Dead)",
                g31_cons_tails,
            ),
        ],
        "G3.2": [
            (
                "clean",
                "G3.2:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.00)",
                excision_tails,
            ),
            (
                "noisy",
                "G3.2:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.05)",
                excision_tails,
            ),
        ],
        "G3.3": [
            (
                "clean",
                "G3.3:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.00)",
                juvenile_tails,
            ),
            (
                "noisy",
                "G3.3:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.05)",
                juvenile_tails,
            ),
        ],
        "G3.4": [
            (
                "clean",
                "G3.4:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.00)",
                spontaneous_tails,
            ),
            (
                "noisy",
                "G3.4:T1_Alternating(k=1)(Combinational,eps=0.05)",
                spontaneous_tails,
            ),
        ],
        "G3.5a": [
            (
                "clean",
                "G3.5a:T1_AffineLag1(1,1,0,k=2)(D1AddZero)",
                vle_tails,
            )
        ],
        "G3.5b": [
            (
                "clean",
                "G3.5b:T1_AffineLag1(1,1,0,k=2)(Combinational,eps=0.00)",
                split_tails,
            ),
            (
                "noisy",
                "G3.5b:T1_Alternating(k=1)(Combinational,eps=0.05)",
                split_tails,
            ),
        ],
    }
    special_stats = {
        "g31_max_epistemic_mdl_err": 0.0,
        "g32_max_excise_dt": 339,
        "g33_max_excise_dt": 513,
        "g35b_min_analytical_split_tax_bits": 7.491853096329675,
    }
    pooled_metric_names = {
        "G3.1": "max_epistemic_mdl_err_b_per_sym",
        "G3.2": "max_excise_dt=339 ticks; raw_detours=4/4",
        "G3.3": "max_excise_dt=513 ticks; raw_detours=4/4",
        "G3.4": None,
        "G3.5a": None,
        "G3.5b": "min_analytical_split_tax_bits",
    }
    pooled_metric_values = {
        "G3.1": special_stats["g31_max_epistemic_mdl_err"],
        "G3.2": float(special_stats["g32_max_excise_dt"]),
        "G3.3": float(special_stats["g33_max_excise_dt"]),
        "G3.4": None,
        "G3.5a": None,
        "G3.5b": special_stats["g35b_min_analytical_split_tax_bits"],
    }

    seed_count = 100 if multi_bank else 20
    bank_count = 5 if multi_bank else 1
    gates: list[dict[str, Any]] = []
    for gate_name in _M3_GATES:
        target = targets[gate_name]
        tasks_by_regime: dict[str, list[dict[str, Any]]] = {"clean": [], "noisy": []}
        for regime, label, tails in task_specs[gate_name]:
            tasks_by_regime[regime].append(
                _make_task(
                    label,
                    regime=regime,
                    successes=seed_count,
                    trials=seed_count,
                    target_rate=target,
                    task_count=sum(1 for r, _, _ in task_specs[gate_name] if r == regime),
                    bank_count=bank_count,
                    tail_metrics=dict(tails),
                )
            )

        stratified: dict[str, Any] = {"passed": True}
        for regime in ("clean", "noisy"):
            tasks = tasks_by_regime[regime]
            if tasks:
                stratified[regime] = _make_stratum(
                    tasks,
                    regime=regime,
                    passed=True,
                    target_rate=target,
                    bank_count=bank_count,
                )

        all_tasks = tasks_by_regime["clean"] + tasks_by_regime["noisy"]
        total_successes = sum(task["total_successes"] for task in all_tasks)
        total_trials = sum(task["total_trials"] for task in all_tasks)
        gate: dict[str, Any] = {
            "gate": gate_name,
            "passed": True,
            "excluded_cases": 0,
            "stratified": stratified,
        }
        if multi_bank:
            gate.update(
                {
                    "multi_bank": _make_multi_bank(
                        total_successes,
                        total_trials,
                        target_rate=target,
                        bank_count=bank_count,
                    ),
                    "pooled_metric_name": pooled_metric_names[gate_name],
                    "pooled_metric_value": pooled_metric_values[gate_name],
                    "pooled_metric_passed": True,
                }
            )
        else:
            gate.update(
                {
                    "target_rate": target,
                    "passed_cases": total_successes,
                    "failed_cases": total_trials - total_successes,
                    "total_cases": total_trials,
                    "empirical_rate": total_successes / total_trials,
                    "cliff_counters": _zero_cliff_counters(),
                    "aux_metric_summary": pooled_metric_names[gate_name],
                }
            )
        gates.append(gate)

    report: dict[str, Any] = {
        "provenance": {
            "git_commit_sha": _SELF_TEST_PROV_A["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": _SELF_TEST_PROV_A["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": _SELF_TEST_PROV_A["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "seed_offset": 20 if multi_bank else 0,
        "gates": gates,
        "all_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliff_counters(),
        **special_stats,
    }
    if multi_bank:
        report["seeds_per_bank"] = 20
        report["banks"] = 5
    else:
        report["seeds_tested"] = 20
    return report


def _forge_m3_target_rate(
    report: dict[str, Any],
    gate_name: str,
    target_rate: float,
) -> dict[str, Any]:
    gate = next(g for g in report["gates"] if g["gate"] == gate_name)
    if "target_rate" in gate:
        gate["target_rate"] = target_rate
    stratified = gate.get("stratified")
    if isinstance(stratified, dict):
        for stratum_name in ("clean", "noisy"):
            stratum = stratified.get(stratum_name)
            if not isinstance(stratum, dict):
                continue
            stratum["target_rate"] = target_rate
            for field in ("pooled_multi_bank", "seed_conjunction_multi_bank"):
                aggregate = stratum.get(field)
                pooled = aggregate.get("pooled") if isinstance(aggregate, dict) else None
                if isinstance(pooled, dict):
                    pooled["target_rate"] = target_rate
    multi_bank = gate.get("multi_bank")
    pooled = multi_bank.get("pooled") if isinstance(multi_bank, dict) else None
    if isinstance(pooled, dict):
        pooled["target_rate"] = target_rate
    return report


def _forge_m3_special_metric(
    report: dict[str, Any],
    gate_name: str,
    tail_metric: str,
    summary_field: str,
    value: float,
) -> dict[str, Any]:
    gate = next(g for g in report["gates"] if g["gate"] == gate_name)
    stratified = gate.get("stratified")
    if isinstance(stratified, dict):
        for stratum_name in ("clean", "noisy"):
            stratum = stratified.get(stratum_name)
            tasks = stratum.get("tasks") if isinstance(stratum, dict) else None
            if not isinstance(tasks, list):
                continue
            for task in tasks:
                tails = task.get("tail_metrics") if isinstance(task, dict) else None
                if isinstance(tails, dict) and tail_metric in tails:
                    tails[tail_metric] = value
    if "pooled_metric_value" in gate:
        gate["pooled_metric_value"] = value
    report[summary_field] = value
    return report


def _validate_m3_test_report(
    report: dict[str, Any],
    enforce_pooled_cp: bool = True,
) -> dict[str, Any]:
    return validate_suite_report(
        "m3",
        report,
        _M3_GATES,
        False,
        required_tail_metrics=load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"],
        enforce_pooled_cp=enforce_pooled_cp,
    )


def _make_valid_m4a_report(
    git_dirty: bool = False,
    sb_fails_g4a5: bool = True,
) -> dict[str, Any]:
    g1_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "max_epistemic_mdl_err": 1e-13,
        "max_compute_ledger_diff": 0.0,
        "max_node_eval_ratio_sleep_over_wake": 1.0,
    }
    g2_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "max_i2_violations": 0.0,
        "max_i6_violations": 0.0,
        "max_i7_violations": 0.0,
    }
    g3_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "mean_l_epi_advantage": 95.0,
        "median_l_epi_advantage": 88.0,
        "min_l_epi_advantage": -20.0,
        "p05_l_epi_advantage": 5.0,
        "max_wrongful_excisions": 0.0,
        "max_port_locks_lost": 0.0,
    }
    g4_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "max_eval_kt_regret": 0.0,
        "mean_eval_kt_regret": 0.0,
        "p95_eval_kt_regret": 0.0,
    }
    g5_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "max_spurious_survival_segments": 0.0,
        "median_spurious_survival_segments": 0.0,
        "max_wrongful_excisions": 0.0,
        "pl_excision_rate": 1.0,
        "pl_spurious_extinction_rate": 1.0,
    }
    g6_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "max_wrongful_excisions": 0.0,
        "max_port_locks_lost": 0.0,
    }

    def arm_audit(arm: str, gate: str, clean_strat: dict[str, Any] | None, noisy_strat: dict[str, Any] | None, ok: bool = True) -> dict[str, Any]:
        strat: dict[str, Any] = {"passed": ok}
        if clean_strat is not None:
            strat["clean"] = clean_strat
        if noisy_strat is not None:
            strat["noisy"] = noisy_strat
        return {
            "arm": arm,
            "passed": ok,
            "stratified_passed": ok,
            "bonferroni_half_alpha": 0.00125 if gate in ("G4A.3", "G4A.5") else None,
            "bonferroni_half_passed": ok,
            "tail_checks_passed": ok,
            "excluded_cases": 0,
            "stratified": strat,
        }

    gates = []
    for gn, tails in (("G4A.1", g1_tails), ("G4A.2", g2_tails)):
        ct = [_make_task(f"{gn}:CT:clean", regime="clean", target_rate=1.0, task_count=1, tail_metrics=dict(tails))]
        nt = [_make_task(f"{gn}:CT:noisy", regime="noisy", target_rate=1.0, task_count=1, tail_metrics=dict(tails))]
        gates.append({
            "gate": gn,
            "passed": True,
            "excluded_cases": 0,
            "stratified": {
                "passed": True,
                "clean": _make_stratum(ct, regime="clean", passed=True, target_rate=1.0),
                "noisy": _make_stratum(nt, regime="noisy", passed=True, target_rate=1.0),
            },
        })

    g3_nt = [_make_task("SP:MV_Periodic:k1:noisy", regime="noisy", successes=90, trials=100, target_rate=0.55, task_count=1, tail_metrics=dict(g3_tails))]
    g3_noisy = _make_stratum(g3_nt, regime="noisy", passed=True, target_rate=0.55)
    gates.append({
        "gate": "G4A.3",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {"passed": True, "noisy": copy.deepcopy(g3_noisy)},
        "sa_audit": arm_audit("Sa", "G4A.3", None, copy.deepcopy(g3_noisy), ok=True),
        "sb_audit": arm_audit("Sb", "G4A.3", None, copy.deepcopy(g3_noisy), ok=True),
    })

    for gn, n_target, tails in (("G4A.4", 0.85, g4_tails), ("G4A.5", 0.75, g5_tails), ("G4A.6", 0.90, g6_tails)):
        ct = [_make_task(f"{gn}:Clean", regime="clean", successes=100, trials=100, target_rate=1.0, task_count=1, tail_metrics=dict(tails))]
        nt = [_make_task(f"{gn}:Noisy", regime="noisy", successes=98, trials=100, target_rate=n_target, task_count=1, tail_metrics=dict(tails))]
        cs = _make_stratum(ct, regime="clean", passed=True, target_rate=1.0)
        ns = _make_stratum(nt, regime="noisy", passed=True, target_rate=n_target)
        if gn == "G4A.5" and sb_fails_g4a5:
            sb_nt = [_make_task("PL:PL2:k2:noisy", regime="noisy", successes=50, trials=100, target_rate=0.75, task_count=1, tail_metrics=dict(tails))]
            sb_ns = _make_stratum(sb_nt, regime="noisy", passed=False, target_rate=0.75, pooled_mb=_make_multi_bank(50, 100, target_rate=0.75))
            sb_aud = arm_audit("Sb", gn, copy.deepcopy(cs), sb_ns, ok=False)
        else:
            sb_aud = arm_audit("Sb", gn, copy.deepcopy(cs), copy.deepcopy(ns), ok=True)
        gates.append({
            "gate": gn,
            "passed": True,
            "excluded_cases": 0,
            "stratified": {"passed": True, "clean": copy.deepcopy(cs), "noisy": copy.deepcopy(ns)},
            "sa_audit": arm_audit("Sa", gn, copy.deepcopy(cs), copy.deepcopy(ns), ok=True),
            "sb_audit": sb_aud,
        })

    return {
        "provenance": {
            "git_commit_sha": _SELF_TEST_PROV_A["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": _SELF_TEST_PROV_A["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": _SELF_TEST_PROV_A["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "all_passed": True,
        "overall_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliff_counters(),
        "gates": gates,
        "h6_decision": {
            "gate": "G4A.7",
            "active_task_count": 1,
            "total_paired_observations": 100,
            "equivalence_margin_bits": 10.0,
            "delta_6_sb_minus_sa_l_epi_bits": 14.61,
            "decision": "SaSuperiorDropReplay",
            "canonical_arm": "Sa",
            "canonical_arm_passed_all_gates": True,
            "per_task": [
                {
                    "task_id": "PL:PL2_RareContext:k2:noisy",
                    "count": 100,
                    "mean_delta_6_sb_minus_sa_l_epi_bits": 14.61,
                    "median_delta_6_bits": 12.0,
                    "min_delta_6_bits": -5.0,
                    "max_delta_6_bits": 200.0,
                    "sa_mean_l_epi_advantage_bits": 640.0,
                    "sb_mean_l_epi_advantage_bits": 495.0,
                }
            ],
        },
    }


def _make_valid_m4b_report(git_dirty: bool = False) -> dict[str, Any]:
    g1_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g4b1_max_tick_diff": 0.0,
        "g4b1_consolidation_excess_over_max_ab_max": 0.0,
        "g4b1_raw_ratio_b_max": 1.0,
        "g4b1_raw_ratio_c_max": 1.0,
        "g4b1_raw_ratio_c_p95": 1.0,
        "g4b1_raw_eval_diff_c_max": 0.0,
        "g4b1_raw_overrun_episodes": 0.0,
        "g4b1_max_conservation_err": 1.31e-13,
        "g4b1_max_reserve_mismatch_floored": 0.0,
        "g4b1_max_i2_violations": 0.0,
        "g4b1_max_i6_violations": 0.0,
        "g4b1_max_i7_violations": 0.0,
        "g4b1_p95_facts_forgone_c": 3584.0,
        "wake_total_node_evals_mean": 1000000.0,
        "arm_c_raw_total_node_evals_mean": 900000.0,
    }
    g2_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g4b2_max_cert_failures": 0.0,
        "g4b2_max_archive_replay_mismatches": 0.0,
        "g4b2_max_atomic_mismatches": 0.0,
        "g4b2_max_sleep_locks_lost_c": 0.0,
        "g4b2_max_duplicated_support_violations": 0.0,
        "g4b2_max_state_map_violations": 0.0,
        "g4b2_rejected_proof_count": 0.0,
        "g4b2_unknown_proof_count": 0.0,
    }
    g3_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g4b3_eligible_onset_episodes": 100.0,
        "g4b3_proposed_episodes": 15.0,
        "g4b3_proved_episodes": 15.0,
        "g4b3_installed_episodes": 12.0,
        "g4b3_wake_used_episodes": 12.0,
        "g4b3_qualifying_h7_pass_episodes": 12.0,
        "g4b3_unconditional_h7_pass_rate": 0.12,
        "g4b3_peak_egraph_nodes": 149.0,
        "g4b3_peak_egraph_classes": 128.0,
        "g4b3_p95_proof_work": 2605.0,
        "g4b3_uncond_net_bits_mean": 20.0,
    }
    g4a_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "min_g4b4_delta_ac": 0.0,
        "min_g4b4_delta_bc": 0.0,
        "g4b4_delta_bc_p05": 0.0,
        "g4b4_delta_bc_mean": 10.0,
        "g4b4_regret_ca_max": 0.0,
        "g4b4_regret_cb_p95": 0.0,
        "g4b4_regret_cb_max": 0.0,
    }
    g4b_tails = {
        "sprout_blocked_max_nodes": 0.0,
        "g4b4b_already_correct_a_episodes": 100.0,
        "min_g4b4_delta_ac": 38.14,
        "g4b4_delta_ac_median": 38.14,
        "g4b4_delta_ac_mean": 38.14,
        "g4b4_regret_ca_p95": 0.0,
        "g4b4_regret_ca_max": 0.0,
        "g4b4_horizon_128_mean_delta_ac": 38.14,
        "g4b4_horizon_256_mean_delta_ac": 38.14,
        "g4b4_horizon_512_mean_delta_ac": 38.14,
    }

    gates = []
    # G4B.1: Clean 1.0, Noisy 0.98 (8 tasks x 100 trials = 800/800 -> CP99 = 0.9943 >= 0.98)
    gates.append({
        "gate": "G4B.1",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {
            "passed": True,
            "clean": _make_stratum(
                [_make_task(f"SP:Task{i}:k1:clean", regime="clean", successes=100, trials=100, target_rate=1.0, task_count=8, tail_metrics=dict(g1_tails)) for i in range(8)],
                regime="clean",
                passed=True,
                target_rate=1.0,
            ),
            "noisy": _make_stratum(
                [_make_task(f"SP:Task{i}:k1:noisy", regime="noisy", successes=100, trials=100, target_rate=0.98, task_count=8, tail_metrics=dict(g1_tails)) for i in range(8)],
                regime="noisy",
                passed=True,
                target_rate=0.98,
            ),
        },
    })
    # G4B.2: Clean 1.0, Noisy 1.0
    gates.append({
        "gate": "G4B.2",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {
            "passed": True,
            "clean": _make_stratum(
                [_make_task("SP:Period6_LagRedundancy:k1:clean", regime="clean", successes=100, trials=100, target_rate=1.0, task_count=1, tail_metrics=dict(g2_tails))],
                regime="clean",
                passed=True,
                target_rate=1.0,
            ),
            "noisy": _make_stratum(
                [_make_task("SP:MV_Periodic:k2:noisy", regime="noisy", successes=100, trials=100, target_rate=1.0, task_count=1, tail_metrics=dict(g2_tails))],
                regime="noisy",
                passed=True,
                target_rate=1.0,
            ),
        },
    })
    # G4B.3: Clean 0.90, Noisy 0.010
    g3_clean_tails = dict(g3_tails, g4b3_installed_episodes=100.0, g4b3_wake_used_episodes=100.0, g4b3_qualifying_h7_pass_episodes=100.0, g4b3_unconditional_h7_pass_rate=1.0)
    gates.append({
        "gate": "G4B.3",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {
            "passed": True,
            "clean": _make_stratum(
                [_make_task("SP:Period6_LagRedundancy:k1:clean", regime="clean", successes=100, trials=100, target_rate=0.90, task_count=1, tail_metrics=g3_clean_tails)],
                regime="clean",
                passed=True,
                target_rate=0.90,
            ),
            "noisy": _make_stratum(
                [_make_task("SP:MV_Periodic:k2:noisy", regime="noisy", successes=12, trials=100, target_rate=0.010, task_count=1, tail_metrics=dict(g3_tails))],
                regime="noisy",
                passed=True,
                target_rate=0.010,
            ),
        },
    })
    # G4B.4a: Clean 1.0, Noisy 0.90
    gates.append({
        "gate": "G4B.4a",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {
            "passed": True,
            "clean": _make_stratum(
                [_make_task("SP:Period6_LagRedundancy:k1:clean", regime="clean", successes=100, trials=100, target_rate=1.0, task_count=1, tail_metrics=dict(g4a_tails))],
                regime="clean",
                passed=True,
                target_rate=1.0,
            ),
            "noisy": _make_stratum(
                [_make_task("SP:MV_Periodic:k2:noisy", regime="noisy", successes=99, trials=100, target_rate=0.90, task_count=1, tail_metrics=dict(g4a_tails))],
                regime="noisy",
                passed=True,
                target_rate=0.90,
            ),
        },
    })
    # G4B.4b: Clean 0.90
    gates.append({
        "gate": "G4B.4b",
        "passed": True,
        "excluded_cases": 0,
        "stratified": {
            "passed": True,
            "clean": _make_stratum(
                [_make_task("SP:Period6_LagRedundancy:k1:clean", regime="clean", successes=100, trials=100, target_rate=0.90, task_count=1, tail_metrics=dict(g4b_tails))],
                regime="clean",
                passed=True,
                target_rate=0.90,
            ),
        },
    })

    return {
        "provenance": {
            "git_commit_sha": _SELF_TEST_PROV_A["git_commit_sha"],
            "git_dirty": git_dirty,
            "source_tree_fnv1a128": _SELF_TEST_PROV_A["source_tree_fnv1a128"],
            "cargo_lock_fnv1a128": _SELF_TEST_PROV_A["cargo_lock_fnv1a128"],
            "package_version": "0.1.0",
            "rustc_version": "rustc 1.99.1",
            "target_triple": "x86_64-unknown-linux-gnu",
        },
        "all_passed": True,
        "overall_passed": True,
        "excluded_cases": 0,
        "cliff_counters": _zero_cliff_counters(),
        "gates": gates,
    }


def run_self_test() -> int:
    """Execute built-in adversarial validation and CLI guard tests."""
    m2a_gates = ["G2A.1", "G2A.2", "G2A.3", "G2A.4", "G2A.5"]
    m2b_gates = ["G2B.1", "G2B.2", "G2B.3", "G2B.4", "G2B.5"]
    m3_gates = list(_M3_GATES)
    m4a_gates = ["G4A.1", "G4A.2", "G4A.3", "G4A.4", "G4A.5", "G4A.6"]
    m4b_gates = ["G4B.1", "G4B.2", "G4B.3", "G4B.4a", "G4B.4b"]
    checks: list[tuple[str, bool, str]] = []

    manifest_req_tails = (
        load_manifest(DEFAULT_MANIFEST).get("required_tail_metrics")
        if DEFAULT_MANIFEST.is_file()
        else None
    )

    def expect_pass(name: str, fn: Any) -> None:
        try:
            fn()
            checks.append((name, True, "passed as expected"))
        except Exception as exc:
            checks.append((name, False, f"unexpected failure: {exc}"))

    def expect_reject(name: str, fn: Any, exc_type: type[Exception] = ValidationError) -> None:
        try:
            fn()
            checks.append((name, False, "unexpectedly succeeded (expected rejection)"))
        except exc_type as exc:
            checks.append((name, True, f"rejected as expected: {exc}"))
        except Exception as exc:
            checks.append((name, False, f"wrong exception type {type(exc).__name__}: {exc}"))

    # 1. Valid passing m2a and m2b reports (with expected_provenance & manifest required_tail_metrics)
    expect_pass(
        "1a. valid m2a (require_clean=False)",
        lambda: validate_suite_report(
            "m2a",
            _make_valid_m2a_report(git_dirty=False),
            m2a_gates,
            False,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    expect_pass(
        "1b. valid m2a (require_clean=True, matching expected_provenance)",
        lambda: validate_suite_report(
            "m2a",
            _make_valid_m2a_report(git_dirty=False),
            m2a_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    expect_pass(
        "1c. valid m2b (require_clean=False)",
        lambda: validate_suite_report(
            "m2b",
            _make_valid_m2b_report(git_dirty=False),
            m2b_gates,
            False,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    expect_pass(
        "1d. valid m2b (require_clean=True, matching expected_provenance)",
        lambda: validate_suite_report(
            "m2b",
            _make_valid_m2b_report(git_dirty=False),
            m2b_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_B,
            required_tail_metrics=manifest_req_tails,
        ),
    )

    # 2. Concentrated G2B.2 MV_AddEqz_k2_Comb 0/20 failure (other 9 tasks 20/20 -> pooled 180/200 = 0.90)
    def make_concentrated_g2b2_failure(forge_top_level: bool, forge_task_flags: bool = False) -> dict[str, Any]:
        rep = _make_valid_m2b_report(git_dirty=False)
        tasks = [
            _make_task(
                f"G2B.2:Task_{i}",
                regime="clean",
                successes=20,
                trials=20,
                target_rate=0.90,
                task_count=10,
                bank_count=1,
                tail_metrics={"min_target_comps": 1.0, "min_settled_comp_ticks": 64.0},
            )
            for i in range(9)
        ]
        bad_task = _make_task(
            "G2B.2:MV_AddEqz_k2_Comb",
            regime="clean",
            successes=0,
            trials=20,
            target_rate=0.90,
            task_count=10,
            bank_count=1,
            tail_metrics={"min_target_comps": 0.0, "min_settled_comp_ticks": 0.0},
        )
        if forge_task_flags:
            bad_task["passed"] = True
            bad_task["passes_fwer_binomial"] = True
        tasks.append(bad_task)
        stratum = _make_stratum(
            tasks,
            regime="clean",
            passed=forge_top_level,
            target_rate=0.90,
            bank_count=1,
            conj_mb=_make_multi_bank(0, 20, target_rate=0.90, bank_count=1),
        )
        for g in rep["gates"]:
            if g["gate"] == "G2B.2":
                g["passed"] = forge_top_level
                g["stratified"] = {"passed": forge_top_level, "clean": stratum}
        rep["all_passed"] = forge_top_level
        return rep

    expect_reject(
        "2a. concentrated G2B.2 MV_AddEqz_k2_Comb 0/20 failure (unforged)",
        lambda: validate_suite_report("m2b", make_concentrated_g2b2_failure(False), m2b_gates, False),
    )
    expect_reject(
        "2b. concentrated G2B.2 MV_AddEqz_k2_Comb 0/20 failure (forged passed=True)",
        lambda: validate_suite_report("m2b", make_concentrated_g2b2_failure(True, True), m2b_gates, False),
    )

    # 3. Forged top-level all_passed=True and gate.passed=True with hidden failures
    def forged_stratified_false() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"][0]["stratified"]["passed"] = False
        return rep

    def forged_task_passed_false() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"][0]["stratified"]["clean"]["tasks"][0]["passed"] = False
        return rep

    def forged_task_fwer_false() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"][0]["stratified"]["clean"]["tasks"][0]["passes_fwer_binomial"] = False
        return rep

    def forged_task_homog_false() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"][0]["stratified"]["clean"]["tasks"][0]["distribution"]["passes_homogeneity"] = False
        return rep

    expect_reject(
        "3a. forged all_passed=True & gate.passed=True with stratified.passed=False",
        lambda: validate_suite_report("m2b", forged_stratified_false(), m2b_gates, False),
    )
    expect_reject(
        "3b. forged all_passed=True & gate.passed=True with task.passed=False",
        lambda: validate_suite_report("m2b", forged_task_passed_false(), m2b_gates, False),
    )
    expect_reject(
        "3c. forged all_passed=True & gate.passed=True with passes_fwer_binomial=False",
        lambda: validate_suite_report("m2b", forged_task_fwer_false(), m2b_gates, False),
    )
    expect_reject(
        "3d. forged all_passed=True & gate.passed=True with passes_homogeneity=False",
        lambda: validate_suite_report("m2b", forged_task_homog_false(), m2b_gates, False),
    )

    # 4. R2 provenance binding, git_dirty=True, stale 7cb1ee0, mismatched digests, CLI guards
    expect_pass(
        "4a. git_dirty=True allowed when require_clean=False and no expected_provenance",
        lambda: validate_suite_report("m2a", _make_valid_m2a_report(git_dirty=True), m2a_gates, False),
    )
    expect_reject(
        "4b. git_dirty=True rejected when require_clean=True",
        lambda: validate_suite_report(
            "m2a",
            _make_valid_m2a_report(git_dirty=True),
            m2a_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
        ),
    )
    parser = build_parser()
    expect_reject(
        "4c. CLI guard rejects --require-clean --fast",
        lambda: validate_cli_args(parser.parse_args(["--require-clean", "--fast"])),
    )
    expect_reject(
        "4d. CLI guard rejects --require-clean --skip-golden",
        lambda: validate_cli_args(parser.parse_args(["--require-clean", "--skip-golden"])),
    )

    def stale_7cb1ee0_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report(git_dirty=False)
        rep["provenance"]["git_commit_sha"] = "7cb1ee0000000000000000000000000000000000"
        return rep

    def mismatched_source_digest_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report(git_dirty=False)
        rep["provenance"]["source_tree_fnv1a128"] = "f" * 32
        return rep

    expect_reject(
        "4e. R2 stale 7cb1ee0 clean report rejected under require_clean=True",
        lambda: validate_suite_report(
            "m2a",
            stale_7cb1ee0_report(),
            m2a_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
        ),
    )
    expect_reject(
        "4f. R2 stale 7cb1ee0 report rejected even when require_clean=False if expected_provenance provided",
        lambda: validate_suite_report(
            "m2a",
            stale_7cb1ee0_report(),
            m2a_gates,
            False,
            expected_provenance=_SELF_TEST_PROV_A,
        ),
    )
    expect_reject(
        "4g. R2 mismatched source_tree_fnv1a128 rejected",
        lambda: validate_suite_report(
            "m2a",
            mismatched_source_digest_report(),
            m2a_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
        ),
    )
    expect_reject(
        "4h. R2 require_clean=True fails if expected_provenance omitted",
        lambda: validate_suite_report(
            "m2a",
            _make_valid_m2a_report(git_dirty=False),
            m2a_gates,
            True,
            expected_provenance=None,
        ),
    )
    expect_reject(
        "4i. R2 require_clean=True fails if live worktree is dirty",
        lambda: validate_suite_report(
            "m2a",
            _make_valid_m2a_report(git_dirty=False),
            m2a_gates,
            True,
            expected_provenance={**_SELF_TEST_PROV_A, "git_dirty": True},
        ),
    )

    def test_rebuild_flag_and_fnv1a_vectors() -> None:
        parsed_default = parser.parse_args([])
        parsed_rebuild = parser.parse_args(["--rebuild"])
        if parsed_default.rebuild is not False or parsed_rebuild.rebuild is not True:
            raise AssertionError("--rebuild flag parse mismatch")
        if fnv1a_128_hex(b"") != "6c62272e07bb014262b821756295c58d":
            raise AssertionError("FNV-1a-128 offset basis mismatch")
        if abs(binomial_lower_tail_p_value(0, 2, 0.5) - 0.25) > 1e-12:
            raise AssertionError("binomial_lower_tail_p_value(0, 2, 0.5) != 0.25")
        if abs(binomial_lower_tail_p_value(1, 2, 0.5) - 0.75) > 1e-12:
            raise AssertionError("binomial_lower_tail_p_value(1, 2, 0.5) != 0.75")
        if binomial_lower_tail_p_value(0, 10000, 0.9) != 0.0 and binomial_lower_tail_p_value(0, 10000, 0.9) > 1e-300:
            raise AssertionError("binomial_lower_tail_p_value large n precision error")
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            (root / "Cargo.toml").write_text("[package]\nname = \"x\"\n", encoding="utf-8")
            (root / "Cargo.lock").write_text("# lock\n", encoding="utf-8")
            (root / "scripts").mkdir()
            (root / "scripts" / "build.rs").write_text("fn main() {}\n", encoding="utf-8")
            (root / "src").mkdir()
            (root / "src" / "lib.rs").write_text("pub fn f() {}\n", encoding="utf-8")
            src_hex = source_tree_fnv1a128(root)
            lock_hex = cargo_lock_fnv1a128(root)
            if len(src_hex) != 32 or len(lock_hex) != 32:
                raise AssertionError("Expected 32-hex-char digests")

    expect_pass("4j. --rebuild CLI flag, FNV-1a-128 vectors, & binomial p-value", test_rebuild_flag_and_fnv1a_vectors)

    # 5. cliff_counters.sprout_blocked_max_nodes > 0 or excluded_cases > 0
    def sprout_blocked_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["cliff_counters"]["sprout_blocked_max_nodes"] = 1
        return rep

    def top_excluded_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["excluded_cases"] = 2
        return rep

    def gate_excluded_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["gates"][0]["excluded_cases"] = 1
        return rep

    expect_reject(
        "5a. sprout_blocked_max_nodes > 0 rejected",
        lambda: validate_suite_report("m2a", sprout_blocked_report(), m2a_gates, False),
    )
    expect_reject(
        "5b. top-level excluded_cases > 0 rejected",
        lambda: validate_suite_report("m2a", top_excluded_report(), m2a_gates, False),
    )
    expect_reject(
        "5c. gate-level excluded_cases > 0 rejected",
        lambda: validate_suite_report("m2a", gate_excluded_report(), m2a_gates, False),
    )

    # 5d-5g. Binding counters: missing expected counters fail; optional ones report "missing"
    def missing_counter_report(counter: str) -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        del rep["cliff_counters"][counter]
        return rep

    for counter in EXPECTED_BINDING_COUNTERS:
        expect_reject(
            f"5d. missing expected cliff_counters.{counter} rejected (not read as zero)",
            lambda c=counter: validate_suite_report("m2a", missing_counter_report(c), m2a_gates, False),
        )

    def negative_optional_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["cliff_counters"]["replay_budget_exhausted"] = -1
        return rep

    expect_reject(
        "5e. malformed optional split counter rejected",
        lambda: validate_suite_report("m2a", negative_optional_report(), m2a_gates, False),
    )

    def binding_totals_and_disposition_list() -> None:
        rep = _make_valid_m2a_report()
        rep["cliff_counters"].update(
            {"sprout_budget_exhausted": 7, "candidate_list_truncated": 3, "eval_cap_exhausted": 7}
        )
        summary = validate_suite_report("m2a", rep, m2a_gates, False)
        totals = summary["binding_counter_totals"]
        if totals["lag_horizon_bound"] != 0 or totals["replay_budget_exhausted"] != "missing":
            raise AssertionError(f"zero vs missing not distinguished: {totals}")
        if totals["eval_cap_exhausted"] != 7:
            raise AssertionError(f"present split counter not reported: {totals}")
        bindings = bindings_requiring_disposition(
            {"m2a": summary, "m2b": {"suite": "m2b", "passed": False, "error": "x"}}
        )
        expected = [
            {"suite": "m2a", "counter": "sprout_budget_exhausted", "total": 7},
            {"suite": "m2a", "counter": "candidate_list_truncated", "total": 3},
            {"suite": "m2a", "counter": "eval_cap_exhausted", "total": 7},
        ]
        if bindings != expected:
            raise AssertionError(f"unexpected bindings list: {bindings}")
        hard_fail_only = {"binding_counter_totals": {"sprout_blocked_max_nodes": 5}}
        if bindings_requiring_disposition({"x": hard_fail_only}):
            raise AssertionError("sprout_blocked_max_nodes must not enter the disposition list")

    expect_pass("5f. binding totals distinguish zero/missing; disposition list", binding_totals_and_disposition_list)

    # 6. Missing expected gate (G2B.2 omitted) & empty stratified
    def missing_g2b2_report() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"] = [g for g in rep["gates"] if g["gate"] != "G2B.2"]
        return rep

    def empty_strata_report() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        rep["gates"][0]["stratified"] = {"passed": True}
        return rep

    expect_reject(
        "6a. missing expected gate G2B.2 rejected",
        lambda: validate_suite_report("m2b", missing_g2b2_report(), m2b_gates, False),
    )
    expect_reject(
        "6b. stratified with neither clean nor noisy rejected",
        lambda: validate_suite_report("m2b", empty_strata_report(), m2b_gates, False),
    )

    # 7. Non-finite / null / bool / NaN / missing / empty / missing-required-key tail_metrics
    for label, bad_val in (
        ("NaN", float("nan")),
        ("Inf", float("inf")),
        ("null", None),
        ("bool", True),
    ):
        def make_bad_tail(val: Any = bad_val) -> dict[str, Any]:
            rep = copy.deepcopy(_make_valid_m2a_report())
            rep["gates"][0]["stratified"]["clean"]["tasks"][0]["tail_metrics"] = {
                "max_target_kt_bits": val
            }
            return rep

        expect_reject(
            f"7. tail_metrics with {label} rejected",
            lambda fn=make_bad_tail: validate_suite_report("m2a", fn(), m2a_gates, False),
        )

    expect_reject(
        "7e. strict JSON parser rejects NaN literal",
        lambda: parse_json_strict('{"x": NaN}'),
        exc_type=ValueError,
    )

    def missing_tail_metrics_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        del rep["gates"][0]["stratified"]["clean"]["tasks"][0]["tail_metrics"]
        return rep

    def empty_tail_metrics_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["gates"][0]["stratified"]["clean"]["tasks"][0]["tail_metrics"] = {}
        return rep

    def missing_manifest_required_key_report() -> dict[str, Any]:
        rep = _make_valid_m2b_report()
        # G2B.2 requires both min_target_comps and min_settled_comp_ticks
        del rep["gates"][1]["stratified"]["clean"]["tasks"][0]["tail_metrics"][
            "min_settled_comp_ticks"
        ]
        return rep

    expect_reject(
        "7f. R4 missing tail_metrics rejected",
        lambda: validate_suite_report("m2a", missing_tail_metrics_report(), m2a_gates, False),
    )
    expect_reject(
        "7g. R4 empty tail_metrics rejected",
        lambda: validate_suite_report("m2a", empty_tail_metrics_report(), m2a_gates, False),
    )
    if manifest_req_tails is not None:
        expect_reject(
            "7h. R4 missing manifest-required metric key rejected",
            lambda: validate_suite_report(
                "m2b",
                missing_manifest_required_key_report(),
                m2b_gates,
                False,
                required_tail_metrics=manifest_req_tails,
            ),
        )

    # 8. R4 statistical & conjunction counterexamples
    def clean_missing_conj_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["gates"][0]["stratified"]["clean"]["seed_conjunction_multi_bank"] = None
        return rep

    def clean_conj_0_of_100_passed_false_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        rep["gates"][0]["stratified"]["clean"]["seed_conjunction_multi_bank"] = _make_multi_bank(
            0, 100, target_rate=0.90, bank_count=5
        )
        return rep

    def zero_of_100_forged_passed_and_p0_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        stratum = rep["gates"][0]["stratified"]["clean"]
        task = stratum["tasks"][0]
        task["total_successes"] = 0
        task["total_trials"] = 100
        task["empirical_rate"] = 0.0
        task["lower_bound_99"] = 0.0
        task["binomial_lower_tail_p"] = 0.0
        task["passed"] = True
        task["passes_fwer_binomial"] = True
        stratum["worst_task_label"] = task["task_label"]
        stratum["worst_task_rate"] = 0.0
        return rep

    def zero_of_100_forged_p_099_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        stratum = rep["gates"][0]["stratified"]["clean"]
        task = stratum["tasks"][0]
        task["total_successes"] = 0
        task["total_trials"] = 100
        task["empirical_rate"] = 0.0
        task["lower_bound_99"] = 0.0
        task["binomial_lower_tail_p"] = 0.99
        task["passed"] = True
        task["passes_fwer_binomial"] = True
        stratum["worst_task_label"] = task["task_label"]
        stratum["worst_task_rate"] = 0.0
        return rep

    def failed_pooled_mb_with_passing_conj_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        stratum = rep["gates"][0]["stratified"]["clean"]
        # Homogeneity fails on pooled_multi_bank (p_value=0.001 < 0.01) while conj passes
        stratum["pooled_multi_bank"] = _make_multi_bank(
            200, 200, target_rate=0.90, bank_count=5, p_value=0.001
        )
        return rep

    def make_fast_single_bank_m2a_report() -> dict[str, Any]:
        rep = _make_valid_m2a_report()
        for g in rep["gates"]:
            target = 0.85 if g["gate"] in ("G2A.4", "G2A.5") else 0.90
            for sname in ("clean", "noisy"):
                if sname not in g["stratified"]:
                    continue
                s = g["stratified"][sname]
                new_tasks = [
                    _make_task(
                        t["task_label"],
                        regime=sname,
                        successes=19,
                        trials=20,
                        target_rate=target,
                        task_count=len(s["tasks"]),
                        bank_count=1,
                        tail_metrics=t["tail_metrics"],
                    )
                    for t in s["tasks"]
                ]
                g["stratified"][sname] = _make_stratum(
                    new_tasks,
                    regime=sname,
                    passed=True,
                    target_rate=target,
                    bank_count=1,
                )
        return rep

    expect_reject(
        "8a. R4 clean stratum missing seed_conjunction_multi_bank rejected",
        lambda: validate_suite_report("m2a", clean_missing_conj_report(), m2a_gates, False),
    )
    expect_reject(
        "8b. R4 clean conjunction 0/100 passed=False rejected",
        lambda: validate_suite_report(
            "m2a", clean_conj_0_of_100_passed_false_report(), m2a_gates, False
        ),
    )
    expect_reject(
        "8c. R4 0/100 task with forged passed=True & binomial_lower_tail_p=0 rejected",
        lambda: validate_suite_report(
            "m2a", zero_of_100_forged_passed_and_p0_report(), m2a_gates, False
        ),
    )
    expect_reject(
        "8d. R4 forged binomial_lower_tail_p=0.99 on 0/100 rejected",
        lambda: validate_suite_report("m2a", zero_of_100_forged_p_099_report(), m2a_gates, False),
    )
    expect_reject(
        "8e. R4 failed pooled_multi_bank with passing conj rejected",
        lambda: validate_suite_report(
            "m2a", failed_pooled_mb_with_passing_conj_report(), m2a_gates, False
        ),
    )
    expect_pass(
        "8f. fast single-bank (enforce_pooled_cp=False) passes when pooled_rate >= target_rate",
        lambda: validate_suite_report(
            "m2a",
            make_fast_single_bank_m2a_report(),
            m2a_gates,
            False,
            enforce_pooled_cp=False,
        ),
    )
    expect_reject(
        "8g. single-bank 19/20 rejected under standard enforce_pooled_cp=True",
        lambda: validate_suite_report(
            "m2a",
            make_fast_single_bank_m2a_report(),
            m2a_gates,
            False,
            enforce_pooled_cp=True,
        ),
    )

    # 9. Verify manifest exists & loads cleanly alongside self-test if present
    if DEFAULT_MANIFEST.is_file():
        expect_pass("9a. default manifest loads cleanly", lambda: load_manifest(DEFAULT_MANIFEST))

    def test_main_cli_guard() -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            json_out = Path(tmpdir) / "verdict.json"
            with contextlib.redirect_stderr(io.StringIO()):
                rc = main(["--require-clean", "--fast", "--json-out", str(json_out)])
            if rc == 0:
                raise AssertionError("Expected non-zero exit for --require-clean --fast")
            if not json_out.is_file():
                raise AssertionError("Expected --json-out verdict file on CLI guard failure")

    expect_pass("9b. main() rejects --require-clean --fast with exit != 0", test_main_cli_guard)

    # 10. M4a schema, G4A.7 (H6), canonical arm audit, and tail checks
    expect_pass(
        "10a. valid m4a (S-B fails G4A.5 while canonical S-A passes, require_clean=True)",
        lambda: validate_suite_report(
            "m4a",
            _make_valid_m4a_report(git_dirty=False, sb_fails_g4a5=True),
            m4a_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
            required_tail_metrics=manifest_req_tails,
            require_overall_passed=True,
            require_h6_decision=True,
        ),
    )

    def m4a_overall_false() -> dict[str, Any]:
        rep = _make_valid_m4a_report()
        rep["overall_passed"] = False
        return rep

    def m4a_bad_h6() -> dict[str, Any]:
        rep = _make_valid_m4a_report()
        rep["h6_decision"]["canonical_arm_passed_all_gates"] = False
        return rep

    def m4a_canonical_sa_failed() -> dict[str, Any]:
        rep = _make_valid_m4a_report()
        rep["gates"][4]["sa_audit"]["passed"] = False
        return rep

    def m4a_missing_tail() -> dict[str, Any]:
        rep = _make_valid_m4a_report()
        del rep["gates"][2]["stratified"]["noisy"]["tasks"][0]["tail_metrics"]["mean_l_epi_advantage"]
        return rep

    expect_reject(
        "10b. m4a overall_passed=False rejected",
        lambda: validate_suite_report(
            "m4a", m4a_overall_false(), m4a_gates, False, require_overall_passed=True, require_h6_decision=True
        ),
    )
    expect_reject(
        "10c. m4a canonical_arm_passed_all_gates=False rejected",
        lambda: validate_suite_report(
            "m4a", m4a_bad_h6(), m4a_gates, False, require_overall_passed=True, require_h6_decision=True
        ),
    )
    expect_reject(
        "10d. m4a canonical S-A audit passed=False rejected",
        lambda: validate_suite_report(
            "m4a", m4a_canonical_sa_failed(), m4a_gates, False, require_overall_passed=True, require_h6_decision=True
        ),
    )
    if manifest_req_tails is not None:
        expect_reject(
            "10e. m4a missing G4A.3 required tail metric rejected",
            lambda: validate_suite_report(
                "m4a",
                m4a_missing_tail(),
                m4a_gates,
                False,
                required_tail_metrics=manifest_req_tails,
                require_overall_passed=True,
                require_h6_decision=True,
            ),
        )

    # 11. M4b schema, overall_passed, G4B.1-G4B.4b stratified FWER, and tail checks
    expect_pass(
        "11a. valid m4b (require_clean=True, matching expected_provenance)",
        lambda: validate_suite_report(
            "m4b",
            _make_valid_m4b_report(git_dirty=False),
            m4b_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
            required_tail_metrics=manifest_req_tails,
            require_overall_passed=True,
        ),
    )

    def m4b_overall_false() -> dict[str, Any]:
        rep = _make_valid_m4b_report()
        rep["overall_passed"] = False
        return rep

    def m4b_missing_g4b1_tail() -> dict[str, Any]:
        rep = _make_valid_m4b_report()
        del rep["gates"][0]["stratified"]["clean"]["tasks"][0]["tail_metrics"][
            "g4b1_consolidation_excess_over_max_ab_max"
        ]
        return rep

    def m4b_forged_g4b3_zero_noisy() -> dict[str, Any]:
        rep = _make_valid_m4b_report()
        stratum = rep["gates"][2]["stratified"]["noisy"]
        task = stratum["tasks"][0]
        task["total_successes"] = 0
        task["empirical_rate"] = 0.0
        task["lower_bound_99"] = 0.0
        task["binomial_lower_tail_p"] = binomial_lower_tail_p_value(0, 100, 0.010)
        task["passed"] = True
        task["passes_fwer_binomial"] = True
        stratum["worst_task_rate"] = 0.0
        stratum["pooled_multi_bank"]["pooled"]["total_successes"] = 0
        stratum["pooled_multi_bank"]["pooled"]["pooled_rate"] = 0.0
        stratum["pooled_multi_bank"]["pooled"]["lower_bound_99"] = 0.0
        return rep

    def m4b_missing_g4b4b_tail() -> dict[str, Any]:
        rep = _make_valid_m4b_report()
        del rep["gates"][4]["stratified"]["clean"]["tasks"][0]["tail_metrics"][
            "g4b4_horizon_256_mean_delta_ac"
        ]
        return rep

    expect_reject(
        "11b. m4b overall_passed=False rejected",
        lambda: validate_suite_report(
            "m4b", m4b_overall_false(), m4b_gates, False, require_overall_passed=True
        ),
    )
    expect_reject(
        "11c. m4b G4B.3 forged 0/100 noisy pass rejected",
        lambda: validate_suite_report(
            "m4b", m4b_forged_g4b3_zero_noisy(), m4b_gates, False, require_overall_passed=True
        ),
    )
    if manifest_req_tails is not None:
        expect_reject(
            "11d. m4b missing G4B.1 required tail metric rejected",
            lambda: validate_suite_report(
                "m4b",
                m4b_missing_g4b1_tail(),
                m4b_gates,
                False,
                required_tail_metrics=manifest_req_tails,
                require_overall_passed=True,
            ),
        )
        expect_reject(
            "11e. m4b missing G4B.4b required tail metric rejected",
            lambda: validate_suite_report(
                "m4b",
                m4b_missing_g4b4b_tail(),
                m4b_gates,
                False,
                required_tail_metrics=manifest_req_tails,
                require_overall_passed=True,
            ),
        )

    # 12. M3 single-/multi-bank shapes, exact-policy gates, and Option D task tails.
    def m3_missing_gate() -> dict[str, Any]:
        rep = _make_valid_m3_report()
        rep["gates"] = [gate for gate in rep["gates"] if gate["gate"] != "G3.5b"]
        return rep

    def m3_missing_tail() -> dict[str, Any]:
        rep = _make_valid_m3_report()
        gate = next(g for g in rep["gates"] if g["gate"] == "G3.1")
        task = next(
            t
            for t in gate["stratified"]["clean"]["tasks"]
            if t["task_label"].startswith("G3.1:SpecTransp(")
        )
        del task["tail_metrics"]["max_spec_transp_failed"]
        return rep

    def m3_forged_exact_failure() -> dict[str, Any]:
        rep = _make_valid_m3_report()
        gate = next(g for g in rep["gates"] if g["gate"] == "G3.1")
        pooled = gate["multi_bank"]["pooled"]
        pooled["total_successes"] -= 1
        pooled["pooled_rate"] = pooled["total_successes"] / pooled["total_trials"]
        pooled["lower_bound_99"] = clopper_pearson_lower_bound(
            pooled["total_successes"], pooled["total_trials"], 0.99
        )
        pooled["passes_pooled"] = pooled["lower_bound_99"] >= pooled["target_rate"]
        gate["multi_bank"]["passed"] = (
            pooled["passes_pooled"]
            and gate["multi_bank"]["distribution"]["passes_homogeneity"]
        )
        return rep

    def m3_forged_pooled_failure() -> dict[str, Any]:
        rep = _make_valid_m3_report()
        gate = next(g for g in rep["gates"] if g["gate"] == "G3.2")
        pooled = gate["multi_bank"]["pooled"]
        pooled["passes_pooled"] = False
        gate["multi_bank"]["passed"] = False
        return rep

    for gate_name in ("G3.2", "G3.3", "G3.4", "G3.5a"):
        expect_reject(
            f"M3 forged {gate_name} target below registered rate",
            lambda gate_name=gate_name: _validate_m3_test_report(
                _forge_m3_target_rate(
                    _make_valid_m3_report(),
                    gate_name,
                    M3_TARGET_RATES[gate_name] - 0.01,
                )
            ),
        )

    def m3_forged_nearby_pooled_target() -> None:
        rep = _make_valid_m3_report()
        gate = next(g for g in rep["gates"] if g["gate"] == "G3.2")
        gate["multi_bank"]["pooled"]["target_rate"] -= 5e-13
        _validate_m3_test_report(rep)

    expect_reject(
        "M3 non-exact pooled target within generic tolerance rejected",
        m3_forged_nearby_pooled_target,
    )

    expect_reject(
        "M3 forged G3.1 conservation metric rejected despite pooled_metric_passed",
        lambda: _validate_m3_test_report(
            _forge_m3_special_metric(
                _make_valid_m3_report(),
                "G3.1",
                "max_epistemic_mdl_err",
                "g31_max_epistemic_mdl_err",
                2.0 * M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
            )
        ),
    )
    expect_reject(
        "M3 forged G3.5b split-tax metric rejected despite pooled_metric_passed",
        lambda: _validate_m3_test_report(
            _forge_m3_special_metric(
                _make_valid_m3_report(),
                "G3.5b",
                "min_split_tax_bits",
                "g35b_min_analytical_split_tax_bits",
                M3_G35B_MIN_SPLIT_TAX_BITS - 0.01,
            )
        ),
    )

    def m3_metric_boundaries() -> None:
        rep = _make_valid_m3_report()
        _forge_m3_special_metric(
            rep,
            "G3.1",
            "max_epistemic_mdl_err",
            "g31_max_epistemic_mdl_err",
            M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
        )
        _forge_m3_special_metric(
            rep,
            "G3.5b",
            "min_split_tax_bits",
            "g35b_min_analytical_split_tax_bits",
            M3_G35B_MIN_SPLIT_TAX_BITS,
        )
        _validate_m3_test_report(rep)

    expect_pass("M3 registered metric boundaries accept equality", m3_metric_boundaries)

    expect_pass(
        "12a. valid m3 standard report accepts exact-policy G3.1/G3.5b",
        lambda: validate_suite_report(
            "m3",
            _make_valid_m3_report(git_dirty=False, multi_bank=True),
            m3_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    expect_pass(
        "12b. valid m3 fast single-bank report",
        lambda: validate_suite_report(
            "m3",
            _make_valid_m3_report(git_dirty=False, multi_bank=False),
            m3_gates,
            True,
            expected_provenance=_SELF_TEST_PROV_A,
            required_tail_metrics=manifest_req_tails,
            enforce_pooled_cp=False,
        ),
    )
    expect_reject(
        "12c. m3 missing G3.5b rejected",
        lambda: validate_suite_report(
            "m3",
            m3_missing_gate(),
            m3_gates,
            False,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    if manifest_req_tails is not None:
        expect_reject(
            "12d. m3 missing G3.1 SpecTransp Option D tail rejected",
            lambda: validate_suite_report(
                "m3",
                m3_missing_tail(),
                m3_gates,
                False,
                required_tail_metrics=manifest_req_tails,
            ),
        )
    expect_reject(
        "12e. m3 forged G3.1 exact-policy failure rejected",
        lambda: validate_suite_report(
            "m3",
            m3_forged_exact_failure(),
            m3_gates,
            False,
            required_tail_metrics=manifest_req_tails,
        ),
    )
    expect_reject(
        "12f. m3 forged G3.2 pooled failure rejected",
        lambda: validate_suite_report(
            "m3",
            m3_forged_pooled_failure(),
            m3_gates,
            False,
            required_tail_metrics=manifest_req_tails,
        ),
    )

    from m5_baseline_self_tests import run_m5_self_tests

    run_m5_self_tests(expect_pass, expect_reject, manifest_req_tails, _SELF_TEST_PROV_A)

    from m6_baseline_self_tests import run_m6_self_tests

    run_m6_self_tests(expect_pass, expect_reject, manifest_req_tails, _SELF_TEST_PROV_A)

    from toolchain_pin_self_tests import run_toolchain_pin_self_tests

    run_toolchain_pin_self_tests(expect_pass, expect_reject, _SELF_TEST_PROV_A)

    passed_count = sum(1 for _, ok, _ in checks if ok)
    total_count = len(checks)
    for name, ok, detail in checks:
        status = "PASS" if ok else "FAIL"
        print(f"[{status}] {name}: {detail}")
    print(f"Self-test summary: {passed_count}/{total_count} passed")
    return 0 if passed_count == total_count else 1


class CheckRetainedBaselinesTests(unittest.TestCase):
    """Run the adversarial checks under unittest discovery."""

    def test_study_overrides_rejected_as_acceptance_evidence(self) -> None:
        """R-G4 / DR #58: any report carrying study_overrides is rejected, even without --require-clean."""
        errors: list[str] = []
        _validate_provenance(
            "m2a",
            {"git_dirty": False, "study_overrides": {"candidate_feature_cap": 12}},
            False,
            None,
            errors,
        )
        self.assertTrue(any("study_overrides" in e for e in errors), errors)
        clean: list[str] = []
        _validate_provenance("m2a", {"git_dirty": False}, False, None, clean)
        self.assertFalse(any("study_overrides" in e for e in clean), clean)

    def test_m3_manifest_and_cli_registration(self) -> None:
        manifest = load_manifest(DEFAULT_MANIFEST)
        suite = manifest["suites"]["m3"]
        self.assertEqual(
            M3_TARGET_RATES,
            {
                "G3.1": 1.0,
                "G3.2": 0.90,
                "G3.3": 0.90,
                "G3.4": 0.90,
                "G3.5a": 0.95,
                "G3.5b": 1.0,
            },
        )
        self.assertEqual(suite["subcommand"], "verify-m3")
        self.assertEqual(suite["expected_gates"], _M3_GATES)
        self.assertEqual(
            suite["tiers"]["standard"]["args"],
            ["--banks", "5", "--seed-offset", "20", "--seeds", "20"],
        )
        self.assertEqual(
            suite["tiers"]["fast"]["args"],
            ["--seed-offset", "0", "--seeds", "20"],
        )
        self.assertEqual(build_parser().parse_args(["--suite", "m3"]).suite, "m3")

    def test_m3_non_holdout_closeout_report_shape(self) -> None:
        report_path = DEFAULT_MANIFEST.parent / "evidence" / "m3_v2" / "verify_m3_holdout_50100.json"
        report = parse_json_strict(report_path.read_text(encoding="utf-8"))
        self.assertTrue(
            validate_suite_report(
                "m3",
                report,
                _M3_GATES,
                False,
                required_tail_metrics=load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"],
            )["passed"]
        )

    def test_m3_standard_multi_bank_exact_policy_report(self) -> None:
        self.assertTrue(
            validate_suite_report(
                "m3",
                _make_valid_m3_report(git_dirty=False, multi_bank=True),
                _M3_GATES,
                True,
                expected_provenance=_SELF_TEST_PROV_A,
                required_tail_metrics=load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"],
            )["passed"]
        )

    def test_m3_fast_single_bank_report(self) -> None:
        self.assertTrue(
            validate_suite_report(
                "m3",
                _make_valid_m3_report(git_dirty=False, multi_bank=False),
                _M3_GATES,
                True,
                expected_provenance=_SELF_TEST_PROV_A,
                required_tail_metrics=load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"],
                enforce_pooled_cp=False,
            )["passed"]
        )

    def test_m3_missing_gate_and_required_tail_rejected(self) -> None:
        requirements = load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"]
        missing_gate = _make_valid_m3_report()
        missing_gate["gates"] = [
            gate for gate in missing_gate["gates"] if gate["gate"] != "G3.5b"
        ]
        with self.assertRaises(ValidationError):
            validate_suite_report("m3", missing_gate, _M3_GATES, False, required_tail_metrics=requirements)

        missing_tail = _make_valid_m3_report()
        g31 = next(g for g in missing_tail["gates"] if g["gate"] == "G3.1")
        spec_task = next(
            t
            for t in g31["stratified"]["clean"]["tasks"]
            if t["task_label"].startswith("G3.1:SpecTransp(")
        )
        del spec_task["tail_metrics"]["max_spec_transp_failed"]
        with self.assertRaises(ValidationError):
            validate_suite_report("m3", missing_tail, _M3_GATES, False, required_tail_metrics=requirements)

    def test_m3_forged_exact_and_pooled_failures_rejected(self) -> None:
        requirements = load_manifest(DEFAULT_MANIFEST)["required_tail_metrics"]
        forged_exact = _make_valid_m3_report()
        g31 = next(g for g in forged_exact["gates"] if g["gate"] == "G3.1")
        pooled = g31["multi_bank"]["pooled"]
        pooled["total_successes"] -= 1
        pooled["pooled_rate"] = pooled["total_successes"] / pooled["total_trials"]
        pooled["lower_bound_99"] = clopper_pearson_lower_bound(
            pooled["total_successes"], pooled["total_trials"], 0.99
        )
        pooled["passes_pooled"] = pooled["lower_bound_99"] >= pooled["target_rate"]
        g31["multi_bank"]["passed"] = False
        with self.assertRaises(ValidationError):
            validate_suite_report("m3", forged_exact, _M3_GATES, False, required_tail_metrics=requirements)

        forged_pooled = _make_valid_m3_report()
        g32 = next(g for g in forged_pooled["gates"] if g["gate"] == "G3.2")
        g32["multi_bank"]["pooled"]["passes_pooled"] = False
        g32["multi_bank"]["passed"] = False
        with self.assertRaises(ValidationError):
            validate_suite_report("m3", forged_pooled, _M3_GATES, False, required_tail_metrics=requirements)

    def test_m3_forged_registered_target_rates_rejected(self) -> None:
        for gate_name in ("G3.2", "G3.3", "G3.4", "G3.5a"):
            with self.subTest(gate=gate_name):
                forged = _forge_m3_target_rate(
                    _make_valid_m3_report(),
                    gate_name,
                    M3_TARGET_RATES[gate_name] - 0.01,
                )
                with self.assertRaises(ValidationError):
                    _validate_m3_test_report(forged)

        forged_top_pooled = _make_valid_m3_report()
        g32 = next(g for g in forged_top_pooled["gates"] if g["gate"] == "G3.2")
        g32["multi_bank"]["pooled"]["target_rate"] -= 5e-13
        with self.assertRaises(ValidationError):
            _validate_m3_test_report(forged_top_pooled)

        forged_stratum_pooled = _make_valid_m3_report()
        g32 = next(g for g in forged_stratum_pooled["gates"] if g["gate"] == "G3.2")
        g32["stratified"]["clean"]["pooled_multi_bank"]["pooled"]["target_rate"] -= 5e-13
        with self.assertRaises(ValidationError):
            _validate_m3_test_report(forged_stratum_pooled)

        forged_fast_gate = _make_valid_m3_report(multi_bank=False)
        g35a = next(g for g in forged_fast_gate["gates"] if g["gate"] == "G3.5a")
        g35a["target_rate"] -= 5e-13
        with self.assertRaises(ValidationError):
            _validate_m3_test_report(forged_fast_gate, enforce_pooled_cp=False)

    def test_m3_forged_special_metric_tails_and_summaries_rejected(self) -> None:
        forged_g31 = _forge_m3_special_metric(
            _make_valid_m3_report(),
            "G3.1",
            "max_epistemic_mdl_err",
            "g31_max_epistemic_mdl_err",
            2.0 * M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
        )
        with self.assertRaises(ValidationError) as g31_error:
            _validate_m3_test_report(forged_g31)
        self.assertIn("must be in [0, 1e-11]", str(g31_error.exception))

        forged_g31_tail = _make_valid_m3_report()
        g31 = next(g for g in forged_g31_tail["gates"] if g["gate"] == "G3.1")
        noisy_cons = g31["stratified"]["noisy"]["tasks"][0]
        noisy_cons["tail_metrics"]["max_epistemic_mdl_err"] = (
            2.0 * M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL
        )
        with self.assertRaises(ValidationError) as g31_tail_error:
            _validate_m3_test_report(forged_g31_tail)
        self.assertIn("G3.1.task[", str(g31_tail_error.exception))

        forged_g31_pooled = _make_valid_m3_report()
        g31 = next(g for g in forged_g31_pooled["gates"] if g["gate"] == "G3.1")
        g31["pooled_metric_value"] = 2.0 * M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL
        with self.assertRaises(ValidationError) as g31_pooled_error:
            _validate_m3_test_report(forged_g31_pooled)
        self.assertIn("pooled_metric_value must be in [0, 1e-11]", str(g31_pooled_error.exception))

        forged_g31_summary = _make_valid_m3_report()
        forged_g31_summary["g31_max_epistemic_mdl_err"] = (
            2.0 * M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL
        )
        with self.assertRaises(ValidationError) as g31_summary_error:
            _validate_m3_test_report(forged_g31_summary)
        self.assertIn(
            "g31_max_epistemic_mdl_err must be in [0, 1e-11]",
            str(g31_summary_error.exception),
        )

        forged_g35b = _forge_m3_special_metric(
            _make_valid_m3_report(),
            "G3.5b",
            "min_split_tax_bits",
            "g35b_min_analytical_split_tax_bits",
            M3_G35B_MIN_SPLIT_TAX_BITS - 0.01,
        )
        with self.assertRaises(ValidationError) as g35b_error:
            _validate_m3_test_report(forged_g35b)
        self.assertIn("must be >= 6.58", str(g35b_error.exception))

        forged_g35b_tail = _make_valid_m3_report()
        g35b = next(g for g in forged_g35b_tail["gates"] if g["gate"] == "G3.5b")
        noisy_split = g35b["stratified"]["noisy"]["tasks"][0]
        noisy_split["tail_metrics"]["min_split_tax_bits"] = M3_G35B_MIN_SPLIT_TAX_BITS - 0.01
        with self.assertRaises(ValidationError) as g35b_tail_error:
            _validate_m3_test_report(forged_g35b_tail)
        self.assertIn("G3.5b.task[", str(g35b_tail_error.exception))

        forged_g35b_pooled = _make_valid_m3_report()
        g35b = next(g for g in forged_g35b_pooled["gates"] if g["gate"] == "G3.5b")
        g35b["pooled_metric_value"] = M3_G35B_MIN_SPLIT_TAX_BITS - 0.01
        with self.assertRaises(ValidationError) as g35b_pooled_error:
            _validate_m3_test_report(forged_g35b_pooled)
        self.assertIn("pooled_metric_value must be >= 6.58", str(g35b_pooled_error.exception))

        forged_g35b_summary = _make_valid_m3_report()
        forged_g35b_summary["g35b_min_analytical_split_tax_bits"] = (
            M3_G35B_MIN_SPLIT_TAX_BITS - 0.01
        )
        with self.assertRaises(ValidationError) as g35b_summary_error:
            _validate_m3_test_report(forged_g35b_summary)
        self.assertIn(
            "g35b_min_analytical_split_tax_bits must be >= 6.58",
            str(g35b_summary_error.exception),
        )

    def test_m3_conservation_summary_uses_exact_comparison(self) -> None:
        report = _make_valid_m3_report()
        g31 = next(g for g in report["gates"] if g["gate"] == "G3.1")
        g31["pooled_metric_value"] = 5e-12
        with self.assertRaises(ValidationError) as error:
            _validate_m3_test_report(report)
        self.assertIn(
            "pooled_metric_value (5e-12) does not match top-level",
            str(error.exception),
        )

        mismatched_tail_summary = _make_valid_m3_report()
        mismatched_tail_summary["g31_max_epistemic_mdl_err"] = 5e-12
        with self.assertRaises(ValidationError) as tail_summary_error:
            _validate_m3_test_report(mismatched_tail_summary)
        self.assertIn(
            "does not match G3.1 per-task max_epistemic_mdl_err summary",
            str(tail_summary_error.exception),
        )

    def test_m3_registered_metric_boundaries_and_closeout_remain_valid(self) -> None:
        boundary_report = _make_valid_m3_report()
        _forge_m3_special_metric(
            boundary_report,
            "G3.1",
            "max_epistemic_mdl_err",
            "g31_max_epistemic_mdl_err",
            M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
        )
        _forge_m3_special_metric(
            boundary_report,
            "G3.5b",
            "min_split_tax_bits",
            "g35b_min_analytical_split_tax_bits",
            M3_G35B_MIN_SPLIT_TAX_BITS,
        )
        self.assertTrue(_validate_m3_test_report(boundary_report)["passed"])

        report_path = DEFAULT_MANIFEST.parent / "evidence" / "m3_v2" / "verify_m3_holdout_50100.json"
        report = parse_json_strict(report_path.read_text(encoding="utf-8"))
        self.assertTrue(_validate_m3_test_report(report)["passed"])

    def test_self_test(self) -> None:
        self.assertEqual(run_self_test(), 0)


if __name__ == "__main__":
    unittest.main()
