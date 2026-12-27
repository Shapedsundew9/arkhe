//! Cross-width ring-fragment `TRUNC` transfer runner (`docs/milestone_5_plan.md` §1.1, `G5.2`, `G5.4`).
//!
//! Runs hoisted source consolidation at $k' \in \{4, 8\}$, lifts verified ring-fragment
//! `AxiomLibrary` + certificates via `lift_axiom_library_trunc` ($k' \to k \in \{1, 2, 4\}$, $k < k'$)
//! with `0` e-graph re-saturation steps, and runs equal-compute three-arm comparisons (`Arm A`
//! scratch, `Arm B` unrelated lifted palette, `Arm C` related lifted palette with unused-macro
//! retirement) on identical observed streams while enforcing `1:1` Level-0 compute parity and
//! [`SourceAccountingAudit`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::baselines::PredictorBaseline;
use crate::config::CliffCountersSummary;
use crate::env::{
    FiniteStateGenerator, NoiseModel, compute_w1_noise_telemetry, digest_word_stream,
};
use crate::harness::event_table::{EventRun, generator_periods};
use crate::harness::study::m4c_unbounded_tick_budget;
use crate::harness::t4_tasks::{
    ComposedInstanceSpec, T4GeneratorSpec, T4Regime, T4SourceCensusOutcome, T4SubTaskSpec,
    T4TargetCombiner,
};
use crate::harness::transfer_runner::{
    AuditStatus, CaseSourceAudit, HoistedSourceEntry, SourceAccountingAudit, SourceAuditEntry,
    SourceCacheKey, SourceConsultation, derived_active_target_eval_floor, run_hoisted_source,
    target_envelope_growth_config,
};
use crate::harness::width_runner::{
    ArmW1Metrics, PairedWinTieLoss, W1_CONSERVATION_TOL, compare_paired_locks,
};
use crate::harness::width_tasks::{DEFAULT_W1_LOCK_WINDOW, DEFAULT_W1_NOISY_Q};
use crate::metrics::mdl::{AxiomLibrary, TruncLiftCounters};
use crate::metrics::{
    MacroNode, circuit_code_bits_with_tax, elias_gamma_bits, expand_macros_to_primitives,
    facts_code_bits, palette_circuit_code_bits_with_tax,
};
use crate::rng::SeedBank;
use crate::structural::proof_checker::{
    ProofBudget, check_equivalence_certificate, lift_axiom_library_trunc, verify_axiom_library,
    verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::sleep::verify_epistemic_mdl_conservation;
use crate::structural::{
    ArkheLearner, EconomyConfig, ExplorerConfig, GrowthConfig, SleepSchedule,
    derived_wake_sleep_windows,
};
use crate::substrate::{Circuit, SignalSink, Width, WireDelayMode};

/// Default source episode horizon at $k' \in \{4, 8\}$ (covers $W_{\text{obs}}(8) = 640$ with multiple wake/sleep cycles).
pub const DEFAULT_TRUNC_SOURCE_HORIZON: u64 = 4_000;
/// Default target episode horizon at $k \in \{1, 2, 4\}$.
pub const DEFAULT_TRUNC_TARGET_HORIZON: u64 = 2_000;

/// Complete specification for one cross-width `TRUNC` transfer task cell ($k' \to k$, $k < k'$).
#[derive(Clone, Debug, PartialEq)]
pub struct TruncTransferTaskSpec {
    /// Stable cell identifier (`TRUNC:<Family>:k<src>->k<dst>:<clean|noisy>`).
    pub id: String,
    /// Human-readable family label.
    pub family_label: String,
    /// Source training width $k' \in \{4, 8\}$.
    pub src_width: Width,
    /// Target evaluation width $k \in \{1, 2, 4\}$ ($k < k'$).
    pub dst_width: Width,
    /// Noise stratum (`Clean` or coupled `Noisy`).
    pub regime: T4Regime,
    /// Coupled marginal per-bit noise rate $q$.
    pub q_per_bit: f64,
    /// Related source curriculum trained at `src_width`.
    pub source: T4SubTaskSpec,
    /// Structurally unrelated ring-fragment source curriculum trained at `src_width` (`Arm B`).
    pub unrelated_source: T4SubTaskSpec,
    /// Target curriculum evaluated at `dst_width`.
    pub target: T4SubTaskSpec,
}

fn coupled_noise_for_width(
    regime: T4Regime,
    q_per_bit: f64,
    width: Width,
    num_channels: u16,
) -> (f64, NoiseModel) {
    match regime {
        T4Regime::Clean => (0.0, NoiseModel::None),
        T4Regime::Noisy => {
            let tel = compute_w1_noise_telemetry(
                width,
                crate::env::W1NoiseSpec::CoupledWordSubstitution { q_per_bit },
                1,
            )
            .expect("coupled W1 per-bit q must map to valid symbol epsilon");
            let epsilon = tel.epsilon_sym;
            (
                epsilon,
                NoiseModel::IndependentSubstitution {
                    epsilon,
                    channels: (0..num_channels).collect(),
                },
            )
        }
    }
}

fn make_ring_subtask(
    id: String,
    source_id: &str,
    width: Width,
    noise_cfg: (T4Regime, f64),
    generator: T4GeneratorSpec,
    target_ports: Vec<u16>,
    horizon: u64,
) -> T4SubTaskSpec {
    let (regime, q_per_bit) = noise_cfg;
    let channels = generator
        .build(width)
        .expect("registered ring-fragment generator must validate")
        .channels();
    let (epsilon, noise) = coupled_noise_for_width(regime, q_per_bit, width, channels);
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

fn lfsr_cfg(taps: Vec<u64>, init: Vec<u64>) -> crate::env::GeneratorConfig {
    crate::env::GeneratorConfig::T3c_Lfsr { taps, init }
}

fn ring_rhythm_source_subtask(src_width: Width, regime: T4Regime, q_per_bit: f64) -> T4SubTaskSpec {
    let k = src_width.bits();
    let r_tag = regime.as_str();
    let gen_spec = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![1, 0, 0, 0, 0, 0, 1], vec![1, 0, 1, 1, 0, 1, 0]),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum { tap_a: 1, tap_b: 2 },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![0, 1, 1, 1, 1], vec![1, 0, 1, 1, 0]),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum { tap_a: 1, tap_b: 2 },
            },
        ],
    };
    make_ring_subtask(
        format!("TRUNC:RhythmRecombination:source:k{k}:{r_tag}"),
        "ring_rhythm_kernel",
        src_width,
        (regime, q_per_bit),
        gen_spec,
        vec![2, 3],
        DEFAULT_TRUNC_SOURCE_HORIZON,
    )
}

