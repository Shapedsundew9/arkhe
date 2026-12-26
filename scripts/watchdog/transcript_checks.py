"""Incremental transcript scanning (W2, W8 passive harvest, W9, W10, W11)."""

from __future__ import annotations

import json
import re
from datetime import datetime
from pathlib import Path
from typing import Any

from swarm_common import load_json_file, swarm_state_dir

from .config import (
    CODEGRAPH_CMD_RE,
    EXIT_CODE_RE,
    QUOTA_POOL_PREFIX,
    QUOTA_RE,
    REREAD_EXEMPT_PREFIXES,
    RG_GREP_PREFIX_RE,
    TEST_FAIL_RE,
    WORKTREE_PREFIX_RE,
    CheckResult,
    WatchdogConfig,
    estimate_quota_pts,
    is_active_quota_model,
    is_chief_scientist,
    is_coordinator,
    is_implementation_worker,
    is_monitor,
    is_readonly_worker,
    is_scientific_role,
    is_senior_scientist,
    is_verifier,
    model_quota_weight,
    parse_iso_utc,
)
from .shell_reads import shell_read_paths
from .quota_and_env_checks import parse_models_quota
from .w2_grind import (
    ensure_worker_strike_state,
    flush_pending_w2_alerts,
    record_test_failures,
    record_test_pass,
    reset_worker_strikes,
)


def tool_arguments(tool_call: dict[str, Any]) -> dict[str, Any]:
    arguments = tool_call.get("arguments") or tool_call.get("args") or {}
    if isinstance(arguments, str):
        try:
            parsed = json.loads(arguments)
        except json.JSONDecodeError:
            return {"raw": arguments}
        return parsed if isinstance(parsed, dict) else {"raw": arguments}
    return arguments if isinstance(arguments, dict) else {"raw": str(arguments)}


def normalize_read_path(raw: str, repo_dir: Path) -> str:
    path = raw.strip().strip('"').strip("'")
    if not path:
        return "<unknown>"
    repo_prefix = str(repo_dir).rstrip("/") + "/"
    if path.startswith(repo_prefix):
        path = path[len(repo_prefix) :]
    return WORKTREE_PREFIX_RE.sub("", path)


def read_slice(args: dict[str, Any]) -> tuple[int, int]:
    try:
        start = int(args.get("StartLine") or args.get("start_line") or 0)
    except (TypeError, ValueError):
        start = 0
    try:
        end = int(args.get("EndLine") or args.get("end_line") or 10**9)
    except (TypeError, ValueError):
        end = 10**9
    return (start, max(start, end))


def _count_src_read(
    name: str, cid: str, path: str, cfg: WatchdogConfig, state: dict[str, Any], res: CheckResult
) -> None:
    """Count one ``src/``/``tests/`` read (``read_file`` or shell) for the CodeGraph and chief detectors."""
    if is_implementation_worker(name) and path.startswith("src/"):
        w_sreads = int(state["agent_src_reads"].get(cid, 0)) + 1
        state["agent_src_reads"][cid] = w_sreads
        if (
            w_sreads >= cfg.worker_no_cg_src_reads_warn
            and int(state["agent_cg_calls"].get(cid, 0)) == 0
        ):
            cgkey = f"w10_no_cg:{cid}"
            if not state["alerted_keys"].get(cgkey):
                state["alerted_keys"][cgkey] = True
                res.alerts.append(
                    f"[W10_NO_CODEGRAPH] {name} made {w_sreads} src/ reads with 0 CodeGraph queries; use MCP codegraph_explore (+ read_file on saved output) or 'codegraph node <symbol>' / 'codegraph callers <symbol>' to prevent warmup bloat."
                )
    if is_chief_scientist(name) and (
        path.startswith("src/") or path.startswith("tests/")
    ):
        sreads = int(state["chief_src_reads"].get(cid, 0)) + 1
        state["chief_src_reads"][cid] = sreads
        if sreads > cfg.chief_max_src_reads_per_session:
            srkey = f"w10_chief_reads:{cid}:{cfg.chief_max_src_reads_per_session}"
            if not state["alerted_keys"].get(srkey):
                state["alerted_keys"][srkey] = True
                res.alerts.append(
                    f"[W10_CHIEF_READS] {name} read {sreads} src/tests slices this session (limit {cfg.chief_max_src_reads_per_session}); rely on the L2 packet & diag findings."
                )


def record_agent_reread(
    state: dict[str, Any], phase_id: str, agent: str, path: str, start: int, end: int
) -> int:
    key = f"{phase_id}:{agent}"
    slices_map = state["read_slices_by_agent"].setdefault(key, {})
    counts_map = state["read_counts_by_agent"].setdefault(key, {})
    prior: list[list[int]] = slices_map.setdefault(path, [])
    overlaps = any(not (end < s or start > e) for s, e in prior)
    if not prior:
        prior.append([start, end])
        counts_map[path] = 1
    elif overlaps:
        counts_map[path] = int(counts_map.get(path, 1)) + 1
    else:
        prior.append([start, end])
    return int(counts_map.get(path, 1))


