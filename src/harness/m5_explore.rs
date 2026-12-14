//! Milestone M5 Phase 2 exploratory sweep runner (`arkhe explore-m5`, `docs/milestone_5_plan.md` §2.2).
//!
//! Executes sub-sweeps `(a)` before/after diagnostic law, `(b)` W1 factorial (`G5.3a`) + baselines,
//! `(c)` same-width `G5.3b` residual ablation, and `(d)` $k = 8$ sensitivity audit (`UMQ-4`) on
//! owner-scoped seed ranges (`0..=19` smoke, `4_000..=4_199` exploratory) with deterministic
//! provenance, `W1AccountingAudit`, and optional `--binding-trace <path.jsonl>`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::env::W1NoiseTelemetry;
use crate::harness::study::{BindingCounters, BindingTraceRecord};
use crate::harness::transfer_runner::{
    AuditStatus, HoistedSourceEntry, SourceCacheKey, run_hoisted_source,
};
use crate::harness::trunc_transfer::{
    TruncTransferSummary, TruncTransferTaskSpec, run_trunc_transfer_case, summarize_trunc_transfer,
    trunc_transfer_tasks, unique_trunc_source_specs,
};
use crate::harness::width_runner::{
    ArmW1Metrics, BeforeAfterCaseResult, G53bAblationCaseResult, K8SensitivityAuditResult,
    PairedWinTieLoss, W1AccountingAudit, W1FactorialCaseResult, W2HeterogeneousCaseResult,
    audit_w1_arms, compare_paired_locks, compare_paired_lower_better, run_before_after_case,
    run_g53b_ablation_case, run_k8_audit_case, run_w1_factorial_case, run_w2_heterogeneous_case,
};
use crate::harness::width_tasks::{
    W2TaskSpec, WidthSweepMode, WidthTaskSpec, before_after_tasks, g53b_ablation_tasks,
    k8_audit_tasks, w1_factorial_tasks, w2_heterogeneous_tasks,
};
use crate::stats::check_milestone_seed_range;

/// Canonical suite identifier for seed-range guards (`src/stats.rs`).
pub const EXPLORE_M5_SUITE_ID: &str = "explore-m5";
const MDL_TIE_TOL: f64 = 1e-6;

/// Summary row for one `(task_id)` cell in `(a)` before/after diagnostic-law comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BeforeAfterRowSummary {
    pub task_id: String,
    pub family: String,
    pub is_stateful: bool,
    pub width_bits: u8,
    pub q_per_bit: f64,
    pub seeds: usize,
    pub noise_telemetry: W1NoiseTelemetry,
    pub legacy_lock_rate: f64,
    pub prequential_lock_rate: f64,
    pub legacy_median_t_lock: Option<u64>,
    pub prequential_median_t_lock: Option<u64>,
    pub lock_wtl_preq_vs_legacy: PairedWinTieLoss,
    pub legacy_mean_l_total_ext: f64,
    pub prequential_mean_l_total_ext: f64,
    pub legacy_mean_raw_evals: f64,
    pub prequential_mean_raw_evals: f64,
}

/// Aggregated summary of sub-sweep `(a)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BeforeAfterSummary {
    pub cells: usize,
    pub total_lock_wtl_preq_vs_legacy: PairedWinTieLoss,
    pub rows: Vec<BeforeAfterRowSummary>,
}

/// Aggregated baseline summary for one baseline predictor in `(b)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BaselineRowSummary {
    pub name: String,
    pub lock_rate: f64,
    pub median_t_lock: Option<u64>,
    pub mean_clean_match_rate: f64,
    pub mean_l_struct_bits: f64,
    pub mean_l_data_ext_bits: f64,
    pub mean_l_total_ext_bits: f64,
    pub mean_budget_consumed: f64,
}

/// Summary row for one `(family, width, noise)` cell in `(b)` W1 factorial (`G5.3a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1FactorialRowSummary {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub noise_label: String,
    pub seeds: usize,
    pub noise_telemetry: W1NoiseTelemetry,
    pub yardstick_c_mu_bits: Option<f64>,
    pub yardstick_h_mu_bits_per_symbol: Option<f64>,
    pub native_lock_rate: f64,
    pub bitsliced_lock_rate: f64,
    pub native_median_t_lock: Option<u64>,
    pub bitsliced_median_t_lock: Option<u64>,
    pub lock_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub mdl_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub native_mean_l_struct_bits: f64,
    pub native_mean_l_data_ext_bits: f64,
    pub native_mean_l_total_ext_bits: f64,
    pub bitsliced_mean_l_struct_bits: f64,
    pub bitsliced_mean_l_data_ext_bits: f64,
    pub bitsliced_mean_l_total_ext_bits: f64,
    pub native_mean_substrate_ticks: f64,
    pub bitsliced_mean_substrate_ticks: f64,
    pub native_mean_raw_evals: f64,
    pub bitsliced_mean_raw_evals: f64,
    pub native_mean_bit_ops: f64,
    pub bitsliced_mean_bit_ops: f64,
    pub baselines: Vec<BaselineRowSummary>,
}

/// Aggregated summary of sub-sweep `(b)` (`G5.3a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1FactorialSummary {
    pub cells: usize,
    pub clean_lock_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub noisy_lock_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub clean_mdl_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub noisy_mdl_wtl_native_vs_bitsliced: PairedWinTieLoss,
    pub rows: Vec<W1FactorialRowSummary>,
}

