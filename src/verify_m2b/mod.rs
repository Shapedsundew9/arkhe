//! Milestone 2b verification suite: epistemic MDL conservation, comparator formation,
//! offline loopback falsification, stationary noise robustness, and fault survival (`G2B.1`–`G2B.5`).

mod eval;
mod gates_core;
mod gates_robustness;
#[cfg(test)]
mod tests;

pub use eval::{run_m2b_bank_evaluation, run_m2b_verification_suite};

use std::collections::{BTreeMap, VecDeque};

use rand_chacha::ChaCha8Rng;
use rand_core::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::env::{
    CrossLinearOp, CrossNonlinearOp, FiniteStateGenerator, GeneratorConfig, LfsrStage,
    MultiViewDriver, MultiViewTarget, MultiViewTransform, NoiseModel, NoisyEnvironment,
    channel_substitution_entropy_bits, compound_reactive_entropy_bits,
    compound_reactive_error_rate,
};
use crate::harness::event_table::{EventRun, EventTable, generator_periods};
use crate::metrics::facts_code_bits;
use crate::metrics::mdl::{
    EpistemicComparatorTrace, EpistemicTickPhase, epistemic_null_calibrated_mdl_delta_with_tax,
};
use crate::rng::SeedBank;
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, CaseOutcome, GateRegime, MultiBankGateResult,
    StratifiedGateAudit, check_milestone_seed_range, classify_case_outcome,
    evaluate_multi_bank_gate, evaluate_stratified_from_bank_maps, merge_tail_metric_map,
    strip_seed_suffix, update_max_finite, update_min_finite,
};
use crate::structural::{
    ArkheLearner, EconomyConfig, EconomyState, EditableCircuit, ExecutionPhase, GrowthConfig,
    LiveCircuit, ReserveCap, build_autonomous_ring_source, derivation_cone_info,
    node_output_values, splice_comparator_onto_port, tap_source, well_mixed_description_debts,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Default prequential horizon $T$ for Milestone 2b verification (`docs/research_record.md` §11).
pub const DEFAULT_M2B_HORIZON: u64 = 2_000;
/// Default transient warmup window $W$ for Milestone 2b verification.
pub const DEFAULT_M2B_WARMUP: u64 = 500;
/// Default search TickBudget per verification run (`docs/research_record.md` §11).
pub const DEFAULT_M2B_BUDGET: u64 = 200_000;
/// Pre-registered offline loopback horizon $T_{\text{loop}}$ in ticks (`G2B.3`, §6).
pub const DEFAULT_M2B_LOOPBACK_TICKS: u64 = 128;

/// Pre-registered target pass rate for `G2B.1`.
pub const G2B1_TARGET_RATE: f64 = 0.90;
/// Pre-registered target pass rate for `G2B.2`.
pub const G2B2_TARGET_RATE: f64 = 0.90;
/// Pre-registered target pass rate for `G2B.3`.
pub const G2B3_TARGET_RATE: f64 = 0.95;
/// Pre-registered target pass rate for `G2B.4`.
pub const G2B4_TARGET_RATE: f64 = 0.85;
/// Pre-registered target pass rate for `G2B.5`.
pub const G2B5_TARGET_RATE: f64 = 0.90;

/// Maximum allowed epistemic MDL conservation discrepancy in bits/symbol (`G2B.1a`).
pub const G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL: f64 = 1e-11;
/// Maximum allowed post-warmup target excess code length in bits/symbol (`G2B.1b`).
pub const G2B1_EXCESS_BITS_MAX: f64 = 0.005;
/// Stationary noise rate tested in `G2B.4`.
pub const G2B4_NOISE_EPSILON: f64 = 0.05;
/// Maximum allowed |KT - Oracle| or pooled |E[KT] - H_bayes_class| deviation in `G2B.4`.
pub const G2B4_KT_DIFF_MAX: f64 = 0.040;
/// Maximum allowed disagreement-rate deviation from theoretical flip rate in `G2B.4`.
pub const G2B4_DISAGREEMENT_TOL: f64 = 0.040;
/// Pre-registered channel-fault onset tick for `G2B.5`.
pub const G2B5_FAULT_TICK: u64 = 1_000;
/// Pre-registered clean target error recovery horizon after `G2B5_FAULT_TICK` (`G2B.5`).
pub const G2B5_RECOVERY_WINDOW_TICKS: u64 = 64;
/// Minimum required pooled post-fault `[1000, T)` KT advantage in bits/symbol (`G2B.5`).
pub const G2B5_POST_FAULT_KT_ADVANTAGE_MIN: f64 = 0.15;

/// Guards M2b runs against registered holdout seed ranges.
///
/// # Errors
///
/// Returns a descriptive refusal string for a guarded overlap.
pub fn check_m2b_seed_range_holdout(
    seed_offset: u32,
    seeds: u32,
    allow_holdout: bool,
) -> Result<(), String> {
    check_milestone_seed_range(
        "verify-m2b",
        u64::from(seed_offset),
        u64::from(seeds),
        allow_holdout,
    )
}

/// Summary report for one M2b gate in single-bank verification mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2bGateReport {
    /// Gate identifier (`G2B.1`..`G2B.5`).
    pub gate: String,
    /// Overall pass/fail decision for this gate.
    pub passed: bool,
    /// Pre-registered target success rate.
    pub target_rate: f64,
    /// Count of functionally passing non-excluded cases.
    pub passed_cases: usize,
    /// Count of functionally failing non-excluded cases.
    pub failed_cases: usize,
    /// Count of excluded cases (`sprout_blocked_max_nodes > 0`).
    pub excluded_cases: usize,
    /// Total evaluated cases.
    pub total_cases: usize,
    /// Empirical pass rate (`passed_cases / total_cases`).
    pub empirical_rate: f64,
    /// Accumulated cliff and guardrail telemetry counters.
    pub cliff_counters: CliffCountersSummary,
    /// Optional auxiliary metric summary for this gate.
    pub aux_metric_summary: Option<String>,
    /// Failure diagnostics recorded during evaluation.
    pub failures: Vec<String>,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Complete verification summary emitted by `arkhe verify-m2b` in single-bank mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2bVerificationSummary {
    /// Compile-time binary and source provenance.
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Number of master seeds tested.
    pub seeds_tested: u32,
    /// Simulation horizon $T$ in ticks.
    pub horizon: u64,
    /// Per-gate summaries for `G2B.1`..`G2B.5`.
    pub gates: Vec<M2bGateReport>,
    /// True iff all gates pass and `excluded_cases == 0`.
    pub all_passed: bool,
    /// Total excluded cases across all gates.
    pub excluded_cases: usize,
    /// Total cliff counters across all gates.
    pub cliff_counters: CliffCountersSummary,
    /// Event-driven search per gate, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Maximum epistemic MDL conservation residual (bits/symbol) observed in `G2B.1a`.
    pub g2b1_max_epistemic_mdl_err: f64,
    /// Pooled `|E[KT] - H_bayes_class|` across `G2B.4` positive-structure runs (bits/symbol).
    pub g2b4_pooled_abs_kt_minus_h_bayes_class: f64,
    /// Pooled post-fault `[1000, T)` KT advantage (bits/symbol) in `G2B.5`.
    pub g2b5_pooled_post_fault_kt_advantage: f64,
}

/// Multi-bank gate report for one M2b gate (`G2B.1`..`G2B.5`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2bBankGateReport {
    /// Gate identifier.
    pub gate: String,
    /// Overall multi-bank pass decision.
    pub passed: bool,
    /// Total excluded cases across all banks.
    pub excluded_cases: usize,
    /// Clopper-Pearson 99% lower bound + chi-squared homogeneity result.
    pub multi_bank: MultiBankGateResult,
    /// Optional pooled continuous metric name (`G2B.4` / `G2B.5`).
    pub pooled_metric_name: Option<String>,
    /// Optional pooled continuous metric value.
    pub pooled_metric_value: Option<f64>,
    /// Whether the pooled continuous check passed.
    pub pooled_metric_passed: bool,
    /// Sample failure strings recorded across banks.
    pub failures: Vec<String>,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Multi-bank Milestone 2b report emitted by `arkhe verify-m2b --banks N`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2bBankReport {
    /// Compile-time provenance.
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Master seeds per bank.
    pub seeds_per_bank: u32,
    /// Number of consecutive banks evaluated.
    pub banks: u32,
    /// Simulation horizon $T$ in ticks.
    pub horizon: u64,
    /// Multi-bank gate outcomes for `G2B.1`..`G2B.5`.
    pub gates: Vec<M2bBankGateReport>,
    /// True iff all gates pass and `excluded_cases == 0`.
    pub all_passed: bool,
    /// Total excluded cases across all banks and gates.
    pub excluded_cases: usize,
    /// Accumulated cliff counters across all banks.
    pub cliff_counters: CliffCountersSummary,
    /// Event-driven search per gate, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Maximum epistemic MDL conservation residual (bits/symbol) observed across all banks.
    pub g2b1_max_epistemic_mdl_err: f64,
    /// Pooled `|E[KT] - H_bayes_class|` across all banks in `G2B.4`.
    pub g2b4_pooled_abs_kt_minus_h_bayes_class: f64,
    /// Pooled post-fault `[1000, T)` KT advantage (bits/symbol) across all banks in `G2B.5`.
    pub g2b5_pooled_post_fault_kt_advantage: f64,
}

#[derive(Clone, Debug, Default)]
struct GateTally {
    passed_cases: usize,
    failed_cases: usize,
    excluded_cases: usize,
    cliff_counters: CliffCountersSummary,
    failures: Vec<String>,
    task_counts: BTreeMap<(String, GateRegime), (usize, usize)>,
    task_tails: BTreeMap<String, BTreeMap<String, f64>>,
    clean_seed_conj_succ: usize,
    clean_seed_conj_trials: usize,
    events: EventTable,
}

impl GateTally {
    fn total_cases(&self) -> usize {
        self.passed_cases + self.failed_cases + self.excluded_cases
    }

    fn record(
        &mut self,
        label: String,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        detail: Option<String>,
    ) {
        self.record_with_regime(label, GateRegime::Clean, functional_pass, cliff, detail);
    }

    fn record_noisy(
        &mut self,
        label: String,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        detail: Option<String>,
    ) {
        self.record_with_regime(label, GateRegime::Noisy, functional_pass, cliff, detail);
    }

    fn record_with_regime(
        &mut self,
        label: String,
        regime: GateRegime,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        detail: Option<String>,
    ) {
        self.cliff_counters.accumulate(cliff);
        let outcome = classify_case_outcome(functional_pass, cliff);
        crate::harness::study::emit_labelled_case(
            "verify-m2b",
            &label,
            regime,
            functional_pass,
            outcome,
            cliff,
        );
        let task_key = (strip_seed_suffix(&label).to_owned(), regime);
        let entry = self.task_counts.entry(task_key).or_insert((0, 0));
        entry.1 += 1;
        match outcome {
            CaseOutcome::Passed => {
                self.passed_cases += 1;
                entry.0 += 1;
            }
            CaseOutcome::Failed => {
                self.failed_cases += 1;
                if let Some(msg) = detail {
                    self.failures.push(format!("{label}: {msg}"));
                } else {
                    self.failures.push(format!("{label}: failed"));
                }
            }
            CaseOutcome::Excluded => {
                self.excluded_cases += 1;
                self.failures.push(format!(
                    "{label}: excluded (sprout_blocked_max_nodes={})",
                    cliff.sprout_blocked_max_nodes
                ));
            }
        }
    }

    /// The learner run of one case; `task` starts with its gate.
    fn note_events(&mut self, arm: &str, task: &str, regime: GateRegime, run: &EventRun) {
        let gate = task.split(':').next().unwrap_or(task);
        self.events
            .record(gate, arm, task, &format!("{regime:?}"), run);
    }

    fn record_tail_max(&mut self, task_label: &str, key: &str, value: f64) {
        let map = self.task_tails.entry(task_label.to_owned()).or_default();
        update_max_finite(map, key, value);
    }

    fn record_tail_min(&mut self, task_label: &str, key: &str, value: f64) {
        let map = self.task_tails.entry(task_label.to_owned()).or_default();
        update_min_finite(map, key, value);
    }

    fn clean_seed_passed(&self) -> Option<bool> {
        let mut has_clean = false;
        let mut all_ok = self.excluded_cases == 0;
        for ((_, regime), &(succ, trials)) in &self.task_counts {
            if *regime == GateRegime::Clean && trials > 0 {
                has_clean = true;
                if succ != trials {
                    all_ok = false;
                }
            }
        }
        has_clean.then_some(all_ok)
    }

    fn clean_seed_bank(&self) -> Option<Vec<BankSample>> {
        if self.clean_seed_conj_trials > 0 {
            Some(vec![BankSample::new(
                self.clean_seed_conj_succ,
                self.clean_seed_conj_trials,
            )])
        } else {
            self.clean_seed_passed()
                .map(|ok| vec![BankSample::new(usize::from(ok), 1)])
        }
    }

    fn merge_seed(&mut self, other: Self) {
        if let Some(ok) = other.clean_seed_passed() {
            self.clean_seed_conj_trials += 1;
            if ok {
                self.clean_seed_conj_succ += 1;
            }
        }
        self.passed_cases += other.passed_cases;
        self.failed_cases += other.failed_cases;
        self.excluded_cases += other.excluded_cases;
        self.cliff_counters.accumulate(&other.cliff_counters);
        self.events.merge(&other.events);
        self.failures.extend(other.failures);
        for (k, (s, n)) in other.task_counts {
            let entry = self.task_counts.entry(k).or_insert((0, 0));
            entry.0 += s;
            entry.1 += n;
        }
        for (task, tails) in other.task_tails {
            let entry = self.task_tails.entry(task).or_default();
            merge_tail_metric_map(entry, &tails);
        }
    }

    fn bank_sample(&self) -> BankSample {
        BankSample::new(self.passed_cases, self.total_cases())
    }

    fn into_report(
        mut self,
        gate: &str,
        target_rate: f64,
        extra_ok: bool,
        aux_metric_summary: Option<String>,
    ) -> M2bGateReport {
        self.failures.sort();
        if self.failures.len() > 64 {
            let total = self.failures.len();
            self.failures.truncate(64);
            self.failures.push(format!(
                "... ({} additional failures truncated)",
                total - 64
            ));
        }
        let clean_conj = self.clean_seed_bank();
        let stratified = evaluate_stratified_from_bank_maps(
            &[&self.task_counts],
            &[&self.task_tails],
            None,
            clean_conj.as_deref(),
            target_rate,
            target_rate,
            false,
        );
        let total = self.total_cases();
        let empirical_rate = if total == 0 {
            0.0
        } else {
            (self.passed_cases as f64) / (total as f64)
        };
        let passed = total > 0
            && self.excluded_cases == 0
            && empirical_rate >= target_rate
            && extra_ok
            && stratified.passed;
        M2bGateReport {
            gate: gate.to_owned(),
            passed,
            target_rate,
            passed_cases: self.passed_cases,
            failed_cases: self.failed_cases,
            excluded_cases: self.excluded_cases,
            total_cases: total,
            empirical_rate,
            cliff_counters: self.cliff_counters,
            aux_metric_summary,
            failures: self.failures,
            stratified,
        }
    }
}

fn lfsr_deg4() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 0, 0, 1],
        init: vec![1, 0, 1, 1],
    }
}

