#!/usr/bin/env python3
"""Tests for the Claude Code adapter, rules and CLI (scripts/swarm_audit/) on synthetic transcripts.

The fixture replays the failure modes of the first Claude M6 coordinator run (2026-12-19): a holdout
hook denial, a shell-heredoc edit of a guarded file, a re-dispatched worker refused by worktree
isolation, a retained-baseline check killed by its own timeout, a coordinator cold cache after a
> 1 h wait, and a merge with no verifier.
"""

from __future__ import annotations

import io
import json
import os
import sys
import tempfile
import types
import unittest
import unittest.mock
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit import claude_report as _report  # noqa: E402
from swarm_audit import cli as _cli  # noqa: E402
from swarm_audit import ledger as _ledger  # noqa: E402
from swarm_audit import rules as _rules  # noqa: E402
from swarm_audit.adapters import claude as _adapter  # noqa: E402

audit = types.SimpleNamespace(
    analyze_session=_report.analyze_session, parse_transcript=_adapter.parse_transcript,
    parse_ts=_adapter.parse_ts, resolve_session=_adapter.resolve_session, summarize_agent=_adapter.summarize_agent,
    SEV_ORDER=_rules.SEV_ORDER, main=lambda argv: _cli.main(["--harness", "claude", *argv]),
)

def ts(minute: int, second: int = 0) -> str:
    hour, minute = divmod(12 + minute, 60)
    return f"2026-12-{19 + (23 + hour) // 24}T{(23 + hour) % 24:02d}:{minute:02d}:{second:02d}.000Z"


class Transcript:
    """Builds Claude Code JSONL rows: split assistant rows share one message id, as on disk."""

    def __init__(self, model: str, effort: str) -> None:
        self.rows: list[dict] = []
        self.model, self.effort, self.n = model, effort, 0

    def call(self, t: str, *, cw: int = 0, cw1h: int = 0, cr: int = 0, out: int = 100, blocks=()) -> None:
        self.n += 1
        usage = {"input_tokens": 2, "cache_creation_input_tokens": cw + cw1h, "cache_read_input_tokens": cr,
                 "output_tokens": out, "cache_creation": {"ephemeral_1h_input_tokens": cw1h,
                                                          "ephemeral_5m_input_tokens": cw}}
        for block in blocks or [{"type": "text", "text": "ok"}]:
            self.rows.append({"type": "assistant", "timestamp": t, "effort": self.effort,
                              "message": {"id": f"msg_{self.n}", "model": self.model, "usage": usage,
                                          "content": [block]}})

    def tool(self, t_use: str, t_done: str, name: str, inp: dict, result: str, *, error: bool = False,
             cw1h: int = 0, cr: int = 0) -> None:
        tid = f"toolu_{len(self.rows)}"
        self.call(t_use, cw1h=cw1h, cr=cr, blocks=[{"type": "tool_use", "id": tid, "name": name, "input": inp}])
        self.rows.append({"type": "user", "timestamp": t_done, "message": {"content": [
            {"type": "tool_result", "tool_use_id": tid, "content": result, "is_error": error}]}})

    def write(self, path: Path) -> None:
        path.write_text("".join(json.dumps(r) + "\n" for r in self.rows), encoding="utf-8")


