//! Milestone 2a cross-channel coupling acceptance verification suite (`G2A.1`–`G2A.5`).

mod eval;
mod reactive;
mod tasks;
#[cfg(test)]
mod tests;

pub use eval::{run_m2a_bank_evaluation, run_m2a_verification_suite};

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

use crate::baselines::{
    CgpBaseline, CrossChannelCtwBaseline, CtwBaseline, PredictorBaseline, RandomSearchBaseline,
    ReedsSloaneBaseline, RnnBaseline, TickBudget, run_prequential_harness,
};
use crate::config::{BuildProvenance, CliffCountersSummary, compute_ground_truth_yardstick};
use crate::env::{
    CrossLinearOp, CrossNonlinearOp, EpsilonMachineSummary, FiniteStateGenerator, FiniteStateSpec,
    GeneratorConfig, LfsrStage, NoiseModel, NoisyEnvironment, SpecExportError, TierGenerator,
    compound_reactive_entropy_bits,
};
use crate::harness::event_table::{EventRun, EventTable, generator_periods};
use crate::metrics::{BudgetAccountingMode, Scorecard};
use crate::rng::SeedBank;
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, CaseOutcome, GateRegime, MultiBankGateResult,
    OnlineCaseSummary, StratifiedGateAudit, check_milestone_seed_range, classify_case_outcome,
    evaluate_multi_bank_gate, evaluate_stratified_from_bank_maps, update_max_finite,
    update_min_finite,
};
use crate::structural::{ArkheLearner, EconomyConfig, GrowthConfig};
use crate::substrate::{Circuit, SignalSink, SignalSource, Width, WireDelayMode};

/// Default Milestone 2a simulation horizon $T$ in ticks (§4 / §6).
pub const DEFAULT_M2A_HORIZON: u64 = 2_000;
/// Default Milestone 2a post-transient evaluation warmup in ticks (§4 / §6).
pub const DEFAULT_M2A_WARMUP: u64 = 500;
/// Default Milestone 2a per-run candidate-replay / compute budget (§6).
pub const DEFAULT_M2A_BUDGET: u64 = 200_000;

/// Guards M2a runs against registered holdout seed ranges.
///
/// # Errors
///
/// Returns a descriptive refusal string for a guarded overlap.
pub fn check_m2a_seed_range_holdout(
    seed_offset: u32,
    seeds: u32,
    allow_holdout: bool,
) -> Result<(), String> {
    check_milestone_seed_range(
        "verify-m2a",
        u64::from(seed_offset),
        u64::from(seeds),
        allow_holdout,
    )
}

/// Summary of one baseline evaluated on a `G2A.5` benchmark task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G2a5BaselineAggregate {
    /// Baseline name (`ArkheM1`, `RandomSearch`, `CGP`, `CTW`, `ReedsSloane`, `CrossChannelCTW`, `RnnBptt`).
    pub baseline: String,
    /// Declared compute metering protocol.
    pub budget_accounting_mode: BudgetAccountingMode,
    /// Mean target-channel prequential KT residual code length (bits/symbol).
    pub mean_target_kt_bits_per_symbol: f64,
    /// Mean whole-frame native probability log-loss (bits/symbol), if probability-emitting.
    pub mean_native_prob_log_loss_bits_per_symbol: Option<f64>,
    /// Mean post-transient target-channel clean match rate.
    pub mean_target_clean_match_rate: f64,
    /// Mean `TickBudget` compute ticks consumed across evaluated runs.
    pub mean_compute_ticks_consumed: f64,
    /// Mean `baseline_target_kt - arkhe_target_kt` advantage (bits/symbol; positive means Arkhe wins).
    pub mean_arkhe_kt_advantage_bits: f64,
    /// Number of evaluated seed runs aggregated.
    pub runs: usize,
}

/// Per-task benchmark report for Gate `G2A.5`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G2a5TaskBenchmarkReport {
    /// Task label.
    pub task: String,
    /// Uniform bit width $k$.
    pub k_bits: u8,
    /// Whether this task is nonlinear (`T2_CrossNonlinear`).
    pub nonlinear: bool,
    /// Baseline comparison entries on this task.
    pub baselines: Vec<G2a5BaselineAggregate>,
}

