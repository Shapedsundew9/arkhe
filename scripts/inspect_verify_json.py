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


def summarize_artifact(path: Path, *, show_tails: bool = False) -> str:
    raw = path.read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    doc = json.loads(raw.decode("utf-8"))
    lines: list[str] = []
    lines.append(f"FILE: {path} ({len(raw):,} B) sha256={sha}")

    prov = doc.get("provenance") or doc.get("live_provenance") or doc.get("build_provenance") or {}
    if isinstance(prov, dict) and prov:
        commit = str(prov.get("git_commit_sha") or "?")[:12]
        dirty = prov.get("git_dirty")
        src_dig = prov.get("source_tree_fnv1a128") or "?"
        lock_dig = prov.get("cargo_lock_fnv1a128") or "?"
        lines.append(
            f"PROVENANCE: commit={commit} git_dirty={dirty} src_fnv1a128={src_dig} lock_fnv1a128={lock_dig}"
        )

    # Case 1: retained_baselines_*.json report
    if "suites" in doc and "golden_traces" in doc and isinstance(doc.get("suites"), dict):
        gt = doc.get("golden_traces") or {}
        gt_str = "SKIPPED" if gt.get("skipped") else ("PASS" if gt.get("passed") else "FAIL")
        errs = doc.get("errors") or []
        lines.append(
            f"BASELINES: passed={doc.get('passed')} tier={doc.get('tier')} "
            f"require_clean={doc.get('require_clean')} golden_traces={gt_str} errors={len(errs)}"
        )
        for sname, sdoc in sorted(doc["suites"].items()):
            if not isinstance(sdoc, dict):
                continue
            cc = sdoc.get("cliff_counters") or {}
            blk = cc.get("sprout_blocked_max_nodes", 0)
            bex = cc.get("sprout_budget_exhausted", 0)
            gates = sdoc.get("gates") or []
            g_pass = sum(1 for g in gates if isinstance(g, dict) and g.get("passed"))
            lines.append(
                f"  SUITE {sname}: passed={sdoc.get('passed')} excl={sdoc.get('excluded_cases', 0)} "
                f"blocked_max_nodes={blk} budget_exhausted={bex} gates={g_pass}/{len(gates)}"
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
        excl = doc.get("excluded_cases", 0)
        cc = doc.get("cliff_counters") or doc.get("cliff_counters_total") or {}
        blk = cc.get("sprout_blocked_max_nodes", doc.get("guardrail_bound_runs_total", 0))
        bex = cc.get("sprout_budget_exhausted", 0)
        wall = doc.get("wall_clock_seconds") or doc.get("elapsed_seconds")
        wall_s = f" wall={wall:.2f}s" if isinstance(wall, (int, float)) else ""
        lines.append(
            f"SUMMARY: {verdict}{seed_info} excl={excl} blocked_max_nodes={blk} budget_exhausted={bex}{wall_s}"
        )

        for g in doc.get("gates") or []:
            if not isinstance(g, dict):
                continue
            gname = str(g.get("gate") or "?")
            st = "PASS" if g.get("passed") else "FAIL"
            gexcl = g.get("excluded_cases", 0)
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
            print(summarize_artifact(p, show_tails=args.tails))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
            print(f"ERROR: failed to parse {p}: {exc}", file=sys.stderr)
            exit_code = 2
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
