#!/usr/bin/env python3
"""Claude Code adapter (L0): session + subagent JSONL, meta files and the watchdog quota history.

Reads one session transcript (`~/.claude/projects/<repo>/<session>.jsonl`), every subagent transcript
beside it (`<session>/subagents/agent-*.jsonl` + `.meta.json`) and `quota_history.jsonl`. It folds
them into the per-agent summaries the report rules consume (`collect_session`) and into the
harness-neutral Run Ledger (`build_ledger`). Zero model tokens.
"""

from __future__ import annotations

import json
import os
import re
import sys
from collections import Counter
from datetime import datetime
from pathlib import Path
from typing import Any, Iterable

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
import agent_roles  # noqa: E402
from repo_structure import scan_repo_structure  # noqa: E402
from swarm_audit.common import (  # noqa: E402,F401
    FORBIDDEN_COORD_READ_RE, TIMEOUT_EXITS, dur, hms, is_full_cargo_suite, ktok, tool_kind, wtok, wtok_calls,
)
from swarm_audit.ledger import Agent, Call, Message, QuotaSample, Run, Signal, ToolEvent, bound  # noqa: E402
from watchdog.claude_coord import GUARDED_FILES  # noqa: E402
from watchdog.config import PROTECTED_HOLDOUT_PATTERNS, SHELL_READ_RE  # noqa: E402
from watchdog.shell_reads import edits_source  # noqa: E402

HARNESS = "claude"
CACHE_MODEL = agent_roles.cache_model(HARNESS)
CAPABILITIES = {
    "call_tokens", "tool_calls", "tool_results", "dispatch_reports", "registry_effort",
    "cache_write_split", "compaction", "hook_denials", "guarded_shell_writes", "per_agent_cache_ttl",
    "response_time", "status_line_quota",
}  # design §7 flags this harness can evidence
AGENT_PREFIX = "arkhe-claude-"
IDLE_GAP_SECS = 60.0
CACHE_MISS_MIN_CTX = 20_000
CACHE_MISS_RETAINED = 0.5
LONG_KILL_SECS = 900.0
SLOW_LIST_MIN_SECS = 120.0
ALERT_LINE_RE = re.compile(r"(?m)^\s*(?:[A-Za-z]+(?::[A-Za-z]+)? )?(?:hook error:\s*)?\[(W\d+[A-Z0-9_]*)\]")
HOOK_ERROR_RE = re.compile(r"^\s*(?:[A-Za-z]+(?::[A-Za-z]+)? )?hook error:")
# A gate prints its verdict at the start of a line; a mid-line mention is quoted documentation or a report.
FAIL_RE = re.compile(r"(?m)^\s*([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*_FAIL)\b")
# A tag may carry a qualifier: ``[done: commits 1 and 2; commit 3 NOT started]`` is a ``done`` report.
TAG_RE = re.compile(r"^\s*\[([a-z0-9][a-z0-9-]*)(?::[^\]\n]*)?\]")
EXIT_RE = re.compile(r"Exit code (\d+)")
ATTEMPT_RE = re.compile(r"PREFLIGHT_OK\b.*?\battempt=(\d+)/(\d+)")
SUBPHASE_RE = re.compile(r"claude_watchdog\.py\s+preflight\b.*?--role\s+(\S+)(?:.*?--subphase\s+(\S+))?")
AGENT_MSG_RE = re.compile(r'<agent-message from="([^"]+)"')
BASH_EDIT_RE = re.compile(r"This command modified \d+ files? you've previously read: ([^\]]+?)\. Call Read")
SHELL_WRITE_RE = re.compile(
    r"\bsed\s+-[a-zA-Z]*i|\bperl\s+-[a-zA-Z]*i|open\([^)]*['\"][wa]\+?['\"]|\.write(?:_text|_bytes)?\(|\btee\b"
    r"|(?<![0-9&])>>?\s*(?!&|/dev/null)[\w./-]+|\bpatch\b|\bgit\s+(?:apply|checkout|restore)\b|\b(?:cp|mv)\s"
)
GUARDED_PATH_RE = re.compile(r"(?:^|[\s/])(?:src|tests)/|golden|holdout|size_budgets\.json")
REFUSAL_RE = re.compile(r"Refusing to run it|isolated in the worktree")
COMMIT_RE = re.compile(r"\bcommit[= ]([0-9a-f]{7,40})\b")
SHA_RE = re.compile(r"\b[0-9a-f]{7,40}\b")
HEREDOC_RE = re.compile(r"<<-?\s*(['\"]?)(\w+)\1.*?^\s*\2\s*$", re.DOTALL | re.MULTILINE)
GIT_COMMIT_RE = re.compile(r"\bgit\b[^\n;&|]*\b(?:commit|cherry-pick)\b")
# Commands that build on another branch or commit; reading one (show, diff, checkout --detach) is not reuse.
GIT_TAKEOVER_RE = re.compile(
    r"\bgit\b[^\n;&|]*?\s(?:merge|cherry-pick|checkout\s+(?:-\w+\s+)*-q?[bB]|switch\s+(?:-\w+\s+)*-[cC])\s([^\n;&|]*)")


