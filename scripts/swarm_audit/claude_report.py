"""Claude Code report rules and rendering: anomaly findings, Markdown report and timelines.

Consumes the per-agent summaries from ``swarm_audit.adapters.claude`` (A3 moves these rules onto the
ledger and merges them with the Antigravity rules).
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from claude_watchdog import MAX_REPORT_BYTES  # noqa: E402
from swarm_audit.adapters.claude import (  # noqa: E402
    AGENT_PREFIX, HARNESS, LONG_KILL_SECS, SLOW_LIST_MIN_SECS, collect_session, ctx_of, dur, hms, ktok, load_jsonl,
    parse_transcript,
)

SEV_ORDER = {"P0": 0, "P1": 1, "P2": 2}


def analyze_session(path: Path, *, qdir: Path | None = None, repo: Path | None = None,
                    sink: dict[str, Any] | None = None) -> dict[str, Any]:
    rep = collect_session(path, qdir=qdir, repo=repo, sink=sink)
    rep["findings"] = findings(rep)
    return rep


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
