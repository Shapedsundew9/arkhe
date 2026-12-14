//! Reusable paired target-envelope intervention for the pre-M5 exploratory protocol.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::{
    COMMON_EVAL_HORIZONS, COMMON_EVAL_WINDOW_TICKS, HoistedSourceEntry, PairedTransferCaseOutcome,
    SourceCacheKey, TransferArmOutcome, build_common_eval_stream, run_arm_a_target,
    run_transferred_target_arm, select_unrelated_library_with_sources,
};
use crate::env::FiniteStateSpec;
use crate::env::generator::FiniteStateGenerator;
use crate::harness::oracle::PortLanguageOracle;
use crate::harness::t4_tasks::{T4SubTaskSpec, T4TaskPairSpec};
use crate::structural::growth::{
    derived_port_search_eval_allowance_with_mode, derived_r3_warmup_eval_reserve,
};
use crate::structural::sensitivity::{
    SensitivityEvaluationMode, sensitivity_cone_perturbation_factor_with_mode,
};
use crate::structural::{DiagnosticLaw, EconomyConfig, GrowthConfig, SleepSchedule};

/// Derived width-aware active-target live-stepping + wake-sensitivity + `R3` warmup + search
/// conservation floor (`DR #66d`, Rule-9 yardstick).
///
/// Prevents abstaining `Arm A` (`0` nodes under `PrequentialKt`) from collapsing `Arm B`/`Arm C`
/// target envelopes below the minimal active-circuit conservation cost on valid transfer tasks.
#[must_use]
pub fn derived_active_target_eval_floor_with_mode(
    sub: &T4SubTaskSpec,
    growth: &GrowthConfig,
    mode: SensitivityEvaluationMode,
) -> u64 {
    let target_ports = sub.target_ports.len().max(1);
    let search_ports = sub.build_clean_generator().map_or(target_ports, |gen_| {
        usize::from(gen_.channels()).max(target_ports)
    });
    let n_act = growth
        .max_nodes
        .min(target_ports.saturating_mul(usize::from(growth.deepening_max_lag) + 2))
        as u64;
    let c_k = sensitivity_cone_perturbation_factor_with_mode(
        sub.width,
        growth.sensitivity_sample_count,
        mode,
    );
    let rate = 1u64.saturating_add(2u64.saturating_mul(c_k));
    let live_and_sens = sub.horizon.saturating_mul(n_act).saturating_mul(rate);
    let econ_default = EconomyConfig::default();
    let r3_warmup =
        derived_r3_warmup_eval_reserve(sub.horizon, n_act, n_act, &econ_default, growth);
    let e_search = (search_ports as u64).saturating_mul(
        derived_port_search_eval_allowance_with_mode(growth, sub.width, mode),
    );
    live_and_sens
        .saturating_add(r3_warmup)
        .saturating_add(e_search)
}

/// Canonical target-arm `GrowthConfig` used when computing equal-compute `E_floor` (`DR #66d`).
#[must_use]
pub fn target_envelope_growth_config() -> GrowthConfig {
    GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        ..GrowthConfig::default()
    }
}

