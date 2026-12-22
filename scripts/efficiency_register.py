#!/usr/bin/env python3
"""Efficiency register CLI (design §7).

Durable store of audit observations and stewardship decisions across runs and harnesses. Entries
are edited only through this CLI (`observe`, `list`, `decide`, `check`), never by hand.
"""

from __future__ import annotations

import argparse
import importlib
import json
import os
import pkgutil
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from swarm_audit import rules  # noqa: E402
from swarm_audit.common import dur  # noqa: E402

SCHEMA_VERSION = 1
REPO_DIR = SCRIPTS_DIR.parent
DEFAULT_REGISTER_PATH = SCRIPTS_DIR.parent / "docs" / "instructions" / "efficiency_register.json"
MAX_OBSERVATIONS = 5
MAX_RATIONALE_CHARS = 300
ID_RE = re.compile(r"^ER-(\d{4,})$")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")

VALID_KINDS = ("integrity", "adherence", "input", "assumption", "unpriced", "tooling")
VALID_STATUSES = ("open", "accepted", "rejected", "deferred", "mechanized", "superseded")
VALID_ACTORS = ("user", "steward")
SEV_ORDER = {"P0": 0, "P1": 1, "P2": 2}
REOPEN_IF_REQUIRED = ("rejected", "deferred")
MIN_CALIBRATION_RUNS = 3

_CAP_CACHE: dict[str, set[str]] | None = None


def adapter_capabilities() -> dict[str, set[str]]:
    """Discover each harness adapter's ``CAPABILITIES`` without hard-coding harness names."""
    global _CAP_CACHE
    if _CAP_CACHE is not None:
        return {h: set(c) for h, c in _CAP_CACHE.items()}
    from swarm_audit import adapters

    caps: dict[str, set[str]] = {}
    for info in pkgutil.iter_modules(adapters.__path__):
        if info.name.startswith("_") or info.name.endswith(("_ledger", "_quota")):
            continue
        mod = importlib.import_module(f"swarm_audit.adapters.{info.name}")
        if hasattr(mod, "HARNESS") and hasattr(mod, "CAPABILITIES"):
            caps[str(mod.HARNESS)] = set(mod.CAPABILITIES)
    _CAP_CACHE = dict(sorted(caps.items()))
    return {h: set(c) for h, c in _CAP_CACHE.items()}


def derive_measurable_on(code: str, catalog: dict[str, dict[str, Any]] | None = None,
                         caps: dict[str, set[str]] | None = None,
                         fallback: list[str] | None = None) -> list[str]:
    """Compare a catalog code's ``requires`` against every adapter's ``CAPABILITIES``."""
    cat = catalog if catalog is not None else rules.load_catalog()
    ad_caps = caps if caps is not None else adapter_capabilities()
    if code in cat:
        req = set(cat[code].get("requires") or ())
        return sorted(h for h, have in ad_caps.items() if req.issubset(have))
    if fallback is not None:
        return sorted(h for h in set(fallback) if h in ad_caps)
    return []


def default_kind_for(code: str, catalog: dict[str, dict[str, Any]] | None = None) -> str:
    cat = catalog if catalog is not None else rules.load_catalog()
    spec = cat.get(code)
    if spec and spec.get("severity_rule") == "integrity":
        return "integrity"
    return "adherence"


def load_register(path: Path | None = None) -> dict[str, Any]:
    target = path or DEFAULT_REGISTER_PATH
    if not target.exists():
        return {"schema": SCHEMA_VERSION, "entries": []}
    return json.loads(target.read_text(encoding="utf-8"))


def save_register(doc: dict[str, Any], path: Path | None = None) -> Path:
    target = path or DEFAULT_REGISTER_PATH
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(target.name + ".tmp")
    tmp.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp, target)
    return target


def _next_id(entries: list[dict[str, Any]]) -> str:
    max_num = 0
    for e in entries:
        m = ID_RE.match(str(e.get("id") or ""))
        if m:
            max_num = max(max_num, int(m.group(1)))
    return f"ER-{max_num + 1:04d}"


def _entry_key(code: str, role: str | None) -> tuple[str, str | None]:
    return (code, role if role else None)