/// Summary row for one `(family, width, noise)` cell in `(c)` `G5.3b` ablation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G53bAblationRowSummary {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub noise_label: String,
    pub seeds: usize,
    pub noise_telemetry: W1NoiseTelemetry,
    pub graded_lock_rate: f64,
    pub binary_lock_rate: f64,
    pub graded_median_t_lock: Option<u64>,
    pub binary_median_t_lock: Option<u64>,
    pub lock_wtl_graded_vs_binary: PairedWinTieLoss,
    pub mdl_wtl_graded_vs_binary: PairedWinTieLoss,
    pub graded_mean_l_total_ext_bits: f64,
    pub binary_mean_l_total_ext_bits: f64,
    pub graded_mean_raw_evals: f64,
    pub binary_mean_raw_evals: f64,
    pub graded_mean_bit_ops: f64,
    pub binary_mean_bit_ops: f64,
}

/// Aggregated summary of sub-sweep `(c)` (`G5.3b`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G53bAblationSummary {
    pub cells: usize,
    pub total_lock_wtl_graded_vs_binary: PairedWinTieLoss,
    pub total_mdl_wtl_graded_vs_binary: PairedWinTieLoss,
    pub rows: Vec<G53bAblationRowSummary>,
}

/// Per-task summary row in `(d)` $k = 8$ sensitivity & runtime audit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct K8AuditRowSummary {
    pub task_id: String,
    pub seeds: usize,
    pub lock_rate: f64,
    pub median_t_lock: Option<u64>,
    pub max_learner_conservation_err: f64,
    pub max_learner_tick_diff: u64,
    pub exact_all_deterministic: bool,
    pub sampled_all_deterministic: bool,
    pub mean_exact_node_evals: f64,
    pub mean_sampled_node_evals: f64,
    pub mean_exact_runtime_us: f64,
    pub mean_sampled_runtime_us: f64,
    pub max_abs_sensitivity_diff: f64,
    pub mean_abs_sensitivity_diff: f64,
    pub max_abs_comparator_eqz_diff: f64,
    pub max_probe_exact_eqz_err: f64,
    pub max_probe_sampled_eqz_err: f64,
}

/// Aggregated summary of sub-sweep `(d)` (`UMQ-4`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct K8AuditSummary {
    pub tasks: usize,
    pub exact_all_deterministic: bool,
    pub sampled_all_deterministic: bool,
    pub max_learner_conservation_err: f64,
    pub max_learner_tick_diff: u64,
    pub max_probe_exact_eqz_err: f64,
    pub max_probe_sampled_eqz_err: f64,
    pub total_exact_runtime_us: u64,
    pub total_sampled_runtime_us: u64,
    pub rows: Vec<K8AuditRowSummary>,
}

/// Complete JSON report emitted by `arkhe explore-m5`.
/// Per-cell summary row in Phase W2 heterogeneous vs homogeneous `k_hi`-only sweep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W2HeterogeneousRowSummary {
    pub task_id: String,
    pub family: String,
    pub k_lo_bits: u8,
    pub k_hi_bits: u8,
    pub noise_label: String,
    pub q_per_bit: f64,
    pub epsilon_lo: f64,
    pub epsilon_hi: f64,
    pub seeds: usize,
    pub het_lock_rate: f64,
    pub hom_lock_rate: f64,
    pub het_median_t_lock: Option<u64>,
    pub hom_median_t_lock: Option<u64>,
    pub lock_wtl_het_vs_hom: PairedWinTieLoss,
    pub mdl_wtl_het_vs_hom: PairedWinTieLoss,
    pub het_mean_l_struct_bits: f64,
    pub hom_mean_l_struct_bits: f64,
    pub het_mean_width_tag_and_conv_bits: f64,
    pub het_mean_trunc_ext_nodes: f64,
    pub het_mean_l_data_ext_bits: f64,
    pub hom_mean_l_data_ext_bits: f64,
    pub het_mean_l_total_ext_bits: f64,
    pub hom_mean_l_total_ext_bits: f64,
    pub mean_delta_l_struct_bits: f64,
    pub mean_delta_l_data_ext_bits: f64,
    pub mean_delta_l_total_ext_bits: f64,
    pub het_mean_bit_ops: f64,
    pub hom_mean_bit_ops: f64,
    pub max_conservation_err: f64,
    pub typing_errors_total: u64,
    pub proof_errors_total: u64,
    pub sprout_blocked_max_nodes_total: u64,
}

/// Aggregated Phase W2 sweep summary for `explore-m5 --mode w2-heterogeneous`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W2HeterogeneousSummary {
    pub cells: usize,
    pub total_lock_wtl_het_vs_hom: PairedWinTieLoss,
    pub total_mdl_wtl_het_vs_hom: PairedWinTieLoss,
    pub clean_mdl_wtl_het_vs_hom: PairedWinTieLoss,
    pub noisy_mdl_wtl_het_vs_hom: PairedWinTieLoss,
    pub mean_delta_l_struct_bits: f64,
    pub mean_delta_l_total_ext_bits: f64,
    pub mean_kt_regret_het_vs_hom: f64,
    pub max_conservation_err: f64,
    pub typing_errors_total: u64,
    pub proof_errors_total: u64,
    pub sprout_blocked_max_nodes_total: u64,
    pub w2_mdl_net_savings_cells: usize,
    pub rows: Vec<W2HeterogeneousRowSummary>,
}

/// Top-level JSON report emitted by `arkhe explore-m5`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M5ExploreReport {
    pub provenance: BuildProvenance,
    pub mode: String,
    pub seed_offset: u64,
    pub banks: usize,
    pub seeds_per_bank: usize,
    pub total_seeds: usize,
    pub wall_clock_seconds: f64,
    pub t_20_seconds: f64,
    pub common_stream_digest_all_identical: bool,
    pub max_tick_diff: u64,
    pub max_conservation_err: f64,
    pub cliff_counters: CliffCountersSummary,
    pub accounting_audit: W1AccountingAudit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_after: Option<BeforeAfterSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w1_factorial: Option<W1FactorialSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub g53b_ablation: Option<G53bAblationSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k8_audit: Option<K8AuditSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trunc_transfer: Option<TruncTransferSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w2_heterogeneous: Option<W2HeterogeneousSummary>,
}

