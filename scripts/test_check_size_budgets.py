from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_size_budgets as budgets  # noqa: E402


class SizeBudgetTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.config_path = self.root / "docs" / "size_budgets.json"
        self.config_path.parent.mkdir(parents=True)
        self.config = {
            "rules": [
                {"pattern": "src/**/*.rs", "max_lines": 4, "hint": "split"},
                {"pattern": "docs/**/*.md", "max_bytes": 32, "hint": "archive"},
            ],
            "exempt": ["docs/archive/**"],
            "slack_pct": 2,
            "evidence_json_allow": [r"(?:^|/)retained_baselines_closeout[^/]*\.json$"],
            "grandfathered": {},
        }
        self._write_config()

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _write_config(self) -> None:
        self.config_path.write_text(json.dumps(self.config), encoding="utf-8")

    def _run(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                str(Path(budgets.__file__)),
                "--root",
                str(self.root),
                "--config",
                str(self.config_path),
                *args,
            ],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_new_oversized_source_file_fails(self) -> None:
        path = self.root / "src" / "large.rs"
        path.parent.mkdir()
        path.write_text("a\n" * 5, encoding="utf-8")
        result = self._run("--all")
        self.assertEqual(result.returncode, 1)
        self.assertIn("SIZE_BUDGET_FAIL src/large.rs lines=5 limit=4", result.stdout)

    def test_grandfathered_slack_allows_small_growth_and_rejects_excess(self) -> None:
        path = self.root / "src" / "old.rs"
        path.parent.mkdir()
        path.write_text("a\n" * 100, encoding="utf-8")
        self.config["grandfathered"] = {"src/old.rs": {"lines": 100}}
        self._write_config()
        path.write_text("a\n" * 102, encoding="utf-8")
        self.assertEqual(self._run("--all").returncode, 0)
        path.write_text("a\n" * 103, encoding="utf-8")
        self.assertEqual(self._run("--all").returncode, 1)

    def test_tighten_never_raises_recorded_size(self) -> None:
        path = self.root / "src" / "old.rs"
        path.parent.mkdir()
        path.write_text("a\n" * 100, encoding="utf-8")
        self.config["grandfathered"] = {"src/old.rs": {"lines": 120}}
        self._write_config()
        self.assertEqual(self._run("--tighten").returncode, 0)
        updated = json.loads(self.config_path.read_text(encoding="utf-8"))
        self.assertEqual(updated["grandfathered"]["src/old.rs"]["lines"], 100)

    def test_archive_is_exempt_and_evidence_allowlist_is_enforced(self) -> None:
        archive = self.root / "docs" / "archive" / "old.md"
        archive.parent.mkdir(parents=True)
        archive.write_text("x" * 100, encoding="utf-8")
        evidence = self.root / "docs" / "evidence"
        evidence.mkdir()
        (evidence / "retained_baselines_closeout.json").write_text("{}", encoding="utf-8")
        (evidence / "intermediate.json").write_text("{}", encoding="utf-8")
        result = self._run("--all")
        self.assertEqual(result.returncode, 1)
        self.assertIn("SIZE_BUDGET_FAIL docs/evidence/intermediate.json", result.stdout)
        self.assertNotIn("docs/archive/old.md", result.stdout)

    def test_all_ignores_tracked_files_deleted_from_worktree(self) -> None:
        evidence = self.root / "docs" / "evidence" / "superseded.json"
        evidence.parent.mkdir(parents=True)
        evidence.write_text("{}", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", "docs/evidence/superseded.json"], check=True)
        evidence.unlink()

        result = self._run("--all")

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_staged_measures_index_not_worktree(self) -> None:
        path = self.root / "src" / "staged.rs"
        path.parent.mkdir()
        path.write_text("a\n" * 4, encoding="utf-8")
        subprocess.run(["git", "-C", str(self.root), "add", "src/staged.rs"], check=True)
        path.write_text("a\n" * 6, encoding="utf-8")
        self.assertEqual(self._run("--staged").returncode, 0)
        self.assertEqual(self._run("--all").returncode, 1)

    def test_pre_commit_hook_rejects_new_oversized_source_file(self) -> None:
        hook_root = self.root / "hook-repo"
        subprocess.run(["git", "init", "-q", "-b", "main", str(hook_root)], check=True)
        subprocess.run(["git", "-C", str(hook_root), "config", "user.name", "Test"], check=True)
        subprocess.run(
            ["git", "-C", str(hook_root), "config", "user.email", "test@example.invalid"], check=True
        )
        (hook_root / "scripts").mkdir()
        (hook_root / "docs").mkdir()
        (hook_root / ".githooks").mkdir()
        checker = Path(budgets.__file__)
        (hook_root / "scripts" / checker.name).write_text(
            checker.read_text(encoding="utf-8"), encoding="utf-8"
        )
        config = json.loads(json.dumps(budgets.DEFAULT_CONFIG))
        (hook_root / "docs" / "size_budgets.json").write_text(json.dumps(config), encoding="utf-8")
        hook = hook_root / ".githooks" / "pre-commit"
        hook.write_text(
            '#!/bin/sh\nexec python3 "$(git rev-parse --show-toplevel)/scripts/check_size_budgets.py" --staged\n',
            encoding="utf-8",
        )
        hook.chmod(0o755)
        subprocess.run(
            ["git", "-C", str(hook_root), "config", "core.hooksPath", ".githooks"], check=True
        )
        subprocess.run(["git", "-C", str(hook_root), "add", "."], check=True)
        subprocess.run(["git", "-C", str(hook_root), "commit", "-qm", "install hook"], check=True)
        large = hook_root / "src" / "large.rs"
        large.parent.mkdir()
        large.write_text("fn large() {}\n" * 1500, encoding="utf-8")
        subprocess.run(["git", "-C", str(hook_root), "add", "src/large.rs"], check=True)
        commit = subprocess.run(
            ["git", "-C", str(hook_root), "commit", "-qm", "oversized source"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(commit.returncode, 0)
        self.assertIn("SIZE_BUDGET_FAIL src/large.rs", commit.stdout + commit.stderr)


if __name__ == "__main__":
    unittest.main()
