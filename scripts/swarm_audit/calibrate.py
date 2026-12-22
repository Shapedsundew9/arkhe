"""Cross-run calibration over retained Run Ledgers (architecture §9).

Aggregates `(harness, role, model_family, cache_ttl)` cells (Claude adds model version and effort) and emits medians, IQR, sample counts,
tool runtime tails, quota rates, a proposal registry diff (never modifying `agent_roles.json`),
and `kind: "input"` observations for the efficiency register.
"""

from __future__ import annotations

import copy
import difflib
import json
import re
import sys
from collections import defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from swarm_audit import metrics  # noqa: E402
from swarm_audit.ledger import Run, list_ledgers, read_ledger  # noqa: E402

MIN_ISOLATED_RUNS = 3
MAX_GEN_TIME_SECS = 600.0
COMPACTION_DROP_RATIO = 0.7
HARD_REWRITE_MIN_CTX = 20_000
HARD_REWRITE_RETAINED = 0.5
COORD_ROLE = "coordinator"
RESET_WINDOW_DRIFT_SECS = 1800.0
WEEKLY_CAP_HORIZON_SECS = 6.0 * 3600.0
MIN_QUOTA_DELTA_PTS = 2.0
MIN_QUOTA_MWTOK = 0.05

_WS_RE = re.compile(r"\s+")
_HEX_RE = re.compile(r"\b[0-9a-f]{7,40}\b")


def _quantile(sorted_vals: list[float], q: float) -> float:
    if not sorted_vals:
        return 0.0
    if len(sorted_vals) == 1:
        return sorted_vals[0]
    pos = (len(sorted_vals) - 1) * q
    lo = int(pos)
    hi = min(lo + 1, len(sorted_vals) - 1)
    frac = pos - lo
    return sorted_vals[lo] * (1.0 - frac) + sorted_vals[hi] * frac


def stats(values: list[float]) -> dict[str, Any]:
    clean = sorted(float(v) for v in values if v is not None)
    n = len(clean)
    if n == 0:
        return {"median": None, "q1": None, "q3": None, "iqr": None, "n": 0}
    q1 = _quantile(clean, 0.25)
    med = _quantile(clean, 0.50)
    q3 = _quantile(clean, 0.75)
    return {
        "median": round(med, 2),
        "q1": round(q1, 2),
        "q3": round(q3, 2),
        "iqr": round(q3 - q1, 2),
        "n": n,
    }


def normalize_command(cmd: str | None) -> str:
    """Group shell commands into stable command families for runtime-tail tracking."""
    if not cmd:
        return ""
    text = _WS_RE.sub(" ", cmd.strip())
    text = _HEX_RE.sub("<hash>", text)
    if "&&" in text:
        # Keep the last substantive step if chained with cd/env; prefer cargo/python/pytest commands.
        parts = [p.strip() for p in text.split("&&") if p.strip()]
        chosen = next((p for p in parts if p.startswith(("cargo ", "python", "pytest", "npm ", "npx "))), parts[0])
        text = chosen
    tokens = text.split()
    if not tokens:
        return ""
    head = tokens[0]
    if head == "cargo" and len(tokens) >= 2:
        sub = tokens[1]
        if sub == "test":
            for flag in ("--lib", "--bins", "--doc"):
                if flag in tokens:
                    return f"cargo test {flag}"
            if "--test" in tokens:
                i = tokens.index("--test")
                if i + 1 < len(tokens):
                    return f"cargo test --test {tokens[i + 1]}"
            return "cargo test"
        return f"cargo {sub}"
    if head in ("python", "python3") and len(tokens) >= 2:
        if tokens[1] == "-m" and len(tokens) >= 3:
            return f"python3 -m {tokens[2]}"
        return f"python3 {Path(tokens[1]).name}"
    return " ".join(tokens[:2])


def _is_rewrite(prev_ctx: int, cur_ctx: int, cur: Any, cache_model: str) -> bool:
    if prev_ctx <= 0 or cur_ctx <= 0:
        return False
    if cur_ctx < prev_ctx * COMPACTION_DROP_RATIO:
        return True
    if cache_model == "hard":
        rewritten = cur.cw + cur.cw1h
        return prev_ctx >= HARD_REWRITE_MIN_CTX and rewritten >= HARD_REWRITE_MIN_CTX and cur.cr < HARD_REWRITE_RETAINED * prev_ctx
    return prev_ctx >= HARD_REWRITE_MIN_CTX and cur.in_ >= HARD_REWRITE_MIN_CTX and cur.cr / max(1, cur_ctx) < HARD_REWRITE_RETAINED


