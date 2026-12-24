#!/usr/bin/env python3
"""List a Markdown document's sections with sizes, or print the ones you name.

Usage:
  python3 scripts/doc_section.py docs/milestone_6_plan.md                 # headings with line ranges and bytes
  python3 scripts/doc_section.py docs/milestone_6_plan.md "Phase 4" 2.1   # sections whose heading contains the text

A match prints the heading and everything under it, sub-sections included. Milestone documents sit near their 40 KB
budgets, and reading them whole was a third of what Senior Scientists read (runs 56fd7404 and 11d07532).
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path
from typing import NamedTuple

HEADING_RE = re.compile(r"^(#{1,6})\s+(.*?)\s*#*$")
FENCE_RE = re.compile(r"^\s*(?:```|~~~)")


class Section(NamedTuple):
    level: int
    title: str
    start: int  # 0-based line of the heading
    end: int  # exclusive; covers sub-sections


def sections(lines: list[str]) -> list[Section]:
    heads: list[tuple[int, str, int]] = []
    fenced = False
    for i, line in enumerate(lines):
        if FENCE_RE.match(line):
            fenced = not fenced
        elif not fenced and (match := HEADING_RE.match(line)):
            heads.append((len(match.group(1)), match.group(2), i))
    out = []
    for n, (level, title, start) in enumerate(heads):
        end = next((s for lv, _, s in heads[n + 1:] if lv <= level), len(lines))
        out.append(Section(level, title, start, end))
    return out


def _body(lines: list[str], sec: Section) -> str:
    return "\n".join(lines[sec.start:sec.end]).rstrip() + "\n"


def render(path: Path, wanted: list[str]) -> tuple[str, int]:
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    secs = sections(lines)
    if not wanted:
        rows = [f"{s.start + 1}-{s.end}\t{len(_body(lines, s).encode()):,} B\t{'#' * s.level} {s.title}" for s in secs]
        return "\n".join(rows) + "\n", 0
    out: list[str] = []
    covered = 0  # a parent already printed its sub-sections
    picked = {s for w in wanted for s in secs if w.lower() in s.title.lower()}
    missing = [w for w in wanted if not any(w.lower() in s.title.lower() for s in secs)]
    for sec in sorted(picked, key=lambda s: s.start):
        if sec.start >= covered:
            out.append(f"[{path}:{sec.start + 1}-{sec.end}]\n{_body(lines, sec)}")
            covered = sec.end
    out += [f"SECTION_NONE no heading contains {w!r}; run without a name to list them\n" for w in missing]
    return "\n".join(out), 1 if missing else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("doc", type=Path)
    parser.add_argument("section", nargs="*", help="text a heading contains (case ignored)")
    args = parser.parse_args(argv)
    try:
        text, code = render(args.doc, args.section)
    except OSError as exc:
        print(f"SECTION_FAIL {args.doc}: {exc.strerror}", file=sys.stderr)
        return 2
    print(text, end="")
    return code


if __name__ == "__main__":
    raise SystemExit(main())
