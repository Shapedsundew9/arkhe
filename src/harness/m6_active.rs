//! Phase 4a active census summaries (M6 plan §2.2(2), DR #70.14, #70.18, #70.19): per-cell
//! tables, hard checks and the binding trace. Exploratory: nothing here gates.

use std::fs;
use std::path::Path;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::CliffCountersSummary;
use crate::harness::action_runner::{
    ActiveRecord, ActiveUnit, ArmRecord, PromotionAudit, PromotionCounts, PromotionRun, SeedRecord,
    rollout_mismatches,
};
use crate::harness::action_tasks::{ActionTaskSpec, M6Regime, XSchedule};
use crate::harness::m6_explore::{EXPLORE_M6_SUITE_ID, M6ExploreReport};
use crate::harness::study::{BindingCounters, BindingTraceRecord};
use crate::stats::GateRegime;
use crate::structural::interventions::RemovalSiteCounts;

const GUIDED: &str = "I";
const RANDOM: &str = "I-Rand";
const WAKE: &str = "P-W";
const TWIN: &str = "P-S(S-A)";
const SLEEP_B: &str = "P-S(S-B)";
/// `I4` tolerance in bits per symbol (`verify_epistemic_mdl_conservation`).
const CONSERVATION_TOLERANCE: f64 = 1e-11;

/// The active arms of one `(task, k, regime, seed)` unit; the passive and `X` arms are the
/// [`SeedRecord`] of the same unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveSeedRecord {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Master seed.
    pub seed: u64,
    /// Substrate ticks used by the twin.
    pub twin_substrate_ticks: u64,
    /// `I`.
    pub guided: ActiveRecord,
    /// `I-Rand`.
    pub random: ActiveRecord,
    /// Ticks from `I`'s first action to its first target refutation (`None`: censored or no action).
    pub guided_latency: Option<u64>,
    /// The same for `I-Rand`.
    pub random_latency: Option<u64>,
}

impl ActiveSeedRecord {
    /// Record of the unit whose passive arms are `passive`.
    #[must_use]
    pub fn new(spec: ActionTaskSpec, passive: &SeedRecord, unit: ActiveUnit) -> Self {
        let target = spec.kind.target_port();
        let latency = |arm: &ActiveRecord| {
            refutation_latency(arm.first_action_tick, &arm.refutations, target)
        };
        Self {
            task: passive.task.clone(),
            width_bits: passive.width_bits,
            regime: passive.regime.clone(),
            seed: passive.seed,
            twin_substrate_ticks: unit.twin_substrate_ticks,
            guided_latency: latency(&unit.guided),
            random_latency: latency(&unit.random),
            guided: unit.guided,
            random: unit.random,
        }
    }
}

/// Ticks from the first action to the first refutation of `target`, right-censored (`None`).
/// `first_action_tick` is a 1-based wake tick; refutation ticks are 0-based observed ticks.
#[must_use]
pub fn refutation_latency(
    first_action_tick: Option<u64>,
    refutations: &[(u16, u64)],
    target: u16,
) -> Option<u64> {
    let first = first_action_tick?;
    refutations
        .iter()
        .filter(|&&(port, _)| port == target)
        .map(|&(_, tick)| tick + 1)
        .filter(|&tick| tick >= first)
        .min()
        .map(|tick| tick - first)
}

/// An active arm that acted where the twin's lock flag may not describe `I`'s eligibility.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EarlyAction {
    /// Master seed.
    pub seed: u64,
    /// Active arm.
    pub arm: String,
    /// Wake tick of its first override.
    pub first_action_tick: u64,
    /// The twin's trigger lock tick (`None`: the twin never locked).
    pub twin_t_lock_trigger: Option<u64>,
}

/// Wake ticks over the units of one arm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TickStats {
    /// Mean.
    pub mean: f64,
    /// Minimum.
    pub min: u64,
    /// Maximum.
    pub max: u64,
}

/// What every plan arm reports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmSummary {
    /// Arm label.
    pub arm: String,
    /// Units on which the arm ran.
    pub runs: usize,
    /// Units whose final circuit is sensitive to `A` (refutation column).
    pub final_sensitive_to_a: usize,
    /// Units that recovered the true mechanism (re-learning column).
    pub true_mechanism_recovered: usize,
    /// Mean causal regret vs oracle (re-learning column).
    pub mean_causal_regret: f64,
    /// Mean `L_eval` causal.
    pub mean_l_eval_causal: f64,
    /// Wake ticks.
    pub wake_ticks: TickStats,
    /// Summed binding counters.
    pub cliff: CliffCountersSummary,
}

/// Refutations of one port by one active arm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortSummary {
    /// Scored port.
    pub port: u16,
    /// Refuting tests.
    pub refutations: usize,
    /// Units with at least one.
    pub units: usize,
    /// Smallest `L(H)` of any test on the port that received an index.
    pub min_tested_bits: Option<f64>,
    /// The DR #69.4 bound `2^-L_min`.
    pub false_refutation_bound: Option<f64>,
}

