#!/usr/bin/env python3
"""R-G4 variant-vs-baseline comparison (DR #58).

1. Per-case outcome flips from binding traces (keyed by suite, gate, task, seed, arm).
2. Gate-level pass/rate deltas and every changed numeric metric leaf whose path mentions a
   rate / KT / bits / gap / advantage / compression / tax quantity (yardstick and H4 proxies).

Usage: rg4_compare.py BASE_PREFIX VARIANT_PREFIX   (e.g. target/rg4/base_m3 target/rg4/cap24_m3)
"""

from __future__ import annotations

import json
import re
import sys
from collections import Counter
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


def main() -> int:
    base, var = Path(sys.argv[1]), Path(sys.argv[2])
    bt, vt = load_trace(base.with_suffix(".jsonl")), load_trace(var.with_suffix(".jsonl"))
    flips: Counter = Counter()
    examples: dict = {}
    for k in bt.keys() & vt.keys():
        a, b = bt[k]["outcome"], vt[k]["outcome"]
        if a != b:
            flips[(k[0], a, b)] += 1
            examples.setdefault((k[0], a, b), []).append(f"{k[1]}:seed={k[2]}")
    print(f"# {var.name} vs {base.name}: {len(bt)} vs {len(vt)} cases, {len(bt.keys() & vt.keys())} matched")
    print("## Outcome flips (gate, base->variant): count  [examples]")
    for (g, a, b), n in sorted(flips.items()):
        print(f"  {g:8} {a}->{b}: {n}  {examples[(g, a, b)][:4]}")
    if not flips:
        print("  none")
    rb = json.loads(base.with_suffix(".json").read_text(encoding="utf-8"))
    rv = json.loads(var.with_suffix(".json").read_text(encoding="utf-8"))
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