def _fixed_cost(x: float, k_w: float, o_w: float, o_handoff: float, harness: str, cache_ttl: str | None,
                model: str | None = None) -> float:
    """Strategy §2.1 fixed restart cost F in weighted tokens."""
    w = agent_roles.token_weights(harness, model)
    w_write = w.get("write_1h", w["write"]) if cache_ttl == "1h" else w["write"]
    c = 1.0 / w["cache_read"]
    return w_write * x + 0.5 * k_w * x / c + w["output"] * (k_w * o_w + o_handoff)


def _agent_sample(run: Run, view: metrics.AgentView) -> dict[str, Any]:
    calls = [c for c in view.calls if c.ts is not None]
    calls.sort(key=lambda c: c.ts or 0.0)
    events = [e for e in view.events if e.ts is not None]
    events.sort(key=lambda e: e.ts or 0.0)

    is_coord = view.agent.role == COORD_ROLE
    if is_coord:
        cutoff = next((e for e in events if e.kind == "dispatch"), None)
    else:
        cutoff = next((e for e in events if e.kind == "edit" and not e.error), None)

    warmup_x = warmup_kw = warmup_o = None
    prod_calls = calls
    if cutoff and cutoff.ts is not None:
        before = [c for c in calls if (c.ts or 0.0) <= cutoff.ts]
        if before:
            warmup_x = float(metrics.ctx_of(before[-1]))
            warmup_kw = float(len(before))
            warmup_o = float(stats([c.out for c in before])["median"] or 0.0)
            prod_calls = [c for c in calls if (c.ts or 0.0) > cutoff.ts]

    deltas: list[float] = []
    prod_outs: list[float] = []
    for prev, cur in zip(prod_calls, prod_calls[1:]):
        pctx, cctx = metrics.ctx_of(prev), metrics.ctx_of(cur)
        if _is_rewrite(pctx, cctx, cur, run.cache_model):
            continue
        diff = cctx - pctx
        if diff >= 0:
            deltas.append(float(diff))
            prod_outs.append(float(cur.out))
    if not prod_outs and prod_calls:
        prod_outs = [float(c.out) for c in prod_calls]

    handoff_o = float(calls[-1].out) if (warmup_kw is not None and len(calls) > warmup_kw) else None
    gen_times: list[float] = []
    for i, c in enumerate(calls):
        if c.ts is None:
            continue
        nxt_ts = calls[i + 1].ts if i + 1 < len(calls) else None
        first_ev = next((e for e in events if e.ts is not None and e.ts >= c.ts and (nxt_ts is None or e.ts < nxt_ts)), None)
        if first_ev and first_ev.ts is not None:
            dt = first_ev.ts - c.ts
            if 0.0 <= dt <= MAX_GEN_TIME_SECS:
                gen_times.append(dt)

    return {
        "warmup_x": warmup_x,
        "warmup_kw": warmup_kw,
        "warmup_o": warmup_o,
        "deltas": deltas,
        "prod_outs": prod_outs,
        "handoff_o": handoff_o,
        "gen_times": gen_times,
        "wtok": view.wtok,
    }


def _reset_epoch(raw: Any) -> float | None:
    if raw is None:
        return None
    if isinstance(raw, (int, float)) and not isinstance(raw, bool):
        return float(raw)
    try:
        dt = datetime.fromisoformat(str(raw).strip().replace("Z", "+00:00"))
        return dt.timestamp()
    except ValueError:
        return None


def _in_quota_pool(harness: str, name: str, pool_prefix: str | None) -> bool:
    if not pool_prefix:
        return True
    if not name.lower().startswith(pool_prefix.lower()):
        return False
    if harness == "antigravity":
        from swarm_audit.adapters.antigravity_quota import is_active_pool_model

        return is_active_pool_model(name)
    return True


