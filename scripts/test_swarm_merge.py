from __future__ import annotations

import contextlib
import io
import json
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
        self.base = Path(self.tmp.name)
        self.root = self.base / "repo"
        self.state_dir = self.base / "swarm-state"
        self.root.mkdir()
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

    def _merge(
        self,
        branch: str = "feature",
        *,
        runner: Callable | None = None,
        watchdog_file: Path | None = None,
        allow_auth: set[str] | None = None,
    ) -> tuple[int, str, str, str]:
        output = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(err):
            result = swarm_merge.merge_branch(
                self.root,
                branch,
                reindex_only=False,
                brain_dir=self.root / "missing-brain",
                swarm_id="swarm001",
                state_dir=self.state_dir,
                watchdog_file=watchdog_file,
                allow_auth=allow_auth,
                runner=runner or self._runner,
            )
        return result, (self.root / "tracked.txt").read_text(encoding="utf-8"), output.getvalue(), err.getvalue()

    def _commit_on_branch(self, branch: str, rel_path: str, content: str, msg: str = "change") -> None:
        subprocess.run(["git", "-C", str(self.root), "checkout", "-qb", branch, "main"], check=True)
        target = self.root / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", rel_path], check=True)
        subprocess.run(["git", "-C", str(self.root), "commit", "-qm", msg], check=True)
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "main"], check=True)

    def test_fast_forward_checks_budget_then_refreshes_index(self) -> None:
        result, content, output, _ = self._merge()
        self.assertEqual(result, 0)
        self.assertEqual(content, "feature\n")
        self.assertIn("MERGE_OK", output)
        self.assertTrue(any(command[:2] == ["codegraph", "sync"] for command in self.calls))
        self.assertTrue(any("--range" in command for command in self.calls))
        indexed_head = (self.state_dir / "indexed_head").read_text(encoding="utf-8").strip()
        self.assertEqual(indexed_head, subprocess.check_output(["git", "-C", str(self.root), "rev-parse", "HEAD"], text=True).strip())
        self.assertFalse((self.state_dir / "verifier_pending.json").exists())

    def test_non_main_and_dirty_worktrees_are_refused(self) -> None:
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "feature"], check=True)
        result, _, _, _ = self._merge()
        self.assertEqual(result, 1)
        subprocess.run(["git", "-C", str(self.root), "checkout", "-q", "main"], check=True)
        (self.root / "untracked").write_text("dirty", encoding="utf-8")
        result, _, _, _ = self._merge()
        self.assertEqual(result, 1)

    def test_budget_failure_prevents_merge(self) -> None:
        def runner(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
            if command[0] == sys.executable:
                return subprocess.CompletedProcess(command, 1, "SIZE_BUDGET_FAIL\n", "")
            return self._runner(command, cwd)

        result, content, _, _ = self._merge(runner=runner)
        self.assertEqual(result, 1)
        self.assertEqual(content, "base\n")

    def test_guarded_diff_blocks_golden_without_auth_and_allows_with_auth(self) -> None:
        self._commit_on_branch("golden", "tests/golden_traces.rs", "// updated\n", "golden edit")
        rc, _, _, err = self._merge("golden")
        self.assertEqual(rc, 1)
        self.assertIn("W3_GOLDEN", err)
        self.assertIn("MERGE_FAIL guarded_diff", err)
        self.assertFalse((self.root / "tests" / "golden_traces.rs").exists())

        wd = self.base / "wd.json"
        wd.write_text(json.dumps({"authorized_tokens": ["golden_traces"]}), encoding="utf-8")
        rc_ok, _, out_ok, err_ok = self._merge("golden", watchdog_file=wd)
        self.assertEqual(rc_ok, 0, err_ok)
        self.assertIn("MERGE_OK", out_ok)
        self.assertTrue((self.state_dir / "verifier_pending.json").is_file())

    def test_guarded_diff_blocks_holdout_and_allows_docs_instructions_or_auth(self) -> None:
        self._commit_on_branch("holdout-doc", "docs/instructions/note.md", "HOLDOUT_BANKS\n", "doc")
        rc_doc, _, _, err_doc = self._merge("holdout-doc")
        self.assertEqual(rc_doc, 0, err_doc)

        self._commit_on_branch("holdout-src", "src/holdout.rs", "const X: &str = \"HOLDOUT_BANKS\";\n", "holdout")
        rc, _, _, err = self._merge("holdout-src")
        self.assertEqual(rc, 1)
        self.assertIn("W3_HOLDOUT", err)
        self.assertIn("MERGE_FAIL guarded_diff", err)

        rc_ok, _, _, err_ok = self._merge("holdout-src", allow_auth={"seal"})
        self.assertEqual(rc_ok, 0, err_ok)

    def test_guarded_diff_blocks_guardrail_removal_and_allows_replacement_or_docs(self) -> None:
        (self.root / "src").mkdir(exist_ok=True)
        (self.root / "src" / "guard.rs").write_text("let c = SproutBlockedMaxNodes;\n", encoding="utf-8")
        (self.root / "docs").mkdir(exist_ok=True)
        (self.root / "docs" / "notes.md").write_text("SproutBlockedMaxNodes\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.root), "commit", "-qm", "seed guardrail"], check=True)

        self._commit_on_branch("drop-doc", "docs/notes.md", "removed\n", "doc edit")
        self.assertEqual(self._merge("drop-doc")[0], 0)

        self._commit_on_branch("drop-guard", "src/guard.rs", "let c = 0;\n", "drop")
        rc, _, _, err = self._merge("drop-guard")
        self.assertEqual(rc, 1)
        self.assertIn("W4_GUARDRAIL", err)
        self.assertIn("MERGE_FAIL guarded_diff", err)

        self._commit_on_branch("replace-guard", "src/guard.rs", "let c = SproutBlockedMaxNodes + 1;\n", "replace")
        rc_ok, _, _, err_ok = self._merge("replace-guard")
        self.assertEqual(rc_ok, 0, err_ok)
        pending = json.loads((self.state_dir / "verifier_pending.json").read_text(encoding="utf-8"))
        self.assertEqual(pending["files"], ["src/guard.rs"])
        self.assertIn("head", pending)
        self.assertIn("ts", pending)


if __name__ == "__main__":
    unittest.main()
