//! Milestone M4b Phase 4 Confirmatory Verification Suite (`arkhe verify-m4b`, `DR #53` Locked).
//!
//! Shares the exact canonical paired 3-arm (`A` = wake-only, `B` = canonical `S-A` without
//! consolidation, `C` = canonical `S-A` with metered `1:1` consolidation under
//! [`ConsolidationWorkRates::canonical_v1`]) simulation engine from [`crate::harness::paired_runner`]
//! (zero duplicate trajectory simulation code), scores all five pre-registered `DR #53` gates
//! (`G4B.1`, `G4B.2`, `G4B.3`, `G4B.4a`, `G4B.4b`) via [`crate::stats::evaluate_stratified_from_bank_maps`]
//! with finite Option D `tail_metrics`, and enforces strict holdout & partial-bank isolation.
//!
//! Holdout governance (`DR #53`–`#56`, Phase 5):
//! - Consumed `M1`–`M4b` holdout and confirmation banks (`10_000..=10_019`, `20_300..=20_599`,
//!   `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`,
//!   and `60_100..=60_199`) are permanently and unconditionally closed (`allow_with_flag: false`),
//!   rejected even when `--holdout` is passed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::harness::bank_exec::build_runtime_projection;
use crate::harness::tasks::{M4aRegime, M4aTaskSpec};
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, CaseOutcome, GateRegime, PerTaskGateResult,
    RegimeStratumResult, StratifiedGateAudit, check_milestone_seed_range, classify_case_outcome,
    evaluate_stratified_from_bank_maps, update_max_finite, update_min_finite,
};
use crate::structural::{AXIOM_SET_VERSION, ConsolidationWorkRates};
use crate::verify_m4b::types::{
    COMMON_EVAL_WARMUP_TICKS, COMMON_EVAL_WINDOW_TICKS, CONSERVATION_TOL, ControlsOutsideSpSummary,
    EvalHorizonSensitivityRow, ExploreDistributionStats, ExploreRuntimeProjection,
    PairedEpisodeOutcome, StratumExploreSummary, TaskExploreSummary,
    build_strata_and_horizon_sensitivity, record_stats_into_tail_map, run_controls_outside_sp,
    run_sp_episodes_parallel, summarize_task_outcomes, task_stratum,
};

/// Exact `Clean` target rate for `G4B.1` (`M_clean = 8`: universal construction + exact hindsight raw parity).
pub const G4B1_CLEAN_TARGET_RATE: f64 = 1.0;
/// Stratified `Noisy` target rate for `G4B.1` (`M_noisy = 8`: hindsight `Arm A` wake-envelope parity, `DR #55`).
///
/// Universal exact construction & zero-subsidy consolidation containment (`raw_C <= max(raw_A, raw_B)`)
/// remain `100%` (`0` exceptions) across both `Clean` and `Noisy` via `extra_ok` + `check_tail_stratum`.
pub const G4B1_NOISY_TARGET_RATE: f64 = 0.98;
/// Epistemic MDL / energy-flux conservation tolerance (`G4B.1`, bits/symbol).
pub const G4B1_MAX_CONSERVATION_ERR: f64 = CONSERVATION_TOL;

/// Exact target rate for `G4B.2` (Sound replacement & controls) in both strata.
pub const G4B2_TARGET_RATE: f64 = 1.0;

/// Pre-registered `Clean` target rate for `G4B.3` (`M_clean = 1`, `DR #53`).
pub const G4B3_CLEAN_TARGET_RATE: f64 = 0.90;
/// Pre-registered `Noisy` target rate for `G4B.3` (`M_noisy = 1`, `DR #66d`).
pub const G4B3_NOISY_TARGET_RATE: f64 = 0.010;
/// Gated `Clean` `SP` task for `G4B.3` (`DR #53`).
pub const G4B3_CLEAN_GATED_TASKS: [&str; 1] = ["SP:Period6_LagRedundancy:k1:clean"];
/// Gated `Noisy` `SP` tasks for `G4B.3` (`DR #66d`, `M_noisy = 1`).
pub const G4B3_NOISY_GATED_TASKS: [&str; 1] = ["SP:Period6_LagRedundancy:k1:noisy"];
/// Mandatory specificity controls requiring `0` promotions in `G4B.3` (in addition to `fault_stress`).
pub const G4B3_SPECIFICITY_ZERO_TASKS: [&str; 2] =
    ["SP:MV_Lfsr:k2:clean", "SP:Period6_LagRedundancy:k2:clean"];