/// Refutation tests of one query port by one active arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortTests {
    /// Port.
    pub port: u16,
    /// Tests that received an index.
    pub tests: u64,
    /// Units with at least one.
    pub units: usize,
}

/// Latency to the first target refutation over the units where the arm acted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LatencySummary {
    /// Units with a target refutation.
    pub observed: usize,
    /// Units where the arm acted and never refuted the target.
    pub censored: usize,
    /// Median over acted units, censored ones ranked last (`None` if it falls on one).
    pub median: Option<f64>,
    /// Largest observed latency.
    pub max_observed: Option<u64>,
}

/// What only the active arms report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveArmSummary {
    /// `I` or `I-Rand`.
    pub arm: String,
    /// Units with a target-port refutation.
    pub target_refuted_units: usize,
    /// Target-port refuting tests.
    pub target_refutations: usize,
    /// Units that never acted and held no lock, with budget to spare.
    pub not_probed_no_lock: usize,
    /// Units that never acted with `action_query_budget_exhausted > 0`.
    pub not_probed_no_budget: usize,
    /// Units that never acted although a port locked and no probe was refused.
    pub not_probed_other: usize,
    /// Latency to the first target refutation.
    pub latency: LatencySummary,
    /// Per port.
    pub ports: Vec<PortSummary>,
    /// `refutation_cones_lost`.
    pub refutation_cones_lost: u64,
    /// Its `Split`-only subset.
    pub refutation_cones_lost_split: u64,
    /// `refutation_span_unbounded`.
    pub refutation_span_unbounded: u64,
    /// `refutation_actuation_failed`.
    pub refutation_actuation_failed: u64,
    /// `action_query_budget_exhausted`.
    pub action_query_budget_exhausted: u64,
    /// `G6.2` violations.
    pub violations: usize,
    /// Ticks at which a waiting port gained structure or a law.
    pub grew_while_waiting: usize,
    /// Removal edits under the exclusion rule, per site; empty: not exercised.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removal_gate: Vec<RemovalSiteCounts>,
    /// Query tasks only: tests that received an index, per port.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query_tests_started: Vec<PortTests>,
    /// Stored counterexamples.
    pub counterexamples_stored: u64,
    /// Rejected candidates.
    pub counterexample_rejections: u64,
    /// Evicted entries.
    pub counterexample_buffer_evictions: u64,
    /// Largest MDL-flux conservation error.
    pub max_flux_mdl_err: f64,
    /// Largest energy-flux conservation error.
    pub max_energy_flux_err: f64,
}

/// Paired `I - comparator` losses; positive means `I` is worse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DiffStats {
    /// Mean.
    pub mean: f64,
    /// Median.
    pub median: f64,
    /// Largest difference.
    pub worst: f64,
    /// Seed of the largest difference.
    pub worst_seed: u64,
}

/// `I` against one comparator, on the seeds where the comparator ran.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedSummary {
    /// Comparator arm.
    pub comparator: String,
    /// Paired seeds.
    pub n: usize,
    /// `l_eval_causal` differences (`None` when `n == 0`).
    pub causal: Option<DiffStats>,
    /// `l_eval_passive` differences.
    pub passive: Option<DiffStats>,
    /// Mean `l_eval_causal` of the comparator over those seeds.
    pub comparator_mean_l_eval_causal: Option<f64>,
    /// This `X` schedule has the lowest mean `l_eval_causal` of the cell (picked after the fact).
    pub is_x_star: bool,
}

/// Active table of one `(task, k, regime)` cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveCellSummary {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Seeds `N`.
    pub seeds: usize,
    /// `k = 4`, `q = 0.025` (DR #70.9).
    pub non_gating: bool,
    /// Seeds whose twin held the spurious lock on `I`'s first probe tick (DR #70.14, #71.2).
    pub n_eligible: usize,
    /// The eligible seeds on which `I` acted.
    pub n_eligible_acted: usize,
    /// Seeds whose eligibility differs from the twin's `spurious_locked_pre_action`.
    pub eligibility_changed: Vec<u64>,
    /// Eligible seeds on which `I-Rand` acted before the twin's lock.
    pub rand_early_seeds: Vec<u64>,
    /// `G6.3b` on the eligible seeds, with and without `rand_early_seeds`.
    pub g63b: Vec<G63bPopulation>,
    /// The other seeds.
    pub spurious_absent: usize,
    /// Units to return to the Senior Scientist.
    pub early_actions: Vec<EarlyAction>,
    /// Every plan arm.
    pub arms: Vec<ArmSummary>,
    /// `I` and `I-Rand`.
    pub active_arms: Vec<ActiveArmSummary>,
    /// `I` against the twin (primary), `P-W`, `P-S(S-B)` and `I-Rand`.
    pub paired: Vec<PairedSummary>,
    /// `I` against every `X` schedule.
    pub versus_x: Vec<PairedSummary>,
}

