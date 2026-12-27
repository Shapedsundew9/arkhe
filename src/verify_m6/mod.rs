//! Milestone M6 confirmatory verification (`arkhe verify-m6`, `DR #71`).
//!
//! Evaluates `G6.1`-`G6.4` (`M6a`: `C1`, `C2`, `C3`) as locked, and holds the holdout shape of
//! the suite and its seed guard: `M6_Holdout` (`60_400..=60_499`) is sealed (`DR #71`), and
//! every `--holdout` request is refused.

pub mod controls;
pub mod eval;
pub mod gates;
mod paired_audit;
pub mod registry;
pub mod witness;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::env::interactive_tasks::M6Generator;
use crate::harness::action_runner::{ArmRecord, SeedRecord};
use crate::harness::bank_exec::ExploreRuntimeProjection;
use crate::harness::bank_exec::build_runtime_projection;
use crate::harness::event_table::{EventRun, EventTable, passive_periods};
use crate::harness::m6_active::{
    ActiveCellSummary, ActiveSeedRecord, PromotionSafety, PromotionSeedRecord, unit_trace_lines,
    write_trace_lines,
};
use crate::rng::SeedBank;
use crate::stats::check_milestone_seed_range;
use crate::structural::growth::LAG_SITE_KEYS;

pub use controls::{M6ControlCheck, run_m6_controls};
pub use eval::{M6Cell, M6Dataset};
pub use gates::{CellReport, GateReport, PromotionExercise, Verdict};
pub use registry::VERIFY_M6_SUITE_ID;

/// Exact single-shot M6 holdout seed offset (`60_400..=60_499`, `DR #71`).
pub const M6_HOLDOUT_SEED_OFFSET: u64 = 60_400;
/// Exact single-shot M6 holdout seeds per bank (`20`).
pub const M6_HOLDOUT_SEEDS_PER_BANK: usize = 20;
/// Exact single-shot M6 holdout bank count (`5`).
pub const M6_HOLDOUT_BANKS_COUNT: usize = 5;

