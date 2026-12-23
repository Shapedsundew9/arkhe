//! Phase 4a active census summaries (M6 plan §2.2(2), DR #70.14, #70.18, #70.19): per-cell
//! tables, hard checks and the binding trace. Exploratory: nothing here gates.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::CliffCountersSummary;
use crate::harness::action_runner::{ActiveRecord, ActiveUnit, ArmRecord, SeedRecord};
use crate::harness::action_tasks::{ActionTaskSpec, M6Regime, XSchedule};
use crate::harness::m6_explore::{EXPLORE_M6_SUITE_ID, M6ExploreReport};
use crate::harness::study::{BindingCounters, BindingTraceRecord};
use crate::stats::GateRegime;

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
    /// Seeds whose twin holds `spurious_locked_pre_action` (DR #70.14).
    pub n_eligible: usize,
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
}

impl Default for ActiveReport {
    fn default() -> Self {
        Self {
            promotions: "not exercised".to_owned(),
            hard_check_violations: Vec::new(),
            cells: Vec::new(),
            records: Vec::new(),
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
    for arm in passive.passive_arms.iter().chain(&passive.x_arms) {
        if arm.sprout_blocked_max_nodes > 0 {
            fail(&arm.arm, "sprout_blocked_max_nodes");
        }
    }
    let twin = arm_of(passive, TWIN);
    for arm in [&unit.guided, &unit.random] {
        let label = arm.record.arm.as_str();
        if arm.record.sprout_blocked_max_nodes > 0 {
            fail(label, "sprout_blocked_max_nodes");
        }
        if arm.pre_action_digest_identical == Some(false) {
            fail(label, "pre_action_digest_identical");
        }
        if arm.substrate_ticks != unit.twin_substrate_ticks || arm.substrate_ticks != horizon {
            fail(label, "substrate_ticks");
        }
        if twin.is_none_or(|t| arm.record.total_node_evals > t.total_node_evals) {
            fail(label, "node_evals_above_twin");
        }
        // A non-finite error fails too.
        let errors = [
            arm.flux_mdl_err_bits_per_symbol,
            arm.energy_flux_err_bits_per_symbol,
        ];
        if !errors.iter().all(|&e| e <= CONSERVATION_TOLERANCE) {
            fail(label, "conservation");
        }
        if arm.counterexample_buffer_evictions > 0 {
            fail(label, "counterexample_buffer_evictions");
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
    ActiveArmSummary {
        arm: label.to_owned(),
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
        counterexamples_stored: sum(|a| a.counterexamples_stored),
        counterexample_rejections: sum(|a| a.counterexample_rejections),
        counterexample_buffer_evictions: sum(|a| a.counterexample_buffer_evictions),
        max_flux_mdl_err: max(|a| a.flux_mdl_err_bits_per_symbol),
        max_energy_flux_err: max(|a| a.energy_flux_err_bits_per_symbol),
    }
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
    let n_eligible = passive
        .iter()
        .filter(|r| arm_of(r, TWIN).is_some_and(|a| a.spurious_locked_pre_action))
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
    let mut lines = Vec::new();
    for (passive, unit) in report.records.iter().zip(&active.records) {
        let regime = if unit.regime == M6Regime::Clean.label() {
            GateRegime::Clean
        } else {
            GateRegime::Noisy
        };
        let arms = passive.passive_arms.iter().chain(&passive.x_arms);
        for arm in arms.chain([&unit.guided.record, &unit.random.record]) {
            let outcome = if arm.sprout_blocked_max_nodes > 0 {
                "excluded"
            } else if arm.true_mechanism_recovered {
                "pass"
            } else {
                "fail"
            };
            lines.push(BindingTraceRecord {
                suite: EXPLORE_M6_SUITE_ID,
                gate: arm.arm.clone(),
                task: format!("{}/k{}/{}", unit.task, unit.width_bits, unit.regime),
                regime: Some(regime),
                seed: Some(unit.seed),
                arm: Some(arm.arm.clone()),
                outcome,
                solved: arm.true_mechanism_recovered,
                counters: BindingCounters::from_cliff(&arm.cliff, None),
                arms: Vec::new(),
            });
        }
    }
    lines
}

/// Writes [`binding_trace_records`] as JSON lines.
///
/// # Errors
///
/// Returns a message if the file cannot be written.
pub fn write_binding_trace(report: &M6ExploreReport, path: &Path) -> Result<(), String> {
    let mut buf = String::new();
    for record in binding_trace_records(report) {
        let line = serde_json::to_string(&record)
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
