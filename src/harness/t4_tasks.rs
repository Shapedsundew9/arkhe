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

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::tiers::SpatialCaRule;
use crate::env::{
    DEFAULT_MAX_EXPORT_STATES, EpsilonMachineScope, FiniteStateGenerator, FiniteStateSpec,
    GeneratorConfig, GeneratorError, LfsrStage, MultiChannelProductGenerator, NoiseError,
    NoiseModel, NoisyEnvironment, SpecExportError, TierGenerator,
};
use crate::harness::oracle::{PortLanguageOracle, label_learner_oracle};
use crate::rng::SeedBank;
use crate::stats::GateRegime;
use crate::structural::proof_checker::{
    ProofBudget, ProofOutcome, check_equivalence_certificate, verify_axiom_library,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposedInstanceSpec {
    pub driver_0: GeneratorConfig,
    pub driver_1: Option<GeneratorConfig>,
    pub combiner: T4TargetCombiner,
}

/// Generator specification supporting single-tier, multi-channel product, and composed `T4` targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum T4GeneratorSpec {
    /// Single [`GeneratorConfig`] (including `T3a_SpatialCA`).
    Single(GeneratorConfig),
    /// Independent parallel channel product of multiple [`GeneratorConfig`] components.
    Product(Vec<GeneratorConfig>),
    /// Two single-channel drivers plus a deterministic causal combiner channel (ch2).
    ComposedTarget {
        driver_0: GeneratorConfig,
        driver_1: GeneratorConfig,
        combiner: T4TargetCombiner,
    },
    /// Multi-instance composed target emitting all instance drivers first (`0..num_drivers`)
    /// followed by one deterministic causal combiner output per instance.
    MultiComposedTarget {
        instances: Vec<ComposedInstanceSpec>,
    },
    /// Two-stage `T3a_SpatialCA` composition applying `stage1_rule` (shifted by `output_shift`)
    /// then `stage2_rule` combining `stage1` output with `row(t - 1 - delay_lag)` (if `delay_lag > 0`)
    /// or `stage1` neighbourhood (if `delay_lag == 0`).
    TwoStageSpatialCa {
        init: Vec<u64>,
        stage1_rule: SpatialCaRule,
        stage2_rule: SpatialCaRule,
        output_shift: usize,
        delay_lag: usize,
        #[serde(default)]
        outer_right_delay: Option<usize>,
    },
    /// 4-channel symmetric LFSR-driven spatial CA boundary kernel:
    /// emits `[d0(t), d1(t), d0(t-lag_a)*Eqz(d1(t-lag_b)), d1(t-lag_a)*Eqz(d0(t-lag_b))]`.
    SpatialCaLfsr {
        driver_0: GeneratorConfig,
        driver_1: GeneratorConfig,
        lag_a: usize,
        lag_b: usize,
    },
    /// 6-channel 3-port cyclic composite target sharing `N` single-channel drivers (`0..N`)
    /// across `N` grounded output ports (`N..2*N`), pairing `(d_j, d_{(j+1)%N})`.
    SharedRingComposedTarget {
        drivers: Vec<GeneratorConfig>,
        combiner: T4TargetCombiner,
    },
}

/// State for a two-stage periodic-wrap 1D spatial CA target.
#[derive(Clone, Debug)]
pub struct TwoStageSpatialCaState {
    label: String,
    width: Width,
    init: Vec<u64>,
    row: Vec<u64>,
    row_hist: VecDeque<Vec<u64>>,
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
}

/// Runtime state for one instance inside [`MultiComposedTargetState`].
#[derive(Clone, Debug)]
struct ComposedInstanceRuntime {
    driver_0: TierGenerator,
    driver_1: Option<TierGenerator>,
    combiner: T4TargetCombiner,
    max_delay: usize,
    hist_0: VecDeque<u64>,
    hist_1: VecDeque<u64>,
    hist_w: VecDeque<u64>,
}

/// State for a multi-instance causal combiner generator.
#[derive(Clone, Debug)]
pub struct MultiComposedTargetState {
    label: String,
    width: Width,
    channels: u16,
    instances: Vec<ComposedInstanceRuntime>,
}

/// State for a cyclic shared-driver multi-port causal combiner generator.
#[derive(Clone, Debug)]
pub struct SharedRingComposedState {
    label: String,
    width: Width,
    drivers: Vec<TierGenerator>,
    hists: Vec<VecDeque<u64>>,
    combiner: T4TargetCombiner,
    max_delay: usize,
}

/// State for a two-driver causal combiner generator.
#[derive(Clone, Debug)]
pub struct ComposedTargetState {
    label: String,
    width: Width,
    driver_0: TierGenerator,
    driver_1: TierGenerator,
    combiner: T4TargetCombiner,
    max_delay: usize,
    hist_0: VecDeque<u64>,
    hist_1: VecDeque<u64>,
    hist_w: VecDeque<u64>,
}

/// Runtime generator instance built from [`T4GeneratorSpec`].
#[derive(Clone, Debug)]
pub enum T4EnvGenerator {
    /// Single [`TierGenerator`].
    Single(Box<TierGenerator>),
    /// Multi-channel product of [`TierGenerator`]s.
    Product(MultiChannelProductGenerator<TierGenerator>),
    /// Two single-channel [`TierGenerator`] drivers feeding a causal combiner output channel.
    ComposedTarget(Box<ComposedTargetState>),
    /// Multi-instance causal combiner generator.
    MultiComposedTarget(Box<MultiComposedTargetState>),
    /// Shared-driver cyclic multi-port causal combiner generator.
    SharedRingComposedTarget(Box<SharedRingComposedState>),
    /// Two-stage 1D spatial CA target.
    TwoStageSpatialCa(Box<TwoStageSpatialCaState>),
    /// 4-channel symmetric LFSR-driven CA boundary kernel.
    SpatialCaLfsr(Box<ComposedTargetState>),
}

fn step_spatial_ca_row(
    width: Width,
    row: &[u64],
    rule: SpatialCaRule,
    output_shift: usize,
) -> Vec<u64> {
    let k_len = row.len();
    let mut next_row = vec![0u64; k_len];
    for (i, slot) in next_row.iter_mut().enumerate() {
        let c_idx = (i + output_shift) % k_len;
        let left = row[(c_idx + k_len - 1) % k_len];
        let center = row[c_idx];
        let right = row[(c_idx + 1) % k_len];
        *slot = rule.eval(width, left, center, right);
    }
    next_row
}

