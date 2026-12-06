//! Shared three-arm equal-compute paired transfer harness for Milestone M4c (`T4` / `H8`).
//!
//! Designed to be consumed directly by both Phase 3 exploratory characterisation (`tests/m4c_transfer.rs`)
//! and Phase 4 registered verification (`src/verify_m4c/`) with zero harness cloning.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::{FiniteStateGenerator, FiniteStateSpec, NoisyEnvironment};
use crate::harness::oracle::{PortLanguageOracle, label_learner_oracle};
use crate::harness::paired_runner::{
    COMMON_EVAL_HORIZONS, COMMON_EVAL_WARMUP_TICKS, COMMON_EVAL_WINDOW_TICKS,
};
use crate::harness::study::{BindingCounters, BindingTraceRecord};
use crate::harness::t4_tasks::{
    T4EnvGenerator, T4Family, T4Regime, T4SourceCensusOutcome, T4SubTaskSpec, T4TaskPairSpec,
    modular_eqz_delay_source_subtask, rhythm_kernel_source_subtask, t4_task_registry,
};
use crate::metrics::mdl::AxiomLibrary;
use crate::metrics::{
    MacroNode, PointForecastScorer, expand_macros_to_primitives, facts_code_bits,
    palette_circuit_code_bits_with_tax,
};
use crate::rng::{SeedBank, fnv1a_128_hex};
use crate::stats::{GateRegime, percentile_sorted, update_max_finite, update_min_finite};
use crate::structural::economy::score_with_reward_mode;
use crate::structural::learner::M4cTelemetry;
use crate::structural::proof_checker::{
    ProofBudget, check_equivalence_certificate, verify_axiom_library,
    verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::sleep::{EpistemicConservationReport, verify_epistemic_mdl_conservation};
use crate::structural::{
    ArkheLearner, ConsolidationTelemetry, EconomyConfig, ExplorerConfig, GrowthConfig,
    SleepSchedule, derived_wake_sleep_windows, observation_horizon,
};
use crate::substrate::{Circuit, SignalSink};

/// Epistemic MDL conservation tolerance (`G4C.1`).
pub const M4C_CONSERVATION_TOL: f64 = 1e-11;
/// Domain separation tag for the disjoint common evaluation stream (`G4C.5`).
pub const M4C_COMMON_STREAM_DOMAIN_TAG: &str = "M4C_COMMON_EVAL_STREAM_V1";

/// Hoisting key `(source_id, width_bits, regime, seed)` for source consolidation caching.
pub type SourceCacheKey = (String, u8, T4Regime, u64);
/// Hoisting key `(target_id, width_bits, regime, seed)` for `Arm A` scratch caching.
pub type ArmACacheKey = (String, u8, T4Regime, u64);

/// Cached source consolidation outcome plus its spontaneously verified [`AxiomLibrary`].
#[derive(Clone, Debug)]
pub struct HoistedSourceEntry {
    pub outcome: T4SourceCensusOutcome,
    pub library: AxiomLibrary,
    /// Separate wake-only reference trajectory used to meter this source.
    pub wake_cliff: Option<CliffCountersSummary>,
}

/// Disjoint common evaluation stream aligned to `target.horizon` (`M4C_COMMON_EVAL_STREAM_V1`).
#[derive(Clone, Debug)]
pub struct CommonEvalStream {
    pub common_eval_seed: u64,
    pub warmup_frames: Vec<(Vec<u64>, Vec<u64>)>,
    pub eval_frames: Vec<(Vec<u64>, Vec<u64>)>,
    pub stream_digest: String,
}

/// Frozen four-term MDL and KT scores at one common-stream horizon.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CommonHorizonScore {
    pub horizon: u64,
    pub l_palette_bits: f64,
    pub l_circuit_given_palette_bits: f64,
    pub l_facts_given_circuit_bits: f64,
    pub l_corroboration_given_circuit_bits: f64,
    pub l_total_bits: f64,
    pub target_kt_bits: f64,
    pub target_clean_zero_error: bool,
    pub atomic_vs_expanded_mismatches: u64,
}

