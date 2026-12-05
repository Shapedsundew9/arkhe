//! Benchmark generator catalogue for Milestone 0: Tiers **T1**, **T3b**, and **T3c** (Charter §5.3).

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::env::generator::{
    DEFAULT_MAX_EXPORT_STATES, EpsilonMachineScope, FiniteStateGenerator, FiniteStateSpec,
    SpecExportError,
};
use crate::env::reeds_sloane::odd_inverse_mod_pow2;
use crate::substrate::Width;

/// Error returned when validating a [`GeneratorConfig`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeneratorError {
    /// Periodic motif must contain at least one symbol.
    EmptyMotif,
    /// `T3b_CounterPow2` requires `1 <= log2_modulus <= width.bits()`.
    InvalidPow2Modulus { log2_modulus: u8, width_bits: u8 },
    /// `T3b_CounterModN` requires `2 <= modulus <= 2^k`.
    InvalidModulus { modulus: u64, max_allowed: u128 },
    /// `T3c_Lfsr` requires `taps.len() >= 1` and `init.len() == taps.len()`.
    InvalidLfsrLengths { taps_len: usize, init_len: usize },
    /// `T3c_LfsrCurriculum` requires at least one stage and `ticks_per_stage >= 1`.
    InvalidCurriculum,
    /// Cross-channel delayed coupling (`T2_*`) requires `lag >= 1`.
    InvalidCrossLag { lag: usize },
    /// Multi-channel composition requires at least one generator and matching symbol widths.
    InvalidChannelComposition,
    /// `T2_MultiViewCoupled` view multipliers must be odd so each view is invertible mod $2^k$.
    NonInvertibleViewMultiplier { channel: u16, mul_a: u64 },
    /// `T2_MultiViewCoupled` views on channels 0 and 1 must be distinct after width normalization.
    DuplicateViewTransform,
    /// `T2_MultiViewCoupled` target lag must be strictly greater than both view delays for causal prediction.
    NonCausalMultiViewLag {
        channel: u16,
        view_delay: usize,
        target_lag: usize,
    },
    /// `T3a_SpatialCA` requires at least 3 cells and at most `u16::MAX` channels.
    InvalidCaChannels { channels: usize },
    /// `SpatialCaRule::Elementary` is restricted to `k = 1` (`Width::BITS_1`).
    InvalidCaRuleForWidth { width_bits: u8 },
}

impl fmt::Display for GeneratorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMotif => write!(f, "T1_PeriodicMotif requires a non-empty motif"),
            Self::InvalidPow2Modulus {
                log2_modulus,
                width_bits,
            } => write!(
                f,
                "T3b_CounterPow2 log2_modulus={log2_modulus} invalid for width k={width_bits}"
            ),
            Self::InvalidModulus {
                modulus,
                max_allowed,
            } => write!(
                f,
                "T3b_CounterModN modulus={modulus} outside 2..={max_allowed}"
            ),
            Self::InvalidLfsrLengths { taps_len, init_len } => write!(
                f,
                "T3c_Lfsr requires taps.len() >= 1 and taps.len() == init.len(), got {taps_len} vs {init_len}"
            ),
            Self::InvalidCurriculum => {
                write!(
                    f,
                    "T3c_LfsrCurriculum requires non-empty stages and ticks_per_stage >= 1"
                )
            }
            Self::InvalidCrossLag { lag } => {
                write!(f, "T2 cross-channel lag must be >= 1, got {lag}")
            }
            Self::InvalidChannelComposition => {
                write!(
                    f,
                    "multi-channel generator composition requires non-empty channels with matching widths"
                )
            }
            Self::NonInvertibleViewMultiplier { channel, mul_a } => write!(
                f,
                "T2_MultiViewCoupled view_{channel} mul_a={mul_a} must be odd to be invertible mod 2^k"
            ),
            Self::DuplicateViewTransform => write!(
                f,
                "T2_MultiViewCoupled requires distinct normalized views on ch0 and ch1"
            ),
            Self::NonCausalMultiViewLag {
                channel,
                view_delay,
                target_lag,
            } => write!(
                f,
                "T2_MultiViewCoupled target lag {target_lag} must exceed view_{channel}.delay ({view_delay})"
            ),
            Self::InvalidCaChannels { channels } => write!(
                f,
                "T3a_SpatialCA requires between 3 and {} cells, got {channels}",
                u16::MAX
            ),
            Self::InvalidCaRuleForWidth { width_bits } => write!(
                f,
                "SpatialCaRule::Elementary requires width k=1, got k={width_bits}"
            ),
        }
    }
}