def _iso_date(raw: Any) -> str:
    if isinstance(raw, (int, float)):
        return datetime.fromtimestamp(float(raw), tz=timezone.utc).strftime("%Y-%m-%d")
    if isinstance(raw, str) and raw.strip():
        s = raw.strip()
        if DATE_RE.match(s[:10]):
            return s[:10]
        try:
            dt = datetime.fromisoformat(s.replace("Z", "+00:00"))
            return (dt if dt.tzinfo else dt.replace(tzinfo=timezone.utc)).strftime("%Y-%m-%d")
        except ValueError:
            pass
    return datetime.now(timezone.utc).strftime("%Y-%m-%d")


def _iso_time(raw: Any) -> str | None:
    """UTC ISO timestamp for an epoch or ISO datetime; ``None`` when ``raw`` carries no time of day."""
    if isinstance(raw, (int, float)):
        return datetime.fromtimestamp(float(raw), tz=timezone.utc).isoformat()
    if isinstance(raw, str) and "T" in raw:
        try:
            dt = datetime.fromisoformat(raw.strip().replace("Z", "+00:00"))
        except ValueError:
            return None
        return (dt if dt.tzinfo else dt.replace(tzinfo=timezone.utc)).astimezone(timezone.utc).isoformat()
    return None


def _now() -> str:
    return datetime.now(timezone.utc).isoformat()


def _extract_report_meta(report: dict[str, Any]) -> tuple[str, str, str, str | None, str | None]:
    """Return ``(run_key, harness, date, analyzer_version, registry_hash)`` from a report or packet."""
    header = report.get("header") or {}
    harness = str(report.get("harness") or header.get("harness") or "unknown")
    raw_run = str(report.get("run") or report.get("run_id") or header.get("run_id")
                  or report.get("session") or report.get("swarm_id") or "unknown")
    run_key = raw_run if ":" in raw_run else f"{harness}:{raw_run}"
    raw_date = report.get("date") or report.get("start")
    if raw_date is None:
        wc = report.get("wall_clock") or {}
        raw_date = wc.get("start")
    if raw_date is None:
        for f in report.get("findings") or report.get("observations") or []:
            ts = (f.get("evidence") or {}).get("ts") if isinstance(f.get("evidence"), dict) else None
            if ts is not None:
                raw_date = ts
                break
    date = _iso_date(raw_date)
    analyzer_version = str(header["analyzer_version"]) if header.get("analyzer_version") is not None else (
        str(report["analyzer_version"]) if report.get("analyzer_version") is not None else None)
    registry_hash = str(header["registry_hash"]) if header.get("registry_hash") is not None else (
        str(report["registry_hash"]) if report.get("registry_hash") is not None else None)
    return run_key, harness, date, analyzer_version, registry_hash


