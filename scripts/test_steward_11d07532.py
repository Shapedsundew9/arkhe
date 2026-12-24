#!/usr/bin/env python3
"""Regression tests for the efficiency changes made after Claude run 11d07532 (audit 2026-12-24)."""

from __future__ import annotations

import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
import claude_watchdog as cw  # noqa: E402
import doc_section  # noqa: E402
from swarm_audit import metrics  # noqa: E402
from swarm_audit.ledger import ToolEvent  # noqa: E402
from test_claude_coord import COORD, NOW, WORKER, CoordTestBase, git  # noqa: E402
from watchdog import claude_coord, claude_dispatch, claude_resume, verifier_gate as vg  # noqa: E402
from watchdog.config import WatchdogConfig  # noqa: E402
from watchdog.shell_reads import edits_source  # noqa: E402

VERIFIER = "arkhe-claude-verifier"
SENIOR = "senior-scientist"
LIVE = 1800.0


class ClaudeVerdictGateTest(CoordTestBase):
    """11d07532: the gate cleared at the dispatch, the session ended mid-audit, main kept an unverified merge."""

    def setUp(self) -> None:
        super().setUp()
        self.hook("PostToolUse", "x0", name=COORD, agent=None, tool="Read", tool_input={"file_path": "README.md"})
        with cw.locked_state(self.sdir, NOW) as state:
            vg.mark_merged(state, "abc", NOW)

    def dispatch_and_start(self) -> None:
        self.hook("PostToolUse", "d1", name=COORD, agent=None, tool="Agent",
                  tool_input={"subagent_type": VERIFIER, "prompt": "Verify abc"})
        self.hook("PostToolUse", "v1", name=VERIFIER, agent="v1", cmd="git diff")

    def stop(self, report: str) -> None:
        self.hook("SubagentStop", name=VERIFIER, agent="v1", last_assistant_message=report)

    def blocker(self, role: str = SENIOR, now: float = NOW + 1) -> str | None:
        return vg.claude_blocker(self.state(), role, now, LIVE)

    def test_blocks_until_dispatched_then_lets_agents_run_beside_the_verifier(self) -> None:
        self.assertIn("no verifier verdict", self.blocker() or "")
        self.assertIsNone(self.blocker("verifier"))
        self.assertIsNone(self.blocker("chief-scientist"))
        self.dispatch_and_start()
        self.assertIsNone(self.blocker())
        self.assertIsNone(self.blocker("implementation-worker"))
        self.assertTrue(self.state()["pending_verifier"])  # running is not a verdict

    def test_a_verdict_clears_it(self) -> None:
        for report in ("PASS: abc", "[done] phase 4\n\nVerdict: PASS", "[defect] golden trace differs", "**FAIL** abc: 2 tests"):
            with self.subTest(report), cw.locked_state(self.sdir, NOW) as state:
                inst = {"name": VERIFIER, "verify_head": "abc"}
                vg.mark_merged(state, "abc", NOW)
                vg.on_verifier_stop(state, inst, report)
                self.assertIsNone(state["pending_verifier"])
        self.assertFalse(vg.is_verdict("Reading the diff now."))
        self.assertFalse(vg.is_verdict("[checkpoint] tests PASS so far"))

    def test_the_stop_hook_carries_the_verdict(self) -> None:
        self.dispatch_and_start()
        self.stop("PASS: abc\n\nAll gates green.")
        self.assertIsNone(self.state()["pending_verifier"])

    def test_ending_without_a_verdict_blocks_again(self) -> None:
        self.dispatch_and_start()
        self.stop("[quota-checkpoint] tests done, diff not read")
        self.assertIn("ended without one", self.blocker() or "")

    def test_a_new_session_or_a_silent_verifier_blocks_again(self) -> None:
        self.dispatch_and_start()
        self.assertIsNotNone(self.blocker(now=NOW + LIVE + 1))
        with cw.locked_state(self.sdir, NOW) as state:
            state["agents"]["main:s2"] = {"name": COORD, "session_id": "s2", "seen": NOW + 5}
        self.assertIsNotNone(self.blocker(now=NOW + 6))

    def test_a_newer_merge_is_not_cleared_by_the_older_verifier(self) -> None:
        self.dispatch_and_start()
        with cw.locked_state(self.sdir, NOW) as state:
            vg.mark_merged(state, "def", NOW)
        self.stop("PASS: abc")
        self.assertEqual(self.state()["pending_verifier"]["head"], "def")

    def test_resume_names_the_unverified_merge_first(self) -> None:
        lines = claude_resume.resume_checks(self.root, Path("x.md"), "", self.state())
        self.assertTrue(lines[0].startswith("RESUME_VERIFY abc"), lines)


class AntigravityVerdictGateTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.swarm = Path(self.tmp.name)
        self.pending = self.swarm / "verifier_pending.json"
        self.pending.write_text(json.dumps({"head": "abc"}), encoding="utf-8")

    def members(self, **info: object) -> None:
        (self.swarm / "members.json").write_text(json.dumps({"members": {"p4-verifier": info}}), encoding="utf-8")

    def post(self, text: str) -> None:
        with (self.swarm / "board.jsonl").open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({"agent": "p4-verifier", "text": text}) + "\n")

    def test_live_member_allows_killed_member_blocks_and_verdict_clears(self) -> None:
        self.post("[done] PASS on an older head")  # must not clear a later merge
        vg.mark_member_dispatched(self.pending, "p4-verifier", self.swarm)
        self.members(phase="RUNNING")
        self.assertIsNone(vg.antigravity_blocker(self.pending, self.swarm))
        self.assertTrue(self.pending.is_file())
        self.members(phase="KILLED")
        self.assertIsNotNone(vg.antigravity_blocker(self.pending, self.swarm))
        self.post("[done] PASS abc")
        self.assertIsNone(vg.antigravity_blocker(self.pending, self.swarm))
        self.assertFalse(self.pending.is_file())


class SessionSizeTest(unittest.TestCase):
    def test_each_harness_reads_its_own_senior_ceiling(self) -> None:
        claude = agent_roles.session_bounds("opus", "claude", "5m")
        gemini = agent_roles.session_bounds(agent_roles.resolve_model("senior-scientist"), "antigravity", role="senior-scientist")
        for key in ("target_warmup_ctx", "min_restart_ctx", "target_ctx", "max_ctx"):
            self.assertEqual(claude[key], gemini[key], key)  # copied once, 2026-12-24
        self.assertEqual(WatchdogConfig.senior_ctx_warn, gemini["max_ctx"])

    def test_role_override_separates_verifier_from_coordinator_on_one_model(self) -> None:
        verifier = agent_roles.session_bounds("gemini-helium-medium", "antigravity", role="verifier")
        coord = agent_roles.session_bounds("gemini-helium-medium", "antigravity", role="coordinator")
        self.assertEqual((verifier["target_ctx"], coord["target_ctx"]), (230000, 85000))
        self.assertNotIn("role_overrides", coord)


