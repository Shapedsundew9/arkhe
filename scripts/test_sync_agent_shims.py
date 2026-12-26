#!/usr/bin/env python3
"""Tests for the agent role registry (agent_roles.py) and generated shims (sync_agent_shims.py)."""

from __future__ import annotations

import copy
import io
import json
import shutil
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import agent_roles
import check_doc_links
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
        self.assertEqual(hb["min_restart_ctx"], 155000)
        self.assertEqual(hb["target_ctx"], 230000)
        self.assertEqual(hb["max_ctx"], 305000)
        self.assertEqual(hb["long_cmd_ctx_gate"], 80000)
        cb = agent_roles.session_bounds("gemini-4-carbon-high")
        self.assertEqual(cb["min_restart_ctx"], 130000)
        self.assertEqual(cb["max_ctx"], 235000)

    def test_claude_eoq_bounds_follow_profile_cache_ttl_and_price_cliff(self) -> None:
        # Haiku is capped below its measured 100K whole-request price step; Sonnet/Opus have 1M windows and no step.
        expected = {"haiku": (75000, 85000, 95000), "sonnet": (145000, 205000, 270000), "opus": (130000, 185000, 235000)}
        for model, bounds in expected.items():
            with self.subTest(model=model):
                b = agent_roles.session_bounds(model, "claude")
                self.assertEqual((b["min_restart_ctx"], b["target_ctx"], b["max_ctx"]), bounds)
                self.assertEqual(b["long_cmd_ctx_gate"], 80000)
        self.assertEqual(agent_roles.session_bounds("claude-sonnet-4-6", "claude")["target_ctx"], 205000)
        claude = agent_roles.load_registry()["harnesses"]["claude"]
        haiku = claude["model_session_profiles"]["haiku"]["eoq"]
        five_min = agent_roles.eoq_bounds({**haiku, "cache_ttl": "5m"}, claude["token_weights"], claude["eoq_defaults"])
        one_hour = agent_roles.eoq_bounds(haiku, claude["token_weights"], claude["eoq_defaults"])
        self.assertGreater(one_hour["fixed_cost_wtok"], five_min["fixed_cost_wtok"])
        sonnet_1h = agent_roles.session_bounds("sonnet", "claude", "1h")
        self.assertEqual((sonnet_1h["min_restart_ctx"], sonnet_1h["target_ctx"], sonnet_1h["max_ctx"]), (155000, 230000, 305000))
        opus_1h = agent_roles.session_bounds("opus", "claude", "1h")
        self.assertEqual((opus_1h["min_restart_ctx"], opus_1h["target_ctx"], opus_1h["max_ctx"]), (140000, 205000, 265000))
        # Auto-compaction fires near window * trigger ratio and must not undercut any hard ceiling.
        window = claude["auto_compact_window"]
        trigger = window * claude["auto_compact_trigger_ratio"]
        for model in claude["model_session_profiles"]:
            for ttl in ("5m", "1h"):
                self.assertGreaterEqual(trigger, agent_roles.session_bounds(model, "claude", ttl)["max_ctx"])
        settings = json.loads((Path(agent_roles.REPO_ROOT) / ".claude" / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual(int(settings["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"]), window)
        self.assertEqual(agent_roles.role_cache_ttl("implementation-worker"), "1h")
        self.assertEqual(agent_roles.role_cache_ttl("verifier"), "1h")
        self.assertIsNone(agent_roles.role_cache_ttl("senior-scientist"))
        gate = copy.deepcopy(agent_roles.load_registry())
        gate["harnesses"]["claude"]["five_min_cache_gate"]["amber_cmd_runtime_secs"] = 90
        self.assertIn("takes only slow_cmd_runtime_secs", "\n".join(agent_roles.validate_registry(gate)))
        registry = copy.deepcopy(agent_roles.load_registry())
        registry["harnesses"]["claude"]["model_session_profiles"]["haiku"]["eoq"]["cache_ttl"] = "2h"
        self.assertIn("cache_ttl must be 5m or 1h", "\n".join(agent_roles.validate_registry(registry)))

    def test_token_weights_follow_the_models_profile_and_default_when_unknown(self) -> None:
        for model, cache_read in (("sonnet", 0.05), ("claude-opus-5-6", 0.05), ("claude-haiku-5-5", 0.1),
                                  ("claude-fable-5-2", 0.1), ("", 0.1), (None, 0.1)):
            with self.subTest(model=model):
                weights = agent_roles.token_weights("claude", model)
                self.assertEqual(weights["cache_read"], cache_read)
                self.assertEqual(weights["output"], 5.0)
        base = agent_roles.token_weights("antigravity")
        for model in agent_roles.load_registry()["harnesses"]["antigravity"]["model_session_profiles"]:
            self.assertEqual(agent_roles.token_weights("antigravity", model), base)

    def test_weight_override_reserve_and_trigger_ratio_are_validated(self) -> None:
        def errors(mutate) -> str:
            registry = copy.deepcopy(agent_roles.load_registry())
            mutate(registry["harnesses"]["claude"])
            return "\n".join(agent_roles.validate_registry(registry))

        for bad in ({}, 0.05, {"cache_red": 0.05}, {"cache_read": 0}, {"cache_read": True}):
            with self.subTest(override=bad):
                got = errors(lambda c: c["model_session_profiles"]["sonnet"].update(token_weights=bad))
                self.assertIn("sonnet.token_weights", got)
        for bad in (0, 95000, "10000"):
            with self.subTest(reserve=bad):
                got = errors(lambda c: c["model_session_profiles"]["haiku"]["eoq"].update(handoff_reserve_ctx=bad))
                self.assertIn("handoff_reserve_ctx", got)
        got = errors(lambda c: c["model_session_profiles"]["sonnet"]["eoq"].update(handoff_reserve_ctx=1000))
        self.assertIn("must be below price_cliff_ctx", got)
        for bad in (0, 1.2, True):
            with self.subTest(ratio=bad):
                self.assertIn("auto_compact_trigger_ratio", errors(lambda c: c.update(auto_compact_trigger_ratio=bad)))

    def test_handoff_reserve_applies_only_under_a_binding_price_cliff(self) -> None:
        claude = agent_roles.load_registry()["harnesses"]["claude"]
        eoq = claude["model_session_profiles"]["haiku"]["eoq"]
        args = (claude["token_weights"], claude["eoq_defaults"])
        without = {k: v for k, v in eoq.items() if k != "handoff_reserve_ctx"}
        self.assertEqual(agent_roles.eoq_bounds(without, *args)["target_ctx"], 95000)
        self.assertEqual(agent_roles.eoq_bounds(eoq, *args)["target_ctx"], 85000)
        loose = {**eoq, "price_cliff_ctx": 500000}
        unbound = {k: v for k, v in loose.items() if k != "price_cliff_ctx"}
        self.assertEqual(agent_roles.eoq_bounds(loose, *args), agent_roles.eoq_bounds(unbound, *args))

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

    def test_claude_effort_comes_from_the_role_definition(self) -> None:
        self.assertNotIn("effort", agent_roles.load_registry()["harnesses"]["claude"])
        expected = {
            "coordinator": "high", "senior-scientist": "medium", "chief-scientist": "high",
            "implementation-worker": "medium", "verifier": "medium",
        }
        for role, effort in expected.items():
            self.assertEqual(agent_roles.claude_effort(role), effort, role)
            _, agent = sync_agent_shims.render_claude_agent(role)
            self.assertIn(f"\neffort: {effort}\n", agent)
        self.assertEqual(agent_roles.role("implementation-worker")["effort"], "high")  # shared value unchanged
        self.assertEqual(agent_roles.role("coordinator")["effort"], "medium")

    def test_claude_model_and_effort_table(self) -> None:
        def pair(role: str, stage: str | None = None, opt_in: bool = False) -> tuple[str, str | None]:
            return (agent_roles.resolve_model(role, "claude", stage=stage, opt_in=opt_in),
                    agent_roles.claude_effort(role, stage, opt_in))

        table = {
            ("coordinator", None): (("haiku", "high"), ("haiku", "high")),
            ("senior-scientist", None): (("opus", "medium"), ("opus", "high")),
            ("chief-scientist", None): (("opus", "high"), ("opus", "xhigh")),
            ("chief-scientist", "s2"): (("opus", "high"), ("opus", "xhigh")),
            ("chief-scientist", "s3"): (("opus", "xhigh"), ("opus", "xhigh")),
            ("chief-scientist", "s4"): (("opus", "xhigh"), ("opus", "xhigh")),
            ("implementation-worker", None): (("sonnet", "medium"), ("opus", "medium")),
            ("verifier", None): (("sonnet", "medium"), ("sonnet", "high")),
        }
        for (role, stage), (default, opted) in table.items():
            self.assertEqual((pair(role, stage), pair(role, stage, True)), (default, opted), (role, stage))
        with self.assertRaises(KeyError):
            agent_roles.claude_effort("chief-scientist", "s9")
        self.assertEqual(agent_roles.claude_settings("implementation-worker"), {("sonnet", "medium"), ("opus", "medium")})
        self.assertEqual(agent_roles.claude_settings("efficiency-steward"), set())

    def test_claude_effort_validation(self) -> None:
        def errors(mutate) -> str:
            registry = copy.deepcopy(agent_roles.load_registry())
            mutate(registry)
            return "\n".join(agent_roles.validate_registry(registry))

        self.assertEqual(errors(lambda r: None), "")
        self.assertIn("effort belongs to the role", errors(lambda r: r["harnesses"]["claude"].update(effort="high")))
        cases = {
            "verifier.effort must": lambda r: r["roles"]["verifier"].update(effort="turbo"),
            "verifier.effort_opt_in must": lambda r: r["roles"]["verifier"].update(effort_opt_in="turbo"),
            "claude_agent.effort must": lambda r: r["roles"]["coordinator"]["claude_agent"].update(effort="turbo"),
            "stage_effort.s3 must": lambda r: r["roles"]["chief-scientist"]["claude_agent"]["stage_effort"].update(s3="turbo"),
            "stage_effort.s9 is not a stage": lambda r: r["roles"]["chief-scientist"]["claude_agent"]["stage_effort"].update(s9="high"),
            "stage_effort must be an object": lambda r: r["roles"]["chief-scientist"]["claude_agent"].update(stage_effort="xhigh"),
            "verifier requires a valid Claude effort": lambda r: r["roles"]["verifier"].pop("effort"),
        }
        for message, mutate in cases.items():
            self.assertIn(message, errors(mutate))

    def test_claude_stage_resolution_and_namespaced_member_checks(self) -> None:
        for stage in ("s2", "s3", "s4"):
            for opt_in in (False, True):
                model = agent_roles.resolve_model("chief-scientist", "claude", stage=stage, opt_in=opt_in)
                self.assertTrue(agent_roles.check_model("arkhe-claude-chief-scientist", model, "claude", stage=stage)[0])
                self.assertFalse(agent_roles.check_model("arkhe-claude-chief-scientist", "sonnet", "claude", stage=stage)[0])
        self.assertEqual(agent_roles.role_for_member("arkhe-claude-verifier"), "verifier")

    def test_inconsistent_claude_entries_are_rejected(self) -> None:
        registry = copy.deepcopy(agent_roles.load_registry())
        roles = registry["roles"]
        del roles["senior-scientist"]["claude_agent"]
        del roles["chief-scientist"]["stage_models"]["s3"]["opt_in"]["claude"]
        roles["verifier"]["claude_agent"]["name"] = roles["implementation-worker"]["claude_agent"]["name"]
        roles["coordinator"]["claude_skill"]["name"] = "../outside"
        errors = "\n".join(agent_roles.validate_registry(registry))
        self.assertIn("senior-scientist has no claude_agent, so its claude_skill must be inline", errors)
        self.assertIn("stage s3", errors)
        self.assertIn("duplicates arkhe-claude-worker", errors)
        self.assertIn("coordinator.claude_skill.name", errors)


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

    def test_claude_agent_and_skill_inventory_and_links(self) -> None:
        expected = sync_agent_shims.expected_shims()
        agents = {"coordinator", "senior-scientist", "chief-scientist", "worker", "verifier"}
        skills = {"orchestrator", "senior-scientist", "chief-scientist", "instructions", "swarm-audit", "efficiency-steward",
                  "process-review"}
        paths = {sync_agent_shims.CLAUDE_AGENTS_DIR / f"arkhe-claude-{name}.md" for name in agents}
        paths.update(sync_agent_shims.CLAUDE_SKILLS_DIR / f"arkhe-claude-{name}" / "SKILL.md" for name in skills)
        self.assertEqual({p for p in expected if p.is_relative_to(sync_agent_shims.REPO_ROOT / ".claude")}, paths)
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(check_doc_links.check_file(path, {}), [])
                name = path.parent.name if path.name == "SKILL.md" else path.stem
                text = expected[path]
                self.assertTrue(text.startswith(f"---\nname: {name}\ndescription:"))
                self.assertNotIn("reasoning-effort:", text)
                self.assertNotIn("disable-slash-command:", text)
                self.assertNotIn("user-invocable:", text)
        self.assertNotIn("claude", sync_agent_shims.render_skill("coordinator")[1])

    def test_claude_agents_use_registry_models_and_only_coordinator_delegates(self) -> None:
        roles = agent_roles.load_registry()["roles"]
        targets = {role["claude_agent"]["name"] for key, role in roles.items() if "claude_agent" in role and key != "coordinator"}
        for key, role in roles.items():
            if "claude_agent" not in role:
                continue
            with self.subTest(role=key):
                _, text = sync_agent_shims.render_claude_agent(key)
                model = agent_roles.resolve_model(key, "claude")
                self.assertIn(f"\nmodel: {model}\neffort: {agent_roles.claude_effort(key)}\n", text)
                self.assertIn("harness/claude-member.md", text)
                self.assertEqual("harness/claude.md" in text, key == "coordinator")
                self.assertNotIn("harness/copilot.md", text)
                ttl = role["claude_agent"].get("cache_ttl")
                self.assertEqual(f"\nexperimental:\n  cacheTtl: {ttl}\n" in text, bool(ttl))
                if key == "coordinator":
                    self.assertEqual(set(text.split("Agent(", 1)[1].split(")", 1)[0].split(", ")), targets)
                else:
                    self.assertNotIn("'Agent", text)
                if key == "verifier":
                    self.assertIn("'Bash'", text)
                    self.assertNotIn("'Edit'", text)
                    self.assertNotIn("'Write'", text)

    def test_swarm_members_read_only_the_short_harness_document(self) -> None:
        reg = agent_roles.load_registry()
        members = {k for k, role in reg["roles"].items() if role.get("swarm_member")}
        self.assertEqual(members, {"senior-scientist", "chief-scientist", "implementation-worker", "verifier"})
        for harness, spec in reg["harnesses"].items():
            for key in reg["roles"]:
                docs = agent_roles.harness_docs(key, harness)
                self.assertTrue(all((agent_roles.REPO_ROOT / d).is_file() for d in docs))
                self.assertEqual(spec["doc"] in docs, key not in members or "member_doc" not in spec, (harness, key))
            if "member_doc" in spec:
                self.assertLessEqual((agent_roles.REPO_ROOT / spec["member_doc"]).stat().st_size, 6144, harness)

    def test_claude_watchdog_hooks_are_generated_for_agents_and_the_inline_skill(self) -> None:
        command = agent_roles.load_registry()["harnesses"]["claude"]["watchdog_hooks"]["command"]
        _, agent = sync_agent_shims.render_claude_agent("implementation-worker")
        self.assertIn(
            "hooks:\n  PreToolUse:\n    - matcher: 'Bash|Edit|Write|MultiEdit|NotebookEdit|Read|Agent|Task'\n      hooks:\n        - type: command\n",
            agent,
        )
        self.assertIn(f"command: '{command}'\n", agent)
        self.assertIn("\nisolation: worktree\nmaxTurns: 80\n", agent)
        self.assertIn("  Stop:\n", agent)
        _, coord = sync_agent_shims.render_claude_agent("coordinator")
        self.assertIn(f"command: '{command} --as arkhe-claude-coordinator'\n", coord)
        self.assertNotIn("maxTurns:", coord)
        _, inline = sync_agent_shims.render_claude_skill("coordinator")
        self.assertIn(f"command: '{command} --as arkhe-claude-coordinator'\n", inline)
        _, fork = sync_agent_shims.render_claude_skill("senior-scientist")
        self.assertNotIn("hooks:", fork)

    def test_role_commands_are_manual_with_only_scientists_in_fresh_contexts(self) -> None:
        for key in ("chief-scientist", "senior-scientist", "coordinator"):
            _, text = sync_agent_shims.render_claude_skill(key)
            self.assertIn("disable-model-invocation: true", text)
            self.assertIn("$ARGUMENTS", text)
            if key == "coordinator":
                self.assertNotIn("context: fork", text)
                self.assertIn("roles/coordinator.md", text)
            else:
                agent = agent_roles.role(key)["claude_agent"]["name"]
                self.assertIn(f"context: fork\nagent: {agent}\n", text)
        _, authoring = sync_agent_shims.render_claude_authoring_skill()
        self.assertNotIn("disable-model-invocation", authoring)

    def test_swarm_audit_is_an_unhooked_unpinned_inline_skill(self) -> None:
        # The auditor reads finished transcripts: it must not register as a live swarm agent (hooks),
        # pin a model, or exist as a dispatchable subagent.
        path, text = sync_agent_shims.render_claude_skill("swarm-audit")
        self.assertEqual(path.parent.name, "arkhe-claude-swarm-audit")
        for absent in ("hooks:", "\nmodel:", "effort:", "context: fork", "disable-model-invocation"):
            self.assertNotIn(absent, text)
        self.assertIn("roles/swarm-audit.md", text)
        self.assertIn("harness/claude.md", text)
        self.assertIn("Run the analyzer first", text)
        self.assertIn("$ARGUMENTS", text)
        self.assertNotIn("arkhe-claude-swarm-audit", sync_agent_shims.render_claude_agent("coordinator")[1])
        self.assertFalse(any(p.parent == sync_agent_shims.CLAUDE_AGENTS_DIR and "swarm" in p.name
                             for p in sync_agent_shims.expected_shims()))
        # Shared skill shim for swarm-audit must announce its Antigravity-only restriction in frontmatter
        # so Copilot's skill picker does not activate it on non-Antigravity sessions.
        _, shared_text = sync_agent_shims.render_skill("swarm-audit")
        front, _, _ = shared_text.partition("\n---\n")
        self.assertIn("Antigravity CLI (Gemini swarm) only.", front)

    def test_skill_only_claude_roles_must_be_inline(self) -> None:
        registry = copy.deepcopy(agent_roles.load_registry())
        registry["roles"]["swarm-audit"]["claude_skill"]["context"] = "fork"
        registry["roles"]["swarm-audit"]["claude_skill"]["model_invocable"] = "yes"
        errors = "\n".join(agent_roles.validate_registry(registry))
        self.assertIn("swarm-audit has no claude_agent, so its claude_skill must be inline", errors)
        self.assertIn("swarm-audit.claude_skill.model_invocable must be a boolean", errors)


class ClaudeShimLifecycleTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.agents = self.root / ".claude/agents"
        self.skills = self.root / ".claude/skills"
        self.source = self.root / ".agents/skills/arkhe-instructions/SKILL.md"
        self.source.parent.mkdir(parents=True)
        shutil.copyfile(sync_agent_shims.SKILLS_DIR / "arkhe-instructions/SKILL.md", self.source)
        patch = mock.patch.multiple(
            sync_agent_shims, REPO_ROOT=self.root, SKILLS_DIR=self.root / ".agents/skills",
            COPILOT_AGENTS_DIR=self.root / ".github/agents", CLAUDE_AGENTS_DIR=self.agents, CLAUDE_SKILLS_DIR=self.skills,
        )
        patch.start()
        self.addCleanup(patch.stop)
        self.output = io.StringIO()
        self.enterContext(redirect_stdout(self.output))

    def test_regeneration_mirrors_source_and_protects_hand_written_files(self) -> None:
        self.agents.mkdir(parents=True)
        worker = self.agents / "arkhe-claude-worker.md"
        worker.write_text("hand-written", encoding="utf-8")
        self.assertEqual(sync_agent_shims.main([]), 1)
        self.assertEqual(worker.read_text(encoding="utf-8"), "hand-written")
        personal = worker.rename(self.agents / "arkhe-claude-personal.md")
        self.assertEqual(sync_agent_shims.main([]), 0)
        self.output.truncate(0)
        self.output.seek(0)
        self.assertEqual(sync_agent_shims.main([]), 0)
        self.assertEqual(self.output.getvalue(), "")
        mirror = self.skills / "arkhe-claude-instructions/SKILL.md"
        orphan = self.skills / "old" / "SKILL.md"
        orphan.parent.mkdir()
        mirror.rename(orphan)
        old_agent = worker.rename(self.agents / "old.md")
        self.source.write_text(self.source.read_text(encoding="utf-8") + "\nUpdated guidance.\n", encoding="utf-8")
        self.assertEqual(sync_agent_shims.main(["--check"]), 1)
        self.assertEqual(sync_agent_shims.main([]), 0)
        self.assertFalse(old_agent.exists())
        self.assertFalse(orphan.exists())
        self.assertTrue(personal.exists())
        self.assertIn("Updated guidance.", mirror.read_text(encoding="utf-8"))
        self.assertNotIn("GENERATED", self.source.read_text(encoding="utf-8"))

    def test_staged_check_detects_drift_but_not_personal_claude_files(self) -> None:
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.assertEqual(sync_agent_shims.main([]), 0)
        expected = sync_agent_shims.expected_shims()
        worker = self.agents / "arkhe-claude-worker.md"
        skill = self.skills / "arkhe-claude-orchestrator/SKILL.md"
        unstaged = sync_agent_shims.unstaged_paths(expected)
        self.assertIn(str(worker.relative_to(self.root)), unstaged)
        self.assertIn(str(skill.relative_to(self.root)), unstaged)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        (self.agents / "personal.md").write_text("local agent", encoding="utf-8")
        self.assertEqual(sync_agent_shims.main(["--check", "--staged"]), 0)
        worker.write_text(expected[worker] + "drift", encoding="utf-8")
        self.assertEqual(sync_agent_shims.main(["--check"]), 1)
        skill.unlink()
        del expected[skill]
        self.assertEqual(set(sync_agent_shims.unstaged_paths(expected)), {
            str(worker.relative_to(self.root)), str(skill.relative_to(self.root)),
        })


if __name__ == "__main__":
    unittest.main()
