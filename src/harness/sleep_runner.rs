//! Paired wake/sleep episode and evaluation machinery used by the retained M4a verifier.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::{FiniteStateGenerator, FiniteStateSpec, NoisyEnvironment};
use crate::harness::event_table::{EventRun, EventTable, spec_periods};
use crate::harness::oracle::{
    CircuitOracleLabels, PortLanguageOracle, audit_sleep_segment_oracle, label_learner_oracle,
};
use crate::harness::tasks::{M4aRegime, M4aTaskFamily, M4aTaskKind, M4aTaskSpec, PlantedSpec};
use crate::metrics::circuit_code_bits_with_tax;
use crate::rng::SeedBank;
use crate::structural::{
    ArkheLearner, EconomyConfig, GrowthConfig, SleepSchedule, SleepSegmentReport, SleepTelemetry,
    derived_wake_sleep_windows, observation_horizon, verify_epistemic_mdl_conservation,
};
use crate::substrate::{Circuit, NodeId};
use crate::verify_m4a::planted::{inject_pl1_short_cycle_alt, inject_pl2_rare_context_alt};

const MAX_PL_SETTLE_TICKS: u64 = 2_000;
const PL_SETTLE_BUDGET: u64 = 200_000;
#[cfg(test)]
const CONSERVATION_TOL: f64 = 1e-11;
const DREAM_LANE_COUNT: u32 = 8;
const DREAM_LANE_MAX_STEPS: usize = 4_096;
const SENSITIVITY_SLEEP_WINDOWS: [u64; 3] = [64, 128, 256];

/// Guards M4a exploration against registered holdout and confirmation seed ranges.
///
/// # Errors
///
/// Returns a descriptive refusal string for a guarded overlap.
pub fn check_explore_m4a_seed_range_holdout(seed_offset: u64, seeds: usize) -> Result<(), String> {
    let span = u64::try_from(seeds.max(1)).unwrap_or(u64::MAX);
    crate::stats::check_milestone_seed_range("explore-m4a", seed_offset, span, false)
}

#[derive(Clone, Debug)]
pub(crate) struct FrozenEvalMetrics {
    pub(crate) eval_kt_all_ch: f64,
    pub(crate) eval_kt_target: f64,
    pub(crate) eval_l_epistemic_bits: f64,
}

#[derive(Clone, Debug)]
// Checkpoint payloads are compared by the trajectory-sharing regression test.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct CheckpointSnapshot {
    pub(crate) cumulative_net_flux: f64,
    pub(crate) frozen: FrozenEvalMetrics,
}

#[derive(Clone, Debug)]
pub(crate) struct DreamProbeCounts {
    pub(crate) alt_cones_probed: usize,
    pub(crate) alt_single_live_spurious: usize,
    pub(crate) alt_perturbed_8lanes_spurious: usize,
    pub(crate) alt_perturbed_only_reveals: usize,
    pub(crate) primary_cones_probed: usize,
    pub(crate) primary_single_live_spurious: usize,
    pub(crate) primary_perturbed_8lanes_spurious: usize,
    pub(crate) primary_perturbed_only_reveals: usize,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct ArmRunOutcome {
    pub(crate) pl_settled: bool,
    pub(crate) episode_ticks: u64,
    pub(crate) env_steps: u64,
    pub(crate) facts_forgone: u64,
    pub(crate) wake_preds_prefix: Vec<Vec<u64>>,
    pub(crate) wake_obs_prefix: Vec<Vec<u64>>,
    pub(crate) final_circuit_code_bits: f64,
    pub(crate) final_node_count: usize,
    pub(crate) cumulative_net_flux: f64,
    pub(crate) cumulative_delta_l_epistemic_bits: f64,
    pub(crate) cumulative_delta_l_epistemic_per_tick: f64,
    pub(crate) frozen: FrozenEvalMetrics,
    pub(crate) final_port_oracle_correct: bool,
    pub(crate) final_active_comparators: usize,
    pub(crate) epistemic_mdl_err: f64,
    pub(crate) episode_total_node_evals: u64,
    pub(crate) episode_live_step_node_evals: u64,
    pub(crate) episode_candidate_replay_node_evals: u64,
    pub(crate) episode_sensitivity_node_evals: u64,
    pub(crate) cliff: CliffCountersSummary,
    pub(crate) event_run: EventRun,
    pub(crate) sleep_telemetry: SleepTelemetry,
    pub(crate) first_onset_wake_tick: Option<u64>,
    pub(crate) onset_has_incorrect_comp: bool,
    pub(crate) onset_wrong_primary: bool,
    pub(crate) onset_wrong_alt: bool,
    pub(crate) any_segment_has_incorrect_comp: bool,
    pub(crate) recoverable_bits_at_onset: f64,
    pub(crate) recoverable_bits_at_end: f64,
    pub(crate) wrongful_excisions: usize,
    pub(crate) oracle_correct_port_locks_lost: usize,
    pub(crate) i6_ok: bool,
    pub(crate) i7_ok: bool,
    pub(crate) pl_excised: bool,
    pub(crate) pl_spurious_extinguished: bool,
    pub(crate) pl_spurious_survival_segments: u64,
    pub(crate) pl_segments_to_excise: Option<u64>,
    pub(crate) pl_refutation_wake_ticks: Option<u64>,
    pub(crate) pl_refutation_substrate_ticks: Option<u64>,
    pub(crate) spontaneous_incorrect_born: usize,
    pub(crate) spontaneous_incorrect_refuted: usize,
    pub(crate) spontaneous_refutation_latencies: Vec<u64>,
    pub(crate) checkpoints_by_wake_step: BTreeMap<u64, CheckpointSnapshot>,
    pub(crate) dream_probe: Option<DreamProbeCounts>,
}

pub(crate) fn family_name(family: M4aTaskFamily) -> &'static str {
    match family {
        M4aTaskFamily::Sp => "SP",
        M4aTaskFamily::Pl => "PL",
        M4aTaskFamily::Ct => "CT",
    }
}