/// Validates `explore-m5` seed ranges against `src/stats.rs` (`0..=19` and `4_000..=4_199` allowed).
///
/// # Errors
///
/// Returns an error if `banks == 0`, `seeds == 0`, or the range overlaps any protected range.
pub fn check_explore_m5_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
) -> Result<usize, String> {
    if banks == 0 || seeds == 0 {
        return Err("explore-m5 requires --banks >= 1 and --seeds >= 1".to_owned());
    }
    let total_seeds = banks
        .checked_mul(seeds)
        .ok_or_else(|| "explore-m5 banks * seeds overflows usize".to_owned())?;
    let total_u64 = u64::try_from(total_seeds).unwrap_or(u64::MAX);
    check_milestone_seed_range(EXPLORE_M5_SUITE_ID, seed_offset, total_u64, false)?;
    Ok(total_seeds)
}

fn median_option_u64(vals: &[Option<u64>]) -> Option<u64> {
    let mut present: Vec<u64> = vals.iter().copied().flatten().collect();
    if present.is_empty() {
        return None;
    }
    present.sort_unstable();
    Some(present[present.len() / 2])
}

fn mean_f64(vals: impl Iterator<Item = f64>, count: usize) -> f64 {
    if count == 0 {
        0.0
    } else {
        vals.sum::<f64>() / (count as f64)
    }
}

fn run_parallel<T, R, F>(items: Vec<T>, threads: Option<usize>, f: F) -> Result<Vec<R>, String>
where
    T: Send + Sync,
    R: Send,
    F: Fn(&T) -> Result<R, String> + Sync,
{
    let n_items = items.len();
    if n_items == 0 {
        return Ok(Vec::new());
    }
    let workers = threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .clamp(1, n_items);
    if workers == 1 {
        return items.iter().map(f).collect();
    }
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<Result<R, String>>>> =
        (0..n_items).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if idx >= n_items {
                        break;
                    }
                    let res = f(&items[idx]);
                    *results[idx].lock().expect("result mutex") = Some(res);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().expect("result mutex").expect("slot filled"))
        .collect()
}

fn arm_trace_record(
    gate: &str,
    task: &str,
    regime: crate::stats::GateRegime,
    seed: u64,
    arm: &ArmW1Metrics,
) -> BindingTraceRecord {
    let outcome = if arm.cliff.guardrail_bound() || arm.audit_status == AuditStatus::Excluded {
        "excluded"
    } else if arm.locked {
        "pass"
    } else {
        "fail"
    };
    BindingTraceRecord {
        suite: EXPLORE_M5_SUITE_ID,
        gate: gate.to_owned(),
        task: task.to_owned(),
        regime: Some(regime),
        seed: Some(seed),
        arm: Some(arm.arm_label.clone()),
        outcome,
        solved: arm.locked,
        counters: BindingCounters::from_cliff(&arm.cliff, None),
        arms: Vec::new(),
    }
}

fn summarize_before_after(
    tasks: &[WidthTaskSpec],
    cases: &[BeforeAfterCaseResult],
) -> BeforeAfterSummary {
    let mut grouped: BTreeMap<&str, Vec<&BeforeAfterCaseResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }
    let mut total_wtl = PairedWinTieLoss::default();
    let mut rows = Vec::with_capacity(tasks.len());
    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let mut cell_wtl = PairedWinTieLoss::default();
        for c in cell {
            let o = compare_paired_locks(c.prequential.t_lock, c.legacy.t_lock);
            cell_wtl.record(o);
            total_wtl.record(o);
        }
        let leg_locks: Vec<Option<u64>> = cell.iter().map(|c| c.legacy.t_lock).collect();
        let pre_locks: Vec<Option<u64>> = cell.iter().map(|c| c.prequential.t_lock).collect();
        rows.push(BeforeAfterRowSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            is_stateful: task.is_stateful,
            width_bits: task.width.bits(),
            q_per_bit: task.noise.q_per_bit(),
            seeds: n,
            noise_telemetry: cell[0].noise_telemetry,
            legacy_lock_rate: (leg_locks.iter().filter(|t| t.is_some()).count() as f64)
                / (n as f64),
            prequential_lock_rate: (pre_locks.iter().filter(|t| t.is_some()).count() as f64)
                / (n as f64),
            legacy_median_t_lock: median_option_u64(&leg_locks),
            prequential_median_t_lock: median_option_u64(&pre_locks),
            lock_wtl_preq_vs_legacy: cell_wtl,
            legacy_mean_l_total_ext: mean_f64(cell.iter().map(|c| c.legacy.l_total_ext_bits), n),
            prequential_mean_l_total_ext: mean_f64(
                cell.iter().map(|c| c.prequential.l_total_ext_bits),
                n,
            ),
            legacy_mean_raw_evals: mean_f64(cell.iter().map(|c| c.legacy.raw_node_evals as f64), n),
            prequential_mean_raw_evals: mean_f64(
                cell.iter().map(|c| c.prequential.raw_node_evals as f64),
                n,
            ),
        });
    }
    BeforeAfterSummary {
        cells: rows.len(),
        total_lock_wtl_preq_vs_legacy: total_wtl,
        rows,
    }
}