fn ring_shared_tap_source_subtask(
    src_width: Width,
    regime: T4Regime,
    q_per_bit: f64,
) -> T4SubTaskSpec {
    let k = src_width.bits();
    let r_tag = regime.as_str();
    let gen_spec = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![0, 1, 1, 1, 0, 0, 1], vec![1, 2, 0, 3, 1, 0, 3]),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![0, 0, 1, 1, 1, 0, 1], vec![3, 1, 2, 0, 2, 1, 3]),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
            },
        ],
    };
    make_ring_subtask(
        format!("TRUNC:SharedTapLfsr:source:k{k}:{r_tag}"),
        "ring_shared_tap_lfsr",
        src_width,
        (regime, q_per_bit),
        gen_spec,
        vec![2, 3],
        DEFAULT_TRUNC_SOURCE_HORIZON,
    )
}

fn ring_mul_delay_unrelated_subtask(
    src_width: Width,
    regime: T4Regime,
    q_per_bit: f64,
) -> T4SubTaskSpec {
    let k = src_width.bits();
    let r_tag = regime.as_str();
    let gen_spec = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![0, 0, 0, 1, 0, 0, 1], vec![1, 2, 1, 0, 3, 1, 2]),
                driver_1: Some(lfsr_cfg(
                    vec![0, 0, 0, 0, 0, 1, 1],
                    vec![2, 1, 3, 1, 2, 0, 1],
                )),
                combiner: T4TargetCombiner::TwoStageMulDelay { tap_a: 1, tap_b: 3 },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(vec![0, 0, 1, 0, 0, 0, 1], vec![0, 1, 1, 0, 1, 1, 0]),
                driver_1: Some(lfsr_cfg(
                    vec![0, 1, 0, 0, 1, 1, 1],
                    vec![1, 3, 2, 0, 1, 2, 3],
                )),
                combiner: T4TargetCombiner::TwoStageMulDelay { tap_a: 1, tap_b: 3 },
            },
        ],
    };
    make_ring_subtask(
        format!("TRUNC:MulDelayControl:source:k{k}:{r_tag}"),
        "ring_mul_delay_kernel",
        src_width,
        (regime, q_per_bit),
        gen_spec,
        vec![4, 5],
        DEFAULT_TRUNC_SOURCE_HORIZON,
    )
}

/// Builds the cross-width ring-fragment `TRUNC` transfer task registry:
/// $(k', k) \in \{(4, 1), (4, 2), (8, 1), (8, 2), (8, 4)\} \times \{\text{RhythmRecombination}, \text{SharedTapLfsr}\} \times \{\text{Clean}, \text{Noisy}\}$
/// (`20` cells).
#[must_use]
pub fn trunc_transfer_tasks() -> Vec<TruncTransferTaskSpec> {
    let width_pairs: [(u8, u8); 5] = [(4, 1), (4, 2), (8, 1), (8, 2), (8, 4)];
    let regimes = [
        (T4Regime::Clean, 0.0),
        (T4Regime::Noisy, DEFAULT_W1_NOISY_Q),
    ];
    let mut tasks = Vec::with_capacity(20);

    for &(src_bits, dst_bits) in &width_pairs {
        let src_width = Width::new(src_bits).expect("valid source width");
        let dst_width = Width::new(dst_bits).expect("valid target width");
        for &(regime, q_per_bit) in &regimes {
            let r_tag = regime.as_str();
            let unrel = ring_mul_delay_unrelated_subtask(src_width, regime, q_per_bit);

            let src_rhythm = ring_rhythm_source_subtask(src_width, regime, q_per_bit);
            let tgt_rhythm = make_ring_subtask(
                format!("TRUNC:RhythmRecombination:target:k{src_bits}->k{dst_bits}:{r_tag}"),
                "ring_rhythm_kernel",
                dst_width,
                (regime, q_per_bit),
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(vec![1, 0, 0, 0, 0, 0, 1], vec![1, 0, 1, 1, 0, 1, 0]),
                    driver_1: lfsr_cfg(vec![0, 0, 1, 0, 1], vec![1, 1, 0, 0, 1]),
                    combiner: T4TargetCombiner::TwoStageAddDelay {
                        tap_a: 1,
                        tap_b: 2,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_TRUNC_TARGET_HORIZON,
            );
            tasks.push(TruncTransferTaskSpec {
                id: format!("TRUNC:RhythmRecombination:k{src_bits}->k{dst_bits}:{r_tag}"),
                family_label: "RhythmRecombination".to_owned(),
                src_width,
                dst_width,
                regime,
                q_per_bit,
                source: src_rhythm,
                unrelated_source: unrel.clone(),
                target: tgt_rhythm,
            });

            let src_shared = ring_shared_tap_source_subtask(src_width, regime, q_per_bit);
            let tgt_shared = make_ring_subtask(
                format!("TRUNC:SharedTapLfsr:target:k{src_bits}->k{dst_bits}:{r_tag}"),
                "ring_shared_tap_lfsr",
                dst_width,
                (regime, q_per_bit),
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(vec![1, 0, 0, 0, 0, 0, 1], vec![1, 0, 1, 1, 0, 1, 0]),
                    driver_1: lfsr_cfg(vec![0, 0, 1, 0, 1], vec![1, 1, 0, 0, 1]),
                    combiner: T4TargetCombiner::SharedTapPlusChannel {
                        tap_a: 2,
                        tap_b: 4,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_TRUNC_TARGET_HORIZON,
            );
            tasks.push(TruncTransferTaskSpec {
                id: format!("TRUNC:SharedTapLfsr:k{src_bits}->k{dst_bits}:{r_tag}"),
                family_label: "SharedTapLfsr".to_owned(),
                src_width,
                dst_width,
                regime,
                q_per_bit,
                source: src_shared,
                unrelated_source: unrel,
                target: tgt_shared,
            });
        }
    }
    tasks
}

/// Result of lifting a hoisted source [`AxiomLibrary`] to `dst_width`.
#[derive(Clone, Debug)]
pub struct LiftedSourceBundle {
    pub library: AxiomLibrary,
    pub counters: TruncLiftCounters,
    pub egraph_resaturation_steps: u64,
    pub lift_errors: u64,
}

/// Lifts a hoisted $k'$ [`HoistedSourceEntry`] to strictly narrower `dst_width` via
/// [`lift_axiom_library_trunc`] with `0` e-graph re-saturation steps.
#[must_use]
pub fn lift_hoisted_source_trunc(
    entry: &HoistedSourceEntry,
    dst_width: Width,
) -> LiftedSourceBundle {
    if entry.library.is_empty() {
        return LiftedSourceBundle {
            library: AxiomLibrary::new(entry.library.split_code_tax),
            counters: TruncLiftCounters::default(),
            egraph_resaturation_steps: 0,
            lift_errors: 0,
        };
    }
    let Ok(src_certs) = verify_axiom_library(&entry.library, ProofBudget::default()) else {
        return LiftedSourceBundle {
            library: AxiomLibrary::new(entry.library.split_code_tax),
            counters: TruncLiftCounters {
                trunc_lifts_attempted: entry.library.len() as u64,
                trunc_lifts_verified: 0,
                trunc_lifts_rejected_non_ring: 0,
            },
            egraph_resaturation_steps: 0,
            lift_errors: 1,
        };
    };
    match lift_axiom_library_trunc(
        &entry.library,
        &src_certs,
        dst_width,
        ProofBudget::default(),
    ) {
        Ok(lifted) => LiftedSourceBundle {
            library: lifted.library,
            counters: lifted.counters,
            egraph_resaturation_steps: lifted.egraph_resaturation_steps,
            lift_errors: 0,
        },
        Err(_) => LiftedSourceBundle {
            library: AxiomLibrary::new(entry.library.split_code_tax),
            counters: TruncLiftCounters {
                trunc_lifts_attempted: entry.library.len() as u64,
                trunc_lifts_verified: 0,
                trunc_lifts_rejected_non_ring: 0,
            },
            egraph_resaturation_steps: 0,
            lift_errors: 1,
        },
    }
}

/// Target arm telemetry for a cross-width `TRUNC` transfer episode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TruncTransferArmOutcome {
    pub arm: ArmW1Metrics,
    pub consolidation_budget_exhausted: u64,
    pub cert_failures: u64,
    pub atomic_vs_expanded_mismatches: u64,
    pub dag_violations: u64,
    pub register_aliasing_violations: u64,
    pub initial_palette_size: usize,
    pub final_palette_size: usize,
    pub unrelated_entries_retired: bool,
}

/// Complete paired `(Arm A, Arm B, Arm C)` outcome for one `(task, seed)` cross-width `TRUNC` cell.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TruncTransferCaseResult {
    pub task_id: String,
    pub family_label: String,
    pub src_width_bits: u8,
    pub dst_width_bits: u8,
    pub regime: T4Regime,
    pub q_per_bit: f64,
    pub seed: u64,
    pub common_stream_digest_identical: bool,
    pub source_a: T4SourceCensusOutcome,
    pub arm_b_sources: Vec<T4SourceCensusOutcome>,
    pub arm_b_consulted: Vec<SourceConsultation>,
    pub lift_counters: TruncLiftCounters,
    pub egraph_resaturation_steps: u64,
    pub lift_errors: u64,
    pub arm_a: TruncTransferArmOutcome,
    pub arm_b: TruncTransferArmOutcome,
    pub arm_c: TruncTransferArmOutcome,
    pub parity_c_le_max_ab: bool,
}