pub(crate) fn regime_name(regime: M4aRegime) -> &'static str {
    match regime {
        M4aRegime::Clean => "clean",
        M4aRegime::Noisy => "noisy",
    }
}

pub(crate) fn kind_name(kind: M4aTaskKind) -> &'static str {
    match kind {
        M4aTaskKind::SpMultiViewPeriodic => "SpMultiViewPeriodic",
        M4aTaskKind::SpMultiViewLfsr => "SpMultiViewLfsr",
        M4aTaskKind::SpPeriod6LagRedundancy => "SpPeriod6LagRedundancy",
        M4aTaskKind::SpChannelFault => "SpChannelFault",
        M4aTaskKind::Pl1ShortCycle => "Pl1ShortCycle",
        M4aTaskKind::Pl2RareContext => "Pl2RareContext",
        M4aTaskKind::Ct1ExogenousLfsr => "Ct1ExogenousLfsr",
        M4aTaskKind::Ct2RareEventCorrect => "Ct2RareEventCorrect",
        M4aTaskKind::Ct3NoComparator => "Ct3NoComparator",
    }
}

#[path = "sleep_runner_probes.rs"]
mod probes;
pub use probes::compute_recoverable_comparator_bits;
use probes::{
    evaluate_frozen_window, evaluate_frozen_window_state, planted_spurious_cycle_present,
    planted_spurious_still_present, run_perturbed_dream_probe,
    scoreable_comparator_incorrect_flags, settle_pl_prefix, snapshot_port_and_comp_scorers,
};

#[derive(Clone)]
struct PreOnsetForkState {
    learner: ArkheLearner,
    env: NoisyEnvironment<crate::env::TierGenerator>,
    budget: TickBudget,
    start_ledger: crate::structural::ComputeLedger,
    start_ticks: u64,
    env_steps: u64,
    skipped_sleep_segments: u64,
    cached_epoch: u64,
    cached_labels: Option<CircuitOracleLabels>,
    pl_excised: bool,
    pl_spurious_extinguished: bool,
    pl_refutation_wake_ticks: Option<u64>,
    pl_refutation_substrate_ticks: Option<u64>,
    tracked_incorrect: BTreeMap<NodeId, u64>,
    spontaneous_incorrect_born: usize,
    spontaneous_incorrect_refuted: usize,
    spontaneous_refutation_latencies: Vec<u64>,
    wake_preds_prefix: Vec<Vec<u64>>,
    wake_obs_prefix: Vec<Vec<u64>>,
}

struct WakeStepState {
    cumulative_net_flux: f64,
    prev_observed_frame: Vec<u64>,
    registers: Vec<u64>,
    structure_epoch: u64,
}

struct WakeTrajectoryRecord {
    base_env: NoisyEnvironment<crate::env::TierGenerator>,
    circuits_by_epoch: BTreeMap<u64, Arc<Circuit>>,
    states_by_step: Vec<WakeStepState>,
    sa_fork: Option<PreOnsetForkState>,
    sb_fork: Option<PreOnsetForkState>,
    sa_skipped: u64,
    sb_skipped: u64,
}

impl WakeTrajectoryRecord {
    fn resolve_checkpoints(
        &self,
        checkpoint_steps: &[u64],
        econ_cfg: EconomyConfig,
        target_port: u16,
        w_obs: u64,
    ) -> BTreeMap<u64, CheckpointSnapshot> {
        let limit = self.states_by_step.len() as u64;
        let mut sorted: Vec<u64> = checkpoint_steps
            .iter()
            .copied()
            .filter(|&s| s > 0 && s < limit)
            .collect();
        sorted.sort_unstable();
        sorted.dedup();
        let mut out = BTreeMap::new();
        if sorted.is_empty() {
            return out;
        }
        let mut eval_env = self.base_env.clone();
        let ch_usize = usize::from(eval_env.generator().channels());
        let mut clean = vec![0u64; ch_usize];
        let mut obs = vec![0u64; ch_usize];
        let mut cur_step = 0u64;
        for step in sorted {
            while cur_step < step {
                eval_env.step_frame(&mut clean, &mut obs);
                cur_step += 1;
            }
            let st = &self.states_by_step[(step - 1) as usize];
            if let Some(circ) = self.circuits_by_epoch.get(&st.structure_epoch)
                && let Ok(compiled) = circ.compile()
            {
                let frozen = evaluate_frozen_window_state(
                    circ,
                    &compiled,
                    &st.registers,
                    &st.prev_observed_frame,
                    &eval_env,
                    target_port,
                    w_obs,
                    econ_cfg.split_code_tax,
                );
                out.insert(
                    step,
                    CheckpointSnapshot {
                        cumulative_net_flux: st.cumulative_net_flux,
                        frozen,
                    },
                );
            }
        }
        out
    }
}

fn learner_has_scoreable_for_schedule(learner: &ArkheLearner, schedule: SleepSchedule) -> bool {
    schedule != SleepSchedule::None
        && learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .any(|comp| learner.comparator_is_scoreable_for_sleep(comp, schedule))
}

