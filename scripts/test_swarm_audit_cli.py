#!/usr/bin/env python3
"""Tests for the swarm-audit CLI: harness auto-detection, ledger schema guard and ledger backfill."""

from __future__ import annotations

import io
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit import cli, ledger  # noqa: E402
from test_swarm_audit_claude import build_run  # noqa: E402


class CliTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = unittest.mock.patch.dict(os.environ, {ledger.LEDGER_DIR_ENV: str(self.root / "ledgers")})
        env.start()
        self.addCleanup(env.stop)

    def _args(self, *argv: str):
        return cli._parser().parse_args(["--brain-dir", str(self.root / "brain"), *argv])

    def test_auto_needs_exactly_one_harness(self) -> None:
        pdir = self.root / "projects"
        with self.assertRaises(SystemExit):
            cli.resolve_harness(self._args(), pdir)  # neither directory exists
        pdir.mkdir()
        self.assertEqual(cli.resolve_harness(self._args(), pdir), ["claude"])
        (self.root / "brain").mkdir()
        with self.assertRaises(SystemExit) as ctx:
            cli.resolve_harness(self._args(), pdir)  # both exist, no run id
        self.assertIn("--harness", str(ctx.exception))
        self.assertEqual(cli.resolve_harness(self._args("--harness", "antigravity"), pdir), ["antigravity"])

    def test_ledger_schema_mismatch_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            ledger.from_json({"schema": 99})

    def test_backfill_writes_one_ledger_per_run_with_agents(self) -> None:
        pdir = build_run(self.root)
        buf = io.StringIO()
        with redirect_stdout(buf):
            cli.main(["--harness", "claude", "--projects-dir", str(pdir), "--watchdog-dir", str(self.root / "wd"),
                      "--backfill-ledgers"])
        runs = [s for s in cli.cc.list_sessions(pdir) if s["agents"]]
        self.assertEqual(len(ledger.list_ledgers("claude")), len(runs))
        self.assertIn(f"{len(runs)} ledger(s) written", buf.getvalue())

    def test_observe_flag_appends_to_register_idempotently(self) -> None:
        pdir = build_run(self.root)
        reg = self.root / "efficiency_register.json"
        buf = io.StringIO()
        with redirect_stdout(buf):
            cli.main(["--harness", "claude", "--projects-dir", str(pdir), "--watchdog-dir", str(self.root / "wd"),
                      "--all", "--observe", "--register", str(reg)])
        self.assertIn("OBSERVE ", buf.getvalue())
        self.assertTrue(reg.exists())
        buf2 = io.StringIO()
        with redirect_stdout(buf2):
            cli.main(["--harness", "claude", "--projects-dir", str(pdir), "--watchdog-dir", str(self.root / "wd"),
                      "--all", "--observe", "--register", str(reg)])
        self.assertIn("added=0", buf2.getvalue())


if __name__ == "__main__":
    unittest.main()
