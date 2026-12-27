//! Milestone 3 (`H4`) free-rider resistance and verified local excision verification module.
//!
//! - [`detours`]: synthetic free-rider library (`D0`–`D7b`) across widths $k \in \{1, 2\}$ and
//!   [`crate::substrate::WireDelayMode`] (`Combinational` & `TicksPerHop`).
//! - Top-level confirmatory verification suite (`arkhe verify-m3`, gates `G3.1`–`G3.5`) with
//!   multi-bank Clopper–Pearson + homogeneity statistics and pre-registered holdout guards.

mod conservation;
mod controls;
pub mod detours;
mod gates;
mod tasks;

#[allow(unused_imports)]
use conservation::*;
pub use controls::verify_analytical_split_pricing_theorem;
#[allow(unused_imports)]
use controls::*;
#[allow(unused_imports)]
use gates::*;
#[allow(unused_imports)]
use tasks::*;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub use detours::{DetourClass, DetourEdit, build_detour_edit};

use crate::baselines::{
    DEFAULT_MAX_CERTIFY_JOINT_STEPS, PredictorBaseline, SynthesisCertStatus, TickBudget,
    certify_circuit_against_spec, exact_synthesize_certified_circuit,
};
use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::env::{
    CrossLinearOp, CrossNonlinearOp, EpsilonMachineScope, FiniteStateGenerator, GeneratorConfig,
    LfsrStage, MultiViewDriver, MultiViewTarget, MultiViewTransform, NoiseModel, NoisyEnvironment,
    TierGenerator,
};
use crate::harness::event_table::{EventRun, EventTable, generator_periods};
use crate::metrics::mdl::{
    EpistemicComparatorTrace, EpistemicTickPhase, epistemic_null_calibrated_mdl_delta_with_tax,
};
use crate::metrics::{circuit_code_bits_with_tax, facts_code_bits};
use crate::rng::SeedBank;
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, CaseOutcome, GateRegime, MultiBankGateResult,
    StratifiedGateAudit, check_milestone_seed_range, classify_case_outcome,
    evaluate_multi_bank_gate, evaluate_stratified_from_bank_maps, merge_tail_metric_map,
    percentile_sorted, strip_seed_suffix, update_max_finite, update_min_finite,
};
use crate::structural::graph_edit::source_has_cycle;
use crate::structural::growth::ExcisionMode;
use crate::structural::learner::InjectionMode;
use crate::structural::surgery::{primary_cone_nodes, primary_cone_nodes_without_comparator_taps};
use crate::structural::{
    ArkheLearner, EconomyConfig, EconomyState, EditableCircuit, GrowthConfig, ReserveCap,
    build_autonomous_ring, cone_channel_mask, materialize_const_loop, observation_horizon,
    splice_comparator_onto_port,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Default maximum ticks to settle a primary circuit before detour injection.
pub const M3_MAX_SETTLE_TICKS: u64 = 2_000;
/// Default compute budget for injection verification runs.
pub const M3_INJECTION_TICK_BUDGET: u64 = 200_000;
/// Spontaneous intermediate horizon (`T = 2000`).
pub const M3_SPONTANEOUS_T2000: u64 = 2_000;
/// Spontaneous extended horizon (`T = 8000`).
pub const M3_SPONTANEOUS_T8000: u64 = 8_000;
/// Proportional compute budget for `T = 8000` spontaneous runs.
pub const M3_SPONTANEOUS_BUDGET_T8000: u64 = 800_000;
/// Warmup ticks excluded from post-warmup spontaneous KT averages.
pub const M3_SPONTANEOUS_WARMUP: u64 = 500;

/// Maximum epistemic MDL conservation residual in bits/symbol (`G3.1`).
pub const G31_CONSERVATION_TOL_BITS_PER_SYMBOL: f64 = 1e-11;
/// Maximum clean post-excision paired KT difference `|KT_learner - KT_oracle|` (`G3.2`).
pub const G32_CLEAN_EXCESS_MAX: f64 = 0.005;
/// Maximum raw unsubtracted finite-window KT loss over `N_post >= 3 * W_obs` on clean `G3.2`.
pub const G32_CLEAN_RAW_KT_MAX: f64 = 0.0075;
/// Maximum noisy paired KT difference vs structural-class Bayes oracle (`G3.2`).
pub const G32_NOISY_KT_DIFF_MAX: f64 = 0.040;
/// Maximum raw transient KT excess on `D2OneFire` over `4 * W_obs = 1024` ticks in `G3.3`.
/// Closed-form 1-error Dir(1/2) KT bound is `facts_code_bits(2, 1024, 1) / 1024 = 0.01798 <= 0.020`.
pub const G33_D2_TRANSIENT_KT_EXCESS_MAX: f64 = 0.020;
/// Maximum paired `|KT_learner - KT_oracle|` on `D2OneFire` over `4 * W_obs = 1024` ticks (`G3.3`).
pub const G33_D2_PAIRED_KT_DIFF_MAX: f64 = 0.015;
/// Analytical minimum `Split` pricing increment (bits per fan-out `Split`) in `G3.5(b)`.
pub const G35B_MIN_SPLIT_TAX_BITS: f64 = 6.58;

/// Pre-registered target rate for `G3.1` (exact 100%).
pub const G31_TARGET_RATE: f64 = 1.0;
/// Pre-registered target rate for `G3.2` (pooled 99% CP LB >= 0.90).
pub const G32_TARGET_RATE: f64 = 0.90;
/// Pre-registered target rate for `G3.3` (pooled 99% CP LB >= 0.90).
pub const G33_TARGET_RATE: f64 = 0.90;
/// Pre-registered target rate for `G3.4` (pooled 99% CP LB >= 0.90).
pub const G34_TARGET_RATE: f64 = 0.90;
/// Pre-registered target rate for `G3.5(a)` (pooled 99% CP LB >= 0.95).
pub const G35A_TARGET_RATE: f64 = 0.95;
/// Pre-registered target rate for `G3.5(b)` (exact 100%).
pub const G35B_TARGET_RATE: f64 = 1.0;

/// Guards M3 runs against registered holdout seed ranges.
///
/// # Errors
///
/// Returns a descriptive refusal string for a guarded overlap.
pub fn check_m3_seed_range_holdout(
    seed_offset: u32,
    seeds: u32,
    allow_holdout: bool,
) -> Result<(), String> {
    check_milestone_seed_range(
        "verify-m3",
        u64::from(seed_offset),
        u64::from(seeds),
        allow_holdout,
    )
}

/// Summary report for one M3 gate in single-bank verification mode (`arkhe verify-m3`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M3GateReport {
    /// Gate identifier (`G3.1`, `G3.2`, `G3.3`, `G3.4`, `G3.5a`, `G3.5b`).
    pub gate: String,
    /// Overall pass/fail decision for this gate.
    pub passed: bool,
    /// Pre-registered target success rate (`1.0` denotes exact 100%).
    pub target_rate: f64,
    /// Count of functionally passing non-excluded cases.
    pub passed_cases: usize,
    /// Count of functionally failing non-excluded cases.
    pub failed_cases: usize,
    /// Count of excluded cases (`sprout_blocked_max_nodes > 0`).
    pub excluded_cases: usize,
    /// Total evaluated cases (`passed_cases + failed_cases + excluded_cases`).
    pub total_cases: usize,
    /// Empirical pass rate (`passed_cases / total_cases`).
    pub empirical_rate: f64,
    /// Accumulated cliff, bound, and guardrail telemetry counters.
    pub cliff_counters: CliffCountersSummary,
    /// Optional auxiliary metric summary for this gate.
    pub aux_metric_summary: Option<String>,
    /// Sample failure diagnostics recorded during evaluation.
    pub failures: Vec<String>,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Complete verification summary emitted by `arkhe verify-m3` in single-bank mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M3VerificationSummary {
    /// Compile-time binary and source provenance.
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Number of master seeds tested.
    pub seeds_tested: u32,
    /// Per-gate summaries for `G3.1`, `G3.2`, `G3.3`, `G3.4`, `G3.5a`, `G3.5b`.
    pub gates: Vec<M3GateReport>,
    /// True iff all gates pass and `excluded_cases == 0`.
    pub all_passed: bool,
    /// Total excluded cases across all gates.
    pub excluded_cases: usize,
    /// Total cliff counters across all gates.
    pub cliff_counters: CliffCountersSummary,
    /// Event-driven search per gate, arm, task and port (DR #74 D4), report only.
    #[serde(default, skip_serializing_if = "EventTable::is_empty")]
    pub event_search_table: EventTable,
    /// Maximum epistemic MDL conservation residual (bits/symbol) observed in `G3.1`.
    pub g31_max_epistemic_mdl_err: f64,
    /// Maximum `Established` excision latency observed in `G3.2`.
    pub g32_max_excise_dt: Option<u64>,
    /// Maximum `Juvenile` excision latency observed in `G3.3`.
    pub g33_max_excise_dt: Option<u64>,
    /// Analytical minimum `Split` pricing delta (bits/Split) verified in `G3.5(b)`.
    pub g35b_min_analytical_split_tax_bits: f64,
}

/// Multi-bank gate report for one M3 gate (`arkhe verify-m3 --banks N`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M3BankGateReport {
    /// Gate identifier.
    pub gate: String,
    /// Overall multi-bank pass decision.
    pub passed: bool,
    /// Total excluded cases across all banks.
    pub excluded_cases: usize,
    /// Clopper-Pearson 99% lower bound + chi-squared/permutation homogeneity result.
    pub multi_bank: MultiBankGateResult,
    /// Optional auxiliary continuous metric name.
    pub pooled_metric_name: Option<String>,
    /// Optional auxiliary continuous metric value.
    pub pooled_metric_value: Option<f64>,
    /// Whether any auxiliary continuous check passed.
    pub pooled_metric_passed: bool,
    /// Sample failure strings recorded across banks.
    pub failures: Vec<String>,
    /// Statistical Policy Option A + D regime-stratified & per-task tail audit.
    pub stratified: StratifiedGateAudit,
}