def _aggregate_observations(report: dict[str, Any]) -> list[dict[str, Any]]:
    """Normalize findings/observations into at most one observation per ``(run, code, role)``."""
    cat = rules.load_catalog()
    caps = adapter_capabilities()
    default_run, default_harness, default_date, default_av, default_rh = _extract_report_meta(report)
    default_start = report.get("start")
    if default_start is None:
        default_start = (report.get("wall_clock") or {}).get("start")
    raw_items = report.get("observations")
    if raw_items is None:
        raw_items = report.get("findings") or []

    grouped: dict[tuple[str, str, str | None], dict[str, Any]] = {}
    for item in raw_items:
        code = str(item.get("code") or "").strip()
        if not code:
            raise ValueError("observation missing non-empty 'code'")
        role = item.get("role") or None
        harness = str(item.get("harness") or default_harness)
        raw_run = item.get("run")
        run_key = (str(raw_run) if ":" in str(raw_run) else f"{harness}:{raw_run}") if raw_run else default_run
        date = _iso_date(item.get("date")) if item.get("date") is not None else (
            _iso_date((item.get("evidence") or {}).get("ts"))
            if isinstance(item.get("evidence"), dict) and (item.get("evidence") or {}).get("ts") is not None
            else default_date
        )
        kind = str(item.get("kind") or default_kind_for(code, cat))
        if kind not in VALID_KINDS:
            raise ValueError(f"invalid observation kind {kind!r} for {code!r} (expected one of {VALID_KINDS})")
        sev = str(item.get("sev") or "P2")
        waste_wtok = int(item.get("waste_wtok") or 0)
        waste_secs = int(item.get("waste_secs") or 0)
        ev = item.get("evidence")
        ev_ref = str(ev.get("ref") or "") if isinstance(ev, dict) else str(item.get("evidence_ref") or "")
        measurable = derive_measurable_on(
            code, cat, caps,
            fallback=list(item["measurable_on"]) if item.get("measurable_on") is not None else None,
        )

        gkey = (run_key, code, role)
        if gkey not in grouped:
            obs: dict[str, Any] = {
                "run": run_key,
                "harness": harness,
                "date": date,
                "sev": sev,
                "waste_wtok": waste_wtok,
                "waste_secs": waste_secs,
                "hits": int(item.get("hits") or 1),
            }
            # The report's start time describes only the report's own run.
            started = _iso_time(item.get("started") or (default_start if run_key == default_run else None))
            if started:
                obs["started"] = started
            if ev_ref:
                obs["evidence_ref"] = ev_ref[:200]
            if item.get("analyzer_version") or default_av:
                obs["analyzer_version"] = str(item.get("analyzer_version") or default_av)
            if item.get("registry_hash") or default_rh:
                obs["registry_hash"] = str(item.get("registry_hash") or default_rh)
            if item.get("candidate_remedy"):
                obs["candidate_remedy"] = str(item["candidate_remedy"])[:MAX_RATIONALE_CHARS]
            if item.get("runs") is not None:
                obs["runs"] = int(item["runs"])
            if item.get("cell") is not None:
                obs["cell"] = item["cell"]
            if item.get("text"):
                obs["text"] = str(item["text"])[:200]
            grouped[gkey] = {"code": code, "role": role, "kind": kind, "measurable_on": measurable, "obs": obs}
        else:
            existing = grouped[gkey]["obs"]
            if SEV_ORDER.get(sev, 9) < SEV_ORDER.get(existing["sev"], 9):
                existing["sev"] = sev
            existing["waste_wtok"] += waste_wtok
            existing["waste_secs"] += waste_secs
            existing["hits"] += int(item.get("hits") or 1)
            if date < existing["date"]:
                existing["date"] = date
            if item.get("runs") is not None:
                existing["runs"] = max(int(existing.get("runs") or 0), int(item["runs"]))
    return list(grouped.values())


def _commit_epoch(commit: str, repo: Path) -> int | None:
    """Committer time of ``commit`` in ``repo``, or ``None`` when git cannot resolve it."""
    res = subprocess.run(
        ["git", "-C", str(repo), "log", "-1", "--format=%ct", "--end-of-options", f"{commit}^{{commit}}"],
        capture_output=True, text=True, check=False,
    )
    return int(res.stdout.strip()) if res.returncode == 0 else None


def _should_reopen(entry: dict[str, Any], obs: dict[str, Any], repo: Path) -> bool:
    """A landed entry reopens on a run that started after its newest commit; by day when that is unknowable."""
    dec = entry.get("decision")
    if not isinstance(dec, dict) or not dec.get("date"):
        return False
    status = entry.get("status")
    commits = dec.get("commits") or []
    is_landed = status == "mechanized" or (status == "accepted" and len(commits) > 0)
    if not is_landed:
        return False
    started = obs.get("started")
    if started and commits:
        times = [t for t in (_commit_epoch(str(c), repo) for c in commits) if t is not None]
        if len(times) == len(commits):
            return datetime.fromisoformat(started).timestamp() > max(times)
    return obs["date"] > str(dec["date"])


def _decided_after(entry: dict[str, Any], observed_at: str | None) -> bool:
    """Whether the decision is newer than the observation. A row with no ``observed_at`` predates any ``decided_at``."""
    decided_at = (entry.get("decision") or {}).get("decided_at")
    if not decided_at:
        return False
    return not observed_at or datetime.fromisoformat(decided_at) > datetime.fromisoformat(observed_at)