def _quota_rate_samples(run: Run, vs: dict[str, metrics.AgentView]) -> list[dict[str, Any]]:
    if len(run.quota_samples) < 2:
        return []
    hspec = agent_roles.load_registry().get("harnesses", {}).get(run.harness, {})
    pool_prefix = hspec.get("quota_pool_prefix")
    shared_pool_name = pool_prefix.rstrip("-") if pool_prefix else None

    by_pool: dict[str, list[tuple[float, float, float | None]]] = defaultdict(list)
    for qs in run.quota_samples:
        if qs.pct_remaining is None or qs.ts is None:
            continue
        if pool_prefix and not _in_quota_pool(run.harness, qs.pool, pool_prefix):
            continue
        reset_ts = _reset_epoch(qs.resets_at)
        if pool_prefix and reset_ts is not None and (reset_ts - qs.ts) > WEEKLY_CAP_HORIZON_SECS:
            continue
        bucket = shared_pool_name or qs.pool
        by_pool[bucket].append((float(qs.ts), float(qs.pct_remaining), reset_ts))

    call_wtoks: list[tuple[float, float]] = []
    for v in vs.values():
        for c in v.calls:
            if c.ts is None:
                continue
            if pool_prefix and not _in_quota_pool(run.harness, c.model, pool_prefix):
                continue
            call_wtoks.append((
                float(c.ts),
                metrics.wtok({"in": c.in_, "cw": c.cw, "cw1h": c.cw1h, "cr": c.cr, "out": c.out}, run.harness, c.model),
            ))
    if not call_wtoks:
        return []

    out: list[dict[str, Any]] = []
    for pool, samples in sorted(by_pool.items()):
        samples.sort(key=lambda s: (s[0], -s[1]))
        if len(samples) < 2:
            continue
        segments: list[list[tuple[float, float, float | None]]] = [[samples[0]]]
        for cur in samples[1:]:
            prev = segments[-1][-1]
            reset_rolled = (
                prev[2] is not None and cur[2] is not None and (cur[2] - prev[2]) > RESET_WINDOW_DRIFT_SECS
            )
            if cur[1] > prev[1] or reset_rolled:
                segments.append([cur])
            else:
                segments[-1].append(cur)
        for seg in segments:
            t0, p0, _ = seg[0]
            t1, p1, _ = seg[-1]
            delta = p0 - p1
            if delta < MIN_QUOTA_DELTA_PTS or t1 <= t0:
                continue
            seg_mwtok = sum(w for ts, w in call_wtoks if t0 <= ts <= t1) / 1_000_000.0
            if seg_mwtok < MIN_QUOTA_MWTOK:
                continue
            out.append({
                "harness": run.harness, "pool": pool, "run_id": run.run_id,
                "pts_per_mwtok": delta / seg_mwtok, "delta_pts": delta, "mwtok": seg_mwtok,
            })
    return out


def _cell_key(run: Run, view: metrics.AgentView) -> tuple[str, str, str, str, str, str]:
    """Cell identity; only Claude splits by model version and effort (empty elsewhere)."""
    agent = view.agent
    role = agent.role or "unknown"
    fam = agent.model_family or "unknown"
    ttl = agent.cache_ttl or ("soft" if run.cache_model == "soft" else "default")
    version = effort = ""
    if run.harness == "claude":
        version = "/".join(sorted({c.model for c in view.calls if c.model})) or "?"
        effort = "/".join(sorted({c.effort for c in view.calls if c.effort})) or "?"
    return (run.harness, role, fam, ttl, version, effort)


def _current_versions(runs: list[Run]) -> dict[str, str]:
    """Latest concrete Claude model id seen per family."""
    seen = sorted((c.ts or 0.0, c.model) for r in runs if r.harness == "claude" for c in r.calls if c.model)
    return {agent_roles.model_family(m): m for _, m in seen if m != agent_roles.model_family(m)}


def _is_registered(role: str, family: str, version: str, effort: str, current: dict[str, str]) -> bool:
    """True for a single current model version at a model and effort the role registers."""
    return version == current.get(family, family) and (family, effort) in agent_roles.claude_settings(role)


