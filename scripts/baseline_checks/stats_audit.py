from __future__ import annotations

import math
from typing import Any

from . import ValidationError, _is_finite_number, _is_real_int

def binomial_lower_tail_p_value(k: int, n: int, p: float) -> float:
    """Compute exact Pr[Bin(n, p) <= k] in log-space without float overflow."""
    if n <= 0 or k >= n or p <= 0.0:
        return 1.0
    if k < 0:
        return 0.0
    if p >= 1.0:
        return 0.0
    log_p = math.log(p)
    log_q = math.log1p(-p)
    lgamma_n1 = math.lgamma(n + 1)
    total = 0.0
    for j in range(k + 1):
        log_pmf = (
            lgamma_n1
            - math.lgamma(j + 1)
            - math.lgamma(n - j + 1)
            + j * log_p
            + (n - j) * log_q
        )
        total += math.exp(log_pmf)
    return min(1.0, max(0.0, total))


def clopper_pearson_lower_bound(k: int, n: int, confidence: float = 0.99) -> float:
    """Compute one-sided Clopper-Pearson lower confidence bound matching `src/stats.rs`."""
    if n <= 0 or k <= 0:
        return 0.0
    alpha = min(1.0, max(0.0, 1.0 - confidence))
    if k >= n:
        return alpha ** (1.0 / n)
    low = 0.0
    high = 1.0
    for _ in range(64):
        mid = 0.5 * (low + high)
        p_ge_k = 1.0 - binomial_lower_tail_p_value(k - 1, n, mid)
        if p_ge_k < alpha:
            low = mid
        else:
            high = mid
    return 0.5 * (low + high)


def _resolve_required_tail_keys(
    required_tail_metrics: dict[str, Any] | None,
    suite_name: str,
    gate_name: str,
    task_label: str,
    context: str,
    errors: list[str],
) -> list[str]:
    if required_tail_metrics is None:
        return []

    suite_map = required_tail_metrics.get(suite_name)
    if isinstance(suite_map, dict):
        gate_map = suite_map
    else:
        gate_map = required_tail_metrics

    if gate_name not in gate_map:
        return []

    spec = gate_map[gate_name]
    if isinstance(spec, list):
        return [k for k in spec if isinstance(k, str) and k]

    if isinstance(spec, dict):
        prefixes = spec.get("prefixes")
        if isinstance(prefixes, dict):
            matching = [p for p in prefixes if isinstance(p, str) and task_label.startswith(p)]
            if matching:
                best_prefix = max(matching, key=len)
                keys = prefixes[best_prefix]
                if isinstance(keys, list):
                    return [k for k in keys if isinstance(k, str) and k]
                errors.append(
                    f"{context}: invalid required_tail_metrics prefix list for {best_prefix!r}"
                )
                return []

        default_keys = spec.get("default")
        if isinstance(default_keys, list):
            return [k for k in default_keys if isinstance(k, str) and k]

        errors.append(
            f"{context}: no required_tail_metrics rule matched task_label {task_label!r} "
            f"for gate {gate_name!r}"
        )
        return []

    errors.append(f"{context}: invalid required_tail_metrics spec for gate {gate_name!r}")
    return []


def _validate_tail_metrics(
    tail_metrics: Any,
    context: str,
    require_finite: bool,
    min_tail_metrics_per_task: int,
    required_keys: list[str],
    errors: list[str],
) -> None:
    if not isinstance(tail_metrics, dict):
        errors.append(f"{context}: tail_metrics must be a dict, got {type(tail_metrics).__name__}")
        return
    if len(tail_metrics) == 0 or len(tail_metrics) < min_tail_metrics_per_task:
        errors.append(
            f"{context}: tail_metrics must contain at least {max(1, min_tail_metrics_per_task)} "
            f"metric(s), got {len(tail_metrics)}"
        )

    for metric_name, metric_val in tail_metrics.items():
        if not isinstance(metric_name, str) or not metric_name:
            errors.append(f"{context}: tail_metrics key must be non-empty str")
            continue
        if require_finite and not _is_finite_number(metric_val):
            errors.append(
                f"{context}: tail_metrics[{metric_name!r}] must be a finite int|float "
                f"(not bool/None/NaN/Inf), got {metric_val!r}"
            )

    for req_key in required_keys:
        if req_key not in tail_metrics:
            errors.append(
                f"{context}: tail_metrics missing required key {req_key!r}"
            )


