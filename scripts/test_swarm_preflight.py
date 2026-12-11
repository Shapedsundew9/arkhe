from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import swarm_preflight as preflight  # noqa: E402


class SwarmPreflightTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.repo = self.base / "repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.repo)], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.name", "Test"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "config", "user.email", "test@example.invalid"], check=True)
        (self.repo / "source.txt").write_text("base\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "base"], check=True)
        self.head = subprocess.check_output(["git", "-C", str(self.repo), "rev-parse", "main"], text=True).strip()
        self.state = self.base / "swarm-state"
        (self.state / "preflight").mkdir(parents=True)
        (self.state / "indexed_head").write_text(self.head + "\n", encoding="utf-8")
        self.watchdog = self.base / "watchdog.json"
        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": 90}, "quota_paused_reset": None}),
            encoding="utf-8",
        )
        self.brief = self.base / "brief.md"
        self.brief.write_text("phase brief\n", encoding="utf-8")
        self.now = datetime(2026, 12, 5, tzinfo=timezone.utc)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _runner(self, command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
        if command[:2] == ["codegraph", "explore"]:
            return subprocess.CompletedProcess(command, 0, "src/substrate/circuit.rs\n", "")
        if command[:2] == ["cargo", "--version"]:
            return subprocess.CompletedProcess(command, 0, "cargo 1.90.0\n", "")
        if command[:2] == ["cargo", "metadata"]:
            return subprocess.CompletedProcess(command, 0, '{"packages":[]}', "")
        return preflight.run_command(command, cwd)

    def _spawn(self, name: str, *, runner=None) -> tuple[int, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = preflight.spawn_preflight(
                name=name,
                subphase="R1",
                model="gemini-4-hydrogen-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=runner or self._runner,
                now=self.now,
            )
        return result, output.getvalue()

    def test_spawn_preflight_records_success(self) -> None:
        result, output = self._spawn("worker-1")
        self.assertEqual(result, 0)
        self.assertIn("PREFLIGHT_OK spawn worker-1", output)
        record = json.loads((self.state / "preflight" / "spawn_worker-1.json").read_text(encoding="utf-8"))
        self.assertEqual(record["main_head"], self.head)
        self.assertEqual(record["subphase"], "R1")
        self.assertEqual(record["result"], "OK")

    def test_spawn_checks_quota_model_and_brief(self) -> None:
        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": 22}, "quota_paused_reset": None}),
            encoding="utf-8",
        )
        result, output = self._spawn("worker-1")
        self.assertEqual(result, 1)
        self.assertIn("PREFLIGHT_FAIL spawn worker-1 quota:", output)

        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": 90}, "quota_paused_reset": None}),
            encoding="utf-8",
        )
        result, output = self._spawn("worker-2", runner=lambda command, cwd: subprocess.CompletedProcess(command, 0, "ok", "") if command[0] == "codegraph" else self._runner(command, cwd))
        self.assertEqual(result, 1)
        self.assertIn("PREFLIGHT_FAIL spawn worker-2 codegraph:", output)

    def test_spawn_budget_allows_three_total_attempts_then_stops(self) -> None:
        for i in range(1, 4):
            result, _ = self._spawn(f"worker-{i}")
            self.assertEqual(result, 0)
        result, output = self._spawn("worker-4")
        self.assertEqual(result, 1)
        self.assertIn("PREFLIGHT_FAIL spawn worker-4 respawn_budget:", output)

    def test_failed_preflight_checks_do_not_consume_respawn_budget(self) -> None:
        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": -1}, "quota_paused_reset": None}),
            encoding="utf-8",
        )
        for i in range(1, 4):
            result, output = self._spawn(f"setup-fail-{i}")
            self.assertEqual(result, 1)
            self.assertIn("quota:", output)
        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": 90}, "quota_paused_reset": None}),
            encoding="utf-8",
        )
        for i in range(1, 4):
            result, _ = self._spawn(f"worker-{i}")
            self.assertEqual(result, 0)
        result, output = self._spawn("worker-4")
        self.assertEqual(result, 1)
        self.assertIn("PREFLIGHT_FAIL spawn worker-4 respawn_budget:", output)

    def test_worker_preflight_requires_linked_worktree_spawn_record_and_cargo(self) -> None:
        self.assertEqual(self._spawn("worker-1")[0], 0)
        worktree = self.base / "worktree"
        subprocess.run(["git", "-C", str(self.repo), "worktree", "add", "--detach", str(worktree), "main"], check=True, capture_output=True)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = preflight.worker_preflight(
                name="worker-1",
                cwd=worktree,
                state_dir=self.state,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(result, 0)
        self.assertIn("PREFLIGHT_OK worker worker-1", output.getvalue())

        missing_record = io.StringIO()
        with contextlib.redirect_stdout(missing_record):
            result = preflight.worker_preflight(
                name="unknown",
                cwd=worktree,
                state_dir=self.state,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(result, 1)
        self.assertIn("PREFLIGHT_FAIL worker unknown spawn_record:", missing_record.getvalue())

    def test_inherit_verifier_worker_preflight_passes_in_main_repo(self) -> None:
        code, spawn_out = self._spawn("wp2-verifier")
        self.assertEqual(code, 0, spawn_out)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = preflight.worker_preflight(
                name="wp2-verifier",
                cwd=self.repo,
                state_dir=self.state,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(result, 0, output.getvalue())
        self.assertIn("PREFLIGHT_OK worker wp2-verifier", output.getvalue())

    def test_inherit_defaults_and_carbon_30pct_quota_freeze(self) -> None:
        for name in ("senior-scientist-p1", "chief_scientist", "monitor-2", "phase1-diag-worker", "investigator-1"):
            self.assertEqual(preflight._default_workspace(name), "inherit")
        self.assertEqual(preflight._default_workspace("phase2-worker"), "share")

        # Worker blocked at 25%, allowed at 26%; Chief Scientist on carbon-high blocked below 52% (projected 30+22)
        self.watchdog.write_text(json.dumps({"last_quota": {"pct": 25}, "quota_paused_reset": None}), encoding="utf-8")
        self.assertEqual(self._spawn("worker-q25")[0], 1)
        self.watchdog.write_text(json.dumps({"last_quota": {"pct": 47}, "quota_paused_reset": None}), encoding="utf-8")
        out_cs = io.StringIO()
        with contextlib.redirect_stdout(out_cs):
            code = preflight.spawn_preflight(
                name="chief-scientist",
                subphase="L2",
                model="gemini-4-carbon-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(code, 1)
        self.assertIn("quota:", out_cs.getvalue())
        self.assertIn("min_pct=52", out_cs.getvalue())

        # Chief Scientist on S2 neon-high (projected 10+22=32) IS allowed at 47%, blocked at 31%
        out_cs_neon = io.StringIO()
        with contextlib.redirect_stdout(out_cs_neon):
            code_neon = preflight.spawn_preflight(
                name="chief-scientist-s2",
                subphase="l2-s2",
                model="gemini-4-neon-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                stage="s2",
                now=self.now,
            )
        self.assertEqual(code_neon, 0, out_cs_neon.getvalue())

    def test_exempt_roles_w9_lifecycle_senior_subphase_and_brief_mention_lint(self) -> None:
        # Senior scientist must use senior-* or l1-* subphase (cannot share implementation subphase)
        out_ss = io.StringIO()
        with contextlib.redirect_stdout(out_ss):
            code = preflight.spawn_preflight(
                name="senior-scientist-p1",
                subphase="p1-dr66b",
                model="gemini-4-neon-medium",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(code, 1)
        self.assertIn("subphase:", out_ss.getvalue())

        # W9 lifecycle continuation does NOT consume the 3-attempt subphase fix budget
        for i in range(1, 3):
            self.assertEqual(self._spawn(f"impl-{i}")[0], 0)
        out_w9 = io.StringIO()
        with contextlib.redirect_stdout(out_w9):
            code_w9 = preflight.spawn_preflight(
                name="impl-w9-cont",
                subphase="R1",
                model="gemini-4-hydrogen-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                lifecycle="w9",
                now=self.now,
            )
        self.assertEqual(code_w9, 0, out_w9.getvalue())
        # Still only 2 counted attempts, so 3rd real attempt passes
        self.assertEqual(self._spawn("impl-3")[0], 0)
        # 4th real attempt fails without override, passes with DR #66c override
        self.assertEqual(self._spawn("impl-4")[0], 1)
        out_ov = io.StringIO()
        with contextlib.redirect_stdout(out_ov):
            code_ov = preflight.spawn_preflight(
                name="impl-4-ov",
                subphase="R1",
                model="gemini-4-hydrogen-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                budget_override="DR #66c",
                now=self.now,
            )
        self.assertEqual(code_ov, 0, out_ov.getvalue())

        # Brief lint rejects mid-body @mentions (even backticked) while allowing in:0@t-1
        bad_brief = self.base / "bad_brief.md"
        bad_brief.write_text("Line 1 brief\nEscalate to `@senior-scientist-p1` on failure.\n", encoding="utf-8")
        out_bm = io.StringIO()
        with contextlib.redirect_stdout(out_bm):
            code_bm = preflight.spawn_preflight(
                name="impl-bad-brief",
                subphase="R2",
                model="gemini-4-hydrogen-high",
                brief=bad_brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(code_bm, 1)
        self.assertIn("brief_mentions:", out_bm.getvalue())

        clean_brief = self.base / "clean_brief.md"
        clean_brief.write_text("Line 1 brief\nCheck port in:0@t-1 and report to senior-scientist-p1.\n", encoding="utf-8")
        out_ok = io.StringIO()
        with contextlib.redirect_stdout(out_ok):
            code_ok = preflight.spawn_preflight(
                name="impl-clean-brief",
                subphase="R2",
                model="gemini-4-hydrogen-high",
                brief=clean_brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(code_ok, 0, out_ok.getvalue())

    def test_startup_preflight_checks_worktree_support(self) -> None:
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = preflight.startup_preflight(root=self.repo, repo_path=self.repo, runner=self._runner)
        self.assertEqual(code, 0, out.getvalue())
        self.assertIn("PREFLIGHT_OK startup", out.getvalue())


if __name__ == "__main__":
    unittest.main()
