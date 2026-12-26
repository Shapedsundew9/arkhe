from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MANIFEST = REPO_ROOT / "docs" / "retained_baselines.json"
DEFAULT_BINARY = REPO_ROOT / "target" / "release" / "arkhe"
M3_EXACT_POLICY_GATES = frozenset(("G3.1", "G3.5b"))
M3_TARGET_RATES = {
    "G3.1": 1.0,
    "G3.2": 0.90,
    "G3.3": 0.90,
    "G3.4": 0.90,
    "G3.5a": 0.95,
    "G3.5b": 1.0,
}
M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL = 1e-11
M3_G35B_MIN_SPLIT_TAX_BITS = 6.58
EXPECTED_BINDING_COUNTERS = (
    "sprout_blocked_max_nodes",
    "sprout_budget_exhausted",
    "candidate_list_truncated",
    "lag_horizon_bound",
    "ring_period_bound",
)
OPTIONAL_BINDING_COUNTERS = (
    "replay_budget_exhausted",
    "eval_cap_exhausted",
    "episode_envelope_exhausted",
    "surgery_cap_exhausted",
    "consolidation_budget_exhausted",
    "max_nodes_block_masked",
    "lock_guard_short_buffer",
    "lock_blocked_by_growth_guard",
)
BINDING_COUNTERS = EXPECTED_BINDING_COUNTERS + OPTIONAL_BINDING_COUNTERS
HARD_FAIL_BINDING_COUNTERS = frozenset(("sprout_blocked_max_nodes",))
MISSING_COUNTER = "missing"


class ValidationError(ValueError):
    """Raised when a baseline report or manifest fails mechanical validation."""


def _is_real_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_finite_number(value: Any) -> bool:
    return (
        isinstance(value, (int, float))
        and not isinstance(value, bool)
        and math.isfinite(value)
    )


def _reject_nonfinite_json(token: str) -> Any:
    raise ValueError(f"Non-finite JSON constant rejected: {token}")


def parse_json_strict(raw: str) -> Any:
    """Parse JSON while rejecting NaN, Infinity, and -Infinity."""
    return json.loads(raw, parse_constant=_reject_nonfinite_json)


from .provenance import (
    FNV1A_128_MASK,
    FNV1A_128_OFFSET_BASIS,
    FNV1A_128_PRIME,
    _collect_rust_sources,
    _validate_provenance,
    cargo_lock_fnv1a128,
    collect_live_provenance,
    fnv1a_128_hex,
    pinned_rustc_channel,
    source_tree_fnv1a128,
)
from .stats_audit import (
    _resolve_required_tail_keys,
    _validate_multi_bank,
    _validate_stratum,
    _validate_tail_metrics,
    _validate_task,
    binomial_lower_tail_p_value,
    clopper_pearson_lower_bound,
)
from .legacy_m3 import (
    _m3_match_number,
    _m3_tail_extreme,
    _m3_target_rate,
    _m3_task_totals,
    _m3_tasks,
    _m3_validate_nested_target_rates,
    _m3_validate_registered_target_rate,
    _validate_m3_multi_bank_gate,
    _validate_m3_report,
    _validate_m3_single_bank_gate,
    _validate_m3_special_metric_thresholds,
)
from .suite_runner import (
    _binding_counter_totals,
    _validate_arm_audit,
    _validate_h6_decision,
    bindings_requiring_disposition,
    validate_suite_report,
)

__all__ = [
    "BINDING_COUNTERS",
    "DEFAULT_BINARY",
    "DEFAULT_MANIFEST",
    "EXPECTED_BINDING_COUNTERS",
    "FNV1A_128_MASK",
    "FNV1A_128_OFFSET_BASIS",
    "FNV1A_128_PRIME",
    "HARD_FAIL_BINDING_COUNTERS",
    "M3_EXACT_POLICY_GATES",
    "M3_G31_CONSERVATION_TOL_BITS_PER_SYMBOL",
    "M3_G35B_MIN_SPLIT_TAX_BITS",
    "M3_TARGET_RATES",
    "MISSING_COUNTER",
    "OPTIONAL_BINDING_COUNTERS",
    "REPO_ROOT",
    "ValidationError",
    "_binding_counter_totals",
    "_collect_rust_sources",
    "_is_finite_number",
    "_is_real_int",
    "_m3_match_number",
    "_m3_tail_extreme",
    "_m3_target_rate",
    "_m3_task_totals",
    "_m3_tasks",
    "_m3_validate_nested_target_rates",
    "_m3_validate_registered_target_rate",
    "_reject_nonfinite_json",
    "_resolve_required_tail_keys",
    "_validate_arm_audit",
    "_validate_h6_decision",
    "_validate_m3_multi_bank_gate",
    "_validate_m3_report",
    "_validate_m3_single_bank_gate",
    "_validate_m3_special_metric_thresholds",
    "_validate_multi_bank",
    "_validate_provenance",
    "_validate_stratum",
    "_validate_tail_metrics",
    "_validate_task",
    "bindings_requiring_disposition",
    "binomial_lower_tail_p_value",
    "cargo_lock_fnv1a128",
    "clopper_pearson_lower_bound",
    "collect_live_provenance",
    "fnv1a_128_hex",
    "parse_json_strict",
    "pinned_rustc_channel",
    "source_tree_fnv1a128",
    "validate_suite_report",
]