/// Per-task summary row in [`TruncTransferSummary`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TruncTransferRowSummary {
    pub task_id: String,
    pub family_label: String,
    pub src_width_bits: u8,
    pub dst_width_bits: u8,
    pub regime: T4Regime,
    pub seeds: usize,
    pub arm_a_lock_rate: f64,
    pub arm_b_lock_rate: f64,
    pub arm_c_lock_rate: f64,
    pub c_vs_a_wtl: PairedWinTieLoss,
    pub c_vs_b_wtl: PairedWinTieLoss,
    pub lift_counters: TruncLiftCounters,
    pub cert_failures: u64,
    pub atomic_vs_expanded_mismatches: u64,
    pub parity_violations_c_gt_max_ab: usize,
    pub arm_b_retired_rate: f64,
}

/// Aggregated cross-width `TRUNC` transfer summary for `explore-m5 --mode trunc-transfer`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TruncTransferSummary {
    pub tasks_total: usize,
    pub cases_total: usize,
    pub lift_counters: TruncLiftCounters,
    pub egraph_resaturation_steps: u64,
    pub lift_errors: u64,
    pub cert_failures: u64,
    pub atomic_vs_expanded_mismatches: u64,
    pub dag_violations: u64,
    pub register_aliasing_violations: u64,
    pub max_conservation_err: f64,
    pub max_tick_diff: u64,
    pub parity_violations_c_gt_max_ab: usize,
    pub arm_a_lock_rate: f64,
    pub arm_b_lock_rate: f64,
    pub arm_c_lock_rate: f64,
    pub c_vs_a_wtl: PairedWinTieLoss,
    pub c_vs_b_wtl: PairedWinTieLoss,
    pub arm_b_unrelated_retired_count: usize,
    pub source_accounting: SourceAccountingAudit,
    pub rows: Vec<TruncTransferRowSummary>,
}

fn valid_cliff(c: &CliffCountersSummary) -> bool {
    c.reserve_clipped_bits.is_finite()
        && c.reserve_clipped_bits >= 0.0
        && c.replay_budget_exhausted
            .checked_add(c.eval_cap_exhausted)
            .and_then(|n| n.checked_add(c.episode_envelope_exhausted))
            .and_then(|n| n.checked_add(c.surgery_cap_exhausted))
            == Some(c.sprout_budget_exhausted)
}

fn all_target_ports_driven(circuit: &Circuit, target_ports: &[u16]) -> bool {
    target_ports.iter().all(|&tp| {
        circuit
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(tp))
    })
}

fn learner_struct_code_bits(learner: &ArkheLearner, split_code_tax: bool) -> f64 {
    let base = if let Some(pc) = learner.editable().active_palette()
        && let Ok((l_pal, l_circ)) = palette_circuit_code_bits_with_tax(pc, split_code_tax)
    {
        l_pal + l_circ
    } else {
        circuit_code_bits_with_tax(learner.editable().circuit(), 0, split_code_tax)
    };
    let width_tag = elias_gamma_bits(usize::from(learner.editable().circuit().width().bits()));
    base + width_tag
}

