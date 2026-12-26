"""L3 rules: one rule per catalog code, run once on a Run Ledger, producing priced findings (design §6.2).

Severity comes from the catalog's ``severity_rule`` class, never from the rule body. A rule whose
``requires`` capabilities the adapter lacks is reported as "not measurable", never as zero findings.
"""

from __future__ import annotations

import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Iterator

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from claude_watchdog import MAX_REPORT_BYTES  # noqa: E402
from swarm_audit import metrics  # noqa: E402
from swarm_audit.common import FORBIDDEN_COORD_READ_RE, dur, hms, ktok, short_name  # noqa: E402
from swarm_audit.ledger import Run  # noqa: E402

CATALOG_PATH = Path(__file__).with_name("catalog.json")
DEFAULT_REGISTER_PATH = Path(__file__).resolve().parents[2] / "docs" / "instructions" / "efficiency_register.json"
SEV_ORDER = {"P0": 0, "P1": 1, "P2": 2}
WORKER, SENIOR, CHIEF, VERIFIER, COORD = ("implementation-worker", "senior-scientist", "chief-scientist",
                                          "verifier", "coordinator")
EDITING_ROLES = (WORKER, SENIOR, CHIEF, VERIFIER)
LOW_CODEGRAPH_MIN_READS = 8
LOW_CODEGRAPH_RATIO = 4
UNMECHANIZED_MIN_AUDITS = 2
ALERT_CODE_RE = re.compile(r"\[(W\d+[A-Z0-9_]*)\]")


def load_catalog() -> dict[str, dict[str, Any]]:
    return {e["code"]: e for e in json.loads(CATALOG_PATH.read_text())}


def load_register_entries(path: Path | None = None) -> list[dict[str, Any]]:
    target = path or DEFAULT_REGISTER_PATH
    if not target.exists():
        return []
    try:
        doc = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return []
    entries = doc.get("entries")
    return list(entries) if isinstance(entries, list) else []


@dataclass
class Hit:
    agent_id: str
    text: str
    ts: float | None = None
    ref: str = ""
    waste_wtok: int = 0
    waste_secs: float = 0.0
    sev: str | None = None  # only to downgrade below the class severity


class Ctx:
    def __init__(self, run: Run, register_entries: list[dict[str, Any]] | None = None) -> None:
        self.run = run
        self.vs = metrics.views(run)
        self.coord = self.vs.get(run.coordinator_agent or "")
        self.register_entries = register_entries

    def who(self, agent_id: str) -> str:
        v = self.vs.get(agent_id)
        if not v:
            return agent_id
        if agent_id == self.run.coordinator_agent or self.run.harness != "claude":
            return agent_id  # Antigravity ids are member names
        return f"{short_name(v.agent.name or v.agent.role)}:{agent_id[:8]}"

    def with_role(self, *roles: str) -> Iterator[metrics.AgentView]:
        for v in self.vs.values():
            if v.agent.role in roles:
                yield v


Rule = Callable[[Ctx, dict[str, Any]], Iterator[Hit]]
RULES: dict[str, Rule] = {}


def rule(code: str) -> Callable[[Rule], Rule]:
    def deco(fn: Rule) -> Rule:
        RULES[code] = fn
        return fn
    return deco


