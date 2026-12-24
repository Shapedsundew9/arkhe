"""L2 metrics: per-agent facts derived once from a Run Ledger (harness-neutral, registry numbers only)."""

from __future__ import annotations

import dataclasses
import hashlib
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Iterable

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from swarm_audit.common import wtok, wtok_calls  # noqa: E402,F401
from swarm_audit.ledger import LEDGER_SCHEMA, Agent, Call, Run, Signal, ToolEvent  # noqa: E402
from watchdog.shell_reads import edits_source, shell_read_paths  # noqa: E402
from watchdog.transcript_checks import normalize_read_path  # noqa: E402

ANALYZER_VERSION = "3"
IDLE_GAP_SECS = 60.0
SHELL_TOOLS = ("Bash", "run_command")
TTL_SECS = {"5m": 300.0, "1h": 3600.0}


def is_edit(event: ToolEvent) -> bool:
    """An edit-tool call, or a shell command that writes ``src/`` or ``tests/`` (most Claude workers edit that way)."""
    return not event.error and (event.kind == "edit" or (event.tool in SHELL_TOOLS and edits_source(event.cmd or "")))


def watchdog_default(name: str) -> Any:
    """A live watchdog threshold (its ``WatchdogConfig`` default), so audit and live detector agree."""
    from watchdog.config import WatchdogConfig

    return next(f.default for f in dataclasses.fields(WatchdogConfig) if f.name == name)


def ctx_of(c: Call) -> int:
    return c.in_ + c.cw + c.cw1h + c.cr


def registry_hash() -> str:
    path = agent_roles.REGISTRY_PATH
    return hashlib.sha256(path.read_bytes()).hexdigest()[:12]


def header(run: Run) -> dict[str, Any]:
    return {"analyzer_version": ANALYZER_VERSION, "ledger_schema": LEDGER_SCHEMA, "registry_hash": registry_hash(),
            "harness": run.harness, "run_id": run.run_id, "cache_model": run.cache_model}


@dataclass
class AgentView:
    agent: Agent
    calls: list[Call] = field(default_factory=list)
    events: list[ToolEvent] = field(default_factory=list)
    signals: list[Signal] = field(default_factory=list)

    @property
    def tokens(self) -> dict[str, int]:
        return {k: sum(getattr(c, "in_" if k == "in" else k) for c in self.calls) for k in ("in", "cw", "cw1h", "cr", "out")}

    @property
    def wtok(self) -> int:
        return int(wtok_calls(
            ((c.model or self.agent.model_ref, {"in": c.in_, "cw": c.cw, "cw1h": c.cw1h, "cr": c.cr, "out": c.out})
             for c in self.calls), self.harness))

    harness: str = ""

    @property
    def peak_ctx(self) -> int:
        return max([ctx_of(c) for c in self.calls] + [int(s.value or 0) for s in self.signals if s.type == "compaction"],
                   default=0)

    @property
    def first_edit(self) -> ToolEvent | None:
        return next((e for e in self.events if is_edit(e)), None)

    @property
    def ctx_at_first_edit(self) -> int | None:
        edit = self.first_edit
        if not edit:
            return None
        before = [c for c in self.calls if c.ts and edit.ts and c.ts <= edit.ts]
        return ctx_of(before[-1]) if before else None

    @property
    def shell(self) -> list[ToolEvent]:
        return [e for e in self.events if e.tool in SHELL_TOOLS]

    @property
    def source_reads(self) -> int:
        """Reads of ``src/``/``tests/`` files, as the live ``W10_NO_CODEGRAPH`` detector counts them."""
        repo = agent_roles.REPO_ROOT
        return sum(
            1 for e in self.events
            if e.kind == "read" and normalize_read_path(e.cmd or "", repo).startswith(("src/", "tests/"))
        ) + sum(1 for e in self.shell if shell_read_paths(e.cmd or "", repo))

    @property
    def codegraph_calls(self) -> int:
        return sum(1 for e in self.events if e.kind == "codegraph") + sum(
            1 for e in self.shell if "codegraph" in (e.cmd or ""))

    def secs(self) -> float | None:
        a = self.agent
        return (a.end - a.start) if a.end and a.start else None

    def bounds(self) -> dict[str, Any]:
        a = self.agent
        if not a.model_ref:
            return {}
        try:
            return agent_roles.session_bounds(a.model_ref, self.harness, a.cache_ttl, a.role)
        except (KeyError, ValueError):
            return {}


