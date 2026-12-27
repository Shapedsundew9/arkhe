//! Paired wake, sleep, and metered-consolidation episodes on a common evaluation stream.

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::{FiniteStateGenerator, FiniteStateSpec, NoisyEnvironment};
use crate::harness::event_table::{EventRun, EventTable, spec_periods};
use crate::harness::oracle::{PortLanguageOracle, label_learner_oracle};
use crate::harness::tasks::M4aTaskSpec;
use crate::metrics::{
    MacroNode, PointForecastScorer, circuit_code_bits_with_tax, facts_code_bits,
    palette_circuit_code_bits_with_tax,
};
use crate::rng::{SeedBank, fnv1a_128_hex};
use crate::structural::economy::score_with_reward_mode;
use crate::structural::sleep::EpistemicConservationReport;
use crate::structural::{
    ArkheLearner, ConsolidationTelemetry, EconomyConfig, ExplorerConfig, GrowthConfig,
    SleepSchedule, derived_wake_sleep_windows, observation_horizon,
    verify_epistemic_mdl_conservation,
};
use crate::substrate::{Circuit, SignalSink};
use crate::verify_m4b::proof::{ProofBudget, recheck_promotion_archive};

/// Warm-up ticks executed on the synchronised common evaluation stream prior to scoring.
pub const COMMON_EVAL_WARMUP_TICKS: u64 = 64;
/// Primary frozen evaluation window length $W_{\text{eval}} = 256$ on the common stream.
pub const COMMON_EVAL_WINDOW_TICKS: u64 = 256;
/// Common evaluation stream sensitivity horizons reported without extra learner runs.
pub const COMMON_EVAL_HORIZONS: [u64; 3] = [128, 256, 512];

pub(crate) const CONSERVATION_TOL: f64 = 1e-11;
const COMMON_STREAM_DOMAIN_TAG: &str = "M4B_COMMON_EVAL_STREAM_V1";

