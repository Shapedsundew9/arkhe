#!/usr/bin/env python3
"""Tests for the efficiency register CLI, invariants, measurable_on derivation, and ledger round-trip."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import efficiency_register as er  # noqa: E402
from swarm_audit import ledger, render  # noqa: E402
from swarm_audit.adapters import antigravity as ag, claude as cc  # noqa: E402


def _report(run_id: str, date: str, findings: list[dict], harness: str = "claude") -> dict:
    return {
        "header": {"analyzer_version": "3", "ledger_schema": 1, "registry_hash": "deadbeef0000", "harness": harness},
        "harness": harness,
        "run_id": run_id,
        "date": date,
        "findings": findings,
    }


class EfficiencyRegisterTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.reg = Path(tmp.name) / "efficiency_register.json"

    def test_idempotent_observe_and_observation_cap(self) -> None:
        rep = _report("run-1", "2026-12-01", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P2", "waste_wtok": 1000, "waste_secs": 10},
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 2000, "waste_secs": 20},
        ])
        r1 = er.observe_report(rep, self.reg)
        self.assertEqual((r1["created"], r1["added"], r1["skipped"]), (1, 1, 0))
        r2 = er.observe_report(rep, self.reg)
        self.assertEqual((r2["created"], r2["added"], r2["skipped"]), (0, 0, 1))

        doc = er.load_register(self.reg)
        e = doc["entries"][0]
        self.assertEqual(e["id"], "ER-0001")
        self.assertEqual(e["count"], 1)
        self.assertEqual(e["observations"][0]["sev"], "P1")
        self.assertEqual(e["observations"][0]["waste_wtok"], 3000)
        self.assertEqual(e["observations"][0]["hits"], 2)

        # Observe 6 more distinct runs: observations capped at 5, count=7, old run-1 still idempotent.
        for i in range(2, 8):
            er.observe_report(_report(f"run-{i}", f"2026-12-0{i}", [
                {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": i * 100},
            ]), self.reg)
        doc = er.load_register(self.reg)
        e = doc["entries"][0]
        self.assertEqual(e["count"], 7)
        self.assertEqual(len(e["observations"]), 5)
        self.assertEqual(e["first_seen"], "2026-12-01")
        self.assertEqual(len(e["audits"]), 7)
        self.assertEqual([o["run"] for o in e["observations"]], [f"claude:run-{i}" for i in range(3, 8)])

        r_dup = er.observe_report(rep, self.reg)
        self.assertEqual((r_dup["added"], r_dup["skipped"]), (0, 1))
        self.assertEqual(er.validate_register(er.load_register(self.reg)), [])

    def test_reopen_on_recurrence_for_mechanized_and_accepted_with_commits(self) -> None:
        er.observe_report(_report("r1", "2026-12-01", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 5000},
        ]), self.reg)
        er.decide_entry(
            "ER-0001", status="mechanized", rationale="Added W9_CACHE_MISS",
            layers=["enforcement"], harnesses=["claude"], by="user",
            commits=["abc1234"], date="2026-12-05", register_path=self.reg,
        )
        # Backfilled observation dated before decision must NOT reopen.
        r_old = er.observe_report(_report("r0", "2026-12-04", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 100},
        ]), self.reg)
        self.assertEqual(r_old["reopened"], [])
        self.assertEqual(er.load_register(self.reg)["entries"][0]["status"], "mechanized")

        # Observation after decision MUST reopen and mark loop_failure.
        r_new = er.observe_report(_report("r2", "2026-12-06", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 6000},
        ]), self.reg)
        self.assertEqual(r_new["reopened"], ["ER-0001"])
        e = er.load_register(self.reg)["entries"][0]
        self.assertEqual(e["status"], "open")
        self.assertTrue(e["loop_failure"])

        # Accepted with commits also reopens on later recurrence; accepted without commits does not.
        er.decide_entry(
            "ER-0001", status="accepted", rationale="Queued",
            layers=["enforcement"], harnesses=["claude"], by="user",
            commits=[], date="2026-12-07", register_path=self.reg,
        )
        r_pending = er.observe_report(_report("r3", "2026-12-08", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 1000},
        ]), self.reg)
        self.assertEqual(r_pending["reopened"], [])
        er.decide_entry(
            "ER-0001", status="accepted", rationale="Landed fix",
            layers=["enforcement"], harnesses=["claude"], by="user",
            commits=["def5678"], date="2026-12-09", register_path=self.reg,
        )
        r_landed = er.observe_report(_report("r4", "2026-12-10", [
            {"code": "CACHE_MISS", "role": "verifier", "sev": "P1", "waste_wtok": 1000},
        ]), self.reg)
        self.assertEqual(r_landed["reopened"], ["ER-0001"])

    def _commit_at(self, when: str) -> tuple[Path, str]:
        repo = self.reg.parent / "repo"
        env = {**os.environ, "GIT_COMMITTER_DATE": when, "GIT_AUTHOR_DATE": when}
        git = ["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.invalid",
               "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"]
        subprocess.run(["git", "init", "-q", str(repo)], check=True)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "fix"], check=True, env=env)
        head = subprocess.run([*git, "rev-parse", "HEAD"], check=True, capture_output=True, text=True)
        return repo, head.stdout.strip()

    def _observe_at(self, run: str, start: str, repo: Path) -> list[str]:
        rep = _report(run, start[:10], [{"code": "CACHE_MISS", "role": "verifier", "sev": "P1"}])
        del rep["date"]
        rep["start"] = start
        return er.observe_report(rep, self.reg, repo=repo)["reopened"]

    def _land(self, commits: list[str]) -> None:
        er.decide_entry("ER-0001", status="mechanized", rationale="Landed", layers=["enforcement"],
                        harnesses=["claude"], by="user", commits=commits, date="2026-12-05", register_path=self.reg)

    def test_same_day_run_reopens_only_when_it_started_after_the_commit(self) -> None:
        repo, commit = self._commit_at("2026-12-05T12:00:00+00:00")
        self._observe_at("r1", "2026-12-01T00:00:00+00:00", repo)
        self._land([commit])
        self.assertEqual(self._observe_at("before", "2026-12-05T11:00:00+00:00", repo), [])
        self.assertEqual(self._observe_at("after", "2026-12-05T13:00:00+00:00", repo), ["ER-0001"])

    def test_next_day_run_reopens_when_a_commit_is_unresolvable_or_absent(self) -> None:
        repo, commit = self._commit_at("2026-12-05T12:00:00+00:00")
        self._observe_at("r1", "2026-12-01T00:00:00+00:00", repo)
        for i, commits in enumerate(([], [commit, "0000000"])):
            with self.subTest(commits=commits):
                self._land(commits)
                self.assertEqual(self._observe_at(f"same{i}", "2026-12-05T13:00:00+00:00", repo), [])
                self.assertEqual(self._observe_at(f"next{i}", "2026-12-06T01:00:00+00:00", repo), ["ER-0001"])

    def test_repeated_run_reopens_unless_the_entry_was_decided_since(self) -> None:
        repo, commit = self._commit_at("2026-12-05T12:00:00+00:00")
        self._observe_at("r1", "2026-12-05T13:00:00+00:00", repo)
        self._land([commit])
        # The decision is newer than the observation: re-observing must not undo it.
        self.assertEqual(self._observe_at("r1", "2026-12-05T13:00:00+00:00", repo), [])
        # A register row written before timestamps existed: the same run is evaluated.
        doc = er.load_register(self.reg)
        del doc["entries"][0]["decision"]["decided_at"]
        er.save_register(doc, self.reg)
        self.assertEqual(self._observe_at("r1", "2026-12-05T13:00:00+00:00", repo), ["ER-0001"])
        entry = er.load_register(self.reg)["entries"][0]
        self.assertEqual((entry["count"], len(entry["observations"]), entry["audits"]), (1, 1, ["claude:r1"]))
        self.assertEqual(er.validate_register(er.load_register(self.reg)), [])

    def test_decide_guards(self) -> None:
        er.observe_report(_report("r1", "2026-12-01", [
            {"code": "MODEL_DRIFT", "role": "verifier", "sev": "P1"},
        ]), self.reg)
        er.observe_report(_report("r1", "2026-12-01", [
            {"code": "CALIBRATION:claude:sonnet:5m", "role": "implementation-worker", "kind": "input", "runs": 3},
        ]), self.reg)
        with self.assertRaisesRegex(ValueError, "reopen-if"):
            er.decide_entry("ER-0001", status="rejected", rationale="Too noisy",
                            layers=["contracts"], harnesses=["claude"], by="user", register_path=self.reg)
        with self.assertRaisesRegex(ValueError, "reopen-if"):
            er.decide_entry("ER-0001", status="deferred", rationale="Later",
                            layers=["contracts"], harnesses=["claude"], by="user", register_path=self.reg)
        with self.assertRaisesRegex(ValueError, "300"):
            er.decide_entry("ER-0001", status="accepted", rationale="x" * 301,
                            layers=["contracts"], harnesses=["claude"], by="user", register_path=self.reg)
        # --by steward rejected for non-input entry
        with self.assertRaisesRegex(ValueError, "input"):
            er.decide_entry("ER-0001", status="accepted", rationale="Auto",
                            layers=["parameters"], harnesses=["claude"], by="steward", runs=5, register_path=self.reg)
        # --by steward rejected for input with runs < 3
        with self.assertRaisesRegex(ValueError, "runs >= 3"):
            er.decide_entry("ER-0002", status="accepted", rationale="Auto",
                            layers=["parameters"], harnesses=["claude"], by="steward", runs=2, register_path=self.reg)
        # --by steward allowed for input with runs >= 3
        entry = er.decide_entry("ER-0002", status="accepted", rationale="Calibrated from 3 runs",
                                layers=["parameters"], harnesses=["claude"], by="steward", runs=3,
                                register_path=self.reg)
        self.assertEqual(entry["decision"]["by"], "steward")
        self.assertEqual(entry["decision"]["runs"], 3)
        self.assertEqual(er.validate_register(er.load_register(self.reg)), [])

    def test_check_reports_failures(self) -> None:
        bad = {
            "schema": 1,
            "entries": [{
                "id": "ER-0001", "code": "BASH_EDIT_BYPASS", "role": None, "kind": "integrity",
                "observations": [], "count": 0, "first_seen": "2026-12-01", "audits": [],
                "seen_on": ["claude"], "measurable_on": ["antigravity", "claude"],
                "status": "deferred", "decision": None, "reopen_if": None,
            }],
        }
        self.reg.write_text(json.dumps(bad), encoding="utf-8")
        err = io.StringIO()
        with redirect_stderr(err):
            rc = er.main(["--register", str(self.reg), "check"])
        self.assertEqual(rc, 1)
        self.assertIn("REGISTER_FAIL", err.getvalue())
        self.assertIn("measurable_on", err.getvalue())
        self.assertIn("reopen_if", err.getvalue())

    def test_measurable_on_derived_from_adapter_capabilities(self) -> None:
        caps = er.adapter_capabilities()
        self.assertEqual(caps["antigravity"], ag.CAPABILITIES)
        self.assertEqual(caps["claude"], cc.CAPABILITIES)
        self.assertEqual(er.derive_measurable_on("BASH_EDIT_BYPASS"), ["claude"])
        self.assertEqual(er.derive_measurable_on("CACHE_MISS"), ["antigravity", "claude"])
        self.assertEqual(er.derive_measurable_on("EFFORT_DRIFT"), ["claude"])

    def test_round_trip_on_retained_ledger_fixture(self) -> None:
        claude_ledgers = ledger.list_ledgers("claude")
        ag_ledgers = ledger.list_ledgers("antigravity")
        sample = claude_ledgers[0] if claude_ledgers else (ag_ledgers[0] if ag_ledgers else None)
        if sample is None:
            self.skipTest("no retained ledgers available")
        run = ledger.read_ledger(sample)
        caps = cc.CAPABILITIES if run.harness == "claude" else ag.CAPABILITIES
        rep = render.apply_rules({}, run, caps)
        res = er.observe_report(rep, self.reg)
        self.assertGreaterEqual(res["total"], 1 if rep["findings"] else 0)
        # Re-observing the same ledger report must be strictly idempotent.
        res2 = er.observe_report(rep, self.reg)
        self.assertEqual(res2["added"], 0)
        self.assertEqual(res2["skipped"], res["added"])

        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(er.main(["--register", str(self.reg), "list", "--status", "open"]), 0)
            self.assertEqual(er.main(["--register", str(self.reg), "check"]), 0)
        self.assertIn("REGISTER_OK", out.getvalue())

    def test_checked_in_register_is_valid(self) -> None:
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(er.main(["check"]), 0)
        self.assertIn("REGISTER_OK", out.getvalue())


if __name__ == "__main__":
    unittest.main()