/// Validates seed range and bank parameters for `verify-m6`.
///
/// The M6 holdout is sealed (`DR #71`): every `--holdout` request is refused.
///
/// # Errors
///
/// Returns a descriptive error string on any holdout/slice violation or invalid `seeds`/`banks`.
pub fn check_verify_m6_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
) -> Result<(), String> {
    if seeds == 0 || banks == 0 {
        return Err("verify-m6 requires seeds >= 1 and banks >= 1".to_owned());
    }
    let span_u128 = u128::from(seeds as u64).saturating_mul(u128::from(banks as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_milestone_seed_range("verify-m6", seed_offset, span, allow_holdout)?;
    if allow_holdout
        && (seed_offset, seeds, banks)
            != (
                M6_HOLDOUT_SEED_OFFSET,
                M6_HOLDOUT_SEEDS_PER_BANK,
                M6_HOLDOUT_BANKS_COUNT,
            )
    {
        return Err(format!(
            "refusing --holdout under verify-m6 with seed_offset={seed_offset}, seeds={seeds}, banks={banks}: --holdout is restricted to the exact single-shot M6 holdout bank (--seed-offset {M6_HOLDOUT_SEED_OFFSET} --seeds {M6_HOLDOUT_SEEDS_PER_BANK} --banks {M6_HOLDOUT_BANKS_COUNT})"
        ));
    }
    Ok(())
}

/// Level 1 choices; rulings win over them.
const LEVEL_1_CHOICES: &[&str] = &[
    "G6.3a and G6.3b superiority use the full k1, k2 Holm families (12 Clean, 24 Noisy); k4 cells form their own, characterisation families.",
    "G6.3a passive non-inferiority: Clean family M = 4 (C1, C2 by k1, k2), gated only on C2. Rate audits hold only gated cells.",
    "G6.3b uses all seeds, latency right-censored at the 2,000-tick horizon.",
    "An exact law in Clean is one whose replay has passive matches equal to its do-ticks.",
    "ADV-ACT-5 (F1) holds if every Clean C1/C2 cell has a passive twin with the spurious lock.",
    "G6.2a gates every exact clause on every cell; G6.2b reports promotion judgements and exclusions per cell and never gates.",
    "g61_observation_first_violations counts probes whose tested port held no evidence lock before planning, plus active arms that acted on tick 0.",
    "No C4 units and no g65_* keys: G6.5 is in M6b (71.11).",
];

/// Census and consolidating tables of the run, with no threshold.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M6Characterisation {
    /// Per-cell arm tables.
    pub cells: Vec<ActiveCellSummary>,
    /// Promotion units per cell, schedule and arm.
    pub promotion: PromotionSafety,
}

/// Full `verify-m6` report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M6VerificationReport {
    /// Suite id.
    pub suite: String,
    /// Build.
    pub provenance: BuildProvenance,
    /// First master seed.
    pub seed_offset: u64,
    /// Seeds per bank.
    pub seeds_per_bank: usize,
    /// Banks.
    pub banks: usize,
    /// `banks * seeds_per_bank`.
    pub total_seeds: usize,
    /// Substrate-tick horizon per arm.
    pub horizon: u64,
    /// Threads used.
    pub threads_used: usize,
    /// Wall-clock seconds.
    pub wall_clock_seconds: f64,
    /// Projection for 20 seeds.
    pub runtime_projection: ExploreRuntimeProjection,
    /// Level 1 choices.
    pub configuration: Vec<String>,
    /// Whether every gate is "passed".
    pub passed: bool,
    /// The gates.
    pub gates: Vec<GateReport>,
    /// `G6.2b`: per promotion cell, outside the gates and `passed`.
    pub g62b: Vec<PromotionExercise>,
    /// `G6.2a` controls.
    pub controls: Vec<M6ControlCheck>,
    /// Whether a Clean seed of `C2` or `C3` failed (71.14, 71.18).
    pub stop_rule_triggered: bool,
    /// The failing seeds.
    pub stop_rule_failures: Vec<String>,
    /// Event-driven search per family, arm, task and port (DR #74 D4), report only; absent
    /// while the switch is off. Arms are not summed: some are forks of others.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Nonzero binding counters; Level 2 rules on them.
    pub bindings_requiring_disposition: BTreeMap<String, u64>,
    /// Units with a nonzero `consolidation_budget_exhausted`, per `task/k/regime/schedule/arm`.
    pub consolidation_exhausted_units: BTreeMap<String, u64>,
    /// Tables.
    pub characterisation: M6Characterisation,
    /// Passive and `X` records.
    pub records: Vec<SeedRecord>,
    /// `I` and `I-Rand` records.
    pub active_records: Vec<ActiveSeedRecord>,
    /// Consolidating records.
    pub promotion_records: Vec<PromotionSeedRecord>,
}

impl M6VerificationReport {
    /// Sum of the ledger node evaluations over every arm record. A forked arm's ledger starts as a
    /// copy of its parent's, so the shared prefix counts once per arm.
    #[must_use]
    pub fn arm_ledger_node_evals(&self) -> u64 {
        let passive = self.records.iter().flat_map(|u| {
            let arms = u.passive_arms.iter().chain(&u.x_arms);
            arms.chain(&u.x_db_rotated)
        });
        let active = self
            .active_records
            .iter()
            .flat_map(|u| [&u.guided.record, &u.random.record]);
        let promotion = self
            .promotion_records
            .iter()
            .flat_map(|u| &u.runs)
            .flat_map(|r| [&r.twin, &r.guided.record]);
        passive
            .chain(active)
            .chain(promotion)
            .map(|arm| arm.total_node_evals)
            .sum()
    }
}

