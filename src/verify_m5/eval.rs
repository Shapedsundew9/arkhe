//! Core data structures and parallel execution engine for `arkhe verify-m5` (`DR #67`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::harness::bank_exec::ExploreRuntimeProjection;
use crate::harness::event_table::EventTable;
use crate::harness::study::{BindingCounters, BindingTraceRecord};
use crate::harness::transfer_runner::record_source;
use crate::harness::transfer_runner::{
    AuditStatus, HoistedSourceEntry, SourceAccountingAudit, SourceCacheKey, run_hoisted_source,
};
use crate::harness::trunc_transfer::{
    TruncTransferCaseResult, TruncTransferTaskSpec, audit_trunc_source_accounting,
    run_trunc_transfer_case, unique_trunc_source_specs,
};
use crate::harness::width_runner::{
    ArmW1Metrics, G53bAblationCaseResult, K8SensitivityAuditResult, W1AccountingAudit,
    W1FactorialCaseResult, W2HeterogeneousCaseResult, audit_w1_arms, run_g53b_ablation_case,
    run_k8_audit_case, run_w1_factorial_case_no_baselines, run_w2_heterogeneous_case,
};
use crate::harness::width_tasks::{W2TaskSpec, WidthTaskSpec};
use crate::stats::{
    GateRegime, PairedEffectSuiteAudit, PairedNonInferiorityResult, PairedSuperiorityResult,
    StratifiedGateAudit,
};
use crate::structural::ConsolidationWorkRates;
use crate::verify_m5::controls::M5ControlsSummary;
use crate::verify_m5::registry::{LockedG53bTask, LockedG55Task};

/// Extended cliff counters that always serialize `consolidation_budget_exhausted` explicitly (`DR #67`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct M5CliffCounters {
    #[serde(flatten)]
    pub base: CliffCountersSummary,
    pub consolidation_budget_exhausted: u64,
}

impl M5CliffCounters {
    /// Constructs [`M5CliffCounters`] from a base summary and explicit consolidation counter.
    #[must_use]
    pub const fn from_parts(
        base: CliffCountersSummary,
        consolidation_budget_exhausted: u64,
    ) -> Self {
        Self {
            base,
            consolidation_budget_exhausted,
        }
    }

    /// Accumulates another [`M5CliffCounters`] into `self`.
    pub fn accumulate(&mut self, other: &Self) {
        self.base.accumulate(&other.base);
        self.consolidation_budget_exhausted = self
            .consolidation_budget_exhausted
            .saturating_add(other.consolidation_budget_exhausted);
    }

    /// Accumulates a base [`CliffCountersSummary`] and consolidation count into `self`.
    pub fn accumulate_base(&mut self, base: &CliffCountersSummary, consol: u64) {
        self.base.accumulate(base);
        self.consolidation_budget_exhausted =
            self.consolidation_budget_exhausted.saturating_add(consol);
    }
}

/// Element-wise max of two [`CliffCountersSummary`] records.
#[must_use]
pub fn max_cliff_two(a: &CliffCountersSummary, b: &CliffCountersSummary) -> CliffCountersSummary {
    a.max(b)
}

/// Confirmatory gate report for one Milestone M5 gate (`G5.1`–`G5.5`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M5GateReport {
    pub gate: String,
    pub description: String,
    pub passed: bool,
    pub excluded_cases: usize,
    pub passed_cases: usize,
    pub failed_cases: usize,
    pub total_cases: usize,
    pub empirical_rate: f64,
    pub cliff_counters: M5CliffCounters,
    pub failures: Vec<String>,
    pub stratified: StratifiedGateAudit,
}

/// Non-gating Rule-11 characterization row (`T2_MultiView:k4` and `7` §5.3 Opt A W2 cells).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M5CharacterizationRow {
    pub task_id: String,
    pub gate: String,
    pub regime: GateRegime,
    pub seeds: usize,
    pub passed: bool,
    pub failures: Vec<String>,
    pub tail_metrics: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_superiority: Option<PairedSuperiorityResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_non_inferiority: Option<PairedNonInferiorityResult>,
}

