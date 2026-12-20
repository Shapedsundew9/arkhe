#!/usr/bin/env python3
"""Unit tests for scripts/check_strategy_tables.py."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
import check_strategy_tables as cst  # noqa: E402


class StrategyTablesTest(unittest.TestCase):
    def test_checked_in_strategy_matches_registry(self) -> None:
        self.assertEqual(cst.check_strategy_tables(), [])

    def test_drift_in_claude_profile_fails(self) -> None:
        reg = copy.deepcopy(agent_roles.load_registry())
        reg["harnesses"]["claude"]["model_session_profiles"]["sonnet"]["eoq"]["warmup_ctx"] = 99000
        errs = cst.check_strategy_tables(registry=reg)
        self.assertTrue(any("§5.3 sonnet" in e and "X:" in e for e in errs), errs)

    def test_drift_in_antigravity_profile_fails(self) -> None:
        reg = copy.deepcopy(agent_roles.load_registry())
        reg["harnesses"]["antigravity"]["model_session_profiles"]["gemini-4-neon-high"]["max_ctx"] = 250000
        errs = cst.check_strategy_tables(registry=reg)
        self.assertTrue(any("§5.1 gemini-4-neon-high" in e and "S_max:" in e for e in errs), errs)


if __name__ == "__main__":
    unittest.main()
