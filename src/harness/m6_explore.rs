//! `explore-m6` Phase 1 feasibility census: per-cell `F1`-`F4` tables (M6 plan §2.2(1)).
//!
//! Non-gating (Rule 8): the report is data. It runs `P-W`, `P-S(S-A)`, `P-S(S-B)` and the
//! exogenous-intervention control `X` on the unmodified passive learner; no action machinery.

use std::collections::BTreeMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::CliffCountersSummary;
use crate::env::interactive_tasks::{M6Generator, M6TaskKind};
use crate::harness::action_runner::{
    ActiveUnit, ArmRecord, PromotionRun, SeedRecord, run_seed_and_active_unit, run_seed_unit,
};
use crate::harness::action_tasks::{ActionTaskSpec, XSchedule};
use crate::harness::bank_exec::run_task_seed_banks;
use crate::harness::m6_active::{
    ActiveReport, ActiveSeedRecord, PromotionSafety, PromotionSeedRecord, promotion_hard_checks,
    summarize_active,
};
use crate::harness::tasks::DEFAULT_M4A_PL_HORIZON;
use crate::rng::SeedBank;
use crate::stats::check_milestone_seed_range;

/// Suite id owning seeds `5_000..=5_199` (`stats::check_milestone_seed_range`).
pub const EXPLORE_M6_SUITE_ID: &str = "explore-m6";
/// Passive and `X` census (M6 plan §2.2(1)).
pub const EXPLORE_M6_MODE_FEASIBILITY: &str = "feasibility";
/// Phase 4a active census on `C1`-`C3` (M6 plan §2.2(2), DR #70.19).
pub const EXPLORE_M6_MODE_ACTIVE: &str = "active";
/// Seeds per `t_20` projection (the runtime extrapolation gate unit).
pub const T20_SEEDS: u64 = 20;
/// Runtime extrapolation gate in seconds (30 minutes, worker contract §3).
pub const T20_GATE_SECONDS: f64 = 1_800.0;

/// `F1`: confounding holds (`adv_act_5`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct F1Confounding {
    /// Rate of `spurious_locked_pre_action` on `P-W`.
    pub rate_wake: f64,
    /// Rate on `P-S(S-A)`.
    pub rate_sleep_a: f64,
    /// Rate on `P-S(S-B)`.
    pub rate_sleep_b: f64,
    /// Pooled rate over the three passive arms.
    pub rate_pooled: f64,
}

/// `F2`: causal headroom of the frozen `P-S(S-A)` circuit over the clean oracle (bits/symbol).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct F2Headroom {
    /// Mean `L_eval_causal(S-A) - L_eval_causal(oracle)`.
    pub mean_bits_per_symbol: f64,
    /// Nearest-rank 95th percentile.
    pub p95_bits_per_symbol: f64,
}

/// `F3` rate for one `X` schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct F3Schedule {
    /// Schedule label.
    pub schedule: String,
    /// Seeds on which the schedule ran.
    pub runs: usize,
    /// Seeds on which it recovered the true mechanism.
    pub recovered: usize,
    /// `recovered / runs` (`None` when `runs == 0`).
    pub rate: Option<f64>,
    /// Mean causal regret vs oracle after the schedule (bits/symbol).
    pub mean_causal_regret: Option<f64>,
}

/// `F3`: recoverability by any exogenous schedule (positive control, not a ceiling).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct F3Recoverability {
    /// Per-schedule rates.
    pub schedules: Vec<F3Schedule>,
    /// Seeds on which `X` ran (twin locked before the horizon).
    pub x_runs: usize,
    /// Seeds on which `X` was not run (no twin lock; censored, never imputed).
    pub x_censored: usize,
    /// Rate at which at least one schedule recovered (`None` when `x_runs == 0`).
    pub any_schedule_rate: Option<f64>,
}

