"""Claude Code quota calibration and projections, split out of ``claude_watchdog.py``.

Groups are keyed by model id and effort: runs of different model versions or efforts are never averaged, and
ledger rows written before ``effort`` was recorded form their own ``?`` group.
"""

from __future__ import annotations

import statistics
from typing import Any

import agent_roles

CLAUDE = "claude"
NO_EFFORT = "?"


def _is_version(model: str) -> bool:
    """A concrete model id, not the bare family alias."""
    return model != agent_roles.model_family(model)


def calibrate(
    ledger: list[dict[str, Any]], history: list[dict[str, Any]], *, max_gap_secs: float, min_samples: int
) -> dict[str, Any]:
    """Median 5h-window points per (role, model, effort) and pts/Mwtok per (model, effort), isolated runs only."""
    rows = sorted(ledger, key=lambda r: float(r.get("start_ts", 0)))
    hist = sorted((h for h in history if isinstance(h.get("five_hour"), dict)), key=lambda h: float(h["ts"]))
    roles: dict[tuple[str, str, str], list[float]] = {}
    models: dict[tuple[str, str], list[float]] = {}
    latest: dict[str, str] = {}
    for row in rows:
        model = str(row.get("model") or "")
        if _is_version(model):
            latest[agent_roles.model_family(model)] = model
        start, stop = float(row.get("start_ts", 0)), float(row.get("stop_ts", 0))
        if any(
            o is not row and float(o.get("start_ts", 0)) < stop and start < float(o.get("stop_ts", 0)) for o in rows
        ):
            continue
        before = next((h for h in reversed(hist) if float(h["ts"]) <= start), None)
        after = next((h for h in hist if float(h["ts"]) >= stop), None)
        if not before or not after:
            continue
        if start - float(before["ts"]) > max_gap_secs or float(after["ts"]) - stop > max_gap_secs:
            continue
        if before["five_hour"].get("resets_at") != after["five_hour"].get("resets_at"):
            continue
        delta = float(after["five_hour"]["used"]) - float(before["five_hour"]["used"])
        if delta < 0:
            continue
        effort = str(row.get("effort") or NO_EFFORT)
        roles.setdefault((str(row.get("role")), model, effort), []).append(delta)
        if float(row.get("wtok", 0)) > 0:
            models.setdefault((model, effort), []).append(delta / (float(row["wtok"]) / 1e6))

    def summarize(groups: dict[Any, list[float]], field: str) -> dict[str, Any]:
        return {
            "|".join(k): {"n": len(v), field: round(statistics.median(v), 2)}
            for k, v in sorted(groups.items())
            if len(v) >= min_samples
        }

    return {"roles": summarize(roles, "median_pts"), "models": summarize(models, "pts_per_mwtok"), "latest": latest}


def effective_rates(state: dict[str, Any]) -> dict[str, float]:
    """Per-family pts/Mwtok: registry priors, overridden by the current version's costliest calibrated effort."""
    reg = agent_roles.load_registry()["harnesses"].get(CLAUDE) or {}
    rates = {str(k): float(v) for k, v in (reg.get("quota_pts_per_mwtok") or {}).items()}
    cal = state.get("calibration") or {}
    models = cal.get("models") or {}
    for family, current in (cal.get("latest") or {}).items():
        found = [float(v["pts_per_mwtok"]) for k, v in models.items() if k.split("|")[0] == current]
        if found:
            rates[str(family)] = max(found)
    return rates


def dispatched(role: str | None, model: str | None, effort: str | None) -> tuple[str | None, str | None]:
    """The model and effort to judge: those given, else the role's registered default."""
    spec = agent_roles.load_registry()["roles"].get(role or "") or {}
    if spec.get("tier") is None:
        return model, effort
    return model or agent_roles.resolve_model(str(role), CLAUDE), effort or agent_roles.claude_effort(str(role))


def role_projection(
    state: dict[str, Any], role: str | None, model: str | None, effort: str | None
) -> tuple[float | None, str]:
    """Projected points for one dispatch: the calibrated cell of this model and effort, else the model's prior."""
    if not role or not model:
        return None, "uncalibrated"
    cal = state.get("calibration") or {}
    family = agent_roles.model_family(model)
    version = model if _is_version(model) else (cal.get("latest") or {}).get(family, model)
    found = (cal.get("roles") or {}).get(f"{role}|{version}|{effort or NO_EFFORT}")
    if found:
        return float(found["median_pts"]), str(float(found["median_pts"]))
    prior = float(agent_roles.projected_session_pts(model, CLAUDE))
    return prior, f"{prior:g}(prior)"