mod spatial_ca;
pub use spatial_ca::{CaGateOp, CrossLinearOp, CrossNonlinearOp, SpatialCaRule};

impl std::error::Error for GeneratorError {}

/// Single LFSR stage inside a [`GeneratorConfig::T3c_LfsrCurriculum`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsrStage {
    /// Tap coefficients $[c_1, \dots, c_L]$ for $s(t) = \sum_{i=1}^L c_i s(t - i) \bmod 2^k$.
    pub taps: Vec<u64>,
    /// Initial seed symbols $[s(0), \dots, s(L - 1)]$.
    pub init: Vec<u64>,
}

/// Latent driver specification $Z(t)$ for [`GeneratorConfig::T2_MultiViewCoupled`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum MultiViewDriver {
    /// Linear feedback shift register $Z(t) = \sum_{i=1}^L c_i Z(t - i) \bmod 2^k$.
    Lfsr { stage: LfsrStage },
    /// Fixed periodic motif $Z(t) = \text{motif}[t \bmod P] \bmod 2^k$ (for autonomous loopback).
    PeriodicMotif { motif: Vec<u64> },
    /// Single-register affine recurrence $Z(t + 1) = a \cdot Z(t) + b \bmod 2^k$.
    AffineLag1 { mul_a: u64, add_b: u64, init: u64 },
}

/// Invertible affine-delayed view mapping latent driver $Z$ onto channel 0 or 1 in
/// [`GeneratorConfig::T2_MultiViewCoupled`].
///
/// Emits $\text{ch}_i(t) = a_i \cdot Z(t - v_i) + b_i \bmod 2^k$ ($Z(u) = 0$ for $u < 0$),
/// with odd $a_i$ so $Z(t - v_i)$ is uniquely recoverable from $\text{ch}_i(t)$.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiViewTransform {
    /// Non-negative observation delay $v_i \ge 0$ relative to $Z(t)$.
    pub delay: usize,
    /// Odd invertible multiplier $a_i$ (`mul_a & 1 == 1`) modulo $2^k$.
    pub mul_a: u64,
    /// Additive offset $b_i \bmod 2^k$.
    pub add_b: u64,
}

impl MultiViewTransform {
    /// Returns a copy with `mul_a` and `add_b` masked to `width`.
    #[must_use]
    pub const fn normalized(self, width: Width) -> Self {
        Self {
            delay: self.delay,
            mul_a: width.normalize(self.mul_a),
            add_b: width.normalize(self.add_b),
        }
    }

    /// Evaluates $a_i \cdot z + b_i \bmod 2^k$.
    #[must_use]
    pub const fn eval(self, width: Width, z_delayed: u64) -> u64 {
        width.add(width.mul(self.mul_a, z_delayed), self.add_b)
    }

    /// Inverts an observed view symbol back to $z \in \mathbb{Z}_{2^k}$ if `mul_a` is odd.
    #[must_use]
    pub const fn try_invert_z(self, width: Width, view_sym: u64) -> Option<u64> {
        let a = width.normalize(self.mul_a);
        if (a & 1) == 0 {
            return None;
        }
        let inv_a = odd_inverse_mod_pow2(a, width);
        Some(width.mul(inv_a, width.sub(view_sym, self.add_b)))
    }

    /// Inverts an observed view symbol back to $z \in \mathbb{Z}_{2^k}$.
    ///
    /// # Panics
    ///
    /// Panics if `self.mul_a` is even mod $2^k$.
    #[must_use]
    pub const fn invert_z(self, width: Width, view_sym: u64) -> u64 {
        self.try_invert_z(width, view_sym)
            .expect("MultiViewTransform requires odd mul_a")
    }
}

