"""M6 retained-baseline self-tests: one valid synthetic report and one rejection per rule."""

from __future__ import annotations

import contextlib
import copy
import io
from typing import Any, Callable

from check_retained_baselines import (
    DEFAULT_MANIFEST,
    ValidationError,
    bindings_requiring_disposition,
    load_manifest,
    main,
    split_suites_by_tier,
    validate_suite_report,
)
from baseline_checks.m6 import AUDIT_COUNTERS, CHARACTERISATION, CLIFF_COUNTERS, _cell_labels


def _cliff() -> dict[str, Any]:
    return {**dict.fromkeys(CLIFF_COUNTERS, 0), "reserve_clipped_bits": 1.5}


def _arm() -> dict[str, Any]:
    return {"cliff": _cliff(), "consolidation_budget_exhausted": 0}


def _guided() -> dict[str, Any]:
    return {"record": _arm(), "refutation_cones_lost": 0, "action_query_budget_exhausted": 0}


def _audit() -> dict[str, Any]:
    return {"counts": dict.fromkeys(AUDIT_COUNTERS.values(), 0)}


def _gate(name: str, manifest: dict[str, Any]) -> dict[str, Any]:
    locked = manifest["suites"]["m6"]["locked"]
    keys = manifest["required_tail_metrics"]["m6"][name]["default"]
    exact = name in locked["exact_gates"]
    roles = {} if exact else locked["roles"][name]
    cells = []
    for label in _cell_labels(locked):
        role = None if exact else roles.get(label, CHARACTERISATION)
        gated = role != CHARACTERISATION
        cells.append(
            {
                "task": label,
                "role": role,
                "verdict": "passed" if gated else None,
                "tail_metrics": dict.fromkeys(keys, 0.0) if gated else {},
                "missing_keys": [],
            }
        )
    audit = None
    non_inferiority = []
    if name in locked["rate_audited_gates"]:
        audit = {}
        for regime, target in locked["rate_targets"].items():
            tasks = [
                {"task_label": label}
                for label, role in roles.items()
                if role == "gated" and label.endswith("/clean") == (regime == "clean")
            ]
            if tasks:
                audit[regime] = {"pooled": {"target_rate": target}, "tasks": tasks}
        for label, role in roles.items():
            regime = "clean" if label.endswith("/clean") else "noisy"
            delta, pi_max = locked["non_inferiority"][regime]
            non_inferiority.append(
                {
                    "hypothesis_id": f"{label} L_eval_passive NI vs P-S(S-A)",
                    "regime": regime,
                    "delta_ni": delta,
                    "pi_max": pi_max,
                    "passed": role == "gated",
                }
            )
    return {
        "hypothesis_id": name,
        "verdict": "passed",
        "passed": True,
        "cells": cells,
        "rate_audit": audit,
        "non_inferiority": non_inferiority,
    }


def _report(manifest: dict[str, Any], prov: dict[str, Any]) -> dict[str, Any]:
    suite = manifest["suites"]["m6"]
    locked = suite["locked"]
    records, active, promotion = [], [], []
    for label in _cell_labels(locked):
        task, width, regime = label.split("/")
        for seed in range(5200, 5300):
            unit = {"task": task, "width_bits": int(width[1:]), "regime": regime, "seed": seed}
            records.append({**unit, "passive_arms": [], "x_arms": []})
            active.append({**unit, "guided": _guided(), "random": _guided()})
    records[0].update(passive_arms=[_arm()], x_arms=[_arm()], x_db_rotated=_arm())
    promotion.append(
        {
            "runs": [
                {
                    "twin": _arm(),
                    "twin_audit": _audit(),
                    "guided": _guided(),
                    "guided_audit": _audit(),
                }
            ]
        }
    )
    provenance = {k: v for k, v in prov.items() if k != "rustc_pin"}
    provenance["rustc_version"] = f"rustc {prov['rustc_pin']} (000000000 2026-01-01)"
    return {
        "suite": "verify-m6",
        "provenance": provenance,
        "seed_offset": 5200,
        "banks": 5,
        "seeds_per_bank": 20,
        "total_seeds": 100,
        "passed": True,
        "gates": [_gate(name, manifest) for name in suite["expected_gates"]],
        "g62b": [{"task": "C1/k1/clean", "exercise": "exercised"}],
        "controls": [{"id": "ADV-ACT-1", "passed": True}],
        "stop_rule_triggered": False,
        "stop_rule_failures": [],
        "bindings_requiring_disposition": {},
        "records": records,
        "active_records": active,
        "promotion_records": promotion,
    }