/// Aggregate report for one M2a gate (`G2A.1`–`G2A.5`) within a single run (`verify-m2a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2aGateReport {
    /// Gate identifier (`G2A.1`..`G2A.5`).
    pub gate: String,
    /// Pre-registered target success rate (`P_target`).
    pub target_rate: f64,
    /// Whether this gate passed on the evaluated slice.
    pub passed: bool,
    /// Number of seeds that passed every task check in this gate.
    pub passed_seeds: usize,
    /// Total seeds evaluated in this gate.
    pub total_seeds: usize,
    /// Empirical fraction `passed_seeds / total_seeds`.
    pub empirical_rate: f64,
    /// `evaluate_multi_bank_gate` statistics over the single evaluated bank (`lower_bound_99`, etc.).
    pub bank_gate_stats: MultiBankGateResult,
    /// Cases excluded because a compute guardrail (`sprout_blocked_max_nodes`) bound.
    pub excluded_cases: usize,
    /// Aggregated cliff, bound, and guardrail telemetry counters.
    pub cliff_counters: CliffCountersSummary,
    /// For `G2A.5`, minimum pairwise mean KT residual advantage (`>= 0.25` b/sym) across required margins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_required_mean_margin_bits: Option<f64>,
    /// For `G2A.4`, maximum task-level `|mean(kt_learner) - H_reactive(eps, m, k)|` (`<= 0.040` b/sym)
    /// across all all-channel observation noise tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_g2a4b_mean_h_reactive_dev_bits: Option<f64>,
    /// Failure explanations, if any.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub failures: Vec<String>,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Complete Milestone 2a verification report for one seed slice (`verify-m2a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2aVerificationSummary {
    /// Binary and source-tree provenance (includes `source_tree_fnv1a128`).
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Number of seeds evaluated.
    pub seeds_tested: u32,
    /// Simulation horizon $T$ in ticks.
    pub horizon: u64,
    /// Results for gates `G2A.1` through `G2A.5`.
    pub gates: Vec<M2aGateReport>,
    /// Explicit common-compute / common-loss baseline table for `G2A.5`.
    pub g2a5_benchmarks: Vec<G2a5TaskBenchmarkReport>,
    /// Total cases excluded by compute guardrails across all gates.
    pub excluded_cases: usize,
    /// Aggregated cliff and bound counters across all online runs.
    pub cliff_counters: CliffCountersSummary,
    /// Event-driven search per gate, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Whether every M2a gate passed with zero guardrail exclusions.
    pub all_passed: bool,
}

