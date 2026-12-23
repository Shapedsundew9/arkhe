#!/usr/bin/env python3
"""Tests for the efficiency-steward watchdog changes of run 20b43fec (keep-warm and stopped agents, checkpoint
git allowlist, worktree index seeding, shell reads and edits, index drift and the one-call preflight)."""

from __future__ import annotations

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import claude_watchdog as cw  # noqa: E402
import swarm_audit.metrics as metrics  # noqa: E402
from swarm_audit.adapters import claude as claude_adapter  # noqa: E402
from watchdog import claude_coord as cc, claude_lifecycle, config, shell_reads  # noqa: E402
from watchdog.claude_guards import check_halted_pre_tool  # noqa: E402
from watchdog.git_allow import checkpoint_git_allowed  # noqa: E402
from watchdog.index_drift import drift_is_markdown_only  # noqa: E402

NOW = 1_800_000_000.0
SCRIPT = Path(__file__).resolve().parent / "claude_watchdog.py"
WORKER = "arkhe-claude-worker"
COORD = "arkhe-claude-coordinator"


def git(repo: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, text=True).stdout


class Base(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name).resolve()
        self.sdir = self.root / "state"
        self.transcript = self.root / "sess.jsonl"
        self.transcript.touch()
        env = mock.patch.dict(os.environ, {"ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)})
        env.start()
        self.addCleanup(env.stop)
        self.addCleanup(self.tmp.cleanup)

    def make_repo(self) -> Path:
        repo = self.root / "repo"
        (repo / "src").mkdir(parents=True)
        git(self.root, "init", "-q", "-b", "main", str(repo))
        git(repo, "config", "user.email", "t@example.com")
        git(repo, "config", "user.name", "Test")
        (repo / "src" / "lib.rs").write_text("fn a() {}\n", encoding="utf-8")
        (repo / "README.md").write_text("hi\n", encoding="utf-8")
        (repo / ".gitignore").write_text(".codegraph/\n", encoding="utf-8")
        git(repo, "add", ".")
        git(repo, "commit", "-q", "-m", "init")
        return repo

    def hook(self, event: str, tid: str, *, name: str = WORKER, agent: str | None = "a1", cwd: Path | None = None,
             tool: str = "Bash", cmd: str | None = None, now: float = NOW, **extra: object) -> dict:
        payload: dict[str, object] = {"hook_event_name": event, "session_id": "s1", "cwd": str(cwd or self.root),
                                      "transcript_path": str(self.transcript), "tool_name": tool,
                                      "tool_use_id": tid, "agent_type": name, **extra}
        if agent:
            payload["agent_id"] = agent
        if cmd is not None:
            payload["tool_input"] = {"command": cmd}
        out = cw.handle_hook(payload, self.sdir, now)
        return json.loads(out) if out.startswith("{") else {}

    def state(self) -> dict:
        return json.loads((self.sdir / "state.json").read_text(encoding="utf-8"))

    def alerts(self) -> str:
        return "\n".join(a["text"] for a in self.state()["alerts"])


class IdleAndStoppedAgentTest(Base):
    def response(self, ts: str, *, sidechain: bool = False) -> None:
        with self.transcript.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({"type": "assistant", "timestamp": ts, "isSidechain": sidechain}) + "\n")

    def test_idle_runs_from_the_last_model_response_not_mtime_or_seen(self) -> None:
        now = time.time()
        self.transcript.write_text("x\n", encoding="utf-8")  # freshly touched
        state = {"agents": {"m": {"name": COORD, "last_ts": now - 6480, "seen": now, "transcript": str(self.transcript)}}}
        self.assertEqual(cc.coordinator_activity(state)[0], now - 6480)
        # A turn that ended without a tool call fired no hook: the transcript's last response counts.
        self.response("2027-01-15T08:00:00Z")
        self.response("2027-01-15T09:00:00Z", sidechain=True)
        state["agents"]["m"]["last_ts"] = 1.0
        self.assertEqual(cc.coordinator_activity(state)[0], NOW)

    def test_keepwarm_never_fires_past_the_ttl_and_keeps_polling(self) -> None:
        t0 = time.time()
        state = {"agents": {"m": {"name": COORD, "last_ts": t0 - cc.COORD_CACHE_TTL_SECS}, "a": {"name": WORKER, "seen": t0}}}
        clock, naps = [t0], []

        def sleep(secs: float) -> None:
            naps.append(secs)
            clock[0] += secs
            if len(naps) == 100:
                raise TimeoutError

        with self.assertRaises(TimeoutError):  # a cold timer neither fires nor expires, even past max_life
            cc.keepwarm(lambda: state, clock=lambda: clock[0], sleep=sleep, max_life=600)
        self.assertEqual(set(naps), {cc.KEEPWARM_POLL_SECS})
        naps.clear()
        # A new response makes the cache warm again and the same timer fires.
        def respond(secs: float) -> None:
            sleep(secs)
            state["agents"]["m"]["last_ts"] = t0

        clock[0] = t0
        out = cc.keepwarm(lambda: state, clock=lambda: clock[0], sleep=respond)
        self.assertTrue(out.startswith("KEEPWARM_FIRE"), out)

    def test_late_events_of_a_stopped_agent_are_ignored_until_it_is_resumed(self) -> None:
        self.hook("PreToolUse", "1", cmd="ls")
        self.hook("SubagentStop", "", last_assistant_message="[done]")
        self.hook("PostToolUse", "2", cmd="ls")
        self.hook("PostToolUseFailure", "3", cmd="ls")
        self.assertEqual(self.state()["agents"], {})
        self.hook("PreToolUse", "4", cmd="ls")
        self.hook("PostToolUse", "4", cmd="ls")
        self.assertEqual(list(self.state()["agents"]), ["a1"])
        self.hook("SubagentStop", "", last_assistant_message="[done]")  # within the dedupe window
        self.assertEqual(self.state()["agents"], {})

    def test_stopped_record_is_bounded(self) -> None:
        state: dict = {}
        for i in range(claude_lifecycle.MAX_STOPPED_AGENTS + 5):
            claude_lifecycle.record_stopped(state, f"a{i}", float(i))
        self.assertEqual(len(state["stopped"]), claude_lifecycle.MAX_STOPPED_AGENTS)
        self.assertNotIn("a0", state["stopped"])


class CheckpointGitTest(Base):
    def setUp(self) -> None:
        super().setUp()
        self.wt = self.root / "wt"
        (self.wt / "sub").mkdir(parents=True)
        (self.wt / "out").symlink_to(self.root)

    def test_permitted_forms(self) -> None:
        for cmd in (
            "git status", "git diff HEAD~1 -- src/a.rs", 'git commit -m "wip(m6): phase 1a"', 'git commit -m "a <b> | c; d"',
            "git commit -m 'x & y'", "git add -A && git commit -m checkpoint", f"git -C {self.wt} add -A",
            "git -C sub status", f"git -C {self.wt}/sub add . && git -C {self.wt} commit -am wip", "git add -n src",
            "git commit -mn",
        ):
            self.assertTrue(checkpoint_git_allowed(cmd, str(self.wt)), cmd)

    def test_refused_forms(self) -> None:
        for cmd in (
            'git commit -m "$(id)"', "git commit -m '$(id)'", "git commit -m `id`", 'git commit -m "`id`"',
            'git commit -m "$HOME"', "git commit -m $X", "git log | head", "git add -A; rm -rf x", "git add -A || true",
            "git add -A & git status", "git status &", "git status\nrm -rf x", "git commit -m 'a\nb'",
            "git diff > out.txt", "git diff 2>&1", "git log < f", "git -c core.hooksPath=/x commit -m a",
            "git --git-dir=/x status", "git --work-tree /x add .", "git -C .. add -A", f"git -C {self.root} add -A",
            "git -C out add -A", "git -C ~ add -A", "git -C add", "git commit --no-verify -m a", "git commit -n -m a",
            "git commit -anm a", "git commit --no-verif -m a", "git commit --no-{verify,x} -m a", "git diff --output=f",
            "git diff --outp f", "git push", "git reset --hard", "git checkout .", "rm -rf x", "git add . && rm x",
            "cd x && git add .", "git add . &&", "&& git status", "git status # x", "(git status)", "git add \\\n .",
            "GIT_DIR=/x git status", 'git commit -m "unterminated', "git",
        ):
            self.assertFalse(checkpoint_git_allowed(cmd, str(self.wt)), cmd)
        self.assertFalse(checkpoint_git_allowed(f"git -C {self.wt} add -A", ""))

    def test_halt_modes_use_the_allowlists(self) -> None:
        def blocked(mode: str, cmd: str) -> bool:
            inst = {"halted": {"mode": mode, "reason": "r"}}
            payload = {"tool_name": "Bash", "cwd": str(self.wt), "tool_input": {"command": cmd}}
            return check_halted_pre_tool(inst, payload) is not None

        self.assertFalse(blocked("checkpoint", "git add -A && git commit -m checkpoint"))
        self.assertFalse(blocked("halt", "git status"))
        for cmd in ("git add -A", "git commit -m a", "git status\nrm -rf x", "git status && git diff"):
            self.assertTrue(blocked("halt", cmd), cmd)


class WorktreeSeedTest(Base):
    def setUp(self) -> None:
        super().setUp()
        self.repo = self.make_repo()
        self.wt = self.root / "wt"
        git(self.repo, "worktree", "add", "-q", "--detach", str(self.wt), "main")

    def source_db(self) -> None:
        (self.repo / ".codegraph").mkdir()
        con = sqlite3.connect(self.repo / ".codegraph" / "codegraph.db")
        con.execute("CREATE TABLE t (k)")
        con.commit()
        con.close()

    def test_first_pre_tool_use_seeds_outside_the_lock(self) -> None:
        self.source_db()
        real = claude_lifecycle.seed_worktree

        def checked(worktree: Path) -> str | None:
            with open(self.sdir / "state.lock", "a+") as lock:  # raises if the hook still holds the state lock
                cw.fcntl.flock(lock, cw.fcntl.LOCK_EX | cw.fcntl.LOCK_NB)
            return real(worktree)

        fake = subprocess.CompletedProcess([], 0, "", "")
        real_run = subprocess.run
        run = lambda cmd, *a, **kw: fake if cmd[0] == "codegraph" else real_run(cmd, *a, **kw)  # noqa: E731
        with mock.patch.object(claude_lifecycle, "seed_worktree", checked), mock.patch.object(subprocess, "run", run):
            self.hook("PreToolUse", "1", cmd="ls", cwd=self.wt)
        self.assertTrue((self.wt / ".codegraph" / "codegraph.db").is_file())
        self.assertEqual(self.alerts(), "")

    def test_failure_alerts_once_and_never_blocks_or_inits(self) -> None:
        with mock.patch.object(claude_lifecycle, "seed_worktree_codegraph",
                               wraps=claude_lifecycle.seed_worktree_codegraph) as seed:
            out = self.hook("PreToolUse", "1", cmd="ls", cwd=self.wt)
            self.hook("PreToolUse", "2", cmd="ls", cwd=self.wt)
        self.assertEqual(out, {})
        self.assertEqual(seed.call_count, 1)
        self.assertFalse(seed.call_args.kwargs["allow_init_fallback"])
        self.assertEqual(self.alerts().count("CodeGraph seed failed"), 1)

    def test_main_checkout_and_main_session_are_not_seeded(self) -> None:
        with mock.patch.object(claude_lifecycle, "seed_worktree") as seed:
            self.hook("PreToolUse", "1", cmd="ls", cwd=self.repo)
            self.hook("PreToolUse", "2", cmd="ls", cwd=self.wt, agent=None, name=COORD)
        seed.assert_not_called()

    def test_settings_branch_worktrees_from_head(self) -> None:
        settings = json.loads((SCRIPT.parent.parent / ".claude" / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual(settings["worktree"]["baseRef"], "head")


class ShellReadAndEditTest(Base):
    def test_one_pattern_is_shared_with_the_audit_and_only_source_paths_count(self) -> None:
        self.assertIs(metrics.shell_read_paths, shell_reads.shell_read_paths)
        self.assertIs(claude_adapter.SHELL_READ_RE, config.SHELL_READ_RE)
        repo = Path("/r")
        for cmd, want in (
            ("cat /r/src/a.rs", ["src/a.rs"]), ("cd /r && sed -n 1,9p tests/b.rs | head", ["tests/b.rs"]),
            ("cd /r; cat src/a.rs", ["src/a.rs"]),
            ("grep -rn foo src/", ["src/"]), ("head -5 /r/.claude/worktrees/x/src/a.rs", ["src/a.rs"]),
            ("cat README.md", []), ("grep -n src/ docs/a.md", []), ("cat > src/a.rs <<'EOF'\nx\nEOF", []),
            ("echo src/a.rs", []), ("cargo test | grep src/", []), ("tail /tmp/scratch/src.log", []),
        ):
            self.assertEqual(shell_reads.shell_read_paths(cmd, repo), want, cmd)

    def test_shell_reads_reach_the_codegraph_and_chief_detectors(self) -> None:
        for i in range(15):
            self.hook("PostToolUse", f"r{i}", cmd=f"cat src/f{i}.rs")
        self.assertIn("[W10_NO_CODEGRAPH]", self.alerts())
        for i in range(13):
            self.hook("PostToolUse", f"c{i}", cmd=f"sed -n 1,5p tests/f{i}.rs", agent="c1",
                      name="arkhe-claude-chief-scientist")
        self.assertIn("[W10_CHIEF_READS]", self.alerts())
        self.assertEqual(self.state()["agents"]["c1"]["chief_reads"], 13)

    def test_shell_edit_of_the_repo_counts_and_scratch_writes_do_not(self) -> None:
        repo = self.make_repo()

        def run(tid: str, cmd: str, path: Path) -> dict:
            self.hook("PreToolUse", tid, cmd=cmd, cwd=repo)
            path.parent.mkdir(exist_ok=True)
            path.write_text("changed\n", encoding="utf-8")
            self.hook("PostToolUse", tid, cmd=cmd, cwd=repo)
            return self.state()["agents"]["a1"]

        inst = run("1", "echo x > scratch/n.md", repo / "scratch" / "n.md")
        self.assertFalse(inst.get("edited"))
        inst = run("2", f"echo x > {self.root}/elsewhere", self.root / "elsewhere")
        self.assertFalse(inst.get("edited"))
        inst = run("3", "echo changed > src/lib.rs", repo / "src" / "lib.rs")
        self.assertTrue(inst["edited"])
        self.assertEqual(inst["last_progress_event"][WORKER], "edit")


class DriftAndPreflightTest(Base):
    def setUp(self) -> None:
        super().setUp()
        self.repo = self.make_repo()
        self.stamp = git(self.repo, "rev-parse", "main").strip()

    def commit(self, message: str) -> None:
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", message)

    def drift(self, stamp: str) -> bool:
        return drift_is_markdown_only(
            lambda *a: subprocess.run(["git", *a], cwd=self.repo, capture_output=True, text=True, check=False), stamp
        )

    def test_only_markdown_drift_is_accepted(self) -> None:
        (self.repo / "docs.md").write_text("d\n", encoding="utf-8")
        self.commit("docs")
        self.assertTrue(self.drift(self.stamp))
        for bad in ("", "0" * 40, "nonsense", "--all"):
            self.assertFalse(self.drift(bad), bad)
        git(self.repo, "mv", "src/lib.rs", "src/lib.md")
        self.commit("rename source")
        self.assertFalse(self.drift(self.stamp))

    def preflight(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run([sys.executable, str(SCRIPT), "preflight", "--role", "verifier", "--repo", str(self.repo)],
                              capture_output=True, text=True, check=False)

    def add_alerts(self, count: int) -> None:
        with cw.locked_state(self.sdir, time.time()) as state:
            for i in range(count):
                cw._add_alert(state, f"[W1_SIZE] alert {i}", time.time())

    def test_preflight_prints_and_consumes_alerts_and_quota_on_ok_and_fail(self) -> None:
        (self.repo / ".codegraph").mkdir()
        (self.repo / ".codegraph" / "codegraph.db").touch()
        with cw.locked_state(self.sdir, time.time()) as state:
            state["indexed_head"] = self.stamp
        (self.repo / "docs.md").write_text("d\n", encoding="utf-8")
        self.commit("docs")
        self.add_alerts(30)
        ok = self.preflight()
        lines = ok.stdout.strip().splitlines()
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertTrue(lines[0].startswith("PREFLIGHT_OK"), ok.stdout)
        self.assertIn("alert 0", ok.stdout)
        self.assertIn("more alerts", ok.stdout)
        self.assertTrue(lines[-1].startswith("STATUS QUOTA_"))
        self.assertLessEqual(len(lines), cw.REPORT_MAX_LINES)
        self.assertEqual(self.state()["alerts"], [])
        (self.repo / "src" / "lib.rs").write_text("fn b() {}\n", encoding="utf-8")
        self.commit("source")
        self.add_alerts(1)
        fail = self.preflight()
        self.assertEqual(fail.returncode, 1)
        self.assertIn("PREFLIGHT_FAIL claude indexed_head", fail.stdout)
        self.assertIn("alert 0", fail.stdout)
        self.assertIn("STATUS QUOTA_", fail.stdout)


if __name__ == "__main__":
    unittest.main()