/// `I` against `I-Rand` on one `G6.3b` population.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G63bPopulation {
    /// Whether the seeds where `I-Rand` acted before the twin's lock are dropped.
    pub without_rand_early: bool,
    /// `I`'s latency to the first target refutation.
    pub guided_latency: LatencySummary,
    /// `I-Rand`'s.
    pub random_latency: LatencySummary,
    /// Paired losses.
    pub paired: PairedSummary,
}

fn g63b_population(units: &[&ActiveSeedRecord], without_rand_early: bool) -> G63bPopulation {
    let latency = |of: fn(&ActiveSeedRecord) -> (&ActiveRecord, Option<u64>)| {
        let acted = units.iter().map(|&u| of(u));
        let acted: Vec<Option<u64>> = acted
            .filter(|(arm, _)| arm.first_action_tick.is_some())
            .map(|(_, latency)| latency)
            .collect();
        latency_summary(&acted)
    };
    let pairs: Vec<_> = units
        .iter()
        .map(|u| (u.seed, &u.guided.record, &u.random.record))
        .collect();
    G63bPopulation {
        without_rand_early,
        guided_latency: latency(|u| (&u.guided, u.guided_latency)),
        random_latency: latency(|u| (&u.random, u.random_latency)),
        paired: paired(RANDOM, &pairs),
    }
}

/// The `active` part of an `explore-m6` report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveReport {
    /// Consolidation is off in every arm (DR #70.18).
    pub promotions: String,
    /// Failed hard checks, one per unit, arm and check.
    pub hard_check_violations: Vec<String>,
    /// Per-cell tables.
    pub cells: Vec<ActiveCellSummary>,
    /// Raw active records, in the order of the report's `records`.
    pub records: Vec<ActiveSeedRecord>,
    /// Promotion-safety units (DR #70.18), apart from the census arms above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promotion_safety: Option<PromotionSafety>,
}

/// The consolidating arms of one `(task, k, regime, seed)` unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromotionSeedRecord {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Master seed.
    pub seed: u64,
    /// `S-A`, then `S-B`.
    pub runs: Vec<PromotionRun>,
}

/// One `(task, k, regime, schedule, arm)` of the promotion-safety units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromotionSummary {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// `S-A` or `S-B`.
    pub schedule: String,
    /// `P-S` (the twin) or `I`.
    pub arm: String,
    /// Units.
    pub runs: usize,
    /// Units that recovered the true mechanism.
    pub true_mechanism_recovered: usize,
    /// Summed promotion and gate counts.
    pub counts: PromotionCounts,
    /// `G6.2` violations.
    pub violations: usize,
    /// Ticks at which a waiting port grew.
    pub grew_while_waiting: usize,
    /// Refuting tests (`I` only).
    pub refutations: usize,
    /// `refutation_actuation_failed` (`I` only).
    pub refutation_actuation_failed: u64,
    /// Removal edits under the exclusion rule, per site (`I` only); empty: not exercised.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removal_gate: Vec<RemovalSiteCounts>,
}

/// The promotion-safety section of an active report.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromotionSafety {
    /// Per cell, schedule and arm.
    pub cells: Vec<PromotionSummary>,
    /// Raw records.
    pub records: Vec<PromotionSeedRecord>,
}

fn add_counts(sum: &mut PromotionCounts, c: &PromotionCounts) {
    sum.promotion_evaluations += c.promotion_evaluations;
    sum.promotion_evaluations_accepted += c.promotion_evaluations_accepted;
    sum.promotions_committed += c.promotions_committed;
    sum.gate_calls += c.gate_calls;
    sum.gate_calls_with_entry += c.gate_calls_with_entry;
    sum.gate_rejected_excluded += c.gate_rejected_excluded;
    sum.gate_rejected_pending += c.gate_rejected_pending;
    sum.gate_rejected_unpaid += c.gate_rejected_unpaid;
    sum.apply_budget_rejected += c.apply_budget_rejected;
    sum.apply_failed += c.apply_failed;
    sum.consolidation_budget_exhausted += c.consolidation_budget_exhausted;
}

impl PromotionSafety {
    /// Appends the units of one cell (same order every seed: `S-A`, `S-B`).
    pub fn push_cell(&mut self, records: Vec<PromotionSeedRecord>) {
        let Some(first) = records.first() else {
            return;
        };
        for (at, run) in first.runs.iter().enumerate() {
            let runs = || records.iter().filter_map(|r| r.runs.get(at));
            let summary = |arm: &str, units: Vec<(&ArmRecord, &PromotionAudit)>| {
                let mut counts = PromotionCounts::default();
                for (_, audit) in &units {
                    add_counts(&mut counts, &audit.counts);
                }
                PromotionSummary {
                    task: first.task.clone(),
                    width_bits: first.width_bits,
                    regime: first.regime.clone(),
                    schedule: run.schedule.clone(),
                    arm: arm.to_owned(),
                    runs: units.len(),
                    true_mechanism_recovered: units
                        .iter()
                        .filter(|u| u.0.true_mechanism_recovered)
                        .count(),
                    counts,
                    violations: units.iter().map(|u| u.1.violations.len()).sum(),
                    grew_while_waiting: units.iter().map(|u| u.1.grew_while_waiting.len()).sum(),
                    refutations: 0,
                    refutation_actuation_failed: 0,
                    removal_gate: Vec::new(),
                }
            };
            let twin = summary("P-S", runs().map(|r| (&r.twin, &r.twin_audit)).collect());
            let mut guided = summary(
                GUIDED,
                runs()
                    .map(|r| (&r.guided.record, &r.guided_audit))
                    .collect(),
            );
            guided.removal_gate = removal_totals(runs().map(|r| &r.guided));
            guided.refutations = runs().map(|r| r.guided.refutations.len()).sum();
            guided.refutation_actuation_failed =
                runs().map(|r| r.guided.refutation_actuation_failed).sum();
            self.cells.extend([twin, guided]);
        }
        self.records.extend(records);
    }
}

