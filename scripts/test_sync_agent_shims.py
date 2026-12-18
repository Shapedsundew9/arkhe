#!/usr/bin/env python3
"""Tests for the agent role registry (agent_roles.py) and generated shims (sync_agent_shims.py)."""

from __future__ import annotations

import unittest
from unittest import mock

import agent_roles
import sync_agent_shims


class AgentRolesTest(unittest.TestCase):
    def test_strict_check_pins_chief_scientist_stages_and_exempts_coordinator_and_monitor(self) -> None:
        self.assertEqual(agent_roles.resolve_model("chief-scientist", "antigravity"), "gemini-4-neon-high")
        self.assertEqual(agent_roles.resolve_model("chief-scientist", "antigravity", stage="s2"), "gemini-4-neon-high")
        self.assertEqual(
            agent_roles.resolve_model("chief-scientist", "antigravity", stage="s2", opt_in=True),
            "gemini-4-neon-xhigh",
        )
        self.assertEqual(agent_roles.resolve_model("chief-scientist", "antigravity", stage="s3"), "gemini-4-neon-xhigh")
        self.assertEqual(
            agent_roles.resolve_model("chief-scientist", "antigravity", stage="s3", opt_in=True),
            "gemini-4-carbon-high",
        )
        self.assertEqual(agent_roles.resolve_model("chief-scientist", "antigravity", stage="s4"), "gemini-4-neon-xhigh")
        self.assertEqual(
            agent_roles.resolve_model("chief-scientist", "antigravity", stage="s4", opt_in=True),
            "gemini-4-carbon-high",
        )
        self.assertTrue(agent_roles.check_model("chief-scientist", "gemini-4-neon-high")[0])
        self.assertTrue(agent_roles.check_model("chief-scientist", "gemini-4-neon-xhigh")[0])
        self.assertTrue(agent_roles.check_model("chief-scientist", "gemini-4-carbon-high")[0])
        self.assertFalse(agent_roles.check_model("chief_scientist", "gemini-4-carbon-xhigh")[0])
        self.assertFalse(agent_roles.check_model("chief_scientist", "gemini-helium-high")[0])
        self.assertFalse(agent_roles.check_model("chief-scientist", "gemini-4-carbon-high", stage="s2")[0])
        self.assertTrue(agent_roles.check_model("chief-scientist", "gemini-4-carbon-high", stage="s3")[0])
        self.assertTrue(agent_roles.check_model("coordinator", "anything")[0])
        self.assertTrue(agent_roles.check_model("monitor", "anything")[0])

    def test_quota_calibration_helpers(self) -> None:
        self.assertAlmostEqual(agent_roles.quota_pts_per_mwtok("gemini-helium-high"), 4.9)
        self.assertAlmostEqual(agent_roles.quota_pts_per_mwtok("gemini-4-neon-high"), 9.7)
        self.assertAlmostEqual(agent_roles.quota_pts_per_mwtok("gemini-4-carbon-high"), 51.3)
        self.assertEqual(agent_roles.projected_session_pts("gemini-4-carbon-high"), 30)
        self.assertEqual(agent_roles.projected_session_pts("gemini-4-neon-high"), 10)
        self.assertEqual(agent_roles.projected_session_pts("gemini-helium-high"), 6)
        hb = agent_roles.session_bounds("gemini-helium-high")
        self.assertEqual(hb["min_restart_ctx"], 110000)
        self.assertEqual(hb["target_ctx"], 160000)
        self.assertEqual(hb["max_ctx"], 300000)
        self.assertEqual(hb["long_cmd_ctx_gate"], 80000)
        cb = agent_roles.session_bounds("gemini-4-carbon-high")
        self.assertEqual(cb["min_restart_ctx"], 150000)
        self.assertEqual(cb["max_ctx"], 220000)

    def test_workers_and_verifiers_need_implementer_tier(self) -> None:
        self.assertTrue(agent_roles.check_model("phase1", "gemini-helium-high")[0])
        self.assertTrue(agent_roles.check_model("phase1", "gemini-4-neon-medium")[0])
        self.assertFalse(agent_roles.check_model("phase1", "gemini-4-neon-high")[0])
        self.assertFalse(agent_roles.check_model("phase1", "gemini-4-carbon-high")[0])
        self.assertEqual(agent_roles.role_for_member("verifier-p2"), "verifier")
        self.assertFalse(agent_roles.check_model("verifier-p2", "gemini-4-neon-high")[0])
        self.assertFalse(agent_roles.check_model("verifier-p2", "gemini-4-neon-medium")[0])

    def test_senior_scientist_mechanical_coordinator_and_monitor_prefixes(self) -> None:
        self.assertEqual(agent_roles.resolve_model("coordinator", "antigravity"), "gemini-helium-medium")
        self.assertEqual(agent_roles.resolve_model("watchdog", "antigravity"), "gemini-helium-medium")
        self.assertEqual(agent_roles.resolve_model("verifier", "antigravity"), "gemini-helium-medium")
        self.assertEqual(agent_roles.resolve_model("verifier", "antigravity", opt_in=True), "gemini-helium-high")
        self.assertEqual(agent_roles.resolve_model("implementation-worker", "antigravity"), "gemini-helium-high")
        self.assertEqual(agent_roles.resolve_model("implementation-worker", "antigravity", opt_in=True), "gemini-4-neon-medium")
        self.assertEqual(agent_roles.resolve_model("senior-scientist", "antigravity"), "gemini-4-neon-medium")
        self.assertEqual(agent_roles.resolve_model("senior-scientist", "antigravity", "high"), "gemini-4-neon-high")
        self.assertEqual(agent_roles.role_for_member("senior-scientist-p2"), "senior-scientist")
        self.assertEqual(agent_roles.role_for_member("monitor-3"), "watchdog")
        self.assertEqual(agent_roles.role_for_member("chief_scientist"), "chief-scientist")
        self.assertTrue(agent_roles.check_model("senior-scientist-p2", "gemini-4-neon-high")[0])
        self.assertFalse(agent_roles.check_model("senior-scientist-p2", "gemini-helium-high")[0])

    def test_non_strict_check_accepts_any_effort_of_tier(self) -> None:
        ok, _ = agent_roles.check_model("chief-scientist", "gemini-4-carbon-xhigh", strict=False)
        self.assertTrue(ok)

    def test_effort_is_encoded_only_where_the_harness_supports_it(self) -> None:
        self.assertEqual(agent_roles.resolve_model("implementation-worker", "antigravity", "high"), "gemini-helium-high")
        copilot = agent_roles.resolve_model("implementation-worker", "copilot", "high")
        self.assertEqual(copilot, agent_roles.tier_models("implementation-worker", "copilot")[0])


