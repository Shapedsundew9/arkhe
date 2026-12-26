#!/usr/bin/env python3
"""List the long verification runs of Claude Code sessions, what had changed before each, and what has changed since the last.

Read-only input for the process review (docs/instructions/roles/process-review.md). HEAD is inferred from commit times, so a run
on an unmerged branch can be attributed to the commit before it. A command that the harness moved to the background, or that was
killed, shows only the time until its call returned.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parent.parent
SUITES = (
    ("strict", re.compile(r"check_retained_baselines\.py[^;|&\n]*--require-clean")),
    ("fast", re.compile(r"check_retained_baselines\.py[^;|&\n]*--fast")),
    ("tests", re.compile(r"cargo (?:\+\S+ )?test(?: --locked)?(?=\s*(?:$|\d?>|[;|&\n)\"]))")),
    ("seeds", re.compile(r"arkhe (?:verify|explore|census|pilot)-\w+[^;|&\n]*--seed")),
)
# Inputs of the source digest in scripts/baseline_checks/provenance.py.
EXIT = re.compile(r"\bexit(?: code)?[=: ]+(\d+)", re.IGNORECASE)
DIGEST = ("src/", "Cargo.toml", "Cargo.lock", "scripts/build.rs")


def suites_in(command: str) -> list[str]:
    return [name for name, pattern in SUITES if pattern.search(command)]


def classify(paths: list[str]) -> str:
    """The widest kind of change among ``paths``; ``same source`` means the evidence digest cannot have moved."""
    source = [p for p in paths if p.startswith(DIGEST)]
    if source:
        test_only = all(re.search(r"(^|[/_])tests?(\.rs|/)", p) for p in source)
        return "src, test files only" if test_only else "src"
    if any(p.startswith("tests/") for p in paths):
        return "same source; tests/ changed"
    if any(p.startswith("scripts/") or p == "rust-toolchain.toml" for p in paths):
        return "same source; scripts or toolchain changed"
    return "same source; docs only" if paths else "same source; nothing changed"


def log_path(command: str) -> str | None:
    """The file a command redirects or tees its output to, with the command's own ``NAME=value`` variables filled in."""
    values = dict(re.findall(r"(?:^|[\s;&])([A-Za-z_]\w*)=([^\s;&|]+)", command))
    for target in re.findall(r"(?:(?<![<>&\d])1?>>?|\btee(?: -a)?)\s*([^\s;&|>]+)", command):
        path = re.sub(r"\$\{?(\w+)\}?", lambda m: values.get(m[1], m[0]), target.strip("\"'"))
        if path != "/dev/null":
            return path
    return None


def _text(content: Any) -> str:
    if isinstance(content, list):
        return "\n".join(part.get("text", "") for part in content if isinstance(part, dict))
    return str(content or "")


def _time(stamp: str) -> datetime:
    return datetime.fromisoformat(stamp.replace("Z", "+00:00"))


def long_runs(transcript: Path, min_minutes: float) -> list[dict[str, Any]]:
    """Suite runs of at least ``min_minutes`` in one transcript."""
    meta = transcript.with_suffix(".meta.json")
    label = json.loads(meta.read_text(encoding="utf-8")).get("description", "") if meta.is_file() else "coordinator"
    calls: dict[str, tuple[datetime, str]] = {}
    runs = []
    for line in transcript.read_text(encoding="utf-8").splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        message = event.get("message")
        content = message.get("content") if isinstance(message, dict) else None
        if not event.get("timestamp") or not isinstance(content, list):
            continue
        for block in content:
            if not isinstance(block, dict):
                continue
            if block.get("type") == "tool_use" and block.get("name") == "Bash":
                calls[block["id"]] = (_time(event["timestamp"]), block["input"].get("command", ""))
            elif block.get("type") == "tool_result" and block.get("tool_use_id") in calls:
                start, command = calls[block["tool_use_id"]]
                minutes = (_time(event["timestamp"]) - start).total_seconds() / 60
                names = suites_in(command)
                if names and minutes >= min_minutes:
                    code = EXIT.search(_text(block.get("content")))
                    runs.append({"start": start, "minutes": minutes, "suites": names, "agent": label,
                                 "exit": code[1] if code else "?", "log": log_path(command)})
    return runs


def _git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=REPO, capture_output=True, text=True, check=True).stdout.strip()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("sessions", nargs="+", help="session ids or unique prefixes")
    parser.add_argument("--projects-dir", type=Path,
                        default=Path.home() / ".claude/projects" / re.sub(r"[^A-Za-z0-9]", "-", str(REPO)))
    parser.add_argument("--branch", default="main")
    parser.add_argument("--min-minutes", type=float, default=4)
    args = parser.parse_args()

    runs: list[dict[str, Any]] = []
    for prefix in args.sessions:
        found = list(args.projects_dir.glob(f"{prefix}*.jsonl"))
        if len(found) != 1:
            print(f"LEDGER_FAIL {len(found)} transcripts match {prefix!r} in {args.projects_dir}", file=sys.stderr)
            return 1
        for path in [found[0], *sorted((found[0].with_suffix("") / "subagents").glob("*.jsonl"))]:
            runs += long_runs(path, args.min_minutes)
    runs.sort(key=lambda run: run["start"])

    last: dict[str, str] = {}
    latest: dict[str, str] = {}
    totals: dict[str, float] = {}
    print("| Start (UTC) | Min | Suites | HEAD | Exit | Changed since this suite last ran | Agent |")
    print("| :--- | ---: | :--- | :--- | ---: | :--- | :--- |")
    for run in runs:
        head = _git("rev-list", "-1", "--first-parent", f"--before={run['start'].isoformat()}", args.branch)
        notes = []
        for suite in run["suites"]:
            totals[suite] = totals.get(suite, 0) + run["minutes"] / len(run["suites"])
            if suite != "seeds":
                before = last.get(suite)
                changed = _git("diff", "--name-only", before, head).splitlines() if before else None
                notes.append(f"{suite}: {classify(changed) if changed is not None else 'first in window'}")
                last[suite] = head
                since = classify(_git("diff", "--name-only", head, args.branch).splitlines())
                log = run["log"]
                found = f"{log} ({'on disk' if Path(REPO, log).is_file() else 'not found'})" if log else "none named"
                latest[suite] = f"- {suite}: {head[:7]}, exit {run['exit']}; since then on {args.branch}: {since}; log: {found}"
        print(f"| {run['start']:%m-%d %H:%M} | {run['minutes']:.0f} | {'+'.join(run['suites'])} | {head[:7]} | "
              f"{run['exit']} | {'; '.join(notes) or '-'} | {run['agent']} |")
    if latest:
        print("\nLast run of each suite (check here before anyone reruns one):\n" + "\n".join(latest.values()))
    print("\nHours: " + ", ".join(f"{name} {minutes / 60:.1f}" for name, minutes in totals.items()))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