fn lfsr_deg5() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 0, 0, 1],
        init: vec![1, 1, 0, 1, 0],
    }
}

fn lfsr_deg11() -> LfsrStage {
    let mut taps = vec![0u64; 11];
    taps[8] = 1;
    taps[10] = 1;
    let init = vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1];
    LfsrStage { taps, init }
}

fn lfsr_deg9() -> LfsrStage {
    let mut taps = vec![0u64; 9];
    taps[3] = 1;
    taps[8] = 1;
    let init = vec![1, 1, 0, 1, 0, 1, 1, 0, 1];
    LfsrStage { taps, init }
}

struct OnlineTraceResult {
    learner: ArkheLearner,
    telemetry: crate::config::ArkheM1Telemetry,
    cliff: CliffCountersSummary,
    events: EventRun,
    post_warmup_clean_mismatches: Vec<u64>,
    post_warmup_kt: Vec<f64>,
    post_fault_obs_mismatches: Vec<u64>,
    post_recovery_clean_mismatches: Vec<u64>,
    settled_comparator_ticks: u64,
    settled_comparator_disagreements: u64,
    settled_max_circular_distance: u64,
    active_comparator_ticks_by_comp: Vec<(u64, u64)>,
}

#[allow(clippy::too_many_arguments)]
fn run_online_case(
    width: Width,
    wire_delay: WireDelayMode,
    editable_init: Option<EditableCircuit>,
    gen_cfg: &GeneratorConfig,
    noise: &NoiseModel,
    growth: GrowthConfig,
    seed: u64,
    horizon: u64,
    warmup: u64,
    fault_tick: u64,
    budget_limit: u64,
) -> OnlineTraceResult {
    let sb = SeedBank::new(seed);
    let generator = gen_cfg.build(width).expect("valid M2b generator config");
    let channels = usize::from(generator.channels());
    let mut env = NoisyEnvironment::new(generator, noise.clone(), sb).expect("valid noisy env");
    let mut learner = match editable_init {
        Some(editable) => ArkheLearner::from_editable(editable, growth, sb).expect("valid learner"),
        None => ArkheLearner::new(width, channels as u16, wire_delay, growth, sb)
            .expect("valid learner"),
    };

    let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(budget_limit));
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    let mut post_warmup_clean_mismatches = vec![0u64; channels];
    let mut post_warmup_obs_mismatches = vec![0u64; channels];
    let mut post_fault_obs_mismatches = vec![0u64; channels];
    let mut post_recovery_clean_mismatches = vec![0u64; channels];
    let recovery_deadline = fault_tick.saturating_add(G2B5_RECOVERY_WINDOW_TICKS);

    let mut last_structure_sig = (0usize, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0usize);
    let mut last_structure_tick = 0u64;
    let mut settled_comparator_ticks = 0u64;
    let mut settled_comparator_disagreements = 0u64;
    let mut settled_max_circular_distance = 0u64;
    let mut comp_tick_map: std::collections::BTreeMap<(u16, u64, u64), (u64, u64)> =
        std::collections::BTreeMap::new();

    for t in 0..horizon {
        env.step_frame(&mut clean, &mut obs);
        let pred = learner.predict(&mut budget);

        // Inspect live comparator predictions immediately after `predict`.
        let tel_now = learner.telemetry();
        let comps_len = learner.editable().economy().comparators().len();
        let sig_now = (
            learner.editable().circuit().node_count(),
            tel_now.sprout_events,
            tel_now.redundancy_sprout_events,
            tel_now.ring_closure_events,
            tel_now.starvation_prune_events,
            tel_now.disagreement_prune_events,
            tel_now.driver_handoff_events,
            comps_len,
        );
        if sig_now != last_structure_sig {
            last_structure_sig = sig_now;
            last_structure_tick = t;
        }

        let comps = learner.editable().economy().comparators();
        if !comps.is_empty() {
            let circuit = learner.editable().circuit();
            let compiled = learner.editable().compiled();
            let state = learner.editable().state();
            let wires = state.wire_values();
            let node_outs = node_output_values(circuit, state);
            let econ_nodes = learner.editable().economy().nodes();

            let is_settled = t >= warmup && t >= last_structure_tick.saturating_add(32);
            for comp in comps {
                let sub_in = &compiled.node_input_wires()[comp.sub_node.index()];
                let pri_v = width.normalize(wires[sub_in[0]]);
                let alt_v = width.normalize(wires[sub_in[1]]);
                let eqz_v = width.normalize(node_outs[comp.eqz_node.index()]);
                let circ_d = width.circular_distance(pri_v, alt_v);

                let mature = econ_nodes
                    .get(comp.eqz_node.index())
                    .is_some_and(|n| n.juvenile_ticks == 0);
                if mature {
                    let key = (
                        comp.target_port,
                        comp.primary_channel_mask,
                        comp.alt_channel_mask,
                    );
                    let entry = comp_tick_map.entry(key).or_insert((0, 0));
                    entry.0 += 1;
                    if pri_v != alt_v {
                        entry.1 += 1;
                    }
                }

                if is_settled {
                    settled_comparator_ticks += 1;
                    if pri_v != alt_v || eqz_v != 1 {
                        settled_comparator_disagreements += 1;
                    }
                    if circ_d > settled_max_circular_distance {
                        settled_max_circular_distance = circ_d;
                    }
                }
            }
        }

        for ch in 0..channels {
            let p = width.normalize(pred[ch]);
            if t >= warmup {
                if p != clean[ch] {
                    post_warmup_clean_mismatches[ch] += 1;
                }
                if p != obs[ch] {
                    post_warmup_obs_mismatches[ch] += 1;
                }
            }
            if t >= fault_tick {
                if p != obs[ch] {
                    post_fault_obs_mismatches[ch] += 1;
                }
                if t >= recovery_deadline && p != clean[ch] {
                    post_recovery_clean_mismatches[ch] += 1;
                }
            }
        }

        learner.observe(&obs, &mut budget);
    }

    let eval_ticks = horizon.saturating_sub(warmup).max(1);
    let post_warmup_kt = post_warmup_obs_mismatches
        .iter()
        .map(|&mis| facts_code_bits(width, eval_ticks, mis) / (eval_ticks as f64))
        .collect();
    let telemetry = learner.telemetry();
    let cliff = CliffCountersSummary::from(&telemetry);
    let events = EventRun::of(&learner, || generator_periods(env.generator()));

    let active_comparator_ticks_by_comp = learner
        .editable()
        .economy()
        .comparators()
        .iter()
        .map(|comp| {
            comp_tick_map
                .get(&(
                    comp.target_port,
                    comp.primary_channel_mask,
                    comp.alt_channel_mask,
                ))
                .copied()
                .unwrap_or((0, 0))
        })
        .collect();

    OnlineTraceResult {
        learner,
        telemetry,
        cliff,
        events,
        post_warmup_clean_mismatches,
        post_warmup_kt,
        post_fault_obs_mismatches,
        post_recovery_clean_mismatches,
        settled_comparator_ticks,
        settled_comparator_disagreements,
        settled_max_circular_distance,
        active_comparator_ticks_by_comp,
    }
}

