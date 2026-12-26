#!/usr/bin/env python3
"""Zero-token Claude Code watchdog for Arkhe roles (W1_SIZE, W2, W8, W9, W10).

Claude Code runs ``hook`` from the hooks generated into ``.claude/agents/arkhe-claude-*.md`` and
``statusline`` from ``.claude/settings.json``; neither spends model tokens. The coordinator runs
``preflight`` before each dispatch and ``report`` after each result. See docs/instructions/harness/claude.md.

CLI:
  python3 scripts/claude_watchdog.py hook                        # hook entry point (JSON on stdin)
  python3 scripts/claude_watchdog.py statusline                  # statusLine command (JSON on stdin)
  python3 scripts/claude_watchdog.py report [--role R] [--keep]  # pending alerts + quota verdict
  python3 scripts/claude_watchdog.py quota [--role R] [--json]   # quota verdict only
  python3 scripts/claude_watchdog.py preflight --role R [...]    # W11/W12 pre-dispatch check
  python3 scripts/claude_watchdog.py stamp-index                 # stamp indexed_head = main HEAD
  python3 scripts/claude_watchdog.py authorize TOKEN             # authorize W3/W12 guarded edit
  python3 scripts/claude_watchdog.py calibrate                   # quota burn per role/model/effort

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
import sys
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterator

import agent_roles
from swarm_common import DEFAULT_REPO_DIR, load_json_file, save_json_atomic
from watchdog.claude_guards import (
    _git,
    check_edit_integrity,
    check_halted_pre_tool,
    is_scratch_path,
    check_subagent_report_evidence,
    run_claude_preflight,
)
from watchdog import claude_calibration, claude_coord, claude_dispatch, claude_lifecycle, verifier_gate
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
from watchdog.quota_history import accept, live_rows, weekly_ratio
from watchdog.quota_wait import quota_wait
from watchdog.shell_reads import shell_read_paths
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
BASH_MAX_TIMEOUT_MS = 600_000  # Fallback floor; .claude/settings.json raises BASH_MAX_TIMEOUT_MS to 3 h.
BASH_HARD_CAP_MS = claude_coord.BASH_HARD_CAP_SECS * 1000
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
BACKGROUNDED_RE = re.compile(r"^Command was moved to the background \(ID:", re.MULTILINE)  # the harness's own notice
CD_PREFIX_RE = re.compile(r"^(?:cd\s+\S+\s*&&\s*)+")
REDIRECT_RE = re.compile(r"\s(?:\d?>&\d|\d?>\s*/dev/null)")
OUTPUT_FILTER_RE = re.compile(r"\s*\|\s*(?:tail|head|grep|egrep|rg|tee|sed|awk|cut|sort|uniq|wc|less)\b.*$")
VOLATILE_OUT_ARG_RE = re.compile(r"\s(?:--out(?:put)?|-o)(?:=|\s+)\S+")
COMPACTION_GUIDE = (
    "Arkhe compaction: keep verbatim the brief path, base commit and HEAD, files changed, strike counts "
    "with failing test names and signatures, binding limits, the scratch handoff path and the exact next "
    "step. Drop raw tool output that is already summarized."
)


def state_dir() -> Path:
    return Path(os.environ.get("ARKHE_CLAUDE_WATCHDOG_DIR") or "/tmp/arkhe_claude_watchdog")


def _init_state(state: dict[str, Any]) -> dict[str, Any]:
    for key in ("seen", "durations", "agents", "wtok_since_quota", "alerted_keys"):
        state.setdefault(key, {})
    for key in ("alerts", "authorized_tokens", "spawn_history"):
        state.setdefault(key, [])
    state.setdefault("quota", None)
    state.setdefault("rate_limited", None)
    state.setdefault("calibration", {})
    state.setdefault("indexed_head", None)
    state.setdefault("last_budget_head", None)
    state.setdefault("stopped", {})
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


def _weights(model: str | None = None) -> dict[str, float]:
    return agent_roles.token_weights(CLAUDE, model)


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
    """Median 5h-window points per role and per model, never mixing model versions or efforts."""
    history = _read_jsonl(sdir / "quota_history.jsonl")
    return {**claude_calibration.calibrate(
        _read_jsonl(sdir / "ledger.jsonl"), live_rows(history),
        max_gap_secs=CALIBRATION_MAX_GAP_SECS, min_samples=CALIBRATION_MIN_SAMPLES,
    ), "weekly_window_ratio": weekly_ratio(history)}


# ---------------------------------------------------------------- quota (W8)


def weekly_cap_pct() -> float:
    """7-day percentage left at which the run stops; Claude's own setting, apart from the 5-hour pause line."""
    return float(agent_roles.load_registry()["harnesses"][CLAUDE]["weekly_cap_pct"])


def user_quota_floor() -> int | None:
    """The User's 5-hour floor for this session (``ARKHE_QUOTA_FLOOR_PCT`` at launch); None keeps the defaults."""
    raw = os.environ.get("ARKHE_QUOTA_FLOOR_PCT", "")
    return int(raw) if raw.isdecimal() and 1 <= int(raw) <= 99 else None


def _five_hour_equivalent(seven_left: float, cfg: WatchdogConfig) -> float:
    """Weekly remaining on the 5-hour scale, so one spawn margin fits both windows: the cap maps to the pause line."""
    return round(min(100.0, cfg.quota_pause_pct + (seven_left - weekly_cap_pct()) * cfg.weekly_cap_window_ratio), 1)