#[allow(clippy::too_many_arguments)]
fn run_arm_episode(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    schedule: SleepSchedule,
    sleep_window_override: Option<u64>,
    checkpoint_wake_steps: &[u64],
    record_wake_prefix_len: Option<usize>,
    run_dream_probe: bool,
    wake_node_eval_cap: Option<u64>,
) -> ArmRunOutcome {
    run_arm_episode_core(
        task,
        spec,
        oracle,
        seed,
        schedule,
        sleep_window_override,
        checkpoint_wake_steps,
        record_wake_prefix_len,
        run_dream_probe,
        wake_node_eval_cap,
        None,
        false,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
fn run_arm_episode_core(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    schedule: SleepSchedule,
    sleep_window_override: Option<u64>,
    checkpoint_wake_steps: &[u64],
    record_wake_prefix_len: Option<usize>,
    run_dream_probe: bool,
    wake_node_eval_cap: Option<u64>,
    resume_fork: Option<PreOnsetForkState>,
    capture_wake_trajectory: bool,
) -> (ArmRunOutcome, Option<WakeTrajectoryRecord>) {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: schedule,
        sleep_window_override,
        ..GrowthConfig::default()
    };
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);

    let (
        pl_settled,
        mut learner,
        mut env,
        mut budget,
        start_ledger,
        start_ticks,
        mut env_steps,
        mut wake_in_segment,
        mut cached_epoch,
        mut cached_labels,
        mut pl_excised,
        mut pl_spurious_extinguished,
        mut pl_refutation_wake_ticks,
        mut pl_refutation_substrate_ticks,
        mut tracked_incorrect,
        mut spontaneous_incorrect_born,
        mut spontaneous_incorrect_refuted,
        mut spontaneous_refutation_latencies,
        mut wake_preds_prefix,
        mut wake_obs_prefix,
        mut enter_sleep_immediately,
    ) = if let Some(mut fork) = resume_fork {
        fork.learner.set_sleep_schedule_for_fork(schedule);
        fork.learner
            .add_skipped_sleep_segments(fork.skipped_sleep_segments);
        (
            true,
            fork.learner,
            fork.env,
            fork.budget,
            fork.start_ledger,
            fork.start_ticks,
            fork.env_steps,
            0u64,
            fork.cached_epoch,
            fork.cached_labels,
            fork.pl_excised,
            fork.pl_spurious_extinguished,
            fork.pl_refutation_wake_ticks,
            fork.pl_refutation_substrate_ticks,
            fork.tracked_incorrect,
            fork.spontaneous_incorrect_born,
            fork.spontaneous_incorrect_refuted,
            fork.spontaneous_refutation_latencies,
            fork.wake_preds_prefix,
            fork.wake_obs_prefix,
            true,
        )
    } else {
        let sb = SeedBank::new(seed);
        let mut env = task.build_environment(sb).expect("valid M4a environment");
        let channels = env.generator().channels();
        let mut learner = ArkheLearner::new_with_config(
            task.width,
            channels,
            task.wire_delay,
            econ_cfg,
            growth_cfg,
            sb,
        )
        .expect("valid ArkheLearner");

        let mut pl_settled = true;
        if let Some(planted) = &task.planted {
            let mut settle_budget =
                TickBudget::new(crate::harness::study::scaled_tick_total(PL_SETTLE_BUDGET));
            pl_settled = settle_pl_prefix(
                task,
                &mut learner,
                &mut env,
                &mut settle_budget,
                spec,
                oracle,
            );
            if pl_settled {
                learner.enable_epistemic_audit();
                let phase_tick = learner.tick();
                match planted {
                    PlantedSpec::Pl1 { short_motif } => {
                        inject_pl1_short_cycle_alt(
                            &mut learner,
                            task.target_port,
                            short_motif,
                            phase_tick,
                            crate::structural::learner::InjectionMode::Established,
                        )
                        .expect("PL1 injection after clean settlement");
                    }
                    PlantedSpec::Pl2 { clauses } => {
                        inject_pl2_rare_context_alt(
                            &mut learner,
                            task.target_port,
                            clauses,
                            crate::structural::learner::InjectionMode::Established,
                        )
                        .expect("PL2 injection after clean settlement");
                    }
                }
            }
        } else {
            learner.enable_epistemic_audit();
        }

        if task.planted.is_some() && !pl_settled {
            let tel = learner.telemetry();
            let ledger = learner.compute_ledger();
            let frozen = evaluate_frozen_window(
                &learner,
                &env,
                task.target_port,
                w_obs,
                econ_cfg.split_code_tax,
            );
            return (
                ArmRunOutcome {
                    pl_settled: false,
                    episode_ticks: 0,
                    env_steps: 0,
                    facts_forgone: 0,
                    wake_preds_prefix: Vec::new(),
                    wake_obs_prefix: Vec::new(),
                    final_circuit_code_bits: circuit_code_bits_with_tax(
                        learner.editable().circuit(),
                        0,
                        econ_cfg.split_code_tax,
                    ),
                    final_node_count: tel.final_node_count,
                    cumulative_net_flux: tel.cumulative_net_flux,
                    cumulative_delta_l_epistemic_bits: tel.null_calibrated_mdl_delta_bits,
                    cumulative_delta_l_epistemic_per_tick: 0.0,
                    frozen,
                    final_port_oracle_correct: false,
                    final_active_comparators: tel.active_comparator_count,
                    epistemic_mdl_err: 0.0,
                    episode_total_node_evals: ledger.total_node_evals(),
                    episode_live_step_node_evals: ledger.live_step_node_evals,
                    episode_candidate_replay_node_evals: ledger.candidate_replay_node_evals,
                    episode_sensitivity_node_evals: ledger.sensitivity_node_evals,
                    cliff: CliffCountersSummary::from(&tel),
                    event_run: EventRun::of(&learner, || spec_periods(spec)),
                    sleep_telemetry: learner.sleep_telemetry(),
                    first_onset_wake_tick: None,
                    onset_has_incorrect_comp: false,
                    onset_wrong_primary: false,
                    onset_wrong_alt: false,
                    any_segment_has_incorrect_comp: false,
                    recoverable_bits_at_onset: 0.0,
                    recoverable_bits_at_end: 0.0,
                    wrongful_excisions: 0,
                    oracle_correct_port_locks_lost: 0,
                    i6_ok: true,
                    i7_ok: true,
                    pl_excised: false,
                    pl_spurious_extinguished: false,
                    pl_spurious_survival_segments: 0,
                    pl_segments_to_excise: None,
                    pl_refutation_wake_ticks: None,
                    pl_refutation_substrate_ticks: None,
                    spontaneous_incorrect_born: 0,
                    spontaneous_incorrect_refuted: 0,
                    spontaneous_refutation_latencies: Vec::new(),
                    checkpoints_by_wake_step: BTreeMap::new(),
                    dream_probe: None,
                },
                None,
            );
        }

        let total_budget =
            crate::harness::study::scaled_tick_total(task.horizon.saturating_mul(100));
        let budget = TickBudget::new(total_budget);
        let start_ledger = learner.compute_ledger();
        let start_ticks = start_ledger.total_substrate_ticks();
        let mut cached_epoch = u64::MAX;
        let mut cached_labels = None;
        if task.planted.is_some() {
            let lbl = label_learner_oracle(&learner, spec, oracle);
            cached_epoch = learner.editable().structure_epoch();
            cached_labels = Some(lbl);
        }
        (
            pl_settled,
            learner,
            env,
            budget,
            start_ledger,
            start_ticks,
            0u64,
            0u64,
            cached_epoch,
            cached_labels,
            false,
            false,
            None,
            None,
            BTreeMap::new(),
            0usize,
            0usize,
            Vec::new(),
            Vec::with_capacity(record_wake_prefix_len.unwrap_or(0)),
            Vec::with_capacity(record_wake_prefix_len.unwrap_or(0)),
            false,
        )
    };

    let ch_usize = usize::from(env.generator().channels());
    let mut clean = vec![0u64; ch_usize];
    let mut obs = vec![0u64; ch_usize];

    let checkpoint_set: BTreeSet<u64> = checkpoint_wake_steps
        .iter()
        .copied()
        .filter(|&step| step > 0 && step < task.horizon)
        .collect();
    let mut checkpoints_by_wake_step = BTreeMap::new();

    let mut onset_captured = false;
    let mut first_onset_wake_tick = None;
    let mut onset_has_incorrect_comp = false;
    let mut onset_wrong_primary = false;
    let mut onset_wrong_alt = false;
    let mut any_segment_has_incorrect_comp = false;
    let mut recoverable_bits_at_onset = 0.0f64;
    let mut wrongful_excisions = 0usize;
    let mut oracle_correct_port_locks_lost = 0usize;
    let mut i6_ok = true;
    let mut i7_ok = true;
    let mut dream_probe: Option<DreamProbeCounts> = None;
    let mut pl_spurious_survival_segments = 0u64;
    let mut pl_segments_to_excise: Option<u64> = None;
    let mut executed_segments = 0u64;
    let mut wake_envelope_armed = false;

    let mut traj = if capture_wake_trajectory && schedule == SleepSchedule::None {
        let mut circuits_by_epoch = BTreeMap::new();
        circuits_by_epoch.insert(
            learner.editable().structure_epoch(),
            Arc::new(learner.editable().circuit().clone()),
        );
        Some(WakeTrajectoryRecord {
            base_env: env.clone(),
            circuits_by_epoch,
            states_by_step: Vec::with_capacity(task.horizon as usize),
            sa_fork: None,
            sb_fork: None,
            sa_skipped: 0,
            sb_skipped: 0,
        })
    } else {
        None
    };

    let get_or_refresh_labels = |learner: &ArkheLearner,
                                 cached_epoch: &mut u64,
                                 cached_labels: &mut Option<CircuitOracleLabels>,
                                 force: bool|
     -> CircuitOracleLabels {
        let cur_epoch = learner.editable().structure_epoch();
        if force || *cached_epoch != cur_epoch || cached_labels.is_none() {
            let lbl = label_learner_oracle(learner, spec, oracle);
            *cached_epoch = cur_epoch;
            *cached_labels = Some(lbl.clone());
            lbl
        } else {
            cached_labels
                .as_ref()
                .expect("cached labels present")
                .clone()
        }
    };

    loop {
        if !enter_sleep_immediately {
            let elapsed_before = learner
                .compute_ledger()
                .total_substrate_ticks()
                .saturating_sub(start_ticks);
            if elapsed_before >= task.horizon {
                break;
            }
            let pre_wake_epoch = learner.editable().structure_epoch();
            let pred = learner.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.observe(&obs, &mut budget);

            if record_wake_prefix_len.is_some_and(|cap| wake_preds_prefix.len() < cap) {
                wake_preds_prefix.push(pred);
                wake_obs_prefix.push(obs.clone());
            }
            env_steps += 1;
            wake_in_segment += 1;

            let post_wake_epoch = learner.editable().structure_epoch();
            if post_wake_epoch != pre_wake_epoch {
                let had_tracked = !tracked_incorrect.is_empty();
                let has_comps = learner.active_comparator_count() > 0;
                if has_comps || had_tracked || task.planted.is_some() {
                    let lbl = get_or_refresh_labels(
                        &learner,
                        &mut cached_epoch,
                        &mut cached_labels,
                        true,
                    );
                    let elapsed_now = learner
                        .compute_ledger()
                        .total_substrate_ticks()
                        .saturating_sub(start_ticks);
                    if task.planted.is_some()
                        && !pl_excised
                        && !planted_spurious_still_present(&lbl, task.target_port)
                    {
                        pl_excised = true;
                        pl_refutation_wake_ticks = Some(env_steps);
                        pl_refutation_substrate_ticks = Some(elapsed_now);
                        if !planted_spurious_cycle_present(&lbl, task.target_port) {
                            pl_spurious_extinguished = true;
                        }
                    }
                    if task.planted.is_none() {
                        let mut still_incorrect = BTreeSet::new();
                        for c_lbl in &lbl.comparators {
                            if !c_lbl.primary_oracle_correct || !c_lbl.alt_oracle_correct {
                                still_incorrect.insert(c_lbl.sub_node);
                                if let std::collections::btree_map::Entry::Vacant(e) =
                                    tracked_incorrect.entry(c_lbl.sub_node)
                                {
                                    e.insert(elapsed_now);
                                    spontaneous_incorrect_born += 1;
                                }
                            }
                        }
                        let gone: Vec<NodeId> = tracked_incorrect
                            .keys()
                            .filter(|id| !still_incorrect.contains(id))
                            .copied()
                            .collect();
                        for id in gone {
                            if let Some(born_at) = tracked_incorrect.remove(&id) {
                                spontaneous_incorrect_refuted += 1;
                                spontaneous_refutation_latencies
                                    .push(elapsed_now.saturating_sub(born_at));
                            }
                        }
                    }
                }
            }

            if let Some(ref mut tr) = traj {
                tr.circuits_by_epoch
                    .entry(post_wake_epoch)
                    .or_insert_with(|| Arc::new(learner.editable().circuit().clone()));
                tr.states_by_step.push(WakeStepState {
                    cumulative_net_flux: learner.cumulative_net_flux(),
                    prev_observed_frame: learner.prev_observed_frame().to_vec(),
                    registers: learner.editable().state().registers().to_vec(),
                    structure_epoch: post_wake_epoch,
                });
            }

            if checkpoint_set.contains(&env_steps) {
                let tel_cp = learner.telemetry();
                let frozen_cp = evaluate_frozen_window(
                    &learner,
                    &env,
                    task.target_port,
                    w_obs,
                    econ_cfg.split_code_tax,
                );
                checkpoints_by_wake_step.insert(
                    env_steps,
                    CheckpointSnapshot {
                        cumulative_net_flux: tel_cp.cumulative_net_flux,
                        frozen: frozen_cp,
                    },
                );
            }
        }
        let resumed_this_tick = enter_sleep_immediately;
        enter_sleep_immediately = false;

        let elapsed = learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks);
        let remaining = task.horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }

        if resumed_this_tick || wake_in_segment >= w_wake {
            wake_in_segment = 0;
            if schedule == SleepSchedule::None {
                if let Some(ref mut tr) = traj {
                    let build_fork = |skipped: u64| PreOnsetForkState {
                        learner: learner.clone(),
                        env: env.clone(),
                        budget,
                        start_ledger,
                        start_ticks,
                        env_steps,
                        skipped_sleep_segments: skipped,
                        cached_epoch,
                        cached_labels: cached_labels.clone(),
                        pl_excised,
                        pl_spurious_extinguished,
                        pl_refutation_wake_ticks,
                        pl_refutation_substrate_ticks,
                        tracked_incorrect: tracked_incorrect.clone(),
                        spontaneous_incorrect_born,
                        spontaneous_incorrect_refuted,
                        spontaneous_refutation_latencies: spontaneous_refutation_latencies.clone(),
                        wake_preds_prefix: wake_preds_prefix.clone(),
                        wake_obs_prefix: wake_obs_prefix.clone(),
                    };
                    if tr.sa_fork.is_none() {
                        if learner_has_scoreable_for_schedule(
                            &learner,
                            SleepSchedule::ConsistencyOnly,
                        ) {
                            tr.sa_fork = Some(build_fork(tr.sa_skipped));
                        } else {
                            tr.sa_skipped += 1;
                        }
                    }
                    if tr.sb_fork.is_none() {
                        if learner_has_scoreable_for_schedule(
                            &learner,
                            SleepSchedule::ConsistencyReplay,
                        ) {
                            tr.sb_fork = Some(build_fork(tr.sb_skipped));
                        } else {
                            tr.sb_skipped += 1;
                        }
                    }
                }
            } else if learner.has_scoreable_comparator_for_sleep() {
                if !wake_envelope_armed {
                    wake_envelope_armed = true;
                    if let Some(cap) = wake_node_eval_cap {
                        learner.set_episode_node_eval_envelope(
                            Some(start_ledger.total_node_evals().saturating_add(cap)),
                            Some(start_ticks.saturating_add(task.horizon)),
                        );
                    }
                }
                let seg_ticks = w_sleep.min(remaining);
                let pre_labels = get_or_refresh_labels(
                    &learner,
                    &mut cached_epoch,
                    &mut cached_labels,
                    task.planted.is_some(),
                );
                let (has_inc, wrong_pri, wrong_alt) =
                    scoreable_comparator_incorrect_flags(&learner, &pre_labels, schedule);
                if has_inc {
                    any_segment_has_incorrect_comp = true;
                }
                if !onset_captured {
                    onset_captured = true;
                    first_onset_wake_tick = Some(env_steps);
                    onset_has_incorrect_comp = has_inc;
                    onset_wrong_primary = wrong_pri;
                    onset_wrong_alt = wrong_alt;
                    recoverable_bits_at_onset = compute_recoverable_comparator_bits(
                        learner.editable().circuit(),
                        learner.editable().economy().comparators(),
                        &pre_labels,
                        econ_cfg.split_code_tax,
                    );
                }

                if run_dream_probe && dream_probe.is_none() {
                    dream_probe = Some(run_perturbed_dream_probe(
                        &learner,
                        oracle,
                        task.target_port,
                        seed,
                        executed_segments as u32,
                    ));
                }

                let (pre_port_scorers, pre_comp_scorers) = snapshot_port_and_comp_scorers(&learner);
                let pre_comp_flux = learner.cumulative_comparator_flux();
                let pre_comps_len = learner.active_comparator_count();
                let all_suspended = learner
                    .editable()
                    .economy()
                    .comparators()
                    .iter()
                    .all(|comp| {
                        let tp = usize::from(comp.target_port);
                        if !learner.channel_is_grounded(tp) {
                            return true;
                        }
                        let mask = comp.primary_channel_mask | comp.alt_channel_mask;
                        (0..64u32).any(|b| {
                            (mask & (1u64 << b)) != 0 && !learner.channel_is_grounded(b as usize)
                        })
                    });

                let seg_report: SleepSegmentReport = learner.run_sleep_segment(seg_ticks);
                executed_segments += 1;

                let (post_port_scorers, _) = snapshot_port_and_comp_scorers(&learner);
                let null_frozen = post_port_scorers
                    .iter()
                    .zip(pre_port_scorers.iter())
                    .all(|(post, pre)| post.3 == pre.3);
                let scorers_unmutated = if seg_report.sleep_excisions == 0 {
                    post_port_scorers == pre_port_scorers
                } else {
                    post_port_scorers.iter().enumerate().all(|(p, post)| {
                        *post == pre_port_scorers[p]
                            || pre_comp_scorers
                                .iter()
                                .any(|(tp, cs)| usize::from(*tp) == p && cs == post)
                    })
                };
                if !null_frozen || !scorers_unmutated {
                    i6_ok = false;
                }
                if pre_comps_len > 0
                    && all_suspended
                    && ((learner.cumulative_comparator_flux() - pre_comp_flux).abs() > 1e-12
                        || seg_report.sleep_excisions > 0)
                {
                    i7_ok = false;
                }

                if seg_report.sleep_excisions > 0 || task.planted.is_some() {
                    let post_labels = get_or_refresh_labels(
                        &learner,
                        &mut cached_epoch,
                        &mut cached_labels,
                        true,
                    );
                    let audit = audit_sleep_segment_oracle(
                        &pre_labels,
                        &post_labels,
                        &seg_report.composed_old_to_new,
                    );
                    wrongful_excisions += audit.wrongful_excisions;
                    oracle_correct_port_locks_lost += audit.oracle_correct_port_locks_lost;

                    let elapsed_after = learner
                        .compute_ledger()
                        .total_substrate_ticks()
                        .saturating_sub(start_ticks);

                    if task.planted.is_some() {
                        let still_spurious =
                            planted_spurious_still_present(&post_labels, task.target_port);
                        if still_spurious {
                            pl_spurious_survival_segments += 1;
                        } else if !pl_excised {
                            pl_excised = true;
                            pl_segments_to_excise = Some(executed_segments);
                            pl_refutation_wake_ticks = Some(env_steps);
                            pl_refutation_substrate_ticks = Some(elapsed_after);
                        }
                        if !planted_spurious_cycle_present(&post_labels, task.target_port) {
                            pl_spurious_extinguished = true;
                        }
                    }

                    if task.planted.is_none() {
                        let mut still_incorrect = BTreeSet::new();
                        for c_lbl in &post_labels.comparators {
                            if !c_lbl.primary_oracle_correct || !c_lbl.alt_oracle_correct {
                                still_incorrect.insert(c_lbl.sub_node);
                            }
                        }
                        let gone: Vec<NodeId> = tracked_incorrect
                            .keys()
                            .filter(|id| !still_incorrect.contains(id))
                            .copied()
                            .collect();
                        for id in gone {
                            if let Some(born_at) = tracked_incorrect.remove(&id) {
                                spontaneous_incorrect_refuted += 1;
                                spontaneous_refutation_latencies
                                    .push(elapsed_after.saturating_sub(born_at));
                            }
                        }
                    }
                } else if task.planted.is_none() {
                    // No sleep edits => topology and oracle labels unchanged (`0` wrongful excisions).
                    cached_epoch = learner.editable().structure_epoch();
                }
            } else {
                learner.record_skipped_sleep_segment();
            }
        }
    }

    let end_ledger = learner.compute_ledger();
    let episode_ticks = end_ledger
        .total_substrate_ticks()
        .saturating_sub(start_ticks);
    let trace = learner
        .take_epistemic_audit()
        .expect("epistemic audit enabled");
    let cons = verify_epistemic_mdl_conservation(&trace, &learner, episode_ticks);
    let epistemic_mdl_err = cons
        .flux_mdl_err_bits_per_symbol
        .max(cons.energy_flux_err_bits_per_symbol);

    let end_labels = get_or_refresh_labels(
        &learner,
        &mut cached_epoch,
        &mut cached_labels,
        task.planted.is_some(),
    );
    let recoverable_bits_at_end = compute_recoverable_comparator_bits(
        learner.editable().circuit(),
        learner.editable().economy().comparators(),
        &end_labels,
        econ_cfg.split_code_tax,
    );
    if task.planted.is_some() {
        if !planted_spurious_still_present(&end_labels, task.target_port) {
            pl_excised = true;
        }
        if !planted_spurious_cycle_present(&end_labels, task.target_port) {
            pl_spurious_extinguished = true;
        }
    }
    let frozen = evaluate_frozen_window(
        &learner,
        &env,
        task.target_port,
        w_obs,
        econ_cfg.split_code_tax,
    );

    let tel = learner.telemetry();
    let sleep_telemetry = learner.sleep_telemetry();
    let facts_forgone = episode_ticks.saturating_sub(env_steps);
    let final_circuit_code_bits =
        circuit_code_bits_with_tax(learner.editable().circuit(), 0, econ_cfg.split_code_tax);

    let outcome = ArmRunOutcome {
        pl_settled,
        episode_ticks,
        env_steps,
        facts_forgone,
        wake_preds_prefix,
        wake_obs_prefix,
        final_circuit_code_bits,
        final_node_count: tel.final_node_count,
        cumulative_net_flux: tel.cumulative_net_flux,
        cumulative_delta_l_epistemic_bits: tel.null_calibrated_mdl_delta_bits,
        cumulative_delta_l_epistemic_per_tick: tel.null_calibrated_mdl_delta_bits
            / (episode_ticks.max(1) as f64),
        frozen,
        final_port_oracle_correct: end_labels
            .oracle_correct_ports
            .get(usize::from(task.target_port))
            .copied()
            .unwrap_or(false),
        final_active_comparators: tel.active_comparator_count,
        epistemic_mdl_err,
        episode_total_node_evals: end_ledger
            .total_node_evals()
            .saturating_sub(start_ledger.total_node_evals()),
        episode_live_step_node_evals: end_ledger
            .live_step_node_evals
            .saturating_sub(start_ledger.live_step_node_evals),
        episode_candidate_replay_node_evals: end_ledger
            .candidate_replay_node_evals
            .saturating_sub(start_ledger.candidate_replay_node_evals),
        episode_sensitivity_node_evals: end_ledger
            .sensitivity_node_evals
            .saturating_sub(start_ledger.sensitivity_node_evals),
        cliff: CliffCountersSummary::from(&tel),
        event_run: EventRun::of(&learner, || spec_periods(spec)),
        sleep_telemetry,
        first_onset_wake_tick,
        onset_has_incorrect_comp,
        onset_wrong_primary,
        onset_wrong_alt,
        any_segment_has_incorrect_comp,
        recoverable_bits_at_onset,
        recoverable_bits_at_end,
        wrongful_excisions,
        oracle_correct_port_locks_lost,
        i6_ok,
        i7_ok,
        pl_excised,
        pl_spurious_extinguished,
        pl_spurious_survival_segments,
        pl_segments_to_excise,
        pl_refutation_wake_ticks,
        pl_refutation_substrate_ticks,
        spontaneous_incorrect_born,
        spontaneous_incorrect_refuted,
        spontaneous_refutation_latencies,
        checkpoints_by_wake_step,
        dream_probe,
    };
    (outcome, traj)
}