/// Causal Bayes-optimal reactive oracle for `G2B.4` paired KT reference on `T2_MultiViewCoupled`
/// and `T1_Alternating`.
struct M2bCausalReactiveOracle {
    width: Width,
    channels: usize,
    mode: OracleMode,
    history: Vec<VecDeque<u64>>,
    tick: u64,
}

enum OracleMode {
    Alternating {
        a: u64,
        b: u64,
    },
    MultiView {
        view_0: MultiViewTransform,
        target: MultiViewTarget,
    },
}

impl M2bCausalReactiveOracle {
    fn from_config(width: Width, channels: u16, cfg: &GeneratorConfig) -> Self {
        let ch_count = usize::from(channels);
        let mode = match cfg {
            GeneratorConfig::T1_Alternating { a, b } => OracleMode::Alternating {
                a: width.normalize(*a),
                b: width.normalize(*b),
            },
            GeneratorConfig::T2_MultiViewCoupled { view_0, target, .. } => OracleMode::MultiView {
                view_0: view_0.normalized(width),
                target: *target,
            },
            other => panic!("unsupported config for M2bCausalReactiveOracle: {other:?}"),
        };
        Self {
            width,
            channels: ch_count,
            mode,
            history: vec![VecDeque::with_capacity(64); ch_count],
            tick: 0,
        }
    }

