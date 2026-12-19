#!/usr/bin/env python3
"""Reject vendor model IDs in shared policy and multi-harness role instructions."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = "docs/instructions/agent_roles.json"
COMMON_DOC = "docs/instructions/repo-common.md"
SCIENTIFIC_DOC = "docs/instructions/scientific-integrity.md"

# Keep vendor model-family names out of portable policy. Harness-only roles are excluded.
MODEL_PATTERNS = (
    re.compile(r"\bgemini-", re.IGNORECASE),
    re.compile(r"\b(?:opus|sonnet|haiku)\b|\bclaude-(?:\d|fable\b)", re.IGNORECASE),
    re.compile(r"\bcopilot-fusion-", re.IGNORECASE),
    re.compile(r"\bhydrafusion", re.IGNORECASE),
    re.compile(r"\b(?:hydrogen|helium|carbon|neon)\b", re.IGNORECASE),
)


def portable_documents(registry: dict[str, Any]) -> list[str]:
    docs = [COMMON_DOC, SCIENTIFIC_DOC]
    for role in registry.get("roles", {}).values():
        harnesses = role.get("harnesses", [])
        if len(harnesses) > 1:
            docs.append(str(role["doc"]))
    return list(dict.fromkeys(docs))


def violations(text: str) -> list[tuple[int, str]]:
    found = []
    for line_number, line in enumerate(text.splitlines(), start=1):
        if any(pattern.search(line) for pattern in MODEL_PATTERNS):
            found.append((line_number, line.strip()))
    return found


def _read(path: str, staged: bool) -> str:
    if not staged:
        return (ROOT / path).read_text(encoding="utf-8")
    result = subprocess.run(
        ["git", "-C", str(ROOT), "show", f":{path}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        raise ValueError(f"{path} must be staged for the architecture check")
    return result.stdout


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true", help="inspect registry and instruction files in the Git index")
    args = parser.parse_args(argv)
    try:
        registry = json.loads(_read(REGISTRY, args.staged))
        errors = []
        for path in portable_documents(registry):
            for line_number, line in violations(_read(path, args.staged)):
                errors.append(f"{path}:{line_number}: vendor model name in portable instructions: {line}")
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        print(f"INSTRUCTION_ARCHITECTURE_FAIL {exc}", file=sys.stderr)
        return 1
    if errors:
        print("\n".join(f"INSTRUCTION_ARCHITECTURE_FAIL {error}" for error in errors), file=sys.stderr)
        return 1
    print("OK: portable instructions contain no vendor model names.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