def _validate_multi_bank(
    mb: Any,
    context: str,
    target_rate: float,
    enforce_pooled_cp: bool,
    require_passed: bool,
    errors: list[str],
) -> tuple[int | None, int | None]:
    if not isinstance(mb, dict):
        errors.append(f"{context}: must be a dict, got {type(mb).__name__}")
        return None, None

    pooled = mb.get("pooled")
    total_trials: int | None = None
    total_successes: int | None = None
    pooled_rate: float | None = None
    passes_pooled: bool | None = None

    if not isinstance(pooled, dict):
        errors.append(f"{context}.pooled: must be a dict")
    else:
        total_trials = pooled.get("total_trials")
        total_successes = pooled.get("total_successes")
        if not _is_real_int(total_trials) or total_trials <= 0:
            errors.append(f"{context}.pooled: total_trials must be int > 0, got {total_trials!r}")
            total_trials = None
        if not _is_real_int(total_successes) or total_successes < 0:
            errors.append(
                f"{context}.pooled: total_successes must be int >= 0, got {total_successes!r}"
            )
            total_successes = None
        elif total_trials is not None and total_successes > total_trials:
            errors.append(
                f"{context}.pooled: total_successes ({total_successes}) > total_trials ({total_trials})"
            )

        pooled_rate_val = pooled.get("pooled_rate")
        if not _is_finite_number(pooled_rate_val):
            errors.append(f"{context}.pooled: pooled_rate must be finite, got {pooled_rate_val!r}")
        else:
            pooled_rate = float(pooled_rate_val)
            if total_trials is not None and total_successes is not None and total_successes <= total_trials:
                expected_rate = total_successes / total_trials
                if abs(pooled_rate - expected_rate) > 1e-9:
                    errors.append(
                        f"{context}.pooled: pooled_rate ({pooled_rate}) != "
                        f"total_successes/total_trials ({expected_rate})"
                    )

        mb_target = pooled.get("target_rate")
        if not _is_finite_number(mb_target):
            errors.append(f"{context}.pooled: target_rate must be finite, got {mb_target!r}")
        elif abs(float(mb_target) - target_rate) > 1e-12:
            errors.append(
                f"{context}.pooled: target_rate ({mb_target}) != stratum target_rate ({target_rate})"
            )

        lb99_val = pooled.get("lower_bound_99")
        passes_pooled_val = pooled.get("passes_pooled")
        if not isinstance(passes_pooled_val, bool):
            errors.append(
                f"{context}.pooled: passes_pooled must be bool, got {passes_pooled_val!r}"
            )
        else:
            passes_pooled = passes_pooled_val

        if not _is_finite_number(lb99_val) or not (0.0 <= float(lb99_val) <= 1.0):
            errors.append(
                f"{context}.pooled: lower_bound_99 must be finite in [0, 1], got {lb99_val!r}"
            )
        else:
            lb99 = float(lb99_val)
            if total_trials is not None and total_successes is not None and total_successes <= total_trials:
                expected_lb99 = clopper_pearson_lower_bound(total_successes, total_trials, 0.99)
                if abs(lb99 - expected_lb99) > 1e-6:
                    errors.append(
                        f"{context}.pooled: lower_bound_99 ({lb99}) disagrees with exact "
                        f"99% Clopper-Pearson bound ({expected_lb99})"
                    )
            if passes_pooled is not None:
                if passes_pooled and lb99 < target_rate - 1e-12:
                    errors.append(
                        f"{context}.pooled: passes_pooled=True inconsistent with "
                        f"lower_bound_99 ({lb99}) < target_rate ({target_rate})"
                    )
                if not passes_pooled and lb99 >= target_rate + 1e-12:
                    errors.append(
                        f"{context}.pooled: passes_pooled=False inconsistent with "
                        f"lower_bound_99 ({lb99}) >= target_rate ({target_rate})"
                    )

    dist = mb.get("distribution")
    passes_homog: bool | None = None
    if not isinstance(dist, dict):
        errors.append(f"{context}.distribution: must be a dict")
    else:
        bank_count = dist.get("bank_count")
        p_val = dist.get("p_value")
        homog_val = dist.get("passes_homogeneity")

        if not _is_real_int(bank_count) or bank_count < 1:
            errors.append(
                f"{context}.distribution: bank_count must be int >= 1, got {bank_count!r}"
            )
            bank_count = None

        if not _is_finite_number(p_val) or not (0.0 <= float(p_val) <= 1.0):
            errors.append(
                f"{context}.distribution: p_value must be finite in [0, 1], got {p_val!r}"
            )
            p_num = None
        else:
            p_num = float(p_val)

        if not isinstance(homog_val, bool):
            errors.append(
                f"{context}.distribution: passes_homogeneity must be bool, got {homog_val!r}"
            )
        else:
            passes_homog = homog_val

        if bank_count is not None and p_num is not None and passes_homog is not None:
            if bank_count == 1:
                if abs(p_num - 1.0) > 1e-12 or passes_homog is not True:
                    errors.append(
                        f"{context}.distribution: single-bank must have p_value=1.0 and "
                        f"passes_homogeneity=True, got p_value={p_num}, passes_homogeneity={passes_homog}"
                    )
            else:
                if passes_homog and p_num < 0.01 - 1e-12:
                    errors.append(
                        f"{context}.distribution: passes_homogeneity=True inconsistent with "
                        f"p_value ({p_num}) < 0.01"
                    )
                if not passes_homog and p_num >= 0.01 + 1e-12:
                    errors.append(
                        f"{context}.distribution: passes_homogeneity=False inconsistent with "
                        f"p_value ({p_num}) >= 0.01"
                    )

    mb_passed = mb.get("passed")
    if not isinstance(mb_passed, bool):
        errors.append(f"{context}: passed must be bool, got {mb_passed!r}")
    elif passes_pooled is not None and passes_homog is not None:
        if mb_passed != (passes_pooled and passes_homog):
            errors.append(
                f"{context}: passed ({mb_passed}) != (passes_pooled ({passes_pooled}) "
                f"and passes_homogeneity ({passes_homog}))"
            )

    if require_passed:
        if target_rate >= 1.0:
            if total_trials is None or total_successes is None or total_successes != total_trials:
                errors.append(
                    f"{context}: exact mode (target_rate={target_rate}) requires "
                    f"total_successes == total_trials, got {total_successes}/{total_trials}"
                )
        elif enforce_pooled_cp:
            if mb_passed is not True:
                errors.append(f"{context}: passed must be True under enforce_pooled_cp=True, got {mb_passed!r}")
        else:
            if pooled_rate is None or pooled_rate < target_rate - 1e-12:
                errors.append(
                    f"{context}: fast-tier pooled_rate ({pooled_rate}) < target_rate ({target_rate})"
                )
            if passes_homog is not True:
                errors.append(
                    f"{context}: distribution.passes_homogeneity must be True, got {passes_homog!r}"
                )

    return total_trials, total_successes