def _plant_every_counter(report: dict[str, Any]) -> dict[str, int]:
    """Put a count in every place `bindings()` reads; return the expected map."""
    passive = report["records"][0]
    census = report["active_records"][0]
    run = report["promotion_records"][0]["runs"][0]
    expected: dict[str, int] = {}

    def put(holder: dict[str, Any], field: str, counter: str) -> None:
        holder[field] += 1
        expected[counter] = expected.get(counter, 0) + 1

    arms = [passive["passive_arms"][0], passive["x_arms"][0], passive["x_db_rotated"]]
    for arm in arms:
        put(arm, "consolidation_budget_exhausted", "consolidation_budget_exhausted")
    guided = [census["guided"], census["random"], run["guided"]]
    for arm in guided:
        for field in ("refutation_cones_lost", "action_query_budget_exhausted"):
            put(arm, field, field)
    for arm in [*arms, *(g["record"] for g in guided), run["twin"]]:
        put(arm["cliff"], "reserve_clipped_count", "reserve_clipped_count")
        put(arm["cliff"], "eval_cap_exhausted", "eval_cap_exhausted")
    for audit in (run["twin_audit"], run["guided_audit"]):
        for counter, field in AUDIT_COUNTERS.items():
            put(audit["counts"], field, counter)
    for arm in [*arms, *(g["record"] for g in guided), run["twin"]]:
        arm["cliff"]["max_nodes_block_masked"] = 1
        arm["cliff"]["lag_bound_no_winner"] = 1
        arm["lock_guard_short_buffer"] = 2
        arm["lock_blocked_by_growth_guard"] = 3
        for counter, n in (
            ("max_nodes_block_masked", 1),
            ("lock_guard_short_buffer", 2),
            ("lock_blocked_by_growth_guard", 3),
        ):
            expected[counter] = expected.get(counter, 0) + n
    report["bindings_requiring_disposition"] = dict(expected)
    return expected


