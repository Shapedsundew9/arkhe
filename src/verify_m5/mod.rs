//! Milestone M5 Phase 6 Confirmatory Verification Suite (`arkhe verify-m5`, `DR #67` Locked).
//!
//! Reuses [`crate::harness::width_tasks`], [`crate::harness::width_runner`], and
//! [`crate::harness::trunc_transfer`] directly, scores all five pre-registered `DR #67` gates
//! (`G5.1`–`G5.5`) with [`crate::stats::StratifiedGateAudit`], [`crate::stats::PairedEffectTest`],
//! and machine-enforced Option D `tail_metrics`, embeds `G5.2` `adv_trunc_1..6` and `adv_w2_1..4`
//! adversarial controls, and enforces strict `M5_HOLDOUT` (`60_300..=60_399`) isolation.

pub mod controls;
pub mod eval;
pub mod gates;
pub mod paired_audit;
pub mod registry;
pub mod witness;

use std::path::Path;
use std::time::Instant;

use crate::config::BuildProvenance;
use crate::harness::bank_exec::build_runtime_projection;
use crate::stats::{HoldoutRangeSpec, check_milestone_seed_range};
use crate::structural::{AXIOM_SET_VERSION, ConsolidationWorkRates};

pub use controls::{M5ControlCheck, M5ControlsSummary, run_m5_embedded_controls};
pub use eval::{
    M5BatchDataset, M5CharacterizationRow, M5CliffCounters, M5GateReport, M5VerificationReport,
};
pub use witness::{M5TruncWitnessExport, export_first_trunc_witness, verify_m5_trunc_witness};

/// Exact single-shot M5 holdout seed offset (`60_300..=60_399`, `5 x 20`, `DR #67`).
pub const M5_HOLDOUT_SEED_OFFSET: u64 = 60_300;
/// Exact single-shot M5 holdout seeds per bank (`20`).
pub const M5_HOLDOUT_SEEDS_PER_BANK: usize = 20;
/// Exact single-shot M5 holdout bank count (`5`).
pub const M5_HOLDOUT_BANKS_COUNT: usize = 5;

/// Shared canonical holdout isolation table for `verify-m5`.
pub const VERIFY_M5_HOLDOUT_BANKS: &[HoldoutRangeSpec] = crate::stats::HOLDOUT_BANKS;