/// Complete Milestone M5 confirmatory verification report emitted by `arkhe verify-m5`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M5VerificationReport {
    pub schema_version: u32,
    pub provenance: BuildProvenance,
    pub axiom_set_version: String,
    pub work_rates: ConsolidationWorkRates,
    pub seed_offset: u64,
    pub seeds_per_bank: usize,
    pub banks: usize,
    pub total_seeds: usize,
    pub enforce_pooled_cp: bool,
    pub threads_used: usize,
    pub wall_clock_seconds: f64,
    pub runtime_projection: ExploreRuntimeProjection,
    pub all_passed: bool,
    pub overall_passed: bool,
    pub excluded_cases: usize,
    pub cliff_counters: M5CliffCounters,
    /// Event-driven search per family, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    pub gates: Vec<M5GateReport>,
    pub paired_effect_audit: PairedEffectSuiteAudit,
    pub characterization: Vec<M5CharacterizationRow>,
    pub controls: M5ControlsSummary,
    pub source_accounting_audit: SourceAccountingAudit,
    pub w1_accounting_audit: W1AccountingAudit,
    pub section_wall_seconds: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trunc_witness_exported: Option<String>,
}

/// Collected task episodes grouped by task index for deterministic gate evaluation.
pub struct M5BatchDataset {
    pub g53a_tasks: Vec<WidthTaskSpec>,
    pub g53a_by_task: Vec<Vec<W1FactorialCaseResult>>,
    pub g53b_tasks: Vec<LockedG53bTask>,
    pub g53b_by_task: Vec<Vec<G53bAblationCaseResult>>,
    pub g54_tasks: Vec<TruncTransferTaskSpec>,
    pub g54_by_task: Vec<Vec<TruncTransferCaseResult>>,
    pub g54_source_cache: BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    pub g55_tasks: Vec<LockedG55Task>,
    pub g55_by_task: Vec<Vec<W2HeterogeneousCaseResult>>,
    pub k8_tasks: Vec<WidthTaskSpec>,
    pub k8_by_task: Vec<Vec<K8SensitivityAuditResult>>,
    pub source_accounting_audit: SourceAccountingAudit,
    pub w1_accounting_audit: W1AccountingAudit,
    pub total_cliff: M5CliffCounters,
    pub event_search_table: EventTable,
    pub threads_used: usize,
    pub section_wall_seconds: BTreeMap<String, f64>,
}

