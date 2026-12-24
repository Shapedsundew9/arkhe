"""Post-merge verifier gate shared by both harnesses: a merge stays pending until a verdict on it comes back.

Dispatching a verifier is not a verdict. In run 11d07532 the gate cleared at the dispatch, the session ended while the
verifier was still reading the diff, and ``main`` kept an unverified merge that every later preflight accepted.

Pending record: ``{"head", "ts", "dispatched"?}``. ``dispatched`` names the verifier's session (Claude Code) or member
(Antigravity). Scientists and workers may start while that verifier is live; once it ends without a verdict, a newer
merge lands or the session is replaced, the gate blocks again.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

from swarm_common import load_json_file, save_json_atomic

from .config import is_coordinator, is_verifier

# A verifier's first hook event follows its dispatch within seconds; until then it is not in the agent table.
STARTUP_GRACE_SECS = 300
GATED_ROLES = ("implementation-worker", "senior-scientist")
UNFINISHED_RE = re.compile(r"\[(?:quota-)?checkpoint\b", re.IGNORECASE)
VERDICT_RE = re.compile(r"\[(?:done|defect|escalation)\b|\b(?:PASS|FAIL)(?:ED)?\b")


def is_verdict(report: str) -> bool:
    """True when a verifier's report opens with an outcome. A defect counts: the Senior Scientist must act on it."""
    head = "\n".join(report.strip().splitlines()[:3])
    return bool(VERDICT_RE.search(head)) and not UNFINISHED_RE.search(head)


# ---------------------------------------------------------------- Claude Code (watchdog state)


def mark_merged(state: dict[str, Any], head: str, now: float) -> None:
    state["pending_verifier"] = {"ts": now, "head": head}


def mark_dispatched(state: dict[str, Any], session_id: Any, now: float) -> None:
    pending = state.get("pending_verifier")
    if pending:
        pending["dispatched"] = {"ts": now, "session": session_id}


def note_verifier_start(state: dict[str, Any], inst: dict[str, Any]) -> None:
    """Bind a verifier to the merge that was pending when it started; its verdict covers that head only."""
    if is_verifier(str(inst.get("name") or "")) and "verify_head" not in inst:
        inst["verify_head"] = (state.get("pending_verifier") or {}).get("head")


def on_verifier_stop(state: dict[str, Any], inst: dict[str, Any], report: str) -> None:
    pending = state.get("pending_verifier")
    if not pending or not is_verifier(str(inst.get("name") or "")) or inst.get("verify_head") != pending.get("head"):
        return
    if is_verdict(report):
        state["pending_verifier"] = None
    else:
        pending.pop("dispatched", None)
        pending["ended_without_verdict"] = True


def _verifier_live(state: dict[str, Any], pending: dict[str, Any], now: float, live_secs: float) -> bool:
    sent = pending.get("dispatched")
    if not sent:
        return False
    agents = [a for a in (state.get("agents") or {}).values() if isinstance(a, dict)]
    coords = [a for a in agents if is_coordinator(str(a.get("name") or ""))]
    if coords:
        current = max(coords, key=lambda a: float(a.get("seen") or 0)).get("session_id")
        if current != sent.get("session"):
            return False  # a new session: its predecessor's verifier died with it
    if now - float(sent.get("ts") or 0) < STARTUP_GRACE_SECS:
        return True
    return any(
        a.get("verify_head") == pending.get("head") and now - float(a.get("seen") or 0) < live_secs for a in agents
    )


def claude_blocker(state: dict[str, Any], role: str, now: float, live_secs: float) -> str | None:
    """Why ``role`` may not be dispatched yet, or None."""
    pending = state.get("pending_verifier")
    if not pending or role not in GATED_ROLES or _verifier_live(state, pending, now, live_secs):
        return None
    lost = pending.get("dispatched") or pending.get("ended_without_verdict")
    ended = " (the dispatched verifier ended without one)" if lost else ""
    return f"{pending.get('head') or 'a merge'} changed src/ or tests/ and has no verifier verdict{ended}"


# ---------------------------------------------------------------- Antigravity (verifier_pending.json + board)


def _board_lines(swarm_dir: Path | None) -> list[str]:
    if swarm_dir is None:
        return []
    try:
        return (swarm_dir / "board.jsonl").read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return []


def mark_member_dispatched(pending_path: Path, member: str, swarm_dir: Path | None) -> None:
    pending = load_json_file(pending_path, {})
    if isinstance(pending, dict) and pending:
        # Only posts after this line count: a reused member name may have an older verdict on the board.
        save_json_atomic(pending_path, {**pending, "dispatched": member, "board_from": len(_board_lines(swarm_dir))})


def _board_verdict(swarm_dir: Path, member: str, start: int) -> bool:
    for raw in _board_lines(swarm_dir)[start:]:
        try:
            row = json.loads(raw)
        except ValueError:
            continue
        if isinstance(row, dict) and row.get("agent") == member and is_verdict(str(row.get("text") or "")):
            return True
    return False


def antigravity_blocker(pending_path: Path, swarm_dir: Path | None) -> str | None:
    """Clear the pending file once its verifier posted a verdict; else say why worker and Senior spawns must wait."""
    if not pending_path.is_file():
        return None
    pending = load_json_file(pending_path, {})
    pending = pending if isinstance(pending, dict) else {}
    member = str(pending.get("dispatched") or "")
    if member and swarm_dir is not None:
        if _board_verdict(swarm_dir, member, int(pending.get("board_from") or 0)):
            pending_path.unlink(missing_ok=True)
            return None
        members = load_json_file(swarm_dir / "members.json", {})
        info = (members.get("members") or {}).get(member) if isinstance(members, dict) else None
        if isinstance(info, dict) and not info.get("killed") and info.get("phase") != "KILLED":
            return None
    return f"{pending.get('head') or 'a merge'} changed src/ or tests/ and has no verifier verdict"
