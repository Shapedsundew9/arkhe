//! Milestone M4c `T4` task-family registry and Phase 1 exploratory census runners (Charter §5.3, §7).
//!
//! Defines all 5 `T4` task families across `k in {1, 2}` and `Clean` ($\varepsilon = 0.0$) vs
//! `Noisy` ($\varepsilon = 0.05$) regimes:
//! 1. `T4_RhythmRecombination`
//! 2. `T4_SharedTapLfsr`
//! 3. `T4_SpatialCA` (using `T3a_SpatialCA`)
//! 4. `T4_Level2Composite` (two disjoint source tasks -> composite target)
//! 5. `T4_UnrelatedControl` (structurally disjoint source -> target)

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::baselines::PredictorBaseline;
use crate::config::CliffCountersSummary;
use crate::env::tiers::SpatialCaRule;
use crate::env::{
    DEFAULT_MAX_EXPORT_STATES, EpsilonMachineScope, FiniteStateGenerator, FiniteStateSpec,
    GeneratorConfig, GeneratorError, LfsrStage, MultiChannelProductGenerator, NoiseError,
    NoiseModel, NoiseModelIdentity, NoisyEnvironment, SpecExportError, TierGenerator,
};
use crate::harness::oracle::{PortLanguageOracle, label_learner_oracle};
use crate::rng::SeedBank;
use crate::stats::GateRegime;
use crate::structural::proof_checker::{
    ProofBudget, check_equivalence_certificate, verify_axiom_library,
};
use crate::structural::{
    ArkheLearner, ConsolidationTelemetry, EconomyConfig, ExplorerConfig, GrowthConfig,
    SleepSchedule, derived_wake_sleep_windows,
};
use crate::substrate::{Width, WireDelayMode};

/// Default episode horizon $T_{\text{total}}$ for M4c `T4` source and target runs (`DEFAULT_M4A_HORIZON`).
pub const DEFAULT_T4_HORIZON: u64 = 8_000;
/// Default stationary substitution noise rate $\varepsilon = 0.05$ for `Noisy` strata.
pub const DEFAULT_T4_NOISE_EPSILON: f64 = 0.05;

/// Benchmark family in Milestone M4c (`T4` / `H8`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum T4Family {
    /// Multi-channel lag-redundant periodic motifs recombined onto shifted/coupled channels.
    RhythmRecombination,
    /// Shared 2-tap linear parity/modular sub-block reused inside higher-tap cross-channel recurrence.
    SharedTapLfsr,
    /// Spatially presented 1D cellular automaton (`T3a_SpatialCA`) -> shifted/gated unseen CA rule.
    SpatialCa,
    /// Two disjoint source families (`M_1`, `M_2`) composed through a shared interface.
    Level2Composite,
    /// Structurally disjoint source paired with an unrelated target (retirement & negative-transfer control).
    UnrelatedControl,
}

impl T4Family {
    /// All 5 `T4` families in canonical registry order.
    pub const ALL: [Self; 5] = [
        Self::RhythmRecombination,
        Self::SharedTapLfsr,
        Self::SpatialCa,
        Self::Level2Composite,
        Self::UnrelatedControl,
    ];

    /// Stable canonical family name matching the Milestone M4c plan.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RhythmRecombination => "T4_RhythmRecombination",
            Self::SharedTapLfsr => "T4_SharedTapLfsr",
            Self::SpatialCa => "T4_SpatialCA",
            Self::Level2Composite => "T4_Level2Composite",
            Self::UnrelatedControl => "T4_UnrelatedControl",
        }
    }
}

/// Noise stratum (`Clean` vs `Noisy`, never pooled under `StratifiedGateAudit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum T4Regime {
    /// Noiseless ground truth ($\varepsilon = 0.0$).
    Clean,
    /// Declared substitution noise ($\varepsilon = 0.05$).
    Noisy,
}

impl T4Regime {
    /// Canonical lowercase regime tag.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Noisy => "noisy",
        }
    }

    /// Converts to [`GateRegime`] for stratified audit reporting.
    #[must_use]
    pub const fn to_gate_regime(self) -> GateRegime {
        match self {
            Self::Clean => GateRegime::Clean,
            Self::Noisy => GateRegime::Noisy,
        }
    }
}

