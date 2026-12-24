#!/usr/bin/env python3
"""Unit tests for scripts/check_strategy_tables.py."""

from __future__ import annotations

import copy
import sys
import tempfile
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

    def test_unknown_or_retired_antigravity_model_in_strategy_fails(self) -> None:
        text = cst.STRATEGY_PATH.read_text(encoding="utf-8")
        retired = (
            "| `gemini-4-hydrogen-xhigh` | Impl Worker (opt-in) | `4.9` | `1,876` | `3.4K` | `75K` | `112K` "
            "| ~36 | `140K` | `200K` | `300K` | `~3.4 pts` |\n"
        )
        mutated = text.replace("| `gemini-4-carbon-high`", retired + "| `gemini-4-carbon-high`", 1)
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "strategy.md"
            p.write_text(mutated, encoding="utf-8")
            errs = cst.check_strategy_tables(strategy_path=p)
        self.assertTrue(
            any("gemini-4-hydrogen-xhigh" in e and "not in agent_roles.json" in e for e in errs),
            errs,
        )

    def test_missing_registered_antigravity_profile_fails(self) -> None:
        reg = copy.deepcopy(agent_roles.load_registry())
        reg["harnesses"]["antigravity"]["model_session_profiles"]["gemini-4-carbon-medium"] = {
            "quota_pts_per_mwtok": 51.3,
            "target_warmup_ctx": 80000,
            "min_restart_ctx": 150000,
            "target_ctx": 200000,
            "max_ctx": 220000,
            "long_cmd_ctx_gate": 80000,
        }
        errs = cst.check_strategy_tables(registry=reg)
        self.assertTrue(
            any("missing registered antigravity profile: gemini-4-carbon-medium" in e for e in errs),
            errs,
        )

    def test_verifier_variant_smax_drift_and_missing_primary_fail(self) -> None:
        text = cst.STRATEGY_PATH.read_text(encoding="utf-8")
        mutated = text.replace(
            "| `gemini-helium-medium` | Verifier (Test-First) | `4.9` | `444` | `2.0K` | `80K` | `99K` | ~45 | `155K` | `230K` | `305K` ",
            "| `gemini-helium-medium` | Verifier (Test-First) | `4.9` | `444` | `2.0K` | `80K` | `99K` | ~45 | `155K` | `230K` | `335K` ",
        )
        mutated = "\n".join(
            ln for ln in mutated.splitlines() if "Coordinator / Monitor" not in ln
        ) + "\n"
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "strategy.md"
            p.write_text(mutated, encoding="utf-8")
            errs = cst.check_strategy_tables(strategy_path=p)
        self.assertTrue(any("Verifier" in e and "S_max:" in e for e in errs), errs)
        self.assertTrue(any("missing primary" in e and "gemini-helium-medium" in e for e in errs), errs)


if __name__ == "__main__":
    unittest.main()