/// Complete per-arm outcome on a `T4` target task (`Arm A`, `Arm B`, or `Arm C`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TransferArmOutcome {
    pub ticks_total: u64,
    pub raw_total_node_evals: u64,
    pub consolidation_node_evals: u64,
    pub t_lock: Option<u64>,
    pub locked_at_end: bool,
    pub conservation_err: f64,
    pub cliff: CliffCountersSummary,
    pub guardrail_bound: bool,
    pub consolidation_budget_exhausted: u64,
    pub m4c: M4cTelemetry,
    pub promotions_committed: u64,
    pub cert_failures: u64,
    pub atomic_vs_expanded_mismatches: u64,
    pub dag_violations: u64,
    pub register_aliasing_violations: u64,
    pub unretired_stale_macros: u64,
    pub initial_palette_size: usize,
    pub final_palette_size: usize,
    pub active_distinct_source_families: usize,
    pub active_max_reuse_depth: usize,
    pub level2_min_net_savings_bits: Option<f64>,
    pub unrelated_entries_retired: bool,
    pub common_digest: String,
    pub common_horizons: [CommonHorizonScore; 3],
    pub common_stream_nonneg_mdl: bool,
    /// `None` identifies historical records that did not emit WP1 target telemetry.
    #[serde(default)]
    pub target: Option<TargetArmTelemetry>,
}

/// Complete three-arm paired transfer case outcome for one `(T4TaskPairSpec, seed)`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedTransferCaseOutcome {
    pub task_id: String,
    pub family: T4Family,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    pub horizon: u64,
    pub source_a: T4SourceCensusOutcome,
    pub source_b: Option<T4SourceCensusOutcome>,
    /// Sources actually selected for Arm B. `None` denotes a historical record
    /// without this observation; an empty list means no nonempty library was selected.
    pub arm_b_sources: Option<Vec<T4SourceCensusOutcome>>,
    /// Cache entries actually inspected by Arm B, including empty libraries.
    /// `None` means the observations were not recorded.
    #[serde(default)]
    pub arm_b_consulted: Option<Vec<SourceConsultation>>,
    pub arm_a: TransferArmOutcome,
    pub arm_b: TransferArmOutcome,
    pub arm_c: TransferArmOutcome,
    pub max_tick_diff: u64,
    pub raw_ratio_b: f64,
    pub raw_ratio_c: f64,
    pub transfer_excess_over_max_ab: u64,
    pub zero_subsidy_contained: bool,
    pub hindsight_wake_parity_ok: bool,
    pub cumulative_source_plus_target_evals: u64,
    pub breakeven_family_size: Option<f64>,
    pub common_stream_digest_identical: bool,
    pub speedup_ac_ticks: Option<i64>,
    pub speedup_bc_ticks: Option<i64>,
    pub strict_beat_ab: bool,
    pub target_kt_regret_ca: f64,
    pub delta_l_ac: f64,
    pub two_family_composed: bool,
    pub level2_promoted: bool,
    pub arm_b_unrelated_retired: bool,
    pub arm_c_unrelated_retired: bool,
    pub arm_b_t_lock_regression: u64,
    pub arm_c_t_lock_regression: u64,
}

/// Deterministic FNV-1a-64 seed derivation disjoint from training `seed`.
#[must_use]
pub fn derive_common_eval_seed(task_id: &str, seed: u64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in M4C_COMMON_STREAM_DOMAIN_TAG
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0xff))
        .chain(task_id.as_bytes().iter())
        .chain(std::iter::once(&0xfe))
        .chain(seed.to_le_bytes().iter())
    {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    if hash == seed {
        hash ^ 0x9e37_79b9_7f4a_7c15
    } else {
        hash
    }
}

