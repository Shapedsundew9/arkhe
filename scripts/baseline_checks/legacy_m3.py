from __future__ import annotations

from typing import Any

from . import (
    M3_EXACT_POLICY_GATES,
    M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL,
    M3_G35B_MIN_SPLIT_TAX_BITS,
    M3_TARGET_RATES,
    ValidationError,
    _is_finite_number,
    _is_real_int,
)
from .stats_audit import (
    _validate_multi_bank,
    binomial_lower_tail_p_value,
    clopper_pearson_lower_bound,
)

def _m3_tasks(gate_entry: dict[str, Any]) -> list[dict[str, Any]]:
    stratified = gate_entry.get("stratified")
    if not isinstance(stratified, dict):
        return []
    tasks: list[dict[str, Any]] = []
    for stratum_name in ("clean", "noisy"):
        stratum = stratified.get(stratum_name)
        if isinstance(stratum, dict) and isinstance(stratum.get("tasks"), list):
            tasks.extend(task for task in stratum["tasks"] if isinstance(task, dict))
    return tasks


def _m3_task_totals(gate_entry: dict[str, Any]) -> tuple[int, int] | None:
    tasks = _m3_tasks(gate_entry)
    if not tasks:
        return None
    total_successes = 0
    total_trials = 0
    for task in tasks:
        successes = task.get("total_successes")
        trials = task.get("total_trials")
        if (
            not _is_real_int(successes)
            or not _is_real_int(trials)
            or trials <= 0
            or successes < 0
            or successes > trials
        ):
            return None
        total_successes += successes
        total_trials += trials
    return total_successes, total_trials


def _m3_tail_extreme(
    gate_entry: dict[str, Any],
    metric_name: str,
    use_minimum: bool,
) -> float | None:
    values: list[float] = []
    for task in _m3_tasks(gate_entry):
        tails = task.get("tail_metrics")
        value = tails.get(metric_name) if isinstance(tails, dict) else None
        if _is_finite_number(value):
            values.append(float(value))
    if not values:
        return None
    return min(values) if use_minimum else max(values)


def _m3_match_number(actual: Any, expected: Any, tolerance: float = 1e-9) -> bool:
    return (
        _is_finite_number(actual)
        and _is_finite_number(expected)
        and abs(float(actual) - float(expected)) <= tolerance
    )


def _m3_validate_registered_target_rate(
    value: Any,
    expected: float,
    context: str,
    errors: list[str],
) -> None:
    if not _is_finite_number(value) or float(value) != expected:
        errors.append(
            f"{context}: target_rate must equal pre-registered M3 target_rate "
            f"{expected!r}, got {value!r}"
        )


def _m3_target_rate(
    gate_name: str,
    gate_entry: dict[str, Any],
    errors: list[str],
) -> float | None:
    context = f"m3.{gate_name}"
    expected_target = M3_TARGET_RATES.get(gate_name)
    if expected_target is None:
        errors.append(f"{context}: no pre-registered M3 target_rate")
        return None

    stratified = gate_entry.get("stratified")
    if not isinstance(stratified, dict):
        errors.append(f"{context}: stratified report must be a dict")
        return expected_target

    valid_target_count = 0
    for stratum_name in ("clean", "noisy"):
        stratum = stratified.get(stratum_name)
        if stratum is None:
            continue
        if not isinstance(stratum, dict):
            continue
        raw_target = stratum.get("target_rate")
        if not _is_finite_number(raw_target) or not (0.0 < float(raw_target) <= 1.0):
            errors.append(
                f"{context}.stratified.{stratum_name}: target_rate must be finite in "
                f"(0, 1], got {raw_target!r}"
            )
            continue
        valid_target_count += 1
        _m3_validate_registered_target_rate(
            raw_target,
            expected_target,
            f"{context}.stratified.{stratum_name}",
            errors,
        )

    if valid_target_count == 0:
        errors.append(f"{context}: stratified report must contain a valid target_rate")
    return expected_target