#[derive(Clone, Copy, Debug)]
pub(crate) struct FrozenHistoricalEval {
    pub(crate) eval_l_epistemic_bits: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FrozenCommonHorizonEval {
    pub(crate) l_palette_bits: f64,
    pub(crate) l_circuit_given_palette_bits: f64,
    pub(crate) l_facts_given_circuit_bits: f64,
    pub(crate) l_corroboration_given_circuit_bits: f64,
    pub(crate) l_total_bits: f64,
    pub(crate) target_kt_bits: f64,
    pub(crate) target_clean_zero_error: bool,
    pub(crate) atomic_vs_expanded_mismatches: u64,
}

#[derive(Clone, Debug)]
struct CommonEvalStream {
    common_eval_seed: u64,
    warmup_frames: Vec<(Vec<u64>, Vec<u64>)>,
    eval_frames: Vec<(Vec<u64>, Vec<u64>)>,
    stream_digest: String,
}

fn derive_common_eval_seed(task_id: &str, seed: u64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in COMMON_STREAM_DOMAIN_TAG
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

fn build_common_eval_stream(task: &M4aTaskSpec, seed: u64, max_horizon: u64) -> CommonEvalStream {
    let common_eval_seed = derive_common_eval_seed(&task.id, seed);
    let mut eval_env = task
        .build_environment(SeedBank::new(common_eval_seed))
        .expect("valid M4a task env for common eval stream");
    let channels = usize::from(eval_env.generator().channels());
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    // Align generator phase and any scheduled fault onset tick to exact terminal tick `task.horizon`.
    for _ in 0..task.horizon {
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
    if let Some(pc) = learner.editable().active_palette()
        && let Ok((l_pal, l_circ)) = palette_circuit_code_bits_with_tax(pc, split_code_tax)
    {
        (l_pal, l_circ)
    } else {
        (
            0.0,
            circuit_code_bits_with_tax(learner.editable().circuit(), 0, split_code_tax),
        )
    }
}

fn evaluate_historical_frozen_window(
    learner: &ArkheLearner,
    env: &NoisyEnvironment<crate::env::TierGenerator>,
    target_port: u16,
    w_eval: u64,
    split_code_tax: bool,
) -> FrozenHistoricalEval {
    let editable = learner.editable();
    let circuit = editable.circuit();
    let width = circuit.width();
    let num_in = usize::from(circuit.num_inputs());
    let num_out = usize::from(circuit.num_outputs());
    let channels = usize::from(env.generator().channels());

    let mut eval_editable = editable.clone();
    let mut eval_env = env.clone();
    let mut curr_input = learner.prev_observed_frame().to_vec();
    curr_input.resize(num_in, 0);
    let mut preds = vec![0u64; num_out];
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    let mut obs_mismatches = vec![0u64; num_out];
    let target_idx = usize::from(target_port);

    for _ in 0..w_eval {
        eval_editable
            .step(&curr_input, &mut preds)
            .expect("frozen historical eval step");
        eval_env.step_frame(&mut clean, &mut obs);
        for ch in 0..num_out {
            let p = width.normalize(preds[ch]);
            let o = width.normalize(obs[ch]);
            let _ = clean[ch];
            if p != o {
                obs_mismatches[ch] += 1;
            }
        }
        for (dst, &v) in curr_input.iter_mut().zip(obs.iter()) {
            *dst = width.normalize(v);
        }
    }

    let w_f64 = w_eval.max(1) as f64;
    let _ = w_f64;
    let mut sum_facts_all_ch = 0.0f64;
    for &mis in &obs_mismatches {
        sum_facts_all_ch += facts_code_bits(width, w_eval, mis);
    }
    let _ = target_idx;
    let (l_pal, l_circ) = learner_code_bits_terms(learner, split_code_tax);

    FrozenHistoricalEval {
        eval_l_epistemic_bits: l_pal + l_circ + sum_facts_all_ch,
    }
}

fn evaluate_common_stream_all_horizons(
    learner: &ArkheLearner,
    stream: &CommonEvalStream,
    target_port: u16,
    horizons: &[u64; 3],
) -> (String, [FrozenCommonHorizonEval; 3]) {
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
    let target_idx = usize::from(target_port);
    let comparators = editable.economy().comparators();

    let mut eval_editable = editable.clone();
    let mut expanded_shadow = editable.state().clone();

    let mut curr_input = learner.prev_observed_frame().to_vec();
    curr_input.resize(num_in, 0);
    let mut preds = vec![0u64; num_out];
    let mut exp_preds = vec![0u64; num_out];
    let mut atomic_vs_expanded_mismatches = 0u64;

    // Warm-up ticks synchronize pipeline registers cleanly across all frozen arms; zero scoring!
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
    let mut target_obs_mismatches = 0u64;
    let mut target_clean_mismatches = 0u64;

    let mut out_results = [FrozenCommonHorizonEval {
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
            if ch == target_idx {
                if p != o {
                    target_obs_mismatches += 1;
                }
                if p != c {
                    target_clean_mismatches += 1;
                }
            }
            let null_bits = port_nulls[ch].observe_and_surprisal(o);
            let saved_bits = if port_driven[ch] {
                score_with_reward_mode(&mut port_scorers[ch], econ_cfg.reward_mode, width, p, o)
            } else {
                port_scorers[ch].null_model_mut().observe_and_surprisal(o);
                0.0
            };
            let residual = null_bits - saved_bits;
            l_facts_all_bits += residual;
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
            let kt_target =
                facts_code_bits(width, tick_done, target_obs_mismatches) / (tick_done as f64);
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
            out_results[next_h_idx] = FrozenCommonHorizonEval {
                l_palette_bits,
                l_circuit_given_palette_bits,
                l_facts_given_circuit_bits: l_facts_all_bits,
                l_corroboration_given_circuit_bits: l_corr_bits,
                l_total_bits: l_total,
                target_kt_bits: kt_target,
                target_clean_zero_error: target_clean_mismatches == 0,
                atomic_vs_expanded_mismatches,
            };
            next_h_idx += 1;
        }
    }

    let verified_digest = digest_common_stream(&stream.warmup_frames, &stream.eval_frames);
    (verified_digest, out_results)
}

#[derive(Clone, Debug)]
pub(crate) struct ArmOutcome {
    pub(crate) ticks_total: u64,
    pub(crate) historical_node_evals: u64,
    pub(crate) live_step_node_evals: u64,
    pub(crate) candidate_replay_node_evals: u64,
    pub(crate) sensitivity_node_evals: u64,
    pub(crate) consolidation_node_evals: u64,
    pub(crate) raw_total_node_evals: u64,
    pub(crate) consolidation: ConsolidationTelemetry,
    pub(crate) facts_forgone: u64,
    pub(crate) actual_sleep_segments: u64,
    pub(crate) skipped_sleep_slots: u64,
    pub(crate) conservation_err: f64,
    pub(crate) cliff: CliffCountersSummary,
    pub(crate) event_run: EventRun,
    pub(crate) guardrail_bound: bool,
    pub(crate) target_correct_at_end: bool,
    pub(crate) sleep_lost_locks: usize,
    pub(crate) i6_ok: bool,
    pub(crate) i7_ok: bool,
    pub(crate) candidate_birth_wake_tick: Option<u64>,
    pub(crate) first_sleep_onset_wake_tick: Option<u64>,
    pub(crate) first_refutation_wake_tick: Option<u64>,
    pub(crate) first_proof_verified_wake_tick: Option<u64>,
    pub(crate) first_promotion_wake_tick: Option<u64>,
    pub(crate) first_wake_call_wake_tick: Option<u64>,
    pub(crate) total_wake_macro_call_ticks: u64,
    pub(crate) total_wake_macro_calls: u64,
    pub(crate) archive_count: usize,
    pub(crate) archive_recheck_failed: u64,
    pub(crate) archive_max_replay_mismatches: usize,
    pub(crate) min_promoted_b_bits: Option<f64>,
    pub(crate) sum_promoted_b_bits: f64,
    pub(crate) state_map_violations: u64,
    pub(crate) duplicated_support_violations: u64,
    pub(crate) qualifying_h7_discovery: bool,
    pub(crate) hist_eval: FrozenHistoricalEval,
    pub(crate) common_digest: String,
    pub(crate) common_horizons: [FrozenCommonHorizonEval; 3],
}

fn check_conservation_err(learner: &mut ArkheLearner, total_ticks: u64) -> f64 {
    let Some(audit) = learner.take_epistemic_audit() else {
        return 0.0;
    };
    let report: EpistemicConservationReport =
        verify_epistemic_mdl_conservation(&audit, learner, total_ticks);
    report
        .flux_mdl_err_bits_per_symbol
        .max(report.energy_flux_err_bits_per_symbol)
}

#[allow(clippy::too_many_arguments)]
fn build_arm_outcome(
    mut learner: ArkheLearner,
    env: &NoisyEnvironment<crate::env::TierGenerator>,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    task: &M4aTaskSpec,
    common_stream: &CommonEvalStream,
    w_obs: u64,
    split_code_tax: bool,
    sleep_lost_locks: usize,
    i6_ok: bool,
    i7_ok: bool,
    candidate_birth_wake_tick: Option<u64>,
    first_refutation_wake_tick: Option<u64>,
    first_proof_verified_wake_tick: Option<u64>,
    first_promotion_wake_tick: Option<u64>,
    first_wake_call_wake_tick: Option<u64>,
    total_wake_macro_calls: u64,
) -> ArmOutcome {
    let ledger = learner.compute_ledger();
    let sleep_tel = learner.sleep_telemetry();
    let consol = learner.consolidation_telemetry().clone();
    let cliff = CliffCountersSummary::from(&learner.telemetry());
    let event_run = EventRun::of(&learner, || spec_periods(spec));
    let guardrail_bound = cliff.guardrail_bound();
    let labels = label_learner_oracle(&learner, spec, oracle);
    let tp = usize::from(task.target_port);
    let target_correct_at_end = labels
        .oracle_correct_ports
        .get(tp)
        .copied()
        .unwrap_or(false);

    let mut archive_recheck_failed = 0u64;
    let mut archive_max_replay_mismatches = 0usize;
    let mut min_promoted_b_bits: Option<f64> = None;
    let mut sum_promoted_b_bits = 0.0f64;
    let mut state_map_violations = 0u64;
    let mut duplicated_support_violations = 0u64;

    let archive_count = learner.promotion_archives().len();
    for arch in learner.promotion_archives() {
        let rep = recheck_promotion_archive(arch, ProofBudget::default());
        archive_max_replay_mismatches =
            archive_max_replay_mismatches.max(rep.replay_output_mismatches);
        if !rep.passed {
            archive_recheck_failed += 1;
            for err in &rep.errors {
                if err.contains("live") || err.contains("register") || err.contains("state") {
                    state_map_violations += 1;
                }
                if err.contains("corroboration")
                    || err.contains("comparator")
                    || err.contains("shared")
                {
                    duplicated_support_violations += 1;
                }
            }
        }
        if !archive_state_map_counts_ok(arch) {
            state_map_violations += 1;
        }
        let b = arch.gate3_mdl_ledger.savings_b_bits;
        if b.is_finite() {
            min_promoted_b_bits = Some(min_promoted_b_bits.map_or(b, |p| p.min(b)));
            sum_promoted_b_bits += b;
        }
    }

    let hist_eval =
        evaluate_historical_frozen_window(&learner, env, task.target_port, w_obs, split_code_tax);
    let (common_digest, common_horizons) = evaluate_common_stream_all_horizons(
        &learner,
        common_stream,
        task.target_port,
        &COMMON_EVAL_HORIZONS,
    );

    let total_ticks = ledger.total_substrate_ticks();
    let raw_total = learner.raw_total_node_evals();
    let conservation_err = check_conservation_err(&mut learner, total_ticks);

    // Primary common evaluation window (`W_eval = 256` -> index 1).
    let atomic_mismatches_primary = common_horizons[1].atomic_vs_expanded_mismatches;
    // Qualifying H7 discovery: never count wake-only pruning or no-onset copies (`actual_sleep_segments >= 1`),
    // requires at least one committed macro (`promotions_committed >= 1`) with B > 0, clean archive recheck,
    // atomic/expanded parity, AND subsequent wake execution (`atomic_wake_steps_executed >= 1`).
    let qualifying_h7_discovery = consol.promotions_committed >= 1
        && sleep_tel.sleep_segments_executed >= 1
        && consol.atomic_wake_steps_executed >= 1
        && archive_recheck_failed == 0
        && archive_max_replay_mismatches == 0
        && atomic_mismatches_primary == 0
        && min_promoted_b_bits.is_some_and(|b| b > 0.0);

    ArmOutcome {
        ticks_total: total_ticks,
        historical_node_evals: ledger.total_node_evals(),
        live_step_node_evals: ledger.live_step_node_evals,
        candidate_replay_node_evals: ledger.candidate_replay_node_evals,
        sensitivity_node_evals: ledger.sensitivity_node_evals,
        consolidation_node_evals: consol.consolidation_node_evals,
        raw_total_node_evals: raw_total,
        consolidation: consol,
        facts_forgone: sleep_tel.facts_forgone,
        actual_sleep_segments: sleep_tel.sleep_segments_executed,
        skipped_sleep_slots: sleep_tel.sleep_segment_skipped_no_scoreable_comparator,
        conservation_err,
        cliff,
        event_run,
        guardrail_bound,
        target_correct_at_end,
        sleep_lost_locks,
        i6_ok,
        i7_ok,
        candidate_birth_wake_tick,
        first_sleep_onset_wake_tick: sleep_tel.first_onset_wake_tick,
        first_refutation_wake_tick,
        first_proof_verified_wake_tick,
        first_promotion_wake_tick,
        first_wake_call_wake_tick,
        total_wake_macro_call_ticks: learner.consolidation_telemetry().atomic_wake_steps_executed,
        total_wake_macro_calls,
        archive_count,
        archive_recheck_failed,
        archive_max_replay_mismatches,
        min_promoted_b_bits,
        sum_promoted_b_bits,
        state_map_violations,
        duplicated_support_violations,
        qualifying_h7_discovery,
        hist_eval,
        common_digest,
        common_horizons,
    }
}

pub(crate) fn archive_state_map_counts_ok(arch: &crate::structural::PromotionArchive) -> bool {
    let mut total_calls = 0usize;
    let mut new_macro_calls = 0usize;
    for node in &arch.promoted_palette_circuit.nodes {
        if let MacroNode::Call { macro_id } = node {
            total_calls += 1;
            if *macro_id == arch.palette_macro_id {
                new_macro_calls += 1;
            }
        }
    }
    arch.per_call_private_regs.len() == total_calls && new_macro_calls == arch.held_origins.len()
}

struct ForkSnapshot {
    learner: ArkheLearner,
    env: NoisyEnvironment<crate::env::TierGenerator>,
    skipped_before_onset: u64,
    wake_in_segment_at_onset: u64,
    elapsed_at_onset: u64,
    candidate_birth_wake_tick: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
fn run_wake_to_horizon_capturing_onset(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    common_stream: &CommonEvalStream,
    w_wake: u64,
    w_sleep: u64,
    w_obs: u64,
    split_code_tax: bool,
) -> (ArmOutcome, Option<ForkSnapshot>) {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::None,
        ..GrowthConfig::default()
    };
    let mut env = task
        .build_environment(SeedBank::new(seed))
        .expect("valid M4a task env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        task.width,
        channels,
        task.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
    )
    .expect("valid learner init");
    learner.enable_epistemic_audit();

    let mut budget = TickBudget::new(u64::MAX);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut wake_in_segment = 0u64;
    let mut skipped_before = 0u64;
    let mut candidate_birth_wake_tick: Option<u64> = None;
    let mut onset_fork: Option<ForkSnapshot> = None;

    while learner.compute_ledger().total_substrate_ticks() < task.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        if candidate_birth_wake_tick.is_none()
            && !learner.editable().economy().comparators().is_empty()
        {
            candidate_birth_wake_tick = Some(learner.compute_ledger().wake_substrate_ticks);
        }
        wake_in_segment += 1;

        let elapsed = learner.compute_ledger().total_substrate_ticks();
        let remaining = task.horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }
        if wake_in_segment >= w_wake {
            wake_in_segment = 0;
            let scoreable_sa = learner.editable().economy().comparators().iter().any(|c| {
                learner.comparator_is_scoreable_for_sleep(c, SleepSchedule::ConsistencyOnly)
            });
            if scoreable_sa && onset_fork.is_none() && w_sleep > 0 {
                onset_fork = Some(ForkSnapshot {
                    learner: learner.clone(),
                    env: env.clone(),
                    skipped_before_onset: skipped_before,
                    wake_in_segment_at_onset: 0,
                    elapsed_at_onset: elapsed,
                    candidate_birth_wake_tick,
                });
            } else if onset_fork.is_none() {
                skipped_before += 1;
            }
        }
    }

    let skipped_for_no_onset = if onset_fork.is_some() {
        0
    } else {
        skipped_before
    };
    let mut outcome = build_arm_outcome(
        learner,
        &env,
        spec,
        oracle,
        task,
        common_stream,
        w_obs,
        split_code_tax,
        0,
        true,
        true,
        candidate_birth_wake_tick,
        None,
        None,
        None,
        None,
        0,
    );
    if onset_fork.is_none() {
        // Wake-only Arm A did not enter sleep; keep Arm A skipped count = 0 while storing slot count
        // strictly for paired B/C zero-onset construction if needed.
        outcome.skipped_sleep_slots = skipped_for_no_onset;
    }
    (outcome, onset_fork)
}

#[allow(clippy::too_many_arguments)]
fn run_sleep_arm_from_fork(
    fork: &ForkSnapshot,
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    common_stream: &CommonEvalStream,
    w_wake: u64,
    w_sleep: u64,
    w_obs: u64,
    split_code_tax: bool,
    wake_total_node_evals: u64,
    consolidation_enabled: bool,
) -> (ArmOutcome, bool) {
    let mut learner = fork.learner.clone();
    let mut env = fork.env.clone();
    learner.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
    if consolidation_enabled {
        learner.enable_consolidation_for_fork(ExplorerConfig::default());
    }
    for _ in 0..fork.skipped_before_onset {
        learner.record_skipped_sleep_segment();
    }

    // I2 check right before first sleep segment: pre-onset learner state matches Arm A identically.
    let i2_ok = learner.editable().circuit() == fork.learner.editable().circuit()
        && learner.editable().state().registers() == fork.learner.editable().state().registers()
        && learner.compute_ledger() == fork.learner.compute_ledger()
        && learner.consolidation_telemetry().consolidation_node_evals == 0;

    learner.set_episode_node_eval_envelope(Some(wake_total_node_evals), Some(task.horizon));

    let channels = env.generator().channels();
    let mut budget = TickBudget::new(u64::MAX);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut wake_in_segment = fork.wake_in_segment_at_onset;

    let mut sleep_lost_locks = 0usize;
    let mut i6_ok = true;
    let mut i7_ok = true;
    let mut candidate_birth_wake_tick = fork.candidate_birth_wake_tick;
    let mut first_refutation_wake_tick: Option<u64> = None;
    let mut first_proof_verified_wake_tick: Option<u64> = None;
    let mut first_promotion_wake_tick: Option<u64> = None;
    let mut first_wake_call_wake_tick: Option<u64> = None;
    let mut total_wake_macro_calls = 0u64;

    let mut execute_segment = |learner: &mut ArkheLearner, seg_ticks: u64| {
        let pre_oracle = label_learner_oracle(learner, spec, oracle);
        let pre_scorers = learner.editable().economy().scorers().to_vec();
        let pre_wake_ticks = learner.compute_ledger().wake_substrate_ticks;
        let pre_cons = learner.consolidation_telemetry().clone();
        let pre_all_susp = !learner.editable().economy().comparators().is_empty()
            && learner.editable().economy().comparators().iter().all(|c| {
                !learner.comparator_is_scoreable_for_sleep(c, SleepSchedule::ConsistencyOnly)
            });

        let seg_report = learner.run_sleep_segment(seg_ticks);
        let post_oracle = label_learner_oracle(learner, spec, oracle);
        let post_scorers = learner.editable().economy().scorers();
        if post_scorers != pre_scorers.as_slice()
            || learner.compute_ledger().wake_substrate_ticks != pre_wake_ticks
        {
            i6_ok = false;
        }
        if pre_all_susp
            && (seg_report.sleep_comparator_flux.abs() > 1e-12
                || seg_report.comparator_agreement_ticks > 0
                || seg_report.comparator_disagreement_ticks > 0
                || learner.consolidation_telemetry().promotions_committed
                    > pre_cons.promotions_committed)
        {
            i7_ok = false;
        }
        for (&pre_ok, &post_ok) in pre_oracle
            .oracle_correct_ports
            .iter()
            .zip(post_oracle.oracle_correct_ports.iter())
        {
            if pre_ok && !post_ok {
                sleep_lost_locks += 1;
            }
        }

        let wake_tick_now = learner.compute_ledger().wake_substrate_ticks;
        let post_cons = learner.consolidation_telemetry();
        if candidate_birth_wake_tick.is_none() && post_cons.proposals_generated > 0 {
            candidate_birth_wake_tick = Some(wake_tick_now);
        }
        if first_refutation_wake_tick.is_none()
            && (seg_report.comparator_disagreement_ticks > 0
                || post_cons.explorer.proof_refuted_count > pre_cons.explorer.proof_refuted_count
                || post_cons.promotions_rejected_gate1_loopback
                    > pre_cons.promotions_rejected_gate1_loopback
                || post_cons.promotions_rejected_proof > pre_cons.promotions_rejected_proof)
        {
            first_refutation_wake_tick = Some(wake_tick_now);
        }
        if first_proof_verified_wake_tick.is_none()
            && post_cons.explorer.semantic_joins_verified
                > pre_cons.explorer.semantic_joins_verified
        {
            first_proof_verified_wake_tick = Some(wake_tick_now);
        }
        if first_promotion_wake_tick.is_none()
            && post_cons.promotions_committed > pre_cons.promotions_committed
        {
            first_promotion_wake_tick = Some(wake_tick_now);
        }
    };

    // Execute the onset sleep segment at the exact boundary where Arm A hit `onset_fork`.
    let rem_at_onset = task.horizon.saturating_sub(fork.elapsed_at_onset);
    if rem_at_onset > 0 {
        let seg_ticks = w_sleep.min(rem_at_onset);
        execute_segment(&mut learner, seg_ticks);
    }

    while learner.compute_ledger().total_substrate_ticks() < task.horizon {
        let calls_this_tick: u64 = learner.editable().active_palette().map_or(0, |pc| {
            pc.nodes
                .iter()
                .filter(|n| matches!(n, MacroNode::Call { .. }))
                .count() as u64
        });
        let _ = learner.predict(&mut budget);
        if calls_this_tick > 0 {
            total_wake_macro_calls = total_wake_macro_calls.saturating_add(calls_this_tick);
            if first_wake_call_wake_tick.is_none() {
                first_wake_call_wake_tick = Some(learner.compute_ledger().wake_substrate_ticks);
            }
        }
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        wake_in_segment += 1;

        let elapsed = learner.compute_ledger().total_substrate_ticks();
        let remaining = task.horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }
        if wake_in_segment >= w_wake {
            wake_in_segment = 0;
            if learner.has_scoreable_comparator_for_sleep() {
                let seg_ticks = w_sleep.min(remaining);
                execute_segment(&mut learner, seg_ticks);
            } else {
                learner.record_skipped_sleep_segment();
            }
        }
    }

