//! Milestone M5 Phase W1 task registry for `explore-m5` (`docs/milestone_5_plan.md` §§2.2, 3).
//!
//! Defines the four Phase 2 exploratory sub-sweeps:
//! - **(a) `BeforeAfter`**: $q \in \{0, 0.002, 0.005, 0.01, 0.02\}$ across $k \in \{1, 2, 4, 8\}$ on
//!   compact `M4c`-like memoryless and stateful motifs (`LegacyFixedScaffolding` vs `PrequentialKt`).
//! - **(b) `W1Factorial` (`G5.3a`)**: `Clean`, coupled `Noisy`, and `IndependentBitFlip` sensitivity
//!   check across $k \in \{2, 4, 8\}$ native vs deterministically bit-sliced $k = 1$, plus
//!   equal-compute baselines (`RandomSearch`, `CGP`, `CrossChannelCtw`, `ReedsSloane`, `Rnn`).
//! - **(c) `G53bAblation`**: Same-width $k \in \{4, 8\}$ `Graded` vs `BinaryMatchMismatch` residual
//!   ablation on representative `T1`/`T2` and `T3a`/`T3b` tasks.
//! - **(d) `K8Audit` (`UMQ-4`)**: $k = 8$ exact algebraic vs sampled (`8`) sensitivity audit tasks.

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::env::tiers::SpatialCaRule;
use crate::env::w1_streams::W1NoiseSpec;
use crate::env::{
    GeneratorConfig, LfsrStage, MultiViewDriver, MultiViewTarget, MultiViewTransform,
};
use crate::stats::GateRegime;
use crate::substrate::Width;

/// Default W1 episode horizon $T_{\max}$ (covers $W_{\text{obs}}(8) = 640$ plus multiple sprout/lock cycles).
pub const DEFAULT_W1_HORIZON: u64 = 2_000;
/// Arm-invariant grounded reconstructed-word lock window $W_{\text{lock}}$ (`§3.2`).
pub const DEFAULT_W1_LOCK_WINDOW: usize = 64;
/// Default equal-compute replay `TickBudget` per arm / baseline.
pub const DEFAULT_W1_EVAL_BUDGET: u64 = 200_000;
/// Low-noise grid $q$ for the before/after diagnostic-law sub-sweep (`§2.2.1`).
pub const BEFORE_AFTER_Q_GRID: [f64; 5] = [0.0, 0.002, 0.005, 0.01, 0.02];
/// Representative coupled per-bit noise rate $q$ for Phase 2 `W1Factorial` and `G53bAblation`.
pub const DEFAULT_W1_NOISY_Q: f64 = 0.01;

/// Sub-sweep selector for `arkhe explore-m5 --mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum WidthSweepMode {
    /// Run all four Phase 2 sub-sweeps `(a)`, `(b)`, `(c)`, `(d)`.
    #[default]
    All,
    /// `(a)` Before/after `LegacyFixedScaffolding` vs `PrequentialKt` low-noise sub-sweep.
    BeforeAfter,
    /// `(b)` Principal W1 native-vs-bit-sliced factorial (`G5.3a`) + baselines.
    W1Factorial,
    /// `(c)` Same-width `G5.3b` graded vs binary match/mismatch residual ablation.
    G53bAblation,
    /// `(d)` $k = 8$ exact vs sampled sensitivity & runtime audit (`UMQ-4`).
    K8Audit,
    /// Cross-width ring-fragment `TRUNC` transfer ($k' \in \{4, 8\} \to k \in \{1, 2, 4\}$).
    TruncTransfer,
    /// M5 Phase 4b heterogeneous mixed-width vs homogeneous $k_{\text{hi}}$-only pilot (`W2`).
    W2Heterogeneous,
}

impl WidthSweepMode {
    /// Canonical lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::BeforeAfter => "before-after",
            Self::W1Factorial => "w1-factorial",
            Self::G53bAblation => "g53b-ablation",
            Self::K8Audit => "k8-audit",
            Self::TruncTransfer => "trunc-transfer",
            Self::W2Heterogeneous => "w2-heterogeneous",
        }
    }
}

