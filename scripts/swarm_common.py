"""Shared paths and atomic JSON helpers for local Arkhe swarm tooling."""

from __future__ import annotations

import glob
import json
import os
from pathlib import Path
from typing import Any


DEFAULT_BRAIN_DIR = Path("/home/vscode/.gemini/antigravity-cli/brain")
DEFAULT_REPO_DIR = Path("/workspaces/arkhe")
WORKER_MODEL_PREFIX = "gemini-4-hydrogen-"
CHIEF_MODEL = "gemini-4-carbon-high"


def discover_latest_swarm_id(brain_dir: Path) -> str | None:
    """Find the most recently modified swarm coordinator conversation ID."""
    candidates = glob.glob(str(brain_dir / "*" / ".system_generated" / "swarm" / "members.json"))
    if not candidates:
        return None
    latest = max(candidates, key=os.path.getmtime)
    return Path(latest).parents[2].name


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
