//! Reusable statistical evaluation helpers for multi-bank milestone gates (§2.8).
//!
//! Provides exact one-sided Clopper–Pearson binomial confidence bounds and Pearson's
//! $\chi^2$ homogeneity tests for cross-bank distributional stability.

use serde::{Deserialize, Serialize};

use crate::config::CliffCountersSummary;

/// Per-case outcome classification under pre-registered guardrail semantics (§B3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseOutcome {
    /// Case passed its functional check with zero compute-guardrail bindings.
    Passed,
    /// Case failed its functional check.
    Failed,
    /// Case hit a compute guardrail (`max_nodes`) and is excluded from passing (§2.0.1).
    Excluded,
}

/// Per-case cliff, bound, and guardrail telemetry summary for online verification runs (§B3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnlineCaseSummary {
    /// Unique case identifier.
    pub label: String,
    /// Final case classification (`Excluded` whenever a guardrail bound).
    pub outcome: CaseOutcome,
    /// Observed cliff, bound, and guardrail counters for this case.
    pub cliff_counters: CliffCountersSummary,
}

/// Classifies a single verification case outcome, marking any compute-guardrail binding as `Excluded`.
#[must_use]
pub const fn classify_case_outcome(
    functional_pass: bool,
    cliff_counters: &CliffCountersSummary,
) -> CaseOutcome {
    if cliff_counters.guardrail_bound() {
        CaseOutcome::Excluded
    } else if functional_pass {
        CaseOutcome::Passed
    } else {
        CaseOutcome::Failed
    }
}

/// Pre-registered milestone holdout seed range specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldoutRangeSpec {
    pub label: &'static str,
    pub start: u64,
    pub end_inclusive: u64,
    pub allow_with_flag: bool,
    pub status_note: &'static str,
}

const M4B_CONF_V1: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4b_Conf_v1",
    start: 20_300,
    end_inclusive: 20_399,
    allow_with_flag: false,
    status_note: "consumed at d921621 (DR #54) and permanently closed",
};
const M4B_CONF_V2: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4b_Conf_v2",
    start: 20_400,
    end_inclusive: 20_499,
    allow_with_flag: false,
    status_note: "consumed at 5103353 (DR #56) and permanently closed",
};
const M4B_CONF_V3: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4b_Conf_v3",
    start: 20_500,
    end_inclusive: 20_599,
    allow_with_flag: false,
    status_note: "consumed at d80ff19 (DR #56) and permanently closed",
};
const M4B_HOLDOUT: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4b",
    start: 60_100,
    end_inclusive: 60_199,
    allow_with_flag: false,
    status_note: "consumed once at 65a6a2b under S3 #53 and permanently closed",
};
const M4C_CONF: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4c_Conf",
    start: 20_600,
    end_inclusive: 20_699,
    allow_with_flag: false,
    status_note: "consumed at eefae81 (DR #62 pre-S3 confirmation) and permanently closed",
};
const M4C_HOLDOUT: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4c",
    start: 60_200,
    end_inclusive: 60_299,
    allow_with_flag: false,
    status_note: "consumed once at eefae81 under User/PI S3 authorization and permanently closed",
};
const M5_CONF: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M5_Confirmation",
    start: 20_700,
    end_inclusive: 20_799,
    allow_with_flag: false,
    status_note: "consumed in Phase 6 confirmation and permanently closed",
};
const M5_HOLDOUT: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M5",
    start: 60_300,
    end_inclusive: 60_399,
    allow_with_flag: false,
    status_note: "consumed once at 2b8d9eb under DR #68 (S3) and permanently closed",
};

const M4A_CONF: HoldoutRangeSpec = HoldoutRangeSpec {
    label: "M4a_Confirmation",
    start: 20_200,
    end_inclusive: 20_299,
    allow_with_flag: false,
    status_note: "consumed confirmation; permanently closed",
};

