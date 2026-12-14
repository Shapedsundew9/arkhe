//! Locked Milestone M5 task registry (`DR #67`, `docs/milestone_5_plan.md` §4.1).
//!
//! Filters the canonical harness registries ([`crate::harness::width_tasks`],
//! [`crate::harness::trunc_transfer`]) into the exact pre-registered primary and
//! non-gating characterization cells for `G5.3a`, `G5.3b`, `G5.4`, `G5.5`, and `k = 8` audit.

use crate::harness::t4_tasks::T4Regime;
use crate::harness::trunc_transfer::{TruncTransferTaskSpec, trunc_transfer_tasks};
use crate::harness::width_tasks::{
    W2TaskFamily, W2TaskSpec, WidthTaskFamily, WidthTaskSpec, g53b_ablation_tasks, k8_audit_tasks,
    w1_factorial_tasks, w2_heterogeneous_tasks,
};

/// Locked `G5.3b` task specification paired with primary-vs-characterization flag.
#[derive(Clone, Debug)]
pub struct LockedG53bTask {
    pub spec: WidthTaskSpec,
    pub is_primary: bool,
}

/// Locked `G5.5` W2 task specification paired with primary-vs-characterization flag.
#[derive(Clone, Debug)]
pub struct LockedG55Task {
    pub spec: W2TaskSpec,
    pub is_primary: bool,
}

/// Returns the `24` primary gated `G5.3a` W1 factorial tasks (`12` Clean + `12` `coupled_noisy`).
///
/// Excludes `indep_bit_noisy`, `T3b_CounterModN:k4/k8`, `T3c_LFSR:k4/k8`, and `k = 2`
/// `{T1_Affine, T2_DelayedAffine, T2_CrossLinear, T3b_CounterPow2, T3b_CounterModN}` per `DR #67`.
#[must_use]
pub fn g53a_locked_tasks() -> Vec<WidthTaskSpec> {
    w1_factorial_tasks()
        .into_iter()
        .filter(|t| {
            // `include_baselines` is true strictly for `"clean"` and `"coupled_noisy"`.
            t.include_baselines
                && match t.width.bits() {
                    2 => matches!(
                        t.family,
                        WidthTaskFamily::T3aSpatialCa | WidthTaskFamily::T3cLfsr
                    ),
                    4 | 8 => matches!(
                        t.family,
                        WidthTaskFamily::T1Affine
                            | WidthTaskFamily::T2DelayedAffine
                            | WidthTaskFamily::T2CrossLinear
                            | WidthTaskFamily::T3bCounterPow2
                            | WidthTaskFamily::T3aSpatialCa
                    ),
                    _ => false,
                }
        })
        .collect()
}

/// Returns the `16` locked `G5.3b` tasks (`14` primary = `7` Clean + `7` Noisy; `2` characterization).
///
/// Excludes `T3b_CounterModN` per `DR #67`; marks `T2_MultiView:k4:{clean,coupled_noisy}` as
/// non-gating Rule-11 characterization (`is_primary: false`).
#[must_use]
pub fn g53b_locked_tasks() -> Vec<LockedG53bTask> {
    g53b_ablation_tasks()
        .into_iter()
        .filter_map(|spec| {
            let bits = spec.width.bits();
            match (bits, spec.family) {
                (
                    4,
                    WidthTaskFamily::T1Affine
                    | WidthTaskFamily::T2DelayedAffine
                    | WidthTaskFamily::T3aSpatialCa,
                )
                | (
                    8,
                    WidthTaskFamily::T1Affine
                    | WidthTaskFamily::T2DelayedAffine
                    | WidthTaskFamily::T2MultiView
                    | WidthTaskFamily::T3aSpatialCa,
                ) => Some(LockedG53bTask {
                    spec,
                    is_primary: true,
                }),
                (4, WidthTaskFamily::T2MultiView) => Some(LockedG53bTask {
                    spec,
                    is_primary: false,
                }),
                _ => None,
            }
        })
        .collect()
}

/// Returns the `2` locked Clean `G5.4` `TRUNC` transfer tasks (`RhythmRecombination:k4->k1`, `k8->k1`).
#[must_use]
pub fn g54_locked_tasks() -> Vec<TruncTransferTaskSpec> {
    trunc_transfer_tasks()
        .into_iter()
        .filter(|t| {
            t.regime == T4Regime::Clean
                && t.family_label == "RhythmRecombination"
                && t.dst_width.bits() == 1
                && matches!(t.src_width.bits(), 4 | 8)
        })
        .collect()
}

/// Returns the `11` locked `G5.5` W2 tasks (`4` primary + `7` non-gating characterization per `DR #67` §5.3 Opt A).
#[must_use]
pub fn g55_locked_tasks() -> Vec<LockedG55Task> {
    w2_heterogeneous_tasks()
        .into_iter()
        .filter_map(|spec| {
            let k_lo = spec.k_lo.bits();
            let k_hi = spec.k_hi.bits();
            let clean = spec.noise.is_clean();
            let is_primary = matches!(
                (spec.family, k_lo, k_hi, clean),
                (W2TaskFamily::WideToNarrowTrunc, 1, 4, true)
                    | (W2TaskFamily::WideToNarrowTrunc, 2, 4, true)
                    | (W2TaskFamily::WideToNarrowTrunc, 2, 8, true | false)
            );
            if is_primary {
                return Some(LockedG55Task {
                    spec,
                    is_primary: true,
                });
            }
            let is_char = matches!(
                (spec.family, k_lo, k_hi, clean),
                (W2TaskFamily::NarrowToWideExt, 1, 4, true)
                    | (W2TaskFamily::NarrowToWideExt, 2, 8, true | false)
                    | (W2TaskFamily::MultiChannelMixedBank, 1, 4, true)
                    | (W2TaskFamily::MultiChannelMixedBank, 2, 8, true | false)
                    | (W2TaskFamily::WideToNarrowTrunc, 2, 4, false)
            );
            is_char.then_some(LockedG55Task {
                spec,
                is_primary: false,
            })
        })
        .collect()
}

/// Returns the `4` locked `k = 8` exact algebraic vs sampled sensitivity audit tasks (`UMQ-4`).
#[must_use]
pub fn k8_audit_locked_tasks() -> Vec<WidthTaskSpec> {
    k8_audit_tasks()
}
