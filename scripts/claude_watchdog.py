#!/usr/bin/env python3
"""Zero-token Claude Code watchdog for Arkhe roles (W1_SIZE, W2, W8, W9, W10).

Claude Code runs ``hook`` from the hooks generated into ``.claude/agents/arkhe-claude-*.md`` and
``statusline`` from ``.claude/settings.json``; neither spends model tokens. The coordinator runs
``report`` before each dispatch and after each result. See docs/instructions/harness/claude.md.

CLI:
  python3 scripts/claude_watchdog.py hook                        # hook entry point (JSON on stdin)
  python3 scripts/claude_watchdog.py statusline                  # statusLine command (JSON on stdin)
  python3 scripts/claude_watchdog.py report [--role R] [--keep]  # pending alerts + quota verdict
  python3 scripts/claude_watchdog.py quota [--role R] [--json]   # quota verdict only
  python3 scripts/claude_watchdog.py calibrate                   # quota burn per role/model family

State lives in ``$ARKHE_CLAUDE_WATCHDOG_DIR`` (default ``/tmp/arkhe_claude_watchdog``). Hooks never
fail loudly: errors go to ``errors.log`` and the tool call proceeds.
"""

from __future__ import annotations

import argparse
import contextlib
import dataclasses
import fcntl
import json
import os
import re
import statistics
import sys
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterator

import agent_roles
from swarm_common import DEFAULT_REPO_DIR, load_json_file, save_json_atomic
from watchdog.config import (
    CODEGRAPH_CMD_RE,
    TEST_FAIL_RE,
    CheckResult,
    WatchdogConfig,
    action_suffix,
    is_chief_scientist,
    is_coordinator,
    is_implementation_worker,
    is_scientific_role,
    is_verifier,
    parse_iso_utc,
)
from watchdog.transcript_checks import (
    evaluate_w9_context,
    evaluate_w10_progress,
    is_known_long_cmd,
    normalize_cmd_key,
    normalize_read_path,
    record_agent_reread,
)
from watchdog.w2_grind import (
    ensure_worker_strike_state,
    flush_pending_w2_alerts,
    record_test_failures,
    record_test_pass,
)

CLAUDE = "claude"
AGENT_PREFIX = "arkhe-claude-"
MAX_REPORT_BYTES = 3 * 1024  # roles/README.md: role reports stay within 3 KB.
QUOTA_RESUME_MARGIN_SECS = 180  # antigravity.md W8: resume at reset + 180 s clock-skew margin.
HISTORY_HEARTBEAT_SECS = 300
CALIBRATION_MAX_GAP_SECS = 900
CALIBRATION_MIN_SAMPLES = 3
DURATION_MIN_SECS = 30.0
BASH_MAX_TIMEOUT_MS = 600_000  # Claude Code Bash tool maximum; the default is 120 s.
RECENT_DURATIONS = 3
SEEN_TTL_SECS = 3 * 3600
DEDUPE_WINDOW_SECS = 30
AGENT_TTL_SECS = 24 * 3600
MAX_ALERTS = 200
MAX_DURATIONS = 400
REPORT_MAX_LINES = 15
EDIT_TOOLS = {"Edit", "Write", "MultiEdit", "NotebookEdit"}
AGENT_TOOLS = {"Agent", "Task"}
EOQ_ROLES = {"coordinator", "implementation-worker", "senior-scientist"}
TOK_KEYS = ("in", "cw", "cw1h", "cr", "out")
HALT_ACTIONS = ("ACTION=HALT_WORKER", "ACTION=PAUSE_SWARM")
EXIT_RE = re.compile(r"Exit code (\d+)")
CD_PREFIX_RE = re.compile(r"^(?:cd\s+\S+\s*&&\s*)+")
REDIRECT_RE = re.compile(r"\s(?:\d?>&\d|\d?>\s*/dev/null)")
OUTPUT_FILTER_RE = re.compile(r"\s*\|\s*(?:tail|head|grep|egrep|rg|tee|sed|awk|cut|sort|uniq|wc|less)\b.*$")
COMPACTION_GUIDE = (
    "Arkhe compaction: keep verbatim the brief path, base commit and HEAD, files changed, strike counts "
    "with failing test names and signatures, binding limits, the scratch handoff path and the exact next "
    "step. Drop raw tool output that is already summarized."
)


def state_dir() -> Path:
    return Path(os.environ.get("ARKHE_CLAUDE_WATCHDOG_DIR") or "/tmp/arkhe_claude_watchdog")


def _init_state(state: dict[str, Any]) -> dict[str, Any]:
    for key in ("seen", "durations", "agents", "wtok_since_quota"):
        state.setdefault(key, {})
    state.setdefault("alerts", [])
    state.setdefault("quota", None)
    state.setdefault("rate_limited", None)
    state.setdefault("calibration", {})
    return state


def _prune(state: dict[str, Any], now: float) -> None:
    state["seen"] = {k: t for k, t in state["seen"].items() if now - float(t) < SEEN_TTL_SECS}
    state["agents"] = {k: a for k, a in state["agents"].items() if now - float(a.get("seen", now)) < AGENT_TTL_SECS}
    state["alerts"] = state["alerts"][-MAX_ALERTS:]
    if len(state["durations"]) > MAX_DURATIONS:
        ranked = sorted(state["durations"].items(), key=lambda kv: float(kv[1].get("ts", 0.0)), reverse=True)
        state["durations"] = dict(ranked[:MAX_DURATIONS])


@contextlib.contextmanager
def locked_state(sdir: Path, now: float) -> Iterator[dict[str, Any]]:
    sdir.mkdir(parents=True, exist_ok=True)
    with open(sdir / "state.lock", "a+", encoding="utf-8") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        loaded = load_json_file(sdir / "state.json", {})
        state = _init_state(loaded if isinstance(loaded, dict) else {})
        yield state
        _prune(state, now)
        save_json_atomic(sdir / "state.json", state)