def build_run(root: Path) -> Path:
    pdir = root / "projects"
    sid = "11111111-2222-3333-4444-555555555555"
    sub = pdir / sid / "subagents"
    sub.mkdir(parents=True)
    coord = Transcript("claude-haiku-5-5", "medium")
    coord.rows.append({"type": "agent-setting", "agentSetting": "arkhe-claude-coordinator"})
    coord.rows.append({"type": "user", "timestamp": ts(0), "message": {"content": "Execute the M6 plan."}})
    coord.tool(ts(0, 3), ts(0, 4), "Read", {"file_path": "/repo/docs/milestone_6_execution.md"}, "x" * 4096,
               cw1h=30_000)
    coord.tool(ts(1), ts(1, 2), "Bash", {"command": "python3 scripts/claude_watchdog.py preflight --role "
                                         "implementation-worker --subphase 0b --lifecycle initial"},
               "PREFLIGHT_OK claude role=implementation-worker model=sonnet quota=QUOTA_OK attempt=1/3",
               cw1h=30_000, cr=30_000)
    coord.tool(ts(1, 5), ts(1, 6), "Agent", {"subagent_type": "arkhe-claude-worker", "description": "Phase 0b",
                                             "prompt": "brief"}, "Async agent launched", cr=62_000)
    coord.rows.append({"type": "queue-operation", "operation": "enqueue", "timestamp": ts(16),
                       "content": '<agent-message from="aaaaaaaa11111111">'})
    coord.tool(ts(16, 5), ts(16, 6), "Bash", {"command": "python3 scripts/claude_watchdog.py preflight --role "
                                              "implementation-worker --subphase 0b --lifecycle fix"},
               "PREFLIGHT_OK claude role=implementation-worker model=sonnet quota=QUOTA_OK attempt=2/3", cr=64_000)
    coord.tool(ts(16, 8), ts(16, 9), "Agent", {"subagent_type": "arkhe-claude-worker", "description": "Resume 0b",
                                               "prompt": "b" * 4000}, "Async agent launched", cr=66_000)
    coord.rows.append({"type": "queue-operation", "operation": "enqueue", "timestamp": ts(17),
                       "content": '<agent-message from="bbbbbbbb22222222">'})
    # 80 minutes later the worker returns: cold 1 h cache, merge, no verifier.
    coord.tool(ts(97), ts(97, 5), "Bash", {"command": "git merge --ff-only worktree-agent-x"},
               "Updating a..b\nFast-forward", cw1h=96_000)
    coord.tool(ts(97, 10), ts(97, 12), "Bash", {"command": "git commit -m docs"},
               "SIZE_BUDGET_FAIL docs/milestone_6_plan.md bytes=41181 limit=40960\nSIZE_BUDGET_FAIL count=1",
               error=True, cr=96_000)
    coord.rows.append({"type": "attachment", "timestamp": ts(97, 13), "attachment": {
        "type": "hook_additional_context", "content": ["[W9_PRICE_STEP] coordinator reached 96,683 ctx"]}})
    coord.write(pdir / f"{sid}.jsonl")

    w1 = Transcript("claude-sonnet-5-5", "high")
    w1.tool(ts(1, 7), ts(1, 8), "Bash", {"command": "python3 - <<'EOF'\np='tests/golden_traces.rs'\nopen(p,'w').write(s)\nEOF"},
            "[This command modified 1 file you've previously read: tests/golden_traces.rs. Call Read before editing.]",
            cw1h=8_000)
    w1.tool(ts(2), ts(2, 1), "Write", {"file_path": "tests/m6_seed_guard.rs", "content": "x"},
            "PreToolUse:Write hook error: [W3_HOLDOUT] arkhe-claude-worker attempted edit touching holdout guards",
            error=True, cr=20_000)
    w1.tool(ts(3), ts(13), "Bash", {"command": "cargo test --locked --no-fail-fast 2>&1 | tail -5"},
            "test result: ok", cr=21_000)
    w1.call(ts(15), cr=22_000, blocks=[{"type": "tool_use", "id": "hb", "name": "SubagentHandback",
                                        "input": {"message": "[escalation] blocked by W3_HOLDOUT " + "y" * 3200}}])
    w1.write(sub / "agent-aaaaaaaa11111111.jsonl")
    (sub / "agent-aaaaaaaa11111111.meta.json").write_text(json.dumps(
        {"agentType": "arkhe-claude-worker", "description": "Phase 0b", "toolUseId": _tool_use_id(coord, "Phase 0b")}))

    w2 = Transcript("claude-sonnet-5-5", "high")
    w2.tool(ts(16, 10), ts(16, 11), "Bash", {"command": "git -C /repo/.claude/worktrees/agent-a status"},
            "This agent is isolated in the worktree /x. Refusing to run it.", error=True, cw1h=8_000)
    w2.tool(ts(16, 20), ts(72, 0), "Bash", {"command": "timeout 3300 python3 scripts/check_retained_baselines.py"},
            "Exit code 143\nTerminated", error=True, cr=8_000)
    w2.call(ts(96), cr=9_000, blocks=[{"type": "tool_use", "id": "hb2", "name": "SubagentHandback",
                                       "input": {"message": "[done] branch=x commit=4738392"}}])
    w2.write(sub / "agent-bbbbbbbb22222222.jsonl")
    (sub / "agent-bbbbbbbb22222222.meta.json").write_text(json.dumps(
        {"agentType": "arkhe-claude-worker", "description": "Resume 0b", "toolUseId": _tool_use_id(coord, "Resume 0b")}))
    return pdir


