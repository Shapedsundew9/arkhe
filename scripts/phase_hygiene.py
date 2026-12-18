#!/usr/bin/env python3
"""Run deterministic end-of-phase size, evidence, and read-heat checks."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import Callable

from phase_ledger import ledger_path
from swarm_common import (
    DEFAULT_BRAIN_DIR,
    DEFAULT_REPO_DIR,
    load_json_file,
    resolve_swarm_id,
    watchdog_state_path,
)


Runner = Callable[[list[str], Path], subprocess.CompletedProcess[str]]


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)
    except OSError as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def _git(root: Path, *args: str, runner: Runner) -> subprocess.CompletedProcess[str]:
    return runner(["git", *args], root)


def _read_ledger(path: Path) -> dict:
    try:
        content = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ValueError(f"cannot read phase ledger {path}: {exc}") from exc
    if not isinstance(content, dict):
        raise ValueError(f"phase ledger {path} must contain an object")
    return content


def _script_result(label: str, command: list[str], root: Path, runner: Runner) -> list[str]:
    result = runner(command, root)
    if result.returncode == 0:
        return []
    details = (result.stdout + "\n" + result.stderr).strip().splitlines()
    summary = " | ".join(details[-3:]) if details else f"exit={result.returncode}"
    return [f"{label}: {summary}"]


def _stray_json_paths(root: Path, runner: Runner) -> list[str]:
    result = _git(root, "ls-files", "--others", "--exclude-standard", runner=runner)
    if result.returncode:
        return [f"cannot enumerate untracked files: {result.stderr.strip()}"]
    paths = []
    for raw_path in result.stdout.splitlines():
        path = Path(raw_path)
        under_docs = raw_path.startswith("docs/")
        in_root = path.parent == Path(".")
        if path.suffix.lower() == ".json" and (under_docs or in_root):
            paths.append(raw_path)
    return paths


def _hot_read_files(root: Path, counts: dict, threshold: int = 5, max_lines: int = 1400) -> list[str]:
    findings: list[str] = []
    for path, count in sorted(counts.items()):
        if int(count) < threshold:
            continue
        candidate = root / path
        try:
            lines = len(candidate.read_bytes().splitlines())
        except OSError:
            continue
        if lines > max_lines:
            findings.append(f"{path} reads={count} lines={lines}")
    return findings


def run_hygiene(
    *,
    root: Path,
    brain_dir: Path,
    swarm_id: str,
    phase: str,
    ledger: dict,
    runner: Runner = run_command,
) -> int:
    actions: list[str] = []
    phase_start = str(ledger.get("phase_start_head") or "")
    main_head = _git(root, "rev-parse", "main", runner=runner)
    if not phase_start:
        actions.append("phase ledger is missing phase_start_head")
    elif main_head.returncode:
        actions.append(f"cannot resolve main HEAD: {main_head.stderr.strip()}")
    else:
        range_spec = f"{phase_start}..main"
        actions.extend(
            _script_result(
                "size budget changed-range check",
                [sys.executable, str(root / "scripts" / "check_size_budgets.py"), "--range", range_spec],
                root,
                runner,
            )
        )
    actions.extend(
        _script_result(
            "size budget full check",
            [sys.executable, str(root / "scripts" / "check_size_budgets.py"), "--all"],
            root,
            runner,
        )
    )
    stray_json = _stray_json_paths(root, runner)
    actions.extend(f"untracked JSON: {path}" for path in stray_json)

    state_path = watchdog_state_path(swarm_id)
    if not state_path.is_file():
        actions.append(f"watchdog read-heat state is missing: {state_path}")
    watchdog_state = load_json_file(state_path, {})
    if not isinstance(watchdog_state, dict):
        actions.append("watchdog state is not a JSON object")
    else:
        phase_reads = (watchdog_state.get("read_counts_by_phase") or {}).get(phase, {})
        if not isinstance(phase_reads, dict):
            actions.append(f"W10_REREAD counts for {phase} are not a JSON object")
        else:
            actions.extend(
                f"hot oversized file: {item}"
                for item in _hot_read_files(root, phase_reads)
            )
    actions.extend(
        _script_result(
            "documentation links",
            [sys.executable, str(root / "scripts" / "check_doc_links.py")],
            root,
            runner,
        )
    )

    if not actions:
        print(f"HYGIENE_OK phase={phase}")
        return 0
    scratch = brain_dir / swarm_id / "scratch"
    scratch.mkdir(parents=True, exist_ok=True)
    brief = scratch / f"hygiene_{phase}.md"
    brief.write_text(
        f"# Phase {phase} hygiene actions\n\n"
        + "\n".join(f"- {action}" for action in actions)
        + "\n",
        encoding="utf-8",
    )
    for action in actions:
        print(f"HYGIENE_ACTION {action}")
    print(f"HYGIENE_BRIEF {brief}")
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--phase", required=True)
    parser.add_argument("--swarm-id", required=True)
    parser.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    parser.add_argument("--root", type=Path, default=DEFAULT_REPO_DIR, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    try:
        swarm_id = resolve_swarm_id(args.brain_dir, args.swarm_id, require_members=False)
        path = ledger_path(args.brain_dir, swarm_id)
        ledger = _read_ledger(path)
        return run_hygiene(
            root=args.root.resolve(),
            brain_dir=args.brain_dir,
            swarm_id=swarm_id,
            phase=args.phase,
            ledger=ledger,
        )
    except (OSError, ValueError, TypeError) as exc:
        print(f"HYGIENE_ACTION {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