def _append_jsonl(path: Path, row: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(row, sort_keys=True) + "\n")


def _read_jsonl(path: Path) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    if not path.exists():
        return rows
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        with contextlib.suppress(ValueError):
            row = json.loads(line)
            if isinstance(row, dict):
                rows.append(row)
    return rows


def _add_alert(state: dict[str, Any], text: str, now: float) -> str:
    text = action_suffix(text)
    state["alerts"].append({"ts": now, "text": text})
    return text


def _iso(epoch: float | None) -> str:
    if not epoch:
        return "?"
    return datetime.fromtimestamp(float(epoch), tz=timezone.utc).strftime("%Y-%m-%dT%H:%MZ")


def _ktok(n: float) -> str:
    return f"{int(round(float(n) / 1000.0))}K"


# ---------------------------------------------------------------- cost weights & calibration


def _weights() -> dict[str, float]:
    return {k: float(v) for k, v in agent_roles.load_registry()["harnesses"][CLAUDE]["token_weights"].items()}


def call_wtok(tok: dict[str, int], weights: dict[str, float] | None = None) -> float:
    """Weighted tokens (wtok) on Claude's price ratios: uncached input = 1."""
    w = weights or _weights()
    return (
        tok.get("in", 0)
        + w["write"] * tok.get("cw", 0)
        + w["write_1h"] * tok.get("cw1h", 0)
        + w["cache_read"] * tok.get("cr", 0)
        + w["output"] * tok.get("out", 0)
    )


def calibrate(sdir: Path) -> dict[str, Any]:
    """Median 5h-window points per role and per model family from non-overlapping subagent runs."""
    rows = sorted(_read_jsonl(sdir / "ledger.jsonl"), key=lambda r: float(r.get("start_ts", 0)))
    hist = sorted(
        (h for h in _read_jsonl(sdir / "quota_history.jsonl") if isinstance(h.get("five_hour"), dict)),
        key=lambda h: float(h["ts"]),
    )
    roles: dict[str, list[float]] = {}
    fams: dict[str, list[float]] = {}
    for row in rows:
        start, stop = float(row.get("start_ts", 0)), float(row.get("stop_ts", 0))
        if any(
            o is not row and float(o.get("start_ts", 0)) < stop and start < float(o.get("stop_ts", 0)) for o in rows
        ):
            continue
        before = next((h for h in reversed(hist) if float(h["ts"]) <= start), None)
        after = next((h for h in hist if float(h["ts"]) >= stop), None)
        if not before or not after:
            continue
        if start - float(before["ts"]) > CALIBRATION_MAX_GAP_SECS or float(after["ts"]) - stop > CALIBRATION_MAX_GAP_SECS:
            continue
        if before["five_hour"].get("resets_at") != after["five_hour"].get("resets_at"):
            continue
        delta = float(after["five_hour"]["used"]) - float(before["five_hour"]["used"])
        if delta < 0:
            continue
        roles.setdefault(str(row.get("role")), []).append(delta)
        if float(row.get("wtok", 0)) > 0:
            fam = agent_roles.model_family(str(row.get("model") or ""))
            fams.setdefault(fam, []).append(delta / (float(row["wtok"]) / 1e6))

    def summarize(groups: dict[str, list[float]], field: str) -> dict[str, Any]:
        return {
            k: {"n": len(v), field: round(statistics.median(v), 2)}
            for k, v in sorted(groups.items())
            if len(v) >= CALIBRATION_MIN_SAMPLES
        }

    return {"roles": summarize(roles, "median_pts"), "models": summarize(fams, "pts_per_mwtok")}


# ---------------------------------------------------------------- quota (W8)