/// Target coupling on channel 2 from delayed latent driver $Z$ in [`GeneratorConfig::T2_MultiViewCoupled`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum MultiViewTarget {
    /// $a \cdot Z(t - d) + b \bmod 2^k$.
    Affine { lag: usize, mul_a: u64, add_b: u64 },
    /// $\mathrm{Eqz}(Z(t - d) + b) \bmod 2^k$.
    Eqz {
        lag: usize,
        #[serde(default)]
        add_b: u64,
    },
    /// $Z(t - d_a) + \mathrm{Eqz}(Z(t - d_b)) \bmod 2^k$.
    AddEqz { lag_a: usize, lag_b: usize },
    /// $Z(t - d_a) \cdot \mathrm{Eqz}(Z(t - d_b)) \bmod 2^k$.
    MulEqz { lag_a: usize, lag_b: usize },
    /// $\mathrm{Eqz}(Z(t - d_a)) \cdot \mathrm{Eqz}(Z(t - d_b)) \bmod 2^k$.
    MulEqzPair { lag_a: usize, lag_b: usize },
}

impl MultiViewTarget {
    /// Minimum driver lag referenced by this target rule.
    #[must_use]
    pub const fn min_lag(self) -> usize {
        match self {
            Self::Affine { lag, .. } | Self::Eqz { lag, .. } => lag,
            Self::AddEqz { lag_a, lag_b }
            | Self::MulEqz { lag_a, lag_b }
            | Self::MulEqzPair { lag_a, lag_b } => {
                if lag_a < lag_b {
                    lag_a
                } else {
                    lag_b
                }
            }
        }
    }

    /// Maximum driver lag referenced by this target rule.
    #[must_use]
    pub const fn max_lag(self) -> usize {
        match self {
            Self::Affine { lag, .. } | Self::Eqz { lag, .. } => lag,
            Self::AddEqz { lag_a, lag_b }
            | Self::MulEqz { lag_a, lag_b }
            | Self::MulEqzPair { lag_a, lag_b } => {
                if lag_a > lag_b {
                    lag_a
                } else {
                    lag_b
                }
            }
        }
    }

    /// Returns a copy with constant operands masked to `width`.
    #[must_use]
    pub const fn normalized(self, width: Width) -> Self {
        match self {
            Self::Affine { lag, mul_a, add_b } => Self::Affine {
                lag,
                mul_a: width.normalize(mul_a),
                add_b: width.normalize(add_b),
            },
            Self::Eqz { lag, add_b } => Self::Eqz {
                lag,
                add_b: width.normalize(add_b),
            },
            other => other,
        }
    }

    /// Evaluates the target symbol from delayed latent samples `(z_a, z_b)`.
    ///
    /// Unary variants (`Affine`, `Eqz`) use `z_a` and ignore `z_b`.
    #[must_use]
    pub const fn eval(self, width: Width, z_a: u64, z_b: u64) -> u64 {
        match self {
            Self::Affine { mul_a, add_b, .. } => width.add(width.mul(mul_a, z_a), add_b),
            Self::Eqz { add_b, .. } => width.eqz(width.add(z_a, add_b)),
            Self::AddEqz { .. } => width.add(z_a, width.eqz(z_b)),
            Self::MulEqz { .. } => width.mul(z_a, width.eqz(z_b)),
            Self::MulEqzPair { .. } => width.mul(width.eqz(z_a), width.eqz(z_b)),
        }
    }

    /// Predicts channel 2 strictly causally from a single view channel's past history `channel_history[0..t]`.
    #[must_use]
    pub fn predict_from_view_history(
        self,
        width: Width,
        view: MultiViewTransform,
        channel_history: &[u64],
    ) -> u64 {
        let recover = |lag: usize| -> u64 {
            let Some(tau) = lag.checked_sub(view.delay) else {
                return 0;
            };
            if tau == 0 || channel_history.len() < tau {
                0
            } else {
                view.invert_z(width, channel_history[channel_history.len() - tau])
            }
        };
        match self {
            Self::Affine { lag, .. } | Self::Eqz { lag, .. } => self.eval(width, recover(lag), 0),
            Self::AddEqz { lag_a, lag_b }
            | Self::MulEqz { lag_a, lag_b }
            | Self::MulEqzPair { lag_a, lag_b } => self.eval(width, recover(lag_a), recover(lag_b)),
        }
    }
}