def _reopen(entry: dict[str, Any], run: str) -> None:
    entry["status"] = "open"
    entry["loop_failure"] = True
    entry["reopened_by"] = run


def observe_report(report: dict[str, Any], register_path: Path | None = None,
                   repo: Path = REPO_DIR) -> dict[str, Any]:
    """Append observations from a report/packet dict to the register (idempotent per ``(run, code, role)``).

    A repeated run adds nothing but is still checked for reopening, unless the entry was decided since."""
    doc = load_register(register_path)
    entries: list[dict[str, Any]] = doc.setdefault("entries", [])
    by_key = {_entry_key(e["code"], e.get("role")): e for e in entries}
    items = _aggregate_observations(report)
    added = skipped = created = 0
    reopened: list[str] = []

    for item in items:
        code, role, kind, obs = item["code"], item["role"], item["kind"], item["obs"]
        key = _entry_key(code, role)
        entry = by_key.get(key)
        if entry is None:
            entry = {
                "id": _next_id(entries),
                "code": code,
                "role": role,
                "kind": kind,
                "observations": [],
                "count": 0,
                "first_seen": obs["date"],
                "audits": [],
                "seen_on": [],
                "measurable_on": item["measurable_on"],
                "status": "open",
                "decision": None,
                "reopen_if": None,
            }
            entries.append(entry)
            by_key[key] = entry
            created += 1
        else:
            # Refresh derived measurable_on when the code is in the catalog.
            if code in rules.load_catalog() or not entry.get("measurable_on"):
                entry["measurable_on"] = item["measurable_on"]

        if obs["run"] in entry["audits"]:
            skipped += 1
            prior = next((o for o in entry.get("observations") or [] if o.get("run") == obs["run"]), {})
            if not _decided_after(entry, prior.get("observed_at")) and _should_reopen(entry, obs, repo):
                _reopen(entry, obs["run"])
                reopened.append(entry["id"])
            continue

        obs["observed_at"] = _now()
        entry["audits"].append(obs["run"])
        entry["count"] = int(entry.get("count") or 0) + 1
        if not entry.get("first_seen") or obs["date"] < entry["first_seen"]:
            entry["first_seen"] = obs["date"]
        if obs["harness"] and obs["harness"] not in entry["seen_on"]:
            entry["seen_on"] = sorted(set(entry["seen_on"]) | {obs["harness"]})
        obs_list = list(entry.get("observations") or []) + [obs]
        obs_list.sort(key=lambda o: (o.get("date") or "", o.get("run") or ""))
        entry["observations"] = obs_list[-MAX_OBSERVATIONS:]
        added += 1

        if _should_reopen(entry, obs, repo):
            _reopen(entry, obs["run"])
            reopened.append(entry["id"])

    save_register(doc, register_path)
    return {"added": added, "skipped": skipped, "created": created, "reopened": reopened, "total": len(entries)}


def decide_entry(
    entry_id: str,
    *,
    status: str,
    rationale: str,
    layers: list[str],
    harnesses: list[str],
    by: str,
    commits: list[str] | None = None,
    reopen_if: str | None = None,
    runs: int | None = None,
    date: str | None = None,
    register_path: Path | None = None,
) -> dict[str, Any]:
    """Record a decision on one register entry with all governance guards enforced."""
    if status not in VALID_STATUSES:
        raise ValueError(f"invalid status {status!r} (expected one of {VALID_STATUSES})")
    if by not in VALID_ACTORS:
        raise ValueError(f"invalid actor {by!r} (expected one of {VALID_ACTORS})")
    clean_rationale = rationale.strip()
    if not clean_rationale:
        raise ValueError("rationale must be non-empty")
    if len(clean_rationale) > MAX_RATIONALE_CHARS:
        raise ValueError(f"rationale length {len(clean_rationale)} exceeds {MAX_RATIONALE_CHARS} chars")
    clean_reopen = reopen_if.strip() if reopen_if else None
    if status in REOPEN_IF_REQUIRED and not clean_reopen:
        raise ValueError(f"status {status!r} requires --reopen-if")

    doc = load_register(register_path)
    entry = next((e for e in doc.get("entries", []) if e.get("id") == entry_id), None)
    if entry is None:
        raise ValueError(f"unknown register entry {entry_id!r}")

    if by == "steward":
        if entry.get("kind") != "input":
            raise ValueError(f"--by steward is allowed only for kind=='input' (got {entry.get('kind')!r})")
        if runs is None or runs < MIN_CALIBRATION_RUNS:
            raise ValueError(f"--by steward requires --runs >= {MIN_CALIBRATION_RUNS} (got {runs!r})")

    dec: dict[str, Any] = {
        "date": _iso_date(date) if date else _iso_date(None),
        "decided_at": _now(),
        "by": by,
        "rationale": clean_rationale,
        "layers": [x for x in (s.strip() for s in layers) if x],
        "harnesses": [x for x in (s.strip() for s in harnesses) if x],
        "commits": [x for x in (s.strip() for s in (commits or [])) if x],
    }
    if runs is not None:
        dec["runs"] = int(runs)

    entry["status"] = status
    entry["decision"] = dec
    if clean_reopen is not None:
        entry["reopen_if"] = clean_reopen
    if entry.get("loop_failure"):
        entry["loop_failure"] = False
    save_register(doc, register_path)
    return entry