/// Production-mode width-aware conservation floor (`DR #66d`).
#[must_use]
pub fn derived_active_target_eval_floor(sub: &T4SubTaskSpec, growth: &GrowthConfig) -> u64 {
    derived_active_target_eval_floor_with_mode(
        sub,
        growth,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AbstentionSafeEnvelopeMetrics {
    cap_b: u64,
    cap_c: u64,
    ref_ab: u64,
    ref_a: u64,
    raw_ratio_b: f64,
    raw_ratio_c: f64,
    transfer_excess_over_max_ab: u64,
    zero_subsidy_contained: bool,
    hindsight_wake_parity_ok: bool,
}

fn compute_abstention_safe_caps(
    arm_a_evals: u64,
    e_floor: u64,
    frozen_caps: Option<(u64, u64)>,
) -> u64 {
    frozen_caps.map_or(arm_a_evals.max(e_floor), |(cap_b, _)| cap_b)
}

fn finalize_abstention_safe_metrics(
    arm_a_evals: u64,
    arm_b_evals: u64,
    arm_c_evals: u64,
    e_floor: u64,
    frozen_caps: Option<(u64, u64)>,
) -> AbstentionSafeEnvelopeMetrics {
    let cap_b = compute_abstention_safe_caps(arm_a_evals, e_floor, frozen_caps);
    let cap_c = frozen_caps.map_or_else(
        || arm_a_evals.max(arm_b_evals).max(e_floor),
        |(_, cap_c)| cap_c,
    );
    let denom_a = arm_a_evals.max(1) as f64;
    let raw_ratio_b = arm_b_evals as f64 / denom_a;
    let ref_ab = arm_a_evals.max(arm_b_evals).max(e_floor);
    let raw_ratio_c = arm_c_evals as f64 / ref_ab.max(1) as f64;
    let transfer_excess_over_max_ab = arm_c_evals.saturating_sub(ref_ab);
    let zero_subsidy_contained = arm_c_evals <= ref_ab;
    let ref_a = if frozen_caps.is_some() {
        arm_a_evals
    } else {
        arm_a_evals.max(e_floor)
    };
    let hindsight_wake_parity_ok = arm_b_evals <= ref_a && arm_c_evals <= ref_a;
    AbstentionSafeEnvelopeMetrics {
        cap_b,
        cap_c,
        ref_ab,
        ref_a,
        raw_ratio_b,
        raw_ratio_c,
        transfer_excess_over_max_ab,
        zero_subsidy_contained,
        hindsight_wake_parity_ok,
    }
}

pub(super) fn run_paired_transfer_case_with_caps(
    task: &T4TaskPairSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    arm_a_override: Option<&TransferArmOutcome>,
    frozen_caps: Option<(u64, u64)>,
) -> PairedTransferCaseOutcome {
    let max_common_horizon = *COMMON_EVAL_HORIZONS
        .last()
        .unwrap_or(&COMMON_EVAL_WINDOW_TICKS);
    let common_stream = build_common_eval_stream(&task.target, seed, max_common_horizon);
    assert_ne!(common_stream.common_eval_seed, seed);

    let arm_a = match arm_a_override {
        Some(cached) => cached.clone(),
        None => run_arm_a_target(&task.target, spec, oracle, &common_stream, seed),
    };

    let growth_target = target_envelope_growth_config();
    let e_floor = match growth_target.diagnostic_law {
        DiagnosticLaw::PrequentialKt => {
            derived_active_target_eval_floor(&task.target, &growth_target)
        }
        DiagnosticLaw::LegacyFixedScaffolding => 0,
    };

    let src_a_entry = &source_cache[&SourceCacheKey::from_subtask(&task.source_a, seed)];
    let src_b_entry = task
        .source_b
        .as_ref()
        .map(|sb| &source_cache[&SourceCacheKey::from_subtask(sb, seed)]);

    let (lib_b, arm_b_sources, arm_b_consulted) =
        select_unrelated_library_with_sources(task, source_cache, seed);
    let cap_b = compute_abstention_safe_caps(arm_a.raw_total_node_evals, e_floor, frozen_caps);
    let arm_b = run_transferred_target_arm(
        &task.target,
        spec,
        oracle,
        &common_stream,
        seed,
        lib_b,
        cap_b,
    );

    let lib_c = if let Some(sb) = src_b_entry {
        let mut merged = src_a_entry.library.clone();
        merged
            .merge_from(&sb.library)
            .expect("merging Source A + Source B verified AxiomLibraries must preserve DAG");
        merged
    } else {
        src_a_entry.library.clone()
    };
    let cap_c = frozen_caps.map_or_else(
        || {
            arm_a
                .raw_total_node_evals
                .max(arm_b.raw_total_node_evals)
                .max(e_floor)
        },
        |(_, cap_c)| cap_c,
    );
    let arm_c = run_transferred_target_arm(
        &task.target,
        spec,
        oracle,
        &common_stream,
        seed,
        lib_c,
        cap_c,
    );

    let max_tick_diff = arm_a
        .ticks_total
        .abs_diff(arm_b.ticks_total)
        .max(arm_a.ticks_total.abs_diff(arm_c.ticks_total))
        .max(arm_a.ticks_total.abs_diff(task.target.horizon));

    let metrics = finalize_abstention_safe_metrics(
        arm_a.raw_total_node_evals,
        arm_b.raw_total_node_evals,
        arm_c.raw_total_node_evals,
        e_floor,
        frozen_caps,
    );
    let raw_ratio_b = metrics.raw_ratio_b;
    let raw_ratio_c = metrics.raw_ratio_c;
    let transfer_excess_over_max_ab = metrics.transfer_excess_over_max_ab;
    let zero_subsidy_contained = metrics.zero_subsidy_contained;
    let hindsight_wake_parity_ok = metrics.hindsight_wake_parity_ok;

    let source_raw_sum = src_a_entry
        .outcome
        .raw_total_node_evals
        .saturating_add(src_b_entry.map_or(0, |b| b.outcome.raw_total_node_evals));
    let cumulative_source_plus_target_evals =
        source_raw_sum.saturating_add(arm_c.raw_total_node_evals);
    let breakeven_family_size = if arm_a.raw_total_node_evals > arm_c.raw_total_node_evals {
        let saved = (arm_a.raw_total_node_evals - arm_c.raw_total_node_evals) as f64;
        Some(source_raw_sum as f64 / saved)
    } else {
        None
    };

    let common_stream_digest_identical = arm_a.common_digest == common_stream.stream_digest
        && arm_b.common_digest == common_stream.stream_digest
        && arm_c.common_digest == common_stream.stream_digest;

    let beats = |tc_opt: Option<u64>, other_opt: Option<u64>| -> bool {
        match (tc_opt, other_opt) {
            (Some(tc), Some(to)) => tc < to,
            (Some(_), None) => true,
            _ => false,
        }
    };
    let strict_beat_ab = beats(arm_c.t_lock, arm_a.t_lock) && beats(arm_c.t_lock, arm_b.t_lock);

    let horizon = task.target.horizon;
    let speedup_ac_ticks = arm_c.t_lock.map(|tc| {
        let ta = arm_a.t_lock.unwrap_or(horizon);
        ta as i64 - tc as i64
    });
    let speedup_bc_ticks = arm_c.t_lock.map(|tc| {
        let tb = arm_b.t_lock.unwrap_or(horizon);
        tb as i64 - tc as i64
    });

    let target_kt_regret_ca =
        arm_c.common_horizons[1].target_kt_bits - arm_a.common_horizons[1].target_kt_bits;
    let delta_l_ac = arm_a.common_horizons[1].l_total_bits - arm_c.common_horizons[1].l_total_bits;

    let two_family_composed = arm_c.active_distinct_source_families >= 2;
    let level2_promoted = arm_c.m4c.level2_promotions_committed >= 1
        && arm_c.active_max_reuse_depth >= 2
        && arm_c.level2_min_net_savings_bits.is_some_and(|b| b > 0.0);

    let regression = |ta_opt: Option<u64>, t_arm_opt: Option<u64>| -> u64 {
        match (ta_opt, t_arm_opt) {
            (Some(ta), Some(tb)) => tb.saturating_sub(ta),
            (Some(ta), None) => horizon.saturating_sub(ta),
            _ => 0,
        }
    };
    let arm_b_t_lock_regression = regression(arm_a.t_lock, arm_b.t_lock);
    let arm_c_t_lock_regression = regression(arm_a.t_lock, arm_c.t_lock);

    PairedTransferCaseOutcome {
        task_id: task.id.clone(),
        family: task.family,
        width_bits: task.width.bits(),
        regime: task.regime,
        seed,
        horizon,
        source_a: src_a_entry.outcome.clone(),
        source_b: src_b_entry.map(|b| b.outcome.clone()),
        arm_b_sources: Some(arm_b_sources),
        arm_b_consulted: Some(arm_b_consulted),
        arm_b_unrelated_retired: arm_b.unrelated_entries_retired,
        arm_c_unrelated_retired: arm_c.unrelated_entries_retired,
        arm_a,
        arm_b,
        arm_c,
        max_tick_diff,
        raw_ratio_b,
        raw_ratio_c,
        transfer_excess_over_max_ab,
        zero_subsidy_contained,
        hindsight_wake_parity_ok,
        cumulative_source_plus_target_evals,
        breakeven_family_size,
        common_stream_digest_identical,
        speedup_ac_ticks,
        speedup_bc_ticks,
        strict_beat_ab,
        target_kt_regret_ca,
        delta_l_ac,
        two_family_composed,
        level2_promoted,
        arm_b_t_lock_regression,
        arm_c_t_lock_regression,
    }
}

/// Supported target-envelope intervention factors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetEnvelopeFactor {
    /// Canonical equal-compute runner identity.
    Identity,
    /// Double the two frozen canonical references.
    Double,
}

impl TargetEnvelopeFactor {
    const fn multiplier(self) -> u64 {
        match self {
            Self::Identity => 1,
            Self::Double => 2,
        }
    }
}

/// Exact failure when frozen references cannot define a usable intervention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetEnvelopeError {
    /// Arm A's raw work is the denominator/reference for Arm B and must be nonzero.
    ZeroArmAReference,
    /// Scaling one of the frozen references overflowed `u64`.
    CapOverflow {
        arm: &'static str,
        reference: u64,
        factor: u64,
    },
}