#[allow(clippy::too_many_arguments)]
fn step_two_stage_ca(
    width: Width,
    row: &[u64],
    row_hist: &VecDeque<Vec<u64>>,
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
) -> Vec<u64> {
    if delay_lag == 0 {
        let mid = step_spatial_ca_row(width, row, stage1_rule, 0);
        return step_spatial_ca_row(width, &mid, stage2_rule, output_shift);
    }
    let mid = step_spatial_ca_row(width, row, stage1_rule, output_shift);
    let del = &row_hist[0];
    let k_len = row.len();
    let mut next_row = vec![0u64; k_len];
    for (i, slot) in next_row.iter_mut().enumerate() {
        let c_idx = if outer_right_delay.is_some() {
            (i + output_shift) % k_len
        } else {
            i
        };
        let base = stage2_rule.eval(width, mid[i], del[c_idx], del[(c_idx + 1) % k_len]);
        *slot = match outer_right_delay {
            Some(0) => width.add(base, row[(c_idx + 1) % k_len]),
            Some(_) => width.add(base, del[(c_idx + 1) % k_len]),
            None => base,
        };
    }
    next_row
}

fn export_two_stage_ca_spec(
    width: Width,
    init: &[u64],
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
) -> Result<FiniteStateSpec, SpecExportError> {
    let mut row = init.to_vec();
    let mut row_hist: VecDeque<Vec<u64>> = VecDeque::from(vec![init.to_vec(); delay_lag]);
    let mut state_to_idx: BTreeMap<(Vec<u64>, Vec<Vec<u64>>), usize> = BTreeMap::new();
    let init_key = (row.clone(), row_hist.iter().cloned().collect());
    state_to_idx.insert(init_key, 0);
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
    loop {
        let frame = row.clone();
        let next = step_two_stage_ca(
            width,
            &row,
            &row_hist,
            stage1_rule,
            stage2_rule,
            output_shift,
            delay_lag,
            outer_right_delay,
        );
        if delay_lag > 0 {
            row_hist.pop_front();
            row_hist.push_back(row);
        }
        row = next;
        let key = (row.clone(), row_hist.iter().cloned().collect());
        if let Some(&existing) = state_to_idx.get(&key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(key, idx);
        transitions.push((idx, frame));
    }
    Ok(FiniteStateSpec {
        width,
        channels: init.len() as u16,
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_composed_spec(
    width: Width,
    driver_0: &TierGenerator,
    driver_1: &TierGenerator,
    combiner: T4TargetCombiner,
    max_delay: usize,
    symmetric_ch3: bool,
) -> Result<FiniteStateSpec, SpecExportError> {
    let spec_0 = driver_0.to_finite_state_spec()?;
    let spec_1 = driver_1.to_finite_state_spec()?;
    if spec_0.channels != 1 || spec_1.channels != 1 {
        panic!("ComposedTarget drivers must be single-channel");
    }

    let mut s0 = spec_0.initial_state;
    let mut s1 = spec_1.initial_state;
    let mut hist_0 = VecDeque::from(vec![0u64; max_delay]);
    let mut hist_1 = VecDeque::from(vec![0u64; max_delay]);
    let mut hist_w = VecDeque::from(vec![0u64; max_delay]);

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct Key {
        s0: usize,
        s1: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    let mut state_to_idx: BTreeMap<Key, usize> = BTreeMap::new();
    state_to_idx.insert(
        Key {
            s0,
            s1,
            h0: hist_0.clone(),
            h1: hist_1.clone(),
            hw: hist_w.clone(),
        },
        0,
    );

    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
    loop {
        let (ns0, ref em0) = spec_0.transitions[s0];
        let (ns1, ref em1) = spec_1.transitions[s1];
        let d0 = width.normalize(em0[0]);
        let d1 = width.normalize(em1[0]);
        let (w_now, ch2) = combiner.eval(width, &hist_0, &hist_1, &hist_w, max_delay, d0, d1);
        let ch3 = if symmetric_ch3 {
            Some(
                combiner
                    .eval(width, &hist_1, &hist_0, &hist_w, max_delay, d1, d0)
                    .1,
            )
        } else {
            None
        };

        if max_delay > 0 {
            hist_0.pop_front();
            hist_0.push_back(d0);
            hist_1.pop_front();
            hist_1.push_back(d1);
            hist_w.pop_front();
            hist_w.push_back(w_now);
        }
        s0 = ns0;
        s1 = ns1;

        let next_key = Key {
            s0,
            s1,
            h0: hist_0.clone(),
            h1: hist_1.clone(),
            hw: hist_w.clone(),
        };
        let mut frame = vec![d0, d1, ch2];
        if let Some(c3) = ch3 {
            frame.push(c3);
        }
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, frame));
    }

    Ok(FiniteStateSpec {
        width,
        channels: if symmetric_ch3 { 4 } else { 3 },
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_multi_composed_spec(
    width: Width,
    channels: u16,
    instances: &[ComposedInstanceRuntime],
) -> Result<FiniteStateSpec, SpecExportError> {
    struct ExportInst {
        spec_0: FiniteStateSpec,
        spec_1: Option<FiniteStateSpec>,
        s0: usize,
        s1: usize,
        combiner: T4TargetCombiner,
        max_delay: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    let mut exps = Vec::with_capacity(instances.len());
    for inst in instances {
        let spec_0 = inst.driver_0.to_finite_state_spec()?;
        let spec_1 = match &inst.driver_1 {
            Some(d1) => Some(d1.to_finite_state_spec()?),
            None => None,
        };
        if spec_0.channels != 1 || spec_1.as_ref().is_some_and(|s| s.channels != 1) {
            panic!("MultiComposedTarget drivers must be single-channel");
        }
        let s0 = spec_0.initial_state;
        let s1 = spec_1.as_ref().map_or(0, |s| s.initial_state);
        exps.push(ExportInst {
            spec_0,
            spec_1,
            s0,
            s1,
            combiner: inst.combiner,
            max_delay: inst.max_delay,
            h0: VecDeque::from(vec![0u64; inst.max_delay]),
            h1: VecDeque::from(vec![0u64; inst.max_delay]),
            hw: VecDeque::from(vec![0u64; inst.max_delay]),
        });
    }

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct InstKey {
        s0: usize,
        s1: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct MultiKey(Vec<InstKey>);

    let snapshot = |exps: &[ExportInst]| -> MultiKey {
        MultiKey(
            exps.iter()
                .map(|e| InstKey {
                    s0: e.s0,
                    s1: e.s1,
                    h0: e.h0.clone(),
                    h1: e.h1.clone(),
                    hw: e.hw.clone(),
                })
                .collect(),
        )
    };

    let mut state_to_idx: BTreeMap<MultiKey, usize> = BTreeMap::new();
    state_to_idx.insert(snapshot(&exps), 0);
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();

    loop {
        let mut drv_vals = Vec::with_capacity(usize::from(channels));
        let mut out_vals = Vec::with_capacity(exps.len());
        for e in &mut exps {
            let (ns0, ref em0) = e.spec_0.transitions[e.s0];
            let d0 = width.normalize(em0[0]);
            drv_vals.push(d0);
            let d1 = if let Some(ref sp1) = e.spec_1 {
                let (ns1, ref em1) = sp1.transitions[e.s1];
                e.s1 = ns1;
                let v1 = width.normalize(em1[0]);
                drv_vals.push(v1);
                v1
            } else {
                0
            };
            let (w_now, ch_out) = e
                .combiner
                .eval(width, &e.h0, &e.h1, &e.hw, e.max_delay, d0, d1);
            if e.max_delay > 0 {
                e.h0.pop_front();
                e.h0.push_back(d0);
                e.h1.pop_front();
                e.h1.push_back(d1);
                e.hw.pop_front();
                e.hw.push_back(w_now);
            }
            e.s0 = ns0;
            out_vals.push(ch_out);
        }
        drv_vals.extend(out_vals);

        let next_key = snapshot(&exps);
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, drv_vals));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, drv_vals));
    }

    Ok(FiniteStateSpec {
        width,
        channels,
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_shared_ring_composed_spec(
    width: Width,
    drivers: &[TierGenerator],
    combiner: T4TargetCombiner,
    max_delay: usize,
) -> Result<FiniteStateSpec, SpecExportError> {
    let n = drivers.len();
    let mut specs = Vec::with_capacity(n);
    let mut states = Vec::with_capacity(n);
    for drv in drivers {
        let sp = drv.to_finite_state_spec()?;
        if sp.channels != 1 {
            panic!("SharedRingComposedTarget drivers must be single-channel");
        }
        states.push(sp.initial_state);
        specs.push(sp);
    }
    let mut hists: Vec<VecDeque<u64>> = vec![VecDeque::from(vec![0u64; max_delay]); n];

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct RingKey {
        states: Vec<usize>,
        hists: Vec<VecDeque<u64>>,
    }

    let mut state_to_idx: BTreeMap<RingKey, usize> = BTreeMap::new();
    state_to_idx.insert(
        RingKey {
            states: states.clone(),
            hists: hists.clone(),
        },
        0,
    );
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();

    loop {
        let mut cur = Vec::with_capacity(n);
        for (j, sp) in specs.iter().enumerate() {
            let (ns, ref em) = sp.transitions[states[j]];
            states[j] = ns;
            cur.push(width.normalize(em[0]));
        }
        let mut frame = Vec::with_capacity(2 * n);
        frame.extend_from_slice(&cur);
        for j in 0..n {
            let b = (j + 1) % n;
            let c = (j + 2) % n;
            let (_, ch_out) = combiner.eval(
                width, &hists[j], &hists[b], &hists[c], max_delay, cur[j], cur[b],
            );
            frame.push(ch_out);
        }
        if max_delay > 0 {
            for j in 0..n {
                hists[j].pop_front();
                hists[j].push_back(cur[j]);
            }
        }
        let next_key = RingKey {
            states: states.clone(),
            hists: hists.clone(),
        };
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, frame));
    }

    Ok(FiniteStateSpec {
        width,
        channels: u16::try_from(2 * n).expect("channel count fits in u16"),
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

impl FiniteStateGenerator for T4EnvGenerator {
    fn name(&self) -> &str {
        match self {
            Self::Single(g) => g.name(),
            Self::Product(g) => g.name(),
            Self::ComposedTarget(st) => &st.label,
            Self::MultiComposedTarget(st) => &st.label,
            Self::SharedRingComposedTarget(st) => &st.label,
            Self::TwoStageSpatialCa(st) => &st.label,
            Self::SpatialCaLfsr(st) => &st.label,
        }
    }

    fn width(&self) -> Width {
        match self {
            Self::Single(g) => g.width(),
            Self::Product(g) => g.width(),
            Self::ComposedTarget(st) => st.width,
            Self::MultiComposedTarget(st) => st.width,
            Self::SharedRingComposedTarget(st) => st.width,
            Self::TwoStageSpatialCa(st) => st.width,
            Self::SpatialCaLfsr(st) => st.width,
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Single(g) => g.channels(),
            Self::Product(g) => g.channels(),
            Self::ComposedTarget(_) => 3,
            Self::MultiComposedTarget(st) => st.channels,
            Self::SharedRingComposedTarget(st) => {
                u16::try_from(st.drivers.len() * 2).expect("channel count fits in u16")
            }
            Self::TwoStageSpatialCa(st) => st.row.len() as u16,
            Self::SpatialCaLfsr(_) => 4,
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Single(g) => g.reset(),
            Self::Product(g) => g.reset(),
            Self::ComposedTarget(st) => {
                st.driver_0.reset();
                st.driver_1.reset();
                st.hist_0.clear();
                st.hist_0.resize(st.max_delay, 0);
                st.hist_1.clear();
                st.hist_1.resize(st.max_delay, 0);
                st.hist_w.clear();
                st.hist_w.resize(st.max_delay, 0);
            }
            Self::MultiComposedTarget(st) => {
                for inst in &mut st.instances {
                    inst.driver_0.reset();
                    if let Some(ref mut d1) = inst.driver_1 {
                        d1.reset();
                    }
                    inst.hist_0.clear();
                    inst.hist_0.resize(inst.max_delay, 0);
                    inst.hist_1.clear();
                    inst.hist_1.resize(inst.max_delay, 0);
                    inst.hist_w.clear();
                    inst.hist_w.resize(inst.max_delay, 0);
                }
            }
            Self::SharedRingComposedTarget(st) => {
                for drv in &mut st.drivers {
                    drv.reset();
                }
                for h in &mut st.hists {
                    h.clear();
                    h.resize(st.max_delay, 0);
                }
            }
            Self::TwoStageSpatialCa(st) => {
                st.row = st.init.clone();
                st.row_hist.clear();
                st.row_hist.resize(st.delay_lag, st.init.clone());
            }
            Self::SpatialCaLfsr(st) => {
                st.driver_0.reset();
                st.driver_1.reset();
                st.hist_0.clear();
                st.hist_0.resize(st.max_delay, 0);
                st.hist_1.clear();
                st.hist_1.resize(st.max_delay, 0);
                st.hist_w.clear();
                st.hist_w.resize(st.max_delay, 0);
            }
        }
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        match self {
            Self::Single(g) => g.next_clean_frame(out),
            Self::Product(g) => g.next_clean_frame(out),
            Self::TwoStageSpatialCa(st) => {
                out.copy_from_slice(&st.row);
                let next = step_two_stage_ca(
                    st.width,
                    &st.row,
                    &st.row_hist,
                    st.stage1_rule,
                    st.stage2_rule,
                    st.output_shift,
                    st.delay_lag,
                    st.outer_right_delay,
                );
                if st.delay_lag > 0 {
                    st.row_hist.pop_front();
                    st.row_hist.push_back(std::mem::replace(&mut st.row, next));
                } else {
                    st.row = next;
                }
            }
            Self::ComposedTarget(st) => {
                assert_eq!(out.len(), 3);
                let mut f0 = [0u64; 1];
                let mut f1 = [0u64; 1];
                st.driver_0.next_clean_frame(&mut f0);
                st.driver_1.next_clean_frame(&mut f1);
                let d0 = f0[0];
                let d1 = f1[0];
                let (w_now, ch2) = st.combiner.eval(
                    st.width,
                    &st.hist_0,
                    &st.hist_1,
                    &st.hist_w,
                    st.max_delay,
                    d0,
                    d1,
                );

                if st.max_delay > 0 {
                    st.hist_0.pop_front();
                    st.hist_0.push_back(d0);
                    st.hist_1.pop_front();
                    st.hist_1.push_back(d1);
                    st.hist_w.pop_front();
                    st.hist_w.push_back(w_now);
                }
                out[0] = d0;
                out[1] = d1;
                out[2] = ch2;
            }
            Self::SpatialCaLfsr(st) => {
                assert_eq!(out.len(), 4);
                let mut f0 = [0u64; 1];
                let mut f1 = [0u64; 1];
                st.driver_0.next_clean_frame(&mut f0);
                st.driver_1.next_clean_frame(&mut f1);
                let d0 = f0[0];
                let d1 = f1[0];
                let (w_now, ch2) = st.combiner.eval(
                    st.width,
                    &st.hist_0,
                    &st.hist_1,
                    &st.hist_w,
                    st.max_delay,
                    d0,
                    d1,
                );
                let (_, ch3) = st.combiner.eval(
                    st.width,
                    &st.hist_1,
                    &st.hist_0,
                    &st.hist_w,
                    st.max_delay,
                    d1,
                    d0,
                );
                if st.max_delay > 0 {
                    st.hist_0.pop_front();
                    st.hist_0.push_back(d0);
                    st.hist_1.pop_front();
                    st.hist_1.push_back(d1);
                    st.hist_w.pop_front();
                    st.hist_w.push_back(w_now);
                }
                out[0] = d0;
                out[1] = d1;
                out[2] = ch2;
                out[3] = ch3;
            }
            Self::MultiComposedTarget(st) => {
                assert_eq!(out.len(), usize::from(st.channels));
                let n_inst = st.instances.len();
                let mut drv_pos = 0usize;
                let out_base = usize::from(st.channels) - n_inst;
                for (j, inst) in st.instances.iter_mut().enumerate() {
                    let mut f0 = [0u64; 1];
                    inst.driver_0.next_clean_frame(&mut f0);
                    let d0 = f0[0];
                    out[drv_pos] = d0;
                    drv_pos += 1;
                    let d1 = if let Some(ref mut drv1) = inst.driver_1 {
                        let mut f1 = [0u64; 1];
                        drv1.next_clean_frame(&mut f1);
                        out[drv_pos] = f1[0];
                        drv_pos += 1;
                        f1[0]
                    } else {
                        0
                    };
                    let (w_now, ch_out) = inst.combiner.eval(
                        st.width,
                        &inst.hist_0,
                        &inst.hist_1,
                        &inst.hist_w,
                        inst.max_delay,
                        d0,
                        d1,
                    );
                    if inst.max_delay > 0 {
                        inst.hist_0.pop_front();
                        inst.hist_0.push_back(d0);
                        inst.hist_1.pop_front();
                        inst.hist_1.push_back(d1);
                        inst.hist_w.pop_front();
                        inst.hist_w.push_back(w_now);
                    }
                    out[out_base + j] = ch_out;
                }
            }
            Self::SharedRingComposedTarget(st) => {
                let n = st.drivers.len();
                assert_eq!(out.len(), 2 * n);
                for (j, drv) in st.drivers.iter_mut().enumerate() {
                    let mut f = [0u64; 1];
                    drv.next_clean_frame(&mut f);
                    out[j] = f[0];
                }
                for j in 0..n {
                    let b = (j + 1) % n;
                    let c = (j + 2) % n;
                    let (_, ch_out) = st.combiner.eval(
                        st.width,
                        &st.hists[j],
                        &st.hists[b],
                        &st.hists[c],
                        st.max_delay,
                        out[j],
                        out[b],
                    );
                    out[n + j] = ch_out;
                }
                if st.max_delay > 0 {
                    for (hist, &val) in st.hists.iter_mut().zip(out.iter()).take(n) {
                        hist.pop_front();
                        hist.push_back(val);
                    }
                }
            }
        }
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        match self {
            Self::Single(g) => g.to_finite_state_spec(),
            Self::Product(g) => g.to_finite_state_spec(),
            Self::ComposedTarget(st) => export_composed_spec(
                st.width,
                &st.driver_0,
                &st.driver_1,
                st.combiner,
                st.max_delay,
                false,
            ),
            Self::SpatialCaLfsr(st) => export_composed_spec(
                st.width,
                &st.driver_0,
                &st.driver_1,
                st.combiner,
                st.max_delay,
                true,
            ),
            Self::MultiComposedTarget(st) => {
                export_multi_composed_spec(st.width, st.channels, &st.instances)
            }
            Self::SharedRingComposedTarget(st) => {
                export_shared_ring_composed_spec(st.width, &st.drivers, st.combiner, st.max_delay)
            }
            Self::TwoStageSpatialCa(st) => export_two_stage_ca_spec(
                st.width,
                &st.init,
                st.stage1_rule,
                st.stage2_rule,
                st.output_shift,
                st.delay_lag,
                st.outer_right_delay,
            ),
        }
    }
}

impl T4GeneratorSpec {
    /// Builds a validated [`T4EnvGenerator`] at symbol bit-width `width`.
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError`] if any underlying generator config is invalid.
    pub fn build(&self, width: Width) -> Result<T4EnvGenerator, GeneratorError> {
        match self {
            Self::Single(cfg) => Ok(T4EnvGenerator::Single(Box::new(cfg.build(width)?))),
            Self::Product(cfgs) => {
                let mut gens = Vec::with_capacity(cfgs.len());
                for c in cfgs {
                    gens.push(c.build(width)?);
                }
                Ok(T4EnvGenerator::Product(MultiChannelProductGenerator::new(
                    gens,
                )?))
            }
            Self::ComposedTarget {
                driver_0,
                driver_1,
                combiner,
            } => {
                let g0 = driver_0.build(width)?;
                let g1 = driver_1.build(width)?;
                if g0.channels() != 1 || g1.channels() != 1 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let max_delay = combiner.max_delay();
                let label = format!("T4Composed({}+{})", g0.name(), g1.name());
                Ok(T4EnvGenerator::ComposedTarget(Box::new(
                    ComposedTargetState {
                        label,
                        width,
                        driver_0: g0,
                        driver_1: g1,
                        combiner: *combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    },
                )))
            }
            Self::MultiComposedTarget { instances } => {
                let mut runtimes = Vec::with_capacity(instances.len());
                let mut total_channels: u16 = 0;
                for spec in instances {
                    let g0 = spec.driver_0.build(width)?;
                    if g0.channels() != 1 {
                        return Err(GeneratorError::InvalidChannelComposition);
                    }
                    total_channels = total_channels.saturating_add(1);
                    let g1 = match &spec.driver_1 {
                        Some(d1) => {
                            let built = d1.build(width)?;
                            if built.channels() != 1 {
                                return Err(GeneratorError::InvalidChannelComposition);
                            }
                            total_channels = total_channels.saturating_add(1);
                            Some(built)
                        }
                        None => None,
                    };
                    total_channels = total_channels.saturating_add(1);
                    let max_delay = spec.combiner.max_delay();
                    runtimes.push(ComposedInstanceRuntime {
                        driver_0: g0,
                        driver_1: g1,
                        combiner: spec.combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    });
                }
                Ok(T4EnvGenerator::MultiComposedTarget(Box::new(
                    MultiComposedTargetState {
                        label: format!("T4MultiComposed(n={})", instances.len()),
                        width,
                        channels: total_channels,
                        instances: runtimes,
                    },
                )))
            }
            Self::SharedRingComposedTarget { drivers, combiner } => {
                if drivers.len() < 2 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let mut built = Vec::with_capacity(drivers.len());
                for cfg in drivers {
                    let g = cfg.build(width)?;
                    if g.channels() != 1 {
                        return Err(GeneratorError::InvalidChannelComposition);
                    }
                    built.push(g);
                }
                let max_delay = combiner.max_delay();
                let n = built.len();
                Ok(T4EnvGenerator::SharedRingComposedTarget(Box::new(
                    SharedRingComposedState {
                        label: format!("T4SharedRingComposed(n={n})"),
                        width,
                        drivers: built,
                        hists: vec![VecDeque::from(vec![0u64; max_delay]); n],
                        combiner: *combiner,
                        max_delay,
                    },
                )))
            }
            Self::TwoStageSpatialCa {
                init,
                stage1_rule,
                stage2_rule,
                output_shift,
                delay_lag,
                outer_right_delay,
            } => {
                let channels = init.len();
                if channels < 3 || channels > usize::from(u16::MAX) {
                    return Err(GeneratorError::InvalidCaChannels { channels });
                }
                if (matches!(stage1_rule, SpatialCaRule::Elementary { .. })
                    || matches!(stage2_rule, SpatialCaRule::Elementary { .. }))
                    && width.bits() != 1
                {
                    return Err(GeneratorError::InvalidCaRuleForWidth {
                        width_bits: width.bits(),
                    });
                }
                let norm_init: Vec<u64> = init.iter().map(|&x| width.normalize(x)).collect();
                Ok(T4EnvGenerator::TwoStageSpatialCa(Box::new(
                    TwoStageSpatialCaState {
                        label: format!(
                            "T4TwoStageSpatialCA(K={channels},shift={},lag={delay_lag})",
                            output_shift % channels
                        ),
                        width,
                        init: norm_init.clone(),
                        row: norm_init.clone(),
                        row_hist: VecDeque::from(vec![norm_init; *delay_lag]),
                        stage1_rule: stage1_rule.normalized(width),
                        stage2_rule: stage2_rule.normalized(width),
                        output_shift: *output_shift % channels,
                        delay_lag: *delay_lag,
                        outer_right_delay: *outer_right_delay,
                    },
                )))
            }
            Self::SpatialCaLfsr {
                driver_0,
                driver_1,
                lag_a,
                lag_b,
            } => {
                let g0 = driver_0.build(width)?;
                let g1 = driver_1.build(width)?;
                if g0.channels() != 1 || g1.channels() != 1 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let combiner = T4TargetCombiner::CaMulEqz {
                    lag_a: *lag_a,
                    lag_b: *lag_b,
                };
                let max_delay = combiner.max_delay();
                let label = format!("T4SpatialCaLfsr({}+{})", g0.name(), g1.name());
                Ok(T4EnvGenerator::SpatialCaLfsr(Box::new(
                    ComposedTargetState {
                        label,
                        width,
                        driver_0: g0,
                        driver_1: g1,
                        combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    },
                )))
            }
        }
    }
}

/// Complete specification of one runnable `T4` source or target sub-task.
#[derive(Clone, Debug, PartialEq)]
pub struct T4SubTaskSpec {
    /// Unique sub-task identifier (`T4:<FAMILY>:<ROLE>:k<1|2>:<clean|noisy>`).
    pub id: String,
    /// Canonical hoisting identifier for identical source curricula across tasks.
    pub source_id: String,
    /// Uniform symbol bit-width ($k \in \{1, 2\}$).
    pub width: Width,
    /// Wire-delay mode (`Combinational`).
    pub wire_delay: WireDelayMode,
    /// Noise stratum (`Clean` or `Noisy`).
    pub regime: T4Regime,
    /// Substitution noise rate (`0.0` or `0.05`).
    pub epsilon: f64,
    /// Underlying deterministic generator specification.
    pub generator: T4GeneratorSpec,
    /// Declared noise model.
    pub noise: NoiseModel,
    /// Target output port(s) evaluated for task lock and accuracy.
    pub target_ports: Vec<u16>,
    /// Episode horizon $T_{\text{total}}$.
    pub horizon: u64,
}

impl T4SubTaskSpec {
    /// Builds the clean [`T4EnvGenerator`].
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError`] if the generator spec is invalid for `self.width`.
    pub fn build_clean_generator(&self) -> Result<T4EnvGenerator, GeneratorError> {
        self.generator.build(self.width)
    }

    /// Exports the clean underlying [`FiniteStateSpec`] for exact $\varepsilon$-machine & oracle checks.
    ///
    /// # Errors
    ///
    /// Returns [`SpecExportError`] if state space exceeds `DEFAULT_MAX_EXPORT_STATES`.
    pub fn to_clean_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        self.build_clean_generator()
            .expect("registered T4 sub-task generator must be valid")
            .to_finite_state_spec()
    }

    /// Builds a [`NoisyEnvironment`] combining the clean generator, declared `self.noise`, and `seed`.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] if `self.noise` is invalid for the channel count.
    pub fn build_environment(
        &self,
        seed: SeedBank,
    ) -> Result<NoisyEnvironment<T4EnvGenerator>, NoiseError> {
        let generator = self
            .build_clean_generator()
            .expect("registered T4 sub-task generator must be valid");
        NoisyEnvironment::new(generator, self.noise.clone(), seed)
    }

    /// Constructs the clean [`PortLanguageOracle`] for this sub-task.
    ///
    /// # Errors
    ///
    /// Returns [`SpecExportError`] if the underlying clean spec cannot be exported.
    pub fn make_oracle(&self) -> Result<PortLanguageOracle, SpecExportError> {
        let spec = self.to_clean_finite_state_spec()?;
        Ok(PortLanguageOracle::from_clean_spec(&spec))
    }
}

/// Complete paired transfer task specification for one `(T4Family, k, regime)` cell.
#[derive(Clone, Debug, PartialEq)]
pub struct T4TaskPairSpec {
    /// Stable task identifier (`T4:<FAMILY>:k<1|2>:<clean|noisy>`).
    pub id: String,
    /// `T4` family.
    pub family: T4Family,
    /// Uniform bit-width ($k \in \{1, 2\}$).
    pub width: Width,
    /// Noise stratum.
    pub regime: T4Regime,
    /// Primary source task (or Source A for `T4_Level2Composite`).
    pub source_a: T4SubTaskSpec,
    /// Disjoint second source task (`Some` iff `T4Family::Level2Composite`).
    pub source_b: Option<T4SubTaskSpec>,
    /// Unseen target task.
    pub target: T4SubTaskSpec,
}

fn stationary_noise(regime: T4Regime, num_channels: u16) -> (f64, NoiseModel) {
    match regime {
        T4Regime::Clean => (0.0, NoiseModel::None),
        T4Regime::Noisy => (
            DEFAULT_T4_NOISE_EPSILON,
            NoiseModel::IndependentSubstitution {
                epsilon: DEFAULT_T4_NOISE_EPSILON,
                channels: (0..num_channels).collect(),
            },
        ),
    }
}

fn make_subtask(
    id: String,
    source_id: &str,
    width: Width,
    regime: T4Regime,
    generator: T4GeneratorSpec,
    target_ports: Vec<u16>,
    horizon: u64,
) -> T4SubTaskSpec {
    let channels = generator
        .build(width)
        .expect("registered T4 generator must validate")
        .channels();
    let (epsilon, noise) = stationary_noise(regime, channels);
    T4SubTaskSpec {
        id,
        source_id: source_id.to_owned(),
        width,
        wire_delay: WireDelayMode::Combinational,
        regime,
        epsilon,
        generator,
        noise,
        target_ports,
        horizon,
    }
}

fn lfsr_deg5_4tap() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 1, 1, 1],
        init: vec![1, 0, 1, 1, 0],
    }
}

fn lfsr_deg5_other() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 0, 1],
        init: vec![1, 1, 0, 0, 1],
    }
}

