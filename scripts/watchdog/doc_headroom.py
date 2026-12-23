"""Size-budget headroom of the current milestone's documents (ER-0085), shared by both harnesses' preflights.

A full milestone document blocks the commit that needs it, after the work is done. This reports it before
the dispatch that can still archive cold text.
"""

from __future__ import annotations

import re
from pathlib import Path

from check_size_budgets import BudgetError, _load_config, _rule_for

LOW_HEADROOM_FRACTION = 0.05  # of the document's own budget
MILESTONE_DOC_RE = re.compile(r"^milestone_(\d+)_\w+\.md$")
HEADROOM_ROLE = "senior-scientist"  # the role that owns milestone documents and can archive cold text


def low_headroom(repo: Path) -> list[str]:
    """One ``DOC_HEADROOM`` line per latest-milestone document with little of its byte budget left."""
    docs = [(int(m.group(1)), p) for p in (repo / "docs").glob("milestone_*.md") if (m := MILESTONE_DOC_RE.match(p.name))]
    if not docs:
        return []
    try:
        config = _load_config(repo / "docs" / "size_budgets.json")
    except BudgetError:
        return []  # the size-budget check itself reports a broken config
    latest = max(n for n, _ in docs)
    lines = []
    for path in sorted(p for n, p in docs if n == latest):
        rel = path.relative_to(repo).as_posix()
        limit = int((_rule_for(rel, config) or {}).get("max_bytes") or 0)
        free = limit - path.stat().st_size
        if limit and free < limit * LOW_HEADROOM_FRACTION:
            lines.append(
                f"DOC_HEADROOM {rel} {free:,} of {limit:,} B free: the Senior Scientist moves cold text to docs/archive/ "
                "before editing it."
            )
    return lines