impl fmt::Display for TargetEnvelopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroArmAReference => {
                f.write_str("target envelope requires a nonzero frozen Arm A reference")
            }
            Self::CapOverflow {
                arm,
                reference,
                factor,
            } => write!(
                f,
                "target envelope {arm} cap overflow: reference {reference} * factor {factor}"
            ),
        }
    }
}

impl std::error::Error for TargetEnvelopeError {}

/// Frozen canonical references and the resulting B/C target caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenTargetEnvelopeCaps {
    pub raw_a1: u64,
    pub raw_b1: u64,
    pub factor: u64,
    pub arm_b_reference: u64,
    pub arm_b_cap: u64,
    pub arm_c_reference: u64,
    pub arm_c_cap: u64,
}

/// Transferred target arm identified in cap/work telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetEnvelopeArm {
    B,
    C,
}

/// Observable applied cap and work for one transferred target arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetEnvelopeArmObservation {
    pub arm: TargetEnvelopeArm,
    pub requested_cap: u64,
    pub actual_cap: Option<u64>,
    pub actual_work: u64,
    pub equal_compute_reference: u64,
    pub requested_cap_excess_over_equal_compute: u64,
    pub actual_cap_excess_over_equal_compute: Option<u64>,
    pub work_excess_over_equal_compute: u64,
    pub cap_overrun: Option<u64>,
}

