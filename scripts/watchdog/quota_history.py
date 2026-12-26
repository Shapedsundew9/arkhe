"""Which Claude Code quota readings are live, and how the two windows relate. Shared by the live gate and the audit.

Every open session writes its status line to one shared record, and an idle session re-posts the figure it last saw.
In run 92cd0118 such a row made the live state read 24% used while the true figure was 71%.
"""

from __future__ import annotations

import statistics
from typing import Any

RESET_DRIFT_SECS = 600.0  # one window's `resets_at` may move by less than this
JITTER_PTS = 1.0  # a live reading may step back by one rounding point
RATIO_MIN_WEEKLY_PTS = 2.0  # below this, whole-point rounding decides a window's own ratio


def accept(mark: dict[str, float], row: dict[str, Any]) -> bool:
    """False for a re-posted reading; else True, with ``mark`` moved on to this row.

    A row is stale when its 5-hour window is older than, or its use below, one already seen. The weekly figure
    decides only in rows without a 5-hour window: it can fall by itself (73% to 0% on 2026-12-25). Such a row is
    also stale while the last seen 5-hour window still runs, because a live reading would then include it.
    """
    five, seven = row.get("five_hour") or {}, row.get("seven_day") or {}
    week, week_reset = float(seven.get("used") or 0), float(seven.get("resets_at") or 0)
    if five:
        used, at = float(five.get("used") or 0), float(five.get("resets_at") or 0)
        reset, high = mark.get("reset", 0.0), mark.get("high", 0.0)
        if at > reset + RESET_DRIFT_SECS:
            mark["reset"], high = at, used
        elif at < reset - RESET_DRIFT_SECS or used < high - JITTER_PTS:
            return False
        mark["high"] = max(high, used)
    elif seven and float(row.get("ts") or 0) < mark.get("reset", 0.0):
        return False
    elif seven and week_reset <= mark.get("week_reset", 0.0) + RESET_DRIFT_SECS and week < mark.get("week", 0.0) - JITTER_PTS:
        return False
    if seven:
        mark["week"], mark["week_reset"] = week, week_reset
    return True


def live_rows(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The readings in time order, without those an idle session re-posted."""
    mark: dict[str, float] = {}
    return [r for r in sorted(rows, key=lambda r: float(r.get("ts") or 0)) if accept(mark, r)]


def weekly_ratio(rows: list[dict[str, Any]]) -> dict[str, float] | None:
    """5-hour points per weekly point: pooled over every window, and the spread of windows with enough weekly use."""
    windows: dict[int, list[tuple[float, float, float]]] = {}
    for r in live_rows(rows):
        five, seven = r.get("five_hour"), r.get("seven_day")
        if five and seven:
            key = round(float(five.get("resets_at") or 0) / RESET_DRIFT_SECS)
            windows.setdefault(key, []).append(
                (float(five["used"]), float(seven["used"]), float(seven.get("resets_at") or 0)))
    total_five = total_week = 0.0
    ratios = []
    for seen in windows.values():
        d_five, d_week = seen[-1][0] - seen[0][0], seen[-1][1] - seen[0][1]
        if d_five <= 0 or d_week < 0 or abs(seen[-1][2] - seen[0][2]) > RESET_DRIFT_SECS:
            continue
        total_five, total_week = total_five + d_five, total_week + d_week
        if d_week >= RATIO_MIN_WEEKLY_PTS:
            ratios.append(d_five / d_week)
    if not ratios:
        return None
    return {"windows": len(ratios), "pooled": round(total_five / total_week, 2), "median": round(statistics.median(ratios), 2),
            "min": round(min(ratios), 2), "max": round(max(ratios), 2)}
