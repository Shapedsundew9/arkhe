"""Calibrated quota timeline, weekly-cap detection, and cross-swarm budget accounting."""

from __future__ import annotations

import json
import re
import sys
from collections import defaultdict
from datetime import datetime
from pathlib import Path
from typing import Any

_SCRIPTS_DIR = str(Path(__file__).resolve().parents[4] / "scripts")
if _SCRIPTS_DIR not in sys.path:
    sys.path.append(_SCRIPTS_DIR)
import agent_roles  # noqa: E402
from swarm_audit.common import wtok  # noqa: E402

DEFAULT_PTS_PER_MWTOK: dict[str, float] = {
    "helium": 4.9,
    "hydrogen": 4.9,
    "neon": 9.7,
    "carbon": 51.3,
}
QUOTA_POOL_PREFIX = "gemini-"
ACTIVE_MODEL_PREFIXES = ("gemini-helium", "gemini-4-hydrogen", "gemini-4-neon", "gemini-4-carbon")
MODELS_QUOTA_ENTRY_RE = re.compile(
    r'"(?P<model>gemini-[^"]+)"\s*:\s*\{[^{}]*"quota_remaining"\s*:\s*"(?P<pct>\d+)%"[^{}]*"quota_resets"\s*:\s*"(?P<resets>[^"]+)"',
    re.IGNORECASE,
)


def is_active_pool_model(model: str) -> bool:
    low = model.lower()
    return any(low == p or low.startswith(p + "-") for p in ACTIVE_MODEL_PREFIXES)


def parse_iso_utc(raw: str | None) -> datetime | None:
    if not raw:
        return None
    try:
        return datetime.fromisoformat(raw.strip().replace("Z", "+00:00"))
    except ValueError:
        return None


def load_calibrated_pts(repo_dir: Path | None = None) -> dict[str, float]:
    rates = dict(DEFAULT_PTS_PER_MWTOK)
    if repo_dir is None:
        return rates
    reg_path = repo_dir / "docs" / "instructions" / "agent_roles.json"
    if not reg_path.is_file():
        return rates
    try:
        doc = json.loads(reg_path.read_text(encoding="utf-8"))
        table = (doc.get("harnesses") or {}).get("antigravity", {}).get("quota_pts_per_mwtok")
        if isinstance(table, dict):
            for fam in ("helium", "hydrogen", "neon", "carbon"):
                val = table.get(fam)
                if isinstance(val, (int, float)) and not isinstance(val, bool) and val > 0:
                    rates[fam] = float(val)
    except (OSError, json.JSONDecodeError):
        pass
    return rates


def weighted_tokens(unc: int, cache: int, out: int) -> float:
    return wtok({"in": unc, "cr": cache, "out": out}, "antigravity")


def estimate_quota_pts(
    unc: int,
    cache: int,
    out: int,
    model: str,
    rates: dict[str, float] | None = None,
) -> float:
    table = rates or DEFAULT_PTS_PER_MWTOK
    fam = agent_roles.model_family(model)
    return (weighted_tokens(unc, cache, out) / 1_000_000.0) * table.get(fam, 4.9)


def parse_models_quota_sample(content: str) -> tuple[int, str, str] | None:
    """Extract lowest Gemini-pool (pct, resets_iso, model) from a swarm{action:'models'} JSON result."""
    if "quota_remaining" not in content and "quotas" not in content:
        return None
    best: tuple[int, str, str] | None = None
    brace = content.find('{"models"')
    if brace < 0:
        brace = content.find("{")
    if brace >= 0:
        try:
            doc, _ = json.JSONDecoder().raw_decode(content[brace:])
            quotas = doc.get("quotas") if isinstance(doc, dict) else None
            if isinstance(quotas, dict):
                for mname, qinfo in quotas.items():
                    if not is_active_pool_model(str(mname)) or not isinstance(qinfo, dict):
                        continue
                    raw_pct = str(qinfo.get("quota_remaining") or "").strip()
                    resets = str(qinfo.get("quota_resets") or "").strip()
                    m = re.match(r"^(\d+)%?$", raw_pct)
                    if not m or not resets:
                        continue
                    pct = int(m.group(1))
                    if best is None or pct < best[0]:
                        best = (pct, resets, str(mname))
        except json.JSONDecodeError:
            pass
    if best is not None:
        return best
    for match in MODELS_QUOTA_ENTRY_RE.finditer(content):
        mname = match.group("model")
        if not is_active_pool_model(mname):
            continue
        pct = int(match.group("pct"))
        resets = match.group("resets").strip()
        if best is None or pct < best[0]:
            best = (pct, resets, mname)
    return best