def quota_status(
    state: dict[str, Any], now: float, role: str | None = None, model: str | None = None, effort: str | None = None
) -> dict[str, Any]:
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
    rates = claude_calibration.effective_rates(state)
    burn = sum(float(w) / 1e6 * rates[f] for f, w in state["wtok_since_quota"].items() if f in rates)
    five = out["windows"].get("five_hour")
    if five and burn > 0.0 and not (five["resets_at"] and now >= float(five["resets_at"])):
        five["est_remaining"] = round(max(0.0, five["remaining"] - burn), 1)
    seven = out["windows"].get("seven_day")
    if seven and burn > 0.0 and not (seven["resets_at"] and now >= float(seven["resets_at"])):
        seven_burn = burn / cfg.weekly_cap_window_ratio
        seven["est_remaining"] = round(max(0.0, seven["remaining"] - seven_burn), 1)
    rl = state.get("rate_limited")
    if rl and rl.get("resume_at") is not None and now >= float(rl["resume_at"]):
        rl = None
    if not out["windows"] and not rl:
        return out
    model, effort = claude_calibration.dispatched(role, model, effort)
    proj, proj_label = claude_calibration.role_projection(state, role, model, effort)
    if model and agent_roles.model_family(model) == "opus":
        min_pct = max(cfg.carbon_freeze_pct, cfg.quota_pause_pct + (proj or 0))
    else:
        default_min = DEFAULT_MIN_QUOTA_PCT if user_quota_floor() is None else cfg.quota_pause_pct
        min_pct = max(default_min, cfg.quota_pause_pct + (proj or 0))
    effective = [five.get("est_remaining", five["remaining"])] if five else []
    if seven:
        effective.append(_five_hour_equivalent(seven.get("est_remaining", seven["remaining"]), cfg))
    eff = min(effective) if effective else None
    out.update({"min_pct": min_pct, "projection": proj_label, "effective": eff})
    out["parallel"] = eff is not None and eff >= cfg.parallel_min_quota_pct
    if rl and (rl.get("resume_at") is None or now < float(rl["resume_at"])):
        known = rl.get("resume_at") is not None
        out["resume_at"] = _iso(rl["resume_at"]) if known else "after `quota --clear-rate-limit`"
        verdict = "QUOTA_WEEKLY_CAP" if rl.get("weekly_cap") else "QUOTA_PAUSE"
        out.update(verdict=verdict, reason=f"rate limit (429) at {_iso(rl.get('ts'))}")
    elif seven and seven.get("est_remaining", seven["remaining"]) <= weekly_cap_pct():
        hours = (float(seven["resets_at"] or now) - now) / 3600.0
        out["resume_at"] = _iso(float(seven["resets_at"] or now) + QUOTA_RESUME_MARGIN_SECS)
        verdict = "QUOTA_WEEKLY_CAP" if hours > cfg.weekly_cap_reset_hours else "QUOTA_PAUSE"
        rem = seven.get("est_remaining", seven["remaining"])
        out.update(verdict=verdict, reason=f"7-day window at {rem}% remaining")
    elif five and five.get("est_remaining", five["remaining"]) <= cfg.quota_pause_pct:
        out["resume_at"] = _iso(float(five["resets_at"] or now) + QUOTA_RESUME_MARGIN_SECS)
        out.update(verdict="QUOTA_PAUSE", reason="5-hour window at or below the pause line")
    elif eff is None:
        out["verdict"] = "QUOTA_UNKNOWN"
    else:
        ok = eff > min_pct if min_pct == DEFAULT_MIN_QUOTA_PCT else eff >= min_pct
        out["verdict"] = "QUOTA_OK" if ok else "QUOTA_SPAWN_FREEZE"
    return out


def rate_limit_resume_at(state: dict[str, Any], now: float) -> tuple[float | None, bool]:
    """Return (resume_epoch, is_weekly_cap); prefer 7-day reset when the weekly window is exhausted."""
    cfg = _base_config()
    quota = state.get("quota") or {}
    seven = quota.get("seven_day")
    if isinstance(seven, dict) and seven.get("resets_at") and float(seven["resets_at"]) > now:
        seven_rem = max(0.0, 100.0 - float(seven.get("used", 0.0)))
        if seven_rem <= weekly_cap_pct():
            reset_ts = float(seven["resets_at"])
            is_weekly = (reset_ts - now) > cfg.weekly_cap_reset_hours * 3600.0
            return reset_ts + QUOTA_RESUME_MARGIN_SECS, is_weekly
    resets = [
        float(rec["resets_at"])
        for rec in (quota.get("five_hour"), quota.get("seven_day"))
        if isinstance(rec, dict) and rec.get("resets_at") and float(rec["resets_at"]) > now
    ]
    if not resets:
        return None, False
    earliest = min(resets)
    return earliest + QUOTA_RESUME_MARGIN_SECS, (earliest - now) > cfg.weekly_cap_reset_hours * 3600.0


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


def _statusline_ctx_tokens(cw_obj: dict[str, Any]) -> int:
    cur = cw_obj.get("current_usage")
    if isinstance(cur, dict):
        active = sum(
            int(cur.get(k) or 0)
            for k in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens")
        )
        if active > 0:
            return active
    return int(cw_obj.get("total_input_tokens") or 0)


def context_window_reading(payload: dict[str, Any], now: float) -> dict[str, Any] | None:
    """Main-session window facts from the status line; the auto-compact window is derived from used_percentage.

    Claude Code reports ``context_window.used_percentage`` as a percentage of the auto-compact window (or of
    ``context_window_size`` when auto-compaction is off), so ``ctx * 100 / used_percentage`` recovers it.
    """
    cw_obj = payload.get("context_window")
    if not isinstance(cw_obj, dict):
        return None
    ctx = _statusline_ctx_tokens(cw_obj)
    used = cw_obj.get("used_percentage")
    out: dict[str, Any] = {
        "ts": now,
        "model": str((payload.get("model") or {}).get("id") or ""),
        "size": int(cw_obj.get("context_window_size") or 0),
        "ctx": ctx,
        "used_pct": used,
    }
    if isinstance(used, (int, float)) and not isinstance(used, bool) and used >= 5 and ctx > 0:
        out["auto_compact_window"] = int(round(ctx * 100.0 / float(used), -3))
    return out


