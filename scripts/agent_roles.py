#!/usr/bin/env python3
"""Resolve Arkhe agent roles and per-harness model IDs from docs/instructions/agent_roles.json.

CLI:
  python3 scripts/agent_roles.py model <role> [--harness antigravity] [--effort xhigh] [--stage s2|s3|s4] [--opt-in]
  python3 scripts/agent_roles.py role-of <member-name>
  python3 scripts/agent_roles.py list [--harness copilot]
  python3 scripts/agent_roles.py bounds <model> [--harness antigravity]
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from functools import lru_cache
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
REGISTRY_PATH = REPO_ROOT / "docs" / "instructions" / "agent_roles.json"
DEFAULT_HARNESS = "antigravity"
MODEL_CHECKS = {"exact", "tier", "none"}
CLAUDE_EFFORTS = ("low", "medium", "high", "xhigh", "max")


@lru_cache(maxsize=None)
def load_registry(path: Path = REGISTRY_PATH) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    errors = validate_registry(doc)
    if errors:
        raise ValueError("invalid agent registry: " + "; ".join(errors))
    return doc


def _validate_claude(harness: dict[str, Any], roles: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    agents: set[str] = set()
    skills: set[str] = set()

    def check_name(name: Any, seen: set[str], field: str) -> None:
        if not isinstance(name, str) or not re.fullmatch(r"arkhe-claude-[a-z0-9]+(?:-[a-z0-9]+)*", name):
            errors.append(f"{field} must be an arkhe-claude-* name")
        elif name in seen:
            errors.append(f"{field} duplicates {name}")
        else:
            seen.add(name)

    check_name(harness.get("authoring_skill"), skills, "claude.authoring_skill")
    hooks = harness.get("watchdog_hooks")
    if hooks is not None:
        events = hooks.get("events") if isinstance(hooks, dict) else None
        if not isinstance(hooks, dict) or not str(hooks.get("command") or "").strip() or not isinstance(events, list):
            errors.append("claude.watchdog_hooks requires a command and an events list")
        elif not all(isinstance(e, dict) and isinstance(e.get("event"), str) and e["event"] for e in events):
            errors.append("claude.watchdog_hooks.events entries require an event name")
        elif len({e["event"] for e in events}) != len(events):
            errors.append("claude.watchdog_hooks.events must list each event once")
        timeout = hooks.get("timeout_secs") if isinstance(hooks, dict) else None
        if timeout is not None and (not isinstance(timeout, int) or timeout <= 0):
            errors.append("claude.watchdog_hooks.timeout_secs must be a positive integer")
    gate = harness.get("five_min_cache_gate")
    if gate is not None:
        if not isinstance(gate, dict):
            errors.append("claude.five_min_cache_gate must be an object")
        else:
            if set(gate) != {"slow_cmd_runtime_secs"}:
                errors.append("claude.five_min_cache_gate takes only slow_cmd_runtime_secs (hard TTL: one tier)")
            val = gate.get("slow_cmd_runtime_secs")
            if not isinstance(val, (int, float)) or isinstance(val, bool) or not 0 < val < 300:
                errors.append("claude.five_min_cache_gate.slow_cmd_runtime_secs must be a number in (0, 300)")
    if "effort" in harness:
        errors.append("claude.effort is not supported: effort belongs to the role definition")
    window = harness.get("auto_compact_window")
    if window is not None and (not isinstance(window, int) or isinstance(window, bool) or window < 100000):
        errors.append("claude.auto_compact_window must be an integer >= 100000")
    coord_window = harness.get("coordinator_compact_window")
    if coord_window is not None and (
        not isinstance(coord_window, int) or isinstance(coord_window, bool) or not 100000 <= coord_window < (window or 1 << 60)
    ):
        errors.append("claude.coordinator_compact_window must be an integer >= 100000 and below auto_compact_window")
    cap = harness.get("weekly_cap_pct")
    if cap is not None and (not isinstance(cap, (int, float)) or isinstance(cap, bool) or not 0 < cap < 100):
        errors.append("claude.weekly_cap_pct must be a number in (0, 100)")
    ratio = harness.get("auto_compact_trigger_ratio")
    if ratio is not None and (not isinstance(ratio, (int, float)) or isinstance(ratio, bool) or not 0 < ratio <= 1):
        errors.append("claude.auto_compact_trigger_ratio must be a number in (0, 1]")
    for name, spec in roles.items():
        if "claude" not in spec.get("harnesses", []):
            if "claude_agent" in spec or "claude_skill" in spec:
                errors.append(f"role {name} defines Claude entries without the claude harness")
            continue
        agent = spec.get("claude_agent")
        skill = spec.get("claude_skill")
        if agent is None and isinstance(skill, dict):
            # A skill-only role (no subagent) runs inline in the invoking session.
            if skill.get("context") != "inline":
                errors.append(f"role {name} has no claude_agent, so its claude_skill must be inline")
            for key in ("description", "instruction"):
                if key in skill and (not isinstance(skill[key], str) or not skill[key].strip()):
                    errors.append(f"{name}.claude_skill.{key} must be a non-empty string")
            if not isinstance(skill.get("model_invocable", False), bool):
                errors.append(f"{name}.claude_skill.model_invocable must be a boolean")
            check_name(skill.get("name"), skills, f"{name}.claude_skill.name")
            continue
        if not isinstance(agent, dict):
            errors.append(f"role {name} requires a claude_agent or an inline claude_skill")
            continue
        check_name(agent.get("name"), agents, f"{name}.claude_agent.name")
        description = agent.get("description", spec.get("description"))
        if not isinstance(description, str) or not description.strip():
            errors.append(f"{name}.claude_agent requires a description")
        tools = agent.get("tools")
        if not isinstance(tools, list) or not tools or not all(isinstance(t, str) and t.strip() for t in tools):
            errors.append(f"{name}.claude_agent.tools must be a non-empty list of tool names")
        isolation = agent.get("isolation")
        if isolation is not None and isolation != "worktree":
            errors.append(f"{name}.claude_agent.isolation must be 'worktree'")
        if agent.get("cache_ttl") not in (None, "5m", "1h"):
            errors.append(f"{name}.claude_agent.cache_ttl must be 5m or 1h")
        max_turns = agent.get("max_turns")
        if max_turns is not None and (not isinstance(max_turns, int) or isinstance(max_turns, bool) or max_turns <= 0):
            errors.append(f"{name}.claude_agent.max_turns must be a positive integer")
        errors.extend(_validate_claude_effort(name, spec, agent))
        if name == "chief-scientist":
            stages = spec.get("stage_models")
            if not isinstance(stages, dict) or not {"s2", "s3", "s4"}.issubset(stages):
                errors.append("chief-scientist requires Claude models for stages s2, s3 and s4")
        if "claude_skill" in spec:
            skill = spec["claude_skill"]
            if not isinstance(skill, dict) or skill.get("context") not in ("inline", "fork"):
                errors.append(f"{name}.claude_skill requires context inline or fork")
            else:
                check_name(skill.get("name"), skills, f"{name}.claude_skill.name")
    return errors


def _validate_claude_effort(name: str, spec: dict[str, Any], agent: dict[str, Any]) -> list[str]:
    """Every effort Claude can read from a role: ``effort``, ``effort_opt_in``, the agent's override and stages."""
    errors: list[str] = []
    if agent.get("effort") is None and spec.get("effort") is None:
        errors.append(f"role {name} requires a valid Claude effort")
    found = {key: spec[key] for key in ("effort", "effort_opt_in") if key in spec}
    if "effort" in agent:
        found["claude_agent.effort"] = agent["effort"]
    stage_effort = agent.get("stage_effort", {})
    if not isinstance(stage_effort, dict):
        errors.append(f"{name}.claude_agent.stage_effort must be an object")
    else:
        for stage, value in stage_effort.items():
            found[f"claude_agent.stage_effort.{stage}"] = value
            if stage not in (spec.get("stage_models") or {}):
                errors.append(f"{name}.claude_agent.stage_effort.{stage} is not a stage of the role")
    errors += [
        f"{name}.{key} must be one of {', '.join(CLAUDE_EFFORTS)}"
        for key, value in found.items()
        if value not in CLAUDE_EFFORTS
    ]
    return errors