fn verify_target_learner_invariants(
    learner: &ArkheLearner,
    initial_transferred: &[(String, Option<String>)],
) -> (u64, u64, u64, bool) {
    let editable = learner.editable();
    let lib = editable.axiom_library();
    let mut cert_failures = 0u64;
    let mut dag_violations = 0u64;
    let mut register_aliasing_violations = 0u64;

    if lib.validate_acyclic().is_err() {
        dag_violations += 1;
    }
    if !lib.is_empty() && verify_axiom_library(lib, ProofBudget::default()).is_err() {
        cert_failures += 1;
    }
    if let Some(pc) = editable.active_palette() {
        if expand_macros_to_primitives(pc).is_err() {
            dag_violations += 1;
        }
        if verify_palette_circuit_disjoint_call_registers(pc).is_err() {
            register_aliasing_violations += 1;
        }
        let call_count = pc
            .nodes
            .iter()
            .filter(|n| matches!(n, MacroNode::Call { .. }))
            .count();
        if let Some(rt) = editable.active_palette_runtime() {
            if rt.call_runtimes().len() != call_count {
                register_aliasing_violations += 1;
            }
            let mut seen_regs = BTreeSet::new();
            for call in rt.call_runtimes() {
                for &reg_idx in &call.expanded_register_indices {
                    if !seen_regs.insert(reg_idx) {
                        register_aliasing_violations += 1;
                    }
                }
            }
        }
    }
    for arch in learner.promotion_archives() {
        for cert in &arch.certificates {
            let (outcome, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
            if !outcome.is_proven() {
                cert_failures += 1;
            }
        }
    }

    let unrelated_entries_retired = if initial_transferred.is_empty() {
        true
    } else {
        let surviving_keys: BTreeSet<(&str, Option<&str>)> = lib
            .entries
            .iter()
            .map(|e| (e.def.name.as_str(), e.source_family.as_deref()))
            .collect();
        let none_surviving = initial_transferred
            .iter()
            .all(|(name, fam)| !surviving_keys.contains(&(name.as_str(), fam.as_deref())));
        none_surviving
            && learner.m4c_telemetry().palette_entries_retired >= initial_transferred.len() as u64
    };

    (
        cert_failures,
        dag_violations,
        register_aliasing_violations,
        unrelated_entries_retired,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_target_arm_on_stream(
    arm_label: &str,
    sub: &T4SubTaskSpec,
    clean_words: &[Vec<u64>],
    observed_words: &[Vec<u64>],
    seed: u64,
    transferred_library: Option<AxiomLibrary>,
    eval_envelope_cap: Option<u64>,
) -> Result<TruncTransferArmOutcome, String> {
    let horizon = clean_words.len() as u64;
    let channels = sub
        .build_clean_generator()
        .map_err(|e| format!("invalid target generator {}: {e}", sub.id))?
        .channels();
    let econ_cfg = EconomyConfig::default();
    let is_transferred = transferred_library.is_some();
    let growth_cfg = if is_transferred {
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            palette_transfer_enabled: true,
            consolidation_enabled: true,
            explorer_config: ExplorerConfig {
                palette_transfer_enabled: true,
                ..ExplorerConfig::default()
            },
            ..GrowthConfig::default()
        }
    } else {
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            palette_transfer_enabled: false,
            consolidation_enabled: false,
            ..GrowthConfig::default()
        }
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);

    let (initial_palette_size, initial_transferred, mut learner) = match transferred_library {
        Some(lib) => {
            let init_len = lib.len();
            let init_names: Vec<(String, Option<String>)> = lib
                .entries
                .iter()
                .map(|e| (e.def.name.clone(), e.source_family.clone()))
                .collect();
            let l = ArkheLearner::new_with_transferred_palette(
                sub.width,
                channels,
                sub.wire_delay,
                econ_cfg,
                growth_cfg,
                SeedBank::new(seed),
                lib,
            )
            .map_err(|e| format!("transferred learner init failed for {arm_label}: {e:?}"))?;
            (init_len, init_names, l)
        }
        None => {
            let l = ArkheLearner::new_with_config(
                sub.width,
                channels,
                sub.wire_delay,
                econ_cfg,
                growth_cfg,
                SeedBank::new(seed),
            )
            .map_err(|e| format!("scratch learner init failed for {arm_label}: {e:?}"))?;
            (0usize, Vec::new(), l)
        }
    };
    learner.enable_epistemic_audit();
    if let Some(cap) = eval_envelope_cap {
        learner.set_episode_node_eval_envelope(Some(cap), Some(horizon));
    }

    let mut budget = m4c_unbounded_tick_budget();
    let mut clean_streak = 0usize;
    let mut t_lock: Option<u64> = None;
    let mut substrate_ticks_to_lock: Option<u64> = None;
    let mut raw_node_evals_to_lock: Option<u64> = None;
    let mut bit_ops_to_lock: Option<u128> = None;
    let mut total_clean_matches = 0u64;
    let mut post_lock_clean_matches = 0u64;
    let mut post_lock_ticks = 0u64;
    let mut target_obs_mismatches = 0u64;
    let mut wake_in_seg = 0u64;

    let k_u128 = u128::from(sub.width.bits());
    let target_count = sub.target_ports.len() as u64;

    let mut stream_idx = 0usize;
    let mut wake_ticks_executed = 0u64;
    while learner.compute_ledger().total_substrate_ticks() < horizon {
        let clean_w = &clean_words[stream_idx];
        let obs_w = &observed_words[stream_idx];
        stream_idx += 1;
        wake_ticks_executed += 1;
        let tick = learner.compute_ledger().total_substrate_ticks() + 1;
        let raw_pred = learner.predict(&mut budget);
        let _ = learner.observe(obs_w, &mut budget);

        let mut all_targets_clean = true;
        for &tp in &sub.target_ports {
            let p_idx = usize::from(tp);
            let pw = sub
                .width
                .normalize(raw_pred.get(p_idx).copied().unwrap_or(0));
            let cw = sub.width.normalize(clean_w[p_idx]);
            let ow = sub.width.normalize(obs_w[p_idx]);
            if pw != cw {
                all_targets_clean = false;
            }
            if pw != ow {
                target_obs_mismatches += 1;
            }
        }
        if all_targets_clean {
            total_clean_matches += 1;
        }
        if t_lock.is_some() {
            post_lock_ticks += 1;
            if all_targets_clean {
                post_lock_clean_matches += 1;
            }
        }

        let driven = all_target_ports_driven(learner.editable().circuit(), &sub.target_ports);
        if driven && all_targets_clean {
            clean_streak += 1;
            if clean_streak >= DEFAULT_W1_LOCK_WINDOW && t_lock.is_none() {
                let s_ticks = learner.compute_ledger().total_substrate_ticks();
                let evals = learner.raw_total_node_evals();
                t_lock = Some(tick);
                substrate_ticks_to_lock = Some(s_ticks);
                raw_node_evals_to_lock = Some(evals);
                bit_ops_to_lock = Some(k_u128.saturating_mul(u128::from(evals)));
            }
        } else {
            clean_streak = 0;
        }

        wake_in_seg += 1;
        let elapsed = learner.compute_ledger().total_substrate_ticks();
        let remaining = horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            if is_transferred && learner.has_eligible_consolidation_trigger_for_sleep() {
                let _ = learner.run_sleep_segment(w_sleep.min(remaining));
            } else {
                learner.record_skipped_sleep_segment();
            }
        }
    }

    let (cert_failures, dag_violations, register_aliasing_violations, unrelated_entries_retired) =
        verify_target_learner_invariants(&learner, &initial_transferred);
    let atomic_vs_expanded_mismatches = learner.editable().atomic_vs_expanded_mismatches();
    let final_palette_size = learner.editable().axiom_library().len();
    let consolidation_budget_exhausted = learner
        .consolidation_telemetry()
        .consolidation_budget_exhausted;

    let tel = learner.telemetry();
    let cliff = CliffCountersSummary::from(&tel);
    let ledger = learner.compute_ledger();
    let substrate_ticks = ledger.total_substrate_ticks();
    let raw_node_evals = learner.raw_total_node_evals();
    let bit_ops = k_u128.saturating_mul(u128::from(raw_node_evals));
    let tick_diff = substrate_ticks.abs_diff(horizon);

    let max_abs_conservation_err = if let Some(audit) = learner.take_epistemic_audit() {
        let rep = verify_epistemic_mdl_conservation(&audit, &learner, substrate_ticks);
        rep.flux_mdl_err_bits_per_symbol
            .max(rep.energy_flux_err_bits_per_symbol)
    } else {
        f64::NAN
    };

    let l_struct_bits = learner_struct_code_bits(&learner, econ_cfg.split_code_tax);
    let total_target_symbols = wake_ticks_executed.saturating_mul(target_count);
    let l_data_ext_bits = facts_code_bits(sub.width, total_target_symbols, target_obs_mismatches);
    let l_total_ext_bits = l_struct_bits + l_data_ext_bits;

    let budget_identity_valid = valid_cliff(&cliff);
    let telemetry_complete = budget_identity_valid
        && max_abs_conservation_err.is_finite()
        && l_struct_bits.is_finite()
        && l_data_ext_bits.is_finite();
    let audit_status = if cliff.guardrail_bound() {
        AuditStatus::Excluded
    } else if !telemetry_complete
        || max_abs_conservation_err > W1_CONSERVATION_TOL
        || tick_diff > 0
        || cert_failures > 0
        || atomic_vs_expanded_mismatches > 0
    {
        AuditStatus::Failed
    } else {
        AuditStatus::Clear
    };

    let overall_clean_match_rate = if wake_ticks_executed == 0 {
        0.0
    } else {
        (total_clean_matches as f64) / (wake_ticks_executed as f64)
    };
    let post_lock_clean_match_rate = if post_lock_ticks == 0 {
        0.0
    } else {
        (post_lock_clean_matches as f64) / (post_lock_ticks as f64)
    };

    Ok(TruncTransferArmOutcome {
        arm: ArmW1Metrics {
            arm_label: arm_label.to_owned(),
            width_bits: sub.width.bits(),
            channels,
            t_lock,
            locked: t_lock.is_some(),
            post_lock_clean_match_rate,
            overall_clean_match_rate,
            l_struct_bits,
            l_data_ext_bits,
            l_total_ext_bits,
            substrate_ticks,
            raw_node_evals,
            bit_ops,
            substrate_ticks_to_lock,
            raw_node_evals_to_lock,
            bit_ops_to_lock,
            max_abs_conservation_err,
            tick_diff,
            final_node_count: tel.final_node_count,
            cliff,
            budget_identity_valid,
            telemetry_complete,
            audit_status,
            events: EventRun::of(&learner, || {
                sub.build_clean_generator()
                    .map_or_else(|_| Vec::new(), |g| generator_periods(&g))
            }),
        },
        consolidation_budget_exhausted,
        cert_failures,
        atomic_vs_expanded_mismatches,
        dag_violations,
        register_aliasing_violations,
        initial_palette_size,
        final_palette_size,
        unrelated_entries_retired,
    })
}

