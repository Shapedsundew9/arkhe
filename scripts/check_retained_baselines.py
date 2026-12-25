#!/usr/bin/env python3
"""Mechanical gate for Arkhe golden traces and retained milestone baselines."""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import time
from typing import Any

from baseline_checks import *  # noqa: F403


def load_manifest(manifest_path: Path) -> dict[str, Any]:
    """Load and sanity-check the retained baselines manifest JSON."""
    if not manifest_path.is_file():
        raise ValidationError(f"Manifest file not found: {manifest_path}")
    manifest = parse_json_strict(manifest_path.read_text(encoding="utf-8"))
    if not isinstance(manifest, dict) or manifest.get("schema_version") != 1:
        raise ValidationError("Manifest must be a JSON object with schema_version == 1")
    if "golden_traces" not in manifest or "suites" not in manifest:
        raise ValidationError("Manifest must define 'golden_traces' and 'suites'")
    if "required_tail_metrics" not in manifest or not isinstance(
        manifest["required_tail_metrics"], dict
    ):
        raise ValidationError("Manifest must define 'required_tail_metrics' mapping")
    return manifest


def validate_cli_args(args: argparse.Namespace) -> None:
    """Enforce CLI invariants such as --require-clean forbidding --fast and --skip-golden."""
    if args.require_clean and args.fast:
        raise ValidationError("--require-clean forbids --fast (must run full 100-seed standard tier)")
    if args.require_clean and args.skip_golden:
        raise ValidationError("--require-clean forbids --skip-golden (must run golden_traces)")
    if getattr(args, "jobs", None) is not None and int(args.jobs) < 1:
        raise ValidationError(f"--jobs must be >= 1, got {args.jobs}")


def split_suites_by_tier(
    manifest: dict[str, Any], suite: str, tier: str
) -> tuple[list[str], dict[str, dict[str, Any]]]:
    """Split the selection into suites to run and suites without this tier.

    A suite without the tier is recorded as skipped, never passed; naming it is an error.
    """
    selected = list(manifest["suites"].keys()) if suite == "all" else [suite]
    skipped = {
        name: {"suite": name, "skipped": True, "passed": None, "reason": f"no {tier} tier"}
        for name in selected
        if tier not in manifest["suites"][name]["tiers"]
    }
    if suite != "all" and skipped:
        raise ValidationError(f"Suite {suite} has no {tier} tier")
    return [name for name in selected if name not in skipped], skipped


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Run and strictly validate Arkhe retained baseline gates."
    )
    parser.add_argument(
        "--manifest",
        type=Path,
        default=DEFAULT_MANIFEST,
        help=f"Path to retained baselines manifest (default: {DEFAULT_MANIFEST})",
    )
    parser.add_argument(
        "--binary",
        type=Path,
        default=DEFAULT_BINARY,
        help=f"Path to arkhe release binary (default: {DEFAULT_BINARY})",
    )
    parser.add_argument(
        "--suite",
        choices=("all", "m2a", "m2b", "m3", "m4a", "m4b", "m4c", "m5", "m6"),
        default="all",
        help="Suite(s) to run and validate (default: all)",
    )
    parser.add_argument(
        "--fast",
        action="store_true",
        help="Use fast tier (seeds 0..20) instead of standard tier (5 banks x 20 seeds)",
    )
    parser.add_argument(
        "--require-clean",
        action="store_true",
        help="Strict mode: forbid --fast and --skip-golden, and require live & binary clean provenance",
    )
    parser.add_argument(
        "--skip-golden",
        action="store_true",
        help="Skip golden_traces test execution (forbidden under --require-clean)",
    )
    parser.add_argument(
        "--rebuild",
        action="store_true",
        help="Run `cargo build --release --locked` before running golden_traces and baseline suites",
    )
    parser.add_argument(
        "--artifacts-dir",
        type=Path,
        default=None,
        help="Optional directory to save raw JSON stdout artifacts per suite",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write structured machine-readable verdict summary JSON",
    )
    parser.add_argument(
        "--jobs",
        "-j",
        type=int,
        default=None,
        help="Max concurrent retained suites to run in parallel (default: min(suites, cpu_count))",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in adversarial validation and CLI guard tests without invoking arkhe",
    )
    return parser


