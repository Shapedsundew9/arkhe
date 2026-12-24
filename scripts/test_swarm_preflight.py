from __future__ import annotations

import contextlib
import io
import json
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path
from unittest import mock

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
        self.brief.write_text("phase brief\nrequires-auth: none\n", encoding="utf-8")
        self.now = datetime(2026, 12, 5, tzinfo=timezone.utc)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _runner(self, command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
        if command[:2] == ["codegraph", "explore"]:
            return subprocess.CompletedProcess(command, 0, "src/substrate/circuit.rs\n", "")
        if command[:2] in (["codegraph", "sync"], ["codegraph", "init"]):
            return subprocess.CompletedProcess(command, 0, "ok\n", "")
        if command[:2] == ["cargo", "--version"]:
            return subprocess.CompletedProcess(command, 0, "cargo 1.90.0\n", "")
        if command[:2] == ["cargo", "metadata"]:
            return subprocess.CompletedProcess(command, 0, '{"packages":[]}', "")
        return preflight.run_command(command, cwd)

    def _spawn(self, name: str, *, runner=None, subphase: str = "R1",
               model: str = "gemini-helium-high") -> tuple[int, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = preflight.spawn_preflight(
                name=name,
                subphase=subphase,
                model=model,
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

    def test_senior_spawn_reports_a_nearly_full_milestone_document(self) -> None:
        (self.repo / "docs").mkdir()
        (self.repo / "docs" / "milestone_9_plan.md").write_text("x" * 40_800, encoding="utf-8")
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "plan"], check=True)
        head = subprocess.check_output(["git", "-C", str(self.repo), "rev-parse", "main"], text=True)
        (self.state / "indexed_head").write_text(head, encoding="utf-8")
        result, output = self._spawn("senior-scientist-p1", subphase="senior-1", model="gemini-4-neon-medium")
        self.assertEqual(result, 0, output)
        self.assertIn("DOC_HEADROOM docs/milestone_9_plan.md 160 of 40,960 B free", output)
        self.assertNotIn("DOC_HEADROOM", self._spawn("worker-1")[1])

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
                model="gemini-helium-high",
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
                model="gemini-helium-high",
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
        bad_brief.write_text(
            "Line 1 brief\nrequires-auth: none\nEscalate to `@senior-scientist-p1` on failure.\n",
            encoding="utf-8",
        )
        out_bm = io.StringIO()
        with contextlib.redirect_stdout(out_bm):
            code_bm = preflight.spawn_preflight(
                name="impl-bad-brief",
                subphase="R2",
                model="gemini-helium-high",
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
        clean_brief.write_text(
            "Line 1 brief\nrequires-auth: none\nCheck port in:0@t-1 and report to senior-scientist-p1.\n",
            encoding="utf-8",
        )
        out_ok = io.StringIO()
        with contextlib.redirect_stdout(out_ok):
            code_ok = preflight.spawn_preflight(
                name="impl-clean-brief",
                subphase="R2",
                model="gemini-helium-high",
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

    def test_startup_preflight_prunes_builds_but_never_fails_on_it(self) -> None:
        report = preflight.prune_build_artifacts.Report()
        report.warn("disk trouble")
        with mock.patch.object(preflight.prune_build_artifacts, "prune", return_value=report) as prune:
            with contextlib.redirect_stdout(io.StringIO()) as out:
                code = preflight.startup_preflight(root=self.repo, repo_path=self.repo, runner=self._runner)
        prune.assert_called_once_with(self.repo)
        self.assertEqual(code, 0)
        self.assertIn("PRUNE_WARN disk trouble\nPREFLIGHT_OK startup", out.getvalue())

    def test_spawn_preflight_accepts_markdown_only_index_drift_but_not_source_drift(self) -> None:
        def commit(name: str) -> None:
            (self.repo / name).write_text("x\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
            subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", name], check=True)

        commit("notes.md")
        code, out = self._spawn("worker-md")
        self.assertEqual(code, 0, out)
        commit("lib.rs")
        code, out = self._spawn("worker-src")
        self.assertEqual(code, 1, out)
        self.assertIn("indexed_head", out)

    def test_worker_preflight_seeds_worktree_codegraph_db_cleanly_and_probes_worktree(self) -> None:
        # Track .codegraph/.gitignore just like the real Arkhe repo and create a live SQLite DB in main repo.
        cg_dir = self.repo / ".codegraph"
        cg_dir.mkdir()
        (cg_dir / ".gitignore").write_text("*\n!.gitignore\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(self.repo), "add", ".codegraph/.gitignore"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-qm", "track codegraph gitignore"], check=True)
        self.head = subprocess.check_output(["git", "-C", str(self.repo), "rev-parse", "main"], text=True).strip()
        (self.state / "indexed_head").write_text(self.head + "\n", encoding="utf-8")

        con = sqlite3.connect(str(cg_dir / "codegraph.db"))
        con.execute("CREATE TABLE probe (k TEXT)")
        con.execute("INSERT INTO probe VALUES ('seeded_ok')")
        con.commit()
        con.close()

        self.assertEqual(self._spawn("worker-seed")[0], 0)
        worktree = self.base / "wt-seed"
        subprocess.run(
            ["git", "-C", str(self.repo), "worktree", "add", "--detach", str(worktree), "main"],
            check=True,
            capture_output=True,
        )
        seen_cmds: list[list[str]] = []

        def recording_runner(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
            seen_cmds.append(command)
            return self._runner(command, cwd)

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = preflight.worker_preflight(
                name="worker-seed",
                cwd=worktree,
                state_dir=self.state,
                repo_path=self.repo,
                runner=recording_runner,
                now=self.now,
            )
        self.assertEqual(code, 0, out.getvalue())
        # DB was copied via SQLite backup and synced, without touching tracked .codegraph/.gitignore.
        wt_db = worktree / ".codegraph" / "codegraph.db"
        self.assertTrue(wt_db.is_file())
        wt_con = sqlite3.connect(str(wt_db))
        self.assertEqual(wt_con.execute("SELECT k FROM probe").fetchall(), [("seeded_ok",)])
        wt_con.close()
        self.assertEqual((worktree / ".codegraph" / ".gitignore").read_text(encoding="utf-8"), "*\n!.gitignore\n")
        self.assertTrue(any(c[:3] == ["codegraph", "sync", "-q"] for c in seen_cmds))
        # Probe targeted the local worktree, NOT self.repo.
        explore_cmds = [c for c in seen_cmds if c[:2] == ["codegraph", "explore"]]
        self.assertEqual(len(explore_cmds), 1)
        self.assertIn(str(worktree.resolve()), explore_cmds[0])
        self.assertIn(f'projectPath="{worktree}"', out.getvalue())
        rec = json.loads((self.state / "preflight" / "worker_worker-seed.json").read_text(encoding="utf-8"))
        self.assertEqual(rec["codegraph_seed"], "seeded_and_synced")

    def test_worker_preflight_fails_loudly_when_codegraph_seed_and_init_fail(self) -> None:
        self.assertEqual(self._spawn("worker-failseed")[0], 0)
        worktree = self.base / "wt-failseed"
        subprocess.run(
            ["git", "-C", str(self.repo), "worktree", "add", "--detach", str(worktree), "main"],
            check=True,
            capture_output=True,
        )

        def failing_init(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
            if command[:2] == ["codegraph", "init"]:
                return subprocess.CompletedProcess(command, 1, "", "init boom")
            return self._runner(command, cwd)

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = preflight.worker_preflight(
                name="worker-failseed",
                cwd=worktree,
                state_dir=self.state,
                repo_path=self.repo,
                runner=failing_init,
                now=self.now,
            )
        self.assertEqual(code, 1)
        self.assertIn("PREFLIGHT_FAIL worker worker-failseed codegraph_seed:", out.getvalue())

    def test_verifier_pending_blocks_worker_and_senior_and_survives_the_verifier_spawn(self) -> None:
        pending_path = self.state / "verifier_pending.json"
        pending_path.write_text(
            json.dumps({"head": self.head, "files": ["src/lib.rs"], "ts": self.now.isoformat()}),
            encoding="utf-8",
        )
        rc_w, out_w = self._spawn("impl-after-merge")
        self.assertEqual(rc_w, 1)
        self.assertIn("verifier_pending:", out_w)

        out_ss = io.StringIO()
        with contextlib.redirect_stdout(out_ss):
            rc_ss = preflight.spawn_preflight(
                name="senior-scientist-p2",
                subphase="senior-p2",
                model="gemini-4-neon-medium",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_ss, 1)
        self.assertIn("verifier_pending:", out_ss.getvalue())

        # w9 continuation is allowed while verifier_pending is present
        out_w9 = io.StringIO()
        with contextlib.redirect_stdout(out_w9):
            rc_w9 = preflight.spawn_preflight(
                name="impl-w9-resume",
                subphase="R1",
                model="gemini-helium-high",
                brief=self.brief,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                lifecycle="w9",
                now=self.now,
            )
        self.assertEqual(rc_w9, 0, out_w9.getvalue())
        self.assertTrue(pending_path.is_file())

        # Failing verifier spawn must NOT clear verifier_pending.json
        self.watchdog.write_text(json.dumps({"last_quota": {"pct": 10}, "quota_paused_reset": None}), encoding="utf-8")
        rc_vf, out_vf = self._spawn("wp2-verifier")
        self.assertEqual(rc_vf, 1)
        self.assertIn("quota:", out_vf)
        self.assertTrue(pending_path.is_file())

        # A passing verifier spawn is recorded; only its verdict clears the file
        self.watchdog.write_text(json.dumps({"last_quota": {"pct": 90}, "quota_paused_reset": None}), encoding="utf-8")
        rc_vp, out_vp = self._spawn("wp2-verifier")
        self.assertEqual(rc_vp, 0, out_vp)
        self.assertEqual(json.loads(pending_path.read_text(encoding="utf-8"))["dispatched"], "wp2-verifier")
        rc_mid, out_mid = self._spawn("impl-before-verdict")
        self.assertEqual(rc_mid, 1, out_mid)
        pending_path.unlink()  # the verdict path is covered in test_steward_11d07532.py

        rc_after, out_after = self._spawn("impl-after-verify")
        self.assertEqual(rc_after, 0, out_after)

    def test_brief_auth_and_handover_checks(self) -> None:
        no_auth = self.base / "no_auth.md"
        no_auth.write_text("brief without auth header\n", encoding="utf-8")
        out_no = io.StringIO()
        with contextlib.redirect_stdout(out_no):
            rc_no = preflight.spawn_preflight(
                name="worker-no-auth",
                subphase="R3",
                model="gemini-helium-high",
                brief=no_auth,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_no, 1)
        self.assertIn("brief_auth:", out_no.getvalue())

        # Non-implementer verifier does not require requires-auth:
        out_v = io.StringIO()
        with contextlib.redirect_stdout(out_v):
            rc_v = preflight.spawn_preflight(
                name="v-no-auth-verifier",
                subphase="verify-r3",
                model="gemini-helium-medium",
                brief=no_auth,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_v, 0, out_v.getvalue())

        # Unauthorized token fails; authorized token (and HOLDOUT_AUTH equivalence) passes
        need_gold = self.base / "need_gold.md"
        need_gold.write_text("requires-auth: golden_traces\n", encoding="utf-8")
        out_g1 = io.StringIO()
        with contextlib.redirect_stdout(out_g1):
            rc_g1 = preflight.spawn_preflight(
                name="worker-gold-1",
                subphase="R3",
                model="gemini-helium-high",
                brief=need_gold,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_g1, 1)
        self.assertIn("brief_auth:", out_g1.getvalue())

        self.watchdog.write_text(
            json.dumps({"last_quota": {"pct": 90}, "quota_paused_reset": None, "authorized_tokens": ["golden_traces", "seal"]}),
            encoding="utf-8",
        )
        out_g2 = io.StringIO()
        with contextlib.redirect_stdout(out_g2):
            rc_g2 = preflight.spawn_preflight(
                name="worker-gold-2",
                subphase="R3",
                model="gemini-helium-high",
                brief=need_gold,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_g2, 0, out_g2.getvalue())

        need_closeout = self.base / "need_closeout.md"
        need_closeout.write_text("requires-auth: closeout\n", encoding="utf-8")
        out_c = io.StringIO()
        with contextlib.redirect_stdout(out_c):
            rc_c = preflight.spawn_preflight(
                name="worker-closeout",
                subphase="R3",
                model="gemini-helium-high",
                brief=need_closeout,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_c, 0, out_c.getvalue())

        warn_holdout = self.base / "warn_holdout.md"
        warn_holdout.write_text("requires-auth: none\nDo not touch HOLDOUT_BANKS.\n", encoding="utf-8")
        out_wh = io.StringIO()
        with contextlib.redirect_stdout(out_wh):
            rc_wh = preflight.spawn_preflight(
                name="worker-warn-holdout",
                subphase="R4",
                model="gemini-helium-high",
                brief=warn_holdout,
                root=self.repo,
                state_dir=self.state,
                watchdog_file=self.watchdog,
                repo_path=self.repo,
                runner=self._runner,
                now=self.now,
            )
        self.assertEqual(rc_wh, 0, out_wh.getvalue())
        self.assertIn("warn=brief-names-holdout-guards-without-requires-auth", out_wh.getvalue())

        # Cross-worktree path rejected for any role
        for wt_path in (".claude/worktrees/agent-1/src/lib.rs", "/tmp/worktrees/other/src/lib.rs"):
            cross_brief = self.base / "cross.md"
            cross_brief.write_text(f"requires-auth: none\nSee {wt_path}\n", encoding="utf-8")
            out_x = io.StringIO()
            with contextlib.redirect_stdout(out_x):
                rc_x = preflight.spawn_preflight(
                    name="worker-cross",
                    subphase="R5",
                    model="gemini-helium-high",
                    brief=cross_brief,
                    root=self.repo,
                    state_dir=self.state,
                    watchdog_file=self.watchdog,
                    repo_path=self.repo,
                    runner=self._runner,
                    now=self.now,
                )
            self.assertEqual(rc_x, 1)
            self.assertIn("brief_handover:", out_x.getvalue())


if __name__ == "__main__":
    unittest.main()
