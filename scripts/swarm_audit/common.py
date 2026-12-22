"""Helpers shared by every swarm-audit analyzer: one copy each, numbers from the registry."""

from __future__ import annotations

import re
import shlex
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Iterable, Mapping

_SCRIPTS_DIR = str(Path(__file__).resolve().parent.parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)
import agent_roles  # noqa: E402

TIMEOUT_EXITS = {124, 137, 143}
FORBIDDEN_COORD_READ_RE = re.compile(r"(?:^|/)(?:src|tests)/|(?:^|/)docs/milestone_")
CARGO_VALUE_FLAGS = {"-p", "--package", "-j", "--jobs", "--features", "-F", "--target", "--manifest-path",
                     "--profile", "--target-dir", "--color", "--message-format", "-Z", "--config"}
CARGO_SCOPE_FLAGS = {"--lib", "--test", "--doc", "--bin", "--bins", "--bench", "--benches", "--example",
                     "--examples", "--tests"}


def wtok(tok: Mapping[str, int], harness: str, model: str | None = None) -> float:
    """Weighted tokens of one call; keys ``in``/``cw``/``cw1h``/``cr``/``out``, weights from the registry.

    A harness without a 1-hour write weight (Antigravity) bills ``cw1h`` like ``cw``; it passes only
    ``in``/``cr``/``out`` in practice.
    """
    w = agent_roles.token_weights(harness, model)
    return (
        tok.get("in", 0)
        + w.get("write", 1.0) * tok.get("cw", 0)
        + w.get("write_1h", w.get("write", 1.0)) * tok.get("cw1h", 0)
        + w["cache_read"] * tok.get("cr", 0)
        + w["output"] * tok.get("out", 0)
    )


def wtok_calls(calls: Iterable[tuple[str | None, Mapping[str, int]]], harness: str) -> float:
    """Weighted tokens of ``(model, tokens)`` calls, each priced by its own model.

    Tokens are summed per distinct weight set before weighting, so one price list means one multiplication.
    """
    groups: dict[tuple, tuple[str | None, dict[str, int]]] = {}
    for model, tok in calls:
        key = tuple(sorted(agent_roles.token_weights(harness, model).items()))
        _, total = groups.setdefault(key, (model, dict.fromkeys(("in", "cw", "cw1h", "cr", "out"), 0)))
        for k in total:
            total[k] += tok.get(k, 0)
    return sum(wtok(total, harness, model) for model, total in groups.values())


def is_full_cargo_suite(cmd: str) -> bool:
    """True when a shell command runs an unscoped, unfiltered `cargo test` (the verifier's job)."""
    if "cargo test" not in cmd or "ps -eo" in cmd or "swarm_watchdog" in cmd:
        return False
    for segment in re.split(r"&&|\|\||;|\|", cmd):
        try:
            toks = shlex.split(segment)
        except ValueError:
            toks = segment.split()
        for i in range(len(toks) - 1):
            if toks[i] == "cargo" and toks[i + 1] == "test":
                rest = toks[i + 2:]
                if "--" in rest:
                    rest = rest[: rest.index("--")]
                skip = scoped = False
                for tok in rest:
                    if skip:
                        skip = False
                        continue
                    if re.match(r"^\d*[<>]", tok):  # redirection, e.g. 2>&1 or > log (target follows)
                        skip = re.fullmatch(r"\d*[<>]{1,2}", tok) is not None
                        continue
                    flag = tok.split("=", 1)[0]
                    if flag in CARGO_SCOPE_FLAGS:
                        scoped = True
                    elif flag in CARGO_VALUE_FLAGS and "=" not in tok:
                        skip = True
                    elif not tok.startswith("-"):
                        scoped = True  # positional test-name filter
                if not scoped:
                    return True
    return False


def tool_kind(tool: str, cmd: str | None = None) -> str:
    """Ledger ``ToolEvent.kind`` for a harness tool name (Claude Code and Antigravity spellings)."""
    low = tool.lower()
    if "codegraph" in low or (low == "call_mcp_tool" and cmd and "codegraph" in cmd):
        return "codegraph"
    if low in ("read", "read_file"):
        return "read"
    if low in ("edit", "write", "multiedit", "notebookedit", "edit_file", "write_file"):
        return "edit"
    if low in ("bash", "run_command"):
        return "shell"
    if low in ("agent", "task"):
        return "dispatch"
    return "other"


def hms(epoch: float | None) -> str:
    if epoch is None:
        return "?"
    return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%H:%M:%S")


def dur(secs: float | None) -> str:
    if secs is None:
        return "?"
    secs = int(round(secs))
    if secs < 60:
        return f"{secs}s"
    if secs < 3600:
        return f"{secs // 60}m{secs % 60:02d}s"
    return f"{secs // 3600}h{(secs % 3600) // 60:02d}m"


def ktok(n: float) -> str:
    return f"{n / 1000:.1f}K" if n < 100_000 else f"{n / 1000:.0f}K"


def short_name(name: str | None) -> str:
    return (name or "main").removeprefix("arkhe-claude-")