#[allow(dead_code)]
pub(crate) struct PairedSeedResult {
    pub(crate) wake: ArmRunOutcome,
    pub(crate) sa: ArmRunOutcome,
    pub(crate) sb: ArmRunOutcome,
    pub(crate) i2_sa_pre_onset_ok: bool,
    pub(crate) i2_sb_pre_onset_ok: bool,
    pub(crate) i2_sa_no_onset_exact: Option<bool>,
    pub(crate) i2_sb_no_onset_exact: Option<bool>,
    pub(crate) sensitivity_runs: Vec<(SleepSchedule, u64, ArmRunOutcome)>,
}

fn check_i2_pre_onset(wake: &ArmRunOutcome, sleep: &ArmRunOutcome) -> (bool, Option<bool>) {
    let prefix_limit = wake
        .wake_preds_prefix
        .len()
        .min(sleep.wake_preds_prefix.len());
    let pre_len = sleep
        .first_onset_wake_tick
        .unwrap_or(prefix_limit as u64)
        .min(prefix_limit as u64) as usize;
    let pre_ok = wake.wake_preds_prefix[..pre_len] == sleep.wake_preds_prefix[..pre_len]
        && wake.wake_obs_prefix[..pre_len] == sleep.wake_obs_prefix[..pre_len];
    let no_onset_exact = if sleep.sleep_telemetry.sleep_segments_executed == 0 {
        Some(
            pre_ok
                && wake.final_circuit_code_bits.to_bits()
                    == sleep.final_circuit_code_bits.to_bits()
                && wake.cumulative_net_flux.to_bits() == sleep.cumulative_net_flux.to_bits(),
        )
    } else {
        None
    };
    (pre_ok, no_onset_exact)
}

