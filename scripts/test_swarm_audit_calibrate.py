#!/usr/bin/env python3
"""Tests for cross-run calibration (--calibrate): medians/IQR, eligibility, diff-only, input observations."""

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
import agent_roles  # noqa: E402
import efficiency_register as er  # noqa: E402
from swarm_audit import calibrate, cli, ledger  # noqa: E402
from swarm_audit.ledger import Agent, Call, QuotaSample, Run, ToolEvent  # noqa: E402


def _make_run(run_id: str, start: float, harness: str = "claude", model_family: str = "sonnet",
              ttl: str = "1h", role: str = "implementation-worker", x: int = 60_000, delta: int = 2_000,
              out: int = 1_000, effort: str = "medium") -> Run:
    calls = [
        Call("a1", start + 0, model_family, effort, in_=0, cw=20_000, cr=0, out=500),
        Call("a1", start + 10, model_family, effort, in_=0, cw=x - 20_000, cr=20_000, out=600),
        Call("a1", start + 25, model_family, effort, in_=0, cw=delta, cr=x, out=out),
        Call("a1", start + 45, model_family, effort, in_=0, cw=delta, cr=x + delta, out=out),
        Call("a1", start + 70, model_family, effort, in_=0, cw=delta, cr=x + 2 * delta, out=out + 200),
    ]
    events = [
        ToolEvent("a1", start + 12, start + 13, "Edit", "edit", cmd="src/lib.rs"),
        ToolEvent("a1", start + 30, start + 50, "Bash", "shell", cmd="cargo test --lib foo"),
        ToolEvent("a1", start + 50, start + 52, "Read", "read", cmd="src/main.rs"),
    ]
    quota = [
        QuotaSample(start, "five_hour", 80.0, start + 18000, "status_line"),
        QuotaSample(start + 70, "five_hour", 78.0, start + 18000, "status_line"),
    ]
    return Run(
        harness=harness, run_id=run_id, start=start, end=start + 100, coordinator_agent=None,
        cache_model="hard" if harness == "claude" else "soft",
        agents=[Agent("a1", role=role, model_family=model_family, cache_ttl=ttl if harness == "claude" else None,
                      start=start, end=start + 100, model=model_family, model_ref=model_family)],
        calls=calls, tool_events=events, quota_samples=quota,
    )


class CalibrateTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = unittest.mock.patch.dict(os.environ, {ledger.LEDGER_DIR_ENV: str(self.root / "ledgers")})
        env.start()
        self.addCleanup(env.stop)

    def test_calibration_requires_three_runs_and_computes_metrics(self) -> None:
        two_runs = [_make_run("r1", 1_700_000_000), _make_run("r2", 1_700_001_000)]
        cal2 = calibrate.calibrate_runs(two_runs)
        self.assertEqual(len(cal2["cells"]), 1)
        self.assertFalse(cal2["cells"][0]["eligible"])
        self.assertEqual(cal2["registry_diff"], "")

        three_runs = two_runs + [_make_run("r3", 1_700_002_000, x=64_000, delta=2_200, out=1_100)]
        cal3 = calibrate.calibrate_runs(three_runs)
        cell = cal3["cells"][0]
        self.assertTrue(cell["eligible"])
        self.assertEqual(cell["runs"], 3)
        self.assertEqual(cell["warmup_x"]["median"], 60_000.0)
        self.assertEqual(cell["k_w"]["median"], 2.0)
        self.assertEqual(cell["delta"]["median"], 2_000.0)
        self.assertEqual(cell["output"]["median"], 1_150.0)
        self.assertIsNotNone(cell["fixed_f"]["median"])
        self.assertGreater(cell["gen_time_s"]["median"], 0.0)
        self.assertEqual(cal3["runtime_tails"][0]["command"], "cargo test --lib")
        self.assertEqual(cal3["runtime_tails"][0]["slowest_of_3_s"], 20.0)
        self.assertEqual(len(cal3["quota_rates"]), 1)
        self.assertIn("docs/instructions/agent_roles.json", cal3["registry_diff"])
        self.assertTrue(cal3["bounds_changes"])

    def test_cli_calibrate_never_modifies_registry_and_records_input_observations(self) -> None:
        before_bytes = agent_roles.REGISTRY_PATH.read_bytes()
        for i, x in enumerate((60_000, 62_000, 64_000), start=1):
            ledger.write_ledger(_make_run(f"run-{i}", 1_700_000_000 + i * 1000, x=x))
        reg = self.root / "efficiency_register.json"
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = cli.main(["--harness", "claude", "--calibrate", "--register", str(reg)])
        self.assertEqual(rc, 0)
        self.assertEqual(agent_roles.REGISTRY_PATH.read_bytes(), before_bytes)
        self.assertIn("OBSERVE created=1 added=1", buf.getvalue())
        self.assertIn("## Calibration cells", buf.getvalue())

        doc = er.load_register(reg)
        self.assertEqual(er.validate_register(doc), [])
        entry = doc["entries"][0]
        self.assertEqual(entry["kind"], "input")
        self.assertEqual(entry["observations"][0]["runs"], 3)
        self.assertEqual(entry["role"], "implementation-worker")

        # --no-observe skips writing the register
        reg2 = self.root / "reg2.json"
        buf2 = io.StringIO()
        with redirect_stdout(buf2):
            cli.main(["--harness", "claude", "--calibrate", "--no-observe", "--json", "--register", str(reg2)])
        self.assertFalse(reg2.exists())
        parsed = json.loads(buf2.getvalue())
        self.assertEqual(parsed["run_count"], 3)

    def test_quota_rate_segments_multi_window_resets_and_filters_shared_pool(self) -> None:
        t0 = 1_797_200_000.0  # Window 1
        # Antigravity weights: write=1.0, cache_read=0.05, output=3.0
        # Call in window 1: 1M in + 0 cr + 0 out = 1.0 Mwtok (gemini-helium-high, active pool)
        # Non-pool call in window 1 (must be ignored): 5M in (gemini-4-argon-high)
        # Non-pool call in window 1 (must be ignored): 5M in (claude-sonnet-5-5-high)
        # Call in window 2: 2M in = 2.0 Mwtok (gemini-4-neon-medium, active pool)
        # Call in window 3 (tiny, skipped): 10K in = 0.01 Mwtok
        run = Run(
            harness="antigravity",
            run_id="multi-win",
            start=t0,
            end=t0 + 40_000,
            coordinator_agent="coordinator",
            cache_model="soft",
            agents=[
                Agent("w1", role="implementation-worker", model_family="helium", start=t0, end=t0 + 40_000,
                      model="gemini-helium-high", model_ref="gemini-helium-high"),
                Agent("s1", role="senior-scientist", model_family="neon", start=t0, end=t0 + 40_000,
                      model="gemini-4-neon-medium", model_ref="gemini-4-neon-medium"),
            ],
            calls=[
                Call("w1", t0 + 600, "gemini-helium-high", "high", in_=1_000_000, cr=0, out=0),
                Call("w1", t0 + 700, "gemini-4-argon-high", "high", in_=5_000_000, cr=0, out=0),
                Call("w1", t0 + 800, "claude-sonnet-5-5-high", "high", in_=5_000_000, cr=0, out=0),
                Call("s1", t0 + 20_600, "gemini-4-neon-medium", "medium", in_=2_000_000, cr=0, out=0),
                Call("w1", t0 + 38_500, "gemini-helium-high", "high", in_=10_000, cr=0, out=0),
            ],
            quota_samples=[
                # Window 1: 100 -> 90 (drop 10 pts over 1.0 Mwtok = 10.0 pts/Mwtok; small reset jitter allowed)
                QuotaSample(t0, "gemini-helium-high", 100.0, t0 + 18_000, "coord:models"),
                QuotaSample(t0 + 1_200, "gemini-4-neon-medium", 90.0, t0 + 18_120, "quota_warning"),
                # Ignored unrelated model sample
                QuotaSample(t0 + 1_300, "gemini-4-argon-high", 20.0, t0 + 18_000, "coord:models"),
                # Window 2: reset jumped +5h and pct went up to 100 -> 80 (drop 20 pts over 2.0 Mwtok = 10.0 pts/Mwtok)
                QuotaSample(t0 + 20_000, "gemini-helium-high", 100.0, t0 + 38_000, "coord:models"),
                QuotaSample(t0 + 21_200, "gemini-4-carbon-high", 80.0, t0 + 38_000, "coord:models"),
                # Window 3: rolled over by reset timestamp without pct increase; too few tokens -> skipped
                QuotaSample(t0 + 38_200, "gemini-helium-high", 80.0, t0 + 56_000, "coord:models"),
                QuotaSample(t0 + 38_800, "gemini-helium-high", 70.0, t0 + 56_000, "coord:models"),
                # Weekly cap sample (> 6h horizon) -> ignored
                QuotaSample(t0 + 39_000, "gemini-helium-high", 10.0, t0 + 39_000 + 48 * 3600, "coord:models"),
            ],
        )
        cal = calibrate.calibrate_runs([run])
        self.assertEqual(len(cal["quota_rates"]), 1)
        qr = cal["quota_rates"][0]
        self.assertEqual(qr["pool"], "gemini")
        self.assertEqual(qr["n"], 2)
        self.assertAlmostEqual(qr["median"], 10.0, places=2)


if __name__ == "__main__":
    unittest.main()