/// Serializable specification for all M0 benchmark generators (Tiers T1, T3b, T3c).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
#[allow(non_camel_case_types)]
pub enum GeneratorConfig {
    /// T1: Constant stream $s(t) = c \bmod 2^k$ ($C_\mu = 0, h_\mu = 0$).
    T1_Constant { value: u64 },
    /// T1: Period-2 alternation $a, b, a, b, \dots \bmod 2^k$.
    T1_Alternating { a: u64, b: u64 },
    /// T1: Arbitrary fixed periodic rhythm `motif[t mod P]`.
    T1_PeriodicMotif { motif: Vec<u64> },
    /// T1: Single-register affine recurrence $s(t+1) = a \cdot s(t) + b \bmod 2^k$.
    T1_AffineLag1 { mul_a: u64, add_b: u64, init: u64 },
    /// T3b: Native ring counter modulo $2^j$ ($1 \le j \le k$).
    T3b_CounterPow2 {
        log2_modulus: u8,
        #[serde(default)]
        init: u64,
    },
    /// T3b: Non-power-of-two counter modulo $n$ ($2 \le n \le 2^k$; tests `EQZ` completeness).
    T3b_CounterModN {
        modulus: u64,
        #[serde(default)]
        init: u64,
    },
    /// T3c: Linear feedback recurrence $s(t) = \sum_{i=1}^L c_i s(t - i) \bmod 2^k$.
    T3c_Lfsr { taps: Vec<u64>, init: Vec<u64> },
    /// T3c: Multi-stage LFSR curriculum stepping through sub-parities before full composition.
    T3c_LfsrCurriculum {
        stages: Vec<LfsrStage>,
        ticks_per_stage: u64,
    },
    /// T2 ($K = 2$): Channel 0 is LFSR $A_0(t)$; Channel 1 is $a \cdot A_0(t - d) + b \bmod 2^k$.
    T2_DelayedAffine {
        driver: LfsrStage,
        lag: usize,
        mul_a: u64,
        add_b: u64,
    },
    /// T2 ($K = 3$): Channels 0, 1 are LFSRs $A_0(t), A_1(t)$; Channel 2 is $A_0(t - d_0) \pm A_1(t - d_1) \bmod 2^k$.
    T2_CrossLinear {
        driver_0: LfsrStage,
        driver_1: LfsrStage,
        lag_0: usize,
        lag_1: usize,
        op: CrossLinearOp,
    },
    /// T2 ($K = 3$): Channels 0, 1 are LFSRs $A_0(t), A_1(t)$; Channel 2 applies a nonlinear operator over $(A_0(t - d_0), A_1(t - d_1))$.
    T2_CrossNonlinear {
        driver_0: LfsrStage,
        driver_1: LfsrStage,
        lag_0: usize,
        lag_1: usize,
        op: CrossNonlinearOp,
    },
    /// T2 ($K = 3$): Multi-view coupled system where latent driver $Z(t)$ feeds two distinct
    /// invertible affine-delayed views on channels 0 and 1, and a causal target coupling on
    /// channel 2 so channel 2 is an exact causal deterministic target of channel 0 alone and
    /// of channel 1 alone.
    T2_MultiViewCoupled {
        /// Latent driver process $Z(t)$.
        driver: MultiViewDriver,
        /// Invertible view mapping $Z$ onto channel 0.
        view_0: MultiViewTransform,
        /// Distinct invertible view mapping $Z$ onto channel 1.
        view_1: MultiViewTransform,
        /// Causal target rule emitted on channel 2.
        target: MultiViewTarget,
    },
    /// T3a ($K \ge 3$): Spatially presented 1D cellular automaton row with periodic wrap.
    T3a_SpatialCA {
        /// Initial cell values `[x_0(0), ..., x_{K-1}(0)]` ($K \ge 3$).
        init: Vec<u64>,
        /// Local neighbourhood update rule applied synchronously to every cell.
        rule: SpatialCaRule,
        /// Optional cyclic spatial index shift applied to output cell `i` (`(i + output_shift) % K`).
        #[serde(default)]
        output_shift: usize,
    },
}