/// Holdout and consumed confirmation banks guarded by verification and exploration commands.
///
/// Reserved banks stay blocked here even if a future milestone verifier is authorized to run
/// its own holdout; that verifier must apply its authorization without opening earlier commands.
pub const HOLDOUT_BANKS: &[HoldoutRangeSpec] = &[
    HoldoutRangeSpec {
        label: "M1_M3_v1_Confirmations",
        start: 20_000,
        end_inclusive: 20_079,
        allow_with_flag: false,
        status_note: "consumed confirmations; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M3_v2_Confirmation",
        start: 20_100,
        end_inclusive: 20_199,
        allow_with_flag: false,
        status_note: "consumed confirmation; permanently closed",
    },
    M4A_CONF,
    HoldoutRangeSpec {
        label: "M1",
        start: 10_000,
        end_inclusive: 10_019,
        allow_with_flag: false,
        status_note: "permanently closed",
    },
    HoldoutRangeSpec {
        label: "M2a",
        start: 30_000,
        end_inclusive: 30_019,
        allow_with_flag: false,
        status_note: "consumed at aa6fb6d; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M2b",
        start: 40_000,
        end_inclusive: 40_019,
        allow_with_flag: false,
        status_note: "consumed at b211afa; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M3",
        start: 50_000,
        end_inclusive: 50_019,
        allow_with_flag: false,
        status_note: "consumed at dd13839; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M3_v2",
        start: 50_100,
        end_inclusive: 50_199,
        allow_with_flag: false,
        status_note: "consumed at 2b62140; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M4a",
        start: 60_000,
        end_inclusive: 60_099,
        allow_with_flag: false,
        status_note: "consumed once at 0f62e2f under S3 #65 and permanently closed",
    },
    HoldoutRangeSpec {
        label: "PreM5_Budget",
        start: 3_400,
        end_inclusive: 3_499,
        allow_with_flag: false,
        status_note: "consumed pre-M5 budget diagnostic; permanently closed",
    },
    HoldoutRangeSpec {
        label: "PreM5_Noise",
        start: 3_500,
        end_inclusive: 3_519,
        allow_with_flag: false,
        status_note: "consumed pre-M5 noise diagnostic; permanently closed",
    },
    M4B_CONF_V1,
    M4B_CONF_V2,
    M4B_CONF_V3,
    M4B_HOLDOUT,
    M4C_CONF,
    M4C_HOLDOUT,
    HoldoutRangeSpec {
        label: "M5_Exploratory",
        start: 4_000,
        end_inclusive: 4_199,
        allow_with_flag: false,
        status_note: "retired M5 exploratory bank (W1 + W2); permanently closed",
    },
    M5_CONF,
    M5_HOLDOUT,
    HoldoutRangeSpec {
        label: "M6_Exploratory",
        start: 5_000,
        end_inclusive: 5_199,
        allow_with_flag: false,
        status_note: "retired M6 exploratory bank; permanently closed",
    },
    HoldoutRangeSpec {
        label: "M6_Confirmation",
        start: 20_800,
        end_inclusive: 20_899,
        allow_with_flag: false,
        status_note: "DR #71 part 4: closed after its single run, whatever the outcome",
    },
    HoldoutRangeSpec {
        label: "M6_Holdout",
        start: 60_400,
        end_inclusive: 60_499,
        allow_with_flag: false,
        status_note: "DR #71 part 5: closed after its single run, whatever the outcome",
    },
    HoldoutRangeSpec {
        label: "M7a_Holdout",
        start: 60_600,
        end_inclusive: 60_699,
        allow_with_flag: false,
        status_note: "blocked until the S3 ruling",
    },
];

const M4A_EXPLORATORY_BLOCKED_BANKS: &[HoldoutRangeSpec] = &[M4A_CONF];

/// Reserved M4b locked-development, confirmation, and holdout banks blocked in exploratory
/// commands. Consumed ranges reuse the canonical bounds in [`HOLDOUT_BANKS`].
pub const M4B_EXPLORATORY_BLOCKED_BANKS: &[HoldoutRangeSpec] = &[
    HoldoutRangeSpec {
        label: "M4b_LockedDev_v1",
        start: 2_220,
        end_inclusive: 2_419,
        allow_with_flag: false,
        status_note: "retired M4b v1 locked development bank (DR #54); unconditionally blocked in exploratory/census commands",
    },
    HoldoutRangeSpec {
        label: "M4b_LockedDev",
        start: 2_420,
        end_inclusive: 2_619,
        allow_with_flag: false,
        status_note: "reserved post-DR #54 M4b locked development bank; unconditionally blocked in exploratory/census commands",
    },
    HoldoutRangeSpec {
        label: "M4b_Confirmation_v1",
        status_note: "consumed at d921621 (DR #54); unconditionally blocked",
        ..M4B_CONF_V1
    },
    HoldoutRangeSpec {
        label: "M4b_Confirmation_v2",
        status_note: "consumed at 5103353 (DR #56); unconditionally blocked",
        ..M4B_CONF_V2
    },
    HoldoutRangeSpec {
        label: "M4b_Confirmation",
        status_note: "consumed at d80ff19 (DR #56); permanently closed",
        ..M4B_CONF_V3
    },
    HoldoutRangeSpec {
        label: "M4b_ProposedHoldout",
        status_note: "consumed once at 65a6a2b under S3 #53; permanently closed",
        ..M4B_HOLDOUT
    },
];