/// Applied cap telemetry for A/B/C in one paired run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedTargetEnvelopeObservation {
    pub caps: FrozenTargetEnvelopeCaps,
    pub arm_a_actual_work: u64,
    pub arm_b: TargetEnvelopeArmObservation,
    pub arm_c: TargetEnvelopeArmObservation,
}

/// One canonical/intervention pair with frozen caps and actual applied work telemetry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedTargetEnvelopeIntervention {
    pub baseline: PairedTransferCaseOutcome,
    pub intervention: PairedTransferCaseOutcome,
    pub baseline_observation: PairedTargetEnvelopeObservation,
    pub intervention_observation: PairedTargetEnvelopeObservation,
}

/// Derives B/C caps exactly from the frozen canonical A/B references.
///
/// A zero `Arm A` reference is unusable because it defines both the Arm B cap and all
/// A-normalized paired metrics. A zero Arm B result remains usable because the Arm C reference is
/// `max(raw_A1, raw_B1)`.
///
/// # Errors
///
/// Returns an explicit error for a zero Arm A reference or arithmetic overflow.
pub fn derive_frozen_target_envelope_caps(
    raw_a1: u64,
    raw_b1: u64,
    factor: TargetEnvelopeFactor,
) -> Result<FrozenTargetEnvelopeCaps, TargetEnvelopeError> {
    if raw_a1 == 0 {
        return Err(TargetEnvelopeError::ZeroArmAReference);
    }
    let factor = factor.multiplier();
    let arm_b_reference = raw_a1;
    let arm_c_reference = raw_a1.max(raw_b1);
    let arm_b_cap =
        arm_b_reference
            .checked_mul(factor)
            .ok_or(TargetEnvelopeError::CapOverflow {
                arm: "B",
                reference: arm_b_reference,
                factor,
            })?;
    let arm_c_cap =
        arm_c_reference
            .checked_mul(factor)
            .ok_or(TargetEnvelopeError::CapOverflow {
                arm: "C",
                reference: arm_c_reference,
                factor,
            })?;
    Ok(FrozenTargetEnvelopeCaps {
        raw_a1,
        raw_b1,
        factor,
        arm_b_reference,
        arm_b_cap,
        arm_c_reference,
        arm_c_cap,
    })
}

