"""Source files a shell command reads, for the CodeGraph and chief-read detectors (D, both harnesses)."""

from __future__ import annotations

import re
import shlex
from pathlib import Path

from .config import SHELL_READ_RE, WORKTREE_PREFIX_RE

CD_PREFIX_RE = re.compile(r"^(?:\s*cd\s+\S+\s*(?:&&|;))+")
_SOURCE_PATH = r"(?:[\w./~-]*/)?(?:src|tests)/[\w./-]+"
SOURCE_PATH_RE = re.compile(rf"(?<![\w-]){_SOURCE_PATH}")
# Editors that change the file their own text names; plain redirection counts only when it targets src/ or tests/.
SHELL_SOURCE_EDIT_RE = re.compile(
    r"\bsed\s+(?:-\w+\s+)*-\w*i|\bperl\s+-\w*i|open\([^)]*['\"][wa]\+?b?['\"]|\.write_(?:text|bytes)\(|\bgit\s+apply\b"
)
SOURCE_REDIRECT_RE = re.compile(rf">>?\s*['\"]?{_SOURCE_PATH}")
SEGMENT_END = {"|", "||", "&&", ";", "&"}
PATTERN_FIRST = {"grep", "rg", "sed"}  # the first operand is a pattern or script, not a file


def edits_source(cmd: str) -> bool:
    """True when a shell command writes a ``src/`` or ``tests/`` file (post-hoc: from the command text alone)."""
    if SOURCE_REDIRECT_RE.search(cmd):
        return True
    return bool(SHELL_SOURCE_EDIT_RE.search(cmd) and SOURCE_PATH_RE.search(cmd))


def shell_read_paths(cmd: str, repo_dir: Path) -> list[str]:
    """Repo-relative ``src/``/``tests/`` operands of a leading shell read command (empty otherwise)."""
    body = CD_PREFIX_RE.sub("", cmd)
    if not SHELL_READ_RE.match(body):
        return []
    lines = body.strip().splitlines()
    lex = shlex.shlex(lines[0] if lines else "", posix=True, punctuation_chars=True)
    lex.whitespace_split = True
    try:
        toks = list(lex)
    except ValueError:
        return []
    paths: list[str] = []
    skip_pattern = toks[0] in PATTERN_FIRST
    redirect = False
    for tok in toks[1:]:
        if tok in SEGMENT_END:
            break
        if tok.startswith(("<", ">")):
            redirect = tok.startswith(">")
            continue
        if redirect or tok.startswith("-"):
            redirect = False
            continue
        if skip_pattern:
            skip_pattern = False
            continue
        rel = WORKTREE_PREFIX_RE.sub("", tok.removeprefix(str(repo_dir).rstrip("/") + "/")).removeprefix("./")
        if rel.startswith(("src/", "tests/")) or rel in ("src", "tests"):
            paths.append(rel if "/" in rel else rel + "/")
    return paths