fn lfsr_deg7() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 0, 0, 0, 0, 0, 1],
        init: vec![1, 0, 1, 1, 0, 1, 0],
    }
}

fn lfsr_deg7_b() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 0, 0, 0, 1],
        init: vec![0, 1, 1, 0, 1, 1, 0],
    }
}

fn lfsr_deg7_c() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 1, 1, 0, 0, 1],
        init: vec![1, 2, 0, 3, 1, 0, 3],
    }
}

fn lfsr_deg7_d() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 1, 1, 0, 1],
        init: vec![3, 1, 2, 0, 2, 1, 3],
    }
}

fn lfsr_deg7_e() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 1, 0, 0, 1],
        init: vec![1, 2, 1, 0, 3, 1, 2],
    }
}

fn lfsr_deg7_f() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 0, 0, 1, 1],
        init: vec![2, 1, 3, 1, 2, 0, 1],
    }
}

fn lfsr_deg7_h() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 0, 0, 1, 1, 1],
        init: vec![1, 3, 2, 0, 1, 2, 3],
    }
}

fn lfsr_cfg(stage: LfsrStage) -> GeneratorConfig {
    GeneratorConfig::T3c_Lfsr {
        taps: stage.taps,
        init: stage.init,
    }
}

/// Builds the disjoint `rhythm_kernel` source sub-task (used by `T4_RhythmRecombination` and `Level2Composite` `Arm B`).
#[must_use]
pub fn rhythm_kernel_source_subtask(width: Width, regime: T4Regime) -> T4SubTaskSpec {
    let k = width.bits();
    let r_tag = regime.as_str();
    let rhythm_tap_b = if k == 1 { 3 } else { 2 };
    let rhythm_src_gen = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7()),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum {
                    tap_a: 1,
                    tap_b: rhythm_tap_b,
                },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(if k == 1 {
                    lfsr_deg7_c()
                } else {
                    lfsr_deg5_4tap()
                }),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum {
                    tap_a: 1,
                    tap_b: rhythm_tap_b,
                },
            },
        ],
    };
    make_subtask(
        format!("T4:RhythmRecombination:source:k{k}:{r_tag}"),
        "rhythm_kernel",
        width,
        regime,
        rhythm_src_gen,
        vec![2, 3],
        DEFAULT_T4_HORIZON,
    )
}