def _m3_validate_nested_target_rates(
    gate_name: str,
    gate_entry: dict[str, Any],
    target_rate: float | None,
    errors: list[str],
) -> None:
    if target_rate is None:
        return
    stratified = gate_entry.get("stratified")
    if not isinstance(stratified, dict):
        return
    for stratum_name in ("clean", "noisy"):
        stratum = stratified.get(stratum_name)
        if not isinstance(stratum, dict):
            continue
        for field in ("pooled_multi_bank", "seed_conjunction_multi_bank"):
            aggregate = stratum.get(field)
            if not isinstance(aggregate, dict):
                continue
            pooled = aggregate.get("pooled")
            if not isinstance(pooled, dict):
                continue
            _m3_validate_registered_target_rate(
                pooled.get("target_rate"),
                target_rate,
                f"m3.{gate_name}.stratified.{stratum_name}.{field}.pooled",
                errors,
            )


def _validate_m3_single_bank_gate(
    gate_name: str,
    gate_entry: dict[str, Any],
    target_rate: float | None,
    max_sprout_blocked: int,
    errors: list[str],
) -> None:
    ctx = f"m3.{gate_name}"
    gate_target = gate_entry.get("target_rate")
    if target_rate is not None:
        _m3_validate_registered_target_rate(gate_target, target_rate, ctx, errors)
    elif not _is_finite_number(gate_target) or not (0.0 < float(gate_target) <= 1.0):
        errors.append(f"{ctx}: target_rate must be finite in (0, 1], got {gate_target!r}")

    counts = {
        key: gate_entry.get(key)
        for key in ("passed_cases", "failed_cases", "excluded_cases", "total_cases")
    }
    for key, value in counts.items():
        if not _is_real_int(value) or value < 0:
            errors.append(f"{ctx}: {key} must be int >= 0, got {value!r}")
    if all(_is_real_int(value) and value >= 0 for value in counts.values()):
        if counts["total_cases"] <= 0:
            errors.append(f"{ctx}: total_cases must be int > 0, got {counts['total_cases']!r}")
        if (
            counts["passed_cases"] + counts["failed_cases"] + counts["excluded_cases"]
            != counts["total_cases"]
        ):
            errors.append(f"{ctx}: total_cases must equal passed_cases + failed_cases + excluded_cases")
        if gate_name in M3_EXACT_POLICY_GATES and counts["passed_cases"] != counts["total_cases"]:
            errors.append(f"{ctx}: exact-policy gate requires every case to pass")

    empirical_rate = gate_entry.get("empirical_rate")
    if not _is_finite_number(empirical_rate):
        errors.append(f"{ctx}: empirical_rate must be finite, got {empirical_rate!r}")
    elif (
        _is_real_int(counts["passed_cases"])
        and _is_real_int(counts["total_cases"])
        and counts["total_cases"] > 0
        and abs(float(empirical_rate) - counts["passed_cases"] / counts["total_cases"]) > 1e-9
    ):
        errors.append(
            f"{ctx}: empirical_rate ({empirical_rate}) != passed_cases/total_cases "
            f"({counts['passed_cases'] / counts['total_cases']})"
        )

    if counts["excluded_cases"] == 0:
        task_totals = _m3_task_totals(gate_entry)
        if task_totals is not None:
            task_successes, task_trials = task_totals
            if counts["passed_cases"] != task_successes:
                errors.append(
                    f"{ctx}: passed_cases ({counts['passed_cases']}) != "
                    f"sum of stratified task successes ({task_successes})"
                )
            if counts["total_cases"] != task_trials:
                errors.append(
                    f"{ctx}: total_cases ({counts['total_cases']}) != "
                    f"sum of stratified task trials ({task_trials})"
                )

    cliff_counters = gate_entry.get("cliff_counters")
    if not isinstance(cliff_counters, dict):
        errors.append(f"{ctx}: cliff_counters must be a dict")
    else:
        blocked = cliff_counters.get("sprout_blocked_max_nodes")
        if (
            not _is_real_int(blocked)
            or blocked < 0
            or blocked > max_sprout_blocked
        ):
            errors.append(
                f"{ctx}: cliff_counters.sprout_blocked_max_nodes must be int in "
                f"[0, {max_sprout_blocked}], got {blocked!r}"
            )

    if "aux_metric_summary" not in gate_entry:
        errors.append(f"{ctx}: missing aux_metric_summary")
    elif gate_entry["aux_metric_summary"] is not None and not isinstance(
        gate_entry["aux_metric_summary"], str
    ):
        errors.append(f"{ctx}: aux_metric_summary must be str or null")