/// `F4`: number of `A`-dependent cone variants `X` passes through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct F4Variants {
    /// Mean over seeds of the per-seed maximum across `X` schedules.
    pub mean_x: Option<f64>,
    /// Maximum over seeds and schedules.
    pub max_x: Option<usize>,
    /// Mean over the three passive arms (context).
    pub mean_passive: f64,
}

/// Per-`(task, k, regime)` cell summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellSummary {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Seeds evaluated.
    pub seeds: usize,
    /// `F1`.
    pub f1: F1Confounding,
    /// `F2`.
    pub f2: F2Headroom,
    /// `F3`.
    pub f3: F3Recoverability,
    /// `F4`.
    pub f4: F4Variants,
    /// Summed `SproutBlockedMaxNodes` over every arm of the cell (must be 0).
    pub sprout_blocked_max_nodes: u64,
    /// Summed binding counters over every arm of the cell.
    pub cliff: CliffCountersSummary,
    /// Summed `lock_guard_short_buffer` over the passive arms of the cell.
    pub lock_guard_short_buffer: u64,
    /// Summed `lock_blocked_by_growth_guard` over the passive arms of the cell.
    pub lock_blocked_by_growth_guard: u64,
    /// Summed per-unit wall-clock seconds of the cell (CPU time of its units).
    pub wall_seconds: f64,
    /// Query tasks only: `X-dB` and its rotated variant by hidden period (DR #70.1, #70.11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub x_db_by_period: Vec<XDbByPeriod>,
}

/// `X-dB` recoveries on the seeds of one hidden period `P` where `X` ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct XDbByPeriod {
    /// Nominal hidden period `P`.
    pub period: usize,
    /// Seeds on which `X` ran.
    pub runs: usize,
    /// Seeds recovered by `X-dB`.
    pub recovered: usize,
    /// Seeds recovered by the rotated and relabelled variant.
    pub rotated_recovered: usize,
}

fn x_db_by_period(spec: ActionTaskSpec, records: &[SeedRecord]) -> Vec<XDbByPeriod> {
    let mut rows = BTreeMap::new();
    for record in records {
        let Some(rotated) = &record.x_db_rotated else {
            continue;
        };
        let generator = M6Generator::new(spec.kind, spec.width, SeedBank::new(record.seed));
        let Some(period) = generator.pattern().map(|p| p.period()) else {
            continue;
        };
        let row = rows.entry(period).or_insert(XDbByPeriod {
            period,
            runs: 0,
            recovered: 0,
            rotated_recovered: 0,
        });
        let plain = record.x_arms.iter();
        row.runs += 1;
        row.recovered += plain
            .filter(|a| a.arm == XSchedule::DeBruijn.label() && a.true_mechanism_recovered)
            .count();
        row.rotated_recovered += usize::from(rotated.true_mechanism_recovered);
    }
    rows.into_values().collect()
}

/// Whole-census totals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M6ExploreTotals {
    /// Master seeds per cell.
    pub seeds: usize,
    /// Cells evaluated.
    pub cells: usize,
    /// Summed `SproutBlockedMaxNodes` (hard guardrail; must be 0).
    pub sprout_blocked_max_nodes: u64,
    /// Summed binding counters over every arm of every cell.
    pub cliff: CliffCountersSummary,
    /// Summed per-unit wall-clock seconds (single-thread equivalent).
    pub cpu_seconds: f64,
    /// Wall-clock seconds of the run at `threads_used` threads.
    pub wall_clock_seconds: f64,
    /// Projected wall-clock seconds for `T20_SEEDS` seeds at the same thread count.
    pub t_20_projection_seconds: f64,
    /// Whether the projection is within the 30-minute gate.
    pub t_20_within_gate: bool,
}

