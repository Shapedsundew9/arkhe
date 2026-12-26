"""Watchdog configuration, role classifiers, patterns, and state initialization."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import agent_roles
from swarm_common import (
    DEFAULT_BRAIN_DIR as DEFAULT_BRAIN_DIR_PATH,
    DEFAULT_REPO_DIR as DEFAULT_REPO_DIR_PATH,
    watchdog_state_path,
)

DEFAULT_BRAIN_DIR = str(DEFAULT_BRAIN_DIR_PATH)
DEFAULT_REPO_DIR = str(DEFAULT_REPO_DIR_PATH)


def _antigravity_max_ctx(role: str) -> int:
    return int(agent_roles.session_bounds(agent_roles.resolve_model(role), "antigravity", role=role)["max_ctx"])


SENIOR_CTX_MAX = _antigravity_max_ctx("senior-scientist")
COORDINATOR_CTX_MAX = _antigravity_max_ctx("coordinator")

QUOTA_RE = re.compile(
    r"\[quota\]\s+model\s+(?P<model>\S+)\s+is low on quota\s+"
    r"\((?P<pct>\d+)%\s+remaining,\s+resets at\s+(?P<resets>[^)\s]+)\)",
    re.IGNORECASE,
)
QUOTA_POOL_PREFIX = agent_roles.quota_pool_prefix("antigravity") or ""
ACTIVE_QUOTA_MODEL_PREFIXES = agent_roles.active_quota_model_prefixes("antigravity")


def is_active_quota_model(model: str) -> bool:
    """Return True iff ``model`` belongs to an active swarm tier family (excludes unrelated pools like argon)."""
    low = model.lower()
    if ACTIVE_QUOTA_MODEL_PREFIXES:
        return any(low == p or low.startswith(p + "-") for p in ACTIVE_QUOTA_MODEL_PREFIXES)
    return bool(QUOTA_POOL_PREFIX) and low.startswith(QUOTA_POOL_PREFIX.lower())
MODELS_QUOTA_ENTRY_RE = re.compile(
    r'"(?P<model>'
    + re.escape(QUOTA_POOL_PREFIX)
    + r'[^"]+)"\s*:\s*\{[^{}]*"quota_remaining"\s*:\s*"(?P<pct>\d+)%"[^{}]*"quota_resets"\s*:\s*"(?P<resets>[^"]+)"',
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
# A shell command that reads a file; shared by the live detectors and ``swarm_audit/metrics.py``.
SHELL_READ_RE = re.compile(r"\s*(?:sed -n|cat |head |tail |grep |rg )")
CODEGRAPH_CMD_RE = re.compile(
    r"\bcodegraph\s+(?:explore|node|query|callers|callees|impact|context|files|implementations|affected)\b"
)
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
# Longer prefixes must precede shorter overlapping prefixes (e.g. W10_PROGRESS_WARN before W10_PROGRESS).
ACTION_BY_PREFIX = {
    "W10_PROGRESS_WARN": "WARN_ONLY",
    "W10_COORD_READ": "WARN_ONLY",
    "W10_WORKER_GATE": "WARN_ONLY",
    "W1_BRIEF_SIZE": "WARN_ONLY",
    "W10_NO_CODEGRAPH": "WARN_ONLY",
    "W10_CHIEF_": "WARN_CHIEF",
    "W10_PROGRESS": "HALT_WORKER",
    "W2_": "HALT_WORKER",
    "W11_SWARM_ID": "NOTIFY_COORDINATOR",
    "W11_PREFLIGHT": "KILL_WORKER",
    "W1_MODEL": "KILL_WORKER",
    "W8_WEEKLY_CAP": "PAUSE_SWARM",
    "W8_PAUSE": "PAUSE_SWARM",
    "W8_429": "PAUSE_SWARM",
    "W8_CARBON_FREEZE": "NOTIFY_COORDINATOR",
    "W8_OPUS_FREEZE": "PAUSE_SWARM",
    "W12_BUDGET": "NOTIFY_COORDINATOR",
    "W9_LONG_CMD": "WARN_ONLY",
    "W9_CACHE_MISS": "WARN_ONLY",
    "W9_EOQ": "WARN_ONLY",
    "W9_": "NOTIFY_COORDINATOR",
    "W10_REREAD": "WARN_ONLY",
    "W1_SIZE": "WARN_ONLY",
    "W1_MENTION": "NOTIFY_COORDINATOR",
    "W1_WAKE": "NOTIFY_COORDINATOR",
    "W3_BASH_EDIT": "HALT_WORKER",
    "W3_": "NOTIFY_COORDINATOR",
    "W4_": "NOTIFY_COORDINATOR",
    "W5_": "NOTIFY_COORDINATOR",
    "W6_": "NOTIFY_COORDINATOR",
    "W7_": "NOTIFY_COORDINATOR",
    "W8_HEARTBEAT": "NOTIFY_COORDINATOR",
    "SWARM_DONE": "WARN_ONLY",
}
WORKTREE_PREFIX_RE = re.compile(r"^(?:.*?/)?\.claude/worktrees/[^/]+/|^.*?/worktrees/[^/]+/[^/]+/")
REREAD_EXEMPT_PREFIXES = ("docs/instructions/", ".agents/skills/")
READONLY_WORKER_RE = re.compile(r"^(?:investigator|diag[-_]|.*[-_]diag(?:[-_]|$))", re.IGNORECASE)


def is_monitor(name: str) -> bool:
    return agent_roles.role_for_member(name) == "watchdog"


def is_coordinator(name: str) -> bool:
    return agent_roles.role_for_member(name) == "coordinator"


def is_senior_scientist(name: str) -> bool:
    return agent_roles.role_for_member(name) == "senior-scientist"


def is_chief_scientist(name: str) -> bool:
    return agent_roles.role_for_member(name) == "chief-scientist"


def is_verifier(name: str) -> bool:
    return agent_roles.role_for_member(name) == "verifier"


def is_scientific_role(name: str) -> bool:
    return is_senior_scientist(name) or is_chief_scientist(name)


def is_readonly_worker(name: str) -> bool:
    return is_verifier(name) or bool(READONLY_WORKER_RE.search(name))


def is_implementation_worker(name: str) -> bool:
    return agent_roles.role_for_member(name) == "implementation-worker" and not is_readonly_worker(name)


def model_quota_weight(model: str) -> float:
    """Calibrated relative quota-pool burn multiplier vs helium from agent_roles.json."""
    base = agent_roles.quota_pts_per_mwtok("gemini-helium-medium")
    return agent_roles.quota_pts_per_mwtok(model) / (base if base > 0 else 4.9)


def estimate_quota_pts(unc: int, cr: int, out: int, model: str) -> float:
    """Estimated 5h quota percentage points burned by one LLM call."""
    w = agent_roles.token_weights("antigravity")
    wtok = float(unc) + w["cache_read"] * float(cr) + w["output"] * float(out)
    return (wtok / 1_000_000.0) * agent_roles.quota_pts_per_mwtok(model)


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
    quota_pause_pct: int = 22
    carbon_freeze_pct: int = 30
    weekly_cap_reset_hours: float = 6.0
    weekly_cap_window_ratio: float = agent_roles.weekly_window_ratio("antigravity")
    heartbeat_active_mins: int = 30
    heartbeat_est_pts: float = 8.0
    heartbeat_uncached_tokens: int = 2_500_000
    heartbeat_weighted_tokens: int = 2_500_000
    worker_ctx_warn: int = 300_000
    long_cmd_ctx_gate: int = 80_000
    slow_cmd_runtime_secs: float = 180.0
    amber_cmd_ctx_gate: int = 150_000
    amber_cmd_runtime_secs: float = 120.0
    parallel_min_quota_pct: int = 35
    cache_miss_ctx_min: int = 80_000
    cache_miss_retention_ratio: float = 0.30
    diag_ctx_warn: int = 150_000
    verifier_ctx_warn: int = 150_000
    senior_ctx_warn: int = SENIOR_CTX_MAX
    chief_ctx_warn: int = 150_000
    chief_ctx_hard: int = 220_000
    chief_max_calls_per_wake: int = 10
    chief_max_src_reads_per_session: int = 12
    monitor_ctx_warn: int = 40_000
    coordinator_ctx_warn: int = COORDINATOR_CTX_MAX
    worker_pre_edit_ctx_warn: int = 120_000
    worker_pre_edit_ctx_halt: int = 180_000
    worker_progress_ctx_warn: int = 100_000
    verifier_progress_ctx_warn: int = 120_000
    senior_progress_ctx_warn: int = 150_000
    chief_progress_ctx_warn: int = 150_000
    coordinator_progress_ctx_warn: int = 150_000
    reread_warn_count: int = 5
    worker_no_cg_src_reads_warn: int = 15
    w2_same_sig_token_unc: int = 45_000
    w2_same_sig_token_out: int = 15_000
    w2_thrash_fails: int = 4
    w2_thrash_token_unc: int = 45_000
    carbon_cold_wake_unc: int = 100_000
    phase_id: str = "current"
    max_compactions: int = 1
    w6_short_secs: int = 1800
    w6_long_secs: int = 3600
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
    state.setdefault("last_quota_ts", 0.0)
    state.setdefault("est_pts_spent_since_quota", 0.0)
    state.setdefault("est_quota_pct", None)
    state.setdefault("last_heartbeat_ts", 0.0)
    state.setdefault("window_uncached_since_hb", 0)
    state.setdefault("window_weighted_since_hb", 0)
    state.setdefault("est_pts_spent_since_hb", 0.0)
    state.setdefault("active_since_hb", False)
    state.setdefault("carbon_cold_burst", False)
    state.setdefault("quota_paused_reset", None)
    state.setdefault("chief_wake_calls", {})
    state.setdefault("chief_src_reads", {})
    state.setdefault("authorized_tokens", [])
    state.setdefault("hygiene_last_seq", 0)
    state.setdefault("size_last_seq", 0)
    state.setdefault("ctx_at_progress", {})
    state.setdefault("progress_seen", {})
    state.setdefault("last_progress_event", {})
    state.setdefault("agent_peak_ctx", {})
    state.setdefault("agent_cum_tokens", {})
    state.setdefault("read_counts_by_phase", {})
    state.setdefault("read_counts_by_agent", {})
    state.setdefault("read_slices_by_agent", {})
    state.setdefault("worker_io_seen", {})
    state.setdefault("agent_last_turn", {})
    state.setdefault("slow_cmd_keys", {})
    state.setdefault("agent_cg_calls", {})
    state.setdefault("agent_src_reads", {})
    state.setdefault("last_budget_head", None)
    return state


def action_suffix(alert: str) -> str:
    match = re.match(r"\[([A-Z0-9_]+)\]", alert)
    tag = match.group(1) if match else ""
    action = next(
        (value for prefix, value in ACTION_BY_PREFIX.items() if tag == prefix or tag.startswith(prefix)),
        "NOTIFY_COORDINATOR",
    )
    if " ACTION=" in alert:
        return alert
    return f"{alert} ACTION={action}"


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
