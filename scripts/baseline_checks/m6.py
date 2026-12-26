"""Validator for the `verify-m6` report (gates G6.1-G6.4 of M6a).

The locked cell roles, rate targets, margins and seed shape come from the `locked` block of the
`m6` manifest entry, which copies `src/verify_m6/registry.rs`.
"""

from __future__ import annotations

from typing import Any

from . import BINDING_COUNTERS, ValidationError, _is_finite_number, _is_real_int
from .provenance import _validate_provenance

CHARACTERISATION = "characterisation"
# Roles whose cells must pass; `None` is every cell of an exact gate (G6.1, G6.2a).
GATED_ROLES = (None, "gated", "causal superiority only")
# A bit quantity, not a count.
NOT_A_COUNT = "reserve_clipped_bits"
# Every `cliff` object serialises these.
CLIFF_COUNTERS = (
    "reserve_clipped_count",
    "reserve_mismatch_floored",
    "sprout_blocked_max_nodes",
    "candidate_undecidable",
    "candidate_list_truncated",
    "lag_horizon_bound",
    "ring_period_bound",
    "lag_deepening_steps",
    "sprout_budget_exhausted",
    "replay_budget_exhausted",
    "eval_cap_exhausted",
    "episode_envelope_exhausted",
    "surgery_cap_exhausted",
)
# Binding counter -> field of a promotion audit's `counts`.
AUDIT_COUNTERS = {
    "consolidation_budget_exhausted": "consolidation_budget_exhausted",
    "gate_rejected_unpaid": "gate_rejected_unpaid",
    "promotion_apply_budget_rejected": "apply_budget_rejected",
    "promotion_apply_failed": "apply_failed",
}
ARM_COUNTERS = ("refutation_cones_lost", "action_query_budget_exhausted")
# Read from the arm record; present in every report whose cliffs carry `FORMAT_MARKER`.
LOCK_GUARD_COUNTERS = ("lock_guard_short_buffer", "lock_blocked_by_growth_guard")
FORMAT_MARKER = "max_nodes_block_masked"
# Already counted by `lag_horizon_bound`, so `bindings()` omits them.
LAG_SITE_COUNTERS = (
    "lag_bound_no_growth",
    "lag_bound_no_motif",
    "lag_bound_no_winner",
    "lag_bound_deferred_no_growth",
    "lag_bound_deferred_no_winner",
)


def _unit_key(unit: dict[str, Any]) -> tuple[str, int]:
    return (f"{unit['task']}/k{unit['width_bits']}/{unit['regime']}", unit["seed"])


def _cell_labels(locked: dict[str, Any]) -> list[str]:
    return [
        f"{task}/k{width}/{regime}"
        for task in locked["tasks"]
        for width in locked["widths"]
        for regime in locked["regimes"]
    ]


def _recompute_bindings(report: dict[str, Any], errors: list[str]) -> dict[str, int]:
    """Binding counters over every arm, as `bindings()` in `src/verify_m6/mod.rs` sums them."""
    totals: dict[str, int] = dict.fromkeys(
        (*CLIFF_COUNTERS, *ARM_COUNTERS, *AUDIT_COUNTERS, *LOCK_GUARD_COUNTERS, FORMAT_MARKER), 0
    )
    bad: set[str] = set()

    def add(counter: str, holder: dict[str, Any], field: str) -> None:
        value = holder.get(field)
        if not _is_real_int(value) or value < 0:
            bad.add(f"{field}={value!r}")
            return
        totals[counter] = totals.get(counter, 0) + value

    def add_cliff(arm: dict[str, Any]) -> None:
        cliff = arm["cliff"]
        skipped = {NOT_A_COUNT, *LAG_SITE_COUNTERS}
        for key in sorted(set(CLIFF_COUNTERS) | (set(cliff) - skipped)):
            add(key, cliff, key)
        if FORMAT_MARKER in cliff:
            for counter in LOCK_GUARD_COUNTERS:
                add(counter, arm, counter)

    def add_guided_or_random(arm: dict[str, Any]) -> None:
        add_cliff(arm["record"])
        for counter in ARM_COUNTERS:
            add(counter, arm, counter)

    for unit in report["records"]:
        arms = [*unit["passive_arms"], *unit["x_arms"], unit.get("x_db_rotated")]
        for arm in (a for a in arms if a is not None):
            add_cliff(arm)
            add("consolidation_budget_exhausted", arm, "consolidation_budget_exhausted")
    for unit in report["active_records"]:
        add_guided_or_random(unit["guided"])
        add_guided_or_random(unit["random"])
    for unit in report["promotion_records"]:
        for run in unit["runs"]:
            add_guided_or_random(run["guided"])
            add_cliff(run["twin"])
            for audit in (run["twin_audit"], run["guided_audit"]):
                for counter, field in AUDIT_COUNTERS.items():
                    add(counter, audit["counts"], field)
    if bad:
        errors.append(f"m6: missing or malformed counters in the records: {sorted(bad)[:10]}")
    return totals


