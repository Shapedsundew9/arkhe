from __future__ import annotations

import contextlib
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))
import swarm_merge  # noqa: E402


class SwarmMergeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.root)], check=True)
        subprocess.run(["git", "-C", str(self.root), "config", "user.name", "Test"], check=True)
        subprocess.run(["git", "-C", str(self.root), "config", "user.email", "test@example.invalid"], check=True)
        (self.root / "scripts").mkdir()
        (self.root / "scripts" / "check_size_budgets.py").write_text("", encoding="utf-8")
        (self.root / "tracked.txt").write_text("base\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.root), "commit", "-qm", "base"], check=True)
        subprocess.run(["git", "-C", str(self.root), "checkout", "-qb", "feature"], check=True)
        (self.root / "tracked.txt").write_text("feature\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "commit", "-qam", "feature"], check=True)
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "main"], check=True)
        self.calls: list[list[str]] = []

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _runner(self, command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
        self.calls.append(command)
        if command[0] == "codegraph":
            return subprocess.CompletedProcess(command, 0, "", "")
        if command[0] == sys.executable:
            return subprocess.CompletedProcess(command, 0, "SIZE_BUDGET_OK\n", "")
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)

    def _merge(self, runner: Callable | None = None) -> tuple[int, str, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = swarm_merge.merge_branch(
                self.root,
                "feature",
                reindex_only=False,
                brain_dir=self.root / "missing-brain",
                swarm_id="swarm001",
                state_dir=self.root / "swarm-state",
                runner=runner or self._runner,
            )
        return result, (self.root / "tracked.txt").read_text(encoding="utf-8"), output.getvalue()

    def test_fast_forward_checks_budget_then_refreshes_index(self) -> None:
        result, content, output = self._merge()
        self.assertEqual(result, 0)
        self.assertEqual(content, "feature\n")
        self.assertIn("MERGE_OK", output)
        self.assertTrue(any(command[:2] == ["codegraph", "sync"] for command in self.calls))
        self.assertTrue(any("--range" in command for command in self.calls))
        indexed_head = (self.root / "swarm-state" / "indexed_head").read_text(encoding="utf-8").strip()
        self.assertEqual(indexed_head, subprocess.check_output(["git", "-C", str(self.root), "rev-parse", "HEAD"], text=True).strip())

    def test_non_main_and_dirty_worktrees_are_refused(self) -> None:
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "feature"], check=True)
        result, _, _ = self._merge()
        self.assertEqual(result, 1)
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "main"], check=True)
        (self.root / "untracked").write_text("dirty", encoding="utf-8")
        result, _, _ = self._merge()
        self.assertEqual(result, 1)

    def test_budget_failure_prevents_merge(self) -> None:
        def runner(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
            if command[0] == sys.executable:
                return subprocess.CompletedProcess(command, 1, "SIZE_BUDGET_FAIL\n", "")
            return self._runner(command, cwd)

        result, content, _ = self._merge(runner=runner)
        self.assertEqual(result, 1)
        self.assertEqual(content, "base\n")


if __name__ == "__main__":
    unittest.main()