def _validate_m3_multi_bank_gate(
    gate_name: str,
    gate_entry: dict[str, Any],
    target_rate: float | None,
    report: dict[str, Any],
    enforce_pooled_cp: bool,
    errors: list[str],
) -> None:
    ctx = f"m3.{gate_name}.multi_bank"
    multi_bank = gate_entry.get("multi_bank")
    pooled = multi_bank.get("pooled") if isinstance(multi_bank, dict) else None
    pooled_target = pooled.get("target_rate") if isinstance(pooled, dict) else None
    if target_rate is not None and isinstance(pooled, dict):
        _m3_validate_registered_target_rate(
            pooled_target,
            target_rate,
            f"{ctx}.pooled",
            errors,
        )
    target_for_validation = target_rate
    if target_for_validation is None and _is_finite_number(pooled_target):
        target_for_validation = float(pooled_target)
    if target_for_validation is None:
        target_for_validation = 0.0

    exact_policy = gate_name in M3_EXACT_POLICY_GATES
    total_trials, total_successes = _validate_multi_bank(
        multi_bank,
        ctx,
        target_rate=target_for_validation,
        enforce_pooled_cp=enforce_pooled_cp,
        require_passed=not exact_policy,
        errors=errors,
    )
    if exact_policy:
        if target_rate is not None and abs(target_rate - 1.0) > 1e-12:
            errors.append(f"{ctx}: exact-policy gate requires target_rate == 1.0")
        if total_trials is not None and total_successes is not None:
            if total_successes != total_trials:
                errors.append(
                    f"{ctx}: exact-policy gate requires total_successes == total_trials, "
                    f"got {total_successes}/{total_trials}"
                )

    if total_trials is not None and isinstance(multi_bank, dict):
        distribution = multi_bank.get("distribution")
        bank_count = distribution.get("bank_count") if isinstance(distribution, dict) else None
        report_banks = report.get("banks")
        if (
            _is_real_int(report_banks)
            and _is_real_int(bank_count)
            and report_banks != bank_count
        ):
            errors.append(
                f"{ctx}.distribution.bank_count ({bank_count}) != report.banks ({report_banks})"
            )

    task_totals = _m3_task_totals(gate_entry)
    if task_totals is not None and total_trials is not None and total_successes is not None:
        task_successes, task_trials = task_totals
        if total_trials != task_trials:
            errors.append(
                f"{ctx}.pooled.total_trials ({total_trials}) != "
                f"sum of stratified task trials ({task_trials})"
            )
        if total_successes != task_successes:
            errors.append(
                f"{ctx}.pooled.total_successes ({total_successes}) != "
                f"sum of stratified task successes ({task_successes})"
            )

    pooled_metric_passed = gate_entry.get("pooled_metric_passed")
    if not isinstance(pooled_metric_passed, bool):
        errors.append(
            f"m3.{gate_name}: pooled_metric_passed must be bool, got {pooled_metric_passed!r}"
        )
    elif pooled_metric_passed is not True:
        errors.append(f"m3.{gate_name}: pooled_metric_passed must be True")

    if "pooled_metric_name" not in gate_entry:
        errors.append(f"m3.{gate_name}: missing pooled_metric_name")
    if "pooled_metric_value" not in gate_entry:
        errors.append(f"m3.{gate_name}: missing pooled_metric_value")

    metric_name = gate_entry.get("pooled_metric_name")
    metric_value = gate_entry.get("pooled_metric_value")
    expected_names = {
        "G3.1": "max_epistemic_mdl_err_b_per_sym",
        "G3.5b": "min_analytical_split_tax_bits",
    }
    if gate_name in expected_names:
        if metric_name != expected_names[gate_name]:
            errors.append(
                f"m3.{gate_name}: pooled_metric_name must be {expected_names[gate_name]!r}, "
                f"got {metric_name!r}"
            )
        if not _is_finite_number(metric_value):
            errors.append(f"m3.{gate_name}: pooled_metric_value must be finite, got {metric_value!r}")
    elif gate_name in ("G3.2", "G3.3"):
        if not isinstance(metric_name, str) or not metric_name:
            errors.append(f"m3.{gate_name}: pooled_metric_name must be a non-empty str")
        if not _is_finite_number(metric_value):
            errors.append(f"m3.{gate_name}: pooled_metric_value must be finite, got {metric_value!r}")
    elif metric_name is not None or metric_value is not None:
        errors.append(
            f"m3.{gate_name}: pooled_metric_name and pooled_metric_value must both be null"
        )

    metric_summary_fields = {
        "G3.1": ("g31_max_epistemic_mdl_err",),
        "G3.2": ("g32_max_excise_dt",),
        "G3.3": ("g33_max_excise_dt",),
        "G3.5b": ("g35b_min_analytical_split_tax_bits",),
    }
    summary_field = metric_summary_fields.get(gate_name)
    summary_tolerance = 0.0 if gate_name == "G3.1" else 1e-9
    if summary_field is not None and not _m3_match_number(
        metric_value,
        report.get(summary_field[0]),
        tolerance=summary_tolerance,
    ):
        errors.append(
            f"m3.{gate_name}: pooled_metric_value ({metric_value!r}) does not match "
            f"top-level {summary_field[0]} ({report.get(summary_field[0])!r})"
        )


