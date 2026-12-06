#!/usr/bin/env python3
"""Resolve Arkhe agent roles and per-harness model IDs from docs/instructions/agent_roles.json.

CLI:
  python3 scripts/agent_roles.py model <role> [--harness antigravity] [--effort xhigh]
  python3 scripts/agent_roles.py role-of <member-name>
  python3 scripts/agent_roles.py list [--harness copilot]
"""

from __future__ import annotations

import argparse
import json
import sys
from functools import lru_cache
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
REGISTRY_PATH = REPO_ROOT / "docs" / "instructions" / "agent_roles.json"
DEFAULT_HARNESS = "antigravity"
MODEL_CHECKS = {"exact", "tier", "none"}


@lru_cache(maxsize=None)
def load_registry(path: Path = REGISTRY_PATH) -> dict[str, Any]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    errors = validate_registry(doc)
    if errors:
        raise ValueError("invalid agent registry: " + "; ".join(errors))
    return doc


def validate_registry(doc: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    harnesses = doc.get("harnesses") or {}
    tiers = doc.get("tiers") or {}
    roles = doc.get("roles") or {}
    for tier_name, tier in tiers.items():
        for harness in harnesses:
            models = (tier.get("models") or {}).get(harness)
            if not isinstance(models, list) or not models:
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
        if not (REPO_ROOT / str(role.get("doc", ""))).is_file():
            errors.append(f"role {role_name} doc {role.get('doc')} does not exist")
    return errors


def role(name: str) -> dict[str, Any]:
    roles = load_registry()["roles"]
    if name not in roles:
        raise KeyError(f"unknown role {name!r}; known: {', '.join(sorted(roles))}")
    return roles[name]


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


def resolve_model(role_name: str, harness: str = DEFAULT_HARNESS, effort: str | None = None) -> str:
    """Return the preferred model ID for ``role_name`` on ``harness`` (effort applied when encoded in the ID)."""
    models = tier_models(role_name, harness)
    if not models:
        raise KeyError(f"role {role_name!r} has no model tier")
    return apply_effort(models[0], effort or role(role_name).get("effort"), harness)


def tier_prefixes(role_name: str, harness: str = DEFAULT_HARNESS) -> list[str]:
    """Model-ID prefixes accepted for any effort of the role's tier (first tier model only)."""
    models = tier_models(role_name, harness)
    if not models:
        return []
    style = load_registry()["harnesses"][harness]["effort_style"]
    return [f"{models[0]}-"] if style == "model-suffix" else [models[0]]


def role_for_member(member_name: str) -> str:
    normalized = member_name.lower()
    roles = load_registry()["roles"]
    for role_name, spec in roles.items():
        if normalized in spec.get("member_names", []):
            return role_name
    for role_name, spec in roles.items():
        if any(normalized.startswith(p) for p in spec.get("member_prefixes", [])) or any(
            normalized.endswith(s) for s in spec.get("member_suffixes", [])
        ):
            return role_name
    return "implementation-worker"


def check_model(member_name: str, model: str, harness: str = DEFAULT_HARNESS, strict: bool = True) -> tuple[bool, str]:
    """Check ``model`` against the role inferred from ``member_name``.

    ``strict`` applies the role's ``model_check`` (``exact`` pins the resolved default-effort ID);
    non-strict mode only requires the role's tier family at any effort.
    """
    role_name = role_for_member(member_name)
    check = role(role_name).get("model_check")
    if check == "none":
        return True, f"role {role_name} is exempt from model checks"
    if strict and check == "exact":
        expected = resolve_model(role_name, harness)
        return model == expected, f"expected {expected}, got {model}"
    prefixes = tier_prefixes(role_name, harness)
    if any(model.startswith(p) for p in prefixes):
        return True, "ok"
    return False, f"{role_name} model must start with {' or '.join(prefixes)}, got {model}"


def quota_pool_prefix(harness: str = DEFAULT_HARNESS) -> str | None:
    return load_registry()["harnesses"][harness].get("quota_pool_prefix")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_model = sub.add_parser("model", help="print the preferred model ID for a role")
    p_model.add_argument("role")
    p_model.add_argument("--harness", default=DEFAULT_HARNESS)
    p_model.add_argument("--effort")
    p_role = sub.add_parser("role-of", help="print the role inferred from a swarm member name")
    p_role.add_argument("member")
    p_list = sub.add_parser("list", help="list roles with their tier and resolved model")
    p_list.add_argument("--harness", default=DEFAULT_HARNESS)
    args = parser.parse_args(argv)

    try:
        if args.cmd == "model":
            print(resolve_model(args.role, args.harness, args.effort))
        elif args.cmd == "role-of":
            print(role_for_member(args.member))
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
