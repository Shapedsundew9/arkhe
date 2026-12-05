#!/usr/bin/env python3
"""Check repository file-size and evidence budgets."""

from __future__ import annotations

import argparse
import fnmatch
import json
import subprocess
import sys
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
CONFIG_PATH = ROOT / "docs" / "size_budgets.json"
DEFAULT_CONFIG: dict[str, Any] = {
    "rules": [
        {
            "pattern": "src/**/*.rs",
            "max_lines": 1400,
            "hint": "split into 500-1,400L submodules or move inline #[cfg(test)] to sibling tests.rs (pre_m5 section 1.2)",
        },
        {
            "pattern": "tests/**/*.rs",
            "max_lines": 1400,
            "hint": "split into cohesive test modules",
        },
        {
            "pattern": "scripts/**/*.py",
            "max_lines": 1400,
            "hint": "split into cohesive modules",
        },
        {
            "pattern": ".agents/**/*.py",
            "max_lines": 1400,
            "hint": "split into cohesive modules",
        },
        {
            "pattern": "docs/**/*.md",
            "max_bytes": 40960,
            "hint": "move cold history to docs/archive/ and link",
        },
        {
            "pattern": ".agents/skills/**/SKILL.md",
            "max_bytes": 24576,
            "hint": "trim or move cold operational detail to linked documentation",
        },
    ],
    "exempt": ["docs/archive/**"],
    "slack_pct": 2,
    "evidence_json_allow": [
        r"(?:^|/)verdict\.json$",
        r"(?:^|/)verify_[^/]*_holdout[^/]*\.json$",
        r"(?:^|/)retained_baselines_closeout[^/]*\.json$",
        r"(?:^|/)retained_baselines_pre_m[^/]*_refactor\.json$",
        r"(?:^|/)reusable_axiom_[^/]*_witness\.json$",
    ],
    "grandfathered": {},
}


class BudgetError(Exception):
    """Raised when budget configuration or git input is invalid."""