class SyncAgentShimsTest(unittest.TestCase):
    def test_committed_shims_are_up_to_date(self) -> None:
        self.assertEqual(sync_agent_shims.main(["--check"]), 0)

    def test_harness_restricted_skill_carries_guard(self) -> None:
        _, text = sync_agent_shims.render_skill("watchdog")
        self.assertIn("Harness-restricted", text)
        _, text = sync_agent_shims.render_skill("coordinator")
        self.assertNotIn("Harness-restricted", text)
        self.assertIn("harness/copilot.md", text)
        custom_skill = sync_agent_shims.SKILLS_DIR / "arkhe-instructions" / "SKILL.md"
        self.assertNotIn(custom_skill, sync_agent_shims.stale_shim_files(sync_agent_shims.expected_shims()))

    def test_copilot_agent_uses_configured_reasoning_effort(self) -> None:
        role = agent_roles.role("implementation-worker")
        _, text = sync_agent_shims.render_copilot_agent("implementation-worker")
        self.assertIn("\nreasoning-effort: high\n", text)
        with mock.patch.object(agent_roles, "role", return_value={**role, "effort": "medium"}):
            _, text = sync_agent_shims.render_copilot_agent("implementation-worker")
        self.assertIn("\nreasoning-effort: medium\n", text)

    def test_orphaned_generated_skill_is_detected_but_hand_written_skill_is_not(self) -> None:
        expected = sync_agent_shims.expected_shims()
        watchdog = sync_agent_shims.SKILLS_DIR / "arkhe-watchdog" / "SKILL.md"
        reduced = {p: t for p, t in expected.items() if p != watchdog}
        self.assertEqual(sync_agent_shims.stale_shim_files(reduced), [watchdog])
        self.assertEqual(sync_agent_shims.stale_shim_files(expected), [])


if __name__ == "__main__":
    unittest.main()