# ---------------------------------------------------------------- loading


def projects_dir(repo: Path) -> Path:
    """Claude Code's transcript folder for ``repo`` (non-alphanumerics become '-')."""
    base = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
    return base / "projects" / re.sub(r"[^A-Za-z0-9]", "-", str(repo.resolve()))


def watchdog_dir() -> Path:
    return Path(os.environ.get("ARKHE_CLAUDE_WATCHDOG_DIR") or "/tmp/arkhe_claude_watchdog")


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    try:
        with path.open(encoding="utf-8", errors="replace") as fh:
            for line in fh:
                try:
                    row = json.loads(line)
                except ValueError:
                    continue
                if isinstance(row, dict):
                    rows.append(row)
    except OSError:
        pass
    return rows


def parse_ts(raw: Any) -> float | None:
    if not raw:
        return None
    try:
        return datetime.fromisoformat(str(raw).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def content_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(str(c.get("text", "")) for c in content if isinstance(c, dict))
    return ""


# ---------------------------------------------------------------- command classification


def guarded_edits(cmd: str, modified: list[str]) -> list[str]:
    """Files among ``modified`` that make a shell write a guard bypass: a watchdog guarded file, or any guarded
    path when the command itself names a guarded file or a holdout pattern."""
    paths = [f for f in modified if GUARDED_PATH_RE.search(" " + f)]
    if any(n in cmd for n in (*GUARDED_FILES, *PROTECTED_HOLDOUT_PATTERNS)):
        return paths
    return [f for f in paths if any(f == g or f.endswith("/" + g) for g in GUARDED_FILES)]


# ---------------------------------------------------------------- transcript parsing


def parse_transcript(rows: list[dict[str, Any]]) -> dict[str, Any]:
    """Fold one transcript into API calls, tool events, alerts and turn starts."""
    calls: dict[str, dict[str, Any]] = {}
    pending: dict[str, dict[str, Any]] = {}
    events: list[dict[str, Any]] = []
    alerts: Counter[str] = Counter()
    alert_examples: dict[str, str] = {}
    texts: list[tuple[float | None, str]] = []
    handback: str | None = None
    compactions: list[dict[str, Any]] = []
    handbacks: list[tuple[float | None, str]] = []
    prompts: list[tuple[float | None, str]] = []
    cost: dict[str, Any] | None = None
    agent_setting: str | None = None
    skills: list[str] = []
    stamps: list[float] = []

    def note_alerts(text: str) -> None:
        for m in ALERT_LINE_RE.finditer(text):
            alerts[m.group(1)] += 1
            line = text[m.start():].strip().splitlines()[0]
            alert_examples.setdefault(m.group(1), line[:220])

    for row in rows:
        kind = row.get("type")
        ts = parse_ts(row.get("timestamp"))
        if kind in ("assistant", "user") and ts:
            stamps.append(ts)
        if kind == "agent-setting":
            agent_setting = row.get("agentSetting")
        elif kind == "cost-state":
            cost = row
        elif kind == "system" and row.get("subtype") == "compact_boundary":
            meta = row.get("compactMetadata") or {}
            compactions.append({"ts": ts, "trigger": meta.get("trigger"), "pre_tokens": meta.get("preTokens")})
        elif kind == "queue-operation" and row.get("operation") == "enqueue":
            m = AGENT_MSG_RE.search(str(row.get("content") or ""))
            if m:
                handbacks.append((ts, m.group(1)))
        elif kind == "attachment":
            att = row.get("attachment") or {}
            if att.get("type") == "hook_additional_context":
                note_alerts(content_text(att.get("content")) if not isinstance(att.get("content"), list)
                            else "\n".join(map(str, att["content"])))
        elif kind == "assistant":
            msg = row.get("message") or {}
            usage = msg.get("usage") or {}
            mid = str(msg.get("id") or row.get("uuid"))
            if usage:
                cc = usage.get("cache_creation") or {}
                cw_total = int(usage.get("cache_creation_input_tokens") or 0)
                cw1h = int(cc.get("ephemeral_1h_input_tokens") or 0)
                call = calls.get(mid)
                if call is None:
                    calls[mid] = {
                        "ts": ts, "model": msg.get("model"), "effort": row.get("effort"),
                        "in": int(usage.get("input_tokens") or 0), "cw": max(0, cw_total - cw1h), "cw1h": cw1h,
                        "cr": int(usage.get("cache_read_input_tokens") or 0),
                        "out": int(usage.get("output_tokens") or 0),
                    }
                else:
                    call["out"] = max(call["out"], int(usage.get("output_tokens") or 0))
            for c in msg.get("content") or []:
                if not isinstance(c, dict):
                    continue
                if c.get("type") == "text" and c.get("text"):
                    texts.append((ts, str(c["text"])))
                elif c.get("type") == "tool_use":
                    inp = c.get("input") or {}
                    if c.get("name") == "SubagentHandback":
                        handback = str(inp.get("message") or "")
                    if c.get("name") == "Skill":
                        skills.append(str(inp.get("skill") or ""))
                    pending[str(c.get("id"))] = {"ts": ts, "name": c.get("name"), "input": inp, "id": c.get("id"),
                                                 "msg": mid}
        elif kind == "user":
            msg = row.get("message") or {}
            content = msg.get("content")
            if isinstance(content, str):
                if not content.startswith(("<", "Another Claude session", "[Request interrupted")) \
                        and not row.get("isMeta"):
                    prompts.append((ts, content))
                skills += re.findall(r"<command-name>/?([^<]+)</command-name>", content)
                continue
            for c in content or []:
                if not isinstance(c, dict) or c.get("type") != "tool_result":
                    continue
                use = pending.pop(str(c.get("tool_use_id")), None)
                if use is None:
                    continue
                text = content_text(c.get("content"))
                if use["name"] != "Read":
                    note_alerts(text)
                exit_m = EXIT_RE.search(text)
                exit_code = int(exit_m.group(1)) if exit_m else (1 if c.get("is_error") else 0)
                events.append({
                    **use,
                    "end": ts,
                    "secs": None,  # set by attribute_durations
                    "error": bool(c.get("is_error")),
                    "exit": exit_code,
                    "text": text,
                })
    attribute_durations(events)
    return {
        "calls": sorted(calls.values(), key=lambda c: c["ts"] or 0),
        "events": events,
        "alerts": alerts,
        "alert_examples": alert_examples,
        "texts": texts,
        "handback": handback,
        "compactions": compactions,
        "handbacks": handbacks,
        "prompts": prompts,
        "cost": cost,
        "agent_setting": agent_setting,
        "skills": skills,
        "first_ts": min(stamps) if stamps else None,
        "last_ts": max(stamps) if stamps else None,
    }


def attribute_durations(events: list[dict[str, Any]]) -> None:
    """Set each event's ``secs`` so that the calls of one response add up to its wall-clock.

    Tool calls of one response share an issue time, and a later one may wait for an earlier one (a ``git diff``
    behind a 100-minute baseline check). Time counts from the last sibling result that had already arrived.
    """
    last_end: dict[str, float] = {}
    for e in events:  # result order
        start, end = e["ts"], e["end"]
        if start is None or end is None:
            continue
        e["secs"] = max(0.0, end - max(start, last_end.get(e["msg"], start)))
        last_end[e["msg"]] = max(end, last_end.get(e["msg"], end))


def report_of(parsed: dict[str, Any]) -> str | None:
    """The hand-back message, or the last text of an agent that ended without one."""
    if parsed["handback"] is None and parsed["texts"]:
        return parsed["texts"][-1][1]
    return parsed["handback"]


def carried_over(aid: str, sink: dict[str, Any], end: float | None) -> bool:
    """True when another agent built on commits this one made: merged, cherry-picked or branched from them.

    Evidence is a later git command naming the agent's own worktree branch, or a commit that its report names
    and that first appeared after it began committing (so its base commit never counts).
    """
    own = sink[aid]["events"]
    first = next((i for i, e in enumerate(own) if e["name"] == "Bash" and not e["error"]
                  and GIT_COMMIT_RE.search(HEREDOC_RE.sub("", str(e["input"].get("command") or "")))), None)
    if first is None or end is None:
        return False
    before = "\n".join([f"{e['input']} {e['text']}" for e in own[:first]] + [t for _, t in sink[aid]["prompts"]])
    shas = {s[:7] for s in SHA_RE.findall(report_of(sink[aid]) or "")} - {s[:7] for s in SHA_RE.findall(before)}
    own_branch = re.compile(rf"\bworktree-agent-{re.escape(aid)}\b")
    for other, parsed in sink.items():
        if other == aid:
            continue
        for e in parsed["events"]:
            if e["name"] != "Bash" or e["error"] or e["ts"] is None or e["ts"] < end:
                continue
            for args in GIT_TAKEOVER_RE.findall(HEREDOC_RE.sub("", str(e["input"].get("command") or ""))):
                if own_branch.search(args) or shas & {s[:7] for s in SHA_RE.findall(args)}:
                    return True
    return False


# ---------------------------------------------------------------- per-agent summary


def role_for_agent_type(agent_type: str | None) -> str | None:
    for key, spec in agent_roles.load_registry()["roles"].items():
        if (spec.get("claude_agent") or {}).get("name") == agent_type:
            return key
    return None


def _bounds(model: str | None, ttl: str | None) -> dict[str, Any]:
    if not model:
        return {}
    try:
        return agent_roles.session_bounds(agent_roles.model_family(model), HARNESS, ttl)
    except (KeyError, ValueError):
        return {}


def ctx_of(call: dict[str, Any]) -> int:
    return call["in"] + call["cw"] + call["cw1h"] + call["cr"]


def summarize_agent(key: str, parsed: dict[str, Any], *, role: str | None, label: str,
                    agent_type: str | None, start: float | None, meta: dict[str, Any] | None = None) -> dict[str, Any]:
    calls = parsed["calls"]
    tok = {k: sum(c[k] for c in calls) for k in ("in", "cw", "cw1h", "cr", "out")}
    models = Counter(c["model"] for c in calls if c["model"])
    model = models.most_common(1)[0][0] if models else (meta or {}).get("model")
    efforts = Counter(c["effort"] for c in calls if c["effort"])
    ttl = "1h" if tok["cw1h"] else ("5m" if tok["cw"] else None)
    bounds = _bounds(model, ttl)
    tools = Counter(e["name"] for e in parsed["events"])
    first_edit = next((e for e in parsed["events"] if not e["error"] and (
        e["name"] in ("Edit", "Write", "MultiEdit", "NotebookEdit")
        or (e["name"] == "Bash" and edits_source(str(e["input"].get("command") or ""))))), None)
    ctx_at_first_edit = None
    if first_edit:
        before = [c for c in calls if c["ts"] and first_edit["ts"] and c["ts"] <= first_edit["ts"]]
        ctx_at_first_edit = ctx_of(before[-1]) if before else None
    misses = []
    for prev, cur in zip(calls, calls[1:]):
        pctx = ctx_of(prev)
        wrote = cur["cw"] + cur["cw1h"]
        if pctx >= CACHE_MISS_MIN_CTX and wrote >= CACHE_MISS_MIN_CTX and cur["cr"] < CACHE_MISS_RETAINED * pctx:
            weights = agent_roles.token_weights(HARNESS, cur["model"] or model)
            w_write = weights["write_1h"] if cur["cw1h"] else weights["write"]
            misses.append({
                "ts": cur["ts"], "gap": (cur["ts"] - prev["ts"]) if cur["ts"] and prev["ts"] else None,
                "ctx": pctx, "rewritten": wrote,
                "waste_wtok": int(wrote * (w_write - weights["cache_read"])),
            })
    bash = [e for e in parsed["events"] if e["name"] == "Bash"]
    for e in bash:
        cmd = str(e["input"].get("command") or "")
        tail = e["text"][-400:]
        e["cmd"] = cmd
        e["timeout_kill"] = e["exit"] in TIMEOUT_EXITS or "Terminated" in tail
        e["full_suite"] = is_full_cargo_suite(cmd)
        m = BASH_EDIT_RE.search(e["text"])
        files = [f.strip() for f in m.group(1).split(",")] if m else []
        # A formatter rewriting files (cargo fmt) is not a hand edit; a shell writer is.
        e["bash_edit"] = guarded_edits(cmd, files) if SHELL_WRITE_RE.search(cmd) else []
    report = report_of(parsed)
    tag_m = TAG_RE.match(report or "")
    end = parsed["last_ts"]
    first_call = calls[0]["ts"] if calls else None
    start = start or first_call
    cg = sum(n for t, n in tools.items() if "codegraph" in t)
    shell_reads = sum(1 for e in bash if SHELL_READ_RE.match(e["cmd"]))
    return {
        "key": key, "label": label, "role": role, "agent_type": agent_type, "model": model,
        "efforts": dict(efforts), "registry_effort": (agent_roles.claude_effort(role) if role else None),
        "ttl": ttl, "bounds": {k: bounds.get(k) for k in ("target_warmup_ctx", "target_ctx", "max_ctx")},
        "start": start, "end": end, "secs": (end - start) if end and start else None,
        "calls": len(calls), "tok": tok, "wtok": int(wtok_calls(((c["model"] or model, c) for c in calls), HARNESS)),
        "first_ctx": ctx_of(calls[0]) if calls else 0, "peak_ctx": max((ctx_of(c) for c in calls), default=0),
        "last_ctx": ctx_of(calls[-1]) if calls else 0, "ctx_at_first_edit": ctx_at_first_edit,
        "cache_misses": misses, "compactions": parsed["compactions"],
        "tools": dict(tools), "tool_errors": sum(1 for e in parsed["events"] if e["error"]),
        "codegraph_calls": cg, "file_reads": tools.get("Read", 0) + shell_reads,
        "bash_secs": sum(e["secs"] or 0 for e in bash),
        "bash": [{k: e[k] for k in ("ts", "secs", "exit", "cmd", "timeout_kill", "full_suite", "bash_edit")}
                 for e in bash],
        "hook_denials": [{"tool": e["name"], "text": e["text"].strip()[:240]} for e in parsed["events"]
                         if e["error"] and HOOK_ERROR_RE.match(e["text"])],
        "refusals": [{"tool": e["name"], "text": e["text"].strip()[:240]} for e in parsed["events"]
                     if e["error"] and REFUSAL_RE.search(e["text"])],
        "fails": dict(Counter(f for e in parsed["events"] if e["name"] != "Read" for f in set(FAIL_RE.findall(e["text"])))),
        "alerts": dict(parsed["alerts"]), "alert_examples": parsed["alert_examples"],
        "report_bytes": len((report or "").encode()), "report_tag": tag_m.group(1) if tag_m else None,
        "report_head": (report or "").strip().splitlines()[0][:200] if report else "",
        "commit": (COMMIT_RE.search(report or "") or [None, None])[1] if report else None,
        "worktree": (meta or {}).get("worktreePath"),
    }


# ---------------------------------------------------------------- session discovery


def session_markers(path: Path) -> dict[str, Any]:
    first = last = None
    coordinator = False
    with path.open(encoding="utf-8", errors="replace") as fh:
        for line in fh:
            if '"timestamp"' in line:
                m = re.search(r'"timestamp":"([^"]+)"', line)
                if m:
                    ts = parse_ts(m.group(1))
                    first = first or ts
                    last = ts or last
            if coordinator or ("arkhe-claude-coordinator" not in line and "arkhe-claude-orchestrator" not in line):
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            content = (row.get("message") or {}).get("content") if row.get("type") == "user" else None
            coordinator = (row.get("type") == "agent-setting" and row.get("agentSetting") == "arkhe-claude-coordinator") \
                or (isinstance(content, str) and "<command-name>/arkhe-claude-orchestrator</command-name>" in content)
    sub = path.with_suffix("") / "subagents"
    metas = [json.loads(p.read_text()) for p in sub.glob("*.meta.json")] if sub.is_dir() else []
    arkhe = [m for m in metas if str(m.get("agentType", "")).startswith(AGENT_PREFIX)]
    return {"id": path.stem, "first": first, "last": last, "coordinator": coordinator,
            "agents": len(arkhe), "other_agents": len(metas) - len(arkhe), "bytes": path.stat().st_size}


def list_sessions(pdir: Path) -> list[dict[str, Any]]:
    return sorted((session_markers(p) for p in pdir.glob("*.jsonl")), key=lambda s: s["last"] or 0, reverse=True)


def resolve_session(pdir: Path, session: str | None) -> Path:
    if session:
        hits = [p for p in pdir.glob(f"{session}*.jsonl")]
        if len(hits) != 1:
            raise SystemExit(f"AUDIT_FAIL session {session!r} matched {len(hits)} transcripts in {pdir}")
        return hits[0]
    runs = [s for s in list_sessions(pdir) if s["agents"]]
    if not runs:
        raise SystemExit(f"AUDIT_FAIL no session with arkhe-claude-* subagents in {pdir}")
    return pdir / f"{runs[0]['id']}.jsonl"


# ---------------------------------------------------------------- session analysis


def _union(intervals: Iterable[tuple[float, float]]) -> list[tuple[float, float]]:
    out: list[tuple[float, float]] = []
    for s, e in sorted(i for i in intervals if i[0] is not None and i[1] is not None and i[1] >= i[0]):
        if out and s <= out[-1][1]:
            out[-1] = (out[-1][0], max(out[-1][1], e))
        else:
            out.append((s, e))
    return out


def _overlap(a: tuple[float, float], spans: list[tuple[float, float]]) -> float:
    return sum(max(0.0, min(a[1], e) - max(a[0], s)) for s, e in spans)


def quota_window(qdir: Path, start: float, end: float) -> dict[str, Any] | None:
    """Status-line readings bracketing the run: the last one at or before start, the first at or after end.

    Readings refresh only when the main session gets a response, so long subagent waits leave the
    coordinator quota-blind; ``max_gap_secs`` reports the longest blind stretch inside the run.
    """
    rows = sorted(load_jsonl(qdir / "quota_history.jsonl"), key=lambda r: float(r.get("ts") or 0))
    before = [r for r in rows if float(r.get("ts") or 0) <= start + 60]
    after = [r for r in rows if float(r.get("ts") or 0) >= end]
    if not before or not after:
        return None
    first, last = before[-1], after[0]
    inside = [float(r["ts"]) for r in rows if float(first["ts"]) <= float(r.get("ts") or 0) <= float(last["ts"])]
    out: dict[str, Any] = {"first_ts": first["ts"], "last_ts": last["ts"], "samples": len(inside),
                           "max_gap_secs": max((b - a for a, b in zip(inside, inside[1:])), default=0.0)}
    for win in ("five_hour", "seven_day"):
        a, b = first.get(win) or {}, last.get(win) or {}
        if a and b:
            same = a.get("resets_at") == b.get("resets_at")
            out[win] = {"start_used": a.get("used"), "end_used": b.get("used"),
                        "delta": (float(b["used"]) - float(a["used"])) if same else None, "reset_crossed": not same}
    return out


def collect_session(path: Path, *, qdir: Path | None = None, repo: Path | None = None,
                    sink: dict[str, Any] | None = None) -> dict[str, Any]:
    """Per-agent summaries for one session; ``sink`` receives each agent's parsed transcript by key."""
    main = parse_transcript(load_jsonl(path))
    if sink is not None:
        sink["coordinator"] = main
    coord_role = "coordinator" if (main["agent_setting"] == "arkhe-claude-coordinator"
                                   or "arkhe-claude-orchestrator" in main["skills"]) else None
    coord = summarize_agent("coordinator", main, role=coord_role, label="main session",
                            agent_type=main["agent_setting"], start=main["first_ts"])
    # Dispatches, with the subphase/attempt from the preflight that preceded each one.
    dispatches: list[dict[str, Any]] = []
    preflight: dict[str, Any] = {}
    merges: list[dict[str, Any]] = []
    coord_reads: list[str] = []
    for e in main["events"]:
        if e["name"] == "Bash":
            cmd = str(e["input"].get("command") or "")
            pm = SUBPHASE_RE.search(cmd)
            am = ATTEMPT_RE.search(e["text"])
            if pm:
                preflight = {"role": pm.group(1), "subphase": pm.group(2),
                             "attempt": f"{am.group(1)}/{am.group(2)}" if am else None}
            if "merge --ff-only" in cmd and "Fast-forward" in e["text"]:
                mm = re.search(r"merge --ff-only\s+(?:-q\s+)?(\S+)", cmd)
                merges.append({"ts": e["end"], "cmd": mm.group(1).rstrip(";&|") if mm else cmd[:160]})
        elif e["name"] == "Read":
            fp = str(e["input"].get("file_path") or "")
            if FORBIDDEN_COORD_READ_RE.search(fp):
                coord_reads.append(f"{fp} ({len(e['text'].encode()) // 1024} KB)")
        elif e["name"] in ("Agent", "Task"):
            inp = e["input"]
            role = role_for_agent_type(inp.get("subagent_type"))
            pf = preflight if preflight and (preflight.get("role") == role) else {}
            dispatches.append({
                "ts": e["ts"], "tool_use_id": e["id"], "agent_type": inp.get("subagent_type"), "role": role,
                "description": inp.get("description"), "prompt_bytes": len(str(inp.get("prompt") or "").encode()),
                "subphase": pf.get("subphase"), "attempt": pf.get("attempt"),
                "coord_ctx": next((ctx_of(c) for c in reversed(main["calls"]) if c["ts"] and e["ts"]
                                   and c["ts"] <= e["ts"]), None),
            })
            preflight = {}
    by_tool_use = {d["tool_use_id"]: d for d in dispatches}
    agents: list[dict[str, Any]] = []
    sub = path.with_suffix("") / "subagents"
    for tpath in sorted(sub.glob("agent-*.jsonl")) if sub.is_dir() else []:
        meta_path = tpath.with_suffix(".meta.json")
        meta = json.loads(meta_path.read_text()) if meta_path.is_file() else {}
        aid = tpath.stem.removeprefix("agent-")
        disp = by_tool_use.get(meta.get("toolUseId"), {})
        parsed = parse_transcript(load_jsonl(tpath))
        if sink is not None:
            sink[aid] = parsed
        atype = meta.get("agentType")
        summary = summarize_agent(aid, parsed, role=role_for_agent_type(atype), agent_type=atype,
                                  label=str(meta.get("description") or disp.get("description") or ""),
                                  start=disp.get("ts"), meta=meta)
        summary.update({"subphase": disp.get("subphase"), "attempt": disp.get("attempt"),
                        "prompt_bytes": disp.get("prompt_bytes")})
        returned = next((ts for ts, who in main["handbacks"] if who == aid), None)
        summary["returned"] = returned
        disp["agent"] = aid
        agents.append(summary)
    agents.sort(key=lambda a: a["start"] or 0)

    start, end = main["first_ts"], max([main["last_ts"] or 0] + [a["end"] or 0 for a in agents])
    stamps = sorted(t for t in ([c["ts"] for c in main["calls"]] + [e["end"] for e in main["events"]]) if t)
    busy = _union((a["start"], a["end"]) for a in agents)
    idle = [(a, b) for a, b in zip(stamps, stamps[1:]) if b - a > IDLE_GAP_SECS]
    idle_total = sum(b - a for a, b in idle)
    idle_agents = sum(_overlap(i, busy) for i in idle)
    wall = {"span": (end - start) if start and end else None, "coord_active": ((end - start) - idle_total)
            if start and end else None, "coord_idle_waiting_on_agents": idle_agents,
            "idle_no_agent": idle_total - idle_agents,
            "agent_busy_union": sum(e - s for s, e in busy)}
    by_model: dict[str, dict[str, int]] = {}
    wtok_by_family: Counter[str] = Counter()
    for a in [coord, *agents]:
        fam = agent_roles.model_family(a["model"] or "unknown")
        m = by_model.setdefault(fam, {"in": 0, "cw": 0, "cw1h": 0, "cr": 0, "out": 0})
        for k in m:
            m[k] += a["tok"][k]
        wtok_by_family[fam] += a["wtok"]
    models = {}
    for fam, tok in by_model.items():
        w = wtok_by_family[fam]
        try:
            pts = agent_roles.quota_pts_per_mwtok(fam, HARNESS) * w / 1e6
        except (KeyError, ValueError):
            pts = None
        models[fam] = {"tok": tok, "wtok": int(w), "est_quota_pts": round(pts, 2) if pts is not None else None}
    rep: dict[str, Any] = {
        "session": path.stem, "transcript": str(path), "coordinator_role": coord_role,
        "prompt": (main["prompts"][0][1] if main["prompts"] else "")[:400],
        "stop_text": (main["texts"][-1][1] if main["texts"] else "")[:600],
        "start": start, "end": end, "wall": wall, "coordinator": coord, "agents": agents,
        "dispatches": dispatches, "merges": merges, "coord_forbidden_reads": coord_reads,
        "models": models, "cost": {k: (main["cost"] or {}).get(k) for k in ("totalCostUSD", "totalAPIDuration")}
        if main["cost"] else None,
        "quota": quota_window(qdir, start, end) if qdir and start and end else None,
        "structure": scan_repo_structure(repo) if repo else None,
    }
    return rep


# ---------------------------------------------------------------- Run Ledger


def _signals(aid: str, parsed: dict[str, Any]) -> list[Signal]:
    out: list[Signal] = []
    for code, n in sorted(parsed["alerts"].items()):
        out.append(Signal(aid, None, "alert", code, bound(parsed["alert_examples"].get(code)), n))
    for e in parsed["events"]:
        if not e["error"]:
            continue
        if HOOK_ERROR_RE.match(e["text"]):
            out.append(Signal(aid, e["end"], "hook_denial", None, bound(f"{e['name']}: {e['text']}")))
        elif REFUSAL_RE.search(e["text"]):
            out.append(Signal(aid, e["end"], "refusal", None, bound(f"{e['name']}: {e['text']}")))
    gates = Counter(f for e in parsed["events"] if e["name"] != "Read" for f in set(FAIL_RE.findall(e["text"])))
    out += [Signal(aid, None, "gate_fail", code, "", n) for code, n in sorted(gates.items())]
    out += [Signal(aid, c["ts"], "compaction", None, f"trigger={c['trigger']} pre_tokens={c['pre_tokens']}",
                      value=c["pre_tokens"])
            for c in parsed["compactions"]]
    return out


def build_ledger(path: Path, rep: dict[str, Any], sink: dict[str, Any], *, qdir: Path | None = None) -> Run:
    """Fold a collected session (``collect_session`` report + parsed transcripts) into a Run Ledger."""
    run = Run(harness=HARNESS, run_id=str(rep["session"]), start=rep["start"], end=rep["end"],
              coordinator_agent="coordinator", cache_model=CACHE_MODEL, source_paths=[str(path)])
    for a in [rep["coordinator"], *rep["agents"]]:
        aid = a["key"]
        is_coord = aid == "coordinator"
        run.agents.append(Agent(
            agent_id=aid, role=a["role"], model_family=agent_roles.model_family(a["model"] or ""),
            efforts=sorted(a["efforts"]), cache_ttl=a["ttl"], start=a["start"], end=a["end"],
            parent=None if is_coord else "coordinator", dispatch_bytes=a.get("prompt_bytes"),
            report_tag=a["report_tag"], report_bytes=a["report_bytes"], commit=a["commit"],
            subphase=a.get("subphase"), attempt=a.get("attempt"), name=a["agent_type"] or (AGENT_PREFIX + a["role"] if a["role"] else None),
            model=a["model"], model_ref=agent_roles.model_family(a["model"]) if a["model"] else None,
            label=a["label"], report_head=a["report_head"],
            carried_over=not is_coord and carried_over(aid, sink, a["end"])))
        parsed = sink[aid]
        for c in parsed["calls"]:
            run.calls.append(Call(aid, c["ts"], c["model"], c["effort"], c["in"], c["cw"], c["cw1h"], c["cr"], c["out"]))
        for e in parsed["events"]:
            cmd = e.get("cmd") if "cmd" in e else None
            if e["name"] == "Read":
                cmd = str(e["input"].get("file_path") or "")
            kind = tool_kind(e["name"], str(e["input"].get("command") or "") if e["name"] == "Bash" else None)
            merge = bool(is_coord and e["name"] == "Bash" and "merge --ff-only" in str(cmd) and "Fast-forward" in e["text"])
            run.tool_events.append(ToolEvent(
                aid, e["ts"], e["end"], e["name"], kind, bound(cmd) if cmd else None, e["exit"], e["error"],
                len(e["text"].encode()), bool(e["bash_edit"]) if "bash_edit" in e else None,
                bool(e.get("full_suite")), bool(e.get("timeout_kill")), merge, list(e.get("bash_edit") or [])))
        run.signals += _signals(aid, parsed)
    for d in rep["dispatches"]:
        run.messages.append(Message(d["ts"], "coordinator", d.get("agent"), None, d["prompt_bytes"],
                                    text=bound(f"{d['role']}: {d['description']}")))
    for a in rep["agents"]:
        run.messages.append(Message(a.get("returned"), a["key"], "coordinator", a["report_tag"], a["report_bytes"],
                                    text=bound(a["report_head"])))
    if qdir:
        for r in sorted(load_jsonl(qdir / "quota_history.jsonl"), key=lambda r: float(r.get("ts") or 0)):
            ts = float(r.get("ts") or 0)
            if run.start is not None and run.end is not None and run.start - 60 <= ts <= run.end + 3600:
                for pool in ("five_hour", "seven_day"):
                    w = r.get(pool) or {}
                    if w.get("used") is not None:
                        run.quota_samples.append(QuotaSample(ts, pool, 100.0 - float(w["used"]), w.get("resets_at"),
                                                             "status_line"))
    return run


def ledger_session(path: Path, *, qdir: Path | None = None, repo: Path | None = None) -> tuple[dict[str, Any], Run]:
    sink: dict[str, Any] = {}
    rep = collect_session(path, qdir=qdir, repo=repo, sink=sink)
    return rep, build_ledger(path, rep, sink, qdir=qdir)
