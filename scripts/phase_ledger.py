#!/usr/bin/env python3
"""Read and update the restartable Arkhe phase ledger."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

from swarm_common import DEFAULT_BRAIN_DIR, resolve_swarm_id, save_json_atomic


FIELDS: dict[str, Any] = {
    "milestone": None,
    "phase": None,
    "subphase": None,
    "phase_start_head": None,
    "main_head": None,
    "open_drs": [],
    "parked_workers": [],
    "spawn_counts": {},
    "quota": {},
    "next_action": None,
}


def ledger_path(brain_dir: Path, swarm_id: str) -> Path:
    return brain_dir / swarm_id / "scratch" / "phase_ledger.json"


def plan_path(brain_dir: Path, swarm_id: str) -> Path:
    return brain_dir / swarm_id / ".system_generated" / "swarm" / "plan.json"


def _parse_kv(values: list[str], label: str) -> dict[str, str]:
    parsed: dict[str, str] = {}
    for value in values:
        if "=" not in value:
            raise ValueError(f"{label} must be key=value: {value}")
        key, val = value.split("=", 1)
        key = key.strip()
        if not key:
            raise ValueError(f"{label} key must be non-empty: {value}")
        parsed[key] = val.strip()
    return parsed


def _parse_thread(raw: str) -> dict[str, Any]:
    parts = raw.split("|")
    if len(parts) != 4:
        raise ValueError(f"thread must be 'id|title|goal|task1,task2': {raw}")
    tid, title, goal, tasks_csv = (p.strip() for p in parts)
    tasks = [t.strip() for t in tasks_csv.split(",") if t.strip()]
    if not tid or not title or not tasks:
        raise ValueError(f"thread requires non-empty id, title, and tasks: {raw}")
    return {"id": tid, "title": title, "goal": goal, "tasks": tasks}


def _read(path: Path) -> dict[str, Any]:
    if not path.exists():
        return dict(FIELDS)
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ValueError(f"cannot read phase ledger {path}: {exc}") from exc
    if not isinstance(value, dict):
        raise ValueError(f"phase ledger {path} must contain a JSON object")
    ledger = dict(FIELDS)
    ledger.update(value)
    return ledger


def _parse_spawn_counts(values: list[str] | None) -> dict[str, int] | None:
    if values is None:
        return None
    parsed: dict[str, int] = {}
    for value in values:
        if "=" not in value:
            raise ValueError(f"spawn count must be name=count: {value}")
        name, raw_count = value.split("=", 1)
        try:
            count = int(raw_count)
        except ValueError as exc:
            raise ValueError(f"spawn count must be an integer: {value}") from exc
        if not name or count < 0:
            raise ValueError(f"spawn count must have a name and non-negative count: {value}")
        parsed[name] = count
    return parsed


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    set_parser = subparsers.add_parser("set", help="update ledger fields")
    show_parser = subparsers.add_parser("show", help="print the current ledger")
    plan_parser = subparsers.add_parser("plan", help="atomically update Swarm UI plan.json with compact output")
    for current in (set_parser, show_parser, plan_parser):
        current.add_argument("--swarm-id", required=True)
        current.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    for field in ("milestone", "phase", "subphase", "phase-start-head", "main-head", "next-action"):
        set_parser.add_argument(f"--{field}")
    set_parser.add_argument("--open-dr", action="append")
    set_parser.add_argument("--parked-worker", action="append")
    set_parser.add_argument("--spawn-count", action="append")
    set_parser.add_argument("--quota-pct", type=int)
    set_parser.add_argument("--quota-reset")
    plan_parser.add_argument("--goal-title")
    plan_parser.add_argument("--goal-line")
    plan_parser.add_argument("--task", action="append", help="worker=short summary (repeatable)")
    plan_parser.add_argument("--drop-task", action="append", help="worker name to remove from tasks/threads")
    plan_parser.add_argument(
        "--thread",
        action="append",
        help="upsert thread as 'id|title|goal|worker1,worker2' (repeatable)",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        swarm_id = resolve_swarm_id(args.brain_dir, args.swarm_id, require_members=False)
        if args.command == "plan":
            ppath = plan_path(args.brain_dir, swarm_id)
            plan: dict[str, Any] = {"goal": {}, "tasks": {}, "threads": []}
            if ppath.exists():
                loaded = json.loads(ppath.read_text(encoding="utf-8"))
                if isinstance(loaded, dict):
                    plan.update(loaded)
            goal = dict(plan.get("goal") or {})
            if args.goal_title is not None:
                goal["title"] = args.goal_title
            if args.goal_line is not None:
                goal["line"] = args.goal_line
            plan["goal"] = goal
            tasks = dict(plan.get("tasks") or {})
            if args.task:
                tasks.update(_parse_kv(args.task, "task"))
            drop_set = set(args.drop_task or [])
            for name in drop_set:
                tasks.pop(name, None)
            plan["tasks"] = tasks
            threads = [dict(t) for t in (plan.get("threads") or []) if isinstance(t, dict)]
            if drop_set:
                threads = [
                    {**t, "tasks": [w for w in t.get("tasks", []) if w not in drop_set]}
                    for t in threads
                ]
                threads = [t for t in threads if t.get("tasks")]
            for raw_th in args.thread or []:
                th = _parse_thread(raw_th)
                replaced = False
                for idx, existing in enumerate(threads):
                    if existing.get("id") == th["id"]:
                        threads[idx] = th
                        replaced = True
                        break
                if not replaced:
                    threads.append(th)
            plan["threads"] = threads
            save_json_atomic(ppath, plan)
            print(f"PLAN_OK {ppath} tasks={len(tasks)} threads={len(threads)}")
            return 0

        path = ledger_path(args.brain_dir, swarm_id)
        if args.command == "show" and not path.is_file():
            raise ValueError(f"phase ledger does not exist: {path}")
        ledger = _read(path)
        if args.command == "set":
            for cli_name, field in (
                ("milestone", "milestone"),
                ("phase", "phase"),
                ("subphase", "subphase"),
                ("phase_start_head", "phase_start_head"),
                ("main_head", "main_head"),
                ("next_action", "next_action"),
            ):
                value = getattr(args, cli_name)
                if value is not None:
                    ledger[field] = value
            if args.open_dr is not None:
                ledger["open_drs"] = args.open_dr
            if args.parked_worker is not None:
                ledger["parked_workers"] = args.parked_worker
            spawn_counts = _parse_spawn_counts(args.spawn_count)
            if spawn_counts is not None:
                ledger["spawn_counts"] = spawn_counts
            if args.quota_pct is not None or args.quota_reset is not None:
                quota = dict(ledger.get("quota") or {})
                if args.quota_pct is not None:
                    quota["pct"] = args.quota_pct
                if args.quota_reset is not None:
                    quota["resets"] = args.quota_reset
                ledger["quota"] = quota
            save_json_atomic(path, ledger)
            print(f"PHASE_LEDGER_OK {path}")
        else:
            print(json.dumps(ledger, indent=2, sort_keys=True))
    except (OSError, ValueError, TypeError) as exc:
        print(f"PHASE_LEDGER_FAIL {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
