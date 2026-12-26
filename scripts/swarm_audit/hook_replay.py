"""Claude Code hook replay (architecture §10).

Feeds historical ``ToolEvent``s (interleaved with ``Call`` context snapshots) from retained Claude
Code Run Ledgers through ``claude_watchdog.pre_tool_use`` and ``claude_watchdog.post_tool_use``,
then diffs replayed decisions against the ledger's recorded ``hook_denial`` signals.
"""

from __future__ import annotations

import re
import sys
from collections import Counter
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
import claude_watchdog as cw  # noqa: E402
from watchdog import claude_dispatch  # noqa: E402
from swarm_audit.ledger import Agent, Run, ToolEvent, list_ledgers, read_ledger  # noqa: E402

ALERT_TAG_RE = re.compile(r"\[(W\d+[A-Z0-9_]*)\]")


def _agent_type(agent: Agent) -> str:
    if agent.name and agent.name.startswith(cw.AGENT_PREFIX):
        return agent.name
    if agent.role:
        try:
            spec = agent_roles.role(agent.role)
            ca = spec.get("claude_agent")
            if isinstance(ca, dict) and ca.get("name"):
                return str(ca["name"])
        except KeyError:
            pass
    return f"{cw.AGENT_PREFIX}worker"


def _tool_input(event: ToolEvent) -> dict[str, Any]:
    tool = event.tool
    if tool == "Bash":
        return {"command": event.cmd or ""}
    if tool in ("Read", "Edit", "Write", "MultiEdit", "NotebookEdit"):
        return {"file_path": event.cmd or ""}
    if tool in ("Agent", "Task"):
        return {"subagent_type": event.cmd or ""}
    return {}


PREFLIGHT_RE = re.compile(r"claude_watchdog\.py\s+preflight\b(?P<args>[^\n;|]*)")


def _replay_preflight(state: dict[str, Any], event: ToolEvent, ts: float) -> None:
    """A preflight is a CLI call, not a hook event: a passing one in the ledger gives its dispatch record."""
    for match in PREFLIGHT_RE.finditer(event.cmd or "") if event.tool == "Bash" and not event.error else ():
        args = match["args"]
        named = re.search(r"--role[ =]+([\w-]+)", args)
        role = agent_roles.resolve_role_name(named[1]) if named else None
        stage = re.search(r"--stage[ =]+(\w+)", args)
        if role:
            try:
                model, effort = claude_dispatch.resolve_dispatch(role, stage[1] if stage else None, "--opt-in" in args)
            except ValueError:
                continue
            claude_dispatch.record_preflight(state, role, model, effort, ts, state.setdefault("dispatch", {}).get(role))


def _decision_kind(out: dict[str, Any] | None) -> str:
    if not out:
        return "allow"
    hso = out.get("hookSpecificOutput") or {}
    if hso.get("permissionDecision") == "deny":
        return "deny"
    if hso.get("updatedInput") is not None:
        return "modify"
    return "note"


def _extract_tags(texts: list[str]) -> list[str]:
    tags: list[str] = []
    for t in texts:
        tags.extend(ALERT_TAG_RE.findall(t))
    return tags


def _ctx_at(calls: list[Any], ts: float | None) -> int:
    if not calls:
        return 0
    best = None
    for c in calls:
        if ts is None or (c.ts is not None and c.ts <= ts):
            best = c
        elif c.ts is not None and c.ts > ts:
            break
    if best is None:
        return 0
    return int(best.in_ + best.cw + best.cw1h + best.cr)


def _historical_denial_match(event: ToolEvent, denials: list[Any], window_secs: float = 5.0) -> Any | None:
    if event.ts is None:
        return None
    for s in denials:
        if s.agent_id == event.agent_id and s.ts is not None and abs(s.ts - event.ts) <= window_secs:
            return s
    return None


