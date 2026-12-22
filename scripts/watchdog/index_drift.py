"""CodeGraph index-stamp drift shared by the Claude and Antigravity preflights (E)."""

from __future__ import annotations

import subprocess
from typing import Callable

MARKDOWN_SUFFIXES = (".md", ".markdown")


def drift_is_markdown_only(git: Callable[..., subprocess.CompletedProcess[str]], stamp: str, head: str = "main") -> bool:
    """True when every path changed between ``stamp`` and ``head`` is Markdown; False if either is unresolvable.

    ``git`` runs one git command in the repository. Renames are split so a source renamed to ``.md`` counts.
    """
    if not stamp or stamp.startswith("-") or git("rev-parse", "--verify", "--quiet", f"{stamp}^{{commit}}").returncode:
        return False
    diff = git("diff", "--name-only", "--no-renames", "-z", stamp, head, "--")
    if diff.returncode:
        return False
    return all(path.lower().endswith(MARKDOWN_SUFFIXES) for path in diff.stdout.split("\0") if path)