def load_full_row_content(tpath: Path, step_idx: Any) -> str | None:
    """Lazily read untruncated `content` for a single step from transcript_full.jsonl."""
    full_path = tpath.with_name("transcript_full.jsonl")
    if not full_path.exists():
        return None
    try:
        with full_path.open("r", encoding="utf-8", errors="replace") as fh:
            for line in fh:
                if f'"step_index": {step_idx},' not in line and f'"step_index":{step_idx},' not in line:
                    continue
                try:
                    obj = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if obj.get("step_index") == step_idx:
                    return str(obj.get("content") or "")
    except OSError:
        return None
    return None


def _is_newer_quota(cand: dict[str, Any], latest: dict[str, Any] | None) -> bool:
    """Select the newest quota reading by timestamp (never letting an old weekly reset shadow a newer 5h reset)."""
    if latest is None:
        return True
    cand_dt = parse_iso_utc(str(cand.get("ts") or ""))
    lat_dt = parse_iso_utc(str(latest.get("ts") or ""))
    if cand_dt and lat_dt:
        if cand_dt > lat_dt:
            return True
        if cand_dt < lat_dt:
            return False
        return int(cand.get("pct", 100)) <= int(latest.get("pct", 100))
    return str(cand.get("ts") or "") >= str(latest.get("ts") or "")


def _is_test_or_verify_cmd(cmd_lower: str) -> bool:
    return any(tok in cmd_lower for tok in ("cargo test", "verify-", "check_retained_baselines"))


_FAST_VERIFY_FLAG_RE = re.compile(
    r"(?:--fast\b|--help\b|-h\b|--task\s+\S+|--seeds\s+(?:[1-9]|1\d|20)\b)",
    re.IGNORECASE,
)
_NON_EXEC_CMD_PREFIX_RE = re.compile(
    r'^\s*"?(?:rg|grep|git|ls|cat|head|tail|wc|jq|sed|awk|find|stat|du|file|echo|printf)\b',
    re.IGNORECASE,
)
_VERIFY_EXEC_RE = re.compile(
    r"(?:^|[;&|]\s*)(?:(?:[A-Za-z_][A-Za-z0-9_]*=\S+\s+)*)"
    r"(?:cargo\s+run\b[^;&|]*--\s+|\.?/?(?:target/(?:release|debug)/)?arkhe\s+)"
    r"(?P<sub>verify[-_]m[a-z0-9_-]*)\b",
    re.IGNORECASE,
)
_RETAINED_EXEC_RE = re.compile(
    r"(?:^|[;&|]\s*)(?:python3?\s+)\S*check_retained_baselines\.py\b",
    re.IGNORECASE,
)


_SHORT_SUITE_RE = re.compile(r"--suite[ =](m4b|m4c)(?=\s|$)", re.IGNORECASE)


def short_retained_suite(cmd_lower: str) -> str | None:
    """The suite of a lone fast ``m4b``/``m4c`` run (< 2 min; worker contract section 4), else None."""
    if cmd_lower.count("check_retained_baselines.py") != 1 or "cargo build" in cmd_lower:
        return None
    if any(f in cmd_lower for f in ("--rebuild", "--require-clean")) or not all(
        f in cmd_lower for f in ("--fast", "--skip-golden")
    ):
        return None
    suites = _SHORT_SUITE_RE.findall(cmd_lower)
    return suites[0] if len(suites) == 1 and cmd_lower.count("--suite") == 1 else None


def normalize_cmd_key(cmd: str) -> str | None:
    """Collapse a shell command into a stable family key for slow-command tracking (None for read-only/meta commands)."""
    stripped = cmd.strip()
    low = stripped.lower()
    if not low or _NON_EXEC_CMD_PREFIX_RE.match(stripped) or "inspect_verify_json.py" in low:
        return None
    if _RETAINED_EXEC_RE.search(low):
        suite = short_retained_suite(low)
        return f"check_retained_baselines {suite}" if suite else "check_retained_baselines"
    m_ver = _VERIFY_EXEC_RE.search(low)
    if m_ver:
        return m_ver.group("sub").replace("_", "-")
    if "cargo test" in low:
        m_test = re.search(r"--test\s+([a-z0-9_-]+)", low)
        if m_test:
            return f"cargo test --test {m_test.group(1)}"
        if "--lib" in low:
            return "cargo test --lib"
        return "cargo test"
    if "cargo clippy" in low:
        return "cargo clippy"
    if "cargo build" in low:
        return "cargo build"
    return None


def is_known_long_cmd(cmd_lower: str) -> bool:
    """Return True for commands known to risk exceeding the ~5m prompt cache window."""
    if _NON_EXEC_CMD_PREFIX_RE.match(cmd_lower) or "inspect_verify_json.py" in cmd_lower:
        return False
    if _RETAINED_EXEC_RE.search(cmd_lower):
        return "--help" not in cmd_lower and "-h " not in cmd_lower and not short_retained_suite(cmd_lower)
    if _VERIFY_EXEC_RE.search(cmd_lower):
        # Narrowed <=20-seed probes or single-task smoke checks stay fast (<2m).
        return not bool(_FAST_VERIFY_FLAG_RE.search(cmd_lower))
    return False