/// Collects unique `(SourceCacheKey, T4SubTaskSpec)` entries required to run `tasks` across `seeds`.
#[must_use]
pub fn unique_trunc_source_specs(
    tasks: &[TruncTransferTaskSpec],
    seeds: &[u64],
) -> Vec<(SourceCacheKey, T4SubTaskSpec)> {
    let mut specs_by_key: BTreeMap<SourceCacheKey, T4SubTaskSpec> = BTreeMap::new();
    for task in tasks {
        for &seed in seeds {
            let rel_key = SourceCacheKey::from_subtask(&task.source, seed);
            specs_by_key
                .entry(rel_key)
                .or_insert_with(|| task.source.clone());
            let unrel_key = SourceCacheKey::from_subtask(&task.unrelated_source, seed);
            specs_by_key
                .entry(unrel_key)
                .or_insert_with(|| task.unrelated_source.clone());
        }
    }
    specs_by_key.into_iter().collect()
}

/// Generates hoisted source entries for every unique `(source_id, width_bits, regime, seed)`
/// referenced by `tasks` across `seeds`.
#[must_use]
pub fn hoist_trunc_sources(
    tasks: &[TruncTransferTaskSpec],
    seeds: &[u64],
) -> BTreeMap<SourceCacheKey, HoistedSourceEntry> {
    unique_trunc_source_specs(tasks, seeds)
        .into_iter()
        .map(|(key, sub)| (key.clone(), run_hoisted_source(&sub, key.seed)))
        .collect()
}

