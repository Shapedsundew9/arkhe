"""``claude_watchdog.py quota --wait``: a background timer that wakes a paused coordinator (run fd5065d9).

A quota pause used to end the run until the User came back: the window reset at 12:50Z and nothing moved for two
hours. The timer's exit is a task notification, so the same session carries on by itself.
"""

from __future__ import annotations

import os
import time
from collections.abc import Callable
from typing import Any

POLL_SECS = 60.0
MARGIN_SECS = 180.0  # the same clock-skew margin as `resume_at`
WAITING = ("QUOTA_PAUSE", "QUOTA_SPAWN_FREEZE")


def _reset_at(status: dict[str, Any], now: float) -> float | None:
    """The next 5-hour reset. Weekly waits are the User's decision, so a 7-day reset never counts."""
    reset = (status.get("windows", {}).get("five_hour") or {}).get("resets_at")
    return float(reset) + MARGIN_SECS if reset and float(reset) + MARGIN_SECS > now else None


def quota_wait(
    get_status: Callable[[float], dict[str, Any]],
    *,
    clock: Callable[[], float] = time.time,
    sleep: Callable[[float], None] = time.sleep,
) -> str:
    """Block until the 5-hour window resets, then return one line. Return at once when there is nothing to wait for."""
    parent = os.getppid()
    status = get_status(clock())
    if status["verdict"] not in WAITING:
        if status["verdict"] == "QUOTA_WEEKLY_CAP":
            return "QUOTA_WAIT_NONE weekly cap: no timer. Stop and tell the User."
        return f"QUOTA_RESUME {status['verdict']}: carry on now."
    until = _reset_at(status, clock())
    if until is None:
        return f"QUOTA_WAIT_NONE {status['verdict']} has no known 5-hour reset. Stop and tell the User."
    while clock() < until:
        if os.getppid() != parent:
            return "QUOTA_WAIT_ORPHANED the session that started this timer is gone."
        sleep(max(1.0, min(POLL_SECS, until - clock())))
    status = get_status(clock())
    if status["verdict"] in ("QUOTA_OK", "QUOTA_UNKNOWN"):
        return "QUOTA_RESUME the 5-hour window has reset: carry on with the next step of your resume note."
    return f"QUOTA_WAIT_NONE still {status['verdict']} after the reset ({status.get('reason')}). Stop and tell the User."