/// Exact target rate for `G4B.4a` `Clean` non-inferiority (`M_clean = 6`, `DR #53`).
pub const G4B4A_CLEAN_TARGET_RATE: f64 = 1.0;
/// Pre-registered `Noisy` target rate for `G4B.4a` incremental non-inferiority (`M_noisy = 6`, `DR #53`).
pub const G4B4A_NOISY_TARGET_RATE: f64 = 0.90;
/// IEEE-754 zero-bit boundary numerical guard (`G4B.4a` & `G4B.4b`, bits).
pub const G4B4_MDL_NUMERICAL_GUARD: f64 = 1e-9;

/// Pre-registered `Clean` target rate for `G4B.4b` active Clean H5 superiority (`M_clean = 1`, `DR #53`).
pub const G4B4B_CLEAN_TARGET_RATE: f64 = 0.90;
/// Gated `Clean` `SP` task for `G4B.4b` (`DR #53`).
pub const G4B4B_GATED_TASKS: [&str; 1] = ["SP:Period6_LagRedundancy:k1:clean"];

/// Exact single-shot M4b holdout seed offset (`60100..=60199`, `5 x 20`, Plan §4 / `DR #53`).
pub const M4B_HOLDOUT_SEED_OFFSET: u64 = 60_100;
/// Exact single-shot M4b holdout seeds per bank (`20`).
pub const M4B_HOLDOUT_SEEDS_PER_BANK: usize = 20;
/// Exact single-shot M4b holdout bank count (`5`).
pub const M4B_HOLDOUT_BANKS_COUNT: usize = 5;

/// Shared holdout isolation table for `verify-m4b`.
pub const VERIFY_M4B_HOLDOUT_BANKS: &[crate::stats::HoldoutRangeSpec] = crate::stats::HOLDOUT_BANKS;

/// Guards `verify-m4b` runs against closed `M1`–`M4b` holdouts and consumed confirmation banks.
///
/// - Without `allow_holdout`: rejects any overlap with `HOLDOUT_BANKS` (`10_000..=10_019`,
///   `20_300..=20_599`, `30_000..=60_199` closed ranges).
/// - With `allow_holdout`: unconditionally rejects all closed ranges (`allow_with_flag: false`,
///   including consumed `60_100..=60_199` and `20_500..=20_599`), and refuses non-exact `--holdout`
///   calls.
///
/// # Errors
///
/// Returns a descriptive error string on any holdout/slice violation or invalid `seeds`/`banks`.
pub fn check_verify_m4b_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
) -> Result<(), String> {
    let span_u128 = u128::from(seeds.max(1) as u64).saturating_mul(u128::from(banks.max(1) as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_milestone_seed_range("verify-m4b", seed_offset, span, allow_holdout)?;
    if allow_holdout
        && (seed_offset, seeds, banks)
            != (
                M4B_HOLDOUT_SEED_OFFSET,
                M4B_HOLDOUT_SEEDS_PER_BANK,
                M4B_HOLDOUT_BANKS_COUNT,
            )
    {
        return Err(format!(
            "refusing --holdout under verify-m4b with seed_offset={seed_offset}, seeds={seeds}, banks={banks}: --holdout is restricted to the exact single-shot M4b holdout bank (--seed-offset {M4B_HOLDOUT_SEED_OFFSET} --seeds {M4B_HOLDOUT_SEEDS_PER_BANK} --banks {M4B_HOLDOUT_BANKS_COUNT})"
        ));
    }
    if seeds == 0 || banks == 0 {
        return Err("verify-m4b requires seeds >= 1 and banks >= 1".to_owned());
    }
    Ok(())
}

/// Confirmatory gate report for one Milestone M4b gate (`G4B.1`–`G4B.4b`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M4bGateReport {
    pub gate: String,
    pub description: String,
    pub passed: bool,
    pub excluded_cases: usize,
    pub passed_cases: usize,
    pub failed_cases: usize,
    pub total_cases: usize,
    pub empirical_rate: f64,
    pub cliff_counters: CliffCountersSummary,
    pub failures: Vec<String>,
    pub stratified: StratifiedGateAudit,
}

/// Full `G4B.3` publication row covering all 12 non-fault `SP` + 4 `fault_stress` tasks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4b3TaskPublicationRow {
    pub task_id: String,
    pub stratum: String,
    pub width_bits: u8,
    pub regime: String,
    pub is_fault_stress: bool,
    pub gated_in_clean: bool,
    pub gated_in_noisy: bool,
    pub specificity_zero_required: bool,
    pub seeds_total: usize,
    pub onset_episodes: usize,
    pub no_onset_episodes: usize,
    pub proposed_episodes: usize,
    pub proved_episodes: usize,
    pub installed_episodes: usize,
    pub wake_used_episodes: usize,
    pub qualifying_h7_pass_episodes: usize,
    pub unconditional_h7_pass_rate: f64,
    /// Conditional discovery rate among onset-accessible episodes; omitted when `onset_episodes == 0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onset_conditional_h7_pass_rate: Option<f64>,
    pub unconditional_net_bits_stats: ExploreDistributionStats,
    /// Conditional promoted savings; omitted when `installed_episodes == 0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditional_promoted_b_stats: Option<ExploreDistributionStats>,
}

