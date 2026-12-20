"""Antigravity adapter: fold swarm state into the harness-neutral Run Ledger (design §6.1)."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
import agent_roles  # noqa: E402
from swarm_audit.adapters.antigravity import (  # noqa: E402
    CACHE_MODEL, ERR_429_RE, HARNESS, QUOTA_RE, WATCHDOG_ALERT_RE, find_midbody_mentions, load_full_row_content,
    load_json, load_jsonl, parse_hms, parse_iso, parse_models_quota_sample,
)
from swarm_audit.common import is_full_cargo_suite, tool_kind  # noqa: E402
from swarm_audit.ledger import Agent, Call, Message, QuotaSample, Run, Signal, ToolEvent, bound  # noqa: E402


_CREATED_COMPLETED_RE = re.compile(r"^Created At:\s*(\S+)\s*\nCompleted At:\s*(\S+)", re.MULTILINE)
_CREATED_ONLY_RE = re.compile(r"^Created At:\s*(\S+)", re.MULTILINE)
_BG_TASK_ID_RE = re.compile(r"Tool is running as a background task with task id:\s*(\S+)")
_MSG_TASK_END_RE = re.compile(r"\[Message\]\s+timestamp=(\S+)\s+sender=(\S+)")


def _epoch(raw: Any) -> float | None:
    dt = parse_iso(raw if isinstance(raw, str) else None)
    return dt.timestamp() if dt else None


def _tool_args(tc: dict[str, Any]) -> dict[str, Any]:
    args = tc.get("arguments") or tc.get("args") or {}
    if isinstance(args, str):
        try:
            args = json.loads(args)
        except json.JSONDecodeError:
            args = {"raw": args}
    return args if isinstance(args, dict) else {"raw": args}


def build_ledger(brain_dir: Path, swarm_id: str) -> Run:
    swarm_dir = brain_dir / swarm_id / ".system_generated" / "swarm"
    members: dict[str, dict[str, Any]] = (load_json(swarm_dir / "members.json", {}) or {}).get("members") or {}
    board = load_jsonl(swarm_dir / "board.jsonl")
    run = Run(harness=HARNESS, run_id=swarm_id, start=None, end=None, coordinator_agent="coordinator",
              cache_model=CACHE_MODEL, source_paths=[str(swarm_dir)])
    names = set(members)
    for row in board:
        author = str(row.get("agent") or "?")
        text = str(row.get("text") or "")
        direct, casual = find_midbody_mentions(text, names, author)
        tag = text.lstrip()[:40]
        tag = tag[1:tag.index("]")] if tag.startswith("[") and "]" in tag else None
        run.messages.append(Message(_epoch(row.get("created_at") or row.get("timestamp")), author,
                                    direct[0] if direct else None, tag, len(text.encode()), casual))
    stamps: list[float] = []
    for name, info in sorted(members.items()):
        cid = str(info.get("conversation_id") or "")
        if not cid:
            continue
        tpath = brain_dir / cid / ".system_generated" / "logs" / "transcript.jsonl"
        rows = load_jsonl(tpath)
        if not rows:
            continue
        models: dict[str, int] = {}
        ts_all = [t for t in (_epoch(r.get("created_at")) for r in rows) if t]
        pending_events: list[ToolEvent] = []
        pending_idx = 0
        bg_tasks: dict[str, ToolEvent] = {}
        for r in rows:
            rtype = str(r.get("type") or "")
            content = str(r.get("content") or "")
            ts = _epoch(r.get("created_at"))
            if rtype == "PLANNER_RESPONSE":
                pending_events = []
                pending_idx = 0
                model = str(r.get("model") or info.get("applied_model") or "unknown")
                models[model] = models.get(model, 0) + 1
                run.calls.append(Call(name, ts, model, None, int(r.get("input_tokens") or 0), 0, 0,
                                      int(r.get("cache_read_tokens") or 0), int(r.get("output_tokens") or 0)))
                for tc in r.get("tool_calls") or []:
                    tname = str(tc.get("name") or "")
                    args = _tool_args(tc)
                    cmd = str(args.get("CommandLine") or args.get("command") or "") if tname == "run_command" else None
                    probe = cmd if cmd is not None else (str(args) if tname == "call_mcp_tool" else None)
                    shown = cmd or (str(args.get("Path") or args.get("path") or "") if tname == "read_file" else None)
                    merge = bool(name == "coordinator" and cmd and (
                        ("swarm_merge.py" in cmd and "--reindex-only" not in cmd) or "git merge --ff-only" in cmd))
                    ev = ToolEvent(name, ts, None, tname, tool_kind(tname, probe),
                                   bound(shown) if shown else None,
                                   full_suite=bool(cmd and is_full_cargo_suite(cmd)), merge=merge)
                    run.tool_events.append(ev)
                    pending_events.append(ev)
            elif rtype == "GENERIC":
                if pending_idx < len(pending_events):
                    ev = pending_events[pending_idx]
                    pending_idx += 1
                    m_done = _CREATED_COMPLETED_RE.search(content)
                    if m_done:
                        ev_start, ev_end = _epoch(m_done.group(1)), _epoch(m_done.group(2))
                        if ev_start is not None and (ev.ts is None or ev_start >= ev.ts):
                            ev.ts = ev_start
                        if ev_end is not None and (ev.ts is None or ev_end >= ev.ts):
                            ev.end = ev_end
                    else:
                        m_start = _CREATED_ONLY_RE.search(content)
                        if m_start:
                            ev_start = _epoch(m_start.group(1))
                            if ev_start is not None and (ev.ts is None or ev_start >= ev.ts):
                                ev.ts = ev_start
                        m_bg = _BG_TASK_ID_RE.search(content)
                        if m_bg:
                            bg_tasks[m_bg.group(1)] = ev
            else:
                pending_events = []
                pending_idx = 0
                if rtype == "SYSTEM_MESSAGE":
                    m_end = _MSG_TASK_END_RE.search(content)
                    if m_end and m_end.group(2) in bg_tasks and (
                        "finished with result" in content or "Command exited with code" in content
                    ):
                        ev = bg_tasks.pop(m_end.group(2))
                        ev_end = _epoch(m_end.group(1)) or ts
                        if ev_end is not None and (ev.ts is None or ev_end >= ev.ts):
                            ev.end = ev_end
            if rtype == "CHECKPOINT":
                pre = int(r.get("input_tokens") or 0) + int(r.get("cache_read_tokens") or 0)
                run.signals.append(Signal(name, ts, "compaction", None, f"pre_tokens={pre}", value=pre))
            if rtype == "SYSTEM_MESSAGE" or (rtype == "GENERIC" and (name == "monitor" or name.startswith("monitor-"))):
                for line in content.splitlines():
                    m = WATCHDOG_ALERT_RE.match(line.strip())
                    if m and line.strip().startswith("[W"):
                        run.signals.append(Signal(name, ts, "alert", m.group(1), bound(line)))
            if rtype == "SYSTEM_MESSAGE" and "[quota]" in content:
                qm = QUOTA_RE.search(content)
                if qm and ts:
                    run.signals.append(Signal(name, ts, "quota_warning", None, bound(qm.group(0))))
                    run.quota_samples.append(QuotaSample(ts, qm.group("model"), float(qm.group("pct")),
                                                         qm.group("resets"), "quota_warning"))
            if rtype == "GENERIC" and ('"models"' in content or "quota_remaining" in content):
                scan = content
                if "quota_remaining" not in scan or "content" in (r.get("truncated_fields") or []):
                    scan = load_full_row_content(tpath, r.get("step_index")) or scan
                sample = parse_models_quota_sample(scan)
                if sample and ts:
                    run.quota_samples.append(QuotaSample(ts, sample[2], float(sample[0]), sample[1], f"{name}:models"))
        primary = max(models, key=models.get) if models else str(info.get("applied_model") or "")
        efforts = sorted({m.rsplit("-", 1)[-1] for m in models if m.rsplit("-", 1)[-1] in
                          ("low", "medium", "high", "xhigh")})
        run.agents.append(Agent(
            agent_id=name, role=agent_roles.role_for_member(name), model_family=agent_roles.model_family(primary),
            efforts=efforts, start=min(ts_all) if ts_all else None, end=max(ts_all) if ts_all else None,
            parent=None if name == "coordinator" else "coordinator", name=name, model=primary,
            model_ref=primary or None))
        stamps += ts_all
    msg_dir = brain_dir / swarm_id / ".system_generated" / "messages"
    for mp in sorted(msg_dir.glob("*.json")) if msg_dir.is_dir() else []:
        if mp.name == "read.json":
            continue
        m = load_json(mp, {})
        hit = ERR_429_RE.search(str(m.get("content") or ""))
        if hit:
            secs = parse_hms(hit.group("resets_in"))
            run.signals.append(Signal("coordinator", _epoch(m.get("timestamp")), "rate_limit", "429",
                                      f"resets in {hit.group('resets_in')} ({secs}s)"))
    run.start, run.end = (min(stamps), max(stamps)) if stamps else (None, None)
    return run