/// Reserved M4c locked-development, confirmation, and holdout banks unconditionally blocked
/// in exploratory Phase 1 and Phase 3 commands.
pub const M4C_EXPLORATORY_BLOCKED_BANKS: &[HoldoutRangeSpec] = &[
    HoldoutRangeSpec {
        label: "M4c_LockedDev",
        start: 3_200,
        end_inclusive: 3_399,
        allow_with_flag: false,
        status_note: "reserved M4c locked development bank; unconditionally blocked in exploratory/census commands",
    },
    HoldoutRangeSpec {
        label: "M4c_Confirmation",
        status_note: "consumed at eefae81 (DR #62); permanently closed",
        ..M4C_CONF
    },
    HoldoutRangeSpec {
        label: "M4c_ProposedHoldout",
        status_note: "consumed once at eefae81 under User/PI S3 authorization; permanently closed",
        ..M4C_HOLDOUT
    },
];

/// Non-holdout seed range reserved strictly for a single named milestone command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReservedSeedRangeSpec {
    pub label: &'static str,
    pub owner: &'static str,
    pub start: u64,
    pub end_inclusive: u64,
    pub status_note: &'static str,
}

/// Central, owner-scoped non-holdout seed reservations checked globally across commands and studies.
pub const RESERVED_SEED_RANGES: &[ReservedSeedRangeSpec] = &[
    ReservedSeedRangeSpec {
        label: "M5_LockedDev",
        owner: "verify-m5",
        start: 4_200,
        end_inclusive: 4_399,
        status_note: "reserved M5 locked development bank; owned strictly by verify-m5",
    },
    reserved("M6_LockedDev", "verify-m6", 5_200, 5_399),
    reserved("M7a_Exploratory", "explore-m7", 6_000, 6_199),
    reserved("M7a_LockedDev", "verify-m7a", 6_200, 6_299),
    reserved("M7a_Confirmation", "verify-m7a", 21_000, 21_099),
];

const fn reserved(
    label: &'static str,
    owner: &'static str,
    start: u64,
    end_inclusive: u64,
) -> ReservedSeedRangeSpec {
    ReservedSeedRangeSpec {
        label,
        owner,
        start,
        end_inclusive,
        status_note: "reserved non-holdout bank; owned strictly by its owner suite",
    }
}

fn checked_seed_end(command_name: &str, seed_offset: u64, seeds: u64) -> Result<u128, String> {
    let end = u128::from(seed_offset) + u128::from(seeds.max(1));
    if end > u128::from(u64::MAX) + 1 {
        return Err(format!(
            "refusing seed range under {command_name}: last seed exceeds u64::MAX"
        ));
    }
    Ok(end)
}

fn check_reserved_seed_ranges(
    command_name: &str,
    seed_offset: u64,
    seeds: u64,
    owner: Option<&str>,
    allow_holdout: bool,
) -> Result<(), String> {
    let start = u128::from(seed_offset);
    let end = checked_seed_end(command_name, seed_offset, seeds)?;
    for range in RESERVED_SEED_RANGES {
        if start <= u128::from(range.end_inclusive) && end > u128::from(range.start) {
            if owner != Some(range.owner) {
                return Err(format!(
                    "refusing seed range {start}..{end} under {command_name}: overlaps reserved {} ({}..={}; {})",
                    range.label, range.start, range.end_inclusive, range.status_note
                ));
            }
            if allow_holdout {
                return Err(format!(
                    "refusing --holdout on non-holdout reserved range {} ({}..={}) under {command_name}",
                    range.label, range.start, range.end_inclusive
                ));
            }
        }
    }
    Ok(())
}

fn check_exploratory_against(
    command_name: &str,
    seed_offset: u64,
    total_seeds: u64,
    blocked: &[HoldoutRangeSpec],
) -> Result<(), String> {
    check_reserved_seed_ranges(command_name, seed_offset, total_seeds, None, false)?;
    check_seed_range_holdouts(command_name, seed_offset, total_seeds, false, blocked)?;
    check_seed_range_holdouts(command_name, seed_offset, total_seeds, false, HOLDOUT_BANKS)
}

/// Unconditionally guards M4b exploratory runs against reserved and consumed banks.
///
/// # Errors
///
/// Returns a descriptive refusal string when the requested range overlaps a blocked bank.
pub fn check_m4b_exploratory_seed_range(
    command_name: &str,
    seed_offset: u64,
    total_seeds: u64,
) -> Result<(), String> {
    check_exploratory_against(
        command_name,
        seed_offset,
        total_seeds,
        M4B_EXPLORATORY_BLOCKED_BANKS,
    )
}

