#!/usr/bin/env python3
"""Tests for the efficiency-steward changes after run 56fd7404 (resume staleness, keep-warm expiry, compaction,
document headroom, attribution and audit-rule fixes)."""

from __future__ import annotations

import sys
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import claude_watchdog as cw  # noqa: E402,F401
from test_watchdog_steward import COORD, WORKER, Base, git  # noqa: E402
from watchdog import claude_coord as cc  # noqa: E402
from watchdog.claude_guards import is_scratch_path  # noqa: E402
from watchdog.doc_headroom import low_headroom  # noqa: E402


class ResumeChecksTest(Base):
    def setUp(self) -> None:
        super().setUp()
        self.repo = self.make_repo()
        (self.repo / "docs").mkdir()
        self.write_checkpoint("next: verifier")
        self.committed = float(git(self.repo, "log", "-1", "--format=%ct"))

    def write_checkpoint(self, body: str) -> None:
        doc = self.repo / "docs" / "milestone_6_execution.md"
        doc.write_text(f"## 6. Resume Checkpoint\n{body}\n", encoding="utf-8")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "checkpoint")

    def row(self, offset: float) -> dict:
        return {"ts": self.committed + offset, "role": "implementation-worker", "subphase": "1b"}

    def test_current_checkpoint_prints_no_extra_lines(self) -> None:
        text, code = cc.resume_section(self.repo, state={"spawn_history": [self.row(-60)]})
        self.assertEqual(code, 0)
        self.assertNotIn("RESUME_", text)

    def test_newer_dispatches_are_stale_and_bounded(self) -> None:
        text, _ = cc.resume_section(self.repo, state={"spawn_history": [self.row(60 + i) for i in range(8)]})
        self.assertEqual(text.count("RESUME_STALE dispatch"), 5)
        self.assertIn("RESUME_STALE ... 3 more", text)
        self.assertIn("RESUME_ACTION", text)

    def test_newer_worktree_work_is_stale(self) -> None:
        tree = self.repo / ".claude" / "worktrees" / "agent-a1"
        git(self.repo, "worktree", "add", "-q", "-b", "wip", str(tree))
        self.assertNotIn("RESUME_STALE", cc.resume_section(self.repo, state={})[0])
        (tree / "README.md").write_text("changed\n", encoding="utf-8")
        import os

        os.utime(tree / "README.md", (self.committed + 60, self.committed + 60))
        self.assertIn("RESUME_STALE worktree agent-a1: uncommitted changes", cc.resume_section(self.repo, state={})[0])

    def test_missing_cited_files_are_listed_and_urls_are_not(self) -> None:
        (self.repo / "scratchpad").mkdir()
        (self.repo / "scratchpad" / "kept.md").write_text("x", encoding="utf-8")
        self.write_checkpoint(
            f"see `/tmp/gone-{time.time_ns()}/brief_1b.md`, `scratchpad/kept.md`, `scratchpad/lost.md`. "
            "https://example.com/tmp/page and docs/x/scratchpad/y"
        )
        text, _ = cc.resume_section(self.repo, state={})
        self.assertEqual(text.count("RESUME_MISSING"), 2)
        self.assertIn("RESUME_MISSING scratchpad/lost.md", text)

    def test_session_relative_scratch_references_are_missing(self) -> None:
        self.write_checkpoint("Brief: scratch `m6_sr1/brief_1b.md`; `--brief <scratch>/m6_sr1/brief_1b.md`; scratch `x` dirs")
        self.assertEqual(cc.resume_section(self.repo, state={})[0].count("RESUME_MISSING"), 3)

    def test_handover_directory_counts_as_scratch(self) -> None:
        self.assertTrue(is_scratch_path("/workspaces/arkhe/scratchpad/m6/brief.md"))
        self.assertTrue(is_scratch_path("scratchpad/m6/brief.md"))
        self.assertFalse(is_scratch_path("docs/milestone_6_plan.md"))


class DocHeadroomTest(Base):
    def test_only_nearly_full_documents_of_the_latest_milestone_are_reported(self) -> None:
        repo = self.make_repo()
        docs = repo / "docs"
        docs.mkdir()
        self.assertEqual(low_headroom(repo), [])
        (docs / "milestone_5_plan.md").write_text("x" * 40_900, encoding="utf-8")
        (docs / "milestone_6_plan.md").write_text("x" * 40_534, encoding="utf-8")
        (docs / "milestone_6_execution.md").write_text("x" * 30_000, encoding="utf-8")
        lines = low_headroom(repo)
        self.assertEqual(len(lines), 1)
        self.assertIn("DOC_HEADROOM docs/milestone_6_plan.md 426 of 40,960 B free", lines[0])


if __name__ == "__main__":
    unittest.main()
