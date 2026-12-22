#!/usr/bin/env python3
"""Verify that strategy §5 profile tables match ``agent_roles.session_bounds``.

Exits non-zero with ``STRATEGY_TABLE_FAIL`` lines when any documented bound drifts from the
registry (``docs/instructions/agent_roles.json``).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Any

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))
import agent_roles  # noqa: E402

STRATEGY_PATH = SCRIPTS_DIR.parent / "docs" / "instructions" / "design" / "token-efficiency-strategy.md"
_K_RE = re.compile(r"([\d.]+)\s*K\b", re.IGNORECASE)
_INT_RE = re.compile(r"(\d[\d,]*)")


def _parse_k(cell: str) -> int | None:
    m = _K_RE.search(cell)
    return int(round(float(m.group(1)) * 1000)) if m else None


def _parse_int(cell: str) -> int | None:
    cleaned = cell.replace("`", "").replace("~", "").strip()
    m = _INT_RE.search(cleaned)
    return int(m.group(1).replace(",", "")) if m else None


def _parse_table(text: str, heading: str) -> list[list[str]]:
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line.strip().startswith(heading)), None)
    if start is None:
        return []
    rows: list[list[str]] = []
    in_table = False
    for line in lines[start + 1:]:
        stripped = line.strip()
        if stripped.startswith("### ") or stripped.startswith("## "):
            break
        if stripped.startswith("|") and stripped.endswith("|"):
            cells = [c.strip() for c in stripped.strip("|").split("|")]
            if all(set(c) <= {":", "-", " "} for c in cells):
                in_table = True
                continue
            if in_table:
                rows.append(cells)
        elif in_table and stripped:
            # Skip non-table paragraphs after a completed table if another table follows? Stop on blank+next.
            continue
    return rows


def check_strategy_tables(strategy_path: Path | None = None, registry: dict[str, Any] | None = None) -> list[str]:
    """Return a list of drift errors between strategy §5 tables and ``agent_roles`` bounds."""
    path = strategy_path or STRATEGY_PATH
    text = path.read_text(encoding="utf-8")
    reg = registry if registry is not None else agent_roles.load_registry()
    errors: list[str] = []

    # §5.3 Claude Code Profiles (strict match against agent_roles.eoq_bounds).
    claude_rows = _parse_table(text, "### 5.3 ")
    claude_data_rows = [r for r in claude_rows if len(r) == 11 and r[0].lower() in ("haiku", "sonnet", "opus")]
    if not claude_data_rows:
        errors.append("§5.3 Claude Code profile table not found or empty")
    for r in claude_data_rows:
        model, roles, ttl = r[0].lower(), r[1], r[2].strip().lower()
        x_doc, d_doc, o_doc = _parse_k(r[3]), _parse_k(r[4]), _parse_int(r[5])
        f_doc, n_doc = _parse_k(r[6]), _parse_int(r[7])
        smin_doc, sstar_doc, smax_doc = _parse_k(r[8]), _parse_k(r[9]), _parse_k(r[10])
        hspec = reg["harnesses"]["claude"]
        prof = hspec["model_session_profiles"][model]
        eoq = dict(prof["eoq"])
        eoq["cache_ttl"] = ttl
        b = agent_roles.eoq_bounds(eoq, agent_roles.merge_weights(hspec, prof), hspec.get("eoq_defaults"))
        f_exp_k = int(round(b["fixed_cost_wtok"] / 1000.0)) * 1000
        tag = f"§5.3 {model} ({roles}, {ttl})"
        checks = [
            ("X", x_doc, b["target_warmup_ctx"]),
            ("delta", d_doc, int(eoq["delta"])),
            ("out", o_doc, int(eoq["out_per_turn"])),
            ("F", f_doc, f_exp_k),
            ("N*", n_doc, b["eoq_turns"]),
            ("S_min", smin_doc, b["min_restart_ctx"]),
            ("S*", sstar_doc, b["target_ctx"]),
            ("S_max", smax_doc, b["max_ctx"]),
        ]
        for label, got, exp in checks:
            if got != exp:
                errors.append(f"{tag} {label}: strategy={got} != registry={exp}")

    # §5.1 Antigravity Profiles: fail on unknown/retired model IDs and require every registry profile.
    ag_spec = reg["harnesses"]["antigravity"]
    ag_profiles = ag_spec.get("model_session_profiles") or {}
    ag_rows = _parse_table(text, "### 5.1 ")
    if not ag_rows:
        errors.append("§5.1 Antigravity profile table not found or empty")
    seen_ag: set[str] = set()
    primary_matched: set[str] = set()
    for r in ag_rows:
        if len(r) < 11:
            continue
        model_id = r[0].replace("`", "").strip()
        role_label = r[1]
        tag = f"§5.1 {model_id} ({role_label})"
        if model_id not in ag_profiles:
            errors.append(f"{tag}: model ID not in agent_roles.json harnesses.antigravity.model_session_profiles")
            continue
        seen_ag.add(model_id)
        prof = ag_profiles[model_id]
        try:
            rate_doc = float(r[2].replace("`", "").strip())
        except ValueError:
            errors.append(f"{tag} rate: unparseable value {r[2]!r}")
            continue
        x_doc = _parse_k(r[5])
        smin_doc, sstar_doc, smax_doc = _parse_k(r[8]), _parse_k(r[9]), _parse_k(r[10])
        if abs(rate_doc - float(prof["quota_pts_per_mwtok"])) > 1e-6:
            errors.append(f"{tag} rate: strategy={rate_doc} != registry={prof['quota_pts_per_mwtok']}")
        # Role-variant rows (e.g. Verifier on gemini-helium-medium) share rate and S_max with the registry
        # profile, while each profile's primary row must match all five bounds (rate, X, S_min, S*, S_max).
        if "verifier" in role_label.lower():
            if smax_doc != int(prof["max_ctx"]):
                errors.append(f"{tag} S_max: strategy={smax_doc} != registry={int(prof['max_ctx'])}")
            continue
        primary_matched.add(model_id)
        for label, got, exp in (
            ("X", x_doc, int(prof["target_warmup_ctx"])),
            ("S_min", smin_doc, int(prof["min_restart_ctx"])),
            ("S*", sstar_doc, int(prof["target_ctx"])),
            ("S_max", smax_doc, int(prof["max_ctx"])),
        ):
            if got != exp:
                errors.append(f"{tag} {label}: strategy={got} != registry={exp}")
    for model_id in sorted(ag_profiles):
        if model_id not in seen_ag:
            errors.append(f"§5.1 missing registered antigravity profile: {model_id}")
        elif model_id not in primary_matched:
            errors.append(f"§5.1 missing primary (non-variant) row for registered antigravity profile: {model_id}")
    return errors


def main() -> int:
    errs = check_strategy_tables()
    if errs:
        for e in errs:
            print(f"STRATEGY_TABLE_FAIL {e}", file=sys.stderr)
        return 1
    print("STRATEGY_TABLE_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
