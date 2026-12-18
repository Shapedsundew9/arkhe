"""Shared paths and atomic JSON helpers for local Arkhe swarm tooling."""

from __future__ import annotations

import glob
import json
import os
from pathlib import Path
from typing import Any


DEFAULT_BRAIN_DIR = Path("/home/vscode/.gemini/antigravity-cli/brain")
DEFAULT_REPO_DIR = Path("/workspaces/arkhe")


def discover_latest_swarm_id(brain_dir: Path) -> str | None:
    """Find the most recently modified swarm coordinator conversation ID."""
    candidates = glob.glob(str(brain_dir / "*" / ".system_generated" / "swarm" / "members.json"))
    if not candidates:
        return None
    latest = max(candidates, key=os.path.getmtime)
    return Path(latest).parents[2].name


def resolve_swarm_id(
    brain_dir: Path,
    raw_swarm_id: str | None,
    *,
    require_members: bool = False,
) -> str:
    """Resolve a full or unique prefix swarm ID under ``brain_dir`` (never silently matching a missing dir)."""
    if not raw_swarm_id:
        discovered = discover_latest_swarm_id(brain_dir)
        if not discovered:
            raise ValueError(f"no active swarm members.json found under {brain_dir}")
        return discovered

    candidate = raw_swarm_id.strip()
    exact_members = brain_dir / candidate / ".system_generated" / "swarm" / "members.json"
    if exact_members.is_file():
        return candidate

    matches = sorted(
        {
            Path(p).parents[2].name
            for p in glob.glob(str(brain_dir / f"{candidate}*" / ".system_generated" / "swarm" / "members.json"))
        }
    )
    if len(matches) == 1:
        return matches[0]
    if len(matches) > 1:
        raise ValueError(f"ambiguous swarm_id prefix {candidate!r} matches: {', '.join(matches)}")

    if require_members:
        raise ValueError(
            f"swarm_id {candidate!r} not found under {brain_dir} "
            f"(missing .system_generated/swarm/members.json)"
        )

    dir_matches = sorted(
        p.name for p in brain_dir.glob(f"{candidate}*") if p.is_dir()
    ) if brain_dir.is_dir() else []
    if len(dir_matches) == 1:
        return dir_matches[0]
    return candidate


def swarm_state_dir(swarm_id: str) -> Path:
    return Path(f"/tmp/arkhe_swarm_{swarm_id[:8]}")


def watchdog_state_path(swarm_id: str) -> Path:
    return Path(f"/tmp/arkhe_watchdog_state_{swarm_id[:8]}.json")


def load_json_file(path: Path, default: Any) -> Any:
    if not path.exists():
        return default
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return default


def save_json_atomic(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(data, sort_keys=True), encoding="utf-8")
    os.replace(temporary, path)