/// Runs one cross-width `TRUNC` transfer episode (`Arm A`, `Arm B`, `Arm C`) on identical target streams.
///
/// # Errors
///
/// Returns an error if the hoisted source cache is missing a required source or if learner execution fails.
pub fn run_trunc_transfer_case(
    task: &TruncTransferTaskSpec,
    seed: u64,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
) -> Result<TruncTransferCaseResult, String> {
    let rel_key = SourceCacheKey::from_subtask(&task.source, seed);
    let rel_entry = source_cache
        .get(&rel_key)
        .ok_or_else(|| format!("missing hoisted related source {rel_key:?}"))?;
    let unrel_key = SourceCacheKey::from_subtask(&task.unrelated_source, seed);
    let unrel_entry = source_cache
        .get(&unrel_key)
        .ok_or_else(|| format!("missing hoisted unrelated source {unrel_key:?}"))?;

    let rel_lifted = lift_hoisted_source_trunc(rel_entry, task.dst_width);
    let unrel_lifted = lift_hoisted_source_trunc(unrel_entry, task.dst_width);

    let mut env = task
        .target
        .build_environment(SeedBank::new(seed))
        .map_err(|e| format!("target env build failed for {}: {e}", task.id))?;
    let channels = env.generator().channels();
    let horizon = task.target.horizon;
    let mut clean_words = Vec::with_capacity(horizon as usize);
    let mut observed_words = Vec::with_capacity(horizon as usize);
    for _ in 0..horizon {
        let mut clean = vec![0u64; usize::from(channels)];
        let mut obs = vec![0u64; usize::from(channels)];
        env.step_frame(&mut clean, &mut obs);
        clean_words.push(clean);
        observed_words.push(obs);
    }
    let digest_a = digest_word_stream(&clean_words, &observed_words);
    let digest_b = digest_word_stream(&clean_words, &observed_words);
    let digest_c = digest_word_stream(&clean_words, &observed_words);
    let common_stream_digest_identical = digest_a == digest_b && digest_b == digest_c;

    let arm_a = run_target_arm_on_stream(
        "arm_a_scratch",
        &task.target,
        &clean_words,
        &observed_words,
        seed,
        None,
        None,
    )?;

    let e_floor = derived_active_target_eval_floor(&task.target, &target_envelope_growth_config());
    let cap_b = arm_a.arm.raw_node_evals.max(e_floor);
    let arm_b = run_target_arm_on_stream(
        "arm_b_unrelated_trunc",
        &task.target,
        &clean_words,
        &observed_words,
        seed,
        Some(unrel_lifted.library),
        Some(cap_b),
    )?;

    // Enforce 1:1 Level-0 compute parity: raw_C <= max(raw_A, raw_B).
    let cap_c = arm_a.arm.raw_node_evals.max(arm_b.arm.raw_node_evals);
    let arm_c = run_target_arm_on_stream(
        "arm_c_related_trunc",
        &task.target,
        &clean_words,
        &observed_words,
        seed,
        Some(rel_lifted.library),
        Some(cap_c),
    )?;

    let mut lift_counters = rel_lifted.counters;
    lift_counters.accumulate(&unrel_lifted.counters);
    let egraph_resaturation_steps = rel_lifted
        .egraph_resaturation_steps
        .saturating_add(unrel_lifted.egraph_resaturation_steps);
    let lift_errors = rel_lifted
        .lift_errors
        .saturating_add(unrel_lifted.lift_errors);
    let parity_c_le_max_ab =
        arm_c.arm.raw_node_evals <= arm_a.arm.raw_node_evals.max(arm_b.arm.raw_node_evals);

    Ok(TruncTransferCaseResult {
        task_id: task.id.clone(),
        family_label: task.family_label.clone(),
        src_width_bits: task.src_width.bits(),
        dst_width_bits: task.dst_width.bits(),
        regime: task.regime,
        q_per_bit: task.q_per_bit,
        seed,
        common_stream_digest_identical,
        source_a: rel_entry.outcome.clone(),
        arm_b_sources: vec![unrel_entry.outcome.clone()],
        arm_b_consulted: vec![SourceConsultation {
            key: unrel_key,
            present: true,
        }],
        lift_counters,
        egraph_resaturation_steps,
        lift_errors,
        arm_a,
        arm_b,
        arm_c,
        parity_c_le_max_ab,
    })
}

fn source_outcome_key(source: &T4SourceCensusOutcome) -> Option<SourceCacheKey> {
    source.noise_identity.clone().map(|noise| {
        SourceCacheKey::from_parts(
            source.source_id.clone(),
            source.width_bits,
            source.regime,
            noise,
            source.seed,
        )
    })
}

fn audit_status(
    cliffs: &[&CliffCountersSummary],
    consolidations: &[u64],
    unknown: bool,
) -> AuditStatus {
    if cliffs.iter().any(|c| c.guardrail_bound()) {
        return AuditStatus::Excluded;
    }
    if consolidations.iter().any(|&v| v > 0)
        || cliffs.iter().any(|c| {
            c.reserve_clipped_count > 0
                || c.reserve_clipped_bits > 0.0
                || c.reserve_mismatch_floored > 0
                || c.candidate_undecidable > 0
                || c.candidate_list_truncated > 0
                || c.lag_horizon_bound > 0
                || c.ring_period_bound > 0
                || c.sprout_budget_exhausted > 0
                || c.replay_budget_exhausted > 0
                || c.eval_cap_exhausted > 0
                || c.episode_envelope_exhausted > 0
                || c.surgery_cap_exhausted > 0
        })
    {
        return AuditStatus::Failed;
    }
    if unknown || cliffs.iter().any(|c| !valid_cliff(c)) {
        AuditStatus::Unknown
    } else {
        AuditStatus::Clear
    }
}