def filter_entries(doc: dict[str, Any], *, statuses: set[str] | None = None,
                   codes: set[str] | None = None) -> list[dict[str, Any]]:
    out = []
    for e in doc.get("entries", []):
        if statuses and e.get("status") not in statuses:
            continue
        if codes and e.get("code") not in codes:
            continue
        out.append(e)
    return out


def format_list_table(entries: list[dict[str, Any]]) -> str:
    if not entries:
        return "No matching register entries.\n"
    lines = [
        "| ID | Code | Role | Kind | Status | Count | Audits | Measurable | Seen | Latest | Waste |",
        "| :--- | :--- | :--- | :--- | :--- | ---: | ---: | :--- | :--- | :--- | :--- |",
    ]
    for e in entries:
        obs = e.get("observations") or []
        latest = obs[-1] if obs else {}
        waste_parts = []
        if latest.get("waste_secs"):
            waste_parts.append(dur(latest["waste_secs"]))
        if latest.get("waste_wtok"):
            waste_parts.append(f"{latest['waste_wtok']:,} wtok")
        status = f"{e['status']}!" if e.get("loop_failure") else str(e["status"])
        lines.append(
            f"| {e['id']} | `{e['code']}` | {e.get('role') or '-'} | {e['kind']} | {status} | "
            f"{e.get('count', 0)} | {len(e.get('audits') or [])} | "
            f"{','.join(e.get('measurable_on') or []) or '-'} | {','.join(e.get('seen_on') or []) or '-'} | "
            f"{latest.get('date') or e.get('first_seen') or '-'} | {', '.join(waste_parts) or '-'} |"
        )
    return "\n".join(lines) + "\n"