pub(crate) fn run_paired_task_seed(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    include_sensitivity: bool,
) -> PairedSeedResult {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig::default();
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let run_dream =
        include_sensitivity && matches!(task.family, M4aTaskFamily::Sp | M4aTaskFamily::Pl);

    let (mut wake, traj_opt) = run_arm_episode_core(
        task,
        spec,
        oracle,
        seed,
        SleepSchedule::None,
        None,
        &[],
        Some(task.horizon as usize),
        false,
        None,
        None,
        true,
    );
    let mut traj = traj_opt.expect("wake trajectory captured for paired run");
    let wake_node_evals = wake.episode_total_node_evals;

    let mut sa = if let Some(fork) = traj.sa_fork.take() {
        run_arm_episode_core(
            task,
            spec,
            oracle,
            seed,
            SleepSchedule::ConsistencyOnly,
            None,
            &[],
            Some(task.horizon as usize),
            run_dream,
            Some(wake_node_evals),
            Some(fork),
            false,
        )
        .0
    } else {
        let mut cloned = wake.clone();
        cloned.event_run = EventRun::default(); // the wake run, already recorded
        cloned
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator = traj.sa_skipped;
        cloned
    };

    let mut sb = if let Some(fork) = traj.sb_fork.take() {
        run_arm_episode_core(
            task,
            spec,
            oracle,
            seed,
            SleepSchedule::ConsistencyReplay,
            None,
            &[],
            Some(task.horizon as usize),
            false,
            Some(wake_node_evals),
            Some(fork),
            false,
        )
        .0
    } else {
        let mut cloned = wake.clone();
        cloned.event_run = EventRun::default(); // the wake run, already recorded
        cloned
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator = traj.sb_skipped;
        cloned
    };

    let checkpoints = [sa.env_steps, sb.env_steps];
    wake.checkpoints_by_wake_step =
        traj.resolve_checkpoints(&checkpoints, econ_cfg, task.target_port, w_obs);

    let (i2_sa_pre_onset_ok, i2_sa_no_onset_exact) = check_i2_pre_onset(&wake, &sa);
    let (i2_sb_pre_onset_ok, i2_sb_no_onset_exact) = check_i2_pre_onset(&wake, &sb);
    // Drop large prefix vectors once I2 is verified to keep memory compact across 500 seeds.
    wake.wake_preds_prefix.clear();
    wake.wake_preds_prefix.shrink_to_fit();
    wake.wake_obs_prefix.clear();
    wake.wake_obs_prefix.shrink_to_fit();

    sa.wake_preds_prefix.clear();
    sa.wake_preds_prefix.shrink_to_fit();
    sa.wake_obs_prefix.clear();
    sa.wake_obs_prefix.shrink_to_fit();
    sb.wake_preds_prefix.clear();
    sb.wake_preds_prefix.shrink_to_fit();
    sb.wake_obs_prefix.clear();
    sb.wake_obs_prefix.shrink_to_fit();

    let mut sensitivity_runs = Vec::new();
    if include_sensitivity && matches!(task.family, M4aTaskFamily::Sp | M4aTaskFamily::Pl) {
        for &w_sleep in &SENSITIVITY_SLEEP_WINDOWS {
            if w_sleep == 256 {
                continue;
            }
            for schedule in [
                SleepSchedule::ConsistencyOnly,
                SleepSchedule::ConsistencyReplay,
            ] {
                let res = run_arm_episode(
                    task,
                    spec,
                    oracle,
                    seed,
                    schedule,
                    Some(w_sleep),
                    &[],
                    None,
                    false,
                    Some(wake_node_evals),
                );
                sensitivity_runs.push((schedule, w_sleep, res));
            }
        }
    }

    PairedSeedResult {
        wake,
        sa,
        sb,
        i2_sa_pre_onset_ok,
        i2_sb_pre_onset_ok,
        i2_sa_no_onset_exact,
        i2_sb_no_onset_exact,
        sensitivity_runs,
    }
}