fn summarize_w1_factorial(
    tasks: &[WidthTaskSpec],
    cases: &[W1FactorialCaseResult],
) -> W1FactorialSummary {
    let mut grouped: BTreeMap<&str, Vec<&W1FactorialCaseResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }
    let mut clean_lock_wtl = PairedWinTieLoss::default();
    let mut noisy_lock_wtl = PairedWinTieLoss::default();
    let mut clean_mdl_wtl = PairedWinTieLoss::default();
    let mut noisy_mdl_wtl = PairedWinTieLoss::default();
    let mut rows = Vec::with_capacity(tasks.len());

    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let mut cell_lock_wtl = PairedWinTieLoss::default();
        let mut cell_mdl_wtl = PairedWinTieLoss::default();
        for c in cell {
            let lo = compare_paired_locks(c.native.t_lock, c.bitsliced.t_lock);
            let mo = compare_paired_lower_better(
                c.native.l_total_ext_bits,
                c.bitsliced.l_total_ext_bits,
                MDL_TIE_TOL,
            );
            cell_lock_wtl.record(lo);
            cell_mdl_wtl.record(mo);
            if task.noise.is_clean() {
                clean_lock_wtl.record(lo);
                clean_mdl_wtl.record(mo);
            } else {
                noisy_lock_wtl.record(lo);
                noisy_mdl_wtl.record(mo);
            }
        }
        let nat_locks: Vec<Option<u64>> = cell.iter().map(|c| c.native.t_lock).collect();
        let bit_locks: Vec<Option<u64>> = cell.iter().map(|c| c.bitsliced.t_lock).collect();

        let baseline_count = cell[0].baselines.len();
        let mut baselines = Vec::with_capacity(baseline_count);
        for b_idx in 0..baseline_count {
            let b_name = cell[0].baselines[b_idx].name.clone();
            let b_locks: Vec<Option<u64>> =
                cell.iter().map(|c| c.baselines[b_idx].t_lock).collect();
            baselines.push(BaselineRowSummary {
                name: b_name,
                lock_rate: (b_locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
                median_t_lock: median_option_u64(&b_locks),
                mean_clean_match_rate: mean_f64(
                    cell.iter()
                        .map(|c| c.baselines[b_idx].overall_clean_match_rate),
                    n,
                ),
                mean_l_struct_bits: mean_f64(
                    cell.iter().map(|c| c.baselines[b_idx].l_struct_bits),
                    n,
                ),
                mean_l_data_ext_bits: mean_f64(
                    cell.iter().map(|c| c.baselines[b_idx].l_data_ext_bits),
                    n,
                ),
                mean_l_total_ext_bits: mean_f64(
                    cell.iter().map(|c| c.baselines[b_idx].l_total_ext_bits),
                    n,
                ),
                mean_budget_consumed: mean_f64(
                    cell.iter()
                        .map(|c| c.baselines[b_idx].budget_consumed as f64),
                    n,
                ),
            });
        }

        let yard_em = cell[0].yardstick.epsilon_machine.as_ref();
        rows.push(W1FactorialRowSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            noise_label: task.noise.label(),
            seeds: n,
            noise_telemetry: cell[0].noise_telemetry,
            yardstick_c_mu_bits: yard_em.map(|em| em.c_mu_bits),
            yardstick_h_mu_bits_per_symbol: yard_em.map(|em| em.h_mu_bits_per_symbol),
            native_lock_rate: (nat_locks.iter().filter(|t| t.is_some()).count() as f64)
                / (n as f64),
            bitsliced_lock_rate: (bit_locks.iter().filter(|t| t.is_some()).count() as f64)
                / (n as f64),
            native_median_t_lock: median_option_u64(&nat_locks),
            bitsliced_median_t_lock: median_option_u64(&bit_locks),
            lock_wtl_native_vs_bitsliced: cell_lock_wtl,
            mdl_wtl_native_vs_bitsliced: cell_mdl_wtl,
            native_mean_l_struct_bits: mean_f64(cell.iter().map(|c| c.native.l_struct_bits), n),
            native_mean_l_data_ext_bits: mean_f64(cell.iter().map(|c| c.native.l_data_ext_bits), n),
            native_mean_l_total_ext_bits: mean_f64(
                cell.iter().map(|c| c.native.l_total_ext_bits),
                n,
            ),
            bitsliced_mean_l_struct_bits: mean_f64(
                cell.iter().map(|c| c.bitsliced.l_struct_bits),
                n,
            ),
            bitsliced_mean_l_data_ext_bits: mean_f64(
                cell.iter().map(|c| c.bitsliced.l_data_ext_bits),
                n,
            ),
            bitsliced_mean_l_total_ext_bits: mean_f64(
                cell.iter().map(|c| c.bitsliced.l_total_ext_bits),
                n,
            ),
            native_mean_substrate_ticks: mean_f64(
                cell.iter().map(|c| c.native.substrate_ticks as f64),
                n,
            ),
            bitsliced_mean_substrate_ticks: mean_f64(
                cell.iter().map(|c| c.bitsliced.substrate_ticks as f64),
                n,
            ),
            native_mean_raw_evals: mean_f64(cell.iter().map(|c| c.native.raw_node_evals as f64), n),
            bitsliced_mean_raw_evals: mean_f64(
                cell.iter().map(|c| c.bitsliced.raw_node_evals as f64),
                n,
            ),
            native_mean_bit_ops: mean_f64(cell.iter().map(|c| c.native.bit_ops as f64), n),
            bitsliced_mean_bit_ops: mean_f64(cell.iter().map(|c| c.bitsliced.bit_ops as f64), n),
            baselines,
        });
    }

    W1FactorialSummary {
        cells: rows.len(),
        clean_lock_wtl_native_vs_bitsliced: clean_lock_wtl,
        noisy_lock_wtl_native_vs_bitsliced: noisy_lock_wtl,
        clean_mdl_wtl_native_vs_bitsliced: clean_mdl_wtl,
        noisy_mdl_wtl_native_vs_bitsliced: noisy_mdl_wtl,
        rows,
    }
}