/// `G4B.4a` isolation audit row for each of the 4 `ChannelFault` (`fault_stress`) tasks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaultStressIsolationRow {
    pub task_id: String,
    pub regime: String,
    pub seeds_total: usize,
    pub common_stream_digest_all_identical: bool,
    pub max_abs_delta_bc_bits: f64,
    pub delta_ac_total_bits: ExploreDistributionStats,
    pub delta_bc_total_bits: ExploreDistributionStats,
    pub promotions_committed: u64,
    pub passed: bool,
}

/// Per-task cell inside the explicit Clean H5 (`G4B.4b`) scope disposition (`DR #53`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CleanH5ScopeBoundaryCell {
    pub task_id: String,
    pub seeds_total: usize,
    pub already_correct_a_episodes: usize,
    pub strict_positive_episodes: usize,
    pub delta_ac_total_bits: ExploreDistributionStats,
    pub max_target_kt_regret_ca_bits: f64,
    pub consolidation_budget_exhausted_episodes: usize,
    pub horizon_128_mean_delta_ac: f64,
    pub horizon_256_mean_delta_ac: f64,
    pub horizon_512_mean_delta_ac: f64,
    pub scope_classification: String,
}

/// Explicit Clean H5 scope boundary (`SP:Period6_LagRedundancy:k1:clean` vs 5/6 `0.00b` Option 1 ties).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CleanH5ScopeBoundary {
    pub active_task_id: String,
    pub active_clean_h5_cells: usize,
    pub zero_delta_tie_cells: usize,
    pub horizon_invariance_verified: bool,
    pub summary_note: String,
    pub cells: Vec<CleanH5ScopeBoundaryCell>,
}

/// Complete Milestone M4b confirmatory verification report emitted by `arkhe verify-m4b`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M4bVerificationReport {
    pub schema_version: u32,
    pub provenance: BuildProvenance,
    pub axiom_set_version: String,
    pub work_rates: ConsolidationWorkRates,
    pub common_eval_warmup_ticks: u64,
    pub common_eval_window_ticks: u64,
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
    pub cliff_counters: CliffCountersSummary,
    pub gates: Vec<M4bGateReport>,
    pub g4b3_all_task_publication: Vec<G4b3TaskPublicationRow>,
    pub g4b4a_fault_stress_isolation: Vec<FaultStressIsolationRow>,
    pub g4b4b_clean_h5_scope_boundary: CleanH5ScopeBoundary,
    pub strata: Vec<StratumExploreSummary>,
    pub tasks: Vec<TaskExploreSummary>,
    pub eval_horizon_sensitivity: Vec<EvalHorizonSensitivityRow>,
    pub controls: ControlsOutsideSpSummary,
}

fn gate_regime(regime: M4aRegime) -> GateRegime {
    match regime {
        M4aRegime::Clean => GateRegime::Clean,
        M4aRegime::Noisy => GateRegime::Noisy,
    }
}

