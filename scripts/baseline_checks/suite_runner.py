from __future__ import annotations

from typing import Any

from . import (
    BINDING_COUNTERS,
    EXPECTED_BINDING_COUNTERS,
    HARD_FAIL_BINDING_COUNTERS,
    MISSING_COUNTER,
    ValidationError,
    _is_finite_number,
    _is_real_int,
)
from .legacy_m3 import _validate_m3_report
from .m6 import validate_m6_report
from .provenance import _validate_provenance
from .stats_audit import (
    _resolve_required_tail_keys,
    _validate_stratum,
)

def _validate_h6_decision(
    h6: Any,
    errors: list[str],
) -> tuple[str | None, dict[str, Any] | None]:
    ctx = "m4a.h6_decision"
    if not isinstance(h6, dict):
        errors.append(f"{ctx}: must be a dict, got {type(h6).__name__}")
        return None, None

    if h6.get("gate") != "G4A.7":
        errors.append(f"{ctx}: gate must be 'G4A.7', got {h6.get('gate')!r}")

    active_cnt = h6.get("active_task_count")
    if not _is_real_int(active_cnt) or active_cnt <= 0:
        errors.append(f"{ctx}: active_task_count must be int > 0, got {active_cnt!r}")
        active_cnt = None

    obs_cnt = h6.get("total_paired_observations")
    if not _is_real_int(obs_cnt) or obs_cnt <= 0:
        errors.append(f"{ctx}: total_paired_observations must be int > 0, got {obs_cnt!r}")

    margin_raw = h6.get("equivalence_margin_bits")
    if not _is_finite_number(margin_raw) or float(margin_raw) <= 0.0:
        errors.append(f"{ctx}: equivalence_margin_bits must be finite > 0, got {margin_raw!r}")
        margin = None
    else:
        margin = float(margin_raw)

    delta_raw = h6.get("delta_6_sb_minus_sa_l_epi_bits")
    if not _is_finite_number(delta_raw):
        errors.append(f"{ctx}: delta_6_sb_minus_sa_l_epi_bits must be finite, got {delta_raw!r}")
        delta_6 = None
    else:
        delta_6 = float(delta_raw)

    decision = h6.get("decision")
    canon_arm = h6.get("canonical_arm")
    if decision not in ("SaSuperiorDropReplay", "SaEquivalentDropReplay", "SbSuperiorRetainReplay"):
        errors.append(f"{ctx}: invalid H6 decision {decision!r}")
    if canon_arm not in ("Sa", "Sb"):
        errors.append(f"{ctx}: canonical_arm must be 'Sa' or 'Sb', got {canon_arm!r}")
        canon_arm = None

    if margin is not None and delta_6 is not None and canon_arm is not None:
        if delta_6 > margin:
            exp_dec, exp_arm = "SaSuperiorDropReplay", "Sa"
        elif delta_6 < -margin:
            exp_dec, exp_arm = "SbSuperiorRetainReplay", "Sb"
        else:
            exp_dec, exp_arm = "SaEquivalentDropReplay", "Sa"
        if decision != exp_dec or canon_arm != exp_arm:
            errors.append(
                f"{ctx}: (decision={decision!r}, canonical_arm={canon_arm!r}) inconsistent with "
                f"delta_6={delta_6} and margin={margin} (expected {exp_dec!r}, {exp_arm!r})"
            )

    if h6.get("canonical_arm_passed_all_gates") is not True:
        errors.append(
            f"{ctx}: canonical_arm_passed_all_gates must be True, got "
            f"{h6.get('canonical_arm_passed_all_gates')!r}"
        )

    per_task = h6.get("per_task")
    if not isinstance(per_task, list) or len(per_task) == 0:
        errors.append(f"{ctx}: per_task must be a non-empty list")
    else:
        if active_cnt is not None and len(per_task) != active_cnt:
            errors.append(
                f"{ctx}: len(per_task) ({len(per_task)}) != active_task_count ({active_cnt})"
            )
        for idx, row in enumerate(per_task):
            rctx = f"{ctx}.per_task[{idx}]"
            if not isinstance(row, dict):
                errors.append(f"{rctx}: must be a dict")
                continue
            if not isinstance(row.get("task_id"), str) or not row["task_id"]:
                errors.append(f"{rctx}: task_id must be a non-empty str")
            cnt = row.get("count")
            if not _is_real_int(cnt) or cnt <= 0:
                errors.append(f"{rctx}: count must be int > 0, got {cnt!r}")
            for num_key in (
                "mean_delta_6_sb_minus_sa_l_epi_bits",
                "median_delta_6_bits",
                "min_delta_6_bits",
                "max_delta_6_bits",
                "sa_mean_l_epi_advantage_bits",
                "sb_mean_l_epi_advantage_bits",
            ):
                if not _is_finite_number(row.get(num_key)):
                    errors.append(f"{rctx}: {num_key} must be finite, got {row.get(num_key)!r}")

    return canon_arm, {
        "gate": h6.get("gate"),
        "decision": decision,
        "canonical_arm": canon_arm,
        "delta_6_sb_minus_sa_l_epi_bits": delta_6,
        "active_task_count": active_cnt,
        "total_paired_observations": obs_cnt,
        "canonical_arm_passed_all_gates": h6.get("canonical_arm_passed_all_gates"),
    }