def _propose_registry_diff(cells: list[dict[str, Any]]) -> tuple[str, list[dict[str, Any]]]:
    """Build an in-memory registry diff and `session_bounds` before/after for eligible EOQ cells."""
    reg_path = agent_roles.REGISTRY_PATH
    original_text = reg_path.read_text(encoding="utf-8")
    original = json.loads(original_text)
    proposed = copy.deepcopy(original)
    bounds_changes: list[dict[str, Any]] = []

    for cell in cells:
        if not cell["eligible"] or not cell.get("registered", True):
            continue
        h, fam, ttl = cell["harness"], cell["model_family"], cell["cache_ttl"]
        hspec = proposed.get("harnesses", {}).get(h)
        if not hspec:
            continue
        profs = hspec.get("model_session_profiles") or {}
        if fam not in profs or "eoq" not in profs[fam]:
            continue
        eoq = profs[fam]["eoq"]
        # Only propose updates for the profile's own cache TTL (or when the cell matches default role TTL).
        prof_ttl = eoq.get("cache_ttl") or agent_roles.role_cache_ttl(cell["role"], h) or "5m"
        if ttl not in (prof_ttl, "default"):
            continue
        x_med = cell["warmup_x"]["median"]
        d_med = cell["delta"]["median"]
        o_med = cell["output"]["median"]
        if x_med is None or d_med is None or o_med is None or d_med <= 0:
            continue
        before = agent_roles.eoq_bounds(eoq, agent_roles.merge_weights(hspec, profs[fam]), hspec.get("eoq_defaults"))
        new_eoq = dict(eoq)
        new_eoq["warmup_ctx"] = int(round(x_med / 1000.0)) * 1000
        new_eoq["delta"] = int(round(d_med))
        new_eoq["out_per_turn"] = int(round(o_med))
        after = agent_roles.eoq_bounds(new_eoq, agent_roles.merge_weights(hspec, profs[fam]), hspec.get("eoq_defaults"))
        if new_eoq != eoq:
            profs[fam]["eoq"] = new_eoq
            bounds_changes.append({
                "harness": h, "role": cell["role"], "model_family": fam, "cache_ttl": ttl,
                "runs": cell["runs"], "before": before, "after": after,
            })

    if not bounds_changes:
        return "", []
    new_text = json.dumps(proposed, indent=2) + ("\n" if original_text.endswith("\n") else "")
    diff = "".join(difflib.unified_diff(
        original_text.splitlines(keepends=True),
        new_text.splitlines(keepends=True),
        fromfile="a/docs/instructions/agent_roles.json",
        tofile="b/docs/instructions/agent_roles.json",
    ))
    return diff, bounds_changes


