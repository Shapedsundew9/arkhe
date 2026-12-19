"""Tests for the portable-instruction architecture check."""

from __future__ import annotations

import unittest

import agent_roles
import check_agent_instruction_architecture as architecture


class AgentInstructionArchitectureTest(unittest.TestCase):
    def test_rejects_vendor_model_names_case_insensitively(self) -> None:
        for text in (
            "Use gemini-4-carbon-high.", "copilot-fusion-max", "hydrafusion-max", "Hydrogen tier",
            "Helium tier", "carbon model", "claude-opus-5-5", "claude-3-5-sonnet", "Haiku", "SONNET", "opus",
        ):
            with self.subTest(text=text):
                self.assertEqual(len(architecture.violations(text)), 1)

    def test_accepts_harness_neutral_tier_and_primitive_language(self) -> None:
        self.assertEqual(
            architecture.violations("Use the frontier-reasoning tier and `spawn-fresh(role)`. Claude Code reads CLAUDE.md."),
            [],
        )

    def test_checks_shared_policy_scientific_policy_and_multi_harness_roles(self) -> None:
        docs = architecture.portable_documents(agent_roles.load_registry())
        self.assertIn("docs/instructions/repo-common.md", docs)
        self.assertIn("docs/instructions/scientific-integrity.md", docs)
        self.assertIn("docs/instructions/roles/coordinator.md", docs)
        self.assertNotIn("docs/instructions/roles/watchdog.md", docs)
        self.assertNotIn("docs/instructions/roles/swarm-audit.md", docs)


if __name__ == "__main__":
    unittest.main()