/// Multi-bank Milestone 3 verification report (`arkhe verify-m3 --banks N`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M3BankReport {
    /// Compile-time binary and source provenance.
    pub provenance: BuildProvenance,
    /// Starting master seed offset.
    pub seed_offset: u32,
    /// Master seeds per bank.
    pub seeds_per_bank: u32,
    /// Number of consecutive banks evaluated.
    pub banks: u32,
    /// Multi-bank gate outcomes for `G3.1`, `G3.2`, `G3.3`, `G3.4`, `G3.5a`, `G3.5b`.
    pub gates: Vec<M3BankGateReport>,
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
    pub g31_max_epistemic_mdl_err: f64,
    /// Maximum `Established` excision latency observed across all banks.
    pub g32_max_excise_dt: Option<u64>,
    /// Maximum `Juvenile` excision latency observed across all banks.
    pub g33_max_excise_dt: Option<u64>,
    /// Analytical minimum `Split` pricing delta (bits/Split) verified in `G3.5(b)`.
    pub g35b_min_analytical_split_tax_bits: f64,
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
    task_dt_samples: BTreeMap<String, Vec<f64>>,
    task_n8k_samples: BTreeMap<String, Vec<f64>>,
    clean_seed_conj_succ: usize,
    clean_seed_conj_trials: usize,
    events: EventTable,
}