def run_m6_self_tests(
    expect_pass: Any,
    expect_reject: Any,
    manifest_req_tails: dict[str, Any] | None,
    prov: dict[str, Any],
) -> None:
    manifest = load_manifest(DEFAULT_MANIFEST)
    suite = manifest["suites"]["m6"]
    valid = _report(manifest, prov)

    def validate(report: dict[str, Any]) -> dict[str, Any]:
        return validate_suite_report(
            "m6",
            report,
            list(suite["expected_gates"]),
            True,
            requirements=manifest["requirements"],
            expected_provenance=prov,
            required_tail_metrics=manifest_req_tails,
            locked=suite["locked"],
        )

    def reject(name: str, mutate: Callable[[dict[str, Any]], Any]) -> None:
        def run() -> None:
            report = copy.deepcopy(valid)
            mutate(report)
            validate(report)

        expect_reject(f"15. m6 {name} rejected", run)

    def every_counter() -> None:
        report = copy.deepcopy(valid)
        expected = _plant_every_counter(report)
        summary = validate(report)
        rows = bindings_requiring_disposition({"m6": summary})
        assert {r["counter"]: r["total"] for r in rows} == expected, rows

    def both_lock_sources() -> None:
        """The arm's own trigger and its suspension locks (in `cliff`) add up (DR #74 D4)."""
        report = copy.deepcopy(valid)
        expected = _plant_every_counter(report)
        arm = report["records"][0]["passive_arms"][0]
        for counter, n in (("lock_guard_short_buffer", 7), ("lock_blocked_by_growth_guard", 11)):
            arm["cliff"][counter] = n
            expected[counter] += n
        report["bindings_requiring_disposition"] = dict(expected)
        summary = validate(report)
        rows = bindings_requiring_disposition({"m6": summary})
        assert {r["counter"]: r["total"] for r in rows} == expected, rows
        report["bindings_requiring_disposition"]["lock_guard_short_buffer"] -= 7
        try:
            validate(report)
        except ValidationError:
            return
        raise AssertionError("a report without the suspension locks' count passed")

    def not_exercised_g62b() -> None:
        report = copy.deepcopy(valid)
        report["g62b"] = [{"task": "C1/k1/clean", "exercise": "not exercised"}]
        assert validate(report)["reported_only"]["G6.2b"] == report["g62b"]

    def skipped_in_fast_tier() -> None:
        run, skipped = split_suites_by_tier(manifest, "all", "fast")
        assert "m6" not in run and skipped["m6"]["passed"] is None and skipped["m6"]["skipped"]
        assert split_suites_by_tier(manifest, "all", "standard")[1] == {}

    def explicit_fast_refused() -> None:
        with contextlib.redirect_stderr(io.StringIO()) as err:
            assert main(["--fast", "--suite", "m6", "--skip-golden"]) == 1
        assert "no fast tier" in err.getvalue(), err.getvalue()

    expect_pass("15a. valid m6", lambda: validate(copy.deepcopy(valid)))
    expect_pass("15b. every m6 binding source summed and listed", every_counter)
    expect_pass("15b2. m6 sums trigger and suspension guard counters", both_lock_sources)
    expect_pass("15c. m6 with G6.2b not exercised", not_exercised_g62b)
    expect_pass("15d. --fast records m6 as skipped", skipped_in_fast_tier)
    expect_pass("15e. --fast --suite m6 is an error", explicit_fast_refused)

    def gate(r: dict[str, Any], name: str) -> dict[str, Any]:
        return next(g for g in r["gates"] if g["hypothesis_id"] == name)

    def cell(r: dict[str, Any], name: str, label: str) -> dict[str, Any]:
        return next(c for c in gate(r, name)["cells"] if c["task"] == label)

    gated = "C2/k1/clean"
    reject("passed=False", lambda r: r.update(passed=False))
    reject("missing gate", lambda r: r["gates"].pop())
    reject("repeated gate", lambda r: r["gates"].append(r["gates"][0]))
    reject("failed gate", lambda r: gate(r, "G6.4").update(passed=False, verdict="failed"))
    reject("failing control", lambda r: r["controls"][0].update(passed=False))
    reject("stop rule", lambda r: r.update(stop_rule_triggered=True))
    reject("wrong seed offset", lambda r: r.update(seed_offset=0))
    reject("wrong bank shape", lambda r: r.update(banks=1, seeds_per_bank=100))
    reject("demoted role", lambda r: cell(r, "G6.3a", gated).update(role=CHARACTERISATION))
    reject("role on an exact cell", lambda r: cell(r, "G6.1", gated).update(role="gated"))
    reject("missing exact cell", lambda r: gate(r, "G6.2a")["cells"].pop())
    reject(
        "wrong rate target",
        lambda r: gate(r, "G6.3a")["rate_audit"]["clean"]["pooled"].update(target_rate=0.9),
    )
    reject(
        "gated cell outside the rate audit",
        lambda r: gate(r, "G6.4")["rate_audit"]["noisy"]["tasks"].pop(),
    )
    reject("wrong margin", lambda r: gate(r, "G6.3a")["non_inferiority"][0].update(pi_max=0.2))
    reject(
        "gated non-inferiority failure",
        lambda r: [e.update(passed=False) for e in gate(r, "G6.4")["non_inferiority"]],
    )
    reject(
        "causal-only cell not passed",
        lambda r: cell(r, "G6.3a", "C1/k1/clean").update(verdict="failed"),
    )
    reject("missing key", lambda r: cell(r, "G6.1", gated).update(missing_keys=["x"]))
    reject("absent tail metric", lambda r: cell(r, "G6.3b", gated)["tail_metrics"].popitem())
    reject(
        "non-finite tail",
        lambda r: cell(r, "G6.4", "C3/k1/clean")["tail_metrics"].update(x=float("inf")),
    )
    reject("missing unit", lambda r: r["records"].pop())
    reject("missing active unit", lambda r: r["active_records"].pop())
    reject("duplicate unit", lambda r: r["records"].append(r["records"][-1]))
    reject(
        "overstated binding",
        lambda r: r["bindings_requiring_disposition"].update(ring_period_bound=1),
    )
    reject(
        "omitted binding",
        lambda r: r["records"][0]["x_arms"][0]["cliff"].update(ring_period_bound=1),
    )

    def blocked(r: dict[str, Any]) -> None:
        r["records"][0]["x_arms"][0]["cliff"]["sprout_blocked_max_nodes"] = 1
        r["bindings_requiring_disposition"] = {"sprout_blocked_max_nodes": 1}

    reject("sprout_blocked_max_nodes", blocked)
    reject(
        "absent counter field",
        lambda r: r["active_records"][0]["random"].pop("refutation_cones_lost"),
    )
    reject("stale source", lambda r: r["provenance"].update(source_tree_fnv1a128="0" * 32))
    reject("dirty build", lambda r: r["provenance"].update(git_dirty=True))
    reject(
        "unpinned compiler",
        lambda r: r["provenance"].update(rustc_version="rustc 1.101.0 (0 2027-01-07)"),
    )