def _write_json_out(path: Path | None, payload: dict[str, Any]) -> None:
    if path is None:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    if args.self_test:
        from test_check_retained_baselines import run_self_test

        return run_self_test()

    tier = "fast" if args.fast else "standard"
    enforce_pooled_cp = tier == "standard"
    verdict: dict[str, Any] = {
        "passed": False,
        "tier": tier,
        "require_clean": bool(args.require_clean),
        "rebuild": bool(args.rebuild),
        "live_provenance": None,
        "golden_traces": None,
        "suites": {},
        "bindings_requiring_disposition": [],
        "errors": [],
    }

    try:
        validate_cli_args(args)
        manifest = load_manifest(args.manifest)
        selected_suites, skipped_suites = split_suites_by_tier(manifest, args.suite, tier)
        live_prov = collect_live_provenance(REPO_ROOT)
        verdict["live_provenance"] = live_prov
        if args.require_clean and live_prov.get("git_dirty") is not False:
            raise ValidationError(
                "Live worktree is dirty under --require-clean "
                f"(git_commit_sha={live_prov.get('git_commit_sha')}); commit or clean all changes first"
            )
    except Exception as exc:
        verdict["errors"].append(str(exc))
        _write_json_out(args.json_out, verdict)
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    if args.rebuild:
        rebuild_cmd = ["cargo", "build", "--release", "--locked"]
        print(f"[RUN] rebuild: {' '.join(rebuild_cmd)}")
        rebuild_proc = subprocess.run(rebuild_cmd, cwd=REPO_ROOT, capture_output=True, text=True)
        if rebuild_proc.returncode != 0:
            msg = (
                f"cargo build --release --locked failed with exit code {rebuild_proc.returncode}\n"
                f"stdout:\n{rebuild_proc.stdout}\nstderr:\n{rebuild_proc.stderr}"
            )
            verdict["errors"].append(msg)
            _write_json_out(args.json_out, verdict)
            print(f"ERROR: {msg}", file=sys.stderr)
            return 1
        print("[PASS] rebuild")

    golden_cfg = manifest["golden_traces"]
    golden_cmd = list(golden_cfg["command"])
    if args.skip_golden:
        verdict["golden_traces"] = {
            "skipped": True,
            "command": golden_cmd,
            "passed": None,
            "provenance": live_prov,
        }
        print("[SKIP] golden_traces (--skip-golden)")
    else:
        print(f"[RUN] golden_traces: {' '.join(golden_cmd)}")
        proc = subprocess.run(golden_cmd, cwd=REPO_ROOT, capture_output=True, text=True)
        golden_ok = proc.returncode == 0
        verdict["golden_traces"] = {
            "skipped": False,
            "command": golden_cmd,
            "passed": golden_ok,
            "returncode": proc.returncode,
            "provenance": live_prov,
        }
        if not golden_ok:
            msg = (
                f"golden_traces failed with exit code {proc.returncode}\n"
                f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
            )
            verdict["errors"].append(msg)
            _write_json_out(args.json_out, verdict)
            print(f"ERROR: {msg}", file=sys.stderr)
            return 1
        print("[PASS] golden_traces")

    if not args.binary.is_file():
        msg = f"Arkhe binary does not exist: {args.binary} (pass --rebuild or run 'cargo build --release --locked')"
        verdict["errors"].append(msg)
        _write_json_out(args.json_out, verdict)
        print(f"ERROR: {msg}", file=sys.stderr)
        return 1

    for suite_name, entry in skipped_suites.items():
        print(f"[SKIP] {suite_name} ({entry['reason']})")
    requirements = manifest.get("requirements", {})
    required_tail_metrics = manifest.get("required_tail_metrics")
    all_suites_ok = True

    if args.artifacts_dir is not None:
        args.artifacts_dir.mkdir(parents=True, exist_ok=True)

    max_workers = (
        int(args.jobs)
        if args.jobs is not None
        else min(len(selected_suites), max(1, os.cpu_count() or 1))
    )
    max_workers = max(1, min(max_workers, len(selected_suites)))

    wall_secs: dict[str, float] = {}

    def _run_one_suite(suite_name: str) -> tuple[str, bool, dict[str, Any], str | None, list[str]]:
        suite_cfg = manifest["suites"][suite_name]
        tier_cfg = suite_cfg["tiers"][tier]
        cmd = [str(args.binary), suite_cfg["subcommand"], *tier_cfg["args"]]
        logs: list[str] = [f"[RUN] {suite_name} ({tier}): {' '.join(cmd)}"]
        started = time.monotonic()
        proc = subprocess.run(cmd, cwd=REPO_ROOT, capture_output=True, text=True)
        wall_secs[suite_name] = round(time.monotonic() - started, 1)
        if proc.returncode != 0:
            msg = (
                f"{suite_name} failed with exit code {proc.returncode}: "
                f"{proc.stderr.strip() or proc.stdout.strip()}"
            )
            return (
                suite_name,
                False,
                {"suite": suite_name, "passed": False, "error": msg},
                msg,
                logs,
            )

        if args.artifacts_dir is not None:
            artifact_path = args.artifacts_dir / tier_cfg["artifact_name"]
            artifact_path.write_text(proc.stdout, encoding="utf-8")

        try:
            report = parse_json_strict(proc.stdout)
            suite_summary = validate_suite_report(
                suite_name=suite_name,
                report=report,
                expected_gates=list(suite_cfg["expected_gates"]),
                require_clean=bool(args.require_clean),
                requirements=requirements,
                enforce_pooled_cp=enforce_pooled_cp,
                expected_provenance=live_prov,
                required_tail_metrics=required_tail_metrics,
                require_overall_passed=bool(suite_cfg.get("require_overall_passed", False)),
                require_h6_decision=bool(suite_cfg.get("require_h6_decision", False)),
                locked=suite_cfg.get("locked"),
            )
            logs.append(f"[PASS] {suite_name} ({len(suite_summary['gates'])} gates validated)")
            totals_str = " ".join(
                f"{k}={v}" for k, v in suite_summary["binding_counter_totals"].items()
            )
            logs.append(f"[BINDINGS] {suite_name}: {totals_str}")
            return (suite_name, True, suite_summary, None, logs)
        except Exception as exc:
            msg = f"{suite_name} validation failed: {exc}"
            return (
                suite_name,
                False,
                {"suite": suite_name, "passed": False, "error": str(exc)},
                msg,
                logs,
            )

    if max_workers > 1:
        print(f"[PARALLEL] running {len(selected_suites)} retained suites with jobs={max_workers}")
        with ThreadPoolExecutor(max_workers=max_workers) as pool:
            results = list(pool.map(_run_one_suite, selected_suites))
    else:
        results = [_run_one_suite(name) for name in selected_suites]

    for suite_name, ok, summary, err_msg, logs in results:
        for line in logs:
            print(line)
        verdict["suites"][suite_name] = summary
        summary["wall_secs"] = wall_secs.get(suite_name)
        print(f"[TIME] {suite_name}: {wall_secs.get(suite_name)}s")
        if not ok:
            all_suites_ok = False
            if err_msg:
                verdict["errors"].append(err_msg)
                print(f"[FAIL] {suite_name}: {err_msg}", file=sys.stderr)

    verdict["suites"].update(skipped_suites)
    verdict["passed"] = all_suites_ok
    # Informational for the S4 closeout disposition check; never affects the run verdict.
    verdict["bindings_requiring_disposition"] = bindings_requiring_disposition(verdict["suites"])
    _write_json_out(args.json_out, verdict)
    return 0 if verdict["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