fn summarize_g53b_ablation(
    tasks: &[WidthTaskSpec],
    cases: &[G53bAblationCaseResult],
) -> G53bAblationSummary {
    let mut grouped: BTreeMap<&str, Vec<&G53bAblationCaseResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }
    let mut total_lock_wtl = PairedWinTieLoss::default();
    let mut total_mdl_wtl = PairedWinTieLoss::default();
    let mut rows = Vec::with_capacity(tasks.len());
    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let mut cell_lock_wtl = PairedWinTieLoss::default();
        let mut cell_mdl_wtl = PairedWinTieLoss::default();
        for c in cell {
            let lo = compare_paired_locks(c.graded.t_lock, c.binary_match_mismatch.t_lock);
            let mo = compare_paired_lower_better(
                c.graded.l_total_ext_bits,
                c.binary_match_mismatch.l_total_ext_bits,
                MDL_TIE_TOL,
            );
            cell_lock_wtl.record(lo);
            cell_mdl_wtl.record(mo);
            total_lock_wtl.record(lo);
            total_mdl_wtl.record(mo);
        }
        let g_locks: Vec<Option<u64>> = cell.iter().map(|c| c.graded.t_lock).collect();
        let b_locks: Vec<Option<u64>> = cell
            .iter()
            .map(|c| c.binary_match_mismatch.t_lock)
            .collect();
        rows.push(G53bAblationRowSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            noise_label: task.noise.label(),
            seeds: n,
            noise_telemetry: cell[0].noise_telemetry,
            graded_lock_rate: (g_locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
            binary_lock_rate: (b_locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
            graded_median_t_lock: median_option_u64(&g_locks),
            binary_median_t_lock: median_option_u64(&b_locks),
            lock_wtl_graded_vs_binary: cell_lock_wtl,
            mdl_wtl_graded_vs_binary: cell_mdl_wtl,
            graded_mean_l_total_ext_bits: mean_f64(
                cell.iter().map(|c| c.graded.l_total_ext_bits),
                n,
            ),
            binary_mean_l_total_ext_bits: mean_f64(
                cell.iter()
                    .map(|c| c.binary_match_mismatch.l_total_ext_bits),
                n,
            ),
            graded_mean_raw_evals: mean_f64(cell.iter().map(|c| c.graded.raw_node_evals as f64), n),
            binary_mean_raw_evals: mean_f64(
                cell.iter()
                    .map(|c| c.binary_match_mismatch.raw_node_evals as f64),
                n,
            ),
            graded_mean_bit_ops: mean_f64(cell.iter().map(|c| c.graded.bit_ops as f64), n),
            binary_mean_bit_ops: mean_f64(
                cell.iter().map(|c| c.binary_match_mismatch.bit_ops as f64),
                n,
            ),
        });
    }
    G53bAblationSummary {
        cells: rows.len(),
        total_lock_wtl_graded_vs_binary: total_lock_wtl,
        total_mdl_wtl_graded_vs_binary: total_mdl_wtl,
        rows,
    }
}

fn summarize_k8_audit(
    tasks: &[WidthTaskSpec],
    cases: &[K8SensitivityAuditResult],
) -> K8AuditSummary {
    let mut grouped: BTreeMap<&str, Vec<&K8SensitivityAuditResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }
    let mut rows = Vec::with_capacity(tasks.len());
    let mut exact_all_det = true;
    let mut sampled_all_det = true;
    let mut max_cons = 0.0f64;
    let mut max_tick = 0u64;
    let mut max_probe_ex = 0.0f64;
    let mut max_probe_sa = 0.0f64;
    let mut total_ex_us = 0u64;
    let mut total_sa_us = 0u64;

    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let locks: Vec<Option<u64>> = cell.iter().map(|c| c.learner_t_lock).collect();
        let ex_det = cell.iter().all(|c| c.exact_deterministic);
        let sa_det = cell.iter().all(|c| c.sampled_deterministic);
        let row_cons = cell
            .iter()
            .map(|c| c.learner_conservation_err)
            .fold(0.0f64, f64::max);
        let row_tick = cell.iter().map(|c| c.learner_tick_diff).max().unwrap_or(0);
        let row_probe_ex = cell
            .iter()
            .map(|c| c.probe_exact_eqz_diff_from_algebraic)
            .fold(0.0f64, f64::max);
        let row_probe_sa = cell
            .iter()
            .map(|c| c.probe_sampled_eqz_diff_from_algebraic)
            .fold(0.0f64, f64::max);
        exact_all_det &= ex_det;
        sampled_all_det &= sa_det;
        max_cons = max_cons.max(row_cons);
        max_tick = max_tick.max(row_tick);
        max_probe_ex = max_probe_ex.max(row_probe_ex);
        max_probe_sa = max_probe_sa.max(row_probe_sa);
        total_ex_us = total_ex_us.saturating_add(cell.iter().map(|c| c.exact_runtime_us).sum());
        total_sa_us = total_sa_us.saturating_add(cell.iter().map(|c| c.sampled_runtime_us).sum());

        rows.push(K8AuditRowSummary {
            task_id: task.id.clone(),
            seeds: n,
            lock_rate: (locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
            median_t_lock: median_option_u64(&locks),
            max_learner_conservation_err: row_cons,
            max_learner_tick_diff: row_tick,
            exact_all_deterministic: ex_det,
            sampled_all_deterministic: sa_det,
            mean_exact_node_evals: mean_f64(cell.iter().map(|c| c.exact_node_evals as f64), n),
            mean_sampled_node_evals: mean_f64(cell.iter().map(|c| c.sampled_node_evals as f64), n),
            mean_exact_runtime_us: mean_f64(cell.iter().map(|c| c.exact_runtime_us as f64), n),
            mean_sampled_runtime_us: mean_f64(cell.iter().map(|c| c.sampled_runtime_us as f64), n),
            max_abs_sensitivity_diff: cell
                .iter()
                .map(|c| c.max_abs_sensitivity_diff)
                .fold(0.0f64, f64::max),
            mean_abs_sensitivity_diff: mean_f64(
                cell.iter().map(|c| c.mean_abs_sensitivity_diff),
                n,
            ),
            max_abs_comparator_eqz_diff: cell
                .iter()
                .map(|c| c.max_abs_comparator_eqz_diff)
                .fold(0.0f64, f64::max),
            max_probe_exact_eqz_err: row_probe_ex,
            max_probe_sampled_eqz_err: row_probe_sa,
        });
    }

    K8AuditSummary {
        tasks: rows.len(),
        exact_all_deterministic: exact_all_det,
        sampled_all_deterministic: sampled_all_det,
        max_learner_conservation_err: max_cons,
        max_learner_tick_diff: max_tick,
        max_probe_exact_eqz_err: max_probe_ex,
        max_probe_sampled_eqz_err: max_probe_sa,
        total_exact_runtime_us: total_ex_us,
        total_sampled_runtime_us: total_sa_us,
        rows,
    }
}