/// Pooled multi-bank outcome for one M2a gate across `N` banks (`verify-m2a --banks N`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2aBankGateReport {
    /// Gate identifier (`G2A.1`..`G2A.5`).
    pub gate: String,
    /// Pooled Clopper–Pearson 99% lower bound and Pearson $\chi^2$ homogeneity result.
    pub stats: MultiBankGateResult,
    /// Number of individual banks achieving empirical rate >= `target_rate`.
    pub banks_above_target: u32,
    /// Total banks evaluated.
    pub total_banks: u32,
    /// Total cases excluded by compute guardrails across all banks.
    pub excluded_cases: usize,
    /// Aggregated cliff and bound counters across all banks.
    pub cliff_counters: CliffCountersSummary,
    /// For `G2A.5`, minimum pooled mean KT residual advantage (`>= 0.25` b/sym).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_required_mean_margin_bits: Option<f64>,
    /// For `G2A.4`, maximum pooled task-level `|mean(kt_learner) - H_reactive(eps, m, k)|` (`<= 0.040` b/sym).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_g2a4b_mean_h_reactive_dev_bits: Option<f64>,
    /// Whether `stats.passed`, `stratified.passed`, `excluded_cases == 0`, `G2A.4b` mean deviation, and `G2A.5` margin passed.
    pub passed: bool,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Multi-bank Milestone 2a verification report (`verify-m2a --banks N`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M2aBankReport {
    /// Binary and source-tree provenance (includes `source_tree_fnv1a128`).
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Master seeds per bank.
    pub seeds_per_bank: u32,
    /// Number of consecutive banks evaluated.
    pub banks_evaluated: u32,
    /// Simulation horizon $T$ in ticks.
    pub horizon: u64,
    /// Multi-bank statistical evaluation for `G2A.1`..`G2A.5`.
    pub gates: Vec<M2aBankGateReport>,
    /// Pooled equal-compute / common-loss benchmark table across all evaluated banks.
    pub g2a5_benchmarks: Vec<G2a5TaskBenchmarkReport>,
    /// Total cases excluded by compute guardrails across all banks.
    pub excluded_cases: usize,
    /// Aggregated cliff and bound counters across all banks.
    pub cliff_counters: CliffCountersSummary,
    /// Event-driven search per gate, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Diagnostic failure details across banks (truncated cleanly if many).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub failures: Vec<String>,
    /// Whether all five M2a gates passed pooled + homogeneity + zero-exclusion checks.
    pub all_passed: bool,
}

impl M2aBankReport {
    /// Returns `true` when every gate passed pooled + homogeneity + zero-exclusion checks.
    #[must_use]
    pub fn all_passed(&self) -> bool {
        self.all_passed
    }
}

/// Single-channel projection of a multi-channel [`TierGenerator`] for `G2A.1(iii)` marginal controls.
struct MarginalTargetGenerator {
    label: String,
    inner: TierGenerator,
    target_channel: usize,
    scratch: Vec<u64>,
}

impl MarginalTargetGenerator {
    fn new(inner: TierGenerator, target_channel: usize) -> Self {
        let label = format!("Marginal({}:ch{target_channel})", inner.name());
        let scratch = vec![0u64; usize::from(inner.channels())];
        Self {
            label,
            inner,
            target_channel,
            scratch,
        }
    }
}

impl FiniteStateGenerator for MarginalTargetGenerator {
    fn name(&self) -> &str {
        &self.label
    }

    fn width(&self) -> Width {
        self.inner.width()
    }

    fn channels(&self) -> u16 {
        1
    }

    fn reset(&mut self) {
        self.inner.reset();
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        self.inner.next_clean_frame(&mut self.scratch);
        out[0] = self.scratch[self.target_channel];
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let mut spec = self.inner.to_finite_state_spec()?;
        spec.channels = 1;
        for (_, frame) in &mut spec.transitions {
            let sym = frame[self.target_channel];
            frame.clear();
            frame.push(sym);
        }
        Ok(spec)
    }
}

/// Deterministic independent multi-channel periodic motif generator for `G2A.3`.
#[derive(Clone)]
struct MultiChannelPeriodicGenerator {
    label: String,
    width: Width,
    motifs: Vec<Vec<u64>>,
    tick: u64,
}

impl MultiChannelPeriodicGenerator {
    fn new(label: impl Into<String>, width: Width, motifs: Vec<Vec<u64>>) -> Self {
        Self {
            label: label.into(),
            width,
            motifs,
            tick: 0,
        }
    }
}

impl FiniteStateGenerator for MultiChannelPeriodicGenerator {
    fn name(&self) -> &str {
        &self.label
    }

    fn width(&self) -> Width {
        self.width
    }

    fn channels(&self) -> u16 {
        u16::try_from(self.motifs.len()).expect("channel count fits in u16")
    }

    fn reset(&mut self) {
        self.tick = 0;
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        for (slot, motif) in out.iter_mut().zip(&self.motifs) {
            *slot = self
                .width
                .normalize(motif[(self.tick as usize) % motif.len()]);
        }
        self.tick += 1;
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let mut period = 1usize;
        for m in &self.motifs {
            let g = gcd_usize(period, m.len());
            period = period.saturating_mul(m.len() / g);
            if period > crate::env::DEFAULT_MAX_EXPORT_STATES {
                return Err(SpecExportError::StateSpaceTooLarge {
                    estimated_states: period as u128,
                    limit: crate::env::DEFAULT_MAX_EXPORT_STATES,
                });
            }
        }
        let mut transitions = Vec::with_capacity(period);
        for s in 0..period {
            let next_state = (s + 1) % period;
            let frame = self
                .motifs
                .iter()
                .map(|m| self.width.normalize(m[s % m.len()]))
                .collect();
            transitions.push((next_state, frame));
        }
        Ok(FiniteStateSpec {
            width: self.width,
            channels: self.channels(),
            num_states: period,
            initial_state: 0,
            transitions,
            scope: crate::env::EpsilonMachineScope::StationaryProcess,
        })
    }
}

const fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn driver_small_0() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 0, 0, 1],
        init: vec![1, 1, 0, 1, 0],
    }
}

