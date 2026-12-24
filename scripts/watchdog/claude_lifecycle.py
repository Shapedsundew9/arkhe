"""Claude Code agent lifecycle and detector helpers split out of ``claude_watchdog.py``.

Stopped-agent record (B), worktree CodeGraph seeding (D), source-read counting (D) and the pending-alert
drain shared by ``report`` and ``preflight`` (E).
"""

from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any

from seed_worktree_codegraph import seed_worktree_codegraph

from .config import WatchdogConfig, is_chief_scientist, is_implementation_worker

MAX_STOPPED_AGENTS = 200
LATE_EVENTS = ("PostToolUse", "PostToolUseFailure")
# The hook is killed at 10 s; each seeding subprocess gives up early enough to clean up and report.
SEED_STEP_TIMEOUT_SECS = 6.0


# ---------------------------------------------------------------- stopped agents


def record_stopped(state: dict[str, Any], key: str, now: float) -> None:
    stopped = state.setdefault("stopped", {})
    stopped[key] = now
    for old in sorted(stopped, key=stopped.get)[:-MAX_STOPPED_AGENTS]:
        stopped.pop(old)


def is_late_event(state: dict[str, Any], event: str, payload: dict[str, Any]) -> bool:
    """True for a post-tool event of a stopped agent; its next ``PreToolUse`` means it was resumed."""
    key = str(payload.get("agent_id") or "")
    stopped = state.get("stopped") or {}
    if key not in stopped:
        return False
    if event == "PreToolUse":
        stopped.pop(key)
        state["seen"].pop(f"SubagentStop:{key}", None)  # the resumed agent's next stop must be processed
    return event in LATE_EVENTS


# ---------------------------------------------------------------- worktree index


def claim_seed(inst: dict[str, Any], payload: dict[str, Any]) -> Path | None:
    """The linked worktree to seed on an agent's first ``PreToolUse``, or None."""
    if not inst.get("agent_id") or inst.get("cg_seed_checked"):
        return None
    inst["cg_seed_checked"] = True
    cwd = Path(str(payload.get("cwd") or ""))
    if not (cwd / ".git").is_file() or (cwd / ".codegraph" / "codegraph.db").is_file():
        return None
    return cwd


def _bounded_runner(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False,
                              timeout=SEED_STEP_TIMEOUT_SECS)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def seed_worktree(worktree: Path) -> str | None:
    """Seed the index without the slow init fallback; return the failure detail, if any."""
    try:
        ok, detail = seed_worktree_codegraph(worktree, runner=_bounded_runner, allow_init_fallback=False)
    except Exception as exc:  # noqa: BLE001 - seeding must never block the tool call
        ok, detail = False, f"{type(exc).__name__}: {exc}"
    return None if ok else detail[:200]


# ---------------------------------------------------------------- source reads


def count_src_read(inst: dict[str, Any], path: str, cfg: WatchdogConfig) -> list[str]:
    """Count one ``src/``/``tests/`` read (Read tool or shell) for the CodeGraph and chief detectors."""
    alerts: list[str] = []
    name = inst["name"]
    if is_implementation_worker(name) and path.startswith("src/"):
        inst["src_reads"] += 1
        if inst["src_reads"] >= cfg.worker_no_cg_src_reads_warn and inst["cg_calls"] == 0:
            if not inst["alerted_keys"].get("w10_no_cg"):
                inst["alerted_keys"]["w10_no_cg"] = True
                alerts.append(
                    f"[W10_NO_CODEGRAPH] {name} made {inst['src_reads']} src/ reads with 0 CodeGraph queries; use "
                    "codegraph_explore before reading files."
                )
    if is_chief_scientist(name) and path.startswith(("src/", "tests/")):
        inst["chief_reads"] += 1
        if inst["chief_reads"] > cfg.chief_max_src_reads_per_session and not inst["alerted_keys"].get("w10_chief_reads"):
            inst["alerted_keys"]["w10_chief_reads"] = True
            alerts.append(
                f"[W10_CHIEF_READS] {name} read {inst['chief_reads']} src/tests slices (limit "
                f"{cfg.chief_max_src_reads_per_session}); rely on the evidence packet and diagnostic findings."
            )
    return alerts


# ---------------------------------------------------------------- pending alerts


def drop_stale_context_alerts(state: dict[str, Any]) -> None:
    """A new coordinator session: W9/W10 alerts describe contexts that are gone. Integrity and quota alerts stay."""
    state["alerts"] = [a for a in state["alerts"] if not str(a.get("text") or "").startswith(("[W9_", "[W10_"))]


def drain_alerts(state: dict[str, Any], budget: int, *, keep: bool = False) -> list[str]:
    """Pending alerts as at most ``budget`` lines; consumes them unless ``keep``."""
    alerts = [str(a["text"]) for a in state["alerts"]]
    if not keep:
        state["alerts"] = []
    if len(alerts) <= budget:
        return alerts
    return alerts[: budget - 1] + [f"... {len(alerts) - budget + 1} more alerts"]