def evaluate_w10_progress(
    *,
    name: str,
    peak_ctx: int,
    has_active_compute: bool,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
) -> None:
    """Role-aware W10 progress guard: exempt read-only/monitor; soft warn at 120K, halt at 180K for impl workers."""
    if is_monitor(name) or is_readonly_worker(name):
        return
    ctx_at_progress = int(state["ctx_at_progress"].get(name, 0))
    progress_delta = max(0, peak_ctx - ctx_at_progress)

    if is_coordinator(name):
        limit = cfg.coordinator_progress_ctx_warn
        label = str(state["last_progress_event"].get(name, "spawn/kill/merge"))
        if progress_delta >= limit:
            pkey = f"w10_progress:{name}:{ctx_at_progress}:{limit}"
            if not state["alerted_keys"].get(pkey):
                state["alerted_keys"][pkey] = True
                res.alerts.append(
                    f"[W10_PROGRESS_WARN] {name} +{progress_delta:,} tok since last {label} (limit {limit:,})."
                )
        return

    if is_chief_scientist(name) or is_senior_scientist(name):
        limit = cfg.chief_progress_ctx_warn if is_chief_scientist(name) else cfg.senior_progress_ctx_warn
        label = str(state["last_progress_event"].get(name, "ruling/brief"))
        if progress_delta >= limit:
            pkey = f"w10_progress:{name}:{ctx_at_progress}:{limit}"
            if not state["alerted_keys"].get(pkey):
                state["alerted_keys"][pkey] = True
                res.alerts.append(
                    f"[W10_PROGRESS_WARN] {name} +{progress_delta:,} tok since last {label} (limit {limit:,}); "
                    "write the brief, ruling or status to scratch now, before reading more."
                )
        return

    if has_active_compute:
        return

    if not state["progress_seen"].get(name, False):
        # Two-tier pre-first-edit guard: soft WARN at 120K, hard HALT at 180K.
        if progress_delta >= cfg.worker_pre_edit_ctx_halt:
            pkey = f"w10_progress_halt:{name}:{ctx_at_progress}:{cfg.worker_pre_edit_ctx_halt}"
            if not state["alerted_keys"].get(pkey):
                state["alerted_keys"][pkey] = True
                res.alerts.append(
                    f"[W10_PROGRESS] {name} +{progress_delta:,} tok before first edit (halt limit {cfg.worker_pre_edit_ctx_halt:,})."
                )
        elif progress_delta >= cfg.worker_pre_edit_ctx_warn:
            pkey = f"w10_progress_warn:{name}:{ctx_at_progress}:{cfg.worker_pre_edit_ctx_warn}"
            if not state["alerted_keys"].get(pkey):
                state["alerted_keys"][pkey] = True
                res.alerts.append(
                    f"[W10_PROGRESS_WARN] {name} +{progress_delta:,} tok before first edit (soft limit {cfg.worker_pre_edit_ctx_warn:,}); start editing or use CodeGraph."
                )
        return

    limit = cfg.worker_progress_ctx_warn
    label = str(state["last_progress_event"].get(name, "progress"))
    if progress_delta >= limit:
        pkey = f"w10_progress:{name}:{ctx_at_progress}:{limit}"
        if not state["alerted_keys"].get(pkey):
            state["alerted_keys"][pkey] = True
            res.alerts.append(
                f"[W10_PROGRESS] {name} +{progress_delta:,} tok since last {label} (limit {limit:,})."
            )


def evaluate_w9_context(
    *,
    name: str,
    cid: str,
    peak_ctx: int,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
) -> None:
    if peak_ctx <= 0:
        return
    if is_monitor(name):
        if peak_ctx >= cfg.monitor_ctx_warn:
            mkey = f"w9_mon_reset:{cid}:{cfg.monitor_ctx_warn}"
            if not state["alerted_keys"].get(mkey):
                state["alerted_keys"][mkey] = True
                res.alerts.append(
                    f"[W9_MONITOR_RESET] {name} reached {peak_ctx:,} tokens (limit {cfg.monitor_ctx_warn:,}); post to coordinator for fresh monitor respawn (state persists on disk)."
                )
        return

    if is_coordinator(name):
        if peak_ctx >= cfg.coordinator_ctx_warn:
            ckey = f"w9_coordinator_ctx:{cid}:{cfg.coordinator_ctx_warn}"
            if not state["alerted_keys"].get(ckey):
                state["alerted_keys"][ckey] = True
                res.alerts.append(
                    f"[W9_CTX] coordinator reached {peak_ctx:,} tokens (limit {cfg.coordinator_ctx_warn:,}); delegate science to senior-scientist and minimize tool dumps."
                )
        return

    if is_senior_scientist(name):
        threshold = cfg.senior_ctx_warn
        action_hint = "write status to scratch & respawn fresh senior-scientist"
    elif is_chief_scientist(name):
        if peak_ctx >= cfg.chief_ctx_hard:
            ckey = f"w9_ctx:{cid}:{cfg.chief_ctx_hard}"
            if not state["alerted_keys"].get(ckey):
                state["alerted_keys"][ckey] = True
                res.alerts.append(
                    f"[W9_CTX] {name} reached {peak_ctx:,} tokens (hard limit {cfg.chief_ctx_hard:,}); write findings to scratch & respawn fresh chief-scientist."
                )
        elif peak_ctx >= cfg.chief_ctx_warn:
            wkey = f"w9_chief_wrap:{cid}:{cfg.chief_ctx_warn}"
            if not state["alerted_keys"].get(wkey):
                state["alerted_keys"][wkey] = True
                res.alerts.append(
                    f"[W9_CHIEF_WRAP] {name} reached {peak_ctx:,} tokens (soft wrap {cfg.chief_ctx_warn:,}, hard cap {cfg.chief_ctx_hard:,}); post [finish-ruling] now—do NOT respawn mid-ruling unless entering cooldown."
                )
        return
    elif is_verifier(name):
        threshold = cfg.verifier_ctx_warn
        action_hint = "finish verdict & retire verifier"
    elif is_readonly_worker(name):
        threshold = cfg.diag_ctx_warn
        action_hint = "write diagnostic findings to scratch & retire diag worker"
    else:
        threshold = cfg.worker_ctx_warn
        action_hint = "land checkpoint commit + scratch/handoff & respawn fresh"

    if peak_ctx >= threshold:
        ckey = f"w9_ctx:{cid}:{threshold}"
        if not state["alerted_keys"].get(ckey):
            state["alerted_keys"][ckey] = True
            res.alerts.append(
                f"[W9_CTX] {name} reached {peak_ctx:,} tokens (limit {threshold:,}); {action_hint}."
            )