/// Builds the disjoint `modular_eqz_delay` source sub-task (used as `Arm B` control for `Level2Composite`).
#[must_use]
pub fn modular_eqz_delay_source_subtask(width: Width, regime: T4Regime) -> T4SubTaskSpec {
    let k = width.bits();
    let r_tag = regime.as_str();
    let mod_eqz_delay_src_gen = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7_h()),
                driver_1: None,
                combiner: T4TargetCombiner::AddEqz { lag_a: 1, lag_b: 4 },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7_f()),
                driver_1: None,
                combiner: T4TargetCombiner::AddEqz { lag_a: 1, lag_b: 4 },
            },
        ],
    };
    make_subtask(
        format!("T4:ModularEqzDelay:source:k{k}:{r_tag}"),
        "modular_eqz_delay",
        width,
        regime,
        mod_eqz_delay_src_gen,
        vec![2, 3],
        DEFAULT_T4_HORIZON,
    )
}

/// Returns the complete Milestone M4c `T4` task registry (`5` families × `2` widths × `2` regimes = `20` tasks).
#[must_use]
pub fn t4_task_registry() -> Vec<T4TaskPairSpec> {
    let mut out = Vec::with_capacity(20);
    let widths = [Width::BITS_1, Width::BITS_2];
    let regimes = [T4Regime::Clean, T4Regime::Noisy];

    for width in widths {
        let k = width.bits();

        // SharedTapLfsr: 2 grounded channels computing x(t-2) + x(t-4) via disjoint
        // LFSR drivers -> 3-tap cross-channel target with deg-7 + deg-5 drivers.
        let lfsr_src_gen = T4GeneratorSpec::MultiComposedTarget {
            instances: vec![
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(if k == 1 { lfsr_deg7() } else { lfsr_deg7_c() }),
                    driver_1: None,
                    combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
                },
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(if k == 1 { lfsr_deg7_c() } else { lfsr_deg7_d() }),
                    driver_1: None,
                    combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
                },
            ],
        };
        let lfsr_src_ports = vec![2, 3];

        // SpatialCA: 6-channel disjoint-driver deg-7 LFSR boundary kernel (ch0,ch1->ch4; ch2,ch3->ch5)
        // computing nonlinear `d0(t-2) * Eqz(d1(t-3))` with zero shared Split between instances
        // -> shifted outer-neighbour target adding `d0(t-5)`.
        let ca_src_gen = T4GeneratorSpec::MultiComposedTarget {
            instances: vec![
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(lfsr_deg7_e()),
                    driver_1: Some(lfsr_cfg(lfsr_deg7_f())),
                    combiner: T4TargetCombiner::CaMulEqz { lag_a: 2, lag_b: 3 },
                },
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(lfsr_deg7_b()),
                    driver_1: Some(lfsr_cfg(lfsr_deg7_d())),
                    combiner: T4TargetCombiner::CaMulEqz { lag_a: 2, lag_b: 3 },
                },
            ],
        };
        let ca_src_ports = vec![4, 5];

        for regime in regimes {
            let r_tag = regime.as_str();

            // 1. T4_RhythmRecombination
            let rhythm_tap_b = if k == 1 { 3 } else { 2 };
            let src_rhythm = rhythm_kernel_source_subtask(width, regime);
            let tgt_rhythm = make_subtask(
                format!("T4:RhythmRecombination:target:k{k}:{r_tag}"),
                "rhythm_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::TwoStageDelayedRhythm {
                        tap_a: 1,
                        tap_b: rhythm_tap_b,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:RhythmRecombination:k{k}:{r_tag}"),
                family: T4Family::RhythmRecombination,
                width,
                regime,
                source_a: src_rhythm,
                source_b: None,
                target: tgt_rhythm,
            });

            // 2. T4_SharedTapLfsr
            let src_lfsr = make_subtask(
                format!("T4:SharedTapLfsr:source:k{k}:{r_tag}"),
                "shared_tap_lfsr",
                width,
                regime,
                lfsr_src_gen.clone(),
                lfsr_src_ports.clone(),
                DEFAULT_T4_HORIZON,
            );
            let tgt_lfsr = make_subtask(
                format!("T4:SharedTapLfsr:target:k{k}:{r_tag}"),
                "shared_tap_lfsr",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::SharedTapPlusChannel {
                        tap_a: 2,
                        tap_b: 4,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:SharedTapLfsr:k{k}:{r_tag}"),
                family: T4Family::SharedTapLfsr,
                width,
                regime,
                source_a: src_lfsr.clone(),
                source_b: None,
                target: tgt_lfsr,
            });

            // 3. T4_SpatialCA
            let src_ca = make_subtask(
                format!("T4:SpatialCA:source:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                ca_src_gen.clone(),
                ca_src_ports.clone(),
                DEFAULT_T4_HORIZON,
            );
            let tgt_ca = make_subtask(
                format!("T4:SpatialCA:target:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::CaMulEqzOuter {
                        lag_a: 2,
                        lag_b: 3,
                        outer_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:SpatialCA:k{k}:{r_tag}"),
                family: T4Family::SpatialCa,
                width,
                regime,
                source_a: src_ca.clone(),
                source_b: None,
                target: tgt_ca,
            });

            // 4. T4_Level2Composite (disjoint Source A = spatial_ca_kernel, Source B = shared_tap_lfsr)
            // 6 channels: 3 distinct primitive deg-7 drivers (ch0..2) -> 3 grounded composite ports (ch3, ch4, ch5).
            let tgt_l2 = make_subtask(
                format!("T4:Level2Composite:target:k{k}:{r_tag}"),
                "level2_composite",
                width,
                regime,
                T4GeneratorSpec::SharedRingComposedTarget {
                    drivers: vec![
                        lfsr_cfg(lfsr_deg7()),
                        lfsr_cfg(lfsr_deg7_b()),
                        lfsr_cfg(lfsr_deg7_e()),
                    ],
                    combiner: T4TargetCombiner::Level2SeqCaTapSum,
                },
                vec![3, 4, 5],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:Level2Composite:k{k}:{r_tag}"),
                family: T4Family::Level2Composite,
                width,
                regime,
                source_a: src_ca.clone(),
                source_b: Some(src_lfsr.clone()),
                target: tgt_l2,
            });

            // 5. T4_UnrelatedControl (disjoint spatial CA source -> solvable coprime PeriodicMotif DelayedSumPair)
            let (unrel_d0, unrel_d1) = if k == 1 {
                (
                    vec![1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0],
                    vec![0, 1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 0],
                )
            } else {
                (
                    vec![1, 2, 0, 3, 1, 0, 2, 3, 0, 1, 2],
                    vec![0, 1, 2, 0, 3, 1, 2, 0, 3, 2, 1, 0, 3],
                )
            };
            let tgt_unrelated = make_subtask(
                format!("T4:UnrelatedControl:target:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: GeneratorConfig::T1_PeriodicMotif { motif: unrel_d0 },
                    driver_1: GeneratorConfig::T1_PeriodicMotif { motif: unrel_d1 },
                    combiner: T4TargetCombiner::DelayedSumPair { lag_0: 2, lag_1: 3 },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:UnrelatedControl:k{k}:{r_tag}"),
                family: T4Family::UnrelatedControl,
                width,
                regime,
                source_a: src_ca,
                source_b: None,
                target: tgt_unrelated,
            });
        }
    }

    out
}