fn driver_small_1() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 0, 0, 1],
        init: vec![1, 0, 1, 1],
    }
}

fn driver_hi_0() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1],
        init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
    }
}

fn driver_hi_1() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 1, 0, 0, 0, 0, 1],
        init: vec![1, 1, 0, 1, 0, 1, 1, 0, 1],
    }
}

/// Checks via reverse graph BFS whether `BoundaryOut(target_out)` has at least one upstream
/// connection from `BoundaryIn(c)` with `c != target_out`.
#[must_use]
pub fn circuit_target_cone_uses_cross_channel(circuit: &Circuit, target_out: u16) -> bool {
    let mut visited = vec![false; circuit.node_count()];
    let mut queue = VecDeque::new();
    let edges = circuit.edges();

    for edge in edges {
        if edge.dst == SignalSink::BoundaryOut(target_out) {
            match edge.src {
                SignalSource::BoundaryIn(ch) if ch != target_out => return true,
                SignalSource::BoundaryIn(_) => {}
                SignalSource::NodeOut { node, .. } => {
                    let idx = node.index();
                    if idx < visited.len() && !visited[idx] {
                        visited[idx] = true;
                        queue.push_back(node);
                    }
                }
            }
        }
    }

    while let Some(node) = queue.pop_front() {
        for edge in edges {
            if matches!(edge.dst, SignalSink::NodeIn { node: dst_node, .. } if dst_node == node) {
                match edge.src {
                    SignalSource::BoundaryIn(ch) if ch != target_out => return true,
                    SignalSource::BoundaryIn(_) => {}
                    SignalSource::NodeOut { node: src_node, .. } => {
                        let idx = src_node.index();
                        if idx < visited.len() && !visited[idx] {
                            visited[idx] = true;
                            queue.push_back(src_node);
                        }
                    }
                }
            }
        }
    }
    false
}

struct LearnerEvalResult {
    learner: ArkheLearner,
    scorecard: Scorecard,
    cliff: CliffCountersSummary,
    excluded: bool,
    events: EventRun,
}

fn run_learner_on_env<G: FiniteStateGenerator>(
    env: &mut NoisyEnvironment<G>,
    width: Width,
    channels: u16,
    wire_delay: WireDelayMode,
    horizon: u64,
    seeds_bank: SeedBank,
    em_ground_truth: Option<&crate::env::EpsilonMachineSummary>,
) -> LearnerEvalResult {
    let mut learner = ArkheLearner::new_with_config(
        width,
        channels,
        wire_delay,
        EconomyConfig::default(),
        GrowthConfig::default(),
        seeds_bank,
    )
    .expect("learner creation succeeds");

    let scorecard = run_prequential_harness(
        env,
        &mut learner,
        horizon,
        DEFAULT_M2A_WARMUP,
        crate::harness::study::scaled_tick_total(DEFAULT_M2A_BUDGET),
        em_ground_truth,
        None,
    );
    let tel = learner.telemetry();
    let cliff = CliffCountersSummary::from(&tel);
    let excluded = cliff.guardrail_bound();
    let events = EventRun::of(&learner, || generator_periods(env.generator()));
    LearnerEvalResult {
        events,
        learner,
        scorecard,
        cliff,
        excluded,
    }
}

struct SeedOutcome {
    passed: bool,
    cliff: CliffCountersSummary,
    excluded_cases: usize,
    failures: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct TaskOutcomePiece {
    ok: bool,
    excluded: bool,
    cliff: CliffCountersSummary,
    failure: Option<String>,
    target_kt: f64,
    /// The learner runs of this task, by arm.
    events: Vec<(&'static str, EventRun)>,
}