fn max_cliff_two(a: &CliffCountersSummary, b: &CliffCountersSummary) -> CliffCountersSummary {
    CliffCountersSummary {
        reserve_clipped_count: a.reserve_clipped_count.max(b.reserve_clipped_count),
        reserve_clipped_bits: a.reserve_clipped_bits.max(b.reserve_clipped_bits),
        reserve_mismatch_floored: a.reserve_mismatch_floored.max(b.reserve_mismatch_floored),
        sprout_blocked_max_nodes: a.sprout_blocked_max_nodes.max(b.sprout_blocked_max_nodes),
        candidate_undecidable: a.candidate_undecidable.max(b.candidate_undecidable),
        candidate_list_truncated: a.candidate_list_truncated.max(b.candidate_list_truncated),
        lag_horizon_bound: a.lag_horizon_bound.max(b.lag_horizon_bound),
        ring_period_bound: a.ring_period_bound.max(b.ring_period_bound),
        lag_deepening_steps: a.lag_deepening_steps.max(b.lag_deepening_steps),
        sprout_budget_exhausted: a.sprout_budget_exhausted.max(b.sprout_budget_exhausted),
        replay_budget_exhausted: a.replay_budget_exhausted.max(b.replay_budget_exhausted),
        eval_cap_exhausted: a.eval_cap_exhausted.max(b.eval_cap_exhausted),
        episode_envelope_exhausted: a
            .episode_envelope_exhausted
            .max(b.episode_envelope_exhausted),
        surgery_cap_exhausted: a.surgery_cap_exhausted.max(b.surgery_cap_exhausted),
    }
}

fn max_cliff_triplet(ep: &PairedEpisodeOutcome) -> CliffCountersSummary {
    let bc = max_cliff_two(&ep.b.cliff, &ep.c.cliff);
    max_cliff_two(&ep.a.cliff, &bc)
}

fn truncate_failures(failures: &mut Vec<String>) {
    failures.sort();
    if failures.len() > 64 {
        let extra = failures.len() - 64;
        failures.truncate(64);
        failures.push(format!("... ({extra} additional failures truncated)"));
    }
}

fn tail_val(t: &PerTaskGateResult, key: &str) -> Option<f64> {
    t.tail_metrics.get(key).copied().filter(|v| v.is_finite())
}

fn check_tail_stratum<F>(
    stratum: Option<&RegimeStratumResult>,
    label: &str,
    failures: &mut Vec<String>,
    predicate: F,
) -> bool
where
    F: Fn(&PerTaskGateResult) -> bool,
{
    let Some(st) = stratum else {
        failures.push(format!("{label}: missing required stratum"));
        return false;
    };
    let mut ok = true;
    for t in &st.tasks {
        let blocked_ok = tail_val(t, "sprout_blocked_max_nodes").is_some_and(|v| v == 0.0);
        let all_finite =
            !t.tail_metrics.is_empty() && t.tail_metrics.values().all(|v| v.is_finite());
        if !(blocked_ok && all_finite && predicate(t)) {
            ok = false;
            failures.push(format!(
                "{} ({label}): tail bound failed ({:?})",
                t.task_label, t.tail_metrics
            ));
        }
    }
    ok
}

struct BankGateCollector {
    bank_counts: Vec<BankTaskCountMap>,
    bank_tails: Vec<BankTailMetricMap>,
    clean_conj_banks: Vec<BankSample>,
    passed_cases: usize,
    failed_cases: usize,
    excluded_cases: usize,
    cliff_total: CliffCountersSummary,
    failures: Vec<String>,
    /// Gate id used to label binding-trace records (`R-G4`).
    gate: String,
}

