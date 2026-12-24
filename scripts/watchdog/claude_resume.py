"""Staleness checks for ``claude_watchdog.py resume`` (run 56fd7404 repeated a finished census, ER-0082).

The Resume Checkpoint is prose a Senior Scientist wrote. These checks compare it with what the machine
knows: dispatches and agent worktrees newer than the checkpoint's commit, and cited files that are gone.
"""

from __future__ import annotations

import glob
import re
import subprocess
import time
from pathlib import Path
from typing import Any

MAX_LINES_PER_KIND = 5
AGENT_WORKTREES = ".claude/worktrees/"
# Absolute paths, and paths in the repository's ignored hand-over directory.
CITED_PATH_RE = re.compile(r"(?<![\w./:-])(?:/(?:tmp|home|workspaces|var)/|scratchpad/)[\w./+@~*-]+")
# "<scratch>/x.md" or "scratch `dir/x.md`": a session's private directory, which a new session cannot resolve.
SESSION_SCRATCH_RE = re.compile(r"<scratch[\w-]*>/[\w./-]+|\bscratch\s+`[^`\s/][^`\s]*`", re.IGNORECASE)


def _git(repo: Path, *args: str) -> str:
    try:
        proc = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, timeout=15, check=False)
    except (OSError, subprocess.SubprocessError):
        return ""
    return proc.stdout if proc.returncode == 0 else ""


def _utc(ts: float) -> str:
    return time.strftime("%Y-%m-%d %H:%MZ", time.gmtime(ts))


def _newest_dirty_mtime(worktree: Path) -> float:
    newest = 0.0
    for line in _git(worktree, "status", "--porcelain", "--untracked-files=normal").splitlines():
        rel = line[3:].split(" -> ")[-1].strip('"')
        try:
            newest = max(newest, (worktree / rel).stat().st_mtime)
        except OSError:
            continue
    return newest


def _worktree_lines(repo: Path, since: float) -> list[str]:
    out = []
    for block in _git(repo, "worktree", "list", "--porcelain").split("\n\n"):
        fields = dict(line.partition(" ")[::2] for line in block.splitlines())
        path = Path(fields.get("worktree") or "")
        if AGENT_WORKTREES not in f"{path}/" or not path.is_dir():
            continue
        head = fields.get("HEAD", "")
        notes = []
        if _newest_dirty_mtime(path) > since:
            notes.append("uncommitted changes")
        # Commits that never reached main; --cherry-pick drops those merged as a rebased copy (089cdce -> 9d6123a).
        ahead = _git(repo, "log", "--format=%ct", "--cherry-pick", "--right-only", f"main...{head}").split() if head else []
        if ahead and max(map(int, ahead)) > since:
            notes.append(f"{len(ahead)} unmerged commit(s) at {head[:10]}")
        if notes:
            out.append(f"worktree {path.name}: {', '.join(notes)}")
    return out


def _bounded(tag: str, lines: list[str]) -> list[str]:
    shown = [f"{tag} {line}" for line in lines[:MAX_LINES_PER_KIND]]
    if len(lines) > MAX_LINES_PER_KIND:
        shown.append(f"{tag} ... {len(lines) - MAX_LINES_PER_KIND} more")
    return shown


def resume_checks(repo: Path, doc: Path, body: str, state: dict[str, Any]) -> list[str]:
    """``RESUME_STALE`` / ``RESUME_MISSING`` lines for one checkpoint section, plus the action when any fire."""
    lines: list[str] = []
    stamp = _git(repo, "log", "-1", "--format=%ct", "--", str(doc)).strip()
    if stamp:
        since = float(stamp)
        rows = [r for r in state.get("spawn_history") or [] if isinstance(r, dict) and float(r.get("ts") or 0) > since]
        rows.sort(key=lambda r: -float(r["ts"]))
        stale = [f"dispatch {_utc(float(r['ts']))} {r.get('role')} subphase={r.get('subphase')}" for r in rows]
        lines += _bounded("RESUME_STALE", stale) + _bounded("RESUME_STALE", _worktree_lines(repo, since))
    cited = dict.fromkeys(m.group(0).rstrip(".") for m in CITED_PATH_RE.finditer(body))
    gone = [p for p in cited if not (glob.glob(str(repo / p)) if "*" in p else (repo / p).exists())]
    gone += [f"{ref} (names no directory a new session can find)" for ref in dict.fromkeys(SESSION_SCRATCH_RE.findall(body))]
    lines += _bounded("RESUME_MISSING", gone)
    pending = state.get("pending_verifier") or {}
    if pending:
        lines.insert(0, f"RESUME_VERIFY {pending.get('head')} is on main without a verifier verdict: dispatch the verifier "
                        "first. The Senior Scientist can start once it is running.")
    if lines:
        lines.append(
            "RESUME_ACTION the checkpoint does not match the recorded work. Dispatch the Senior Scientist to reconcile "
            "it with these lines before any phase dispatch."
        )
    return lines