/// Failed hard checks of the promotion-safety units of one seed.
#[must_use]
pub fn promotion_hard_checks(unit: &PromotionSeedRecord, horizon: u64) -> Vec<String> {
    let mut failed = Vec::new();
    for run in &unit.runs {
        let mut fail = |arm: &str, check: &str| {
            failed.push(format!(
                "{}/k{}/{} seed={} arm={arm}({}) consolidating: {check}",
                unit.task, unit.width_bits, unit.regime, unit.seed, run.schedule
            ));
        };
        if run.twin.sprout_blocked_max_nodes > 0 {
            fail("P-S", "sprout_blocked_max_nodes");
        }
        if run.guided.record.rollout_env != run.twin.rollout_env {
            fail(GUIDED, "rollout_env");
        }
        if run.twin_substrate_ticks != horizon {
            fail("P-S", "substrate_ticks");
        }
        if !run.twin_audit.violations.is_empty() {
            fail("P-S", "g6.2_violations");
        }
        if !run.guided_audit.violations.is_empty() {
            fail(GUIDED, "g6.2_violations");
        }
        if !run.twin_audit.grew_while_waiting.is_empty() {
            fail("P-S", "grew_while_waiting");
        }
        if !run.guided_audit.grew_while_waiting.is_empty() {
            fail(GUIDED, "grew_while_waiting");
        }
        for check in active_checks(
            &run.guided,
            run.twin_substrate_ticks,
            Some(run.twin.total_node_evals),
            horizon,
        ) {
            fail(GUIDED, check);
        }
    }
    failed
}

impl Default for ActiveReport {
    fn default() -> Self {
        Self {
            promotions: "not exercised".to_owned(),
            hard_check_violations: Vec::new(),
            cells: Vec::new(),
            records: Vec::new(),
            promotion_safety: None,
        }
    }
}

impl ActiveReport {
    /// Appends one cell and runs its hard checks against the horizon `T`.
    pub fn push_cell(
        &mut self,
        summary: ActiveCellSummary,
        passive: &[SeedRecord],
        active: Vec<ActiveSeedRecord>,
        horizon: u64,
    ) {
        for (record, unit) in passive.iter().zip(&active) {
            self.hard_check_violations
                .extend(hard_checks(record, unit, horizon));
        }
        self.cells.push(summary);
        self.records.extend(active);
    }
}

/// Failed hard checks of one unit.
#[must_use]
pub fn hard_checks(passive: &SeedRecord, unit: &ActiveSeedRecord, horizon: u64) -> Vec<String> {
    let mut failed = Vec::new();
    let mut fail = |arm: &str, check: &str| {
        failed.push(format!(
            "{}/k{}/{} seed={} arm={arm}: {check}",
            unit.task, unit.width_bits, unit.regime, unit.seed
        ));
    };
    for arm in passive_records(passive) {
        if arm.sprout_blocked_max_nodes > 0 {
            fail(&arm.arm, "sprout_blocked_max_nodes");
        }
    }
    // Under queries (`C4`) a mismatch is reported, not failed (DR #71.3).
    if unit.task != "C4" {
        for arm in rollout_mismatches(passive, &[&unit.guided.record, &unit.random.record]) {
            fail(arm, "rollout_env");
        }
    }
    let twin_evals = arm_of(passive, TWIN).map(|t| t.total_node_evals);
    for arm in [&unit.guided, &unit.random] {
        let label = arm.record.arm.as_str();
        for check in active_checks(arm, unit.twin_substrate_ticks, twin_evals, horizon) {
            fail(label, check);
        }
        if unit.task == "C3"
            && unit.regime == M6Regime::Clean.label()
            && !arm.refutations.is_empty()
        {
            fail(label, "clean_c3_refutation");
        }
    }
    failed
}

/// Every passive, `X` and diagnostic record of a unit.
fn passive_records(unit: &SeedRecord) -> impl Iterator<Item = &ArmRecord> {
    let arms = unit.passive_arms.iter().chain(&unit.x_arms);
    arms.chain(&unit.x_db_rotated)
}

/// `DR #71.4`: the test index of a port never restarts within a unit.
fn test_indices_increase(refuted: impl IntoIterator<Item = (u16, u32)>) -> bool {
    let mut last = BTreeMap::new();
    refuted.into_iter().all(|(port, index)| {
        let previous = last.insert(port, index);
        previous.is_none_or(|p| p < index)
    })
}