/// Combinational + delay target rule combining independent driver channels for `T4` targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum T4TargetCombiner {
    /// Emits `[d0(t), d1(t), d0(t - lag_0) + d1(t - lag_1) mod 2^k]`.
    DelayedSumPair { lag_0: usize, lag_1: usize },
    /// Emits `[d0(t), d1(t), d0(t - tap_a) + d0(t - tap_b) + d1(t - ch1_lag) mod 2^k]`.
    SharedTapPlusChannel {
        tap_a: usize,
        tap_b: usize,
        ch1_lag: usize,
    },
    /// Emits `[d0(t), d1(t), w(t - tap_a) + w(t - tap_b) mod 2^k]` where `w(t) = d0(t) + Eqz(d1(t))`.
    Level2AddEqzDelay { tap_a: usize, tap_b: usize },
    /// Two-stage delayed rhythm combiner: `w(t) = d0(t - tap_a) + d0(t - tap_b)`,
    /// `ch2(t) = Eqz(w(t - 1)) + d1(t - ch1_lag) mod 2^k`.
    TwoStageDelayedRhythm {
        tap_a: usize,
        tap_b: usize,
        ch1_lag: usize,
    },
    /// Two-stage multiplicative delay combiner (disjoint from `AddEqz` CA rules):
    /// `w(t) = d0(t) * d1(t)`, `ch2(t) = w(t - tap_a) + w(t - tap_b) mod 2^k`.
    TwoStageMulDelay { tap_a: usize, tap_b: usize },
    /// Two-stage additive delay combiner (disjoint from `AddEqz` CA rules):
    /// `w(t) = d0(t - tap_a) + d0(t - tap_b)`, `ch2(t) = w(t - 1) + d1(t - ch1_lag) mod 2^k`.
    TwoStageAddDelay {
        tap_a: usize,
        tap_b: usize,
        ch1_lag: usize,
    },
    /// Single-driver two-tap linear sum: `out(t) = d0(t - tap_a) + d0(t - tap_b) mod 2^k`.
    TapSum { tap_a: usize, tap_b: usize },
    /// Single-driver `AddEqz` kernel: `out(t) = d0(t - lag_a) + Eqz(d0(t - lag_b)) mod 2^k`.
    AddEqz { lag_a: usize, lag_b: usize },
    /// Two-input nonlinear CA neighbourhood kernel:
    /// `out(t) = d0(t - lag_a) * Eqz(d1(t - lag_b)) mod 2^k`.
    CaMulEqz { lag_a: usize, lag_b: usize },
    /// Outer-neighbour extension of `CaMulEqz`:
    /// `out(t) = (d0(t - lag_a) * Eqz(d1(t - lag_b))) + d0(t - outer_lag) mod 2^k`.
    CaMulEqzOuter {
        lag_a: usize,
        lag_b: usize,
        outer_lag: usize,
    },
    /// Level-2 composition of `shared_tap_lfsr` (`M1(u) = u(t - 2) + u(t - 4)`)
    /// and `modular_eqz_delay` (`M2(v) = v(t - 1) + Eqz(v(t - 3))`).
    Level2TapSumPlusAddEqz,
    /// Sequential Level-2 composition `M2(M1(d0, d1))` where `M1(u, v) = u(t-2) * Eqz(v(t-3))`
    /// (`spatial_ca_kernel`) and `M2(z) = z(t-1) + z(t-3)` in palette body (`shared_tap_lfsr`),
    /// yielding `d0(t-3)*Eqz(d1(t-4)) + d0(t-5)*Eqz(d1(t-6))`.
    Level2SeqCaTapSum,
}

impl T4TargetCombiner {
    /// Declares which primitive driver inputs feed the combiner output.
    #[must_use]
    pub const fn driver_dependency_flags(self) -> [bool; 2] {
        match self {
            Self::TapSum { .. } | Self::AddEqz { .. } => [true, false],
            _ => [true, true],
        }
    }