/// Full `explore-m6` report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M6ExploreReport {
    /// Suite id (`explore-m6`).
    pub suite: String,
    /// Census mode (`feasibility` or `active`).
    pub mode: String,
    /// Substrate-tick horizon `T` per arm (`DEFAULT_M4A_PL_HORIZON`).
    pub horizon: u64,
    /// First master seed.
    pub seed_offset: u64,
    /// Seeds per bank.
    pub seeds_per_bank: usize,
    /// Number of banks.
    pub banks: usize,
    /// Threads used.
    pub threads_used: usize,
    /// Per-cell `F1`-`F4` summaries.
    pub cells: Vec<CellSummary>,
    /// Totals and runtime projection.
    pub totals: M6ExploreTotals,
    /// Raw per-unit records.
    pub records: Vec<SeedRecord>,
    /// Active arms and their summaries (`active` mode only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<ActiveReport>,
}

fn rate(hits: usize, n: usize) -> f64 {
    if n == 0 { 0.0 } else { hits as f64 / n as f64 }
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

/// Nearest-rank percentile `p in (0, 1]` of `xs` (`0.0` when empty).
#[must_use]
pub fn percentile_nearest_rank(xs: &[f64], p: f64) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut sorted = xs.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

fn arm<'a>(record: &'a SeedRecord, label: &str) -> Option<&'a ArmRecord> {
    record.passive_arms.iter().find(|a| a.arm == label)
}

/// What one `(cell, seed)` yields: the passive record, the active unit and the promotion runs.
type UnitResult = (SeedRecord, Option<ActiveUnit>, Vec<PromotionRun>);

/// Summarises the records of one cell into `F1`-`F4`.
#[must_use]
pub fn summarize_cell(spec: ActionTaskSpec, records: &[SeedRecord]) -> CellSummary {
    let n = records.len();
    let arm_rate = |label: &str| -> (usize, usize) {
        let hits = records
            .iter()
            .filter(|r| arm(r, label).is_some_and(|a| a.spurious_locked_pre_action))
            .count();
        (hits, n)
    };
    let (w, a, b) = (arm_rate("P-W"), arm_rate("P-S(S-A)"), arm_rate("P-S(S-B)"));
    let f1 = F1Confounding {
        rate_wake: rate(w.0, w.1),
        rate_sleep_a: rate(a.0, a.1),
        rate_sleep_b: rate(b.0, b.1),
        rate_pooled: rate(w.0 + a.0 + b.0, w.1 + a.1 + b.1),
    };

    let regrets: Vec<f64> = records
        .iter()
        .filter_map(|r| arm(r, "P-S(S-A)").map(|a| a.causal_regret_vs_oracle))
        .collect();
    let f2 = F2Headroom {
        mean_bits_per_symbol: mean(&regrets),
        p95_bits_per_symbol: percentile_nearest_rank(&regrets, 0.95),
    };

    let x_runs = records.iter().filter(|r| !r.x_arms.is_empty()).count();
    let schedules = XSchedule::for_kind(spec.kind)
        .iter()
        .map(|s| {
            let arms: Vec<&ArmRecord> = records
                .iter()
                .flat_map(|r| r.x_arms.iter().filter(|a| a.arm == s.label()))
                .collect();
            let recovered = arms.iter().filter(|a| a.true_mechanism_recovered).count();
            let regrets: Vec<f64> = arms.iter().map(|a| a.causal_regret_vs_oracle).collect();
            F3Schedule {
                schedule: s.label().to_owned(),
                runs: arms.len(),
                recovered,
                rate: (!arms.is_empty()).then(|| rate(recovered, arms.len())),
                mean_causal_regret: (!regrets.is_empty()).then(|| mean(&regrets)),
            }
        })
        .collect();
    let any_recovered = records
        .iter()
        .filter(|r| r.x_arms.iter().any(|a| a.true_mechanism_recovered))
        .count();
    let f3 = F3Recoverability {
        schedules,
        x_runs,
        x_censored: n - x_runs,
        any_schedule_rate: (x_runs > 0).then(|| rate(any_recovered, x_runs)),
    };

    let per_seed_x: Vec<usize> = records
        .iter()
        .filter_map(|r| r.x_arms.iter().map(|a| a.a_dependent_cone_signatures).max())
        .collect();
    let passive_sigs: Vec<f64> = records
        .iter()
        .flat_map(|r| {
            r.passive_arms
                .iter()
                .map(|a| a.a_dependent_cone_signatures as f64)
        })
        .collect();
    let f4 = F4Variants {
        mean_x: (!per_seed_x.is_empty())
            .then(|| per_seed_x.iter().sum::<usize>() as f64 / per_seed_x.len() as f64),
        max_x: per_seed_x.iter().copied().max(),
        mean_passive: mean(&passive_sigs),
    };

    let mut cliff = CliffCountersSummary::default();
    for r in records {
        let arms = r.passive_arms.iter().chain(&r.x_arms);
        for a in arms.chain(&r.x_db_rotated) {
            cliff.accumulate(&a.cliff);
        }
    }
    // `X` arms fork after the lock, so they repeat the `S-A` prefix counts: passive arms only.
    let passive = || records.iter().flat_map(|r| &r.passive_arms);
    CellSummary {
        lock_guard_short_buffer: passive().map(|a| a.lock_guard_short_buffer).sum(),
        lock_blocked_by_growth_guard: passive().map(|a| a.lock_blocked_by_growth_guard).sum(),
        task: spec.kind.id().to_owned(),
        width_bits: spec.width.bits(),
        regime: spec.regime.label().to_owned(),
        seeds: n,
        f1,
        f2,
        f3,
        f4,
        sprout_blocked_max_nodes: cliff.sprout_blocked_max_nodes,
        cliff,
        wall_seconds: records.iter().map(|r| r.wall_seconds).sum(),
        x_db_by_period: x_db_by_period(spec, records),
    }
}

