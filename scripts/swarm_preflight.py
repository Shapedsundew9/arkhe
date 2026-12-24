#!/usr/bin/env python3
"""Mechanical two-stage preflight for Arkhe swarm workers."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

import agent_roles
import prune_build_artifacts
from seed_worktree_codegraph import seed_worktree_codegraph
from swarm_common import (
    DEFAULT_BRAIN_DIR,
    DEFAULT_REPO_DIR,
    discover_latest_swarm_id,
    load_json_file,
    resolve_swarm_id,
    save_json_atomic,
    swarm_state_dir,
    watchdog_state_path,
)
from watchdog import verifier_gate
from watchdog.claude_coord import HOLDOUT_AUTH, parse_requires_auth
from watchdog.config import PROTECTED_HOLDOUT_PATTERNS
from watchdog.doc_headroom import HEADROOM_ROLE, low_headroom
from watchdog.index_drift import drift_is_markdown_only


Runner = Callable[[list[str], Path], subprocess.CompletedProcess[str]]
DR_RE = re.compile(r"^DR #\d+[a-z]?$")
MENTION_RE = re.compile(r"(?<![A-Za-z0-9_.-])@([a-z0-9][a-z0-9_-]{0,23})\b")
CROSS_WORKTREE_RE = re.compile(r"\.claude/worktrees/|/worktrees/")
# Scientists read and write docs/ on main itself; workers and verifiers need a clean tree.
DOC_WRITERS = ("senior-scientist", "chief-scientist")
EXEMPT_BUDGET_ROLES = {"senior-scientist", "chief-scientist", "watchdog", "verifier"}
WEEKLY_CAP_RESET_HOURS = 6.0
DEFAULT_MIN_QUOTA_PCT = 25


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)
    except OSError as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def _git(root: Path, *args: str, runner: Runner) -> subprocess.CompletedProcess[str]:
    return runner(["git", *args], root)


def _result_path(directory: Path, stage: str, name: str) -> Path:
    return directory / "preflight" / f"{stage}_{name}.json"


def _record(path: Path, record: dict[str, object]) -> None:
    save_json_atomic(path, record)


def _fail(
    *,
    stage: str,
    name: str,
    check: str,
    detail: str,
    hint: str,
    record_path: Path,
    record: dict[str, object],
) -> int:
    record.update({"result": "FAIL", "failed_check": check, "detail": detail})
    _record(record_path, record)
    print(f"PREFLIGHT_FAIL {stage} {name} {check}: {detail} hint={hint}")
    return 1


def _probe_codegraph(runner: Runner, cwd: Path, repo_path: Path) -> tuple[bool, str]:
    result = runner(
        ["codegraph", "explore", "-p", str(repo_path), "--max-files", "1", "Circuit"],
        cwd,
    )
    output = f"{result.stdout}\n{result.stderr}".strip()
    if result.returncode:
        return False, f"exit={result.returncode} {output}"
    if "src/substrate/circuit.rs" not in output:
        return False, "probe output omitted src/substrate/circuit.rs"
    return True, "ok"


def _spawn_model_check(name: str, model: str, *, stage: str | None = None) -> tuple[bool, str]:
    return agent_roles.check_model(name, model, harness="antigravity", strict=True, stage=stage)


def _find_midbody_mentions(text: str) -> list[str]:
    """Return any @token outside line-1 leading address prefix."""
    lines = text.splitlines()
    if not lines:
        return []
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
        tok = match.group(0)
        if tok not in found:
            found.append(tok)
    return found


def _parse_iso_utc(raw: str | None) -> datetime | None:
    if not raw:
        return None
    try:
        return datetime.fromisoformat(raw.strip().replace("Z", "+00:00"))
    except ValueError:
        return None


def _row_counts_toward_budget(row: dict[str, Any]) -> bool:
    if row.get("result") != "OK":
        return False
    if row.get("counts_toward_budget") is False:
        return False
    if row.get("lifecycle") == "w9":
        return False
    row_name = str(row.get("name") or "")
    if row_name and agent_roles.role_for_member(row_name) in EXEMPT_BUDGET_ROLES:
        return False
    return True


def startup_preflight(*, root: Path, repo_path: Path, runner: Runner) -> int:
    """Verify repository cleanliness, CodeGraph health, and git worktree support at swarm startup."""
    branch = _git(root, "branch", "--show-current", runner=runner)
    if branch.returncode != 0 or branch.stdout.strip() != "main":
        print(f"PREFLIGHT_FAIL startup repo branch: {branch.stdout.strip() or branch.stderr.strip()} hint=run startup from main")
        return 1
    status = _git(root, "status", "--porcelain", "--untracked-files=normal", runner=runner)
    if status.returncode != 0 or status.stdout.strip():
        print(f"PREFLIGHT_FAIL startup repo clean: {status.stdout.strip() or status.stderr.strip()} hint=commit or stash dirty files")
        return 1
    wt = _git(root, "worktree", "list", "--porcelain", runner=runner)
    if wt.returncode != 0 or not wt.stdout.strip():
        print(f"PREFLIGHT_FAIL startup repo worktree: {wt.stderr.strip() or 'git worktree list failed'} hint=ensure git repo supports linked worktrees")
        return 1
    probe_ok, probe_detail = _probe_codegraph(runner, root, repo_path)
    if not probe_ok:
        print(f"PREFLIGHT_FAIL startup repo codegraph: {probe_detail} hint=run codegraph index /workspaces/arkhe")
        return 1
    for line in prune_build_artifacts.summary(prune_build_artifacts.prune(root)):
        print(line)  # best effort: PRUNE_WARN never fails the preflight
    print(f"PREFLIGHT_OK startup repo={root} worktree_support=ok")
    return 0


READONLY_WORKER_RE = re.compile(r"^(?:investigator|diag[-_]|.*[-_]diag(?:[-_]|$))", re.IGNORECASE)
INHERIT_ROLES = {"verifier", "watchdog", "senior-scientist", "chief-scientist"}


def _default_workspace(name: str, explicit: str | None = None) -> str:
    if explicit:
        return explicit
    if agent_roles.role_for_member(name) in INHERIT_ROLES or READONLY_WORKER_RE.search(name):
        return "inherit"
    return "share"


def spawn_preflight(
    *,
    name: str,
    subphase: str,
    model: str,
    brief: Path,
    root: Path,
    state_dir: Path,
    watchdog_file: Path,
    repo_path: Path,
    runner: Runner,
    budget_override: str | None = None,
    workspace: str | None = None,
    lifecycle: str | None = None,
    stage: str | None = None,
    min_quota_pct: int = DEFAULT_MIN_QUOTA_PCT,
    now: datetime | None = None,
    swarm_dir: Path | None = None,
) -> int:
    now = now or datetime.now(timezone.utc)
    role_name = agent_roles.role_for_member(name)
    resolved_workspace = _default_workspace(name, workspace)
    is_exempt_spawn = (role_name in EXEMPT_BUDGET_ROLES) or (lifecycle == "w9")
    record_path = _result_path(state_dir, "spawn", name)
    record: dict[str, object] = {
        "name": name,
        "role": role_name,
        "main_head": None,
        "subphase": subphase,
        "model": model,
        "workspace": resolved_workspace,
        "lifecycle": lifecycle or "initial",
        "counts_toward_budget": not is_exempt_spawn,
        "ts": now.isoformat().replace("+00:00", "Z"),
    }
    if role_name == "senior-scientist" and not (
        subphase.lower().startswith("senior") or subphase.lower().startswith("l1")
    ):
        return _fail(
            stage="spawn",
            name=name,
            check="subphase",
            detail=f"senior-scientist must use a senior-* or l1-* subphase (got {subphase}), not an implementation subphase",
            hint="use --subphase senior-<phase> so senior-scientist does not share an implementation subphase",
            record_path=record_path,
            record=record,
        )
    history_path = state_dir / "preflight" / "spawn_history.json"
    history = load_json_file(history_path, [])
    if not isinstance(history, list):
        return _fail(
            stage="spawn",
            name=name,
            check="records",
            detail="spawn history must be a JSON array",
            hint="repair preflight state before spawning",
            record_path=record_path,
            record=record,
        )
    prior = [
        row
        for row in history
        if isinstance(row, dict)
        and row.get("subphase") == subphase
        and _row_counts_toward_budget(row)
    ]
    legacy: list[Path] = []
    for path in (state_dir / "preflight").glob("spawn_*.json"):
        if path.name == "spawn_history.json":
            continue
        saved = load_json_file(path, {})
        if not isinstance(saved, dict):
            continue
        if (
            saved.get("subphase") == subphase
            and _row_counts_toward_budget(saved)
            and not any(row.get("name") == saved.get("name") for row in prior)
        ):
            legacy.append(path)
    spawn_count = len(prior) + len(legacy)
    if (
        not is_exempt_spawn
        and spawn_count >= 3
        and not (budget_override and DR_RE.fullmatch(budget_override))
    ):
        record["attempt"] = spawn_count + 1
        history.append(record.copy())
        save_json_atomic(history_path, history)
        return _fail(
            stage="spawn",
            name=name,
            check="respawn_budget",
            detail=f"subphase {subphase} has {spawn_count} prior counted spawn attempts (maximum 3)",
            hint='escalate and park the subphase, or supply --budget-override "DR #<n>"',
            record_path=record_path,
            record=record,
        )
    if budget_override and not DR_RE.fullmatch(budget_override):
        return _fail(
            stage="spawn",
            name=name,
            check="budget_override",
            detail="override must be a DR #<number>[letter] reference",
            hint='use --budget-override "DR #<n>"',
            record_path=record_path,
            record=record,
        )

    checks: list[tuple[str, bool, str, str]] = []
    probe_ok, probe_detail = _probe_codegraph(runner, root, repo_path)
    checks.append(("codegraph", probe_ok, probe_detail, "install/index CodeGraph and retry only after it works"))

    branch = _git(root, "branch", "--show-current", runner=runner)
    checks.append(
        (
            "branch",
            branch.returncode == 0 and branch.stdout.strip() == "main",
            branch.stdout.strip() or branch.stderr.strip(),
            "run preflight from the main worktree",
        )
    )
    main_head = _git(root, "rev-parse", "main", runner=runner)
    record["main_head"] = main_head.stdout.strip() if main_head.returncode == 0 else None
    indexed_path = state_dir / "indexed_head"
    try:
        indexed_head = indexed_path.read_text(encoding="utf-8").strip()
    except OSError as exc:
        indexed_head = ""
        indexed_detail = f"cannot read {indexed_path}: {exc}"
    else:
        indexed_detail = f"indexed_head={indexed_head}; main={main_head.stdout.strip()}"
    checks.append(
        (
            "indexed_head",
            main_head.returncode == 0
            and (
                indexed_head == main_head.stdout.strip()
                or drift_is_markdown_only(lambda *a: _git(root, *a, runner=runner), indexed_head)
            ),
            indexed_detail,
            "run swarm_merge.py --reindex-only after refreshing CodeGraph",
        )
    )

    status = _git(root, "status", "--porcelain", "--untracked-files=normal", runner=runner)
    dirty = [ln for ln in status.stdout.splitlines() if ln.strip()]
    if role_name in DOC_WRITERS:
        dirty = [ln for ln in dirty if not ln[3:].startswith("docs/")]
    checks.append(
        (
            "clean",
            status.returncode == 0 and not dirty,
            status.stdout.strip() or status.stderr.strip() or "clean",
            "commit or remove main-worktree changes",
        )
    )

    cargo = runner(["cargo", "--version"], root)
    checks.append(("cargo", cargo.returncode == 0, cargo.stdout.strip() or cargo.stderr.strip(), "install or repair the Rust toolchain"))

    quota = load_json_file(watchdog_file, {})
    if not isinstance(quota, dict):
        quota = {}
    last_quota = quota.get("last_quota")
    try:
        quota_pct = int(last_quota["pct"]) if isinstance(last_quota, dict) else -1
    except (TypeError, ValueError):
        quota_pct = -1
    est_raw = quota.get("est_quota_pct")
    if isinstance(est_raw, (int, float)) and not isinstance(est_raw, bool) and quota_pct >= 0:
        eff_quota = min(float(quota_pct), float(est_raw))
    else:
        eff_quota = float(quota_pct)
    resets_raw = str(last_quota.get("resets") or "") if isinstance(last_quota, dict) else ""
    reset_dt = _parse_iso_utc(resets_raw)
    weekly_cap_pct = min(22.0, float(min_quota_pct))
    weekly_cap = bool(
        reset_dt
        and (reset_dt - now).total_seconds() > (WEEKLY_CAP_RESET_HOURS * 3600.0)
        and eff_quota <= weekly_cap_pct
    )
    paused_reset = quota.get("quota_paused_reset")
    is_chief = role_name == "chief-scientist"
    if is_chief and min_quota_pct == DEFAULT_MIN_QUOTA_PCT:
        projected_pts = agent_roles.projected_session_pts(model, "antigravity")
        effective_min_quota = max(30, 22 + projected_pts)
        quota_ok = (eff_quota >= float(effective_min_quota)) and paused_reset is None and not weekly_cap
    else:
        effective_min_quota = min_quota_pct
        threshold_ok = (eff_quota > float(effective_min_quota)) if effective_min_quota == DEFAULT_MIN_QUOTA_PCT else (eff_quota >= float(effective_min_quota))
        quota_ok = threshold_ok and paused_reset is None and not weekly_cap
    checks.append(
        (
            "quota",
            quota_ok,
            f"last_quota.pct={quota_pct}; est_quota={eff_quota:.1f}; min_pct={effective_min_quota}; weekly_cap={weekly_cap}; quota_paused_reset={paused_reset}",
            (
                f"weekly quota cap active until {resets_raw}; park swarm and notify user"
                if weekly_cap
                else f"refresh quota state; do not spawn {'chief-scientist ' if is_chief else ''}below projected quota gate ({effective_min_quota}%)"
            ),
        )
    )

    pending_path = state_dir / "verifier_pending.json"
    if role_name in verifier_gate.GATED_ROLES and lifecycle != "w9":
        blocked = verifier_gate.antigravity_blocker(pending_path, swarm_dir)
        if blocked:
            checks.append(
                (
                    "verifier_pending",
                    False,
                    blocked,
                    "run spawn preflight and dispatch verifier before spawning implementation-worker or senior-scientist",
                )
            )

    model_ok, model_detail = _spawn_model_check(name, model, stage=stage)
    checks.append(("model", model_ok, model_detail, "use the model assigned to this role"))
    brief_mentions: list[str] = []
    brief_text = ""
    brief_note = ""
    authorized_tokens = {
        str(t).strip().lower()
        for t in (quota.get("authorized_tokens") or [])
        if str(t).strip()
    } if isinstance(quota.get("authorized_tokens"), list) else set()
    try:
        brief_size = brief.stat().st_size
        brief_ok = brief.is_file() and brief_size <= 16 * 1024
        brief_detail = f"bytes={brief_size}"
        if brief_ok:
            brief_text = brief.read_text(encoding="utf-8", errors="replace")
            brief_mentions = _find_midbody_mentions(brief_text)
    except OSError as exc:
        brief_ok = False
        brief_detail = str(exc)
    checks.append(("brief", brief_ok, brief_detail, "provide an existing brief no larger than 16 KB"))
    checks.append(
        (
            "brief_mentions",
            not brief_mentions,
            f"mid-body @tokens found: {', '.join(brief_mentions)}" if brief_mentions else "clean",
            "remove @ tokens outside line 1 of the brief; use plain role names",
        )
    )
    if brief_ok:
        cross_wt = CROSS_WORKTREE_RE.search(brief_text)
        checks.append(
            (
                "brief_handover",
                not cross_wt,
                f"brief names cross-worktree path ({cross_wt.group(0)})" if cross_wt else "clean",
                "hand over WIP as a scratch patch or committed branch instead of a worktree path",
            )
        )
        if role_name == "implementation-worker":
            declared = parse_requires_auth(brief_text)
            if declared is None:
                checks.append(
                    (
                        "brief_auth",
                        False,
                        "brief has no `requires-auth:` line",
                        "declare `requires-auth: none` or authorized tokens (closeout, golden_traces, size-budget)",
                    )
                )
            else:
                missing = sorted(
                    t
                    for t in declared
                    if t not in authorized_tokens and not (t in HOLDOUT_AUTH and (HOLDOUT_AUTH & authorized_tokens))
                )
                checks.append(
                    (
                        "brief_auth",
                        not missing,
                        (
                            f"brief requires {','.join(missing)} but authorized={','.join(sorted(authorized_tokens)) or 'none'}"
                            if missing
                            else f"auth={','.join(sorted(declared)) or 'none'}"
                        ),
                        "obtain Chief Scientist ruling and record authorized_tokens before dispatch",
                    )
                )
                if not missing and not (declared & HOLDOUT_AUTH) and any(p in brief_text for p in PROTECTED_HOLDOUT_PATTERNS):
                    brief_note = " warn=brief-names-holdout-guards-without-requires-auth"

    if budget_override:
        record["budget_override"] = budget_override
    record["attempt"] = spawn_count + 1
    for check_name, passed, detail, hint in checks:
        if not passed:
            history.append({**record, "result": "FAIL", "failed_check": check_name})
            save_json_atomic(history_path, history)
            return _fail(
                stage="spawn",
                name=name,
                check=check_name,
                detail=detail or "check failed",
                hint=hint,
                record_path=record_path,
                record=record,
            )
    if role_name == "verifier" and pending_path.is_file():
        verifier_gate.mark_member_dispatched(pending_path, name, swarm_dir)
    record["result"] = "OK"
    record["budget_override"] = budget_override
    _record(record_path, record)
    history.append(record.copy())
    save_json_atomic(history_path, history)
    print(f"PREFLIGHT_OK spawn {name}{brief_note}")
    if role_name == HEADROOM_ROLE:
        for line in low_headroom(root):
            print(line)
    return 0


def worker_preflight(
    *,
    name: str,
    cwd: Path,
    state_dir: Path,
    repo_path: Path,
    runner: Runner,
    workspace: str | None = None,
    now: datetime | None = None,
) -> int:
    now = now or datetime.now(timezone.utc)
    record_path = _result_path(state_dir, "worker", name)
    record: dict[str, object] = {"name": name, "ts": now.isoformat().replace("+00:00", "Z")}

    spawn_path = _result_path(state_dir, "spawn", name)
    spawn_record = load_json_file(spawn_path, None)
    if not isinstance(spawn_record, dict) or spawn_record.get("result") != "OK":
        return _fail(
            stage="worker",
            name=name,
            check="spawn_record",
            detail=f"no successful spawn record at {spawn_path}",
            hint="run coordinator spawn preflight first",
            record_path=record_path,
            record=record,
        )
    record["main_head"] = spawn_record.get("main_head")

    resolved_workspace = _default_workspace(
        name,
        workspace or (str(spawn_record.get("workspace")) if spawn_record.get("workspace") else None),
    )
    record["workspace"] = resolved_workspace
    git_dir = cwd / ".git"
    if resolved_workspace == "inherit":
        if not git_dir.exists():
            return _fail(
                stage="worker",
                name=name,
                check="worktree",
                detail=f"{cwd} is not a git workspace (.git missing)",
                hint="run this command from the inherited repository root",
                record_path=record_path,
                record=record,
            )
    elif not git_dir.is_file():
        return _fail(
            stage="worker",
            name=name,
            check="worktree",
            detail=f"{cwd} is not a linked git worktree (.git file missing)",
            hint="run this command from the assigned worker worktree",
            record_path=record_path,
            record=record,
        )

    probe_target = repo_path
    if resolved_workspace != "inherit" and cwd.resolve() != repo_path.resolve():
        seed_ok, seed_detail = seed_worktree_codegraph(cwd, source_repo=repo_path, runner=runner)
        record["codegraph_seed"] = seed_detail
        if not seed_ok:
            return _fail(
                stage="worker",
                name=name,
                check="codegraph_seed",
                detail=seed_detail,
                hint="ensure CodeGraph is indexed in the main repo and retry worker preflight",
                record_path=record_path,
                record=record,
            )
        probe_target = cwd

    probe_ok, probe_detail = _probe_codegraph(runner, cwd, probe_target)
    if not probe_ok:
        return _fail(
            stage="worker",
            name=name,
            check="codegraph",
            detail=probe_detail,
            hint=f"ensure CodeGraph is indexed in {probe_target} and retry preflight",
            record_path=record_path,
            record=record,
        )
    head = _git(cwd, "rev-parse", "HEAD", runner=runner)
    ancestor = _git(cwd, "merge-base", "--is-ancestor", str(spawn_record.get("main_head")), "HEAD", runner=runner)
    if head.returncode or ancestor.returncode:
        return _fail(
            stage="worker",
            name=name,
            check="ancestry",
            detail=f"head={head.stdout.strip()}; spawn_main={spawn_record.get('main_head')}",
            hint="recreate the worktree from the recorded main commit",
            record_path=record_path,
            record=record,
        )
    record["head"] = head.stdout.strip()

    status = _git(cwd, "status", "--porcelain", "--untracked-files=normal", runner=runner)
    if status.returncode or status.stdout.strip():
        return _fail(
            stage="worker",
            name=name,
            check="clean",
            detail=status.stdout.strip() or status.stderr.strip() or "git status failed",
            hint="worker preflight must run before any edit",
            record_path=record_path,
            record=record,
        )

    cargo = runner(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"],
        cwd,
    )
    if cargo.returncode:
        return _fail(
            stage="worker",
            name=name,
            check="cargo",
            detail=cargo.stderr.strip() or f"exit={cargo.returncode}",
            hint="restore offline Cargo metadata before starting work",
            record_path=record_path,
            record=record,
        )

    record.update({"result": "OK", "spawn_record": str(spawn_path)})
    _record(record_path, record)
    print(f"PREFLIGHT_OK worker {name}")
    if agent_roles.role_for_member(name) != "watchdog":
        print(
            f'CODEGRAPH_HINT local .codegraph/ ready: use MCP codegraph_explore(projectPath="{probe_target}", maxFiles=3) '
            'and read_file on saved output, or CLI: codegraph node <symbol> | codegraph node -f <file> --symbols-only | codegraph callers <symbol>'
        )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", choices=("startup", "spawn", "worker"), required=True)
    parser.add_argument("--name")
    parser.add_argument("--subphase")
    parser.add_argument("--model")
    parser.add_argument("--brief", type=Path)
    parser.add_argument("--budget-override")
    parser.add_argument("--lifecycle", choices=("initial", "fix", "w9", "quota"), default="initial")
    parser.add_argument("--milestone-stage", choices=("s2", "s3", "s4"), help="optional milestone stage for chief-scientist model validation")
    parser.add_argument("--min-quota-pct", type=int, default=DEFAULT_MIN_QUOTA_PCT, help="minimum quota %% required to spawn (default 25; override only on explicit user instruction)")
    parser.add_argument("--workspace", choices=("share", "inherit", "branch"))
    parser.add_argument("--swarm-id")
    parser.add_argument("--brain-dir", type=Path, default=DEFAULT_BRAIN_DIR)
    parser.add_argument("--repo-dir", type=Path, default=DEFAULT_REPO_DIR)
    parser.add_argument("--root", type=Path, default=Path.cwd(), help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args.stage == "startup":
        return startup_preflight(root=args.root.resolve(), repo_path=args.repo_dir, runner=run_command)
    if not args.name:
        parser.error(f"--stage {args.stage} requires --name")
    if args.stage == "spawn" and (not args.subphase or not args.model or args.brief is None):
        parser.error("--stage spawn requires --subphase, --model, and --brief")
    try:
        swarm_id = resolve_swarm_id(args.brain_dir, args.swarm_id, require_members=False)
    except ValueError as exc:
        print(f"PREFLIGHT_FAIL {args.stage} {args.name} swarm_id: {exc} hint=pass full --swarm-id or check --brain-dir")
        return 1
    state_dir = swarm_state_dir(swarm_id)
    if args.stage == "spawn":
        return spawn_preflight(
            name=args.name,
            subphase=args.subphase,
            model=args.model,
            brief=args.brief,
            root=args.root.resolve(),
            state_dir=state_dir,
            watchdog_file=watchdog_state_path(swarm_id),
            repo_path=args.repo_dir,
            runner=run_command,
            budget_override=args.budget_override,
            workspace=args.workspace,
            lifecycle=args.lifecycle,
            stage=args.milestone_stage,
            min_quota_pct=args.min_quota_pct,
            swarm_dir=args.brain_dir / swarm_id / ".system_generated" / "swarm",
        )
    return worker_preflight(
        name=args.name,
        cwd=args.root.resolve(),
        state_dir=state_dir,
        repo_path=args.repo_dir,
        runner=run_command,
        workspace=args.workspace,
    )


if __name__ == "__main__":
    raise SystemExit(main())