    const fn max_delay(self) -> usize {
        match self {
            Self::DelayedSumPair { lag_0, lag_1 } => {
                if lag_0 > lag_1 {
                    lag_0
                } else {
                    lag_1
                }
            }
            Self::SharedTapPlusChannel {
                tap_a,
                tap_b,
                ch1_lag,
            } => {
                let m = if tap_a > tap_b { tap_a } else { tap_b };
                if m > ch1_lag { m } else { ch1_lag }
            }
            Self::Level2AddEqzDelay { tap_a, tap_b } | Self::TwoStageMulDelay { tap_a, tap_b } => {
                if tap_a > tap_b {
                    tap_a
                } else {
                    tap_b
                }
            }
            Self::TwoStageDelayedRhythm {
                tap_a,
                tap_b,
                ch1_lag,
            }
            | Self::TwoStageAddDelay {
                tap_a,
                tap_b,
                ch1_lag,
            } => {
                let m = if tap_a > tap_b { tap_a } else { tap_b };
                let m = m.saturating_add(1);
                if m > ch1_lag { m } else { ch1_lag }
            }
            Self::TapSum { tap_a, tap_b }
            | Self::AddEqz {
                lag_a: tap_a,
                lag_b: tap_b,
            }
            | Self::CaMulEqz {
                lag_a: tap_a,
                lag_b: tap_b,
            } => {
                if tap_a > tap_b {
                    tap_a
                } else {
                    tap_b
                }
            }
            Self::CaMulEqzOuter {
                lag_a,
                lag_b,
                outer_lag,
            } => {
                let m = if lag_a > lag_b { lag_a } else { lag_b };
                if m > outer_lag { m } else { outer_lag }
            }
            Self::Level2TapSumPlusAddEqz => 4,
            Self::Level2SeqCaTapSum => 6,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval(
        self,
        width: Width,
        hist_0: &VecDeque<u64>,
        hist_1: &VecDeque<u64>,
        hist_w: &VecDeque<u64>,
        max_delay: usize,
        d0: u64,
        d1: u64,
    ) -> (u64, u64) {
        let at = |hist: &VecDeque<u64>, cur: u64, lag: usize| -> u64 {
            if lag == 0 { cur } else { hist[max_delay - lag] }
        };
        match self {
            Self::DelayedSumPair { lag_0, lag_1 } => {
                let w_now = width.add(d0, width.eqz(d1));
                let ch2 = width.add(at(hist_0, d0, lag_0), at(hist_1, d1, lag_1));
                (w_now, ch2)
            }
            Self::SharedTapPlusChannel {
                tap_a,
                tap_b,
                ch1_lag,
            } => {
                let w_now = width.add(d0, width.eqz(d1));
                let sub = width.add(at(hist_0, d0, tap_a), at(hist_0, d0, tap_b));
                let ch2 = width.add(sub, at(hist_1, d1, ch1_lag));
                (w_now, ch2)
            }
            Self::Level2AddEqzDelay { tap_a, tap_b } => {
                let w_now = width.add(d0, width.eqz(d1));
                let ch2 = width.add(at(hist_w, w_now, tap_a), at(hist_w, w_now, tap_b));
                (w_now, ch2)
            }
            Self::TwoStageDelayedRhythm {
                tap_a,
                tap_b,
                ch1_lag,
            } => {
                let w_now = width.add(at(hist_0, d0, tap_a), at(hist_0, d0, tap_b));
                let ch2 = width.add(width.eqz(at(hist_w, w_now, 1)), at(hist_1, d1, ch1_lag));
                (w_now, ch2)
            }
            Self::TwoStageMulDelay { tap_a, tap_b } => {
                let w_now = width.mul(d0, d1);
                let ch2 = width.add(at(hist_w, w_now, tap_a), at(hist_w, w_now, tap_b));
                (w_now, ch2)
            }
            Self::TwoStageAddDelay {
                tap_a,
                tap_b,
                ch1_lag,
            } => {
                let w_now = width.add(at(hist_0, d0, tap_a), at(hist_0, d0, tap_b));
                let ch2 = width.add(at(hist_w, w_now, 1), at(hist_1, d1, ch1_lag));
                (w_now, ch2)
            }
            Self::TapSum { tap_a, tap_b } => {
                let ch_out = width.add(at(hist_0, d0, tap_a), at(hist_0, d0, tap_b));
                (0, ch_out)
            }
            Self::AddEqz { lag_a, lag_b } => {
                let ch_out = width.add(at(hist_0, d0, lag_a), width.eqz(at(hist_0, d0, lag_b)));
                (0, ch_out)
            }
            Self::CaMulEqz { lag_a, lag_b } => {
                let prod = width.mul(at(hist_0, d0, lag_a), width.eqz(at(hist_1, d1, lag_b)));
                (0, prod)
            }
            Self::CaMulEqzOuter {
                lag_a,
                lag_b,
                outer_lag,
            } => {
                let prod = width.mul(at(hist_0, d0, lag_a), width.eqz(at(hist_1, d1, lag_b)));
                (0, width.add(prod, at(hist_0, d0, outer_lag)))
            }
            Self::Level2TapSumPlusAddEqz => {
                let m1 = width.add(at(hist_0, d0, 2), at(hist_0, d0, 4));
                let m2 = width.add(at(hist_1, d1, 1), width.eqz(at(hist_1, d1, 4)));
                (0, width.add(m1, m2))
            }
            Self::Level2SeqCaTapSum => {
                let t1 = width.mul(at(hist_0, d0, 3), width.eqz(at(hist_1, d1, 4)));
                let t3 = width.mul(at(hist_0, d0, 5), width.eqz(at(hist_1, d1, 6)));
                (0, width.add(t1, t3))
            }
        }
    }
}

/// One independent driver+combiner instance inside [`T4GeneratorSpec::MultiComposedTarget`].
mod generators;
pub use generators::*;

mod specs;
pub use specs::*;
