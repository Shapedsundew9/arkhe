#!/usr/bin/env python3
"""Claude Code model/effort dispatch, quota judging, calibration grouping and the effort audit."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agent_roles  # noqa: E402
import claude_watchdog as cw  # noqa: E402
from swarm_audit import calibrate, rules  # noqa: E402
from test_claude_coord import COORD, REPO, CoordTestBase, git  # noqa: E402
from test_swarm_audit_calibrate import _make_run  # noqa: E402
from watchdog import claude_calibration as cal, claude_coord  # noqa: E402
from watchdog.claude_dispatch import resolve_dispatch  # noqa: E402

WORKER = "arkhe-claude-worker"
NOW = 1_800_000_000.0


class DispatchTest(CoordTestBase):
    def preflight(self, repo: Path, role: str, *extra: str) -> subprocess.CompletedProcess[str]:
        env = {**os.environ, "ARKHE_CLAUDE_WATCHDOG_DIR": str(self.sdir)}
        script = str(REPO / "scripts" / "claude_watchdog.py")
        return subprocess.run([sys.executable, script, "preflight", "--role", role, "--repo", str(repo), *extra],
                              env=env, capture_output=True, text=True, check=False)

    def clean_repo(self) -> Path:
        repo = self.make_repo()
        (repo / ".codegraph").mkdir()
        (repo / ".codegraph" / "codegraph.db").write_text("", encoding="utf-8")
        (repo / ".git" / "info" / "exclude").write_text(".codegraph/\n", encoding="utf-8")
        self.assertEqual(git(repo, "status", "--porcelain"), "")
        return repo

    def agent_call(self, tid: str, agent_type: str, **params: str) -> str:
        return self.denied(self.hook("PreToolUse", tid, name=COORD, agent=None, tool="Agent",
                                     tool_input={"subagent_type": agent_type, "prompt": "Brief: /tmp/b.md"} | params))

    def test_resolve_dispatch_rejects_what_a_role_does_not_register(self) -> None:
        self.assertEqual(resolve_dispatch("chief-scientist", "s3"), ("opus", "xhigh"))
        for role, stage, opt_in in (("coordinator", None, True), ("chief-scientist", "s3", True),
                                    ("chief-scientist", "s4", True), ("chief-scientist", "s9", False),
                                    ("verifier", "s2", False), ("watchdog", None, True)):
            with self.assertRaises(ValueError, msg=(role, stage, opt_in)):
                resolve_dispatch(role, stage, opt_in)

    def test_preflight_prints_and_records_model_and_effort(self) -> None:
        repo = self.clean_repo()
        ok = self.preflight(repo, "chief-scientist", "--stage", "s3")
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("model=opus effort=xhigh", ok.stdout)
        self.assertEqual(self.state()["dispatch"]["chief-scientist"]["effort"], "xhigh")
        ok = self.preflight(repo, "verifier", "--opt-in")
        self.assertIn("model=sonnet effort=high", ok.stdout)
        bad = self.preflight(repo, "coordinator", "--opt-in")
        self.assertEqual(bad.returncode, 1)
        self.assertIn("PREFLIGHT_FAIL claude dispatch: role coordinator has no opt-in", bad.stdout)
        self.assertEqual(self.preflight(repo, "verifier", "--stage", "s2").returncode, 1)
        self.assertNotIn("verifier", self.state()["dispatch"])  # a failed preflight drops the earlier record

    def test_senior_preflight_reports_a_nearly_full_milestone_document(self) -> None:
        repo = self.clean_repo()
        (repo / "docs").mkdir(exist_ok=True)
        (repo / "docs" / "milestone_9_plan.md").write_text("x" * 40_800, encoding="utf-8")
        git(repo, "add", ".")
        git(repo, "commit", "-q", "-m", "plan")
        ok = self.preflight(repo, "senior-scientist", "--subphase", "senior-1")
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("DOC_HEADROOM docs/milestone_9_plan.md 160 of 40,960 B free", ok.stdout)
        self.assertNotIn("DOC_HEADROOM", self.preflight(repo, "verifier").stdout)

    def test_hook_denies_a_call_that_differs_from_the_preflight_or_default(self) -> None:
        verifier = "arkhe-claude-verifier"
        with cw.locked_state(self.sdir, NOW) as state:
            state["dispatch"] = {"implementation-worker": {"model": "sonnet", "effort": "medium", "unused": 1}}
        self.assertEqual(self.agent_call("a1", WORKER), "")
        self.assertEqual(self.agent_call("a2", WORKER, model="sonnet", effort="medium"), "")
        self.assertIn('model="sonnet" effort="medium"', self.agent_call("a3", WORKER, model="opus"))
        self.assertIn("[W1_DISPATCH]", self.agent_call("a4", WORKER, effort="high"))
        self.assertEqual(self.agent_call("a5", "general-purpose", model="opus", effort="max"), "")
        with cw.locked_state(self.sdir, NOW) as state:
            state["dispatch"] = {"verifier": {"model": "sonnet", "effort": "high"}}
        self.assertIn('model="sonnet" effort="high"', self.agent_call("a6", verifier))  # opt-in preflighted, not passed
        self.assertEqual(self.agent_call("a7", verifier, effort="high"), "")
        with cw.locked_state(self.sdir, NOW) as state:
            state["dispatch"] = {"implementation-worker": {"model": "opus", "effort": "medium"}}
        self.assertEqual(self.agent_call("a8", WORKER, model="claude-opus-5-6"), "")
        self.assertIn('model="opus"', self.agent_call("a9", WORKER))
        other = self.hook("PreToolUse", "a10", tool="Agent", tool_input={"subagent_type": WORKER, "model": "opus"})
        self.assertEqual(self.denied(other), "")  # only the coordinator's dispatches are checked

    def test_each_dispatch_needs_its_own_preflight(self) -> None:
        # Run 92cd0118 sent three Senior Scientists without one; the third was frozen by the quota at once.
        senior = "arkhe-claude-senior-scientist"
        self.assertIn("no unused passing preflight", self.agent_call("a1", senior))
        repo = self.clean_repo()
        self.assertEqual(self.preflight(repo, "senior-scientist").returncode, 0)
        self.assertIn("[W1_BRIEF_SIZE]", self.agent_call("a2", senior, prompt="x" * 4000))
        self.assertEqual(self.agent_call("a3", senior), "")  # a denied call does not use the preflight up
        self.hook("PostToolUse", "a3", name=COORD, agent=None, tool="Agent", tool_input={"subagent_type": senior})
        self.assertIn("no unused passing preflight", self.agent_call("a4", senior))
        for _ in range(2):  # parallel dispatches: one preflight each
            self.preflight(repo, "senior-scientist")
        self.assertEqual(self.state()["dispatch"]["senior-scientist"]["unused"], 2)

    def test_preflight_takes_the_agent_name_and_refuses_an_unknown_role(self) -> None:
        repo = self.clean_repo()
        for name in ("worker", WORKER):  # `--role worker` used to pass with every worker check skipped
            self.assertIn("pass --brief <scratch brief> for implementation-worker", self.preflight(repo, name).stdout)
        bad = self.preflight(repo, "implementer")
        self.assertEqual(bad.returncode, 1)
        self.assertIn("PREFLIGHT_FAIL claude role: unknown role 'implementer'", bad.stdout)
        self.assertIn("implementation-worker", bad.stdout)

    def test_a_second_keepwarm_timer_is_refused_while_one_runs(self) -> None:
        pidfile = self.root / "keepwarm.pid"
        timer = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)", "keepwarm"])
        self.addCleanup(timer.wait)
        self.addCleanup(timer.kill)
        start = {"tool_input": {"command": "python3 scripts/claude_watchdog.py keepwarm", "run_in_background": True}}
        self.assertIsNone(claude_coord.check_keepwarm_start(COORD, start, pidfile))
        pidfile.write_text(str(timer.pid), encoding="utf-8")
        for _ in range(100):  # until the child has replaced the forked command line
            if claude_coord.keepwarm_alive(pidfile):
                break
            time.sleep(0.02)
        found = claude_coord.check_keepwarm_start(COORD, start, pidfile)
        self.assertIn("[W9_KEEPWARM]", found[0] if found else "")
        status = {"tool_input": {"command": "pgrep -af 'claude_watchdog.py keepwarm'"}}
        self.assertIsNone(claude_coord.check_keepwarm_start(COORD, status, pidfile))
        self.assertIsNone(claude_coord.check_keepwarm_start(WORKER, start, pidfile))

    def test_opus_worker_is_refused_below_the_opus_freeze(self) -> None:
        state = cw._init_state({"quota": {"ts": NOW, "five_hour": {"used": 66.0, "resets_at": NOW + 3600}}})
        role = "implementation-worker"
        self.assertEqual(cw.quota_status(state, NOW, role)["verdict"], "QUOTA_OK")
        opus = cw.quota_status(state, NOW, role, "opus", "medium")
        self.assertEqual(opus["verdict"], "QUOTA_SPAWN_FREEZE")
        self.assertEqual(opus["projection"], "15(prior)")
        repo = self.clean_repo()
        with cw.locked_state(self.sdir, NOW) as st:
            st["quota"] = {"ts": NOW, "five_hour": {"used": 66.0, "resets_at": 4_000_000_000}}
        brief = self.root / "brief.md"
        brief.write_text("requires-auth: none\n", encoding="utf-8")
        self.assertEqual(self.preflight(repo, role, "--brief", str(brief)).returncode, 0)
        refused = self.preflight(repo, role, "--brief", str(brief), "--opt-in")
        self.assertIn("PREFLIGHT_FAIL claude quota: QUOTA_SPAWN_FREEZE", refused.stdout)


class LiveCalibrationTest(unittest.TestCase):
    def rows(self, model: str, effort: str | None, first: int, pts: int) -> tuple[list[dict], list[dict]]:
        rows, hist = [], []
        for i in range(first, first + 3):
            start = NOW + i * 1000
            hist += [{"ts": start - 10, "five_hour": {"used": 0, "resets_at": i}},
                     {"ts": start + 110, "five_hour": {"used": pts, "resets_at": i}}]
            rows.append({"role": "implementation-worker", "model": model, "effort": effort,
                         "start_ts": start, "stop_ts": start + 100, "wtok": 1e6})
        return rows, hist

    def calibrate(self, *groups: tuple[list[dict], list[dict]]) -> dict:
        rows = [r for g in groups for r in g[0]]
        hist = [h for g in groups for h in g[1]]
        return cal.calibrate(rows, hist, max_gap_secs=600, min_samples=3)

    def test_versions_and_efforts_are_never_averaged(self) -> None:
        old = self.rows("claude-sonnet-5-5", None, 0, 20)
        high = self.rows("claude-sonnet-5-6", "high", 10, 8)
        medium = self.rows("claude-sonnet-5-6", "medium", 20, 4)
        result = self.calibrate(old, high, medium)
        self.assertEqual(sorted(v["median_pts"] for v in result["roles"].values()), [4.0, 8.0, 20.0])
        state = {"calibration": result}
        role = "implementation-worker"
        self.assertEqual(cal.role_projection(state, role, "sonnet", "medium"), (4.0, "4.0"))
        self.assertEqual(cal.role_projection(state, role, "sonnet", "high"), (8.0, "8.0"))
        self.assertEqual(cal.role_projection(state, role, "sonnet", "low")[1], "8(prior)")
        self.assertEqual(cal.role_projection(state, role, "opus", "medium")[1], "15(prior)")
        self.assertEqual(cal.effective_rates(state)["sonnet"], 8.0)  # costliest current effort, not the old version

    def test_an_uncalibrated_new_version_falls_back_to_priors_not_the_old_version(self) -> None:
        old = self.rows("claude-sonnet-5-5", "medium", 0, 20)
        new_rows, new_hist = self.rows("claude-sonnet-5-6", "medium", 10, 4)
        result = self.calibrate(old, (new_rows[:1], new_hist[:2]))
        state = {"calibration": result}
        self.assertEqual(cal.role_projection(state, "implementation-worker", "sonnet", "medium")[1], "8(prior)")
        self.assertEqual(cal.effective_rates(state)["sonnet"], 8.0)

    def test_subagent_effort_reaches_the_ledger_row(self) -> None:
        case = CoordTestBase()
        case.setUp()
        self.addCleanup(case.tearDown)
        path = case.root / "sess" / "subagents" / "agent-a1.jsonl"
        path.parent.mkdir(parents=True)
        usage = {"input_tokens": 5, "output_tokens": 5}
        path.write_text(json.dumps({"type": "assistant", "effort": "medium",
                                    "message": {"id": "m", "model": "claude-sonnet-5-6", "usage": usage}}) + "\n")
        case.hook("SubagentStop", agent_transcript_path=str(path), transcript_path=str(case.root / "sess.jsonl"))
        row = json.loads((case.sdir / "ledger.jsonl").read_text())
        self.assertEqual(row["effort"], "medium")


class AuditTest(unittest.TestCase):
    def test_effort_drift_accepts_every_registered_effort(self) -> None:
        def hits(role: str, *efforts: str) -> list:
            run = _make_run("r", NOW, role=role)
            run.agents[0].efforts = list(efforts)
            return list(rules._effort(rules.Ctx(run), {}))

        self.assertEqual(hits("chief-scientist", "high", "xhigh"), [])
        self.assertEqual(hits("verifier", "medium", "high"), [])
        self.assertEqual(len(hits("implementation-worker", "high")), 1)
        self.assertEqual(len(hits("coordinator", "medium")), 1)
        self.assertEqual(hits("efficiency-steward", "max"), [])

    def test_cells_split_by_version_and_effort_and_only_registered_ones_propose(self) -> None:
        def runs(prefix: str, model: str, effort: str, start: int) -> list:
            out = []
            for i in range(3):
                run = _make_run(f"{prefix}{i}", NOW + start + i * 1000, effort=effort)
                for call in run.calls:
                    call.model = model
                out.append(run)
            return out

        off = runs("h", "claude-sonnet-5-6", "high", 0)
        result = calibrate.calibrate_runs(off)
        self.assertTrue(result["cells"][0]["eligible"])
        self.assertFalse(result["cells"][0]["registered"])
        self.assertEqual(result["registry_diff"], "")
        old = runs("o", "claude-sonnet-5-5", "medium", 10_000)
        new = runs("n", "claude-sonnet-5-6", "medium", 20_000)
        result = calibrate.calibrate_runs(off + old + new)
        found = {(c["model_version"], c["effort"]): (c["runs"], c["registered"]) for c in result["cells"]}
        self.assertEqual(found, {("claude-sonnet-5-6", "high"): (3, False), ("claude-sonnet-5-5", "medium"): (3, False),
                                 ("claude-sonnet-5-6", "medium"): (3, True)})
        self.assertEqual(len(result["bounds_changes"]), 1)
        codes = {o["code"] for o in calibrate.calibration_observations(result)["observations"]}
        self.assertIn("CALIBRATION:claude:sonnet:1h:claude-sonnet-5-6:medium", codes)
        self.assertEqual(len(codes), 3)

    def test_antigravity_cells_and_codes_are_unchanged(self) -> None:
        result = calibrate.calibrate_runs([_make_run("a", NOW, harness="antigravity", model_family="helium")])
        self.assertNotIn("effort", result["cells"][0])
        self.assertEqual(calibrate.calibration_observations(result)["observations"][0]["code"],
                         "CALIBRATION:antigravity:helium:soft")


if __name__ == "__main__":
    unittest.main()
