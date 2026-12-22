#!/usr/bin/env python3
"""Tests for scripts/swarm_audit/common.py: shared detectors and registry-weighted tokens."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
from swarm_audit import common  # noqa: E402


class FullSuiteClassifierTest(unittest.TestCase):
    def test_unscoped_runs_are_full_suites(self) -> None:
        for cmd in ("cargo test", "cargo test --locked --no-fail-fast 2>&1 | tail", "cd x && cargo test -j 4",
                    "cargo fmt && cargo test --features=a"):
            with self.subTest(cmd=cmd):
                self.assertTrue(common.is_full_cargo_suite(cmd))

    def test_scoped_or_filtered_runs_are_not(self) -> None:
        for cmd in ("cargo test --lib", "cargo test --locked --test cli", "cargo test stats",
                    "cargo test --locked --lib stats 2>&1 | grep FAILED", "cargo clippy --all-targets", "ls"):
            with self.subTest(cmd=cmd):
                self.assertFalse(common.is_full_cargo_suite(cmd))

    def test_process_listings_and_watchdog_commands_are_not(self) -> None:
        for cmd in ("ps -eo pid,cmd | grep 'cargo test'", "python3 swarm_watchdog.py --note 'cargo test'"):
            with self.subTest(cmd=cmd):
                self.assertFalse(common.is_full_cargo_suite(cmd))


class CoordinatorReadAndTimeoutTest(unittest.TestCase):
    def test_forbidden_reads(self) -> None:
        for path in ("src/lib.rs", "/workspaces/arkhe/tests/a.rs", "docs/milestone_6_execution.md"):
            with self.subTest(path=path):
                self.assertTrue(common.FORBIDDEN_COORD_READ_RE.search(path))
        self.assertFalse(common.FORBIDDEN_COORD_READ_RE.search("docs/instructions/repo-common.md"))

    def test_timeout_exits(self) -> None:
        self.assertEqual(common.TIMEOUT_EXITS, {124, 137, 143})


class WtokTest(unittest.TestCase):
    def test_claude_matches_registry(self) -> None:
        w = agent_roles.load_registry()["harnesses"]["claude"]["token_weights"]
        tok = {"in": 100, "cw": 1000, "cw1h": 2000, "cr": 30000, "out": 400}
        want = 100 + w["write"] * 1000 + w["write_1h"] * 2000 + w["cache_read"] * 30000 + w["output"] * 400
        self.assertEqual(common.wtok(tok, "claude"), want)

    def test_antigravity_matches_registry(self) -> None:
        w = agent_roles.load_registry()["harnesses"]["antigravity"]["token_weights"]
        tok = {"in": 100, "cr": 30000, "out": 400}
        self.assertEqual(common.wtok(tok, "antigravity"), 100 + w["cache_read"] * 30000 + w["output"] * 400)

    def test_missing_keys_count_as_zero(self) -> None:
        self.assertEqual(common.wtok({}, "claude"), 0)


class PerModelWtokTest(unittest.TestCase):
    TOK = {"cr": 100_000}

    def test_each_call_is_priced_by_its_own_model(self) -> None:
        calls = [("claude-sonnet-5-6", self.TOK), ("claude-haiku-5-5", self.TOK), ("mystery", self.TOK), (None, self.TOK)]
        self.assertEqual(common.wtok_calls(calls, "claude"), 5_000 + 10_000 * 3)
        self.assertEqual(common.wtok(self.TOK, "claude", "claude-opus-5-6"), 5_000)

    def test_antigravity_calls_total_like_one_sum(self) -> None:
        tok = {"in": 7, "cr": 333, "out": 11}
        calls = [("gemini-helium-high", tok), ("gemini-4-neon-high", tok)]
        total = {k: 2 * v for k, v in tok.items()}
        self.assertEqual(common.wtok_calls(calls, "antigravity"), common.wtok(total, "antigravity"))

    def test_no_calls_weigh_nothing(self) -> None:
        self.assertEqual(common.wtok_calls([], "claude"), 0)


class ModelFamilyTest(unittest.TestCase):
    def test_unknown_model_is_not_helium(self) -> None:
        self.assertEqual(agent_roles.model_family("gemini-4-argon-high"), "unknown")
        self.assertEqual(agent_roles.model_family("gemini-4-hydrogen-high"), "hydrogen")

    def test_unknown_model_is_still_priced_like_helium(self) -> None:
        self.assertEqual(agent_roles.quota_pts_per_mwtok("gemini-4-argon-high"),
                         agent_roles.quota_pts_per_mwtok("gemini-helium-high"))


if __name__ == "__main__":
    unittest.main()
