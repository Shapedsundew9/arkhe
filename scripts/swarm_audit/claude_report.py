"""Claude Code report rendering: Markdown report and timelines over the collected session summaries.

Findings are not computed here: ``swarm_audit.rules`` derives them from the Run Ledger.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from swarm_audit.adapters.claude import (  # noqa: E402
    AGENT_PREFIX, SLOW_LIST_MIN_SECS, collect_session, ctx_of, dur, hms, ktok, load_jsonl, parse_transcript,
)
from swarm_audit.render import findings_section, header_lines  # noqa: E402



def analyze_session(path: Path, *, qdir: Path | None = None, repo: Path | None = None,
                    sink: dict[str, Any] | None = None) -> dict[str, Any]:
    """Collect a session; findings come from ``swarm_audit.rules`` over its Run Ledger (cli / ``audit``)."""
    return collect_session(path, qdir=qdir, repo=repo, sink=sink)


# ---------------------------------------------------------------- rendering


def _short(a: dict[str, Any]) -> str:
    return (a["agent_type"] or a["role"] or "main").removeprefix(AGENT_PREFIX)


def render(rep: dict[str, Any]) -> str:
    w = rep["wall"]
    coord = rep["coordinator"]
    lines = [f"# Claude swarm audit — session `{rep['session']}`", "", *header_lines(rep), ""]
    lines.append(f"- Coordinator: `{coord['agent_type'] or 'main'}` role={rep['coordinator_role'] or 'none'} "
                 f"model={coord['model']} effort={coord['efforts']} (registry {coord['registry_effort']})")
    lines.append(f"- Window: {hms(rep['start'])} → {hms(rep['end'])} UTC, span {dur(w['span'])}; "
                 f"coordinator active {dur(w['coord_active'])}, waiting on agents "
                 f"{dur(w['coord_idle_waiting_on_agents'])}, quota pause {dur(w['quota_pause'])}, idle with no agent {dur(w['idle_no_agent'])}")
    if rep["cost"]:
        lines.append(f"- Claude Code cost-state: ${rep['cost']['totalCostUSD']:.2f} "
                     f"(API time {dur((rep['cost']['totalAPIDuration'] or 0) / 1000)})")
    q = rep["quota"]
    if q:
        parts = []
        for win, lab in (("five_hour", "5h"), ("seven_day", "7d")):
            if win in q:
                d = q[win]
                delta = f"+{d['delta']:.0f} pts" + (" across a reset" if d["reset_crossed"] else "")
                parts.append(f"{lab} used {d['start_used']}%→{d['end_used']}% ({delta})")
        est = sum(m["est_quota_pts"] or 0 for m in rep["models"].values())
        lines.append(f"- Observed quota, readings {hms(q['first_ts'])}→{hms(q['last_ts'])} ({q['samples']} samples, "
                     f"{q['stale_dropped']} stale dropped, "
                     f"longest blind gap {dur(q['max_gap_secs'])}): " + "; ".join(parts)
                     + f"; {'calibrated rates' if rep['calibrated_rates'] else 'registry priors'} predicted {est:.1f} 5h pts / "
                     f"{est / agent_roles.weekly_window_ratio('claude'):.1f} 7d pts")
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
    lines += findings_section(rep)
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