fn summarize_w2_heterogeneous(
    tasks: &[W2TaskSpec],
    cases: &[W2HeterogeneousCaseResult],
) -> W2HeterogeneousSummary {
    let mut grouped: BTreeMap<&str, Vec<&W2HeterogeneousCaseResult>> = BTreeMap::new();
    for c in cases {
        grouped.entry(c.task_id.as_str()).or_default().push(c);
    }
    let (mut total_lock_wtl, mut total_mdl_wtl) =
        (PairedWinTieLoss::default(), PairedWinTieLoss::default());
    let (mut clean_mdl_wtl, mut noisy_mdl_wtl) =
        (PairedWinTieLoss::default(), PairedWinTieLoss::default());
    let mut max_cons = 0.0f64;
    let (mut typing_tot, mut proof_tot, mut blocked_tot) = (0u64, 0u64, 0u64);
    let mut rows = Vec::with_capacity(tasks.len());

    for task in tasks {
        let Some(cell) = grouped.get(task.id.as_str()) else {
            continue;
        };
        let n = cell.len();
        let (mut cell_lock, mut cell_mdl) =
            (PairedWinTieLoss::default(), PairedWinTieLoss::default());
        let mut cell_cons = 0.0f64;
        let (mut cell_typing, mut cell_proof, mut cell_blocked) = (0u64, 0u64, 0u64);
        for c in cell {
            let lo = compare_paired_locks(c.het.arm.t_lock, c.hom.arm.t_lock);
            let mo = compare_paired_lower_better(
                c.het.arm.l_total_ext_bits,
                c.hom.arm.l_total_ext_bits,
                MDL_TIE_TOL,
            );
            cell_lock.record(lo);
            cell_mdl.record(mo);
            total_lock_wtl.record(lo);
            total_mdl_wtl.record(mo);
            if task.noise.is_clean() {
                clean_mdl_wtl.record(mo);
            } else {
                noisy_mdl_wtl.record(mo);
            }
            cell_cons = cell_cons
                .max(c.het.arm.max_abs_conservation_err)
                .max(c.hom.arm.max_abs_conservation_err);
            cell_typing += c.het.typing_errors + c.hom.typing_errors;
            cell_proof += c.het.proof_errors + c.hom.proof_errors;
            cell_blocked +=
                c.het.arm.cliff.sprout_blocked_max_nodes + c.hom.arm.cliff.sprout_blocked_max_nodes;
        }
        max_cons = max_cons.max(cell_cons);
        typing_tot += cell_typing;
        proof_tot += cell_proof;
        blocked_tot += cell_blocked;
        let het_locks: Vec<Option<u64>> = cell.iter().map(|c| c.het.arm.t_lock).collect();
        let hom_locks: Vec<Option<u64>> = cell.iter().map(|c| c.hom.arm.t_lock).collect();
        rows.push(W2HeterogeneousRowSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            k_lo_bits: task.k_lo.bits(),
            k_hi_bits: task.k_hi.bits(),
            noise_label: task.noise.label(),
            q_per_bit: task.noise.q_per_bit(),
            epsilon_lo: cell[0].epsilon_lo,
            epsilon_hi: cell[0].epsilon_hi,
            seeds: n,
            het_lock_rate: (het_locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
            hom_lock_rate: (hom_locks.iter().filter(|t| t.is_some()).count() as f64) / (n as f64),
            het_median_t_lock: median_option_u64(&het_locks),
            hom_median_t_lock: median_option_u64(&hom_locks),
            lock_wtl_het_vs_hom: cell_lock,
            mdl_wtl_het_vs_hom: cell_mdl,
            het_mean_l_struct_bits: mean_f64(cell.iter().map(|c| c.het.arm.l_struct_bits), n),
            hom_mean_l_struct_bits: mean_f64(cell.iter().map(|c| c.hom.arm.l_struct_bits), n),
            het_mean_width_tag_and_conv_bits: mean_f64(
                cell.iter().map(|c| c.het.width_tag_and_conv_bits),
                n,
            ),
            het_mean_trunc_ext_nodes: mean_f64(
                cell.iter().map(|c| c.het.trunc_ext_nodes as f64),
                n,
            ),
            het_mean_l_data_ext_bits: mean_f64(cell.iter().map(|c| c.het.arm.l_data_ext_bits), n),
            hom_mean_l_data_ext_bits: mean_f64(cell.iter().map(|c| c.hom.arm.l_data_ext_bits), n),
            het_mean_l_total_ext_bits: mean_f64(cell.iter().map(|c| c.het.arm.l_total_ext_bits), n),
            hom_mean_l_total_ext_bits: mean_f64(cell.iter().map(|c| c.hom.arm.l_total_ext_bits), n),
            mean_delta_l_struct_bits: mean_f64(cell.iter().map(|c| c.delta_l_struct_bits), n),
            mean_delta_l_data_ext_bits: mean_f64(cell.iter().map(|c| c.delta_l_data_ext_bits), n),
            mean_delta_l_total_ext_bits: mean_f64(cell.iter().map(|c| c.delta_l_total_ext_bits), n),
            het_mean_bit_ops: mean_f64(cell.iter().map(|c| c.het.arm.bit_ops as f64), n),
            hom_mean_bit_ops: mean_f64(cell.iter().map(|c| c.hom.arm.bit_ops as f64), n),
            max_conservation_err: cell_cons,
            typing_errors_total: cell_typing,
            proof_errors_total: cell_proof,
            sprout_blocked_max_nodes_total: cell_blocked,
        });
    }
    let cells = rows.len();
    let w2_mdl_net_savings_cells = rows
        .iter()
        .filter(|r| r.mean_delta_l_total_ext_bits < 0.0)
        .count();
    W2HeterogeneousSummary {
        cells,
        total_lock_wtl_het_vs_hom: total_lock_wtl,
        total_mdl_wtl_het_vs_hom: total_mdl_wtl,
        clean_mdl_wtl_het_vs_hom: clean_mdl_wtl,
        noisy_mdl_wtl_het_vs_hom: noisy_mdl_wtl,
        mean_delta_l_struct_bits: mean_f64(rows.iter().map(|r| r.mean_delta_l_struct_bits), cells),
        mean_delta_l_total_ext_bits: mean_f64(
            rows.iter().map(|r| r.mean_delta_l_total_ext_bits),
            cells,
        ),
        mean_kt_regret_het_vs_hom: mean_f64(
            rows.iter().map(|r| r.mean_delta_l_data_ext_bits),
            cells,
        ),
        max_conservation_err: max_cons,
        typing_errors_total: typing_tot,
        proof_errors_total: proof_tot,
        sprout_blocked_max_nodes_total: blocked_tot,
        w2_mdl_net_savings_cells,
        rows,
    }
}

