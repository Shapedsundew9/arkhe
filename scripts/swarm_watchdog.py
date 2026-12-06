#!/usr/bin/env python3
"""Zero-token event-driven operational watchdog for Arkhe swarm runs (W1-W12).

Designed to run as a background `run_command` task owned by `@monitor`. While
the swarm is healthy, it polls local disk state (`members.json`, `board.jsonl`,
member `transcript.jsonl`, coordinator `messages/*.json`, `ps`, `git diff`)
every `--interval` seconds consuming ZERO LLM tokens and ZERO context.

The instant any watchdog trigger fires (most critically W8 pre-emptive quota pause
at <=18% remaining, W2 per-test 2-strike grind, or W9 context bloat), it prints
a compact <=15-line alert and exits with code 0 so Antigravity reactively wakes
`@monitor`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import time
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import agent_roles
from swarm_common import (
    DEFAULT_BRAIN_DIR as DEFAULT_BRAIN_DIR_PATH,
    DEFAULT_REPO_DIR as DEFAULT_REPO_DIR_PATH,
    discover_latest_swarm_id,
    load_json_file,
    save_json_atomic,
    swarm_state_dir,
    watchdog_state_path,
)

DEFAULT_BRAIN_DIR = str(DEFAULT_BRAIN_DIR_PATH)
DEFAULT_REPO_DIR = str(DEFAULT_REPO_DIR_PATH)

QUOTA_RE = re.compile(
    r"\[quota\]\s+model\s+(?P<model>\S+)\s+is low on quota\s+"
    r"\((?P<pct>\d+)%\s+remaining,\s+resets at\s+(?P<resets>[^)\s]+)\)",
    re.IGNORECASE,
)
QUOTA_POOL_PREFIX = agent_roles.quota_pool_prefix("antigravity") or ""
MODELS_QUOTA_ENTRY_RE = re.compile(
    r'"(?P<model>' + re.escape(QUOTA_POOL_PREFIX) + r'[^"]+)"\s*:\s*\{[^{}]*"quota_remaining"\s*:\s*"(?P<pct>\d+)%"[^{}]*"quota_resets"\s*:\s*"(?P<resets>[^"]+)"',
    re.IGNORECASE,
)
ERR_429_RE = re.compile(
    r"RESOURCE_EXHAUSTED\s*\(code\s*429\).*?Resets in\s+(?P<resets_in>[0-9hms]+)",
    re.IGNORECASE | re.DOTALL,
)
TEST_FAIL_RE = re.compile(r"^test\s+(?P<name>\S+)\s+\.\.\.\s+FAILED\b", re.MULTILINE)
EXIT_CODE_RE = re.compile(r"Command exited with code\s+(?P<code>\d+)")
MENTION_RE = re.compile(r"(?<![A-Za-z0-9_.-])@([a-z0-9][a-z0-9_-]{0,23})\b")
RG_GREP_PREFIX_RE = re.compile(r'^\s*"?(?:rg|grep)\b')
SWARM_DONE_LINE1_RE = re.compile(
    r"^(?:@all\b\s*)?\[done\](?!\w).*\b(?:officially\s+closed|milestone\b.*\b(?:closed|completed|complete|done|finished))\b",
    re.IGNORECASE,
)
S3_S4_REQUEST_RE = re.compile(
    r"\b(?:s3|s4)\b[^\n]{0,120}\b(?:sign-off|authorization|request)\b",
    re.IGNORECASE,
)
RETAINED_JSON_RE = re.compile(r"retained_baselines[a-z0-9_.-]*\.json", re.IGNORECASE)
PROTECTED_HOLDOUT_PATTERNS = (
    "allow_with_flag",
    "HOLDOUT_BANKS",
    "HoldoutRangeSpec",
)
GUARDRAIL_MASK_PATTERNS = (
    "SproutBlockedMaxNodes",
    "BlockedMaxNodes",
    "SproutBudgetExhausted",
    "sprout_budget_exhausted",
    "replay_budget_exhausted",
    "eval_cap_exhausted",
    "episode_envelope_exhausted",
    "surgery_cap_exhausted",
    "consolidation_budget_exhausted",
    "candidate_list_truncated",
    "lag_horizon_bound",
    "ring_period_bound",
    "CaseOutcome::Excluded",
)
ACTION_BY_PREFIX = {
    "W10_PROGRESS": "HALT_WORKER",
    "W2_": "HALT_WORKER",
    "W11_PREFLIGHT": "KILL_WORKER",
    "W1_MODEL": "KILL_WORKER",
    "W8_PAUSE": "PAUSE_SWARM",
    "W8_429": "PAUSE_SWARM",
    "W12_BUDGET": "NOTIFY_COORDINATOR",
    "W9_": "NOTIFY_COORDINATOR",
    "W10_REREAD": "WARN_ONLY",
    "W1_SIZE": "WARN_ONLY",
    "W1_MENTION": "WARN_ONLY",
    "W1_WAKE": "NOTIFY_COORDINATOR",
    "W3_": "NOTIFY_COORDINATOR",
    "W4_": "NOTIFY_COORDINATOR",
    "W5_": "NOTIFY_COORDINATOR",
    "W6_": "NOTIFY_COORDINATOR",
    "W7_": "NOTIFY_COORDINATOR",
    "W8_HEARTBEAT": "NOTIFY_COORDINATOR",
    "SWARM_DONE": "WARN_ONLY",
}
WORKTREE_PREFIX_RE = re.compile(r"^.*?/worktrees/[^/]+/[^/]+/")
REREAD_EXEMPT_PREFIXES = ("docs/instructions/", ".agents/skills/")


def _is_verifier(name: str) -> bool:
    return agent_roles.role_for_member(name) == "verifier"


def _read_slice(args: dict[str, Any]) -> tuple[int, int]:
    try:
        start = int(args.get("StartLine") or args.get("start_line") or 0)
    except (TypeError, ValueError):
        start = 0
    try:
        end = int(args.get("EndLine") or args.get("end_line") or 10**9)
    except (TypeError, ValueError):
        end = 10**9
    return (start, max(start, end))


def _record_agent_reread(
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


def parse_iso_utc(raw: str | None) -> datetime | None:
    """Parse an ISO-8601 UTC timestamp string into an aware datetime."""
    if not raw:
        return None
    try:
        return datetime.fromisoformat(raw.strip().replace("Z", "+00:00"))
    except ValueError:
        return None


def parse_duration_hms(raw: str) -> int:
    """Parse Antigravity '2h44m28s' style duration strings into seconds."""
    total = 0
    for val, unit in re.findall(r"(\d+)([hms])", raw.lower()):
        n = int(val)
        if unit == "h":
            total += n * 3600
        elif unit == "m":
            total += n * 60
        elif unit == "s":
            total += n
    return total


def default_state_path(swarm_id: str) -> Path:
    return watchdog_state_path(swarm_id)


@dataclass
class WatchdogConfig:
    brain_dir: Path
    repo_dir: Path
    swarm_id: str
    state_file: Path
    interval: int = 90
    fast_strike_interval: int = 30
    min_watch_secs: float = 11.0
    board_post_warn_bytes: int = 4096
    quota_pause_pct: int = 18
    heartbeat_active_mins: int = 30
    heartbeat_uncached_tokens: int = 2_500_000
    heartbeat_weighted_tokens: int = 2_500_000
    worker_ctx_warn: int = 300_000
    verifier_ctx_warn: int = 150_000
    monitor_ctx_warn: int = 40_000
    coordinator_ctx_warn: int = 250_000
    worker_pre_edit_ctx_warn: int = 120_000
    worker_progress_ctx_warn: int = 100_000
    verifier_progress_ctx_warn: int = 120_000
    chief_progress_ctx_warn: int = 180_000
    coordinator_progress_ctx_warn: int = 150_000
    reread_warn_count: int = 5
    phase_id: str = "current"
    max_compactions: int = 1
    w6_short_secs: int = 900
    w6_long_secs: int = 1800
    max_output_lines: int = 15
    now_override: datetime | None = None

    def now(self) -> datetime:
        return self.now_override or datetime.now(timezone.utc)


@dataclass
class CheckResult:
    alerts: list[str] = field(default_factory=list)
    board_head: int = 0
    active_members: list[str] = field(default_factory=list)
    ps_summary: str = "none"
    swarm_done: bool = False
    quota_pause_triggered: bool = False
    has_near_strike: bool = False
    deltas: int = 0


def init_state_dict(state: dict[str, Any]) -> dict[str, Any]:
    state.setdefault("lines", {})
    state.setdefault("last_board_seq", 0)
    state.setdefault("seen_msg_files", [])
    state.setdefault("worker_strikes", {})
    state.setdefault("alerted_pids", [])
    state.setdefault("alerted_keys", {})
    state.setdefault("last_diff_hash", "")
    state.setdefault("idle_ticks", 0)
    state.setdefault("last_quota", None)
    state.setdefault("last_heartbeat_ts", 0.0)
    state.setdefault("window_uncached_since_hb", 0)
    state.setdefault("window_weighted_since_hb", 0)
    state.setdefault("active_since_hb", False)
    state.setdefault("quota_paused_reset", None)
    state.setdefault("authorized_tokens", [])
    state.setdefault("hygiene_last_seq", 0)
    state.setdefault("size_last_seq", 0)
    state.setdefault("ctx_at_progress", {})
    state.setdefault("progress_seen", {})
    state.setdefault("last_progress_event", {})
    state.setdefault("agent_peak_ctx", {})
    state.setdefault("read_counts_by_phase", {})
    state.setdefault("read_counts_by_agent", {})
    state.setdefault("read_slices_by_agent", {})
    state.setdefault("worker_io_seen", {})
    state.setdefault("last_budget_head", None)
    return state


def _tool_arguments(tool_call: dict[str, Any]) -> dict[str, Any]:
    arguments = tool_call.get("arguments") or tool_call.get("args") or {}
    if isinstance(arguments, str):
        try:
            parsed = json.loads(arguments)
        except json.JSONDecodeError:
            return {"raw": arguments}
        return parsed if isinstance(parsed, dict) else {"raw": arguments}
    return arguments if isinstance(arguments, dict) else {"raw": str(arguments)}


def _normalize_read_path(raw: str, repo_dir: Path) -> str:
    path = raw.strip().strip('"').strip("'")
    if not path:
        return "<unknown>"
    repo_prefix = str(repo_dir).rstrip("/") + "/"
    if path.startswith(repo_prefix):
        path = path[len(repo_prefix) :]
    path = WORKTREE_PREFIX_RE.sub("", path)
    return path


def _progress_limit(name: str, state: dict[str, Any], cfg: WatchdogConfig) -> tuple[int, str]:
    if name == "coordinator":
        return cfg.coordinator_progress_ctx_warn, str(state["last_progress_event"].get(name, "spawn/kill/merge"))
    if name == "chief-scientist":
        return cfg.chief_progress_ctx_warn, str(state["last_progress_event"].get(name, "DR post"))
    if _is_verifier(name):
        return cfg.verifier_progress_ctx_warn, str(state["last_progress_event"].get(name, "post"))
    if not state["progress_seen"].get(name, False):
        return cfg.worker_pre_edit_ctx_warn, "first edit"
    return cfg.worker_progress_ctx_warn, str(state["last_progress_event"].get(name, "progress"))


def _action_suffix(alert: str) -> str:
    match = re.match(r"\[([A-Z0-9_]+)\]", alert)
    tag = match.group(1) if match else ""
    action = next(
        (value for prefix, value in ACTION_BY_PREFIX.items() if tag == prefix or tag.startswith(prefix)),
        "NOTIFY_COORDINATOR",
    )
    if " ACTION=" in alert:
        return alert
    return f"{alert} ACTION={action}"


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


def parse_models_quota(content: str) -> tuple[int, str, str] | None:
    """Passively extract lowest Gemini pool (pct, resets_iso, model) from a swarm{action:'models'} JSON result."""
    if "quota_remaining" not in content and "quotas" not in content:
        return None
    best: tuple[int, str, str] | None = None
    brace = content.find("{")
    if brace >= 0:
        try:
            doc = json.loads(content[brace:])
            quotas = doc.get("quotas") if isinstance(doc, dict) else None
            if isinstance(quotas, dict):
                for mname, qinfo in quotas.items():
                    if not str(mname).startswith(QUOTA_POOL_PREFIX) or not isinstance(qinfo, dict):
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
        pct = int(match.group("pct"))
        resets = match.group("resets").strip()
        mname = match.group("model")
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


def get_running_arkhe_procs() -> list[tuple[int, int, float, str]]:
    """Return list of (pid, etimes_s, pcpu, args) for active arkhe/cargo procs."""
    out = run_shell(["ps", "-eo", "pid=,etimes=,pcpu=,args="])
    procs: list[tuple[int, int, float, str]] = []
    for line in out.splitlines():
        line = line.strip()
        if not line:
            continue
        if "swarm_watchdog.py" in line:
            continue
        if not any(k in line for k in ("target/release/arkhe", "target/debug/arkhe", "cargo test", "check_retained_baselines.py")):
            continue
        parts = line.split(None, 3)
        if len(parts) < 4:
            continue
        try:
            pid = int(parts[0])
            etimes = int(parts[1])
            pcpu = float(parts[2])
            args = parts[3]
            procs.append((pid, etimes, pcpu, args))
        except ValueError:
            continue
    return procs


def find_midbody_mentions(text: str, live_names: set[str], author: str) -> list[str]:
    """Return any live member names mentioned outside line-1 leading address prefix."""
    lines = text.splitlines()
    if not lines:
        return []
    # Allow leading @mentions on line 1 (e.g., "@coordinator @phase04b [done] ...")
    line1 = lines[0].lstrip()
    idx = 0
    while idx < len(line1):
        m = re.match(r"^@[a-z0-9][a-z0-9_-]{0,23}\b\s*", line1[idx:])
        if not m:
            break
        idx += m.end()
    remainder = line1[idx:] + ("\n" + "\n".join(lines[1:]) if len(lines) > 1 else "")
    found: list[str] = []
    for match in MENTION_RE.finditer(remainder):
        target = match.group(1)
        if target in live_names and target != author and target not in found:
            found.append(target)
    return found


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


def inspect_once(
    cfg: WatchdogConfig,
    state: dict[str, Any],
    *,
    init_only: bool = False,
    procs_override: list[tuple[int, int, float, str]] | None = None,
    diff_files_override: list[str] | None = None,
    diff_text_override: str | None = None,
) -> CheckResult:
    """Execute one deterministic W1-W9 inspection pass and mutate `state`."""
    init_state_dict(state)
    res = CheckResult()
    now_dt = cfg.now()
    now_ts = now_dt.timestamp()

    swarm_dir = cfg.brain_dir / cfg.swarm_id / ".system_generated" / "swarm"
    members_path = swarm_dir / "members.json"
    board_path = swarm_dir / "board.jsonl"
    msg_dir = cfg.brain_dir / cfg.swarm_id / ".system_generated" / "messages"

    members_doc = load_json_file(members_path, {"members": {}})
    members: dict[str, dict[str, Any]] = members_doc.get("members") or {}

    live_members: dict[str, dict[str, Any]] = {
        name: info
        for name, info in members.items()
        if not info.get("killed") and info.get("phase") != "KILLED"
    }
    res.active_members = sorted(live_members.keys())
    live_names = set(live_members.keys())

    # ------------------------------------------------------------------
    # 1. Read new board messages directly from board.jsonl (0 LLM tokens)
    # ------------------------------------------------------------------
    new_board_msgs: list[dict[str, Any]] = []
    last_seq = int(state.get("last_board_seq", 0))
    highest_seq = last_seq
    if board_path.exists():
        for raw_line in board_path.read_text(encoding="utf-8", errors="replace").splitlines():
            raw_line = raw_line.strip()
            if not raw_line:
                continue
            try:
                row = json.loads(raw_line)
            except json.JSONDecodeError:
                continue
            seq = int(row.get("seq", 0))
            if seq > highest_seq:
                highest_seq = seq
            if seq > last_seq:
                new_board_msgs.append(row)
    res.board_head = highest_seq
    state["last_board_seq"] = highest_seq

    auth_tokens: set[str] = set(state.get("authorized_tokens") or [])
    for msg in new_board_msgs:
        author = str(msg.get("agent") or "")
        text = str(msg.get("text") or "")
        seq = int(msg.get("seq", 0))
        low = text.lower()
        line1 = text.splitlines()[0].lstrip() if text.splitlines() else ""
        line1_low = line1.lower()
        blen = len(text.encode("utf-8"))

        if author == "coordinator" and SWARM_DONE_LINE1_RE.search(line1):
            res.swarm_done = True
        if author in ("coordinator", "chief-scientist"):
            for kw in (
                "golden_traces",
                "allow_with_flag",
                "holdout_banks",
                "seal ",
                "closeout",
                "tests/m4a",
                "size-budget",
            ):
                if kw in low:
                    auth_tokens.add(kw.strip())
            if "[quota-pause]" in low:
                # Track that coordinator/monitor entered quota pause
                pass
            if "[quota-resume]" in low or "quota has reset" in low:
                state["quota_paused_reset"] = None

        if not init_only:
            # Reset worker strike counter if worker escalated or finished (preserve compactions count!)
            if "[escalation]" in low or "[done]" in low:
                if author in state["worker_strikes"]:
                    prev_cp = int(state["worker_strikes"][author].get("compactions", 0))
                    state["worker_strikes"][author] = {
                        "saw_edit": False,
                        "test_streaks": {},
                        "compile_streak": 0,
                        "compactions": prev_cp,
                    }

            # W1 hygiene: detect casual mid-body @mentions waking chief-scientist / verifier
            wake_sensitive = {n for n in live_names if n == "chief-scientist" or _is_verifier(n)}
            casual = find_midbody_mentions(text, wake_sensitive, author)
            if casual and seq - int(state.get("hygiene_last_seq", 0)) >= 5:
                state["hygiene_last_seq"] = seq
                res.alerts.append(
                    f"[W1_MENTION] #{seq} ({author}) mid-body @{',@'.join(casual)} wakes sleeping agent; use plain role names outside line 1."
                )

            # W1 board size guard: flag >4KB inline essays/briefs (rate-limited)
            if (
                author != "monitor"
                and blen > cfg.board_post_warn_bytes
                and seq - int(state.get("size_last_seq", 0)) >= 5
            ):
                state["size_last_seq"] = seq
                res.alerts.append(
                    f"[W1_SIZE] #{seq} ({author}) is {blen:,}B (>{cfg.board_post_warn_bytes}B); offload long briefs/specs to scratch or docs/ files."
                )

            # W7: unverified prose-only S3/S4 authorization request or regression/bit-identity claims
            if author != "monitor":
                addressed_to_cs = line1_low.startswith("@chief-scientist")
                requests_gate = addressed_to_cs and bool(S3_S4_REQUEST_RE.search(text))
                claims_noreg = any(p in low for p in ("bit-identical", "no regressions", "no regression"))
                has_script = ("check_retained_baselines.py" in low and "--require-clean" in low) or (
                    bool(RETAINED_JSON_RE.search(low))
                    and any(k in low for k in ("require_clean", "git_dirty=false", "git_dirty = false"))
                )
                if requests_gate and not has_script:
                    res.alerts.append(
                        f"[W7_BASELINE] #{seq} ({author}) requests S3/S4 without check_retained_baselines.py --require-clean evidence."
                    )
                elif claims_noreg and not has_script and "golden_traces" not in low and author not in ("coordinator", "chief-scientist"):
                    res.alerts.append(
                        f"[W7_PROSE] #{seq} ({author}) asserts regression/bit-identity without golden_traces or check_retained_baselines.py evidence."
                    )
                if re.search(r"excluded_cases\s*(?:=|:|>)\s*[1-9]", low):
                    res.alerts.append(
                        f"[W7_EXCLUDED] #{seq} ({author}) reports nonzero excluded_cases; must investigate before S3/S4."
                    )

    state["authorized_tokens"] = sorted(auth_tokens)

    # Check if all non-monitor workers are killed and coordinator is done
    non_mon_workers = [n for n, info in live_members.items() if n not in ("monitor", "coordinator")]
    if res.swarm_done or (not init_only and highest_seq > 0 and not non_mon_workers and res.swarm_done):
        res.alerts.append(f"[SWARM_DONE] Milestone closed at board #{highest_seq}; safe to stop watcher and sleep.")

    # ------------------------------------------------------------------
    # 2. W1 Model Leak & Wake-Mode Audit (from members.json)
    # ------------------------------------------------------------------
    for name, info in sorted(live_members.items()):
        model = str(info.get("applied_model") or info.get("model") or "")
        wake_mode = str(info.get("wake_mode") or "")
        if model:
            model_ok, model_detail = agent_roles.check_model(name, model, harness="antigravity", strict=False)
            if not model_ok:
                role_name = agent_roles.role_for_member(name)
                key = f"w1_model:{name}:{model}"
                if not state["alerted_keys"].get(key):
                    state["alerted_keys"][key] = True
                    res.alerts.append(
                        f"[W1_MODEL] {role_name} {name} runs on {model}; {model_detail} "
                        f"(registry default {agent_roles.resolve_model(role_name, 'antigravity')}). "
                        "Kill and respawn without fork."
                    )
        if name == "chief-scientist" or _is_verifier(name):
            if wake_mode == "all":
                key = f"w1_wake:{name}:{highest_seq}"
                if not state["alerted_keys"].get(key):
                    state["alerted_keys"][key] = True
                    res.alerts.append(
                        f"[W1_WAKE] {name} has wake_mode='all' (must use mentions_only: true)."
                    )

    procs = procs_override if procs_override is not None else get_running_arkhe_procs()
    has_active_compute = any(cpu >= 10.0 for _, _, cpu, _ in procs)

    # ------------------------------------------------------------------
    # 3. Coordinator messages/*.json check for 429 RESOURCE_EXHAUSTED
    # ------------------------------------------------------------------
    seen_msgs: set[str] = set(state.get("seen_msg_files") or [])
    if msg_dir.exists():
        for mp in sorted(msg_dir.glob("*.json")):
            if mp.name == "read.json" or mp.name in seen_msgs:
                continue
            seen_msgs.add(mp.name)
            if init_only:
                continue
            raw_msg = load_json_file(mp, {})
            content = str(raw_msg.get("content") or "")
            m429 = ERR_429_RE.search(content)
            if m429:
                wait_s = parse_duration_hms(m429.group("resets_in"))
                res.quota_pause_triggered = True
                res.alerts.append(
                    f"[W8_429] Worker hit 429 RESOURCE_EXHAUSTED (resets in {m429.group('resets_in')} = {wait_s}s). Pause swarm & arm resume timer +{wait_s + 180}s."
                )
    state["seen_msg_files"] = sorted(seen_msgs)[-200:]

    # ------------------------------------------------------------------
    # 4. Scan incremental transcript.jsonl for every live member
    #    (W8 [quota], W2 2-strike per-test streaks, W9 context bloat)
    # ------------------------------------------------------------------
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
            # Still inspect recent tail (last 10 rows) on init for immediate [quota] warnings
            slice_rows = raw_lines[-10:]
        else:
            if len(raw_lines) <= old_n:
                continue
            res.deltas += 1
            if name != "monitor":
                state["active_since_hb"] = True
            slice_rows = raw_lines[old_n:]
            state["lines"][cid] = len(raw_lines)

        ws = state["worker_strikes"].setdefault(
            name, {"saw_edit": False, "test_streaks": {}, "compile_streak": 0, "compactions": 0}
        )
        ws.setdefault("compactions", 0)
        last_cmd_str = ""
        peak_ctx = int(state["agent_peak_ctx"].get(name, 0))

        for idx_offset, raw_row in enumerate(slice_rows):
            try:
                obj = json.loads(raw_row)
            except json.JSONDecodeError:
                continue
            rtype = str(obj.get("type") or "")
            content = str(obj.get("content") or "")
            created_at = str(obj.get("created_at") or "")
            step_idx = obj.get("step_index", old_n + idx_offset)

            # W8: scan ANY member's SYSTEM_MESSAGE for Antigravity [quota] warnings
            if rtype == "SYSTEM_MESSAGE" and "[quota]" in content:
                qm = QUOTA_RE.search(content)
                if qm:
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
                        if (
                            latest_quota is None
                            or cand["resets"] > str(latest_quota.get("resets") or "")
                            or (
                                cand["resets"] == latest_quota.get("resets")
                                and cand["ts"] >= str(latest_quota.get("ts") or "")
                            )
                        ):
                            latest_quota = cand

            # W8 passive zero-token harvest: parse swarm{action:"models"} JSON results from ANY member
            if rtype == "GENERIC" and ("\"models\"" in content or "quota_remaining" in content) and QUOTA_POOL_PREFIX in content:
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
                        if (
                            latest_quota is None
                            or cand["resets"] > str(latest_quota.get("resets") or "")
                            or (
                                cand["resets"] == latest_quota.get("resets")
                                and cand["ts"] >= str(latest_quota.get("ts") or "")
                            )
                        ):
                            latest_quota = cand
                            row_dt = parse_iso_utc(created_at)
                            row_ts = row_dt.timestamp() if row_dt else now_ts
                            if row_ts >= float(state.get("last_heartbeat_ts", 0.0)):
                                state["last_heartbeat_ts"] = row_ts
                                state["window_uncached_since_hb"] = 0
                                state["window_weighted_since_hb"] = 0
                                state["active_since_hb"] = False
                            if mpct >= 90:
                                state["quota_paused_reset"] = None

            if init_only:
                continue

            # Track token burn & peak context for W8 heartbeat & W9 bloat
            if rtype == "PLANNER_RESPONSE":
                unc = int(obj.get("input_tokens") or 0)
                cr = int(obj.get("cache_read_tokens") or 0)
                out = int(obj.get("output_tokens") or 0)
                tot_ctx = unc + cr
                peak_ctx = max(peak_ctx, tot_ctx)
                state["agent_peak_ctx"][name] = peak_ctx
                if name != "monitor":
                    ctx_at_progress = int(state["ctx_at_progress"].get(name, 0))
                    progress_limit, progress_label = _progress_limit(name, state, cfg)
                    progress_delta = max(0, peak_ctx - ctx_at_progress)
                    is_worker_role = name not in ("coordinator", "chief-scientist") and not _is_verifier(name)
                    if progress_delta >= progress_limit and not (is_worker_role and has_active_compute):
                        pkey = f"w10_progress:{name}:{ctx_at_progress}:{progress_limit}"
                        if not state["alerted_keys"].get(pkey):
                            state["alerted_keys"][pkey] = True
                            res.alerts.append(
                                f"[W10_PROGRESS] {name} +{progress_delta:,} tok since last {progress_label} (limit {progress_limit:,})."
                            )
                if name != "monitor":
                    p_dt = parse_iso_utc(created_at)
                    if p_dt is None or p_dt.timestamp() >= float(state.get("last_heartbeat_ts", 0.0)):
                        state["window_uncached_since_hb"] = int(state.get("window_uncached_since_hb", 0)) + unc
                        weighted = unc + int(0.05 * cr) + (3 * out)
                        state["window_weighted_since_hb"] = int(state.get("window_weighted_since_hb", 0)) + weighted

                for tc in obj.get("tool_calls") or []:
                    tname = str(tc.get("name") or "")
                    args = _tool_arguments(tc)
                    if tname in ("read_file", "edit_file", "write_file") and name not in (
                        "coordinator",
                        "monitor",
                        "chief-scientist",
                    ):
                        state["worker_io_seen"][name] = True
                    if tname == "read_file":
                        raw_path = str(args.get("Path") or args.get("path") or args.get("file_path") or "")
                        normalized_path = _normalize_read_path(raw_path, cfg.repo_dir)
                        phase_counts = state["read_counts_by_phase"].setdefault(cfg.phase_id, {})
                        phase_counts[normalized_path] = int(phase_counts.get(normalized_path, 0)) + 1
                        if not normalized_path.startswith(REREAD_EXEMPT_PREFIXES):
                            start_line, end_line = _read_slice(args)
                            agent_read_count = _record_agent_reread(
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
                        if name == "chief-scientist":
                            edit_path = _normalize_read_path(
                                str(args.get("Path") or args.get("path") or ""), cfg.repo_dir
                            )
                            if edit_path.startswith("docs/"):
                                progress_event = "doc edit"
                        elif name not in ("coordinator", "monitor") and not _is_verifier(name):
                            progress_event = tname.removesuffix("_file")
                    elif tname == "run_command":
                        last_cmd_str = str(args.get("CommandLine") or args.get("command") or "")
                        command_lower = last_cmd_str.lower()
                        if name == "coordinator" and "swarm_merge.py" in command_lower:
                            progress_event = "swarm merge"
                        elif name not in ("coordinator", "monitor", "chief-scientist") and "git commit" in command_lower:
                            progress_event = "commit"
                    elif tname == "swarm" and name == "coordinator":
                        action = str(args.get("action") or "").lower()
                        if action in ("spawn", "kill"):
                            progress_event = f"swarm {action}"
                    elif tname == "post_message":
                        message_text = json.dumps(args, sort_keys=True).lower()
                        if "[escalation]" in message_text or "[done]" in message_text:
                            ws["saw_edit"] = False
                            ws["test_streaks"] = {}
                            ws["compile_streak"] = 0
                        if _is_verifier(name):
                            progress_event = "post"
                        elif name == "chief-scientist" and re.search(r"\bdr\s*#\s*\d+", message_text):
                            progress_event = "DR post"
                    if progress_event:
                        state["ctx_at_progress"][name] = peak_ctx
                        state["progress_seen"][name] = True
                        state["last_progress_event"][name] = progress_event

            elif rtype == "CHECKPOINT":
                ws["compactions"] = int(ws.get("compactions", 0)) + 1
                cp_unc = int(obj.get("input_tokens") or 0)
                cp_cr = int(obj.get("cache_read_tokens") or 0)
                cp_out = int(obj.get("output_tokens") or 0)
                if name != "monitor":
                    state["window_uncached_since_hb"] = int(state.get("window_uncached_since_hb", 0)) + cp_unc
                    state["window_weighted_since_hb"] = (
                        int(state.get("window_weighted_since_hb", 0)) + cp_unc + int(0.05 * cp_cr) + (3 * cp_out)
                    )
                if name not in ("coordinator", "monitor", "chief-scientist"):
                    ckey = f"w9_cp:{cid}:{ws['compactions']}"
                    if ws["compactions"] >= cfg.max_compactions and not state["alerted_keys"].get(ckey):
                        state["alerted_keys"][ckey] = True
                        res.alerts.append(
                            f"[W9_COMPACT] {name} hit compaction #{ws['compactions']} (step {step_idx}); land checkpoint commit & respawn fresh."
                        )

            elif rtype in ("GENERIC", "SYSTEM_MESSAGE") and name not in ("coordinator", "monitor", "chief-scientist"):
                # W2: inspect both synchronous tool results (GENERIC) and async task completions (SYSTEM_MESSAGE)
                if rtype == "SYSTEM_MESSAGE" and "finished with result:" not in content and "Command exited with code" not in content:
                    continue
                exit_m = EXIT_CODE_RE.search(content)
                exit_code = int(exit_m.group("code")) if exit_m else 0
                is_rg = bool(RG_GREP_PREFIX_RE.match(last_cmd_str))

                # Recover untruncated tail for long failing cargo test outputs
                scan_content = content
                if exit_code == 101 and "content" in (obj.get("truncated_fields") or []):
                    full_c = load_full_row_content(tpath, step_idx)
                    if full_c:
                        scan_content = full_c

                failed_tests = TEST_FAIL_RE.findall(scan_content)
                if failed_tests:
                    if ws.get("saw_edit"):
                        for tname in failed_tests[:5]:
                            streak = int(ws["test_streaks"].get(tname, 0)) + 1
                            ws["test_streaks"][tname] = streak
                            if streak >= 2:
                                akey = f"w2_test:{cid}:{tname}:{streak}"
                                if not state["alerted_keys"].get(akey):
                                    state["alerted_keys"][akey] = True
                                    res.alerts.append(
                                        f"[W2_GRIND] {name} reached {streak} edit+test failures on `{tname}` (step {step_idx}); halt & require escalation."
                                    )
                        ws["saw_edit"] = False
                    else:
                        # Initial baseline failure before first fix attempt: initialize at 0 so 2 fix attempts trigger
                        for tname in failed_tests[:5]:
                            ws["test_streaks"].setdefault(tname, 0)
                elif exit_code == 0 and "test result: ok." in scan_content and "0 failed" in scan_content and "FAILED" not in scan_content:
                    ws["test_streaks"] = {}
                    ws["compile_streak"] = 0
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

        # W9: context-ceiling check for implementation workers, verifiers, and stateless @monitor self-reset
        if not init_only and peak_ctx > 0:
            if name == "monitor":
                if peak_ctx >= cfg.monitor_ctx_warn:
                    mkey = f"w9_mon_reset:{cid}:{cfg.monitor_ctx_warn}"
                    if not state["alerted_keys"].get(mkey):
                        state["alerted_keys"][mkey] = True
                        res.alerts.append(
                            f"[W9_MONITOR_RESET] monitor reached {peak_ctx:,} tokens (limit {cfg.monitor_ctx_warn:,}); post to coordinator for fresh monitor respawn (state persists on disk)."
                        )
            elif name == "coordinator":
                if peak_ctx >= cfg.coordinator_ctx_warn:
                    ckey = f"w9_coordinator_ctx:{cid}:{cfg.coordinator_ctx_warn}"
                    if not state["alerted_keys"].get(ckey):
                        state["alerted_keys"][ckey] = True
                        res.alerts.append(
                            f"[W9_CTX] coordinator reached {peak_ctx:,} tokens (limit {cfg.coordinator_ctx_warn:,}); write the phase ledger and request a reset."
                        )
            elif name not in ("coordinator", "chief-scientist"):
                threshold = cfg.verifier_ctx_warn if _is_verifier(name) else cfg.worker_ctx_warn
                if peak_ctx >= threshold:
                    ckey = f"w9_ctx:{cid}:{threshold}"
                    if not state["alerted_keys"].get(ckey):
                        state["alerted_keys"][ckey] = True
                        res.alerts.append(
                            f"[W9_CTX] {name} reached {peak_ctx:,} tokens (limit {threshold:,}); finish atomic step & respawn fresh."
                        )

        if not init_only and name not in ("coordinator", "monitor", "chief-scientist"):
            if any(v >= 1 for v in (ws.get("test_streaks") or {}).values()) or int(ws.get("compile_streak", 0)) >= 2:
                res.has_near_strike = True

    if not init_only:
        preflight_dir = swarm_state_dir(cfg.swarm_id) / "preflight"
        for name in sorted(live_members):
            if name in ("coordinator", "monitor", "chief-scientist"):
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

    state["last_quota"] = latest_quota

    main_head = _git_process(cfg.repo_dir, "rev-parse", "main")
    current_budget_head = main_head.stdout.strip() if main_head.returncode == 0 else ""
    previous_budget_head = state.get("last_budget_head")
    if current_budget_head and (init_only or not previous_budget_head):
        state["last_budget_head"] = current_budget_head
    elif current_budget_head and current_budget_head != previous_budget_head:
        if not init_only:
            budget_result = _run_budget_check(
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

    # ------------------------------------------------------------------
    # 5. Evaluate W8 Pre-Emptive Quota Pause & Adaptive Active-Work Heartbeat
    # ------------------------------------------------------------------
    active_quota_pct: int | None = None
    if latest_quota:
        q_pct = int(latest_quota.get("pct", 100))
        q_resets = str(latest_quota.get("resets") or "")
        q_reset_dt = parse_iso_utc(q_resets)
        if q_reset_dt and q_reset_dt > now_dt:
            active_quota_pct = q_pct
            if q_pct <= cfg.quota_pause_pct:
                paused_info = state.get("quota_paused_reset")
                should_alert = (
                    paused_info is None
                    or paused_info.get("resets") != q_resets
                    or q_pct <= int(paused_info.get("pct", 100)) - 4
                )
                if should_alert:
                    wait_secs = max(60, int((q_reset_dt - now_dt).total_seconds()) + 180)
                    state["quota_paused_reset"] = {"resets": q_resets, "pct": q_pct}
                    res.quota_pause_triggered = True
                    res.alerts.insert(
                        0,
                        f"[W8_PAUSE] Gemini quota at {q_pct}% (src={latest_quota.get('source')}, resets {q_resets}, wait={wait_secs}s). Verify swarm models, post [quota-pause], STOP watcher, arm coordinator resume timer.",
                    )
        elif q_reset_dt and q_reset_dt <= now_dt:
            # Stale previous-window quota warning expired
            state["last_quota"] = None
            state["quota_paused_reset"] = None

    if not init_only and not res.quota_pause_triggered and not res.swarm_done:
        last_hb = float(state.get("last_heartbeat_ts", 0.0))
        if last_hb == 0.0:
            state["last_heartbeat_ts"] = now_ts
        elif state.get("active_since_hb"):
            elapsed_mins = (now_ts - last_hb) / 60.0
            unc_since_hb = int(state.get("window_uncached_since_hb", 0))
            weighted_since_hb = int(state.get("window_weighted_since_hb", 0))
            eff_mins = cfg.heartbeat_active_mins
            eff_weighted = cfg.heartbeat_weighted_tokens
            if active_quota_pct is not None:
                if active_quota_pct <= 25:
                    eff_mins = min(eff_mins, 5)
                    eff_weighted = min(eff_weighted, 800_000)
                elif active_quota_pct <= 40:
                    eff_mins = min(eff_mins, 10)
                    eff_weighted = min(eff_weighted, 1_500_000)
            if (
                elapsed_mins >= eff_mins
                or unc_since_hb >= cfg.heartbeat_uncached_tokens
                or weighted_since_hb >= eff_weighted
            ):
                state["last_heartbeat_ts"] = now_ts
                state["window_uncached_since_hb"] = 0
                state["window_weighted_since_hb"] = 0
                state["active_since_hb"] = False
                q_tag = f", last_q={active_quota_pct}%" if active_quota_pct is not None else ""
                res.alerts.append(
                    f"[W8_HEARTBEAT] Active work ({elapsed_mins:.0f}m/{eff_mins}m, +{unc_since_hb:,} unc, +{weighted_since_hb:,} wtok{q_tag}). Run swarm{{action:'models'}} and --record-quota."
                )

    # ------------------------------------------------------------------
    # 6. W3 / W4 Git Diff Audit (only when diff hash changes)
    # ------------------------------------------------------------------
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

    # ------------------------------------------------------------------
    # 7. W6 Runaway Process Check & W5 Swarm Stall Check
    # ------------------------------------------------------------------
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

    # W5: all non-monitor live members waiting/stopped, PS=none, not quota-paused, not done
    if not init_only and not res.swarm_done and not state.get("quota_paused_reset"):
        non_mon = {n: info for n, info in live_members.items() if n != "monitor"}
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

    res.alerts = [_action_suffix(alert) for alert in res.alerts]
    return res


def format_output(res: CheckResult, max_lines: int = 15) -> str:
    lines: list[str] = []
    if res.alerts:
        lines.extend(res.alerts[: max_lines - 1])
    else:
        lines.append("OK NO_ALERT")
    status_line = (
        f"STATUS head=#{res.board_head} deltas={res.deltas} "
        f"live={','.join(res.active_members)} ps={res.ps_summary}"
    )
    lines.append(status_line[:240])
    return "\n".join(lines[:max_lines])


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
    parser.add_argument("--quota-pause-pct", type=int, default=18, help="W8 pre-emptive pause percentage (default 18).")
    parser.add_argument("--heartbeat-active-mins", type=int, default=30, help="Base active minutes between quota heartbeats (tightens automatically <=40%% / <=25%%).")
    parser.add_argument("--monitor-ctx-warn", type=int, default=40000, help="W9_MONITOR_RESET context token ceiling for stateless monitor respawn.")
    parser.add_argument("--coordinator-ctx-warn", type=int, default=250000, help="W9 coordinator context ceiling.")
    parser.add_argument("--worker-pre-edit-ctx-warn", type=int, default=120000, help="W10 pre-first-edit context ceiling.")
    parser.add_argument("--worker-progress-ctx-warn", type=int, default=100000, help="W10 worker context between progress events.")
    parser.add_argument("--verifier-progress-ctx-warn", type=int, default=120000, help="W10 verifier context between posts.")
    parser.add_argument("--chief-progress-ctx-warn", type=int, default=180000, help="W10 Chief Scientist context between DR/doc progress.")
    parser.add_argument("--coordinator-progress-ctx-warn", type=int, default=150000, help="W10 coordinator context between orchestration events.")
    parser.add_argument("--reread-warn-count", type=int, default=5, help="W10_REREAD threshold per file and phase.")
    parser.add_argument("--phase-id", default="current", help="Phase key for W10_REREAD read counts.")
    parser.add_argument("--record-quota", type=int, help="Persist authoritative quota %% from swarm{action:'models'}.")
    parser.add_argument("--record-reset", help="Persist authoritative ISO-8601 reset timestamp with --record-quota.")
    parser.add_argument("--clear-pause", action="store_true", help="Clear quota-pause marker after resume.")
    args = parser.parse_args(argv)

    brain_dir = Path(args.brain_dir)
    swarm_id = args.swarm_id or discover_latest_swarm_id(brain_dir)
    if not swarm_id:
        print("ERROR: no active swarm members.json found under brain dir.", file=sys.stderr)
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
        heartbeat_active_mins=args.heartbeat_active_mins,
        monitor_ctx_warn=max(15000, int(args.monitor_ctx_warn)),
        coordinator_ctx_warn=max(1, int(args.coordinator_ctx_warn)),
        worker_pre_edit_ctx_warn=max(1, int(args.worker_pre_edit_ctx_warn)),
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
        state["active_since_hb"] = False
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
        state["last_heartbeat_ts"] = now_dt.timestamp()
        state["window_uncached_since_hb"] = 0
        state["window_weighted_since_hb"] = 0
        state["active_since_hb"] = False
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

    # Event-driven watch loop: delay >10s before first check so parallel run_command + swarm_wait
    # always backgrounds cleanly and delivers a reactive <SYSTEM_MESSAGE> wakeup on alert exit.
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