impl GeneratorConfig {
    /// Builds a validated runtime [`TierGenerator`] at uniform bit-width `width`.
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError`] if any parameter is invalid for `width`.
    pub fn build(&self, width: Width) -> Result<TierGenerator, GeneratorError> {
        let kind = match self {
            Self::T1_Constant { value } => RuntimeKind::Constant {
                val: width.normalize(*value),
            },
            Self::T1_Alternating { a, b } => RuntimeKind::Alternating {
                a: width.normalize(*a),
                b: width.normalize(*b),
                phase: false,
            },
            Self::T1_PeriodicMotif { motif } => {
                if motif.is_empty() {
                    return Err(GeneratorError::EmptyMotif);
                }
                let norm: Vec<u64> = motif.iter().map(|&x| width.normalize(x)).collect();
                RuntimeKind::PeriodicMotif {
                    motif: norm,
                    idx: 0,
                }
            }
            Self::T1_AffineLag1 { mul_a, add_b, init } => {
                let s0 = width.normalize(*init);
                RuntimeKind::AffineLag1 {
                    mul_a: width.normalize(*mul_a),
                    add_b: width.normalize(*add_b),
                    init: s0,
                    state: s0,
                }
            }
            Self::T3b_CounterPow2 { log2_modulus, init } => {
                if *log2_modulus == 0 || *log2_modulus > width.bits() {
                    return Err(GeneratorError::InvalidPow2Modulus {
                        log2_modulus: *log2_modulus,
                        width_bits: width.bits(),
                    });
                }
                let mask = if *log2_modulus == 64 {
                    u64::MAX
                } else {
                    (1u64 << *log2_modulus) - 1
                };
                let s0 = *init & mask;
                RuntimeKind::CounterPow2 {
                    log2_modulus: *log2_modulus,
                    mod_mask: mask,
                    init: s0,
                    state: s0,
                }
            }
            Self::T3b_CounterModN { modulus, init } => {
                let max_allowed = width.cardinality();
                if *modulus < 2 || u128::from(*modulus) > max_allowed {
                    return Err(GeneratorError::InvalidModulus {
                        modulus: *modulus,
                        max_allowed,
                    });
                }
                let s0 = *init % *modulus;
                RuntimeKind::CounterModN {
                    modulus: *modulus,
                    init: s0,
                    state: s0,
                }
            }
            Self::T3c_Lfsr { taps, init } => {
                if taps.is_empty() || taps.len() != init.len() {
                    return Err(GeneratorError::InvalidLfsrLengths {
                        taps_len: taps.len(),
                        init_len: init.len(),
                    });
                }
                let norm_taps: Vec<u64> = taps.iter().map(|&c| width.normalize(c)).collect();
                let norm_init: Vec<u64> = init.iter().map(|&x| width.normalize(x)).collect();
                RuntimeKind::Lfsr {
                    taps: norm_taps,
                    init: norm_init.clone(),
                    window: norm_init,
                }
            }
            Self::T3c_LfsrCurriculum {
                stages,
                ticks_per_stage,
            } => {
                if stages.is_empty() || *ticks_per_stage == 0 {
                    return Err(GeneratorError::InvalidCurriculum);
                }
                let mut norm_stages = Vec::with_capacity(stages.len());
                for st in stages {
                    if st.taps.is_empty() || st.taps.len() != st.init.len() {
                        return Err(GeneratorError::InvalidLfsrLengths {
                            taps_len: st.taps.len(),
                            init_len: st.init.len(),
                        });
                    }
                    norm_stages.push(LfsrStage {
                        taps: st.taps.iter().map(|&c| width.normalize(c)).collect(),
                        init: st.init.iter().map(|&x| width.normalize(x)).collect(),
                    });
                }
                let first_window = norm_stages[0].init.clone();
                RuntimeKind::LfsrCurriculum {
                    stages: norm_stages,
                    ticks_per_stage: *ticks_per_stage,
                    stage_idx: 0,
                    stage_tick: 0,
                    window: first_window,
                }
            }
            Self::T2_DelayedAffine {
                driver,
                lag,
                mul_a,
                add_b,
            } => {
                if *lag == 0 {
                    return Err(GeneratorError::InvalidCrossLag { lag: *lag });
                }
                if driver.taps.is_empty() || driver.taps.len() != driver.init.len() {
                    return Err(GeneratorError::InvalidLfsrLengths {
                        taps_len: driver.taps.len(),
                        init_len: driver.init.len(),
                    });
                }
                let norm_taps: Vec<u64> = driver.taps.iter().map(|&c| width.normalize(c)).collect();
                let norm_init: Vec<u64> = driver.init.iter().map(|&x| width.normalize(x)).collect();
                RuntimeKind::T2DelayedAffine {
                    taps: norm_taps,
                    init: norm_init.clone(),
                    window: norm_init,
                    lag: *lag,
                    hist: VecDeque::from(vec![0u64; *lag]),
                    mul_a: width.normalize(*mul_a),
                    add_b: width.normalize(*add_b),
                }
            }
            Self::T2_CrossLinear {
                driver_0,
                driver_1,
                lag_0,
                lag_1,
                op,
            } => Self::build_t2_dual_driver(
                width,
                driver_0,
                driver_1,
                *lag_0,
                *lag_1,
                T2DualOp::Linear(*op),
            )?,
            Self::T2_CrossNonlinear {
                driver_0,
                driver_1,
                lag_0,
                lag_1,
                op,
            } => Self::build_t2_dual_driver(
                width,
                driver_0,
                driver_1,
                *lag_0,
                *lag_1,
                T2DualOp::Nonlinear(*op),
            )?,
            Self::T2_MultiViewCoupled {
                driver,
                view_0,
                view_1,
                target,
            } => Self::build_t2_multiview(width, driver, *view_0, *view_1, *target)?,
            Self::T3a_SpatialCA {
                init,
                rule,
                output_shift,
            } => {
                let channels = init.len();
                if channels < 3 || channels > usize::from(u16::MAX) {
                    return Err(GeneratorError::InvalidCaChannels { channels });
                }
                if matches!(rule, SpatialCaRule::Elementary { .. }) && width.bits() != 1 {
                    return Err(GeneratorError::InvalidCaRuleForWidth {
                        width_bits: width.bits(),
                    });
                }
                let norm_init: Vec<u64> = init.iter().map(|&x| width.normalize(x)).collect();
                RuntimeKind::T3aSpatialCa {
                    row: norm_init.clone(),
                    init: norm_init,
                    rule: rule.normalized(width),
                    output_shift: *output_shift % channels,
                }
            }
        };

        Ok(TierGenerator {
            label: self.default_label(),
            width,
            kind,
        })
    }

    fn build_t2_dual_driver(
        width: Width,
        driver_0: &LfsrStage,
        driver_1: &LfsrStage,
        lag_0: usize,
        lag_1: usize,
        op: T2DualOp,
    ) -> Result<RuntimeKind, GeneratorError> {
        if lag_0 == 0 {
            return Err(GeneratorError::InvalidCrossLag { lag: lag_0 });
        }
        if lag_1 == 0 {
            return Err(GeneratorError::InvalidCrossLag { lag: lag_1 });
        }
        for d in [driver_0, driver_1] {
            if d.taps.is_empty() || d.taps.len() != d.init.len() {
                return Err(GeneratorError::InvalidLfsrLengths {
                    taps_len: d.taps.len(),
                    init_len: d.init.len(),
                });
            }
        }
        let taps_0: Vec<u64> = driver_0.taps.iter().map(|&c| width.normalize(c)).collect();
        let init_0: Vec<u64> = driver_0.init.iter().map(|&x| width.normalize(x)).collect();
        let taps_1: Vec<u64> = driver_1.taps.iter().map(|&c| width.normalize(c)).collect();
        let init_1: Vec<u64> = driver_1.init.iter().map(|&x| width.normalize(x)).collect();
        Ok(RuntimeKind::T2DualDriver {
            taps_0,
            window_0: init_0.clone(),
            init_0,
            taps_1,
            window_1: init_1.clone(),
            init_1,
            lag_0,
            hist_0: VecDeque::from(vec![0u64; lag_0]),
            lag_1,
            hist_1: VecDeque::from(vec![0u64; lag_1]),
            op,
        })
    }

    fn build_t2_multiview(
        width: Width,
        driver: &MultiViewDriver,
        view_0: MultiViewTransform,
        view_1: MultiViewTransform,
        target: MultiViewTarget,
    ) -> Result<RuntimeKind, GeneratorError> {
        let runtime_driver = MultiViewRuntimeDriver::from_config(width, driver)?;
        let v0 = view_0.normalized(width);
        let v1 = view_1.normalized(width);
        for (channel, view) in [(0u16, v0), (1u16, v1)] {
            if (view.mul_a & 1) == 0 {
                return Err(GeneratorError::NonInvertibleViewMultiplier {
                    channel,
                    mul_a: view.mul_a,
                });
            }
        }
        if v0 == v1 {
            return Err(GeneratorError::DuplicateViewTransform);
        }
        let target_norm = target.normalized(width);
        let min_lag = target_norm.min_lag();
        for (channel, view) in [(0u16, v0), (1u16, v1)] {
            if min_lag <= view.delay {
                return Err(GeneratorError::NonCausalMultiViewLag {
                    channel,
                    view_delay: view.delay,
                    target_lag: min_lag,
                });
            }
        }
        let max_delay = target_norm.max_lag().max(v0.delay).max(v1.delay);
        debug_assert!(max_delay >= 1);
        Ok(RuntimeKind::T2MultiViewCoupled {
            driver: runtime_driver,
            view_0: v0,
            view_1: v1,
            target: target_norm,
            max_delay,
            hist: VecDeque::from(vec![0u64; max_delay]),
        })
    }

    fn default_label(&self) -> String {
        match self {
            Self::T1_Constant { value } => format!("T1_Constant({value})"),
            Self::T1_Alternating { a, b } => format!("T1_Alternating({a},{b})"),
            Self::T1_PeriodicMotif { motif } => format!("T1_PeriodicMotif(len={})", motif.len()),
            Self::T1_AffineLag1 { mul_a, add_b, .. } => format!("T1_AffineLag1({mul_a}x+{add_b})"),
            Self::T3b_CounterPow2 { log2_modulus, .. } => {
                format!("T3b_CounterPow2(2^{log2_modulus})")
            }
            Self::T3b_CounterModN { modulus, .. } => format!("T3b_CounterModN(mod {modulus})"),
            Self::T3c_Lfsr { taps, .. } => format!("T3c_Lfsr(L={})", taps.len()),
            Self::T3c_LfsrCurriculum { stages, .. } => {
                format!("T3c_LfsrCurriculum(stages={})", stages.len())
            }
            Self::T2_DelayedAffine {
                lag, mul_a, add_b, ..
            } => format!("T2_DelayedAffine(d={lag},{mul_a}x+{add_b})"),
            Self::T2_CrossLinear {
                lag_0, lag_1, op, ..
            } => format!("T2_CrossLinear({op:?},d0={lag_0},d1={lag_1})"),
            Self::T2_CrossNonlinear {
                lag_0, lag_1, op, ..
            } => format!("T2_CrossNonlinear({op:?},d0={lag_0},d1={lag_1})"),
            Self::T2_MultiViewCoupled {
                driver,
                view_0,
                view_1,
                target,
            } => {
                let d_tag = match driver {
                    MultiViewDriver::Lfsr { stage } => format!("Lfsr(L={})", stage.taps.len()),
                    MultiViewDriver::PeriodicMotif { motif } => {
                        format!("Periodic(P={})", motif.len())
                    }
                    MultiViewDriver::AffineLag1 { mul_a, add_b, .. } => {
                        format!("Affine1({mul_a}x+{add_b})")
                    }
                };
                format!(
                    "T2_MultiViewCoupled({d_tag},v0=({},{}x+{}),v1=({},{}x+{}),tgt={target:?})",
                    view_0.delay,
                    view_0.mul_a,
                    view_0.add_b,
                    view_1.delay,
                    view_1.mul_a,
                    view_1.add_b
                )
            }
            Self::T3a_SpatialCA {
                init,
                rule,
                output_shift,
            } => format!(
                "T3a_SpatialCA(K={},shift={},rule={rule:?})",
                init.len(),
                output_shift % init.len().max(1)
            ),
        }
    }

    /// Standard Tier-1 benchmark suite (originally defined in M0 Gate G3).
    #[must_use]
    pub fn m0_t1_suite(width: Width) -> Vec<Self> {
        let high = if width.bits() == 1 { 1 } else { 3 };
        vec![
            Self::T1_Constant { value: 1 },
            Self::T1_Alternating { a: 0, b: high },
            Self::T1_PeriodicMotif {
                motif: vec![0, 1, high],
            },
            Self::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
        ]
    }
}

mod tier_gen;
pub use tier_gen::{MultiChannelProductGenerator, TargetChannelGenerator, TierGenerator};
use tier_gen::{MultiViewRuntimeDriver, RuntimeKind, T2DualOp};

#[cfg(test)]
mod tests;