fn observe_arm(
    arm: TargetEnvelopeArm,
    requested_cap: u64,
    outcome: &TransferArmOutcome,
    equal_compute_reference: u64,
) -> TargetEnvelopeArmObservation {
    let actual_cap = outcome
        .target
        .as_ref()
        .and_then(|target| target.episode_envelope_cap);
    TargetEnvelopeArmObservation {
        arm,
        requested_cap,
        actual_cap,
        actual_work: outcome.raw_total_node_evals,
        equal_compute_reference,
        requested_cap_excess_over_equal_compute: requested_cap
            .saturating_sub(equal_compute_reference),
        actual_cap_excess_over_equal_compute: actual_cap
            .map(|cap| cap.saturating_sub(equal_compute_reference)),
        work_excess_over_equal_compute: outcome
            .raw_total_node_evals
            .saturating_sub(equal_compute_reference),
        cap_overrun: actual_cap.map(|cap| outcome.raw_total_node_evals.saturating_sub(cap)),
    }
}

fn observe_pair(
    outcome: &PairedTransferCaseOutcome,
    caps: FrozenTargetEnvelopeCaps,
) -> PairedTargetEnvelopeObservation {
    PairedTargetEnvelopeObservation {
        caps,
        arm_a_actual_work: outcome.arm_a.raw_total_node_evals,
        arm_b: observe_arm(
            TargetEnvelopeArm::B,
            caps.arm_b_cap,
            &outcome.arm_b,
            caps.arm_b_reference,
        ),
        arm_c: observe_arm(
            TargetEnvelopeArm::C,
            caps.arm_c_cap,
            &outcome.arm_c,
            caps.arm_c_reference,
        ),
    }
}

/// Runs the canonical baseline, freezes `raw_A1`/`raw_B1`, and reruns B/C at the
/// requested target-envelope factor while preserving A, source libraries, stream, horizon,
/// learner decisions, and all canonical scoring fields.
///
/// The identity factor returns an exact clone of the canonical result instead of rerunning B/C.
/// The double factor never derives `C2` from the relaxed B result.
pub fn run_paired_target_envelope_intervention(
    task: &T4TaskPairSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    factor: TargetEnvelopeFactor,
) -> Result<PairedTargetEnvelopeIntervention, TargetEnvelopeError> {
    let baseline = super::run_paired_transfer_case(task, spec, oracle, seed, source_cache, None);
    run_paired_target_envelope_intervention_from_baseline(
        task,
        spec,
        oracle,
        baseline,
        source_cache,
        factor,
    )
}