fn digest_common_stream(warmup: &[(Vec<u64>, Vec<u64>)], eval: &[(Vec<u64>, Vec<u64>)]) -> String {
    let mut bytes = Vec::with_capacity((warmup.len() + eval.len()) * 16);
    for frame in warmup.iter().chain(eval.iter()) {
        for &c in &frame.0 {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        for &o in &frame.1 {
            bytes.extend_from_slice(&o.to_le_bytes());
        }
    }
    fnv1a_128_hex(&bytes)
}

/// Builds the frozen disjoint common evaluation stream `M4C_COMMON_EVAL_STREAM_V1` for `target`.
#[must_use]
pub fn build_common_eval_stream(
    target: &T4SubTaskSpec,
    seed: u64,
    max_horizon: u64,
) -> CommonEvalStream {
    let common_eval_seed = derive_common_eval_seed(&target.id, seed);
    let mut eval_env = target
        .build_environment(SeedBank::new(common_eval_seed))
        .expect("valid T4 target env for common eval stream");
    let channels = usize::from(eval_env.generator().channels());
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    // Align generator phase to exact terminal tick `target.horizon`.
    for _ in 0..target.horizon {
        eval_env.step_frame(&mut clean, &mut obs);
    }

    let mut warmup_frames = Vec::with_capacity(COMMON_EVAL_WARMUP_TICKS as usize);
    for _ in 0..COMMON_EVAL_WARMUP_TICKS {
        eval_env.step_frame(&mut clean, &mut obs);
        warmup_frames.push((clean.clone(), obs.clone()));
    }

    let mut eval_frames = Vec::with_capacity(max_horizon as usize);
    for _ in 0..max_horizon {
        eval_env.step_frame(&mut clean, &mut obs);
        eval_frames.push((clean.clone(), obs.clone()));
    }

    let stream_digest = digest_common_stream(&warmup_frames, &eval_frames);
    CommonEvalStream {
        common_eval_seed,
        warmup_frames,
        eval_frames,
        stream_digest,
    }
}

fn target_port_is_driven(circuit: &Circuit, target_port: u16) -> bool {
    circuit
        .edges()
        .iter()
        .any(|e| e.dst == SignalSink::BoundaryOut(target_port))
}

fn learner_code_bits_terms(learner: &ArkheLearner, split_code_tax: bool) -> (f64, f64) {
    let editable = learner.editable();
    let l_pal = editable.palette_bits();
    let total = editable.active_code_bits_with_tax(split_code_tax);
    if total.is_finite() && l_pal.is_finite() {
        (l_pal, (total - l_pal).max(0.0))
    } else if let Some(pc) = editable.active_palette()
        && let Ok((lp, lc)) = palette_circuit_code_bits_with_tax(pc, split_code_tax)
    {
        (lp, lc)
    } else {
        (0.0, total)
    }
}

/// Evaluates frozen `learner` on `stream` across `[128, 256, 512]` horizons.
#[must_use]
pub fn evaluate_common_stream_all_horizons(
    learner: &ArkheLearner,
    stream: &CommonEvalStream,
    target_ports: &[u16],
    horizons: &[u64; 3],
) -> (String, [CommonHorizonScore; 3]) {
    let econ_cfg = *learner.economy_config();
    let split_code_tax = econ_cfg.split_code_tax;
    let (l_palette_bits, l_circuit_given_palette_bits) =
        learner_code_bits_terms(learner, split_code_tax);

    let editable = learner.editable();
    let circuit = editable.circuit();
    let compiled = editable.compiled();
    let width = circuit.width();
    let num_in = usize::from(circuit.num_inputs());
    let num_out = usize::from(circuit.num_outputs());
    let comparators = editable.economy().comparators();

    let mut eval_editable = editable.clone();
    let mut expanded_shadow = editable.state().clone();

    let mut curr_input = learner.prev_observed_frame().to_vec();
    curr_input.resize(num_in, 0);
    let mut preds = vec![0u64; num_out];
    let mut exp_preds = vec![0u64; num_out];
    let mut atomic_vs_expanded_mismatches = 0u64;

    for (_clean, obs) in &stream.warmup_frames {
        eval_editable
            .step(&curr_input, &mut preds)
            .expect("common stream warmup atomic step");
        expanded_shadow
            .step(compiled, &curr_input, &mut exp_preds)
            .expect("common stream warmup expanded step");
        if preds != exp_preds {
            atomic_vs_expanded_mismatches += 1;
        }
        for (dst, &v) in curr_input.iter_mut().zip(obs.iter()) {
            *dst = width.normalize(v);
        }
    }

    let port_driven: Vec<bool> = (0..num_out)
        .map(|p| target_port_is_driven(circuit, p as u16))
        .collect();
    let mut port_scorers: Vec<PointForecastScorer> = (0..num_out)
        .map(|_| PointForecastScorer::new(width, econ_cfg.null_model))
        .collect();
    let mut port_nulls: Vec<_> = port_scorers
        .iter()
        .map(|s| s.null_model().clone())
        .collect();
    let mut comp_scorers: Vec<PointForecastScorer> = (0..comparators.len())
        .map(|_| PointForecastScorer::new(width, econ_cfg.null_model))
        .collect();
    let mut comp_nulls: Vec<_> = comp_scorers
        .iter()
        .map(|s| s.null_model().clone())
        .collect();

    let mut l_facts_all_bits = 0.0f64;
    let mut l_corr_bits = 0.0f64;
    let mut port_obs_mismatches = vec![0u64; num_out];
    let mut port_clean_mismatches = vec![0u64; num_out];

    let mut out_results = [CommonHorizonScore {
        horizon: 0,
        l_palette_bits,
        l_circuit_given_palette_bits,
        l_facts_given_circuit_bits: 0.0,
        l_corroboration_given_circuit_bits: 0.0,
        l_total_bits: 0.0,
        target_kt_bits: 0.0,
        target_clean_zero_error: true,
        atomic_vs_expanded_mismatches: 0,
    }; 3];
    let mut next_h_idx = 0usize;

    for (step_idx, (clean, obs)) in stream.eval_frames.iter().enumerate() {
        eval_editable
            .step(&curr_input, &mut preds)
            .expect("common stream eval atomic step");
        expanded_shadow
            .step(compiled, &curr_input, &mut exp_preds)
            .expect("common stream eval expanded step");
        if preds != exp_preds {
            atomic_vs_expanded_mismatches += 1;
        }

        for ch in 0..num_out {
            let p = width.normalize(preds[ch]);
            let o = width.normalize(obs[ch]);
            let c = width.normalize(clean[ch]);
            if p != o {
                port_obs_mismatches[ch] += 1;
            }
            if p != c {
                port_clean_mismatches[ch] += 1;
            }
            let null_bits = port_nulls[ch].observe_and_surprisal(o);
            let saved_bits = if port_driven[ch] {
                score_with_reward_mode(&mut port_scorers[ch], econ_cfg.reward_mode, width, p, o)
            } else {
                port_scorers[ch].null_model_mut().observe_and_surprisal(o);
                0.0
            };
            l_facts_all_bits += null_bits - saved_bits;
        }

        let wire_vals = eval_editable.state().wire_values();
        for (idx, comp) in comparators.iter().enumerate() {
            let Some(alt_wire) = compiled
                .node_input_wires()
                .get(comp.sub_node.index())
                .and_then(|wires| wires.get(1).copied())
            else {
                continue;
            };
            let alt_pred = width.normalize(wire_vals[alt_wire]);
            let fact = width.normalize(obs[usize::from(comp.target_port)]);
            let null_bits = comp_nulls[idx].observe_and_surprisal(fact);
            let saved_bits = score_with_reward_mode(
                &mut comp_scorers[idx],
                econ_cfg.reward_mode,
                width,
                alt_pred,
                fact,
            );
            l_corr_bits += null_bits - saved_bits;
        }

        for (dst, &v) in curr_input.iter_mut().zip(obs.iter()) {
            *dst = width.normalize(v);
        }

        let tick_done = (step_idx as u64) + 1;
        if next_h_idx < horizons.len() && tick_done == horizons[next_h_idx] {
            let mut kt_target = 0.0f64;
            let mut clean_zero_err = true;
            for &tp in target_ports {
                let idx = usize::from(tp);
                let obs_mis = port_obs_mismatches.get(idx).copied().unwrap_or(tick_done);
                kt_target += facts_code_bits(width, tick_done, obs_mis) / (tick_done as f64);
                if port_clean_mismatches.get(idx).copied().unwrap_or(1) != 0 {
                    clean_zero_err = false;
                }
            }
            let l_total =
                l_palette_bits + l_circuit_given_palette_bits + l_facts_all_bits + l_corr_bits;
            assert!(
                l_palette_bits.is_finite()
                    && l_circuit_given_palette_bits.is_finite()
                    && l_facts_all_bits.is_finite()
                    && l_corr_bits.is_finite()
                    && l_total.is_finite()
                    && kt_target.is_finite(),
                "common stream MDL terms must all be finite"
            );
            out_results[next_h_idx] = CommonHorizonScore {
                horizon: tick_done,
                l_palette_bits,
                l_circuit_given_palette_bits,
                l_facts_given_circuit_bits: l_facts_all_bits,
                l_corroboration_given_circuit_bits: l_corr_bits,
                l_total_bits: l_total,
                target_kt_bits: kt_target,
                target_clean_zero_error: clean_zero_err,
                atomic_vs_expanded_mismatches,
            };
            next_h_idx += 1;
        }
    }

    (stream.stream_digest.clone(), out_results)
}

fn verify_soundness_and_staleness(
    learner: &ArkheLearner,
    initial_transferred: &[(String, Option<String>)],
    last_sleep_segment_tick: Option<u64>,
    w_obs: u64,
) -> (u64, u64, u64, u64, bool, Option<f64>) {
    let editable = learner.editable();
    let lib = editable.axiom_library();
    let mut cert_failures = 0u64;
    let mut dag_violations = 0u64;
    let mut register_aliasing_violations = 0u64;
    let mut level2_min_net_savings_bits: Option<f64> = None;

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
        if arch.macro_def.body.node_count() > 0 {
            let is_l2 = lib
                .entries
                .get(arch.palette_macro_id)
                .is_some_and(|e| e.reuse_depth >= 2);
            if is_l2 {
                let b = arch.gate3_mdl_ledger.savings_b_bits;
                if b.is_finite() {
                    level2_min_net_savings_bits =
                        Some(level2_min_net_savings_bits.map_or(b, |p| p.min(b)));
                }
            }
        }
    }

    // Detect stale unused entries that should have been retired by the most recent sleep segment.
    let n = lib.entries.len();
    let mut transitively_used: Vec<bool> = lib
        .entries
        .iter()
        .map(|e| e.active_call_count > 0)
        .collect();
    for caller_id in (0..n).rev() {
        if transitively_used[caller_id]
            && let Some(ref hb) = lib.entries[caller_id].hierarchical_body
        {
            for &mn in &hb.nodes {
                if let MacroNode::Call { macro_id: callee } = mn
                    && callee < caller_id
                {
                    transitively_used[callee] = true;
                }
            }
        }
    }
    let mut unretired_stale_macros = 0u64;
    if let Some(sleep_tick) = last_sleep_segment_tick {
        for (idx, entry) in lib.entries.iter().enumerate() {
            if !transitively_used[idx] && sleep_tick.saturating_sub(entry.last_active_tick) >= w_obs
            {
                unretired_stale_macros += 1;
            }
        }
    }

    // Check whether all initially transferred entries have been retired.
    let unrelated_entries_retired = if initial_transferred.is_empty() {
        false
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
        unretired_stale_macros,
        unrelated_entries_retired,
        level2_min_net_savings_bits,
    )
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
) -> (u64, Option<SourceOnsetFork>, CliffCountersSummary) {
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

    (
        learner.raw_total_node_evals(),
        onset_fork,
        CliffCountersSummary::from(&learner.telemetry()),
    )
}