def quota_status(state: dict[str, Any], now: float, role: str | None = None) -> dict[str, Any]:
    """Return the W8 verdict: QUOTA_OK, QUOTA_SPAWN_FREEZE, QUOTA_PAUSE, QUOTA_WEEKLY_CAP or QUOTA_UNKNOWN."""
    from swarm_preflight import DEFAULT_MIN_QUOTA_PCT

    cfg = _base_config()
    quota = state.get("quota") or {}
    out: dict[str, Any] = {"verdict": "QUOTA_UNKNOWN", "windows": {}, "reading_age_secs": None}
    for win in ("five_hour", "seven_day"):
        rec = quota.get(win)
        if not isinstance(rec, dict):
            continue
        reset = rec.get("resets_at")
        remaining = 100.0 if reset and now >= float(reset) else max(0.0, 100.0 - float(rec.get("used", 0.0)))
        out["windows"][win] = {"remaining": round(remaining, 1), "resets_at": reset}
    if quota.get("ts"):
        out["reading_age_secs"] = int(now - float(quota["ts"]))
    five = out["windows"].get("five_hour")
    rates = {k: float(v["pts_per_mwtok"]) for k, v in (state.get("calibration") or {}).get("models", {}).items()}
    if five and rates and not (five["resets_at"] and now >= float(five["resets_at"])):
        burn = sum(float(w) / 1e6 * rates[f] for f, w in state["wtok_since_quota"].items() if f in rates)
        five["est_remaining"] = round(max(0.0, five["remaining"] - burn), 1)
    rl = state.get("rate_limited")
    if rl and rl.get("resume_at") is not None and now >= float(rl["resume_at"]):
        rl = None
    if not out["windows"] and not rl:
        return out
    proj = ((state.get("calibration") or {}).get("roles") or {}).get(role or "", {}).get("median_pts")
    if role == "chief-scientist":
        min_pct = max(cfg.carbon_freeze_pct, cfg.quota_pause_pct + (proj or 0))
    else:
        min_pct = max(DEFAULT_MIN_QUOTA_PCT, cfg.quota_pause_pct + (proj or 0))
    effective = [w.get("est_remaining", w["remaining"]) for w in out["windows"].values()]
    eff = min(effective) if effective else None
    out.update({"min_pct": min_pct, "projection": proj if proj is not None else "uncalibrated", "effective": eff})
    out["parallel"] = eff is not None and eff >= cfg.parallel_min_quota_pct
    seven = out["windows"].get("seven_day")
    if rl and (rl.get("resume_at") is None or now < float(rl["resume_at"])):
        known = rl.get("resume_at") is not None
        out["resume_at"] = _iso(rl["resume_at"]) if known else "after `quota --clear-rate-limit`"
        out.update(verdict="QUOTA_PAUSE", reason=f"rate limit (429) at {_iso(rl.get('ts'))}")
    elif seven and seven["remaining"] <= cfg.quota_pause_pct:
        hours = (float(seven["resets_at"] or now) - now) / 3600.0
        out["resume_at"] = _iso(float(seven["resets_at"] or now) + QUOTA_RESUME_MARGIN_SECS)
        verdict = "QUOTA_WEEKLY_CAP" if hours > cfg.weekly_cap_reset_hours else "QUOTA_PAUSE"
        out.update(verdict=verdict, reason=f"7-day window at {seven['remaining']}% remaining")
    elif five and five.get("est_remaining", five["remaining"]) <= cfg.quota_pause_pct:
        out["resume_at"] = _iso(float(five["resets_at"] or now) + QUOTA_RESUME_MARGIN_SECS)
        out.update(verdict="QUOTA_PAUSE", reason="5-hour window at or below the pause line")
    elif eff is None:
        out["verdict"] = "QUOTA_UNKNOWN"
    else:
        ok = eff > min_pct if min_pct == DEFAULT_MIN_QUOTA_PCT else eff >= min_pct
        out["verdict"] = "QUOTA_OK" if ok else "QUOTA_SPAWN_FREEZE"
    return out


def rate_limit_resume_at(state: dict[str, Any], now: float) -> float | None:
    """Earliest future window reset + margin; the 429 payload carries no machine-readable reset time."""
    quota = state.get("quota") or {}
    resets = [
        float(rec["resets_at"])
        for rec in (quota.get("five_hour"), quota.get("seven_day"))
        if isinstance(rec, dict) and rec.get("resets_at") and float(rec["resets_at"]) > now
    ]
    return min(resets) + QUOTA_RESUME_MARGIN_SECS if resets else None


def quota_line(status: dict[str, Any]) -> str:
    parts = [status["verdict"]]
    for win, label in (("five_hour", "5h"), ("seven_day", "7d")):
        w = status["windows"].get(win)
        if w:
            est = f" est {w['est_remaining']}%" if "est_remaining" in w else ""
            parts.append(f"{label}={w['remaining']}%{est} left (resets {_iso(w['resets_at'])})")
    if status.get("reading_age_secs") is not None:
        parts.append(f"age={status['reading_age_secs'] // 60}m")
    if "min_pct" in status:
        parts.append(f"spawn_min={status['min_pct']}% projection={status['projection']}")
        parts.append(f"parallel={'yes' if status.get('parallel') else 'no'}")
    for key in ("reason", "resume_at"):
        if status.get(key):
            parts.append(f"{key}={status[key]}")
    return " ".join(parts)


QUOTA_EXIT = {"QUOTA_OK": 0, "QUOTA_SPAWN_FREEZE": 1, "QUOTA_PAUSE": 1, "QUOTA_WEEKLY_CAP": 1, "QUOTA_UNKNOWN": 2}


def record_statusline(payload: dict[str, Any], sdir: Path, now: float) -> str:
    rate_limits = payload.get("rate_limits") or {}
    reading: dict[str, Any] = {}
    for win in ("five_hour", "seven_day"):
        rec = rate_limits.get(win)
        if isinstance(rec, dict) and rec.get("used_percentage") is not None:
            reading[win] = {"used": float(rec["used_percentage"]), "resets_at": rec.get("resets_at")}
    with locked_state(sdir, now) as state:
        if reading:
            prev = state.get("quota") or {}
            changed = any(prev.get(w) != reading.get(w) for w in ("five_hour", "seven_day"))
            state["quota"] = {"ts": now, **reading}
            state["wtok_since_quota"] = {}
            if changed or now - float(state.get("history_ts", 0)) >= HISTORY_HEARTBEAT_SECS:
                _append_jsonl(sdir / "quota_history.jsonl", {"ts": now, **reading})
                state["history_ts"] = now
        status = quota_status(state, now)
        pending = len(state["alerts"])
    ctx = (payload.get("context_window") or {}).get("total_input_tokens")
    parts = [f"arkhe {status['verdict'].removeprefix('QUOTA_')}"]
    for win, label in (("five_hour", "5h"), ("seven_day", "7d")):
        if win in status["windows"]:
            parts.append(f"{label} {status['windows'][win]['remaining']:.0f}% left")
    if ctx:
        parts.append(f"ctx {_ktok(ctx)}")
    if pending:
        parts.append(f"{pending} alert{'s' if pending != 1 else ''}")
    return " | ".join(parts)


# ---------------------------------------------------------------- per-agent context tracking


def _base_config(repo: Path | None = None) -> WatchdogConfig:
    root = repo or DEFAULT_REPO_DIR
    return WatchdogConfig(brain_dir=root, repo_dir=root, swarm_id=CLAUDE, state_file=state_dir() / "state.json")


def instance_model(inst: dict[str, Any]) -> str:
    return str(inst.get("model") or agent_roles.resolve_model(inst["role"], CLAUDE))


