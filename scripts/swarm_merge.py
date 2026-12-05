#!/usr/bin/env python3
"""Safely fast-forward a swarm branch and refresh the CodeGraph index."""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path
from typing import Callable

from swarm_common import (
    DEFAULT_BRAIN_DIR,
    discover_latest_swarm_id,
    swarm_state_dir,
)


Runner = Callable[[list[str], Path], subprocess.CompletedProcess[str]]


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)
    except OSError as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def _git(root: Path, *args: str, runner: Runner = run_command) -> subprocess.CompletedProcess[str]:
    return runner(["git", *args], root)


def _print_output(result: subprocess.CompletedProcess[str]) -> None:
    if result.stdout:
        print(result.stdout.rstrip())
    if result.stderr:
        print(result.stderr.rstrip(), file=sys.stderr)


def _refresh_index(root: Path, runner: Runner) -> bool:
    sync = runner(["codegraph", "sync", str(root)], root)
    if sync.returncode == 0:
        return True
    index = runner(["codegraph", "index", str(root)], root)
    if index.returncode == 0:
        return True
    _print_output(sync)
    _print_output(index)
    return False


def merge_branch(
    root: Path,
    branch: str | None,
    *,
    reindex_only: bool,
    brain_dir: Path,
    swarm_id: str | None,
    state_dir: Path | None = None,
    runner: Runner = run_command,
) -> int:
    current = _git(root, "branch", "--show-current", runner=runner)
    if current.returncode or current.stdout.strip() != "main":
        print("MERGE_FAIL not_on_main", file=sys.stderr)
        return 1
    status = _git(root, "status", "--porcelain", "--untracked-files=normal", runner=runner)
    if status.returncode or status.stdout.strip():
        print("MERGE_FAIL dirty_worktree", file=sys.stderr)
        return 1

    active_swarm_id = swarm_id or discover_latest_swarm_id(brain_dir)
    if not active_swarm_id:
        print("MERGE_FAIL swarm_state: no swarm id; pass --swarm-id or check --brain-dir", file=sys.stderr)
        return 1

    if reindex_only:
        if not _refresh_index(root, runner):
            print("MERGE_FAIL index", file=sys.stderr)
            return 1
        head = _git(root, "rev-parse", "HEAD", runner=runner)
        if head.returncode:
            print("MERGE_FAIL head", file=sys.stderr)
            return 1
        state_path = (state_dir or swarm_state_dir(active_swarm_id)) / "indexed_head"
        state_path.parent.mkdir(parents=True, exist_ok=True)
        state_path.write_text(head.stdout.strip() + "\n", encoding="utf-8")
        print(f"MERGE_INDEX_OK {head.stdout.strip()}")
        return 0

    if not branch:
        print("MERGE_FAIL usage: branch is required unless --reindex-only is set", file=sys.stderr)
        return 2
    old_head = _git(root, "rev-parse", "HEAD", runner=runner)
    if old_head.returncode:
        print("MERGE_FAIL head", file=sys.stderr)
        return 1

    budget = runner(
        [
            sys.executable,
            str(root / "scripts" / "check_size_budgets.py"),
            "--range",
            f"main..{branch}",
        ],
        root,
    )
    _print_output(budget)
    if budget.returncode:
        print("MERGE_FAIL size_budget", file=sys.stderr)
        return 1

    merge = _git(root, "merge", "--ff-only", branch, runner=runner)
    if merge.returncode:
        _print_output(merge)
        print("MERGE_FAIL not_ff", file=sys.stderr)
        return 1

    if not _refresh_index(root, runner):
        print("MERGE_FAIL index: branch was merged but CodeGraph refresh failed", file=sys.stderr)
        return 1
    new_head = _git(root, "rev-parse", "HEAD", runner=runner)
    if new_head.returncode:
        print("MERGE_FAIL head: branch was merged and indexed, but HEAD could not be read", file=sys.stderr)
        return 1
    state_path = (state_dir or swarm_state_dir(active_swarm_id)) / "indexed_head"
    state_path.parent.mkdir(parents=True, exist_ok=True)
    state_path.write_text(new_head.stdout.strip() + "\n", encoding="utf-8")
    changed = _git(root, "diff", "--name-only", f"{old_head.stdout.strip()}..{new_head.stdout.strip()}", runner=runner)
    count = len([line for line in changed.stdout.splitlines() if line])
    print(f"MERGE_OK {old_head.stdout.strip()}..{new_head.stdout.strip()} files={count}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("branch", nargs="?", help="branch to fast-forward onto main")
    parser.add_argument("--reindex-only", action="store_true", help="refresh CodeGraph and indexed_head without merging")
    parser.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    parser.add_argument("--swarm-id", help="swarm ID for state-file placement")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1], help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args.reindex_only and args.branch:
        parser.error("branch cannot be supplied with --reindex-only")
    return merge_branch(
        args.root.resolve(),
        args.branch,
        reindex_only=args.reindex_only,
        brain_dir=args.brain_dir,
        swarm_id=args.swarm_id,
    )


if __name__ == "__main__":
    raise SystemExit(main())
