"""Quota evidence for the Claude Code adapter: live status-line readings, points used, and quota pauses.

Rows that an idle session re-posted are dropped by the live gate's own rule (``watchdog/quota_history.py``). In runs
fd5065d9, 7a27fa7a and 92cd0118 they made the report read 52%→51% for 28 points used.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

from swarm_audit.common import load_jsonl
from watchdog import claude_calibration
from watchdog.claude_coord import load_json
from watchdog.config import parse_iso_utc
from watchdog.quota_history import JITTER_PTS, RESET_DRIFT_SECS, live_rows

WINDOWS = ("five_hour", "seven_day")
RESUME_MARGIN_SECS = 180.0  # the watchdog's margin after a reset
QUOTA_WAIT_RE = re.compile(r"claude_watchdog\.py\s+quota\b[^\n;&|]*--wait\b")
PAUSE_RE = re.compile(r"QUOTA_PAUSE\b[^\n]*\bresume_at=(\S+)")


def points_used(rows: list[dict[str, Any]], window: str) -> tuple[float, bool]:
    """(points used over ``rows``, whether a reset fell inside). Use after a window's last reading is unseen."""
    total, high, reset, crossed = 0.0, None, 0.0, False
    for r in rows:
        w = r.get(window) or {}
        if w.get("used") is None:
            continue
        used, at = float(w["used"]), float(w.get("resets_at") or 0)
        if high is None:
            high = used
        elif abs(at - reset) > RESET_DRIFT_SECS or used < high - JITTER_PTS:
            total, high, crossed = total + used, used, True
        else:
            total, high = total + max(0.0, used - high), max(high, used)
        reset = at
    return total, crossed


def quota_window(qdir: Path, start: float, end: float) -> dict[str, Any] | None:
    """Live readings bracketing the run: the last one at or before start, the first at or after end.

    Readings refresh only when the main session gets a response, so long subagent waits leave the
    coordinator quota-blind; ``max_gap_secs`` reports the longest blind stretch inside the run.
    """
    rows = load_jsonl(qdir / "quota_history.jsonl")
    live = live_rows(rows)
    before = [r for r in live if float(r.get("ts") or 0) <= start + 60]
    after = [r for r in live if float(r.get("ts") or 0) >= end]
    if not before or not after:
        return None
    first, last = float(before[-1]["ts"]), float(after[0]["ts"])
    inside = [r for r in live if first <= float(r.get("ts") or 0) <= last]
    stamps = [float(r["ts"]) for r in inside]
    out: dict[str, Any] = {
        "first_ts": first, "last_ts": last, "samples": len(inside),
        "stale_dropped": sum(1 for r in rows if first <= float(r.get("ts") or 0) <= last) - len(inside),
        "max_gap_secs": max((b - a for a, b in zip(stamps, stamps[1:])), default=0.0)}
    for win in WINDOWS:
        seen = [r[win] for r in inside if (r.get(win) or {}).get("used") is not None]
        if len(seen) > 1:
            delta, crossed = points_used(inside, win)
            out[win] = {"start_used": seen[0]["used"], "end_used": seen[-1]["used"], "delta": delta,
                        "reset_crossed": crossed}
    return out


def quota_rates(qdir: Path | None) -> tuple[dict[str, float], list[str]]:
    """(points per Mwtok by family, families whose rate is calibrated), as the live quota gate prices them."""
    state = load_json(qdir / "state.json") if qdir else {}
    priors, rates = claude_calibration.effective_rates({}), claude_calibration.effective_rates(state)
    return rates, sorted(f for f, v in rates.items() if priors.get(f) != v)


def quota_pauses(events: list[dict[str, Any]], qdir: Path | None) -> list[tuple[float, float]]:
    """Spans the coordinator had to wait for a 5-hour reset: from the verdict or timer to its resume time.

    A later dispatch ends the pause, because the coordinator was then free to work.
    """
    live = live_rows(load_jsonl(qdir / "quota_history.jsonl")) if qdir else []
    dispatches = [e["ts"] for e in events if e["name"] in ("Agent", "Task") and e["ts"] and not e["error"]]
    out: list[tuple[float, float]] = []
    for e in events:
        if e["name"] != "Bash" or not e["ts"]:
            continue
        until = None
        if QUOTA_WAIT_RE.search(str(e["input"].get("command") or "")):
            resets = [float(r["five_hour"].get("resets_at") or 0) for r in live
                      if r.get("five_hour") and float(r["ts"]) <= e["ts"]]
            until = resets[-1] + RESUME_MARGIN_SECS if resets else None
        elif m := PAUSE_RE.search(e["text"]):
            at = parse_iso_utc(m.group(1))
            until = at.timestamp() if at else None
        if until is None:
            continue
        until = min([until, *[d for d in dispatches if d > e["ts"]]])
        if until > e["ts"]:
            out.append((e["ts"], until))
    return out