def config_for(inst: dict[str, Any], repo: Path) -> tuple[WatchdogConfig, dict[str, Any]]:
    """Antigravity thresholds capped by the Claude model profile's EOQ hard maximum."""
    base = _base_config(repo)
    bounds = agent_roles.session_bounds(instance_model(inst), CLAUDE)
    cap = int(bounds.get("max_ctx") or 0)
    if cap <= 0:
        return base, bounds

    def lim(value: int) -> int:
        return min(value, cap)

    cfg = dataclasses.replace(
        base,
        coordinator_ctx_warn=lim(base.coordinator_ctx_warn),
        worker_ctx_warn=lim(base.worker_ctx_warn),
        verifier_ctx_warn=lim(base.verifier_ctx_warn),
        senior_ctx_warn=lim(base.senior_ctx_warn),
        diag_ctx_warn=lim(base.diag_ctx_warn),
        chief_ctx_hard=lim(base.chief_ctx_hard),
        chief_ctx_warn=min(base.chief_ctx_warn, lim(base.chief_ctx_hard)),
        long_cmd_ctx_gate=int(bounds.get("long_cmd_ctx_gate") or base.long_cmd_ctx_gate),
    )
    return cfg, bounds


def get_instance(state: dict[str, Any], payload: dict[str, Any], now: float) -> dict[str, Any]:
    agent_id = payload.get("agent_id")
    key = str(agent_id) if agent_id else f"main:{payload.get('session_id') or ''}"
    inst = state["agents"].get(key)
    if inst is None:
        name = str(payload["agent_type"])
        inst = {
            "key": key,
            "name": name,
            "role": agent_roles.role_for_member(name),
            "agent_id": agent_id,
            "session_id": payload.get("session_id"),
            "created": now,
            "offset": 0,
            "calls": 0,
            "tok": {k: 0 for k in TOK_KEYS},
            "ws": ensure_worker_strike_state({}),
            "alerted_keys": {},
            "ctx_at_progress": {},
            "progress_seen": {},
            "last_progress_event": {},
            "read_slices_by_agent": {},
            "read_counts_by_agent": {},
            "cg_calls": 0,
            "src_reads": 0,
            "chief_reads": 0,
        }
        state["agents"][key] = inst
    inst["seen"] = now
    return inst


def transcript_for(payload: dict[str, Any]) -> Path | None:
    if payload.get("agent_transcript_path"):
        return Path(str(payload["agent_transcript_path"])).expanduser()
    main = payload.get("transcript_path")
    if not main:
        return None
    main_path = Path(str(main)).expanduser()
    agent_id = payload.get("agent_id")
    if not agent_id:
        return main_path
    sub = main_path.with_suffix("") / "subagents"
    for fname in (f"agent-{agent_id}.jsonl", f"{agent_id}.jsonl"):
        if (sub / fname).is_file():
            return sub / fname
    return None


def ingest(inst: dict[str, Any], path: Path | None, cfg: WatchdogConfig, state: dict[str, Any]) -> list[str]:
    """Read new assistant usage rows; return W9_CACHE_MISS alerts (suppressed on the first read)."""
    alerts: list[str] = []
    if path is None or not path.is_file():
        return alerts
    if inst.get("transcript") != str(path):
        inst["transcript"], inst["offset"] = str(path), 0
    first_read = inst["calls"] == 0
    size = path.stat().st_size
    offset = int(inst.get("offset", 0))
    if size < offset:
        offset = 0
    if size == offset:
        return alerts
    with path.open("rb") as fh:
        fh.seek(offset)
        data = fh.read(size - offset)
    end = data.rfind(b"\n")
    if end < 0:
        return alerts
    inst["offset"] = offset + end + 1
    weights = _weights()
    quota_ts = float((state.get("quota") or {}).get("ts") or 0)
    for raw in data[: end + 1].splitlines():
        if b'"assistant"' not in raw:
            continue
        try:
            row = json.loads(raw)
        except ValueError:
            continue
        if row.get("type") != "assistant" or (row.get("isSidechain") and not inst.get("agent_id")):
            continue
        msg = row.get("message") or {}
        usage = msg.get("usage") or {}
        if not usage:
            continue
        mid = str(msg.get("id") or row.get("uuid") or "")
        out = int(usage.get("output_tokens") or 0)
        ts_dt = parse_iso_utc(str(row.get("timestamp") or ""))
        ts = ts_dt.timestamp() if ts_dt else None
        fam = agent_roles.model_family(str(msg.get("model") or instance_model(inst)))
        if mid and mid == inst.get("last_msg_id"):
            extra = out - int(inst.get("last_out", 0))
            if extra > 0:
                inst["tok"]["out"] += extra
                inst["last_out"] = out
                if ts is None or ts >= quota_ts:
                    burn = state["wtok_since_quota"]
                    burn[fam] = float(burn.get(fam, 0.0)) + weights["output"] * extra
            continue
        cc = usage.get("cache_creation") or {}
        tok = {
            "in": int(usage.get("input_tokens") or 0),
            "cw1h": int(cc.get("ephemeral_1h_input_tokens") or 0),
            "cr": int(usage.get("cache_read_input_tokens") or 0),
            "out": out,
        }
        cw_total = int(usage.get("cache_creation_input_tokens") or 0)
        tok["cw"] = max(0, cw_total - tok["cw1h"])
        ctx = tok["in"] + cw_total + tok["cr"]
        if tok["cw1h"]:
            inst["ttl"] = "1h"
        elif cw_total:
            inst["ttl"] = "5m"
        prev = int(inst.get("last_ctx", 0))
        if (
            not first_read
            and prev >= cfg.cache_miss_ctx_min
            and cw_total >= cfg.cache_miss_ctx_min
            and tok["cr"] < cfg.cache_miss_retention_ratio * prev
        ):
            gap = f" after {int(ts - float(inst['last_ts']))}s" if ts and inst.get("last_ts") else ""
            alerts.append(
                f"[W9_CACHE_MISS] {inst['name']} cache miss{gap} at {prev:,} ctx ({cw_total:,} re-written, "
                f"{int(100 * tok['cr'] / prev)}% retained); run Red commands only on Turn 1 of a fresh agent."
            )
        inst["last_msg_id"], inst["last_out"] = mid, out
        if msg.get("model"):
            inst["model"] = str(msg["model"])
        inst.setdefault("first_ctx", ctx)
        if ts:
            inst.setdefault("first_ts", ts)
            inst["last_ts"] = ts
        inst["last_ctx"] = ctx
        inst["peak_ctx"] = max(int(inst.get("peak_ctx", 0)), ctx)
        inst["calls"] += 1
        for k in TOK_KEYS:
            inst["tok"][k] += tok[k]
        if ts is None or ts >= quota_ts:
            burn = state["wtok_since_quota"]
            burn[fam] = float(burn.get(fam, 0.0)) + call_wtok(tok, weights)
    if first_read and inst["calls"]:
        name = inst["name"]
        inst["ctx_at_progress"].setdefault(name, int(inst["first_ctx"] if inst.get("agent_id") else inst["last_ctx"]))
    return alerts