/// Canonical W1 task family label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum WidthTaskFamily {
    /// `M4c`-like memoryless reactive affine lag-1 motif (`T2_DelayedAffine`, `lag=1`).
    M4cMemorylessReactive,
    /// `M4c`-like stateful periodic rhythm motif (`T1_PeriodicMotif`).
    M4cStatefulPeriodic,
    /// `M4c`-like stateful ring counter motif (`T3b_CounterPow2`).
    M4cStatefulCounter,
    /// `T1`: single-register affine recurrence $x_{t+1} = a x_t + b \bmod 2^k$.
    T1Affine,
    /// `T2`: delayed cross-channel affine coupling from LFSR driver.
    T2DelayedAffine,
    /// `T2`: two-driver delayed linear sum modulo $2^k$.
    T2CrossLinear,
    /// `T2`: two-driver multi-view coupled `AddEqz`/`MulEqz` target.
    T2MultiView,
    /// `T3b`: power-of-two ring counter $\bmod 2^k$.
    T3bCounterPow2,
    /// `T3b`: non-power-of-two counter $\bmod n$ (`EQZ` completeness).
    T3bCounterModN,
    /// `T3a`: 1D periodic-wrap spatial CA over $\mathbb{Z}_{2^k}$.
    T3aSpatialCa,
    /// `T3c`: 2-tap Fibonacci LFSR over $\mathbb{Z}_{2^k}$.
    T3cLfsr,
}

impl WidthTaskFamily {
    /// Stable short family name for reports and tables.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::M4cMemorylessReactive => "M4cMemoryless",
            Self::M4cStatefulPeriodic => "M4cPeriodic",
            Self::M4cStatefulCounter => "M4cCounter",
            Self::T1Affine => "T1_Affine",
            Self::T2DelayedAffine => "T2_DelayedAffine",
            Self::T2CrossLinear => "T2_CrossLinear",
            Self::T2MultiView => "T2_MultiView",
            Self::T3bCounterPow2 => "T3b_CounterPow2",
            Self::T3bCounterModN => "T3b_CounterModN",
            Self::T3aSpatialCa => "T3a_SpatialCA",
            Self::T3cLfsr => "T3c_LFSR",
        }
    }
}

/// Complete specification for one Phase 2 W1 benchmark task cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidthTaskSpec {
    /// Stable cell identifier.
    pub id: String,
    /// Sub-sweep ownership (`BeforeAfter`, `W1Factorial`, `G53bAblation`, `K8Audit`).
    pub sweep_mode: WidthSweepMode,
    /// Benchmark family.
    pub family: WidthTaskFamily,
    /// Whether the target requires internal register state (vs 1-tick reactive mapping).
    pub is_stateful: bool,
    /// Native symbol width $k \in \{1, 2, 4, 8\}$.
    pub width: Width,
    /// Clean underlying generator specification.
    pub generator: GeneratorConfig,
    /// Declared target output port(s) evaluated for lock and external MDL.
    pub target_ports: Vec<u16>,
    /// Number of noisy input channels entering a reactive target port (for $H_{\text{react,port}}$).
    pub reactive_noisy_inputs: usize,
    /// Declared channel noise specification (`Clean`, `CoupledWordSubstitution`, or `IndependentBitFlip`).
    pub noise: W1NoiseSpec,
    /// Episode horizon $T_{\max}$.
    pub horizon: u64,
    /// `Clean` vs `Noisy` stratum.
    pub regime: GateRegime,
    /// Whether to evaluate the five equal-compute baselines on this task (`G5.3a`).
    pub include_baselines: bool,
}

fn lfsr_driver_a() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 1],
        init: vec![1, 0],
    }
}

fn lfsr_driver_b() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 2],
        init: vec![1, 1],
    }
}

fn width_for_bits(bits: u8) -> Width {
    Width::new(bits).expect("W1 width bits in {1, 2, 4, 8}")
}

fn periodic_motif_for_width(bits: u8) -> Vec<u64> {
    match bits {
        1 => vec![1, 1, 0],
        2 => vec![0, 1, 3],
        4 => vec![1, 5, 11],
        8 => vec![17, 85, 203],
        _ => vec![1, 0, 1],
    }
}

fn mod_n_for_width(bits: u8) -> u64 {
    match bits {
        2 => 3,
        4 => 10,
        8 => 13,
        _ => 3,
    }
}

