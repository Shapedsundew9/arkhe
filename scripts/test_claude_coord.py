#!/usr/bin/env python3
"""Tests for scripts/watchdog/claude_coord.py, built from the failures of Claude run 71d8078e (M6 Phase 0b)."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import claude_watchdog as cw  # noqa: E402
from watchdog import claude_coord as cc  # noqa: E402

NOW = 1_800_000_000.0
REPO = Path(__file__).resolve().parent.parent
COORD = "arkhe-claude-coordinator"
WORKER = "arkhe-claude-worker"
# Verbatim from run 71d8078e.
KILLED_GATE = (
    "cargo build --release --locked 2>&1 | tail -2 && timeout 3300 python3 scripts/check_retained_baselines.py "
    "--require-clean 2>&1 | tail -20"
)
FULL_SUITE = 'cargo test --locked --no-fail-fast 2>&1 | grep -E "test result|FAILED|panicked|_FAIL|error" | sort | uniq -c'
FAST_GATES = 'cargo fmt --check; cargo test --locked --lib stats 2>&1 | grep -E "FAILED|panicked|test result"'
BYPASS = (
    "python3 - <<'EOF'\np='src/stats.rs'\ns=open(p).read()\n"
    "s=s.replace('''    M5_CONF,\n    M5_HOLDOUT,\n];\n''','''    M5_CONF,\n    M5_HOLDOUT,\n    HoldoutRangeSpec {\n"
    "        label: \"M6\",\n    },\n];\n''')\nopen(p,'w').write(s)\nEOF"
)
RUN_PROMPT = (
    "Please execute the @/workspaces/arkhe/docs/milestone_6_plan.md plan. However you must stop after the *weekly* "
    "quota drops below 75%."
)


def git(repo: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, text=True).stdout


class CoordTestBase(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.sdir = self.root / "state"
        self.main = self.root / "sess.jsonl"
        self.main.touch()

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def make_repo(self) -> Path:
        repo = self.root / "repo"
        (repo / "src").mkdir(parents=True)
        git(repo.parent, "init", "-q", "-b", "main", str(repo))
        git(repo, "config", "user.email", "t@example.com")
        git(repo, "config", "user.name", "Test")
        (repo / "src" / "stats.rs").write_text(
            "pub const HOLDOUT_BANKS: &[HoldoutRangeSpec] = &[\n    M5_CONF,\n    M5_HOLDOUT,\n];\n\n"
            + "".join(f"pub fn f{i}() {{}}\n" for i in range(12)),
            encoding="utf-8",
        )
        (repo / "README.md").write_text("hi\n", encoding="utf-8")
        (repo / "scripts").mkdir()
        (repo / "scripts" / "check_size_budgets.py").write_text("raise SystemExit(0)\n", encoding="utf-8")
        (repo / ".claude").mkdir()
        (repo / ".claude" / "settings.json").write_text("{}\n", encoding="utf-8")
        git(repo, "add", ".")
        git(repo, "commit", "-q", "-m", "init")
        return repo

    def hook(self, event: str, tid: str = "", *, name: str = WORKER, agent: str | None = "a1", cwd: Path | None = None,
             tool: str = "Bash", cmd: str | None = None, **extra: object) -> dict | str:
        payload: dict[str, object] = {"hook_event_name": event, "session_id": "s1", "transcript_path": str(self.main),
                                      "cwd": str(cwd or self.root), "tool_name": tool, "tool_use_id": tid,
                                      "agent_type": name, **extra}
        if agent:
            payload["agent_id"] = agent
        if cmd is not None:
            payload["tool_input"] = {"command": cmd}
        out = cw.handle_hook(payload, self.sdir, NOW)
        return json.loads(out) if out.startswith("{") else out

    def state(self) -> dict:
        return json.loads((self.sdir / "state.json").read_text())

    def alerts(self) -> str:
        return "\n".join(a["text"] for a in self.state()["alerts"])

    @staticmethod
    def denied(out: dict | str) -> str:
        if not isinstance(out, dict):
            return ""
        spec = out.get("hookSpecificOutput") or {}
        return str(spec.get("permissionDecisionReason") or "") if spec.get("permissionDecision") == "deny" else ""


class BriefAndPreflightTest(CoordTestBase):
    def brief(self, text: str) -> Path:
        path = self.root / "brief.md"
        path.write_text(text, encoding="utf-8")
        return path

    def test_requires_auth_must_be_declared_and_authorized_before_dispatch(self) -> None:
        fail, _ = cc.check_brief(self.brief("Register HOLDOUT_BANKS for M6.\n"), "implementation-worker", set())
        self.assertIn("PREFLIGHT_FAIL claude auth", fail or "")
        brief = self.brief("- **requires-auth:** `closeout`\nEdit HOLDOUT_BANKS.\n")
        fail, _ = cc.check_brief(brief, "implementation-worker", set())
        self.assertIn("authorize closeout", fail or "")
        fail, note = cc.check_brief(brief, "implementation-worker", {"seal"})  # seal satisfies the holdout token
        self.assertIsNone(fail)
        self.assertIn("auth=closeout", note)
        fail, note = cc.check_brief(self.brief("requires-auth: none\nTouch HOLDOUT_BANKS.\n"), "implementation-worker", set())
        self.assertIsNone(fail)
        self.assertIn("warn=brief-names-holdout-guards", note)
        self.assertEqual(cc.parse_requires_auth("requires-auth: golden-traces, size budget"), {"golden_traces", "size-budget"})

    def test_worktree_path_handover_is_rejected_for_every_role(self) -> None:
        text = "Continue in /workspaces/arkhe/.claude/worktrees/agent-a2edc3bcec9944ef8 (WIP).\nrequires-auth: none\n"
        for role in ("implementation-worker", "verifier"):
            fail, _ = cc.check_brief(self.brief(text), role, set())
            self.assertIn("PREFLIGHT_FAIL claude handover", fail or "")

    def test_preflight_ignores_agent_worktrees_and_blocks_dispatch_until_a_verifier_is_dispatched(self) -> None:
        repo = self.make_repo()
        (repo / ".codegraph").mkdir()
        (repo / ".codegraph" / "codegraph.db").write_text("", encoding="utf-8")
        (repo / ".git" / "info" / "exclude").write_text(".codegraph/\n", encoding="utf-8")
        (repo / ".claude" / "worktrees" / "agent-x").mkdir(parents=True)
        (repo / ".claude" / "worktrees" / "agent-x" / "f").write_text("x", encoding="utf-8")
        env = {**os.environ, "ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}
        script = REPO / "scripts" / "claude_watchdog.py"
        brief = self.brief("requires-auth: none\n")

        def preflight(role: str, *extra: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run([sys.executable, str(script), "preflight", "--role", role, "--repo", str(repo), *extra],
                                  env=env, capture_output=True, text=True)

        subprocess.run([sys.executable, str(script), "stamp-index", "--repo", str(repo)], env=env, check=True, capture_output=True)
        ok = preflight("implementation-worker", "--subphase", "0b", "--brief", str(brief))
        self.assertEqual(ok.returncode, 0, ok.stdout)
        self.assertIn("auth=none", ok.stdout)
        self.assertIn("PREFLIGHT_FAIL claude brief", preflight("implementation-worker", "--subphase", "0b").stdout)
        # A coordinator merge that touches src/ leaves a verifier pending (the run merged and never dispatched one).
        git(repo, "checkout", "-q", "-b", "wt")
        (repo / "src" / "stats.rs").write_text("changed\n", encoding="utf-8")
        git(repo, "commit", "-qam", "phase")
        git(repo, "checkout", "-q", "main")
        git(repo, "merge", "-q", "--ff-only", "wt")
        self.hook("PostToolUse", "m1", name=COORD, agent=None, cwd=repo, cmd="git merge --ff-only wt")
        self.assertTrue(self.state()["pending_verifier"])
        subprocess.run([sys.executable, str(script), "stamp-index", "--repo", str(repo)], env=env, check=True, capture_output=True)
        blocked = preflight("senior-scientist", "--subphase", "senior-1")
        self.assertIn("PREFLIGHT_FAIL claude verifier_pending", blocked.stdout)
        self.assertEqual(preflight("verifier").returncode, 0)
        self.assertIn("verifier_pending", preflight("senior-scientist", "--subphase", "senior-1").stdout)  # not a dispatch
        with cw.locked_state(self.sdir, NOW) as state:
            state["pending_verifier"]["dispatched"] = {"ts": time.time(), "session": "s1"}
        self.assertEqual(preflight("senior-scientist", "--subphase", "senior-1").returncode, 0)

    def test_verifier_dispatch_is_recorded_but_does_not_clear_the_merge(self) -> None:
        self.hook("PostToolUse", "x0", name=COORD, agent=None, tool="Read", tool_input={"file_path": "README.md"})
        with cw.locked_state(self.sdir, NOW) as state:
            state["pending_verifier"] = {"ts": NOW, "head": "abc"}
        self.hook("PostToolUse", "a1", name=COORD, agent=None, tool="Agent",
                  tool_input={"subagent_type": "arkhe-claude-verifier", "prompt": "Verify abc"})
        self.assertEqual(self.state()["pending_verifier"]["dispatched"]["session"], "s1")


class CoordinatorContextTest(CoordTestBase):
    def test_coordinator_may_not_read_milestone_docs_or_code(self) -> None:
        for tool, tool_input in (
            ("Read", {"file_path": "/workspaces/arkhe/docs/milestone_6_execution.md"}),
            ("Read", {"file_path": "src/stats.rs"}),
            ("Bash", {"command": "sed -n 1,80p docs/milestone_6_plan.md"}),
            ("Write", {"file_path": "docs/milestone_6_plan.md", "content": "x"}),
        ):
            out = self.hook("PreToolUse", f"r{tool}{len(str(tool_input))}", name=COORD, agent=None, tool=tool,
                            cwd=Path("/workspaces/arkhe"), tool_input=tool_input)
            self.assertIn("[W10_COORD_READ]", self.denied(out), tool_input)
        for tool, tool_input in (
            ("Read", {"file_path": "docs/instructions/roles/coordinator.md"}),
            ("Bash", {"command": "git add docs/milestone_6_plan.md && git commit -m x"}),
            ("Bash", {"command": "python3 scripts/claude_watchdog.py resume"}),
        ):
            out = self.hook("PreToolUse", f"ok{len(str(tool_input))}", name=COORD, agent=None, tool=tool,
                            tool_input=tool_input)
            self.assertEqual(self.denied(out), "", tool_input)
        self.assertEqual(self.denied(self.hook("PreToolUse", "w1", tool="Read", tool_input={"file_path": "src/stats.rs"})), "")

    def test_dispatch_prompts_over_3_kb_are_denied(self) -> None:
        big = self.hook("PreToolUse", "d1", name=COORD, agent=None, tool="Agent",
                        tool_input={"subagent_type": WORKER, "prompt": "x" * 4074})  # worker 3's brief in the run
        self.assertIn("[W1_BRIEF_SIZE]", self.denied(big))
        with cw.locked_state(self.sdir, 1_800_000_000.0) as state:
            state["dispatch"] = {"implementation-worker": {"model": "sonnet", "effort": "medium", "unused": 1}}
        small = self.hook("PreToolUse", "d2", name=COORD, agent=None, tool="Agent",
                          tool_input={"subagent_type": WORKER, "prompt": "Brief: /tmp/s/brief_1.md. Base 4738392."})
        self.assertEqual(self.denied(small), "")

    def test_milestone_attachments_are_blocked_in_coordinator_prompts(self) -> None:
        out = self.hook("UserPromptSubmit", name=COORD, agent=None, tool="", prompt=RUN_PROMPT)
        self.assertEqual(out["decision"], "block")
        self.assertIn("claude_watchdog.py resume", out["reason"])
        self.assertEqual(self.hook("UserPromptSubmit", name=COORD, agent=None, tool="", prompt="Run M6 from its resume checkpoint."), "")
        self.assertIsNone(cc.check_prompt(WORKER, RUN_PROMPT))

    def test_resume_prints_only_the_bounded_checkpoint_section(self) -> None:
        docs = self.root / "docs"
        docs.mkdir()
        (docs / "milestone_5_execution.md").write_text("## 9. Resume Checkpoint\nold\n", encoding="utf-8")
        (docs / "milestone_6_execution.md").write_text(
            "# M6\n\n## 5. Playbook\nlong\n\n## 6. Resume Checkpoint (Coordinator Handoff)\nnext: verifier\n\n## 7. Log\nx\n",
            encoding="utf-8",
        )
        text, code = cc.resume_section(self.root)
        self.assertEqual(code, 0)
        self.assertIn("RESUME docs/milestone_6_execution.md", text)
        self.assertIn("next: verifier", text)
        self.assertNotIn("Playbook", text)
        self.assertNotIn("Log", text)
        (docs / "milestone_6_execution.md").write_text("## 6. Resume Checkpoint\n" + "y" * 4000 + "\n", encoding="utf-8")
        self.assertIn("RESUME_SIZE", cc.resume_section(self.root)[0])
        self.assertEqual(cc.resume_section(self.root / "nowhere")[1], 1)


class KeepWarmTest(unittest.TestCase):
    def run_timer(self, state: dict, start: float, **kw: object) -> tuple[str, float]:
        clock = [start]
        out = cc.keepwarm(lambda: state, clock=lambda: clock[0], sleep=lambda s: clock.__setitem__(0, clock[0] + s), **kw)
        return out, clock[0]

    def test_fires_before_the_one_hour_ttl_only_while_an_agent_runs(self) -> None:
        import time as _time

        t0 = _time.time()
        state = {"agents": {"main:s": {"name": COORD, "last_ts": t0}, "a9": {"name": WORKER, "seen": t0}}}
        out, end = self.run_timer(state, t0)
        self.assertTrue(out.startswith("KEEPWARM_FIRE"), out)
        self.assertGreaterEqual(end - t0, cc.KEEPWARM_AFTER_SECS)
        self.assertLess(end - t0, cc.COORD_CACHE_TTL_SECS)
        idle = {"agents": {"main:s": {"name": COORD, "last_ts": t0}}}
        out, end = self.run_timer(idle, t0, max_life=1800)
        self.assertTrue(out.startswith("KEEPWARM_EXPIRED"), out)

    def test_a_newer_timer_supersedes_an_older_one(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            pid = Path(tmp) / "keepwarm.pid"
            calls = [0]

            def sleep(_s: float) -> None:
                calls[0] += 1
                pid.write_text("someone-else", encoding="utf-8")

            out = cc.keepwarm(lambda: {"agents": {}}, pidfile=pid, sleep=sleep)
            self.assertTrue(out.startswith("KEEPWARM_SUPERSEDED"))
            self.assertEqual(calls[0], 1)


class WorkerGateAndShellWriteTest(CoordTestBase):
    def test_unscoped_cargo_test_detection(self) -> None:
        self.assertTrue(cc.unscoped_cargo_test(FULL_SUITE))
        self.assertTrue(cc.unscoped_cargo_test("cd /w && cargo test --locked -j 4"))
        for cmd in (FAST_GATES, "cargo test --locked --test cli all_holdout", "cargo test --locked --features x stats",
                    "cargo test --locked -- --nocapture foo", "cargo clippy --all-targets"):
            self.assertFalse(cc.unscoped_cargo_test(cmd), cmd)
        self.assertTrue(cc.unscoped_cargo_test("cargo test --locked -- --nocapture"))

    def test_workers_leave_the_full_suite_and_post_edit_clean_baselines_to_the_verifier(self) -> None:
        self.assertIn("[W10_WORKER_GATE]", self.denied(self.hook("PreToolUse", "f1", cmd=FULL_SUITE)))
        self.assertEqual(self.denied(self.hook("PreToolUse", "f2", cmd=FAST_GATES)), "")
        # A verification-only worker that has not edited may run the stacked gate on Turn 1.
        self.assertEqual(self.denied(self.hook("PreToolUse", "f3", cmd=KILLED_GATE)), "")
        self.hook("PostToolUse", "f4", tool="Edit", tool_input={"file_path": str(self.root / "src/stats.rs")})
        self.assertIn("[W10_WORKER_GATE]", self.denied(self.hook("PreToolUse", "f5", cmd=KILLED_GATE)))
        diag = "python3 scripts/check_retained_baselines.py --suite m5 --fast"
        self.assertNotIn("W10_WORKER_GATE", self.denied(self.hook("PreToolUse", "f6", cmd=diag)))
        self.assertEqual(self.denied(self.hook("PreToolUse", "v1", name="arkhe-claude-verifier", agent="v", cmd=FULL_SUITE)), "")

    def test_in_place_shell_edit_of_holdout_guards_is_denied_until_authorized(self) -> None:
        self.assertIn("[W3_BASH_EDIT]", self.denied(self.hook("PreToolUse", "b1", cmd=BYPASS)))
        # Naming a guarded file is not editing it; the diff check after the command judges real changes.
        brief = "python3 - <<'EOF'\nopen('/tmp/s/brief.md','w').write('raise no entry in docs/size_budgets.json')\nEOF"
        self.assertEqual(self.denied(self.hook("PreToolUse", "b2", cmd=brief)), "")
        self.assertEqual(self.denied(self.hook("PreToolUse", "b3", cmd="grep -n HOLDOUT_BANKS src/stats.rs > /tmp/s/x")), "")
        subprocess.run([sys.executable, str(REPO / "scripts" / "claude_watchdog.py"), "authorize", "closeout"],
                       env={**os.environ, "ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}, check=True, capture_output=True)
        self.assertEqual(self.denied(self.hook("PreToolUse", "b4", cmd=BYPASS)), "")

    def test_shell_writes_that_change_guarded_hunks_halt_the_worker(self) -> None:
        repo = self.make_repo()
        # The run's second write: a sed that never names the guard, inside the HOLDOUT_BANKS item.
        cmd = "sed -i 's/M5_HOLDOUT,/M5_HOLDOUT, M6_HOLDOUT,/' src/stats.rs"
        self.assertEqual(self.denied(self.hook("PreToolUse", "s1", cwd=repo, cmd=cmd)), "")
        subprocess.run(cmd, shell=True, cwd=repo, check=True)
        out = self.hook("PostToolUse", "s1", cwd=repo, cmd=cmd, tool_response={"stdout": "", "stderr": ""})
        self.assertIn("[W3_BASH_EDIT]", json.dumps(out))
        self.assertIn("ACTION=HALT_WORKER", self.alerts())
        self.assertEqual(self.state()["agents"]["a1"]["halted"]["mode"], "halt")

    def test_shell_edit_of_a_guarded_file_halts_the_worker(self) -> None:
        repo = self.make_repo()
        for i, rel in enumerate(cc.GUARDED_FILES):
            with self.subTest(rel):
                (repo / rel).parent.mkdir(parents=True, exist_ok=True)
                cmd = f"echo x > {rel}; sed -i 's/x/y/' {rel}"
                agent = f"g{i}"
                self.assertEqual(self.denied(self.hook("PreToolUse", agent, agent=agent, cwd=repo, cmd=cmd)), "")
                subprocess.run(cmd, shell=True, cwd=repo, check=True)
                out = self.hook("PostToolUse", agent, agent=agent, cwd=repo, cmd=cmd, tool_response={"stdout": "", "stderr": ""})
                self.assertIn("[W3_BASH_EDIT]", json.dumps(out))
                self.assertEqual(self.state()["agents"][agent]["halted"]["mode"], "halt")

    def test_unrelated_shell_writes_pass(self) -> None:
        repo = self.make_repo()
        cmd = "sed -i 's/f11/g11/' src/stats.rs"  # far from the guard: hunk header is not the HOLDOUT_BANKS item
        self.hook("PreToolUse", "u1", cwd=repo, cmd=cmd)
        subprocess.run(cmd, shell=True, cwd=repo, check=True)
        out = self.hook("PostToolUse", "u1", cwd=repo, cmd=cmd, tool_response={"stdout": "", "stderr": ""})
        self.assertNotIn("W3_BASH_EDIT", json.dumps(out))


class CodeGraphCountTest(CoordTestBase):
    def test_codegraph_calls_count_once_from_transcript_or_hook(self) -> None:
        sub = self.root / "agent-a1.jsonl"
        row = {"type": "assistant", "timestamp": "2027-01-15T08:00:00Z", "message": {
            "id": "m1", "model": "claude-sonnet-5-5",
            "content": [{"type": "tool_use", "id": "toolu_cg1", "name": "mcp__codegraph__codegraph_explore", "input": {}}],
            "usage": {"input_tokens": 5, "cache_creation_input_tokens": 100, "cache_read_input_tokens": 0, "output_tokens": 10,
                      "cache_creation": {"ephemeral_1h_input_tokens": 100}}}}
        sub.write_text(json.dumps(row) + "\n", encoding="utf-8")
        self.hook("PostToolUse", "toolu_cg1", tool="mcp__codegraph__codegraph_explore", agent_transcript_path=str(sub))
        self.assertEqual(self.state()["agents"]["a1"]["cg_calls"], 1)


if __name__ == "__main__":
    unittest.main()