def _excluded_units(
    report: dict[str, Any], locked: dict[str, Any], errors: list[str]
) -> int:
    """Expected units absent from `records` or `active_records`."""
    start = locked["seed_offset"]
    seeds = range(start, start + locked["banks"] * locked["seeds_per_bank"])
    expected = {(label, seed) for label in _cell_labels(locked) for seed in seeds}
    missing: set[tuple[str, int]] = set()
    for name in ("records", "active_records"):
        keys = [_unit_key(unit) for unit in report[name]]
        present = set(keys)
        if len(present) != len(keys):
            errors.append(f"m6: {name} holds {len(keys) - len(present)} duplicate units")
        if present - expected:
            errors.append(f"m6: {name} holds unexpected units: {sorted(present - expected)[:3]}")
        missing |= expected - present
    return len(missing)


def _check_rate_audit(
    name: str,
    audit: Any,
    roles: dict[str, str],
    locked: dict[str, Any],
    errors: list[str],
) -> None:
    if name not in locked["rate_audited_gates"]:
        if audit is not None:
            errors.append(f"m6.{name}: unexpected rate_audit")
        return
    if not isinstance(audit, dict):
        errors.append(f"m6.{name}: rate_audit is missing")
        return

    def targets(value: Any) -> list[Any]:
        if isinstance(value, dict):
            own = [value["target_rate"]] if "target_rate" in value else []
            return own + [t for child in value.values() for t in targets(child)]
        if isinstance(value, list):
            return [t for child in value for t in targets(child)]
        return []

    for regime, target in locked["rate_targets"].items():
        gated = sorted(
            label
            for label, role in roles.items()
            if role == "gated" and label.endswith("/clean") == (regime == "clean")
        )
        stratum = audit.get(regime)
        audited = sorted(t["task_label"] for t in stratum["tasks"]) if stratum else []
        if audited != gated:
            errors.append(f"m6.{name}: {regime} rate audit covers {audited}, gated cells are {gated}")
        if stratum:
            found = targets(stratum)
            if not found or any(t != target for t in found):
                errors.append(f"m6.{name}: {regime} target_rate must be {target}, got {found}")


def _check_non_inferiority(
    name: str,
    entries: list[dict[str, Any]],
    roles: dict[str, str],
    locked: dict[str, Any],
    errors: list[str],
) -> None:
    covered: set[str] = set()
    for entry in entries:
        label = entry["hypothesis_id"].split(" ", 1)[0]
        regime = "clean" if label.endswith("/clean") else "noisy"
        margins = [entry.get("delta_ni"), entry.get("pi_max")]
        if entry.get("regime") != regime or margins != locked["non_inferiority"][regime]:
            errors.append(
                f"m6.{name}: {entry['hypothesis_id']}: regime/margins must be "
                f"{regime}/{locked['non_inferiority'][regime]}, got {entry.get('regime')}/{margins}"
            )
        covered.add(label)
        if roles.get(label) == "gated" and entry.get("passed") is not True:
            errors.append(f"m6.{name}: gated non-inferiority failed: {entry['hypothesis_id']}")
    if name in locked["rate_audited_gates"]:
        uncovered = sorted(c for c, role in roles.items() if role == "gated" and c not in covered)
        if uncovered:
            errors.append(f"m6.{name}: gated cells without non-inferiority: {uncovered}")


