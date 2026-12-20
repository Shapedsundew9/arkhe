"""Single swarm-audit CLI over every harness adapter (design §6.5).

Verbs are identical on each harness; harness-only extras (``--weekly-since``) live behind the same
entry point. Every report also writes the Run Ledger to ``$ARKHE_AUDIT_LEDGER_DIR``.
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import agent_roles  # noqa: E402
from swarm_audit import antigravity_report, claude_report, render  # noqa: E402
from swarm_audit.adapters import antigravity as ag  # noqa: E402
from swarm_audit.adapters import antigravity_ledger as ag_ledger  # noqa: E402
from swarm_audit.adapters import antigravity_quota as ag_quota  # noqa: E402
from swarm_audit.adapters import claude as cc  # noqa: E402
from swarm_audit.ledger import Run, write_ledger  # noqa: E402

HARNESSES = ("antigravity", "claude")


def _parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--harness", choices=("auto", *HARNESSES), default="auto")
    p.add_argument("--list", action="store_true", help="list runs, newest first")
    p.add_argument("--run", help="run id or unique prefix, or 'latest' (default: latest run with agents)")
    p.add_argument("--all", action="store_true", help="replay: one line of findings per run (zero model tokens)")
    p.add_argument("--since", help="with --all: only runs starting on or after this ISO date")
    p.add_argument("--timeline", metavar="AGENT", help="bounded step view of one agent, 'coordinator' or 'board'")
    p.add_argument("--json", action="store_true", help="print the full report as JSON")
    p.add_argument("--repo", type=Path, help="repository for the structural scan (Antigravity default: this repo)")
    p.add_argument("--catalog", action="store_true", help="print the finding catalog as Markdown")
    p.add_argument("--observe", action="store_true", help="append findings to the efficiency register")
    p.add_argument("--no-observe", action="store_true", help="with --calibrate: skip recording input observations")
    p.add_argument("--register", type=Path, default=None, help="efficiency register path (with --observe/--calibrate)")
    p.add_argument("--calibrate", action="store_true", help="aggregate retained ledgers and emit calibration proposals")
    p.add_argument("--hook-replay", action="store_true", help="Claude Code: replay ledger ToolEvents through hooks")
    p.add_argument("--backfill-ledgers", action="store_true", help="write ledgers for every retained run")
    p.add_argument("--weekly-since", help="Antigravity: cross-swarm calibrated quota budget since an ISO-8601 time")
    p.add_argument("--brain-dir", default=ag.DEFAULT_BRAIN_DIR, help="Antigravity brain root directory")
    p.add_argument("--projects-dir", type=Path, help="Claude Code transcript folder for the repository")
    p.add_argument("--repo-root", type=Path, default=agent_roles.REPO_ROOT,
                   help="repository whose Claude transcripts to read (default: this repository)")
    p.add_argument("--watchdog-dir", type=Path, default=None, help="claude_watchdog state dir")
    return p


def _since_epoch(raw: str | None) -> float | None:
    if not raw:
        return None
    dt = datetime.fromisoformat(raw.replace("Z", "+00:00"))
    return (dt if dt.tzinfo else dt.replace(tzinfo=timezone.utc)).timestamp()


def _ag_matches(brain: Path, run: str | None) -> list[str]:
    ids = [s["swarm_id"] for s in ag.list_swarms(brain)]
    if run in (None, "latest"):
        return ids[:1]
    return [i for i in ids if i.startswith(run)]


def _cc_matches(pdir: Path, run: str | None) -> list[str]:
    if run in (None, "latest"):
        runs = [s["id"] for s in cc.list_sessions(pdir) if s["agents"]]
        return runs[:1]
    return [p.stem for p in pdir.glob(f"{run}*.jsonl")]


def resolve_harness(args: argparse.Namespace, pdir: Path) -> list[str]:
    """Harnesses to act on. ``auto`` needs a directory to exist and, for a run id, exactly one match."""
    if args.harness != "auto":
        return [args.harness]
    brain = Path(args.brain_dir)
    have = [h for h, ok in (("antigravity", brain.is_dir()), ("claude", pdir.is_dir())) if ok]
    if not have:
        raise SystemExit(f"AUDIT_FAIL no Antigravity brain at {brain} and no Claude Code transcripts at {pdir}")
    if args.backfill_ledgers:
        return have
    if args.run and args.run != "latest":
        hits = [h for h in have if (_ag_matches(brain, args.run) if h == "antigravity" else _cc_matches(pdir, args.run))]
        if len(hits) != 1:
            raise SystemExit(f"AUDIT_FAIL run {args.run!r} found on {len(hits)} harnesses ({', '.join(hits) or 'none'}); "
                             "pass --harness")
        return hits
    if len(have) != 1:
        raise SystemExit("AUDIT_FAIL both harnesses are present; pass --harness antigravity|claude")
    return have


def _save(run: Run) -> None:
    write_ledger(run)


def _observe(rep: dict[str, Any], args: argparse.Namespace) -> None:
    if not args.observe:
        return
    import efficiency_register

    res = efficiency_register.observe_report(rep, register_path=args.register)
    reopen = f" reopened={','.join(res['reopened'])}" if res["reopened"] else ""
    stream = sys.stderr if args.json else sys.stdout
    print(f"OBSERVE created={res['created']} added={res['added']} skipped={res['skipped']}{reopen} total={res['total']}",
          file=stream)


# ------------------------------------------------------------------ Claude Code


def _cc_analyze(pdir: Path, run_id: str, args: argparse.Namespace, repo: Path | None) -> tuple[dict[str, Any], Run, Path]:
    path = pdir / f"{run_id}.jsonl"
    sink: dict[str, Any] = {}
    qdir = args.watchdog_dir or cc.watchdog_dir()
    rep = claude_report.analyze_session(path, qdir=qdir, repo=repo, sink=sink)
    run = cc.build_ledger(path, rep, sink, qdir=qdir)
    return render.apply_rules(rep, run, cc.CAPABILITIES), run, path


def _ag_analyze(brain: Path, swarm_id: str, repo: Path) -> tuple[dict[str, Any], Run]:
    rep = ag.analyze_swarm(brain, swarm_id, repo_dir=repo)
    run = ag_ledger.build_ledger(brain, swarm_id)
    return render.apply_rules(rep, run, ag.CAPABILITIES), run


def run_claude(args: argparse.Namespace, pdir: Path) -> int:
    if not pdir.is_dir():
        print(f"AUDIT_FAIL no Claude Code transcripts at {pdir}", file=sys.stderr)
        return 1
    if args.list:
        print("| Session | Last | First | Coordinator | arkhe agents | other agents | MB |")
        print("| :--- | :--- | :--- | :--- | ---: | ---: | ---: |")
        for s in cc.list_sessions(pdir):
            day = datetime.fromtimestamp(s["last"], tz=timezone.utc).strftime("%Y-%m-%d %H:%M") if s["last"] else "?"
            first = datetime.fromtimestamp(s["first"], tz=timezone.utc).strftime("%Y-%m-%d %H:%M") if s["first"] else "?"
            print(f"| {s['id']} | {day} | {first} | {'yes' if s['coordinator'] else ''} | {s['agents']} | "
                  f"{s['other_agents']} | {s['bytes'] / 1e6:.1f} |")
        return 0
    if args.all or args.backfill_ledgers:
        since = _since_epoch(args.since)
        if args.all:
            print("| Session | Start | Agents | Findings by code |")
            print("| :--- | :--- | ---: | :--- |")
        written = 0
        for s in cc.list_sessions(pdir):
            if not s["agents"] or (since and (s["first"] or 0) < since):
                continue
            rep, run, _ = _cc_analyze(pdir, s["id"], args, None)
            _save(run)
            _observe(rep, args)
            written += 1
            if args.all:
                codes = Counter(f"{f['sev']} {f['code']}" for f in rep["findings"])
                print(f"| {s['id'][:8]} | {cc.hms(rep['start'])} | {len(rep['agents'])} | "
                      + ", ".join(f"{c} x{n}" if n > 1 else c for c, n in sorted(codes.items())) + " |")
        if args.backfill_ledgers:
            print(f"BACKFILL claude: {written} ledger(s) written")
        return 0
    ids = _cc_matches(pdir, args.run)
    if len(ids) != 1:
        raise SystemExit(f"AUDIT_FAIL session {args.run!r} matched {len(ids)} transcripts in {pdir}"
                         if args.run not in (None, "latest")
                         else f"AUDIT_FAIL no session with arkhe-claude-* subagents in {pdir}")
    rep, run, path = _cc_analyze(pdir, ids[0], args, args.repo)
    if args.timeline:
        sys.stdout.write(claude_report.render_timeline(rep, args.timeline, path))
    elif args.json:
        print(json.dumps(rep, indent=1, default=str))
    else:
        sys.stdout.write(claude_report.render(rep))
    _save(run)
    if not args.timeline:
        _observe(rep, args)
    return 0


# ------------------------------------------------------------------ Antigravity


def run_antigravity(args: argparse.Namespace) -> int:
    brain = Path(args.brain_dir)
    repo = args.repo or Path(ag.DEFAULT_REPO_DIR)
    if args.weekly_since:
        wk = ag_quota.compute_weekly_budget(brain, args.weekly_since, repo_dir=repo)
        print(json.dumps(wk, indent=2, sort_keys=True) if args.json else ag_quota.render_weekly_markdown(wk))
        return 0
    swarms = ag.list_swarms(brain)
    if args.list:
        if not swarms:
            print("No swarm sessions found.")
            return 0
        print(f"{'SWARM_ID':36s} | {'POSTS':>5s} | {'MEM':>3s} | {'START':20s} | TITLE")
        for s in swarms[:15]:
            print(f"{s['swarm_id']:36s} | {s['board_posts']:5d} | {s['members']:3d} | {str(s['start'])[:20]:20s} | {s['title']}")
        return 0
    if args.all or args.backfill_ledgers:
        since = _since_epoch(args.since)
        if args.all:
            print("| Swarm | Start | Agents | Findings by code |")
            print("| :--- | :--- | ---: | :--- |")
        written = 0
        for s in swarms:
            if since and (ag.parse_iso(str(s["start"])) or datetime.min.replace(tzinfo=timezone.utc)).timestamp() < since:
                continue
            rep, run = _ag_analyze(brain, s["swarm_id"], repo)
            _save(run)
            _observe(rep, args)
            written += 1
            if args.all:
                codes = Counter(f"{f['sev']} {f['code']}" for f in rep["findings"])
                print(f"| {s['swarm_id'][:8]} | {str(s['start'])[:19]} | {len(rep['agents'])} | "
                      + ", ".join(f"{c} x{n}" if n > 1 else c for c, n in sorted(codes.items())) + " |")
        if args.backfill_ledgers:
            print(f"BACKFILL antigravity: {written} ledger(s) written")
        return 0
    ids = _ag_matches(brain, args.run)
    if len(ids) != 1:
        print("ERROR: no swarm sessions found." if not swarms else
              f"ERROR: run {args.run!r} matched {len(ids)} swarms.", file=sys.stderr)
        return 2
    swarm_id = ids[0]
    if args.timeline:
        sys.stdout.write(antigravity_report.render_timeline(brain, swarm_id, args.timeline))
        _save(ag_ledger.build_ledger(brain, swarm_id))
    else:
        report, run = _ag_analyze(brain, swarm_id, repo)
        print(json.dumps(report, indent=2, sort_keys=True) if args.json else antigravity_report.render_markdown(report))
        _save(run)
        _observe(report, args)
    return 0


def run_calibrate(args: argparse.Namespace) -> int:
    from swarm_audit import calibrate

    harnesses = list(HARNESSES) if args.harness == "auto" else [args.harness]
    runs = calibrate.load_ledgers_for_calibration(harnesses, _since_epoch(args.since))
    cal = calibrate.calibrate_runs(runs)
    if args.json:
        print(json.dumps(cal, indent=2, default=str))
    else:
        sys.stdout.write(calibrate.render_markdown(cal))
    if not args.no_observe and cal["cells"]:
        import efficiency_register

        packet = calibrate.calibration_observations(cal)
        res = efficiency_register.observe_report(packet, register_path=args.register)
        reopen = f" reopened={','.join(res['reopened'])}" if res["reopened"] else ""
        stream = sys.stderr if args.json else sys.stdout
        print(f"OBSERVE created={res['created']} added={res['added']} skipped={res['skipped']}{reopen} total={res['total']}",
              file=stream)
    return 0


def run_hook_replay(args: argparse.Namespace) -> int:
    from swarm_audit import hook_replay

    prefix = None if args.run in (None, "latest") else args.run
    doc = hook_replay.replay_all(run_id_prefix=prefix, repo=args.repo)
    if args.json:
        print(json.dumps(doc, indent=2, default=str))
    else:
        sys.stdout.write(hook_replay.render_markdown(doc))
    return 0


def main(argv: list[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    if args.catalog:
        sys.stdout.write(render.catalog_markdown())
        return 0
    if args.calibrate:
        return run_calibrate(args)
    if args.hook_replay:
        return run_hook_replay(args)
    pdir = args.projects_dir or cc.projects_dir(args.repo_root)
    status = 0
    for harness in resolve_harness(args, pdir):
        status = run_claude(args, pdir) if harness == "claude" else run_antigravity(args)
        if status:
            break
    return status
