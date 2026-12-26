#!/usr/bin/env python3
"""Parity and catalog tests for the shared swarm-audit rules (scripts/swarm_audit/rules.py)."""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import agent_roles  # noqa: E402
from swarm_audit import metrics, rules  # noqa: E402
from swarm_audit.adapters import antigravity as _ag  # noqa: E402
from swarm_audit.adapters import claude as _cc  # noqa: E402
from swarm_audit.ledger import Agent, Call, Message, Run, Signal, ToolEvent  # noqa: E402

ROOT_CAUSE_CLASSES = {"missing-mechanism", "broken-tool", "runtime-trap", "structural-drag", "policy-conflict"}
SEVERITY_CLASSES = {"integrity", "contract", "cost", "hygiene"}
GAP = 600.0  # over the 5m Claude TTL and inside the Antigravity 3-30 min window


def scenario(harness: str) -> Run:
    """One worker with a cache miss, an over-ceiling context and an unscoped suite; identical on both harnesses."""
    hard = harness == "claude"
    model = agent_roles.resolve_model("implementation-worker", harness)
    ref = agent_roles.model_family(model) if hard else model
    bounds = agent_roles.session_bounds(ref, harness, "5m" if hard else None)
    run = Run(harness=harness, run_id="s", start=0.0, end=2000.0, coordinator_agent="coordinator",
              cache_model=agent_roles.cache_model(harness))
    run.agents = [Agent("worker", role="implementation-worker", name="worker", model=model, model_ref=ref,
                        cache_ttl="5m" if hard else None, start=0.0, end=2000.0, report_tag="done")]
    ctx = 200_000
    first = Call("worker", 0.0, model, None, 0 if hard else 10_000, 0, 0, ctx - (0 if hard else 10_000), 100)
    miss = Call("worker", GAP, model, None, 0 if hard else 100_000, 100_000 if hard else 0, 0, 0, 100)
    over = Call("worker", GAP + 10, model, None, bounds["max_ctx"] + 1, 0, 0, 0, 100)
    run.calls = [first, miss, over]
    run.tool_events = [ToolEvent("worker", 5.0, 9.0, "Bash" if hard else "run_command", "shell", "cargo test",
                                 full_suite=True)]
    return run


class CompactionTest(unittest.TestCase):
    def codes(self, harness: str, caps: set[str], agent: str, text: str, pre: int) -> list[str]:
        run = scenario(harness)
        model = agent_roles.resolve_model("coordinator", harness)
        ref = agent_roles.model_family(model) if harness == "claude" else model
        run.agents.append(Agent("coordinator", role="coordinator", name="coordinator", model=model, model_ref=ref,
                                cache_ttl="1h" if harness == "claude" else None, start=0.0, end=2000.0))
        run.signals = [Signal(agent, 100.0, "compaction", None, text, value=pre)]
        return [f["code"] for f in rules.evaluate(run, caps, register_entries=[])[0]]

    def test_only_planned_restarts_are_not_findings(self) -> None:
        for harness, caps, agent, text, pre, found in (
            ("claude", _cc.CAPABILITIES, "coordinator", "trigger=auto pre_tokens=80000", 80_000, False),
            ("claude", _cc.CAPABILITIES, "coordinator", "trigger=auto pre_tokens=120000", 120_000, True),
            ("claude", _cc.CAPABILITIES, "coordinator", "trigger=manual pre_tokens=83516", 83_516, False),
            ("claude", _cc.CAPABILITIES, "worker", "trigger=auto pre_tokens=80000", 80_000, True),
            ("antigravity", _ag.CAPABILITIES, "coordinator", "pre_tokens=80000", 80_000, True),
        ):
            with self.subTest(harness=harness, agent=agent, text=text):
                self.assertEqual("COMPACTION" in self.codes(harness, caps, agent, text, pre), found)


