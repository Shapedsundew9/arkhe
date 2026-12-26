#!/usr/bin/env python3
"""Tests for the efficiency-steward changes after run 56fd7404 (resume staleness, keep-warm expiry, compaction,
document headroom, attribution and audit-rule fixes)."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
import claude_watchdog as cw  # noqa: E402
from test_watchdog_steward import COORD, NOW, SCRIPT, Base, git  # noqa: E402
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


class KeepWarmExpiryTest(unittest.TestCase):
    def run_timer(self, idle_at_start: float, max_naps: int) -> str:
        t0 = time.time()
        clock, naps = [t0], [0]

        def sleep(secs: float) -> None:
            clock[0] += secs
            naps[0] += 1
            if naps[0] > max_naps:
                raise TimeoutError

        state = {"agents": {"m": {"name": COORD, "last_ts": t0 - idle_at_start}}}
        return cc.keepwarm(lambda: state, clock=lambda: clock[0], sleep=sleep, max_life=600)

    def test_expires_only_while_the_cache_is_warm(self) -> None:
        self.assertTrue(self.run_timer(0, 100).startswith("KEEPWARM_EXPIRED"))
        with self.assertRaises(TimeoutError):  # cold: an exit would wake the coordinator into a full rewrite
            self.run_timer(cc.COORD_CACHE_TTL_SECS, 2000)

    def test_exits_when_its_session_is_gone(self) -> None:
        with mock.patch.object(cc.os, "getppid", side_effect=[100, 1]):
            self.assertTrue(self.run_timer(cc.COORD_CACHE_TTL_SECS, 5).startswith("KEEPWARM_ORPHANED"))


class CoordinatorCompactionTest(Base):
    def coord(self, event: str, tid: str, **kw: object) -> dict:
        return self.hook(event, tid, name=COORD, agent=None, **kw)

    def denied(self, out: dict) -> str:
        return str((out.get("hookSpecificOutput") or {}).get("permissionDecisionReason") or "")

    def dispatch(self, tid: str) -> str:
        return self.denied(self.coord("PreToolUse", tid, tool="Agent", tool_input={
            "subagent_type": "arkhe-claude-verifier", "prompt": "Brief: /tmp/b.md"}))

    def compact(self) -> str:
        return cw.handle_hook({"hook_event_name": "PreCompact", "session_id": "s1", "trigger": "auto", "agent_type": COORD,
                               "cwd": str(self.root), "transcript_path": str(self.transcript)}, self.sdir, NOW)

    def test_dispatch_and_commit_wait_for_the_contract_after_a_compaction(self) -> None:
        with cw.locked_state(self.sdir, NOW) as state:
            state["dispatch"] = {"verifier": {"model": "sonnet", "effort": "medium", "unused": 1}}
        self.assertEqual(self.dispatch("1"), "")
        guide = self.compact()
        self.assertIn("Arkhe coordinator compaction", guide)
        self.assertIn("preflight --role <registry role>", guide)
        self.assertIn("KEEPWARM_FIRE", guide)
        self.assertIn("[W9_COMPACT]", self.dispatch("2"))
        for tid, cmd in (("3", "git add docs/x.md && git commit -m x"), ("4", "git merge --ff-only wip")):
            self.assertIn("[W9_COMPACT]", self.denied(self.coord("PreToolUse", tid, cmd=cmd)))
        self.assertEqual(self.denied(self.coord("PreToolUse", "5", cmd="git status --short")), "")
        self.coord("PreToolUse", "6", tool="Read", tool_input={"file_path": f"{self.root}/{cc.COORD_CONTRACT}"})
        self.assertEqual(self.dispatch("7"), "")

    def test_a_dispatch_cannot_set_the_commit_attribution(self) -> None:
        out = self.denied(self.coord("PreToolUse", "1", tool="Agent", tool_input={
            "subagent_type": "arkhe-claude-worker", "prompt": "Brief: /tmp/b.md\nCo-authored-by: Model <m@example.com>"}))
        self.assertIn("[W1_DISPATCH]", out)
        self.assertIn("each agent adds its own", out)

    def test_context_alerts_are_armed_again(self) -> None:
        self.coord("PreToolUse", "1", cmd="ls")
        inst = {"alerted_keys": {"w9_eoq": True}, "peak_ctx": 86_000, "last_ctx": 86_000, "ctx_at_progress": {"c": 1}}
        cc.on_coordinator_compaction(inst)
        self.assertEqual((inst["alerted_keys"], inst["peak_ctx"], inst["last_ctx"]), ({}, 0, 0))

    def statusline(self, pct: int) -> None:
        cw.record_statusline({"session_id": "s1", "model": {"id": "claude-haiku-5-5"}, "context_window": {
            "context_window_size": 1_000_000, "used_percentage": pct,
            "current_usage": {"input_tokens": 0, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 44_000}}},
            self.sdir, NOW)

    def test_window_alert_is_about_the_coordinators_own_window(self) -> None:
        self.coord("PreToolUse", "1", cmd="ls")
        self.statusline(40)  # 110K
        self.assertNotIn("W9_COMPACT_WINDOW", self.alerts())
        self.statusline(11)  # 400K: started without the settings file
        self.statusline(11)
        self.assertEqual(self.alerts().count("--settings .claude/coordinator-settings.json"), 1)

    def test_settings_file_matches_the_registry_and_compacts_before_the_target(self) -> None:
        spec = agent_roles.load_registry()["harnesses"]["claude"]
        settings = json.loads((Path(agent_roles.REPO_ROOT) / ".claude" / "coordinator-settings.json").read_text(encoding="utf-8"))
        window = spec["coordinator_compact_window"]
        self.assertEqual(settings, {"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": str(window)}})
        self.assertLessEqual(window * spec["auto_compact_trigger_ratio"], agent_roles.session_bounds("haiku", "claude")["target_ctx"])

    def test_preflight_tells_the_coordinator_to_commit_a_milestone_edit(self) -> None:
        repo = self.make_repo()
        (repo / "docs").mkdir()
        doc = repo / "docs" / "milestone_6_execution.md"
        doc.write_text("a\n", encoding="utf-8")
        git(repo, "add", ".")
        git(repo, "commit", "-q", "-m", "doc")
        doc.write_text("b\n", encoding="utf-8")
        run = subprocess.run([sys.executable, str(SCRIPT), "preflight", "--role", "verifier", "--repo", str(repo)],
                             capture_output=True, text=True, check=False)
        self.assertIn("the coordinator commits the Senior Scientist's edit: git add docs/milestone_6_execution.md", run.stdout)
        (repo / "README.md").write_text("b\n", encoding="utf-8")
        run = subprocess.run([sys.executable, str(SCRIPT), "preflight", "--role", "verifier", "--repo", str(repo)],
                             capture_output=True, text=True, check=False)
        self.assertIn("hint=commit or remove dirty files on main", run.stdout)


if __name__ == "__main__":
    unittest.main()
