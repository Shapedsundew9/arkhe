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


def dispatch_role(agent_type: str) -> str | None:
    """The registry role a Claude agent name runs as."""
    roles = agent_roles.load_registry()["roles"]
    return next((r for r, s in roles.items() if (s.get("claude_agent") or {}).get("name") == agent_type), None)


def unknown_role(name: str) -> str:
    """Refusal for a ``--role`` that names nothing: an unknown name used to pass with every role check skipped."""
    known = sorted(r for r, s in agent_roles.load_registry()["roles"].items() if "claude_agent" in s)
    return f"PREFLIGHT_FAIL claude role: unknown role {name!r} hint=use one of {', '.join(known)}"


def record_preflight(state: dict[str, Any], role: str, model: str, effort: str, now: float, prior: dict[str, Any] | None) -> None:
    """One passing preflight covers one dispatch; parallel dispatches with the same settings add up."""
    same = prior is not None and (prior.get("model"), prior.get("effort")) == (model, effort)
    left = unused(prior) if prior and same else 0
    state.setdefault("dispatch", {})[role] = {"ts": now, "model": model, "effort": effort, "unused": left + 1}


def unused(record: dict[str, Any] | None) -> int:
    return int(record.get("unused", 1)) if record else 0


def consume_preflight(state: dict[str, Any], tool_input: dict[str, Any]) -> None:
    """The ``Agent`` call ran, so its preflight is used up. A denied or failed call never gets here."""
    record = (state.get("dispatch") or {}).get(dispatch_role(str(tool_input.get("subagent_type") or "")) or "")
    if record:
        record["unused"] = max(0, unused(record) - 1)


def check_agent_dispatch(
    name: str, payload: dict[str, Any], state: dict[str, Any]
) -> tuple[str, dict[str, Any]] | None:
    """W1_DISPATCH: the coordinator's ``Agent`` call needs an unused passing preflight and must match its settings."""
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
    role = dispatch_role(agent_type)
    if role is None:
        return None
    default = resolve_dispatch(role)
    record = (state.get("dispatch") or {}).get(role)
    if not record or not unused(record):
        msg = (
            f"[W1_DISPATCH] {agent_type} has no unused passing preflight; each dispatch needs its own. Run "
            f"`python3 scripts/claude_watchdog.py preflight --role {role}` with its flags, then repeat this call."
        )
        return msg, deny(msg)
    want = (record["model"], record["effort"])
    model = str(tool_input.get("model") or default[0]).lower()
    family = agent_roles.model_family(model)
    got = (model if family == agent_roles.UNKNOWN_FAMILY else family, str(tool_input.get("effort") or default[1]))
    if got == want:
        return None
    msg = (
        f'[W1_DISPATCH] {agent_type} would run model={got[0]} effort={got[1]}, but its last preflight says otherwise. '
        f'Call Agent with model="{want[0]}" effort="{want[1]}", or run `claude_watchdog.py preflight --role {role}` '
        "with the intended --stage/--opt-in first."
    )
    return msg, deny(msg)