class RuleScopeTest(unittest.TestCase):
    def codes(self, run: Run, harness: str) -> list[str]:
        caps = {"claude": _cc.CAPABILITIES, "antigravity": _ag.CAPABILITIES}[harness]
        return [f["code"] for f in rules.evaluate(run, caps, register_entries=[])[0]]

    def test_low_codegraph_counts_source_reads_only(self) -> None:
        for harness in ("claude", "antigravity"):
            for path, found in (("docs/a.md", False), ("src/a.rs", True), ("/workspaces/arkhe/tests/b.rs", True)):
                run = scenario(harness)
                run.tool_events += [ToolEvent("worker", 10.0 + i, 11.0 + i, "Read", "read", path) for i in range(12)]
                with self.subTest(harness=harness, path=path):
                    self.assertEqual("LOW_CODEGRAPH" in self.codes(run, harness), found)

    def test_warmup_is_measured_for_workers_and_verifiers_only(self) -> None:
        for harness in ("claude", "antigravity"):
            for role, found in (("implementation-worker", True), ("verifier", True), ("senior-scientist", False)):
                run = scenario(harness)
                run.agents[0].role = role
                run.tool_events.append(ToolEvent("worker", GAP + 20, GAP + 21, "Edit", "edit", "src/a.rs"))
                with self.subTest(harness=harness, role=role):
                    self.assertEqual("WARMUP_HIGH" in self.codes(run, harness), found)

    def test_a_denied_dispatch_is_not_a_brief_size_finding(self) -> None:
        for error in (False, True):
            run = scenario("claude")
            run.agents.append(Agent("coordinator", role="coordinator", name="coordinator", model="claude-haiku-5-5",
                                    model_ref="haiku", cache_ttl="1h", start=0.0, end=2000.0))
            run.messages = [Message(50.0, "coordinator", "worker", None, 9000, text="worker: x")]
            run.tool_events.append(ToolEvent("coordinator", 50.0, 51.0, "Agent", "dispatch", error=error))
            self.assertEqual("BRIEF_SIZE" in self.codes(run, "claude"), not error)


class ParityTest(unittest.TestCase):
    def setUp(self) -> None:
        # Empty register: the live one grows with every audit and would add recurrence findings here.
        self.found = {h: rules.evaluate(scenario(h), caps, register_entries=[])[0]
                      for h, caps in (("claude", _cc.CAPABILITIES), ("antigravity", _ag.CAPABILITIES))}

    def test_same_scenario_gives_same_codes(self) -> None:
        codes = {h: sorted({f["code"] for f in fs}) for h, fs in self.found.items()}
        self.assertEqual(codes["claude"], codes["antigravity"])
        self.assertEqual(codes["claude"], ["CACHE_MISS", "CTX_OVER_MAX", "WORKER_FULL_SUITE"])

    def test_cache_miss_price_is_write_minus_read_times_rewritten(self) -> None:
        for harness, fs in self.found.items():
            w = agent_roles.token_weights(harness, scenario(harness).agents[0].model)
            miss = next(f for f in fs if f["code"] == "CACHE_MISS")
            self.assertEqual(miss["waste_wtok"], int(100_000 * (w["write"] - w["cache_read"])), harness)

    def test_findings_carry_the_full_record_and_rank_by_severity_then_waste(self) -> None:
        keys = {"code", "sev", "class", "dimension", "agent_id", "agent", "role", "harness", "evidence", "text",
                "waste_wtok", "waste_secs", "live_detector", "remedy"}
        for fs in self.found.values():
            for f in fs:
                self.assertEqual(set(f), keys)
                self.assertLessEqual(len(f["text"]), 200)
                self.assertEqual(set(f["evidence"]), {"ts", "ref"})
            order = [(rules.SEV_ORDER[f["sev"]], -f["waste_wtok"]) for f in fs]
            self.assertEqual(order, sorted(order))

    def test_cost_severity_prices_against_fixed_cost_when_a_profile_has_one(self) -> None:
        miss = next(f for f in self.found["claude"] if f["code"] == "CACHE_MISS")
        fixed = agent_roles.session_bounds(agent_roles.model_family(agent_roles.resolve_model(
            "implementation-worker", "claude")), "claude", "5m")["fixed_cost_wtok"]
        self.assertEqual(miss["sev"], "P1" if miss["waste_wtok"] >= fixed else "P2")

    def test_model_drift_is_p1_on_both_harnesses(self) -> None:
        for harness in ("claude", "antigravity"):
            run = scenario(harness)
            run.agents[0].model = run.agents[0].model_ref = "totally-other-model"
            drift = [f for f in rules.evaluate(run, _cc.CAPABILITIES | _ag.CAPABILITIES)[0] if f["code"] == "MODEL_DRIFT"]
            self.assertEqual([f["sev"] for f in drift], ["P1"], harness)

    def test_unmet_capability_is_not_measurable_not_zero(self) -> None:
        findings, blind = rules.evaluate(scenario("antigravity"), _ag.CAPABILITIES)
        self.assertIn("EFFORT_DRIFT", {b["code"] for b in blind})
        self.assertNotIn("EFFORT_DRIFT", {f["code"] for f in findings})