def _validate_arm_audit(
    audit: Any,
    audit_key: str,
    suite_name: str,
    gate_name: str,
    is_canonical: bool,
    max_excluded: int,
    reqs: dict[str, Any],
    enforce_pooled_cp: bool,
    required_tail_metrics: dict[str, Any] | None,
    errors: list[str],
) -> None:
    ctx = f"{suite_name}.{gate_name}.{audit_key}"
    if not isinstance(audit, dict):
        errors.append(f"{ctx}: must be a dict")
        return

    expected_arm = "Sa" if audit_key == "sa_audit" else "Sb"
    if audit.get("arm") != expected_arm:
        errors.append(f"{ctx}: arm must be {expected_arm!r}, got {audit.get('arm')!r}")

    arm_excluded = audit.get("excluded_cases")
    if not _is_real_int(arm_excluded) or arm_excluded < 0 or arm_excluded > max_excluded:
        errors.append(
            f"{ctx}: excluded_cases must be int in [0, {max_excluded}], got {arm_excluded!r}"
        )

    if is_canonical:
        for flag in ("passed", "stratified_passed", "bonferroni_half_passed", "tail_checks_passed"):
            if audit.get(flag) is not True:
                errors.append(f"{ctx}: canonical arm {flag} must be True, got {audit.get(flag)!r}")

    stratified = audit.get("stratified")
    if not isinstance(stratified, dict):
        errors.append(f"{ctx}: stratified must be a dict")
        return

    present_strata = [
        key for key in ("clean", "noisy") if key in stratified and stratified[key] is not None
    ]
    if not present_strata:
        errors.append(f"{ctx}: stratified must have at least one non-null stratum")
        return

    min_tails = int(reqs.get("min_tail_metrics_per_task", 1))
    req_strat = bool(reqs["require_stratified_passed"]) and is_canonical
    req_task = bool(reqs["require_per_task_passed"]) and is_canonical
    for stratum_name in present_strata:
        _validate_stratum(
            stratum=stratified[stratum_name],
            stratum_name=stratum_name,
            suite_name=suite_name,
            gate_name=gate_name,
            enforce_pooled_cp=enforce_pooled_cp,
            require_stratified_passed=req_strat,
            require_per_task_passed=req_task,
            require_finite_tail_metrics=reqs["require_finite_tail_metrics"],
            min_tail_metrics_per_task=min_tails,
            required_tail_metrics=required_tail_metrics if is_canonical else None,
            errors=errors,
        )


def _binding_counter_totals(
    suite_name: str, cliff_counters: dict[str, Any], errors: list[str]
) -> dict[str, Any]:
    """Collect classified binding counters; missing expected fields are errors, not zeros."""
    totals: dict[str, Any] = {}
    for counter in BINDING_COUNTERS:
        if counter not in cliff_counters:
            totals[counter] = MISSING_COUNTER
            if counter in EXPECTED_BINDING_COUNTERS:
                errors.append(
                    f"{suite_name}: expected cliff_counters.{counter} is missing "
                    "(a missing counter is never an implicit zero)"
                )
            continue
        value = cliff_counters[counter]
        if not _is_real_int(value) or value < 0:
            errors.append(
                f"{suite_name}: cliff_counters.{counter} must be a non-negative int, got {value!r}"
            )
            totals[counter] = MISSING_COUNTER
            continue
        totals[counter] = value
    return totals