/// Builds `(a)` Before/After diagnostic-law low-noise sub-sweep tasks ($q \in \{0..0.02\}$, $k \in \{1,2,4,8\}$).
#[must_use]
pub fn before_after_tasks() -> Vec<WidthTaskSpec> {
    let mut tasks = Vec::new();
    for &bits in &[1u8, 2, 4, 8] {
        let width = width_for_bits(bits);
        let motifs = [
            (
                WidthTaskFamily::M4cMemorylessReactive,
                false,
                GeneratorConfig::T2_DelayedAffine {
                    driver: lfsr_driver_a(),
                    lag: 1,
                    mul_a: 3,
                    add_b: 1,
                },
                vec![1u16],
                1usize,
            ),
            (
                WidthTaskFamily::M4cStatefulPeriodic,
                true,
                GeneratorConfig::T1_PeriodicMotif {
                    motif: periodic_motif_for_width(bits),
                },
                vec![0u16],
                1usize,
            ),
            (
                WidthTaskFamily::M4cStatefulCounter,
                true,
                GeneratorConfig::T3b_CounterPow2 {
                    log2_modulus: bits,
                    init: 0,
                },
                vec![0u16],
                1usize,
            ),
        ];
        for (family, is_stateful, generator, target_ports, reactive_noisy_inputs) in motifs {
            for &q in &BEFORE_AFTER_Q_GRID {
                let noise = if q == 0.0 {
                    W1NoiseSpec::Clean
                } else {
                    W1NoiseSpec::CoupledWordSubstitution { q_per_bit: q }
                };
                let regime = if noise.is_clean() {
                    GateRegime::Clean
                } else {
                    GateRegime::Noisy
                };
                tasks.push(WidthTaskSpec {
                    id: format!("BA:{}:k{bits}:q={q}", family.as_str()),
                    sweep_mode: WidthSweepMode::BeforeAfter,
                    family,
                    is_stateful,
                    width,
                    generator: generator.clone(),
                    target_ports: target_ports.clone(),
                    reactive_noisy_inputs,
                    noise,
                    horizon: DEFAULT_W1_HORIZON,
                    regime,
                    include_baselines: false,
                });
            }
        }
    }
    tasks
}

fn factorial_family_specs(
    bits: u8,
) -> Vec<(WidthTaskFamily, bool, GeneratorConfig, Vec<u16>, usize)> {
    vec![
        (
            WidthTaskFamily::T1Affine,
            true,
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 5,
                add_b: 3,
                init: 1,
            },
            vec![0],
            1,
        ),
        (
            WidthTaskFamily::T2DelayedAffine,
            false,
            GeneratorConfig::T2_DelayedAffine {
                driver: lfsr_driver_a(),
                lag: 1,
                mul_a: 3,
                add_b: 1,
            },
            vec![1],
            1,
        ),
        (
            WidthTaskFamily::T2CrossLinear,
            false,
            GeneratorConfig::T2_CrossLinear {
                driver_0: lfsr_driver_a(),
                driver_1: lfsr_driver_b(),
                lag_0: 1,
                lag_1: 1,
                op: crate::env::CrossLinearOp::Add,
            },
            vec![2],
            2,
        ),
        (
            WidthTaskFamily::T3bCounterPow2,
            true,
            GeneratorConfig::T3b_CounterPow2 {
                log2_modulus: bits,
                init: 0,
            },
            vec![0],
            1,
        ),
        (
            WidthTaskFamily::T3bCounterModN,
            true,
            GeneratorConfig::T3b_CounterModN {
                modulus: mod_n_for_width(bits),
                init: 0,
            },
            vec![0],
            1,
        ),
        (
            WidthTaskFamily::T3aSpatialCa,
            true,
            GeneratorConfig::T3a_SpatialCA {
                init: vec![1, 0, 2],
                rule: SpatialCaRule::NeighbourhoodAffine {
                    w_left: 1,
                    w_center: 1,
                    w_right: 1,
                    add_const: 0,
                },
                output_shift: 0,
            },
            vec![0, 1, 2],
            3,
        ),
        (
            WidthTaskFamily::T3cLfsr,
            true,
            GeneratorConfig::T3c_Lfsr {
                taps: vec![1, 3],
                init: vec![1, 2],
            },
            vec![0],
            2,
        ),
    ]
}