/// Guards `verify-m5` runs against closed `M1`–`M4c` holdouts, owner-scoped reservations,
/// and partial/shifted `--holdout` slices on `60_300..=60_399`.
///
/// # Errors
///
/// Returns a descriptive error string on any holdout/slice violation or invalid `seeds`/`banks`.
pub fn check_verify_m5_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
) -> Result<(), String> {
    if seeds == 0 || banks == 0 {
        return Err("verify-m5 requires seeds >= 1 and banks >= 1".to_owned());
    }
    let span_u128 = u128::from(seeds as u64).saturating_mul(u128::from(banks as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_milestone_seed_range("verify-m5", seed_offset, span, allow_holdout)?;
    if allow_holdout
        && (seed_offset, seeds, banks)
            != (
                M5_HOLDOUT_SEED_OFFSET,
                M5_HOLDOUT_SEEDS_PER_BANK,
                M5_HOLDOUT_BANKS_COUNT,
            )
    {
        return Err(format!(
            "refusing --holdout under verify-m5 with seed_offset={seed_offset}, seeds={seeds}, banks={banks}: --holdout is restricted to the exact single-shot M5 holdout bank (--seed-offset {M5_HOLDOUT_SEED_OFFSET} --seeds {M5_HOLDOUT_SEEDS_PER_BANK} --banks {M5_HOLDOUT_BANKS_COUNT})"
        ));
    }
    Ok(())
}

/// Runs Milestone M5 confirmatory verification (`G5.1`–`G5.5`) across `banks` consecutive
/// seed banks of `seeds` seeds each starting at `seed_offset`.
///
/// # Errors
///
/// Returns an error if `banks == 0`, `seeds == 0`, `banks * seeds` overflows, or the seed range
/// violates closed holdout isolation or M5 single-shot `--holdout` governance.
pub fn run_verify_m5(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
) -> Result<M5VerificationReport, String> {
    run_verify_m5_with_options(
        seed_offset,
        seeds,
        banks,
        allow_holdout,
        threads,
        None,
        None,
    )
}

/// Runs Milestone M5 confirmatory verification (`G5.1`–`G5.5`) with optional `--witness-out`
/// and `--binding-trace`.
///
/// # Errors
///
/// Returns an error on invalid seed/bank ranges, holdout violations, task errors, or witness/trace I/O errors.
pub fn run_verify_m5_with_options(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
    witness_out: Option<&Path>,
    binding_trace_path: Option<&Path>,
) -> Result<M5VerificationReport, String> {
    check_verify_m5_seed_range(seed_offset, seeds, banks, allow_holdout)?;
    let total_seeds = banks
        .checked_mul(seeds)
        .ok_or_else(|| "total seeds (banks * seeds) overflowed".to_owned())?;
    let seed_list: Vec<u64> = (0..total_seeds)
        .map(|i| seed_offset.saturating_add(i as u64))
        .collect();
    let t_start = Instant::now();

    let ds = eval::run_m5_batch(
        registry::g53a_locked_tasks(),
        registry::g53b_locked_tasks(),
        registry::g54_locked_tasks(),
        registry::g55_locked_tasks(),
        registry::k8_audit_locked_tasks(),
        &seed_list,
        threads,
        binding_trace_path,
    )?;
    let controls = run_m5_embedded_controls();
    let enforce_pooled_cp = banks > 1;

    let (paired_effect_audit, sup_map, _ni_map) = paired_audit::evaluate_m5_paired_suite(&ds);
    let g1 = gates::evaluate_g51(&ds, banks, seeds, enforce_pooled_cp);
    let g2 = gates::evaluate_g52(&ds, &controls, banks, seeds, enforce_pooled_cp);
    let g3a = gates::evaluate_g53a(&ds, &sup_map, banks, seeds, enforce_pooled_cp);
    let (g3b, mut char_rows) = gates::evaluate_g53b(&ds, &sup_map, banks, seeds, enforce_pooled_cp);
    let g4 = gates::evaluate_g54(&ds, &sup_map, banks, seeds, enforce_pooled_cp);
    let (g5, g55_char) = gates::evaluate_g55(&ds, &sup_map, banks, seeds, enforce_pooled_cp);
    char_rows.extend(g55_char);

    let gates_vec = vec![g1, g2, g3a, g3b, g4, g5];
    let gate_excluded: usize = gates_vec.iter().map(|g| g.excluded_cases).sum();
    let excluded_cases = gate_excluded.max(ds.w1_accounting_audit.cases_excluded);
    let paired_gate_ok = !enforce_pooled_cp || paired_effect_audit.passed;
    let overall_passed = gates_vec.iter().all(|g| g.passed)
        && excluded_cases == 0
        && ds.total_cliff.base.sprout_blocked_max_nodes == 0
        && controls.all_passed
        && paired_gate_ok
        && char_rows.iter().all(|c| c.passed);

    let trunc_witness_exported = if let Some(path) = witness_out {
        let by_task_refs: Vec<Vec<&crate::harness::trunc_transfer::TruncTransferCaseResult>> =
            ds.g54_by_task.iter().map(|v| v.iter().collect()).collect();
        Some(export_first_trunc_witness(
            &ds.g54_tasks,
            &by_task_refs,
            &ds.g54_source_cache,
            path,
        )?)
    } else {
        None
    };

    let wall_clock_seconds = t_start.elapsed().as_secs_f64();
    let runtime_projection = build_runtime_projection(total_seeds, wall_clock_seconds);

    Ok(M5VerificationReport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        axiom_set_version: AXIOM_SET_VERSION.to_owned(),
        work_rates: ConsolidationWorkRates::canonical_v1(),
        seed_offset,
        seeds_per_bank: seeds,
        banks,
        total_seeds,
        enforce_pooled_cp,
        threads_used: ds.threads_used,
        wall_clock_seconds,
        runtime_projection,
        all_passed: overall_passed,
        overall_passed,
        excluded_cases,
        cliff_counters: ds.total_cliff,
        event_search_table: ds.event_search_table,
        gates: gates_vec,
        paired_effect_audit,
        characterization: char_rows,
        controls,
        source_accounting_audit: ds.source_accounting_audit,
        w1_accounting_audit: ds.w1_accounting_audit,
        section_wall_seconds: ds.section_wall_seconds,
        trunc_witness_exported,
    })
}

#[cfg(test)]
mod tests;
