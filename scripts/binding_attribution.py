#!/usr/bin/env python3
"""Rule 5 attribution of binding counters from `--binding-trace` JSONL (DR #58, M4c+).

Aggregates per suite x gate x task x outcome: case count, cases where each counter bound (> 0),
and counter totals. Answers whether bindings concentrate on solved cases / unsolvable controls
(disposition (a) evidence) or on failed target cases (disposition (b) evidence).

Usage: binding_attribution.py TRACE.jsonl [TRACE.jsonl ...] [--by task|gate] [--json OUT]
"""

from __future__ import annotations

import argparse
import json
from collections import defaultdict
from pathlib import Path

COUNTERS = (
    "sprout_blocked_max_nodes",
    "replay_budget_exhausted",
    "eval_cap_exhausted",
    "episode_envelope_exhausted",
    "surgery_cap_exhausted",
    "candidate_list_truncated",
    "lag_horizon_bound",
    "ring_period_bound",
    "max_nodes_block_masked",
    "lock_guard_short_buffer",
    "lock_blocked_by_growth_guard",
)
SHORT = {
    "sprout_blocked_max_nodes": "maxN",
    "replay_budget_exhausted": "replay",
    "eval_cap_exhausted": "evalcap",
    "episode_envelope_exhausted": "envel",
    "surgery_cap_exhausted": "surg",
    "candidate_list_truncated": "cand",
    "lag_horizon_bound": "lag",
    "ring_period_bound": "ring",
    "max_nodes_block_masked": "masked",
    "lock_guard_short_buffer": "shortbf",
    "lock_blocked_by_growth_guard": "guard",
}


def load(paths: list[Path]) -> list[dict]:
    recs = []
    for p in paths:
        with p.open(encoding="utf-8") as fh:
            recs.extend(json.loads(line) for line in fh if line.strip())
    return recs


def aggregate(recs: list[dict], by: str) -> dict:
    agg: dict = defaultdict(lambda: {"cases": 0, "bound": defaultdict(int), "total": defaultdict(int)})
    for r in recs:
        key_task = r["task"] if by == "task" else r["gate"]
        key = (r["suite"], r["gate"], key_task, r["outcome"])
        a = agg[key]
        a["cases"] += 1
        for c in COUNTERS:
            v = r["counters"].get(c, 0) or 0
            if v:
                a["bound"][c] += 1
                a["total"][c] += v
    return agg


def summary_by_outcome(recs: list[dict]) -> dict:
    """Per suite x outcome: fraction of cases with each counter bound."""
    out: dict = defaultdict(lambda: {"cases": 0, "bound": defaultdict(int)})
    for r in recs:
        o = out[(r["suite"], r["outcome"])]
        o["cases"] += 1
        for c in COUNTERS:
            if r["counters"].get(c, 0):
                o["bound"][c] += 1
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("traces", nargs="+", type=Path)
    ap.add_argument("--by", choices=("task", "gate"), default="gate")
    ap.add_argument("--json", type=Path)
    args = ap.parse_args()
    recs = load(args.traces)

    print("## Bound-case fraction by suite x outcome (cases with counter > 0 / cases)")
    hdr = "suite      outcome   cases " + " ".join(f"{SHORT[c]:>7}" for c in COUNTERS)
    print(hdr)
    so = summary_by_outcome(recs)
    for (suite, outcome), o in sorted(so.items()):
        n = o["cases"]
        print(
            f"{suite:10} {outcome:8} {n:6} "
            + " ".join(f"{o['bound'][c] / n:7.2f}" for c in COUNTERS)
        )

    print(f"\n## Bound-case counts by suite x gate x {args.by} x outcome")
    print("suite      gate     outcome cases  " + " ".join(f"{SHORT[c]:>7}" for c in COUNTERS) + "  key")
    agg = aggregate(recs, args.by)
    for (suite, gate, key, outcome), a in sorted(agg.items()):
        if not any(a["bound"].values()) and outcome == "pass":
            continue
        print(
            f"{suite:10} {gate:8} {outcome:7} {a['cases']:5}  "
            + " ".join(f"{a['bound'][c]:7}" for c in COUNTERS)
            + f"  {key}"
        )
    if args.json:
        args.json.write_text(
            json.dumps(
                {
                    "|".join(k): {"cases": v["cases"], "bound": dict(v["bound"]), "total": dict(v["total"])}
                    for k, v in agg.items()
                },
                indent=1,
                sort_keys=True,
            ),
            encoding="utf-8",
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