/// Builds `(b)` principal W1 native-vs-bit-sliced factorial tasks (`G5.3a`) across $k \in \{2, 4, 8\}$.
#[must_use]
pub fn w1_factorial_tasks() -> Vec<WidthTaskSpec> {
    let mut tasks = Vec::new();
    let noise_conditions = [
        ("clean", W1NoiseSpec::Clean, true),
        (
            "coupled_noisy",
            W1NoiseSpec::CoupledWordSubstitution {
                q_per_bit: DEFAULT_W1_NOISY_Q,
            },
            true,
        ),
        (
            "indep_bit_noisy",
            W1NoiseSpec::IndependentBitFlip {
                q_per_bit: DEFAULT_W1_NOISY_Q,
            },
            false,
        ),
    ];
    for &bits in &[2u8, 4, 8] {
        let width = width_for_bits(bits);
        for (family, is_stateful, generator, target_ports, reactive_noisy_inputs) in
            factorial_family_specs(bits)
        {
            for &(noise_tag, noise, include_baselines) in &noise_conditions {
                let regime = if noise.is_clean() {
                    GateRegime::Clean
                } else {
                    GateRegime::Noisy
                };
                tasks.push(WidthTaskSpec {
                    id: format!("W1:{}:k{bits}:{noise_tag}", family.as_str()),
                    sweep_mode: WidthSweepMode::W1Factorial,
                    family,
                    is_stateful,
                    width,
                    generator: generator.clone(),
                    target_ports: target_ports.clone(),
                    reactive_noisy_inputs,
                    noise,
                    horizon: DEFAULT_W1_HORIZON,
                    regime,
                    include_baselines,
                });
            }
        }
    }
    tasks
}

/// Builds `(c)` same-width `G5.3b` residual ablation tasks (`Graded` vs `BinaryMatchMismatch`) at $k \in \{4, 8\}$.
#[must_use]
pub fn g53b_ablation_tasks() -> Vec<WidthTaskSpec> {
    let mut tasks = Vec::new();
    let noise_conditions = [
        ("clean", W1NoiseSpec::Clean),
        (
            "coupled_noisy",
            W1NoiseSpec::CoupledWordSubstitution {
                q_per_bit: DEFAULT_W1_NOISY_Q,
            },
        ),
    ];
    for &bits in &[4u8, 8] {
        let width = width_for_bits(bits);
        let families = [
            (
                WidthTaskFamily::T1Affine,
                true,
                GeneratorConfig::T1_AffineLag1 {
                    mul_a: 5,
                    add_b: 3,
                    init: 1,
                },
                vec![0],
                1,
            ),
            (
                WidthTaskFamily::T2DelayedAffine,
                false,
                GeneratorConfig::T2_DelayedAffine {
                    driver: lfsr_driver_a(),
                    lag: 1,
                    mul_a: 3,
                    add_b: 1,
                },
                vec![1],
                1,
            ),
            (
                WidthTaskFamily::T2MultiView,
                true,
                GeneratorConfig::T2_MultiViewCoupled {
                    driver: MultiViewDriver::AffineLag1 {
                        mul_a: 5,
                        add_b: 3,
                        init: 1,
                    },
                    view_0: MultiViewTransform {
                        delay: 0,
                        mul_a: 1,
                        add_b: 0,
                    },
                    view_1: MultiViewTransform {
                        delay: 0,
                        mul_a: 3,
                        add_b: 1,
                    },
                    target: MultiViewTarget::AddEqz { lag_a: 1, lag_b: 2 },
                },
                vec![2],
                2,
            ),
            (
                WidthTaskFamily::T3bCounterModN,
                true,
                GeneratorConfig::T3b_CounterModN {
                    modulus: mod_n_for_width(bits),
                    init: 0,
                },
                vec![0],
                1,
            ),
            (
                WidthTaskFamily::T3aSpatialCa,
                true,
                GeneratorConfig::T3a_SpatialCA {
                    init: vec![1, 0, 2],
                    rule: SpatialCaRule::NeighbourhoodAffine {
                        w_left: 1,
                        w_center: 1,
                        w_right: 1,
                        add_const: 0,
                    },
                    output_shift: 0,
                },
                vec![0, 1, 2],
                3,
            ),
        ];
        for (family, is_stateful, generator, target_ports, reactive_noisy_inputs) in families {
            for &(noise_tag, noise) in &noise_conditions {
                let regime = if noise.is_clean() {
                    GateRegime::Clean
                } else {
                    GateRegime::Noisy
                };
                tasks.push(WidthTaskSpec {
                    id: format!("G53b:{}:k{bits}:{noise_tag}", family.as_str()),
                    sweep_mode: WidthSweepMode::G53bAblation,
                    family,
                    is_stateful,
                    width,
                    generator: generator.clone(),
                    target_ports: target_ports.clone(),
                    reactive_noisy_inputs,
                    noise,
                    horizon: DEFAULT_W1_HORIZON,
                    regime,
                    include_baselines: false,
                });
            }
        }
    }
    tasks
}