impl BankGateCollector {
    fn new(banks: usize, gate: String) -> Self {
        Self {
            gate,
            bank_counts: vec![BankTaskCountMap::new(); banks],
            bank_tails: vec![BankTailMetricMap::new(); banks],
            clean_conj_banks: Vec::with_capacity(banks),
            passed_cases: 0,
            failed_cases: 0,
            excluded_cases: 0,
            cliff_total: CliffCountersSummary::default(),
            failures: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_case(
        &mut self,
        bank: usize,
        task: &M4aTaskSpec,
        seed: u64,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        fail_detail: &str,
        seed_clean_ok: &mut bool,
    ) -> &mut BTreeMap<String, f64> {
        self.cliff_total.accumulate(cliff);
        let outcome = classify_case_outcome(functional_pass, cliff);
        crate::harness::study::emit_case(&crate::harness::study::CaseTrace {
            suite: "verify-m4b",
            gate: &self.gate,
            task: &task.id,
            regime: Some(gate_regime(task.regime)),
            seed: Some(seed),
            arm: Some("max(wake,arms)"),
            solved: functional_pass,
            outcome,
            cliff,
            consolidation_budget_exhausted: None,
            arms: &[],
        });
        let entry = self.bank_counts[bank]
            .entry((task.id.clone(), gate_regime(task.regime)))
            .or_insert((0, 0));
        entry.1 += 1;
        match outcome {
            CaseOutcome::Passed => {
                self.passed_cases += 1;
                entry.0 += 1;
            }
            CaseOutcome::Failed => {
                self.failed_cases += 1;
                if task.regime == M4aRegime::Clean {
                    *seed_clean_ok = false;
                }
                self.failures
                    .push(format!("{}:seed={seed}: {fail_detail}", task.id));
            }
            CaseOutcome::Excluded => {
                self.excluded_cases += 1;
                if task.regime == M4aRegime::Clean {
                    *seed_clean_ok = false;
                }
                self.failures.push(format!(
                    "{}:seed={seed}: excluded (sprout_blocked_max_nodes={})",
                    task.id, cliff.sprout_blocked_max_nodes
                ));
            }
        }
        let tmap = self.bank_tails[bank].entry(task.id.clone()).or_default();
        update_max_finite(
            tmap,
            "sprout_blocked_max_nodes",
            cliff.sprout_blocked_max_nodes as f64,
        );
        update_max_finite(
            tmap,
            "sprout_budget_exhausted",
            cliff.sprout_budget_exhausted as f64,
        );
        for (name, value) in [
            ("replay_budget_exhausted", cliff.replay_budget_exhausted),
            ("eval_cap_exhausted", cliff.eval_cap_exhausted),
            (
                "episode_envelope_exhausted",
                cliff.episode_envelope_exhausted,
            ),
            ("surgery_cap_exhausted", cliff.surgery_cap_exhausted),
        ] {
            update_max_finite(tmap, name, value as f64);
        }
        tmap
    }

    fn finish_clean_bank(&mut self, succ: usize, trials: usize) {
        self.clean_conj_banks.push(BankSample::new(succ, trials));
    }

    const fn total_cases(&self) -> usize {
        self.passed_cases + self.failed_cases + self.excluded_cases
    }

    fn empirical_rate(&self) -> f64 {
        let total = self.total_cases();
        if total == 0 {
            0.0
        } else {
            (self.passed_cases as f64) / (total as f64)
        }
    }

    fn evaluate_stratified(
        &self,
        pooled_overrides: Option<&BankTailMetricMap>,
        clean_target_rate: f64,
        noisy_target_rate: f64,
        enforce_pooled_cp: bool,
    ) -> StratifiedGateAudit {
        let count_refs: Vec<&BankTaskCountMap> = self.bank_counts.iter().collect();
        let tail_refs: Vec<&BankTailMetricMap> = self.bank_tails.iter().collect();
        let conj_opt =
            (!self.clean_conj_banks.is_empty()).then_some(self.clean_conj_banks.as_slice());
        evaluate_stratified_from_bank_maps(
            &count_refs,
            &tail_refs,
            pooled_overrides,
            conj_opt,
            clean_target_rate,
            noisy_target_rate,
            enforce_pooled_cp,
        )
    }

    fn into_report(
        mut self,
        gate: &str,
        description: &str,
        stratified: StratifiedGateAudit,
        exact_cases_required: bool,
        tail_ok: bool,
        extra_ok: bool,
    ) -> M4bGateReport {
        truncate_failures(&mut self.failures);
        let total_cases = self.total_cases();
        let empirical_rate = self.empirical_rate();
        let exact_ok = !exact_cases_required || self.passed_cases == total_cases;
        let passed = total_cases > 0
            && self.excluded_cases == 0
            && exact_ok
            && stratified.passed
            && tail_ok
            && extra_ok;
        M4bGateReport {
            gate: gate.to_owned(),
            description: description.to_owned(),
            passed,
            excluded_cases: self.excluded_cases,
            passed_cases: self.passed_cases,
            failed_cases: self.failed_cases,
            total_cases,
            empirical_rate,
            cliff_counters: self.cliff_total,
            failures: self.failures,
            stratified,
        }
    }
}

#[path = "gates.rs"]
mod gates;

use gates::{
    EvalSlice, evaluate_g4b1, evaluate_g4b2, evaluate_g4b3, evaluate_g4b4a, evaluate_g4b4b,
};

#[derive(Clone, Copy)]
struct VerifyRunMeta {
    seed_offset: u64,
    seeds_per_bank: usize,
    banks: usize,
    threads_used: usize,
    wall_clock_seconds: f64,
}

fn evaluate_all_gates_from_outcomes(
    tasks: &[M4aTaskSpec],
    outcomes_by_task: &[Vec<PairedEpisodeOutcome>],
    controls: ControlsOutsideSpSummary,
    meta: VerifyRunMeta,
) -> M4bVerificationReport {
    let VerifyRunMeta {
        seed_offset,
        seeds_per_bank,
        banks,
        threads_used,
        wall_clock_seconds,
    } = meta;
    let total_seeds = banks * seeds_per_bank;
    // Matches `verify-m2a`/`verify-m2b`/`verify-m3` & `check_retained_baselines.py`:
    // multi-bank confirmatory/dev runs (`banks > 1`) enforce strict pooled 99% Clopper-Pearson;
    // single-bank fast/smoke runs (`banks == 1`) evaluate pooled empirical rate >= target + FWER + Clean conjunction.
    let enforce_pooled_cp = banks > 1;
    let runtime_projection = build_runtime_projection(total_seeds, wall_clock_seconds);

    let task_rows: Vec<TaskExploreSummary> = tasks
        .iter()
        .zip(outcomes_by_task.iter())
        .map(|(task, outcomes)| summarize_task_outcomes(task, outcomes))
        .collect();
    let (strata, eval_horizon_sensitivity) =
        build_strata_and_horizon_sensitivity(&task_rows, outcomes_by_task);

    let ctx = EvalSlice {
        tasks,
        outcomes_by_task,
        task_rows: &task_rows,
        controls: &controls,
        banks,
        seeds_per_bank,
        seed_offset,
        enforce_pooled_cp,
    };

    let g1 = evaluate_g4b1(ctx);
    let g2 = evaluate_g4b2(ctx);
    let (g3, g4b3_all_task_publication) = evaluate_g4b3(ctx);
    let (g4a, g4b4a_fault_stress_isolation) = evaluate_g4b4a(ctx);
    let (g4b, g4b4b_clean_h5_scope_boundary) = evaluate_g4b4b(ctx);

    let mut total_cliff = CliffCountersSummary::default();
    let mut total_excluded = 0usize;
    for task_eps in outcomes_by_task {
        for ep in task_eps {
            let cliff = max_cliff_triplet(ep);
            total_cliff.accumulate(&cliff);
            if cliff.guardrail_bound() {
                total_excluded += 1;
            }
        }
    }

    let gates = vec![g1, g2, g3, g4a, g4b];
    let gate_excluded: usize = gates.iter().map(|g| g.excluded_cases).sum();
    let excluded_cases = total_excluded.max(gate_excluded);
    let overall_passed = gates.iter().all(|g| g.passed)
        && excluded_cases == 0
        && total_cliff.sprout_blocked_max_nodes == 0
        && controls.all_passed;

    M4bVerificationReport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        axiom_set_version: AXIOM_SET_VERSION.to_owned(),
        work_rates: ConsolidationWorkRates::canonical_v1(),
        common_eval_warmup_ticks: COMMON_EVAL_WARMUP_TICKS,
        common_eval_window_ticks: COMMON_EVAL_WINDOW_TICKS,
        seed_offset,
        seeds_per_bank,
        banks,
        total_seeds,
        enforce_pooled_cp,
        threads_used,
        wall_clock_seconds,
        runtime_projection,
        all_passed: overall_passed,
        overall_passed,
        excluded_cases,
        cliff_counters: total_cliff,
        gates,
        g4b3_all_task_publication,
        g4b4a_fault_stress_isolation,
        g4b4b_clean_h5_scope_boundary,
        strata,
        tasks: task_rows,
        eval_horizon_sensitivity,
        controls,
    }
}

/// Runs Milestone M4b confirmatory verification (`G4B.1`–`G4B.4b`) across `banks` consecutive
/// seed banks of `seeds` seeds each starting at `seed_offset`.
///
/// # Errors
///
/// Returns an error if `banks == 0`, `seeds == 0`, `banks * seeds` overflows, or the seed range
/// violates M1–M4a closed holdout isolation or M4b single-shot `--holdout` governance.
pub fn run_verify_m4b(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
) -> Result<M4bVerificationReport, String> {
    check_verify_m4b_seed_range(seed_offset, seeds, banks, allow_holdout)?;
    let total_seeds = banks
        .checked_mul(seeds)
        .ok_or_else(|| "total seeds (banks * seeds) overflowed".to_owned())?;

    let (tasks, outcomes_by_task, threads_used, wall_clock_seconds) =
        run_sp_episodes_parallel(seed_offset, total_seeds, threads);
    let controls = run_controls_outside_sp(seed_offset);

    Ok(evaluate_all_gates_from_outcomes(
        &tasks,
        &outcomes_by_task,
        controls,
        VerifyRunMeta {
            seed_offset,
            seeds_per_bank: seeds,
            banks,
            threads_used,
            wall_clock_seconds,
        },
    ))
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