class CatalogTest(unittest.TestCase):
    def setUp(self) -> None:
        self.catalog = rules.load_catalog()

    def test_every_rule_has_a_catalog_entry_and_back(self) -> None:
        self.assertEqual(set(rules.RULES), set(self.catalog))

    def test_entries_use_the_defined_vocabulary(self) -> None:
        caps = _cc.CAPABILITIES | _ag.CAPABILITIES
        for code, e in self.catalog.items():
            self.assertIn(e["class"], ROOT_CAUSE_CLASSES, code)
            self.assertIn(e["severity_rule"], SEVERITY_CLASSES, code)
            self.assertTrue(set(e["requires"]) <= caps, code)
            self.assertTrue(1 <= e["dimension"] <= 8, code)
            self.assertTrue(e["remedy"], code)

    def test_live_detectors_name_a_real_watchdog_code_or_say_post_hoc_only(self) -> None:
        sources = [SCRIPTS / "swarm_watchdog.py", SCRIPTS / "claude_watchdog.py", *sorted((SCRIPTS / "watchdog").glob("*.py"))]
        live = set(re.findall(r"\[(W\d+_[A-Z0-9_]+)\]", "\n".join(p.read_text() for p in sources)))
        for code, e in self.catalog.items():
            det = e["live_detector"]
            if det.startswith("post-hoc only:"):
                self.assertGreater(len(det), len("post-hoc only: ") + 8, code)
            else:
                self.assertIn(det, live, code)

    def test_emitted_codes_exist_in_the_catalog(self) -> None:
        for harness, caps in (("claude", _cc.CAPABILITIES), ("antigravity", _ag.CAPABILITIES)):
            for f in rules.evaluate(scenario(harness), caps)[0]:
                self.assertIn(f["code"], self.catalog)

    def test_thresholds_come_from_the_live_watchdog_not_new_literals(self) -> None:
        self.assertEqual(metrics.watchdog_default("cache_miss_ctx_min"), 80_000)

    def test_unmechanized_recurrence_computed_from_register(self) -> None:
        entries = [
            # post-hoc only, 2 audits, open -> SHOULD fire on claude
            {"id": "ER-0001", "code": "EFFORT_DRIFT", "role": "implementation-worker", "status": "open",
             "audits": ["claude:r1", "claude:r2"], "measurable_on": ["claude"]},
            # post-hoc only, 1 audit -> should NOT fire
            {"id": "ER-0002", "code": "ROUTING_SKIPPED_L1", "role": None, "status": "open",
             "audits": ["claude:r1"], "measurable_on": ["claude"]},
            # live detector exists -> should NOT fire
            {"id": "ER-0003", "code": "CACHE_MISS", "role": "verifier", "status": "open",
             "audits": ["claude:r1", "claude:r2", "claude:r3"], "measurable_on": ["antigravity", "claude"]},
            # mechanized -> should NOT fire
            {"id": "ER-0004", "code": "IDLE_NO_AGENT", "role": None, "status": "mechanized",
             "audits": ["claude:r1", "claude:r2"], "measurable_on": ["claude"]},
        ]
        run = scenario("claude")
        clean, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=entries)
        self.assertNotIn("UNMECHANIZED_RECURRENCE", [f["code"] for f in clean])  # nothing recurred in this run
        run.agents[0].efforts = ["max"]
        found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=entries)
        rec = [f for f in found if f["code"] == "UNMECHANIZED_RECURRENCE"]
        self.assertEqual(len(rec), 1)
        self.assertEqual(rec[0]["sev"], "P1")
        self.assertIn("ER-0001", rec[0]["text"])
        self.assertEqual(rec[0]["evidence"]["ref"], "register ER-0001")

    def test_self_signalling_codes_are_not_unmechanized_recurrences(self) -> None:
        entries = [{"id": f"ER-000{i}", "code": code, "role": None, "status": "open",
                    "audits": ["claude:r1", "claude:r2"], "measurable_on": ["claude"]}
                   for i, code in enumerate(
                       ("HOOK_DENIAL", "HARNESS_REFUSAL", "GATE_FAIL", "EFFORT_DRIFT", "FAILED_ATTEMPT"), 1)]
        run = scenario("claude")
        run.agents[0].efforts, run.agents[0].report_tag = ["max"], "escalation"
        found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=entries)
        self.assertLessEqual({"EFFORT_DRIFT", "FAILED_ATTEMPT"}, {f["code"] for f in found})
        self.assertEqual([f["evidence"]["ref"] for f in found if f["code"] == "UNMECHANIZED_RECURRENCE"],
                         ["register ER-0004"])

    def coordinated(self, ctxs: list[int], denied: tuple[int, ...] = ()) -> Run:
        """``scenario`` plus a coordinator that dispatches once per context size, 100 s apart, after t=3000."""
        run = scenario("claude")
        model = agent_roles.resolve_model("coordinator", "claude")
        run.agents.append(Agent("coordinator", role="coordinator", name="coordinator", model=model,
                                model_ref=agent_roles.model_family(model), cache_ttl="1h", start=0.0, end=9000.0))
        for i, ctx in enumerate(ctxs):
            run.calls.append(Call("coordinator", 3000.0 + 100 * i, model, None, ctx, 0, 0, 0, 100))
            run.tool_events.append(ToolEvent("coordinator", 3001.0 + 100 * i, 3002.0 + 100 * i, "Agent", "dispatch",
                                             error=i in denied))
        return run

    def text(self, run: Run, code: str) -> str:
        return next((f["text"] for f in rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])[0]
                     if f["code"] == code), "")

    def test_coordinator_growth_skips_compactions_and_denied_retries(self) -> None:
        # 50K, 57K, (compacted) 30K, denied at 37K, retried at 38K, 44K: cycles of 7K, 7K and 7K.
        run = self.coordinated([50_000, 57_000, 30_000, 37_000, 38_000, 44_000], denied=(3,))
        self.assertIn("at ~7.0K per dispatch cycle", self.text(run, "COORD_WARMUP"))
        warm = agent_roles.session_bounds("haiku", "claude", "1h")["target_warmup_ctx"]
        hit = next(f for f in rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])[0] if f["code"] == "COORD_WARMUP")
        self.assertEqual((hit["sev"], hit["waste_wtok"]), ("P2", 2 * (50_000 - warm)))  # priced at the 1-hour cache write

    def test_a_quota_pause_is_not_idle_time(self) -> None:
        run = self.coordinated([30_000, 31_000])
        run.calls[-1].ts, run.tool_events[-1].ts, run.tool_events[-1].end = 4500.0, 4501.0, 4502.0
        self.assertIn("no agent running", self.text(run, "IDLE_NO_AGENT"))
        run.signals.append(Signal("coordinator", 3002.0, "quota_pause", value=4400.0))
        self.assertEqual(self.text(run, "IDLE_NO_AGENT"), "")

    def test_checkpoint_attempt_is_priced_at_most_at_one_restart(self) -> None:
        run = scenario("claude")
        worker = run.agents[0]
        spent = metrics.views(run)["worker"]
        fixed = metrics.fixed_cost_wtok(spent)
        self.assertLess(fixed, spent.wtok)
        for tag, waste in (("checkpoint", fixed), ("escalation", spent.wtok)):
            with self.subTest(tag=tag):
                worker.report_tag = tag
                found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])
                failed = next(f for f in found if f["code"] == "FAILED_ATTEMPT")
                self.assertEqual(failed["waste_wtok"], waste)
                self.assertEqual("one restart" in failed["text"], tag == "checkpoint")

    def test_attempt_whose_commits_carried_over_is_priced_at_most_at_one_restart(self) -> None:
        run = scenario("claude")
        run.agents[0].report_tag = "escalation"
        fixed = metrics.fixed_cost_wtok(metrics.views(run)["worker"])
        run.agents[0].carried_over = True
        found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])
        self.assertEqual(next(f for f in found if f["code"] == "FAILED_ATTEMPT")["waste_wtok"], fixed)

    def test_hook_denials_group_by_agent_and_code(self) -> None:
        run = scenario("claude")
        run.signals = [Signal("worker", 10.0 + i, "hook_denial", None, f"Edit: hook error: [{code}] text {i}")
                       for i, code in enumerate(("W9_CTX", "W9_CTX", "W3_HOLDOUT", "W9_CTX"))]
        found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])
        texts = sorted(f["text"] for f in found if f["code"] == "HOOK_DENIAL")
        self.assertEqual(texts, ["Edit: hook error: [W3_HOLDOUT] text 2", "x3: Edit: hook error: [W9_CTX] text 0"])

    def test_only_authorization_escalations_may_skip_level_1(self) -> None:
        budget = "[escalation] census passed, but the tables break the 40,960 B size budget."
        cases = [
            # (headline, signal code, finding expected)
            (budget, "SIZE_BUDGET_FAIL", False),
            ("[escalation] golden re-blessing needed", "W3_GOLDEN", False),
            ("[escalation] holdout closeout is not authorized", "W3_HOLDOUT", False),
            (budget, None, True),  # headline alone
            ("[escalation] Phase 0b blocked, nothing committed.", "W3_HOLDOUT", True),  # guard among other blockers
            (budget, "W3_HOLDOUT", True),  # a different guard
        ]
        for head, code, expected in cases:
            with self.subTest(head=head, code=code):
                run = scenario("claude")
                worker = run.agents[0]
                worker.start, worker.report_tag, worker.report_head = 1.0, "escalation", head  # 0.0 reads as unset
                run.agents += [Agent("coordinator", role="coordinator", start=0.0, end=3000.0),
                               Agent("chief", role="chief-scientist", start=2100.0, end=2200.0, report_tag="done")]
                if code:
                    run.signals = [Signal("worker", 1900.0, "gate_fail", code)]
                found, _ = rules.evaluate(run, _cc.CAPABILITIES, register_entries=[])
                self.assertEqual("ROUTING_SKIPPED_L1" in {f["code"] for f in found}, expected)


if __name__ == "__main__":
    unittest.main()