/// Builds `(d)` $k = 8$ sensitivity & runtime audit tasks (`UMQ-4`).
#[must_use]
pub fn k8_audit_tasks() -> Vec<WidthTaskSpec> {
    let w8 = width_for_bits(8);
    vec![
        WidthTaskSpec {
            id: "K8Audit:T1_Affine:k8:clean".to_owned(),
            sweep_mode: WidthSweepMode::K8Audit,
            family: WidthTaskFamily::T1Affine,
            is_stateful: true,
            width: w8,
            generator: GeneratorConfig::T1_AffineLag1 {
                mul_a: 5,
                add_b: 3,
                init: 1,
            },
            target_ports: vec![0],
            reactive_noisy_inputs: 1,
            noise: W1NoiseSpec::Clean,
            horizon: DEFAULT_W1_HORIZON,
            regime: GateRegime::Clean,
            include_baselines: false,
        },
        WidthTaskSpec {
            id: "K8Audit:T2_MultiView:k8:clean".to_owned(),
            sweep_mode: WidthSweepMode::K8Audit,
            family: WidthTaskFamily::T2MultiView,
            is_stateful: true,
            width: w8,
            generator: GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::AffineLag1 {
                    mul_a: 5,
                    add_b: 3,
                    init: 1,
                },
                view_0: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 3,
                    add_b: 1,
                },
                target: MultiViewTarget::AddEqz { lag_a: 1, lag_b: 2 },
            },
            target_ports: vec![2],
            reactive_noisy_inputs: 2,
            noise: W1NoiseSpec::Clean,
            horizon: DEFAULT_W1_HORIZON,
            regime: GateRegime::Clean,
            include_baselines: false,
        },
        WidthTaskSpec {
            id: "K8Audit:T3b_CounterModN:k8:coupled_noisy".to_owned(),
            sweep_mode: WidthSweepMode::K8Audit,
            family: WidthTaskFamily::T3bCounterModN,
            is_stateful: true,
            width: w8,
            generator: GeneratorConfig::T3b_CounterModN {
                modulus: 13,
                init: 0,
            },
            target_ports: vec![0],
            reactive_noisy_inputs: 1,
            noise: W1NoiseSpec::CoupledWordSubstitution {
                q_per_bit: DEFAULT_W1_NOISY_Q,
            },
            horizon: DEFAULT_W1_HORIZON,
            regime: GateRegime::Noisy,
            include_baselines: false,
        },
        WidthTaskSpec {
            id: "K8Audit:T3a_SpatialCA:k8:clean".to_owned(),
            sweep_mode: WidthSweepMode::K8Audit,
            family: WidthTaskFamily::T3aSpatialCa,
            is_stateful: true,
            width: w8,
            generator: GeneratorConfig::T3a_SpatialCA {
                init: vec![1, 0, 2],
                rule: SpatialCaRule::NeighbourhoodAffine {
                    w_left: 1,
                    w_center: 1,
                    w_right: 1,
                    add_const: 0,
                },
                output_shift: 0,
            },
            target_ports: vec![0, 1, 2],
            reactive_noisy_inputs: 3,
            noise: W1NoiseSpec::Clean,
            horizon: DEFAULT_W1_HORIZON,
            regime: GateRegime::Clean,
            include_baselines: false,
        },
    ]
}

/// Returns all tasks belonging to `mode`.
#[must_use]
pub fn width_task_registry(mode: WidthSweepMode) -> Vec<WidthTaskSpec> {
    match mode {
        WidthSweepMode::All => {
            let mut all = before_after_tasks();
            all.extend(w1_factorial_tasks());
            all.extend(g53b_ablation_tasks());
            all.extend(k8_audit_tasks());
            all
        }
        WidthSweepMode::BeforeAfter => before_after_tasks(),
        WidthSweepMode::W1Factorial => w1_factorial_tasks(),
        WidthSweepMode::G53bAblation => g53b_ablation_tasks(),
        WidthSweepMode::K8Audit => k8_audit_tasks(),
        WidthSweepMode::TruncTransfer | WidthSweepMode::W2Heterogeneous => Vec::new(),
    }
}