def _validate_m3_special_metric_thresholds(
    gate_name: str,
    gate_entry: dict[str, Any],
    report: dict[str, Any],
    multi_bank: bool,
    errors: list[str],
) -> None:
    if gate_name == "G3.1":
        metric_name = "max_epistemic_mdl_err"
        limit = M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL
        for task in _m3_tasks(gate_entry):
            tails = task.get("tail_metrics")
            value = tails.get(metric_name) if isinstance(tails, dict) else None
            if _is_finite_number(value) and not (0.0 <= float(value) <= limit):
                errors.append(
                    f"m3.G3.1.task[{task.get('task_label')!r}].tail_metrics"
                    f"[{metric_name!r}] must be in [0, {limit}], got {value!r}"
                )

        summary_value = report.get("g31_max_epistemic_mdl_err")
        if _is_finite_number(summary_value) and not (0.0 <= float(summary_value) <= limit):
            errors.append(
                f"m3.G3.1: g31_max_epistemic_mdl_err must be in [0, {limit}], "
                f"got {summary_value!r}"
            )

        pooled_value = gate_entry.get("pooled_metric_value")
        if multi_bank and _is_finite_number(pooled_value) and not (
            0.0 <= float(pooled_value) <= limit
        ):
            errors.append(
                f"m3.G3.1: pooled_metric_value must be in [0, {limit}], got {pooled_value!r}"
            )

    elif gate_name == "G3.5b":
        metric_name = "min_split_tax_bits"
        minimum = M3_G35B_MIN_SPLIT_TAX_BITS
        for task in _m3_tasks(gate_entry):
            tails = task.get("tail_metrics")
            value = tails.get(metric_name) if isinstance(tails, dict) else None
            if _is_finite_number(value) and float(value) < minimum:
                errors.append(
                    f"m3.G3.5b.task[{task.get('task_label')!r}].tail_metrics"
                    f"[{metric_name!r}] must be >= {minimum}, got {value!r}"
                )

        summary_value = report.get("g35b_min_analytical_split_tax_bits")
        if _is_finite_number(summary_value) and float(summary_value) < minimum:
            errors.append(
                f"m3.G3.5b: g35b_min_analytical_split_tax_bits must be >= {minimum}, "
                f"got {summary_value!r}"
            )

        pooled_value = gate_entry.get("pooled_metric_value")
        if multi_bank and _is_finite_number(pooled_value) and float(pooled_value) < minimum:
            errors.append(
                f"m3.G3.5b: pooled_metric_value must be >= {minimum}, got {pooled_value!r}"
            )