@rule("TIMEOUT_KILL")
def _timeout(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        for e in v.events:
            if not e.timeout_kill:
                continue
            secs = (e.end - e.ts) if e.end and e.ts else 0.0
            long = secs >= cat["min_secs"]
            yield Hit(v.agent.agent_id, f"`{(e.cmd or '')[:90]}` killed after {dur(secs)} (exit {e.exit})"
                      + ("; verdict lost, wall-clock burned." if long else "."), e.ts,
                      f"tool_event {v.agent.agent_id[:8]} {hms(e.ts)}", waste_secs=secs,
                      sev=None if long else "P2")


@rule("BASH_EDIT_BYPASS")
def _bash_edit(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.with_role(*EDITING_ROLES):
        edits = [e for e in v.events if e.guarded_files]
        if edits:
            files = sorted({f for e in edits for f in e.guarded_files})
            yield Hit(v.agent.agent_id, f"{len(edits)} shell command(s) rewrote guarded files "
                      f"({', '.join(files[:5])}); Edit/Write guard hooks (W3/W4/W12) never saw them.",
                      edits[0].ts, f"tool_event {v.agent.agent_id[:8]} {hms(edits[0].ts)}")


@rule("WORKER_FULL_SUITE")
def _full_suite(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.with_role(WORKER):
        suites = [e for e in v.events if e.full_suite]
        if suites:
            secs = sum((e.end - e.ts) for e in suites if e.end and e.ts)
            yield Hit(v.agent.agent_id, f"{len(suites)} unscoped `cargo test` run(s)"
                      + (f", {dur(secs)} total" if secs else "") + "; the verifier owns the authoritative pass.",
                      suites[0].ts, f"tool_event {v.agent.agent_id[:8]} {hms(suites[0].ts)}", waste_secs=secs)


@rule("CACHE_MISS")
def _cache_miss(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        for m in metrics.cache_misses(v, ctx.run.cache_model, cat):
            yield Hit(v.agent.agent_id, f"{ktok(m['rewritten'])} rewritten at {hms(m['ts'])} after a "
                      f"{dur(m['gap'])} gap ({ctx.run.cache_model} cache"
                      + (f", ttl {v.agent.cache_ttl}" if ctx.run.cache_model == "hard" else "") + ").",
                      m["ts"], f"call {v.agent.agent_id[:8]}#{m['call']}", waste_wtok=m["waste_wtok"])


@rule("COMPACTION")
def _compaction(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    planned_window = agent_roles.load_registry()["harnesses"].get(ctx.run.harness, {}).get("coordinator_compact_window")
    for v in ctx.vs.values():
        cap = int(v.bounds().get("max_ctx") or 0) if v is ctx.coord and planned_window else 0
        for s in v.signals:
            if s.type == "compaction":
                # A person's /compact, or a coordinator's below its ceiling where the harness plans one.
                planned = 0 < int(s.value or 0) <= cap
                if planned or "trigger=manual" in (s.text or ""):
                    continue
                yield Hit(v.agent.agent_id, f"compaction at {hms(s.ts)} ({s.text}).", s.ts,
                          f"signal {v.agent.agent_id[:8]} {hms(s.ts)}")


@rule("CTX_OVER_MAX")
def _ctx_over(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        cap = v.bounds().get("max_ctx")
        if cap and v.peak_ctx > cap:
            yield Hit(v.agent.agent_id, f"peak {ktok(v.peak_ctx)} > max {ktok(cap)} ({v.agent.model}).",
                      None, f"agent {v.agent.agent_id[:8]}")


@rule("WARMUP_HIGH")
def _warmup(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    # A scientist's first edit is its deliverable, so there this would measure the whole session.
    for v in ctx.with_role(WORKER, VERIFIER):
        warm = v.bounds().get("target_warmup_ctx")
        if warm and v.ctx_at_first_edit and v.ctx_at_first_edit > warm:
            yield Hit(v.agent.agent_id, f"{ktok(v.ctx_at_first_edit)} context before first edit "
                      f"(target {ktok(warm)}).", v.first_edit.ts if v.first_edit else None,
                      f"agent {v.agent.agent_id[:8]}")


@rule("EFFORT_DRIFT")
def _effort(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        if not v.agent.role or ctx.run.harness != "claude":
            continue
        want = {effort for _, effort in agent_roles.claude_settings(v.agent.role)}
        drift = [e for e in v.agent.efforts if e not in want]
        if want and drift:
            yield Hit(v.agent.agent_id, f"ran at effort {'/'.join(drift)}; registry allows {'/'.join(sorted(want))}.",
                      None, f"agent {v.agent.agent_id[:8]}")


@rule("MODEL_DRIFT")
def _model(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        a = v.agent
        if not a.role or not a.model_ref or a.model_ref in ("unknown", "?"):
            continue
        ok, detail = agent_roles.check_model(a.name or a.agent_id, a.model_ref, harness=ctx.run.harness, strict=False)
        if not ok:
            yield Hit(a.agent_id, f"ran on {a.model} ({detail}).", None, f"agent {a.agent_id[:8]}")
        elif a.role in (COORD, "watchdog"):  # exempt from model_check, but pinned to their tier
            prefixes = agent_roles.tier_prefixes(a.role, ctx.run.harness)
            if prefixes and not any(a.model_ref.startswith(p) for p in prefixes):
                yield Hit(a.agent_id, f"{a.role} expected {' or '.join(prefixes)}, got {a.model}.", None,
                          f"agent {a.agent_id[:8]}")


@rule("REPORT_SIZE")
def _report_size(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        if v is not ctx.coord and (v.agent.report_bytes or 0) > MAX_REPORT_BYTES:
            yield Hit(v.agent.agent_id, f"report {v.agent.report_bytes:,} B > {MAX_REPORT_BYTES:,} B.",
                      v.agent.end, f"agent {v.agent.agent_id[:8]}")


@rule("HOOK_DENIAL")
def _hook_denial(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        groups: dict[str, list[Any]] = {}
        for s in v.signals:
            if s.type == "hook_denial":
                m = ALERT_CODE_RE.search(s.text)
                groups.setdefault(m.group(1) if m else "", []).append(s)
        for denials in groups.values():  # one finding per agent and watchdog code
            first = denials[0]
            count = f"x{len(denials)}: " if len(denials) > 1 else ""
            yield Hit(v.agent.agent_id, count + first.text[:200], first.ts,
                      f"signal {v.agent.agent_id[:8]} {hms(first.ts)}")


@rule("HARNESS_REFUSAL")
def _refusal(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        refusals = [s for s in v.signals if s.type == "refusal"]
        if refusals:
            yield Hit(v.agent.agent_id, f"x{len(refusals)}: {refusals[0].text[:200]}", refusals[0].ts,
                      f"signal {v.agent.agent_id[:8]} {hms(refusals[0].ts)}")


@rule("GATE_FAIL")
def _gate(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        for s in v.signals:
            if s.type == "gate_fail":
                yield Hit(v.agent.agent_id, f"{s.code} x{s.count} in tool output.", s.ts,
                          f"signal {v.agent.agent_id[:8]} {s.code}")


@rule("LOW_CODEGRAPH")
def _codegraph(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.with_role(WORKER, SENIOR, VERIFIER):
        if v.source_reads >= LOW_CODEGRAPH_MIN_READS and v.codegraph_calls * LOW_CODEGRAPH_RATIO < v.source_reads:
            yield Hit(v.agent.agent_id, f"{v.source_reads} src/ and tests/ reads vs {v.codegraph_calls} "
                      "codegraph calls.", None, f"agent {v.agent.agent_id[:8]}")


@rule("FAILED_ATTEMPT")
def _failed(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.with_role(WORKER):
        a = v.agent
        if a.report_tag != "done":
            waste, note = v.wtok, ""
            if a.report_tag == "checkpoint" or a.carried_over:
                # Work that carries over (a checkpoint, or commits another agent built on) wastes at most one restart.
                fixed = metrics.fixed_cost_wtok(v)
                if fixed is None:
                    note = " (full spend: profile has no fixed cost F)"
                else:
                    waste, note = min(v.wtok, fixed), " (priced at min(spend, one restart F))"
            yield Hit(a.agent_id, f"attempt {a.attempt or '?'} ended [{a.report_tag}] after {dur(v.secs())}{note}: "
                      f"{a.report_head[:120]}", a.end, f"agent {a.agent_id[:8]}", waste_wtok=waste,
                      waste_secs=v.secs() or 0.0)


@rule("ATTEMPT_BUDGET_EXHAUSTED")
def _attempt(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    for v in ctx.vs.values():
        a = v.agent
        if a.attempt and "/" in a.attempt and a.attempt.split("/")[0] == a.attempt.split("/")[1]:
            yield Hit(a.agent_id, f"dispatched on the last attempt ({a.attempt}) for subphase {a.subphase}.",
                      a.start, f"agent {a.agent_id[:8]}")


@rule("COORD_CONTRACT_READ")
def _coord_read(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    if not ctx.coord or ctx.coord.agent.role != COORD:
        return
    seen: list[str] = []
    for e in ctx.coord.events:
        target = e.cmd or ""
        if e.kind == "read" and FORBIDDEN_COORD_READ_RE.search(target) and target not in seen:
            seen.append(target)
    if seen:
        yield Hit(ctx.coord.agent.agent_id, "read " + ", ".join(seen[:4]), None, "agent coordinator")


@rule("COORD_WARMUP")
def _coord_warmup(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    c = ctx.coord
    if not c or c.agent.role != COORD:
        return
    warm, cap = c.bounds().get("target_warmup_ctx"), c.bounds().get("max_ctx") or 0
    spawns = [e for e in c.events if e.kind == "dispatch"]
    ctxs = []
    for i, e in enumerate(spawns):
        if i and spawns[i - 1].error:  # a retry of a denied dispatch is not a cycle
            continue
        before = [x for x in c.calls if x.ts and e.ts and x.ts <= e.ts]
        if before:
            ctxs.append(metrics.ctx_of(before[-1]))
    if warm and ctxs and ctxs[0] > warm:
        grown = [b - a for a, b in zip(ctxs, ctxs[1:]) if b >= a]  # a fall is a compaction, not negative growth
        step = sum(grown) / len(grown) if grown else 0
        room = (f"; at ~{ktok(step)} per dispatch cycle the {ktok(cap)} cap allows "
                f"~{int((cap - ctxs[0]) / step)} dispatches per coordinator session") if step > 0 and cap > ctxs[0] else ""
        w = agent_roles.token_weights(ctx.run.harness, c.agent.model_ref)
        write = w.get("write_1h", w["write"]) if c.agent.cache_ttl == "1h" else w["write"]
        yield Hit(c.agent.agent_id, f"{ktok(ctxs[0])} context at first dispatch (warmup target {ktok(warm)}){room}.",
                  spawns[0].ts, "agent coordinator", waste_wtok=(ctxs[0] - warm) * write)


@rule("BRIEF_SIZE")
def _brief(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    if not ctx.coord or ctx.coord.agent.role != COORD:
        return
    failed = {e.ts for e in ctx.coord.events if e.kind == "dispatch" and e.error}  # a denied one never ran
    for m in ctx.run.messages:
        if m.from_ == "coordinator" and m.bytes > MAX_REPORT_BYTES and m.ts not in failed:
            yield Hit("coordinator", f"{m.text} carried a {m.bytes:,} B prompt > {MAX_REPORT_BYTES:,} B; "
                      "offload the brief to a scratch file.", m.ts, f"message coordinator {hms(m.ts)}")


@rule("NO_VERIFIER")
def _no_verifier(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    if not ctx.coord:
        return
    merges = [e.ts for e in ctx.coord.events if e.merge and e.ts]
    verifiers = [v.agent.start for v in ctx.with_role(VERIFIER) if v.agent.start]
    if merges and not any(t > max(merges) for t in verifiers):
        yield Hit(ctx.coord.agent.agent_id, f"{len(merges)} merge(s); no verifier dispatched after the last one.",
                  max(merges), f"tool_event coordinator {hms(max(merges))}")


# Authorizations only the Chief Scientist can rule on (coordinator.md): headline wording -> the guard that blocks it.
LEVEL2_AUTH = (
    (re.compile(r"size[ -]budget", re.I), {"SIZE_BUDGET_FAIL", "W12_BUDGET"}),
    (re.compile(r"golden", re.I), {"W3_GOLDEN"}),
    (re.compile(r"holdout|closeout|\bseal", re.I), {"W3_HOLDOUT"}),
)


def _needs_level2_auth(v: Any) -> bool:
    """The report's headline names a missing authorization and the agent hit that guard. Both are required, so an
    escalation that only mentions a budget, or that hit a guard among other blockers, still needs Level-1 triage."""
    hit = {s.code for s in v.signals}
    return any(rx.search(v.agent.report_head) and codes & hit for rx, codes in LEVEL2_AUTH)


@rule("ROUTING_SKIPPED_L1")
def _routing(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    if not ctx.coord or ctx.coord.agent.role != COORD:
        return
    agents = sorted((v.agent for v in ctx.vs.values() if v is not ctx.coord and v.agent.start),
                    key=lambda a: a.start or 0)
    seniors = [a.start for a in agents if a.role == SENIOR]
    for esc in (a for a in agents if a.report_tag == "escalation" and a.end):
        if _needs_level2_auth(ctx.vs[esc.agent_id]):
            continue
        nxt = next((a for a in agents if a.start > esc.end), None)
        if nxt and nxt.role == CHIEF and not any(esc.end < s < nxt.start for s in seniors):
            yield Hit("coordinator", f"worker {esc.agent_id[:8]} escalation went straight to the Chief Scientist "
                      "without a Senior Scientist triage.", esc.end, f"agent {esc.agent_id[:8]}")


@rule("IDLE_NO_AGENT")
def _idle(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    secs = metrics.idle_no_agent(ctx.run, ctx.vs)
    if secs > cat["min_secs"]:
        yield Hit("coordinator", f"{dur(secs)} with no agent running.", None, "agent coordinator", waste_secs=secs)


def _occurs(ctx: Ctx, code: str, cat: dict[str, Any], role: str | None) -> bool:
    """The code fires for this role in the audited run; an old register entry alone is not a recurrence."""
    views = (ctx.vs.get(hit.agent_id) for hit in RULES[code](ctx, cat))
    return any(role is None or (v is not None and v.agent.role == role) for v in views)


@rule("UNMECHANIZED_RECURRENCE")
def _unmechanized(ctx: Ctx, cat: dict[str, Any]) -> Iterator[Hit]:
    catalog = load_catalog()
    entries = ctx.register_entries if ctx.register_entries is not None else load_register_entries()
    for e in entries:
        code = str(e.get("code") or "")
        if code == "UNMECHANIZED_RECURRENCE" or code not in catalog:
            continue
        if not str(catalog[code].get("live_detector") or "").startswith("post-hoc only:"):
            continue
        if catalog[code].get("self_signal"):
            continue
        if e.get("status") in ("mechanized", "superseded"):
            continue
        measurable = e.get("measurable_on") or []
        if measurable and ctx.run.harness not in measurable:
            continue
        audits = e.get("audits") or []
        if len(audits) >= UNMECHANIZED_MIN_AUDITS and _occurs(ctx, code, catalog[code], e.get("role")):
            role = e.get("role") or "any"
            yield Hit(
                "coordinator",
                f"{e.get('id', '?')} `{code}` ({role}) recurred across {len(audits)} audits with no live detector.",
                None,
                f"register {e.get('id', '?')}",
            )


def severity(cat: dict[str, Any], hit: Hit, view: metrics.AgentView | None) -> str:
    cls = cat["severity_rule"]
    if hit.sev:
        return hit.sev
    if cls == "integrity":
        return "P0"
    if cls == "contract":
        return "P1"
    if cls == "cost":
        fixed = metrics.fixed_cost_wtok(view) if view else None
        return "P1" if fixed and hit.waste_wtok >= fixed else "P2"
    return "P2"


def evaluate(run: Run, capabilities: set[str],
             register_entries: list[dict[str, Any]] | None = None) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Return ``(findings, not_measurable)``; findings carry the full design §6.2 record, ranked."""
    ctx, catalog = Ctx(run, register_entries=register_entries), load_catalog()
    out: list[dict[str, Any]] = []
    blind: list[dict[str, Any]] = []
    for code, cat in catalog.items():
        missing = sorted(set(cat["requires"]) - capabilities)
        if missing:
            blind.append({"code": code, "missing": missing})
            continue
        for hit in RULES[code](ctx, cat):
            view = ctx.vs.get(hit.agent_id)
            out.append({
                "code": code, "sev": severity(cat, hit, view), "class": cat["class"], "dimension": cat["dimension"],
                "agent_id": hit.agent_id, "agent": ctx.who(hit.agent_id), "role": view.agent.role if view else None,
                "harness": run.harness, "evidence": {"ts": hit.ts, "ref": hit.ref}, "text": hit.text[:200],
                "waste_wtok": int(hit.waste_wtok), "waste_secs": int(hit.waste_secs),
                "live_detector": cat["live_detector"], "remedy": cat["remedy"]})
    out.sort(key=lambda f: (SEV_ORDER[f["sev"]], -f["waste_wtok"], -f["waste_secs"], f["code"], f["agent_id"]))
    return out, blind