def _validate_task(
    task: Any,
    suite_name: str,
    gate_name: str,
    stratum_name: str,
    idx: int,
    target_rate: float,
    expected_fwer_alpha: float,
    require_per_task_passed: bool,
    require_finite_tail_metrics: bool,
    min_tail_metrics_per_task: int,
    required_tail_metrics: dict[str, Any] | None,
    errors: list[str],
) -> tuple[str | None, int, int, float | None]:
    ctx = f"{suite_name}.{gate_name}.{stratum_name}.tasks[{idx}]"
    if not isinstance(task, dict):
        errors.append(f"{ctx}: task must be a dict")
        return None, 0, 0, None

    label = task.get("task_label")
    if isinstance(label, str) and label:
        ctx = f"{suite_name}.{gate_name}.{stratum_name}.task[{label}]"
    else:
        errors.append(f"{ctx}: missing or invalid task_label")
        label = None

    total_trials = task.get("total_trials")
    total_successes = task.get("total_successes")
    trials_ok = _is_real_int(total_trials) and total_trials > 0
    succ_ok = _is_real_int(total_successes) and total_successes >= 0

    if not trials_ok:
        errors.append(f"{ctx}: total_trials must be int > 0, got {total_trials!r}")
    if not succ_ok:
        errors.append(f"{ctx}: total_successes must be int >= 0, got {total_successes!r}")
    elif trials_ok and total_successes > total_trials:
        errors.append(
            f"{ctx}: total_successes ({total_successes}) exceeds total_trials ({total_trials})"
        )

    valid_counts = trials_ok and succ_ok and total_successes <= total_trials
    true_rate = (total_successes / total_trials) if valid_counts else None

    emp_rate = task.get("empirical_rate")
    if not _is_finite_number(emp_rate):
        errors.append(f"{ctx}: empirical_rate must be finite, got {emp_rate!r}")
    elif true_rate is not None and abs(float(emp_rate) - true_rate) > 1e-9:
        errors.append(
            f"{ctx}: empirical_rate ({emp_rate}) != total_successes/total_trials ({true_rate})"
        )

    task_alpha = task.get("fwer_alpha")
    if not _is_finite_number(task_alpha):
        errors.append(f"{ctx}: fwer_alpha must be finite, got {task_alpha!r}")
    elif abs(float(task_alpha) - expected_fwer_alpha) > 1e-12:
        errors.append(
            f"{ctx}: fwer_alpha ({task_alpha}) != 0.01/task_count ({expected_fwer_alpha})"
        )

    lb99 = task.get("lower_bound_99")
    if not _is_finite_number(lb99) or not (0.0 <= float(lb99) <= 1.0):
        errors.append(f"{ctx}: lower_bound_99 must be finite in [0, 1], got {lb99!r}")
    elif valid_counts:
        expected_lb99 = clopper_pearson_lower_bound(total_successes, total_trials, 0.99)
        if abs(float(lb99) - expected_lb99) > 1e-6:
            errors.append(
                f"{ctx}: lower_bound_99 ({lb99}) disagrees with exact 99% Clopper-Pearson "
                f"bound ({expected_lb99})"
            )

    binom_p_raw = task.get("binomial_lower_tail_p")
    expected_p: float | None = None
    if valid_counts:
        expected_p = binomial_lower_tail_p_value(total_successes, total_trials, target_rate)
    if not _is_finite_number(binom_p_raw) or not (0.0 <= float(binom_p_raw) <= 1.0):
        errors.append(
            f"{ctx}: binomial_lower_tail_p must be finite in [0, 1], got {binom_p_raw!r}"
        )
    elif expected_p is not None and abs(float(binom_p_raw) - expected_p) > 1e-6:
        errors.append(
            f"{ctx}: binomial_lower_tail_p ({binom_p_raw}) != exact binomial lower-tail p "
            f"({expected_p})"
        )

    passes_fwer = task.get("passes_fwer_binomial")
    if not isinstance(passes_fwer, bool):
        errors.append(
            f"{ctx}: passes_fwer_binomial must be bool, got {passes_fwer!r}"
        )
        passes_fwer = None
    elif valid_counts and expected_p is not None:
        if target_rate >= 1.0:
            expected_fwer_ok = total_successes == total_trials
            if passes_fwer != expected_fwer_ok:
                errors.append(
                    f"{ctx}: passes_fwer_binomial ({passes_fwer}) inconsistent with exact mode "
                    f"{total_successes}/{total_trials}"
                )
        else:
            if passes_fwer and expected_p < expected_fwer_alpha - 1e-12:
                errors.append(
                    f"{ctx}: passes_fwer_binomial=True inconsistent with exact p ({expected_p}) "
                    f"< fwer_alpha ({expected_fwer_alpha})"
                )
            if not passes_fwer and expected_p >= expected_fwer_alpha + 1e-12:
                errors.append(
                    f"{ctx}: passes_fwer_binomial=False inconsistent with exact p ({expected_p}) "
                    f">= fwer_alpha ({expected_fwer_alpha})"
                )

    dist = task.get("distribution")
    passes_homog: bool | None = None
    bank_count: int | None = None
    dist_p_num: float | None = None
    if not isinstance(dist, dict):
        errors.append(f"{ctx}: distribution must be a dict")
    else:
        bc_raw = dist.get("bank_count")
        if not _is_real_int(bc_raw) or bc_raw < 1:
            errors.append(f"{ctx}: distribution.bank_count must be int >= 1, got {bc_raw!r}")
        else:
            bank_count = bc_raw

        dp_raw = dist.get("p_value")
        if not _is_finite_number(dp_raw) or not (0.0 <= float(dp_raw) <= 1.0):
            errors.append(
                f"{ctx}: distribution.p_value must be finite in [0, 1], got {dp_raw!r}"
            )
        else:
            dist_p_num = float(dp_raw)

        homog_raw = dist.get("passes_homogeneity")
        if not isinstance(homog_raw, bool):
            errors.append(
                f"{ctx}: distribution.passes_homogeneity must be bool, got {homog_raw!r}"
            )
        else:
            passes_homog = homog_raw

        if bank_count is not None and dist_p_num is not None and passes_homog is not None:
            if bank_count == 1:
                if abs(dist_p_num - 1.0) > 1e-12 or passes_homog is not True:
                    errors.append(
                        f"{ctx}: single-bank distribution must have p_value=1.0 and "
                        f"passes_homogeneity=True, got p_value={dist_p_num}, passes_homogeneity={passes_homog}"
                    )
            else:
                if passes_homog and dist_p_num < expected_fwer_alpha - 1e-12:
                    errors.append(
                        f"{ctx}: distribution.passes_homogeneity=True inconsistent with "
                        f"p_value ({dist_p_num}) < fwer_alpha ({expected_fwer_alpha})"
                    )
                if not passes_homog and dist_p_num >= expected_fwer_alpha + 1e-12:
                    errors.append(
                        f"{ctx}: distribution.passes_homogeneity=False inconsistent with "
                        f"p_value ({dist_p_num}) >= fwer_alpha ({expected_fwer_alpha})"
                    )

    task_passed = task.get("passed")
    if not isinstance(task_passed, bool):
        errors.append(f"{ctx}: passed must be bool, got {task_passed!r}")
        task_passed = None
    elif passes_fwer is not None and passes_homog is not None:
        if task_passed != (passes_fwer and passes_homog):
            errors.append(
                f"{ctx}: passed ({task_passed}) != (passes_fwer_binomial ({passes_fwer}) "
                f"and passes_homogeneity ({passes_homog}))"
            )

    if require_per_task_passed:
        if task_passed is not True:
            errors.append(f"{ctx}: passed must be True, got {task.get('passed')!r}")
        if passes_fwer is not True:
            errors.append(
                f"{ctx}: passes_fwer_binomial must be True, got {task.get('passes_fwer_binomial')!r}"
            )
        if passes_homog is not True:
            errors.append(
                f"{ctx}: distribution.passes_homogeneity must be True, "
                f"got {dist.get('passes_homogeneity') if isinstance(dist, dict) else None!r}"
            )
        if valid_counts and expected_p is not None:
            if target_rate >= 1.0:
                if total_successes != total_trials:
                    errors.append(
                        f"{ctx}: exact mode requires total_successes == total_trials, "
                        f"got {total_successes}/{total_trials}"
                    )
            elif expected_p < expected_fwer_alpha - 1e-12:
                errors.append(
                    f"{ctx}: exact binomial lower-tail p ({expected_p}) < fwer_alpha ({expected_fwer_alpha})"
                )
        if bank_count is not None and bank_count > 1 and dist_p_num is not None:
            if dist_p_num < expected_fwer_alpha - 1e-12:
                errors.append(
                    f"{ctx}: multi-bank distribution.p_value ({dist_p_num}) < fwer_alpha ({expected_fwer_alpha})"
                )

    if "tail_metrics" not in task:
        errors.append(f"{ctx}: missing required tail_metrics")
    else:
        req_keys = (
            _resolve_required_tail_keys(
                required_tail_metrics,
                suite_name,
                gate_name,
                label or "",
                ctx,
                errors,
            )
            if label is not None
            else []
        )
        _validate_tail_metrics(
            task["tail_metrics"],
            ctx,
            require_finite_tail_metrics,
            min_tail_metrics_per_task,
            req_keys,
            errors,
        )

    return (
        label,
        total_successes if valid_counts else 0,
        total_trials if valid_counts else 0,
        true_rate,
    )