/// The lock-guard counters of one arm's own trigger. Those of its suspension locks are in the
/// arm's cliff summary (DR #74 D4).
fn lock_guard(arm: &ArmRecord) -> [(&'static str, u64); 2] {
    [
        ("lock_guard_short_buffer", arm.lock_guard_short_buffer),
        (
            "lock_blocked_by_growth_guard",
            arm.lock_blocked_by_growth_guard,
        ),
    ]
}

/// Binding counters of the run that are nonzero, over every arm.
fn bindings(data: &M6Dataset) -> BTreeMap<String, u64> {
    let mut cliff = CliffCountersSummary::default();
    let mut extra = BTreeMap::<&str, u64>::new();
    let mut add = |key, n: u64| *extra.entry(key).or_default() += n;
    for cell in &data.cells {
        for unit in &cell.passive {
            let arms = unit.passive_arms.iter().chain(&unit.x_arms);
            for arm in arms.chain(&unit.x_db_rotated) {
                cliff.accumulate(&arm.cliff);
                for (key, n) in lock_guard(arm) {
                    add(key, n);
                }
                add(
                    "consolidation_budget_exhausted",
                    arm.consolidation_budget_exhausted,
                );
            }
        }
        let census = cell.active.iter().flat_map(|u| [&u.guided, &u.random]);
        let runs = cell.promotion.iter().flat_map(|u| &u.runs);
        for arm in census.chain(runs.clone().map(|r| &r.guided)) {
            cliff.accumulate(&arm.record.cliff);
            for (key, n) in lock_guard(&arm.record) {
                add(key, n);
            }
            add("refutation_cones_lost", arm.refutation_cones_lost);
            add(
                "action_query_budget_exhausted",
                arm.action_query_budget_exhausted,
            );
        }
        for run in runs {
            cliff.accumulate(&run.twin.cliff);
            for (key, n) in lock_guard(&run.twin) {
                add(key, n);
            }
            for audit in [&run.twin_audit, &run.guided_audit] {
                let c = audit.counts;
                add(
                    "consolidation_budget_exhausted",
                    c.consolidation_budget_exhausted,
                );
                add("gate_rejected_unpaid", c.gate_rejected_unpaid);
                add("promotion_apply_budget_rejected", c.apply_budget_rejected);
                add("promotion_apply_failed", c.apply_failed);
            }
        }
    }
    let mut out: BTreeMap<String, u64> =
        extra.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    if let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(cliff) {
        for (key, value) in fields {
            // The lag sites are already counted by `lag_horizon_bound`.
            if let Some(n) = value.as_u64()
                && !LAG_SITE_KEYS.contains(&key.as_str())
            {
                // Added, not inserted: the guard counters of the arms' triggers are already in.
                *out.entry(key).or_default() += n;
            }
        }
    }
    out.retain(|_, n| *n > 0);
    out
}

/// The per-task table of event-driven search, over the arm records `bindings()` reads.
fn event_search_table(data: &M6Dataset) -> EventTable {
    let mut table = EventTable::default();
    for cell in &data.cells {
        let spec = cell.spec;
        let (task, regime) = (spec.kind.id(), spec.regime.label());
        let mut record = |family: &str, arm: &str, seed: u64, rec: &ArmRecord| {
            let run = EventRun::from_ports(
                rec.event_search.clone(),
                |_| spec.width.bits(),
                || {
                    let seeds = SeedBank::new(seed);
                    passive_periods(&M6Generator::new(spec.kind, spec.width, seeds))
                },
            );
            table.record(family, arm, task, regime, &run);
        };
        for unit in &cell.passive {
            let arms = unit.passive_arms.iter().chain(&unit.x_arms);
            for arm in arms.chain(&unit.x_db_rotated) {
                record("passive", &arm.arm, unit.seed, arm);
            }
        }
        for unit in &cell.active {
            for arm in [&unit.guided, &unit.random] {
                record("census", &arm.record.arm, unit.seed, &arm.record);
            }
        }
        for unit in &cell.promotion {
            for run in &unit.runs {
                // Both schedules run an arm of the same name.
                for arm in [&run.twin, &run.guided.record] {
                    let label = format!("{}/{}", run.schedule, arm.arm);
                    record("promotion", &label, unit.seed, arm);
                }
            }
        }
    }
    table
}

fn exhausted_units(data: &M6Dataset) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for cell in &data.cells {
        for run in cell.promotion.iter().flat_map(|u| &u.runs) {
            for (arm, audit) in [("P-S", &run.twin_audit), ("I", &run.guided_audit)] {
                if audit.counts.consolidation_budget_exhausted > 0 {
                    let key = format!("{}/{}/{arm}", cell.label(), run.schedule);
                    *out.entry(key).or_default() += 1;
                }
            }
        }
    }
    out
}

