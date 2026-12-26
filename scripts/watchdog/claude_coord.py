"""Claude Code coordinator token-efficiency guards (audit 71d8078e).

Deterministic, hook-side checks that keep the Haiku coordinator lean and long-lived and keep long
gates off implementation workers:

- ``check_brief`` (preflight ``--brief``): ``requires-auth:`` must be declared and already authorized,
  and a brief must never hand over WIP by another agent's worktree path.
- ``check_coordinator_pre_tool``: ``W10_COORD_READ`` (no milestone/source reads) and ``W1_BRIEF_SIZE``
  (dispatch prompts stay within the 3 KB role limit; long briefs go to a scratch file).
- ``check_worker_gate``: ``W10_WORKER_GATE`` (unscoped ``cargo test`` and the post-edit
  ``check_retained_baselines.py --require-clean`` pass belong to the verifier).
- ``check_bash_write`` / ``bash_write_snapshot`` / ``bash_write_violations``: ``W3_BASH_EDIT`` extends the
  W3/W12 guards to shell writers (heredocs, redirection, ``sed -i``, ...).
- ``check_prompt``: ``UserPromptSubmit`` block on ``@docs/milestone_*`` attachments.
- ``keepwarm`` / ``resume_section``: a background timer that refreshes the coordinator's 1-hour prompt
  cache during long waits, and the bounded resume checkpoint the coordinator starts from.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shlex
import subprocess
import time
from pathlib import Path
from typing import Any, Callable

from .claude_resume import resume_checks
from .config import PROTECTED_HOLDOUT_PATTERNS, is_coordinator, is_implementation_worker, parse_iso_utc
from .doc_headroom import low_headroom
from .transcript_checks import normalize_read_path

MAX_DISPATCH_PROMPT_BYTES = 3 * 1024  # roles/README.md: briefs and reports stay within 3 KB.
MAX_RESUME_BYTES = 3 * 1024
# The main session's prompt cache lives 1 h on a subscription (harness/claude.md). Fire 10 min early:
# one 60 s poll plus the wake turn's own latency must land before the TTL expires.
COORD_CACHE_TTL_SECS = 3600
KEEPWARM_MARGIN_SECS = 600
KEEPWARM_AFTER_SECS = COORD_CACHE_TTL_SECS - KEEPWARM_MARGIN_SECS
KEEPWARM_POLL_SECS = 60
KEEPWARM_MAX_LIFE_SECS = 12 * 3600
KEEPWARM_START_RE = re.compile(r"claude_watchdog\.py\s+keepwarm\b(?!\s+(?:-h|--help)\b)")
# One Bash call is capped at BASH_MAX_TIMEOUT_MS (.claude/settings.json: 3 h). The full
# retained-baseline pass outgrew a 1 h cap (run 71d8078e killed it at ~55 min).
BASH_HARD_CAP_SECS = 3 * 3600
# A live agent's hooks fire at least once per tool call, so an agent unseen for longer than one
# capped Bash call plus a margin has stopped or crashed.
LIVE_AGENT_SECS = BASH_HARD_CAP_SECS + 600

AUTH_TOKENS = {"golden_traces", "closeout", "seal", "size-budget", "allow_with_flag"}
HOLDOUT_AUTH = {"closeout", "seal", "allow_with_flag"}
REQUIRES_AUTH_RE = re.compile(r"^\W*requires-auth\W*:\s*(?P<val>.*)$", re.IGNORECASE | re.MULTILINE)
WORKTREE_PATH_RE = re.compile(r"\.claude/worktrees/agent-")
COORD_FORBIDDEN_PREFIXES = ("docs/milestone_", "src/", "tests/")
COORD_BASH_READ_RE = re.compile(
    r"\b(?:cat|head|tail|sed|less|more|grep|egrep|rg|awk|nl|bat|python3?)\b[^|;&]*?"
    r"(?:^|[\s'\"=/])(?:docs/milestone_|src/|tests/)"
)
MILESTONE_ATTACH_RE = re.compile(r"@\S*docs/milestone_\S+")

CARGO_TEST_RE = re.compile(r"\bcargo\s+(?:\+\S+\s+)?test\b")
SHELL_SEP_RE = re.compile(r"\|\||&&|[|;\n]")
REDIRECT_TOK_RE = re.compile(r"^\d*(?:>>?|<)")
CARGO_SCOPE_FLAGS = {"--lib", "--test", "--tests", "--doc", "--bin", "--bins", "--example", "--examples", "--bench"}
CARGO_VALUE_FLAGS = {"--features", "-F", "-j", "--jobs", "--target", "--target-dir", "--manifest-path", "-p", "--package",
                     "--profile", "--color", "--message-format", "-Z", "--config"}

SHELL_WRITER_RE = re.compile(
    r"<<-?\s*['\"]?\w+"                       # heredoc
    r"|(?<![0-9&<>])>>?\s*(?!&|/dev/null)[\w./$~-]"  # redirection to a file
    r"|\bsed\s+(?:-\w+\s+)*-\w*i"             # sed -i
    r"|\bperl\s+-\w*i"                        # perl -i
    r"|\btee\b"
    r"|open\([^)]*['\"][wax]\+?b?['\"]"        # python open(..., 'w')
    r"|\.write_(?:text|bytes)\("
    r"|\bgit\s+apply\b|\bpatch\s+-|\bpatch\s+<"
    r"|\b(?:cp|mv|install|truncate|dd)\s"
)
# In-place editors whose own command text names what they change; plain redirection or `cp` may only
# copy guarded text to scratch, so those are judged afterwards from the diff instead.
INPLACE_EDITOR_RE = re.compile(
    r"\bsed\s+(?:-\w+\s+)*-\w*i|\bperl\s+-\w*i|open\([^)]*['\"][wa]\+?b?['\"]|\.write_(?:text|bytes)\("
)
GUARDED_FILES = {"tests/golden_traces.rs": "golden_traces", "docs/size_budgets.json": "size-budget"}


def deny(reason: str) -> dict[str, Any]:
    return {
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    }


# ---------------------------------------------------------------- preflight --brief


def parse_requires_auth(text: str) -> set[str] | None:
    """Return the declared tokens, an empty set for `none`, or None when the line is missing."""
    match = REQUIRES_AUTH_RE.search(text)
    if not match:
        return None
    raw = re.sub(r"[`*_]", " ", match.group("val")).replace("size budget", "size-budget")
    toks = {t.strip().lower() for t in re.split(r"[,\s|/]+", raw) if t.strip()}
    toks = {"golden_traces" if t in ("golden", "golden-traces") else t for t in toks}
    return {t for t in toks if t in AUTH_TOKENS}


def check_brief(brief: Path, role: str, authorized: set[str]) -> tuple[str | None, str]:
    """Return (PREFLIGHT_FAIL text or None, note for the OK line)."""
    try:
        text = brief.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        return f"PREFLIGHT_FAIL claude brief: cannot read {brief} ({exc.strerror})", ""
    if WORKTREE_PATH_RE.search(text):
        return (
            "PREFLIGHT_FAIL claude handover: the brief names another agent's .claude/worktrees/ path; isolated "
            "agents cannot reach it. hint=hand over WIP as a scratch patch or a committed WIP branch",
            "",
        )
    if role != "implementation-worker":
        return None, ""
    declared = parse_requires_auth(text)
    if declared is None:
        return (
            "PREFLIGHT_FAIL claude auth: brief has no `requires-auth:` line hint=Senior Scientist declares "
            "`requires-auth: none` or the tokens (closeout, golden_traces, size-budget)",
            "",
        )
    missing = sorted(t for t in declared if t not in authorized and not (t in HOLDOUT_AUTH and HOLDOUT_AUTH & authorized))
    if missing:
        return (
            f"PREFLIGHT_FAIL claude auth: brief requires {','.join(missing)} but authorized="
            f"{','.join(sorted(authorized)) or 'none'} hint=get the Chief Scientist ruling, then "
            f"`claude_watchdog.py authorize {missing[0]}` before dispatch",
            "",
        )
    note = ""
    if not (declared & HOLDOUT_AUTH) and any(p in text for p in PROTECTED_HOLDOUT_PATTERNS):
        note = " warn=brief-names-holdout-guards-without-requires-auth"
    return None, f" auth={','.join(sorted(declared)) or 'none'}{note}"


# ---------------------------------------------------------------- PreToolUse checks


def _bash_cmd(payload: dict[str, Any]) -> str:
    return str((payload.get("tool_input") or {}).get("command") or "")


def check_coordinator_pre_tool(name: str, payload: dict[str, Any], repo: Path) -> tuple[str, dict[str, Any]] | None:
    """W10_COORD_READ and W1_BRIEF_SIZE for the coordinator (agent or inline skill)."""
    if not is_coordinator(name):
        return None
    tool = str(payload.get("tool_name") or "")
    tool_input = payload.get("tool_input") or {}
    if tool in ("Agent", "Task"):
        size = len(str(tool_input.get("prompt") or "").encode("utf-8"))
        if size > MAX_DISPATCH_PROMPT_BYTES:
            msg = (
                f"[W1_BRIEF_SIZE] {name} dispatch prompt is {size:,} B (limit {MAX_DISPATCH_PROMPT_BYTES:,} B). "
                "Point the agent at the Senior Scientist's scratch brief (or a scratch file) instead of inlining it."
            )
            return msg, deny(msg)
        return None
    target = ""
    if tool in ("Read", "Edit", "Write", "MultiEdit", "NotebookEdit"):
        rel = normalize_read_path(str(tool_input.get("file_path") or tool_input.get("notebook_path") or ""), repo)
        if rel.startswith(COORD_FORBIDDEN_PREFIXES):
            target = rel
    elif tool == "Bash":
        cmd = _bash_cmd(payload)
        if not cmd.lstrip().startswith("git ") and COORD_BASH_READ_RE.search(cmd):
            target = "docs/milestone_*, src/ or tests/"
    if not target:
        return None
    msg = (
        f"[W10_COORD_READ] {name} may not {tool} {target}: milestone docs and code stay out of the coordinator's "
        "context. Start from `claude_watchdog.py resume`; route content questions to the Senior Scientist."
    )
    return msg, deny(msg)


COORD_CONTRACT = "docs/instructions/roles/coordinator.md"
COORD_COMPACTION_GUIDE = (
    "Arkhe coordinator compaction: keep verbatim the User's instructions and stop conditions, the milestone and phase, "
    "each running agent's id, role and task, unmerged branches, scratch and hand-over paths, pending requests, whether "
    "keep-warm is running, and the exact next step. Drop report bodies and tool output already acted on. State first in "
    f"the summary: before any dispatch, commit or merge, read {COORD_CONTRACT} again; every dispatch needs its own "
    "`claude_watchdog.py preflight --role <registry role>` first; keep-warm is started again only after KEEPWARM_FIRE, "
    "KEEPWARM_EXPIRED or KEEPWARM_MISSING; and a dispatch prompt never sets a commit co-author."
)


def on_coordinator_compaction(inst: dict[str, Any]) -> None:
    """The context restarts small: re-arm the context alerts and require the contract to be read again."""
    inst["reread_contract"] = True
    inst["peak_ctx"] = inst["last_ctx"] = 0
    inst["alerted_keys"] = {}
    inst["ctx_at_progress"] = {}


def check_contract_reread(inst: dict[str, Any], payload: dict[str, Any]) -> tuple[str, dict[str, Any]] | None:
    """W9_COMPACT for the coordinator: no dispatch, commit or merge on a contract that compaction dropped."""
    if not inst.get("reread_contract"):
        return None
    tool = str(payload.get("tool_name") or "")
    cmd = _bash_cmd(payload)
    if tool == "Read":
        path = str((payload.get("tool_input") or {}).get("file_path") or "")
        if path.endswith(COORD_CONTRACT):
            inst["reread_contract"] = False
        return None
    if tool == "Bash" and COORD_CONTRACT in cmd:
        inst["reread_contract"] = False
        return None
    if tool not in ("Agent", "Task") and not (tool == "Bash" and re.search(r"\bgit\b[^|;&]*\s(?:commit|merge)\b", cmd)):
        return None
    msg = (
        f"[W9_COMPACT] {inst['name']} was compacted and has not re-read its contract. Read {COORD_CONTRACT} "
        "first, then repeat this call."
    )
    return msg, deny(msg)


def unscoped_cargo_test(cmd: str) -> bool:
    """True when a `cargo test` in the command runs the whole suite (no target flag, no name filter)."""
    for match in CARGO_TEST_RE.finditer(cmd):
        args = SHELL_SEP_RE.split(cmd[match.end():], maxsplit=1)[0]
        try:
            toks = shlex.split(args)
        except ValueError:
            toks = args.split()
        scoped, skip, harness_args = False, False, False
        for tok in toks:
            if skip:
                skip = False
                continue
            if REDIRECT_TOK_RE.match(tok):
                skip = tok.rstrip("0123456789") in (">", ">>", "<")  # `> file`: the target is the next token
                continue
            if tok == "--":
                harness_args = True  # after `--`, flags go to the test binary; a bare word is still a name filter
                continue
            if harness_args:
                if not tok.startswith("-"):
                    scoped = True
                    break
                continue
            flag = tok.split("=", 1)[0]
            if flag in CARGO_SCOPE_FLAGS:
                scoped = True
                break
            if flag in CARGO_VALUE_FLAGS:
                skip = "=" not in tok
                continue
            if tok.startswith("-"):
                continue
            scoped = True  # positional test-name filter
            break
        if not scoped:
            return True
    return False


def check_worker_gate(inst: dict[str, Any], payload: dict[str, Any]) -> tuple[str, dict[str, Any]] | None:
    """W10_WORKER_GATE: implementation workers keep the fast gates; the verifier owns the long ones."""
    name = inst["name"]
    if payload.get("tool_name") != "Bash" or not is_implementation_worker(name):
        return None
    cmd = _bash_cmd(payload)
    if unscoped_cargo_test(cmd):
        reason = "an unscoped `cargo test` (the full suite)"
    elif "check_retained_baselines" in cmd and "--require-clean" in cmd and inst.get("edited"):
        # Targeted `--suite <x> --fast` diagnostics stay allowed; the authoritative clean pass is the verifier's.
        reason = "the authoritative `check_retained_baselines.py --require-clean` pass after editing"
    else:
        return None
    msg = (
        f"[W10_WORKER_GATE] {name} tried {reason}. Workers run `cargo test --locked --lib`, targeted "
        "`--test <phase_target>`, fmt and clippy; the post-merge verifier runs the full suite and retained baselines. "
        "Commit and report `[done]`, listing any slow command for the verifier."
    )
    return msg, deny(msg)


# ---------------------------------------------------------------- W3 for shell writers


def is_shell_writer(cmd: str) -> bool:
    return bool(SHELL_WRITER_RE.search(cmd))


def _auth_ok(token: str, auth: set[str]) -> bool:
    return token in auth or (token in HOLDOUT_AUTH and bool(HOLDOUT_AUTH & auth))


def check_bash_write(name: str, cmd: str, auth: set[str]) -> tuple[str, dict[str, Any]] | None:
    """Deny an in-place shell edit whose own text names a holdout pattern without authorization.

    `GUARDED_FILES` are judged only from the diff afterwards: briefs and unrelated edits often name them.
    """
    if not INPLACE_EDITOR_RE.search(cmd):
        return None
    if any(p in cmd for p in PROTECTED_HOLDOUT_PATTERNS) and not _auth_ok("closeout", auth):
        msg = (
            f"[W3_BASH_EDIT] {name} shell command touches holdout guards (allow_with_flag/HOLDOUT_BANKS) without "
            "closeout authorization; never edit guards from the shell."
        )
        return msg, deny(msg)
    return None


def _git_out(repo: Path, *args: str) -> str:
    try:
        proc = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, timeout=8, check=False)
    except (OSError, subprocess.SubprocessError):
        return ""
    return proc.stdout if proc.returncode == 0 else ""


def _file_diffs(repo: Path) -> dict[str, str]:
    """Per-file `git diff -U3 HEAD` text (hunk headers carry the enclosing item) plus untracked files."""
    diffs: dict[str, str] = {}
    current = None
    for line in _git_out(repo, "diff", "-U3", "--no-color", "--no-ext-diff", "HEAD").splitlines():
        if line.startswith("diff --git "):
            current = line.rsplit(" b/", 1)[-1]
            diffs[current] = ""
        elif current is not None:
            diffs[current] += line + "\n"
    for rel in _git_out(repo, "ls-files", "--others", "--exclude-standard").splitlines():
        try:
            diffs[rel] = (repo / rel).read_text(encoding="utf-8", errors="replace")[:200_000]
        except OSError:
            continue
    return diffs


def bash_write_snapshot(repo: Path) -> dict[str, str]:
    return {k: hashlib.sha1(v.encode()).hexdigest() for k, v in _file_diffs(repo).items()}


def bash_write_violations(name: str, repo: Path, before: dict[str, str], auth: set[str]) -> list[str]:
    """Files a shell writer changed whose diff touches a guard the agent is not authorized to edit."""
    changed: list[str] = []
    hit: set[str] = set()
    for rel, text in _file_diffs(repo).items():
        if before.get(rel) == hashlib.sha1(text.encode()).hexdigest():
            continue
        token = GUARDED_FILES.get(rel)
        if token and not _auth_ok(token, auth):
            changed.append(rel)
            hit.add(token)
        elif not rel.startswith("docs/") and any(p in text for p in PROTECTED_HOLDOUT_PATTERNS) and not _auth_ok("closeout", auth):
            changed.append(rel)
            hit.add("closeout")
    if not changed:
        return []
    files = " ".join(sorted(changed)[:5])
    return [
        f"[W3_BASH_EDIT] {name} changed guarded code from the shell ({files}) without {'/'.join(sorted(hit))} "
        f"authorization; Edit/Write guards never saw it. Restore with `git restore -- {files}` (untracked: delete) "
        "and escalate."
    ]


# ---------------------------------------------------------------- UserPromptSubmit


def check_prompt(name: str, prompt: str) -> dict[str, Any] | None:
    if not is_coordinator(name):
        return None
    match = MILESTONE_ATTACH_RE.search(prompt)
    if not match:
        return None
    return {
        "decision": "block",
        "reason": (
            f"[W10_COORD_READ] Coordinator prompts must not attach milestone docs ({match.group(0)}): the whole file "
            "enters the coordinator's context for the entire run. Name the milestone instead, e.g. `Run M6 from its "
            "resume checkpoint.`; the coordinator starts from `python3 scripts/claude_watchdog.py resume`."
        ),
    }


# ---------------------------------------------------------------- resume checkpoint

RESUME_HEADING_RE = re.compile(r"^##\s+(?:\d+\.\s*)?Resume Checkpoint\b.*$", re.MULTILINE)


def _milestone_key(path: Path) -> tuple[int, str]:
    match = re.search(r"milestone_(\d+)", path.name)
    return (int(match.group(1)) if match else -1, path.name)


def resume_section(repo: Path, doc: Path | None = None, state: dict[str, Any] | None = None) -> tuple[str, int]:
    """Print the latest `## Resume Checkpoint` section from a milestone execution doc (bounded)."""
    candidates = [doc] if doc else sorted((repo / "docs").glob("milestone_*_execution.md"), key=_milestone_key, reverse=True)
    for path in candidates:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        match = RESUME_HEADING_RE.search(text)
        if not match:
            continue
        nxt = re.search(r"^##\s", text[match.end():], re.MULTILINE)
        body = text[match.start(): match.end() + nxt.start() if nxt else len(text)].rstrip() + "\n"
        rel = path.relative_to(repo) if path.is_relative_to(repo) else path
        size = len(body.encode("utf-8"))
        tail = ""
        if size > MAX_RESUME_BYTES:
            tail = (
                f"RESUME_SIZE {rel} resume section is {size:,} B > {MAX_RESUME_BYTES:,} B: ask the Senior Scientist to "
                "trim it (status + next actions only; history belongs in the execution log).\n"
            )
        tail += "".join(f"{line}\n" for line in [*resume_checks(repo, path, body, state or {}), *low_headroom(repo)])
        return f"RESUME {rel}\n{body}{tail}", 0
    return "RESUME_NONE no `## Resume Checkpoint` section in docs/milestone_*_execution.md", 1


# ---------------------------------------------------------------- keep-warm timer


def last_response_ts(path: str, tail_bytes: int = 256 * 1024) -> float:
    """Timestamp of the latest model response near the end of a transcript (0 when none is found).

    A turn that ends without a tool call fires no hook, so ``last_ts`` alone can lag one response behind.
    """
    try:
        with open(path, "rb") as fh:
            fh.seek(max(0, fh.seek(0, os.SEEK_END) - tail_bytes))
            tail = fh.read()
    except OSError:
        return 0.0
    for raw in reversed(tail.splitlines()):
        if b'"assistant"' not in raw:
            continue
        try:
            row = json.loads(raw)
            if row.get("type") == "assistant" and not row.get("isSidechain"):
                stamp = parse_iso_utc(str(row.get("timestamp") or ""))
                if stamp:
                    return stamp.timestamp()
        except (ValueError, AttributeError):
            continue
    return 0.0


def coordinator_activity(state: dict[str, Any]) -> tuple[float, bool]:
    """(last coordinator model response epoch, whether any non-coordinator agent is live)."""
    last = 0.0
    live = False
    now = time.time()
    for inst in (state.get("agents") or {}).values():
        if not isinstance(inst, dict):
            continue
        if is_coordinator(str(inst.get("name") or "")):
            last = max(last, float(inst.get("last_ts") or 0))
            if inst.get("transcript"):
                last = max(last, last_response_ts(str(inst["transcript"])))
        elif now - float(inst.get("seen") or 0) < LIVE_AGENT_SECS:
            live = True
    return last, live


def keepwarm(
    load_state: Callable[[], dict[str, Any]],
    *,
    after: float = KEEPWARM_AFTER_SECS,
    poll: float = KEEPWARM_POLL_SECS,
    max_life: float = KEEPWARM_MAX_LIFE_SECS,
    ttl: float = COORD_CACHE_TTL_SECS,
    pidfile: Path | None = None,
    clock: Callable[[], float] = time.time,
    sleep: Callable[[float], None] = time.sleep,
) -> str:
    """Block until the coordinator has been idle `after` s while an agent is live, then return one line.

    Run it in the background from the main session: its exit is a task notification, i.e. one coordinator
    turn that only reads the cached prefix (~0.1x) instead of letting the 1-hour cache expire and paying a
    full 2x rewrite on the agent's return. Once idle reaches `ttl` the cache is already gone, so it neither
    fires nor expires; it keeps polling, because any exit wakes the coordinator into a full rewrite (177K wtok
    in run 56fd7404, 211K in 20b43fec). It does exit once its session's process is gone.
    """
    start = clock()
    parent = os.getppid()
    me = str(os.getpid())
    if pidfile is not None:
        pidfile.write_text(me, encoding="utf-8")
    while True:
        now = clock()
        if pidfile is not None:
            try:
                owner = pidfile.read_text(encoding="utf-8").strip()
            except OSError:
                owner = me
            if owner != me:
                return "KEEPWARM_SUPERSEDED a newer keep-warm timer is running; nothing to do."
        last, live = coordinator_activity(load_state())
        idle = now - last if last else 0.0
        if live and after <= idle < ttl:
            armed = time.strftime("%H:%MZ", time.gmtime(start))
            return (
                f"KEEPWARM_FIRE as planned: armed {armed}, slept {int((now - start) // 60)} min, coordinator idle "
                f"{int(idle // 60)} min with agents running. This turn refreshed the cache. Re-arm keep-warm in the "
                "background now and do nothing else; it fires about once an hour for as long as agents run."
            )
        if os.getppid() != parent:
            return "KEEPWARM_ORPHANED the session that started this timer is gone."
        if now - start >= max_life and idle < ttl:
            return "KEEPWARM_EXPIRED timer lifetime reached; re-arm only if agents are still running."
        wait = poll if not live or idle >= ttl else max(1.0, min(poll, after - idle))
        sleep(wait)


def keepwarm_alive(pidfile: Path) -> bool:
    """True while a keep-warm process owns ``pidfile``."""
    try:
        pid = int(pidfile.read_text(encoding="utf-8").strip())
        return b"keepwarm" in Path(f"/proc/{pid}/cmdline").read_bytes()
    except (OSError, ValueError):
        return False


def check_keepwarm_start(name: str, payload: dict[str, Any], pidfile: Path) -> tuple[str, dict[str, Any]] | None:
    """W9_KEEPWARM: a second timer ends the first, whose exit wakes the coordinator for nothing (about 10 times in 92cd0118)."""
    if not is_coordinator(name) or not (payload.get("tool_input") or {}).get("run_in_background"):
        return None
    if not KEEPWARM_START_RE.search(_bash_cmd(payload)) or not keepwarm_alive(pidfile):
        return None
    msg = (
        "[W9_KEEPWARM] A keep-warm timer is already running, so there is nothing to do. Start one only after "
        "KEEPWARM_FIRE, KEEPWARM_EXPIRED or KEEPWARM_MISSING."
    )
    return msg, deny(msg)


def keepwarm_missing(pidfile: Path) -> str | None:
    """A line for the dispatch preflight when no live keep-warm process owns ``pidfile``."""
    if keepwarm_alive(pidfile):
        return None
    return (
        "KEEPWARM_MISSING no keep-warm timer is running: after this dispatch, start `python3 "
        "scripts/claude_watchdog.py keepwarm` as a background Bash task."
    )


def load_json(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}