/// Result of running spontaneous Level-1 source consolidation (`wake + S-A sleep + M4b`) under `Option 1` metering.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T4SourceCensusOutcome {
    pub source_id: String,
    pub task_id: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    pub promotions_committed: u64,
    pub archive_arities: Vec<(u16, u16)>,
    pub consolidation_budget_exhausted: u64,
    pub consolidation_node_evals: u64,
    pub wake_total_node_evals: u64,
    pub raw_total_node_evals: u64,
    pub sleep_segments_executed: u64,
    pub cliff: CliffCountersSummary,
    pub juvenile_ticks_configured: u32,
    pub w_diag_configured: usize,
    #[serde(default)]
    pub cones_rejected_markov_blanket: u64,
    #[serde(default)]
    pub certificate_failures: u64,
    #[serde(default)]
    pub palette_entries_count: usize,
}

/// Result of running `Arm A` (scratch Level-0) on a `T4` target task.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T4ArmACensusOutcome {
    pub task_id: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    pub horizon: u64,
    pub t_lock_a: Option<u64>,
    pub locked_at_end: bool,
    pub sprout_events_total: u64,
    pub raw_total_node_evals: u64,
    pub cliff: CliffCountersSummary,
    pub juvenile_ticks_configured: u32,
    pub w_diag_configured: usize,
}