/// Unconditionally guards M4c exploratory runs against reserved and closed holdout banks.
///
/// # Errors
///
/// Returns a descriptive refusal string when the requested range overlaps a blocked bank.
pub fn check_m4c_exploratory_seed_range(
    command_name: &str,
    seed_offset: u64,
    total_seeds: u64,
) -> Result<(), String> {
    check_exploratory_against(
        command_name,
        seed_offset,
        total_seeds,
        M4C_EXPLORATORY_BLOCKED_BANKS,
    )
}

/// Validates `[seed_offset, seed_offset + seeds)` against guarded holdout ranges.
///
/// # Errors
///
/// Returns a descriptive refusal string when an overlap violates closed/unconditional or
/// `--holdout`-gated isolation rules.
pub fn check_seed_range_holdouts(
    command_name: &str,
    seed_offset: u64,
    seeds: u64,
    allow_holdout: bool,
    ranges: &[HoldoutRangeSpec],
) -> Result<(), String> {
    let start = u128::from(seed_offset);
    let end = checked_seed_end(command_name, seed_offset, seeds)?;
    for r in ranges {
        let hs = u128::from(r.start);
        let he = u128::from(r.end_inclusive);
        if start <= he && end > hs {
            if !r.allow_with_flag {
                return Err(format!(
                    "refusing seed range {start}..{end} which overlaps pre-registered holdout range ({} {}..={}; {}; unconditionally forbidden under {command_name})",
                    r.label, r.start, r.end_inclusive, r.status_note
                ));
            }
            if !allow_holdout {
                return Err(format!(
                    "refusing seed range {start}..{end} which overlaps pre-registered holdout range ({} {}..={}) without --holdout flag",
                    r.label, r.start, r.end_inclusive
                ));
            }
        }
    }
    Ok(())
}

/// Validates a milestone seed range against the canonical [`HOLDOUT_BANKS`].
///
/// Zero seeds retain the existing single-seed span semantics, and holdout ranges marked as
/// unconditionally closed remain forbidden regardless of `allow_holdout`. Historical exploratory
/// suites also refuse their separately reserved confirmation and locked-development banks.
///
/// # Errors
///
/// Returns a descriptive refusal string when the range overlaps a guarded holdout bank.
pub fn check_milestone_seed_range(
    suite_id: &str,
    seed_offset: u64,
    total_seeds: u64,
    allow_holdout: bool,
) -> Result<(), String> {
    check_reserved_seed_ranges(
        suite_id,
        seed_offset,
        total_seeds,
        Some(suite_id),
        allow_holdout,
    )?;
    let m4b_exploratory = matches!(suite_id, "explore-m4b" | "census-m4b" | "pilot-m4b");
    let m4c_exploratory = matches!(suite_id, "explore-m4c" | "census-m4c" | "m4c_phase1_census");
    let m4a_exploratory = suite_id == "explore-m4a";
    if m4b_exploratory {
        return check_m4b_exploratory_seed_range(suite_id, seed_offset, total_seeds);
    }
    if m4c_exploratory {
        return check_m4c_exploratory_seed_range(suite_id, seed_offset, total_seeds);
    }
    check_seed_range_holdouts(suite_id, seed_offset, total_seeds, false, HOLDOUT_BANKS)?;
    if m4a_exploratory {
        check_seed_range_holdouts(
            suite_id,
            seed_offset,
            total_seeds,
            false,
            M4A_EXPLORATORY_BLOCKED_BANKS,
        )?;
    }
    Ok(())
}

/// Validates a seed range for an opt-in limit-relaxation study (`R-G4`, DR #58).
///
/// Studies never touch holdout banks: `--holdout` is refused outright and every range in the
/// canonical [`HOLDOUT_BANKS`] is treated as unconditionally closed.
///
/// # Errors
///
/// Returns a descriptive refusal string when `holdout` is set or the range overlaps a holdout bank.
pub fn check_study_seed_range(
    suite_id: &str,
    seed_offset: u64,
    total_seeds: u64,
    holdout: bool,
) -> Result<(), String> {
    if holdout {
        return Err(format!(
            "refusing --holdout under {suite_id}: study overrides are restricted to non-holdout banks"
        ));
    }
    check_reserved_seed_ranges(suite_id, seed_offset, total_seeds, None, false)?;
    check_seed_range_holdouts(suite_id, seed_offset, total_seeds, false, HOLDOUT_BANKS)
        .map_err(|e| format!("study overrides: {e}"))
}

#[path = "stats_gates.rs"]
mod stats_gates;
pub use stats_gates::*;

#[path = "stats_paired.rs"]
mod stats_paired;
pub use stats_paired::*;

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