    fn recover_z_at_lag(&self, v0: MultiViewTransform, z_lag: usize) -> u64 {
        let t = self.tick as usize;
        if t < z_lag {
            return 0;
        }
        let obs_lag = z_lag - v0.delay;
        let len = self.history[0].len();
        if obs_lag == 0 || obs_lag > len {
            return 0;
        }
        let obs_sym = self.history[0][len - obs_lag];
        v0.invert_z(self.width, obs_sym)
    }
}

impl PredictorBaseline for M2bCausalReactiveOracle {
    fn name(&self) -> &str {
        "M2bCausalReactiveOracle"
    }

    fn predict(&mut self, _budget: &mut TickBudget) -> Vec<u64> {
        let mut out = vec![0u64; self.channels];
        match &self.mode {
            OracleMode::Alternating { a, b } => {
                if self.history[0].len() >= 2 {
                    out[0] = self.history[0][self.history[0].len() - 2];
                } else if self.tick.is_multiple_of(2) {
                    out[0] = *a;
                } else {
                    out[0] = *b;
                }
            }
            OracleMode::MultiView { view_0, target } => {
                if !self.history[0].is_empty() {
                    out[0] = *self.history[0].back().expect("non-empty history");
                }
                if self.channels > 1 && !self.history[1].is_empty() {
                    out[1] = *self.history[1].back().expect("non-empty history");
                }
                let pred2 = match *target {
                    MultiViewTarget::Affine { lag, mul_a, add_b } => {
                        let z = self.recover_z_at_lag(*view_0, lag);
                        self.width.add(self.width.mul(mul_a, z), add_b)
                    }
                    MultiViewTarget::Eqz { lag, add_b } => {
                        let z = self.recover_z_at_lag(*view_0, lag);
                        let shifted = self.width.add(z, add_b);
                        u64::from(shifted == 0)
                    }
                    MultiViewTarget::AddEqz { lag_a, lag_b } => {
                        let za = self.recover_z_at_lag(*view_0, lag_a);
                        let zb = self.recover_z_at_lag(*view_0, lag_b);
                        self.width.add(za, u64::from(zb == 0))
                    }
                    MultiViewTarget::MulEqz { lag_a, lag_b } => {
                        let za = self.recover_z_at_lag(*view_0, lag_a);
                        let zb = self.recover_z_at_lag(*view_0, lag_b);
                        self.width.mul(za, u64::from(zb == 0))
                    }
                    MultiViewTarget::MulEqzPair { lag_a, lag_b } => {
                        let za = self.recover_z_at_lag(*view_0, lag_a);
                        let zb = self.recover_z_at_lag(*view_0, lag_b);
                        u64::from(za == 0 && zb == 0)
                    }
                };
                out[2] = self.width.normalize(pred2);
            }
        }
        out
    }