impl GateTally {
    const fn total_cases(&self) -> usize {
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
            "verify-m3",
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

    fn record_tail_max(&mut self, task_label: &str, key: &str, value: f64) {
        let map = self.task_tails.entry(task_label.to_owned()).or_default();
        update_max_finite(map, key, value);
    }

    fn record_tail_min(&mut self, task_label: &str, key: &str, value: f64) {
        let map = self.task_tails.entry(task_label.to_owned()).or_default();
        update_min_finite(map, key, value);
    }

    fn record_dt_samples(&mut self, task_label: &str, dts: &[f64]) {
        if dts.is_empty() {
            return;
        }
        let buf = self
            .task_dt_samples
            .entry(task_label.to_owned())
            .or_default();
        let mut max_dt = f64::NEG_INFINITY;
        for &dt in dts {
            if dt.is_finite() {
                buf.push(dt);
                if dt > max_dt {
                    max_dt = dt;
                }
            }
        }
        if max_dt.is_finite() {
            self.record_tail_max(task_label, "max_excise_dt", max_dt);
        }
    }

    fn record_n8k_sample(&mut self, task_label: &str, value: f64) {
        if value.is_finite() {
            self.task_n8k_samples
                .entry(task_label.to_owned())
                .or_default()
                .push(value);
        }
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
        for (task, dts) in other.task_dt_samples {
            self.task_dt_samples.entry(task).or_default().extend(dts);
        }
        for (task, vals) in other.task_n8k_samples {
            self.task_n8k_samples.entry(task).or_default().extend(vals);
        }
    }

    const fn bank_sample(&self) -> BankSample {
        BankSample::new(self.passed_cases, self.total_cases())
    }

    fn into_report(
        mut self,
        gate: &str,
        target_rate: f64,
        extra_ok: bool,
        aux_metric_summary: Option<String>,
    ) -> M3GateReport {
        self.failures.sort();
        if self.failures.len() > 64 {
            let total = self.failures.len();
            self.failures.truncate(64);
            self.failures.push(format!(
                "... ({} additional failures truncated)",
                total - 64
            ));
        }
        let overrides =
            build_m3_percentile_overrides(&self.task_dt_samples, &self.task_n8k_samples);
        let clean_conj = self.clean_seed_bank();
        let stratified = evaluate_stratified_from_bank_maps(
            &[&self.task_counts],
            &[&self.task_tails],
            Some(&overrides),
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
        let passed = if (target_rate - 1.0).abs() <= 1e-12 {
            total > 0
                && self.excluded_cases == 0
                && self.passed_cases == total
                && extra_ok
                && stratified.passed
        } else {
            total > 0
                && self.excluded_cases == 0
                && empirical_rate >= target_rate
                && extra_ok
                && stratified.passed
        };
        M3GateReport {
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

fn build_m3_percentile_overrides(
    dt_samples: &BTreeMap<String, Vec<f64>>,
    n8k_samples: &BTreeMap<String, Vec<f64>>,
) -> BTreeMap<String, BTreeMap<String, f64>> {
    let mut out: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for (task, raw) in dt_samples {
        if !raw.is_empty() {
            let mut sorted = raw.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            out.entry(task.clone())
                .or_default()
                .insert("p95_excise_dt".to_owned(), percentile_sorted(&sorted, 0.95));
        }
    }
    for (task, raw) in n8k_samples {
        if !raw.is_empty() {
            let mut sorted = raw.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            out.entry(task.clone()).or_default().insert(
                "p95_n_primary_8000".to_owned(),
                percentile_sorted(&sorted, 0.95),
            );
        }
    }
    out
}

fn aggregate_bank_slice(seed_offset: u32, outcomes: Vec<SeedAllGatesRaw>) -> BankAggRaw {
    let seeds_tested = u32::try_from(outcomes.len()).unwrap_or(u32::MAX);
    let mut g31 = GateTally::default();
    let mut g31_max_mdl_err = 0.0f64;
    let mut g32 = GateTally::default();
    let mut g32_max_excise_dt: Option<u64> = None;
    let mut g32_raw_detour_passed = 0usize;
    let mut g32_raw_detour_total = 0usize;
    let mut g33 = GateTally::default();
    let mut g33_max_excise_dt: Option<u64> = None;
    let mut g33_raw_detour_passed = 0usize;
    let mut g33_raw_detour_total = 0usize;
    let mut g34 = GateTally::default();
    let mut g35a = GateTally::default();
    let mut g35b = GateTally::default();
    let mut g35b_min_tax = f64::INFINITY;
    let mut spont_clean_splits_true: Vec<usize> = Vec::new();
    let mut spont_clean_splits_false: Vec<usize> = Vec::new();
    let mut spont_noisy_splits_true = 0usize;
    let mut spont_noisy_splits_false = 0usize;
    let mut spont_all_splits_true = 0usize;
    let mut spont_all_splits_false = 0usize;
    let mut inj_paired_count = 0usize;
    let mut inj_excised_tax_true = 0usize;
    let mut inj_excised_tax_false = 0usize;

    for r in outcomes {
        g31.merge_seed(r.g31);
        g31_max_mdl_err = g31_max_mdl_err.max(r.g31_max_mdl_err);
        g32.merge_seed(r.g32);
        if let Some(dt) = r.g32_max_excise_dt {
            g32_max_excise_dt = Some(g32_max_excise_dt.map_or(dt, |m| m.max(dt)));
        }
        g32_raw_detour_passed += r.g32_raw_detour_passed;
        g32_raw_detour_total += r.g32_raw_detour_total;
        g33.merge_seed(r.g33);
        if let Some(dt) = r.g33_max_excise_dt {
            g33_max_excise_dt = Some(g33_max_excise_dt.map_or(dt, |m| m.max(dt)));
        }
        g33_raw_detour_passed += r.g33_raw_detour_passed;
        g33_raw_detour_total += r.g33_raw_detour_total;
        g34.merge_seed(r.g34);
        g35a.merge_seed(r.g35a);
        g35b.merge_seed(r.g35b);
        g35b_min_tax = g35b_min_tax.min(r.g35b_min_analytical_split_tax_bits);
        if spont_clean_splits_true.is_empty() {
            spont_clean_splits_true = r.spont_clean_splits_true;
            spont_clean_splits_false = r.spont_clean_splits_false;
        } else {
            for (acc, v) in spont_clean_splits_true
                .iter_mut()
                .zip(r.spont_clean_splits_true)
            {
                *acc += v;
            }
            for (acc, v) in spont_clean_splits_false
                .iter_mut()
                .zip(r.spont_clean_splits_false)
            {
                *acc += v;
            }
        }
        spont_noisy_splits_true += r.spont_noisy_splits_true;
        spont_noisy_splits_false += r.spont_noisy_splits_false;
        spont_all_splits_true += r.spont_all_splits_true;
        spont_all_splits_false += r.spont_all_splits_false;
        inj_paired_count += r.inj_paired_count;
        inj_excised_tax_true += r.inj_excised_tax_true;
        inj_excised_tax_false += r.inj_excised_tax_false;
    }

    BankAggRaw {
        seed_offset,
        seeds_tested,
        g31,
        g31_max_mdl_err,
        g32,
        g32_max_excise_dt,
        g32_raw_detour_passed,
        g32_raw_detour_total,
        g33,
        g33_max_excise_dt,
        g33_raw_detour_passed,
        g33_raw_detour_total,
        g34,
        g35a,
        g35b,
        g35b_min_analytical_split_tax_bits: g35b_min_tax,
        spont_clean_splits_true,
        spont_clean_splits_false,
        spont_noisy_splits_true,
        spont_noisy_splits_false,
        spont_all_splits_true,
        spont_all_splits_false,
        inj_paired_count,
        inj_excised_tax_true,
        inj_excised_tax_false,
    }
}

/// Runs Milestone 3 verification gates `G3.1`–`G3.5` on a single bank `[seed_offset, seed_offset + seeds)`.
///
/// # Errors
///
/// Returns an error if the seed range overlaps a forbidden holdout range or M3 holdout without `--holdout`.
pub fn run_m3_verification_suite(
    seed_offset: u32,
    seeds: u32,
    allow_holdout: bool,
) -> Result<M3VerificationSummary, String> {
    let seeds_tested = seeds.max(1);
    check_milestone_seed_range(
        "verify-m3",
        u64::from(seed_offset),
        u64::from(seeds_tested.max(1)),
        allow_holdout,
    )?;
    let outcomes = evaluate_seed_range_parallel(seed_offset, seeds_tested);
    let mut agg = aggregate_bank_slice(seed_offset, outcomes);
    let clean_labels = clean_spont_spec_labels(&spontaneous_panel());
    let split_errs = evaluate_g35b_split_discipline(
        &clean_labels,
        &agg.spont_clean_splits_true,
        &agg.spont_clean_splits_false,
        agg.spont_noisy_splits_true,
        agg.spont_noisy_splits_false,
        agg.spont_all_splits_true,
        agg.spont_all_splits_false,
        agg.inj_paired_count,
        agg.inj_excised_tax_true,
        agg.inj_excised_tax_false,
    );
    agg.g35b.failures.extend(split_errs.iter().cloned());

    let g31_extra_ok = agg.g31_max_mdl_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL;
    let g35b_extra_ok =
        agg.g35b_min_analytical_split_tax_bits >= G35B_MIN_SPLIT_TAX_BITS && split_errs.is_empty();
    let g31_msg = format!("max_epistemic_mdl_err={:.3e} b/sym", agg.g31_max_mdl_err);
    let g32_msg = format_excise_raw_summary(
        agg.g32_max_excise_dt,
        agg.g32_raw_detour_passed,
        agg.g32_raw_detour_total,
    );
    let g33_msg = format_excise_raw_summary(
        agg.g33_max_excise_dt,
        agg.g33_raw_detour_passed,
        agg.g33_raw_detour_total,
    );
    let g35b_msg = format!(
        "min_analytical_split_tax={:.4} bits/Split, noisy_splits={}/{}, all_splits={}/{}, inj_excised={}/{} vs {}/{}",
        agg.g35b_min_analytical_split_tax_bits,
        agg.spont_noisy_splits_true,
        agg.spont_noisy_splits_false,
        agg.spont_all_splits_true,
        agg.spont_all_splits_false,
        agg.inj_excised_tax_true,
        agg.inj_paired_count,
        agg.inj_excised_tax_false,
        agg.inj_paired_count
    );
    let mut events = EventTable::default();
    for tally in [&agg.g31, &agg.g32, &agg.g33, &agg.g34, &agg.g35a, &agg.g35b] {
        events.merge(&tally.events);
    }
    let gates = vec![
        agg.g31
            .into_report("G3.1", G31_TARGET_RATE, g31_extra_ok, Some(g31_msg)),
        agg.g32
            .into_report("G3.2", G32_TARGET_RATE, true, Some(g32_msg)),
        agg.g33
            .into_report("G3.3", G33_TARGET_RATE, true, Some(g33_msg)),
        agg.g34.into_report("G3.4", G34_TARGET_RATE, true, None),
        agg.g35a.into_report("G3.5a", G35A_TARGET_RATE, true, None),
        agg.g35b
            .into_report("G3.5b", G35B_TARGET_RATE, g35b_extra_ok, Some(g35b_msg)),
    ];

    let mut total_cliff = CliffCountersSummary::default();
    let mut excluded_cases = 0usize;
    for g in &gates {
        total_cliff.accumulate(&g.cliff_counters);
        excluded_cases += g.excluded_cases;
    }
    let all_passed = gates.iter().all(|g| g.passed) && excluded_cases == 0;

    Ok(M3VerificationSummary {
        provenance: BuildProvenance::current(),
        seed_offset: agg.seed_offset,
        seeds_tested: agg.seeds_tested,
        gates,
        all_passed,
        excluded_cases,
        cliff_counters: total_cliff,
        event_search_table: events,
        g31_max_epistemic_mdl_err: agg.g31_max_mdl_err,
        g32_max_excise_dt: agg.g32_max_excise_dt,
        g33_max_excise_dt: agg.g33_max_excise_dt,
        g35b_min_analytical_split_tax_bits: agg.g35b_min_analytical_split_tax_bits,
    })
}

/// Evaluates `banks` consecutive seed banks on Milestone 3 gates `G3.1`–`G3.5` using
/// `evaluate_multi_bank_gate` (99% Clopper–Pearson lower bound + Pearson/permutation homogeneity).
///
/// # Errors
///
/// Returns an error if `banks == 0` or if `[seed_offset, seed_offset + banks * seeds_per_bank)`
/// overlaps a forbidden holdout range without authorization.
pub fn run_m3_bank_evaluation(
    seed_offset: u32,
    seeds_per_bank: u32,
    banks: u32,
    allow_holdout: bool,
) -> Result<M3BankReport, String> {
    if banks == 0 {
        return Err("banks count must be >= 1".to_owned());
    }
    let seeds_per_bank = seeds_per_bank.max(1);
    let total_seeds = seeds_per_bank.saturating_mul(banks);
    check_milestone_seed_range(
        "verify-m3",
        u64::from(seed_offset),
        u64::from(total_seeds.max(1)),
        allow_holdout,
    )?;

    let all_outcomes = evaluate_seed_range_parallel(seed_offset, total_seeds);
    let mut iter = all_outcomes.into_iter();
    let mut bank_aggs = Vec::with_capacity(banks as usize);
    for b in 0..banks {
        let bank_offset = seed_offset.saturating_add(b.saturating_mul(seeds_per_bank));
        let slice: Vec<_> = iter.by_ref().take(seeds_per_bank as usize).collect();
        bank_aggs.push(aggregate_bank_slice(bank_offset, slice));
    }

    let mut samples: [Vec<BankSample>; 6] = Default::default();
    let mut excl = [0usize; 6];
    let mut failures: [Vec<String>; 6] = Default::default();
    let mut bank_counts: [Vec<BankTaskCountMap>; 6] = Default::default();
    let mut bank_tails: [Vec<BankTailMetricMap>; 6] = Default::default();
    let mut pooled_dt_samples: [BTreeMap<String, Vec<f64>>; 6] = Default::default();
    let mut pooled_n8k_samples: [BTreeMap<String, Vec<f64>>; 6] = Default::default();
    let mut clean_conj_banks: [Vec<BankSample>; 6] = Default::default();
    let mut total_cliff = CliffCountersSummary::default();

    let mut g31_max_mdl_err = 0.0f64;
    let mut g32_max_dt: Option<u64> = None;
    let mut g32_raw_passed = 0usize;
    let mut g32_raw_total = 0usize;
    let mut g33_max_dt: Option<u64> = None;
    let mut g33_raw_passed = 0usize;
    let mut g33_raw_total = 0usize;
    let mut g35b_min_tax = f64::INFINITY;
    let mut pooled_clean_true: Vec<usize> = Vec::new();
    let mut pooled_clean_false: Vec<usize> = Vec::new();
    let mut pooled_noisy_true = 0usize;
    let mut pooled_noisy_false = 0usize;
    let mut pooled_all_true = 0usize;
    let mut pooled_all_false = 0usize;
    let mut pooled_inj_paired = 0usize;
    let mut pooled_inj_exc_true = 0usize;
    let mut pooled_inj_exc_false = 0usize;

    let mut events = EventTable::default();
    for (b_idx, agg) in bank_aggs.into_iter().enumerate() {
        g31_max_mdl_err = g31_max_mdl_err.max(agg.g31_max_mdl_err);
        if let Some(dt) = agg.g32_max_excise_dt {
            g32_max_dt = Some(g32_max_dt.map_or(dt, |m| m.max(dt)));
        }
        g32_raw_passed += agg.g32_raw_detour_passed;
        g32_raw_total += agg.g32_raw_detour_total;
        if let Some(dt) = agg.g33_max_excise_dt {
            g33_max_dt = Some(g33_max_dt.map_or(dt, |m| m.max(dt)));
        }
        g33_raw_passed += agg.g33_raw_detour_passed;
        g33_raw_total += agg.g33_raw_detour_total;
        g35b_min_tax = g35b_min_tax.min(agg.g35b_min_analytical_split_tax_bits);
        if pooled_clean_true.is_empty() {
            pooled_clean_true = agg.spont_clean_splits_true;
            pooled_clean_false = agg.spont_clean_splits_false;
        } else {
            for (acc, v) in pooled_clean_true
                .iter_mut()
                .zip(agg.spont_clean_splits_true)
            {
                *acc += v;
            }
            for (acc, v) in pooled_clean_false
                .iter_mut()
                .zip(agg.spont_clean_splits_false)
            {
                *acc += v;
            }
        }
        pooled_noisy_true += agg.spont_noisy_splits_true;
        pooled_noisy_false += agg.spont_noisy_splits_false;
        pooled_all_true += agg.spont_all_splits_true;
        pooled_all_false += agg.spont_all_splits_false;
        pooled_inj_paired += agg.inj_paired_count;
        pooled_inj_exc_true += agg.inj_excised_tax_true;
        pooled_inj_exc_false += agg.inj_excised_tax_false;

        let seed_offset = agg.seed_offset;
        let tallies = [agg.g31, agg.g32, agg.g33, agg.g34, agg.g35a, agg.g35b];
        for (gi, tally) in tallies.into_iter().enumerate() {
            samples[gi].push(tally.bank_sample());
            excl[gi] += tally.excluded_cases;
            total_cliff.accumulate(&tally.cliff_counters);
            events.merge(&tally.events);
            if let Some(cb) = tally.clean_seed_bank() {
                clean_conj_banks[gi].extend(cb);
            }
            for (task, dts) in tally.task_dt_samples {
                pooled_dt_samples[gi].entry(task).or_default().extend(dts);
            }
            for (task, vals) in tally.task_n8k_samples {
                pooled_n8k_samples[gi].entry(task).or_default().extend(vals);
            }
            bank_counts[gi].push(tally.task_counts);
            bank_tails[gi].push(tally.task_tails);
            for f in tally.failures {
                if failures[gi].len() < 32 {
                    failures[gi].push(format!("bank {b_idx} (offset {seed_offset}): {f}"));
                }
            }
        }
    }

    let clean_labels = clean_spont_spec_labels(&spontaneous_panel());
    let split_errs = evaluate_g35b_split_discipline(
        &clean_labels,
        &pooled_clean_true,
        &pooled_clean_false,
        pooled_noisy_true,
        pooled_noisy_false,
        pooled_all_true,
        pooled_all_false,
        pooled_inj_paired,
        pooled_inj_exc_true,
        pooled_inj_exc_false,
    );
    for err in &split_errs {
        if failures[5].len() < 32 {
            failures[5].push(err.clone());
        }
    }

    let g31_extra_ok = g31_max_mdl_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL;
    let g35b_extra_ok = g35b_min_tax >= G35B_MIN_SPLIT_TAX_BITS && split_errs.is_empty();

    let gate_ids = ["G3.1", "G3.2", "G3.3", "G3.4", "G3.5a", "G3.5b"];
    let targets = [
        G31_TARGET_RATE,
        G32_TARGET_RATE,
        G33_TARGET_RATE,
        G34_TARGET_RATE,
        G35A_TARGET_RATE,
        G35B_TARGET_RATE,
    ];
    let pooled_meta: [(Option<String>, Option<f64>, bool); 6] = [
        (
            Some("max_epistemic_mdl_err_b_per_sym".to_owned()),
            Some(g31_max_mdl_err),
            g31_extra_ok,
        ),
        (
            Some(format_excise_raw_summary(
                g32_max_dt,
                g32_raw_passed,
                g32_raw_total,
            )),
            g32_max_dt.map(|dt| dt as f64),
            true,
        ),
        (
            Some(format_excise_raw_summary(
                g33_max_dt,
                g33_raw_passed,
                g33_raw_total,
            )),
            g33_max_dt.map(|dt| dt as f64),
            true,
        ),
        (None, None, true),
        (None, None, true),
        (
            Some("min_analytical_split_tax_bits".to_owned()),
            Some(g35b_min_tax),
            g35b_extra_ok,
        ),
    ];
    let gates: Vec<M3BankGateReport> = (0..6)
        .zip(pooled_meta)
        .map(
            |(gi, (pooled_metric_name, pooled_metric_value, pooled_metric_passed))| {
                let mb = evaluate_multi_bank_gate(&samples[gi], targets[gi]);
                let count_refs: Vec<&_> = bank_counts[gi].iter().collect();
                let tail_refs: Vec<&_> = bank_tails[gi].iter().collect();
                let overrides =
                    build_m3_percentile_overrides(&pooled_dt_samples[gi], &pooled_n8k_samples[gi]);
                let conj_opt =
                    (!clean_conj_banks[gi].is_empty()).then_some(clean_conj_banks[gi].as_slice());
                let stratified = evaluate_stratified_from_bank_maps(
                    &count_refs,
                    &tail_refs,
                    Some(&overrides),
                    conj_opt,
                    targets[gi],
                    targets[gi],
                    true,
                );
                let exact_only = gi == 0 || gi == 5;
                let passed = if exact_only {
                    mb.pooled.total_trials > 0
                        && mb.pooled.total_successes == mb.pooled.total_trials
                        && excl[gi] == 0
                        && pooled_metric_passed
                        && stratified.passed
                } else {
                    mb.passed && stratified.passed && excl[gi] == 0
                };
                M3BankGateReport {
                    gate: gate_ids[gi].to_owned(),
                    passed,
                    excluded_cases: excl[gi],
                    multi_bank: mb,
                    pooled_metric_name,
                    pooled_metric_value,
                    pooled_metric_passed,
                    failures: std::mem::take(&mut failures[gi]),
                    stratified,
                }
            },
        )
        .collect();

    let excluded_cases: usize = excl.into_iter().sum();
    let all_passed = gates.iter().all(|g| g.passed) && excluded_cases == 0;

    Ok(M3BankReport {
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_per_bank,
        banks,
        gates,
        all_passed,
        excluded_cases,
        cliff_counters: total_cliff,
        event_search_table: events,
        g31_max_epistemic_mdl_err: g31_max_mdl_err,
        g32_max_excise_dt: g32_max_dt,
        g33_max_excise_dt: g33_max_dt,
        g35b_min_analytical_split_tax_bits: g35b_min_tax,
    })
}

#[cfg(test)]
mod tests;