def evaluate_context(inst: dict[str, Any], cfg: WatchdogConfig, bounds: dict[str, Any]) -> list[str]:
    res = CheckResult()
    name, peak = inst["name"], int(inst.get("peak_ctx", 0))
    evaluate_w9_context(name=name, cid=inst["key"], peak_ctx=peak, cfg=cfg, state=inst, res=res)
    evaluate_w10_progress(name=name, peak_ctx=peak, has_active_compute=False, cfg=cfg, state=inst, res=res)
    target = int(bounds.get("target_ctx") or 0)
    if target and peak >= target and inst["role"] in EOQ_ROLES and not inst["alerted_keys"].get("w9_eoq"):
        inst["alerted_keys"]["w9_eoq"] = True
        res.alerts.append(
            f"[W9_EOQ] {name} reached EOQ target {target:,} ctx (band {int(bounds.get('min_restart_ctx', 0)):,}–"
            f"{int(bounds.get('max_ctx', 0)):,}); hand off at the next clean commit if >= 20 turns remain."
        )
    if is_chief_scientist(name) and inst["calls"] > cfg.chief_max_calls_per_wake:
        if not inst["alerted_keys"].get("w10_chief_calls"):
            inst["alerted_keys"]["w10_chief_calls"] = True
            res.alerts.append(
                f"[W10_CHIEF_CALLS] {name} reached {inst['calls']} calls in one request (limit "
                f"{cfg.chief_max_calls_per_wake}); synthesize the ruling now or delegate probes."
            )
    return res.alerts


# ---------------------------------------------------------------- long-command gate (W9_LONG_CMD)


def duration_key(cmd: str) -> str | None:
    """Exact command identity without ``cd`` prefixes, redirections or trailing output filters."""
    collapsed = CD_PREFIX_RE.sub("", " ".join(cmd.split()))
    collapsed = OUTPUT_FILTER_RE.sub("", REDIRECT_RE.sub(" ", collapsed)).strip()
    return f"cmd:{collapsed[:160]}" if collapsed else None


def classify_cmd(cmd: str, durations: dict[str, Any], cfg: WatchdogConfig) -> tuple[str, str, str]:
    """Return (tier, label, reason) with tier green, amber or red (token_efficiency_strategy.md §4.2).

    As in the Antigravity watchdog, an observed tier needs two slow runs: the second-slowest of the
    last ``RECENT_DURATIONS`` runs decides, so a single compile-inclusive outlier never gates a command.
    """
    key = duration_key(cmd) or ""
    label = normalize_cmd_key(cmd) or key.removeprefix("cmd:")[:80]
    if is_known_long_cmd(cmd.lower()):
        return "red", label, "known >=5m suite"
    rec = durations.get(key)
    recent = sorted((float(x) for x in rec.get("recent", [])), reverse=True) if isinstance(rec, dict) else []
    observed = recent[1] if len(recent) >= 2 else 0.0
    if observed >= cfg.slow_cmd_runtime_secs:
        return "red", label, f"observed {int(observed)}s"
    if observed >= cfg.amber_cmd_runtime_secs:
        return "amber", label, f"observed {int(observed)}s"
    return "green", label, ""