/// Applies one target-envelope intervention to an already-computed canonical baseline.
///
/// Diagnostic batches use this entry point to retain the single canonical A/B/C trajectory and
/// hoisted source cache, avoiding a redundant baseline run when collecting multiple factors.
pub fn run_paired_target_envelope_intervention_from_baseline(
    task: &T4TaskPairSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    baseline: PairedTransferCaseOutcome,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    factor: TargetEnvelopeFactor,
) -> Result<PairedTargetEnvelopeIntervention, TargetEnvelopeError> {
    let seed = baseline.seed;
    let baseline_caps = derive_frozen_target_envelope_caps(
        baseline.arm_a.raw_total_node_evals,
        baseline.arm_b.raw_total_node_evals,
        TargetEnvelopeFactor::Identity,
    )?;
    let intervention_caps = derive_frozen_target_envelope_caps(
        baseline.arm_a.raw_total_node_evals,
        baseline.arm_b.raw_total_node_evals,
        factor,
    )?;
    let intervention = if factor == TargetEnvelopeFactor::Identity {
        baseline.clone()
    } else {
        run_paired_transfer_case_with_caps(
            task,
            spec,
            oracle,
            seed,
            source_cache,
            Some(&baseline.arm_a),
            Some((intervention_caps.arm_b_cap, intervention_caps.arm_c_cap)),
        )
    };
    Ok(PairedTargetEnvelopeIntervention {
        baseline_observation: observe_pair(&baseline, baseline_caps),
        intervention_observation: observe_pair(&intervention, intervention_caps),
        baseline,
        intervention,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_envelope_caps_reject_zero_and_overflow_without_saturating() {
        assert_eq!(
            derive_frozen_target_envelope_caps(0, 3, TargetEnvelopeFactor::Double),
            Err(TargetEnvelopeError::ZeroArmAReference)
        );
        assert_eq!(
            derive_frozen_target_envelope_caps(u64::MAX, 3, TargetEnvelopeFactor::Double),
            Err(TargetEnvelopeError::CapOverflow {
                arm: "B",
                reference: u64::MAX,
                factor: 2,
            })
        );
        assert_eq!(
            derive_frozen_target_envelope_caps(7, u64::MAX, TargetEnvelopeFactor::Double),
            Err(TargetEnvelopeError::CapOverflow {
                arm: "C",
                reference: u64::MAX,
                factor: 2,
            })
        );
    }

    #[test]
    fn target_envelope_caps_freeze_both_canonical_references() {
        let caps = derive_frozen_target_envelope_caps(7, 11, TargetEnvelopeFactor::Double).unwrap();
        assert_eq!(caps.arm_b_reference, 7);
        assert_eq!(caps.arm_b_cap, 14);
        assert_eq!(caps.arm_c_reference, 11);
        assert_eq!(caps.arm_c_cap, 22);

        let zero_b =
            derive_frozen_target_envelope_caps(7, 0, TargetEnvelopeFactor::Double).unwrap();
        assert_eq!(zero_b.arm_c_reference, 7);
        assert_eq!(zero_b.arm_c_cap, 14);
    }

    #[test]
    fn derived_active_target_eval_floor_and_abstention_safe_envelope_behave_per_dr66d() {
        let tasks = crate::harness::t4_tasks::t4_task_registry();
        let spatial_k1 = tasks
            .iter()
            .find(|t| t.id == "T4:SpatialCA:k1:clean")
            .unwrap();
        let spatial_k2 = tasks
            .iter()
            .find(|t| t.id == "T4:SpatialCA:k2:clean")
            .unwrap();
        let l2_k1 = tasks
            .iter()
            .find(|t| t.id == "T4:Level2Composite:k1:clean")
            .unwrap();
        let l2_k2 = tasks
            .iter()
            .find(|t| t.id == "T4:Level2Composite:k2:clean")
            .unwrap();

        let growth_none = GrowthConfig::default();
        let growth_cons = GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..growth_none
        };
        let expected_search_k1 = 3 * 128 * 14 * (6 + 5 + 2 * 3);
        let expected_search_k2 = 3 * 128 * 14 * (6 + 5 + 2 * 7);
        let expected_r3_p1 = (1 + spatial_k1.target.horizon / 512) * 15 * 14;
        let expected_r3_p3 = (1 + l2_k1.target.horizon / 512) * 33 * 32;

        let spatial_search_ports = usize::from(
            spatial_k1
                .target
                .build_clean_generator()
                .unwrap()
                .channels(),
        )
        .max(spatial_k1.target.target_ports.len()) as u64;
        let l2_search_ports = usize::from(l2_k1.target.build_clean_generator().unwrap().channels())
            .max(l2_k1.target.target_ports.len()) as u64;
        assert!(spatial_search_ports > 1);

        // k = 1, P_act = 1, P_search = channels: rate(1) = 1 + 2*1 = 3.
        assert_eq!(
            derived_active_target_eval_floor(&spatial_k1.target, &growth_none),
            spatial_k1.target.horizon * 14 * 3 + spatial_search_ports * expected_search_k1
        );
        assert_eq!(
            derived_active_target_eval_floor(&spatial_k1.target, &growth_cons),
            spatial_k1.target.horizon * 14 * 3
                + expected_r3_p1
                + spatial_search_ports * expected_search_k1
        );
        // k = 2, P_act = 1: C(2) = 3 -> rate(2) = 7.
        assert_eq!(
            derived_active_target_eval_floor(&spatial_k2.target, &growth_cons),
            spatial_k2.target.horizon * 14 * 7
                + expected_r3_p1
                + spatial_search_ports * expected_search_k2
        );
        // k = 1, P_act = 3 and k = 2, P_act = 3: N_act = max_nodes = 32, E_search scales by search_ports.
        assert_eq!(
            derived_active_target_eval_floor(&l2_k1.target, &growth_cons),
            l2_k1.target.horizon * 32 * 3 + expected_r3_p3 + l2_search_ports * expected_search_k1
        );
        assert_eq!(
            derived_active_target_eval_floor(&l2_k2.target, &growth_cons),
            l2_k2.target.horizon * 32 * 7 + expected_r3_p3 + l2_search_ports * expected_search_k2
        );

        // k = 4 (C=15, W_diag=128) and k = 8 (C=1 algebraic vs C=8 sampled override, W_diag=256).
        let mut sub_k4 = spatial_k1.target.clone();
        sub_k4.width = crate::substrate::Width::new(4).unwrap();
        let search_k4 = spatial_search_ports * (3 * 256 * 14 * (6 + 5 + 2 * 31));
        assert_eq!(
            derived_active_target_eval_floor(&sub_k4, &growth_cons),
            sub_k4.horizon * 14 * 31 + expected_r3_p1 + search_k4
        );
        let mut sub_k8 = spatial_k1.target.clone();
        sub_k8.width = crate::substrate::Width::new(8).unwrap();
        let search_k8_alg = spatial_search_ports * (3 * 512 * 14 * (6 + 5 + 2 * 3));
        assert_eq!(
            derived_active_target_eval_floor_with_mode(
                &sub_k8,
                &growth_cons,
                SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
            ),
            sub_k8.horizon * 14 * 3 + expected_r3_p1 + search_k8_alg
        );
        let search_k8_sampled = spatial_search_ports * (3 * 512 * 14 * (6 + 5 + 2 * 17));
        assert_eq!(
            derived_active_target_eval_floor_with_mode(
                &sub_k8,
                &growth_cons,
                SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
            ),
            sub_k8.horizon * 14 * 17 + expected_r3_p1 + search_k8_sampled
        );

        let clamped = GrowthConfig {
            max_nodes: 8,
            ..growth_none
        };
        let clamped_search = spatial_search_ports * (3 * 128 * 8 * (6 + 5 + 2 * 3));
        assert_eq!(
            derived_active_target_eval_floor(&spatial_k1.target, &clamped),
            spatial_k1.target.horizon * 8 * 3 + clamped_search
        );

        // Arm A abstains (0 evals), Arm B/C operate within e_floor = 172_032.
        let abstain = finalize_abstention_safe_caps_check(0, 90_000, 120_000, 172_032, None);
        assert_eq!(abstain.cap_b, 172_032);
        assert_eq!(abstain.cap_c, 172_032);
        assert_eq!(abstain.ref_ab, 172_032);
        assert_eq!(abstain.ref_a, 172_032);
        assert!(abstain.zero_subsidy_contained);
        assert_eq!(abstain.transfer_excess_over_max_ab, 0);
        assert!(abstain.hindsight_wake_parity_ok);
        assert!((abstain.raw_ratio_c - (120_000.0 / 172_032.0)).abs() <= 1e-12);

        // Active Arm A above e_floor collapses identically to max(raw_A, raw_B).
        let active = finalize_abstention_safe_caps_check(300_000, 250_000, 220_000, 172_032, None);
        assert_eq!(active.cap_b, 300_000);
        assert_eq!(active.cap_c, 300_000);
        assert_eq!(active.ref_ab, 300_000);
        assert_eq!(active.ref_a, 300_000);
        assert!(active.zero_subsidy_contained);
        assert!(active.hindsight_wake_parity_ok);
    }

    fn finalize_abstention_safe_caps_check(
        a: u64,
        b: u64,
        c: u64,
        e_floor: u64,
        frozen: Option<(u64, u64)>,
    ) -> AbstentionSafeEnvelopeMetrics {
        finalize_abstention_safe_metrics(a, b, c, e_floor, frozen)
    }
}
