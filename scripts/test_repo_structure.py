#!/usr/bin/env python3
"""Unit tests for scripts/repo_structure.py."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repo_structure as rs  # noqa: E402


class RepoStructureTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = Path(self.tmp.name) / "repo"
        (self.repo / "src" / "mod_a").mkdir(parents=True)
        (self.repo / "src" / "verify_m1").mkdir(parents=True)
        (self.repo / "docs" / "evidence" / "m1").mkdir(parents=True)
        (self.repo / "docs" / "archive").mkdir(parents=True)
        (self.repo / "scripts").mkdir(parents=True)

    def test_count_inline_cfg_test_lines_handles_named_modules_and_items(self) -> None:
        lines = [
            "pub fn prod() {}",
            "#[cfg(test)]",
            "// comment before mod",
            "mod unit_tests {",
            "    fn a() {}",
            "    fn b() { if true {} }",
            "}",
            "#[cfg(test)]",
            "mod external_tests;",
        ]
        self.assertEqual(rs.count_inline_cfg_test_lines(lines), 8)

    def test_dedicated_sibling_tests_rs_is_not_flagged_as_inline_hotspot(self) -> None:
        # Already-isolated sibling tests.rs must NOT be flagged as an inline-test hotspot.
        (self.repo / "src" / "mod_a" / "tests.rs").write_text(
            "use super::*;\n#[cfg(test)]\nmod tests {\n" + "    fn t() {}\n" * 600 + "}\n",
            encoding="utf-8",
        )
        # Production file with large inline #[cfg(test)] SHOULD be flagged.
        (self.repo / "src" / "mod_a" / "big.rs").write_text(
            "pub fn f() {}\n" * 200 + "#[cfg(test)]\nmod tests {\n" + "    fn t() {}\n" * 450 + "}\n",
            encoding="utf-8",
        )
        # Production monolith > 1500 prod lines SHOULD be flagged.
        (self.repo / "src" / "mod_a" / "mono.rs").write_text("pub fn f() {}\n" * 1600, encoding="utf-8")

        scan = rs.scan_repo_structure(self.repo)
        self.assertIsNotNone(scan)
        assert scan is not None
        flagged = {m["path"] for m in scan["monolith_rs"]}
        self.assertIn("src/mod_a/big.rs", flagged)
        self.assertIn("src/mod_a/mono.rs", flagged)
        self.assertNotIn("src/mod_a/tests.rs", flagged)

    def test_scan_detects_verify_silos_clis_docs_evidence_and_large_scripts(self) -> None:
        (self.repo / "src" / "verify_m1" / "mod.rs").write_text(
            "pub const HOLDOUT_BANKS: &[u64] = &[1];\n", encoding="utf-8"
        )
        (self.repo / "src" / "lib.rs").write_text(
            "pub enum Cmd { ExploreM2a, PilotM3, VerifyM3 }\n", encoding="utf-8"
        )
        (self.repo / "docs" / "hot.md").write_text(("word " * 100 + "\n") * 100, encoding="utf-8")
        (self.repo / "docs" / "archive" / "cold.md").write_text(("word " * 100 + "\n") * 100, encoding="utf-8")
        (self.repo / "docs" / "evidence" / "m1" / "retained_baselines_closeout_m1.json").write_text("{}", encoding="utf-8")
        (self.repo / "docs" / "evidence" / "m1" / "pilot_dev.json").write_text('{"x":1}', encoding="utf-8")
        (self.repo / "scripts" / "big_tool.py").write_text("x = 1\n" * 1100, encoding="utf-8")
        (self.repo / "scripts" / "test_big_tool.py").write_text("x = 1\n" * 1200, encoding="utf-8")

        scan = rs.scan_repo_structure(self.repo)
        assert scan is not None
        self.assertEqual(scan["holdout_guard_defs"], 1)
        self.assertEqual(scan["exploratory_clis"], ["ExploreM2a", "PilotM3"])
        self.assertEqual([d["path"] for d in scan["truncating_docs"]], ["docs/hot.md"])
        self.assertEqual(scan["deletable_evidence_jsons"], 1)
        self.assertEqual([s["path"] for s in scan["large_scripts"]], ["scripts/big_tool.py"])


if __name__ == "__main__":
    unittest.main()