def _git(root: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    try:
        result = subprocess.run(
            ["git", "-C", str(root), *args],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as exc:
        raise BudgetError(f"cannot run git: {exc}") from exc
    if check and result.returncode:
        detail = result.stderr.strip() or result.stdout.strip()
        raise BudgetError(f"git {' '.join(args)} failed: {detail}")
    return result


def _git_bytes(root: Path, *args: str) -> subprocess.CompletedProcess[bytes]:
    try:
        return subprocess.run(
            ["git", "-C", str(root), *args],
            capture_output=True,
            check=False,
        )
    except OSError as exc:
        raise BudgetError(f"cannot run git: {exc}") from exc


def _load_config(path: Path) -> dict[str, Any]:
    if not path.exists():
        return json.loads(json.dumps(DEFAULT_CONFIG))
    try:
        config = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise BudgetError(f"invalid config {path}: {exc}") from exc
    if not isinstance(config, dict) or not isinstance(config.get("rules"), list):
        raise BudgetError(f"invalid config {path}: expected an object with a rules array")
    config.setdefault("exempt", [])
    config.setdefault("slack_pct", 2)
    config.setdefault("evidence_json_allow", [])
    config.setdefault("grandfathered", {})
    if not isinstance(config["exempt"], list) or not all(isinstance(item, str) for item in config["exempt"]):
        raise BudgetError(f"invalid config {path}: exempt must be an array of path patterns")
    if not isinstance(config["evidence_json_allow"], list) or not all(
        isinstance(item, str) for item in config["evidence_json_allow"]
    ):
        raise BudgetError(f"invalid config {path}: evidence_json_allow must be an array of regex strings")
    if not isinstance(config["grandfathered"], dict):
        raise BudgetError(f"invalid config {path}: grandfathered must be an object")
    try:
        slack = float(config["slack_pct"])
    except (TypeError, ValueError) as exc:
        raise BudgetError(f"invalid config {path}: slack_pct must be non-negative") from exc
    if slack < 0:
        raise BudgetError(f"invalid config {path}: slack_pct must be non-negative")
    for index, rule in enumerate(config["rules"]):
        if not isinstance(rule, dict) or not isinstance(rule.get("pattern"), str):
            raise BudgetError(f"invalid config {path}: rules[{index}] requires a string pattern")
        metrics = [key for key in ("max_lines", "max_bytes") if key in rule]
        if len(metrics) != 1 or not isinstance(rule[metrics[0]], int) or rule[metrics[0]] <= 0:
            raise BudgetError(
                f"invalid config {path}: rules[{index}] needs one positive integer max_lines or max_bytes"
            )
    return config


def _matches(path: str, pattern: str) -> bool:
    flat_pattern = pattern.replace("**/", "")
    return (
        fnmatch.fnmatchcase(path, pattern)
        or fnmatch.fnmatchcase(path, flat_pattern)
        or Path(path).match(pattern)
    )


def _rule_for(path: str, config: dict[str, Any]) -> dict[str, Any] | None:
    if any(_matches(path, item) for item in config["exempt"]):
        return None
    for rule in config["rules"]:
        if _matches(path, str(rule["pattern"])):
            return rule
    return None


def _list_files(root: Path) -> list[str]:
    output = _git(root, "ls-files", "-co", "--exclude-standard").stdout
    return sorted(path for path in set(output.splitlines()) if (root / path).exists())


def _changed_files(root: Path, mode: str, revision_range: str | None) -> list[str]:
    if mode == "staged":
        args = ["diff", "--cached", "--name-only", "--diff-filter=ACMR"]
    else:
        assert revision_range is not None
        args = ["diff", "--name-only", "--diff-filter=ACMR", revision_range]
    return sorted(set(_git(root, *args).stdout.splitlines()))


def _file_bytes(
    root: Path,
    path: str,
    *,
    staged: bool = False,
    revision: str | None = None,
) -> bytes | None:
    if staged:
        result = _git_bytes(root, "show", f":{path}")
        if result.returncode:
            return None
        return result.stdout
    if revision:
        result = _git_bytes(root, "show", f"{revision}:{path}")
        if result.returncode:
            return None
        return result.stdout
    try:
        return (root / path).read_bytes()
    except OSError:
        return None


def _measure(content: bytes) -> tuple[int, int]:
    return len(content.splitlines()), len(content)


def _within_limit(value: int, limit: int) -> bool:
    return value <= limit


def _allowed_evidence(path: str, config: dict[str, Any]) -> bool:
    import re

    return any(re.search(pattern, path) is not None for pattern in config["evidence_json_allow"])


def check(
    root: Path,
    config: dict[str, Any],
    paths: list[str],
    *,
    staged: bool = False,
    revision: str | None = None,
) -> list[str]:
    failures: list[str] = []
    slack = float(config["slack_pct"]) / 100
    for path in paths:
        if path.startswith("docs/evidence/") and not path.endswith(".md") and not _allowed_evidence(path, config):
            failures.append(
                f"SIZE_BUDGET_FAIL {path} evidence_json=not_allowlisted hint=keep intermediate JSON in /tmp/ (pre_m5 §2.3)"
            )
        rule = _rule_for(path, config)
        if rule is None:
            continue
        content = _file_bytes(root, path, staged=staged, revision=revision)
        if content is None:
            continue
        lines, size_bytes = _measure(content)
        metric = "lines" if "max_lines" in rule else "bytes"
        value = lines if metric == "lines" else size_bytes
        limit = int(rule[f"max_{metric}"])
        baseline = config["grandfathered"].get(path, {})
        recorded = baseline.get(metric) if isinstance(baseline, dict) else None
        allowed = limit
        if isinstance(recorded, int) and not isinstance(recorded, bool) and recorded > limit:
            allowed = int(recorded * (1 + slack))
        if not _within_limit(value, allowed):
            hint = rule.get("hint", "reduce file size")
            failures.append(
                f"SIZE_BUDGET_FAIL {path} {metric}={value} limit={allowed} (+{value - allowed}) hint={hint}"
            )
    return failures


def _atomic_write(path: Path, data: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    temporary.replace(path)


def initialize_baseline(root: Path, config_path: Path, config: dict[str, Any]) -> None:
    entries: dict[str, dict[str, int]] = {}
    for path in _list_files(root):
        rule = _rule_for(path, config)
        content = _file_bytes(root, path)
        if rule is None or content is None:
            continue
        lines, size_bytes = _measure(content)
        metric = "lines" if "max_lines" in rule else "bytes"
        value = lines if metric == "lines" else size_bytes
        if value > int(rule[f"max_{metric}"]):
            entries[path] = {metric: value}
    config["grandfathered"] = entries
    _atomic_write(config_path, config)


def tighten_baseline(root: Path, config_path: Path, config: dict[str, Any]) -> None:
    updated: dict[str, dict[str, int]] = {}
    for path, values in config["grandfathered"].items():
        rule = _rule_for(path, config)
        if rule is None:
            continue
        content = _file_bytes(root, path)
        if content is None:
            continue
        lines, size_bytes = _measure(content)
        metric = "lines" if "max_lines" in rule else "bytes"
        value = lines if metric == "lines" else size_bytes
        limit = int(rule[f"max_{metric}"])
        recorded = values.get(metric) if isinstance(values, dict) else None
        if not isinstance(recorded, int) or isinstance(recorded, bool):
            continue
        lowered = min(recorded, value)
        if lowered > limit:
            updated[path] = {metric: lowered}
    config["grandfathered"] = updated
    _atomic_write(config_path, config)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--staged", action="store_true", help="check the git index")
    mode.add_argument("--range", dest="revision_range", help="check changed files in A..B at B")
    mode.add_argument("--all", action="store_true", help="check tracked and untracked files")
    mode.add_argument("--init-baseline", action="store_true", help="create grandfathered size entries")
    mode.add_argument("--tighten", action="store_true", help="lower or remove existing grandfathered entries")
    parser.add_argument("--json", action="store_true", help="emit a JSON result")
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    parser.add_argument("--config", type=Path, help=argparse.SUPPRESS)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    root = args.root.resolve()
    config_path = (args.config or root / "docs" / "size_budgets.json").resolve()
    try:
        config = _load_config(config_path)
        if args.init_baseline:
            initialize_baseline(root, config_path, config)
            print("SIZE_BUDGET_BASELINE_OK")
            return 0
        if args.tighten:
            tighten_baseline(root, config_path, config)
            print("SIZE_BUDGET_TIGHTEN_OK")
            return 0
        revision = None
        if args.staged:
            paths = _changed_files(root, "staged", None)
            staged = True
        elif args.revision_range:
            if ".." not in args.revision_range:
                raise BudgetError("--range must be an A..B revision range")
            paths = _changed_files(root, "range", args.revision_range)
            revision = args.revision_range.rsplit("..", 1)[1]
            staged = False
        else:
            paths = _list_files(root)
            staged = False
        failures = check(root, config, paths, staged=staged, revision=revision)
    except (BudgetError, OSError, ValueError, TypeError) as exc:
        message = f"SIZE_BUDGET_CONFIG_FAIL {exc} hint=check docs/size_budgets.json and command arguments"
        print(message, file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps({"passed": not failures, "failures": failures}, indent=2))
    else:
        for failure in failures:
            print(failure)
        print("SIZE_BUDGET_FAIL count=" + str(len(failures)) if failures else "SIZE_BUDGET_OK")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