def _check_compact_window(state: dict[str, Any], window: dict[str, Any], now: float, coordinator: bool = False) -> None:
    """Alert once per value when the observed auto-compact window is not the registry's for this session."""
    observed = int(window.get("auto_compact_window") or 0)
    spec = agent_roles.load_registry()["harnesses"][CLAUDE]
    if coordinator and observed:
        small = int(spec.get("coordinator_compact_window") or 0)
        if small and observed > 1.5 * small and not state["alerted_keys"].get("w9_compact_window:coordinator"):
            state["alerted_keys"]["w9_compact_window:coordinator"] = True
            _add_alert(
                state,
                f"[W9_COMPACT_WINDOW] the coordinator's auto-compact window is {observed:,}, not {small:,}, so it will stop "
                "at [W9_EOQ] instead of compacting. The User can restart it with `--settings .claude/coordinator-settings.json`.",
                now,
            )
        return
    expected = int(spec.get("auto_compact_window") or 0)
    if not observed or not expected or observed >= 0.9 * expected:
        return
    akey = f"w9_compact_window:{observed}"
    if state["alerted_keys"].get(akey):
        return
    state["alerted_keys"][akey] = True
    _add_alert(
        state,
        f"[W9_COMPACT_WINDOW] main session auto-compacts near {observed:,} tokens, below the registry window "
        f"{expected:,}; set CLAUDE_CODE_AUTO_COMPACT_WINDOW={expected} in .claude/settings.json and restart.",
        now,
    )


def record_statusline(payload: dict[str, Any], sdir: Path, now: float) -> str:
    rate_limits = payload.get("rate_limits") or {}
    reading: dict[str, Any] = {}
    for win in ("five_hour", "seven_day"):
        rec = rate_limits.get(win)
        if isinstance(rec, dict) and rec.get("used_percentage") is not None:
            reading[win] = {"used": float(rec["used_percentage"]), "resets_at": rec.get("resets_at")}
    window = context_window_reading(payload, now)
    with locked_state(sdir, now) as state:
        if window is not None:
            state["context_window"] = window
            main = state["agents"].get(f"main:{payload.get('session_id') or ''}") or {}
            _check_compact_window(state, window, now, is_coordinator(str(main.get("name") or "")))
        if reading and accept(state.setdefault("quota_mark", {}), {"ts": now, **reading}):  # not an idle re-post
            row = {"ts": now, "session": str(payload.get("session_id") or "")[:8], **reading}
            prev = state.get("quota") or {}
            changed = (not prev) or any(prev.get(w) != reading.get(w) for w in ("five_hour", "seven_day"))
            if changed:
                state["quota"] = {"ts": now, **reading}
                state["wtok_since_quota"] = {}
                _append_jsonl(sdir / "quota_history.jsonl", row)
                state["history_ts"] = now
                state["calibration"] = calibrate(sdir)
            elif now - float(state.get("history_ts", 0)) >= HISTORY_HEARTBEAT_SECS:
                _append_jsonl(sdir / "quota_history.jsonl", row)
                state["history_ts"] = now
        status = quota_status(state, now)
        pending = len(state["alerts"])
    ctx = _statusline_ctx_tokens(payload.get("context_window") or {})
    parts = [f"arkhe {status['verdict'].removeprefix('QUOTA_')}"]
    for win, label in (("five_hour", "5h"), ("seven_day", "7d")):
        if win in status["windows"]:
            w = status["windows"][win]
            rem = w.get("est_remaining", w["remaining"])
            parts.append(f"{label} {rem:.0f}% left")
    if ctx:
        parts.append(f"ctx {_ktok(ctx)}")
    if pending:
        parts.append(f"{pending} alert{'s' if pending != 1 else ''}")
    return " | ".join(parts)


# ---------------------------------------------------------------- per-agent context tracking


def _base_config(repo: Path | None = None) -> WatchdogConfig:
    root = repo or DEFAULT_REPO_DIR
    cfg = WatchdogConfig(brain_dir=root, repo_dir=root, swarm_id=CLAUDE, state_file=state_dir() / "state.json",
                         weekly_cap_window_ratio=agent_roles.weekly_window_ratio(CLAUDE))
    floor = user_quota_floor()
    if floor is not None:
        cfg.quota_pause_pct = cfg.carbon_freeze_pct = floor
    return cfg


def instance_model(inst: dict[str, Any]) -> str:
    return str(inst.get("model") or agent_roles.resolve_model(inst["role"], CLAUDE))


def effective_ttl(inst: dict[str, Any]) -> str:
    """Observed cache-write TTL, else the role's registered ``cache_ttl``, else Claude's 5-minute default."""
    return str(inst.get("ttl") or agent_roles.role_cache_ttl(inst["role"], CLAUDE) or "5m")


