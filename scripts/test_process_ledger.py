from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import process_ledger as pl  # noqa: E402


class ProcessLedgerTests(unittest.TestCase):
    def test_suites_are_recognized_and_scoped_tests_are_not(self) -> None:
        self.assertEqual(pl.suites_in("cargo +1.100.1 test --locked > t.log 2>&1; echo $?"), ["tests"])
        self.assertEqual(pl.suites_in("cargo test --locked 2>&1 | tee t.log"), ["tests"])
        self.assertEqual(pl.suites_in("cargo test --locked --lib stats"), [])
        self.assertEqual(pl.suites_in("cargo test --locked --test golden_traces"), [])
        self.assertEqual(pl.suites_in("python3 scripts/check_retained_baselines.py --fast --skip-golden"), ["fast"])
        self.assertEqual(pl.suites_in("check_retained_baselines.py --require-clean --rebuild"), ["strict"])
        self.assertEqual(pl.suites_in("target/release/arkhe verify-m6 --banks 5 --seed-offset 5200"), ["seeds"])

    def test_change_classes(self) -> None:
        self.assertEqual(pl.classify([]), "same source; nothing changed")
        self.assertEqual(pl.classify(["docs/a.md"]), "same source; docs only")
        self.assertEqual(pl.classify(["docs/a.md", "scripts/x.py"]), "same source; scripts or toolchain changed")
        self.assertEqual(pl.classify(["tests/cli.rs"]), "same source; tests/ changed")
        self.assertEqual(pl.classify(["src/a/wake_tests.rs", "src/stats/tests.rs"]), "src, test files only")
        self.assertEqual(pl.classify(["src/a/wake_tests.rs", "src/stats.rs"]), "src")

    def test_only_long_suite_runs_are_listed(self) -> None:
        def event(stamp: str, block: dict[str, object]) -> str:
            return json.dumps({"timestamp": f"2026-12-25T{stamp}Z", "message": {"content": [block]}})

        def call(ident: str, command: str) -> dict[str, object]:
            return {"type": "tool_use", "name": "Bash", "id": ident, "input": {"command": command}}

        lines = [
            event("10:00:00", call("a", "cargo test --locked")),
            event("10:11:00", {"type": "tool_result", "tool_use_id": "a", "content": [{"type": "text", "text": "exit=0\n"}]}),
            event("10:12:00", call("b", "cargo test --locked")),
            event("10:13:00", {"type": "tool_result", "tool_use_id": "b"}),
            event("10:14:00", call("c", "sleep 900")),
            event("10:29:00", {"type": "tool_result", "tool_use_id": "c"}),
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "s.jsonl"
            path.write_text("\n".join(lines), encoding="utf-8")
            runs = pl.long_runs(path, 4)
        self.assertEqual([(run["minutes"], run["suites"], run["exit"]) for run in runs], [(11.0, ["tests"], "0")])

    def test_the_log_of_a_run_is_found_through_shell_variables(self) -> None:
        self.assertEqual(pl.log_path('L=/tmp/s/test.log; cargo test --locked > $L 2>&1; echo "exit=$?"'), "/tmp/s/test.log")
        self.assertEqual(pl.log_path("cd /r && M=/r/m && x --json-out a.json > ${M}/x.log 2>&1"), "/r/m/x.log")
        self.assertEqual(pl.log_path("cargo test --locked 2>&1 | tee t.log"), "t.log")
        self.assertIsNone(pl.log_path("cargo test --locked 2>/dev/null"))
        self.assertIsNone(pl.log_path("cargo test --locked > /dev/null 2>&1"))


if __name__ == "__main__":
    unittest.main()
