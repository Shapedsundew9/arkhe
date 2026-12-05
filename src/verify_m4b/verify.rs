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
use crate::verify_m4b::explore::{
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
/// Pre-registered `Noisy` target rate for `G4B.3` (`M_noisy = 2`, `DR #53`).
pub const G4B3_NOISY_TARGET_RATE: f64 = 0.010;
/// Gated `Clean` `SP` task for `G4B.3` (`DR #53`).
pub const G4B3_CLEAN_GATED_TASKS: [&str; 1] = ["SP:Period6_LagRedundancy:k1:clean"];
/// Gated `Noisy` `SP` tasks for `G4B.3` (`DR #53`).
pub const G4B3_NOISY_GATED_TASKS: [&str; 2] = [
    "SP:MV_Periodic:k2:noisy",
    "SP:Period6_LagRedundancy:k1:noisy",
];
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

#[derive(Clone, Copy)]
struct EvalSlice<'a> {
    tasks: &'a [M4aTaskSpec],
    outcomes_by_task: &'a [Vec<PairedEpisodeOutcome>],
    task_rows: &'a [TaskExploreSummary],
    controls: &'a ControlsOutsideSpSummary,
    banks: usize,
    seeds_per_bank: usize,
    seed_offset: u64,
    enforce_pooled_cp: bool,
}