def bindings_requiring_disposition(suites: dict[str, Any]) -> list[dict[str, Any]]:
    """List (suite, counter) bindings with nonzero totals for the S4 triage check."""
    bindings: list[dict[str, Any]] = []
    for suite_name, summary in suites.items():
        if not isinstance(summary, dict):
            continue
        totals = summary.get("binding_counter_totals")
        if not isinstance(totals, dict):
            continue
        counters = BINDING_COUNTERS
        if suite_name == "m6":
            # Every nonzero counter of the M6 report needs a disposition.
            counters += tuple(sorted(set(totals) - set(BINDING_COUNTERS)))
        for counter in counters:
            if counter in HARD_FAIL_BINDING_COUNTERS:
                continue
            total = totals.get(counter)
            if _is_real_int(total) and total > 0:
                bindings.append({"suite": suite_name, "counter": counter, "total": total})
    return bindings


def validate_suite_report(
    suite_name: str,
    report: Any,
    expected_gates: list[str],
    require_clean: bool,
    requirements: dict[str, Any] | None = None,
    enforce_pooled_cp: bool = True,
    expected_provenance: dict[str, Any] | None = None,
    required_tail_metrics: dict[str, Any] | None = None,
    require_overall_passed: bool = False,
    require_h6_decision: bool = False,
    locked: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Validate a retained milestone report against strict gate invariants."""
    reqs: dict[str, Any] = {
        "require_all_passed": True,
        "max_excluded_cases": 0,
        "max_sprout_blocked_max_nodes": 0,
        "require_stratified_passed": True,
        "require_per_task_passed": True,
        "require_finite_tail_metrics": True,
        "min_tail_metrics_per_task": 1,
    }
    if requirements:
        reqs.update(requirements)

    errors: list[str] = []
    if not isinstance(report, dict):
        raise ValidationError(f"{suite_name}: report must be a JSON object")

    if suite_name == "m6":
        return validate_m6_report(
            report,
            expected_gates,
            require_clean,
            reqs,
            expected_provenance,
            required_tail_metrics,
            locked,
        )

    if reqs["require_all_passed"] and report.get("all_passed") is not True:
        errors.append(
            f"{suite_name}: top-level all_passed must be True, got {report.get('all_passed')!r}"
        )

    if require_overall_passed and report.get("overall_passed") is not True:
        errors.append(
            f"{suite_name}: top-level overall_passed must be True, got {report.get('overall_passed')!r}"
        )

    excluded_cases = report.get("excluded_cases")
    max_excluded = reqs["max_excluded_cases"]
    if not _is_real_int(excluded_cases) or excluded_cases < 0 or excluded_cases > max_excluded:
        errors.append(
            f"{suite_name}: top-level excluded_cases must be int in [0, {max_excluded}], "
            f"got {excluded_cases!r}"
        )

    cliff_counters = report.get("cliff_counters")
    max_sprout_blocked = reqs["max_sprout_blocked_max_nodes"]
    binding_counter_totals: dict[str, Any] = {}
    if not isinstance(cliff_counters, dict):
        errors.append(f"{suite_name}: cliff_counters must be a dict")
    else:
        sprout_blocked = cliff_counters.get("sprout_blocked_max_nodes")
        if (
            not _is_real_int(sprout_blocked)
            or sprout_blocked < 0
            or sprout_blocked > max_sprout_blocked
        ):
            errors.append(
                f"{suite_name}: cliff_counters.sprout_blocked_max_nodes must be int in "
                f"[0, {max_sprout_blocked}], got {sprout_blocked!r}"
            )
        binding_counter_totals = _binding_counter_totals(suite_name, cliff_counters, errors)

    provenance = report.get("provenance")
    _validate_provenance(
        suite_name=suite_name,
        provenance=provenance,
        require_clean=require_clean,
        expected_provenance=expected_provenance,
        errors=errors,
    )

    gates_raw = report.get("gates")
    gates_by_name: dict[str, dict[str, Any]] = {}
    if not isinstance(gates_raw, list) or len(gates_raw) == 0:
        errors.append(f"{suite_name}: gates must be a non-empty list")
    else:
        for idx, gate_entry in enumerate(gates_raw):
            if not isinstance(gate_entry, dict):
                errors.append(f"{suite_name}: gates[{idx}] must be a dict")
                continue
            gate_name = gate_entry.get("gate")
            if not isinstance(gate_name, str) or not gate_name:
                errors.append(f"{suite_name}: gates[{idx}].gate must be a non-empty str")
                continue
            if gate_name in gates_by_name:
                errors.append(f"{suite_name}: duplicate gate {gate_name!r}")
                continue
            gates_by_name[gate_name] = gate_entry

        missing_gates = [g for g in expected_gates if g not in gates_by_name]
        if missing_gates:
            errors.append(f"{suite_name}: missing expected gates: {missing_gates}")

    canonical_arm: str | None = None
    h6_summary: dict[str, Any] | None = None
    if require_h6_decision:
        canonical_arm, h6_summary = _validate_h6_decision(report.get("h6_decision"), errors)

    min_tails = int(reqs.get("min_tail_metrics_per_task", 1))
    gate_summaries: list[dict[str, Any]] = []
    for gate_name, gate_entry in gates_by_name.items():
        if gate_entry.get("passed") is not True:
            errors.append(
                f"{suite_name}.{gate_name}: gate.passed must be True, got {gate_entry.get('passed')!r}"
            )

        gate_excluded = gate_entry.get("excluded_cases")
        if not _is_real_int(gate_excluded) or gate_excluded < 0 or gate_excluded > max_excluded:
            errors.append(
                f"{suite_name}.{gate_name}: excluded_cases must be int in [0, {max_excluded}], "
                f"got {gate_excluded!r}"
            )

        stratified = gate_entry.get("stratified")
        strata_summary: dict[str, Any] = {}
        if not isinstance(stratified, dict):
            errors.append(f"{suite_name}.{gate_name}: stratified must be a dict")
        else:
            if reqs["require_stratified_passed"] and stratified.get("passed") is not True:
                errors.append(
                    f"{suite_name}.{gate_name}: stratified.passed must be True, "
                    f"got {stratified.get('passed')!r}"
                )

            present_strata = [
                key
                for key in ("clean", "noisy")
                if key in stratified and stratified[key] is not None
            ]
            if not present_strata:
                errors.append(
                    f"{suite_name}.{gate_name}: stratified must have at least one non-null "
                    "stratum ('clean' or 'noisy')"
                )
            else:
                for stratum_name in present_strata:
                    strata_summary[stratum_name] = _validate_stratum(
                        stratum=stratified[stratum_name],
                        stratum_name=stratum_name,
                        suite_name=suite_name,
                        gate_name=gate_name,
                        enforce_pooled_cp=enforce_pooled_cp,
                        require_stratified_passed=reqs["require_stratified_passed"],
                        require_per_task_passed=reqs["require_per_task_passed"],
                        require_finite_tail_metrics=reqs["require_finite_tail_metrics"],
                        min_tail_metrics_per_task=min_tails,
                        required_tail_metrics=required_tail_metrics,
                        errors=errors,
                    )

        if require_h6_decision and gate_name not in ("G4A.1", "G4A.2"):
            canon_audit_key = "sa_audit" if canonical_arm == "Sa" else "sb_audit"
            if canonical_arm is not None and canon_audit_key not in gate_entry:
                errors.append(
                    f"{suite_name}.{gate_name}: missing canonical arm audit {canon_audit_key!r}"
                )
            for audit_key, arm_label in (("sa_audit", "Sa"), ("sb_audit", "Sb")):
                if audit_key in gate_entry and gate_entry[audit_key] is not None:
                    _validate_arm_audit(
                        audit=gate_entry[audit_key],
                        audit_key=audit_key,
                        suite_name=suite_name,
                        gate_name=gate_name,
                        is_canonical=(canonical_arm == arm_label),
                        max_excluded=max_excluded,
                        reqs=reqs,
                        enforce_pooled_cp=enforce_pooled_cp,
                        required_tail_metrics=required_tail_metrics,
                        errors=errors,
                    )

        gate_summaries.append(
            {
                "gate": gate_name,
                "passed": gate_entry.get("passed"),
                "excluded_cases": gate_excluded,
                "strata": strata_summary,
            }
        )

    if suite_name == "m3":
        _validate_m3_report(
            report=report,
            gates_by_name=gates_by_name,
            expected_gates=expected_gates,
            enforce_pooled_cp=enforce_pooled_cp,
            max_sprout_blocked=max_sprout_blocked,
            errors=errors,
        )

    if errors:
        raise ValidationError("; ".join(errors))

    prov_summary = {}
    if isinstance(provenance, dict):
        for key in (
            "git_commit_sha",
            "git_dirty",
            "source_tree_fnv1a128",
            "cargo_lock_fnv1a128",
            "package_version",
            "rustc_version",
            "target_triple",
        ):
            if key in provenance:
                prov_summary[key] = provenance[key]

    result = {
        "suite": suite_name,
        "passed": True,
        "excluded_cases": excluded_cases,
        "cliff_counters": cliff_counters,
        "binding_counter_totals": binding_counter_totals,
        "provenance": prov_summary,
        "gates": gate_summaries,
    }
    if h6_summary is not None:
        result["h6_decision"] = h6_summary
    return result
