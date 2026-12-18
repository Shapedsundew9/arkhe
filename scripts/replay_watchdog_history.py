#!/usr/bin/env python3
"""Deterministic zero-token historical replay of scripts/swarm_watchdog.py across local swarms.

Replays every swarm transcript under ``--brain-dir`` incrementally in chronological batches
using real row timestamps to catch crashes, quota-parsing regressions, and false positives
across short and long sessions alike.

Usage:
  python3 scripts/replay_watchdog_history.py --all
  python3 scripts/replay_watchdog_history.py --swarm-id <id> [--json]
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
import time
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import swarm_watchdog as sw  # noqa: E402
from swarm_common import DEFAULT_BRAIN_DIR, DEFAULT_REPO_DIR, resolve_swarm_id  # noqa: E402


def _alert_tag(alert: str) -> str:
    if alert.startswith("[") and "]" in alert:
        return alert[1 : alert.index("]")]
    return "OTHER"


def replay_swarm(
    brain_dir: Path,
    swarm_id: str,
    repo_dir: Path,
    *,
    ticks: int = 40,
    ignore_tags: set[str] | None = None,
) -> dict[str, Any]:
    """Incrementally replay one swarm's transcripts and board through ``swarm_watchdog.inspect_once``."""
    ignored = ignore_tags if ignore_tags is not None else {"W11_PREFLIGHT"}
    t0 = time.monotonic()
    swarm_dir = brain_dir / swarm_id / ".system_generated" / "swarm"
    members_path = swarm_dir / "members.json"
    board_path = swarm_dir / "board.jsonl"
    msg_dir = brain_dir / swarm_id / ".system_generated" / "messages"

    doc = json.loads(members_path.read_text(encoding="utf-8"))
    members = doc.get("members") or {}
    board_rows = (
        [
            json.loads(line)
            for line in board_path.read_text(encoding="utf-8", errors="replace").splitlines()
            if line.strip()
        ]
        if board_path.is_file()
        else []
    )

    with tempfile.TemporaryDirectory() as td:
        tmp = Path(td)
        sim_brain = tmp / "brain"
        sim_sw = sim_brain / swarm_id / ".system_generated" / "swarm"
        sim_sw.mkdir(parents=True)
        sim_msgs = sim_brain / swarm_id / ".system_generated" / "messages"
        if msg_dir.is_dir():
            sim_msgs.symlink_to(msg_dir)

        sim_members: dict[str, dict[str, Any]] = {}
        events: list[tuple[str, str, dict[str, Any]]] = []
        for name, info in members.items():
            cid = str(info.get("conversation_id") or "")
            if not cid:
                continue
            m = dict(info)
            m["killed"] = False
            m["phase"] = "RUNNING"
            sim_members[name] = m
            src_logs = brain_dir / cid / ".system_generated" / "logs"
            tp = src_logs / "transcript.jsonl"
            if not tp.is_file():
                continue
            dst_logs = sim_brain / cid / ".system_generated" / "logs"
            dst_logs.mkdir(parents=True, exist_ok=True)
            full_p = src_logs / "transcript_full.jsonl"
            if full_p.is_file():
                (dst_logs / "transcript_full.jsonl").symlink_to(full_p)
            for line in tp.read_text(encoding="utf-8", errors="replace").splitlines():
                if not line.strip():
                    continue
                try:
                    row = json.loads(line)
                except json.JSONDecodeError:
                    continue
                events.append((str(row.get("created_at") or ""), cid, row))

        events.sort(key=lambda item: item[0])
        (sim_sw / "members.json").write_text(json.dumps({"members": sim_members}), encoding="utf-8")
        (sim_sw / "board.jsonl").write_text(
            "\n".join(json.dumps(r) for r in board_rows) + ("\n" if board_rows else ""),
            encoding="utf-8",
        )

        state = sw.init_state_dict({})
        tag_counts: Counter[str] = Counter()
        emitted: list[str] = []
        chunk = max(15, len(events) // max(1, ticks)) if events else 15

        if not events:
            cfg = sw.WatchdogConfig(
                brain_dir=sim_brain,
                repo_dir=repo_dir,
                swarm_id=swarm_id,
                state_file=tmp / "state.json",
            )
            res = sw.inspect_once(cfg, state, procs_override=[], diff_files_override=[])
            for alert in res.alerts:
                tag = _alert_tag(alert)
                if tag not in ignored:
                    tag_counts[tag] += 1
                    emitted.append(alert)
        else:
            for start in range(0, len(events), chunk):
                batch = events[start : start + chunk]
                last_dt: datetime | None = None
                for ts, cid, row in batch:
                    tp = sim_brain / cid / ".system_generated" / "logs" / "transcript.jsonl"
                    with tp.open("a", encoding="utf-8") as fh:
                        fh.write(json.dumps(row) + "\n")
                    dt = sw.parse_iso_utc(ts)
                    if dt:
                        last_dt = dt
                cfg = sw.WatchdogConfig(
                    brain_dir=sim_brain,
                    repo_dir=repo_dir,
                    swarm_id=swarm_id,
                    state_file=tmp / "state.json",
                    now_override=last_dt or datetime.now(timezone.utc),
                )
                res = sw.inspect_once(cfg, state, procs_override=[], diff_files_override=[])
                for alert in res.alerts:
                    tag = _alert_tag(alert)
                    if tag not in ignored:
                        tag_counts[tag] += 1
                        emitted.append(alert)

    return {
        "swarm_id": swarm_id,
        "title": str(doc.get("title") or "(untitled)"),
        "members": len(sim_members),
        "events": len(events),
        "elapsed_s": round(time.monotonic() - t0, 2),
        "alert_counts": dict(sorted(tag_counts.items())),
        "sample_alerts": emitted[:20],
        "error": None,
    }


def discover_swarms(brain_dir: Path) -> list[str]:
    return sorted(mp.parents[2].name for mp in brain_dir.glob("*/.system_generated/swarm/members.json"))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    parser.add_argument("--repo-dir", type=Path, default=DEFAULT_REPO_DIR)
    parser.add_argument("--all", action="store_true", help="Replay all swarm sessions under --brain-dir (default when --swarm-id omitted).")
    parser.add_argument("--swarm-id", action="append", help="Specific swarm ID(s) to replay.")
    parser.add_argument("--ticks", type=int, default=40, help="Approximate polling batches per swarm (default 40).")
    parser.add_argument("--json", action="store_true", help="Emit machine-readable JSON report.")
    args = parser.parse_args(argv)

    targets = (
        [resolve_swarm_id(args.brain_dir, sid, require_members=True) for sid in args.swarm_id]
        if args.swarm_id
        else discover_swarms(args.brain_dir)
    )
    if not targets:
        print("NO_SWARMS_FOUND")
        return 0

    t0 = time.monotonic()
    results: list[dict[str, Any]] = []
    exceptions = 0
    for sid in targets:
        try:
            results.append(replay_swarm(args.brain_dir, sid, args.repo_dir, ticks=args.ticks))
        except Exception as exc:  # noqa: BLE001
            exceptions += 1
            results.append({"swarm_id": sid, "error": repr(exc), "alert_counts": {}})

    total_elapsed = round(time.monotonic() - t0, 2)
    if args.json:
        print(
            json.dumps(
                {"swarms": results, "total_swarms": len(results), "exceptions": exceptions, "elapsed_s": total_elapsed},
                indent=2,
                sort_keys=True,
            )
        )
        return 1 if exceptions else 0

    print(f"{'SWARM':<10} {'MEM':>3} {'EVTS':>5} {'SECS':>5} | TOP ALERTS")
    print("-" * 100)
    grand: Counter[str] = Counter()
    for r in results:
        if r.get("error"):
            print(f"{r['swarm_id'][:8]:<10} ERROR: {r['error']}")
            continue
        counts = Counter(r["alert_counts"])
        grand.update(counts)
        top = ", ".join(f"{k}:{v}" for k, v in counts.most_common(7)) or "(none)"
        print(f"{r['swarm_id'][:8]:<10} {r['members']:>3} {r['events']:>5} {r['elapsed_s']:>5.2f} | {top}")
    print(f"\nReplayed {len(results)} swarm(s) in {total_elapsed:.2f}s | exceptions={exceptions}")
    print("Corpus totals: " + ", ".join(f"{k}:{v}" for k, v in grand.most_common(12)))
    return 1 if exceptions else 0


if __name__ == "__main__":
    raise SystemExit(main())