def _check_gate(
    gate: dict[str, Any],
    locked: dict[str, Any],
    tail_keys: list[str],
    errors: list[str],
) -> dict[str, Any]:
    name = gate["hypothesis_id"]
    if gate.get("passed") is not True or gate.get("verdict") != "passed":
        errors.append(
            f"m6.{name}: gate must be passed, got {gate.get('passed')!r}/{gate.get('verdict')!r}"
        )
    exact = name in locked["exact_gates"]
    roles = {} if exact else locked["roles"][name]
    cells = {cell["task"]: cell for cell in gate["cells"]}
    if len(cells) != len(gate["cells"]):
        errors.append(f"m6.{name}: duplicate cells")
    wanted = _cell_labels(locked) if exact else list(roles)
    absent = sorted(set(wanted) - set(cells))
    if absent:
        errors.append(f"m6.{name}: missing cells: {absent}")
    if exact and set(cells) - set(wanted):
        errors.append(f"m6.{name}: unexpected cells: {sorted(set(cells) - set(wanted))}")

    checked = 0
    for label, cell in cells.items():
        ctx = f"m6.{name}.{label}"
        role = None if exact else roles.get(label, CHARACTERISATION)
        if cell.get("role") != role:
            errors.append(f"{ctx}: role must be {role!r}, got {cell.get('role')!r}")
        if role not in GATED_ROLES:
            continue
        checked += 1
        if cell.get("verdict") != "passed":
            errors.append(f"{ctx}: verdict must be 'passed', got {cell.get('verdict')!r}")
        if cell.get("missing_keys") != []:
            errors.append(f"{ctx}: missing_keys must be empty, got {cell.get('missing_keys')!r}")
        tails = cell["tail_metrics"]
        lacking = [key for key in tail_keys if key not in tails]
        if lacking:
            errors.append(f"{ctx}: missing required tail metrics: {lacking}")
        nonfinite = sorted(k for k, v in tails.items() if not _is_finite_number(v))
        if nonfinite:
            errors.append(f"{ctx}: non-finite tail metrics: {nonfinite}")

    _check_rate_audit(name, gate.get("rate_audit"), roles, locked, errors)
    _check_non_inferiority(name, gate["non_inferiority"], roles, locked, errors)
    return {"gate": name, "passed": gate.get("passed"), "cells_checked": checked}


def validate_m6_report(
    report: dict[str, Any],
    expected_gates: list[str],
    require_clean: bool,
    requirements: dict[str, Any],
    expected_provenance: dict[str, Any] | None,
    required_tail_metrics: dict[str, Any] | None,
    locked: dict[str, Any] | None,
) -> dict[str, Any]:
    """Validate one `verify-m6` report against the locked M6a gates."""
    if locked is None or not required_tail_metrics or "m6" not in required_tail_metrics:
        raise ValidationError("m6: the manifest must give 'locked' and required tail metrics")
    errors: list[str] = []
    provenance = report.get("provenance")
    _validate_provenance("m6", provenance, require_clean, expected_provenance, errors)
    try:
        if report.get("suite") != "verify-m6":
            errors.append(f"m6: suite must be 'verify-m6', got {report.get('suite')!r}")
        if report.get("passed") is not True:
            errors.append(f"m6: top-level passed must be True, got {report.get('passed')!r}")
        shape = {key: locked[key] for key in ("seed_offset", "banks", "seeds_per_bank")}
        shape["total_seeds"] = locked["banks"] * locked["seeds_per_bank"]
        for key, value in shape.items():
            if report.get(key) != value:
                errors.append(f"m6: {key} must be {value}, got {report.get(key)!r}")
        controls = report.get("controls")
        if not controls or any(c.get("passed") is not True for c in controls):
            errors.append(f"m6: every control must pass, got {controls!r}")
        if report.get("stop_rule_triggered") is not False or report.get("stop_rule_failures") != []:
            errors.append(f"m6: stop rule triggered: {report.get('stop_rule_failures')!r}")

        names = [gate["hypothesis_id"] for gate in report["gates"]]
        if sorted(names) != sorted(expected_gates):
            errors.append(f"m6: gates must be {expected_gates} exactly once each, got {names}")
        tails = required_tail_metrics["m6"]
        gates = [
            _check_gate(gate, locked, tails[gate["hypothesis_id"]]["default"], errors)
            for gate in report["gates"]
            if gate["hypothesis_id"] in expected_gates
        ]

        excluded = _excluded_units(report, locked, errors)
        if excluded > requirements["max_excluded_cases"]:
            errors.append(f"m6: excluded_cases must be 0, got {excluded}")

        totals = _recompute_bindings(report, errors)
        claimed = report["bindings_requiring_disposition"]
        for key in sorted(set(totals) | set(claimed)):
            if totals.get(key, 0) != claimed.get(key, 0):
                errors.append(
                    f"m6: binding {key}: report={claimed.get(key, 0)!r}, "
                    f"records={totals.get(key, 0)}"
                )
        blocked = totals["sprout_blocked_max_nodes"]
        if blocked > requirements["max_sprout_blocked_max_nodes"]:
            errors.append(f"m6: sprout_blocked_max_nodes must be 0, got {blocked}")
    except (KeyError, TypeError, AttributeError) as exc:
        errors.append(f"m6: malformed report: {type(exc).__name__}: {exc}")

    if errors:
        raise ValidationError("; ".join(errors))

    nonzero = {key: value for key, value in totals.items() if value}
    return {
        "suite": "m6",
        "passed": True,
        "excluded_cases": excluded,
        "cliff_counters": totals,
        "binding_counter_totals": {**{k: totals[k] for k in BINDING_COUNTERS}, **nonzero},
        "provenance": dict(provenance) if isinstance(provenance, dict) else {},
        "gates": gates,
        "reported_only": {"G6.2b": report.get("g62b")},
    }