/// Runs spontaneous Level-1 source consolidation once and exports the verified [`AxiomLibrary`]
/// stamped with `Some(&sub.source_id)`.
#[must_use]
pub fn run_hoisted_source(sub: &T4SubTaskSpec, seed: u64) -> HoistedSourceEntry {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
    let (wake_total_node_evals, onset_fork, wake_cliff) =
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
            if !outcome.is_proven() {
                certificate_failures += 1;
            }
        }
    }
    if !learner.editable().axiom_library().is_empty()
        && verify_axiom_library(learner.editable().axiom_library(), ProofBudget::default()).is_err()
    {
        certificate_failures += 1;
    }

    let library = learner.export_verified_axiom_library(Some(&sub.source_id));
    if !library.is_empty() && verify_axiom_library(&library, ProofBudget::default()).is_err() {
        certificate_failures += 1;
    }

    let outcome = T4SourceCensusOutcome {
        source_id: sub.source_id.clone(),
        task_id: sub.id.clone(),
        width_bits: sub.width.bits(),
        regime: sub.regime,
        seed,
        source_promotion: Some(
            crate::harness::t4_tasks::SourcePromotionTelemetry::from_observations(
                consol,
                learner.promotion_archives(),
            ),
        ),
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
        palette_entries_count: library.len(),
    };

    HoistedSourceEntry {
        outcome,
        library,
        wake_cliff: Some(wake_cliff),
    }
}

