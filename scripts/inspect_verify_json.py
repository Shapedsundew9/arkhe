#!/usr/bin/env python3
"""Deterministic compact inspector for Arkhe verification & baseline JSON artifacts.

Replaces repetitive ad-hoc inline Python heredocs across workers, verifiers,
coordinators, and Chief Scientist with a zero-dependency, unit-tested CLI that
prints SHA-256 provenance, clean-tree status, guardrail/exclusion counters,
StratifiedGateAudit summaries, and Option D tail_metrics finiteness in <=25 lines.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from pathlib import Path
from typing import Any


MISSING = "missing"
# Search-bound / allocation counters shown beyond the max-node guardrail and replay budget.
BOUND_COUNTERS = (
    ("cand_trunc", "candidate_list_truncated"),
    ("lag_bound", "lag_horizon_bound"),
    ("ring_bound", "ring_period_bound"),
    ("consol_exh", "consolidation_budget_exhausted"),
)
# Reporting counters shown only when a report carries them.
REPORTING_COUNTERS = (
    ("masked", "max_nodes_block_masked"),
    ("short_buf", "lock_guard_short_buffer"),
    ("guard_block", "lock_blocked_by_growth_guard"),
)
# Per-source split of sprout_budget_exhausted (absent from older receipts).
SPLIT_COUNTERS = (
    ("replay", "replay_budget_exhausted"),
    ("eval", "eval_cap_exhausted"),
    ("episode", "episode_envelope_exhausted"),
    ("surgery", "surgery_cap_exhausted"),
)


def _counter(container: Any, key: str, fallback_key: str | None = None, fallback_doc: Any = None) -> Any:
    """Return a counter value, or ``"missing"`` when absent; never default to 0 (F9)."""
    if isinstance(container, dict) and key in container:
        return container[key]
    if fallback_key is not None and isinstance(fallback_doc, dict) and fallback_key in fallback_doc:
        return fallback_doc[fallback_key]
    return MISSING


def _sum_counters(values: list[Any]) -> str:
    """Sum counters, marking partial totals explicitly instead of treating missing as 0."""
    present = [v for v in values if isinstance(v, int) and not isinstance(v, bool)]
    n_missing = len(values) - len(present)
    if not present:
        return MISSING
    total = str(sum(present))
    return f"{total} (partial: {n_missing} missing)" if n_missing else total


def _fmt_bound_counters(cc: Any) -> str:
    parts = [f"{label}={_counter(cc, key)}" for label, key in BOUND_COUNTERS]
    if isinstance(cc, dict):
        parts += [f"{label}={cc[key]}" for label, key in REPORTING_COUNTERS if key in cc]
    if isinstance(cc, dict) and any(key in cc for _, key in SPLIT_COUNTERS):
        split = " ".join(f"{label}={_counter(cc, key)}" for label, key in SPLIT_COUNTERS)
        parts.append(f"split[{split}]")
    else:
        parts.append(f"split={MISSING}")
    return " ".join(parts)


def _is_finite_number(val: Any) -> bool:
    if isinstance(val, bool):
        return True
    if isinstance(val, (int, float)):
        return math.isfinite(val)
    return True


def _check_tails_finite(obj: Any, prefix: str = "") -> list[str]:
    """Recursively find non-finite, null, or non-numeric tail-metric entries."""
    bad: list[str] = []
    if obj is None or isinstance(obj, bool):
        return [f"{prefix or '<root>'}={obj!r}"]
    if isinstance(obj, (int, float)):
        if not math.isfinite(obj):
            bad.append(f"{prefix}={obj}")
        return bad
    if isinstance(obj, dict):
        for k, v in obj.items():
            sub = f"{prefix}.{k}" if prefix else str(k)
            bad.extend(_check_tails_finite(v, sub))
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            sub = f"{prefix}[{i}]"
            bad.extend(_check_tails_finite(v, sub))
    else:
        bad.append(f"{prefix or '<root>'}={obj!r}")
    return bad


def _collect_tail_maps(doc: dict[str, Any]) -> list[tuple[str, Any]]:
    """Collect tail metrics throughout the report, including per-task audits."""
    found: list[tuple[str, Any]] = []
    if isinstance(doc.get("tail_metrics"), dict):
        found.append(("root", doc["tail_metrics"]))
    for g in doc.get("gates") or []:
        if isinstance(g, dict):
            gname = str(g.get("gate") or "?")
            if isinstance(g.get("tail_metrics"), dict):
                found.append((f"gate:{gname}", g["tail_metrics"]))
            strat = g.get("stratified")
            if isinstance(strat, dict):
                for reg_name, reg_val in strat.items():
                    if isinstance(reg_val, dict) and isinstance(reg_val.get("tail_metrics"), dict):
                        found.append((f"gate:{gname}.{reg_name}", reg_val["tail_metrics"]))
    for st in doc.get("strata") or []:
        if isinstance(st, dict) and isinstance(st.get("tail_metrics"), dict):
            found.append((f"stratum:{st.get('stratum', '?')}", st["tail_metrics"]))
    suites = doc.get("suites")
    if isinstance(suites, dict):
        for sname, sdoc in suites.items():
            if isinstance(sdoc, dict):
                for sub_lbl, sub_tm in _collect_tail_maps(sdoc):
                    found.append((f"suite:{sname}/{sub_lbl}", sub_tm))

    seen = {id(metrics) for _, metrics in found if isinstance(metrics, dict)}

    def collect_nested(value: Any, label: str) -> None:
        if isinstance(value, dict):
            for key, child in value.items():
                if key == "tail_metrics":
                    if not isinstance(child, dict) or id(child) not in seen:
                        found.append((label, child))
                        if isinstance(child, dict):
                            seen.add(id(child))
                elif not (value is doc and key == "suites" and isinstance(child, dict)):
                    collect_nested(child, f"{label}.{key}")
        elif isinstance(value, list):
            for index, child in enumerate(value):
                collect_nested(child, f"{label}[{index}]")

    collect_nested(doc, "root")
    return found


def _fmt_regime(reg: dict[str, Any] | None) -> str:
    if not isinstance(reg, dict):
        return "-"
    pmb = reg.get("pooled_multi_bank") or {}
    pooled = pmb.get("pooled") if isinstance(pmb, dict) else {}
    trials = pooled.get("total_trials") if isinstance(pooled, dict) else None
    succ = pooled.get("total_successes") if isinstance(pooled, dict) else None
    lb99 = pooled.get("lower_bound_99") if isinstance(pooled, dict) else None
    rpass = reg.get("passed")
    if rpass is None and isinstance(pmb, dict):
        rpass = pmb.get("passes_all")
    parts: list[str] = []
    if succ is not None and trials is not None:
        parts.append(f"{succ}/{trials}")
    if isinstance(lb99, (int, float)) and _is_finite_number(lb99):
        parts.append(f"CP99={lb99:.4f}")
    if rpass is not None:
        parts.append("PASS" if rpass else "FAIL")
    return " ".join(parts) if parts else "-"


def _fmt_m4b_task(t: dict[str, Any]) -> str:
    tid = str(t.get("task_id") or "?")
    n = t.get("seeds_total", "?")
    g1 = t.get("g4b1") if isinstance(t.get("g4b1"), dict) else {}
    g2 = t.get("g4b2") if isinstance(t.get("g4b2"), dict) else {}
    g3 = t.get("g4b3") if isinstance(t.get("g4b3"), dict) else {}
    g4 = t.get("g4b4") if isinstance(t.get("g4b4"), dict) else {}
    dac = (g4.get("delta_ac_total_bits") or {}).get("mean") if isinstance(g4.get("delta_ac_total_bits"), dict) else None
    dbc = (g4.get("delta_bc_total_bits") or {}).get("mean") if isinstance(g4.get("delta_bc_total_bits"), dict) else None
    reg_ca = (g4.get("target_kt_regret_ca_bits") or {}).get("mean") if isinstance(g4.get("target_kt_regret_ca_bits"), dict) else None
    dac_s = f"{dac:.2f}" if isinstance(dac, (int, float)) else "?"
    dbc_s = f"{dbc:.2f}" if isinstance(dbc, (int, float)) else "?"
    reg_s = f"{reg_ca:.2f}" if isinstance(reg_ca, (int, float)) else "?"
    return (
        f"  TASK {tid}: G4B1={g1.get('raw_parity_pass_episodes', '?')}/{n} "
        f"Inst={g2.get('installed_macros_total', '?')} CertFail={g2.get('total_certificate_failures', '?')} "
        f"QualH7={g3.get('qualifying_h7_pass_episodes', '?')}/{n} "
        f"dAC={dac_s} dBC={dbc_s} regCA={reg_s}"
    )


def _fmt_m4c_task(s: dict[str, Any]) -> str:
    n = s.get("seeds", "?")
    dr58 = s.get("dr58_totals") if isinstance(s.get("dr58_totals"), dict) else {}
    blk = _counter(dr58, "sprout_blocked_max_nodes")
    bex = _counter(dr58, "sprout_budget_exhausted")
    cons = _counter(s, "total_consolidation_budget_exhausted")
    tm = s.get("tail_metrics") if isinstance(s.get("tail_metrics"), dict) else {}
    cf = tm.get("g4c2_max_cert_failures")
    cf_s = f" cert_fail_max={int(cf)}" if isinstance(cf, (int, float)) and cf > 0 else ""
    return (
        f"  TASK {s.get('task_id', '?')}: G4C1={s.get('g4c1_pass_count', '?')}/{n} "
        f"G4C2={s.get('g4c2_pass_count', '?')}/{n} SrcProm={s.get('source_promoted_episodes', '?')} "
        f"WakeCall={s.get('target_wake_macro_calls_episodes', '?')} "
        f"Lock(A/B/C)={s.get('arm_a_locked_count', '?')}/{s.get('arm_b_locked_count', '?')}/{s.get('arm_c_locked_count', '?')} "
        f"BeatAB={s.get('strict_beat_ab_count', '?')}/{n} L2={s.get('level2_promoted_episodes', '?')} "
        f"Ret(B/C)={s.get('arm_b_unrelated_retired_count', '?')}/{s.get('arm_c_unrelated_retired_count', '?')} "
        f"excl={s.get('excluded_cases', '?')} blk={blk} bex={bex} cons={cons}{cf_s}"
    )


def _append_gate_failures(
    lines: list[str],
    g: dict[str, Any],
    *,
    task_filter: str | None,
    max_failures: int,
) -> None:
    gname = str(g.get("gate") or "?")
    strat = g.get("stratified") if isinstance(g.get("stratified"), dict) else {}
    for reg_name, reg_val in strat.items():
        if not isinstance(reg_val, dict):
            continue
        for t in reg_val.get("tasks") or []:
            if not isinstance(t, dict):
                continue
            tlbl = str(t.get("task_label") or t.get("task_id") or "")
            if task_filter and task_filter.lower() not in tlbl.lower():
                continue
            if not t.get("passed", True) or task_filter:
                t_succ = t.get("total_successes", t.get("passed_cases", "?"))
                t_tr = t.get("total_trials", t.get("total_cases", "?"))
                t_st = "PASS" if t.get("passed", True) else "FAIL"
                lines.append(f"    STRAT {gname}.{reg_name} {tlbl}: {t_st} ({t_succ}/{t_tr})")
    raw_fails = g.get("failures") or []
    if not isinstance(raw_fails, list) or not raw_fails:
        return
    matched = [
        str(f)
        for f in raw_fails
        if not task_filter or task_filter.lower() in str(f).lower()
    ]
    if not matched:
        return
    lines.append(f"    FAILURES {gname} ({len(matched)} matched / {len(raw_fails)} total):")
    for item in matched[:max_failures]:
        lines.append(f"      - {item[:260]}")
    if len(matched) > max_failures:
        lines.append(f"      ... (+{len(matched) - max_failures} more)")


def _fmt_opt(value: Any, digits: int = 3) -> str:
    return "n/a" if value is None else f"{value:.{digits}f}"


def _summarize_explore_m6(doc: dict[str, Any], lines: list[str], task_filter: str | None) -> None:
    """Per-cell F1-F4 table of an `explore-m6` report (M6 plan §2.2(1))."""
    totals = doc.get("totals") or {}
    lines.append(
        f"EXPLORE_M6: mode={doc.get('mode')} seeds={doc.get('seed_offset')}+{doc.get('banks')}x"
        f"{doc.get('seeds_per_bank')} horizon={doc.get('horizon')} threads={doc.get('threads_used')} "
        f"cells={totals.get('cells')} blocked_max_nodes={totals.get('sprout_blocked_max_nodes')} "
        f"wall={_fmt_opt(totals.get('wall_clock_seconds'), 1)}s cpu={_fmt_opt(totals.get('cpu_seconds'), 1)}s "
        f"t20={_fmt_opt(totals.get('t_20_projection_seconds'), 1)}s within_gate={totals.get('t_20_within_gate')}"
    )
    lines.append(_fmt_bound_counters(totals.get("cliff")))
    for cell in doc.get("cells") or []:
        label = f"{cell.get('task')}/k{cell.get('width_bits')}/{cell.get('regime')}"
        if task_filter and task_filter not in label:
            continue
        f1, f2, f3, f4 = cell.get("f1") or {}, cell.get("f2") or {}, cell.get("f3") or {}, cell.get("f4") or {}
        sched = " ".join(
            f"{s.get('schedule')}={s.get('recovered')}/{s.get('runs')}" for s in f3.get("schedules") or []
        )
        lines.append(
            f"  CELL {label} n={cell.get('seeds')} "
            f"F1[W={_fmt_opt(f1.get('rate_wake'), 2)} A={_fmt_opt(f1.get('rate_sleep_a'), 2)} "
            f"B={_fmt_opt(f1.get('rate_sleep_b'), 2)} pooled={_fmt_opt(f1.get('rate_pooled'), 2)}] "
            f"F2[mean={_fmt_opt(f2.get('mean_bits_per_symbol'))} p95={_fmt_opt(f2.get('p95_bits_per_symbol'))}] "
            f"F3[{sched} any={_fmt_opt(f3.get('any_schedule_rate'), 2)} censored={f3.get('x_censored')}] "
            f"F4[mean={_fmt_opt(f4.get('mean_x'), 2)} max={f4.get('max_x')}] "
            f"blocked={cell.get('sprout_blocked_max_nodes')} wall={_fmt_opt(cell.get('wall_seconds'), 1)}s"
        )
        by_period = cell.get("x_db_by_period") or []
        if by_period:
            rows = " ".join(
                f"P={r.get('period')}:{r.get('recovered')}|{r.get('rotated_recovered')}/{r.get('runs')}"
                for r in by_period
            )
            lines.append(f"    X_DB plain|rotated/runs {rows}")


def _fmt_diff(diff: Any) -> str:
    if not diff:
        return "n/a"
    return (
        f"mean={_fmt_opt(diff.get('mean'))} med={_fmt_opt(diff.get('median'))} "
        f"worst={_fmt_opt(diff.get('worst'))}@{diff.get('worst_seed')}"
    )


def _fmt_nonzero(cliff: Any) -> str:
    if not isinstance(cliff, dict):
        return MISSING
    parts = [f"{k}={v:g}" for k, v in cliff.items() if v]
    return " ".join(parts) or "none"


def _fmt_dr71_cones(records: list[dict[str, Any]], cell: dict[str, Any]) -> list[str]:
    """Wrongful-refutation replays and completed judgements per arm and port (DR #71.1)."""
    keys = ("task", "width_bits", "regime")
    units = [r for r in records if all(r.get(k) == cell.get(k) for k in keys)]
    lines = []
    for key, arm in (("guided", "I"), ("random", "I-Rand")):
        ports: dict[int, dict[str, int]] = {}
        for unit in units:
            record = unit.get(key) or {}
            for port, refuted, corroborated in record.get("judgements") or []:
                row = ports.setdefault(port, {})
                row["refuted"] = row.get("refuted", 0) + refuted
                row["corroborated"] = row.get("corroborated", 0) + corroborated
            for cone in record.get("refuted_cones") or []:
                verdict = (cone.get("replay") or {}).get("wrongful")
                name = {True: "wrongful", False: "correct", None: "unscorable"}[verdict]
                row = ports.setdefault(cone.get("port"), {})
                row[name] = row.get(name, 0) + 1
        for port, row in sorted(ports.items()):
            counts = " ".join(
                f"{k}={row.get(k, 0)}"
                for k in ("refuted", "corroborated", "wrongful", "correct", "unscorable")
            )
            lines.append(f"    CONES {arm} port={port} {counts}")
    return lines


def _summarize_explore_m6_active(
    active: dict[str, Any], lines: list[str], task_filter: str | None
) -> None:
    """Per-cell active-arm table of an `explore-m6 --mode active` report (M6 plan §2.2(2))."""
    violations = active.get("hard_check_violations") or []
    lines.append(
        f"ACTIVE: exploratory, gates nothing; promotions={active.get('promotions')} "
        f"hard_check_violations={len(violations)}"
    )
    lines.extend(f"  VIOLATION {v}" for v in violations)
    for cell in active.get("cells") or []:
        label = f"{cell.get('task')}/k{cell.get('width_bits')}/{cell.get('regime')}"
        if task_filter and task_filter not in label:
            continue
        early = cell.get("early_actions") or []
        lines.append(
            f"  ACTIVE_CELL {label} N={cell.get('seeds')} eligible={cell.get('n_eligible')}/{cell.get('seeds')} "
            f"spurious_absent={cell.get('spurious_absent')} early_actions={len(early)}"
            f"{' NON-GATING' if cell.get('non_gating') else ''}"
        )
        for e in early:
            lines.append(
                f"    EARLY seed={e.get('seed')} arm={e.get('arm')} first_action={e.get('first_action_tick')} "
                f"twin_lock={e.get('twin_t_lock_trigger')}"
            )
        if "eligibility_changed" in cell:
            lines.append(
                f"    DR71 eligible_acted={cell.get('n_eligible_acted')} "
                f"eligibility_changed={cell.get('eligibility_changed')} rand_early={cell.get('rand_early_seeds')}"
            )
            for g in cell.get("g63b") or []:
                paired = g.get("paired") or {}
                med_i = (g.get("guided_latency") or {}).get("median")
                med_r = (g.get("random_latency") or {}).get("median")
                lines.append(
                    f"    G6.3b without_rand_early={g.get('without_rand_early')} n={paired.get('n')} "
                    f"latency_med[I={_fmt_opt(med_i, 1)} I-Rand={_fmt_opt(med_r, 1)}] "
                    f"causal[{_fmt_diff(paired.get('causal'))}]"
                )
        lines.extend(_fmt_dr71_cones(active.get("records") or [], cell))
        for a in cell.get("arms") or []:
            ticks = a.get("wake_ticks") or {}
            runs = a.get("runs")
            lines.append(
                f"    ARM {a.get('arm')} n={runs} sensitive={a.get('final_sensitive_to_a')}/{runs} | "
                f"recovered={a.get('true_mechanism_recovered')}/{runs} "
                f"regret={_fmt_opt(a.get('mean_causal_regret'))} l_causal={_fmt_opt(a.get('mean_l_eval_causal'))} | "
                f"wake={_fmt_opt(ticks.get('mean'), 0)}[{ticks.get('min')},{ticks.get('max')}] | "
                f"cliff: {_fmt_nonzero(a.get('cliff'))}"
            )
        for a in cell.get("active_arms") or []:
            lat = a.get("latency") or {}
            lines.append(
                f"    PROBE {a.get('arm')} refuted_units={a.get('target_refuted_units')}/{cell.get('seeds')} "
                f"target_refutations={a.get('target_refutations')} not_probed[no_lock={a.get('not_probed_no_lock')} "
                f"no_budget={a.get('not_probed_no_budget')} other={a.get('not_probed_other')}] "
                f"latency[obs={lat.get('observed')} cens={lat.get('censored')} med={_fmt_opt(lat.get('median'), 1)} "
                f"max={lat.get('max_observed')}]"
            )
            lines.append(
                f"      lost={a.get('refutation_cones_lost')} split_only={a.get('refutation_cones_lost_split')} "
                f"unbounded={a.get('refutation_span_unbounded')} actuation_failed={a.get('refutation_actuation_failed')} "
                f"budget_exhausted={a.get('action_query_budget_exhausted')} "
                f"cex[stored={a.get('counterexamples_stored')} rejected={a.get('counterexample_rejections')} "
                f"evicted={a.get('counterexample_buffer_evictions')}] "
                f"cons_err[mdl={a.get('max_flux_mdl_err', 0.0):.1e} energy={a.get('max_energy_flux_err', 0.0):.1e}]"
            )
            if "violations" in a:
                lines.append(
                    f"      violations={a.get('violations')} grew_while_waiting={a.get('grew_while_waiting')} "
                    f"removal[{_fmt_removal(a.get('removal_gate'))}]"
                )
            for p in a.get("ports") or []:
                bound = p.get("false_refutation_bound")
                bound_s = "n/a" if bound is None else f"{bound:.1e}"
                kind = "false_refutations" if cell.get("task") == "C3" else "refutations"
                lines.append(
                    f"      port={p.get('port')} {kind}={p.get('refutations')} units={p.get('units')} "
                    f"L_min={_fmt_opt(p.get('min_tested_bits'), 2)} bound={bound_s}"
                )
            for t in a.get("query_tests_started") or []:
                lines.append(
                    f"      port={t.get('port')} query_tests_started={t.get('tests')} units={t.get('units')}"
                )
        for name, rows in (("PAIRED", cell.get("paired")), ("VS_X", cell.get("versus_x"))):
            for row in rows or []:
                star = "*" if row.get("is_x_star") else ""
                lines.append(
                    f"    {name} I-{row.get('comparator')}{star} n={row.get('n')} "
                    f"causal[{_fmt_diff(row.get('causal'))}] passive[{_fmt_diff(row.get('passive'))}]"
                )


def _fmt_removal(rows: list[dict[str, Any]] | None) -> str:
    """Removal edits under the exclusion rule per site (DR #70.21); none judged is not a pass."""
    if not rows:
        return "not exercised"
    return "; ".join(
        f"{r.get('site')}: judged={r.get('judged')} remnants={r.get('remnants_removed')} "
        f"deferred={r.get('deferred_pending')} unpaid={r.get('removal_gate_unpaid')}"
        for r in rows
    )


def _summarize_promotion_safety(
    section: dict[str, Any], lines: list[str], task_filter: str | None
) -> None:
    """Consolidating units of `--promotion-safety` (DR #70.18), apart from the census arms."""
    lines.append("PROMOTION_SAFETY: consolidation on; gate_calls=0 means not exercised")
    for row in section.get("cells") or []:
        label = f"{row.get('task')}/k{row.get('width_bits')}/{row.get('regime')}"
        if task_filter and task_filter not in label:
            continue
        c = row.get("counts") or {}
        lines.append(
            f"  PROMO {label} {row.get('schedule')} {row.get('arm')} n={row.get('runs')} "
            f"recovered={row.get('true_mechanism_recovered')} committed={c.get('promotions_committed')} "
            f"accepted={c.get('promotion_evaluations_accepted')} evaluations={c.get('promotion_evaluations')} "
            f"gate[calls={c.get('gate_calls')} with_entry={c.get('gate_calls_with_entry')} "
            f"excluded={c.get('gate_rejected_excluded')} pending={c.get('gate_rejected_pending')} "
            f"unpaid={c.get('gate_rejected_unpaid')}] "
            f"budget_exhausted={c.get('consolidation_budget_exhausted')} violations={row.get('violations')} "
            f"grew_while_waiting={row.get('grew_while_waiting')} refutations={row.get('refutations')} "
            f"actuation_failed={row.get('refutation_actuation_failed')}"
        )
        if row.get("arm") == "I":
            lines.append(f"    removal[{_fmt_removal(row.get('removal_gate'))}]")


def _verify_m6_tails_line(gates: Any, max_failures: int) -> str:
    """Finiteness of ``gates[].cells[].tail_metrics`` only; text fields of a gate are not tail values."""
    bad: list[str] = []
    cells = values = missing_keys = 0
    for gate in gates or []:
        for cell in gate.get("cells") or []:
            cells += 1
            missing_keys += len(cell.get("missing_keys") or [])
            label = f"{gate.get('hypothesis_id')}:{cell.get('task')}"
            tails = cell.get("tail_metrics")
            if not isinstance(tails, dict) or not tails:
                bad.append(f"{label}.tail_metrics={tails!r}")
                continue
            values += len(tails)
            for key, val in tails.items():
                if isinstance(val, bool) or not isinstance(val, (int, float)) or not math.isfinite(val):
                    bad.append(f"{label}.{key}={val!r}")
    # A bad map is named even when no cell has a value; MISSING is for nothing to judge.
    if bad:
        return f"  TAILS: NON-FINITE/NULL ({len(bad)}): {', '.join(bad[:max_failures])}"
    if not values:
        return "  TAILS: MISSING"
    return f"  TAILS: ALL_FINITE ({cells} cells, {values} values, missing_keys={missing_keys})"


def _fmt_tail_value(value: Any) -> str:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return str(value)
    return f"{value:.4g}"


def _summarize_verify_m6(
    doc: dict[str, Any], lines: list[str], task_filter: str | None, max_failures: int
) -> None:
    """Gate and cell verdicts, controls, stop rule and bindings of a `verify-m6` report."""
    lines.append(
        f"VERIFY_M6: passed={doc.get('passed', MISSING)} seeds={doc.get('seed_offset')}+"
        f"{doc.get('banks', '?')}x{doc.get('seeds_per_bank', '?')} "
        f"stop_rule_triggered={doc.get('stop_rule_triggered', MISSING)} "
        f"failing_clean_seeds={len(doc.get('stop_rule_failures') or [])}"
    )
    failed = [str(c.get("id")) for c in doc.get("controls") or [] if not c.get("passed")]
    lines.append(f"  CONTROLS: {len(doc.get('controls') or [])} run, failed={failed}")
    for gate in doc.get("gates") or []:
        cells = gate.get("cells") or []
        counts: dict[str, int] = {}
        for cell in cells:
            verdict = cell.get("verdict") or "characterisation"
            counts[verdict] = counts.get(verdict, 0) + 1
        lines.append(f"  GATE {gate.get('hypothesis_id')}: {gate.get('verdict', MISSING)} cells={counts}")
        shown = [
            c
            for c in cells
            if (task_filter in str(c.get("task")) if task_filter else c.get("verdict") not in (None, "passed"))
        ]
        limit = len(shown) if task_filter else max_failures
        for cell in shown[:limit]:
            lines.append(
                f"    {cell.get('task')} [{cell.get('role') or 'exact'}] {cell.get('verdict') or '-'}: "
                f"fail={cell.get('failures')} missing={cell.get('missing_keys')}"
            )
            if task_filter:
                tails = cell.get("tail_metrics") or {}
                shown_tails = (
                    " ".join(f"{k}={_fmt_tail_value(v)}" for k, v in tails.items())
                    if isinstance(tails, dict)
                    else str(tails)
                )
                lines.append("      TAILS " + shown_tails)
                lines.extend(f"      NOTE {note}" for note in cell.get("notes") or [])
        if len(shown) > limit:
            lines.append(f"    ... {len(shown) - limit} more cells (use --task)")
    rows = doc.get("g62b")
    if rows is None:
        lines.append(f"  G6.2b: {MISSING}")
    else:
        lines.append("  G6.2b (reported, never gates):")
        for row in rows:
            if task_filter and task_filter not in str(row.get("task")):
                continue
            lines.append(
                f"    {row.get('task')}: {row.get('exercise', MISSING)} "
                f"completed_judgements={row.get('completed_judgements', MISSING)} "
                f"excluded_twin={row.get('excluded_twin', MISSING)} excluded_i={row.get('excluded_i', MISSING)}"
            )
    bindings = doc.get("bindings_requiring_disposition")
    if isinstance(bindings, dict):
        lines.append("  BINDINGS: " + (" ".join(f"{k}={v}" for k, v in sorted(bindings.items())) or "none"))
    else:
        lines.append(f"  BINDINGS: {MISSING}")


def _fmt_rustc(prov: Any) -> str:
    version = prov.get("rustc_version") if isinstance(prov, dict) else None
    return f"rustc={str(version).removeprefix('rustc ') if version else '?'}"


def summarize_artifact(
    path: Path,
    *,
    show_tails: bool = False,
    task_filter: str | None = None,
    failed_gates: bool = False,
    max_failures: int = 5,
) -> str:
    raw = path.read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    doc = json.loads(raw.decode("utf-8"))
    lines: list[str] = []
    lines.append(f"FILE: {path} ({len(raw):,} B) sha256={sha}")

    prov = doc.get("provenance") or doc.get("live_provenance") or doc.get("build_provenance") or {}
    if isinstance(prov, dict) and prov:
        commit = str(prov.get("git_commit_sha") or prov.get("source_commit") or "?")[:12]
        dirty = prov.get("git_dirty")
        src_dig = prov.get("source_tree_fnv1a128") or "?"
        lock_dig = prov.get("cargo_lock_fnv1a128") or "?"
        lines.append(
            f"PROVENANCE: commit={commit} git_dirty={dirty} src_fnv1a128={src_dig} lock_fnv1a128={lock_dig} {_fmt_rustc(prov)}"
        )

    if doc.get("suite") == "verify-m6":
        _summarize_verify_m6(doc, lines, task_filter, max_failures)
        if show_tails:
            lines.append(_verify_m6_tails_line(doc.get("gates"), max_failures))
        return "\n".join(lines)

    if doc.get("suite") == "explore-m6" and isinstance(doc.get("cells"), list):
        _summarize_explore_m6(doc, lines, task_filter)
        if isinstance(doc.get("active"), dict):
            _summarize_explore_m6_active(doc["active"], lines, task_filter)
            section = doc["active"].get("promotion_safety")
            if isinstance(section, dict):
                _summarize_promotion_safety(section, lines, task_filter)
        return "\n".join(lines)

    # Case 1: retained_baselines_*.json report
    if "suites" in doc and "golden_traces" in doc and isinstance(doc.get("suites"), dict):
        gt = doc.get("golden_traces") or {}
        gt_str = "SKIPPED" if gt.get("skipped") else ("PASS" if gt.get("passed") else "FAIL")
        errs = doc.get("errors") or []
        lines.append(
            f"BASELINES: passed={doc.get('passed')} tier={doc.get('tier')} "
            f"require_clean={doc.get('require_clean')} golden_traces={gt_str} errors={len(errs)}"
        )
        totals: dict[str, list[Any]] = {}
        for sname, sdoc in sorted(doc["suites"].items()):
            if not isinstance(sdoc, dict):
                continue
            cc = sdoc.get("cliff_counters")
            blk = _counter(cc, "sprout_blocked_max_nodes")
            bex = _counter(cc, "sprout_budget_exhausted")
            for key in ("sprout_blocked_max_nodes", "sprout_budget_exhausted", *(k for _, k in BOUND_COUNTERS)):
                totals.setdefault(key, []).append(_counter(cc, key))
            gates = sdoc.get("gates") or []
            g_pass = sum(1 for g in gates if isinstance(g, dict) and g.get("passed"))
            lines.append(
                f"  SUITE {sname}: passed={sdoc.get('passed')} excl={_counter(sdoc, 'excluded_cases')} "
                f"blocked_max_nodes={blk} budget_exhausted={bex} gates={g_pass}/{len(gates)} "
                f"{_fmt_bound_counters(cc)} {_fmt_rustc(sdoc.get('provenance'))}"
            )
            if failed_gates:
                for g in gates:
                    if isinstance(g, dict) and not g.get("passed"):
                        lines.append(f"    FAIL_GATE {sname}.{g.get('gate', '?')}: excl={_counter(g, 'excluded_cases')}")
                        _append_gate_failures(lines, g, task_filter=task_filter, max_failures=max_failures)
        if totals:
            lines.append(
                "  TOTALS: " + " ".join(f"{key}={_sum_counters(vals)}" for key, vals in totals.items())
            )
    elif isinstance(doc.get("summaries"), list) and doc["summaries"] and isinstance(doc["summaries"][0], dict) and "task_id" in doc["summaries"][0]:
        # Case 2b: M4c transfer/characterisation JSON report (`summaries` list)
        wall = doc.get("wall_clock_seconds")
        proj200 = doc.get("projected_200_seed_seconds")
        wall_s = f" wall={wall:.2f}s" if isinstance(wall, (int, float)) else ""
        proj_s = f" proj200={proj200 / 60.0:.2f}m" if isinstance(proj200, (int, float)) else ""
        mce = doc.get("max_conservation_err")
        mce_s = f"{mce:.2e}" if isinstance(mce, (int, float)) else str(_counter(doc, "max_conservation_err"))
        lines.append(
            f"M4C_CHAR: seeds={_counter(doc, 'seed_offset')}+{_counter(doc, 'seeds')}{wall_s}{proj_s} "
            f"excl={_counter(doc, 'total_excluded_cases')} cert_fail={_counter(doc, 'total_cert_failures')} "
            f"atomic_mm={_counter(doc, 'total_atomic_mismatches')} dag={_counter(doc, 'total_dag_violations')} "
            f"alias={_counter(doc, 'total_aliasing_violations')} max_cons_err={mce_s}"
        )
        matched = [
            s for s in doc["summaries"]
            if isinstance(s, dict)
            and (not task_filter or task_filter.lower() in str(s.get("task_id") or "").lower())
        ]
        for s in matched:
            lines.append(_fmt_m4c_task(s))
    elif isinstance(doc.get("rows"), list) and ("source_zero_yield_tasks" in doc or "total_sprout_blocked_max_nodes" in doc):
        # Case 2c: M4c source/Arm-A census JSON report (`rows` list)
        wall = doc.get("wall_clock_seconds")
        proj200 = doc.get("projected_200_seed_seconds")
        wall_s = f" wall={wall:.2f}s" if isinstance(wall, (int, float)) else ""
        proj_s = f" proj200={proj200 / 60.0:.2f}m" if isinstance(proj200, (int, float)) else ""
        zy = doc.get("source_zero_yield_tasks") or []
        lines.append(
            f"M4C_CENSUS: seeds={_counter(doc, 'seed_offset')}+{_counter(doc, 'seeds')}{wall_s}{proj_s} "
            f"blocked_max_nodes={_counter(doc, 'total_sprout_blocked_max_nodes')} zero_yield={len(zy)}"
        )
        for row in doc["rows"]:
            if not isinstance(row, dict):
                continue
            tid = str(row.get("task_id") or row.get("family") or "?")
            if task_filter and task_filter.lower() not in tid.lower():
                continue
            preview = " ".join(
                f"{k}={v:.4g}" if isinstance(v, float) else f"{k}={v}"
                for k, v in list(row.items())[:8]
                if k != "task_id" and not isinstance(v, (dict, list))
            )
            lines.append(f"  ROW {tid}: {preview}")
    elif "mode" in doc and "accounting_audit" in doc and "t_20_seconds" in doc:
        # Case 2d: M5 explore-m5 JSON report
        wall = doc.get("wall_clock_seconds")
        t20 = doc.get("t_20_seconds")
        wall_s = f" wall={wall:.2f}s" if isinstance(wall, (int, float)) else ""
        t20_s = f" t_20={t20:.2f}s" if isinstance(t20, (int, float)) else ""
        cc = doc.get("cliff_counters")
        blk = _counter(cc, "sprout_blocked_max_nodes")
        bex = _counter(cc, "sprout_budget_exhausted")
        mce = doc.get("max_conservation_err")
        mce_s = f"{mce:.2e}" if isinstance(mce, (int, float)) else str(mce)
        audit = doc.get("accounting_audit") or {}
        lines.append(
            f"EXPLORE_M5: mode={doc.get('mode')} seeds={doc.get('seed_offset')}+"
            f"{doc.get('banks', '?')}x{doc.get('seeds_per_bank', '?')}{wall_s}{t20_s} "
            f"digest_ok={doc.get('common_stream_digest_all_identical')} "
            f"max_tick_diff={doc.get('max_tick_diff')} max_cons_err={mce_s} "
            f"blocked_max_nodes={blk} budget_exhausted={bex} audit={audit.get('status', '?')}"
        )
        lines.append(f"BOUNDS: {_fmt_bound_counters(cc)}")
        if isinstance(doc.get("before_after"), dict):
            ba = doc["before_after"]
            wtl = ba.get("total_lock_wtl_preq_vs_legacy") or {}
            lines.append(
                f"  BEFORE_AFTER: cells={ba.get('cells')} preq_vs_legacy_wtl="
                f"{wtl.get('a_wins', 0)}/{wtl.get('ties', 0)}/{wtl.get('b_wins', 0)} "
                f"(both_never={wtl.get('both_never_locked', 0)})"
            )
            if task_filter:
                for row in ba.get("rows") or []:
                    if task_filter.lower() in str(row.get("task_id") or "").lower():
                        lines.append(
                            f"    BA {row.get('task_id')}: leg={row.get('legacy_lock_rate'):.2f}"
                            f"({row.get('legacy_median_t_lock')}) preq={row.get('prequential_lock_rate'):.2f}"
                            f"({row.get('prequential_median_t_lock')})"
                        )
        if isinstance(doc.get("w1_factorial"), dict):
            w1 = doc["w1_factorial"]
            cw = w1.get("clean_lock_wtl_native_vs_bitsliced") or {}
            nw = w1.get("noisy_lock_wtl_native_vs_bitsliced") or {}
            cm = w1.get("clean_mdl_wtl_native_vs_bitsliced") or {}
            nm = w1.get("noisy_mdl_wtl_native_vs_bitsliced") or {}
            lines.append(
                f"  W1_FACTORIAL: cells={w1.get('cells')} "
                f"clean_lock_wtl={cw.get('a_wins', 0)}/{cw.get('ties', 0)}/{cw.get('b_wins', 0)} "
                f"noisy_lock_wtl={nw.get('a_wins', 0)}/{nw.get('ties', 0)}/{nw.get('b_wins', 0)} "
                f"clean_mdl_wtl={cm.get('a_wins', 0)}/{cm.get('ties', 0)}/{cm.get('b_wins', 0)} "
                f"noisy_mdl_wtl={nm.get('a_wins', 0)}/{nm.get('ties', 0)}/{nm.get('b_wins', 0)}"
            )
            if task_filter:
                for row in w1.get("rows") or []:
                    if task_filter.lower() in str(row.get("task_id") or "").lower():
                        lines.append(
                            f"    W1 {row.get('task_id')}: nat={row.get('native_lock_rate'):.2f}"
                            f"({row.get('native_median_t_lock')}) bit={row.get('bitsliced_lock_rate'):.2f}"
                            f"({row.get('bitsliced_median_t_lock')}) "
                            f"mdl={row.get('native_mean_l_total_ext_bits'):.1f}vs{row.get('bitsliced_mean_l_total_ext_bits'):.1f}"
                        )
        if isinstance(doc.get("g53b_ablation"), dict):
            g53b = doc["g53b_ablation"]
            lw = g53b.get("total_lock_wtl_graded_vs_binary") or {}
            mw = g53b.get("total_mdl_wtl_graded_vs_binary") or {}
            lines.append(
                f"  G53B_ABLATION: cells={g53b.get('cells')} "
                f"lock_wtl={lw.get('a_wins', 0)}/{lw.get('ties', 0)}/{lw.get('b_wins', 0)} "
                f"mdl_wtl={mw.get('a_wins', 0)}/{mw.get('ties', 0)}/{mw.get('b_wins', 0)}"
            )
            if task_filter:
                for row in g53b.get("rows") or []:
                    if task_filter.lower() in str(row.get("task_id") or "").lower():
                        lines.append(
                            f"    G53B {row.get('task_id')}: gr={row.get('graded_lock_rate'):.2f}"
                            f"({row.get('graded_median_t_lock')}) bin={row.get('binary_lock_rate'):.2f}"
                            f"({row.get('binary_median_t_lock')})"
                        )
        if isinstance(doc.get("k8_audit"), dict):
            k8 = doc["k8_audit"]
            k8_cons = k8.get("max_learner_conservation_err")
            k8_cons_s = f"{k8_cons:.2e}" if isinstance(k8_cons, (int, float)) else str(k8_cons)
            lines.append(
                f"  K8_AUDIT: tasks={k8.get('tasks')} exact_det={k8.get('exact_all_deterministic')} "
                f"sampled_det={k8.get('sampled_all_deterministic')} cons_err={k8_cons_s} "
                f"probe_exact_err={k8.get('max_probe_exact_eqz_err'):.2e} "
                f"probe_sampled_err={k8.get('max_probe_sampled_eqz_err'):.2e} "
                f"exact_us={k8.get('total_exact_runtime_us')} sampled_us={k8.get('total_sampled_runtime_us')}"
            )
    else:
        # Case 2: verify_* / explore_* / census_* / pilot_* JSON artifact
        verdict = next(
            (
                f"{k}={doc[k]}"
                for k in ("overall_passed", "all_passed", "passed", "all_invariants_passed")
                if k in doc
            ),
            "verdict=n/a",
        )
        seed_info = ""
        if "seed_offset" in doc:
            seed_info = (
                f" seeds={doc.get('seed_offset')}+{doc.get('banks', '?')}x{doc.get('seeds_per_bank', '?')}"
            )
        excl = _counter(doc, "excluded_cases")
        cc = doc.get("cliff_counters") or doc.get("cliff_counters_total")
        blk = _counter(cc, "sprout_blocked_max_nodes", "guardrail_bound_runs_total", doc)
        bex = _counter(cc, "sprout_budget_exhausted")
        wall = doc.get("wall_clock_seconds") or doc.get("elapsed_seconds")
        wall_s = f" wall={wall:.2f}s" if isinstance(wall, (int, float)) else ""
        lines.append(
            f"SUMMARY: {verdict}{seed_info} excl={excl} blocked_max_nodes={blk} budget_exhausted={bex}{wall_s}"
        )
        lines.append(f"BOUNDS: {_fmt_bound_counters(cc)}")

        for g in doc.get("gates") or []:
            if not isinstance(g, dict):
                continue
            gname = str(g.get("gate") or "?")
            st = "PASS" if g.get("passed") else "FAIL"
            gexcl = _counter(g, "excluded_cases")
            if "passed_cases" in g and "total_cases" in g:
                cnt = f"{g['passed_cases']}/{g['total_cases']}"
            elif "pooled_metric_value" in g:
                pv = g["pooled_metric_value"]
                cnt = f"{g.get('pooled_metric_name', 'metric')}={pv:.4f}" if isinstance(pv, float) else str(pv)
            else:
                cnt = "-"
            strat = g.get("stratified") if isinstance(g.get("stratified"), dict) else None
            strat_s = ""
            if strat:
                c_s = _fmt_regime(strat.get("clean"))
                n_s = _fmt_regime(strat.get("noisy"))
                strat_s = f" | Clean[{c_s}] Noisy[{n_s}]"
            lines.append(f"  GATE {gname}: {st} ({cnt}, excl={gexcl}){strat_s}")
            if (failed_gates and not g.get("passed")) or task_filter:
                _append_gate_failures(lines, g, task_filter=task_filter, max_failures=max_failures)

        if isinstance(doc.get("paired_effect_audit"), dict):
            pea = doc["paired_effect_audit"]
            reg_parts: list[str] = []
            failed_hyps: list[str] = []
            for reg_key, reg_lbl in (("clean", "Clean"), ("noisy", "Noisy")):
                reg_doc = pea.get(reg_key)
                if not isinstance(reg_doc, dict):
                    continue
                sups = reg_doc.get("superiority") or []
                nis = reg_doc.get("non_inferiority") or []
                sup_p = sum(1 for r in sups if isinstance(r, dict) and r.get("passed"))
                ni_p = sum(1 for r in nis if isinstance(r, dict) and r.get("passed"))
                reg_parts.append(
                    f"{reg_lbl}[sup={sup_p}/{len(sups)} ni={ni_p}/{len(nis)} passed={reg_doc.get('passed')}]"
                )
                if failed_gates or task_filter:
                    for r in sups:
                        if isinstance(r, dict) and (
                            (not r.get("passed") and failed_gates)
                            or (task_filter and task_filter.lower() in str(r.get("hypothesis_id") or "").lower())
                        ):
                            failed_hyps.append(
                                f"    SUP {r.get('hypothesis_id')}: passed={r.get('passed')} "
                                f"w/t/l={r.get('wins')}/{r.get('ties')}/{r.get('losses')} "
                                f"p={r.get('sign_test_p_value'):.3e} hl_lcb={r.get('hl_lcb'):.3g}"
                            )
                    for r in nis:
                        if isinstance(r, dict) and (
                            (not r.get("passed") and failed_gates)
                            or (task_filter and task_filter.lower() in str(r.get("hypothesis_id") or "").lower())
                        ):
                            failed_hyps.append(
                                f"    NI {r.get('hypothesis_id')}: passed={r.get('passed')} "
                                f"fail={r.get('failures')}/{r.get('n_units')} cp_ub={r.get('cp_upper_bound'):.4f}"
                            )
            lines.append(
                f"PAIRED_EFFECT_AUDIT: passed={pea.get('passed')} " + " ".join(reg_parts)
            )
            for item in failed_hyps[:max_failures]:
                lines.append(item)

        if isinstance(doc.get("source_accounting_audit"), dict):
            saa = doc["source_accounting_audit"]
            lines.append(
                f"SOURCE_ACCOUNTING: status={saa.get('status')} cov={saa.get('coverage_complete')} "
                f"tel={saa.get('telemetry_complete')} stop={saa.get('stop')}"
            )

        if task_filter or failed_gates:
            if isinstance(doc.get("task_summaries"), list):
                matched_ts = [
                    s
                    for s in doc["task_summaries"]
                    if isinstance(s, dict)
                    and (
                        (task_filter and task_filter.lower() in str(s.get("task_id") or "").lower())
                        or (
                            not task_filter
                            and failed_gates
                            and (
                                s.get("g4c1_pass_count", s.get("seeds")) != s.get("seeds")
                                or s.get("g4c2_pass_count", s.get("seeds")) != s.get("seeds")
                                or s.get("arm_c_locked_count", s.get("seeds")) == 0
                            )
                        )
                    )
                ]
                for s in matched_ts:
                    lines.append(_fmt_m4c_task(s))
            if isinstance(doc.get("tasks"), list):
                matched_t = [
                    t
                    for t in doc["tasks"]
                    if isinstance(t, dict)
                    and (
                        (task_filter and task_filter.lower() in str(t.get("task_id") or "").lower())
                        or (
                            not task_filter
                            and failed_gates
                            and (
                                (isinstance(t.get("g4b3"), dict) and t["g4b3"].get("qualifying_h7_pass_episodes") == 0)
                                or (
                                    isinstance(t.get("g4b4"), dict)
                                    and isinstance(t["g4b4"].get("delta_ac_total_bits"), dict)
                                    and float(t["g4b4"]["delta_ac_total_bits"].get("mean", 0.0)) < 0.0
                                )
                            )
                        )
                    )
                ]
                for t in matched_t:
                    lines.append(_fmt_m4b_task(t))

    # Tail-metrics finiteness check across all discovered tail_metrics maps
    tail_maps = _collect_tail_maps(doc)
    if tail_maps:
        bad_tails: list[str] = []
        total_keys = 0
        for lbl, tmap in tail_maps:
            if not isinstance(tmap, dict) or not tmap:
                bad_tails.append(f"{lbl}.tail_metrics={tmap!r}")
                continue
            total_keys += len(tmap)
            bad_tails.extend(_check_tails_finite(tmap, lbl))
        if bad_tails:
            lines.append(f"TAIL_METRICS: NON-FINITE/NULL ({len(bad_tails)}): {', '.join(bad_tails[:5])}")
        else:
            lines.append(f"TAIL_METRICS: ALL_FINITE ({len(tail_maps)} map(s), {total_keys} top-level keys)")
        if show_tails:
            for lbl, tmap in tail_maps[:8]:
                preview = (
                    ", ".join(
                        f"{k}={v:.4g}" if isinstance(v, float) else f"{k}={v}"
                        for k, v in list(tmap.items())[:6]
                    )
                    if isinstance(tmap, dict)
                    else repr(tmap)
                )
                lines.append(f"  TAIL [{lbl}]: {preview}")

    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Inspect Arkhe verification and retained-baseline JSON artifacts deterministically."
    )
    parser.add_argument("paths", nargs="+", help="One or more JSON artifact files to summarize.")
    parser.add_argument("--tails", action="store_true", help="Print preview of Option D tail_metrics entries.")
    parser.add_argument("--failed-gates", action="store_true", help="Print detailed failure lists & failing task rows for failed gates.")
    parser.add_argument("--max-failures", type=int, default=5, help="Maximum sample failure lines per gate (default 5).")
    parser.add_argument("--task", help="Optional substring filter for per-task rows and gate failures across m3/m4b/m4c/transfer reports.")
    args = parser.parse_args(argv)

    exit_code = 0
    for idx, raw_p in enumerate(args.paths):
        p = Path(raw_p)
        if idx > 0:
            print("---")
        if not p.is_file():
            print(f"ERROR: file not found: {p}", file=sys.stderr)
            exit_code = 2
            continue
        try:
            print(
                summarize_artifact(
                    p,
                    show_tails=args.tails,
                    task_filter=args.task,
                    failed_gates=args.failed_gates,
                    max_failures=max(1, int(args.max_failures)),
                )
            )
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
            print(f"ERROR: failed to parse {p}: {exc}", file=sys.stderr)
            exit_code = 2
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