/// Runs `arkhe explore-m5` for `mode`, `seed_offset..seed_offset + banks*seeds`, optional
/// thread count, and optional binding-trace JSONL path.
///
/// # Errors
///
/// Returns an error if seed-range validation, sweep execution, or trace I/O fails.
pub fn run_m5_explore(
    mode: WidthSweepMode,
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    threads: Option<usize>,
    binding_trace_path: Option<&Path>,
) -> Result<M5ExploreReport, String> {
    let total_seeds = check_explore_m5_seed_range(seed_offset, seeds, banks)?;
    let seed_list: Vec<u64> = (0..total_seeds)
        .map(|i| seed_offset.saturating_add(i as u64))
        .collect();
    let t_start = Instant::now();

    let run_ba = matches!(mode, WidthSweepMode::All | WidthSweepMode::BeforeAfter);
    let run_w1 = matches!(mode, WidthSweepMode::All | WidthSweepMode::W1Factorial);
    let run_g53b = matches!(mode, WidthSweepMode::All | WidthSweepMode::G53bAblation);
    let run_k8 = matches!(mode, WidthSweepMode::All | WidthSweepMode::K8Audit);
    let run_trunc = matches!(mode, WidthSweepMode::TruncTransfer);
    let run_w2 = matches!(mode, WidthSweepMode::W2Heterogeneous);

    let ba_tasks = if run_ba {
        before_after_tasks()
    } else {
        Vec::new()
    };
    let w1_tasks = if run_w1 {
        w1_factorial_tasks()
    } else {
        Vec::new()
    };
    let g53b_tasks = if run_g53b {
        g53b_ablation_tasks()
    } else {
        Vec::new()
    };
    let k8_tasks = if run_k8 { k8_audit_tasks() } else { Vec::new() };

    let ba_items: Vec<(&WidthTaskSpec, u64)> = ba_tasks
        .iter()
        .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
        .collect();
    let ba_cases = run_parallel(ba_items, threads, |&(t, s)| run_before_after_case(t, s))?;

    let w1_items: Vec<(&WidthTaskSpec, u64)> = w1_tasks
        .iter()
        .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
        .collect();
    let w1_cases = run_parallel(w1_items, threads, |&(t, s)| run_w1_factorial_case(t, s))?;

    let g53b_items: Vec<(&WidthTaskSpec, u64)> = g53b_tasks
        .iter()
        .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
        .collect();
    let g53b_cases = run_parallel(g53b_items, threads, |&(t, s)| run_g53b_ablation_case(t, s))?;

    let k8_items: Vec<(&WidthTaskSpec, u64)> = k8_tasks
        .iter()
        .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
        .collect();
    let k8_cases = run_parallel(k8_items, threads, |&(t, s)| run_k8_audit_case(t, s))?;

    let (trunc_tasks, trunc_cache, trunc_cases) = if run_trunc {
        let tasks = trunc_transfer_tasks();
        let source_specs = unique_trunc_source_specs(&tasks, &seed_list);
        let hoisted_pairs = run_parallel(source_specs, threads, |(key, sub)| {
            Ok((key.clone(), run_hoisted_source(sub, key.seed)))
        })?;
        let cache: BTreeMap<SourceCacheKey, HoistedSourceEntry> =
            hoisted_pairs.into_iter().collect();
        let items: Vec<(&TruncTransferTaskSpec, u64)> = tasks
            .iter()
            .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
            .collect();
        let cases = run_parallel(items, threads, |&(t, s)| {
            run_trunc_transfer_case(t, s, &cache)
        })?;
        (tasks, cache, cases)
    } else {
        (Vec::new(), BTreeMap::new(), Vec::new())
    };
    let (w2_tasks, w2_cases) = if run_w2 {
        let tasks = w2_heterogeneous_tasks();
        let items: Vec<(&W2TaskSpec, u64)> = tasks
            .iter()
            .flat_map(|t| seed_list.iter().map(move |&s| (t, s)))
            .collect();
        let cases = run_parallel(items, threads, |&(t, s)| run_w2_heterogeneous_case(t, s))?;
        (tasks, cases)
    } else {
        (Vec::new(), Vec::new())
    };

    let mut all_digests_ok = true;
    let mut arms: Vec<&ArmW1Metrics> = Vec::new();
    let mut traces: Vec<BindingTraceRecord> = Vec::new();
    let collect_traces = binding_trace_path.is_some();

    for c in &ba_cases {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.legacy);
        arms.push(&c.prequential);
        if collect_traces {
            let reg = if c.q_per_bit == 0.0 {
                crate::stats::GateRegime::Clean
            } else {
                crate::stats::GateRegime::Noisy
            };
            traces.push(arm_trace_record(
                "before_after",
                &c.task_id,
                reg,
                c.seed,
                &c.legacy,
            ));
            traces.push(arm_trace_record(
                "before_after",
                &c.task_id,
                reg,
                c.seed,
                &c.prequential,
            ));
        }
    }
    for c in &w1_cases {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.native);
        arms.push(&c.bitsliced);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                crate::stats::GateRegime::Clean
            } else {
                crate::stats::GateRegime::Noisy
            };
            traces.push(arm_trace_record(
                "w1_factorial",
                &c.task_id,
                reg,
                c.seed,
                &c.native,
            ));
            traces.push(arm_trace_record(
                "w1_factorial",
                &c.task_id,
                reg,
                c.seed,
                &c.bitsliced,
            ));
        }
    }
    for c in &g53b_cases {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.graded);
        arms.push(&c.binary_match_mismatch);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                crate::stats::GateRegime::Clean
            } else {
                crate::stats::GateRegime::Noisy
            };
            traces.push(arm_trace_record(
                "g53b_ablation",
                &c.task_id,
                reg,
                c.seed,
                &c.graded,
            ));
            traces.push(arm_trace_record(
                "g53b_ablation",
                &c.task_id,
                reg,
                c.seed,
                &c.binary_match_mismatch,
            ));
        }
    }

    for c in &trunc_cases {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.arm_a.arm);
        arms.push(&c.arm_b.arm);
        arms.push(&c.arm_c.arm);
        if collect_traces {
            let reg = c.regime.to_gate_regime();
            for arm_out in [&c.arm_a, &c.arm_b, &c.arm_c] {
                traces.push(arm_trace_record(
                    "trunc_transfer",
                    &c.task_id,
                    reg,
                    c.seed,
                    &arm_out.arm,
                ));
            }
        }
    }
    for c in &w2_cases {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.het.arm);
        arms.push(&c.hom.arm);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                crate::stats::GateRegime::Clean
            } else {
                crate::stats::GateRegime::Noisy
            };
            for arm in [&c.het.arm, &c.hom.arm] {
                traces.push(arm_trace_record(
                    "w2_heterogeneous",
                    &c.task_id,
                    reg,
                    c.seed,
                    arm,
                ));
            }
        }
    }

    let accounting_audit = audit_w1_arms(&arms, all_digests_ok);
    let mut cliff_counters = accounting_audit.cliff_totals;
    let mut max_tick_diff = accounting_audit.max_tick_diff;
    let mut max_conservation_err = accounting_audit.max_conservation_err;

    for c in &k8_cases {
        cliff_counters.accumulate(&c.cliff);
        max_tick_diff = max_tick_diff.max(c.learner_tick_diff);
        max_conservation_err = max_conservation_err.max(c.learner_conservation_err);
        if collect_traces {
            let outcome = if c.cliff.guardrail_bound() {
                "excluded"
            } else if c.learner_t_lock.is_some() {
                "pass"
            } else {
                "fail"
            };
            traces.push(BindingTraceRecord {
                suite: EXPLORE_M5_SUITE_ID,
                gate: "k8_audit".to_owned(),
                task: c.task_id.clone(),
                regime: Some(if c.task_id.ends_with("clean") {
                    crate::stats::GateRegime::Clean
                } else {
                    crate::stats::GateRegime::Noisy
                }),
                seed: Some(c.seed),
                arm: Some("k8_audit".to_owned()),
                outcome,
                solved: c.learner_t_lock.is_some(),
                counters: BindingCounters::from_cliff(&c.cliff, None),
                arms: Vec::new(),
            });
        }
    }

    if let Some(trace_path) = binding_trace_path {
        if let Some(parent) = trace_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed creating trace directory: {err}"))?;
        }
        let mut buf = String::new();
        for rec in &traces {
            let line = serde_json::to_string(rec)
                .map_err(|err| format!("binding trace serialize error: {err}"))?;
            buf.push_str(&line);
            buf.push('\n');
        }
        fs::write(trace_path, buf).map_err(|err| {
            format!(
                "failed writing binding trace {}: {err}",
                trace_path.display()
            )
        })?;
    }

    let wall_clock_seconds = t_start.elapsed().as_secs_f64();
    let t_20_seconds = wall_clock_seconds * 20.0 / (total_seeds as f64);

    Ok(M5ExploreReport {
        provenance: BuildProvenance::current(),
        mode: mode.as_str().to_owned(),
        seed_offset,
        banks,
        seeds_per_bank: seeds,
        total_seeds,
        wall_clock_seconds,
        t_20_seconds,
        common_stream_digest_all_identical: all_digests_ok,
        max_tick_diff,
        max_conservation_err,
        cliff_counters,
        accounting_audit,
        before_after: run_ba.then(|| summarize_before_after(&ba_tasks, &ba_cases)),
        w1_factorial: run_w1.then(|| summarize_w1_factorial(&w1_tasks, &w1_cases)),
        g53b_ablation: run_g53b.then(|| summarize_g53b_ablation(&g53b_tasks, &g53b_cases)),
        k8_audit: run_k8.then(|| summarize_k8_audit(&k8_tasks, &k8_cases)),
        trunc_transfer: run_trunc
            .then(|| summarize_trunc_transfer(&trunc_tasks, &trunc_cache, &trunc_cases)),
        w2_heterogeneous: run_w2.then(|| summarize_w2_heterogeneous(&w2_tasks, &w2_cases)),
    })
}
