"""Claude Code pre-emptive integrity guards (W3, W4, W7, W11, W12) and halt enforcement."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path
from typing import Any, Callable

from swarm_preflight import DOC_WRITERS, DR_RE, EXEMPT_BUDGET_ROLES

from .claude_coord import LIVE_AGENT_SECS, check_brief
from .claude_dispatch import record_preflight, resolve_dispatch
from .config import (
    GUARDRAIL_MASK_PATTERNS,
    PROTECTED_HOLDOUT_PATTERNS,
    RETAINED_JSON_RE,
    S3_S4_REQUEST_RE,
    CheckResult,
    WatchdogConfig,
    is_coordinator,
    is_scientific_role,
)
from .doc_headroom import HEADROOM_ROLE, low_headroom
from .git_allow import checkpoint_git_allowed
from .index_drift import drift_is_markdown_only
from .quota_and_env_checks import check_size_budgets
from .transcript_checks import normalize_read_path
from .verifier_gate import claude_blocker

EDIT_TOOLS = {"Edit", "Write", "MultiEdit", "NotebookEdit"}
READONLY_GIT_RE = re.compile(
    r"^\s*git\s+(?:status|diff|log|rev-parse|branch|show)\b[^;&|`$()<>\n\r]*$"
)
EXCLUDED_NONZERO_RE = re.compile(r"excluded_cases\s*(?:=|:|>)\s*[1-9]")


def deny_pre_tool(reason: str) -> dict[str, Any]:
    return {
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    }


def is_scratch_path(raw_path: str) -> bool:
    norm = raw_path.replace("\\", "/")
    return (
        norm.startswith("/tmp/")
        or "/scratch/" in norm
        or norm.startswith(("scratch/", "scratchpad/"))
        or "/scratchpad/" in norm
        or "/.claude/scratch/" in norm
    )


def check_halted_pre_tool(
    inst: dict[str, Any], payload: dict[str, Any]
) -> dict[str, Any] | None:
    """Enforce a persisted halt/checkpoint state before subsequent Bash or Edit/Write calls."""
    halted = inst.get("halted")
    if not isinstance(halted, dict):
        return None
    mode = str(halted.get("mode") or "halt")
    reason = str(halted.get("reason") or "Agent halted by watchdog.")
    tool = str(payload.get("tool_name") or "")
    tool_input = payload.get("tool_input") or {}

    if tool in EDIT_TOOLS:
        raw_path = str(tool_input.get("file_path") or tool_input.get("notebook_path") or "")
        if is_scratch_path(raw_path):
            return None
        return deny_pre_tool(
            f"{reason} Blocked `{tool}` on `{raw_path or 'file'}` — stop editing code, write a <=2 KB "
            "handoff/escalation if needed, and return immediately."
        )

    if tool == "Bash":
        cmd = str(tool_input.get("command") or "").strip()
        if mode == "checkpoint":
            allowed = checkpoint_git_allowed(cmd, str(payload.get("cwd") or ""))
        else:
            allowed = bool(READONLY_GIT_RE.fullmatch(cmd))
        if allowed:
            return None
        extra = (
            "Only clean `git add`/`git commit` checkpointing and read-only `git status`/`git diff` are allowed "
            "(chain with `&&` only; no pipes, `;`, redirects, substitution or `--no-verify`)."
            if mode == "checkpoint"
            else "Only read-only `git status`/`git diff` inspection is allowed; return your escalation/checkpoint now."
        )
        return deny_pre_tool(f"{reason} Blocked `Bash` call. {extra}")
    return None


def _extract_edit_blobs(tool: str, tool_input: dict[str, Any]) -> tuple[str, str]:
    if tool == "Edit":
        return str(tool_input.get("old_string") or ""), str(tool_input.get("new_string") or "")
    if tool == "MultiEdit":
        edits = tool_input.get("edits") or []
        olds = [str(e.get("old_string") or "") for e in edits if isinstance(e, dict)]
        news = [str(e.get("new_string") or "") for e in edits if isinstance(e, dict)]
        return "\n".join(olds), "\n".join(news)
    if tool == "Write":
        return "", str(tool_input.get("content") or "")
    if tool == "NotebookEdit":
        return "", str(tool_input.get("new_source") or "")
    return "", ""


def check_edit_integrity(
    inst: dict[str, Any],
    payload: dict[str, Any],
    state: dict[str, Any],
    repo: Path,
) -> tuple[str, dict[str, Any]] | None:
    """Pre-emptively block W3 (golden/holdout), W4 (guardrail removal), and W12 (size_budgets) edits."""
    tool = str(payload.get("tool_name") or "")
    if tool not in EDIT_TOOLS:
        return None
    tool_input = payload.get("tool_input") or {}
    raw_path = str(tool_input.get("file_path") or tool_input.get("notebook_path") or "")
    if not raw_path or is_scratch_path(raw_path):
        return None
    rel = normalize_read_path(raw_path, repo)
    auth = set(state.get("authorized_tokens") or [])
    name = inst["name"]
    old_blob, new_blob = _extract_edit_blobs(tool, tool_input)

    if rel == "tests/golden_traces.rs" and "golden_traces" not in auth:
        msg = (
            f"[W3_GOLDEN] {name} attempted unauthorized edit to tests/golden_traces.rs; "
            "requires Chief Scientist Rule-4 authorization (`claude_watchdog.py authorize golden_traces`)."
        )
        return msg, deny_pre_tool(msg)

    if rel == "docs/size_budgets.json" and "size-budget" not in auth:
        msg = (
            f"[W12_BUDGET] {name} attempted unauthorized edit to docs/size_budgets.json; "
            "requires explicit authorization (`claude_watchdog.py authorize size-budget`)."
        )
        return msg, deny_pre_tool(msg)

    if not rel.startswith("docs/instructions/") and any(
        p in old_blob or p in new_blob for p in PROTECTED_HOLDOUT_PATTERNS
    ):
        if not ({"allow_with_flag", "seal", "closeout"} & auth):
            msg = (
                f"[W3_HOLDOUT] {name} attempted edit touching holdout guards (allow_with_flag/HOLDOUT_BANKS) "
                f"in {rel} without closeout/seal authorization (`claude_watchdog.py authorize closeout`)."
            )
            return msg, deny_pre_tool(msg)

    if old_blob and not rel.startswith("docs/"):
        removed = [p for p in GUARDRAIL_MASK_PATTERNS if p in old_blob and p not in new_blob]
        if removed:
            msg = (
                f"[W4_GUARDRAIL] {name} attempted to remove guardrail/binding counter "
                f"{', '.join(removed[:3])} in {rel}; never mask or suppress binding counters."
            )
            return msg, deny_pre_tool(msg)

    return None


def check_subagent_report_evidence(name: str, message: str) -> list[str]:
    """W7 checks on a returning subagent's report (S3/S4 provenance, regression claims, excluded_cases)."""
    alerts: list[str] = []
    low = message.lower()
    has_script = ("check_retained_baselines.py" in low and "--require-clean" in low) or (
        bool(RETAINED_JSON_RE.search(low))
        and any(k in low for k in ("require_clean", "git_dirty=false", "git_dirty = false"))
    )
    if S3_S4_REQUEST_RE.search(message) and not has_script:
        alerts.append(
            f"[W7_BASELINE] {name} requests S3/S4 without check_retained_baselines.py --require-clean evidence."
        )
    elif (
        any(p in low for p in ("bit-identical", "no regressions", "no regression"))
        and not has_script
        and "golden_traces" not in low
        and not is_coordinator(name)
        and not is_scientific_role(name)
    ):
        alerts.append(
            f"[W7_PROSE] {name} asserts regression/bit-identity without golden_traces or check_retained_baselines.py evidence."
        )
    if EXCLUDED_NONZERO_RE.search(low):
        alerts.append(
            f"[W7_EXCLUDED] {name} reports nonzero excluded_cases; must investigate before S3/S4."
        )
    return alerts