def config_for(inst: dict[str, Any], repo: Path) -> tuple[WatchdogConfig, dict[str, Any]]:
    """Antigravity thresholds capped by the Claude model profile's EOQ max, plus the hard-5m TTL gate.

    A hard TTL has no soft hazard: below ~``slow_cmd_runtime_secs`` a command cannot evict the cache and above
    it eviction is near-certain, so 5-minute agents get one Red tier (Amber disabled) judged on the slowest
    recent run. 1-hour agents keep the Antigravity tiers only to size foreground timeouts; they are never gated.
    """
    base = _base_config(repo)
    ttl = effective_ttl(inst)
    bounds = agent_roles.session_bounds(instance_model(inst), CLAUDE, ttl)
    cap = int(bounds.get("max_ctx") or 0)
    gate_5m = agent_roles.load_registry()["harnesses"].get(CLAUDE, {}).get("five_min_cache_gate") or {}
    if ttl == "5m":
        slow_secs = float(gate_5m.get("slow_cmd_runtime_secs") or base.slow_cmd_runtime_secs)
        amber_secs, amber_ctx = slow_secs, base.long_cmd_ctx_gate
    else:
        slow_secs, amber_secs, amber_ctx = base.slow_cmd_runtime_secs, base.amber_cmd_runtime_secs, base.amber_cmd_ctx_gate

    def lim(value: int) -> int:
        return min(value, cap) if cap > 0 else value

    cfg = dataclasses.replace(
        base,
        coordinator_ctx_warn=lim(base.coordinator_ctx_warn),
        worker_ctx_warn=lim(base.worker_ctx_warn),
        verifier_ctx_warn=lim(base.verifier_ctx_warn),
        senior_ctx_warn=cap or base.senior_ctx_warn,  # the model profile's own ceiling, not another harness's
        diag_ctx_warn=lim(base.diag_ctx_warn),
        chief_ctx_hard=lim(base.chief_ctx_hard),
        chief_ctx_warn=min(base.chief_ctx_warn, lim(base.chief_ctx_hard)),
        long_cmd_ctx_gate=int(bounds.get("long_cmd_ctx_gate") or base.long_cmd_ctx_gate),
        slow_cmd_runtime_secs=slow_secs,
        amber_cmd_runtime_secs=amber_secs,
        amber_cmd_ctx_gate=amber_ctx,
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
        if not agent_id and is_coordinator(name):
            claude_lifecycle.drop_stale_context_alerts(state)
    inst["seen"] = now
    verifier_gate.note_verifier_start(state, inst)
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
        if row.get("effort"):
            inst["effort"] = row["effort"] if inst.get("effort") in (None, row["effort"]) else "mixed"
        for block in msg.get("content") or []:
            if isinstance(block, dict) and block.get("type") == "tool_use" and str(block.get("name", "")).startswith("mcp__codegraph"):
                _count_cg(inst, str(block.get("id") or ""))
        usage = msg.get("usage") or {}
        if not usage:
            continue
        mid = str(msg.get("id") or row.get("uuid") or "")
        out = int(usage.get("output_tokens") or 0)
        ts_dt = parse_iso_utc(str(row.get("timestamp") or ""))
        ts = ts_dt.timestamp() if ts_dt else None
        model = str(msg.get("model") or instance_model(inst))
        fam, weights = agent_roles.model_family(model), _weights(model)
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
            actual_model = str(msg["model"])
            inst["model"] = actual_model
            ok, detail = agent_roles.check_model(
                inst["name"], agent_roles.model_family(actual_model), harness=CLAUDE, strict=False
            )
            if not ok:
                mkey = f"w1_model:{actual_model}"
                if not inst["alerted_keys"].get(mkey):
                    inst["alerted_keys"][mkey] = True
                    alerts.append(
                        f"[W1_MODEL] {inst['name']} runs on {actual_model} ({detail}); "
                        "stop and re-dispatch with the registered role model."
                    )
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
        action = (
            "have the Senior Scientist refresh the Resume Checkpoint, finish running work and stop dispatching."
            if is_coordinator(name) else "hand off at the next clean commit if >= 20 turns remain."
        )
        res.alerts.append(
            f"[W9_EOQ] {name} reached EOQ target {target:,} ctx (band {int(bounds.get('min_restart_ctx', 0)):,}–"
            f"{int(bounds.get('max_ctx', 0)):,}); {action}"
        )
    cliff = int((bounds.get("eoq") or {}).get("price_cliff_ctx") or 0)
    if cliff and peak >= cliff and not inst["alerted_keys"].get("w9_price_step"):
        inst["alerted_keys"]["w9_price_step"] = True
        res.alerts.append(
            f"[W9_PRICE_STEP] {name} reached {peak:,} ctx at the {instance_model(inst)} long-context price step "
            f"(cap {cliff:,}); every further request bills at the higher tier, so checkpoint and restart now."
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
    """Exact command identity without ``cd`` prefixes, redirections, volatile output paths or trailing filters."""
    collapsed = CD_PREFIX_RE.sub("", " ".join(cmd.split()))
    collapsed = VOLATILE_OUT_ARG_RE.sub("", collapsed)
    collapsed = OUTPUT_FILTER_RE.sub("", REDIRECT_RE.sub(" ", collapsed)).strip()
    return f"cmd:{collapsed[:160]}" if collapsed else None


def classify_cmd(
    cmd: str, durations: dict[str, Any], cfg: WatchdogConfig, *, tail_max: bool = False
) -> tuple[str, str, str]:
    """Return (tier, label, reason) with tier green, amber or red (token-efficiency-strategy.md §4.2–4.3).

    On a soft cache (Antigravity, or a 1-hour Claude cache) an observed tier needs two slow runs: the
    second-slowest of the last ``RECENT_DURATIONS`` runs decides, so one compile-inclusive outlier never gates.
    On a hard 5-minute TTL (``tail_max``) the slowest recent run decides, because a single run past the
    cliff evicts the whole cache.
    """
    key = duration_key(cmd) or ""
    label = normalize_cmd_key(cmd) or key.removeprefix("cmd:")[:80]
    if is_known_long_cmd(cmd.lower()):
        return "red", label, "known >=5m suite"
    rec = durations.get(key)
    recent = sorted((float(x) for x in rec.get("recent", [])), reverse=True) if isinstance(rec, dict) else []
    if tail_max:
        observed = recent[0] if recent else 0.0
    else:
        observed = recent[1] if len(recent) >= 2 else 0.0
    if observed >= cfg.slow_cmd_runtime_secs:
        return "red", label, f"observed {int(observed)}s"
    if observed >= cfg.amber_cmd_runtime_secs:
        return "amber", label, f"observed {int(observed)}s"
    return "green", label, ""


def bash_target_timeout_ms(tier: str) -> int:
    """Target synchronous Bash timeout for Red/Amber commands honoring BASH_MAX_TIMEOUT_MS."""
    try:
        env_max = int(os.environ.get("BASH_MAX_TIMEOUT_MS") or BASH_MAX_TIMEOUT_MS)
    except ValueError:
        env_max = BASH_MAX_TIMEOUT_MS
    if tier == "red":
        return max(BASH_MAX_TIMEOUT_MS, min(env_max, BASH_HARD_CAP_MS))
    return BASH_MAX_TIMEOUT_MS


def pre_tool_use(
    inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float
) -> dict[str, Any] | None:
    halted_deny = check_halted_pre_tool(inst, payload)
    if halted_deny is not None:
        return halted_deny
    repo = Path(str(payload.get("cwd") or cfg.repo_dir))
    cmd = str((payload.get("tool_input") or {}).get("command") or "")
    is_bash = payload.get("tool_name") == "Bash" and bool(cmd.strip())
    auth = set(state.get("authorized_tokens") or [])
    for check in (
        lambda: claude_coord.check_contract_reread(inst, payload),
        lambda: claude_coord.check_coordinator_pre_tool(inst["name"], payload, repo),
        lambda: claude_dispatch.check_agent_dispatch(inst["name"], payload, state),
        lambda: claude_coord.check_keepwarm_start(inst["name"], payload, state_dir() / "keepwarm.pid"),
        lambda: check_edit_integrity(inst, payload, state, repo),
        lambda: claude_coord.check_worker_gate(inst, payload),
        lambda: claude_coord.check_bash_write(inst["name"], cmd, auth) if is_bash else None,
    ):
        found = check()
        if found is not None:
            msg, deny_out = found
            _add_alert(state, msg, now)
            return deny_out
    if not is_bash:
        return None
    tid = str(payload.get("tool_use_id") or "")
    if tid and not is_coordinator(inst["name"]) and claude_coord.is_shell_writer(cmd):
        snaps = inst.setdefault("bash_snap", {})
        snaps[tid] = claude_coord.bash_write_snapshot(repo)
        for old_k in list(snaps.keys())[:-4]:
            snaps.pop(old_k, None)
    if tid:
        starts = inst.setdefault("cmd_starts", {})
        starts[tid] = now
        if len(starts) > 50:
            for old_k in list(starts.keys())[:-25]:
                starts.pop(old_k, None)
    five_min = effective_ttl(inst) == "5m"
    tier, key, reason = classify_cmd(cmd, state["durations"], cfg, tail_max=five_min)
    if tier == "green":
        return None
    ctx = int(inst.get("last_ctx", 0))
    gate = cfg.long_cmd_ctx_gate if tier == "red" else cfg.amber_cmd_ctx_gate
    name = inst["name"]
    over_gate = ctx > gate and five_min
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
    target_ms = bash_target_timeout_ms(tier)
    raise_timeout = int(tool_input.get("timeout") or 0) < target_ms and payload.get("permission_mode") != "auto"
    note = (
        f"[W9_LONG_CMD] {tier.capitalize()} command ({reason}) allowed at {ctx:,} ctx"
        + (f" with timeout raised to {target_ms} ms" if raise_timeout else f"; pass `timeout: {target_ms}`")
        + ". Keep it synchronous in the foreground; do not background it or end a subagent turn before it exits "
        "(ending a subagent turn kills background shells)."
    )
    out: dict[str, Any] = {"hookEventName": "PreToolUse", "additionalContext": note}
    if raise_timeout:
        # No permissionDecision: permission rules still apply to the updated input.
        out["updatedInput"] = {**tool_input, "timeout": target_ms}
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


def _mark_edit(inst: dict[str, Any], docs: bool) -> None:
    """An edit through an edit tool, or a shell command that changed the repo diff."""
    inst["ws"]["saw_edit"] = inst["edited"] = True
    if is_scientific_role(inst["name"]) and docs:
        _mark_progress(inst, "doc/brief write")
    elif is_implementation_worker(inst["name"]):
        _mark_progress(inst, "edit")


def _post_bash(
    inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float
) -> list[str]:
    alerts: list[str] = []
    name, ws = inst["name"], inst["ws"]
    cmd = str((payload.get("tool_input") or {}).get("command") or "")
    low = cmd.lower()
    text, exit_code = _bash_result(payload)
    raw_ms = float(payload.get("duration_ms") or 0)
    tid = str(payload.get("tool_use_id") or "")
    start_ts = (inst.get("cmd_starts") or {}).pop(tid, None) if tid else None
    secs = (raw_ms / 1000.0) if raw_ms > 0 else (max(0.0, now - float(start_ts)) if start_ts is not None else 0.0)
    resp = payload.get("tool_response")
    if (isinstance(resp, dict) and resp.get("backgroundTaskId")) or BACKGROUNDED_RE.search(text):
        secs = max(secs, cfg.slow_cmd_runtime_secs)
    _record_duration(state, cmd, secs, now)
    if CODEGRAPH_CMD_RE.search(low):
        inst["cg_calls"] += 1
    repo = Path(str(payload.get("cwd") or cfg.repo_dir))
    read_paths = shell_read_paths(cmd, repo)
    if read_paths:  # one call is one read; a src/ operand decides for the worker detector
        alerts += claude_lifecycle.count_src_read(inst, min(read_paths, key=lambda p: not p.startswith("src/")), cfg)
    snap = (inst.get("bash_snap") or {}).pop(tid, None) if tid else None
    if snap is not None:
        after = claude_coord.bash_write_snapshot(repo)
        changed = [f for f in snap.keys() | after.keys() if snap.get(f) != after.get(f) and not is_scratch_path(f)]
        if changed:
            _mark_edit(inst, any(f.startswith("docs/") for f in changed))
        alerts += claude_coord.bash_write_violations(name, repo, snap, set(state.get("authorized_tokens") or []))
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
        touched = _git(repo, "diff", "--name-only", "ORIG_HEAD", "HEAD").stdout.split() if exit_code == 0 else []
        if any(t.startswith(("src/", "tests/")) for t in touched):
            head = _git(repo, "rev-parse", "--short", "HEAD").stdout.strip()
            verifier_gate.mark_merged(state, head, now)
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
    alerts += claude_lifecycle.count_src_read(inst, path, cfg)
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
        _count_cg(inst, str(payload.get("tool_use_id") or ""))
    elif tool in EDIT_TOOLS:
        path = str((payload.get("tool_input") or {}).get("file_path") or "")
        rel = normalize_read_path(path, Path(str(payload.get("cwd") or cfg.repo_dir)))
        _mark_edit(inst, rel.startswith("docs/") or "scratch" in path)
    elif tool in AGENT_TOOLS and is_coordinator(name):
        _mark_progress(inst, "spawn")
        claude_dispatch.consume_preflight(state, payload.get("tool_input") or {})
        if "verifier" in str((payload.get("tool_input") or {}).get("subagent_type") or ""):
            verifier_gate.mark_dispatched(state, payload.get("session_id"), now)
    return alerts


def _count_cg(inst: dict[str, Any], tid: str) -> None:
    """Count a CodeGraph MCP call once, whether seen by its PostToolUse hook or in the transcript."""
    ids = inst.setdefault("cg_ids", [])
    if tid and tid in ids:
        return
    if tid:
        ids.append(tid)
        del ids[:-50]
    inst["cg_calls"] = int(inst.get("cg_calls", 0)) + 1


def _quota_self_check(inst: dict[str, Any], state: dict[str, Any], cfg: WatchdogConfig, now: float) -> list[str]:
    if is_coordinator(inst["name"]):
        return []
    status = quota_status(state, now, inst["role"], instance_model(inst), inst.get("effort"))
    if status["verdict"] in ("QUOTA_PAUSE", "QUOTA_WEEKLY_CAP"):
        akey = f"w8:{status['verdict']}:{status.get('resume_at')}"
        if inst["alerted_keys"].get(akey):
            return []
        inst["alerted_keys"][akey] = True
        tag = "W8_WEEKLY_CAP" if status["verdict"] == "QUOTA_WEEKLY_CAP" else "W8_PAUSE"
        return [
            f"[{tag}] {inst['name']}: {status.get('reason', 'quota low')}. Finish the current atomic step, keep WIP "
            "uncommitted (never commit broken code) and return [quota-checkpoint] with the exact next step."
        ]
    eff = status.get("effective")
    if (
        eff is not None
        and float(eff) <= cfg.carbon_freeze_pct
        and agent_roles.model_family(instance_model(inst)) == "opus"
    ):
        akey = f"w8_opus_freeze:{status.get('windows', {}).get('five_hour', {}).get('resets_at')}"
        if not inst["alerted_keys"].get(akey):
            inst["alerted_keys"][akey] = True
            return [
                f"[W8_OPUS_FREEZE] {inst['name']} running opus at {eff}% effective remaining (<= {cfg.carbon_freeze_pct}% "
                "opus freeze); write findings/checkpoint to scratch and return immediately before hitting the pause line."
            ]
    return []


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


def _record_halt_state(inst: dict[str, Any], own: list[str]) -> None:
    if is_coordinator(inst["name"]):
        return
    halt_msgs = [a for a in own if any(act in a for act in HALT_ACTIONS)]
    if halt_msgs:
        inst["halted"] = {"mode": "halt", "reason": "\n".join(halt_msgs)}
        return
    if not inst.get("halted"):
        ctx_msgs = [a for a in own if a.startswith("[W9_CTX]")]
        if ctx_msgs:
            inst["halted"] = {"mode": "checkpoint", "reason": "\n".join(ctx_msgs)}


def _post_output(event: str, own: list[str]) -> dict[str, Any] | None:
    if not own:
        return None
    text = "\n".join(own)
    hook_out = {"hookEventName": event, "additionalContext": text}
    # Claude Code ignores top-level decision="block" on PostToolUseFailure; always use additionalContext there.
    if event == "PostToolUseFailure":
        return {"hookSpecificOutput": hook_out}
    if any(a in text for a in HALT_ACTIONS):
        return {"decision": "block", "reason": text, "hookSpecificOutput": hook_out}
    return {"hookSpecificOutput": hook_out}


def _subagent_stop(inst: dict[str, Any], payload: dict[str, Any], state: dict[str, Any], sdir: Path, now: float) -> None:
    message = str(payload.get("last_assistant_message") or "")
    size = len(message.encode("utf-8"))
    verifier_gate.on_verifier_stop(state, inst, message)
    if size > MAX_REPORT_BYTES:
        _add_alert(
            state,
            f"[W1_SIZE] {inst['name']} returned a {size:,} B report (limit {MAX_REPORT_BYTES:,} B); ask for a "
            "compact report or a scratch pointer.",
            now,
        )
    for w7_alert in check_subagent_report_evidence(inst["name"], message):
        _add_alert(state, w7_alert, now)
    row = {
        "agent_id": inst.get("agent_id"),
        "name": inst["name"],
        "role": inst["role"],
        "model": instance_model(inst),
        "effort": inst.get("effort"),
        "start_ts": inst.get("first_ts", inst["created"]),
        "stop_ts": now,
        "calls": inst["calls"],
        "first_ctx": inst.get("first_ctx", 0),
        "peak_ctx": inst.get("peak_ctx", 0),
        "tok": inst["tok"],
        "wtok": round(call_wtok(inst["tok"], _weights(instance_model(inst)))),
        "report_bytes": size,
    }
    _append_jsonl(sdir / "ledger.jsonl", row)
    state["calibration"] = calibrate(sdir)
    state["agents"].pop(inst["key"], None)
    if inst.get("agent_id"):
        claude_lifecycle.record_stopped(state, inst["key"], now)


def handle_hook(payload: dict[str, Any], sdir: Path, now: float, as_name: str | None = None) -> str:
    """Process one hook event and return the stdout Claude Code should receive."""
    seeds: list[Path] = []
    out = _dispatch_hook(payload, sdir, now, as_name, seeds)
    for worktree in seeds:  # outside the state lock: other agents' hooks must not wait on the index copy
        failure = claude_lifecycle.seed_worktree(worktree)
        if failure:
            with locked_state(sdir, now) as state:
                _add_alert(state, f"[W10_NO_CODEGRAPH] CodeGraph seed failed for {worktree.name}: {failure}", now)
    return out


def _dispatch_hook(
    payload: dict[str, Any], sdir: Path, now: float, as_name: str | None, seeds: list[Path]
) -> str:
    event = str(payload.get("hook_event_name") or "")
    if as_name and not payload.get("agent_type") and not payload.get("agent_id"):
        payload = {**payload, "agent_type": as_name}
    name = str(payload.get("agent_type") or "")
    if event == "StopFailure":
        if payload.get("error") == "rate_limit":
            with locked_state(sdir, now) as state:
                if _dedupe(state, event, payload, now):
                    return ""
                resume_at, is_weekly = rate_limit_resume_at(state, now)
                state["rate_limited"] = {
                    "ts": now,
                    "agent": name,
                    "details": str(payload.get("error_details") or payload.get("last_assistant_message"))[:300],
                    "resume_at": resume_at,
                    "weekly_cap": is_weekly,
                }
                tag = "W8_WEEKLY_CAP" if is_weekly else "W8_429"
                _add_alert(state, f"[{tag}] {name or 'session'} hit the Claude rate limit; pause dispatch until reset.", now)
        return ""
    if not name.startswith(AGENT_PREFIX):
        return ""
    with locked_state(sdir, now) as state:
        if claude_lifecycle.is_late_event(state, event, payload):
            return ""
        duplicate = _dedupe(state, event, payload, now)
        if duplicate and event != "PreCompact":  # a repeated PreCompact must be able to block again
            return ""
        inst = get_instance(state, payload, now)
        if payload.get("model"):
            inst.setdefault("model", str(payload["model"]))
        repo = Path(str(payload.get("cwd") or DEFAULT_REPO_DIR))
        cfg, bounds = config_for(inst, repo)
        for text in ingest(inst, transcript_for(payload), cfg, state):
            _add_alert(state, text, now)
        if event == "PreToolUse":
            worktree = claude_lifecycle.claim_seed(inst, payload)
            if worktree:
                seeds.append(worktree)
            out = pre_tool_use(inst, payload, state, cfg, now)
            return json.dumps(out) if out else ""
        if event == "UserPromptSubmit":
            out = claude_coord.check_prompt(inst["name"], str(payload.get("prompt") or ""))
            return json.dumps(out) if out else ""
        if event in ("PostToolUse", "PostToolUseFailure"):
            own = post_tool_use(inst, payload, state, cfg, now)
            own += evaluate_context(inst, cfg, bounds)
            own += _quota_self_check(inst, state, cfg, now)
            own = [_add_alert(state, a, now) for a in own]
            _record_halt_state(inst, own)
            out = _post_output(event, own)
            return json.dumps(out) if out else ""
        if event == "SubagentStop":
            _subagent_stop(inst, payload, state, sdir, now)
            return ""
        if event == "PreCompact":
            if not is_coordinator(inst["name"]):
                ctx, cap = int(inst.get("last_ctx", 0)), int(bounds.get("max_ctx") or 0)
                if payload.get("trigger") != "manual" and 0 < ctx < cap:
                    reason = f"Arkhe: {inst['name']} is at {ctx:,} ctx, below its {cap:,} ceiling; continue uncompacted."
                    return json.dumps({"decision": "block", "reason": reason})
            if duplicate:
                return ""
            if is_coordinator(inst["name"]):
                claude_coord.on_coordinator_compaction(inst)
                return claude_coord.COORD_COMPACTION_GUIDE
            reason = _add_alert(
                state,
                f"[W9_COMPACT] {inst['name']} {payload.get('trigger', 'auto')} compaction at "
                f"{int(inst.get('last_ctx', 0)):,} ctx; land a checkpoint commit and respawn fresh.",
                now,
            )
            if not inst.get("halted"):
                inst["halted"] = {"mode": "checkpoint", "reason": reason}
            return COMPACTION_GUIDE
    return ""


# ---------------------------------------------------------------- CLI


def report(sdir: Path, now: float, role: str | None, keep: bool) -> tuple[str, int]:
    with locked_state(sdir, now) as state:
        lines = claude_lifecycle.drain_alerts(state, REPORT_MAX_LINES - 1, keep=keep)
        status = quota_status(state, now, role)
        live = sorted(
            f"{a['name'].removeprefix(AGENT_PREFIX)}({_ktok(a.get('last_ctx', 0))})"
            for a in state["agents"].values()
            if now - float(a.get("seen", 0)) < 1800
        )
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
    p_quota.add_argument("--wait", action="store_true", help="background timer: exit once the 5-hour window has reset")
    p_pre = sub.add_parser("preflight")
    p_pre.add_argument("--role", required=True)
    p_pre.add_argument("--subphase")
    p_pre.add_argument("--lifecycle", choices=("initial", "fix", "w9", "quota"), default="initial")
    p_pre.add_argument("--budget-override")
    p_pre.add_argument("--brief", type=Path, help="brief file: checks requires-auth and worktree-path hand-overs")
    p_pre.add_argument("--repo", type=Path, default=DEFAULT_REPO_DIR)
    p_pre.add_argument("--stage", help="chief-scientist stage (s2, s3, s4)")
    p_pre.add_argument("--opt-in", action="store_true", help="dispatch the role's registered opt-in")
    p_resume = sub.add_parser("resume", help="print the latest milestone Resume Checkpoint section (bounded)")
    p_resume.add_argument("--doc", type=Path)
    p_resume.add_argument("--repo", type=Path, default=DEFAULT_REPO_DIR)
    p_warm = sub.add_parser("keepwarm", help="background timer: wake the coordinator before its 1 h cache expires")
    p_warm.add_argument("--after", type=float, default=claude_coord.KEEPWARM_AFTER_SECS)
    p_stamp = sub.add_parser("stamp-index")
    p_stamp.add_argument("--repo", type=Path, default=DEFAULT_REPO_DIR)
    p_auth = sub.add_parser("authorize")
    p_auth.add_argument("token", nargs="?", help="authorization token (golden_traces, closeout, seal, size-budget)")
    p_auth.add_argument("--clear", action="store_true", help="clear all active authorization tokens")
    sub.add_parser("calibrate")
    args = parser.parse_args(argv)
    sdir, now = state_dir(), time.time()
    if getattr(args, "role", None):
        role = agent_roles.resolve_role_name(args.role)
        if role is None:
            print(claude_dispatch.unknown_role(args.role))
            return 1
        args.role = role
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
    if args.cmd == "quota" and args.wait:
        print(quota_wait(lambda t: quota_status(_init_state(claude_coord.load_json(sdir / "state.json")), t, args.role)))
        return 0
    if args.cmd == "quota":
        with locked_state(sdir, now) as state:
            if args.clear_rate_limit:
                state["rate_limited"] = None
            status = quota_status(state, now, args.role)
        print(json.dumps(status, sort_keys=True) if args.json else quota_line(status))
        return QUOTA_EXIT[status["verdict"]]
    if args.cmd == "preflight":
        repo = args.repo.resolve()
        with locked_state(sdir, now) as state:
            text, code = run_claude_preflight(
                state=state,
                repo=repo,
                cfg=_base_config(repo),
                role=args.role,
                subphase=args.subphase,
                lifecycle=args.lifecycle,
                budget_override=args.budget_override,
                quota_status_fn=quota_status,
                now=now,
                brief=args.brief,
                stage=args.stage,
                opt_in=args.opt_in,
            )
            budget = REPORT_MAX_LINES - 2 - len(text.splitlines())
            lines = claude_lifecycle.drain_alerts(state, max(1, budget))
            sent = (state.get("dispatch") or {}).get(args.role) or {}
            status = quota_status(state, now, args.role, sent.get("model"), sent.get("effort"))
        warm = claude_coord.keepwarm_missing(sdir / "keepwarm.pid") if code == 0 else None
        print("\n".join([text, *([warm] if warm else []), *lines, f"STATUS {quota_line(status)}"]))
        return code
    if args.cmd == "resume":
        text, code = claude_coord.resume_section(args.repo.resolve(), args.doc, claude_coord.load_json(sdir / "state.json"))
        print(text, end="" if text.endswith("\n") else "\n")
        return code
    if args.cmd == "keepwarm":
        sdir.mkdir(parents=True, exist_ok=True)
        print(claude_coord.keepwarm(lambda: claude_coord.load_json(sdir / "state.json"), after=args.after,
                                    pidfile=sdir / "keepwarm.pid"))
        return 0
    if args.cmd == "stamp-index":
        repo = args.repo.resolve()
        head = _git(repo, "rev-parse", "main")
        if head.returncode != 0 or not head.stdout.strip():
            print(f"STAMP_FAIL cannot resolve main HEAD: {head.stderr.strip()}", file=sys.stderr)
            return 1
        commit = head.stdout.strip()
        with locked_state(sdir, now) as state:
            state["indexed_head"] = commit
        print(f"OK indexed_head={commit}")
        return 0
    if args.cmd == "authorize":
        with locked_state(sdir, now) as state:
            if args.clear:
                state["authorized_tokens"] = []
            elif args.token:
                toks = set(state.get("authorized_tokens") or [])
                toks.add(args.token.strip())
                state["authorized_tokens"] = sorted(toks)
            print("authorized=" + (",".join(state.get("authorized_tokens") or []) or "none"))
        return 0
    result = calibrate(sdir)
    with locked_state(sdir, now) as state:
        state["calibration"] = result
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