/// Shared `(w_wake, w_sleep)` `ConsistencyOnly` wake/sleep loop for `Arm A`, `Arm B`, and `Arm C`.
fn run_consistency_wake_sleep_loop(
    learner: &mut ArkheLearner,
    env: &mut NoisyEnvironment<T4EnvGenerator>,
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    w_wake: u64,
    w_sleep: u64,
) -> ConsistencyLockOutcome {
    let channels = env.generator().channels();
    let mut budget = TickBudget::new(u64::MAX);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut last_epoch = learner.editable().structure_epoch();
    let mut t_lock: Option<u64> = None;
    let mut wake_in_seg = 0u64;
    let mut last_sleep_segment_tick: Option<u64> = None;
    let mut post_binding_lock = PostBindingLockTrace::new(&sub.target_ports);
    let update_lock = |learner: &ArkheLearner, last_epoch: &mut u64, t_lock: &mut Option<u64>| {
        let cur_epoch = learner.editable().structure_epoch();
        if cur_epoch != *last_epoch {
            *last_epoch = cur_epoch;
            if check_ports_locked(learner, spec, oracle, &sub.target_ports) {
                if t_lock.is_none() {
                    *t_lock = Some(learner.compute_ledger().total_substrate_ticks());
                }
            } else {
                *t_lock = None;
            }
        }
    };
    while learner.compute_ledger().total_substrate_ticks() < sub.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        wake_in_seg += 1;
        update_lock(learner, &mut last_epoch, &mut t_lock);
        post_binding_lock.observe_if_structure_changed(learner, spec, oracle);
        let elapsed = learner.compute_ledger().total_substrate_ticks();
        let remaining = sub.horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            if learner.has_eligible_consolidation_trigger_for_sleep() {
                let _ = learner.run_sleep_segment(w_sleep.min(remaining));
                last_sleep_segment_tick = Some(learner.compute_ledger().total_substrate_ticks());
                update_lock(learner, &mut last_epoch, &mut t_lock);
                post_binding_lock.observe_if_structure_changed(learner, spec, oracle);
            } else {
                learner.record_skipped_sleep_segment();
            }
        }
    }
    let locked_at_end = check_ports_locked(learner, spec, oracle, &sub.target_ports);
    if !locked_at_end {
        t_lock = None;
    } else if t_lock.is_none() {
        t_lock = Some(learner.compute_ledger().total_substrate_ticks());
    }
    post_binding_lock.observe(learner, spec, oracle);

    (
        t_lock,
        locked_at_end,
        last_sleep_segment_tick,
        post_binding_lock,
    )
}