def validate_register(doc: Any) -> list[str]:
    """Return a list of schema/invariant violation messages (empty when valid)."""
    errs: list[str] = []
    if not isinstance(doc, dict):
        return ["root must be a JSON object"]
    if doc.get("schema") != SCHEMA_VERSION:
        errs.append(f"unsupported schema {doc.get('schema')!r} (expected {SCHEMA_VERSION})")
    entries = doc.get("entries")
    if not isinstance(entries, list):
        return errs + ["'entries' must be a list"]

    cat = rules.load_catalog()
    caps = adapter_capabilities()
    seen_ids: set[str] = set()
    seen_keys: set[tuple[str, str | None]] = set()
    required = ("id", "code", "role", "kind", "observations", "count", "first_seen", "audits",
                "seen_on", "measurable_on", "status", "decision", "reopen_if")

    for idx, e in enumerate(entries):
        tag = f"entries[{idx}]"
        if not isinstance(e, dict):
            errs.append(f"{tag} must be an object")
            continue
        missing = [k for k in required if k not in e]
        if missing:
            errs.append(f"{tag} missing fields: {', '.join(missing)}")
            continue
        eid = str(e["id"])
        tag = eid
        if not ID_RE.match(eid):
            errs.append(f"{tag} invalid id format (expected ER-NNNN)")
        if eid in seen_ids:
            errs.append(f"{tag} duplicate id")
        seen_ids.add(eid)

        code = e["code"]
        role = e["role"]
        if not isinstance(code, str) or not code.strip():
            errs.append(f"{tag} code must be a non-empty string")
        if role is not None and not isinstance(role, str):
            errs.append(f"{tag} role must be string or null")
        key = _entry_key(str(code), role if isinstance(role, str) else None)
        if key in seen_keys:
            errs.append(f"{tag} duplicate entry key ({key[0]}, {key[1]})")
        seen_keys.add(key)

        if e["kind"] not in VALID_KINDS:
            errs.append(f"{tag} invalid kind {e['kind']!r}")
        if e["status"] not in VALID_STATUSES:
            errs.append(f"{tag} invalid status {e['status']!r}")

        obs = e["observations"]
        audits = e["audits"]
        if not isinstance(obs, list) or len(obs) > MAX_OBSERVATIONS:
            errs.append(f"{tag} observations must be a list of length <= {MAX_OBSERVATIONS}")
        if not isinstance(audits, list) or len(audits) != len(set(audits)):
            errs.append(f"{tag} audits must be a list of unique run ids")
        count = e["count"]
        if not isinstance(count, int) or count < 0:
            errs.append(f"{tag} count must be a non-negative integer")
        elif isinstance(obs, list) and isinstance(audits, list):
            if count < len(obs):
                errs.append(f"{tag} count ({count}) < len(observations) ({len(obs)})")
            if count < len(audits):
                errs.append(f"{tag} count ({count}) < len(audits) ({len(audits)})")

        if e["first_seen"] is not None and not DATE_RE.match(str(e["first_seen"])):
            errs.append(f"{tag} first_seen must be YYYY-MM-DD (got {e['first_seen']!r})")
        if not isinstance(e["seen_on"], list):
            errs.append(f"{tag} seen_on must be a list")

        meas = e["measurable_on"]
        if not isinstance(meas, list):
            errs.append(f"{tag} measurable_on must be a list")
        elif code in cat:
            expected = derive_measurable_on(code, cat, caps)
            if sorted(meas) != expected:
                errs.append(f"{tag} measurable_on {sorted(meas)} != catalog/adapter derived {expected}")
        elif not set(meas).issubset(set(caps)):
            errs.append(f"{tag} measurable_on contains unknown harness(es): {sorted(set(meas) - set(caps))}")

        if e["status"] in REOPEN_IF_REQUIRED and not (isinstance(e["reopen_if"], str) and e["reopen_if"].strip()):
            errs.append(f"{tag} status {e['status']!r} requires non-empty reopen_if")

        dec = e["decision"]
        if dec is not None:
            if not isinstance(dec, dict):
                errs.append(f"{tag} decision must be an object or null")
            else:
                for dk in ("date", "by", "rationale", "layers", "harnesses", "commits"):
                    if dk not in dec:
                        errs.append(f"{tag} decision missing {dk!r}")
                if dec.get("by") not in VALID_ACTORS:
                    errs.append(f"{tag} decision.by invalid: {dec.get('by')!r}")
                rat = dec.get("rationale")
                if not isinstance(rat, str) or not rat.strip() or len(rat) > MAX_RATIONALE_CHARS:
                    errs.append(f"{tag} decision.rationale must be 1..{MAX_RATIONALE_CHARS} chars")
                if dec.get("date") and not DATE_RE.match(str(dec["date"])):
                    errs.append(f"{tag} decision.date must be YYYY-MM-DD")
                for lk in ("layers", "harnesses", "commits"):
                    if lk in dec and not isinstance(dec[lk], list):
                        errs.append(f"{tag} decision.{lk} must be a list")
                if dec.get("by") == "steward":
                    if e["kind"] != "input":
                        errs.append(f"{tag} decision.by=='steward' requires kind=='input'")
                    runs = dec.get("runs")
                    if not isinstance(runs, int) or runs < MIN_CALIBRATION_RUNS:
                        errs.append(f"{tag} decision.by=='steward' requires runs >= {MIN_CALIBRATION_RUNS}")
    return errs