def calibrate_runs(runs: list[Run]) -> dict[str, Any]:
    """Compute §9 calibration statistics across ``runs``."""
    buckets: dict[tuple[str, ...], dict[str, Any]] = defaultdict(lambda: {
        "runs": set(), "agents": 0, "warmup_x": [], "warmup_kw": [], "warmup_o": [],
        "delta": [], "output": [], "handoff_o": [], "fixed_f": [], "gen_time": [], "dates": [],
    })
    cmd_runtimes: dict[tuple[str, str], list[tuple[float, float]]] = defaultdict(list)
    quota_buckets: dict[tuple[str, str], list[float]] = defaultdict(list)

    for run in runs:
        vs = metrics.views(run)
        run_date = (datetime.fromtimestamp(run.start, tz=timezone.utc).strftime("%Y-%m-%d")
                    if run.start else datetime.now(timezone.utc).strftime("%Y-%m-%d"))
        for v in vs.values():
            if not v.calls:
                continue
            key = _cell_key(run, v)
            b = buckets[key]
            b["runs"].add(f"{run.harness}:{run.run_id}")
            b["dates"].append(run_date)
            b["agents"] += 1
            smp = _agent_sample(run, v)
            if smp["warmup_x"] is not None:
                b["warmup_x"].append(smp["warmup_x"])
            if smp["warmup_kw"] is not None:
                b["warmup_kw"].append(smp["warmup_kw"])
            if smp["warmup_o"] is not None:
                b["warmup_o"].append(smp["warmup_o"])
            b["delta"].extend(smp["deltas"])
            b["output"].extend(smp["prod_outs"])
            if smp["handoff_o"] is not None:
                b["handoff_o"].append(smp["handoff_o"])
            b["gen_time"].extend(smp["gen_times"])
            if smp["warmup_x"] is not None and smp["warmup_kw"] is not None and smp["prod_outs"]:
                ow = smp["warmup_o"] if smp["warmup_o"] is not None else float(stats(smp["prod_outs"])["median"] or 0.0)
                oh = smp["handoff_o"] if smp["handoff_o"] is not None else 2000.0
                ttl = v.agent.cache_ttl if run.cache_model == "hard" else None
                b["fixed_f"].append(_fixed_cost(smp["warmup_x"], smp["warmup_kw"], ow, oh, run.harness, ttl,
                                                v.agent.model_ref))
            for e in v.events:
                if e.tool in metrics.SHELL_TOOLS and e.ts is not None and e.end is not None and e.end >= e.ts:
                    norm = normalize_command(e.cmd)
                    if norm:
                        cmd_runtimes[(run.harness, norm)].append((e.ts, e.end - e.ts))
        for q in _quota_rate_samples(run, vs):
            quota_buckets[(q["harness"], q["pool"])].append(q["pts_per_mwtok"])

    cells: list[dict[str, Any]] = []
    current = _current_versions(runs)
    for (h, role, fam, ttl, version, effort), b in sorted(buckets.items()):
        n_runs = len(b["runs"])
        x_s, kw_s, d_s, o_s = stats(b["warmup_x"]), stats(b["warmup_kw"]), stats(b["delta"]), stats(b["output"])
        f_s, g_s = stats(b["fixed_f"]), stats(b["gen_time"])
        oh_s, ow_s = stats(b["handoff_o"]), stats(b["warmup_o"])
        cells.append({
            "harness": h, "role": role, "model_family": fam, "cache_ttl": ttl,
            "runs": n_runs, "agents": b["agents"], "eligible": n_runs >= MIN_ISOLATED_RUNS,
            "run_ids": sorted(b["runs"]), "latest_date": max(b["dates"]) if b["dates"] else None,
            "warmup_x": x_s, "k_w": kw_s, "warmup_o": ow_s, "delta": d_s,
            "output": o_s, "handoff_o": oh_s, "fixed_f": f_s, "gen_time_s": g_s,
        })
        if h == "claude":
            cells[-1].update(model_version=version, effort=effort,
                             registered=_is_registered(role, fam, version, effort, current))

    runtime_tails = []
    for (h, cmd), items in sorted(cmd_runtimes.items()):
        items.sort(key=lambda t: t[0])
        last3 = [rt for _, rt in items[-3:]]
        runtime_tails.append({
            "harness": h, "command": cmd, "n": len(items),
            "slowest_of_3_s": round(max(last3), 1), "median_s": round(stats([rt for _, rt in items])["median"] or 0.0, 1),
        })
    runtime_tails.sort(key=lambda r: (-r["slowest_of_3_s"], r["harness"], r["command"]))

    quota_rates = [
        {"harness": h, "pool": pool, **stats(vals)}
        for (h, pool), vals in sorted(quota_buckets.items())
    ]

    registry_diff, bounds_changes = _propose_registry_diff(cells)
    return {
        "harnesses": sorted({r.harness for r in runs}),
        "run_count": len(runs),
        "registry_hash": metrics.registry_hash(),
        "cells": cells,
        "runtime_tails": runtime_tails[:20],
        "quota_rates": quota_rates,
        "registry_diff": registry_diff,
        "bounds_changes": bounds_changes,
    }


def load_ledgers_for_calibration(harnesses: list[str], since_epoch: float | None = None) -> list[Run]:
    runs: list[Run] = []
    for h in harnesses:
        for path in list_ledgers(h):
            run = read_ledger(path)
            if since_epoch is not None and (run.start or 0.0) < since_epoch:
                continue
            runs.append(run)
    return runs


def calibration_observations(cal: dict[str, Any]) -> dict[str, Any]:
    """Convert calibration cells into an efficiency-register ``kind: 'input'`` packet."""
    obs = []
    for c in cal["cells"]:
        code = f"CALIBRATION:{c['harness']}:{c['model_family']}:{c['cache_ttl']}"
        extra = {k: c[k] for k in ("model_version", "effort", "registered") if k in c}
        if extra:
            code += f":{c['model_version']}:{c['effort']}"
        summary = (
            f"n_runs={c['runs']} n_agents={c['agents']} "
            f"X={c['warmup_x']['median']} d={c['delta']['median']} "
            f"O={c['output']['median']} F={c['fixed_f']['median']} g={c['gen_time_s']['median']}s"
        )
        run_tag = f"{c['harness']}:cal-{c['runs']}r-{c['latest_date'] or 'unknown'}"
        obs.append({
            "run": run_tag,
            "harness": c["harness"],
            "date": c["latest_date"] or datetime.now(timezone.utc).strftime("%Y-%m-%d"),
            "code": code,
            "role": c["role"],
            "kind": "input",
            "sev": "P2",
            "runs": c["runs"],
            "measurable_on": [c["harness"]],
            "registry_hash": cal["registry_hash"],
            "text": summary[:200],
            "cell": {
                "harness": c["harness"], "role": c["role"], "model_family": c["model_family"],
                "cache_ttl": c["cache_ttl"], "warmup_x": c["warmup_x"], "k_w": c["k_w"],
                "delta": c["delta"], "output": c["output"], "fixed_f": c["fixed_f"],
                "gen_time_s": c["gen_time_s"], "eligible": c["eligible"], **extra,
            },
        })
    return {"harness": "multi", "run": "calibration", "registry_hash": cal["registry_hash"], "observations": obs}