/// Cells of a census: the task ids in `tasks`, or by default every task in feasibility mode and
/// `C1`-`C3` in active mode (DR #70.12).
///
/// # Errors
///
/// Returns a message for an unknown task id.
pub fn select_cells(active_mode: bool, tasks: &[String]) -> Result<Vec<ActionTaskSpec>, String> {
    if let Some(bad) = tasks
        .iter()
        .find(|t| !M6TaskKind::ALL.iter().any(|k| k.id() == t.as_str()))
    {
        return Err(format!("unknown --tasks id {bad}: expected C1..C4"));
    }
    Ok(ActionTaskSpec::all_cells()
        .into_iter()
        .filter(|c| {
            if tasks.is_empty() {
                !(active_mode && c.kind.uses_queries())
            } else {
                tasks.iter().any(|t| t == c.kind.id())
            }
        })
        .collect())
}

/// Which units a census runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct M6Selection<'a> {
    /// `--tasks` ids (empty: the mode's default).
    pub tasks: &'a [String],
    /// `--promotion-safety`: add the consolidating units of DR #70.18 on the `C1`/`C2` cells
    /// (`active` mode only).
    pub promotion_safety: bool,
}

/// Validates the seed span and runs the Phase 1 feasibility census.
///
/// The first statement is the `explore-m6` owner-scoped seed-range check. With `dry_run` the span
/// is checked and an empty report returned (no learner is built).
///
/// # Errors
///
/// Returns a descriptive error if the seed range is refused, `mode` is unsupported, or a unit fails.
pub fn run_explore_m6(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    mode: &str,
    threads: Option<usize>,
    dry_run: bool,
    selection: M6Selection<'_>,
) -> Result<M6ExploreReport, String> {
    let span = (seeds as u64).saturating_mul(banks as u64);
    check_milestone_seed_range(EXPLORE_M6_SUITE_ID, seed_offset, span, false)?;
    let active_mode = mode == EXPLORE_M6_MODE_ACTIVE;
    if !active_mode && mode != EXPLORE_M6_MODE_FEASIBILITY {
        return Err(format!(
            "explore-m6 supports --mode {EXPLORE_M6_MODE_FEASIBILITY} or \
             {EXPLORE_M6_MODE_ACTIVE}, got {mode}"
        ));
    }
    let promotion_safety = selection.promotion_safety;
    if promotion_safety && !active_mode {
        return Err(format!(
            "--promotion-safety requires --mode {EXPLORE_M6_MODE_ACTIVE}"
        ));
    }
    let total_seeds = usize::try_from(span).map_err(|e| e.to_string())?;
    let selected = select_cells(active_mode, selection.tasks)?;
    let cells = if dry_run { Vec::new() } else { selected };
    let start = Instant::now();
    let exec = run_task_seed_banks(
        &cells,
        &cells,
        seed_offset,
        total_seeds,
        threads,
        |spec, _, seed| -> Result<UnitResult, String> {
            let horizon = DEFAULT_M4A_PL_HORIZON;
            if active_mode {
                let (record, unit, promotion) =
                    run_seed_and_active_unit(*spec, seed, horizon, promotion_safety)?;
                Ok((record, Some(unit), promotion))
            } else {
                Ok((run_seed_unit(*spec, seed, horizon)?, None, Vec::new()))
            }
        },
    );
    let wall = start.elapsed().as_secs_f64();

    let mut summaries = Vec::new();
    let mut records = Vec::new();
    let mut active = ActiveReport::default();
    let mut promotion = PromotionSafety::default();
    let mut totals_cliff = CliffCountersSummary::default();
    let mut cpu_seconds = 0.0;
    for (spec, results) in cells.iter().zip(exec.results_by_task) {
        let mut cell_records = Vec::with_capacity(results.len());
        let mut cell_active = Vec::new();
        let mut cell_promotion = Vec::new();
        for result in results {
            let (record, unit, runs) = result?;
            if !runs.is_empty() {
                cell_promotion.push(PromotionSeedRecord {
                    task: record.task.clone(),
                    width_bits: record.width_bits,
                    regime: record.regime.clone(),
                    seed: record.seed,
                    runs,
                });
            }
            if let Some(unit) = unit {
                cell_active.push(ActiveSeedRecord::new(*spec, &record, unit));
            }
            cell_records.push(record);
        }
        if active_mode {
            let summary = summarize_active(*spec, &cell_records, &cell_active);
            for unit in &cell_active {
                totals_cliff.accumulate(&unit.guided.record.cliff);
                totals_cliff.accumulate(&unit.random.record.cliff);
            }
            active.push_cell(summary, &cell_records, cell_active, DEFAULT_M4A_PL_HORIZON);
        }
        for unit in &cell_promotion {
            for run in &unit.runs {
                totals_cliff.accumulate(&run.twin.cliff);
                totals_cliff.accumulate(&run.guided.record.cliff);
            }
            active
                .hard_check_violations
                .extend(promotion_hard_checks(unit, DEFAULT_M4A_PL_HORIZON));
        }
        promotion.push_cell(cell_promotion);
        let summary = summarize_cell(*spec, &cell_records);
        totals_cliff.accumulate(&summary.cliff);
        cpu_seconds += summary.wall_seconds;
        summaries.push(summary);
        records.extend(cell_records);
    }
    active.promotion_safety = promotion_safety.then_some(promotion);
    let projection = if total_seeds == 0 {
        0.0
    } else {
        wall * (T20_SEEDS as f64) / (total_seeds as f64)
    };
    Ok(M6ExploreReport {
        suite: EXPLORE_M6_SUITE_ID.to_owned(),
        mode: mode.to_owned(),
        horizon: DEFAULT_M4A_PL_HORIZON,
        seed_offset,
        seeds_per_bank: seeds,
        banks,
        threads_used: exec.threads_used,
        totals: M6ExploreTotals {
            seeds: total_seeds,
            cells: summaries.len(),
            sprout_blocked_max_nodes: totals_cliff.sprout_blocked_max_nodes,
            cliff: totals_cliff,
            cpu_seconds,
            wall_clock_seconds: wall,
            t_20_projection_seconds: projection,
            t_20_within_gate: projection <= T20_GATE_SECONDS,
        },
        cells: summaries,
        records,
        active: active_mode.then_some(active),
    })
}