def replay_run(run: Run, repo: Path | None = None) -> dict[str, Any]:
    """Replay one Claude Code Run Ledger through ``pre_tool_use`` and ``post_tool_use``."""
    if run.harness != "claude":
        raise ValueError(f"hook replay supports only 'claude' ledgers (got {run.harness!r})")
    repo_root = repo or agent_roles.REPO_ROOT
    state = cw._init_state({})
    agents = {a.agent_id: a for a in run.agents}
    calls_by_agent: dict[str, list[Any]] = {a.agent_id: [] for a in run.agents}
    for c in run.calls:
        calls_by_agent.setdefault(c.agent_id, []).append(c)
    for clist in calls_by_agent.values():
        clist.sort(key=lambda c: c.ts or 0.0)

    denials = [s for s in run.signals if s.type == "hook_denial"]
    matched_hist_ids: set[int] = set()
    events = sorted(run.tool_events, key=lambda e: e.ts or 0.0)

    decisions: Counter[str] = Counter()
    alert_tags: Counter[str] = Counter()
    matched: list[dict[str, Any]] = []
    new_denials: list[dict[str, Any]] = []
    dropped_denials: list[dict[str, Any]] = []
    records: list[dict[str, Any]] = []

    for idx, ev in enumerate(events):
        agent = agents.get(ev.agent_id)
        if not agent:
            continue
        ts = ev.ts if ev.ts is not None else (run.start or 0.0)
        atype = _agent_type(agent)
        inst = cw.get_instance(state, {"agent_type": atype, "agent_id": agent.agent_id,
                                       "model": agent.model_ref or agent.model}, ts)
        if agent.cache_ttl:
            inst["ttl"] = agent.cache_ttl
        inst["last_ctx"] = _ctx_at(calls_by_agent.get(agent.agent_id, []), ts)
        cfg, _ = cw.config_for(inst, repo_root)

        payload: dict[str, Any] = {
            "hook_event_name": "PreToolUse",
            "agent_type": atype,
            "agent_id": agent.agent_id,
            "cwd": str(repo_root),
            "tool_name": ev.tool,
            "tool_input": _tool_input(ev),
            "tool_use_id": f"replay_{idx}",
        }
        _replay_preflight(state, ev, ts)
        before_alerts = len(state["alerts"])
        pre_out = cw.pre_tool_use(inst, payload, state, cfg, ts)
        kind = _decision_kind(pre_out)
        decisions[kind] += 1
        pre_alerts = [a["text"] for a in state["alerts"][before_alerts:]]

        post_payload = {
            **payload,
            "hook_event_name": "PostToolUse",
            "tool_response": {"exit_code": ev.exit, "is_error": bool(ev.error)},
        }
        post_ts = ev.end if ev.end is not None else ts
        post_alerts = cw.post_tool_use(inst, post_payload, state, cfg, post_ts)
        tags = _extract_tags(pre_alerts + post_alerts)
        for tag in tags:
            alert_tags[tag] += 1

        hist = _historical_denial_match(ev, denials)
        rec = {
            "idx": idx,
            "agent_id": agent.agent_id,
            "role": agent.role,
            "ts": ts,
            "tool": ev.tool,
            "cmd": (ev.cmd or "")[:120],
            "decision": kind,
            "tags": tags,
            "hist_denial": bool(hist),
        }
        records.append(rec)
        if hist is not None and id(hist) not in matched_hist_ids:
            matched_hist_ids.add(id(hist))
            if kind == "deny":
                matched.append(rec)
            else:
                dropped_denials.append({**rec, "hist_text": hist.text[:120]})
        elif kind == "deny":
            new_denials.append(rec)

    # Historical denials with no nearby ToolEvent in the ledger.
    for s in denials:
        if id(s) not in matched_hist_ids:
            dropped_denials.append({
                "idx": None, "agent_id": s.agent_id, "role": (agents[s.agent_id].role if s.agent_id in agents else None),
                "ts": s.ts, "tool": None, "cmd": "", "decision": "unmatched", "tags": [],
                "hist_denial": True, "hist_text": s.text[:120],
            })

    return {
        "run_id": run.run_id,
        "harness": run.harness,
        "events": len(records),
        "decisions": dict(sorted(decisions.items())),
        "alert_tags": dict(sorted(alert_tags.items())),
        "historical_denials": len(denials),
        "matched_denials": matched,
        "new_denials": new_denials,
        "dropped_denials": dropped_denials,
    }


def replay_all(run_id_prefix: str | None = None, repo: Path | None = None) -> dict[str, Any]:
    paths = list_ledgers("claude")
    results = []
    for p in paths:
        run = read_ledger(p)
        if run_id_prefix and not run.run_id.startswith(run_id_prefix):
            continue
        results.append(replay_run(run, repo=repo))
    totals = Counter()
    tag_totals = Counter()
    for r in results:
        totals.update(r["decisions"])
        tag_totals.update(r["alert_tags"])
    return {
        "runs": results,
        "run_count": len(results),
        "decisions": dict(sorted(totals.items())),
        "alert_tags": dict(sorted(tag_totals.items())),
        "new_denials": sum(len(r["new_denials"]) for r in results),
        "dropped_denials": sum(len(r["dropped_denials"]) for r in results),
        "matched_denials": sum(len(r["matched_denials"]) for r in results),
    }


def render_markdown(doc: dict[str, Any]) -> str:
    lines = [
        "# Claude Code hook replay",
        "",
        f"- Ledgers replayed: `{doc['run_count']}`",
        f"- Decisions: {doc['decisions'] or '{}'}",
        f"- Historical diff: matched `{doc['matched_denials']}` · new denies `{doc['new_denials']}` · dropped `{doc['dropped_denials']}`",
        "",
        "| Run | Events | Allow | Deny | Modify | Hist denials | Matched | New | Dropped | Alert tags |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |",
    ]
    for r in doc["runs"]:
        d = r["decisions"]
        tags = ", ".join(f"{k} x{v}" if v > 1 else k for k, v in r["alert_tags"].items()) or "-"
        lines.append(
            f"| {r['run_id'][:8]} | {r['events']} | {d.get('allow', 0)} | {d.get('deny', 0)} | "
            f"{d.get('modify', 0)} | {r['historical_denials']} | {len(r['matched_denials'])} | "
            f"{len(r['new_denials'])} | {len(r['dropped_denials'])} | {tags} |"
        )
    if not doc["runs"]:
        lines.append("| - | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | no claude ledgers |")
    for r in doc["runs"]:
        if r["new_denials"]:
            lines += ["", f"## New denials in `{r['run_id'][:8]}`", ""]
            for n in r["new_denials"][:20]:
                lines.append(f"- `{n['role'] or '?'}` `{n['tool']}` `{n['cmd']}` ({', '.join(n['tags']) or 'deny'})")
        if r["dropped_denials"]:
            lines += ["", f"## Dropped historical denials in `{r['run_id'][:8]}`", ""]
            for dr in r["dropped_denials"][:20]:
                lines.append(f"- `{dr['role'] or '?'}` `{dr['tool'] or '-'}` `{dr.get('hist_text', '')}`")
    return "\n".join(lines) + "\n"