    let outcome = build_arm_outcome(
        learner,
        &env,
        spec,
        oracle,
        task,
        common_stream,
        w_obs,
        split_code_tax,
        sleep_lost_locks,
        i6_ok,
        i7_ok,
        candidate_birth_wake_tick,
        first_refutation_wake_tick,
        first_proof_verified_wake_tick,
        first_promotion_wake_tick,
        first_wake_call_wake_tick,
        total_wake_macro_calls,
    );
    (outcome, i2_ok)
}

#[derive(Clone, Debug)]
pub(crate) struct PairedEpisodeOutcome {
    pub(crate) a: ArmOutcome,
    pub(crate) b: ArmOutcome,
    pub(crate) c: ArmOutcome,
    pub(crate) max_tick_diff: u64,
    pub(crate) raw_ratio_b: f64,
    pub(crate) raw_ratio_c: f64,
    pub(crate) hist_ratio_b: f64,
    pub(crate) hist_ratio_c: f64,
    pub(crate) raw_eval_diff_c: i64,
    pub(crate) i2_ok: bool,
    pub(crate) common_stream_digest_identical: bool,
}

pub(crate) fn run_paired_episode(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
) -> PairedEpisodeOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig::default();
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let split_code_tax = econ_cfg.split_code_tax;

    let max_common_horizon = *COMMON_EVAL_HORIZONS
        .last()
        .unwrap_or(&COMMON_EVAL_WINDOW_TICKS);
    let common_stream = build_common_eval_stream(task, seed, max_common_horizon);
    assert_ne!(common_stream.common_eval_seed, seed);

    let (mut arm_a, onset_fork_opt) = run_wake_to_horizon_capturing_onset(
        task,
        spec,
        oracle,
        seed,
        &common_stream,
        w_wake,
        w_sleep,
        w_obs,
        split_code_tax,
    );

    let wake_total = arm_a.raw_total_node_evals.max(1);
    let no_onset_skips = arm_a.skipped_sleep_slots;
    if onset_fork_opt.is_some() {
        arm_a.skipped_sleep_slots = 0;
    } else {
        // Wake-only Arm A did not attempt scheduled sleep slots; only B and C log skipped slots.
        arm_a.skipped_sleep_slots = 0;
    }

    let (arm_b, arm_c, i2_ok) = if let Some(ref fork) = onset_fork_opt {
        let (b, i2_b) = run_sleep_arm_from_fork(
            fork,
            task,
            spec,
            oracle,
            &common_stream,
            w_wake,
            w_sleep,
            w_obs,
            split_code_tax,
            arm_a.raw_total_node_evals,
            false,
        );
        let (c, i2_c) = run_sleep_arm_from_fork(
            fork,
            task,
            spec,
            oracle,
            &common_stream,
            w_wake,
            w_sleep,
            w_obs,
            split_code_tax,
            arm_a.raw_total_node_evals,
            true,
        );
        (b, c, i2_b && i2_c)
    } else {
        // Zero sleep onsets in A..horizon => B and C take exact same wake trajectory as A, zero promotions.
        let mut b = arm_a.clone();
        b.skipped_sleep_slots = no_onset_skips;
        let c = b.clone();
        (b, c, true)
    };

    let diff_ab = arm_a.ticks_total.abs_diff(arm_b.ticks_total);
    let diff_ac = arm_a.ticks_total.abs_diff(arm_c.ticks_total);
    let diff_horizon_a = arm_a.ticks_total.abs_diff(task.horizon);
    let max_tick_diff = diff_ab.max(diff_ac).max(diff_horizon_a);

    let raw_ratio_b = (arm_b.raw_total_node_evals as f64) / (wake_total as f64);
    let raw_ratio_c = (arm_c.raw_total_node_evals as f64) / (wake_total as f64);
    let hist_ratio_b = (arm_b.historical_node_evals as f64) / (wake_total as f64);
    let hist_ratio_c = (arm_c.historical_node_evals as f64) / (wake_total as f64);
    let raw_eval_diff_c = i64::try_from(arm_c.raw_total_node_evals)
        .unwrap_or(i64::MAX)
        .saturating_sub(i64::try_from(arm_a.raw_total_node_evals).unwrap_or(i64::MAX));

    let common_stream_digest_identical = arm_a.common_digest == common_stream.stream_digest
        && arm_b.common_digest == common_stream.stream_digest
        && arm_c.common_digest == common_stream.stream_digest;

    PairedEpisodeOutcome {
        a: arm_a,
        b: arm_b,
        c: arm_c,
        max_tick_diff,
        raw_ratio_b,
        raw_ratio_c,
        hist_ratio_b,
        hist_ratio_c,
        raw_eval_diff_c,
        i2_ok,
        common_stream_digest_identical,
    }
}

/// The per-task table of event-driven search over the paired episodes `verify-m4b` reports.
pub(crate) fn event_table(
    tasks: &[M4aTaskSpec],
    outcomes: &[Vec<PairedEpisodeOutcome>],
) -> EventTable {
    let mut table = EventTable::default();
    for (task, episodes) in tasks.iter().zip(outcomes) {
        let regime = format!("{:?}", task.regime);
        for ep in episodes {
            for (arm, run) in [("A", &ep.a), ("B", &ep.b), ("C", &ep.c)] {
                table.record("paired", arm, &task.id, &regime, &run.event_run);
            }
        }
    }
    table
}