def pre_tool_use(
    inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float
) -> dict[str, Any] | None:
    cmd = str((payload.get("tool_input") or {}).get("command") or "")
    if payload.get("tool_name") != "Bash" or not cmd.strip():
        return None
    tier, key, reason = classify_cmd(cmd, state["durations"], cfg)
    if tier == "green":
        return None
    ctx = int(inst.get("last_ctx", 0))
    gate = cfg.long_cmd_ctx_gate if tier == "red" else cfg.amber_cmd_ctx_gate
    name = inst["name"]
    over_gate = ctx > gate and inst.get("ttl") != "1h"
    # Turn-1 agents (a verifier, or a worker before its first edit) are the gate's sanctioned runners.
    turn1 = is_verifier(name) or (is_implementation_worker(name) and not inst.get("edited"))
    if over_gate and not turn1:
        text = (
            f"[W9_LONG_CMD] {name}: `{key}` is {tier.capitalize()} ({reason}) and context is {ctx:,} > {gate:,} "
            "on a 5-minute cache. Do not run it here. Commit clean code, stack the command in "
            "scratch/handoff_<phase>.md (<= 2 KB; `verification-only: true` if no edits remain) and report it so a "
            "fresh worker or verifier runs it on Turn 1."
        )
        akey = f"w9_long_cmd:{key}"
        if not inst["alerted_keys"].get(akey):
            inst["alerted_keys"][akey] = True
            _add_alert(state, text, now)
        return {
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": text,
            }
        }
    if over_gate:
        akey = f"w9_long_cmd_turn1:{key}"
        if not inst["alerted_keys"].get(akey):
            inst["alerted_keys"][akey] = True
            _add_alert(
                state,
                f"[W9_LONG_CMD] {name} ran Turn-1 {tier.capitalize()} command `{key}` ({reason}) at {ctx:,} ctx "
                f"(gate {gate:,}); allowed with no edit-loop context to hand off.",
                now,
            )
    tool_input = payload.get("tool_input") or {}
    raise_timeout = int(tool_input.get("timeout") or 0) < BASH_MAX_TIMEOUT_MS and payload.get("permission_mode") != "auto"
    note = (
        f"[W9_LONG_CMD] {tier.capitalize()} command ({reason}) allowed at {ctx:,} ctx"
        + (f" with timeout raised to {BASH_MAX_TIMEOUT_MS} ms" if raise_timeout else "; pass `timeout: 600000`")
        + ". If it moves to the background, wait for its completion notification instead of polling or ending "
        "your turn."
    )
    out: dict[str, Any] = {"hookEventName": "PreToolUse", "additionalContext": note}
    if raise_timeout:
        # No permissionDecision: permission rules still apply to the updated input.
        out["updatedInput"] = {**tool_input, "timeout": BASH_MAX_TIMEOUT_MS}
    return {"hookSpecificOutput": out}


# ---------------------------------------------------------------- post-tool checks (W2, W9, W10)


def _bash_result(payload: dict[str, Any]) -> tuple[str, int | None]:
    resp = payload.get("tool_response")
    if isinstance(resp, dict):
        text = "\n".join(str(resp.get(k) or "") for k in ("stdout", "stderr"))
    else:
        text = "" if resp is None else str(resp)
    err = str(payload.get("error") or "")
    if payload.get("hook_event_name") != "PostToolUseFailure":
        return text, 0
    match = EXIT_RE.search(err)
    if "timed out" in err.lower() and not match:
        return f"{err}\n{text}", None
    return f"{err}\n{text}", int(match.group(1)) if match else 1


def _record_duration(state: dict[str, Any], cmd: str, secs: float, now: float) -> None:
    key = duration_key(cmd)
    if not key or (key not in state["durations"] and secs < DURATION_MIN_SECS):
        return
    rec = state["durations"].setdefault(key, {"recent": [], "count": 0})
    rec["recent"] = (list(rec.get("recent", [])) + [round(secs, 1)])[-RECENT_DURATIONS:]
    rec["count"] = int(rec.get("count", 0)) + 1
    rec["ts"] = now


def _mark_progress(inst: dict[str, Any], label: str) -> None:
    name = inst["name"]
    inst["ctx_at_progress"][name] = int(inst.get("peak_ctx", 0))
    inst["progress_seen"][name] = True
    inst["last_progress_event"][name] = label


def _post_bash(
    inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float
) -> list[str]:
    alerts: list[str] = []
    name, ws = inst["name"], inst["ws"]
    cmd = str((payload.get("tool_input") or {}).get("command") or "")
    low = cmd.lower()
    text, exit_code = _bash_result(payload)
    secs = float(payload.get("duration_ms") or 0) / 1000.0
    if "moved to the background" in text:
        secs = max(secs, cfg.slow_cmd_runtime_secs)
    _record_duration(state, cmd, secs, now)
    if CODEGRAPH_CMD_RE.search(low):
        inst["cg_calls"] += 1
    pending: dict[str, list[tuple[str, str]]] = {}
    failed = TEST_FAIL_RE.findall(text)
    cum_unc = inst["tok"]["in"] + inst["tok"]["cw"] + inst["tok"]["cw1h"]
    if failed:
        record_test_failures(
            ws=ws,
            name=name,
            cid=inst["key"],
            step_idx=inst["calls"],
            failed_tests=failed,
            scan_content=text,
            cum_unc=cum_unc,
            cum_out=inst["tok"]["out"],
            cfg=cfg,
            state=inst,
            pending_alerts=pending,
        )
    elif exit_code == 0 and "test result: ok." in text and "0 failed" in text and "FAILED" not in text:
        record_test_pass(ws, pending)
    elif exit_code == 101 and ("error[E" in text or "could not compile" in text) and not low.lstrip().startswith(("rg ", "grep ")):
        if ws.get("saw_edit"):
            ws["compile_streak"] = int(ws.get("compile_streak", 0)) + 1
            ws["saw_edit"] = False
            akey = f"w2_compile:{inst['key']}:{ws['compile_streak']}"
            if ws["compile_streak"] >= 3 and not inst["alerted_keys"].get(akey):
                inst["alerted_keys"][akey] = True
                alerts.append(
                    f"[W2_COMPILE] {name} hit {ws['compile_streak']} consecutive compile-fail edit cycles; halt & escalate."
                )
    elif exit_code == 0:
        ws["compile_streak"] = 0
    flush_pending_w2_alerts(pending, inst, alerts)
    if is_coordinator(name) and ("git merge" in low or "swarm_merge.py" in low):
        _mark_progress(inst, "merge")
    elif is_implementation_worker(name) and "git commit" in low:
        _mark_progress(inst, "commit")
    elif is_implementation_worker(name) and any(t in low for t in ("cargo test", "verify-", "check_retained_baselines")):
        _mark_progress(inst, "test/verify")
    return alerts


