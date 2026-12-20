#!/usr/bin/env python3
"""Safely fast-forward a swarm branch and refresh the CodeGraph index."""

from __future__ import annotations

import argparse
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Callable

from swarm_common import (
    DEFAULT_BRAIN_DIR,
    discover_latest_swarm_id,
    load_json_file,
    save_json_atomic,
    swarm_state_dir,
    watchdog_state_path,
)
from watchdog.config import GUARDRAIL_MASK_PATTERNS, PROTECTED_HOLDOUT_PATTERNS


Runner = Callable[[list[str], Path], subprocess.CompletedProcess[str]]
HOLDOUT_AUTH = {"allow_with_flag", "seal", "closeout"}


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


def _load_authorized_tokens(
    active_swarm_id: str,
    state_dir: Path | None,
    watchdog_file: Path | None,
    allow_auth: set[str] | None,
) -> set[str]:
    tokens: set[str] = set()
    wpath = watchdog_file
    if wpath is None:
        wpath = (state_dir / "watchdog_state.json") if state_dir is not None else watchdog_state_path(active_swarm_id)
    data = load_json_file(wpath, {})
    if isinstance(data, dict):
        raw_tokens = data.get("authorized_tokens") or []
        if isinstance(raw_tokens, list):
            tokens.update(str(t).strip().lower() for t in raw_tokens if str(t).strip())
    if allow_auth:
        tokens.update(str(t).strip().lower() for t in allow_auth if str(t).strip())
    return tokens


def _check_guarded_diff(root: Path, branch: str, auth: set[str], runner: Runner) -> list[str]:
    names_proc = _git(root, "diff", "--name-only", f"main..{branch}", runner=runner)
    if names_proc.returncode:
        _print_output(names_proc)
        return [f"could not inspect changed files for main..{branch}"]
    changed_files = [ln.strip() for ln in names_proc.stdout.splitlines() if ln.strip()]

    diff_proc = _git(root, "diff", "-U0", "--no-color", "--no-ext-diff", f"main..{branch}", runner=runner)
    if diff_proc.returncode:
        _print_output(diff_proc)
        return [f"could not inspect diff for main..{branch}"]

    violations: list[str] = []
    if "tests/golden_traces.rs" in changed_files and "golden_traces" not in auth:
        violations.append(
            "[W3_GOLDEN] Branch modifies tests/golden_traces.rs without golden_traces authorization."
        )

    holdout_files: list[str] = []
    guardrail_removed: set[str] = set()
    guardrail_added: set[str] = set()
    current_file = ""
    for line in diff_proc.stdout.splitlines():
        if line.startswith("diff --git "):
            current_file = line.rsplit(" b/", 1)[-1].strip('"')
            continue
        if not current_file or line.startswith(("+++", "---", "@@")):
            continue
        if line[0] not in ("+", "-"):
            continue
        body = line[1:]
        if (
            not current_file.startswith("docs/instructions/")
            and not (HOLDOUT_AUTH & auth)
            and any(p in body for p in PROTECTED_HOLDOUT_PATTERNS)
            and current_file not in holdout_files
        ):
            holdout_files.append(current_file)
        if not current_file.startswith("docs/"):
            for pat in GUARDRAIL_MASK_PATTERNS:
                if pat in body:
                    if line[0] == "-":
                        guardrail_removed.add(pat)
                    else:
                        guardrail_added.add(pat)

    if holdout_files:
        violations.append(
            f"[W3_HOLDOUT] Diff touches holdout guards ({', '.join(holdout_files[:5])}) without "
            "allow_with_flag/seal/closeout authorization."
        )
    unreplaced_guardrails = sorted(guardrail_removed - guardrail_added)
    if unreplaced_guardrails:
        violations.append(
            f"[W4_GUARDRAIL] Diff removes guardrail pattern(s) without matching replacement: "
            f"{', '.join(unreplaced_guardrails[:5])}."
        )
    return violations


def merge_branch(
    root: Path,
    branch: str | None,
    *,
    reindex_only: bool,
    brain_dir: Path,
    swarm_id: str | None,
    state_dir: Path | None = None,
    watchdog_file: Path | None = None,
    allow_auth: set[str] | None = None,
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
    active_state_dir = state_dir or swarm_state_dir(active_swarm_id)

    if reindex_only:
        if not _refresh_index(root, runner):
            print("MERGE_FAIL index", file=sys.stderr)
            return 1
        head = _git(root, "rev-parse", "HEAD", runner=runner)
        if head.returncode:
            print("MERGE_FAIL head", file=sys.stderr)
            return 1
        state_path = active_state_dir / "indexed_head"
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

    auth = _load_authorized_tokens(active_swarm_id, state_dir, watchdog_file, allow_auth)
    violations = _check_guarded_diff(root, branch, auth, runner)
    if violations:
        for msg in violations:
            print(msg, file=sys.stderr)
        print("MERGE_FAIL guarded_diff", file=sys.stderr)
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
    state_path = active_state_dir / "indexed_head"
    state_path.parent.mkdir(parents=True, exist_ok=True)
    state_path.write_text(new_head.stdout.strip() + "\n", encoding="utf-8")
    changed = _git(root, "diff", "--name-only", f"{old_head.stdout.strip()}..{new_head.stdout.strip()}", runner=runner)
    changed_files = [line for line in changed.stdout.splitlines() if line]
    verifier_files = [f for f in changed_files if f.startswith(("src/", "tests/"))]
    if verifier_files:
        save_json_atomic(
            active_state_dir / "verifier_pending.json",
            {
                "head": new_head.stdout.strip(),
                "files": verifier_files,
                "ts": datetime.now(timezone.utc).isoformat().replace("+00:00", "Z"),
            },
        )
    print(f"MERGE_OK {old_head.stdout.strip()}..{new_head.stdout.strip()} files={len(changed_files)}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("branch", nargs="?", help="branch to fast-forward onto main")
    parser.add_argument("--reindex-only", action="store_true", help="refresh CodeGraph and indexed_head without merging")
    parser.add_argument(
        "--allow-auth",
        action="append",
        default=[],
        help="authorization token(s) allowed for guarded diffs (repeatable or comma-separated)",
    )
    parser.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    parser.add_argument("--swarm-id", help="swarm ID for state-file placement")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1], help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args.reindex_only and args.branch:
        parser.error("branch cannot be supplied with --reindex-only")
    allow_auth = {
        tok.strip().lower()
        for raw in args.allow_auth
        for tok in raw.split(",")
        if tok.strip()
    }
    return merge_branch(
        args.root.resolve(),
        args.branch,
        reindex_only=args.reindex_only,
        brain_dir=args.brain_dir,
        swarm_id=args.swarm_id,
        allow_auth=allow_auth,
    )


if __name__ == "__main__":
    raise SystemExit(main())