def _csv(raw: str | None) -> list[str]:
    if not raw:
        return []
    return [part.strip() for part in raw.split(",") if part.strip()]


def _parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--register", type=Path, default=DEFAULT_REGISTER_PATH,
                   help="path to efficiency_register.json")
    sub = p.add_subparsers(dest="cmd", required=True)

    p_obs = sub.add_parser("observe", help="append observations from a JSON report or packet")
    p_obs.add_argument("--report", required=True, help="JSON report path, or '-' for stdin")

    p_list = sub.add_parser("list", help="list register entries")
    p_list.add_argument("--status", action="append", default=[], help="filter by status (comma-separated allowed)")
    p_list.add_argument("--code", action="append", default=[], help="filter by code (comma-separated allowed)")
    p_list.add_argument("--json", action="store_true", help="emit JSON instead of Markdown table")

    p_dec = sub.add_parser("decide", help="record a decision on an entry")
    p_dec.add_argument("id", help="entry id (ER-NNNN)")
    p_dec.add_argument("--status", required=True, choices=VALID_STATUSES)
    p_dec.add_argument("--rationale", required=True, help=f"<= {MAX_RATIONALE_CHARS} chars")
    p_dec.add_argument("--layers", required=True, help="comma-separated layer names")
    p_dec.add_argument("--harnesses", required=True, help="comma-separated harness names")
    p_dec.add_argument("--commits", default="", help="comma-separated commit hashes")
    p_dec.add_argument("--reopen-if", dest="reopen_if", default=None, help="condition that reopens this entry")
    p_dec.add_argument("--runs", type=int, default=None, help="isolated run count (required >= 3 for --by steward)")
    p_dec.add_argument("--date", default=None, help="decision date YYYY-MM-DD (default: today UTC)")
    p_dec.add_argument("--by", required=True, choices=VALID_ACTORS)

    sub.add_parser("check", help="validate register schema and invariants")
    return p


def main(argv: list[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    if args.cmd == "observe":
        raw = sys.stdin.read() if args.report == "-" else Path(args.report).read_text(encoding="utf-8")
        try:
            res = observe_report(json.loads(raw), register_path=args.register)
        except (ValueError, json.JSONDecodeError) as exc:
            print(f"REGISTER_FAIL {exc}", file=sys.stderr)
            return 1
        reopen = f" reopened={','.join(res['reopened'])}" if res["reopened"] else ""
        print(f"OBSERVE created={res['created']} added={res['added']} skipped={res['skipped']}{reopen} total={res['total']}")
        return 0
    if args.cmd == "list":
        doc = load_register(args.register)
        statuses = {s for raw in args.status for s in _csv(raw)} or None
        codes = {c for raw in args.code for c in _csv(raw)} or None
        entries = filter_entries(doc, statuses=statuses, codes=codes)
        if args.json:
            print(json.dumps(entries, indent=2))
        else:
            sys.stdout.write(format_list_table(entries))
        return 0
    if args.cmd == "decide":
        try:
            entry = decide_entry(
                args.id,
                status=args.status,
                rationale=args.rationale,
                layers=_csv(args.layers),
                harnesses=_csv(args.harnesses),
                by=args.by,
                commits=_csv(args.commits),
                reopen_if=args.reopen_if,
                runs=args.runs,
                date=args.date,
                register_path=args.register,
            )
        except ValueError as exc:
            print(f"REGISTER_FAIL {exc}", file=sys.stderr)
            return 1
        print(f"DECIDED {entry['id']} status={entry['status']} by={args.by}")
        return 0
    if args.cmd == "check":
        try:
            doc = load_register(args.register)
        except (OSError, json.JSONDecodeError) as exc:
            print(f"REGISTER_FAIL unreadable register: {exc}", file=sys.stderr)
            return 1
        errs = validate_register(doc)
        if errs:
            for err in errs:
                print(f"REGISTER_FAIL {err}", file=sys.stderr)
            return 1
        print(f"REGISTER_OK {len(doc.get('entries', []))} entries")
        return 0
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