struct SourceOnsetFork {
    learner: ArkheLearner,
    env: NoisyEnvironment<T4EnvGenerator>,
    skipped_before: u64,
    elapsed_at_onset: u64,
}

fn run_wake_baseline_for_source(
    sub: &T4SubTaskSpec,
    seed: u64,
    w_wake: u64,
    w_sleep: u64,
) -> (u64, Option<SourceOnsetFork>) {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::None,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 source env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        sub.width,
        channels,
        sub.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
    )
    .expect("valid learner init");

    let mut budget = TickBudget::new(u64::MAX);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut wake_in_seg = 0u64;
    let mut skipped_before = 0u64;
    let mut onset_fork = None;

    while learner.compute_ledger().total_substrate_ticks() < sub.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        wake_in_seg += 1;

        let elapsed = learner.compute_ledger().total_substrate_ticks();
        if sub.horizon.saturating_sub(elapsed) == 0 {
            break;
        }
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            let scoreable = learner
                .has_eligible_consolidation_trigger_for_schedule(SleepSchedule::ConsistencyOnly);
            if scoreable && onset_fork.is_none() && w_sleep > 0 {
                onset_fork = Some(SourceOnsetFork {
                    learner: learner.clone(),
                    env: env.clone(),
                    skipped_before,
                    elapsed_at_onset: elapsed,
                });
            } else if onset_fork.is_none() {
                skipped_before += 1;
            }
        }
    }

    (learner.raw_total_node_evals(), onset_fork)
}