fn evaluate_g4b1(ctx: EvalSlice<'_>) -> M4bGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4B.1".to_owned());
    let mut universal_construction_ok = true;
    let mut raw_overrun_counts = vec![0usize; ctx.tasks.len()];
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let max_cons =
                    ep.a.conservation_err
                        .max(ep.b.conservation_err)
                        .max(ep.c.conservation_err);
                let max_ab_raw = ep.a.raw_total_node_evals.max(ep.b.raw_total_node_evals);
                let consolidation_excess_over_max_ab =
                    ep.c.raw_total_node_evals.saturating_sub(max_ab_raw);
                let consolidation_contained = ep.c.raw_total_node_evals <= max_ab_raw;
                let b_raw_le_a = ep.b.raw_total_node_evals <= ep.a.raw_total_node_evals;
                let c_raw_le_a = ep.c.raw_total_node_evals <= ep.a.raw_total_node_evals;
                let construction_ok = ep.max_tick_diff == 0
                    && consolidation_contained
                    && ep.raw_ratio_b.is_finite()
                    && ep.raw_ratio_c.is_finite()
                    && ep.i2_ok
                    && ep.b.i6_ok
                    && ep.c.i6_ok
                    && ep.b.i7_ok
                    && ep.c.i7_ok
                    && max_cons.is_finite()
                    && max_cons <= G4B1_MAX_CONSERVATION_ERR
                    && cliff.reserve_mismatch_floored == 0
                    && !ep.a.guardrail_bound
                    && !ep.b.guardrail_bound
                    && !ep.c.guardrail_bound;
                if !construction_ok {
                    universal_construction_ok = false;
                }
                let wake_envelope_parity_ok = b_raw_le_a
                    && c_raw_le_a
                    && ep.raw_eval_diff_c <= 0
                    && ep.raw_ratio_b <= 1.0
                    && ep.raw_ratio_c <= 1.0;
                if !wake_envelope_parity_ok {
                    raw_overrun_counts[t_idx] += 1;
                }
                let functional_pass = construction_ok && wake_envelope_parity_ok;
                let detail = format!(
                    "dt={}, raw_b={:.6}, raw_c={:.6}, diff_c={}, consol_excess={}, i2={}, i6={}/{}, i7={}/{}, i4={:.3e}, floored={}",
                    ep.max_tick_diff,
                    ep.raw_ratio_b,
                    ep.raw_ratio_c,
                    ep.raw_eval_diff_c,
                    consolidation_excess_over_max_ab,
                    ep.i2_ok,
                    ep.b.i6_ok,
                    ep.c.i6_ok,
                    ep.b.i7_ok,
                    ep.c.i7_ok,
                    max_cons,
                    cliff.reserve_mismatch_floored,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4b1_max_tick_diff", ep.max_tick_diff as f64);
                update_max_finite(
                    tmap,
                    "g4b1_consolidation_excess_over_max_ab_max",
                    consolidation_excess_over_max_ab as f64,
                );
                update_min_finite(tmap, "min_g4b1_raw_ratio_b", ep.raw_ratio_b);
                update_max_finite(tmap, "g4b1_raw_ratio_b_max", ep.raw_ratio_b);
                update_min_finite(tmap, "min_g4b1_raw_ratio_c", ep.raw_ratio_c);
                update_max_finite(tmap, "g4b1_raw_ratio_c_max", ep.raw_ratio_c);
                update_max_finite(tmap, "g4b1_hist_ratio_b_max", ep.hist_ratio_b);
                update_max_finite(tmap, "g4b1_hist_ratio_c_max", ep.hist_ratio_c);
                update_max_finite(tmap, "g4b1_raw_eval_diff_c_max", ep.raw_eval_diff_c as f64);
                update_max_finite(tmap, "g4b1_max_conservation_err", max_cons);
                update_max_finite(
                    tmap,
                    "g4b1_max_reserve_mismatch_floored",
                    cliff.reserve_mismatch_floored as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i2_violations",
                    f64::from(u8::from(!ep.i2_ok)),
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i6_violations",
                    f64::from(u8::from(!ep.b.i6_ok || !ep.c.i6_ok)),
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i7_violations",
                    f64::from(u8::from(!ep.b.i7_ok || !ep.c.i7_ok)),
                );
                update_max_finite(tmap, "g4b1_max_facts_forgone_c", ep.c.facts_forgone as f64);
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, row) in ctx.task_rows.iter().enumerate() {
        let g1 = &row.g4b1;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert("g4b1_raw_ratio_c_p95".to_owned(), g1.raw_ratio_c.p95);
        map.insert(
            "g4b1_raw_overrun_episodes".to_owned(),
            raw_overrun_counts[t_idx] as f64,
        );
        map.insert(
            "wake_total_node_evals_mean".to_owned(),
            g1.wake_total_node_evals_mean,
        );
        map.insert(
            "arm_c_raw_total_node_evals_mean".to_owned(),
            g1.arm_c_raw_total_node_evals_mean,
        );
        map.insert(
            "arm_c_live_step_evals_mean".to_owned(),
            g1.arm_c_live_step_evals_mean,
        );
        map.insert(
            "arm_c_replay_evals_mean".to_owned(),
            g1.arm_c_replay_evals_mean,
        );
        map.insert(
            "arm_c_sensitivity_evals_mean".to_owned(),
            g1.arm_c_sensitivity_evals_mean,
        );
        map.insert(
            "arm_c_consolidation_evals_mean".to_owned(),
            g1.arm_c_consolidation_evals_mean,
        );
        map.insert(
            "arm_c_consolidation_evals_p95".to_owned(),
            g1.arm_c_consolidation_evals_p95,
        );
        map.insert(
            "arm_c_consolidation_evals_max".to_owned(),
            g1.arm_c_consolidation_evals_max as f64,
        );
        map.insert(
            "consolidation_budget_exhausted_episodes".to_owned(),
            g1.consolidation_budget_exhausted_episodes as f64,
        );
        map.insert(
            "g4b1_p95_facts_forgone_b".to_owned(),
            g1.p95_facts_forgone_b,
        );
        map.insert(
            "g4b1_p95_facts_forgone_c".to_owned(),
            g1.p95_facts_forgone_c,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B1_CLEAN_TARGET_RATE,
        G4B1_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let universal_tail_ok = |t: &PerTaskGateResult| {
        tail_val(t, "g4b1_max_tick_diff").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_consolidation_excess_over_max_ab_max").is_some_and(|v| v <= 0.0)
            && tail_val(t, "g4b1_max_conservation_err")
                .is_some_and(|v| v <= G4B1_MAX_CONSERVATION_ERR)
            && tail_val(t, "g4b1_max_reserve_mismatch_floored").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i2_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i6_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i7_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_p95_facts_forgone_c").is_some()
            && tail_val(t, "wake_total_node_evals_mean").is_some()
            && tail_val(t, "arm_c_raw_total_node_evals_mean").is_some()
            && tail_val(t, "g4b1_raw_ratio_b_max").is_some()
            && tail_val(t, "g4b1_raw_ratio_c_max").is_some()
            && tail_val(t, "g4b1_raw_eval_diff_c_max").is_some()
            && tail_val(t, "g4b1_raw_overrun_episodes").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.1:Clean",
        &mut col.failures,
        |t| {
            universal_tail_ok(t)
                && tail_val(t, "g4b1_raw_ratio_b_max").is_some_and(|v| v <= 1.0)
                && tail_val(t, "g4b1_raw_ratio_c_max").is_some_and(|v| v <= 1.0)
                && tail_val(t, "g4b1_raw_eval_diff_c_max").is_some_and(|v| v <= 0.0)
                && tail_val(t, "g4b1_raw_overrun_episodes").is_some_and(|v| v == 0.0)
        },
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.1:Noisy",
        &mut col.failures,
        |t| universal_tail_ok(t) && tail_val(t, "g4b1_raw_ratio_c_p95").is_some_and(|v| v <= 1.0),
    );
    let ct_ok = ctx.controls.ct_paired_controls.len() == 3
        && ctx.controls.ct_paired_controls.iter().all(|c| c.passed);
    if !ct_ok {
        col.failures
            .push("G4B.1: paired CT1..CT3 external controls failed".to_owned());
    }
    if !universal_construction_ok {
        col.failures.push(
            "G4B.1: universal exact construction or zero-subsidy consolidation containment invariant failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4B.1",
        "DR #55 Causal Online G4B.1: Universal Construction & Zero-Subsidy Consolidation Containment (1.0), Clean Exact Wake Parity (1.0), & Noisy Hindsight Wake Parity (>=0.98) (M=8 Clean, M=8 Noisy + 3/3 CT)",
        stratified,
        false,
        clean_ok && noisy_ok,
        ct_ok && universal_construction_ok,
    )
}

fn evaluate_g4b2(ctx: EvalSlice<'_>) -> M4bGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4B.2".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let atomic_mis = ep.c.common_horizons[1]
                    .atomic_vs_expanded_mismatches
                    .max(ep.c.common_horizons[2].atomic_vs_expanded_mismatches);
                let all_archives_checked =
                    ep.c.archive_count == ep.c.consolidation.promotions_committed as usize;
                let functional_pass = all_archives_checked
                    && ep.c.archive_recheck_failed == 0
                    && ep.c.archive_max_replay_mismatches == 0
                    && atomic_mis == 0
                    && ep.c.sleep_lost_locks == 0
                    && ep.c.duplicated_support_violations == 0
                    && ep.c.state_map_violations == 0;
                let detail = format!(
                    "arch={}/{}, cert_fail={}, arch_replay_mis={}, atom_mis={}, sleep_lost_c={}, dup_sup={}, state_map={}",
                    ep.c.archive_count,
                    ep.c.consolidation.promotions_committed,
                    ep.c.archive_recheck_failed,
                    ep.c.archive_max_replay_mismatches,
                    atomic_mis,
                    ep.c.sleep_lost_locks,
                    ep.c.duplicated_support_violations,
                    ep.c.state_map_violations,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_cert_failures",
                    ep.c.archive_recheck_failed as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_archive_replay_mismatches",
                    ep.c.archive_max_replay_mismatches as f64,
                );
                update_max_finite(tmap, "g4b2_max_atomic_mismatches", atomic_mis as f64);
                update_max_finite(
                    tmap,
                    "g4b2_max_sleep_locks_lost_c",
                    ep.c.sleep_lost_locks as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_duplicated_support_violations",
                    ep.c.duplicated_support_violations as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_state_map_violations",
                    ep.c.state_map_violations as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for row in ctx.task_rows {
        let g2 = &row.g4b2;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert(
            "g4b2_installed_macro_episodes".to_owned(),
            g2.installed_macro_episodes as f64,
        );
        map.insert(
            "g4b2_installed_macros_total".to_owned(),
            g2.installed_macros_total as f64,
        );
        map.insert(
            "g4b2_total_cert_failures".to_owned(),
            g2.total_certificate_failures as f64,
        );
        map.insert(
            "g4b2_lost_locks_sleep_b".to_owned(),
            g2.lost_locks_sleep_b as f64,
        );
        map.insert(
            "g4b2_lost_locks_sleep_c".to_owned(),
            g2.lost_locks_sleep_c as f64,
        );
        map.insert(
            "g4b2_rejected_proof_count".to_owned(),
            g2.rejected_proof_count as f64,
        );
        map.insert(
            "g4b2_unknown_proof_count".to_owned(),
            g2.unknown_proof_count as f64,
        );
        map.insert(
            "g4b2_rejected_gate1_loopback".to_owned(),
            g2.rejected_gate1_loopback as f64,
        );
        map.insert(
            "g4b2_rejected_gate2_fact_stats".to_owned(),
            g2.rejected_gate2_fact_stats as f64,
        );
        map.insert(
            "g4b2_rejected_gate3_nonpositive_b".to_owned(),
            g2.rejected_gate3_nonpositive_b as f64,
        );
        map.insert(
            "g4b2_rejected_gate3_data_invariant".to_owned(),
            g2.rejected_gate3_data_invariant as f64,
        );
        map.insert(
            "g4b2_rejected_gate4_causal_or_shared_state".to_owned(),
            g2.rejected_gate4_causal_or_shared_state as f64,
        );
        map.insert(
            "g4b2_rejected_unmappable_state".to_owned(),
            g2.rejected_unmappable_state as f64,
        );
        map.insert(
            "g4b2_excluded_class_a_repeats".to_owned(),
            g2.excluded_class_a_repeats as f64,
        );
        map.insert(
            "g4b2_excluded_trivial_identities".to_owned(),
            g2.excluded_trivial_identities as f64,
        );
        map.insert(
            "g4b2_excluded_one_step_rewrites".to_owned(),
            g2.excluded_one_step_rewrites as f64,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B2_TARGET_RATE,
        G4B2_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4b2_max_cert_failures").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_archive_replay_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_atomic_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_sleep_locks_lost_c").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_duplicated_support_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_state_map_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_rejected_proof_count").is_some()
            && tail_val(t, "g4b2_unknown_proof_count").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.2:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.2:Noisy",
        &mut col.failures,
        tail_pred,
    );
    let ext_ok = ctx.controls.all_passed
        && ctx.controls.phase1_controls.all_passed
        && ctx.controls.phase1_controls.verdicts.len() == 10
        && ctx.controls.adversarial_rejections.len() == 6
        && ctx
            .controls
            .adversarial_rejections
            .iter()
            .all(|r| r.rejected && r.zero_learner_mutation)
        && ctx.controls.ct_paired_controls.len() == 3
        && ctx.controls.ct_paired_controls.iter().all(|c| c.passed);
    if !ext_ok {
        col.failures.push(
            "G4B.2: external controls (10/10 Phase 1, comb_distrib_k2, 6/6 adv_a..f, 3/3 CT) failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4B.2",
        "Sound Replacement, Archive Replay Parity & Zero-Mutation Adversarial Rejections (M=8 Clean, M=8 Noisy + Controls)",
        stratified,
        true,
        clean_ok && noisy_ok,
        ext_ok,
    )
}

fn evaluate_g4b3(ctx: EvalSlice<'_>) -> (M4bGateReport, Vec<G4b3TaskPublicationRow>) {
    let gated_indices: Vec<usize> = ctx
        .tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            (G4B3_CLEAN_GATED_TASKS.contains(&t.id.as_str())
                || G4B3_NOISY_GATED_TASKS.contains(&t.id.as_str()))
            .then_some(i)
        })
        .collect();

    let mut col = BankGateCollector::new(ctx.banks, "G4B.3".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &gated_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let functional_pass = ep.c.qualifying_h7_discovery
                    && ep.c.total_wake_macro_calls >= 1
                    && ep.c.archive_count == ep.c.consolidation.promotions_committed as usize;
                let detail = format!(
                    "qual_h7={}, promo={}, wake_calls={}, min_b={:?}, arch_fail={}",
                    ep.c.qualifying_h7_discovery,
                    ep.c.consolidation.promotions_committed,
                    ep.c.total_wake_macro_calls,
                    ep.c.min_promoted_b_bits,
                    ep.c.archive_recheck_failed,
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut publication = Vec::with_capacity(ctx.tasks.len());
    let mut mv_periodic_k2_noisy_successes = 0usize;
    let mut specificity_zero_ok = true;

    for (t_idx, row) in ctx.task_rows.iter().enumerate() {
        let task = &ctx.tasks[t_idx];
        let g3 = &row.g4b3;
        let g2 = &row.g4b2;
        let gated_in_clean = G4B3_CLEAN_GATED_TASKS.contains(&task.id.as_str());
        let gated_in_noisy = G4B3_NOISY_GATED_TASKS.contains(&task.id.as_str());
        let specificity_zero_required =
            G4B3_SPECIFICITY_ZERO_TASKS.contains(&task.id.as_str()) || row.is_fault_stress;

        if task.id == "SP:MV_Periodic:k2:noisy" {
            mv_periodic_k2_noisy_successes = g3.qualifying_h7_pass_episodes;
        }
        if specificity_zero_required
            && (g2.installed_macros_total > 0 || g3.qualifying_h7_pass_episodes > 0)
        {
            specificity_zero_ok = false;
            col.failures.push(format!(
                "G4B.3 specificity violation on {}: installed_macros={}, qual_h7={}",
                task.id, g2.installed_macros_total, g3.qualifying_h7_pass_episodes
            ));
        }

        let onset_conditional_h7_pass_rate = (g3.onset_episodes > 0)
            .then_some((g3.qualifying_h7_pass_episodes as f64) / (g3.onset_episodes as f64));
        publication.push(G4b3TaskPublicationRow {
            task_id: task.id.clone(),
            stratum: row.stratum.clone(),
            width_bits: row.width_bits,
            regime: row.regime.clone(),
            is_fault_stress: row.is_fault_stress,
            gated_in_clean,
            gated_in_noisy,
            specificity_zero_required,
            seeds_total: g3.seeds_total,
            onset_episodes: g3.onset_episodes,
            no_onset_episodes: g3.no_onset_episodes,
            proposed_episodes: g3.proposed_episodes,
            proved_episodes: g3.proved_episodes,
            installed_episodes: g3.installed_episodes,
            wake_used_episodes: g3.wake_used_episodes,
            qualifying_h7_pass_episodes: g3.qualifying_h7_pass_episodes,
            unconditional_h7_pass_rate: g3.unconditional_h7_pass_rate,
            onset_conditional_h7_pass_rate,
            unconditional_net_bits_stats: g3.unconditional_net_bits_stats.clone(),
            conditional_promoted_b_stats: g3.conditional_promoted_b_stats.clone(),
        });

        if gated_in_clean || gated_in_noisy {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4b3_eligible_onset_episodes".to_owned(),
                g3.onset_episodes as f64,
            );
            map.insert(
                "g4b3_proposed_episodes".to_owned(),
                g3.proposed_episodes as f64,
            );
            map.insert("g4b3_proved_episodes".to_owned(), g3.proved_episodes as f64);
            map.insert(
                "g4b3_installed_episodes".to_owned(),
                g3.installed_episodes as f64,
            );
            map.insert(
                "g4b3_wake_used_episodes".to_owned(),
                g3.wake_used_episodes as f64,
            );
            map.insert(
                "g4b3_qualifying_h7_pass_episodes".to_owned(),
                g3.qualifying_h7_pass_episodes as f64,
            );
            map.insert(
                "g4b3_unconditional_h7_pass_rate".to_owned(),
                g3.unconditional_h7_pass_rate,
            );
            if let Some(cond_rate) = onset_conditional_h7_pass_rate {
                map.insert("g4b3_onset_conditional_h7_pass_rate".to_owned(), cond_rate);
            }
            map.insert(
                "g4b3_peak_egraph_nodes".to_owned(),
                g3.peak_egraph_nodes as f64,
            );
            map.insert(
                "g4b3_peak_egraph_classes".to_owned(),
                g3.peak_egraph_classes as f64,
            );
            map.insert("g4b3_p95_proof_work".to_owned(), g3.p95_proof_work_evals);
            record_stats_into_tail_map(
                map,
                "g4b3_uncond_net_bits",
                &g3.unconditional_net_bits_stats,
            );
            if let Some(ref cond_b) = g3.conditional_promoted_b_stats {
                map.insert("min_g4b3_promoted_b_bits".to_owned(), cond_b.min);
                map.insert("g4b3_promoted_b_bits_median".to_owned(), cond_b.median);
                map.insert("g4b3_promoted_b_bits_max".to_owned(), cond_b.max);
            }
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B3_CLEAN_TARGET_RATE,
        G4B3_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        let installed = tail_val(t, "g4b3_installed_episodes").unwrap_or(0.0);
        let cond_ok = if installed > 0.0 {
            tail_val(t, "min_g4b3_promoted_b_bits").is_some_and(|v| v > 0.0)
        } else {
            true
        };
        tail_val(t, "g4b3_eligible_onset_episodes").is_some()
            && tail_val(t, "g4b3_proposed_episodes").is_some()
            && tail_val(t, "g4b3_proved_episodes").is_some()
            && tail_val(t, "g4b3_wake_used_episodes").is_some()
            && tail_val(t, "g4b3_peak_egraph_nodes").is_some()
            && tail_val(t, "g4b3_p95_proof_work").is_some()
            && tail_val(t, "g4b3_uncond_net_bits_mean").is_some()
            && cond_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.3:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.3:Noisy",
        &mut col.failures,
        tail_pred,
    );
    let mv_k2_ok = mv_periodic_k2_noisy_successes >= 1;
    if !mv_k2_ok {
        col.failures.push(
            "G4B.3: required >= 1 qualifying H7 discovery on SP:MV_Periodic:k2:noisy".to_owned(),
        );
    }

    let report = col.into_report(
        "G4B.3",
        "Spontaneous H7 Discovery (arkhe_level0_v1, B>0, wake-used; M=1 Clean >=0.90, M=2 Noisy >=0.010, MV_Periodic:k2>=1, 0 false positives)",
        stratified,
        false,
        clean_ok && noisy_ok,
        mv_k2_ok && specificity_zero_ok,
    );
    (report, publication)
}

fn evaluate_g4b4a(ctx: EvalSlice<'_>) -> (M4bGateReport, Vec<FaultStressIsolationRow>) {
    let mut non_fault_indices = Vec::new();
    let mut fault_indices = Vec::new();
    for (idx, task) in ctx.tasks.iter().enumerate() {
        let (_, is_fault) = task_stratum(task);
        if is_fault {
            fault_indices.push(idx);
        } else {
            non_fault_indices.push(idx);
        }
    }

    let mut col = BankGateCollector::new(ctx.banks, "G4B.4a".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &non_fault_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let ca = &ep.a.common_horizons[1];
                let cb = &ep.b.common_horizons[1];
                let cc = &ep.c.common_horizons[1];
                let d_ac = ca.l_total_bits - cc.l_total_bits;
                let d_bc = cb.l_total_bits - cc.l_total_bits;
                let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
                let reg_cb = cc.target_kt_bits - cb.target_kt_bits;

                let functional_pass = match task.regime {
                    M4aRegime::Clean => {
                        ep.common_stream_digest_identical
                            && d_ac.is_finite()
                            && d_bc.is_finite()
                            && reg_ca.is_finite()
                            && reg_cb.is_finite()
                            && d_ac >= -G4B4_MDL_NUMERICAL_GUARD
                            && d_bc >= -G4B4_MDL_NUMERICAL_GUARD
                            && reg_ca <= G4B4_MDL_NUMERICAL_GUARD
                            && reg_cb <= G4B4_MDL_NUMERICAL_GUARD
                    }
                    M4aRegime::Noisy => {
                        ep.common_stream_digest_identical
                            && d_bc.is_finite()
                            && reg_cb.is_finite()
                            && d_bc >= -G4B4_MDL_NUMERICAL_GUARD
                            && reg_cb <= G4B4_MDL_NUMERICAL_GUARD
                    }
                };
                let detail = format!(
                    "digest_ok={}, d_ac={d_ac:.6}, d_bc={d_bc:.6}, reg_ca={reg_ca:.6}, reg_cb={reg_cb:.6}",
                    ep.common_stream_digest_identical
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for &t_idx in &non_fault_indices {
        let row = &ctx.task_rows[t_idx];
        let g4 = &row.g4b4;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert("min_g4b4_delta_ac".to_owned(), g4.delta_ac_total_bits.min);
        map.insert("g4b4_delta_ac_p05".to_owned(), g4.delta_ac_total_bits.p05);
        map.insert(
            "g4b4_delta_ac_median".to_owned(),
            g4.delta_ac_total_bits.median,
        );
        map.insert("g4b4_delta_ac_mean".to_owned(), g4.delta_ac_total_bits.mean);
        map.insert("g4b4_delta_ac_p95".to_owned(), g4.delta_ac_total_bits.p95);
        map.insert("g4b4_delta_ac_max".to_owned(), g4.delta_ac_total_bits.max);

        map.insert("min_g4b4_delta_bc".to_owned(), g4.delta_bc_total_bits.min);
        map.insert("g4b4_delta_bc_p05".to_owned(), g4.delta_bc_total_bits.p05);
        map.insert(
            "g4b4_delta_bc_median".to_owned(),
            g4.delta_bc_total_bits.median,
        );
        map.insert("g4b4_delta_bc_mean".to_owned(), g4.delta_bc_total_bits.mean);
        map.insert("g4b4_delta_bc_p95".to_owned(), g4.delta_bc_total_bits.p95);
        map.insert("g4b4_delta_bc_max".to_owned(), g4.delta_bc_total_bits.max);

        map.insert(
            "g4b4_regret_ca_p95".to_owned(),
            g4.target_kt_regret_ca_bits.p95,
        );
        map.insert(
            "g4b4_regret_ca_max".to_owned(),
            g4.target_kt_regret_ca_bits.max,
        );
        map.insert(
            "g4b4_regret_cb_p95".to_owned(),
            g4.target_kt_regret_cb_bits.p95,
        );
        map.insert(
            "g4b4_regret_cb_max".to_owned(),
            g4.target_kt_regret_cb_bits.max,
        );

        map.insert(
            "g4b4_delta_ac_pal_mean".to_owned(),
            g4.delta_ac_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_cir_mean".to_owned(),
            g4.delta_ac_circuit_given_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_fac_mean".to_owned(),
            g4.delta_ac_facts_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_cor_mean".to_owned(),
            g4.delta_ac_corroboration_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_pal_mean".to_owned(),
            g4.delta_bc_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_cir_mean".to_owned(),
            g4.delta_bc_circuit_given_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_fac_mean".to_owned(),
            g4.delta_bc_facts_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_cor_mean".to_owned(),
            g4.delta_bc_corroboration_given_circuit_bits_mean,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B4A_CLEAN_TARGET_RATE,
        G4B4A_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.4a:Clean",
        &mut col.failures,
        |t| {
            tail_val(t, "min_g4b4_delta_ac").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "min_g4b4_delta_bc").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_delta_bc_p05").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_ca_max").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_cb_max").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
        },
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.4a:Noisy",
        &mut col.failures,
        |t| {
            tail_val(t, "g4b4_delta_bc_p05").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_cb_p95").is_some()
                && tail_val(t, "g4b4_regret_cb_max").is_some()
        },
    );

    let mut fault_rows = Vec::with_capacity(fault_indices.len());
    let mut fault_ok = !fault_indices.is_empty();
    for t_idx in fault_indices {
        let task = &ctx.tasks[t_idx];
        let row = &ctx.task_rows[t_idx];
        let eps = &ctx.outcomes_by_task[t_idx];
        let mut max_abs_bc = 0.0f64;
        for ep in eps {
            let abs_bc =
                (ep.b.common_horizons[1].l_total_bits - ep.c.common_horizons[1].l_total_bits).abs();
            if abs_bc.is_finite() {
                max_abs_bc = max_abs_bc.max(abs_bc);
            } else {
                max_abs_bc = f64::INFINITY;
            }
        }
        let row_ok = row.g4b4.common_stream_digest_all_identical
            && max_abs_bc.is_finite()
            && max_abs_bc <= G4B4_MDL_NUMERICAL_GUARD
            && row.g4b2.installed_macros_total == 0
            && row.g4b1.guardrail_bound_cases == 0;
        if !row_ok {
            fault_ok = false;
            col.failures.push(format!(
                "G4B.4a fault_stress isolation failed on {}: digest_ok={}, max_abs_dBC={max_abs_bc:.3e}, promo={}",
                task.id, row.g4b4.common_stream_digest_all_identical, row.g4b2.installed_macros_total
            ));
        }
        fault_rows.push(FaultStressIsolationRow {
            task_id: task.id.clone(),
            regime: row.regime.clone(),
            seeds_total: row.seeds_total,
            common_stream_digest_all_identical: row.g4b4.common_stream_digest_all_identical,
            max_abs_delta_bc_bits: max_abs_bc,
            delta_ac_total_bits: row.g4b4.delta_ac_total_bits.clone(),
            delta_bc_total_bits: row.g4b4.delta_bc_total_bits.clone(),
            promotions_committed: row.g4b2.installed_macros_total,
            passed: row_ok,
        });
    }

    let report = col.into_report(
        "G4B.4a",
        "Common-Stream Non-Inferiority & Regret Attribution (M=6 Clean exact, M=6 Noisy >=0.90 + p05(B-C)>=-1e-9; fault_stress isolated)",
        stratified,
        false,
        clean_ok && noisy_ok,
        fault_ok,
    );
    (report, fault_rows)
}

fn evaluate_g4b4b(ctx: EvalSlice<'_>) -> (M4bGateReport, CleanH5ScopeBoundary) {
    let gated_indices: Vec<usize> = ctx
        .tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| G4B4B_GATED_TASKS.contains(&t.id.as_str()).then_some(i))
        .collect();

    let mut col = BankGateCollector::new(ctx.banks, "G4B.4b".to_owned());
    let mut already_correct_counts: BTreeMap<String, usize> = BTreeMap::new();
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &gated_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let ca = &ep.a.common_horizons[1];
                let cc = &ep.c.common_horizons[1];
                let already_correct_a = ep.a.target_correct_at_end && ca.target_clean_zero_error;
                if already_correct_a {
                    *already_correct_counts.entry(task.id.clone()).or_insert(0) += 1;
                }
                let d_ac = ca.l_total_bits - cc.l_total_bits;
                let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
                let functional_pass = ep.common_stream_digest_identical
                    && already_correct_a
                    && d_ac.is_finite()
                    && reg_ca.is_finite()
                    && d_ac > 0.0
                    && reg_ca <= G4B4_MDL_NUMERICAL_GUARD;
                let detail = format!(
                    "already_ok_a={already_correct_a}, d_ac={d_ac:.6}, reg_ca={reg_ca:.6}, digest_ok={}",
                    ep.common_stream_digest_identical
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut scope_cells = Vec::new();
    let mut active_clean_h5_cells = 0usize;
    let mut zero_delta_tie_cells = 0usize;
    let mut horizon_invariance_verified = true;

    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let (stratum, is_fault) = task_stratum(task);
        if stratum != "clean_sp" || is_fault {
            continue;
        }
        let row = &ctx.task_rows[t_idx];
        let g4 = &row.g4b4;
        let eps = &ctx.outcomes_by_task[t_idx];
        let mut already_ok_cnt = 0usize;
        let mut strict_pos_cnt = 0usize;
        let mut h_sums = [0.0f64; 3];
        for ep in eps {
            let ca = &ep.a.common_horizons[1];
            let cc = &ep.c.common_horizons[1];
            let already_ok = ep.a.target_correct_at_end && ca.target_clean_zero_error;
            if already_ok {
                already_ok_cnt += 1;
            }
            let d_ac = ca.l_total_bits - cc.l_total_bits;
            let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
            if already_ok && d_ac > 0.0 && reg_ca <= G4B4_MDL_NUMERICAL_GUARD {
                strict_pos_cnt += 1;
            }
            for (h_i, s) in h_sums.iter_mut().enumerate() {
                *s +=
                    ep.a.common_horizons[h_i].l_total_bits - ep.c.common_horizons[h_i].l_total_bits;
            }
        }
        let denom = eps.len().max(1) as f64;
        let h_means = [h_sums[0] / denom, h_sums[1] / denom, h_sums[2] / denom];
        if (h_means[0] - h_means[1]).abs() > G4B4_MDL_NUMERICAL_GUARD
            || (h_means[1] - h_means[2]).abs() > G4B4_MDL_NUMERICAL_GUARD
        {
            horizon_invariance_verified = false;
        }

        let is_active = G4B4B_GATED_TASKS.contains(&task.id.as_str());
        let scope_classification = if is_active {
            active_clean_h5_cells += 1;
            "active_clean_h5_superior".to_owned()
        } else {
            zero_delta_tie_cells += 1;
            "non_inferior_zero_delta_tie".to_owned()
        };

        scope_cells.push(CleanH5ScopeBoundaryCell {
            task_id: task.id.clone(),
            seeds_total: row.seeds_total,
            already_correct_a_episodes: already_ok_cnt,
            strict_positive_episodes: strict_pos_cnt,
            delta_ac_total_bits: g4.delta_ac_total_bits.clone(),
            max_target_kt_regret_ca_bits: g4.target_kt_regret_ca_bits.max,
            consolidation_budget_exhausted_episodes: row
                .g4b1
                .consolidation_budget_exhausted_episodes,
            horizon_128_mean_delta_ac: h_means[0],
            horizon_256_mean_delta_ac: h_means[1],
            horizon_512_mean_delta_ac: h_means[2],
            scope_classification,
        });

        if is_active {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4b4b_already_correct_a_episodes".to_owned(),
                already_correct_counts
                    .get(&task.id)
                    .copied()
                    .unwrap_or(already_ok_cnt) as f64,
            );
            map.insert("min_g4b4_delta_ac".to_owned(), g4.delta_ac_total_bits.min);
            map.insert("g4b4_delta_ac_p05".to_owned(), g4.delta_ac_total_bits.p05);
            map.insert(
                "g4b4_delta_ac_median".to_owned(),
                g4.delta_ac_total_bits.median,
            );
            map.insert("g4b4_delta_ac_mean".to_owned(), g4.delta_ac_total_bits.mean);
            map.insert("g4b4_delta_ac_p95".to_owned(), g4.delta_ac_total_bits.p95);
            map.insert("g4b4_delta_ac_max".to_owned(), g4.delta_ac_total_bits.max);
            map.insert(
                "g4b4_regret_ca_p95".to_owned(),
                g4.target_kt_regret_ca_bits.p95,
            );
            map.insert(
                "g4b4_regret_ca_max".to_owned(),
                g4.target_kt_regret_ca_bits.max,
            );
            map.insert("g4b4_horizon_128_mean_delta_ac".to_owned(), h_means[0]);
            map.insert("g4b4_horizon_256_mean_delta_ac".to_owned(), h_means[1]);
            map.insert("g4b4_horizon_512_mean_delta_ac".to_owned(), h_means[2]);
            map.insert(
                "g4b4_delta_ac_pal_mean".to_owned(),
                g4.delta_ac_palette_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_cir_mean".to_owned(),
                g4.delta_ac_circuit_given_palette_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_fac_mean".to_owned(),
                g4.delta_ac_facts_given_circuit_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_cor_mean".to_owned(),
                g4.delta_ac_corroboration_given_circuit_bits_mean,
            );
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B4B_CLEAN_TARGET_RATE,
        G4B4B_CLEAN_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.4b:Clean",
        &mut col.failures,
        |t| {
            tail_val(t, "min_g4b4_delta_ac").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_delta_ac_median").is_some_and(|v| v > 0.0)
                && tail_val(t, "g4b4_delta_ac_mean").is_some_and(|v| v > 0.0)
                && tail_val(t, "g4b4_regret_ca_p95").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
        },
    );

    let scope_boundary = CleanH5ScopeBoundary {
        active_task_id: G4B4B_GATED_TASKS[0].to_owned(),
        active_clean_h5_cells,
        zero_delta_tie_cells,
        horizon_invariance_verified,
        summary_note: "Under Option 1 strict raw wake-envelope parity (DR #53), SP:Period6_LagRedundancy:k1:clean achieves active Clean H5 compression superiority (L_A - L_C > 0), while the remaining 5/6 clean_sp cells tie at L_A - L_C = 0.00b inside G4B.4a without dropping zero-delta cells (including wake-headroom-limited SP:MV_Lfsr:k1:clean).".to_owned(),
        cells: scope_cells,
    };

    let report = col.into_report(
        "G4B.4b",
        "Active Clean H5 Whole-System Superiority on SP:Period6_LagRedundancy:k1:clean (DR #53; explicit 5/6 0.00b Option 1 scope boundary)",
        stratified,
        false,
        clean_ok,
        horizon_invariance_verified,
    );
    (report, scope_boundary)
}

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
mod tests {
    use super::*;
    use crate::harness::tasks::m4a0_task_registry;
    use crate::structural::ConsolidationTelemetry;
    use crate::verify_m4b::controls::{ControlVerdict, ControlsSuiteReport};
    use crate::verify_m4b::explore::CtPairedControlCheck;
    use crate::verify_m4b::explore::{ArmOutcome, FrozenCommonHorizonEval, FrozenHistoricalEval};
    use crate::verify_m4b::pilot::{AdversarialRejectionRow, PilotControlSummary};

    fn mock_controls_ok() -> ControlsOutsideSpSummary {
        ControlsOutsideSpSummary {
            all_passed: true,
            phase1_controls: ControlsSuiteReport {
                all_passed: true,
                verdicts: (0..10)
                    .map(|i| ControlVerdict {
                        id: format!("ctrl_{i}"),
                        width_bits: 1,
                        passed: true,
                        detail: "ok".to_owned(),
                        l_before_bits: None,
                        l_after_bits: None,
                        net_savings_bits: None,
                        optimistic_net_savings_bits: None,
                    })
                    .collect(),
            },
            combinational_positive_control: PilotControlSummary {
                label: "comb_distrib_k2".to_owned(),
                promoted: true,
                b_savings_bits: 147.78,
                l_palette_bits: 48.39,
                l_circuit_before_bits: 590.84,
                l_circuit_after_bits: 394.67,
                data_terms_invariant: true,
                atomic_wake_ticks_checked: 16,
                atomic_vs_expanded_mismatches: 0,
                expanded_eval_per_wake_step: 22,
                archive_recheck_passed: true,
                i4_energy_flux_err: 1e-14,
            },
            adversarial_rejections: (0..6)
                .map(|i| AdversarialRejectionRow {
                    id: format!("adv_{i}"),
                    description: "ok".to_owned(),
                    rejected: true,
                    zero_learner_mutation: true,
                    diagnostic: "ok".to_owned(),
                })
                .collect(),
            ct_paired_controls: (1..=3)
                .map(|i| CtPairedControlCheck {
                    task_id: format!("CT:CT{i}:k1:clean"),
                    seed: 0,
                    max_tick_diff: 0,
                    raw_ratio_b: 1.0,
                    raw_ratio_c: 1.0,
                    promotions_committed_c: 0,
                    actual_sleep_segments_c: 0,
                    delta_bc_total_bits: 0.0,
                    conservation_err_c: 1e-14,
                    passed: true,
                })
                .collect(),
        }
    }

    fn mock_arm(l_tot: f64, raw_evals: u64, promoted: bool) -> ArmOutcome {
        let mut consol = ConsolidationTelemetry::default();
        if promoted {
            consol.promotions_committed = 1;
            consol.atomic_wake_steps_executed = 100;
        }
        let horizon_eval = FrozenCommonHorizonEval {
            l_palette_bits: if promoted { 64.0 } else { 0.0 },
            l_circuit_given_palette_bits: l_tot - if promoted { 64.0 } else { 0.0 } - 50.0,
            l_facts_given_circuit_bits: 50.0,
            l_corroboration_given_circuit_bits: 0.0,
            l_total_bits: l_tot,
            target_kt_bits: 0.0,
            target_clean_zero_error: true,
            atomic_vs_expanded_mismatches: 0,
        };
        ArmOutcome {
            ticks_total: 8_000,
            historical_node_evals: raw_evals,
            live_step_node_evals: raw_evals,
            candidate_replay_node_evals: 0,
            sensitivity_node_evals: 0,
            consolidation_node_evals: 0,
            raw_total_node_evals: raw_evals,
            consolidation: consol,
            facts_forgone: 0,
            actual_sleep_segments: 2,
            skipped_sleep_slots: 0,
            conservation_err: 1e-13,
            cliff: CliffCountersSummary::default(),
            guardrail_bound: false,
            target_correct_at_end: true,
            sleep_lost_locks: 0,
            i6_ok: true,
            i7_ok: true,
            candidate_birth_wake_tick: Some(100),
            first_sleep_onset_wake_tick: Some(256),
            first_refutation_wake_tick: None,
            first_proof_verified_wake_tick: promoted.then_some(256),
            first_promotion_wake_tick: promoted.then_some(256),
            first_wake_call_wake_tick: promoted.then_some(257),
            total_wake_macro_call_ticks: if promoted { 100 } else { 0 },
            total_wake_macro_calls: if promoted { 200 } else { 0 },
            archive_count: usize::from(promoted),
            archive_recheck_failed: 0,
            archive_max_replay_mismatches: 0,
            min_promoted_b_bits: promoted.then_some(38.0),
            sum_promoted_b_bits: if promoted { 38.0 } else { 0.0 },
            state_map_violations: 0,
            duplicated_support_violations: 0,
            qualifying_h7_discovery: promoted,
            hist_eval: FrozenHistoricalEval {
                eval_l_epistemic_bits: l_tot,
            },
            common_digest: "deadbeef".to_owned(),
            common_horizons: [horizon_eval; 3],
        }
    }

    fn mock_passing_outcomes(
        tasks: &[M4aTaskSpec],
        total_seeds: usize,
    ) -> Vec<Vec<PairedEpisodeOutcome>> {
        tasks
            .iter()
            .map(|t| {
                (0..total_seeds)
                    .map(|seed_idx| {
                        let promoted = t.id == "SP:Period6_LagRedundancy:k1:clean"
                            || (G4B3_NOISY_GATED_TASKS.contains(&t.id.as_str())
                                && seed_idx % 10 == 0);
                        let l_a = 240.0;
                        let l_b = 240.0;
                        let l_c = if promoted { 202.0 } else { 240.0 };
                        PairedEpisodeOutcome {
                            a: mock_arm(l_a, 1_000, false),
                            b: mock_arm(l_b, 900, false),
                            c: mock_arm(l_c, 900, promoted),
                            max_tick_diff: 0,
                            raw_ratio_b: 0.9,
                            raw_ratio_c: 0.9,
                            hist_ratio_b: 0.9,
                            hist_ratio_c: 0.9,
                            raw_eval_diff_c: -100,
                            i2_ok: true,
                            common_stream_digest_identical: true,
                        }
                    })
                    .collect()
            })
            .collect()
    }

    fn assert_json_strictly_finite_and_no_null(val: &serde_json::Value) {
        match val {
            serde_json::Value::Null => panic!("unexpected JSON null in M4bVerificationReport"),
            serde_json::Value::Number(n) => {
                assert!(
                    n.as_f64().is_some_and(f64::is_finite),
                    "non-finite JSON number"
                );
            }
            serde_json::Value::Array(arr) => {
                for v in arr {
                    assert_json_strictly_finite_and_no_null(v);
                }
            }
            serde_json::Value::Object(map) => {
                for v in map.values() {
                    assert_json_strictly_finite_and_no_null(v);
                }
            }
            serde_json::Value::Bool(_) | serde_json::Value::String(_) => {}
        }
    }

    #[test]
    fn verify_m4b_holdout_and_partial_range_guards() {
        for closed in [
            10_000u64, 20_300, 20_400, 20_500, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
        ] {
            for allow in [false, true] {
                assert!(check_verify_m4b_seed_range(closed, 20, 1, allow).is_err());
                assert!(check_verify_m4b_seed_range(closed, 0, 1, allow).is_err());
                assert!(check_verify_m4b_seed_range(closed - 5, 10, 1, allow).is_err());
            }
        }
        // Consumed M4b holdout 60_100..=60_199 and confirmation 20_500..=20_599 are unconditionally
        // rejected even when --holdout is passed (exact or partial overlaps).
        for (offset, seeds, banks) in [
            (60_100, 20, 5),
            (60_100, 5, 1),
            (60_150, 20, 1),
            (60_199, 1, 1),
            (60_095, 10, 1),
            (60_195, 10, 1),
            (60_020, 20, 5),
            (60_100, 0, 5),
            (60_100, 20, 1),
            (60_100, 100, 1),
            (60_100, 25, 4),
            (60_100, 20, 6),
            (60_090, 20, 1),
            (60_110, 20, 1),
            (60_190, 20, 1),
            (20_300, 20, 5),
            (20_400, 20, 5),
            (20_500, 20, 5),
            (20_500, 5, 1),
            (20_495, 10, 1),
            (20_595, 10, 1),
            (20_500, 0, 5),
        ] {
            for allow in [false, true] {
                assert!(
                    check_verify_m4b_seed_range(offset, seeds, banks, allow).is_err(),
                    "must unconditionally reject ({offset}, {seeds}, {banks}) with allow_holdout={allow}"
                );
            }
        }
        // With --holdout: non-holdout ranges are also rejected.
        for (offset, seeds, banks) in [
            (0, 20, 1),
            (2_220, 20, 10),
            (2_420, 20, 10),
            (60_200, 20, 1),
        ] {
            assert!(
                check_verify_m4b_seed_range(offset, seeds, banks, true).is_err(),
                "with --holdout must reject non-holdout ({offset}, {seeds}, {banks})"
            );
        }
        // Safe non-holdout banks without --holdout.
        for (offset, seeds, banks) in [
            (0, 20, 1),
            (2_220, 20, 10),
            (2_420, 20, 10),
            (20_700, 20, 5),
            (60_300, 20, 1),
        ] {
            assert!(check_verify_m4b_seed_range(offset, seeds, banks, false).is_ok());
        }
        assert!(check_verify_m4b_seed_range(60_200, 20, 1, false).is_err());
    }

    #[test]
    fn synthetic_m4b_gates_evaluate_stratified_fwer_and_detect_violations() {
        let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
            .into_iter()
            .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
            .collect();
        let conf_meta = VerifyRunMeta {
            seed_offset: 20_400,
            seeds_per_bank: 20,
            banks: 5,
            threads_used: 1,
            wall_clock_seconds: 0.1,
        };
        let baseline = mock_passing_outcomes(&tasks, 100);
        let rep_ok =
            evaluate_all_gates_from_outcomes(&tasks, &baseline, mock_controls_ok(), conf_meta);
        assert!(rep_ok.overall_passed);
        assert!(rep_ok.all_passed);
        assert!(rep_ok.enforce_pooled_cp);
        assert_eq!(rep_ok.excluded_cases, 0);
        assert_eq!(rep_ok.gates.len(), 5);
        assert_eq!(rep_ok.g4b3_all_task_publication.len(), 16);
        assert_eq!(rep_ok.g4b4a_fault_stress_isolation.len(), 4);
        assert_eq!(
            rep_ok.g4b4b_clean_h5_scope_boundary.active_clean_h5_cells,
            1
        );
        assert_eq!(rep_ok.g4b4b_clean_h5_scope_boundary.zero_delta_tie_cells, 5);
        let json_val = serde_json::to_value(&rep_ok).unwrap();
        assert_json_strictly_finite_and_no_null(&json_val);
        let json_str = serde_json::to_string(&rep_ok).unwrap();
        assert!(!json_str.contains("NaN") && !json_str.contains("Infinity"));

        // Single-bank fast/smoke (`banks == 1`) sets enforce_pooled_cp = false and passes at 20/20.
        let smoke = mock_passing_outcomes(&tasks, 20);
        let rep_smoke = evaluate_all_gates_from_outcomes(
            &tasks,
            &smoke,
            mock_controls_ok(),
            VerifyRunMeta {
                seed_offset: 0,
                seeds_per_bank: 20,
                banks: 1,
                threads_used: 1,
                wall_clock_seconds: 0.1,
            },
        );
        assert!(!rep_smoke.enforce_pooled_cp);
        assert!(rep_smoke.overall_passed);

        // 1. Guardrail exclusion marks CaseOutcome::Excluded and fails G4B.1 + overall.
        let mut excl = mock_passing_outcomes(&tasks, 100);
        excl[0][0].c.cliff.sprout_blocked_max_nodes = 1;
        excl[0][0].c.guardrail_bound = true;
        let rep_excl =
            evaluate_all_gates_from_outcomes(&tasks, &excl, mock_controls_ok(), conf_meta);
        assert!(!rep_excl.overall_passed);
        assert!(rep_excl.excluded_cases > 0);
        assert!(!rep_excl.gates[0].passed);

        // 2. Raw overrun fails G4B.1.
        let mut overrun = mock_passing_outcomes(&tasks, 100);
        overrun[0][0].c.raw_total_node_evals = 1_001;
        overrun[0][0].raw_eval_diff_c = 1;
        overrun[0][0].raw_ratio_c = 1.001;
        let rep_over =
            evaluate_all_gates_from_outcomes(&tasks, &overrun, mock_controls_ok(), conf_meta);
        assert!(!rep_over.gates[0].passed);
        assert!(!rep_over.overall_passed);

        // 3. Archive certificate failure fails G4B.2.
        let mut cert_fail = mock_passing_outcomes(&tasks, 100);
        let p6_idx = tasks
            .iter()
            .position(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
            .unwrap();
        cert_fail[p6_idx][0].c.archive_recheck_failed = 1;
        let rep_cert =
            evaluate_all_gates_from_outcomes(&tasks, &cert_fail, mock_controls_ok(), conf_meta);
        assert!(!rep_cert.gates[1].passed);
        assert!(!rep_cert.overall_passed);

        // 4. Missing SP:MV_Periodic:k2:noisy fails G4B.3 even if Period6:k1:noisy passes.
        let mut no_mv_k2 = mock_passing_outcomes(&tasks, 100);
        let mvk2_idx = tasks
            .iter()
            .position(|t| t.id == "SP:MV_Periodic:k2:noisy")
            .unwrap();
        for ep in &mut no_mv_k2[mvk2_idx] {
            ep.c = mock_arm(240.0, 900, false);
        }
        let rep_mv =
            evaluate_all_gates_from_outcomes(&tasks, &no_mv_k2, mock_controls_ok(), conf_meta);
        assert!(!rep_mv.gates[2].passed);
        assert!(!rep_mv.overall_passed);

        // 5. False-positive promotion on Class-(a) specificity cell SP:MV_Lfsr:k2:clean fails G4B.3.
        let mut fp_cls_a = mock_passing_outcomes(&tasks, 100);
        let lfsr_k2_idx = tasks
            .iter()
            .position(|t| t.id == "SP:MV_Lfsr:k2:clean")
            .unwrap();
        fp_cls_a[lfsr_k2_idx][0].c = mock_arm(202.0, 900, true);
        let rep_fp =
            evaluate_all_gates_from_outcomes(&tasks, &fp_cls_a, mock_controls_ok(), conf_meta);
        assert!(!rep_fp.gates[2].passed);
        assert!(!rep_fp.overall_passed);

        // 6. G4B.4a rejects Noisy task with p05(L_B - L_C) < -1e-9.
        let mut bad_p05 = mock_passing_outcomes(&tasks, 100);
        for ep in bad_p05[mvk2_idx].iter_mut().take(10) {
            ep.c.common_horizons[1].l_total_bits = 245.0;
        }
        let rep_p05 =
            evaluate_all_gates_from_outcomes(&tasks, &bad_p05, mock_controls_ok(), conf_meta);
        assert!(!rep_p05.gates[3].passed);
        assert!(!rep_p05.overall_passed);

        // 7. G4B.4a rejects fault_stress |L_B - L_C| > 1e-9.
        let mut bad_fault = mock_passing_outcomes(&tasks, 100);
        let cf_idx = tasks
            .iter()
            .position(|t| t.id == "SP:ChannelFault:k1:clean")
            .unwrap();
        bad_fault[cf_idx][0].c.common_horizons[1].l_total_bits = 241.0;
        let rep_fault =
            evaluate_all_gates_from_outcomes(&tasks, &bad_fault, mock_controls_ok(), conf_meta);
        assert!(!rep_fault.gates[3].passed);
        assert!(!rep_fault.overall_passed);

        // 8. G4B.4b rejects non-zero clean error on Arm A even with positive L_A - L_C.
        let mut bad_h5 = mock_passing_outcomes(&tasks, 100);
        for ep in &mut bad_h5[p6_idx] {
            ep.a.common_horizons[1].target_clean_zero_error = false;
        }
        let rep_h5 =
            evaluate_all_gates_from_outcomes(&tasks, &bad_h5, mock_controls_ok(), conf_meta);
        assert!(!rep_h5.gates[4].passed);
        assert!(!rep_h5.overall_passed);
    }

    #[test]
    fn g4b1_rejects_uncontained_consolidation_excess_over_max_ab() {
        let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
            .into_iter()
            .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
            .collect();
        let dev_meta = VerifyRunMeta {
            seed_offset: 2_420,
            seeds_per_bank: 20,
            banks: 10,
            threads_used: 1,
            wall_clock_seconds: 0.1,
        };
        let noisy_idx = tasks
            .iter()
            .position(|t| t.id == "SP:Period6_LagRedundancy:k1:noisy")
            .unwrap();
        let mut uncontained = mock_passing_outcomes(&tasks, 200);
        let ep = &mut uncontained[noisy_idx][0];
        ep.a.raw_total_node_evals = 1_000;
        ep.b.raw_total_node_evals = 1_010;
        ep.c.raw_total_node_evals = 1_011;
        ep.raw_ratio_b = 1.010;
        ep.raw_ratio_c = 1.011;
        ep.raw_eval_diff_c = 11;

        let rep =
            evaluate_all_gates_from_outcomes(&tasks, &uncontained, mock_controls_ok(), dev_meta);
        assert!(
            !rep.gates[0].passed,
            "G4B.1 must fail immediately when raw_C > max(raw_A, raw_B)"
        );
        assert!(!rep.overall_passed);
        let noisy_task = rep.gates[0]
            .stratified
            .noisy
            .as_ref()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t.task_label == "SP:Period6_LagRedundancy:k1:noisy")
            .unwrap();
        assert_eq!(
            noisy_task
                .tail_metrics
                .get("g4b1_consolidation_excess_over_max_ab_max")
                .copied(),
            Some(1.0)
        );
    }

    #[test]
    fn g4b1_accepts_noisy_hindsight_s_a_overrun_when_consolidation_contained() {
        let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
            .into_iter()
            .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
            .collect();
        let dev_meta = VerifyRunMeta {
            seed_offset: 2_420,
            seeds_per_bank: 20,
            banks: 10,
            threads_used: 1,
            wall_clock_seconds: 0.1,
        };
        let noisy_idx = tasks
            .iter()
            .position(|t| t.id == "SP:Period6_LagRedundancy:k1:noisy")
            .unwrap();
        let mut contained = mock_passing_outcomes(&tasks, 200);
        let ep = &mut contained[noisy_idx][157];
        ep.a.raw_total_node_evals = 319_944;
        ep.b.raw_total_node_evals = 322_996;
        ep.c.raw_total_node_evals = 322_996;
        ep.raw_ratio_b = 322_996.0 / 319_944.0;
        ep.raw_ratio_c = 322_996.0 / 319_944.0;
        ep.raw_eval_diff_c = 3_052;

        let rep =
            evaluate_all_gates_from_outcomes(&tasks, &contained, mock_controls_ok(), dev_meta);
        assert!(
            rep.gates[0].passed,
            "G4B.1 Noisy must accept 1/200 raw_B == raw_C > raw_A when consolidation excess == 0: {:?}",
            rep.gates[0].failures
        );
        assert!(rep.overall_passed);
        let noisy_task = rep.gates[0]
            .stratified
            .noisy
            .as_ref()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t.task_label == "SP:Period6_LagRedundancy:k1:noisy")
            .unwrap();
        assert_eq!(
            noisy_task
                .tail_metrics
                .get("g4b1_consolidation_excess_over_max_ab_max")
                .copied(),
            Some(0.0)
        );
        assert_eq!(
            noisy_task
                .tail_metrics
                .get("g4b1_raw_overrun_episodes")
                .copied(),
            Some(1.0)
        );
        assert_eq!(
            noisy_task
                .tail_metrics
                .get("g4b1_raw_eval_diff_c_max")
                .copied(),
            Some(3_052.0)
        );
        assert!(
            noisy_task
                .tail_metrics
                .get("g4b1_raw_ratio_c_max")
                .copied()
                .is_some_and(|v| v > 1.0 && v.is_finite())
        );

        // Identical 1/200 overrun on a Clean task must STILL fail Clean exact_mode=true.
        let clean_idx = tasks
            .iter()
            .position(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
            .unwrap();
        let mut clean_overrun = mock_passing_outcomes(&tasks, 200);
        let cep = &mut clean_overrun[clean_idx][0];
        cep.a.raw_total_node_evals = 319_944;
        cep.b.raw_total_node_evals = 322_996;
        cep.c.raw_total_node_evals = 322_996;
        cep.raw_ratio_b = 322_996.0 / 319_944.0;
        cep.raw_ratio_c = 322_996.0 / 319_944.0;
        cep.raw_eval_diff_c = 3_052;
        let rep_clean_fail =
            evaluate_all_gates_from_outcomes(&tasks, &clean_overrun, mock_controls_ok(), dev_meta);
        assert!(
            !rep_clean_fail.gates[0].passed,
            "Clean G4B.1 must remain 1.0 exact even when consolidation_excess == 0"
        );
        assert!(!rep_clean_fail.overall_passed);
    }
}