/// Phase W2 heterogeneous mixed-width task families (`ext_coupling`, `trunc_coupling`, `mixed_bank`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum W2TaskFamily {
    /// Narrow `k_lo` + wide `k_hi` feeding wide `k_hi` target via `EXT`.
    NarrowToWideExt,
    /// Wide `k_hi` + narrow `k_lo` feeding narrow `k_lo` target via `TRUNC`.
    WideToNarrowTrunc,
    /// Four-channel mixed bank with simultaneous `k_lo` (`TRUNC`) and `k_hi` (`EXT`) targets.
    MultiChannelMixedBank,
}

impl W2TaskFamily {
    /// Canonical lowercase family tag for reports and IDs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NarrowToWideExt => "ext_coupling",
            Self::WideToNarrowTrunc => "trunc_coupling",
            Self::MultiChannelMixedBank => "mixed_bank",
        }
    }
}

/// Specification of one mixed-width `(k_lo, k_hi, noise)` W2 pilot task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W2TaskSpec {
    pub id: String,
    pub family: W2TaskFamily,
    pub k_lo: Width,
    pub k_hi: Width,
    pub channel_widths: Vec<Width>,
    pub target_ports: Vec<u16>,
    pub reactive_noisy_inputs: usize,
    pub noise: W1NoiseSpec,
    pub horizon: u64,
    pub regime: GateRegime,
}

/// Builds the 24 Phase W2 heterogeneous vs homogeneous `k_hi`-only tasks across
/// `k_lo in {1, 2}`, `k_hi in {4, 8}`, Clean + coupled Noisy (`q = 0.01`).
#[must_use]
pub fn w2_heterogeneous_tasks() -> Vec<W2TaskSpec> {
    let mut tasks = Vec::with_capacity(24);
    let noise_conditions = [
        ("clean", W1NoiseSpec::Clean, GateRegime::Clean),
        (
            "coupled_noisy",
            W1NoiseSpec::CoupledWordSubstitution {
                q_per_bit: DEFAULT_W1_NOISY_Q,
            },
            GateRegime::Noisy,
        ),
    ];
    let families = [
        W2TaskFamily::NarrowToWideExt,
        W2TaskFamily::WideToNarrowTrunc,
        W2TaskFamily::MultiChannelMixedBank,
    ];
    for &lo_bits in &[1u8, 2] {
        let k_lo = width_for_bits(lo_bits);
        for &hi_bits in &[4u8, 8] {
            let k_hi = width_for_bits(hi_bits);
            for family in families {
                let (channel_widths, target_ports) = match family {
                    W2TaskFamily::NarrowToWideExt => (vec![k_lo, k_hi, k_hi], vec![2]),
                    W2TaskFamily::WideToNarrowTrunc => (vec![k_hi, k_lo, k_lo], vec![2]),
                    W2TaskFamily::MultiChannelMixedBank => {
                        (vec![k_lo, k_hi, k_lo, k_hi], vec![2, 3])
                    }
                };
                for &(noise_tag, noise, regime) in &noise_conditions {
                    tasks.push(W2TaskSpec {
                        id: format!("W2:{}:k{lo_bits}_k{hi_bits}:{noise_tag}", family.as_str()),
                        family,
                        k_lo,
                        k_hi,
                        channel_widths: channel_widths.clone(),
                        target_ports: target_ports.clone(),
                        reactive_noisy_inputs: 2,
                        noise,
                        horizon: DEFAULT_W1_HORIZON,
                        regime,
                    });
                }
            }
        }
    }
    tasks
}

/// Paired mixed-width stream generated once at canonical widths `task.channel_widths`.
#[derive(Clone, Debug, PartialEq)]
pub struct CoupledW2Stream {
    pub channel_widths: Vec<Width>,
    pub clean_words: Vec<Vec<u64>>,
    pub observed_words: Vec<Vec<u64>>,
    pub epsilon_lo: f64,
    pub epsilon_hi: f64,
    pub common_stream_digest_identical: bool,
}