/// Runs wake + `S-A` sleep + M4c `DR #60` source consolidation on a `T4` source sub-task (`1:1` raw metering).
#[must_use]
pub fn run_t4_source_consolidation(sub: &T4SubTaskSpec, seed: u64) -> T4SourceCensusOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
    let (wake_total_node_evals, onset_fork) =
        run_wake_baseline_for_source(sub, seed, w_wake, w_sleep);

    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 source env");
    let channels = env.generator().channels();

    let learner = if let Some(fork) = onset_fork {
        let mut l = fork.learner;
        env = fork.env;
        let skipped_before = fork.skipped_before;
        let elapsed_at_onset = fork.elapsed_at_onset;
        l.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
        l.enable_consolidation_for_fork(ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        });
        for _ in 0..skipped_before {
            l.record_skipped_sleep_segment();
        }

        let mut budget = TickBudget::new(u64::MAX);
        let mut clean = vec![0u64; usize::from(channels)];
        let mut obs = vec![0u64; usize::from(channels)];

        let rem_at_onset = sub.horizon.saturating_sub(elapsed_at_onset);
        if rem_at_onset > 0 {
            let _ = l.run_sleep_segment(w_sleep.min(rem_at_onset));
        }

        let mut wake_in_seg = 0u64;
        while l.compute_ledger().total_substrate_ticks() < sub.horizon {
            let _ = l.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = l.observe(&obs, &mut budget);
            wake_in_seg += 1;

            let elapsed = l.compute_ledger().total_substrate_ticks();
            let rem = sub.horizon.saturating_sub(elapsed);
            if rem == 0 {
                break;
            }
            if wake_in_seg >= w_wake {
                wake_in_seg = 0;
                if l.has_eligible_consolidation_trigger_for_sleep() {
                    let _ = l.run_sleep_segment(w_sleep.min(rem));
                } else {
                    l.record_skipped_sleep_segment();
                }
            }
        }
        l
    } else {
        // Zero sleep onsets occurred; wake-only run matches Arm C identically.
        let mut l = ArkheLearner::new_with_config(
            sub.width,
            channels,
            sub.wire_delay,
            econ_cfg,
            GrowthConfig {
                sleep_schedule: SleepSchedule::None,
                ..growth_cfg
            },
            SeedBank::new(seed),
        )
        .expect("valid learner init");
        let mut budget = TickBudget::new(u64::MAX);
        let mut clean = vec![0u64; usize::from(channels)];
        let mut obs = vec![0u64; usize::from(channels)];
        while l.compute_ledger().total_substrate_ticks() < sub.horizon {
            let _ = l.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = l.observe(&obs, &mut budget);
        }
        l
    };

    let consol: &ConsolidationTelemetry = learner.consolidation_telemetry();
    let sleep_tel = learner.sleep_telemetry();
    let archive_arities = learner
        .promotion_archives()
        .iter()
        .map(|a| (a.macro_def.input_arity, a.macro_def.output_arity))
        .collect();
    let mut certificate_failures = 0u64;
    for arch in learner.promotion_archives() {
        for cert in &arch.certificates {
            let (outcome, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
            if !matches!(
                outcome,
                ProofOutcome::ProvenCombinational { .. } | ProofOutcome::ProvenSequential { .. }
            ) {
                certificate_failures += 1;
            }
        }
    }
    if !learner.editable().axiom_library().is_empty()
        && verify_axiom_library(learner.editable().axiom_library(), ProofBudget::default()).is_err()
    {
        certificate_failures += 1;
    }

    T4SourceCensusOutcome {
        source_id: sub.source_id.clone(),
        task_id: sub.id.clone(),
        width_bits: sub.width.bits(),
        regime: sub.regime,
        seed,
        promotions_committed: consol.promotions_committed,
        archive_arities,
        consolidation_budget_exhausted: consol.consolidation_budget_exhausted,
        consolidation_node_evals: consol.consolidation_node_evals,
        wake_total_node_evals,
        raw_total_node_evals: learner.raw_total_node_evals(),
        sleep_segments_executed: sleep_tel.sleep_segments_executed,
        cliff: CliffCountersSummary::from(&learner.telemetry()),
        juvenile_ticks_configured: econ_cfg.juvenile_ticks,
        w_diag_configured: growth_cfg.diagnostic_window,
        cones_rejected_markov_blanket: consol.cones_rejected_markov_blanket,
        certificate_failures,
        palette_entries_count: learner.editable().axiom_library().len(),
    }
}