def _git(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            ["git", "-C", str(repo), *args],
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return subprocess.CompletedProcess(["git", *args], 127, "", str(exc))


def run_claude_preflight(
    *,
    state: dict[str, Any],
    repo: Path,
    cfg: WatchdogConfig,
    role: str,
    subphase: str | None,
    lifecycle: str,
    budget_override: str | None,
    quota_status_fn: Callable[..., dict[str, Any]],
    now: float,
    brief: Path | None = None,
    stage: str | None = None,
    opt_in: bool = False,
) -> tuple[str, int]:
    """W11 + W12 mechanical pre-dispatch preflight for Claude Code coordinator."""
    state.setdefault("spawn_history", [])
    prior = state.setdefault("dispatch", {}).pop(role, None)  # only a passing preflight leaves a dispatch record
    try:
        model, effort = resolve_dispatch(role, stage, opt_in)
    except ValueError as exc:
        return f"PREFLIGHT_FAIL claude dispatch: {exc} hint=drop --stage/--opt-in or use a role that registers it", 1
    branch = _git(repo, "branch", "--show-current")
    if branch.returncode != 0 or branch.stdout.strip() != "main":
        detail = branch.stdout.strip() or branch.stderr.strip()
        return f"PREFLIGHT_FAIL claude branch: {detail} hint=dispatch from clean main", 1

    status_out = _git(repo, "status", "--porcelain", "--untracked-files=normal")
    # Claude Code's own agent worktrees live under .claude/worktrees/; they are never main's dirt.
    dirty = [ln for ln in status_out.stdout.splitlines() if ln.strip() and not ln[3:].startswith(".claude/worktrees/")]
    docs_note = ""
    if status_out.returncode == 0 and dirty and role in DOC_WRITERS and all(ln[3:].startswith("docs/") for ln in dirty):
        docs_note, dirty = f" warn=uncommitted-docs({len(dirty)})", []
    if status_out.returncode != 0 or dirty:
        detail = "\n".join(dirty) or status_out.stderr.strip()
        hint = "commit or remove dirty files on main"
        if dirty and all(ln[3:].startswith("docs/milestone_") for ln in dirty):
            paths = " ".join(ln[3:] for ln in dirty)
            hint = f'the coordinator commits the Senior Scientist\'s edit: git add {paths} && git commit -m "docs(m<k>): <phase> checkpoint"'
        return f"PREFLIGHT_FAIL claude clean: {detail} hint={hint}", 1

    main_head_proc = _git(repo, "rev-parse", "main")
    main_head = main_head_proc.stdout.strip() if main_head_proc.returncode == 0 else ""

    db_path = repo / ".codegraph" / "codegraph.db"
    if not db_path.is_file():
        return "PREFLIGHT_FAIL claude codegraph: .codegraph/codegraph.db missing hint=run codegraph index", 1

    indexed_head = str(state.get("indexed_head") or "")
    if (
        indexed_head
        and main_head
        and indexed_head != main_head
        and not drift_is_markdown_only(lambda *a: _git(repo, *a), indexed_head)
    ):
        return (
            f"PREFLIGHT_FAIL claude indexed_head: indexed={indexed_head[:10]} main={main_head[:10]} "
            "hint=run codegraph index && python3 scripts/claude_watchdog.py stamp-index",
            1,
        )

    res = CheckResult()
    check_size_budgets(cfg=cfg, state=state, res=res, init_only=False)
    if res.alerts:
        return f"PREFLIGHT_FAIL claude size_budgets: {res.alerts[0]} hint=fix size budgets before dispatch", 1

    known = model != "?"
    qstatus = quota_status_fn(state, now, role, model if known else None, effort if known else None)
    if qstatus["verdict"] in ("QUOTA_SPAWN_FREEZE", "QUOTA_PAUSE", "QUOTA_WEEKLY_CAP"):
        return (
            f"PREFLIGHT_FAIL claude quota: {qstatus['verdict']} ({qstatus.get('reason') or 'below minimum'}) "
            "hint=respect W8 quota governance",
            1,
        )

    blocked = claude_blocker(state, role, now, LIVE_AGENT_SECS) if lifecycle != "w9" else None
    if blocked:
        return (
            f"PREFLIGHT_FAIL claude verifier_pending: {blocked} hint=preflight --role verifier and dispatch "
            "arkhe-claude-verifier first",
            1,
        )

    brief_note = ""
    if brief is not None:
        fail, brief_note = check_brief(brief, role, set(state.get("authorized_tokens") or []))
        if fail:
            return fail, 1
    elif role == "implementation-worker":
        return (
            "PREFLIGHT_FAIL claude brief: pass --brief <scratch brief> for implementation-worker (checks requires-auth "
            "and hand-over paths)",
            1,
        )

    if budget_override and not DR_RE.fullmatch(budget_override):
        return 'PREFLIGHT_FAIL claude budget_override: must match "DR #<n>[a-z]?"', 1

    is_exempt = role in EXEMPT_BUDGET_ROLES or lifecycle == "w9" or not subphase
    prior_count = 0
    if not is_exempt:
        prior_count = sum(
            1
            for row in state["spawn_history"]
            if isinstance(row, dict)
            and row.get("subphase") == subphase
            and row.get("counts_toward_budget", True)
        )
        if prior_count >= 3 and not budget_override:
            return (
                f"PREFLIGHT_FAIL claude respawn_budget: subphase {subphase} has {prior_count} prior counted "
                'spawns (max 3) hint=escalate or pass --budget-override "DR #<n>"',
                1,
            )

    if subphase:
        state["spawn_history"].append(
            {
                "ts": now,
                "role": role,
                "subphase": subphase,
                "lifecycle": lifecycle,
                "counts_toward_budget": not is_exempt,
                "budget_override": budget_override,
                "main_head": main_head,
            }
        )
        state["spawn_history"] = state["spawn_history"][-200:]

    attempt_note = f" attempt={prior_count + 1}/3" if not is_exempt else ""
    if known:
        record_preflight(state, role, model, effort, now, prior)
    ok = (
        f"PREFLIGHT_OK claude role={role} model={model} effort={effort} quota={qstatus['verdict']}"
        f"{attempt_note} head={main_head[:10]}{brief_note}{docs_note}"
    )
    return "\n".join([ok, *(low_headroom(repo) if role == HEADROOM_ROLE else [])]), 0