/// Runs `Arm A` (scratch Level-0, empty palette, `SleepSchedule::ConsistencyOnly`) on a `T4` target sub-task.
#[must_use]
pub fn run_arm_a_target(
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    common_stream: &CommonEvalStream,
    seed: u64,
) -> TransferArmOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        palette_transfer_enabled: false,
        consolidation_enabled: false,
        ..GrowthConfig::default()
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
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
    .expect("valid Arm A learner init");
    learner.enable_epistemic_audit();

    let (t_lock, locked_at_end, _, post_binding_lock) =
        run_consistency_wake_sleep_loop(&mut learner, &mut env, sub, spec, oracle, w_wake, w_sleep);

    let (common_digest, common_horizons) = evaluate_common_stream_all_horizons(
        &learner,
        common_stream,
        &sub.target_ports,
        &COMMON_EVAL_HORIZONS,
    );
    let common_stream_nonneg_mdl = common_horizons.iter().all(|h| {
        h.l_palette_bits >= 0.0
            && h.l_circuit_given_palette_bits >= 0.0
            && h.l_facts_given_circuit_bits >= -1e-9
            && h.l_corroboration_given_circuit_bits >= -1e-9
            && h.l_total_bits >= -1e-9
    });
    let live_mismatches = learner.editable().atomic_vs_expanded_mismatches();
    let common_mismatches = common_horizons
        .iter()
        .map(|h| h.atomic_vs_expanded_mismatches)
        .max()
        .unwrap_or(0);
    let ticks_total = learner.compute_ledger().total_substrate_ticks();
    let raw_total_node_evals = learner.raw_total_node_evals();
    let consol = learner.consolidation_telemetry().clone();
    let cliff = CliffCountersSummary::from(&learner.telemetry());
    let guardrail_bound = cliff.guardrail_bound();
    let m4c = learner.m4c_telemetry();
    let conservation_err = check_conservation_err(&mut learner, ticks_total);
    let target = TargetArmTelemetry::capture(
        &learner,
        spec,
        oracle,
        &sub.target_ports,
        &post_binding_lock,
    );

    TransferArmOutcome {
        ticks_total,
        raw_total_node_evals,
        consolidation_node_evals: consol.consolidation_node_evals,
        t_lock,
        locked_at_end,
        conservation_err,
        cliff,
        guardrail_bound,
        consolidation_budget_exhausted: consol.consolidation_budget_exhausted,
        m4c,
        promotions_committed: consol.promotions_committed,
        cert_failures: 0,
        atomic_vs_expanded_mismatches: live_mismatches.max(common_mismatches),
        dag_violations: 0,
        register_aliasing_violations: 0,
        unretired_stale_macros: 0,
        initial_palette_size: 0,
        final_palette_size: 0,
        active_distinct_source_families: 0,
        active_max_reuse_depth: 0,
        level2_min_net_savings_bits: None,
        unrelated_entries_retired: false,
        common_digest,
        common_horizons,
        common_stream_nonneg_mdl,
        target: Some(target),
    }
}

/// Detailed outcome of a transferred-palette arm, including the final [`AxiomLibrary`] and
/// recorded [`crate::structural::PromotionArchive`]s for witness extraction.
#[derive(Clone, Debug)]
pub struct TransferredArmDetailed {
    pub outcome: TransferArmOutcome,
    pub final_library: AxiomLibrary,
    pub promotion_archives: Vec<crate::structural::PromotionArchive>,
}