def scan_member_transcripts(
    *,
    live_members: dict[str, dict[str, Any]],
    has_active_compute: bool,
    now_dt: datetime,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
    state_dir_fn: Any = swarm_state_dir,
) -> dict[str, Any] | None:
    """Incrementally scan every live member's transcript.jsonl for W2, W8, W9, W10, W11."""
    from .claude_coord import (
        COORD_BASH_READ_RE,
        COORD_FORBIDDEN_PREFIXES,
        unscoped_cargo_test,
    )

    now_ts = now_dt.timestamp()
    latest_quota: dict[str, Any] | None = state.get("last_quota")

    for name, info in sorted(live_members.items()):
        cid = str(info.get("conversation_id") or "")
        if not cid:
            continue
        tpath = cfg.brain_dir / cid / ".system_generated" / "logs" / "transcript.jsonl"
        if not tpath.exists():
            continue
        raw_lines = tpath.read_text(encoding="utf-8", errors="replace").splitlines()
        old_n = int(state["lines"].get(cid, 0))
        if init_only:
            state["lines"][cid] = len(raw_lines)
            slice_rows = raw_lines[-10:]
        else:
            if len(raw_lines) <= old_n:
                continue
            res.deltas += 1
            if not is_monitor(name):
                state["active_since_hb"] = True
            slice_rows = raw_lines[old_n:]
            state["lines"][cid] = len(raw_lines)

        ws = ensure_worker_strike_state(state["worker_strikes"].setdefault(name, {}))
        cum = state["agent_cum_tokens"].setdefault(name, {"unc": 0, "out": 0})
        member_model = str(info.get("applied_model") or info.get("model") or "")
        last_cmd_str = ""
        peak_ctx = int(state["agent_peak_ctx"].get(name, 0))
        pending_w2: dict[str, list[tuple[str, str]]] = {}

        for idx_offset, raw_row in enumerate(slice_rows):
            try:
                obj = json.loads(raw_row)
            except json.JSONDecodeError:
                continue
            rtype = str(obj.get("type") or "")
            content = str(obj.get("content") or "")
            created_at = str(obj.get("created_at") or "")
            step_idx = obj.get("step_index", old_n + idx_offset)

            if rtype == "SYSTEM_MESSAGE" and "[quota]" in content:
                qm = QUOTA_RE.search(content)
                if qm and is_active_quota_model(qm.group("model")):
                    pct = int(qm.group("pct"))
                    resets_iso = qm.group("resets")
                    reset_dt = parse_iso_utc(resets_iso)
                    if reset_dt and reset_dt > now_dt:
                        cand = {
                            "pct": pct,
                            "resets": resets_iso,
                            "ts": created_at or now_dt.isoformat(),
                            "source": name,
                            "model": qm.group("model"),
                        }
                        if _is_newer_quota(cand, latest_quota):
                            latest_quota = cand
                            row_dt = parse_iso_utc(created_at)
                            row_ts = row_dt.timestamp() if row_dt else now_ts
                            if row_ts >= float(state.get("last_quota_ts", 0.0)):
                                state["last_quota_ts"] = row_ts
                                state["est_pts_spent_since_quota"] = 0.0

            if rtype == "GENERIC" and ('"models"' in content or "quota_remaining" in content) and QUOTA_POOL_PREFIX in content:
                models_scan = content
                if "quota_remaining" not in models_scan or "content" in (obj.get("truncated_fields") or []):
                    full_m = load_full_row_content(tpath, step_idx)
                    if full_m:
                        models_scan = full_m
                parsed_mq = parse_models_quota(models_scan)
                if parsed_mq:
                    mpct, mresets, mmodel = parsed_mq
                    mreset_dt = parse_iso_utc(mresets)
                    if mreset_dt and mreset_dt > now_dt:
                        cand = {
                            "pct": mpct,
                            "resets": mresets,
                            "ts": created_at or now_dt.isoformat(),
                            "source": f"{name}:models",
                            "model": mmodel,
                        }
                        if _is_newer_quota(cand, latest_quota):
                            latest_quota = cand
                            row_dt = parse_iso_utc(created_at)
                            row_ts = row_dt.timestamp() if row_dt else now_ts
                            if row_ts >= float(state.get("last_quota_ts", 0.0)):
                                state["last_quota_ts"] = row_ts
                                state["est_pts_spent_since_quota"] = 0.0
                            if row_ts >= float(state.get("last_heartbeat_ts", 0.0)):
                                state["last_heartbeat_ts"] = row_ts
                                state["window_uncached_since_hb"] = 0
                                state["window_weighted_since_hb"] = 0
                                state["est_pts_spent_since_hb"] = 0.0
                                state["active_since_hb"] = False
                                state["carbon_cold_burst"] = False
                            if mpct >= 90:
                                state["quota_paused_reset"] = None

            if init_only:
                continue

            if rtype == "PLANNER_RESPONSE":
                unc = int(obj.get("input_tokens") or 0)
                cr = int(obj.get("cache_read_tokens") or 0)
                out = int(obj.get("output_tokens") or 0)
                row_model = str(obj.get("model") or member_model)
                tot_ctx = unc + cr
                peak_ctx = max(peak_ctx, tot_ctx)
                state["agent_peak_ctx"][name] = peak_ctx
                cum["unc"] = int(cum.get("unc", 0)) + unc
                cum["out"] = int(cum.get("out", 0)) + out

                evaluate_w10_progress(
                    name=name,
                    peak_ctx=peak_ctx,
                    has_active_compute=has_active_compute,
                    cfg=cfg,
                    state=state,
                    res=res,
                )

                p_dt = parse_iso_utc(created_at)
                if (is_implementation_worker(name) or is_verifier(name)) and p_dt is not None:
                    prev_turn = state["agent_last_turn"].get(cid)
                    if isinstance(prev_turn, dict):
                        prev_ts = float(prev_turn.get("ts") or 0.0)
                        prev_ctx = int(prev_turn.get("ctx") or 0)
                        prev_is_sleep = bool(prev_turn.get("is_sleep", False))
                        prev_cmd_key = prev_turn.get("pending_cmd_key")
                        gap_secs = p_dt.timestamp() - prev_ts if prev_ts > 0 else 0.0
                        if (
                            not prev_is_sleep
                            and prev_cmd_key
                            and prev_cmd_key != "cargo test --lib"
                            and cfg.slow_cmd_runtime_secs <= gap_secs < 3600.0
                        ):
                            rec = state["slow_cmd_keys"].get(prev_cmd_key)
                            if isinstance(rec, dict):
                                rec["count"] = int(rec.get("count", 0)) + 1
                                rec["max_secs"] = max(float(rec.get("max_secs", 0.0)), round(gap_secs, 1))
                            else:
                                state["slow_cmd_keys"][prev_cmd_key] = {
                                    "count": 1,
                                    "max_secs": round(gap_secs, 1),
                                }
                        if (
                            not prev_is_sleep
                            and 60.0 <= gap_secs < 3600.0
                            and prev_ctx >= cfg.cache_miss_ctx_min
                            and unc >= cfg.cache_miss_ctx_min
                            and (cr / float(prev_ctx)) < cfg.cache_miss_retention_ratio
                        ):
                            cm_key = f"w9_cache_miss:{cid}:{step_idx}"
                            if not state["alerted_keys"].get(cm_key):
                                state["alerted_keys"][cm_key] = True
                                ret_pct = int(round(100.0 * cr / float(prev_ctx)))
                                cmd_hint = f" ({prev_cmd_key})" if prev_cmd_key else ""
                                res.alerts.append(
                                    f"[W9_CACHE_MISS] {name} active cache miss after {int(round(gap_secs))}s wait{cmd_hint} at {prev_ctx:,} ctx ({unc:,} unc re-ingested, {ret_pct}% retained); offload >=3m commands to Turn-1 fresh worker/verifier."
                                )
                pts = estimate_quota_pts(unc, cr, out, row_model)
                if p_dt is None or p_dt.timestamp() >= float(state.get("last_quota_ts", 0.0)):
                    state["est_pts_spent_since_quota"] = float(state.get("est_pts_spent_since_quota", 0.0)) + pts
                if not is_monitor(name):
                    if p_dt is None or p_dt.timestamp() >= float(state.get("last_heartbeat_ts", 0.0)):
                        state["window_uncached_since_hb"] = int(state.get("window_uncached_since_hb", 0)) + unc
                        q_weight = model_quota_weight(row_model)
                        weighted = int(round((unc + int(0.05 * cr) + (3 * out)) * q_weight))
                        state["window_weighted_since_hb"] = int(state.get("window_weighted_since_hb", 0)) + weighted
                        state["est_pts_spent_since_hb"] = float(state.get("est_pts_spent_since_hb", 0.0)) + pts
                        if "carbon" in row_model.lower() and cr == 0 and unc >= cfg.carbon_cold_wake_unc:
                            state["carbon_cold_burst"] = True

                ended_chief_wake = False
                if is_chief_scientist(name):
                    wcalls = int(state["chief_wake_calls"].get(cid, 0)) + 1
                    state["chief_wake_calls"][cid] = wcalls
                    if wcalls > cfg.chief_max_calls_per_wake:
                        ckey = f"w10_chief_calls:{cid}:{cfg.chief_max_calls_per_wake}"
                        if not state["alerted_keys"].get(ckey):
                            state["alerted_keys"][ckey] = True
                            res.alerts.append(
                                f"[W10_CHIEF_CALLS] {name} reached {wcalls} calls in one wake (limit {cfg.chief_max_calls_per_wake}); synthesize ruling now or delegate probes to a read-only diag worker."
                            )

                turn_tool_names: list[str] = []
                turn_cmd_key: str | None = None
                for tc in obj.get("tool_calls") or []:
                    tname = str(tc.get("name") or "")
                    turn_tool_names.append(tname)
                    args = tool_arguments(tc)
                    if is_chief_scientist(name) and tname in ("swarm_wait", "post_message"):
                        ended_chief_wake = True
                    if tname in ("read_file", "edit_file", "write_file") and (
                        is_implementation_worker(name) or is_verifier(name)
                    ):
                        state["worker_io_seen"][name] = True

                    if tname in ("codegraph_explore", "codegraph_node") or (
                        tname == "call_mcp_tool"
                        and "codegraph" in f"{args.get('ServerName', '')} {args.get('ToolName', '')}".lower()
                    ):
                        state["agent_cg_calls"][cid] = int(state["agent_cg_calls"].get(cid, 0)) + 1

                    if tname == "read_file":
                        raw_path = str(args.get("Path") or args.get("path") or args.get("file_path") or "")
                        normalized_path = normalize_read_path(raw_path, cfg.repo_dir)
                        phase_counts = state["read_counts_by_phase"].setdefault(cfg.phase_id, {})
                        phase_counts[normalized_path] = int(phase_counts.get(normalized_path, 0)) + 1
                        if is_coordinator(name) and normalized_path.startswith(COORD_FORBIDDEN_PREFIXES):
                            cr_key = f"w10_coord_read:{name}:{normalized_path}"
                            if not state["alerted_keys"].get(cr_key):
                                state["alerted_keys"][cr_key] = True
                                res.alerts.append(
                                    f"[W10_COORD_READ] {name} invoked read_file on {normalized_path}; delegate milestone/source reads to senior-scientist or a worker."
                                )
                        _count_src_read(name, cid, normalized_path, cfg, state, res)
                        if not normalized_path.startswith(REREAD_EXEMPT_PREFIXES):
                            start_line, end_line = read_slice(args)
                            agent_read_count = record_agent_reread(
                                state, cfg.phase_id, name, normalized_path, start_line, end_line
                            )
                            if agent_read_count == cfg.reread_warn_count:
                                rkey = f"w10_reread:{cfg.phase_id}:{name}:{normalized_path}"
                                if not state["alerted_keys"].get(rkey):
                                    state["alerted_keys"][rkey] = True
                                    res.alerts.append(
                                        f"[W10_REREAD] {name} read {normalized_path} {agent_read_count} times this phase."
                                    )

                    progress_event: str | None = None
                    if tname in ("edit_file", "write_file"):
                        ws["saw_edit"] = True
                        if is_implementation_worker(name):
                            ws["ever_edited"] = True
                        edit_path = normalize_read_path(
                            str(args.get("Path") or args.get("path") or args.get("file_path") or ""), cfg.repo_dir
                        )
                        if is_coordinator(name) and edit_path.startswith(COORD_FORBIDDEN_PREFIXES):
                            cr_key = f"w10_coord_read:{name}:{edit_path}"
                            if not state["alerted_keys"].get(cr_key):
                                state["alerted_keys"][cr_key] = True
                                res.alerts.append(
                                    f"[W10_COORD_READ] {name} invoked {tname} on {edit_path}; delegate milestone/source edits to a worker."
                                )
                        if is_scientific_role(name):
                            if edit_path.startswith("docs/") or "/scratch/" in str(args.get("Path") or ""):
                                progress_event = "doc/brief write"
                        elif is_implementation_worker(name):
                            progress_event = tname.removesuffix("_file")
                    elif tname == "run_command":
                        last_cmd_str = str(args.get("CommandLine") or args.get("command") or "")
                        command_lower = last_cmd_str.lower()
                        read_paths = shell_read_paths(last_cmd_str, cfg.repo_dir)
                        if read_paths:  # one call is one read; a src/ operand decides for the worker detector
                            read_path = min(read_paths, key=lambda p: not p.startswith("src/"))
                            _count_src_read(name, cid, read_path, cfg, state, res)
                        if is_coordinator(name) and not last_cmd_str.lstrip().startswith("git ") and COORD_BASH_READ_RE.search(last_cmd_str):
                            target = "docs/milestone_*, src/ or tests/"
                            cr_key = f"w10_coord_read:{name}:{target}"
                            if not state["alerted_keys"].get(cr_key):
                                state["alerted_keys"][cr_key] = True
                                res.alerts.append(
                                    f"[W10_COORD_READ] {name} ran shell read on {target}; delegate milestone/source reads to senior-scientist or a worker."
                                )
                        if is_implementation_worker(name) and not _NON_EXEC_CMD_PREFIX_RE.match(last_cmd_str):
                            gate_kind = ""
                            gate_reason = ""
                            if unscoped_cargo_test(last_cmd_str):
                                gate_kind = "unscoped_cargo_test"
                                gate_reason = "an unscoped `cargo test`"
                            elif (
                                "check_retained_baselines" in last_cmd_str
                                and "--require-clean" in last_cmd_str
                                and (ws.get("ever_edited") or ws.get("saw_edit"))
                            ):
                                gate_kind = "retained_baselines"
                                gate_reason = "`check_retained_baselines.py --require-clean` after editing"
                            if gate_kind:
                                wg_key = f"w10_worker_gate:{name}:{gate_kind}"
                                if not state["alerted_keys"].get(wg_key):
                                    state["alerted_keys"][wg_key] = True
                                    res.alerts.append(
                                        f"[W10_WORKER_GATE] {name} ran {gate_reason}; workers keep scoped gates and leave full suite/retained baselines to the verifier."
                                    )
                        if CODEGRAPH_CMD_RE.search(command_lower):
                            state["agent_cg_calls"][cid] = int(state["agent_cg_calls"].get(cid, 0)) + 1
                        turn_cmd_key = normalize_cmd_key(last_cmd_str)
                        slow_rec = state["slow_cmd_keys"].get(turn_cmd_key) if turn_cmd_key else None
                        emp_slow = isinstance(slow_rec, dict) and int(slow_rec.get("count", 0)) >= 2
                        if (
                            (is_implementation_worker(name) or is_verifier(name))
                            and turn_cmd_key is not None
                            and tot_ctx >= cfg.long_cmd_ctx_gate
                            and (is_known_long_cmd(command_lower) or emp_slow)
                        ):
                            lckey = f"w9_long_cmd:{cid}"
                            if not state["alerted_keys"].get(lckey):
                                state["alerted_keys"][lckey] = True
                                obs = float(slow_rec["max_secs"]) if isinstance(slow_rec, dict) else 0.0
                                reason = f"observed {int(round(obs))}s" if emp_slow else "known >=5m suite"
                                res.alerts.append(
                                    f"[W9_LONG_CMD] {name} launched slow command ({turn_cmd_key}, {reason}) at {tot_ctx:,} ctx (gate {cfg.long_cmd_ctx_gate:,}); stack >=5m sweeps to a clean checkpoint for Turn-1 fresh worker/verifier execution."
                                )
                        if is_coordinator(name) and "swarm_merge.py" in command_lower:
                            progress_event = "swarm merge"
                        elif is_implementation_worker(name) and "git commit" in command_lower:
                            progress_event = "commit"
                        elif is_implementation_worker(name) and _is_test_or_verify_cmd(command_lower):
                            progress_event = "test/verify"
                    elif tname == "swarm" and is_coordinator(name):
                        action = str(args.get("action") or "").lower()
                        if action in ("add", "spawn", "kill"):
                            progress_event = f"swarm {action}"
                    elif tname == "post_message":
                        message_text = json.dumps(args, sort_keys=True).lower()
                        if "[escalation]" in message_text or "[done]" in message_text:
                            reset_worker_strikes(ws)
                            pending_w2.clear()
                        if is_verifier(name) or is_senior_scientist(name):
                            progress_event = "post"
                        elif is_chief_scientist(name) and (
                            re.search(r"\bdr\s*#\s*\d+", message_text) or "[decision]" in message_text
                        ):
                            progress_event = "DR post"
                    if progress_event:
                        state["ctx_at_progress"][name] = peak_ctx
                        state["progress_seen"][name] = True
                        state["last_progress_event"][name] = progress_event
                if ended_chief_wake:
                    state["chief_wake_calls"][cid] = 0
                if (is_implementation_worker(name) or is_verifier(name)) and p_dt is not None:
                    prev_turn = state["agent_last_turn"].get(cid)
                    prev_pending = prev_turn.get("pending_cmd_key") if isinstance(prev_turn, dict) else None
                    is_sleep_turn = any(t in ("swarm_wait", "schedule") for t in turn_tool_names)
                    if is_sleep_turn:
                        next_pending = None
                    elif turn_cmd_key is not None:
                        next_pending = turn_cmd_key
                    elif not turn_tool_names:
                        # No-tool wait turn while an async run_command completes in background.
                        next_pending = prev_pending
                    else:
                        next_pending = None
                    state["agent_last_turn"][cid] = {
                        "ts": p_dt.timestamp(),
                        "ctx": tot_ctx,
                        "is_sleep": is_sleep_turn,
                        "pending_cmd_key": next_pending,
                    }

            elif rtype == "CHECKPOINT":
                state["agent_last_turn"].pop(cid, None)
                ws["compactions"] = int(ws.get("compactions", 0)) + 1
                cp_unc = int(obj.get("input_tokens") or 0)
                cp_cr = int(obj.get("cache_read_tokens") or 0)
                cp_out = int(obj.get("output_tokens") or 0)
                cp_pts = estimate_quota_pts(cp_unc, cp_cr, cp_out, member_model)
                state["est_pts_spent_since_quota"] = float(state.get("est_pts_spent_since_quota", 0.0)) + cp_pts
                if not is_monitor(name):
                    q_weight = model_quota_weight(member_model)
                    state["window_uncached_since_hb"] = int(state.get("window_uncached_since_hb", 0)) + cp_unc
                    state["window_weighted_since_hb"] = int(state.get("window_weighted_since_hb", 0)) + int(
                        round((cp_unc + int(0.05 * cp_cr) + (3 * cp_out)) * q_weight)
                    )
                    state["est_pts_spent_since_hb"] = float(state.get("est_pts_spent_since_hb", 0.0)) + cp_pts
                if is_implementation_worker(name) or is_verifier(name):
                    ckey = f"w9_cp:{cid}:{ws['compactions']}"
                    if ws["compactions"] >= cfg.max_compactions and not state["alerted_keys"].get(ckey):
                        state["alerted_keys"][ckey] = True
                        res.alerts.append(
                            f"[W9_COMPACT] {name} hit compaction #{ws['compactions']} (step {step_idx}); land checkpoint commit & respawn fresh."
                        )

            elif rtype in ("GENERIC", "SYSTEM_MESSAGE") and is_implementation_worker(name):
                if (
                    rtype == "SYSTEM_MESSAGE"
                    and "finished with result:" not in content
                    and "Command exited with code" not in content
                ):
                    continue
                exit_m = EXIT_CODE_RE.search(content)
                exit_code = int(exit_m.group("code")) if exit_m else 0
                is_rg = bool(RG_GREP_PREFIX_RE.match(last_cmd_str))

                scan_content = content
                if exit_code == 101 and "content" in (obj.get("truncated_fields") or []):
                    full_c = load_full_row_content(tpath, step_idx)
                    if full_c:
                        scan_content = full_c

                failed_tests = TEST_FAIL_RE.findall(scan_content)
                if failed_tests:
                    record_test_failures(
                        ws=ws,
                        name=name,
                        cid=cid,
                        step_idx=step_idx,
                        failed_tests=failed_tests,
                        scan_content=scan_content,
                        cum_unc=int(cum.get("unc", 0)),
                        cum_out=int(cum.get("out", 0)),
                        cfg=cfg,
                        state=state,
                        pending_alerts=pending_w2,
                    )
                elif exit_code == 0 and "test result: ok." in scan_content and "0 failed" in scan_content and "FAILED" not in scan_content:
                    record_test_pass(ws, pending_w2)
                elif exit_code == 101 and ("error[E" in scan_content or "could not compile" in scan_content) and not is_rg:
                    if ws.get("saw_edit"):
                        ws["compile_streak"] = int(ws.get("compile_streak", 0)) + 1
                        ws["saw_edit"] = False
                        if ws["compile_streak"] >= 3:
                            akey = f"w2_compile:{cid}:{ws['compile_streak']}"
                            if not state["alerted_keys"].get(akey):
                                state["alerted_keys"][akey] = True
                                res.alerts.append(
                                    f"[W2_COMPILE] {name} hit {ws['compile_streak']} consecutive compile-fail edit cycles (step {step_idx}); halt & escalate."
                                )
                elif exit_code == 0 and "Command exited with code 0" in scan_content:
                    ws["compile_streak"] = 0

        if not init_only:
            flush_pending_w2_alerts(pending_w2, state, res.alerts)
            evaluate_w9_context(name=name, cid=cid, peak_ctx=peak_ctx, cfg=cfg, state=state, res=res)
            if is_implementation_worker(name):
                if any(v >= 1 for v in (ws.get("test_streaks") or {}).values()) or int(ws.get("compile_streak", 0)) >= 2:
                    res.has_near_strike = True

    if not init_only:
        preflight_dir = state_dir_fn(cfg.swarm_id) / "preflight"
        for name in sorted(live_members):
            if not (is_implementation_worker(name) or is_verifier(name)):
                continue
            record = load_json_file(preflight_dir / f"worker_{name}.json", None)
            has_activity = bool(state["worker_io_seen"].get(name))
            failed_record = isinstance(record, dict) and record.get("result") == "FAIL"
            missing_record = has_activity and (
                not isinstance(record, dict) or record.get("result") != "OK"
            )
            if failed_record or missing_record:
                status = str(record.get("result")) if isinstance(record, dict) else "MISSING"
                akey = f"w11_preflight:{name}:{status}"
                if not state["alerted_keys"].get(akey):
                    state["alerted_keys"][akey] = True
                    res.alerts.append(
                        f"[W11_PREFLIGHT] {name} has worker preflight status {status} after workspace I/O; stop the worker."
                    )

    return latest_quota
