#!/usr/bin/env python3
"""Rule 5 variant-vs-baseline comparison for `--binding-trace` triage (DR #58, M4c+).

1. Per-case outcome flips from binding traces (keyed by suite, gate, task, seed, arm).
2. Gate-level pass/rate deltas and every changed numeric metric leaf whose path mentions a
   rate / KT / bits / gap / advantage / compression / tax quantity (yardstick and H4 proxies).

Usage: binding_compare.py BASE_PREFIX VARIANT_PREFIX   (e.g. target/triage/base_m4c target/triage/var_m4c)
"""

from __future__ import annotations

import json
import math
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

KEYS = re.compile(r"rate|kt|bits|gap|advantage|compression|tax|regret|l_epistemic|mdl", re.I)
SKIP = re.compile(r"cliff_counters|lower_bound|chi_squared|p_value|std_dev|provenance|fwer", re.I)


def load_trace(p: Path) -> dict:
    out = {}
    for line in p.read_text(encoding="utf-8").splitlines():
        if line.strip():
            r = json.loads(line)
            out[(r["gate"], r["task"], r["seed"], r["arm"])] = r
    return out


def leaves(obj, path=""):
    if isinstance(obj, dict):
        for k, v in obj.items():
            yield from leaves(v, f"{path}.{k}" if path else k)
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            tag = v.get("gate") if isinstance(v, dict) and "gate" in v else str(i)
            yield from leaves(v, f"{path}[{tag}]")
    elif isinstance(obj, (int, float)) and not isinstance(obj, bool):
        yield path, float(obj)
    elif isinstance(obj, bool):
        yield path, obj


def mcnemar_exact_p(b: int, c: int) -> float:
    n = b + c
    if n == 0:
        return 1.0
    k = min(b, c)
    return min(1.0, 2.0 * sum(math.comb(n, i) for i in range(k + 1)) / (1 << n))


def stratum_counts(report: dict) -> dict[tuple[str, str], int]:
    counts: dict[tuple[str, str], int] = {}
    for g in report.get("gates", []):
        gate = g.get("gate", "")
        st = g.get("stratified") or {}
        for regime in ("clean", "noisy"):
            part = st.get(regime) or {}
            tasks = part.get("tasks") or []
            if tasks:
                counts[(gate, regime)] = len(tasks)
    return counts


def main() -> int:
    base, var = Path(sys.argv[1]), Path(sys.argv[2])
    bt, vt = load_trace(base.with_suffix(".jsonl")), load_trace(var.with_suffix(".jsonl"))
    rb = json.loads(base.with_suffix(".json").read_text(encoding="utf-8"))
    rv = json.loads(var.with_suffix(".json").read_text(encoding="utf-8"))
    m_map = stratum_counts(rb)

    flips: Counter = Counter()
    task_pairs: dict = defaultdict(lambda: [0, 0])  # [fail->pass (b), pass->fail (c)]
    task_regime: dict = {}
    examples: dict = {}
    for k in bt.keys() & vt.keys():
        a, b = bt[k]["outcome"], vt[k]["outcome"]
        if a != b:
            flips[(k[0], a, b)] += 1
            examples.setdefault((k[0], a, b), []).append(f"{k[1]}:seed={k[2]}")
            tk = (k[0], k[1])
            task_regime[tk] = str(bt[k].get("regime", "")).lower()
            if a == "fail" and b == "pass":
                task_pairs[tk][0] += 1
            elif a == "pass" and b == "fail":
                task_pairs[tk][1] += 1
    print(f"# {var.name} vs {base.name}: {len(bt)} vs {len(vt)} cases, {len(bt.keys() & vt.keys())} matched")
    print("## Outcome flips (gate, base->variant): count  [examples]")
    for (g, a, b), n in sorted(flips.items()):
        print(f"  {g:8} {a}->{b}: {n}  {examples[(g, a, b)][:4]}")
    if not flips:
        print("  none")

    print("## Per-task exact two-sided McNemar test (alpha = 0.01 / M_stratum)")
    sig_count = 0
    for (gate, task), (b_cnt, c_cnt) in sorted(task_pairs.items()):
        reg = task_regime.get((gate, task), "")
        m_strat = m_map.get((gate, reg)) or max(
            1, m_map.get((gate, "clean"), 0) + m_map.get((gate, "noisy"), 0)
        )
        alpha = 0.01 / m_strat
        pval = mcnemar_exact_p(b_cnt, c_cnt)
        sig = "SIGNIFICANT" if pval <= alpha else "ns"
        if pval <= alpha:
            sig_count += 1
        print(
            f"  {gate:8} b(f->p)={b_cnt:3} c(p->f)={c_cnt:3} p={pval:.4g} "
            f"alpha={alpha:.4g} (M={m_strat}) [{sig}] {task}"
        )
    if not task_pairs:
        print("  no discordant pairs")
    elif sig_count == 0:
        print("  summary: 0 significant task shifts")

    lb, lv = dict(leaves(rb)), dict(leaves(rv))
    print("## Changed gate verdicts / metric leaves")
    n = 0
    for p in sorted(lb.keys() & lv.keys()):
        if SKIP.search(p):
            continue
        a, b = lb[p], lv[p]
        if isinstance(a, bool) or isinstance(b, bool):
            if a != b and p.endswith("passed"):
                print(f"  VERDICT {p}: {a} -> {b}")
            continue
        if KEYS.search(p.split(".")[-1]) and a != b:
            n += 1
            if n <= 60:
                print(f"  {p}: {a:.6g} -> {b:.6g} ({b - a:+.4g})")
    if n > 60:
        print(f"  ... {n - 60} more changed metric leaves")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
