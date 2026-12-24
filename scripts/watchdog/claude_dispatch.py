"""Claude Code dispatch settings: preflight resolves and records them, the PreToolUse hook enforces them."""

from __future__ import annotations

import re
from typing import Any

import agent_roles

from .claude_coord import deny
from .config import is_coordinator

AGENT_TOOLS = ("Agent", "Task")
# A trailer with a name after the colon. A brief that only forbids such lines sets nothing (11d07532: 4 false denials).
COAUTHOR_RE = re.compile(r"co-authored-by:\s*\w", re.IGNORECASE)


def resolve_dispatch(role: str, stage: str | None = None, opt_in: bool = False) -> tuple[str, str]:
    """``(model, effort)`` for one dispatch; ``ValueError`` for a stage or opt-in the role does not register."""
    spec = agent_roles.load_registry()["roles"].get(role) or {}
    if "claude_agent" not in spec:
        if stage or opt_in:
            raise ValueError(f"role {role} has no Claude agent, so no stage or opt-in")
        return "?", "?"
    if stage and not spec.get("stage_models"):
        raise ValueError(f"role {role} has no stages")

    def settings(opted: bool) -> tuple[str, str]:
        model = agent_roles.resolve_model(role, "claude", stage=stage, opt_in=opted)
        return model, str(agent_roles.claude_effort(role, stage, opted))

    try:
        chosen = settings(opt_in)
    except KeyError as exc:
        raise ValueError(str(exc.args[0])) from exc
    if opt_in and chosen == settings(False):
        raise ValueError(f"role {role}{f' stage {stage}' if stage else ''} has no opt-in")
    return chosen


def check_agent_dispatch(
    name: str, payload: dict[str, Any], state: dict[str, Any]
) -> tuple[str, dict[str, Any]] | None:
    """W1_DISPATCH: the coordinator's ``Agent`` call must match the role's last preflight, else its default."""
    if not is_coordinator(name) or str(payload.get("tool_name") or "") not in AGENT_TOOLS:
        return None
    tool_input = payload.get("tool_input") or {}
    if COAUTHOR_RE.search(str(tool_input.get("prompt") or "")):
        msg = (
            "[W1_DISPATCH] The prompt sets a Co-Authored-By line, which would credit the wrong model. Remove it: "
            "each agent adds its own."
        )
        return msg, deny(msg)
    agent_type = str(tool_input.get("subagent_type") or "")
    roles = agent_roles.load_registry()["roles"]
    role = next((r for r, s in roles.items() if (s.get("claude_agent") or {}).get("name") == agent_type), None)
    if role is None:
        return None
    default = resolve_dispatch(role)
    record = (state.get("dispatch") or {}).get(role)
    want = (record["model"], record["effort"]) if record else default
    model = str(tool_input.get("model") or default[0]).lower()
    family = agent_roles.model_family(model)
    got = (model if family == agent_roles.UNKNOWN_FAMILY else family, str(tool_input.get("effort") or default[1]))
    if got == want:
        return None
    source = "its last preflight" if record else "the role default (no preflight recorded)"
    msg = (
        f'[W1_DISPATCH] {agent_type} would run model={got[0]} effort={got[1]}, but {source} says otherwise. '
        f'Call Agent with model="{want[0]}" effort="{want[1]}", or run `claude_watchdog.py preflight --role {role}` '
        "with the intended --stage/--opt-in first."
    )
    return msg, deny(msg)