/// Builds a [`SourceAccountingAudit`] over hoisted $k'$ sources and cross-width $k' \to k$ cases,
/// counting each source cache key once and validating every case's related/unrelated provenance.
#[must_use]
pub fn audit_trunc_source_accounting(
    tasks: &[TruncTransferTaskSpec],
    cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    outcomes: &[TruncTransferCaseResult],
) -> SourceAccountingAudit {
    let mut totals = CliffCountersSummary::default();
    let mut wake_totals = Some(CliffCountersSummary::default());
    let mut consolidation_total = 0u64;
    let mut sources = Vec::with_capacity(cache.len());

    for (key, entry) in cache {
        let outcome = &entry.outcome;
        totals.accumulate(&outcome.cliff);
        consolidation_total = consolidation_total
            .checked_add(outcome.consolidation_budget_exhausted)
            .expect("source consolidation accounting overflow");
        if let (Some(total), Some(wake)) = (&mut wake_totals, &entry.wake_cliff) {
            total.accumulate(wake);
        } else {
            wake_totals = None;
        }
        let mut cliffs = vec![&outcome.cliff];
        if let Some(wake) = &entry.wake_cliff {
            cliffs.push(wake);
        }
        let complete = entry.wake_cliff.is_some()
            && outcome
                .source_promotion
                .as_ref()
                .is_some_and(|p| p.committed_net_mdl_gain_bits.is_some_and(f64::is_finite))
            && source_outcome_key(outcome).as_ref() == Some(key)
            && cliffs.iter().all(|c| valid_cliff(c));
        sources.push(SourceAuditEntry {
            key: key.clone(),
            cliff: outcome.cliff,
            wake_cliff: entry.wake_cliff,
            consolidation_budget_exhausted: outcome.consolidation_budget_exhausted,
            promotions_committed: outcome.promotions_committed,
            source_promotion: outcome.source_promotion.clone(),
            budget_identity_valid: valid_cliff(&outcome.cliff)
                && entry.wake_cliff.as_ref().is_some_and(valid_cliff),
            telemetry_complete: complete,
            status: audit_status(
                &cliffs,
                &[outcome.consolidation_budget_exhausted],
                !complete,
            ),
        });
    }

    let source_index: BTreeMap<_, _> = sources.iter().map(|s| (&s.key, s)).collect();
    let task_index: BTreeMap<_, _> = tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    let seeds: BTreeSet<_> = outcomes.iter().map(|ep| ep.seed).collect();
    let expected: BTreeSet<_> = tasks
        .iter()
        .flat_map(|task| {
            seeds
                .iter()
                .map(move |seed| (task.id.as_str(), task.dst_width.bits(), task.regime, *seed))
        })
        .collect();
    let observed: BTreeSet<_> = outcomes
        .iter()
        .map(|ep| (ep.task_id.as_str(), ep.dst_width_bits, ep.regime, ep.seed))
        .collect();
    let coverage_complete = !tasks.is_empty()
        && !seeds.is_empty()
        && !sources.is_empty()
        && task_index.len() == tasks.len()
        && observed.len() == outcomes.len()
        && observed == expected;

    let mut cases = Vec::with_capacity(outcomes.len());
    for ep in outcomes {
        let task = task_index.get(ep.task_id.as_str());
        let mut related = Vec::new();
        if let Some(task) = task {
            related.push(SourceCacheKey::from_subtask(&task.source, ep.seed));
        }
        let mut consulted = ep.arm_b_consulted.clone();
        consulted.sort();
        consulted.dedup();
        let selected: Vec<SourceCacheKey> = ep
            .arm_b_sources
            .iter()
            .filter_map(source_outcome_key)
            .collect();
        let mut refs: BTreeSet<_> = related.iter().cloned().collect();
        refs.extend(
            consulted
                .iter()
                .filter(|c| c.present)
                .map(|c| c.key.clone()),
        );
        refs.extend(selected.iter().cloned());
        let missing: Vec<_> = refs
            .iter()
            .filter(|k| !source_index.contains_key(*k))
            .cloned()
            .collect();
        let arms = [&ep.arm_a, &ep.arm_b, &ep.arm_c];
        let target_cliffs = arms.map(|a| a.arm.cliff);
        let target_consolidation = arms.map(|a| a.consolidation_budget_exhausted);
        let target_guardrail_flags = arms.map(|a| a.arm.cliff.guardrail_bound());
        let mut cliffs: Vec<_> = target_cliffs.iter().collect();
        let mut consolidations = target_consolidation.to_vec();
        let mut unknown =
            task.is_none() || selected.len() != ep.arm_b_sources.len() || !missing.is_empty();
        if let Some(task) = task {
            unknown |= task.dst_width.bits() != ep.dst_width_bits
                || task.src_width.bits() != ep.src_width_bits
                || task.regime != ep.regime;
            unknown |= source_outcome_key(&ep.source_a).as_ref()
                != Some(&SourceCacheKey::from_subtask(&task.source, ep.seed));
        }
        for key in &refs {
            unknown |= key.seed != ep.seed || key.regime != ep.regime;
            if let Some(source) = source_index.get(key) {
                cliffs.push(&source.cliff);
                if let Some(wake) = &source.wake_cliff {
                    cliffs.push(wake);
                }
                consolidations.push(source.consolidation_budget_exhausted);
                unknown |= !source.telemetry_complete;
            }
        }
        let telemetry_complete = !unknown && cliffs.iter().all(|c| valid_cliff(c));
        cases.push(CaseSourceAudit {
            task_id: ep.task_id.clone(),
            width_bits: ep.dst_width_bits,
            regime: ep.regime,
            seed: ep.seed,
            related,
            arm_b_consulted: Some(consulted),
            arm_b_selected: Some(selected),
            missing_sources: missing,
            target_cliffs,
            target_consolidation_budget_exhausted: target_consolidation,
            status: if target_guardrail_flags.iter().any(|bound| *bound) {
                AuditStatus::Excluded
            } else {
                audit_status(&cliffs, &consolidations, !telemetry_complete)
            },
            target_guardrail_flags,
            telemetry_complete,
        });
    }

    let mut all_cliffs: Vec<_> = sources.iter().map(|s| &s.cliff).collect();
    all_cliffs.extend(sources.iter().filter_map(|s| s.wake_cliff.as_ref()));
    all_cliffs.extend(cases.iter().flat_map(|c| c.target_cliffs.iter()));
    let mut all_consolidations: Vec<_> = sources
        .iter()
        .map(|s| s.consolidation_budget_exhausted)
        .collect();
    all_consolidations.extend(
        cases
            .iter()
            .flat_map(|c| c.target_consolidation_budget_exhausted),
    );
    let telemetry_complete = coverage_complete
        && sources.iter().all(|s| s.telemetry_complete)
        && cases.iter().all(|c| c.telemetry_complete);
    let run_status = if cases.iter().any(|c| c.status == AuditStatus::Excluded) {
        AuditStatus::Excluded
    } else {
        audit_status(&all_cliffs, &all_consolidations, !telemetry_complete)
    };
    let mut target_totals = coverage_complete.then(CliffCountersSummary::default);
    let mut target_consolidation_total = coverage_complete.then_some(0u64);
    for case in &cases {
        if let Some(totals) = &mut target_totals {
            for cliff in &case.target_cliffs {
                totals.accumulate(cliff);
            }
        }
        if let Some(total) = &mut target_consolidation_total {
            for value in case.target_consolidation_budget_exhausted {
                *total = total
                    .checked_add(value)
                    .expect("target consolidation accounting overflow");
            }
        }
    }

    SourceAccountingAudit {
        sources,
        source_totals: totals,
        source_consolidation_budget_exhausted: consolidation_total,
        wake_reference_totals: wake_totals,
        target_totals,
        target_consolidation_budget_exhausted: target_consolidation_total,
        cases,
        coverage_complete,
        telemetry_complete,
        status: run_status,
        stop: run_status == AuditStatus::Excluded,
    }
}

