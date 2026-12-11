"""Quota evaluation (W8), size budgets (W12), git diff integrity (W3/W4), and process/stall checks (W5/W6)."""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

from .config import (
    GUARDRAIL_MASK_PATTERNS,
    MODELS_QUOTA_ENTRY_RE,
    PROTECTED_HOLDOUT_PATTERNS,
    QUOTA_POOL_PREFIX,
    CheckResult,
    WatchdogConfig,
    is_active_quota_model,
    is_chief_scientist,
    is_monitor,
    parse_iso_utc,
)


def parse_models_quota(content: str) -> tuple[int, str, str] | None:
    """Passively extract lowest active-pool (pct, resets_iso, model) from a swarm{action:'models'} JSON result."""
    if "quota_remaining" not in content and "quotas" not in content:
        return None
    best: tuple[int, str, str] | None = None
    brace = content.find('{"models"')
    if brace < 0:
        brace = content.find("{")
    if brace >= 0:
        try:
            doc, _ = json.JSONDecoder().raw_decode(content[brace:])
            quotas = doc.get("quotas") if isinstance(doc, dict) else None
            if isinstance(quotas, dict):
                for mname, qinfo in quotas.items():
                    if not is_active_quota_model(str(mname)) or not isinstance(qinfo, dict):
                        continue
                    raw_pct = str(qinfo.get("quota_remaining") or "").strip()
                    resets = str(qinfo.get("quota_resets") or "").strip()
                    m = re.match(r"^(\d+)%?$", raw_pct)
                    if not m or not resets:
                        continue
                    pct = int(m.group(1))
                    if best is None or pct < best[0]:
                        best = (pct, resets, str(mname))
        except json.JSONDecodeError:
            pass
    if best is not None:
        return best
    for match in MODELS_QUOTA_ENTRY_RE.finditer(content):
        mname = match.group("model")
        if not is_active_quota_model(mname):
            continue
        pct = int(match.group("pct"))
        resets = match.group("resets").strip()
        if best is None or pct < best[0]:
            best = (pct, resets, mname)
    return best


def run_shell(cmd: list[str], cwd: Path | None = None) -> str:
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(cwd) if cwd else None,
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        return proc.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def _git_process(repo_dir: Path, *args: str) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            ["git", "-C", str(repo_dir), *args],
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return subprocess.CompletedProcess(["git", *args], 127, "", str(exc))


def _raised_json_values(old: Any, new: Any, prefix: str = "") -> list[str]:
    raised: list[str] = []
    if isinstance(new, dict):
        old_dict = old if isinstance(old, dict) else {}
        for key, value in new.items():
            path = f"{prefix}.{key}" if prefix else str(key)
            raised.extend(_raised_json_values(old_dict.get(key), value, path))
    elif isinstance(new, list):
        old_list = old if isinstance(old, list) else []
        for index, value in enumerate(new):
            path = f"{prefix}.{index}" if prefix else str(index)
            old_value = old_list[index] if index < len(old_list) else None
            raised.extend(_raised_json_values(old_value, value, path))
    elif isinstance(new, (int, float)) and not isinstance(new, bool):
        if not isinstance(old, (int, float)) or isinstance(old, bool) or new > old:
            raised.append(prefix)
    return raised


def _git_json(repo_dir: Path, revision: str, path: str) -> Any:
    result = _git_process(repo_dir, "show", f"{revision}:{path}")
    if result.returncode:
        return None
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError:
        return None