/// Runs a transferred-palette arm (`Arm B` or `Arm C`) under strict `Option 1` equal-compute envelope,
/// returning both the [`TransferArmOutcome`] and final library/archives.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn run_transferred_target_arm_detailed(
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    common_stream: &CommonEvalStream,
    seed: u64,
    library: AxiomLibrary,
    eval_envelope_cap: u64,
) -> TransferredArmDetailed {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        palette_transfer_enabled: true,
        consolidation_enabled: true,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        ..GrowthConfig::default()
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;

    let initial_palette_size = library.len();
    let initial_transferred: Vec<(String, Option<String>)> = library
        .entries
        .iter()
        .map(|e| (e.def.name.clone(), e.source_family.clone()))
        .collect();

    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 target env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_transferred_palette(
        sub.width,
        channels,
        sub.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
        library,
    )
    .expect("valid transferred learner init");
    learner.enable_epistemic_audit();
    learner.set_episode_node_eval_envelope(Some(eval_envelope_cap), Some(sub.horizon));

    let (t_lock, locked_at_end, last_sleep_segment_tick, post_binding_lock) =
        run_consistency_wake_sleep_loop(&mut learner, &mut env, sub, spec, oracle, w_wake, w_sleep);

    let (
        cert_failures,
        dag_violations,
        register_aliasing_violations,
        unretired_stale_macros,
        unrelated_entries_retired,
        level2_min_net_savings_bits,
    ) = verify_soundness_and_staleness(
        &learner,
        &initial_transferred,
        last_sleep_segment_tick,
        w_obs,
    );

    let (common_digest, common_horizons) = evaluate_common_stream_all_horizons(
        &learner,
        common_stream,
        &sub.target_ports,
        &COMMON_EVAL_HORIZONS,
    );
    let common_stream_nonneg_mdl = common_horizons.iter().all(|h| {
        h.l_palette_bits >= 0.0
            && h.l_circuit_given_palette_bits >= 0.0
            && h.l_facts_given_circuit_bits >= -1e-9
            && h.l_corroboration_given_circuit_bits >= -1e-9
            && h.l_total_bits >= -1e-9
    });
    let live_mismatches = learner.editable().atomic_vs_expanded_mismatches();
    let common_mismatches = common_horizons
        .iter()
        .map(|h| h.atomic_vs_expanded_mismatches)
        .max()
        .unwrap_or(0);

    let ticks_total = learner.compute_ledger().total_substrate_ticks();
    let raw_total_node_evals = learner.raw_total_node_evals();
    let consol = learner.consolidation_telemetry().clone();
    let cliff = CliffCountersSummary::from(&learner.telemetry());
    let guardrail_bound = cliff.guardrail_bound();
    let m4c = learner.m4c_telemetry();
    let final_palette_size = learner.editable().axiom_library().len();
    let active_distinct_source_families = learner
        .editable()
        .axiom_library()
        .active_distinct_source_families();
    let active_max_reuse_depth = learner
        .editable()
        .axiom_library()
        .max_reuse_depth()
        .max(m4c.max_reuse_depth);
    let conservation_err = check_conservation_err(&mut learner, ticks_total);

    let final_library = learner.editable().axiom_library().clone();
    let promotion_archives = learner.promotion_archives().to_vec();
    let target = TargetArmTelemetry::capture(
        &learner,
        spec,
        oracle,
        &sub.target_ports,
        &post_binding_lock,
    );

    let outcome = TransferArmOutcome {
        ticks_total,
        raw_total_node_evals,
        consolidation_node_evals: consol.consolidation_node_evals,
        t_lock,
        locked_at_end,
        conservation_err,
        cliff,
        guardrail_bound,
        consolidation_budget_exhausted: consol.consolidation_budget_exhausted,
        m4c,
        promotions_committed: consol.promotions_committed,
        cert_failures,
        atomic_vs_expanded_mismatches: live_mismatches.max(common_mismatches),
        dag_violations,
        register_aliasing_violations,
        unretired_stale_macros,
        initial_palette_size,
        final_palette_size,
        active_distinct_source_families,
        active_max_reuse_depth,
        level2_min_net_savings_bits,
        unrelated_entries_retired,
        common_digest,
        common_horizons,
        common_stream_nonneg_mdl,
        target: Some(target),
    };

    TransferredArmDetailed {
        outcome,
        final_library,
        promotion_archives,
    }
}

/// Runs a transferred-palette arm (`Arm B` or `Arm C`) under strict `Option 1` equal-compute envelope.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn run_transferred_target_arm(
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    common_stream: &CommonEvalStream,
    seed: u64,
    library: AxiomLibrary,
    eval_envelope_cap: u64,
) -> TransferArmOutcome {
    run_transferred_target_arm_detailed(
        sub,
        spec,
        oracle,
        common_stream,
        seed,
        library,
        eval_envelope_cap,
    )
    .outcome
}

/// Selects a structurally disjoint verified [`AxiomLibrary`] for `Arm B` matching source cardinality
/// (`1` unrelated source for single-source targets, `2` disjoint unrelated sources merged for `T4_Level2Composite`).
#[must_use]
pub fn select_unrelated_library(
    task: &T4TaskPairSpec,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    seed: u64,
) -> AxiomLibrary {
    select_unrelated_library_with_sources(task, source_cache, seed).0
}

