#!/usr/bin/env python3
"""Deterministic Stage-1 forensic analyzer for Claude Code Arkhe coordinator runs (swarm audit).

Reads one Claude Code session transcript (`~/.claude/projects/<repo>/<session>.jsonl`), every
subagent transcript beside it (`<session>/subagents/agent-*.jsonl` + `.meta.json`), and the watchdog's
quota history (`$ARKHE_CLAUDE_WATCHDOG_DIR/quota_history.jsonl`). It prints a compact report: wall-clock
split, per-agent and per-model weighted tokens (the watchdog's own `call_wtok`), EOQ bound checks,
dispatch timeline with attempt numbers, slow/killed commands, watchdog alerts, hook denials, gate
`*_FAIL` lines and ranked anomalies. It spends zero model tokens; read its output, not transcripts.

Usage:
  python3 scripts/claude_swarm_audit.py --list
  python3 scripts/claude_swarm_audit.py [--session <id-or-prefix>] [--repo /workspaces/arkhe]
  python3 scripts/claude_swarm_audit.py --session <id> --timeline <agent-id-prefix|coordinator>
  python3 scripts/claude_swarm_audit.py --session <id> --json
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import sys
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
from claude_watchdog import MAX_REPORT_BYTES, call_wtok  # noqa: E402
from repo_structure import scan_repo_structure  # noqa: E402

HARNESS = "claude"
AGENT_PREFIX = "arkhe-claude-"
IDLE_GAP_SECS = 60.0
CACHE_MISS_MIN_CTX = 20_000
CACHE_MISS_RETAINED = 0.5
LONG_KILL_SECS = 900.0
SLOW_LIST_MIN_SECS = 120.0
TIMEOUT_EXITS = {124, 137, 143}
ALERT_LINE_RE = re.compile(r"(?m)^\s*(?:[A-Za-z]+(?::[A-Za-z]+)? )?(?:hook error:\s*)?\[(W\d+[A-Z0-9_]*)\]")
HOOK_ERROR_RE = re.compile(r"^\s*(?:[A-Za-z]+(?::[A-Za-z]+)? )?hook error:")
FAIL_RE = re.compile(r"\b([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*_FAIL)\b")
TAG_RE = re.compile(r"^\s*\[([a-z0-9][a-z0-9-]*)\]")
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
FORBIDDEN_COORD_READ_RE = re.compile(r"(?:^|/)(?:src|tests)/|(?:^|/)docs/milestone_")
CARGO_VALUE_FLAGS = {"-p", "--package", "-j", "--jobs", "--features", "-F", "--target", "--manifest-path",
                     "--profile", "--target-dir", "--color", "--message-format", "-Z", "--config"}
CARGO_SCOPE_FLAGS = {"--lib", "--test", "--doc", "--bin", "--bins", "--bench", "--benches", "--example",
                     "--examples", "--tests"}
SEV_ORDER = {"P0": 0, "P1": 1, "P2": 2}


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


def hms(epoch: float | None) -> str:
    if epoch is None:
        return "?"
    return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%H:%M:%S")


def dur(secs: float | None) -> str:
    if secs is None:
        return "?"
    secs = int(round(secs))
    if secs < 60:
        return f"{secs}s"
    if secs < 3600:
        return f"{secs // 60}m{secs % 60:02d}s"
    return f"{secs // 3600}h{(secs % 3600) // 60:02d}m"


def ktok(n: float) -> str:
    return f"{n / 1000:.1f}K" if n < 100_000 else f"{n / 1000:.0f}K"


def content_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(str(c.get("text", "")) for c in content if isinstance(c, dict))
    return ""


# ---------------------------------------------------------------- command classification


def is_full_cargo_suite(cmd: str) -> bool:
    """True when a shell command runs an unscoped, unfiltered `cargo test` (the verifier's job)."""
    for segment in re.split(r"&&|\|\||;|\|", cmd):
        try:
            toks = shlex.split(segment)
        except ValueError:
            toks = segment.split()
        for i in range(len(toks) - 1):
            if toks[i] == "cargo" and toks[i + 1] == "test":
                rest = toks[i + 2:]
                if "--" in rest:
                    rest = rest[: rest.index("--")]
                skip = False
                scoped = False
                for tok in rest:
                    if skip:
                        skip = False
                        continue
                    if re.match(r"^\d*[<>]", tok):  # redirection, e.g. 2>&1 or > log (target follows)
                        skip = re.fullmatch(r"\d*[<>]{1,2}", tok) is not None
                        continue
                    flag = tok.split("=", 1)[0]
                    if flag in CARGO_SCOPE_FLAGS:
                        scoped = True
                    elif flag in CARGO_VALUE_FLAGS and "=" not in tok:
                        skip = True
                    elif not tok.startswith("-"):
                        scoped = True  # positional test-name filter
                if not scoped:
                    return True
    return False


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
                    pending[str(c.get("id"))] = {"ts": ts, "name": c.get("name"), "input": inp, "id": c.get("id")}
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
                    "secs": (ts - use["ts"]) if ts and use["ts"] else None,
                    "error": bool(c.get("is_error")),
                    "exit": exit_code,
                    "text": text,
                })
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
    weights = agent_roles.load_registry()["harnesses"][HARNESS]["token_weights"]
    tok = {k: sum(c[k] for c in calls) for k in ("in", "cw", "cw1h", "cr", "out")}
    models = Counter(c["model"] for c in calls if c["model"])
    model = models.most_common(1)[0][0] if models else (meta or {}).get("model")
    efforts = Counter(c["effort"] for c in calls if c["effort"])
    ttl = "1h" if tok["cw1h"] else ("5m" if tok["cw"] else None)
    bounds = _bounds(model, ttl)
    tools = Counter(e["name"] for e in parsed["events"])
    first_edit = next((e for e in parsed["events"] if e["name"] in ("Edit", "Write", "MultiEdit", "NotebookEdit")
                       and not e["error"]), None)
    ctx_at_first_edit = None
    if first_edit:
        before = [c for c in calls if c["ts"] and first_edit["ts"] and c["ts"] <= first_edit["ts"]]
        ctx_at_first_edit = ctx_of(before[-1]) if before else None
    misses = []
    for prev, cur in zip(calls, calls[1:]):
        pctx = ctx_of(prev)
        wrote = cur["cw"] + cur["cw1h"]
        if pctx >= CACHE_MISS_MIN_CTX and wrote >= CACHE_MISS_MIN_CTX and cur["cr"] < CACHE_MISS_RETAINED * pctx:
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
        e["bash_edit"] = [f for f in files if GUARDED_PATH_RE.search(" " + f)] if SHELL_WRITE_RE.search(cmd) else []
    report = parsed["handback"]
    if report is None and parsed["texts"]:
        report = parsed["texts"][-1][1]
    tag_m = TAG_RE.match(report or "")
    end = parsed["last_ts"]
    first_call = calls[0]["ts"] if calls else None
    start = start or first_call
    cg = sum(n for t, n in tools.items() if "codegraph" in t)
    shell_reads = sum(1 for e in bash if re.match(r"\s*(?:sed -n|cat |head |tail |grep |rg )", e["cmd"]))
    return {
        "key": key, "label": label, "role": role, "agent_type": agent_type, "model": model,
        "efforts": dict(efforts), "registry_effort": (agent_roles.role(role).get("effort") if role else None),
        "ttl": ttl, "bounds": {k: bounds.get(k) for k in ("target_warmup_ctx", "target_ctx", "max_ctx")},
        "start": start, "end": end, "secs": (end - start) if end and start else None,
        "calls": len(calls), "tok": tok, "wtok": int(call_wtok(tok, weights)),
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


def analyze_session(path: Path, *, qdir: Path | None = None, repo: Path | None = None) -> dict[str, Any]:
    main = parse_transcript(load_jsonl(path))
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
    weights = agent_roles.load_registry()["harnesses"][HARNESS]["token_weights"]
    for a in [coord, *agents]:
        fam = agent_roles.model_family(a["model"] or "unknown")
        m = by_model.setdefault(fam, {"in": 0, "cw": 0, "cw1h": 0, "cr": 0, "out": 0})
        for k in m:
            m[k] += a["tok"][k]
    models = {}
    for fam, tok in by_model.items():
        w = call_wtok(tok, weights)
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
    rep["findings"] = findings(rep)
    return rep


# ---------------------------------------------------------------- anomaly rules


def findings(rep: dict[str, Any]) -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []

    def add(sev: str, code: str, who: str, text: str, wtok: int = 0, secs: float = 0.0) -> None:
        out.append({"sev": sev, "code": code, "agent": who, "text": text, "waste_wtok": int(wtok),
                    "waste_secs": int(secs)})

    everyone = [rep["coordinator"], *rep["agents"]]
    for a in everyone:
        who = f"{(a['agent_type'] or a['role'] or 'main').removeprefix(AGENT_PREFIX)}:{a['key'][:8]}"
        for e in a["bash"]:
            if e["timeout_kill"] and (e["secs"] or 0) >= LONG_KILL_SECS:
                add("P0", "TIMEOUT_KILL", who, f"`{e['cmd'][:90]}` killed after {dur(e['secs'])} "
                    f"(exit {e['exit']}); verdict lost, wall-clock burned.", secs=e["secs"] or 0)
            elif e["timeout_kill"]:
                add("P2", "TIMEOUT_KILL", who, f"`{e['cmd'][:90]}` killed after {dur(e['secs'])}.",
                    secs=e["secs"] or 0)
        edits = [e for e in a["bash"] if e["bash_edit"]]
        if edits and a["role"] in ("implementation-worker", "senior-scientist", "chief-scientist", "verifier"):
            files = sorted({f for e in edits for f in e["bash_edit"]})
            add("P0", "BASH_EDIT_BYPASS", who, f"{len(edits)} shell command(s) rewrote guarded files "
                f"({', '.join(files[:5])}); Edit/Write guard hooks (W3/W4/W12) never saw them.")
        suites = [e for e in a["bash"] if e["full_suite"]]
        if a["role"] == "implementation-worker" and suites:
            add("P2", "WORKER_FULL_SUITE", who, f"{len(suites)} unscoped `cargo test` run(s), "
                f"{dur(sum(e['secs'] or 0 for e in suites))} total; the verifier owns the authoritative pass.",
                secs=sum(e["secs"] or 0 for e in suites))
        for m in a["cache_misses"]:
            add("P1" if m["waste_wtok"] >= 50_000 else "P2", "COLD_CACHE", who,
                f"cache rewrite of {ktok(m['rewritten'])} at {hms(m['ts'])} after a {dur(m['gap'])} gap "
                f"(ttl {a['ttl']}).", wtok=m["waste_wtok"])
        for c in a["compactions"]:
            add("P1", "COMPACTION", who, f"compaction at {hms(c['ts'])} ({c['trigger']}, {c['pre_tokens']} tok).")
        cap = a["bounds"].get("max_ctx")
        if cap and a["peak_ctx"] > cap:
            add("P1", "CTX_OVER_MAX", who, f"peak {ktok(a['peak_ctx'])} > max {ktok(cap)} ({a['model']}).")
        warm = a["bounds"].get("target_warmup_ctx")
        if warm and a is not rep["coordinator"] and a["ctx_at_first_edit"] and a["ctx_at_first_edit"] > warm:
            add("P2", "WARMUP_HIGH", who, f"{ktok(a['ctx_at_first_edit'])} context before first edit "
                f"(target {ktok(warm)}).")
        drift = [e for e in a["efforts"] if a["registry_effort"] and e != a["registry_effort"]]
        if drift:
            add("P2", "EFFORT_DRIFT", who, f"ran at effort {'/'.join(drift)}; registry says "
                f"{a['registry_effort']}.")
        if a["role"]:
            ok, detail = agent_roles.check_model(a["agent_type"] or AGENT_PREFIX + a["role"],
                                                 agent_roles.model_family(a["model"] or ""), harness=HARNESS,
                                                 strict=False) if a["model"] else (True, "")
            if not ok:
                add("P0", "MODEL_DRIFT", who, f"ran on {a['model']} ({detail}).")
        if a is not rep["coordinator"] and a["report_bytes"] > MAX_REPORT_BYTES:
            add("P2", "REPORT_SIZE", who, f"report {a['report_bytes']:,} B > {MAX_REPORT_BYTES:,} B.")
        for d in a["hook_denials"]:
            add("P1", "HOOK_DENIAL", who, d["text"][:200])
        if a["refusals"]:
            add("P1", "HARNESS_REFUSAL", who, f"x{len(a['refusals'])}: {a['refusals'][0]['text'][:200]}")
        for code, n in a["fails"].items():
            add("P2", "GATE_FAIL", who, f"{code} x{n} in tool output.")
        if a["role"] in ("implementation-worker", "senior-scientist", "verifier") and a["file_reads"] >= 8 \
                and a["codegraph_calls"] * 4 < a["file_reads"]:
            add("P2", "LOW_CODEGRAPH", who, f"{a['file_reads']} Read/sed/cat/grep reads vs "
                f"{a['codegraph_calls']} codegraph calls.")
    for a in rep["agents"]:
        who = f"{(a['agent_type'] or '').removeprefix(AGENT_PREFIX)}:{a['key'][:8]}"
        if a["role"] == "implementation-worker" and a["report_tag"] != "done":
            add("P1", "FAILED_ATTEMPT", who, f"attempt {a['attempt'] or '?'} ended "
                f"[{a['report_tag']}] after {dur(a['secs'])}: {a['report_head'][:120]}",
                wtok=a["wtok"], secs=a["secs"] or 0)
        if a["attempt"] and a["attempt"].split("/")[0] == a["attempt"].split("/")[1]:
            add("P1", "ATTEMPT_BUDGET_EXHAUSTED", who, f"dispatched on the last attempt ({a['attempt']}) "
                f"for subphase {a['subphase']}.")
    coord = rep["coordinator"]
    if rep["coordinator_role"]:
        if rep["coord_forbidden_reads"]:
            add("P2", "COORD_CONTRACT_READ", "coordinator", "read " + ", ".join(rep["coord_forbidden_reads"][:4]))
        first_disp = rep["dispatches"][0] if rep["dispatches"] else None
        if first_disp and first_disp["coord_ctx"] and coord["bounds"].get("target_warmup_ctx") \
                and first_disp["coord_ctx"] > coord["bounds"]["target_warmup_ctx"]:
            ctxs = [d["coord_ctx"] for d in rep["dispatches"] if d["coord_ctx"]]
            step = (ctxs[-1] - ctxs[0]) / (len(ctxs) - 1) if len(ctxs) > 1 else 0
            cap = coord["bounds"].get("max_ctx") or 0
            room = f"; at ~{ktok(step)} per dispatch cycle the {ktok(cap)} cap allows ~{int((cap - ctxs[0]) / step)} " \
                "dispatches per coordinator session" if step > 0 and cap > ctxs[0] else ""
            add("P1", "COORD_WARMUP", "coordinator", f"{ktok(first_disp['coord_ctx'])} context at first dispatch "
                f"(warmup target {ktok(coord['bounds']['target_warmup_ctx'])}){room}.")
        for d in rep["dispatches"]:
            if d["prompt_bytes"] > MAX_REPORT_BYTES:
                add("P2", "BRIEF_SIZE", "coordinator", f"{d['role']} dispatch {d['description']!r} carried a "
                    f"{d['prompt_bytes']:,} B prompt > {MAX_REPORT_BYTES:,} B; offload the brief to a scratch file.")
        merged_after = [m["ts"] for m in rep["merges"]]
        verifiers = [a["start"] for a in rep["agents"] if a["role"] == "verifier"]
        if merged_after and not any(v and v > merged_after[-1] for v in verifiers):
            add("P1", "NO_VERIFIER", "coordinator", f"{len(merged_after)} merge(s); no verifier dispatched "
                "after the last one.")
        escalations = [a for a in rep["agents"] if a["report_tag"] == "escalation"]
        seniors = [a["start"] for a in rep["agents"] if a["role"] == "senior-scientist"]
        for esc in escalations:
            nxt = next((a for a in rep["agents"] if a["start"] and esc["returned"] and a["start"] > esc["returned"]), None)
            if nxt and nxt["role"] == "chief-scientist" and not any(s and esc["returned"] and s > esc["returned"]
                                                                   and s < nxt["start"] for s in seniors):
                add("P2", "ROUTING_SKIPPED_L1", "coordinator", f"worker {esc['key'][:8]} escalation went straight "
                    "to the Chief Scientist without a Senior Scientist triage.")
    if rep["wall"]["idle_no_agent"] and rep["wall"]["idle_no_agent"] > 600:
        add("P2", "IDLE_NO_AGENT", "coordinator", f"{dur(rep['wall']['idle_no_agent'])} with no agent running.",
            secs=rep["wall"]["idle_no_agent"])
    out.sort(key=lambda f: (SEV_ORDER[f["sev"]], -f["waste_secs"], -f["waste_wtok"]))
    return out


# ---------------------------------------------------------------- rendering


def _short(a: dict[str, Any]) -> str:
    return (a["agent_type"] or a["role"] or "main").removeprefix(AGENT_PREFIX)


def render(rep: dict[str, Any]) -> str:
    w = rep["wall"]
    coord = rep["coordinator"]
    lines = [f"# Claude swarm audit — session `{rep['session']}`", ""]
    lines.append(f"- Coordinator: `{coord['agent_type'] or 'main'}` role={rep['coordinator_role'] or 'none'} "
                 f"model={coord['model']} effort={coord['efforts']} (registry {coord['registry_effort']})")
    lines.append(f"- Window: {hms(rep['start'])} → {hms(rep['end'])} UTC, span {dur(w['span'])}; "
                 f"coordinator active {dur(w['coord_active'])}, waiting on agents "
                 f"{dur(w['coord_idle_waiting_on_agents'])}, idle with no agent {dur(w['idle_no_agent'])}")
    if rep["cost"]:
        lines.append(f"- Claude Code cost-state: ${rep['cost']['totalCostUSD']:.2f} "
                     f"(API time {dur((rep['cost']['totalAPIDuration'] or 0) / 1000)})")
    q = rep["quota"]
    if q:
        parts = []
        for win, lab in (("five_hour", "5h"), ("seven_day", "7d")):
            if win in q:
                d = q[win]
                delta = "reset crossed" if d["reset_crossed"] else f"+{d['delta']:.0f} pts"
                parts.append(f"{lab} used {d['start_used']}%→{d['end_used']}% ({delta})")
        est = sum(m["est_quota_pts"] or 0 for m in rep["models"].values())
        lines.append(f"- Observed quota, readings {hms(q['first_ts'])}→{hms(q['last_ts'])} ({q['samples']} samples, "
                     f"longest blind gap {dur(q['max_gap_secs'])}): " + "; ".join(parts)
                     + f"; registry priors predicted {est:.1f} 5h pts / {est / 3.4:.1f} 7d pts")
    lines.append(f"- Prompt: {rep['prompt'][:240]!r}")
    lines += ["", "## Tokens by model", "",
              "| Model | uncached | cache write 5m | cache write 1h | cache read | output | wtok | est. quota pts |",
              "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for fam, m in sorted(rep["models"].items(), key=lambda kv: -kv[1]["wtok"]):
        t = m["tok"]
        lines.append(f"| {fam} | {t['in']:,} | {t['cw']:,} | {t['cw1h']:,} | {t['cr']:,} | {t['out']:,} | "
                     f"{m['wtok']:,} | {m['est_quota_pts']} |")
    lines += ["", "## Agents", "",
              "| # | Agent | Role / task | Model, effort | Start | Dur | Calls | First→edit→peak ctx (max) | wtok |"
              " Bash time | Tools R/E/B/CG | Err | Report |",
              "| ---: | :--- | :--- | :--- | :--- | ---: | ---: | :--- | ---: | ---: | :--- | ---: | :--- |"]
    for i, a in enumerate([coord, *rep["agents"]]):
        t = a["tools"]
        edits = sum(t.get(k, 0) for k in ("Edit", "Write", "MultiEdit"))
        att = f" {a.get('subphase') or ''} {a.get('attempt') or ''}".rstrip()
        lines.append(
            f"| {i} | {a['key'][:8]} | {_short(a)}{att}: {a['label'][:48]} | {agent_roles.model_family(a['model'] or '?')}"
            f" {'/'.join(a['efforts']) or '?'} {a['ttl'] or ''} | {hms(a['start'])} | {dur(a['secs'])} | {a['calls']} | "
            f"{ktok(a['first_ctx'])}→{ktok(a['ctx_at_first_edit']) if a['ctx_at_first_edit'] else '-'}→"
            f"{ktok(a['peak_ctx'])} ({ktok(a['bounds']['max_ctx']) if a['bounds'].get('max_ctx') else '?'}) | "
            f"{a['wtok']:,} | {dur(a['bash_secs'])} | {t.get('Read', 0)}/{edits}/{t.get('Bash', 0)}/"
            f"{a['codegraph_calls']} | {a['tool_errors']} | "
            f"{('[' + a['report_tag'] + ']') if a['report_tag'] else '-'} {a['report_bytes']:,} B |")
    lines += ["", "## Dispatch timeline", ""]
    returns = {a["key"]: a for a in rep["agents"]}
    for d in rep["dispatches"]:
        a = returns.get(d.get("agent") or "", {})
        lines.append(f"- {hms(d['ts'])} → `{(d['agent_type'] or '').removeprefix(AGENT_PREFIX)}` "
                     f"{d['description']!r} subphase={d['subphase']} attempt={d['attempt']} brief={d['prompt_bytes']} B "
                     f"coord_ctx={ktok(d['coord_ctx'] or 0)}; returned {hms(a.get('returned'))} "
                     f"[{a.get('report_tag')}] {str(a.get('report_head', ''))[:110]!r}")
    for m in rep["merges"]:
        lines.append(f"- {hms(m['ts'])} merge: `{m['cmd'][:110]}`")
    slow = sorted(((a, e) for a in [coord, *rep["agents"]] for e in a["bash"] if (e["secs"] or 0) >= SLOW_LIST_MIN_SECS),
                  key=lambda x: -(x[1]["secs"] or 0))
    if slow:
        lines += ["", f"## Slow commands (>= {int(SLOW_LIST_MIN_SECS)} s)", ""]
        for a, e in slow[:12]:
            flags = ",".join(f for f in ("timeout_kill", "full_suite", "bash_edit") if e[f])
            lines.append(f"- {dur(e['secs'])} {_short(a)}:{a['key'][:8]} exit={e['exit']} {flags} "
                         f"`{e['cmd'][:140].replace(chr(10), ' ')}`")
    alerts = [(a, code, n) for a in [coord, *rep["agents"]] for code, n in a["alerts"].items()]
    if alerts:
        lines += ["", "## Watchdog alerts delivered", ""]
        for a, code, n in alerts:
            lines.append(f"- {_short(a)}:{a['key'][:8]} `{code}` x{n}: {a['alert_examples'].get(code, '')[:160]}")
    lines += ["", "## Anomalies (ranked)", ""]
    if not rep["findings"]:
        lines.append("- none")
    for f in rep["findings"]:
        waste = []
        if f["waste_secs"]:
            waste.append(dur(f["waste_secs"]))
        if f["waste_wtok"]:
            waste.append(f"{f['waste_wtok']:,} wtok")
        lines.append(f"- **{f['sev']} {f['code']}** ({f['agent']}) {f['text']}"
                     + (f" — waste: {', '.join(waste)}" if waste else ""))
    if rep["stop_text"]:
        lines += ["", "## Coordinator's final message (head)", "", "> " + rep["stop_text"][:500].replace("\n", " ")]
    if rep["structure"]:
        s = rep["structure"]
        lines += ["", "## Repository structure (shared scan)", "",
                  f"- src Rust {s['src_rust_bytes'] // 1024} KB; verify_m* silos {s['verify_silo_pct']}%; "
                  f"holdout guard defs {s['holdout_guard_defs']}; exploratory CLIs {', '.join(s['exploratory_clis']) or 'none'}",
                  f"- Monoliths: " + ", ".join(f"{m['path']} ({m['prod_lines']}+{m['inline_test_lines']}t L)"
                                              for m in s["monolith_rs"][:6]),
                  f"- Docs > 46 KB: {', '.join(d['path'] for d in s['truncating_docs']) or 'none'}; "
                  f"large scripts: {', '.join(p['path'] for p in s['large_scripts']) or 'none'}; "
                  f"deletable evidence JSON {s['deletable_evidence_jsons']}"]
    return "\n".join(lines) + "\n"


def render_timeline(rep: dict[str, Any], who: str, path: Path) -> str:
    if who == "coordinator":
        tpath = path
    else:
        hits = list((path.with_suffix("") / "subagents").glob(f"agent-{who}*.jsonl"))
        if len(hits) != 1:
            raise SystemExit(f"AUDIT_FAIL agent {who!r} matched {len(hits)} transcripts")
        tpath = hits[0]
    parsed = parse_transcript(load_jsonl(tpath))
    rows: list[tuple[float, str]] = []
    for c in parsed["calls"]:
        rows.append((c["ts"] or 0, f"call ctx={ktok(ctx_of(c))} cw={c['cw'] + c['cw1h']:,} cr={c['cr']:,} out={c['out']:,}"))
    for e in parsed["events"]:
        inp = e["input"]
        arg = inp.get("command") or inp.get("file_path") or inp.get("query") or inp.get("description") or ""
        tail = e["text"].strip().replace("\n", " ")[-140:]
        flag = "ERR " if e["error"] else ""
        rows.append((e["ts"] or 0, f"{flag}{e['name']} {dur(e['secs'])} exit={e['exit']} "
                     f"`{str(arg)[:120].replace(chr(10), ' ')}` => {tail}"))
    for ts, text in parsed["texts"]:
        rows.append((ts or 0, "TEXT " + text.strip().replace("\n", " ")[:160]))
    rows.sort(key=lambda r: r[0])
    return "\n".join(f"{hms(ts)} {text}" for ts, text in rows) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--projects-dir", type=Path, help="Claude Code transcript folder for the repository")
    parser.add_argument("--repo-root", type=Path, default=agent_roles.REPO_ROOT,
                        help="repository whose transcripts to read (default: this repository)")
    parser.add_argument("--watchdog-dir", type=Path, default=None, help="claude_watchdog state dir")
    parser.add_argument("--list", action="store_true", help="list sessions, newest first")
    parser.add_argument("--all", action="store_true",
                        help="replay: one line of finding counts per session with arkhe agents (zero model tokens)")
    parser.add_argument("--session", help="session ID or unique prefix (default: latest run with arkhe agents)")
    parser.add_argument("--repo", type=Path, help="also run the shared repository structural scan on this path")
    parser.add_argument("--timeline", metavar="AGENT", help="print one agent's call/tool timeline (or 'coordinator')")
    parser.add_argument("--json", action="store_true", help="print the full report as JSON")
    args = parser.parse_args(argv)
    pdir = args.projects_dir or projects_dir(args.repo_root)
    if not pdir.is_dir():
        print(f"AUDIT_FAIL no Claude Code transcripts at {pdir}", file=sys.stderr)
        return 1
    if args.list:
        print("| Session | Last | First | Coordinator | arkhe agents | other agents | MB |")
        print("| :--- | :--- | :--- | :--- | ---: | ---: | ---: |")
        for s in list_sessions(pdir):
            day = datetime.fromtimestamp(s["last"], tz=timezone.utc).strftime("%Y-%m-%d %H:%M") if s["last"] else "?"
            first = datetime.fromtimestamp(s["first"], tz=timezone.utc).strftime("%Y-%m-%d %H:%M") if s["first"] else "?"
            print(f"| {s['id']} | {day} | {first} | {'yes' if s['coordinator'] else ''} | {s['agents']} | "
                  f"{s['other_agents']} | {s['bytes'] / 1e6:.1f} |")
        return 0
    if args.all:
        qdir = args.watchdog_dir or watchdog_dir()
        print("| Session | Start | Agents | Findings by code |")
        print("| :--- | :--- | ---: | :--- |")
        for s in list_sessions(pdir):
            if not s["agents"]:
                continue
            r = analyze_session(pdir / f"{s['id']}.jsonl", qdir=qdir)
            codes = Counter(f"{f['sev']} {f['code']}" for f in r["findings"])
            print(f"| {s['id'][:8]} | {hms(r['start'])} | {len(r['agents'])} | "
                  + ", ".join(f"{c} x{n}" if n > 1 else c for c, n in sorted(codes.items())) + " |")
        return 0
    path = resolve_session(pdir, args.session)
    rep = analyze_session(path, qdir=args.watchdog_dir or watchdog_dir(), repo=args.repo)
    if args.timeline:
        sys.stdout.write(render_timeline(rep, args.timeline, path))
    elif args.json:
        print(json.dumps(rep, indent=1, default=str))
    else:
        sys.stdout.write(render(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main())