def _validate_weight_override(hname: str, m_id: str, override: Any, hspec: dict[str, Any]) -> list[str]:
    """A profile ``token_weights`` override: a subset of the harness's weight keys with positive values."""
    field = f"harness {hname} model_session_profiles.{m_id}.token_weights"
    base = hspec.get("token_weights") or {}
    if not isinstance(override, dict) or not override:
        return [f"{field} must be a non-empty object"]
    errors = [f"{field}.{k} is not a harness token_weights key" for k in override if k not in base]
    errors += [
        f"{field}.{k} must be positive number"
        for k, v in override.items()
        if not isinstance(v, (int, float)) or isinstance(v, bool) or v <= 0
    ]
    return errors


def validate_registry(doc: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    harnesses = doc.get("harnesses") or {}
    tiers = doc.get("tiers") or {}
    roles = doc.get("roles") or {}
    if "claude" in harnesses:
        errors.extend(_validate_claude(harnesses["claude"], roles))
    for hname, hspec in harnesses.items():
        if "cache_model" in hspec and hspec["cache_model"] not in CACHE_MODELS:
            errors.append(f"harness {hname} cache_model must be one of {sorted(CACHE_MODELS)}")
        ratio = hspec.get("weekly_window_ratio", 1)
        if not isinstance(ratio, (int, float)) or isinstance(ratio, bool) or ratio <= 0:
            errors.append(f"harness {hname} weekly_window_ratio must be a positive number")
        for map_key in ("quota_pts_per_mwtok", "projected_session_pts"):
            if map_key in hspec and hspec[map_key] is not None:
                if not isinstance(hspec[map_key], dict):
                    errors.append(f"harness {hname} {map_key} must be an object")
                else:
                    for fam, val in hspec[map_key].items():
                        if not isinstance(val, (int, float)) or isinstance(val, bool) or val <= 0:
                            errors.append(f"harness {hname} {map_key}.{fam} must be positive number")
        profiles = hspec.get("model_session_profiles")
        if profiles is not None:
            if not isinstance(profiles, dict):
                errors.append(f"harness {hname} model_session_profiles must be an object")
            else:
                req_fields = (
                    "quota_pts_per_mwtok",
                    "target_warmup_ctx",
                    "min_restart_ctx",
                    "target_ctx",
                    "max_ctx",
                    "long_cmd_ctx_gate",
                )
                for m_id, prof in profiles.items():
                    if not isinstance(prof, dict):
                        errors.append(f"harness {hname} model_session_profiles.{m_id} must be an object")
                        continue
                    if "token_weights" in prof:
                        errors.extend(_validate_weight_override(hname, m_id, prof["token_weights"], hspec))
                    if "eoq" in prof:
                        eoq = prof["eoq"]
                        inputs = ("warmup_ctx", "delta", "out_per_turn")
                        optional = ("warmup_turns", "handoff_out", "price_cliff_ctx", "handoff_reserve_ctx")
                        checks = [(f"eoq.{k}", eoq.get(k) if isinstance(eoq, dict) else None) for k in inputs]
                        if isinstance(eoq, dict):
                            checks += [(f"eoq.{k}", eoq[k]) for k in optional if k in eoq]
                        checks.append(("long_cmd_ctx_gate", prof.get("long_cmd_ctx_gate")))
                        for fk, val in checks:
                            if not isinstance(val, (int, float)) or isinstance(val, bool) or val <= 0:
                                errors.append(f"harness {hname} model_session_profiles.{m_id}.{fk} must be positive number")
                        if isinstance(eoq, dict) and "handoff_reserve_ctx" in eoq:
                            reserve, cliff = eoq["handoff_reserve_ctx"], eoq.get("price_cliff_ctx")
                            if not isinstance(cliff, (int, float)) or not isinstance(reserve, (int, float)) or reserve >= cliff:
                                errors.append(
                                    f"harness {hname} model_session_profiles.{m_id}.eoq.handoff_reserve_ctx "
                                    "must be below price_cliff_ctx"
                                )
                        if isinstance(eoq, dict) and eoq.get("cache_ttl", "5m") not in ("5m", "1h"):
                            errors.append(f"harness {hname} model_session_profiles.{m_id}.eoq.cache_ttl must be 5m or 1h")
                        weights = hspec.get("token_weights")
                        defaults = hspec.get("eoq_defaults")
                        if not isinstance(weights, dict) or not {"write", "write_1h", "cache_read", "output"}.issubset(weights):
                            errors.append(f"harness {hname} EOQ profiles require token_weights write/write_1h/cache_read/output")
                        if not isinstance(defaults, dict) or not {"warmup_turns", "handoff_out"}.issubset(defaults):
                            errors.append(f"harness {hname} EOQ profiles require eoq_defaults warmup_turns/handoff_out")
                        continue
                    for o_role, over in (prof.get("role_overrides") or {}).items():
                        sizes = [over.get(k) for k in ("min_restart_ctx", "target_ctx", "max_ctx")]
                        if o_role not in roles or None in sizes or sizes != sorted(sizes):
                            errors.append(
                                f"harness {hname} model_session_profiles.{m_id}.role_overrides.{o_role} needs a known role "
                                "and min_restart_ctx <= target_ctx <= max_ctx"
                            )
                    for fk in req_fields:
                        val = prof.get(fk)
                        if not isinstance(val, (int, float)) or isinstance(val, bool) or val <= 0:
                            errors.append(f"harness {hname} model_session_profiles.{m_id}.{fk} must be positive number")
                    if (
                        isinstance(prof.get("min_restart_ctx"), (int, float))
                        and isinstance(prof.get("target_ctx"), (int, float))
                        and isinstance(prof.get("max_ctx"), (int, float))
                        and not (prof["min_restart_ctx"] <= prof["target_ctx"] <= prof["max_ctx"])
                    ):
                        errors.append(
                            f"harness {hname} model_session_profiles.{m_id} must satisfy min_restart_ctx <= target_ctx <= max_ctx"
                        )
    for tier_name, tier in tiers.items():
        for harness in harnesses:
            models = (tier.get("models") or {}).get(harness)
            if not isinstance(models, list) or not models or not all(isinstance(m, str) and m.strip() for m in models):
                errors.append(f"tier {tier_name} has no models for harness {harness}")
    for role_name, role in roles.items():
        tier = role.get("tier")
        if tier is not None and tier not in tiers:
            errors.append(f"role {role_name} references unknown tier {tier}")
        if role.get("model_check") not in MODEL_CHECKS:
            errors.append(f"role {role_name} has invalid model_check {role.get('model_check')!r}")
        for harness in role.get("harnesses") or []:
            if harness not in harnesses:
                errors.append(f"role {role_name} references unknown harness {harness}")
        if not isinstance(role.get("swarm_member", False), bool):
            errors.append(f"role {role_name} swarm_member must be a boolean")
        if not (REPO_ROOT / str(role.get("doc", ""))).is_file():
            errors.append(f"role {role_name} doc {role.get('doc')} does not exist")
        model_opt_in = role.get("model_opt_in")
        if model_opt_in is not None:
            if not isinstance(model_opt_in, dict):
                errors.append(f"role {role_name} model_opt_in must be an object")
            else:
                for h, m_id in model_opt_in.items():
                    if h not in harnesses:
                        errors.append(f"role {role_name} model_opt_in unknown harness {h}")
                    elif not isinstance(m_id, str) or not m_id.strip():
                        errors.append(f"role {role_name} model_opt_in.{h} must be non-empty string")
        stage_models = role.get("stage_models")
        if stage_models is not None:
            if not isinstance(stage_models, dict):
                errors.append(f"role {role_name} stage_models must be an object")
            else:
                for st_name, st_spec in stage_models.items():
                    if not isinstance(st_spec, dict) or "default" not in st_spec:
                        errors.append(f"role {role_name} stage_models.{st_name} requires default mapping")
                        continue
                    for slot in ("default", "opt_in"):
                        slot_map = st_spec.get(slot)
                        if "claude" in role.get("harnesses", []):
                            model = slot_map.get("claude") if isinstance(slot_map, dict) else None
                            if not isinstance(model, str) or not model.strip():
                                errors.append(f"role {role_name} stage {st_name} requires a {slot} model for claude")
                        if slot_map is None:
                            continue
                        if not isinstance(slot_map, dict):
                            errors.append(f"role {role_name} stage_models.{st_name}.{slot} must be an object")
                            continue
                        for h in slot_map:
                            if h not in harnesses:
                                errors.append(f"role {role_name} stage_models.{st_name}.{slot} unknown harness {h}")
    return errors


def role(name: str) -> dict[str, Any]:
    roles = load_registry()["roles"]
    if name not in roles:
        raise KeyError(f"unknown role {name!r}; known: {', '.join(sorted(roles))}")
    return roles[name]


def claude_effort(role_name: str, stage: str | None = None, opt_in: bool = False) -> str | None:
    """Claude Code effort for a role, read from its definition only (``None`` when it registers none).

    A stage listed in ``claude_agent.stage_effort`` fixes its effort, opted in or not. Otherwise ``effort_opt_in``
    applies when opted in, else ``claude_agent.effort``, else the role's ``effort``. No stage means ``s2``.
    """
    spec = role(role_name)
    agent = spec.get("claude_agent") or {}
    stages = spec.get("stage_models")
    if isinstance(stages, dict):
        key = (stage or "s2").lower()
        if key not in stages:
            raise KeyError(f"role {role_name!r} has no stage {key!r}; known: {', '.join(sorted(stages))}")
        if effort := (agent.get("stage_effort") or {}).get(key):
            return str(effort)
    if opt_in and spec.get("effort_opt_in"):
        return str(spec["effort_opt_in"])
    effort = agent.get("effort") or spec.get("effort")
    return str(effort) if effort else None


def claude_settings(role_name: str) -> set[tuple[str, str]]:
    """Every ``(model, effort)`` a Claude dispatch of the role may use: default, each stage and opt-ins."""
    spec = load_registry()["roles"].get(role_name) or {}
    if "claude_agent" not in spec:
        return set()
    return {
        (resolve_model(role_name, "claude", stage=stage, opt_in=opt_in), str(claude_effort(role_name, stage, opt_in)))
        for stage in (None, *(spec.get("stage_models") or {}))
        for opt_in in (False, True)
    }


def tier_models(role_name: str, harness: str = DEFAULT_HARNESS) -> list[str]:
    tier = role(role_name).get("tier")
    if tier is None:
        return []
    return list(load_registry()["tiers"][tier]["models"][harness])


def apply_effort(model: str, effort: str | None, harness: str) -> str:
    style = load_registry()["harnesses"][harness]["effort_style"]
    if style == "model-suffix" and effort:
        return f"{model}-{effort}"
    return model


def harness_docs(role_name: str, harness: str) -> list[str]:
    """Harness documents a role reads: swarm members only the short member document, other roles both."""
    spec = load_registry()["harnesses"][harness]
    member = spec.get("member_doc")
    if not member:
        return [spec["doc"]]
    return [member] if role(role_name).get("swarm_member") else [member, spec["doc"]]


def resolve_model(
    role_name: str,
    harness: str = DEFAULT_HARNESS,
    effort: str | None = None,
    stage: str | None = None,
    opt_in: bool = False,
) -> str:
    """Return the preferred model ID for ``role_name`` on ``harness`` (effort/stage applied when configured)."""
    spec = role(role_name)
    stage_models = spec.get("stage_models")
    if isinstance(stage_models, dict) and (stage is not None or opt_in):
        st_key = (stage or "s2").lower()
        if st_key not in stage_models:
            raise KeyError(f"role {role_name!r} has no stage {st_key!r}; known: {', '.join(sorted(stage_models))}")
        st_spec = stage_models[st_key]
        slot = "opt_in" if opt_in and st_spec.get("opt_in") else "default"
        chosen = st_spec[slot].get(harness)
        if not chosen:
            raise KeyError(f"role {role_name!r} stage {st_key!r} has no {slot} model for harness {harness!r}")
        return str(chosen)
    if opt_in and effort is None:
        model_opt_in = spec.get("model_opt_in")
        if isinstance(model_opt_in, dict) and model_opt_in.get(harness):
            return str(model_opt_in[harness])
    models = tier_models(role_name, harness)
    if not models:
        raise KeyError(f"role {role_name!r} has no model tier")
    if effort is None and isinstance(stage_models, dict) and "s2" in stage_models:
        default_s2 = stage_models["s2"].get("default", {}).get(harness)
        if default_s2:
            return str(default_s2)
    chosen_effort = effort or (spec.get("effort_opt_in") if opt_in else None) or spec.get("effort")
    return apply_effort(models[0], chosen_effort, harness)


def allowed_stage_models(role_name: str, harness: str = DEFAULT_HARNESS, stage: str | None = None) -> list[str]:
    """Return ordered unique exact model IDs configured in ``stage_models`` (all stages or one stage)."""
    stage_models = role(role_name).get("stage_models")
    if not isinstance(stage_models, dict):
        return []
    keys = [stage.lower()] if stage else list(stage_models.keys())
    found: list[str] = []
    for st_key in keys:
        st_spec = stage_models.get(st_key)
        if not isinstance(st_spec, dict):
            continue
        for slot in ("default", "opt_in"):
            val = (st_spec.get(slot) or {}).get(harness)
            if val and val not in found:
                found.append(str(val))
    return found


def tier_prefixes(role_name: str, harness: str = DEFAULT_HARNESS, *, all_tier_models: bool = False) -> list[str]:
    """Model-ID prefixes accepted for any effort of the role's tier."""
    models = tier_models(role_name, harness)
    if not models:
        return []
    style = load_registry()["harnesses"][harness]["effort_style"]
    selected = models if all_tier_models else [models[0]]
    return [f"{m}-" for m in selected] if style == "model-suffix" else list(selected)


def weekly_window_ratio(harness: str) -> float:
    """5-hour quota points that one weekly point is worth on ``harness``."""
    return float(load_registry()["harnesses"][harness]["weekly_window_ratio"])


def resolve_role_name(name: str) -> str | None:
    """The registry role for its own key or its Claude agent name, with or without the prefix; None if neither."""
    for role_name, spec in load_registry()["roles"].items():
        agent = (spec.get("claude_agent") or {}).get("name")
        if name == role_name or (agent and name in (agent, agent.removeprefix("arkhe-claude-"))):
            return role_name
    return None


def role_for_member(member_name: str) -> str:
    normalized = member_name.lower()
    roles = load_registry()["roles"]
    for role_name, spec in roles.items():
        if normalized in spec.get("member_names", []) or normalized == spec.get("claude_agent", {}).get("name"):
            return role_name
    for role_name, spec in roles.items():
        if any(normalized.startswith(p) for p in spec.get("member_prefixes", [])) or any(
            normalized.endswith(s) for s in spec.get("member_suffixes", [])
        ):
            return role_name
    return "implementation-worker"


def check_model(
    member_name: str,
    model: str,
    harness: str = DEFAULT_HARNESS,
    strict: bool = True,
    stage: str | None = None,
) -> tuple[bool, str]:
    """Check ``model`` against the role inferred from ``member_name``.

    ``strict`` applies the role's ``model_check`` (``exact`` pins the resolved default-effort ID or
    configured ``stage_models`` set); non-strict mode accepts any effort of the role's tier family.
    """
    role_name = role_for_member(member_name)
    spec = role(role_name)
    check = spec.get("model_check")
    if check == "none":
        return True, f"role {role_name} is exempt from model checks"
    stage_allowed = allowed_stage_models(role_name, harness, stage=stage)
    if strict and check == "exact":
        if stage_allowed:
            if model in stage_allowed:
                return True, "ok"
            return False, f"expected one of {', '.join(stage_allowed)}, got {model}"
        expected = resolve_model(role_name, harness)
        return model == expected, f"expected {expected}, got {model}"
    if stage_allowed and model in stage_allowed:
        return True, "ok"
    model_opt_in = (spec.get("model_opt_in") or {}).get(harness)
    if model_opt_in and model == model_opt_in:
        return True, "ok"
    prefixes = tier_prefixes(role_name, harness, all_tier_models=bool(stage_allowed))
    if any(model.startswith(p) for p in prefixes):
        return True, "ok"
    allowed_desc = " or ".join(prefixes)
    if model_opt_in:
        allowed_desc = f"{allowed_desc} (or opt-in {model_opt_in})"
    return False, f"{role_name} model must start with {allowed_desc}, got {model}"


def quota_pool_prefix(harness: str = DEFAULT_HARNESS) -> str | None:
    return load_registry()["harnesses"][harness].get("quota_pool_prefix")


def active_quota_model_prefixes(harness: str = DEFAULT_HARNESS) -> tuple[str, ...]:
    """Return unique model-family prefixes configured across tiers for ``harness``."""
    reg = load_registry()
    pool = reg["harnesses"].get(harness, {}).get("quota_pool_prefix") or ""
    found: list[str] = []
    for tier in (reg.get("tiers") or {}).values():
        for m in (tier.get("models") or {}).get(harness) or []:
            ms = str(m).lower()
            if pool and not ms.startswith(pool.lower()):
                continue
            if ms not in found:
                found.append(ms)
    return tuple(found)


UNKNOWN_FAMILY = "unknown"
LEGACY_DEFAULT_FAMILY = "helium"  # quota and session lookups price an unrecognised model like helium


def model_family(model: str) -> str:
    """Model family keyword in ``model``, or ``"unknown"`` (callers must not guess a family)."""
    low = model.lower()
    for fam in ("carbon", "neon", "helium", "hydrogen", "opus", "sonnet", "haiku"):
        if fam in low:
            return fam
    return UNKNOWN_FAMILY


def _priced_family(model: str) -> str:
    fam = model_family(model)
    return LEGACY_DEFAULT_FAMILY if fam == UNKNOWN_FAMILY else fam


CACHE_MODELS = {"soft", "hard"}


def cache_model(harness: str = DEFAULT_HARNESS) -> str:
    """``soft`` (retention decays with idle time) or ``hard`` (cache expires at its TTL)."""
    return str(load_registry()["harnesses"][harness]["cache_model"])


def merge_weights(harness_spec: dict[str, Any], profile: dict[str, Any] | None = None) -> dict[str, float]:
    """Harness ``token_weights`` with a session profile's override applied (uncached input = 1)."""
    merged = {**harness_spec["token_weights"], **((profile or {}).get("token_weights") or {})}
    return {k: float(v) for k, v in merged.items()}


def token_weights(harness: str = DEFAULT_HARNESS, model: str | None = None) -> dict[str, float]:
    """Token weights for ``model`` on ``harness``; no model, or an unknown one, gets the harness default.

    The profile is the one named ``model``, else the one named after its model family.
    """
    spec = load_registry()["harnesses"][harness]
    profiles = spec.get("model_session_profiles") or {}
    profile = None
    if model:
        profile = profiles.get(model.lower()) or profiles.get(model_family(model))
    return merge_weights(spec, profile)


def quota_pts_per_mwtok(model: str, harness: str = DEFAULT_HARNESS) -> float:
    """Calibrated quota percentage points burned per 1M weighted tokens (unc + 0.05*cache + 3*out)."""
    table = load_registry()["harnesses"].get(harness, {}).get("quota_pts_per_mwtok") or {}
    defaults = {"helium": 4.9, "hydrogen": 4.9, "neon": 9.7, "carbon": 51.3}
    fam = _priced_family(model)
    val = table.get(fam, defaults.get(fam, 4.9))
    return float(val)


def projected_session_pts(model: str, harness: str = DEFAULT_HARNESS) -> int:
    """Estimated quota percentage points required for a single bounded session on ``model``."""
    table = load_registry()["harnesses"].get(harness, {}).get("projected_session_pts") or {}
    defaults = {"helium": 6, "hydrogen": 6, "neon": 10, "carbon": 30}
    fam = _priced_family(model)
    val = table.get(fam, defaults.get(fam, 6))
    return int(val)


def eoq_bounds(eoq: dict[str, Any], weights: dict[str, Any], defaults: dict[str, Any] | None = None) -> dict[str, Any]:
    """Derive session bounds from EOQ inputs (docs/instructions/design/token-efficiency-strategy.md §2.1).

    F = w_write X + k_w X / (2C) + w_o (k_w O + O_handoff), W* = sqrt(2 C F Δ),
    S_min = X + W*/2, S* = X + W*, S_max = min(X + 3W*/2, price cliff); context values round to 5K.
    A price cliff that binds S_max also keeps S* ``handoff_reserve_ctx`` below it, so a hand-over fits.
    ``cache_ttl: "1h"`` selects the 1-hour cache-write weight. Pass ``merge_weights`` for the profile.
    """
    defaults = defaults or {}
    x = float(eoq["warmup_ctx"])
    delta = float(eoq["delta"])
    out = float(eoq["out_per_turn"])
    turns = float(eoq.get("warmup_turns", defaults["warmup_turns"]))
    handoff = float(eoq.get("handoff_out", defaults["handoff_out"]))
    w_write = float(weights["write_1h"] if eoq.get("cache_ttl") == "1h" else weights["write"])
    c = 1.0 / float(weights["cache_read"])
    fixed = w_write * x + 0.5 * turns * x / c + float(weights["output"]) * (turns * out + handoff)
    w_star = (2.0 * c * fixed * delta) ** 0.5
    s_star = x + w_star
    s_max = x + 1.5 * w_star
    if (cliff := eoq.get("price_cliff_ctx")) and s_max > float(cliff):
        s_max = float(cliff)
        s_star = min(s_star, s_max - float(eoq.get("handoff_reserve_ctx", 0)))

    def r5k(v: float) -> int:
        return int(round(v / 5000.0)) * 5000

    return {
        "fixed_cost_wtok": int(round(fixed)),
        "eoq_turns": int(round(w_star / delta)),
        "target_warmup_ctx": int(x),
        "min_restart_ctx": r5k(x + 0.5 * w_star),
        "target_ctx": r5k(s_star),
        "max_ctx": r5k(s_max),
    }


def _resolve_profile(harness_spec: dict[str, Any], profile: dict[str, Any], ttl: str | None = None) -> dict[str, Any]:
    out = dict(profile)
    if isinstance(profile.get("eoq"), dict):
        eoq = dict(profile["eoq"])
        if ttl:
            eoq["cache_ttl"] = ttl
            out["eoq"] = eoq
        out.update(eoq_bounds(eoq, merge_weights(harness_spec, profile), harness_spec.get("eoq_defaults")))
    return out


def role_cache_ttl(role_name: str, harness: str = "claude") -> str | None:
    """Prompt-cache TTL a role's agent requests on ``harness`` (``None`` = harness default)."""
    spec = load_registry()["roles"].get(role_name) or {}
    return (spec.get(f"{harness}_agent") or {}).get("cache_ttl")


def _for_role(bounds: dict[str, Any], role: str | None) -> dict[str, Any]:
    base = {k: v for k, v in bounds.items() if k != "role_overrides"}
    return {**base, **((bounds.get("role_overrides") or {}).get(role or "") or {})}


def session_bounds(
    model: str, harness: str = DEFAULT_HARNESS, ttl: str | None = None, role: str | None = None
) -> dict[str, Any]:
    """Return EOQ session token bounds and cost profile for ``model`` on ``harness``.

    ``role`` applies the profile's ``role_overrides`` where two roles of different size share one model.

    ``ttl`` ("5m" or "1h") overrides an EOQ profile's ``cache_ttl``, selecting its cache-write weight.
    """
    spec = load_registry()["harnesses"].get(harness, {})
    profiles = spec.get("model_session_profiles") or {}
    if model in profiles:
        return _for_role(_resolve_profile(spec, profiles[model], ttl), role)
    low = model.lower()
    for key, val in profiles.items():
        if key.lower() == low:
            return _for_role(_resolve_profile(spec, val, ttl), role)
    # Fall back to the first profile sharing the same model family if effort suffix differs.
    fam = _priced_family(model)
    for key, val in profiles.items():
        if fam in key.lower():
            return _for_role(_resolve_profile(spec, val, ttl), role)
    return {
        "quota_pts_per_mwtok": quota_pts_per_mwtok(model, harness),
        "target_warmup_ctx": 60000,
        "min_restart_ctx": 110000,
        "target_ctx": 160000,
        "max_ctx": 300000,
        "long_cmd_ctx_gate": 80000,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_model = sub.add_parser("model", help="print the preferred model ID for a role")
    p_model.add_argument("role")
    p_model.add_argument("--harness", default=DEFAULT_HARNESS)
    p_model.add_argument("--effort")
    p_model.add_argument("--stage", help="optional milestone stage profile (e.g. s2, s3, s4)")
    p_model.add_argument("--opt-in", action="store_true", help="select the stage opt-in model when configured")
    p_role = sub.add_parser("role-of", help="print the role inferred from a swarm member name")
    p_role.add_argument("member")
    p_list = sub.add_parser("list", help="list roles with their tier and resolved model")
    p_list.add_argument("--harness", default=DEFAULT_HARNESS)
    p_bounds = sub.add_parser("bounds", help="print EOQ session token bounds for a model")
    p_bounds.add_argument("model")
    p_bounds.add_argument("--harness", default=DEFAULT_HARNESS)
    p_bounds.add_argument("--ttl", choices=("5m", "1h"), help="prompt-cache TTL for EOQ profiles (default: profile's)")
    p_bounds.add_argument("--role", help="apply the role's override where two roles share a model")
    args = parser.parse_args(argv)

    try:
        if args.cmd == "model":
            print(resolve_model(args.role, args.harness, args.effort, stage=args.stage, opt_in=args.opt_in))
        elif args.cmd == "role-of":
            print(role_for_member(args.member))
        elif args.cmd == "bounds":
            print(json.dumps(session_bounds(args.model, args.harness, args.ttl, args.role), sort_keys=True))
        else:
            for name, spec in load_registry()["roles"].items():
                if args.harness not in spec.get("harnesses", []):
                    continue
                model = resolve_model(name, args.harness) if spec.get("tier") else "-"
                print(f"{name}\t{spec.get('tier') or '-'}\t{model}\t{spec['doc']}")
    except (KeyError, ValueError) as exc:
        print(f"AGENT_ROLES_FAIL {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