class CoordinatorSignalTest(CoordTestBase):
    def test_keepwarm_says_it_fired_on_schedule(self) -> None:
        clock = [NOW]
        state = {"agents": {"main:s": {"name": COORD, "last_ts": NOW}, "a9": {"name": WORKER, "seen": NOW + 3000}}}
        out = claude_coord.keepwarm(lambda: state, clock=lambda: clock[0], sleep=lambda s: clock.__setitem__(0, clock[0] + s))
        self.assertRegex(out, r"KEEPWARM_FIRE as planned: armed \d\d:\d\dZ, slept [45]\d min")

    def test_missing_timer_is_reported_only_when_no_process_owns_the_pidfile(self) -> None:
        pidfile = self.root / "keepwarm.pid"
        self.assertIn("KEEPWARM_MISSING", claude_coord.keepwarm_missing(pidfile) or "")
        pidfile.write_text(str(os.getpid()), encoding="utf-8")  # alive, but not a keep-warm timer
        self.assertIn("KEEPWARM_MISSING", claude_coord.keepwarm_missing(pidfile) or "")

    def test_a_brief_may_forbid_coauthor_lines_but_not_set_one(self) -> None:
        self.assertIsNone(claude_dispatch.COAUTHOR_RE.search("Commit without any Co-Authored-By line."))
        self.assertIsNone(claude_dispatch.COAUTHOR_RE.search("No `Co-Authored-By:` trailer."))
        self.assertIsNotNone(claude_dispatch.COAUTHOR_RE.search("Co-Authored-By: Claude <x@example.com>"))

    def test_a_new_coordinator_drops_context_alerts_and_keeps_integrity_ones(self) -> None:
        with cw.locked_state(self.sdir, NOW) as state:
            state["alerts"] = [{"text": t, "ts": NOW} for t in ("[W9_CTX] old", "[W10_NO_CODEGRAPH] old", "[W3_GUARD] keep")]
        self.hook("PostToolUse", "x0", name=COORD, agent=None, tool="Read", tool_input={"file_path": "README.md"})
        self.assertEqual([a["text"] for a in self.state()["alerts"]], ["[W3_GUARD] keep"])

    def test_reading_the_backgrounding_text_is_not_a_backgrounded_command(self) -> None:
        self.assertIsNone(cw.BACKGROUNDED_RE.search("a command is moved to the background after 2 min"))
        self.assertIsNotNone(cw.BACKGROUNDED_RE.search("Command was moved to the background (ID: b1)."))

    def test_uncommitted_docs_block_workers_but_not_scientists(self) -> None:
        repo = self.make_repo()
        (repo / "docs").mkdir()
        (repo / "docs" / "p.md").write_text("a\n", encoding="utf-8")
        git(repo, "add", ".")
        git(repo, "commit", "-qm", "docs")
        (repo / "docs" / "p.md").write_text("b\n", encoding="utf-8")
        for role, blocked in ((SENIOR, False), ("verifier", True)):
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf), mock.patch.dict(os.environ, {"ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}):
                cw.main(["preflight", "--role", role, "--subphase", "senior-1", "--repo", str(repo)])
            self.assertEqual("PREFLIGHT_FAIL claude clean" in buf.getvalue(), blocked, buf.getvalue())


    def test_a_cited_glob_is_missing_only_when_nothing_matches(self) -> None:
        (self.root / "scratchpad").mkdir()
        (self.root / "scratchpad" / "run_1.json").write_text("{}", encoding="utf-8")
        body = "Raw: `scratchpad/run_*` and `scratchpad/gone_*`."
        lines = claude_resume.resume_checks(self.root, Path("x.md"), body, {})
        self.assertEqual([ln for ln in lines if ln.startswith("RESUME_MISSING")], ["RESUME_MISSING scratchpad/gone_*"])

    def test_a_rebased_copy_on_main_is_not_unmerged_work(self) -> None:
        repo = self.make_repo()
        tree = repo / ".claude" / "worktrees" / "agent-x"
        git(repo, "worktree", "add", "-q", "-b", "wt", str(tree))
        (tree / "src" / "new.rs").write_text("fn a() {}\n", encoding="utf-8")
        git(tree, "add", ".")
        git(tree, "commit", "-qm", "work")
        self.assertIn("1 unmerged commit(s)", "".join(claude_resume._worktree_lines(repo, 0.0)))
        (repo / "README.md").write_text("moved on\n", encoding="utf-8")
        git(repo, "commit", "-qam", "main moves")
        git(repo, "cherry-pick", "wt")
        self.assertEqual(claude_resume._worktree_lines(repo, 0.0), [])


class ShellEditTest(unittest.TestCase):
    def test_shell_edits_of_source_count_as_the_first_edit(self) -> None:
        for cmd in ("sed -i 's/a/b/' src/stats.rs", "python3 - <<'E'\np='src/a.rs'\nopen(p,'w').write(s)\nE",
                    "cat > tests/x.rs <<'E'\nfn a() {}\nE", "perl -pi -e 's/a/b/' src/lib.rs"):
            self.assertTrue(edits_source(cmd), cmd)
        for cmd in ("sed -n 1,20p src/stats.rs", "cargo test > /tmp/log 2>&1", "grep -n 'x' src/a.rs > /tmp/out",
                    "python3 -c \"print(open('src/a.rs').read())\"", "sed -i 's/a/b/' /tmp/notes.md"):
            self.assertFalse(edits_source(cmd), cmd)
        event = ToolEvent(agent_id="a", ts=1.0, end=2.0, tool="Bash", kind="shell", cmd="sed -i 's/a/b/' src/stats.rs")
        self.assertTrue(metrics.is_edit(event))
        event.error = True
        self.assertFalse(metrics.is_edit(event))


class DocSectionTest(unittest.TestCase):
    TEXT = "# T\nintro\n## 1. A\na\n```\n## not a heading\n```\n### 1.1 B\nb\n## 2. C\nc\n"

    def test_lists_and_prints_sections_once(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "d.md"
            path.write_text(self.TEXT, encoding="utf-8")
            listing, code = doc_section.render(path, [])
            self.assertEqual((code, listing.count("\n"), "not a heading" in listing), (0, 4, False))
            body, code = doc_section.render(path, ["1. a", "1.1"])  # the parent already contains the child
            self.assertEqual((code, body.count("### 1.1 B"), "## 2. C" in body), (0, 1, False))
            missing, code = doc_section.render(path, ["zzz"])
            self.assertEqual(code, 1)
            self.assertIn("SECTION_NONE", missing)


if __name__ == "__main__":
    unittest.main()