fn sample_uniform_01(rng: &mut rand_chacha::ChaCha8Rng) -> f64 {
    use rand_core::Rng as _;
    ((rng.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

fn sample_distinct_at_width(rng: &mut rand_chacha::ChaCha8Rng, width: Width, clean: u64) -> u64 {
    use rand_core::Rng as _;
    if width.bits() == 1 {
        return (clean & 1) ^ 1;
    }
    let num_alt = (1u64 << width.bits()) - 1;
    let threshold = num_alt.wrapping_neg() % num_alt;
    let delta = loop {
        let prod = u128::from(rng.next_u64()) * u128::from(num_alt);
        if (prod as u64) >= threshold {
            break 1 + ((prod >> 64) as u64);
        }
    };
    width.add(clean, delta)
}

/// Builds a canonical mixed-width stream for `task` with 128-bit FNV-1a digest verification.
///
/// # Errors
///
/// Returns an error if noise parameters are invalid.
pub fn build_coupled_w2_stream(task: &W2TaskSpec, seed: u64) -> Result<CoupledW2Stream, String> {
    let (w_lo, w_hi, q) = (task.k_lo, task.k_hi, task.noise.q_per_bit());
    let (eps_lo, eps_hi) = if q == 0.0 {
        (0.0, 0.0)
    } else {
        (
            crate::env::noise::symbol_epsilon_for_per_bit_q(q, w_lo.bits())?,
            crate::env::noise::symbol_epsilon_for_per_bit_q(q, w_hi.bits())?,
        )
    };
    let sb = crate::rng::SeedBank::new(seed);
    let mut rngs: Vec<rand_chacha::ChaCha8Rng> = (0..task.channel_widths.len())
        .map(|i| sb.stream(crate::rng::StreamDomain::ChannelNoise { channel: i as u16 }))
        .collect();
    let h = usize::try_from(task.horizon).unwrap_or(0);
    let (mut clean_words, mut observed_words, mut rep_clean, mut rep_obs) = (
        Vec::with_capacity(h),
        Vec::with_capacity(h),
        Vec::with_capacity(h),
        Vec::with_capacity(h),
    );
    let lo_motif: [u64; 3] = if w_lo.bits() == 1 {
        [0, 1, 1]
    } else {
        [0, 1, 2]
    };
    let (mut x_hi, mut prev_lo, mut prev_hi) = (1u64, 0u64, 0u64);

    for t in 0..h {
        let x_lo = w_lo.normalize(lo_motif[t % 3]);
        if t > 0 {
            x_hi = w_hi.add(w_hi.mul(5, x_hi), 3);
        }
        let clean = match task.family {
            W2TaskFamily::NarrowToWideExt => vec![x_lo, x_hi, w_hi.add(prev_lo, prev_hi)],
            W2TaskFamily::WideToNarrowTrunc => {
                vec![x_hi, x_lo, w_lo.add(w_lo.normalize(prev_hi), prev_lo)]
            }
            W2TaskFamily::MultiChannelMixedBank => vec![
                x_lo,
                x_hi,
                w_lo.add(w_lo.normalize(prev_hi), prev_lo),
                w_hi.add(prev_lo, prev_hi),
            ],
        };
        (prev_lo, prev_hi) = (x_lo, x_hi);
        let mut obs = clean.clone();
        for (c, slot) in obs.iter_mut().enumerate() {
            let w = task.channel_widths[c];
            let eps = if w == w_lo { eps_lo } else { eps_hi };
            if eps > 0.0 && sample_uniform_01(&mut rngs[c]) < eps {
                *slot = sample_distinct_at_width(&mut rngs[c], w, *slot);
            }
        }
        rep_clean.push(
            clean
                .iter()
                .zip(&task.channel_widths)
                .map(|(&v, w)| w.normalize(w_hi.normalize(v)))
                .collect(),
        );
        rep_obs.push(
            obs.iter()
                .zip(&task.channel_widths)
                .map(|(&v, w)| w.normalize(w_hi.normalize(v)))
                .collect(),
        );
        clean_words.push(clean);
        observed_words.push(obs);
    }
    Ok(CoupledW2Stream {
        channel_widths: task.channel_widths.clone(),
        common_stream_digest_identical: crate::env::digest_word_stream(
            &clean_words,
            &observed_words,
        ) == crate::env::digest_word_stream(&rep_clean, &rep_obs),
        clean_words,
        observed_words,
        epsilon_lo: eps_lo,
        epsilon_hi: eps_hi,
    })
}