def _post_read(inst: dict[str, Any], payload: dict[str, Any], cfg: WatchdogConfig) -> list[str]:
    alerts: list[str] = []
    name = inst["name"]
    args = payload.get("tool_input") or {}
    path = normalize_read_path(str(args.get("file_path") or ""), Path(str(payload.get("cwd") or cfg.repo_dir)))
    if is_implementation_worker(name) and path.startswith("src/"):
        inst["src_reads"] += 1
        if inst["src_reads"] >= cfg.worker_no_cg_src_reads_warn and inst["cg_calls"] == 0:
            if not inst["alerted_keys"].get("w10_no_cg"):
                inst["alerted_keys"]["w10_no_cg"] = True
                alerts.append(
                    f"[W10_NO_CODEGRAPH] {name} made {inst['src_reads']} src/ reads with 0 CodeGraph queries; use "
                    "codegraph_explore before reading files."
                )
    if is_chief_scientist(name) and path.startswith(("src/", "tests/")):
        inst["chief_reads"] += 1
        if inst["chief_reads"] > cfg.chief_max_src_reads_per_session and not inst["alerted_keys"].get("w10_chief_reads"):
            inst["alerted_keys"]["w10_chief_reads"] = True
            alerts.append(
                f"[W10_CHIEF_READS] {name} read {inst['chief_reads']} src/tests slices (limit "
                f"{cfg.chief_max_src_reads_per_session}); rely on the evidence packet and diagnostic findings."
            )
    if not path.startswith(("docs/instructions/", ".agents/skills/", ".claude/")):
        start = int(args.get("offset") or 0)
        limit = int(args.get("limit") or 0)
        count = record_agent_reread(inst, cfg.phase_id, name, path, start, start + limit if limit else 10**9)
        rkey = f"w10_reread:{path}"
        if count == cfg.reread_warn_count and not inst["alerted_keys"].get(rkey):
            inst["alerted_keys"][rkey] = True
            alerts.append(f"[W10_REREAD] {name} read {path} {count} times this phase.")
    return alerts


def post_tool_use(
    inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float
) -> list[str]:
    tool = str(payload.get("tool_name") or "")
    name = inst["name"]
    alerts: list[str] = []
    if tool == "Bash":
        alerts += _post_bash(inst, payload, state, cfg, now)
    elif tool == "Read":
        alerts += _post_read(inst, payload, cfg)
    elif tool.startswith("mcp__codegraph"):
        inst["cg_calls"] += 1
    elif tool in EDIT_TOOLS:
        inst["ws"]["saw_edit"] = inst["edited"] = True
        path = str((payload.get("tool_input") or {}).get("file_path") or "")
        rel = normalize_read_path(path, Path(str(payload.get("cwd") or cfg.repo_dir)))
        if is_scientific_role(name) and (rel.startswith("docs/") or "scratch" in path):
            _mark_progress(inst, "doc/brief write")
        elif is_implementation_worker(name):
            _mark_progress(inst, "edit")
    elif tool in AGENT_TOOLS and is_coordinator(name):
        _mark_progress(inst, "spawn")
    return alerts


def _quota_self_check(inst: dict[str, Any], state: dict[str, Any], now: float) -> list[str]:
    if is_coordinator(inst["name"]):
        return []
    status = quota_status(state, now, inst["role"])
    if status["verdict"] not in ("QUOTA_PAUSE", "QUOTA_WEEKLY_CAP"):
        return []
    akey = f"w8:{status['verdict']}:{status.get('resume_at')}"
    if inst["alerted_keys"].get(akey):
        return []
    inst["alerted_keys"][akey] = True
    tag = "W8_WEEKLY_CAP" if status["verdict"] == "QUOTA_WEEKLY_CAP" else "W8_PAUSE"
    return [
        f"[{tag}] {inst['name']}: {status.get('reason', 'quota low')}. Finish the current atomic step, keep WIP "
        "uncommitted (never commit broken code) and return [quota-checkpoint] with the exact next step."
    ]


# ---------------------------------------------------------------- hook dispatcher


def _dedupe(state: dict[str, Any], event: str, payload: dict[str, Any], now: float) -> bool:
    """Agent, skill and settings hooks can all fire for one event; process it once."""
    ident = payload.get("tool_use_id")
    if event == "SubagentStop":
        ident = payload.get("agent_id")
    elif event in ("PreCompact", "StopFailure"):
        ident = f"{payload.get('agent_id') or payload.get('session_id')}:{int(now // DEDUPE_WINDOW_SECS)}"
    if not ident:
        return False
    key = f"{event}:{ident}"
    if key in state["seen"]:
        return True
    state["seen"][key] = now
    return False


def _post_output(event: str, own: list[str]) -> dict[str, Any] | None:
    if not own:
        return None
    text = "\n".join(own)
    if any(a in text for a in HALT_ACTIONS):
        return {"decision": "block", "reason": text}
    return {"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}


def _subagent_stop(inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], sdir: Path, now: float) -> None:
    message = str(payload.get("last_assistant_message") or "")
    size = len(message.encode("utf-8"))
    if size > MAX_REPORT_BYTES:
        _add_alert(
            state,
            f"[W1_SIZE] {inst['name']} returned a {size:,} B report (limit {MAX_REPORT_BYTES:,} B); ask for a "
            "compact report or a scratch pointer.",
            now,
        )
    row = {
        "agent_id": inst.get("agent_id"),
        "name": inst["name"],
        "role": inst["role"],
        "model": instance_model(inst),
        "start_ts": inst.get("first_ts", inst["created"]),
        "stop_ts": now,
        "calls": inst["calls"],
        "first_ctx": inst.get("first_ctx", 0),
        "peak_ctx": inst.get("peak_ctx", 0),
        "tok": inst["tok"],
        "wtok": round(call_wtok(inst["tok"])),
        "report_bytes": size,
    }
    _append_jsonl(sdir / "ledger.jsonl", row)
    state["calibration"] = calibrate(sdir)
    state["agents"].pop(inst["key"], None)