/// The per-task table of event-driven search over the paired runs `verify-m4a` reports.
pub(crate) fn event_table(tasks: &[M4aTaskSpec], results: &[Vec<PairedSeedResult>]) -> EventTable {
    let mut table = EventTable::default();
    for (task, pairs) in tasks.iter().zip(results) {
        for pair in pairs {
            for (arm, run) in [("wake", &pair.wake), ("S-A", &pair.sa), ("S-B", &pair.sb)] {
                let regime = regime_name(task.regime);
                table.record("paired", arm, &task.id, regime, &run.event_run);
            }
        }
    }
    table
}

pub(crate) fn sleep_over_wake_node_eval_ratio(wake: &ArmRunOutcome, sleep: &ArmRunOutcome) -> f64 {
    let wake_active = wake
        .episode_candidate_replay_node_evals
        .saturating_add(wake.episode_sensitivity_node_evals);
    let sleep_active = sleep
        .episode_candidate_replay_node_evals
        .saturating_add(sleep.episode_sensitivity_node_evals);
    let passive_live_only = sleep_active <= wake_active
        && sleep.episode_candidate_replay_node_evals <= wake.episode_candidate_replay_node_evals
        && sleep.episode_sensitivity_node_evals <= wake.episode_sensitivity_node_evals
        && sleep.episode_live_step_node_evals > wake.episode_live_step_node_evals;
    let denom = if passive_live_only {
        wake.episode_total_node_evals.max(
            sleep
                .episode_live_step_node_evals
                .saturating_add(wake_active),
        )
    } else {
        wake.episode_total_node_evals
    }
    .max(1) as f64;
    (sleep.episode_total_node_evals as f64) / denom
}

#[cfg(test)]
#[path = "sleep_runner_tests.rs"]
mod tests;