/// Failed checks of one active arm against its twin.
fn active_checks(
    arm: &ActiveRecord,
    twin_substrate_ticks: u64,
    twin_evals: Option<u64>,
    horizon: u64,
) -> Vec<&'static str> {
    let mut failed = Vec::new();
    if arm.record.sprout_blocked_max_nodes > 0 {
        failed.push("sprout_blocked_max_nodes");
    }
    if arm.pre_action_digest_identical == Some(false) {
        failed.push("pre_action_digest_identical");
    }
    if arm.probe_digest_identical == Some(false) {
        failed.push("probe_digest_identical");
    }
    if arm.substrate_ticks != twin_substrate_ticks || arm.substrate_ticks != horizon {
        failed.push("substrate_ticks");
    }
    if twin_evals.is_none_or(|t| arm.record.total_node_evals > t) {
        failed.push("node_evals_above_twin");
    }
    // A non-finite error fails too.
    let errors = [
        arm.flux_mdl_err_bits_per_symbol,
        arm.energy_flux_err_bits_per_symbol,
    ];
    if !errors.iter().all(|&e| e <= CONSERVATION_TOLERANCE) {
        failed.push("conservation");
    }
    if !arm.violations.is_empty() {
        failed.push("g6.2_violations");
    }
    if !arm.grew_while_waiting.is_empty() {
        failed.push("grew_while_waiting");
    }
    if arm.counterexample_buffer_evictions > 0 {
        failed.push("counterexample_buffer_evictions");
    }
    if arm.refutation_cones_lost_split > 0 {
        failed.push("refutation_cones_lost_split");
    }
    let indices = arm.refuted_cones.iter().map(|c| (c.port, c.test_index));
    if !test_indices_increase(indices) {
        failed.push("test_index_not_increasing");
    }
    failed
}

fn arm_of<'a>(record: &'a SeedRecord, label: &str) -> Option<&'a ArmRecord> {
    let mut arms = record.passive_arms.iter().chain(&record.x_arms);
    arms.find(|a| a.arm == label)
}

fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len().max(1) as f64
}

/// Median of an ascending slice.
fn median(sorted: &[f64]) -> Option<f64> {
    let n = sorted.len();
    (n > 0).then(|| f64::midpoint(sorted[(n - 1) / 2], sorted[n / 2]))
}

fn arm_summary(label: &str, arms: &[&ArmRecord]) -> ArmSummary {
    let mut cliff = CliffCountersSummary::default();
    for arm in arms {
        cliff.accumulate(&arm.cliff);
    }
    let ticks: Vec<u64> = arms.iter().map(|a| a.wake_ticks).collect();
    let floats = |f: fn(&ArmRecord) -> f64| arms.iter().map(|a| f(a)).collect::<Vec<_>>();
    ArmSummary {
        arm: label.to_owned(),
        runs: arms.len(),
        final_sensitive_to_a: arms.iter().filter(|a| a.final_sensitive_to_a).count(),
        true_mechanism_recovered: arms.iter().filter(|a| a.true_mechanism_recovered).count(),
        mean_causal_regret: mean(&floats(|a| a.causal_regret_vs_oracle)),
        mean_l_eval_causal: mean(&floats(|a| a.l_eval_causal)),
        wake_ticks: TickStats {
            mean: ticks.iter().sum::<u64>() as f64 / ticks.len().max(1) as f64,
            min: ticks.iter().copied().min().unwrap_or(0),
            max: ticks.iter().copied().max().unwrap_or(0),
        },
        cliff,
    }
}

fn latency_summary(acted: &[Option<u64>]) -> LatencySummary {
    let mut ranked: Vec<f64> = acted
        .iter()
        .map(|l| l.map_or(f64::INFINITY, |t| t as f64))
        .collect();
    ranked.sort_by(f64::total_cmp);
    let observed: Vec<u64> = acted.iter().copied().flatten().collect();
    LatencySummary {
        observed: observed.len(),
        censored: acted.len() - observed.len(),
        median: median(&ranked).filter(|m| m.is_finite()),
        max_observed: observed.into_iter().max(),
    }
}