def _tool_use_id(tr: Transcript, description: str) -> str:
    for row in tr.rows:
        for block in (row.get("message") or {}).get("content") or []:
            if isinstance(block, dict) and block.get("type") == "tool_use" \
                    and (block.get("input") or {}).get("description") == description:
                return block["id"]
    raise KeyError(description)


def _bash(t: float, cmd: str, text: str = "", *, end: float | None = None, error: bool = False, msg: str = "m") -> dict:
    return {"name": "Bash", "ts": t, "end": t + 1 if end is None else end, "input": {"command": cmd}, "text": text,
            "error": error, "msg": msg}


class DurationAndCarryOverTest(unittest.TestCase):
    """Run 11d07532: `git diff` queued behind a 100-minute suite, and merged work priced as lost."""

    def test_calls_of_one_response_add_up_to_its_wall_clock(self) -> None:
        queued = [_bash(0, "suite", end=6000.0), _bash(1, "git diff", end=6000.5), _bash(7000, "ls", end=7002, msg="n")]
        quick_first = [_bash(0, "ls", end=2.0), _bash(0, "suite", end=100.0)]
        for events, secs in ((queued, [6000.0, 0.5, 2.0]), (quick_first, [2.0, 98.0])):
            with self.subTest(events=[e["input"]["command"] for e in events]):
                _adapter.attribute_durations(events)
                self.assertEqual([e["secs"] for e in events], secs)

    def test_parsed_transcripts_group_by_response(self) -> None:
        tr = Transcript("claude-sonnet-5-6", "medium")
        tr.call(ts(0), blocks=[{"type": "tool_use", "id": i, "name": "Bash", "input": {"command": i}} for i in "ab"])
        for i in "ab":
            tr.rows.append({"type": "user", "timestamp": ts(10), "message": {"content": [
                {"type": "tool_result", "tool_use_id": i, "content": ""}]}})
        self.assertEqual([e["secs"] for e in audit.parse_transcript(tr.rows)["events"]], [600.0, 0.0])

    def test_a_qualified_tag_is_still_that_tag(self) -> None:
        for report, tag in (("[done: commits 1 and 2; commit 3 NOT started] x", "done"), ("[escalation] y", "escalation"),
                            ("[W2_GRIND] z", None), ("[done but late] z", None)):
            with self.subTest(report=report):
                m = _adapter.TAG_RE.match(report)
                self.assertEqual(m.group(1) if m else None, tag)

    def test_only_a_takeover_of_the_agents_own_commits_carries_over(self) -> None:
        report = "[escalation] base `aaaaaa1`; committed `bbbbbb2`"
        commit = [_bash(1, "git log --oneline -1", "aaaaaa1 base"), _bash(2, "git commit -qm wip")]
        cases = [
            ("merge of its branch", commit, "git merge --ff-only worktree-agent-w1 2>&1 | tail -2", True),
            ("cherry-pick range", commit, "cd /x; git -C y cherry-pick aaaaaa1..bbbbbb2 2>&1", True),
            ("new branch from its commit", commit, "git checkout -b next bbbbbb2 && wc -l a", True),
            ("switch -c", commit, "git switch -c next bbbbbb2", True),
            ("restart from the base", commit, "git checkout -b next aaaaaa1", False),
            ("reading only", commit, "git show bbbbbb2; git checkout --detach bbbbbb2; git diff worktree-agent-w1", False),
            ("a brief that names the command", commit, "cat > b.md <<'E'\ngit cherry-pick bbbbbb2\nE\nls", False),
            ("another agent's branch", commit, "git merge --ff-only worktree-agent-w10x", False),
            ("nothing committed", commit[:1], "git merge --ff-only worktree-agent-w1", False),
        ]
        for label, own, cmd, expected in cases:
            with self.subTest(label):
                sink = {"w1": {"events": own, "handback": report, "texts": [], "prompts": []},
                        "coordinator": {"events": [_bash(50, cmd)]}}
                self.assertIs(_adapter.carried_over("w1", sink, 10.0), expected)


class AnalyzeRunTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = unittest.mock.patch.dict(os.environ, {_ledger.LEDGER_DIR_ENV: str(self.root / "ledgers")})
        env.start()
        self.addCleanup(env.stop)
        self.pdir = build_run(self.root)
        qdir = self.root / "wd"
        qdir.mkdir()
        start = audit.parse_ts(ts(0))
        rows = [{"ts": start - 30, "five_hour": {"resets_at": 1, "used": 48.0}, "seven_day": {"resets_at": 2, "used": 6.0}},
                {"ts": start + 9000, "five_hour": {"resets_at": 1, "used": 55.0}, "seven_day": {"resets_at": 2, "used": 7.0}}]
        (qdir / "quota_history.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
        self.path = audit.resolve_session(self.pdir, None)
        self.rep = _cli._cc_analyze(self.pdir, self.path.stem, types.SimpleNamespace(watchdog_dir=qdir), None)[0]
        self.codes = {(f["code"], f["agent"].split(":")[-1][:8]) for f in self.rep["findings"]}

    def test_split_assistant_rows_count_once(self) -> None:
        coord = self.rep["coordinator"]
        self.assertEqual(coord["calls"], 7)
        self.assertEqual(coord["tok"]["cw1h"], 30_000 + 30_000 + 96_000)
        self.assertEqual(coord["ttl"], "1h")
        self.assertEqual(coord["efforts"], {"medium": 7})

    def test_dispatches_carry_preflight_attempts_and_link_to_agents(self) -> None:
        d1, d2 = self.rep["dispatches"]
        self.assertEqual((d1["subphase"], d1["attempt"], d1["agent"]), ("0b", "1/3", "aaaaaaaa11111111"))
        self.assertEqual((d2["subphase"], d2["attempt"], d2["agent"]), ("0b", "2/3", "bbbbbbbb22222222"))
        a1 = self.rep["agents"][0]
        self.assertEqual(a1["report_tag"], "escalation")
        self.assertEqual(a1["returned"], audit.parse_ts(ts(16)))

    def test_short_role_names_separators_and_denied_retries_keep_the_preflight(self) -> None:
        coord = Transcript("claude-haiku-5-5", "high")
        ok = "PREFLIGHT_OK claude role=worker model=? effort=? quota=QUOTA_OK attempt=1/3"
        agent = {"subagent_type": "arkhe-claude-worker", "description": "3b", "prompt": "brief"}
        coord.tool(ts(1), ts(1, 1), "Bash", {"command": "python3 scripts/claude_watchdog.py preflight --role worker "
                                             "--subphase m7a-p03b; echo done"}, ok)
        coord.tool(ts(2), ts(2, 1), "Agent", agent, "PreToolUse:Agent hook error: [W1_BRIEF_SIZE] 3,111 B", error=True)
        coord.tool(ts(3), ts(3, 1), "Agent", agent, "Async agent launched")
        coord.tool(ts(4), ts(4, 1), "Agent", agent, "Async agent launched")
        path = self.root / "short.jsonl"
        coord.write(path)
        got = [(d["subphase"], d["attempt"]) for d in _adapter.collect_session(path)["dispatches"]]
        self.assertEqual(got, [("m7a-p03b", "1/3"), ("m7a-p03b", "1/3"), (None, None)])

    def test_failure_modes_become_ranked_findings(self) -> None:
        expected = {
            ("TIMEOUT_KILL", "bbbbbbbb"), ("BASH_EDIT_BYPASS", "aaaaaaaa"), ("HOOK_DENIAL", "aaaaaaaa"),
            ("HARNESS_REFUSAL", "bbbbbbbb"), ("FAILED_ATTEMPT", "aaaaaaaa"), ("WORKER_FULL_SUITE", "aaaaaaaa"),
            ("REPORT_SIZE", "aaaaaaaa"), ("CACHE_MISS", "coordina"), ("NO_VERIFIER", "coordina"),
            ("GATE_FAIL", "coordina"), ("EFFORT_DRIFT", "coordina"), ("COORD_CONTRACT_READ", "coordina"),
            ("BRIEF_SIZE", "coordina"),
        }
        self.assertTrue(expected <= self.codes, expected - self.codes)
        self.assertNotIn(("FAILED_ATTEMPT", "bbbbbbbb"), self.codes)
        bypass = next(f for f in self.rep["findings"] if f["code"] == "BASH_EDIT_BYPASS")
        self.assertEqual(bypass["sev"], "P0")
        sevs = [_rules.SEV_ORDER[f["sev"]] for f in self.rep["findings"]]
        self.assertEqual(sevs, sorted(sevs))
        cold = next(f for f in self.rep["findings"] if f["code"] == "CACHE_MISS")
        self.assertEqual(cold["waste_wtok"], int(96_000 * (2.0 - 0.1)))

    def test_formatter_rewrites_are_not_bash_edit_bypass(self) -> None:
        tr = Transcript("claude-sonnet-5-5", "high")
        tr.tool(ts(1), ts(2), "Bash", {"command": "cargo fmt && cargo test --test m6 2>&1 | tail -3"},
                "ok [This command modified 1 file you've previously read: tests/m6.rs. Call Read before editing.]")
        a = audit.summarize_agent("w", audit.parse_transcript(tr.rows), role="implementation-worker",
                                  label="", agent_type="arkhe-claude-worker", start=None)
        self.assertEqual(a["bash"][0]["bash_edit"], [])

    def test_bash_edit_bypass_needs_a_guarded_file_or_a_command_that_names_a_guard(self) -> None:
        msg = "[This command modified 1 file you've previously read: {}. Call Read before editing.]"
        cases = [
            # (command, modified file, flagged)
            ("sed -i s/a/b/ src/stats.rs", "src/stats.rs", False),
            ("sed -i s/a/b/ tests/*.rs", "tests/golden_traces.rs", True),
            ("sed -i s/a/b/ docs/size_budgets.json", "/repo/docs/size_budgets.json", True),
            ("sed -i s/HOLDOUT_BANKS/X/ src/banks.rs", "src/banks.rs", True),
        ]
        for cmd, path, flagged in cases:
            with self.subTest(cmd=cmd):
                tr = Transcript("claude-sonnet-5-5", "high")
                tr.tool(ts(1), ts(2), "Bash", {"command": cmd}, msg.format(path))
                a = audit.summarize_agent("w", audit.parse_transcript(tr.rows), role="implementation-worker",
                                          label="", agent_type="arkhe-claude-worker", start=None)
                self.assertEqual(a["bash"][0]["bash_edit"], [path] if flagged else [])

    def test_alerts_come_from_hooks_not_from_read_documents(self) -> None:
        self.assertEqual(self.rep["coordinator"]["alerts"], {"W9_PRICE_STEP": 1})
        self.assertEqual(self.rep["agents"][0]["alerts"], {"W3_HOLDOUT": 1})

    def test_gate_fail_needs_a_verdict_line_not_a_quoted_mention(self) -> None:
        # Run 56fd7404: 9 of 12 hits were agents printing the harness document or a handoff through Bash.
        def codes(text: str) -> list[str]:
            return _adapter.FAIL_RE.findall(text)

        self.assertEqual(codes("fails. Stop on any `PREFLIGHT_FAIL`. `--brief` is required"), [])
        self.assertEqual(codes("   token it names must be authorized (`PREFLIGHT_FAIL claude auth`), and"), [])
        self.assertEqual(codes("Blocker: SIZE_BUDGET_FAIL docs/plan.md bytes=48826 limit=40960"), [])
        self.assertEqual(codes('    f"SIZE_BUDGET_FAIL {path} {metric}={value}"'), [])
        self.assertEqual(codes("main\nPREFLIGHT_FAIL claude clean:  M docs/x.md\n  SIZE_BUDGET_FAIL count=1"),
                         ["PREFLIGHT_FAIL", "SIZE_BUDGET_FAIL"])

    def test_quota_window_brackets_the_run(self) -> None:
        q = self.rep["quota"]
        self.assertEqual((q["five_hour"]["delta"], q["seven_day"]["delta"]), (7.0, 1.0))
        self.assertGreater(q["max_gap_secs"], 3600)

    def test_wall_clock_split(self) -> None:
        w = self.rep["wall"]
        self.assertAlmostEqual(w["span"], 97 * 60 + 13, delta=1)
        self.assertGreater(w["coord_idle_waiting_on_agents"], 90 * 60)
        self.assertAlmostEqual(w["idle_no_agent"], 125, delta=2)  # w1 end→w2 start, w2 end→merge

    def test_cli_list_render_json_and_timeline(self) -> None:
        for argv in (["--list"], ["--all"], [], ["--json"], ["--timeline", "bbbb"], ["--timeline", "coordinator"]):
            buf = io.StringIO()
            with self.subTest(argv=argv), redirect_stdout(buf):
                self.assertEqual(audit.main(["--projects-dir", str(self.pdir), "--watchdog-dir",
                                             str(self.root / "wd"), *argv]), 0)
            out = buf.getvalue()
            if argv == ["--list"]:
                self.assertIn("| 11111111-2222-3333-4444-555555555555 |", out)
                self.assertIn("| yes | 2 |", out)
            elif argv == ["--all"]:
                self.assertIn("| 11111111 |", out)
                self.assertIn("P0 TIMEOUT_KILL", out)
            elif argv == []:
                self.assertIn("**P0 TIMEOUT_KILL**", out)
                self.assertIn("5h used 48.0%→55.0% (+7 pts)", out)
            elif argv == ["--json"]:
                self.assertEqual(json.loads(out)["session"], self.path.stem)
            else:
                self.assertIn("Bash", out)

    def _ledger(self) -> tuple[dict, _ledger.Run]:
        sink: dict = {}
        rep = _report.analyze_session(self.path, qdir=self.root / "wd", sink=sink)
        return rep, _adapter.build_ledger(self.path, rep, sink, qdir=self.root / "wd")

    def test_ledger_totals_match_the_report(self) -> None:
        rep, run = self._ledger()
        self.assertEqual((run.harness, run.run_id, run.cache_model), ("claude", self.path.stem, "hard"))
        self.assertTrue({"cache_write_split", "hook_denials", "guarded_shell_writes"} <= _adapter.CAPABILITIES)
        self.assertEqual(len(run.agents), 1 + len(rep["agents"]))
        for a in [rep["coordinator"], *rep["agents"]]:
            calls = [c for c in run.calls if c.agent_id == a["key"]]
            self.assertEqual(len(calls), a["calls"])
            self.assertEqual(int(sum(_adapter.wtok({"in": c.in_, "cw": c.cw, "cw1h": c.cw1h, "cr": c.cr, "out": c.out},
                                                   "claude", c.model) for c in calls)), a["wtok"])
            self.assertEqual(len([e for e in run.tool_events if e.agent_id == a["key"] and e.tool == "Bash"]),
                             len(a["bash"]))
            self.assertEqual(len([s for s in run.signals if s.agent_id == a["key"] and s.type == "hook_denial"]),
                             len(a["hook_denials"]))
        self.assertEqual(sum(1 for m in run.messages if m.from_ == "coordinator"), len(rep["dispatches"]))
        self.assertEqual({q.pool for q in run.quota_samples}, {"five_hour", "seven_day"})
        self.assertTrue(any(e.writes_guarded for e in run.tool_events))

    def test_ledger_round_trips_and_cli_writes_it(self) -> None:
        _, run = self._ledger()
        path = _ledger.write_ledger(run, self.root / "rt.json.gz")
        self.assertEqual(_ledger.read_ledger(path), run)
        buf = io.StringIO()
        with redirect_stdout(buf):
            audit.main(["--projects-dir", str(self.pdir), "--watchdog-dir", str(self.root / "wd")])
        self.assertEqual(_ledger.read_ledger(_ledger.ledger_path("claude", self.path.stem)).run_id, self.path.stem)

    def test_unknown_session_fails_loudly(self) -> None:
        with self.assertRaises(SystemExit) as ctx:
            audit.resolve_session(self.pdir, "nope")
        self.assertIn("AUDIT_FAIL", str(ctx.exception))


if __name__ == "__main__":
    unittest.main()
