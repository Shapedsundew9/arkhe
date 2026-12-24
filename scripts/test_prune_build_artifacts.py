from __future__ import annotations

import contextlib
import fcntl
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prune_build_artifacts as pba  # noqa: E402

HOUR = 3600


def git(root: Path, *args: str) -> None:
    subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True)


class PruneTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        base = Path(self.tmp.name).resolve()
        self.main = base / "repo"
        self.main.mkdir()
        git(self.main, "init", "-q", "-b", "main")
        git(self.main, "config", "user.name", "Test")
        git(self.main, "config", "user.email", "test@example.invalid")
        (self.main / ".gitignore").write_text("target/\n", encoding="utf-8")
        git(self.main, "add", ".")
        git(self.main, "commit", "-qm", "base")
        self.tree = base / "elsewhere" / "wt"  # not under .claude/worktrees
        git(self.main, "worktree", "add", "-q", "-b", "wt", str(self.tree))
        self.now = time.time()

    def build(self, root: Path, *names: str, hours: float = 48) -> None:
        for name in names:
            path = root / "target" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"x" * 8192)
            os.utime(path, (self.now - hours * HOUR,) * 2)
        for folder, _, _ in os.walk(root / "target", topdown=False):
            os.utime(folder, (self.now - hours * HOUR,) * 2)

    def prune(self, processes: list[pba.Process] | None = None, **kwargs) -> pba.Report:
        return pba.prune(self.main, now=self.now, processes=processes or [], **kwargs)

    @staticmethod
    def process(name: str = "arkhe", cwd: str = "/", paths: tuple[str, ...] = (), cmdline: str = "") -> pba.Process:
        return pba.Process(1, name, cwd, paths, cmdline)

    # ------------------------------------------------------------ worktrees

    def test_idle_worktree_target_is_deleted_and_the_worktree_kept(self) -> None:
        self.build(self.tree, "debug/deps/a", "release/arkhe", "CACHEDIR.TAG")
        report = self.prune()
        self.assertFalse((self.tree / "target").exists())
        self.assertTrue((self.tree / ".gitignore").is_file())
        self.assertGreater(report.freed, 0)
        self.assertIn("PRUNE_OK", pba.summary(report)[-1])

    def test_recently_built_worktree_is_kept(self) -> None:
        self.build(self.tree, "debug/deps/old")
        fresh = self.tree / "target" / "debug" / "deps" / "old"
        os.utime(fresh, (self.now - HOUR,) * 2)
        self.assertEqual(self.prune().freed, 0)
        self.assertTrue(fresh.exists())

    def test_study_data_in_target_is_kept_and_reported(self) -> None:
        self.build(self.tree, "debug/a", "triage/base_m4c.json", "verify.json")
        report = self.prune()
        self.assertFalse((self.tree / "target" / "debug").exists())
        self.assertTrue((self.tree / "target" / "triage" / "base_m4c.json").is_file())
        self.assertTrue((self.tree / "target" / "verify.json").is_file())
        self.assertIn("triage,verify.json", "\n".join(report.notes))

    def test_worktree_in_use_is_kept(self) -> None:
        self.build(self.tree, "release/arkhe")
        binary = str(self.tree / "target" / "release" / "arkhe")
        for proc in (
            self.process(cwd=str(self.tree)),
            self.process(paths=(binary,)),
            self.process(name="python3", cmdline=f"python3 sweep.py --bin={binary}"),
        ):
            with self.subTest(proc=proc):
                self.assertEqual(self.prune([proc]).freed, 0)
                self.assertTrue(Path(binary).exists())
        # A sibling whose name only shares the prefix does not count as use.
        self.assertGreater(self.prune([self.process(cwd=f"{self.tree}-other")]).freed, 0)

    def test_locked_worktree_is_kept(self) -> None:
        self.build(self.tree, "debug/a")
        git(self.main, "worktree", "lock", str(self.tree))
        self.assertEqual(self.prune().freed, 0)
        self.assertTrue((self.tree / "target" / "debug" / "a").exists())

    def test_symlinked_or_tracked_target_is_never_touched(self) -> None:
        shared = Path(self.tmp.name) / "shared"
        (shared / "debug").mkdir(parents=True)
        (self.tree / "target").symlink_to(shared)
        self.assertEqual(self.prune().freed, 0)
        self.assertTrue((shared / "debug").is_dir())
        (self.tree / "target").unlink()
        self.build(self.tree, "debug/a")
        git(self.tree, "add", "-f", "target/debug/a")
        self.assertEqual(self.prune().freed, 0)
        self.assertTrue((self.tree / "target" / "debug" / "a").exists())

    def test_leftovers_of_an_interrupted_run_are_removed(self) -> None:
        self.build(self.tree, ".pruned-123/debug/a", hours=0)
        self.prune()
        self.assertFalse((self.tree / "target" / ".pruned-123").exists())

    # ------------------------------------------------------------ main checkout

    def test_main_debug_is_capped_and_everything_else_kept(self) -> None:
        kept = ("release/arkhe", "rg4/base_m3.jsonl", "package/a.crate", "verify-m1a-dev.json")
        self.build(self.main, "debug/deps/a", *kept)
        self.assertEqual(self.prune(max_debug_gb=1).freed, 0)
        self.assertTrue((self.main / "target" / "debug").exists())
        self.assertGreater(self.prune(max_debug_gb=0).freed, 0)
        self.assertFalse((self.main / "target" / "debug").exists())
        for name in kept:
            self.assertTrue((self.main / "target" / name).is_file(), name)

    def test_main_debug_is_kept_during_a_build(self) -> None:
        self.build(self.main, "debug/deps/a")
        lock = str(self.main / "target" / "debug" / ".cargo-lock")
        for proc in (self.process(name="cargo", cwd=str(self.main)), self.process(name="x", paths=(lock,))):
            with self.subTest(proc=proc):
                self.assertEqual(self.prune([proc], max_debug_gb=0).freed, 0)
        # A shell or editor that merely sits in the checkout does not block the cap.
        self.assertGreater(self.prune([self.process(name="bash", cwd=str(self.main))], max_debug_gb=0).freed, 0)

    # ------------------------------------------------------------ behaviour of the command

    def test_dry_run_deletes_nothing(self) -> None:
        self.build(self.tree, "debug/a")
        self.build(self.main, "debug/a")
        report = self.prune(dry_run=True, max_debug_gb=0)
        self.assertEqual(sum(line.startswith("would delete") for line in report.lines), 2)
        self.assertTrue((self.tree / "target" / "debug" / "a").exists())
        self.assertTrue((self.main / "target" / "debug" / "a").exists())

    def test_nothing_is_deleted_when_processes_cannot_be_listed(self) -> None:
        self.build(self.tree, "debug/a")
        with mock.patch.object(pba, "list_processes", return_value=None):
            report = pba.prune(self.main, now=self.now)
        self.assertIn("PRUNE_WARN", report.lines[0])
        self.assertTrue((self.tree / "target" / "debug" / "a").exists())

    def test_a_second_concurrent_run_does_nothing(self) -> None:
        self.build(self.tree, "debug/a")
        with (self.main / ".git" / "prune_build_artifacts.lock").open("w") as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            self.assertEqual(self.prune().freed, 0)
        self.assertGreater(self.prune().freed, 0)

    def test_failure_is_a_warning_not_an_error(self) -> None:
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as plain, contextlib.redirect_stdout(out):
            self.assertEqual(pba.main(["--root", plain, "--quiet"]), 0)
        self.assertIn("PRUNE_WARN", out.getvalue())

    def test_quiet_run_prints_nothing_when_there_is_nothing_to_do(self) -> None:
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(pba.main(["--root", str(self.main), "--quiet"]), 0)
        self.assertEqual(out.getvalue(), "")

    def test_live_process_is_detected(self) -> None:
        self.build(self.tree, "debug/a")
        with subprocess.Popen(["sleep", "30"], cwd=self.tree) as child:
            try:
                self.assertEqual(pba.prune(self.main, now=self.now).freed, 0)
            finally:
                child.kill()

    def test_only_clean_merged_worktrees_are_listed(self) -> None:
        trees = pba.list_worktrees(self.main)[1:]
        self.assertEqual(pba.removable_worktrees(self.main, trees), [self.tree])
        (self.tree / "new.txt").write_text("wip\n", encoding="utf-8")
        self.assertEqual(pba.removable_worktrees(self.main, trees), [])
        git(self.tree, "add", ".")
        git(self.tree, "commit", "-qm", "unmerged")
        self.assertEqual(pba.removable_worktrees(self.main, trees), [])

    def test_session_start_hook_runs_this_script(self) -> None:
        settings = json.loads((Path(pba.__file__).parents[1] / ".claude" / "settings.json").read_text(encoding="utf-8"))
        commands = [hook["command"] for group in settings["hooks"]["SessionStart"] for hook in group["hooks"]]
        self.assertTrue(any("prune_build_artifacts.py" in cmd and "--quiet" in cmd for cmd in commands))


if __name__ == "__main__":
    unittest.main()