fn active_summary(
    label: &str,
    target: u16,
    channels: u16,
    units: &[(&ActiveRecord, Option<u64>)],
) -> ActiveArmSummary {
    let arms = || units.iter().map(|&(arm, _)| arm);
    let idle = || arms().filter(|a| a.interventional_ticks == 0);
    let no_budget = |a: &&ActiveRecord| a.action_query_budget_exhausted > 0;
    let on = |a: &ActiveRecord, port: u16| a.refutations.iter().filter(|r| r.0 == port).count();
    let ports = (0..channels)
        .filter_map(|port| {
            let bits = arms()
                .flat_map(|a| &a.min_tested_hypothesis_bits)
                .filter(|&&(p, _)| p == port)
                .map(|&(_, bits)| bits)
                .min_by(f64::total_cmp);
            let refutations = arms().map(|a| on(a, port)).sum();
            (bits.is_some() || refutations > 0).then(|| PortSummary {
                port,
                refutations,
                units: arms().filter(|a| on(a, port) > 0).count(),
                min_tested_bits: bits,
                false_refutation_bound: bits.map(|b| (-b).exp2()),
            })
        })
        .collect();
    let acted: Vec<Option<u64>> = units
        .iter()
        .filter(|(arm, _)| arm.first_action_tick.is_some())
        .map(|&(_, latency)| latency)
        .collect();
    let sum = |f: fn(&ActiveRecord) -> u64| arms().map(f).sum();
    let max = |f: fn(&ActiveRecord) -> f64| arms().map(f).fold(0.0, f64::max);
    let started = |a: &ActiveRecord, port: u16| -> u64 {
        let of_port = a.query_tests_started.iter().filter(|t| t.0 == port);
        of_port.map(|t| u64::from(t.1)).sum()
    };
    let query_tests_started = (0..channels)
        .filter(|&port| arms().any(|a| a.query_tests_started.iter().any(|t| t.0 == port)))
        .map(|port| PortTests {
            port,
            tests: arms().map(|a| started(a, port)).sum(),
            units: arms().filter(|a| started(a, port) > 0).count(),
        })
        .collect();
    ActiveArmSummary {
        arm: label.to_owned(),
        query_tests_started,
        target_refuted_units: arms().filter(|a| on(a, target) > 0).count(),
        target_refutations: arms().map(|a| on(a, target)).sum(),
        not_probed_no_lock: idle().filter(|a| !no_budget(a) && !a.port_locked).count(),
        not_probed_no_budget: idle().filter(no_budget).count(),
        not_probed_other: idle().filter(|a| !no_budget(a) && a.port_locked).count(),
        latency: latency_summary(&acted),
        ports,
        refutation_cones_lost: sum(|a| a.refutation_cones_lost),
        refutation_cones_lost_split: sum(|a| a.refutation_cones_lost_split),
        refutation_span_unbounded: sum(|a| a.refutation_span_unbounded),
        refutation_actuation_failed: sum(|a| a.refutation_actuation_failed),
        action_query_budget_exhausted: sum(|a| a.action_query_budget_exhausted),
        violations: arms().map(|a| a.violations.len()).sum(),
        grew_while_waiting: arms().map(|a| a.grew_while_waiting.len()).sum(),
        removal_gate: removal_totals(arms()),
        counterexamples_stored: sum(|a| a.counterexamples_stored),
        counterexample_rejections: sum(|a| a.counterexample_rejections),
        counterexample_buffer_evictions: sum(|a| a.counterexample_buffer_evictions),
        max_flux_mdl_err: max(|a| a.flux_mdl_err_bits_per_symbol),
        max_energy_flux_err: max(|a| a.energy_flux_err_bits_per_symbol),
    }
}

/// Removal-gate counts of `arms`, summed per site.
fn removal_totals<'a>(arms: impl Iterator<Item = &'a ActiveRecord>) -> Vec<RemovalSiteCounts> {
    let mut sites = BTreeMap::<&str, RemovalSiteCounts>::new();
    for counts in arms.flat_map(|a| &a.removal_gate) {
        let total = sites
            .entry(&counts.site)
            .or_insert_with(|| RemovalSiteCounts {
                site: counts.site.clone(),
                ..RemovalSiteCounts::default()
            });
        total.judged += counts.judged;
        total.remnants_removed += counts.remnants_removed;
        total.deferred_pending += counts.deferred_pending;
        total.removal_gate_unpaid += counts.removal_gate_unpaid;
    }
    sites.into_values().collect()
}

/// `I - comparator` over `(seed, I, comparator)` triples.
fn paired(comparator: &str, pairs: &[(u64, &ArmRecord, &ArmRecord)]) -> PairedSummary {
    let stats = |loss: fn(&ArmRecord) -> f64| {
        let diffs: Vec<(f64, u64)> = pairs
            .iter()
            .map(|&(seed, i, other)| (loss(i) - loss(other), seed))
            .collect();
        let worst = diffs.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))?;
        let mut values: Vec<f64> = diffs.iter().map(|d| d.0).collect();
        values.sort_by(f64::total_cmp);
        Some(DiffStats {
            mean: mean(&values),
            median: median(&values)?,
            worst: worst.0,
            worst_seed: worst.1,
        })
    };
    let causal: Vec<f64> = pairs.iter().map(|p| p.2.l_eval_causal).collect();
    PairedSummary {
        comparator: comparator.to_owned(),
        n: pairs.len(),
        causal: stats(|a| a.l_eval_causal),
        passive: stats(|a| a.l_eval_passive),
        comparator_mean_l_eval_causal: (!causal.is_empty()).then(|| mean(&causal)),
        is_x_star: false,
    }
}