def classify_weekly_caps(
    samples: list[dict[str, Any]],
    threshold_hours: float = 6.0,
) -> list[dict[str, Any]]:
    """Return samples whose reset timestamp is more than `threshold_hours` in the future."""
    caps: list[dict[str, Any]] = []
    for s in samples:
        t_dt = parse_iso_utc(s.get("ts"))
        r_dt = parse_iso_utc(s.get("resets"))
        if not t_dt or not r_dt:
            continue
        delta_h = (r_dt - t_dt).total_seconds() / 3600.0
        if delta_h > threshold_hours:
            caps.append(
                {
                    "ts": s["ts"],
                    "pct": s["pct"],
                    "resets": s["resets"],
                    "hours_until_reset": round(delta_h, 1),
                    "source": s.get("source") or s.get("agent") or "models",
                }
            )
    return caps


def fit_quota_calibration(
    samples: list[dict[str, Any]],
    planner_events: list[tuple[datetime, str, str, int, int, int]],
) -> dict[str, Any] | None:
    """Fit hydrogen vs carbon quota pts/Mwtok across decreasing 5h-window samples (neon=2x hydrogen)."""
    ordered = sorted(
        (s for s in samples if parse_iso_utc(s.get("ts")) and parse_iso_utc(s.get("resets"))),
        key=lambda s: parse_iso_utc(s["ts"]) or datetime.min,
    )
    # Keep non-weekly samples with decreasing pct within a single 5h window
    valid: list[dict[str, Any]] = []
    for s in ordered:
        t_dt = parse_iso_utc(s["ts"])
        r_dt = parse_iso_utc(s["resets"])
        if not t_dt or not r_dt or (r_dt - t_dt).total_seconds() > 6.0 * 3600.0:
            continue
        valid.append({**s, "_dt": t_dt})
    if len(valid) < 2:
        return None

    windows: list[dict[str, Any]] = []
    xs: list[tuple[float, float]] = []
    ys: list[float] = []
    for prev, cur in zip(valid, valid[1:]):
        drop = int(prev["pct"]) - int(cur["pct"])
        if drop <= 0:
            continue
        t0: datetime = prev["_dt"]
        t1: datetime = cur["_dt"]
        mins = (t1 - t0).total_seconds() / 60.0
        if mins <= 0.1:
            continue
        fam_wtok: dict[str, float] = {"helium": 0.0, "hydrogen": 0.0, "neon": 0.0, "carbon": 0.0}
        for ev_dt, _agent, mname, u, c, o in planner_events:
            if t0 <= ev_dt < t1:
                fam = agent_roles.model_family(mname)
                fam_wtok[fam] = fam_wtok.get(fam, 0.0) + weighted_tokens(u, c, o)
        h_eq = (fam_wtok["helium"] + fam_wtok["hydrogen"] + 2.0 * fam_wtok["neon"]) / 1_000_000.0
        c_eq = fam_wtok["carbon"] / 1_000_000.0
        windows.append(
            {
                "start_ts": prev["ts"],
                "end_ts": cur["ts"],
                "start_pct": prev["pct"],
                "end_pct": cur["pct"],
                "drop_pct": drop,
                "mins": round(mins, 1),
                "pct_per_min": round(drop / mins, 2),
                "mwtok": {k: round(v / 1_000_000.0, 3) for k, v in fam_wtok.items()},
            }
        )
        xs.append((h_eq, c_eq))
        ys.append(float(drop))

    if not windows:
        return None

    fit_out: dict[str, Any] = {"windows": windows}
    if len(xs) >= 2:
        sxx = sum(p * p for p, _ in xs)
        syy = sum(q * q for _, q in xs)
        sxy = sum(p * q for p, q in xs)
        det = sxx * syy - sxy * sxy
        if det > 1e-9:
            bx = sum(p * t for (p, _), t in zip(xs, ys))
            by = sum(q * t for (_, q), t in zip(xs, ys))
            ch = (bx * syy - by * sxy) / det
            cc = (by * sxx - bx * sxy) / det
            if ch > 0.0 and cc > 0.0:
                fit_out.update(
                    {
                        "hydrogen_pts_per_mwtok": round(ch, 2),
                        "carbon_pts_per_mwtok": round(cc, 2),
                        "carbon_to_hydrogen_ratio": round(cc / ch, 1),
                        "fitted_drops": [round(p * ch + q * cc, 1) for p, q in xs],
                        "observed_drops": [int(v) for v in ys],
                    }
                )
    return fit_out