def handle_hook(payload: dict[str, Any], sdir: Path, now: float, as_name: str | None = None) -> str:
    """Process one hook event and return the stdout Claude Code should receive."""
    event = str(payload.get("hook_event_name") or "")
    if as_name and not payload.get("agent_type") and not payload.get("agent_id"):
        payload = {**payload, "agent_type": as_name}
    name = str(payload.get("agent_type") or "")
    if event == "StopFailure":
        if payload.get("error") == "rate_limit":
            with locked_state(sdir, now) as state:
                if _dedupe(state, event, payload, now):
                    return ""
                state["rate_limited"] = {
                    "ts": now,
                    "agent": name,
                    "details": str(payload.get("error_details") or payload.get("last_assistant_message"))[:300],
                    "resume_at": rate_limit_resume_at(state, now),
                }
                _add_alert(state, f"[W8_429] {name or 'session'} hit the Claude rate limit; pause dispatch until reset.", now)
        return ""
    if not name.startswith(AGENT_PREFIX):
        return ""
    with locked_state(sdir, now) as state:
        if _dedupe(state, event, payload, now):
            return ""
        inst = get_instance(state, payload, now)
        if payload.get("model"):
            inst.setdefault("model", str(payload["model"]))
        repo = Path(str(payload.get("cwd") or DEFAULT_REPO_DIR))
        cfg, bounds = config_for(inst, repo)
        for text in ingest(inst, transcript_for(payload), cfg, state):
            _add_alert(state, text, now)
        if event == "PreToolUse":
            out = pre_tool_use(inst, payload, state, cfg, now)
            return json.dumps(out) if out else ""
        if event in ("PostToolUse", "PostToolUseFailure"):
            own = post_tool_use(inst, payload, state, cfg, now)
            own += evaluate_context(inst, cfg, bounds)
            own += _quota_self_check(inst, state, now)
            own = [_add_alert(state, a, now) for a in own]
            out = _post_output(event, own)
            return json.dumps(out) if out else ""
        if event == "SubagentStop":
            _subagent_stop(inst, payload, state, sdir, now)
            return ""
        if event == "PreCompact":
            if not is_coordinator(inst["name"]):
                _add_alert(
                    state,
                    f"[W9_COMPACT] {inst['name']} {payload.get('trigger', 'auto')} compaction at "
                    f"{int(inst.get('last_ctx', 0)):,} ctx; land a checkpoint commit and respawn fresh.",
                    now,
                )
            return COMPACTION_GUIDE
    return ""


# ---------------------------------------------------------------- CLI


def report(sdir: Path, now: float, role: str | None, keep: bool) -> tuple[str, int]:
    with locked_state(sdir, now) as state:
        alerts = [str(a["text"]) for a in state["alerts"]]
        if not keep:
            state["alerts"] = []
        status = quota_status(state, now, role)
        live = sorted(
            f"{a['name'].removeprefix(AGENT_PREFIX)}({_ktok(a.get('last_ctx', 0))})"
            for a in state["agents"].values()
            if now - float(a.get("seen", 0)) < 1800
        )
    budget = REPORT_MAX_LINES - 1
    lines = alerts if len(alerts) <= budget else alerts[: budget - 1] + [f"... {len(alerts) - budget + 1} more alerts"]
    lines = lines or ["OK NO_ALERT"]
    lines.append(f"STATUS {quota_line(status)} live={','.join(live) or 'none'}")
    return "\n".join(lines), QUOTA_EXIT[status["verdict"]]


def _log_error(sdir: Path) -> None:
    with contextlib.suppress(OSError):
        sdir.mkdir(parents=True, exist_ok=True)
        with (sdir / "errors.log").open("a", encoding="utf-8") as fh:
            fh.write(f"{datetime.now(timezone.utc).isoformat()} {traceback.format_exc()}\n")


def _read_stdin() -> dict[str, Any]:
    raw = sys.stdin.read()
    payload = json.loads(raw) if raw.strip() else {}
    return payload if isinstance(payload, dict) else {}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_hook = sub.add_parser("hook")
    p_hook.add_argument("--as", dest="as_name", help="agent name for main-session events without agent_type")
    sub.add_parser("statusline")
    p_report = sub.add_parser("report")
    p_report.add_argument("--role", help="role about to be dispatched (adds its quota projection)")
    p_report.add_argument("--keep", action="store_true", help="do not clear the reported alerts")
    p_quota = sub.add_parser("quota")
    p_quota.add_argument("--role")
    p_quota.add_argument("--json", action="store_true")
    p_quota.add_argument("--clear-rate-limit", action="store_true", help="clear a 429 pause after the User confirms")
    sub.add_parser("calibrate")
    args = parser.parse_args(argv)
    sdir, now = state_dir(), time.time()
    if args.cmd in ("hook", "statusline"):
        try:
            payload = _read_stdin()
            if args.cmd == "hook":
                out = handle_hook(payload, sdir, now, args.as_name)
            else:
                out = record_statusline(payload, sdir, now)
        except Exception:  # noqa: BLE001 - a hook must never break the Claude Code session
            _log_error(sdir)
            out = "arkhe watchdog error (see errors.log)" if args.cmd == "statusline" else ""
        if out:
            print(out)
        return 0
    if args.cmd == "report":
        text, code = report(sdir, now, args.role, args.keep)
        print(text)
        return code
    if args.cmd == "quota":
        with locked_state(sdir, now) as state:
            if args.clear_rate_limit:
                state["rate_limited"] = None
            status = quota_status(state, now, args.role)
        print(json.dumps(status, sort_keys=True) if args.json else quota_line(status))
        return QUOTA_EXIT[status["verdict"]]
    result = calibrate(sdir)
    with locked_state(sdir, now) as state:
        state["calibration"] = result
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