    fn observe(&mut self, truth: &[u64], _budget: &mut TickBudget) -> Option<f64> {
        for (ch, slot) in self.history.iter_mut().enumerate() {
            slot.push_back(self.width.normalize(truth[ch]));
            if slot.len() > 64 {
                slot.pop_front();
            }
        }
        self.tick += 1;
        None
    }

    fn best_circuit(&self) -> Option<&Circuit> {
        None
    }
}

fn run_causal_oracle_target_kt(
    width: Width,
    gen_cfg: &GeneratorConfig,
    noise: &NoiseModel,
    seed: u64,
    horizon: u64,
    warmup: u64,
) -> f64 {
    let sb = SeedBank::new(seed);
    let generator = gen_cfg.build(width).expect("valid oracle gen cfg");
    let channels = usize::from(generator.channels());
    let target_ch = channels - 1;
    let mut env = NoisyEnvironment::new(generator, noise.clone(), sb).expect("valid env");
    let mut oracle = M2bCausalReactiveOracle::from_config(width, channels as u16, gen_cfg);
    let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(horizon * 10));
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];
    let mut obs_mismatches = 0u64;

    for t in 0..horizon {
        env.step_frame(&mut clean, &mut obs);
        let pred = oracle.predict(&mut budget);
        if t >= warmup && width.normalize(pred[target_ch]) != obs[target_ch] {
            obs_mismatches += 1;
        }
        oracle.observe(&obs, &mut budget);
    }
    let eval_ticks = horizon.saturating_sub(warmup).max(1);
    facts_code_bits(width, eval_ticks, obs_mismatches) / (eval_ticks as f64)
}

fn run_clean_phase_oracle_target_kt(
    width: Width,
    gen_cfg: &GeneratorConfig,
    noise: &NoiseModel,
    seed: u64,
    horizon: u64,
    warmup: u64,
) -> f64 {
    let sb = SeedBank::new(seed);
    let generator = gen_cfg.build(width).expect("valid oracle gen cfg");
    let channels = usize::from(generator.channels());
    let target_ch = channels - 1;
    let mut env = NoisyEnvironment::new(generator, noise.clone(), sb).expect("valid env");
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];
    let mut obs_mismatches = 0u64;

    for t in 0..horizon {
        env.step_frame(&mut clean, &mut obs);
        if t >= warmup && width.normalize(clean[target_ch]) != obs[target_ch] {
            obs_mismatches += 1;
        }
    }
    let eval_ticks = horizon.saturating_sub(warmup).max(1);
    facts_code_bits(width, eval_ticks, obs_mismatches) / (eval_ticks as f64)
}

fn cone_substitution_error_rate(eps: f64, num_noisy_inputs: usize, k_bits: u8) -> f64 {
    if num_noisy_inputs == 0 {
        0.0
    } else {
        compound_reactive_error_rate(eps, num_noisy_inputs - 1, k_bits)
    }
}
