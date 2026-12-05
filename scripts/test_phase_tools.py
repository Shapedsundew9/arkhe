from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phase_ledger  # noqa: E402
import phase_hygiene  # noqa: E402


class PhaseToolTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.brain = self.root / "brain"
        self.swarm_id = "swarm-123"
        self.ledger = phase_ledger.ledger_path(self.brain, self.swarm_id)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_phase_ledger_sets_and_shows_all_operational_fields(self) -> None:
        result = phase_ledger.main(
            [
                "set",
                "--swarm-id",
                self.swarm_id,
                "--brain-dir",
                str(self.brain),
                "--milestone",
                "M5",
                "--phase",
                "R1",
                "--subphase",
                "R1a",
                "--phase-start-head",
                "abc123",
                "--main-head",
                "def456",
                "--open-dr",
                "DR #63",
                "--parked-worker",
                "worker-1",
                "--spawn-count",
                "R1a=2",
                "--quota-pct",
                "87",
                "--quota-reset",
                "2026-12-05T23:00:00Z",
                "--next-action",
                "verify R1",
            ]
        )
        self.assertEqual(result, 0)
        value = json.loads(self.ledger.read_text(encoding="utf-8"))
        self.assertEqual(value["milestone"], "M5")
        self.assertEqual(value["spawn_counts"], {"R1a": 2})
        self.assertEqual(value["quota"]["pct"], 87)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = phase_ledger.main(["show", "--swarm-id", self.swarm_id, "--brain-dir", str(self.brain)])
        self.assertEqual(result, 0)
        self.assertIn('"phase": "R1"', output.getvalue())

    def test_hygiene_reports_stray_json_and_hot_oversized_reads(self) -> None:
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.root)], check=True)
        scripts = self.root / "scripts"
        scripts.mkdir()
        (scripts / "check_size_budgets.py").write_text("", encoding="utf-8")
        (scripts / "check_doc_links.py").write_text("", encoding="utf-8")
        large = self.root / "src" / "large.rs"
        large.parent.mkdir()
        large.write_text("line\n" * 1501, encoding="utf-8")
        (self.root / "scratch.json").write_text("{}", encoding="utf-8")
        docs = self.root / "docs"
        docs.mkdir()
        (docs / "intermediate.json").write_text("{}", encoding="utf-8")
        self.ledger.parent.mkdir(parents=True)
        self.ledger.write_text(json.dumps({"phase_start_head": "abc123"}), encoding="utf-8")

        def runner(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
            if command[:2] == ["git", "rev-parse"]:
                return subprocess.CompletedProcess(command, 0, "def456\n", "")
            if command[:3] == ["git", "ls-files", "--others"]:
                return subprocess.CompletedProcess(command, 0, "scratch.json\ndocs/intermediate.json\n", "")
            return subprocess.CompletedProcess(command, 0, "SIZE_BUDGET_OK\n", "")

        state_file = self.root / "watchdog.json"
        state_file.write_text(
            json.dumps({"read_counts_by_phase": {"R1": {"src/large.rs": 5}}}), encoding="utf-8"
        )
        output = io.StringIO()
        with (
            mock.patch.object(phase_hygiene, "watchdog_state_path", return_value=state_file),
            contextlib.redirect_stdout(output),
        ):
            result = phase_hygiene.run_hygiene(
                root=self.root,
                brain_dir=self.brain,
                swarm_id=self.swarm_id,
                phase="R1",
                ledger={"phase_start_head": "abc123"},
                runner=runner,
            )
        self.assertEqual(result, 1)
        self.assertIn("HYGIENE_ACTION untracked JSON: scratch.json", output.getvalue())
        self.assertIn("reads=5 lines=1501", output.getvalue())
        self.assertTrue((self.brain / self.swarm_id / "scratch" / "hygiene_R1.md").is_file())


if __name__ == "__main__":
    unittest.main()
