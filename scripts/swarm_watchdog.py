#!/usr/bin/env python3
"""Zero-token event-driven operational watchdog for Arkhe swarm runs (W1-W12).

Designed to run as a background `run_command` task owned by `@monitor`. While
the swarm is healthy, it polls local disk state (`members.json`, `board.jsonl`,
member `transcript.jsonl`, coordinator `messages/*.json`, `ps`, `git diff`)
every `--interval` seconds consuming ZERO LLM tokens and ZERO context.

The instant any watchdog trigger fires (W8 pre-emptive quota pause at <=22%
remaining or carbon-high freeze at <=30%, signature+cost-aware W2 grind, or
role-aware W9 context ceilings), it prints a compact <=15-line alert and exits
with code 0 so Antigravity reactively wakes `@monitor`.
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path
from typing import Any

from swarm_common import (
    discover_latest_swarm_id,
    load_json_file,
    resolve_swarm_id,
    save_json_atomic,
    swarm_state_dir,
)
from watchdog.board_checks import (
    check_members_and_429,
    find_midbody_mentions,
    scan_board_messages,
)
from watchdog.config import (
    ACTION_BY_PREFIX,
    COORDINATOR_CTX_MAX,
    DEFAULT_BRAIN_DIR,
    DEFAULT_REPO_DIR,
    ERR_429_RE,
    EXIT_CODE_RE,
    GUARDRAIL_MASK_PATTERNS,
    MENTION_RE,
    MODELS_QUOTA_ENTRY_RE,
    PROTECTED_HOLDOUT_PATTERNS,
    QUOTA_POOL_PREFIX,
    QUOTA_RE,
    REREAD_EXEMPT_PREFIXES,
    SENIOR_CTX_MAX,
    RETAINED_JSON_RE,
    RG_GREP_PREFIX_RE,
    S3_S4_REQUEST_RE,
    SWARM_DONE_LINE1_RE,
    TEST_FAIL_RE,
    WORKTREE_PREFIX_RE,
    CheckResult,
    WatchdogConfig,
    action_suffix,
    default_state_path,
    format_output,
    init_state_dict,
    is_chief_scientist,
    is_coordinator,
    is_implementation_worker,
    is_monitor,
    is_readonly_worker,
    is_scientific_role,
    is_senior_scientist,
    is_verifier,
    model_quota_weight,
    parse_duration_hms,
    parse_iso_utc,
)
from watchdog.quota_and_env_checks import (
    _git_json,
    _git_process,
    _raised_json_values,
    _run_budget_check,
    check_git_diff_integrity,
    check_runaway_and_stall,
    check_size_budgets,
    evaluate_quota_and_heartbeat,
    get_running_arkhe_procs,
    parse_models_quota,
    run_shell,
)
from watchdog.transcript_checks import (
    load_full_row_content,
    normalize_read_path as _normalize_read_path,
    read_slice as _read_slice,
    record_agent_reread as _record_agent_reread,
    scan_member_transcripts,
    tool_arguments as _tool_arguments,
)
from watchdog.w2_grind import extract_test_failure_signatures

_is_verifier = is_verifier
_action_suffix = action_suffix

__all__ = [
    "ACTION_BY_PREFIX",
    "DEFAULT_BRAIN_DIR",
    "DEFAULT_REPO_DIR",
    "ERR_429_RE",
    "EXIT_CODE_RE",
    "GUARDRAIL_MASK_PATTERNS",
    "MENTION_RE",
    "MODELS_QUOTA_ENTRY_RE",
    "PROTECTED_HOLDOUT_PATTERNS",
    "QUOTA_POOL_PREFIX",
    "QUOTA_RE",
    "REREAD_EXEMPT_PREFIXES",
    "RETAINED_JSON_RE",
    "RG_GREP_PREFIX_RE",
    "S3_S4_REQUEST_RE",
    "SWARM_DONE_LINE1_RE",
    "TEST_FAIL_RE",
    "WORKTREE_PREFIX_RE",
    "CheckResult",
    "WatchdogConfig",
    "default_state_path",
    "extract_test_failure_signatures",
    "find_midbody_mentions",
    "format_output",
    "get_running_arkhe_procs",
    "init_state_dict",
    "inspect_once",
    "is_chief_scientist",
    "is_coordinator",
    "is_implementation_worker",
    "is_monitor",
    "is_readonly_worker",
    "is_scientific_role",
    "is_senior_scientist",
    "is_verifier",
    "load_full_row_content",
    "main",
    "model_quota_weight",
    "parse_duration_hms",
    "parse_iso_utc",
    "parse_models_quota",
    "run_shell",
]


def inspect_once(
    cfg: WatchdogConfig,
    state: dict[str, Any],
    *,
    init_only: bool = False,
    procs_override: list[tuple[int, int, float, str]] | None = None,
    diff_files_override: list[str] | None = None,
    diff_text_override: str | None = None,
) -> CheckResult:
    """Execute one deterministic W1-W12 inspection pass and mutate `state`."""
    init_state_dict(state)
    res = CheckResult()
    now_dt = cfg.now()

    swarm_dir = cfg.brain_dir / cfg.swarm_id / ".system_generated" / "swarm"
    members_path = swarm_dir / "members.json"
    board_path = swarm_dir / "board.jsonl"
    msg_dir = cfg.brain_dir / cfg.swarm_id / ".system_generated" / "messages"

    members_doc = load_json_file(members_path, None)
    if members_doc is None:
        res.alerts.append(
            f"[W11_SWARM_ID] members.json missing at {members_path}; pass full --swarm-id UUID (prefix resolution failed)."
        )
        res.alerts = [action_suffix(alert) for alert in res.alerts]
        return res
    members: dict[str, dict[str, Any]] = members_doc.get("members") or {}
    live_members: dict[str, dict[str, Any]] = {
        name: info
        for name, info in members.items()
        if not info.get("killed") and info.get("phase") != "KILLED"
    }
    res.active_members = sorted(live_members.keys())

    highest_seq = scan_board_messages(
        board_path=board_path,
        live_members=live_members,
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
    )
    check_members_and_429(
        live_members=live_members,
        msg_dir=msg_dir,
        highest_seq=highest_seq,
        state=state,
        res=res,
        init_only=init_only,
    )

    procs = procs_override if procs_override is not None else get_running_arkhe_procs()
    has_active_compute = any(cpu >= 10.0 for _, _, cpu, _ in procs)

    latest_quota = scan_member_transcripts(
        live_members=live_members,
        has_active_compute=has_active_compute,
        now_dt=now_dt,
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
        state_dir_fn=swarm_state_dir,
    )
    state["last_quota"] = latest_quota

    check_size_budgets(
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
        run_budget_fn=_run_budget_check,
        git_process_fn=_git_process,
    )
    evaluate_quota_and_heartbeat(
        latest_quota=latest_quota,
        live_members=live_members,
        now_dt=now_dt,
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
    )
    check_git_diff_integrity(
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
        diff_files_override=diff_files_override,
        diff_text_override=diff_text_override,
    )
    check_runaway_and_stall(
        procs=procs,
        live_members=live_members,
        highest_seq=highest_seq,
        cfg=cfg,
        state=state,
        res=res,
        init_only=init_only,
    )

    res.alerts = [action_suffix(alert) for alert in res.alerts]
    return res


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Zero-token Arkhe swarm watchdog (W1-W12).")
    parser.add_argument("--swarm-id", help="Coordinator conversation ID (auto-detected if omitted).")
    parser.add_argument("--brain-dir", default=DEFAULT_BRAIN_DIR, help="Antigravity brain root directory.")
    parser.add_argument("--repo", default=DEFAULT_REPO_DIR, help="Repository root path.")
    parser.add_argument("--state-file", help="Explicit state JSON path.")
    parser.add_argument("--init", action="store_true", help="Initialize state offsets at current tip.")
    parser.add_argument("--once", action="store_true", help="Run a single inspection pass and exit.")
    parser.add_argument("--watch", action="store_true", help="Loop silently until any alert fires, then exit.")
    parser.add_argument("--interval", type=int, default=90, help="Polling interval in seconds for --watch.")
    parser.add_argument(
        "--min-watch-secs",
        type=float,
        default=11.0,
        help="Initial delay before first --watch check (>10s max WaitMsBeforeAsync so swarm_wait never swallows synchronous alerts).",
    )
    parser.add_argument("--board-warn-bytes", type=int, default=4096, help="W1_SIZE board post byte warning threshold.")
    parser.add_argument("--quota-pause-pct", type=int, default=22, help="W8 pre-emptive pause percentage (default 22).")
    parser.add_argument("--carbon-freeze-pct", type=int, default=30, help="W8 Chief Scientist carbon-high freeze percentage (default 30).")
    parser.add_argument(
        "--heartbeat-active-mins",
        type=int,
        default=30,
        help="Base active minutes between quota heartbeats (tightens automatically <=40%% / <=25%%).",
    )
    parser.add_argument("--monitor-ctx-warn", type=int, default=40000, help="W9_MONITOR_RESET context token ceiling for stateless monitor respawn.")
    parser.add_argument("--coordinator-ctx-warn", type=int, default=COORDINATOR_CTX_MAX, help="W9 coordinator context ceiling.")
    parser.add_argument("--senior-ctx-warn", type=int, default=SENIOR_CTX_MAX, help="W9 Senior Scientist context respawn ceiling.")
    parser.add_argument("--chief-ctx-warn", type=int, default=150000, help="W9_CHIEF_WRAP soft context ceiling for Chief Scientist.")
    parser.add_argument("--chief-ctx-hard", type=int, default=220000, help="W9_CTX hard context ceiling for Chief Scientist.")
    parser.add_argument("--diag-ctx-warn", type=int, default=150000, help="W9_CTX context ceiling for read-only diagnostic workers.")
    parser.add_argument("--worker-pre-edit-ctx-warn", type=int, default=120000, help="W10 pre-first-edit soft warning ceiling.")
    parser.add_argument("--worker-pre-edit-ctx-halt", type=int, default=180000, help="W10 pre-first-edit hard halt ceiling.")
    parser.add_argument("--worker-progress-ctx-warn", type=int, default=100000, help="W10 worker context between progress events.")
    parser.add_argument("--verifier-progress-ctx-warn", type=int, default=120000, help="W10 verifier context between posts.")
    parser.add_argument("--chief-progress-ctx-warn", type=int, default=150000, help="W10 Chief Scientist context between DR/doc progress.")
    parser.add_argument("--coordinator-progress-ctx-warn", type=int, default=150000, help="W10 coordinator context between orchestration events.")
    parser.add_argument("--reread-warn-count", type=int, default=5, help="W10_REREAD threshold per file and phase.")
    parser.add_argument("--phase-id", default="current", help="Phase key for W10_REREAD read counts.")
    parser.add_argument("--record-quota", type=int, help="Persist authoritative quota %% from swarm{action:'models'}.")
    parser.add_argument("--record-reset", help="Persist authoritative ISO-8601 reset timestamp with --record-quota.")
    parser.add_argument("--clear-pause", action="store_true", help="Clear quota-pause marker after resume.")
    args = parser.parse_args(argv)

    brain_dir = Path(args.brain_dir)
    try:
        require_members = not (args.record_quota is not None and not (args.init or args.once or args.watch))
        swarm_id = resolve_swarm_id(brain_dir, args.swarm_id, require_members=require_members)
    except ValueError as exc:
        print(f"WATCHDOG_FAIL swarm_id: {exc}", file=sys.stderr)
        return 2

    state_file = Path(args.state_file) if args.state_file else default_state_path(swarm_id)
    cfg = WatchdogConfig(
        brain_dir=brain_dir,
        repo_dir=Path(args.repo),
        swarm_id=swarm_id,
        state_file=state_file,
        interval=max(10, args.interval),
        min_watch_secs=max(0.0, float(args.min_watch_secs)),
        board_post_warn_bytes=max(1024, int(args.board_warn_bytes)),
        quota_pause_pct=args.quota_pause_pct,
        carbon_freeze_pct=args.carbon_freeze_pct,
        heartbeat_active_mins=args.heartbeat_active_mins,
        monitor_ctx_warn=max(15000, int(args.monitor_ctx_warn)),
        coordinator_ctx_warn=max(1, int(args.coordinator_ctx_warn)),
        senior_ctx_warn=max(1, int(args.senior_ctx_warn)),
        chief_ctx_warn=max(1, int(args.chief_ctx_warn)),
        chief_ctx_hard=max(1, int(args.chief_ctx_hard)),
        diag_ctx_warn=max(1, int(args.diag_ctx_warn)),
        worker_pre_edit_ctx_warn=max(1, int(args.worker_pre_edit_ctx_warn)),
        worker_pre_edit_ctx_halt=max(1, int(args.worker_pre_edit_ctx_halt)),
        worker_progress_ctx_warn=max(1, int(args.worker_progress_ctx_warn)),
        verifier_progress_ctx_warn=max(1, int(args.verifier_progress_ctx_warn)),
        chief_progress_ctx_warn=max(1, int(args.chief_progress_ctx_warn)),
        coordinator_progress_ctx_warn=max(1, int(args.coordinator_progress_ctx_warn)),
        reread_warn_count=max(1, int(args.reread_warn_count)),
        phase_id=str(args.phase_id),
    )
    state = init_state_dict(load_json_file(state_file, {}))

    if args.clear_pause:
        state["quota_paused_reset"] = None
        state["last_heartbeat_ts"] = cfg.now().timestamp()
        state["window_uncached_since_hb"] = 0
        state["window_weighted_since_hb"] = 0
        state["est_pts_spent_since_hb"] = 0.0
        state["active_since_hb"] = False
        state["carbon_cold_burst"] = False
        save_json_atomic(state_file, state)
        if not (args.init or args.once or args.watch or args.record_quota is not None):
            print(f"CLEARED_PAUSE swarm={swarm_id[:8]}")
            return 0

    if args.record_quota is not None:
        now_dt = cfg.now()
        state["last_quota"] = {
            "pct": int(args.record_quota),
            "resets": args.record_reset or "",
            "ts": now_dt.isoformat(),
            "source": "swarm_models",
            "model": "gemini-pool",
        }
        state["last_quota_ts"] = now_dt.timestamp()
        state["est_pts_spent_since_quota"] = 0.0
        state["est_quota_pct"] = float(args.record_quota)
        state["last_heartbeat_ts"] = now_dt.timestamp()
        state["window_uncached_since_hb"] = 0
        state["window_weighted_since_hb"] = 0
        state["est_pts_spent_since_hb"] = 0.0
        state["active_since_hb"] = False
        state["carbon_cold_burst"] = False
        if int(args.record_quota) >= 90:
            state["quota_paused_reset"] = None
        save_json_atomic(state_file, state)
        if not (args.init or args.once or args.watch):
            print(f"RECORDED_QUOTA pct={args.record_quota}% resets={args.record_reset or 'none'}")
            return 0

    if args.init:
        res = inspect_once(cfg, state, init_only=True)
        state["last_heartbeat_ts"] = cfg.now().timestamp()
        save_json_atomic(state_file, state)
        print(f"INIT swarm={swarm_id} state={state_file}")
        print(format_output(res, cfg.max_output_lines))
        return 0

    if args.once or not args.watch:
        res = inspect_once(cfg, state, init_only=False)
        save_json_atomic(state_file, state)
        print(format_output(res, cfg.max_output_lines))
        return 0

    if cfg.min_watch_secs > 0.0:
        time.sleep(cfg.min_watch_secs)
    while True:
        res = inspect_once(cfg, state, init_only=False)
        save_json_atomic(state_file, state)
        has_actionable = any(not alert.endswith("ACTION=WARN_ONLY") for alert in res.alerts)
        if has_actionable or res.swarm_done or res.quota_pause_triggered:
            print(format_output(res, cfg.max_output_lines))
            return 0
        sleep_s = min(cfg.interval, cfg.fast_strike_interval) if res.has_near_strike else cfg.interval
        time.sleep(sleep_s)


if __name__ == "__main__":
    raise SystemExit(main())