/// Active table of one cell; `passive` and `active` hold the same seeds in the same order.
#[must_use]
pub fn summarize_active(
    spec: ActionTaskSpec,
    passive: &[SeedRecord],
    active: &[ActiveSeedRecord],
) -> ActiveCellSummary {
    let n = passive.len();
    let units = || passive.iter().zip(active);
    let eligible: Vec<&ActiveSeedRecord> = active.iter().filter(|u| u.guided.eligible).collect();
    let n_eligible = eligible.len();
    let eligibility_changed = units()
        .filter(|(record, unit)| {
            let old = arm_of(record, TWIN).is_some_and(|a| a.spurious_locked_pre_action);
            old != unit.guided.eligible
        })
        .map(|(_, unit)| unit.seed)
        .collect();
    let rand_early_seeds: Vec<u64> = units()
        .filter(|(record, unit)| {
            let lock = arm_of(record, TWIN).and_then(|a| a.t_lock_trigger);
            let early = unit.random.first_action_tick;
            unit.guided.eligible && early.zip(lock).is_some_and(|(tick, t)| tick <= t)
        })
        .map(|(_, unit)| unit.seed)
        .collect();
    let without: Vec<&ActiveSeedRecord> = eligible
        .iter()
        .copied()
        .filter(|u| !rand_early_seeds.contains(&u.seed))
        .collect();
    let g63b = vec![
        g63b_population(&eligible, false),
        g63b_population(&without, true),
    ];
    let n_eligible_acted = eligible
        .iter()
        .filter(|u| u.guided.first_action_tick.is_some())
        .count();
    let early_actions = units()
        .flat_map(|(record, unit)| {
            let lock = arm_of(record, TWIN).and_then(|a| a.t_lock_trigger);
            [&unit.guided, &unit.random]
                .into_iter()
                .filter_map(move |arm| {
                    let tick = arm.first_action_tick?;
                    lock.is_none_or(|t| tick <= t).then(|| EarlyAction {
                        seed: unit.seed,
                        arm: arm.record.arm.clone(),
                        first_action_tick: tick,
                        twin_t_lock_trigger: lock,
                    })
                })
        })
        .collect();

    let schedules: Vec<&str> = XSchedule::for_kind(spec.kind)
        .iter()
        .map(|s| s.label())
        .collect();
    let labels = [WAKE, TWIN, SLEEP_B].into_iter().chain(schedules.clone());
    let mut arms: Vec<ArmSummary> = labels
        .map(|label| {
            let found: Vec<&ArmRecord> = passive.iter().filter_map(|r| arm_of(r, label)).collect();
            arm_summary(label, &found)
        })
        .collect();
    let guided: Vec<&ArmRecord> = active.iter().map(|u| &u.guided.record).collect();
    let random: Vec<&ArmRecord> = active.iter().map(|u| &u.random.record).collect();
    arms.push(arm_summary(GUIDED, &guided));
    arms.push(arm_summary(RANDOM, &random));

    let target = spec.kind.target_port();
    let channels = spec.kind.channels();
    let i: Vec<_> = active
        .iter()
        .map(|u| (&u.guided, u.guided_latency))
        .collect();
    let rand: Vec<_> = active
        .iter()
        .map(|u| (&u.random, u.random_latency))
        .collect();
    let active_arms = vec![
        active_summary(GUIDED, target, channels, &i),
        active_summary(RANDOM, target, channels, &rand),
    ];

    let against = |label: &str| {
        let pairs: Vec<_> = units()
            .filter_map(|(record, unit)| {
                let other = if label == RANDOM {
                    Some(&unit.random.record)
                } else {
                    arm_of(record, label)
                };
                other.map(|other| (unit.seed, &unit.guided.record, other))
            })
            .collect();
        paired(label, &pairs)
    };
    let paired_rows = [TWIN, WAKE, SLEEP_B, RANDOM].map(against).to_vec();
    let mut versus_x: Vec<PairedSummary> = schedules.into_iter().map(against).collect();
    let star = versus_x
        .iter()
        .enumerate()
        .filter_map(|(at, x)| x.comparator_mean_l_eval_causal.map(|m| (at, m)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((at, _)) = star {
        versus_x[at].is_x_star = true;
    }

    ActiveCellSummary {
        task: spec.kind.id().to_owned(),
        width_bits: spec.width.bits(),
        regime: spec.regime.label().to_owned(),
        seeds: n,
        non_gating: spec.width.bits() == 4 && spec.regime == M6Regime::NoisyHigh,
        n_eligible,
        n_eligible_acted,
        eligibility_changed,
        rand_early_seeds,
        g63b,
        spurious_absent: n - n_eligible,
        early_actions,
        arms,
        active_arms,
        paired: paired_rows,
        versus_x,
    }
}

/// One binding-trace line per unit and arm, in report order.
#[must_use]
pub fn binding_trace_records(report: &M6ExploreReport) -> Vec<BindingTraceRecord> {
    let Some(active) = &report.active else {
        return Vec::new();
    };
    let consolidating = active.promotion_safety.iter().flat_map(|p| &p.records);
    unit_trace_lines(
        EXPLORE_M6_SUITE_ID,
        report.records.iter().zip(&active.records),
        consolidating,
    )
}

/// The binding-trace lines of `suite`: every arm of each unit, then the consolidating arms.
#[must_use]
pub fn unit_trace_lines<'a>(
    suite: &'static str,
    units: impl IntoIterator<Item = (&'a SeedRecord, &'a ActiveSeedRecord)>,
    consolidating: impl IntoIterator<Item = &'a PromotionSeedRecord>,
) -> Vec<BindingTraceRecord> {
    let mut lines = Vec::new();
    for (passive, unit) in units {
        let regime = gate_regime(&unit.regime);
        let arms = passive_records(passive);
        for arm in arms.chain([&unit.guided.record, &unit.random.record]) {
            let task = format!("{}/k{}/{}", unit.task, unit.width_bits, unit.regime);
            lines.push(trace_line(
                suite,
                arm,
                arm.arm.clone(),
                task,
                regime,
                unit.seed,
            ));
        }
    }
    for unit in consolidating {
        let regime = gate_regime(&unit.regime);
        let task = format!("{}/k{}/{}", unit.task, unit.width_bits, unit.regime);
        for run in &unit.runs {
            for arm in [&run.twin, &run.guided.record] {
                let label = format!("{}+consolidation({})", arm.arm, run.schedule);
                lines.push(trace_line(
                    suite,
                    arm,
                    label,
                    task.clone(),
                    regime,
                    unit.seed,
                ));
            }
        }
    }
    lines
}

fn gate_regime(label: &str) -> GateRegime {
    if label == M6Regime::Clean.label() {
        GateRegime::Clean
    } else {
        GateRegime::Noisy
    }
}

fn trace_line(
    suite: &'static str,
    arm: &ArmRecord,
    label: String,
    task: String,
    regime: GateRegime,
    seed: u64,
) -> BindingTraceRecord {
    let outcome = if arm.sprout_blocked_max_nodes > 0 {
        "excluded"
    } else if arm.true_mechanism_recovered {
        "pass"
    } else {
        "fail"
    };
    BindingTraceRecord {
        suite,
        gate: label.clone(),
        task,
        regime: Some(regime),
        seed: Some(seed),
        arm: Some(label),
        outcome,
        solved: arm.true_mechanism_recovered,
        counters: BindingCounters::from_cliff(&arm.cliff, None),
        arms: Vec::new(),
    }
}

/// Writes [`binding_trace_records`] as JSON lines.
///
/// # Errors
///
/// Returns a message if the file cannot be written.
pub fn write_binding_trace(report: &M6ExploreReport, path: &Path) -> Result<(), String> {
    write_trace_lines(&binding_trace_records(report), path)
}

/// Writes binding-trace lines as JSON lines.
///
/// # Errors
///
/// Returns a message if the file cannot be written.
pub fn write_trace_lines(lines: &[BindingTraceRecord], path: &Path) -> Result<(), String> {
    let mut buf = String::new();
    for record in lines {
        let line = serde_json::to_string(record)
            .map_err(|err| format!("binding trace serialize error: {err}"))?;
        buf.push_str(&line);
        buf.push('\n');
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed creating binding trace dir: {err}"))?;
    }
    fs::write(path, buf)
        .map_err(|err| format!("failed writing binding trace {}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_or_restarted_test_index_fails_per_port() {
        assert!(test_indices_increase([(0, 1), (1, 1), (0, 2)]));
        assert!(!test_indices_increase([(0, 1), (0, 1)]));
        assert!(!test_indices_increase([(0, 2), (1, 3), (0, 1)]));
    }

    #[test]
    fn a_planted_accounting_mismatch_shows_in_either_direction() {
        let balanced = PromotionCounts {
            gate_calls: 6,
            promotions_committed: 1,
            gate_rejected_excluded: 1,
            gate_rejected_pending: 1,
            gate_rejected_unpaid: 1,
            apply_budget_rejected: 1,
            apply_failed: 1,
            ..PromotionCounts::default()
        };
        assert_eq!(balanced.unaccounted(), 0);
        for gate_calls in [5, 7] {
            let planted = PromotionCounts {
                gate_calls,
                ..balanced
            };
            assert_eq!(planted.unaccounted(), 1);
        }
    }

    #[test]
    fn latency_converts_tick_bases_and_is_right_censored() {
        // A refutation at observed tick 9 is wake tick 10: the tick of the first action.
        assert_eq!(refutation_latency(Some(10), &[(1, 9)], 1), Some(0));
        assert_eq!(
            refutation_latency(Some(10), &[(0, 9), (1, 30), (1, 14)], 1),
            Some(5)
        );
        assert_eq!(refutation_latency(Some(10), &[(0, 20)], 1), None);
        assert_eq!(refutation_latency(None, &[], 1), None);
        let summary = latency_summary(&[Some(3), None, Some(5)]);
        assert_eq!((summary.observed, summary.censored), (2, 1));
        assert_eq!(summary.median, Some(5.0));
        assert_eq!(latency_summary(&[Some(3), None]).median, None);
    }
}