/// Runs `Arm A` (scratch Level-0, `SleepSchedule::None`) on a `T4` target sub-task and tracks `t_lock_A`.
#[must_use]
pub fn run_t4_target_arm_a(
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
) -> T4ArmACensusOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::None,
        ..GrowthConfig::default()
    };
    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 target env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        sub.width,
        channels,
        sub.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
    )
    .expect("valid learner init");

    let mut budget = TickBudget::new(u64::MAX);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut last_epoch = learner.editable().structure_epoch();
    let mut t_lock_a: Option<u64> = None;

    while learner.compute_ledger().total_substrate_ticks() < sub.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);

        let cur_epoch = learner.editable().structure_epoch();
        if cur_epoch != last_epoch {
            last_epoch = cur_epoch;
            let labels = label_learner_oracle(&learner, spec, oracle);
            let all_locked = sub.target_ports.iter().all(|&p| {
                labels
                    .oracle_correct_ports
                    .get(usize::from(p))
                    .copied()
                    .unwrap_or(false)
            });
            if all_locked {
                if t_lock_a.is_none() {
                    t_lock_a = Some(learner.compute_ledger().total_substrate_ticks());
                }
            } else {
                t_lock_a = None;
            }
        }
    }

    let final_labels = label_learner_oracle(&learner, spec, oracle);
    let locked_at_end = sub.target_ports.iter().all(|&p| {
        final_labels
            .oracle_correct_ports
            .get(usize::from(p))
            .copied()
            .unwrap_or(false)
    });
    if !locked_at_end {
        t_lock_a = None;
    } else if t_lock_a.is_none() {
        t_lock_a = Some(learner.compute_ledger().total_substrate_ticks());
    }

    let sprout_events_total: u64 = learner
        .port_states()
        .iter()
        .map(|p| p.port_sprout_events)
        .sum();

    T4ArmACensusOutcome {
        task_id: sub.id.clone(),
        width_bits: sub.width.bits(),
        regime: sub.regime,
        seed,
        horizon: sub.horizon,
        t_lock_a,
        locked_at_end,
        sprout_events_total,
        raw_total_node_evals: learner.raw_total_node_evals(),
        cliff: CliffCountersSummary::from(&learner.telemetry()),
        juvenile_ticks_configured: econ_cfg.juvenile_ticks,
        w_diag_configured: growth_cfg.diagnostic_window,
    }
}