/// Scores a dataset.
#[must_use]
pub fn build_report(
    data: M6Dataset,
    seed_offset: u64,
    threads_used: usize,
    wall_clock_seconds: f64,
) -> M6VerificationReport {
    let controls = run_m6_controls(&data);
    let gates = vec![
        gates::evaluate_g61(&data),
        gates::evaluate_g62(&data, &controls),
        gates::evaluate_g63a(&data),
        gates::evaluate_g63b(&data),
        gates::evaluate_g64(&data),
    ];
    let g62b = gates::report_g62b(&data);
    let stop_rule_failures = gates::stop_rule_failures(&data);
    let bindings_requiring_disposition = bindings(&data);
    let event_search_table = event_search_table(&data);
    let consolidation_exhausted_units = exhausted_units(&data);
    let total_seeds = data.total_seeds();
    let mut promotion = PromotionSafety::default();
    for cell in &data.cells {
        promotion.push_cell(cell.promotion.clone());
    }
    let promotion_records = std::mem::take(&mut promotion.records);
    let cells = data.cells.iter().map(M6Cell::summary).collect();
    let mut records = Vec::new();
    let mut active_records = Vec::new();
    for cell in data.cells {
        records.extend(cell.passive);
        active_records.extend(cell.active);
    }
    M6VerificationReport {
        suite: VERIFY_M6_SUITE_ID.to_owned(),
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_per_bank: data.seeds_per_bank,
        banks: data.banks,
        total_seeds,
        horizon: data.horizon,
        threads_used,
        wall_clock_seconds,
        runtime_projection: build_runtime_projection(total_seeds, wall_clock_seconds),
        configuration: LEVEL_1_CHOICES.iter().map(|&c| c.to_owned()).collect(),
        passed: gates.iter().all(|g| g.passed),
        gates,
        g62b,
        controls,
        stop_rule_triggered: !stop_rule_failures.is_empty(),
        stop_rule_failures,
        event_search_table,
        bindings_requiring_disposition,
        consolidation_exhausted_units,
        characterisation: M6Characterisation { cells, promotion },
        records,
        active_records,
        promotion_records,
    }
}

/// Runs `verify-m6`. The first statement is the seed-range check: no unit runs before it.
///
/// # Errors
///
/// Returns a message if the seed range is refused or a unit cannot be built.
pub fn run_verify_m6(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
) -> Result<M6VerificationReport, String> {
    check_verify_m6_seed_range(seed_offset, seeds, banks, allow_holdout)?;
    let start = Instant::now();
    let cells = registry::m6a_cells();
    let (data, threads_used) = eval::run_dataset(&cells, seed_offset, seeds, banks, threads)?;
    Ok(build_report(
        data,
        seed_offset,
        threads_used,
        start.elapsed().as_secs_f64(),
    ))
}

/// Writes one binding-trace line per unit and arm, under suite `verify-m6`.
///
/// # Errors
///
/// Returns a message if the file cannot be written.
pub fn write_binding_trace(report: &M6VerificationReport, path: &Path) -> Result<(), String> {
    let units = report.records.iter().zip(&report.active_records);
    let lines = unit_trace_lines(VERIFY_M6_SUITE_ID, units, &report.promotion_records);
    write_trace_lines(&lines, path)
}

#[cfg(test)]
mod tests;