def views(run: Run) -> dict[str, AgentView]:
    out = {a.agent_id: AgentView(a, harness=run.harness) for a in run.agents}
    for c in run.calls:
        if c.agent_id in out:
            out[c.agent_id].calls.append(c)
    for e in run.tool_events:
        if e.agent_id in out:
            out[e.agent_id].events.append(e)
    for s in run.signals:
        if s.agent_id in out:
            out[s.agent_id].signals.append(s)
    return out


def cache_misses(view: AgentView, cache_model: str, cat: dict[str, Any]) -> list[dict[str, Any]]:
    """Cache misses between consecutive calls, priced ``(w_write - w_cache_read) * rewritten``.

    ``hard`` caches expire at their TTL: a miss is a rewrite after a gap longer than the TTL.
    ``soft`` caches decay with idle time: a miss is a context at or over the watchdog's cache-miss
    floor, after a gap of the slow-command threshold up to ``soft_gap_max_secs``, with retention
    below the watchdog's ratio. Thresholds are the live watchdog's, so audit and W9 agree.
    """
    hard = cache_model == "hard"
    min_ctx = int(cat["hard_min_ctx"]) if hard else int(watchdog_default("cache_miss_ctx_min"))
    ratio = float(cat["hard_max_retained"]) if hard else float(watchdog_default("cache_miss_retention_ratio"))
    soft_min_gap = float(watchdog_default("slow_cmd_runtime_secs"))
    ttl = TTL_SECS.get(view.agent.cache_ttl or "5m", 300.0)
    out = []
    for i, (prev, cur) in enumerate(zip(view.calls, view.calls[1:]), start=1):
        if prev.ts is None or cur.ts is None:
            continue
        pctx, cctx, gap = ctx_of(prev), ctx_of(cur), cur.ts - prev.ts
        rewritten = (cur.cw + cur.cw1h) if hard else cur.in_
        if hard:
            miss = pctx >= min_ctx and rewritten >= min_ctx and cur.cr < ratio * pctx and gap > ttl
        else:
            miss = (pctx >= min_ctx and cctx >= min_ctx and soft_min_gap <= gap <= float(cat["soft_gap_max_secs"])
                    and cur.cr / max(1, cctx) < ratio)
        if not miss:
            continue
        w = agent_roles.token_weights(view.harness, cur.model or view.agent.model_ref)
        w_write = w.get("write_1h", w["write"]) if cur.cw1h else w["write"]
        out.append({"ts": cur.ts, "gap": gap, "ctx": pctx, "rewritten": rewritten, "call": i,
                    "waste_wtok": int(rewritten * (w_write - w["cache_read"]))})
    return out


def idle_no_agent(run: Run, vs: dict[str, AgentView]) -> float:
    """Seconds the coordinator waited with no subagent running (gaps over ``IDLE_GAP_SECS``)."""
    coord = vs.get(run.coordinator_agent or "")
    if not coord:
        return 0.0
    stamps = sorted(t for t in [c.ts for c in coord.calls] + [e.end for e in coord.events] if t)
    spans = sorted((v.agent.start, v.agent.end) for k, v in vs.items()
                   if k != run.coordinator_agent and v.agent.start is not None and v.agent.end is not None
                   and v.agent.end >= v.agent.start)
    busy: list[tuple[float, float]] = []
    for s, e in spans:
        if busy and s <= busy[-1][1]:
            busy[-1] = (busy[-1][0], max(busy[-1][1], e))
        else:
            busy.append((s, e))
    total = overlap = 0.0
    for a, b in zip(stamps, stamps[1:]):
        if b - a > IDLE_GAP_SECS:
            total += b - a
            overlap += sum(max(0.0, min(b, e) - max(a, s)) for s, e in busy)
    return total - overlap


def fixed_cost_wtok(view: AgentView) -> int | None:
    val = view.bounds().get("fixed_cost_wtok")
    return int(val) if val else None


def ref(view: AgentView, kind: str, index: int) -> str:
    return f"{kind} {view.agent.agent_id[:8]}#{index}"


def iter_pairs(items: Iterable[Any]) -> Iterable[tuple[Any, Any]]:
    items = list(items)
    return zip(items, items[1:])
