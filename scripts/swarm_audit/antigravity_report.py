"""Antigravity report rendering: Markdown report, weekly budget and member timelines.

Consumes the swarm summary from ``swarm_audit.adapters.antigravity`` (A3 moves the rules onto the
ledger and merges them with the Claude Code rules).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from swarm_audit.adapters.antigravity import (  # noqa: E402
    EXIT_CODE_RE, fmt_hm, load_json, load_jsonl,
)


def render_markdown(rep: dict[str, Any]) -> str:
    wc = rep["wall_clock"]
    tot = rep["totals"]
    lines: list[str] = []
    lines.append(f"# Swarm Telemetry Report: {rep['title']} (`{rep['swarm_id'][:8]}`)")
    lines.append("")
    lines.append("## 1. Wall-Clock & Stall Breakdown")
    lines.append("")
    if wc["total_s"] > 0:
        act_p = 100.0 * wc["active_s"] / wc["total_s"]
        st_p = 100.0 * wc["stall_s"] / wc["total_s"]
        cd_p = 100.0 * wc["cooldown_s"] / wc["total_s"]
        pr_p = 100.0 * wc["post_reset_wait_s"] / wc["total_s"]
    else:
        act_p = st_p = cd_p = pr_p = 0.0
    lines.append(
        f"- **Span:** `{wc['start']}` -> `{wc['end']}` (**{fmt_hm(wc['total_s'])}** total)"
    )
    lines.append(
        f"- **Active:** `{fmt_hm(wc['active_s'])}` ({act_p:.1f}%) | **Stall:** `{fmt_hm(wc['stall_s'])}` ({st_p:.1f}%) "
        f"[Mandatory 5h cooldown: `{fmt_hm(wc['cooldown_s'])}` ({cd_p:.1f}%), **Avoidable post-reset wait: `{fmt_hm(wc['post_reset_wait_s'])}` ({pr_p:.1f}%)**]"
    )
    lines.append(
        f"- **Totals:** `{tot['calls']:,}` calls (`{tot['compactions']['count']}` compactions) | "
        f"Uncached In: `{tot['unc_in']:,}` | Cached In: `{tot['cache']:,}` | Output: `{tot['out']:,}`"
    )
    lines.append(
        f"- **Measured Pure No-Op Waste (sleep roles):** `{tot['noop_unc_waste']:,}` uncached tokens (**{tot['noop_unc_pct']:.1f}%** of swarm uncached input)"
    )
    if wc["stalls"]:
        lines.append("")
        lines.append("| Stall # | Start (UTC) | End (UTC) | Total | 429? | Reset (UTC) | Cooldown | Avoidable Post-Reset |")
        lines.append("| :--- | :--- | :--- | ---: | :--- | :--- | ---: | ---: |")
        for idx, st in enumerate(wc["stalls"], 1):
            lines.append(
                f"| {idx} | `{st['start']}` | `{st['end']}` | {fmt_hm(st['total_s'])} | "
                f"{'YES' if st['had_429'] else 'no'} | `{st['reset_utc'] or '?'}` | "
                f"{fmt_hm(st['cooldown_s'])} | **{fmt_hm(st['post_reset_wait_s'])}** |"
            )

    if rep["quota"]["burn_rates"]:
        lines.append("")
        lines.append("### Final-20% Quota Burn Rates")
        lines.append("")
        for br in rep["quota"]["burn_rates"]:
            lines.append(
                f"- Reset `{br['reset_utc']}`: `{br['start_pct']}%` -> `{br['end_pct']}%` in `{br['mins']}m` (**{br['pct_per_min']}%/min**)"
            )

    if rep["quota"].get("models_samples") or rep["quota"].get("weekly_caps"):
        lines.append("")
        lines.append("### Quota Timeline, Calibration & Weekly Cap")
        lines.append("")
        lines.append(f"- **Calibrated quota estimate:** `{tot.get('est_quota_pts', 0.0):.1f}` pts across swarm")
        for wc_ev in rep["quota"].get("weekly_caps") or []:
            lines.append(
                f"- **WEEKLY_CAP detected:** `{wc_ev['ts']}` at `{wc_ev['pct']}%` remaining, resets `{wc_ev['resets']}` (`+{wc_ev['hours_until_reset']}h`)"
            )
        for ms in (rep["quota"].get("models_samples") or [])[:12]:
            lines.append(
                f"  - `{ms['ts']}` (`{ms['source']}`): `{ms['pct']}%` remaining (resets `{ms['resets']}`)"
            )
        cfit = rep["quota"].get("calibration_fit")
        if isinstance(cfit, dict) and cfit.get("carbon_to_hydrogen_ratio"):
            lines.append(
                f"- **Empirical fit (neon=2x helium/hydrogen):** helium/hydrogen=`{cfit['hydrogen_pts_per_mwtok']}` pts/Mwtok, "
                f"carbon=`{cfit['carbon_pts_per_mwtok']}` pts/Mwtok (**{cfit['carbon_to_hydrogen_ratio']}x**); "
                f"fit `{cfit['fitted_drops']}` vs obs `{cfit['observed_drops']}`"
            )

    lines.append("")
    lines.append("## 2. Per-Agent Token, Context & Waste Table")
    lines.append("")
    lines.append(
        "| Agent | Model | Calls | CP | Peak Ctx | Uncached In | Cache Hit | Out (Avg) | No-Op Wakes (Unc) | CG / Reads / Edits(err) | Tests |"
    )
    lines.append(
        "| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- | :--- | ---: |"
    )
    for a in rep["agents"]:
        noop_str = f"{a['noop_wakes']}/{a['wakes']} ({a['noop_unc']:,})" if a["wakes"] else "-"
        cg_str = f"{a['cg_mcp']}+{a['cg_cli']} / {a['reads']} / {a['edits']}({a['edit_errs']})"
        unc_str = f"{a['unc_in']:,} (+{a['cp_unc_in']:,} CP)" if a.get("cp_unc_in") else f"{a['unc_in']:,}"
        lines.append(
            f"| `{a['name']}` | `{a['model']}` | {a['calls']} | {a['compactions']} | {a['peak_ctx']:,} | "
            f"{unc_str} | {a['hit_pct']:.1f}% | {a['out']:,} ({a['avg_out']}) | {noop_str} | {cg_str} | {a['cargo_tests']} |"
        )

    lines.append("")
    lines.append("## 3. Per-Model Totals")
    lines.append("")
    lines.append("| Model | Calls | Uncached In | Cached In | Cache Hit | Output |")
    lines.append("| :--- | ---: | ---: | ---: | ---: | ---: |")
    for m, d in rep["models"].items():
        hp = (100.0 * d["cache"] / (d["unc_in"] + d["cache"])) if (d["unc_in"] + d["cache"]) else 0.0
        lines.append(
            f"| `{m}` | {d['calls']} | {d['unc_in']:,} | {d['cache']:,} | {hp:.1f}% | {d['out']:,} |"
        )
    cp_tot = tot["compactions"]
    if cp_tot["count"]:
        cp_hp = (100.0 * cp_tot["cache"] / (cp_tot["unc_in"] + cp_tot["cache"])) if (cp_tot["unc_in"] + cp_tot["cache"]) else 0.0
        lines.append(
            f"| `[CHECKPOINT compactions]` | {cp_tot['count']} | {cp_tot['unc_in']:,} | {cp_tot['cache']:,} | {cp_hp:.1f}% | {cp_tot['out']:,} |"
        )

    lines.append("")
    lines.append("## 4. Board Hygiene, Mid-Body `@mentions` & Operational Friction")
    lines.append("")
    bd = rep["board"]
    lines.append(
        f"- **Board volume:** `{bd['posts']}` posts, `{bd['total_bytes']:,}` bytes "
        f"(oversized `>3KB`: `{bd.get('oversized_count', len(bd['oversized_over_3kb']))}`)"
    )
    lines.append(f"- **Casual mid-body `@mentions`:** `{bd['casual_midbody_mentions']}`")
    lines.append(f"- **Direct line-1 `@mentions`:** `{bd['direct_mentions']}`")
    if rep["friction"]["still_running_after_done"]:
        lines.append(f"- **Unkilled after `[done]`:** `{rep['friction']['still_running_after_done']}`")
    if rep["friction"]["grind_events"]:
        lines.append("- **>=2-Strike Test Grinds Detected:**")
        for ge in rep["friction"]["grind_events"][:10]:
            lines.append(
                f"  - `{ge['agent']}` hit **{ge['streak']} strikes** on `{ge['test']}` (starting step `{ge['step']}` @ `{ge['ts']}`)"
            )
    if rep["friction"]["top_read_files"]:
        lines.append("- **Top Repeatedly-Read Files (normalized across worktrees):**")
        for tf in rep["friction"]["top_read_files"]:
            sz = f", {tf['lines']} lines (~{tf['est_tokens']:,} tok)" if tf["lines"] is not None else ""
            ag_s = f" across {tf['agents']} agents" if tf.get("agents") else ""
            lines.append(f"  - `{tf['path']}`: `{tf['reads']}` reads{ag_s}{sz}")

    pre_over = [
        a for a in rep["agents"]
        if a["name"] != "coordinator"
        and not a["name"].startswith(("monitor", "chief-scientist", "chief_scientist", "senior-scientist", "senior_scientist", "senior-", "verifier", "investigator", "diag-"))
        and "-diag" not in a["name"]
        and "_diag" not in a["name"]
        and a.get("pre_first_edit_ctx", a.get("pre_code_ctx", 0)) > 120_000
    ]
    if pre_over:
        pre_over.sort(key=lambda a: -a.get("pre_first_edit_ctx", a.get("pre_code_ctx", 0)))
        top_pre = ", ".join(
            f"`{a['name']}` ({a.get('pre_first_edit_ctx', a.get('pre_code_ctx', 0)):,})"
            for a in pre_over[:6]
        )
        lines.append(f"- **Pre-First-Edit Context >120K Cap (`{len(pre_over)}` worker(s)):** {top_pre}")

    watchdog_counts = rep["friction"].get("watchdog_alert_counts", {})
    if watchdog_counts:
        alert_summary = ", ".join(f"`{tag}`: {count}" for tag, count in watchdog_counts.items())
        lines.append(f"- **Watchdog W1-W12 alerts:** `{rep['friction'].get('watchdog_alert_total', 0)}` total ({alert_summary})")

    anomalies = rep["friction"].get("anomalies") or []
    if anomalies:
        lines.append(f"- **Ranked Anomalies (`{len(anomalies)}`):**")
        for an in anomalies[:12]:
            lines.append(f"  - **{an['sev']} {an['code']}** (`{an['agent']}`): {an['detail']}")

    cold_heavy = [a for a in rep["agents"] if a.get("cold_calls", 0) >= 3 and a.get("cold_unc_in", 0) >= 100_000]
    if cold_heavy:
        cold_heavy.sort(key=lambda a: -a["cold_unc_in"])
        top_cold = ", ".join(
            f"`{a['name']}` ({a['cold_calls']} cold = {a['cold_unc_in']:,} unc)" for a in cold_heavy[:5]
        )
        lines.append(f"- **Heavy Cold-Cache Wakes (`cac=0`):** {top_cold}")

    mon = next((a for a in rep["agents"] if a["name"] == "monitor"), None)
    if mon and (mon["max_queued_sys_run"] >= 5 or mon["inline_script_bytes"] > 5000):
        lines.append(
            f"- **Watchdog diagnostics:** `max_queued_sys_run={mon['max_queued_sys_run']}`, "
            f"`inline_script_bytes={mon['inline_script_bytes']:,}`"
        )

    rs = rep.get("repo_structure")
    if isinstance(rs, dict):
        lines.append("")
        lines.append("## 5. Repo Structural, Duplication & Doc Token-Drag Scan (`docs/pre_<next>_refactoring_plan.md` Input)")
        lines.append("")
        lines.append(
            f"- **`src/` Rust footprint:** `{rs['src_rust_bytes']:,}` B (`src/verify_*` silos: `{rs['verify_silo_bytes']:,}` B = **{rs['verify_silo_pct']}%**, "
            f"holdout guard defs: `{rs['holdout_guard_defs']}`, exploratory CLIs in `lib.rs`: `{rs['exploratory_clis']}`)"
        )
        if rs["monolith_rs"]:
            lines.append("- **Monoliths / Inline-Test Hotspots (`>1500` prod L or `>400` inline test L):**")
            for m in rs["monolith_rs"][:8]:
                lines.append(
                    f"  - `{m['path']}`: `{m['prod_lines']}L` prod + `{m['inline_test_lines']}L` inline `mod tests` (`{m['bytes']:,}` B ~`{m['est_tokens']:,}` tok)"
                )
        if rs["truncating_docs"]:
            lines.append("- **Active Docs Exceeding `46,080` B `read_file` Cap:**")
            for doc in rs["truncating_docs"]:
                lines.append(
                    f"  - `{doc['path']}`: `{doc['bytes']:,}` B across `{doc['lines']}` lines (`{doc['avg_bytes_per_line']}` B/line)"
                )
        if rs.get("deletable_evidence_jsons"):
            lines.append(
                f"- **Prunable Intermediate `docs/evidence/` JSONs:** `{rs['deletable_evidence_jsons']}` file(s) (`{rs['deletable_evidence_bytes']:,}` B)"
            )
        if rs["large_scripts"]:
            lines.append("- **Oversized Production Scripts (`>1000L`):**")
            for sc in rs["large_scripts"]:
                lines.append(f"  - `{sc['path']}`: `{sc['lines']}L` (`{sc['bytes']:,}` B)")

    return "\n".join(lines)


def render_timeline(brain_dir: Path, swarm_id: str, target: str) -> str:
    """Render a compact chronological timeline for one swarm member (exact or unique prefix) or 'board'."""
    swarm_dir = brain_dir / swarm_id / ".system_generated" / "swarm"
    if target == "board":
        board_rows = load_jsonl(swarm_dir / "board.jsonl")
        out_lines = [f"# Board Timeline (`{swarm_id[:8]}`)", ""]
        for row in board_rows:
            seq = row.get("seq", "?")
            ts = str(row.get("created_at") or row.get("timestamp") or "?")
            hms = ts[11:19] if len(ts) >= 19 else ts
            agent = str(row.get("agent") or "?")
            text = str(row.get("text") or "")
            head = (text.splitlines()[0] if text else "").strip()[:140]
            out_lines.append(f"#{seq} {hms} {agent} ({len(text.encode('utf-8'))} B): {head}")
        return "\n".join(out_lines) + "\n"

    members_doc = load_json(swarm_dir / "members.json", {"members": {}})
    members: dict[str, dict[str, Any]] = members_doc.get("members") or {}
    if target in members:
        matched_name = target
    else:
        hits = [m for m in sorted(members) if m.startswith(target) or str(members[m].get("conversation_id") or "").startswith(target)]
        if len(hits) != 1:
            raise SystemExit(f"AUDIT_FAIL member {target!r} matched {len(hits)} members ({', '.join(hits[:6]) or 'none'})")
        matched_name = hits[0]

    info = members[matched_name]
    cid = str(info.get("conversation_id") or "")
    tpath = brain_dir / cid / ".system_generated" / "logs" / "transcript.jsonl"
    rows = load_jsonl(tpath)
    out_lines = [f"# Timeline: `{matched_name}` (`{cid[:8]}` / `{info.get('applied_model') or '?'}`)", ""]
    for r in rows:
        rtype = str(r.get("type") or "")
        step = r.get("step_index", "?")
        ts = str(r.get("created_at") or "?")
        hms = ts[11:19] if len(ts) >= 19 else ts
        if rtype == "PLANNER_RESPONSE":
            u = int(r.get("input_tokens") or 0)
            c = int(r.get("cache_read_tokens") or 0)
            o = int(r.get("output_tokens") or 0)
            tcs = r.get("tool_calls") or []
            tool_bits: list[str] = []
            for tc in tcs:
                tname = str(tc.get("name") or "")
                args = tc.get("arguments") or tc.get("args") or {}
                if isinstance(args, str):
                    try:
                        args = json.loads(args)
                    except json.JSONDecodeError:
                        args = {}
                if not isinstance(args, dict):
                    args = {}
                hint = str(
                    args.get("CommandLine")
                    or args.get("command")
                    or args.get("Path")
                    or args.get("path")
                    or args.get("name")
                    or args.get("action")
                    or ""
                ).replace("\n", " ")[:80]
                tool_bits.append(f"{tname}({hint})" if hint else tname)
            out_lines.append(
                f"s{step} {hms} CALL ctx={(u + c) // 1000}K unc={u:,} cac={c:,} out={o:,} "
                f"tools=[{', '.join(tool_bits) or 'text'}]"
            )
        elif rtype == "CHECKPOINT":
            u = int(r.get("input_tokens") or 0)
            c = int(r.get("cache_read_tokens") or 0)
            o = int(r.get("output_tokens") or 0)
            out_lines.append(f"s{step} {hms} CHECKPOINT ctx={(u + c) // 1000}K unc={u:,} cac={c:,} out={o:,}")
        elif rtype in ("SYSTEM_MESSAGE", "USER_INPUT", "GENERIC"):
            content = str(r.get("content") or "")
            exit_m = EXIT_CODE_RE.search(content)
            status = str(r.get("status") or "")
            interesting = (
                rtype == "USER_INPUT"
                or status == "ERROR"
                or exit_m is not None
                or "[quota]" in content.lower()
                or "[W" in content
                or "RESOURCE_EXHAUSTED" in content
            )
            if interesting:
                preview = " ".join(content.split())[:140]
                tag = f"{rtype}{':ERR' if status == 'ERROR' else ''}"
                out_lines.append(f"s{step} {hms} {tag} {preview}")
    return "\n".join(out_lines) + "\n"