def _fmt_stat(s: dict[str, Any], *, scale: float = 1.0, suffix: str = "") -> str:
    if s["median"] is None:
        return "-"
    med = s["median"] / scale
    iqr = (s["iqr"] or 0.0) / scale
    return f"{med:.1f}{suffix} ({iqr:.1f}, n={s['n']})"


def render_markdown(cal: dict[str, Any]) -> str:
    lines = [
        "# Swarm-audit calibration report",
        "",
        f"- Ledgers: `{cal['run_count']}` across {', '.join(cal['harnesses']) or 'none'} · registry `{cal['registry_hash']}`",
        f"- Eligibility: `>= {MIN_ISOLATED_RUNS}` isolated runs per `(harness, role, model_family, cache_ttl)` cell.",
        "",
        "## Calibration cells (medians, IQR, n)",
        "",
        "| Harness | Role | Model | TTL | Runs | X (K) | k_w | Δ (K) | O | F (K) | g (s) | Status |",
        "| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- | :--- | :--- | :--- | :--- |",
    ]
    for c in cal["cells"]:
        status = "eligible" if c["eligible"] else f"open (<{MIN_ISOLATED_RUNS})"
        model = c["model_family"]
        if "effort" in c:
            model = f"{c['model_version']} @{c['effort']}"
            status += "" if c["registered"] else ", off-registry"
        lines.append(
            f"| {c['harness']} | {c['role']} | {model} | {c['cache_ttl']} | {c['runs']} | "
            f"{_fmt_stat(c['warmup_x'], scale=1000)} | {_fmt_stat(c['k_w'])} | "
            f"{_fmt_stat(c['delta'], scale=1000)} | {_fmt_stat(c['output'])} | "
            f"{_fmt_stat(c['fixed_f'], scale=1000)} | {_fmt_stat(c['gen_time_s'])} | {status} |"
        )
    if not cal["cells"]:
        lines.append("| - | - | - | - | 0 | - | - | - | - | - | - | no ledgers |")

    if cal["runtime_tails"]:
        lines += ["", "## Tool runtime tails (slowest of last 3)", "",
                  "| Harness | Command | n | Slowest-of-3 (s) | Median (s) |",
                  "| :--- | :--- | ---: | ---: | ---: |"]
        for r in cal["runtime_tails"]:
            lines.append(f"| {r['harness']} | `{r['command']}` | {r['n']} | {r['slowest_of_3_s']:.1f} | {r['median_s']:.1f} |")

    if cal["quota_rates"]:
        lines += ["", "## Quota rate (pts / Mwtok)", "",
                  "| Harness | Pool | Median | IQR | n |",
                  "| :--- | :--- | ---: | ---: | ---: |"]
        for q in cal["quota_rates"]:
            lines.append(f"| {q['harness']} | `{q['pool']}` | {q['median']} | {q['iqr']} | {q['n']} |")

    lines += ["", "## Proposed registry diff", ""]
    if cal["registry_diff"]:
        lines += ["```diff", cal["registry_diff"].rstrip("\n"), "```"]
        lines += ["", "### `session_bounds` before / after", "",
                  "| Harness | Role | Model | TTL | Runs | F (before → after) | S* (before → after) | Smax (before → after) |",
                  "| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- |"]
        for b in cal["bounds_changes"]:
            bf, af = b["before"], b["after"]
            lines.append(
                f"| {b['harness']} | {b['role']} | {b['model_family']} | {b['cache_ttl']} | {b['runs']} | "
                f"{bf['fixed_cost_wtok']:,} → {af['fixed_cost_wtok']:,} | "
                f"{bf['target_ctx']:,} → {af['target_ctx']:,} | "
                f"{bf['max_ctx']:,} → {af['max_ctx']:,} |"
            )
    else:
        lines.append("- No eligible EOQ registry changes proposed (registry is unchanged; applying changes is the steward's job).")
    return "\n".join(lines) + "\n"
