#!/usr/bin/env python3
"""Harness-independent repository structural scan for the swarm audit (Stage 1).

Shared by the Antigravity analyzer (`.agents/skills/arkhe-swarm-audit/scripts/analyze_swarm.py`) and
the Claude Code analyzer (`scripts/claude_swarm_audit.py`). It flags structural token multipliers:
monolithic Rust files, inline `#[cfg(test)]` sprawl, `verify_m*` silo share, exploratory CLIs,
byte-truncating (`> 46 KB`) hot docs, non-canonical evidence JSON and oversized scripts.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any


def count_inline_cfg_test_lines(lines: list[str]) -> int:
    """Count total lines inside all #[cfg(test)] items/modules via brace-depth matching."""
    test_lines = 0
    i = 0
    n = len(lines)
    while i < n:
        if re.match(r"^\s*#\[cfg\(test\)\]", lines[i]):
            start = i
            j = i + 1
            while j < n and (
                lines[j].strip().startswith("#[")
                or lines[j].strip().startswith("//")
                or lines[j].strip() == ""
            ):
                j += 1
            if j >= n:
                test_lines += n - start
                break
            if ";" in lines[j] and "{" not in lines[j]:
                test_lines += j - start + 1
                i = j + 1
                continue
            k = j
            depth = lines[k].count("{") - lines[k].count("}")
            while depth == 0 and k + 1 < n and "{" not in lines[k] and ";" not in lines[k]:
                k += 1
                depth += lines[k].count("{") - lines[k].count("}")
            if depth > 0:
                while k + 1 < n and depth > 0:
                    k += 1
                    depth += lines[k].count("{") - lines[k].count("}")
            test_lines += k - start + 1
            i = k + 1
            continue
        i += 1
    return test_lines


def scan_repo_structure(repo_dir: Path | None) -> dict[str, Any] | None:
    """Deterministically scan repository for structural monoliths, inline tests, duplication, and >46KB docs."""
    if not repo_dir or not repo_dir.is_dir():
        return None

    monolith_rs: list[dict[str, Any]] = []
    tot_rs_bytes = 0
    verify_silo_bytes = 0
    holdout_guard_defs = 0
    exploratory_clis: list[str] = []

    src_dir = repo_dir / "src"
    if src_dir.is_dir():
        for p in sorted(src_dir.rglob("*.rs")):
            try:
                txt = p.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            b = len(txt.encode("utf-8"))
            tot_rs_bytes += b
            rel = str(p.relative_to(repo_dir))
            if rel.startswith("src/verify_"):
                verify_silo_bytes += b
            holdout_guard_defs += len(
                re.findall(r"pub\s+(?:fn|const)\s+[A-Za-z0-9_]*(?:holdout|HOLDOUT|BLOCKED_BANKS)[A-Za-z0-9_]*", txt)
            )
            lines = txt.splitlines()
            is_dedicated_test_file = p.name == "tests.rs" or "tests" in p.relative_to(src_dir).parts
            test_lines = count_inline_cfg_test_lines(lines)
            prod_lines = max(0, len(lines) - test_lines)
            if prod_lines > 1500 or (not is_dedicated_test_file and test_lines > 400) or (not is_dedicated_test_file and b > 70_000):
                monolith_rs.append(
                    {
                        "path": rel,
                        "bytes": b,
                        "est_tokens": b // 4,
                        "prod_lines": prod_lines,
                        "inline_test_lines": test_lines,
                    }
                )
        lib_rs = src_dir / "lib.rs"
        if lib_rs.is_file():
            try:
                ltxt = lib_rs.read_text(encoding="utf-8", errors="replace")
                exploratory_clis = sorted(
                    set(re.findall(r"\b(?:Explore|Census|Pilot)M\d[a-z0-9]*\b", ltxt))
                )
            except OSError:
                pass

    monolith_rs.sort(key=lambda x: -x["bytes"])

    truncating_docs: list[dict[str, Any]] = []
    deletable_evidence_jsons = 0
    deletable_evidence_bytes = 0
    docs_dir = repo_dir / "docs"
    if docs_dir.is_dir():
        ev_dir = docs_dir / "evidence"
        if ev_dir.is_dir():
            for jp in sorted(ev_dir.rglob("*.json")):
                nm = jp.name
                is_canonical = (
                    nm.startswith("retained_baselines_closeout")
                    or nm.startswith("retained_baselines_pre_m")
                    or ("_holdout" in nm)
                    or nm == "verdict.json"
                    or ("witness" in nm)
                )
                if not is_canonical:
                    try:
                        deletable_evidence_bytes += jp.stat().st_size
                        deletable_evidence_jsons += 1
                    except OSError:
                        pass
        for p in sorted(docs_dir.rglob("*.md")):
            if "evidence" in p.parts or "archive" in p.parts:
                continue
            try:
                raw = p.read_bytes()
            except OSError:
                continue
            if len(raw) > 46080:
                lines_n = max(1, raw.count(b"\n"))
                truncating_docs.append(
                    {
                        "path": str(p.relative_to(repo_dir)),
                        "bytes": len(raw),
                        "lines": lines_n,
                        "avg_bytes_per_line": round(len(raw) / lines_n),
                    }
                )
    truncating_docs.sort(key=lambda x: -x["bytes"])

    large_scripts: list[dict[str, Any]] = []
    scripts_dir = repo_dir / "scripts"
    if scripts_dir.is_dir():
        for p in sorted(scripts_dir.glob("*.py")):
            if p.name.startswith("test_"):
                continue
            try:
                raw = p.read_bytes()
            except OSError:
                continue
            lines_n = raw.count(b"\n")
            if lines_n > 1000 or len(raw) > 50_000:
                large_scripts.append(
                    {"path": str(p.relative_to(repo_dir)), "lines": lines_n, "bytes": len(raw)}
                )

    return {
        "src_rust_bytes": tot_rs_bytes,
        "verify_silo_bytes": verify_silo_bytes,
        "verify_silo_pct": round(100.0 * verify_silo_bytes / max(1, tot_rs_bytes), 1),
        "holdout_guard_defs": holdout_guard_defs,
        "exploratory_clis": exploratory_clis,
        "monolith_rs": monolith_rs[:10],
        "truncating_docs": truncating_docs,
        "deletable_evidence_jsons": deletable_evidence_jsons,
        "deletable_evidence_bytes": deletable_evidence_bytes,
        "large_scripts": large_scripts,
    }