/// Selects Arm B's library and records every lookup, including empty and absent candidates.
#[must_use]
pub fn select_unrelated_library_with_sources(
    task: &T4TaskPairSpec,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    seed: u64,
) -> (
    AxiomLibrary,
    Vec<T4SourceCensusOutcome>,
    Vec<SourceConsultation>,
) {
    let w = task.width.bits();
    let r = task.regime;
    let candidates: &[&str] = match task.family {
        T4Family::RhythmRecombination => &["spatial_ca_kernel", "modular_eqz_delay"],
        T4Family::SharedTapLfsr => &["spatial_ca_kernel", "modular_eqz_delay", "rhythm_kernel"],
        T4Family::SpatialCa => &["rhythm_kernel", "shared_tap_lfsr"],
        T4Family::Level2Composite => &["rhythm_kernel", "modular_eqz_delay"],
        T4Family::UnrelatedControl => &["modular_eqz_delay", "spatial_ca_kernel"],
    };

    let mut consulted = Vec::new();
    let mut lookup = |src_id: &str| {
        let key = (src_id.to_owned(), w, r, seed);
        let entry = source_cache.get(&key);
        consulted.push(SourceConsultation {
            key,
            present: entry.is_some(),
        });
        entry.filter(|e| !e.library.is_empty())
    };

    if task.family == T4Family::Level2Composite {
        let mut merged = AxiomLibrary::new(EconomyConfig::default().split_code_tax);
        let mut sources = Vec::new();
        for &src_id in candidates {
            if let Some(entry) = lookup(src_id) {
                merged
                    .merge_from(&entry.library)
                    .expect("merging disjoint unrelated AxiomLibraries must preserve DAG");
                sources.push(entry.outcome.clone());
            }
        }
        return (merged, sources, consulted);
    }

    let selected = candidates.iter().find_map(|&src_id| lookup(src_id));
    match selected {
        Some(entry) => (
            entry.library.clone(),
            vec![entry.outcome.clone()],
            consulted,
        ),
        None => (
            AxiomLibrary::new(EconomyConfig::default().split_code_tax),
            Vec::new(),
            consulted,
        ),
    }
}

/// Runs one complete paired `(Arm A, Arm B, Arm C)` transfer episode for `(task, seed)`.
#[must_use]
pub fn run_paired_transfer_case(
    task: &T4TaskPairSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    arm_a_override: Option<&TransferArmOutcome>,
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

    let src_a_entry = &source_cache[&(
        task.source_a.source_id.clone(),
        task.width.bits(),
        task.regime,
        seed,
    )];
    let src_b_entry = task
        .source_b
        .as_ref()
        .map(|sb| &source_cache[&(sb.source_id.clone(), task.width.bits(), task.regime, seed)]);

    // Arm B: unrelated / shuffled-palette control bounded by Arm A eval envelope.
    let (lib_b, arm_b_sources, arm_b_consulted) =
        select_unrelated_library_with_sources(task, source_cache, seed);
    let arm_b = run_transferred_target_arm(
        &task.target,
        spec,
        oracle,
        &common_stream,
        seed,
        lib_b,
        arm_a.raw_total_node_evals,
    );

    // Arm C: spontaneous self-learned transfer (merged for Level2Composite) bounded by max(A, B).
    let lib_c = if let Some(sb) = src_b_entry {
        let mut merged = src_a_entry.library.clone();
        merged
            .merge_from(&sb.library)
            .expect("merging Source A + Source B verified AxiomLibraries must preserve DAG");
        merged
    } else {
        src_a_entry.library.clone()
    };
    let cap_c = arm_a.raw_total_node_evals.max(arm_b.raw_total_node_evals);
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

    let denom_a = arm_a.raw_total_node_evals.max(1) as f64;
    let raw_ratio_b = arm_b.raw_total_node_evals as f64 / denom_a;
    let raw_ratio_c = arm_c.raw_total_node_evals as f64 / denom_a;
    let max_ab_raw = arm_a.raw_total_node_evals.max(arm_b.raw_total_node_evals);
    let transfer_excess_over_max_ab = arm_c.raw_total_node_evals.saturating_sub(max_ab_raw);
    let zero_subsidy_contained = arm_c.raw_total_node_evals <= max_ab_raw;
    let hindsight_wake_parity_ok = arm_b.raw_total_node_evals <= arm_a.raw_total_node_evals
        && arm_c.raw_total_node_evals <= arm_a.raw_total_node_evals;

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

    // Primary window W_eval = 256 (index 1 in COMMON_EVAL_HORIZONS = [128, 256, 512]).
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

mod batch;
pub use batch::*;

mod audit;
pub use audit::*;

mod summary;
pub use summary::*;

mod telemetry;
use telemetry::*;
pub use telemetry::{TargetArmTelemetry, TargetPortTelemetry};

#[cfg(test)]
mod telemetry_tests;
