#!/usr/bin/env python3
"""Tests for Claude Code hook replay (scripts/swarm_audit/hook_replay.py)."""

from __future__ import annotations

import io
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit import cli, hook_replay, ledger  # noqa: E402
from swarm_audit.ledger import Agent, Call, Run, Signal, ToolEvent  # noqa: E402


class HookReplayTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = unittest.mock.patch.dict(os.environ, {ledger.LEDGER_DIR_ENV: str(self.root / "ledgers")})
        env.start()
        self.addCleanup(env.stop)

    def test_replay_catches_worker_full_suite_and_diffs_historical_denials(self) -> None:
        run = Run(
            harness="claude", run_id="replay-test-1", start=100.0, end=200.0,
            coordinator_agent="coord", cache_model="hard",
            agents=[Agent("w1", role="implementation-worker", name="arkhe-claude-worker",
                          model="sonnet", model_ref="sonnet", cache_ttl="1h", start=100.0, end=200.0)],
            calls=[Call("w1", 100.0, "sonnet", "high", in_=0, cw=50_000, cr=0, out=500)],
            tool_events=[
                ToolEvent("w1", 105.0, 106.0, "Read", "read", cmd="src/lib.rs"),
                ToolEvent("w1", 110.0, 120.0, "Bash", "shell", cmd="cargo test", full_suite=True, exit=0),
            ],
            signals=[Signal("w1", 110.5, "hook_denial", code="W10_WORKER_GATE", text="denied")],
        )
        res = hook_replay.replay_run(run)
        self.assertEqual(res["events"], 2)
        self.assertEqual(res["decisions"].get("deny"), 1)
        self.assertEqual(len(res["matched_denials"]), 1)
        self.assertEqual(len(res["new_denials"]), 0)
        self.assertEqual(len(res["dropped_denials"]), 0)

        # CLI --hook-replay --json over ledger store
        ledger.write_ledger(run)
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = cli.main(["--hook-replay", "--json"])
        self.assertEqual(rc, 0)
        doc = json.loads(buf.getvalue())
        self.assertEqual(doc["run_count"], 1)
        self.assertEqual(doc["matched_denials"], 1)

    def test_replay_on_retained_claude_ledger_if_present(self) -> None:
        if not ledger.list_ledgers("claude"):
            self.skipTest("no retained claude ledgers")
        doc = hook_replay.replay_all()
        self.assertGreaterEqual(doc["run_count"], 1)
        md = hook_replay.render_markdown(doc)
        self.assertIn("# Claude Code hook replay", md)


if __name__ == "__main__":
    unittest.main()