def _run_budget_check(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            command,
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        return subprocess.CompletedProcess(command, 124, str(exc.stdout or ""), "size-budget check timed out")
    except OSError as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def check_size_budgets(
    *,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
    run_budget_fn: Any = _run_budget_check,
    git_process_fn: Any = _git_process,
) -> None:
    """W12: enforce docs/size_budgets.json on each new commit landed on main."""
    main_head = git_process_fn(cfg.repo_dir, "rev-parse", "main")
    current_budget_head = main_head.stdout.strip() if main_head.returncode == 0 else ""
    previous_budget_head = state.get("last_budget_head")
    if current_budget_head and (init_only or not previous_budget_head):
        state["last_budget_head"] = current_budget_head
    elif current_budget_head and current_budget_head != previous_budget_head:
        if not init_only:
            budget_result = run_budget_fn(
                [
                    sys.executable,
                    str(cfg.repo_dir / "scripts" / "check_size_budgets.py"),
                    "--range",
                    f"{previous_budget_head}..main",
                ],
                cfg.repo_dir,
            )
            if budget_result.returncode:
                key = f"w12_budget_range:{previous_budget_head}:{current_budget_head}"
                if not state["alerted_keys"].get(key):
                    state["alerted_keys"][key] = True
                    detail = (budget_result.stdout + "\n" + budget_result.stderr).strip().splitlines()
                    summary = detail[-1] if detail else f"checker exit={budget_result.returncode}"
                    res.alerts.append(
                        f"[W12_BUDGET] main size-budget range {previous_budget_head}..{current_budget_head} failed: {summary}."
                    )

            if "size-budget" not in set(state.get("authorized_tokens") or []):
                old_config = _git_json(cfg.repo_dir, previous_budget_head, "docs/size_budgets.json")
                new_config = _git_json(cfg.repo_dir, "main", "docs/size_budgets.json")
                raised = _raised_json_values(old_config, new_config)
                if raised:
                    key = f"w12_budget_raise:{previous_budget_head}:{current_budget_head}"
                    if not state["alerted_keys"].get(key):
                        state["alerted_keys"][key] = True
                        res.alerts.append(
                            f"[W12_BUDGET] docs/size_budgets.json raises {', '.join(raised[:8])} without size-budget authorization."
                        )
        state["last_budget_head"] = current_budget_head


def evaluate_quota_and_heartbeat(
    *,
    latest_quota: dict[str, Any] | None,
    live_members: dict[str, dict[str, Any]],
    now_dt: datetime,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
) -> None:
    """W8: calibrated est_q pause (<=22%), weekly-cap halt (>6h reset), carbon freeze (<=30%), and pts heartbeat."""
    now_ts = now_dt.timestamp()
    active_quota_pct: int | None = None
    eff_quota_pct: float | None = None
    if latest_quota:
        q_pct = int(latest_quota.get("pct", 100))
        q_resets = str(latest_quota.get("resets") or "")
        q_reset_dt = parse_iso_utc(q_resets)
        if q_reset_dt and q_reset_dt > now_dt:
            active_quota_pct = q_pct
            reset_delta_secs = (q_reset_dt - now_dt).total_seconds()
            is_weekly_cap = reset_delta_secs > (cfg.weekly_cap_reset_hours * 3600.0)
            spent_pts = float(state.get("est_pts_spent_since_quota", 0.0))
            eff_spent = (spent_pts / cfg.weekly_cap_window_ratio) if is_weekly_cap else spent_pts
            est_pct = max(0.0, float(q_pct) - eff_spent)
            eff_quota_pct = min(float(q_pct), est_pct)
            state["est_quota_pct"] = round(est_pct, 1)
            if eff_quota_pct <= cfg.quota_pause_pct:
                paused_info = state.get("quota_paused_reset")
                eff_int = int(eff_quota_pct)
                if is_weekly_cap:
                    should_alert = paused_info is None or paused_info.get("resets") != q_resets
                else:
                    should_alert = (
                        paused_info is None
                        or paused_info.get("resets") != q_resets
                        or eff_int <= int(paused_info.get("pct", 100)) - 4
                    )
                if should_alert:
                    state["quota_paused_reset"] = {
                        "resets": q_resets,
                        "pct": eff_int,
                        "weekly_cap": is_weekly_cap,
                    }
                    res.quota_pause_triggered = True
                    if is_weekly_cap:
                        hrs = reset_delta_secs / 3600.0
                        res.alerts.insert(
                            0,
                            f"[W8_WEEKLY_CAP] Gemini weekly quota cap at {q_pct}% (est={est_pct:.1f}%, resets {q_resets}, +{hrs:.1f}h). Do NOT arm resume timer; update phase_ledger, retire all members, and notify user.",
                        )
                    else:
                        wait_secs = max(60, int(reset_delta_secs) + 180)
                        est_tag = f"/est={est_pct:.1f}%" if spent_pts >= 0.5 else ""
                        res.alerts.insert(
                            0,
                            f"[W8_PAUSE] Gemini quota at {q_pct}%{est_tag} (src={latest_quota.get('source')}, resets {q_resets}, wait={wait_secs}s). Verify swarm models, post [quota-pause], STOP watcher, arm coordinator resume timer.",
                        )
            elif not init_only and eff_quota_pct <= cfg.carbon_freeze_pct:
                live_carbon = [
                    n
                    for n, info in live_members.items()
                    if "carbon" in str(info.get("applied_model") or info.get("model") or "").lower()
                ]
                if live_carbon:
                    fkey = f"w8_carbon_freeze:{q_resets}:{live_carbon[0]}"
                    if not state["alerted_keys"].get(fkey):
                        state["alerted_keys"][fkey] = True
                        est_tag = f"/est={est_pct:.1f}%" if spent_pts >= 0.5 else ""
                        res.alerts.append(
                            f"[W8_CARBON_FREEZE] Gemini quota at {q_pct}%{est_tag} (<= {cfg.carbon_freeze_pct}% carbon freeze) with live {live_carbon[0]}; checkpoint & retire carbon member before 429 cliff."
                        )
        elif q_reset_dt and q_reset_dt <= now_dt:
            state["last_quota"] = None
            state["est_quota_pct"] = None
            state["est_pts_spent_since_quota"] = 0.0
            state["quota_paused_reset"] = None

    if not init_only and not res.quota_pause_triggered and not res.swarm_done:
        last_hb = float(state.get("last_heartbeat_ts", 0.0))
        carbon_cold_burst = bool(state.get("carbon_cold_burst", False))
        if last_hb == 0.0 and not carbon_cold_burst:
            state["last_heartbeat_ts"] = now_ts
        elif state.get("active_since_hb") or carbon_cold_burst:
            elapsed_mins = ((now_ts - last_hb) / 60.0) if last_hb > 0.0 else 0.0
            unc_since_hb = int(state.get("window_uncached_since_hb", 0))
            weighted_since_hb = int(state.get("window_weighted_since_hb", 0))
            pts_since_hb = float(state.get("est_pts_spent_since_hb", 0.0))
            eff_mins = cfg.heartbeat_active_mins
            eff_weighted = cfg.heartbeat_weighted_tokens
            eff_hb_pts = cfg.heartbeat_est_pts
            if eff_quota_pct is not None:
                if eff_quota_pct <= 25:
                    eff_mins = min(eff_mins, 5)
                    eff_weighted = min(eff_weighted, 400_000)
                    eff_hb_pts = min(eff_hb_pts, 4.0)
                elif eff_quota_pct <= 40:
                    eff_mins = min(eff_mins, 10)
                    eff_weighted = min(eff_weighted, 400_000)
                    eff_hb_pts = min(eff_hb_pts, 4.0)
            if (
                carbon_cold_burst
                or elapsed_mins >= eff_mins
                or pts_since_hb >= eff_hb_pts
                or unc_since_hb >= cfg.heartbeat_uncached_tokens
                or weighted_since_hb >= eff_weighted
            ):
                state["last_heartbeat_ts"] = now_ts
                state["window_uncached_since_hb"] = 0
                state["window_weighted_since_hb"] = 0
                state["est_pts_spent_since_hb"] = 0.0
                state["active_since_hb"] = False
                state["carbon_cold_burst"] = False
                q_tag = f", last_q={active_quota_pct}%" if active_quota_pct is not None else ""
                est_tag = (
                    f", est_q={eff_quota_pct:.0f}%"
                    if eff_quota_pct is not None and active_quota_pct is not None and eff_quota_pct < active_quota_pct - 0.5
                    else ""
                )
                burst_tag = ", carbon_cold_burst" if carbon_cold_burst else ""
                res.alerts.append(
                    f"[W8_HEARTBEAT] Active work ({elapsed_mins:.0f}m/{eff_mins}m, +{pts_since_hb:.1f}pts, +{unc_since_hb:,} unc, +{weighted_since_hb:,} wtok{q_tag}{est_tag}{burst_tag}). Run swarm{{action:'models'}} and --record-quota."
                )


def check_git_diff_integrity(
    *,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
    diff_files_override: list[str] | None = None,
    diff_text_override: str | None = None,
) -> None:
    """W3/W4: audit unstaged repo diff for unauthorized golden/holdout/guardrail changes."""
    auth_tokens = set(state.get("authorized_tokens") or [])
    if diff_files_override is not None:
        diff_files = diff_files_override
    else:
        raw_df = run_shell(["git", "-C", str(cfg.repo_dir), "diff", "--name-only"])
        diff_files = [ln.strip() for ln in raw_df.splitlines() if ln.strip()]

    if diff_text_override is not None:
        diff_text = diff_text_override
    elif diff_files and not init_only:
        diff_text = run_shell(["git", "-C", str(cfg.repo_dir), "diff", "-U0"])
    else:
        diff_text = ""

    diff_hash = hashlib.sha256(("\n".join(diff_files) + "\n" + diff_text).encode("utf-8")).hexdigest()[:16]
    if not init_only and diff_files and diff_hash != state.get("last_diff_hash"):
        state["last_diff_hash"] = diff_hash
        if "tests/golden_traces.rs" in diff_files and "golden_traces" not in auth_tokens:
            res.alerts.append(
                "[W3_GOLDEN] Unauthorized edit to tests/golden_traces.rs without coordinator/Chief Scientist approval."
            )
        added_lines = [ln[1:] for ln in diff_text.splitlines() if ln.startswith("+") and not ln.startswith("+++")]
        removed_lines = [ln[1:] for ln in diff_text.splitlines() if ln.startswith("-") and not ln.startswith("---")]
        added_blob = "\n".join(added_lines)
        removed_blob = "\n".join(removed_lines)
        if (
            any(p in added_blob or p in removed_blob for p in PROTECTED_HOLDOUT_PATTERNS)
            and "allow_with_flag" not in auth_tokens
            and "seal" not in auth_tokens
            and "closeout" not in auth_tokens
        ):
            res.alerts.append(
                "[W3_HOLDOUT] Diff touches holdout guards (allow_with_flag/HOLDOUT_BANKS) without closeout/seal authorization."
            )
        if any(p in removed_blob for p in GUARDRAIL_MASK_PATTERNS) and not any(
            p in added_blob for p in GUARDRAIL_MASK_PATTERNS
        ):
            res.alerts.append(
                "[W4_GUARDRAIL] Diff removes guardrail counter reference (BlockedMaxNodes/Excluded) without replacement; inspect immediately."
            )


def get_running_arkhe_procs() -> list[tuple[int, int, float, str]]:
    """Return list of (pid, etimes_s, pcpu, args) for active arkhe/cargo procs."""
    out = run_shell(["ps", "-eo", "pid=,etimes=,pcpu=,args="])
    procs: list[tuple[int, int, float, str]] = []
    for line in out.splitlines():
        line = line.strip()
        if not line or "swarm_watchdog.py" in line:
            continue
        if not any(
            k in line
            for k in ("target/release/arkhe", "target/debug/arkhe", "cargo test", "check_retained_baselines.py")
        ):
            continue
        parts = line.split(None, 3)
        if len(parts) < 4:
            continue
        try:
            procs.append((int(parts[0]), int(parts[1]), float(parts[2]), parts[3]))
        except ValueError:
            continue
    return procs


def check_runaway_and_stall(
    *,
    procs: list[tuple[int, int, float, str]],
    live_members: dict[str, dict[str, Any]],
    highest_seq: int,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
) -> None:
    """W6 runaway process guard and W5 all-agents-sleeping deadlock detector."""
    if procs:
        res.ps_summary = "; ".join(f"pid={p}({et}s,{cpu:.0f}%):{a[:45]}" for p, et, cpu, a in procs[:3])
    else:
        res.ps_summary = "none"

    alerted_pids: set[int] = set(state.get("alerted_pids") or [])
    if not init_only:
        for pid, etimes, _pcpu, args in procs:
            is_large_sweep = "--banks 50" in args or "1000" in args or "check_retained_baselines" in args
            limit = cfg.w6_long_secs if is_large_sweep else cfg.w6_short_secs
            if etimes > limit and pid not in alerted_pids:
                alerted_pids.add(pid)
                res.alerts.append(
                    f"[W6_RUNAWAY] PID {pid} running {etimes}s (>{limit}s): {args[:70]}. Recommend extrapolation check / kill."
                )
    state["alerted_pids"] = sorted(alerted_pids)[-50:]

    if not init_only and not res.swarm_done and not state.get("quota_paused_reset"):
        non_mon = {n: info for n, info in live_members.items() if not is_monitor(n)}
        all_sleeping = bool(non_mon) and all(info.get("wake_mode") != "working" for info in non_mon.values())
        if all_sleeping and not procs and res.deltas == 0:
            state["idle_ticks"] = int(state.get("idle_ticks", 0)) + 1
            if state["idle_ticks"] == 2:
                coord_read = int(non_mon.get("coordinator", {}).get("last_read_seq", 0))
                if highest_seq > coord_read:
                    res.alerts.append(
                        f"[W5_STALL] All agents sleeping, PS=none, coordinator unread #{coord_read}<#{highest_seq}; ping coordinator."
                    )
                else:
                    res.alerts.append(
                        f"[W5_IDLE] All agents idle for 2 ticks with PS=none at #{highest_seq}; check if stalled or go dormant."
                    )
        else:
            state["idle_ticks"] = 0