def _validate_m3_report(
    report: dict[str, Any],
    gates_by_name: dict[str, dict[str, Any]],
    expected_gates: list[str],
    enforce_pooled_cp: bool,
    max_sprout_blocked: int,
    errors: list[str],
) -> None:
    """Validate both M3 report modes, including exact-policy multi-bank gates."""
    seed_offset = report.get("seed_offset")
    if not _is_real_int(seed_offset) or seed_offset < 0:
        errors.append(f"m3: seed_offset must be int >= 0, got {seed_offset!r}")

    has_bank_fields = "banks" in report or "seeds_per_bank" in report
    has_single_bank_field = "seeds_tested" in report
    if has_bank_fields:
        mode = "multi"
        if has_single_bank_field:
            errors.append("m3: report cannot contain both multi-bank and single-bank fields")
        for field in ("banks", "seeds_per_bank"):
            value = report.get(field)
            if not _is_real_int(value) or value <= 0:
                errors.append(f"m3: {field} must be int > 0, got {value!r}")
    elif has_single_bank_field:
        mode = "single"
        seeds_tested = report.get("seeds_tested")
        if not _is_real_int(seeds_tested) or seeds_tested <= 0:
            errors.append(f"m3: seeds_tested must be int > 0, got {seeds_tested!r}")
    else:
        mode = "unknown"
        errors.append("m3: report must contain banks/seeds_per_bank or seeds_tested")

    for field in ("g31_max_epistemic_mdl_err", "g35b_min_analytical_split_tax_bits"):
        value = report.get(field)
        if not _is_finite_number(value):
            errors.append(f"m3: {field} must be finite, got {value!r}")
    g31_max = report.get("g31_max_epistemic_mdl_err")
    if _is_finite_number(g31_max) and float(g31_max) < 0.0:
        errors.append("m3: g31_max_epistemic_mdl_err must be >= 0")

    for field in ("g32_max_excise_dt", "g33_max_excise_dt"):
        if field not in report:
            errors.append(f"m3: missing {field}")
        else:
            value = report[field]
            if value is not None and (not _is_real_int(value) or value < 0):
                errors.append(f"m3: {field} must be a non-negative int or null, got {value!r}")

    for gate_name in expected_gates:
        gate_entry = gates_by_name.get(gate_name)
        if not isinstance(gate_entry, dict):
            continue
        target_rate = _m3_target_rate(gate_name, gate_entry, errors)
        _m3_validate_nested_target_rates(gate_name, gate_entry, target_rate, errors)
        if mode == "multi":
            _validate_m3_multi_bank_gate(
                gate_name=gate_name,
                gate_entry=gate_entry,
                target_rate=target_rate,
                report=report,
                enforce_pooled_cp=enforce_pooled_cp,
                errors=errors,
            )
        elif mode == "single":
            _validate_m3_single_bank_gate(
                gate_name=gate_name,
                gate_entry=gate_entry,
                target_rate=target_rate,
                max_sprout_blocked=max_sprout_blocked,
                errors=errors,
            )
        _validate_m3_special_metric_thresholds(
            gate_name=gate_name,
            gate_entry=gate_entry,
            report=report,
            multi_bank=(mode == "multi"),
            errors=errors,
        )

    summary_specs = (
        ("G3.1", "max_epistemic_mdl_err", "g31_max_epistemic_mdl_err", False),
        ("G3.2", "max_excise_dt", "g32_max_excise_dt", False),
        ("G3.3", "max_excise_dt", "g33_max_excise_dt", False),
        ("G3.5b", "min_split_tax_bits", "g35b_min_analytical_split_tax_bits", True),
    )
    for gate_name, tail_name, report_name, use_minimum in summary_specs:
        gate_entry = gates_by_name.get(gate_name)
        if not isinstance(gate_entry, dict):
            continue
        tail_value = _m3_tail_extreme(gate_entry, tail_name, use_minimum)
        summary_tolerance = 0.0 if gate_name == "G3.1" else 1e-9
        if tail_value is not None and not _m3_match_number(
            report.get(report_name),
            tail_value,
            tolerance=summary_tolerance,
        ):
            errors.append(
                f"m3: {report_name} ({report.get(report_name)!r}) does not match "
                f"{gate_name} per-task {tail_name} summary ({tail_value})"
            )