def compute_weekly_budget(
    brain_dir: Path,
    since_iso: str,
    *,
    repo_dir: Path | None = None,
) -> dict[str, Any]:
    """Sum calibrated quota points across all swarms with planner activity >= `since_iso`."""
    since_dt = parse_iso_utc(since_iso)
    if since_dt is None:
        raise ValueError(f"invalid ISO-8601 timestamp: {since_iso!r}")
    rates = load_calibrated_pts(repo_dir)
    swarm_rows: list[dict[str, Any]] = []
    grand_fam_pts: dict[str, float] = defaultdict(float)

    for mp in sorted(brain_dir.glob("*/.system_generated/swarm/members.json")):
        sid = mp.parents[2].name
        try:
            doc = json.loads(mp.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        members = doc.get("members") or {}
        fam_mwtok: dict[str, float] = defaultdict(float)
        fam_pts: dict[str, float] = defaultdict(float)
        matched_calls = 0
        for _name, info in members.items():
            cid = str(info.get("conversation_id") or "")
            if not cid:
                continue
            tp = brain_dir / cid / ".system_generated" / "logs" / "transcript.jsonl"
            if not tp.is_file():
                continue
            default_model = str(info.get("applied_model") or info.get("model") or "gemini-helium-medium")
            try:
                for line in tp.read_text(encoding="utf-8", errors="replace").splitlines():
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        row = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if row.get("type") not in ("PLANNER_RESPONSE", "CHECKPOINT"):
                        continue
                    dt = parse_iso_utc(row.get("created_at"))
                    if dt is None or dt < since_dt:
                        continue
                    mname = str(row.get("model") or default_model)
                    if not mname.lower().startswith(QUOTA_POOL_PREFIX):
                        continue
                    u = int(row.get("input_tokens") or 0)
                    c = int(row.get("cache_read_tokens") or 0)
                    o = int(row.get("output_tokens") or 0)
                    fam = agent_roles.model_family(mname)
                    wt = weighted_tokens(u, c, o) / 1_000_000.0
                    if fam not in rates:  # unknown family: not priced, never guessed
                        continue
                    pts = wt * rates[fam]
                    fam_mwtok[fam] += wt
                    fam_pts[fam] += pts
                    matched_calls += 1
            except OSError:
                continue
        if matched_calls > 0:
            total_pts = sum(fam_pts.values())
            for fam, pts in fam_pts.items():
                grand_fam_pts[fam] += pts
            swarm_rows.append(
                {
                    "swarm_id": sid,
                    "title": str(doc.get("title") or "(untitled)"),
                    "calls": matched_calls,
                    "total_pts": round(total_pts, 1),
                    "by_family_pts": {k: round(v, 1) for k, v in sorted(fam_pts.items())},
                    "by_family_mwtok": {k: round(v, 3) for k, v in sorted(fam_mwtok.items())},
                }
            )

    swarm_rows.sort(key=lambda r: -r["total_pts"])
    grand_total = sum(grand_fam_pts.values())
    return {
        "since": since_iso,
        "rates_pts_per_mwtok": rates,
        "swarms": swarm_rows,
        "total_pts": round(grand_total, 1),
        "equivalent_5h_windows": round(grand_total / 100.0, 2),
        "by_family_pts": {k: round(v, 1) for k, v in sorted(grand_fam_pts.items())},
    }


def render_weekly_markdown(wk: dict[str, Any]) -> str:
    lines = [
        f"# Cross-Swarm Weekly Quota Budget (since `{wk['since']}`)",
        "",
        f"- **Total calibrated quota spent:** `{wk['total_pts']:.1f}` pts (**{wk['equivalent_5h_windows']:.2f}** 5h windows)",
        f"- **By family:** `{wk['by_family_pts']}`",
        "",
        "| Swarm | Calls | Total Pts | By Family (Pts) | Title |",
        "| :--- | ---: | ---: | :--- | :--- |",
    ]
    for s in wk["swarms"]:
        lines.append(
            f"| `{s['swarm_id'][:8]}` | {s['calls']} | **{s['total_pts']:.1f}** | `{s['by_family_pts']}` | {s['title']} |"
        )
    return "\n".join(lines)