def _validate_stratum(
    stratum: Any,
    stratum_name: str,
    suite_name: str,
    gate_name: str,
    enforce_pooled_cp: bool,
    require_stratified_passed: bool,
    require_per_task_passed: bool,
    require_finite_tail_metrics: bool,
    min_tail_metrics_per_task: int,
    required_tail_metrics: dict[str, Any] | None,
    errors: list[str],
) -> dict[str, Any]:
    ctx = f"{suite_name}.{gate_name}.stratified.{stratum_name}"
    if not isinstance(stratum, dict):
        errors.append(f"{ctx}: stratum must be a dict")
        return {}

    if require_stratified_passed and stratum.get("passed") is not True:
        errors.append(f"{ctx}: passed must be True, got {stratum.get('passed')!r}")

    tasks = stratum.get("tasks")
    if not isinstance(tasks, list) or len(tasks) == 0:
        errors.append(f"{ctx}: tasks must be a non-empty list")
        return {}

    task_count = stratum.get("task_count")
    if not _is_real_int(task_count) or task_count != len(tasks):
        errors.append(
            f"{ctx}: task_count ({task_count!r}) must equal len(tasks) ({len(tasks)})"
        )
        effective_task_count = len(tasks)
    else:
        effective_task_count = task_count

    target_rate_raw = stratum.get("target_rate")
    if not _is_finite_number(target_rate_raw) or not (0.0 < float(target_rate_raw) <= 1.0):
        errors.append(
            f"{ctx}: target_rate must be finite in (0, 1], got {target_rate_raw!r}"
        )
        return {}
    target_rate = float(target_rate_raw)

    expected_fwer_alpha = 0.01 / effective_task_count
    stratum_alpha = stratum.get("fwer_alpha")
    if not _is_finite_number(stratum_alpha):
        errors.append(f"{ctx}: fwer_alpha must be finite, got {stratum_alpha!r}")
    elif abs(float(stratum_alpha) - expected_fwer_alpha) > 1e-12:
        errors.append(
            f"{ctx}: fwer_alpha ({stratum_alpha}) != 0.01/task_count ({expected_fwer_alpha})"
        )

    # Validate each task and accumulate totals for pooled_multi_bank cross-check.
    sum_successes = 0
    sum_trials = 0
    task_rates: list[tuple[str, float]] = []
    for idx, task in enumerate(tasks):
        t_label, t_succ, t_trials, t_rate = _validate_task(
            task=task,
            suite_name=suite_name,
            gate_name=gate_name,
            stratum_name=stratum_name,
            idx=idx,
            target_rate=target_rate,
            expected_fwer_alpha=expected_fwer_alpha,
            require_per_task_passed=require_per_task_passed,
            require_finite_tail_metrics=require_finite_tail_metrics,
            min_tail_metrics_per_task=min_tail_metrics_per_task,
            required_tail_metrics=required_tail_metrics,
            errors=errors,
        )
        sum_successes += t_succ
        sum_trials += t_trials
        if t_label is not None and t_rate is not None:
            task_rates.append((t_label, t_rate))

    # Require pooled_multi_bank and verify against task sums.
    pooled_mb = stratum.get("pooled_multi_bank")
    if pooled_mb is None:
        errors.append(f"{ctx}: missing required pooled_multi_bank")
    else:
        mb_trials, mb_succ = _validate_multi_bank(
            pooled_mb,
            f"{ctx}.pooled_multi_bank",
            target_rate=target_rate,
            enforce_pooled_cp=enforce_pooled_cp,
            require_passed=require_stratified_passed,
            errors=errors,
        )
        if mb_trials is not None and sum_trials > 0 and mb_trials != sum_trials:
            errors.append(
                f"{ctx}.pooled_multi_bank: total_trials ({mb_trials}) != sum of task trials ({sum_trials})"
            )
        if mb_succ is not None and sum_trials > 0 and mb_succ != sum_successes:
            errors.append(
                f"{ctx}.pooled_multi_bank: total_successes ({mb_succ}) != sum of task successes ({sum_successes})"
            )

    # When stratum is clean, require seed_conjunction_multi_bank.
    conj_mb = stratum.get("seed_conjunction_multi_bank")
    if stratum_name == "clean":
        if conj_mb is None:
            errors.append(f"{ctx}: clean stratum requires non-null seed_conjunction_multi_bank")
        else:
            _validate_multi_bank(
                conj_mb,
                f"{ctx}.seed_conjunction_multi_bank",
                target_rate=target_rate,
                enforce_pooled_cp=enforce_pooled_cp,
                require_passed=require_stratified_passed,
                errors=errors,
            )
    elif conj_mb is not None:
        _validate_multi_bank(
            conj_mb,
            f"{ctx}.seed_conjunction_multi_bank",
            target_rate=target_rate,
            enforce_pooled_cp=enforce_pooled_cp,
            require_passed=require_stratified_passed,
            errors=errors,
        )

    # Validate worst_task_label and worst_task_rate against true minimum across tasks.
    worst_label = stratum.get("worst_task_label")
    worst_rate = stratum.get("worst_task_rate")
    if not isinstance(worst_label, str) or not worst_label:
        errors.append(f"{ctx}: worst_task_label must be a non-empty str, got {worst_label!r}")
    if not _is_finite_number(worst_rate):
        errors.append(f"{ctx}: worst_task_rate must be finite, got {worst_rate!r}")
    elif task_rates:
        true_min_rate = min(r for _, r in task_rates)
        if abs(float(worst_rate) - true_min_rate) > 1e-9:
            errors.append(
                f"{ctx}: worst_task_rate ({worst_rate}) != true min task rate ({true_min_rate})"
            )
        if isinstance(worst_label, str) and worst_label:
            matching_rates = [r for lbl, r in task_rates if lbl == worst_label]
            if not matching_rates:
                errors.append(
                    f"{ctx}: worst_task_label ({worst_label!r}) not found in tasks"
                )
            elif abs(matching_rates[0] - true_min_rate) > 1e-9:
                errors.append(
                    f"{ctx}: worst_task_label ({worst_label!r}) has rate {matching_rates[0]} "
                    f"!= true min rate {true_min_rate}"
                )
            else:
                tied_labels = [lbl for lbl, r in task_rates if abs(r - true_min_rate) <= 2.3e-16]
                if tied_labels and worst_label != min(tied_labels):
                    errors.append(
                        f"{ctx}: worst_task_label ({worst_label!r}) != lexicographic min "
                        f"tied task ({min(tied_labels)!r})"
                    )

    return {
        "passed": stratum.get("passed"),
        "task_count": task_count,
        "target_rate": target_rate,
        "fwer_alpha": stratum.get("fwer_alpha"),
        "worst_task_label": worst_label,
        "worst_task_rate": worst_rate,
    }