/// Aggregates [`TruncTransferSummary`] across `tasks`, `cache`, and `cases`.
#[must_use]
pub fn summarize_trunc_transfer(
    tasks: &[TruncTransferTaskSpec],
    cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    cases: &[TruncTransferCaseResult],
) -> TruncTransferSummary {
    let source_accounting = audit_trunc_source_accounting(tasks, cache, cases);
    let mut grouped: BTreeMap<&str, Vec<&TruncTransferCaseResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }

    let mut total_lift_counters = TruncLiftCounters::default();
    let mut total_resat = 0u64;
    let mut total_lift_err = 0u64;
    let mut total_cert_fail = 0u64;
    let mut total_atomic_err = 0u64;
    let mut total_dag_err = 0u64;
    let mut total_alias_err = 0u64;
    let mut max_conservation_err = 0.0f64;
    let mut max_tick_diff = 0u64;
    let mut total_parity_violations = 0usize;
    let mut total_c_vs_a = PairedWinTieLoss::default();
    let mut total_c_vs_b = PairedWinTieLoss::default();
    let mut total_retired_b = 0usize;
    let mut total_a_locked = 0usize;
    let mut total_b_locked = 0usize;
    let mut total_c_locked = 0usize;

    let mut rows = Vec::with_capacity(tasks.len());
    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let mut cell_lift = TruncLiftCounters::default();
        let mut cell_c_vs_a = PairedWinTieLoss::default();
        let mut cell_c_vs_b = PairedWinTieLoss::default();
        let mut cell_cert_fail = 0u64;
        let mut cell_atomic_err = 0u64;
        let mut cell_parity_viol = 0usize;
        let mut cell_retired_b = 0usize;
        let mut cell_a_locked = 0usize;
        let mut cell_b_locked = 0usize;
        let mut cell_c_locked = 0usize;

        for c in cell {
            cell_lift.accumulate(&c.lift_counters);
            total_lift_counters.accumulate(&c.lift_counters);
            total_resat = total_resat.saturating_add(c.egraph_resaturation_steps);
            total_lift_err = total_lift_err.saturating_add(c.lift_errors);

            let ca = compare_paired_locks(c.arm_c.arm.t_lock, c.arm_a.arm.t_lock);
            let cb = compare_paired_locks(c.arm_c.arm.t_lock, c.arm_b.arm.t_lock);
            cell_c_vs_a.record(ca);
            cell_c_vs_b.record(cb);
            total_c_vs_a.record(ca);
            total_c_vs_b.record(cb);

            if c.arm_a.arm.locked {
                cell_a_locked += 1;
                total_a_locked += 1;
            }
            if c.arm_b.arm.locked {
                cell_b_locked += 1;
                total_b_locked += 1;
            }
            if c.arm_c.arm.locked {
                cell_c_locked += 1;
                total_c_locked += 1;
            }
            if c.arm_b.unrelated_entries_retired {
                cell_retired_b += 1;
                total_retired_b += 1;
            }
            if !c.parity_c_le_max_ab {
                cell_parity_viol += 1;
                total_parity_violations += 1;
            }
            for arm in [&c.arm_a, &c.arm_b, &c.arm_c] {
                cell_cert_fail = cell_cert_fail.saturating_add(arm.cert_failures);
                cell_atomic_err = cell_atomic_err.saturating_add(arm.atomic_vs_expanded_mismatches);
                total_cert_fail = total_cert_fail.saturating_add(arm.cert_failures);
                total_atomic_err =
                    total_atomic_err.saturating_add(arm.atomic_vs_expanded_mismatches);
                total_dag_err = total_dag_err.saturating_add(arm.dag_violations);
                total_alias_err = total_alias_err.saturating_add(arm.register_aliasing_violations);
                max_tick_diff = max_tick_diff.max(arm.arm.tick_diff);
                if arm.arm.max_abs_conservation_err.is_finite() {
                    max_conservation_err =
                        max_conservation_err.max(arm.arm.max_abs_conservation_err);
                } else {
                    max_conservation_err = f64::INFINITY;
                }
            }
        }

        let nf = n as f64;
        rows.push(TruncTransferRowSummary {
            task_id: task.id.clone(),
            family_label: task.family_label.clone(),
            src_width_bits: task.src_width.bits(),
            dst_width_bits: task.dst_width.bits(),
            regime: task.regime,
            seeds: n,
            arm_a_lock_rate: (cell_a_locked as f64) / nf,
            arm_b_lock_rate: (cell_b_locked as f64) / nf,
            arm_c_lock_rate: (cell_c_locked as f64) / nf,
            c_vs_a_wtl: cell_c_vs_a,
            c_vs_b_wtl: cell_c_vs_b,
            lift_counters: cell_lift,
            cert_failures: cell_cert_fail,
            atomic_vs_expanded_mismatches: cell_atomic_err,
            parity_violations_c_gt_max_ab: cell_parity_viol,
            arm_b_retired_rate: (cell_retired_b as f64) / nf,
        });
    }

    let total_n = cases.len().max(1) as f64;
    TruncTransferSummary {
        tasks_total: rows.len(),
        cases_total: cases.len(),
        lift_counters: total_lift_counters,
        egraph_resaturation_steps: total_resat,
        lift_errors: total_lift_err,
        cert_failures: total_cert_fail,
        atomic_vs_expanded_mismatches: total_atomic_err,
        dag_violations: total_dag_err,
        register_aliasing_violations: total_alias_err,
        max_conservation_err,
        max_tick_diff,
        parity_violations_c_gt_max_ab: total_parity_violations,
        arm_a_lock_rate: (total_a_locked as f64) / total_n,
        arm_b_lock_rate: (total_b_locked as f64) / total_n,
        arm_c_lock_rate: (total_c_locked as f64) / total_n,
        c_vs_a_wtl: total_c_vs_a,
        c_vs_b_wtl: total_c_vs_b,
        arm_b_unrelated_retired_count: total_retired_b,
        source_accounting,
        rows,
    }
}