fn run_parallel<T, R, F>(
    items: Vec<T>,
    threads: Option<usize>,
    f: F,
) -> Result<(Vec<R>, usize), String>
where
    T: Send + Sync,
    R: Send,
    F: Fn(&T) -> Result<R, String> + Sync,
{
    let n_items = items.len();
    if n_items == 0 {
        return Ok((Vec::new(), 1));
    }
    let workers = threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .clamp(1, n_items);
    if workers == 1 {
        let out: Result<Vec<R>, String> = items.iter().map(f).collect();
        return out.map(|v| (v, 1));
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
    let out = results
        .into_iter()
        .map(|m| m.into_inner().expect("result mutex").expect("slot filled"))
        .collect::<Result<Vec<R>, String>>()?;
    Ok((out, workers))
}

fn arm_trace(
    gate: &str,
    task: &str,
    regime: GateRegime,
    seed: u64,
    arm: &ArmW1Metrics,
    consol: Option<u64>,
) -> BindingTraceRecord {
    let outcome = if arm.cliff.guardrail_bound() || arm.audit_status == AuditStatus::Excluded {
        "excluded"
    } else if arm.locked {
        "pass"
    } else {
        "fail"
    };
    BindingTraceRecord {
        suite: "verify-m5",
        gate: gate.to_owned(),
        task: task.to_owned(),
        regime: Some(regime),
        seed: Some(seed),
        arm: Some(arm.arm_label.clone()),
        outcome,
        solved: arm.locked,
        counters: BindingCounters::from_cliff(&arm.cliff, consol),
        arms: Vec::new(),
    }
}

/// Runs all `57` locked `verify-m5` tasks across `seed_list` and optionally writes a binding trace.
///
/// # Errors
///
/// Returns an error if any task execution or binding-trace write fails.
#[allow(clippy::too_many_arguments)]
pub fn run_m5_batch(
    g53a_tasks: Vec<WidthTaskSpec>,
    g53b_tasks: Vec<LockedG53bTask>,
    g54_tasks: Vec<TruncTransferTaskSpec>,
    g55_tasks: Vec<LockedG55Task>,
    k8_tasks: Vec<WidthTaskSpec>,
    seed_list: &[u64],
    threads: Option<usize>,
    binding_trace_path: Option<&Path>,
) -> Result<M5BatchDataset, String> {
    let total_seeds = seed_list.len();

    let mut section_wall_seconds = BTreeMap::new();

    let t_hoist = std::time::Instant::now();
    let source_specs = unique_trunc_source_specs(&g54_tasks, seed_list);
    let (hoisted_pairs, w_hoist) = run_parallel(source_specs, threads, |(key, sub)| {
        Ok((key.clone(), run_hoisted_source(sub, key.seed)))
    })?;
    let g54_source_cache: BTreeMap<SourceCacheKey, HoistedSourceEntry> =
        hoisted_pairs.into_iter().collect();
    section_wall_seconds.insert("G5.4_hoist".to_owned(), t_hoist.elapsed().as_secs_f64());

    enum M5WorkItem<'a> {
        G53a(usize, usize, &'a WidthTaskSpec, u64),
        G53b(usize, usize, &'a WidthTaskSpec, u64),
        G54(usize, usize, &'a TruncTransferTaskSpec, u64),
        G55(usize, usize, &'a W2TaskSpec, u64),
        K8(usize, usize, &'a WidthTaskSpec, u64),
    }

    enum M5WorkOutput {
        G53a(usize, usize, W1FactorialCaseResult),
        G53b(usize, usize, G53bAblationCaseResult),
        G54(usize, usize, Box<TruncTransferCaseResult>),
        G55(usize, usize, W2HeterogeneousCaseResult),
        K8(usize, usize, K8SensitivityAuditResult),
    }

    // Queue heavy W2 (G5.5) and W1 (G5.3a) tasks first in a single work-stealing pool
    // so long tasks overlap and straggler barriers across sections are eliminated.
    let mut work_items = Vec::new();
    for (t_idx, item) in g55_tasks.iter().enumerate() {
        for (s_idx, &seed) in seed_list.iter().enumerate() {
            work_items.push(M5WorkItem::G55(t_idx, s_idx, &item.spec, seed));
        }
    }
    for (t_idx, task) in g53a_tasks.iter().enumerate() {
        for (s_idx, &seed) in seed_list.iter().enumerate() {
            work_items.push(M5WorkItem::G53a(t_idx, s_idx, task, seed));
        }
    }
    for (t_idx, item) in g53b_tasks.iter().enumerate() {
        for (s_idx, &seed) in seed_list.iter().enumerate() {
            work_items.push(M5WorkItem::G53b(t_idx, s_idx, &item.spec, seed));
        }
    }
    for (t_idx, task) in g54_tasks.iter().enumerate() {
        for (s_idx, &seed) in seed_list.iter().enumerate() {
            work_items.push(M5WorkItem::G54(t_idx, s_idx, task, seed));
        }
    }
    for (t_idx, task) in k8_tasks.iter().enumerate() {
        for (s_idx, &seed) in seed_list.iter().enumerate() {
            work_items.push(M5WorkItem::K8(t_idx, s_idx, task, seed));
        }
    }

    let t_pool = std::time::Instant::now();
    let (outputs, w_pool) = run_parallel(work_items, threads, |item| match item {
        M5WorkItem::G53a(ti, si, t, s) => Ok(M5WorkOutput::G53a(
            *ti,
            *si,
            run_w1_factorial_case_no_baselines(t, *s)?,
        )),
        M5WorkItem::G53b(ti, si, t, s) => {
            Ok(M5WorkOutput::G53b(*ti, *si, run_g53b_ablation_case(t, *s)?))
        }
        M5WorkItem::G54(ti, si, t, s) => Ok(M5WorkOutput::G54(
            *ti,
            *si,
            Box::new(run_trunc_transfer_case(t, *s, &g54_source_cache)?),
        )),
        M5WorkItem::G55(ti, si, t, s) => Ok(M5WorkOutput::G55(
            *ti,
            *si,
            run_w2_heterogeneous_case(t, *s)?,
        )),
        M5WorkItem::K8(ti, si, t, s) => Ok(M5WorkOutput::K8(*ti, *si, run_k8_audit_case(t, *s)?)),
    })?;
    section_wall_seconds.insert("unified_pool".to_owned(), t_pool.elapsed().as_secs_f64());

    let mut g53a_slots: Vec<Vec<Option<W1FactorialCaseResult>>> = (0..g53a_tasks.len())
        .map(|_| (0..total_seeds).map(|_| None).collect())
        .collect();
    let mut g53b_slots: Vec<Vec<Option<G53bAblationCaseResult>>> = (0..g53b_tasks.len())
        .map(|_| (0..total_seeds).map(|_| None).collect())
        .collect();
    let mut g54_slots: Vec<Vec<Option<TruncTransferCaseResult>>> = (0..g54_tasks.len())
        .map(|_| (0..total_seeds).map(|_| None).collect())
        .collect();
    let mut g55_slots: Vec<Vec<Option<W2HeterogeneousCaseResult>>> = (0..g55_tasks.len())
        .map(|_| (0..total_seeds).map(|_| None).collect())
        .collect();
    let mut k8_slots: Vec<Vec<Option<K8SensitivityAuditResult>>> = (0..k8_tasks.len())
        .map(|_| (0..total_seeds).map(|_| None).collect())
        .collect();

    for out in outputs {
        match out {
            M5WorkOutput::G53a(ti, si, v) => g53a_slots[ti][si] = Some(v),
            M5WorkOutput::G53b(ti, si, v) => g53b_slots[ti][si] = Some(v),
            M5WorkOutput::G54(ti, si, v) => g54_slots[ti][si] = Some(*v),
            M5WorkOutput::G55(ti, si, v) => g55_slots[ti][si] = Some(v),
            M5WorkOutput::K8(ti, si, v) => k8_slots[ti][si] = Some(v),
        }
    }

    let g53a_by_task: Vec<Vec<W1FactorialCaseResult>> = g53a_slots
        .into_iter()
        .map(|row| row.into_iter().map(|o| o.expect("g53a slot")).collect())
        .collect();
    let g53b_by_task: Vec<Vec<G53bAblationCaseResult>> = g53b_slots
        .into_iter()
        .map(|row| row.into_iter().map(|o| o.expect("g53b slot")).collect())
        .collect();
    let g54_by_task: Vec<Vec<TruncTransferCaseResult>> = g54_slots
        .into_iter()
        .map(|row| row.into_iter().map(|o| o.expect("g54 slot")).collect())
        .collect();
    let g55_by_task: Vec<Vec<W2HeterogeneousCaseResult>> = g55_slots
        .into_iter()
        .map(|row| row.into_iter().map(|o| o.expect("g55 slot")).collect())
        .collect();
    let k8_by_task: Vec<Vec<K8SensitivityAuditResult>> = k8_slots
        .into_iter()
        .map(|row| row.into_iter().map(|o| o.expect("k8 slot")).collect())
        .collect();

    let g53a_flat: Vec<&W1FactorialCaseResult> =
        g53a_by_task.iter().flat_map(|v| v.iter()).collect();
    let g53b_flat: Vec<&G53bAblationCaseResult> =
        g53b_by_task.iter().flat_map(|v| v.iter()).collect();
    let g54_owned: Vec<TruncTransferCaseResult> = g54_by_task.iter().flatten().cloned().collect();
    let g55_flat: Vec<&W2HeterogeneousCaseResult> =
        g55_by_task.iter().flat_map(|v| v.iter()).collect();
    let k8_flat: Vec<&K8SensitivityAuditResult> =
        k8_by_task.iter().flat_map(|v| v.iter()).collect();

    let threads_used = w_hoist.max(w_pool);
    let source_accounting_audit =
        audit_trunc_source_accounting(&g54_tasks, &g54_source_cache, &g54_owned);

    let mut all_digests_ok = true;
    let mut arms: Vec<&ArmW1Metrics> = Vec::new();
    let mut total_cliff = M5CliffCounters::default();
    let collect_traces = binding_trace_path.is_some() || crate::harness::study::trace_enabled();
    let mut traces: Vec<BindingTraceRecord> = Vec::new();

    for c in &g53a_flat {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.native);
        arms.push(&c.bitsliced);
        total_cliff.accumulate_base(&c.native.cliff, 0);
        total_cliff.accumulate_base(&c.bitsliced.cliff, 0);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                GateRegime::Clean
            } else {
                GateRegime::Noisy
            };
            traces.push(arm_trace(
                "G5.3a",
                &c.task_id,
                reg,
                c.seed,
                &c.native,
                Some(0),
            ));
            traces.push(arm_trace(
                "G5.3a",
                &c.task_id,
                reg,
                c.seed,
                &c.bitsliced,
                Some(0),
            ));
        }
    }
    for c in &g53b_flat {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.graded);
        arms.push(&c.binary_match_mismatch);
        total_cliff.accumulate_base(&c.graded.cliff, 0);
        total_cliff.accumulate_base(&c.binary_match_mismatch.cliff, 0);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                GateRegime::Clean
            } else {
                GateRegime::Noisy
            };
            traces.push(arm_trace(
                "G5.3b",
                &c.task_id,
                reg,
                c.seed,
                &c.graded,
                Some(0),
            ));
            traces.push(arm_trace(
                "G5.3b",
                &c.task_id,
                reg,
                c.seed,
                &c.binary_match_mismatch,
                Some(0),
            ));
        }
    }
    for c in &g54_owned {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.arm_a.arm);
        arms.push(&c.arm_b.arm);
        arms.push(&c.arm_c.arm);
        total_cliff.accumulate_base(&c.source_a.cliff, c.source_a.consolidation_budget_exhausted);
        for arm_out in [&c.arm_a, &c.arm_b, &c.arm_c] {
            total_cliff.accumulate_base(&arm_out.arm.cliff, arm_out.consolidation_budget_exhausted);
            if collect_traces {
                traces.push(arm_trace(
                    "G5.4",
                    &c.task_id,
                    c.regime.to_gate_regime(),
                    c.seed,
                    &arm_out.arm,
                    Some(arm_out.consolidation_budget_exhausted),
                ));
            }
        }
    }
    for c in &g55_flat {
        all_digests_ok &= c.common_stream_digest_identical;
        arms.push(&c.het.arm);
        arms.push(&c.hom.arm);
        total_cliff.accumulate_base(&c.het.arm.cliff, 0);
        total_cliff.accumulate_base(&c.hom.arm.cliff, 0);
        if collect_traces {
            let reg = if c.noise_label == "clean" {
                GateRegime::Clean
            } else {
                GateRegime::Noisy
            };
            traces.push(arm_trace(
                "G5.5",
                &c.task_id,
                reg,
                c.seed,
                &c.het.arm,
                Some(0),
            ));
            traces.push(arm_trace(
                "G5.5",
                &c.task_id,
                reg,
                c.seed,
                &c.hom.arm,
                Some(0),
            ));
        }
    }
    for c in &k8_flat {
        total_cliff.accumulate_base(&c.cliff, 0);
        if collect_traces {
            let outcome = if c.cliff.guardrail_bound() {
                "excluded"
            } else if c.learner_t_lock.is_some() {
                "pass"
            } else {
                "fail"
            };
            let reg = if c.task_id.ends_with("clean") {
                GateRegime::Clean
            } else {
                GateRegime::Noisy
            };
            traces.push(BindingTraceRecord {
                suite: "verify-m5",
                gate: "K8Audit".to_owned(),
                task: c.task_id.clone(),
                regime: Some(reg),
                seed: Some(c.seed),
                arm: Some("k8_audit".to_owned()),
                outcome,
                solved: c.learner_t_lock.is_some(),
                counters: BindingCounters::from_cliff(&c.cliff, Some(0)),
                arms: Vec::new(),
            });
        }
    }

    if let Some(trace_path) = binding_trace_path {
        if let Some(parent) = trace_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed creating binding trace dir: {err}"))?;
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
    } else if crate::harness::study::trace_enabled() {
        for rec in traces {
            crate::harness::study::emit(rec);
        }
    }

    let w1_accounting_audit = audit_w1_arms(&arms, all_digests_ok);
    let mut event_search_table = EventTable::default();
    for (key, entry) in &g54_source_cache {
        let regime = format!("{:?}", key.regime);
        record_source(&mut event_search_table, &key.source_id, &regime, entry);
    }
    let mut record = |family: &str, task: &str, clean: bool, arm: &ArmW1Metrics| {
        let regime = if clean { "Clean" } else { "Noisy" };
        event_search_table.record(family, &arm.arm_label, task, regime, &arm.events);
    };
    for c in &g53a_flat {
        for arm in [&c.native, &c.bitsliced] {
            record("G5.3a", &c.task_id, c.noise_label == "clean", arm);
        }
    }
    for c in &g53b_flat {
        for arm in [&c.graded, &c.binary_match_mismatch] {
            record("G5.3b", &c.task_id, c.noise_label == "clean", arm);
        }
    }
    for c in &g54_owned {
        let clean = c.regime.to_gate_regime() == GateRegime::Clean;
        for arm in [&c.arm_a, &c.arm_b, &c.arm_c] {
            record("G5.4", &c.task_id, clean, &arm.arm);
        }
    }
    for c in &g55_flat {
        for arm in [&c.het.arm, &c.hom.arm] {
            record("G5.5", &c.task_id, c.noise_label == "clean", arm);
        }
    }
    for c in &k8_flat {
        let regime = if c.task_id.ends_with("clean") {
            "Clean"
        } else {
            "Noisy"
        };
        event_search_table.record("K8Audit", "k8_audit", &c.task_id, regime, &c.events);
    }

    Ok(M5BatchDataset {
        g53a_tasks,
        g53a_by_task,
        g53b_tasks,
        g53b_by_task,
        g54_tasks,
        g54_by_task,
        g54_source_cache,
        g55_tasks,
        g55_by_task,
        k8_tasks,
        k8_by_task,
        source_accounting_audit,
        w1_accounting_audit,
        total_cliff,
        event_search_table,
        threads_used,
        section_wall_seconds,
    })
}
