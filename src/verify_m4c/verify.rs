//! Milestone M4c Phase 4 Confirmatory Verification Suite (`arkhe verify-m4c`, `DR #62` Locked).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::harness::bank_exec::{ExploreRuntimeProjection, build_runtime_projection};
use crate::harness::oracle::PortLanguageOracle;
use crate::harness::paired_runner::{COMMON_EVAL_WARMUP_TICKS, COMMON_EVAL_WINDOW_TICKS};
use crate::harness::t4_tasks::{T4Family, T4Regime, T4TaskPairSpec, t4_task_registry};
use crate::harness::transfer_runner::{
    M4C_CONSERVATION_TOL, PairedTransferCaseOutcome, SourceCacheKey, T4TaskCharSummary,
    TransferArmOutcome, build_common_eval_stream, derive_common_eval_seed,
    run_t4_seed_batch_with_threads, run_transferred_target_arm_detailed, summarize_and_trace,
};
use crate::metrics::MacroDef;
use crate::metrics::mdl::AxiomLibrary;
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, CaseOutcome, GateRegime, HoldoutRangeSpec,
    PerTaskGateResult, RegimeStratumResult, StratifiedGateAudit, check_milestone_seed_range,
    classify_case_outcome, evaluate_stratified_from_bank_maps, percentile_sorted,
    update_max_finite,
};
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ProofBudget, check_equivalence_certificate, verify_axiom_library,
    verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::{AXIOM_SET_VERSION, ConsolidationWorkRates, PromotionArchive};
use crate::verify_m4c::controls::{M4cControlsSummary, run_m4c_embedded_controls};

/// Exact `Clean` target rate for `G4C.1` (`M_clean = 10`, `DR #62`).
pub const G4C1_CLEAN_TARGET_RATE: f64 = 1.0;
/// Stratified `Noisy` target rate for `G4C.1` (`M_noisy = 10`, `DR #55` causal split, `DR #62`).
pub const G4C1_NOISY_TARGET_RATE: f64 = 0.98;

/// Exact target rate for `G4C.2` in both strata (`M_clean = 10`, `M_noisy = 10`, `DR #62`).
pub const G4C2_TARGET_RATE: f64 = 1.0;

/// Pre-registered `Clean` target rate for `G4C.3` (`M_clean = 7`, `DR #62`).
pub const G4C3_CLEAN_TARGET_RATE: f64 = 0.90;
/// Pre-registered `Noisy` target rate for `G4C.3` (`M_noisy = 4` `k = 2` related tasks, `DR #62`).
pub const G4C3_NOISY_TARGET_RATE: f64 = 0.06;
/// Pre-registered `Noisy` pooled 99% Clopper-Pearson floor for `G4C.3` (`DR #62`).
pub const G4C3_NOISY_POOLED_CP99_MIN: f64 = 0.25;
/// Pre-registered `Clean` partial-lock & MDL target rate on `T4:Level2Composite:k1:clean` (`DR #62`).
pub const G4C3_K1_CLEAN_L2_TARGET_RATE: f64 = 0.90;

/// Pre-registered `Clean` target rate for `G4C.4` (`T4:Level2Composite:k2:clean`, `DR #62`).
pub const G4C4_CLEAN_TARGET_RATE: f64 = 0.90;
/// Pre-registered `Noisy` target rate for `G4C.4` (`T4:Level2Composite:k2:noisy`, `DR #62`).
pub const G4C4_NOISY_TARGET_RATE: f64 = 0.10;

/// Pre-registered `Clean` target rate for `G4C.5` (`M_clean = 10`, `DR #62`).
pub const G4C5_CLEAN_TARGET_RATE: f64 = 0.93;
/// Pre-registered `Noisy` target rate for `G4C.5` (`M_noisy = 10`, `DR #62`).
pub const G4C5_NOISY_TARGET_RATE: f64 = 0.90;
/// IEEE-754 zero-bit numerical guard (`G4C.5`, `DR #62`).
pub const M4C_MDL_ZERO_GUARD: f64 = 1e-9;
/// Pre-registered `Noisy` KT regret bound (`== DEFAULT_M4A_NOISE_EPSILON`, `DR #62`).
pub const G4C5_NOISY_KT_REGRET_TOL: f64 = 0.05;
/// Pre-registered `Noisy` lock regression tolerance in ticks (`== W_obs`, `DR #62`).
pub const G4C5_NOISY_MAX_LOCK_REGRESSION_TICKS: u64 = 256;
/// Pre-registered `UnrelatedControl:k2:noisy` unconditional Arm B retirement floor (`DR #62`).
pub const G4C5_UNRELATED_K2_NOISY_ARM_B_RETIRE_MIN: f64 = 0.90;

/// Exact single-shot M4c holdout seed offset (`60_200..=60_299`, `5 x 20`, `DR #62`; consumed and sealed under `DR #63`).
pub const M4C_HOLDOUT_SEED_OFFSET: u64 = 60_200;
/// Exact single-shot M4c holdout seeds per bank (`20`).
pub const M4C_HOLDOUT_SEEDS_PER_BANK: usize = 20;
/// Exact single-shot M4c holdout bank count (`5`).
pub const M4C_HOLDOUT_BANKS_COUNT: usize = 5;

/// Shared holdout isolation table for `verify-m4c`.
pub const VERIFY_M4C_HOLDOUT_BANKS: &[HoldoutRangeSpec] = crate::stats::HOLDOUT_BANKS;

/// Guards `verify-m4c` runs against closed `M1`–`M4c` holdouts and non-exact M4c holdout calls.
///
/// # Errors
///
/// Returns a descriptive error string on any holdout/slice violation or invalid `seeds`/`banks`.
pub fn check_verify_m4c_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
) -> Result<(), String> {
    let span_u128 = u128::from(seeds.max(1) as u64).saturating_mul(u128::from(banks.max(1) as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_milestone_seed_range("verify-m4c", seed_offset, span, allow_holdout)?;
    if allow_holdout
        && (seed_offset, seeds, banks)
            != (
                M4C_HOLDOUT_SEED_OFFSET,
                M4C_HOLDOUT_SEEDS_PER_BANK,
                M4C_HOLDOUT_BANKS_COUNT,
            )
    {
        return Err(format!(
            "refusing --holdout under verify-m4c with seed_offset={seed_offset}, seeds={seeds}, banks={banks}: --holdout is restricted to the exact single-shot M4c holdout bank (--seed-offset {M4C_HOLDOUT_SEED_OFFSET} --seeds {M4C_HOLDOUT_SEEDS_PER_BANK} --banks {M4C_HOLDOUT_BANKS_COUNT})"
        ));
    }
    if seeds == 0 || banks == 0 {
        return Err("verify-m4c requires seeds >= 1 and banks >= 1".to_owned());
    }
    Ok(())
}

/// Confirmatory gate report for one Milestone M4c gate (`G4C.1`–`G4C.5`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M4cGateReport {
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

/// Full 16-cell `G4C.3` publication row covering every related `(family, k, regime)` cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4c3TaskPublicationRow {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub regime: String,
    pub gated_stratum: String,
    pub scope_note: String,
    pub seeds_total: usize,
    pub source_promoted_episodes: usize,
    pub target_macro_sprouted_episodes: usize,
    pub target_wake_macro_calls_episodes: usize,
    pub arm_a_locked_count: usize,
    pub arm_b_locked_count: usize,
    pub arm_c_locked_count: usize,
    pub strict_beat_ab_count: usize,
    pub strict_beat_ab_rate: f64,
    pub two_family_composed_episodes: usize,
    pub level2_promoted_episodes: usize,
    pub speedup_ac_median_ticks: f64,
    pub speedup_bc_median_ticks: f64,
    pub target_kt_regret_ca_mean: f64,
    pub delta_l_ac_mean: f64,
}

/// Full 4-cell `G4C.4` scope ledger covering all `T4:Level2Composite` cells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4c4ScopeRow {
    pub task_id: String,
    pub width_bits: u8,
    pub regime: String,
    pub gated: bool,
    pub scope_note: String,
    pub seeds_total: usize,
    pub two_family_composed_episodes: usize,
    pub level2_promoted_episodes: usize,
    pub strict_beat_ab_count: usize,
    pub max_reuse_depth: usize,
    pub level2_min_net_savings_bits: f64,
    pub speedup_ac_median_ticks: f64,
    pub target_kt_regret_ca_mean: f64,
    pub delta_l_ac_mean: f64,
}

/// Self-contained replayable Level-2 verified witness exported via `--witness-out`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M4cLevel2WitnessExport {
    pub schema_version: u32,
    pub provenance: BuildProvenance,
    pub task_id: String,
    pub seed: u64,
    pub source_a_id: String,
    pub source_b_id: Option<String>,
    pub source_a_library: AxiomLibrary,
    pub source_b_library: Option<AxiomLibrary>,
    pub merged_initial_library: AxiomLibrary,
    pub final_library: AxiomLibrary,
    pub level2_macro_def: MacroDef,
    pub reuse_depth: usize,
    pub active_distinct_source_families: usize,
    pub net_savings_bits: f64,
    pub certificates: Vec<EquivalenceProofCertificate>,
    pub promotion_archive: PromotionArchive,
    pub t_lock_arm_a: Option<u64>,
    pub t_lock_arm_b: Option<u64>,
    pub t_lock_arm_c: Option<u64>,
    pub speedup_ac_ticks: Option<i64>,
}

/// Complete Milestone M4c confirmatory verification report emitted by `arkhe verify-m4c`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M4cVerificationReport {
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
    pub gates: Vec<M4cGateReport>,
    pub g4c3_all_task_publication: Vec<G4c3TaskPublicationRow>,
    pub g4c4_scope_ledger: Vec<G4c4ScopeRow>,
    pub task_summaries: Vec<T4TaskCharSummary>,
    pub controls: M4cControlsSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level2_witness_exported: Option<String>,
}

fn gate_regime(regime: T4Regime) -> GateRegime {
    match regime {
        T4Regime::Clean => GateRegime::Clean,
        T4Regime::Noisy => GateRegime::Noisy,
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

fn max_cliff_episode(ep: &PairedTransferCaseOutcome) -> CliffCountersSummary {
    let mut acc = max_cliff_two(&ep.arm_a.cliff, &ep.arm_b.cliff);
    acc = max_cliff_two(&acc, &ep.arm_c.cliff);
    acc = max_cliff_two(&acc, &ep.source_a.cliff);
    if let Some(ref sb) = ep.source_b {
        acc = max_cliff_two(&acc, &sb.cliff);
    }
    acc
}

fn total_consol_exhausted(ep: &PairedTransferCaseOutcome) -> u64 {
    ep.source_a
        .consolidation_budget_exhausted
        .saturating_add(
            ep.source_b
                .as_ref()
                .map_or(0, |b| b.consolidation_budget_exhausted),
        )
        .saturating_add(ep.arm_b.consolidation_budget_exhausted)
        .saturating_add(ep.arm_c.consolidation_budget_exhausted)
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
        task: &T4TaskPairSpec,
        ep: &PairedTransferCaseOutcome,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        consol_exhausted: u64,
        fail_detail: &str,
        seed_clean_ok: &mut bool,
    ) -> &mut BTreeMap<String, f64> {
        self.cliff_total.accumulate(cliff);
        let outcome = classify_case_outcome(functional_pass, cliff);
        crate::harness::study::emit_case(&crate::harness::study::CaseTrace {
            suite: "verify-m4c",
            gate: &self.gate,
            task: &task.id,
            regime: Some(gate_regime(task.regime)),
            seed: Some(ep.seed),
            arm: Some("max(A,B,C)"),
            solved: functional_pass,
            outcome,
            cliff,
            consolidation_budget_exhausted: Some(consol_exhausted),
            arms: &[
                (
                    "arm_a",
                    &ep.arm_a.cliff,
                    Some(ep.arm_a.consolidation_budget_exhausted),
                ),
                (
                    "arm_b",
                    &ep.arm_b.cliff,
                    Some(ep.arm_b.consolidation_budget_exhausted),
                ),
                (
                    "arm_c",
                    &ep.arm_c.cliff,
                    Some(ep.arm_c.consolidation_budget_exhausted),
                ),
            ],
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
                if task.regime == T4Regime::Clean {
                    *seed_clean_ok = false;
                }
                self.failures
                    .push(format!("{}:seed={}: {fail_detail}", task.id, ep.seed));
            }
            CaseOutcome::Excluded => {
                self.excluded_cases += 1;
                if task.regime == T4Regime::Clean {
                    *seed_clean_ok = false;
                }
                self.failures.push(format!(
                    "{}:seed={}: excluded (sprout_blocked_max_nodes={})",
                    task.id, ep.seed, cliff.sprout_blocked_max_nodes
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
    ) -> M4cGateReport {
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
        M4cGateReport {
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
    tasks: &'a [T4TaskPairSpec],
    outcomes_by_task: &'a [Vec<&'a PairedTransferCaseOutcome>],
    controls: &'a M4cControlsSummary,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
}

fn sorted_percentile(vals: &[f64], q: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut copy = vals.to_vec();
    copy.sort_by(f64::total_cmp);
    percentile_sorted(&copy, q)
}

fn evaluate_single_clean_task_rate<F>(
    task: &T4TaskPairSpec,
    episodes: &[&PairedTransferCaseOutcome],
    banks: usize,
    seeds_per_bank: usize,
    target_rate: f64,
    enforce_pooled_cp: bool,
    predicate: F,
) -> (bool, usize, usize, f64)
where
    F: Fn(&PairedTransferCaseOutcome) -> bool,
{
    let mut bank_counts = vec![BankTaskCountMap::new(); banks];
    let mut bank_tails = vec![BankTailMetricMap::new(); banks];
    let mut clean_conj = Vec::with_capacity(banks);
    let mut total_succ = 0usize;
    let mut total_trials = 0usize;

    for b in 0..banks {
        let mut bank_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let idx = b * seeds_per_bank + s_off;
            let ep = episodes[idx];
            let cliff = max_cliff_episode(ep);
            let ok = cliff.sprout_blocked_max_nodes == 0 && predicate(ep);
            let entry = bank_counts[b]
                .entry((task.id.clone(), GateRegime::Clean))
                .or_insert((0, 0));
            entry.1 += 1;
            total_trials += 1;
            if ok {
                entry.0 += 1;
                bank_succ += 1;
                total_succ += 1;
            }
            let tmap = bank_tails[b].entry(task.id.clone()).or_default();
            update_max_finite(
                tmap,
                "sprout_blocked_max_nodes",
                cliff.sprout_blocked_max_nodes as f64,
            );
        }
        clean_conj.push(BankSample::new(bank_succ, seeds_per_bank));
    }

    let count_refs: Vec<&BankTaskCountMap> = bank_counts.iter().collect();
    let tail_refs: Vec<&BankTailMetricMap> = bank_tails.iter().collect();
    let audit = evaluate_stratified_from_bank_maps(
        &count_refs,
        &tail_refs,
        None,
        Some(&clean_conj),
        target_rate,
        0.0,
        enforce_pooled_cp,
    );
    let cp_or_rate = audit.clean.as_ref().map_or(0.0, |c| {
        if enforce_pooled_cp {
            c.pooled_multi_bank.pooled.lower_bound_99
        } else {
            c.pooled_multi_bank.pooled.pooled_rate
        }
    });
    (audit.passed, total_succ, total_trials, cp_or_rate)
}

fn evaluate_g4c1(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.1".to_owned());
    let mut universal_invariants_ok = true;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let max_cons = ep
                    .arm_a
                    .conservation_err
                    .max(ep.arm_b.conservation_err)
                    .max(ep.arm_c.conservation_err);
                let common_seed_disjoint = derive_common_eval_seed(&ep.task_id, ep.seed) != ep.seed;
                let universal_ok = cliff.sprout_blocked_max_nodes == 0
                    && cliff.reserve_mismatch_floored == 0
                    && !ep.arm_a.guardrail_bound
                    && !ep.arm_b.guardrail_bound
                    && !ep.arm_c.guardrail_bound
                    && ep.max_tick_diff == 0
                    && ep.zero_subsidy_contained
                    && ep.transfer_excess_over_max_ab == 0
                    && max_cons.is_finite()
                    && max_cons <= M4C_CONSERVATION_TOL
                    && ep.common_stream_digest_identical
                    && common_seed_disjoint;
                if !universal_ok {
                    universal_invariants_ok = false;
                }
                let functional_pass = universal_ok && ep.hindsight_wake_parity_ok;
                let detail = format!(
                    "dt={}, excess={}, parity={}, cons={:.3e}, digest_ok={}, maxN={}",
                    ep.max_tick_diff,
                    ep.transfer_excess_over_max_ab,
                    ep.hindsight_wake_parity_ok,
                    max_cons,
                    ep.common_stream_digest_identical,
                    cliff.sprout_blocked_max_nodes,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c1_max_tick_diff", ep.max_tick_diff as f64);
                update_max_finite(tmap, "g4c1_max_conservation_err", max_cons);
                update_max_finite(tmap, "g4c1_raw_ratio_c_max", ep.raw_ratio_c);
                update_max_finite(
                    tmap,
                    "g4c1_transfer_excess_over_max_ab_max",
                    ep.transfer_excess_over_max_ab as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let eps = &ctx.outcomes_by_task[t_idx];
        let raw_ratios_c: Vec<f64> = eps.iter().map(|e| e.raw_ratio_c).collect();
        let cum_evals: Vec<f64> = eps
            .iter()
            .map(|e| e.cumulative_source_plus_target_evals as f64)
            .collect();
        let breakevens: Vec<f64> = eps.iter().filter_map(|e| e.breakeven_family_size).collect();
        let finite_cases = breakevens.len();
        let breakeven_median = if finite_cases == 0 {
            -1.0
        } else {
            sorted_percentile(&breakevens, 0.50)
        };
        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert(
            "g4c1_raw_ratio_c_p95".to_owned(),
            sorted_percentile(&raw_ratios_c, 0.95),
        );
        let cum_mean = if cum_evals.is_empty() {
            0.0
        } else {
            cum_evals.iter().sum::<f64>() / (cum_evals.len() as f64)
        };
        map.insert(
            "g4c1_cumulative_source_plus_target_evals_mean".to_owned(),
            cum_mean,
        );
        map.insert(
            "g4c1_breakeven_finite_cases".to_owned(),
            finite_cases as f64,
        );
        map.insert(
            "g4c1_breakeven_family_size_median".to_owned(),
            breakeven_median,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C1_CLEAN_TARGET_RATE,
        G4C1_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let universal_tail_ok = |t: &PerTaskGateResult| {
        let finite_cases = tail_val(t, "g4c1_breakeven_finite_cases");
        let med = tail_val(t, "g4c1_breakeven_family_size_median");
        let sentinel_ok = match (finite_cases, med) {
            (Some(fc), Some(m)) => {
                if fc == 0.0 {
                    m == -1.0
                } else {
                    m > 0.0
                }
            }
            _ => false,
        };
        tail_val(t, "g4c1_max_tick_diff").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c1_max_conservation_err").is_some_and(|v| v <= M4C_CONSERVATION_TOL)
            && tail_val(t, "g4c1_transfer_excess_over_max_ab_max").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c1_raw_ratio_c_max").is_some()
            && tail_val(t, "g4c1_raw_ratio_c_p95").is_some()
            && tail_val(t, "g4c1_cumulative_source_plus_target_evals_mean").is_some()
            && sentinel_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.1:Clean",
        &mut col.failures,
        |t| universal_tail_ok(t) && tail_val(t, "g4c1_raw_ratio_c_max").is_some_and(|v| v <= 1.0),
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.1:Noisy",
        &mut col.failures,
        universal_tail_ok,
    );
    if !universal_invariants_ok {
        col.failures.push(
            "G4C.1: universal equal-compute, isolation, digest, or conservation invariant failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4C.1",
        "DR #62 G4C.1: Equal Compute, Isolation & Conservation (universal 1.0 invariants; Clean=1.0, Noisy>=0.98 hindsight wake parity across 20 T4 tasks)",
        stratified,
        false,
        clean_ok && noisy_ok,
        universal_invariants_ok,
    )
}

fn evaluate_g4c2(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.2".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let max_cert_fail = ep
                    .source_a
                    .certificate_failures
                    .max(ep.source_b.as_ref().map_or(0, |sb| sb.certificate_failures))
                    .max(ep.arm_b.cert_failures)
                    .max(ep.arm_c.cert_failures);
                let max_atomic_mis = ep
                    .arm_a
                    .atomic_vs_expanded_mismatches
                    .max(ep.arm_b.atomic_vs_expanded_mismatches)
                    .max(ep.arm_c.atomic_vs_expanded_mismatches);
                let max_dag_viol = ep.arm_b.dag_violations.max(ep.arm_c.dag_violations);
                let max_alias_viol = ep
                    .arm_b
                    .register_aliasing_violations
                    .max(ep.arm_c.register_aliasing_violations);
                let max_stale = ep
                    .arm_b
                    .unretired_stale_macros
                    .max(ep.arm_c.unretired_stale_macros);
                let functional_pass = max_cert_fail == 0
                    && max_atomic_mis == 0
                    && max_dag_viol == 0
                    && max_alias_viol == 0
                    && max_stale == 0;
                let detail = format!(
                    "cert_fail={max_cert_fail}, atom_mis={max_atomic_mis}, dag={max_dag_viol}, alias={max_alias_viol}, stale={max_stale}"
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c2_max_cert_failures", max_cert_fail as f64);
                update_max_finite(tmap, "g4c2_max_atomic_mismatches", max_atomic_mis as f64);
                update_max_finite(tmap, "g4c2_max_dag_violations", max_dag_viol as f64);
                update_max_finite(
                    tmap,
                    "g4c2_max_register_aliasing_violations",
                    max_alias_viol as f64,
                );
                update_max_finite(tmap, "g4c2_max_unretired_stale_macros", max_stale as f64);
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let stratified = col.evaluate_stratified(
        None,
        G4C2_TARGET_RATE,
        G4C2_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4c2_max_cert_failures").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_atomic_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_dag_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_register_aliasing_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_unretired_stale_macros").is_some_and(|v| v == 0.0)
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.2:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.2:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let controls_ok = ctx.controls.all_passed;
    if !controls_ok {
        col.failures.push(
            "G4C.2: embedded pilot controls (M4b witness, L2 control, adv_1..6, or DR #61 tamper_1..5) failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4C.2",
        "DR #62 G4C.2: Proof Soundness, Atomic Parity, DAG & Stale-Macro Discipline (1.0/1.0 across 20 T4 tasks + embedded controls)",
        stratified,
        true,
        clean_ok && noisy_ok,
        controls_ok,
    )
}

fn is_g4c3_gated_task(task: &T4TaskPairSpec) -> bool {
    if task.family == T4Family::UnrelatedControl {
        return false;
    }
    match task.regime {
        T4Regime::Clean => !(task.family == T4Family::Level2Composite && task.width.bits() == 1),
        T4Regime::Noisy => task.width.bits() == 2,
    }
}

fn g4c3_scope_classification(task: &T4TaskPairSpec) -> (&'static str, &'static str) {
    if task.family == T4Family::Level2Composite
        && task.width.bits() == 1
        && task.regime == T4Regime::Clean
    {
        (
            "clean_k1_l2_scoped",
            "Option 1 equal-compute envelope boundary at k=1 (4.41M Arm A cap): verified via two_family_composed >= 0.90, target_kt_regret_ca < 0, delta_l_ac > 0",
        )
    } else if task.regime == T4Regime::Noisy && task.width.bits() == 1 {
        (
            "noisy_k1_capacity_floor",
            "k=1 eps=0.05 binary-channel capacity floor H_2(0.05)=0.2864 bits/tick (28.6% capacity; 59.1% across 3-input motifs) precludes positive source B>0 at k=1",
        )
    } else if task.regime == T4Regime::Clean {
        (
            "clean_gated",
            "Gated in G4C.3 Clean stratum (P_target=0.90)",
        )
    } else {
        (
            "noisy_gated",
            "Gated in G4C.3 Noisy k=2 stratum (per-task P_target=0.06, pooled CP99>=0.25)",
        )
    }
}

fn evaluate_g4c3(ctx: EvalSlice<'_>) -> (M4cGateReport, Vec<G4c3TaskPublicationRow>) {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.3".to_owned());
    let mut publication = Vec::new();
    let mut k1_clean_l2_idx: Option<usize> = None;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                if task.family == T4Family::Level2Composite
                    && task.width.bits() == 1
                    && task.regime == T4Regime::Clean
                {
                    k1_clean_l2_idx = Some(t_idx);
                }
                if !is_g4c3_gated_task(task) {
                    continue;
                }
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let functional_pass = ep.arm_c.initial_palette_size >= 1
                    && ep.arm_c.m4c.target_wake_macro_calls >= 1
                    && ep.arm_c.locked_at_end
                    && ep.strict_beat_ab;
                let detail = format!(
                    "init_pal={}, calls={}, locked_c={}, beat_ab={}, t_lock=(A:{:?},B:{:?},C:{:?})",
                    ep.arm_c.initial_palette_size,
                    ep.arm_c.m4c.target_wake_macro_calls,
                    ep.arm_c.locked_at_end,
                    ep.strict_beat_ab,
                    ep.arm_a.t_lock,
                    ep.arm_b.t_lock,
                    ep.arm_c.t_lock,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4c3_max_t_lock_c",
                    ep.arm_c.t_lock.unwrap_or(ep.horizon) as f64,
                );
                update_max_finite(
                    tmap,
                    "g4c3_max_t_lock_a",
                    ep.arm_a.t_lock.unwrap_or(ep.horizon) as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        if task.family == T4Family::UnrelatedControl {
            continue;
        }
        let eps = &ctx.outcomes_by_task[t_idx];
        let n = eps.len();
        let src_prom = eps
            .iter()
            .filter(|e| {
                e.source_a.promotions_committed >= 1
                    && e.source_b
                        .as_ref()
                        .is_none_or(|b| b.promotions_committed >= 1)
            })
            .count();
        let sprouted = eps
            .iter()
            .filter(|e| e.arm_c.m4c.macro_sprout_accepted >= 1)
            .count();
        let wake_calls = eps
            .iter()
            .filter(|e| e.arm_c.m4c.target_wake_macro_calls >= 1)
            .count();
        let a_lock = eps.iter().filter(|e| e.arm_a.locked_at_end).count();
        let b_lock = eps.iter().filter(|e| e.arm_b.locked_at_end).count();
        let c_lock = eps.iter().filter(|e| e.arm_c.locked_at_end).count();
        let beat_ab = eps.iter().filter(|e| e.strict_beat_ab).count();
        let two_fam = eps.iter().filter(|e| e.two_family_composed).count();
        let l2_prom = eps.iter().filter(|e| e.level2_promoted).count();

        let sp_ac: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_ac_ticks.map(|v| v as f64))
            .collect();
        let sp_bc: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_bc_ticks.map(|v| v as f64))
            .collect();
        let sp_ac_med = sorted_percentile(&sp_ac, 0.50);
        let sp_ac_p05 = sorted_percentile(&sp_ac, 0.05);
        let sp_bc_med = sorted_percentile(&sp_bc, 0.50);
        let sp_bc_p05 = sorted_percentile(&sp_bc, 0.05);
        let kt_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.target_kt_regret_ca).sum::<f64>() / (n as f64)
        };
        let dl_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.delta_l_ac).sum::<f64>() / (n as f64)
        };

        let (gated_stratum, scope_note) = g4c3_scope_classification(task);
        publication.push(G4c3TaskPublicationRow {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            regime: format!("{:?}", task.regime),
            gated_stratum: gated_stratum.to_owned(),
            scope_note: scope_note.to_owned(),
            seeds_total: n,
            source_promoted_episodes: src_prom,
            target_macro_sprouted_episodes: sprouted,
            target_wake_macro_calls_episodes: wake_calls,
            arm_a_locked_count: a_lock,
            arm_b_locked_count: b_lock,
            arm_c_locked_count: c_lock,
            strict_beat_ab_count: beat_ab,
            strict_beat_ab_rate: if n == 0 {
                0.0
            } else {
                beat_ab as f64 / n as f64
            },
            two_family_composed_episodes: two_fam,
            level2_promoted_episodes: l2_prom,
            speedup_ac_median_ticks: sp_ac_med,
            speedup_bc_median_ticks: sp_bc_med,
            target_kt_regret_ca_mean: kt_mean,
            delta_l_ac_mean: dl_mean,
        });

        if is_g4c3_gated_task(task) {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert("g4c3_source_promoted_episodes".to_owned(), src_prom as f64);
            map.insert(
                "g4c3_target_macro_sprouted_episodes".to_owned(),
                sprouted as f64,
            );
            map.insert("g4c3_beat_ab_episodes".to_owned(), beat_ab as f64);
            map.insert("g4c3_speedup_ac_median_ticks".to_owned(), sp_ac_med);
            map.insert("g4c3_speedup_ac_p05_ticks".to_owned(), sp_ac_p05);
            map.insert("g4c3_speedup_bc_median_ticks".to_owned(), sp_bc_med);
            map.insert("g4c3_speedup_bc_p05_ticks".to_owned(), sp_bc_p05);
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C3_CLEAN_TARGET_RATE,
        G4C3_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4c3_source_promoted_episodes").is_some()
            && tail_val(t, "g4c3_target_macro_sprouted_episodes").is_some()
            && tail_val(t, "g4c3_beat_ab_episodes").is_some()
            && tail_val(t, "g4c3_speedup_ac_median_ticks").is_some()
            && tail_val(t, "g4c3_speedup_ac_p05_ticks").is_some()
            && tail_val(t, "g4c3_speedup_bc_median_ticks").is_some()
            && tail_val(t, "g4c3_speedup_bc_p05_ticks").is_some()
            && tail_val(t, "g4c3_max_t_lock_c").is_some()
            && tail_val(t, "g4c3_max_t_lock_a").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.3:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.3:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let noisy_pooled_metric = stratified.noisy.as_ref().map_or(0.0, |st| {
        if ctx.enforce_pooled_cp {
            st.pooled_multi_bank.pooled.lower_bound_99
        } else {
            st.pooled_multi_bank.pooled.pooled_rate
        }
    });
    let noisy_pooled_ok = noisy_pooled_metric >= G4C3_NOISY_POOLED_CP99_MIN;
    if !noisy_pooled_ok {
        col.failures.push(format!(
            "G4C.3: Noisy k=2 pooled metric {:.4} < {:.4}",
            noisy_pooled_metric, G4C3_NOISY_POOLED_CP99_MIN
        ));
    }

    let k1_clean_ok = if let Some(idx) = k1_clean_l2_idx {
        let (ok, succ, tot, metric) = evaluate_single_clean_task_rate(
            &ctx.tasks[idx],
            &ctx.outcomes_by_task[idx],
            ctx.banks,
            ctx.seeds_per_bank,
            G4C3_K1_CLEAN_L2_TARGET_RATE,
            ctx.enforce_pooled_cp,
            |ep| ep.two_family_composed && ep.target_kt_regret_ca < 0.0 && ep.delta_l_ac > 0.0,
        );
        if !ok {
            col.failures.push(format!(
                "G4C.3: scoped T4:Level2Composite:k1:clean partial-lock/MDL check failed ({succ}/{tot}, metric={metric:.4} < {G4C3_K1_CLEAN_L2_TARGET_RATE})"
            ));
        }
        ok
    } else {
        col.failures
            .push("G4C.3: missing T4:Level2Composite:k1:clean".to_owned());
        false
    };

    let report = col.into_report(
        "G4C.3",
        "DR #62 G4C.3: Spontaneous Cross-Task Transfer Speedup (H8) (Clean M=7>=0.90 + k1:clean L2>=0.90; Noisy k=2 M=4>=0.06 + pooled CP99>=0.25; all 16 related cells published)",
        stratified,
        false,
        clean_ok && noisy_ok,
        noisy_pooled_ok && k1_clean_ok,
    );
    (report, publication)
}

fn evaluate_g4c4(ctx: EvalSlice<'_>) -> (M4cGateReport, Vec<G4c4ScopeRow>) {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.4".to_owned());
    let mut scope_ledger = Vec::new();
    let mut k1_clean_l2_idx: Option<usize> = None;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                if task.family != T4Family::Level2Composite {
                    continue;
                }
                if task.width.bits() == 1 && task.regime == T4Regime::Clean {
                    k1_clean_l2_idx = Some(t_idx);
                }
                if task.width.bits() != 2 {
                    continue;
                }
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let functional_pass =
                    ep.two_family_composed && ep.strict_beat_ab && ep.level2_promoted;
                let detail = format!(
                    "fams={}, beat_ab={}, l2_prom={}, depth={}, b_min={:?}",
                    ep.arm_c.active_distinct_source_families,
                    ep.strict_beat_ab,
                    ep.level2_promoted,
                    ep.arm_c.active_max_reuse_depth,
                    ep.arm_c.level2_min_net_savings_bits,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4c4_max_reuse_depth",
                    ep.arm_c.active_max_reuse_depth as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        if task.family != T4Family::Level2Composite {
            continue;
        }
        let eps = &ctx.outcomes_by_task[t_idx];
        let n = eps.len();
        let two_fam = eps.iter().filter(|e| e.two_family_composed).count();
        let l2_prom = eps.iter().filter(|e| e.level2_promoted).count();
        let beat_ab = eps.iter().filter(|e| e.strict_beat_ab).count();
        let max_depth = eps
            .iter()
            .map(|e| e.arm_c.active_max_reuse_depth)
            .max()
            .unwrap_or(0);
        let l2_min_savings = if l2_prom == 0 {
            0.0
        } else {
            eps.iter()
                .filter(|e| e.level2_promoted)
                .filter_map(|e| e.arm_c.level2_min_net_savings_bits)
                .fold(f64::INFINITY, f64::min)
        };
        let sp_ac: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_ac_ticks.map(|v| v as f64))
            .collect();
        let sp_ac_med = sorted_percentile(&sp_ac, 0.50);
        let kt_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.target_kt_regret_ca).sum::<f64>() / (n as f64)
        };
        let dl_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.delta_l_ac).sum::<f64>() / (n as f64)
        };

        let gated = task.width.bits() == 2;
        let scope_note = match (task.width.bits(), task.regime) {
            (2, T4Regime::Clean) => "Gated Clean Level-2 composition cell (P_target=0.90)",
            (2, T4Regime::Noisy) => "Gated Noisy Level-2 composition cell (P_target=0.10)",
            (1, T4Regime::Clean) => {
                "Scoped k=1 Clean L2 cell: two_family_composed>=0.90 verified; 3rd-port L2 sleep bounded by 4.41M Arm A envelope"
            }
            _ => "Scoped k=1 Noisy L2 cell: H_2(0.05)=0.2864 binary capacity floor",
        };
        scope_ledger.push(G4c4ScopeRow {
            task_id: task.id.clone(),
            width_bits: task.width.bits(),
            regime: format!("{:?}", task.regime),
            gated,
            scope_note: scope_note.to_owned(),
            seeds_total: n,
            two_family_composed_episodes: two_fam,
            level2_promoted_episodes: l2_prom,
            strict_beat_ab_count: beat_ab,
            max_reuse_depth: max_depth,
            level2_min_net_savings_bits: if l2_min_savings.is_finite() {
                l2_min_savings
            } else {
                0.0
            },
            speedup_ac_median_ticks: sp_ac_med,
            target_kt_regret_ca_mean: kt_mean,
            delta_l_ac_mean: dl_mean,
        });

        if gated {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4c4_two_family_composed_episodes".to_owned(),
                two_fam as f64,
            );
            map.insert("g4c4_level2_promoted_episodes".to_owned(), l2_prom as f64);
            map.insert(
                "g4c4_level2_min_net_savings_bits".to_owned(),
                if l2_min_savings.is_finite() {
                    l2_min_savings
                } else {
                    0.0
                },
            );
            map.insert("g4c4_speedup_ac_median_ticks".to_owned(), sp_ac_med);
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C4_CLEAN_TARGET_RATE,
        G4C4_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let tail_pred = |t: &PerTaskGateResult| {
        let l2_prom = tail_val(t, "g4c4_level2_promoted_episodes");
        let l2_b = tail_val(t, "g4c4_level2_min_net_savings_bits");
        let b_ok = match (l2_prom, l2_b) {
            (Some(p), Some(b)) if p > 0.0 => b > 0.0,
            (Some(_), Some(b)) => b == 0.0,
            _ => false,
        };
        tail_val(t, "g4c4_two_family_composed_episodes").is_some()
            && tail_val(t, "g4c4_max_reuse_depth").is_some()
            && tail_val(t, "g4c4_speedup_ac_median_ticks").is_some()
            && b_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.4:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.4:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let k1_clean_ok = if let Some(idx) = k1_clean_l2_idx {
        let (ok, succ, tot, metric) = evaluate_single_clean_task_rate(
            &ctx.tasks[idx],
            &ctx.outcomes_by_task[idx],
            ctx.banks,
            ctx.seeds_per_bank,
            G4C3_K1_CLEAN_L2_TARGET_RATE,
            ctx.enforce_pooled_cp,
            |ep| ep.two_family_composed,
        );
        if !ok {
            col.failures.push(format!(
                "G4C.4: scoped T4:Level2Composite:k1:clean two_family_composed failed ({succ}/{tot}, metric={metric:.4} < {G4C3_K1_CLEAN_L2_TARGET_RATE})"
            ));
        }
        ok
    } else {
        col.failures
            .push("G4C.4: missing T4:Level2Composite:k1:clean".to_owned());
        false
    };

    let report = col.into_report(
        "G4C.4",
        "DR #62 G4C.4: Level-2 Cross-Family Composition (H8, §3.2) (k2 Clean>=0.90, k2 Noisy>=0.10, k1:clean two_family_composed>=0.90; all 4 L2 cells published)",
        stratified,
        false,
        clean_ok && noisy_ok,
        k1_clean_ok,
    );
    (report, scope_ledger)
}

fn retired_if_populated(arm: &TransferArmOutcome) -> bool {
    arm.initial_palette_size == 0 || arm.unrelated_entries_retired
}

fn evaluate_g4c5(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.5".to_owned());
    let mut universal_nonneg_mdl_ok = true;
    let mut unrelated_k2_noisy_arm_b_retired = 0usize;
    let mut unrelated_k2_noisy_total = 0usize;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let nonneg_mdl = ep.arm_a.common_stream_nonneg_mdl
                    && ep.arm_b.common_stream_nonneg_mdl
                    && ep.arm_c.common_stream_nonneg_mdl;
                if !nonneg_mdl {
                    universal_nonneg_mdl_ok = false;
                }
                let is_unrel = task.family == T4Family::UnrelatedControl;
                if is_unrel && task.width.bits() == 2 && task.regime == T4Regime::Noisy {
                    unrelated_k2_noisy_total += 1;
                    if ep.arm_b_unrelated_retired {
                        unrelated_k2_noisy_arm_b_retired += 1;
                    }
                }
                let functional_pass = match task.regime {
                    T4Regime::Clean => {
                        nonneg_mdl
                            && ep.target_kt_regret_ca <= M4C_MDL_ZERO_GUARD
                            && ep.arm_c_t_lock_regression == 0
                            && (!is_unrel
                                || (retired_if_populated(&ep.arm_b)
                                    && retired_if_populated(&ep.arm_c)
                                    && ep.arm_b.initial_palette_size >= 1
                                    && ep.arm_c.initial_palette_size >= 1))
                    }
                    T4Regime::Noisy => {
                        nonneg_mdl
                            && ep.target_kt_regret_ca <= G4C5_NOISY_KT_REGRET_TOL
                            && ep.arm_c_t_lock_regression <= G4C5_NOISY_MAX_LOCK_REGRESSION_TICKS
                            && (!is_unrel
                                || (retired_if_populated(&ep.arm_b)
                                    && retired_if_populated(&ep.arm_c)))
                    }
                };
                let detail = format!(
                    "nonneg={nonneg_mdl}, reg_ca={:.5}, t_reg_c={}, ret_b={}, ret_c={}",
                    ep.target_kt_regret_ca,
                    ep.arm_c_t_lock_regression,
                    ep.arm_b_unrelated_retired,
                    ep.arm_c_unrelated_retired,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c5_regret_ca_max", ep.target_kt_regret_ca);
                update_max_finite(
                    tmap,
                    "g4c5_unrelated_max_t_lock_regression",
                    ep.arm_b_t_lock_regression.max(ep.arm_c_t_lock_regression) as f64,
                );
                update_max_finite(
                    tmap,
                    "g4c5_final_palette_size_max",
                    ep.arm_b.final_palette_size.max(ep.arm_c.final_palette_size) as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut noisy_regrets = Vec::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let eps = &ctx.outcomes_by_task[t_idx];
        let regrets: Vec<f64> = eps.iter().map(|e| e.target_kt_regret_ca).collect();
        if task.regime == T4Regime::Noisy {
            noisy_regrets.extend_from_slice(&regrets);
        }
        let deltas: Vec<f64> = eps.iter().map(|e| e.delta_l_ac).collect();
        let b_ret = eps.iter().filter(|e| e.arm_b_unrelated_retired).count();
        let c_ret = eps.iter().filter(|e| e.arm_c_unrelated_retired).count();
        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert(
            "g4c5_regret_ca_p95".to_owned(),
            sorted_percentile(&regrets, 0.95),
        );
        map.insert(
            "g4c5_delta_l_ac_p05".to_owned(),
            sorted_percentile(&deltas, 0.05),
        );
        map.insert("g4c5_arm_b_retired_episodes".to_owned(), b_ret as f64);
        map.insert("g4c5_arm_c_retired_episodes".to_owned(), c_ret as f64);
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C5_CLEAN_TARGET_RATE,
        G4C5_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let common_tail = |t: &PerTaskGateResult| {
        tail_val(t, "g4c5_regret_ca_max").is_some()
            && tail_val(t, "g4c5_regret_ca_p95").is_some()
            && tail_val(t, "g4c5_delta_l_ac_p05").is_some()
            && tail_val(t, "g4c5_arm_b_retired_episodes").is_some()
            && tail_val(t, "g4c5_arm_c_retired_episodes").is_some()
            && tail_val(t, "g4c5_unrelated_max_t_lock_regression").is_some()
            && tail_val(t, "g4c5_final_palette_size_max").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.5:Clean",
        &mut col.failures,
        common_tail,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.5:Noisy",
        &mut col.failures,
        common_tail,
    );
    let noisy_stratum_p95 = sorted_percentile(&noisy_regrets, 0.95);
    let noisy_stratum_p95_ok =
        noisy_regrets.is_empty() || noisy_stratum_p95 <= G4C5_NOISY_KT_REGRET_TOL;
    if !noisy_stratum_p95_ok {
        col.failures.push(format!(
            "G4C.5: Noisy stratum g4c5_regret_ca_p95 {noisy_stratum_p95:.5} > {G4C5_NOISY_KT_REGRET_TOL}"
        ));
    }

    let unrel_rate = if unrelated_k2_noisy_total == 0 {
        0.0
    } else {
        unrelated_k2_noisy_arm_b_retired as f64 / unrelated_k2_noisy_total as f64
    };
    let unrel_ok =
        unrelated_k2_noisy_total > 0 && unrel_rate >= G4C5_UNRELATED_K2_NOISY_ARM_B_RETIRE_MIN;
    if !unrel_ok {
        col.failures.push(format!(
            "G4C.5: UnrelatedControl:k2:noisy unconditional Arm B retirement rate {unrelated_k2_noisy_arm_b_retired}/{unrelated_k2_noisy_total} ({unrel_rate:.4}) < {G4C5_UNRELATED_K2_NOISY_ARM_B_RETIRE_MIN}"
        ));
    }
    if !universal_nonneg_mdl_ok {
        col.failures
            .push("G4C.5: universal common_stream_nonneg_mdl invariant failed".to_owned());
    }

    col.into_report(
        "G4C.5",
        "DR #62 G4C.5: Common-Stream Non-Inferiority & Palette Retirement (§4.4) (universal nonneg_mdl=1.0; Clean>=0.93, Noisy>=0.90, Noisy stratum regret_ca_p95<=0.05, UnrelatedControl:k2:noisy Arm B ret>=0.90)",
        stratified,
        false,
        clean_ok && noisy_ok,
        universal_nonneg_mdl_ok && unrel_ok && noisy_stratum_p95_ok,
    )
}

fn export_first_level2_witness(
    tasks: &[T4TaskPairSpec],
    outcomes_by_task: &[Vec<&PairedTransferCaseOutcome>],
    source_cache: &BTreeMap<SourceCacheKey, crate::harness::transfer_runner::HoistedSourceEntry>,
    path: &Path,
) -> Result<String, String> {
    let (l2_idx, l2_task) = tasks
        .iter()
        .enumerate()
        .find(|(_, t)| t.id == "T4:Level2Composite:k2:clean")
        .ok_or_else(|| "T4:Level2Composite:k2:clean missing from t4_task_registry".to_owned())?;
    let ep = outcomes_by_task[l2_idx]
        .iter()
        .copied()
        .find(|e| e.level2_promoted && e.arm_c.cliff.sprout_blocked_max_nodes == 0)
        .ok_or_else(|| {
            "no verified Level-2 promotion found on T4:Level2Composite:k2:clean for --witness-out"
                .to_owned()
        })?;

    let spec = l2_task
        .target
        .to_clean_finite_state_spec()
        .map_err(|e| format!("valid clean FiniteStateSpec for Level2 witness: {e:?}"))?;
    let oracle = PortLanguageOracle::from_clean_spec(&spec);
    let common_stream =
        build_common_eval_stream(&l2_task.target, ep.seed, COMMON_EVAL_WINDOW_TICKS);

    let src_a = &source_cache[&(
        l2_task.source_a.source_id.clone(),
        l2_task.width.bits(),
        l2_task.regime,
        ep.seed,
    )];
    let src_b = l2_task.source_b.as_ref().map(|sb| {
        &source_cache[&(
            sb.source_id.clone(),
            l2_task.width.bits(),
            l2_task.regime,
            ep.seed,
        )]
    });
    let mut merged_initial = src_a.library.clone();
    if let Some(sb) = src_b {
        merged_initial
            .merge_from(&sb.library)
            .map_err(|e| format!("merging source libraries for Level-2 witness: {e}"))?;
    }
    let cap_c = ep
        .arm_a
        .raw_total_node_evals
        .max(ep.arm_b.raw_total_node_evals);
    let detailed = run_transferred_target_arm_detailed(
        &l2_task.target,
        &spec,
        &oracle,
        &common_stream,
        ep.seed,
        merged_initial.clone(),
        cap_c,
    );

    verify_axiom_library(&detailed.final_library, ProofBudget::default())
        .map_err(|e| format!("witness final_library verification failed: {e}"))?;
    let arch = detailed
        .promotion_archives
        .iter()
        .find(|a| {
            detailed
                .final_library
                .entries
                .get(a.palette_macro_id)
                .is_some_and(|e| e.reuse_depth >= 2)
                && a.gate3_mdl_ledger.savings_b_bits > 0.0
        })
        .cloned()
        .ok_or_else(|| "replay did not produce a Level-2 PromotionArchive".to_owned())?;

    for cert in &arch.certificates {
        let (out, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
        if !out.is_proven() {
            return Err(format!(
                "witness certificate failed independent check: {out:?}"
            ));
        }
    }
    let expanded = crate::metrics::expand_macros_to_primitives(&arch.promoted_palette_circuit)
        .map_err(|e| format!("witness promoted_palette_circuit expansion failed: {e}"))?;
    if expanded != arch.expanded_after_circuit {
        return Err("witness expanded_after_circuit disagrees with macro expansion".to_owned());
    }
    arch.expanded_after_circuit
        .compile()
        .map_err(|e| format!("witness expanded_after_circuit compile failed: {e}"))?;
    verify_palette_circuit_disjoint_call_registers(&arch.promoted_palette_circuit)
        .map_err(|e| format!("witness disjoint call register check failed: {e}"))?;
    if !(arch.gate3_mdl_ledger.savings_b_bits > 0.0
        && arch.gate3_mdl_ledger.savings_b_bits.is_finite()
        && arch.gate3_mdl_ledger.data_terms_invariant)
    {
        return Err(format!(
            "witness MDL ledger invalid: {:?}",
            arch.gate3_mdl_ledger
        ));
    }

    let entry = &detailed.final_library.entries[arch.palette_macro_id];
    let active_fams = detailed.final_library.active_distinct_source_families();
    if entry.reuse_depth < 2 || active_fams < 2 {
        return Err(format!(
            "witness lacks Level-2 cross-family depth: reuse_depth={}, active_fams={active_fams}",
            entry.reuse_depth
        ));
    }
    let witness = M4cLevel2WitnessExport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        task_id: l2_task.id.clone(),
        seed: ep.seed,
        source_a_id: l2_task.source_a.source_id.clone(),
        source_b_id: l2_task.source_b.as_ref().map(|b| b.source_id.clone()),
        source_a_library: src_a.library.clone(),
        source_b_library: src_b.map(|b| b.library.clone()),
        merged_initial_library: merged_initial,
        final_library: detailed.final_library.clone(),
        level2_macro_def: entry.def.clone(),
        reuse_depth: entry.reuse_depth,
        active_distinct_source_families: detailed.final_library.active_distinct_source_families(),
        net_savings_bits: arch.gate3_mdl_ledger.savings_b_bits,
        certificates: arch.certificates.clone(),
        promotion_archive: arch,
        t_lock_arm_a: ep.arm_a.t_lock,
        t_lock_arm_b: ep.arm_b.t_lock,
        t_lock_arm_c: ep.arm_c.t_lock,
        speedup_ac_ticks: ep.speedup_ac_ticks,
    };

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating witness parent dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&witness)
        .map_err(|e| format!("failed serializing Level-2 witness: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("failed writing Level-2 witness: {e}"))?;
    Ok(path.display().to_string())
}

/// Runs Milestone M4c confirmatory verification (`G4C.1`–`G4C.5`) across `banks` consecutive
/// seed banks of `seeds` seeds each starting at `seed_offset`.
///
/// # Errors
///
/// Returns an error if `banks == 0`, `seeds == 0`, `banks * seeds` overflows, or the seed range
/// violates closed holdout isolation or M4c single-shot `--holdout` governance.
pub fn run_verify_m4c(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
) -> Result<M4cVerificationReport, String> {
    run_verify_m4c_with_witness(seed_offset, seeds, banks, allow_holdout, threads, None)
}

/// Runs Milestone M4c confirmatory verification (`G4C.1`–`G4C.5`) with optional `--witness-out`.
///
/// # Errors
///
/// Returns an error on invalid seed/bank ranges, holdout violations, or witness export failure.
pub fn run_verify_m4c_with_witness(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
    threads: Option<usize>,
    witness_out: Option<&Path>,
) -> Result<M4cVerificationReport, String> {
    check_verify_m4c_seed_range(seed_offset, seeds, banks, allow_holdout)?;
    let total_seeds = banks
        .checked_mul(seeds)
        .ok_or_else(|| "total seeds (banks * seeds) overflowed".to_owned())?;

    let tasks = t4_task_registry();
    let (source_cache, outcomes, threads_used, wall_clock_seconds) =
        run_t4_seed_batch_with_threads(&tasks, seed_offset, total_seeds, threads);
    let controls = run_m4c_embedded_controls();

    let (task_summaries, _) = summarize_and_trace("verify-m4c", &outcomes);

    let mut outcomes_by_task: Vec<Vec<&PairedTransferCaseOutcome>> =
        vec![Vec::with_capacity(total_seeds); tasks.len()];
    let task_index: BTreeMap<&str, usize> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    for ep in &outcomes {
        if let Some(&idx) = task_index.get(ep.task_id.as_str()) {
            outcomes_by_task[idx].push(ep);
        }
    }

    let enforce_pooled_cp = banks > 1;
    let runtime_projection = build_runtime_projection(total_seeds, wall_clock_seconds);
    let ctx = EvalSlice {
        tasks: &tasks,
        outcomes_by_task: &outcomes_by_task,
        controls: &controls,
        banks,
        seeds_per_bank: seeds,
        enforce_pooled_cp,
    };

    let g1 = evaluate_g4c1(ctx);
    let g2 = evaluate_g4c2(ctx);
    let (g3, g4c3_all_task_publication) = evaluate_g4c3(ctx);
    let (g4, g4c4_scope_ledger) = evaluate_g4c4(ctx);
    let g5 = evaluate_g4c5(ctx);

    let mut total_cliff = CliffCountersSummary::default();
    let mut total_excluded = 0usize;
    for ep in &outcomes {
        let cliff = max_cliff_episode(ep);
        total_cliff.accumulate(&cliff);
        if cliff.guardrail_bound() {
            total_excluded += 1;
        }
    }

    let gates = vec![g1, g2, g3, g4, g5];
    let gate_excluded: usize = gates.iter().map(|g| g.excluded_cases).sum();
    let excluded_cases = total_excluded.max(gate_excluded);
    let overall_passed = gates.iter().all(|g| g.passed)
        && excluded_cases == 0
        && total_cliff.sprout_blocked_max_nodes == 0
        && controls.all_passed;

    let level2_witness_exported = if let Some(path) = witness_out {
        Some(export_first_level2_witness(
            &tasks,
            &outcomes_by_task,
            &source_cache,
            path,
        )?)
    } else {
        None
    };

    Ok(M4cVerificationReport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        axiom_set_version: AXIOM_SET_VERSION.to_owned(),
        work_rates: ConsolidationWorkRates::canonical_v1(),
        common_eval_warmup_ticks: COMMON_EVAL_WARMUP_TICKS,
        common_eval_window_ticks: COMMON_EVAL_WINDOW_TICKS,
        seed_offset,
        seeds_per_bank: seeds,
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
        g4c3_all_task_publication,
        g4c4_scope_ledger,
        task_summaries,
        controls,
        level2_witness_exported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::t4_tasks::T4SourceCensusOutcome;
    use crate::harness::transfer_runner::CommonHorizonScore;
    use crate::structural::learner::M4cTelemetry;
    use crate::verify_m4c::controls::M4cControlCheck;

    fn mock_controls_ok() -> M4cControlsSummary {
        let ok = |id: &str| M4cControlCheck {
            id: id.to_owned(),
            description: "ok".to_owned(),
            passed: true,
            detail: "ok".to_owned(),
        };
        M4cControlsSummary {
            all_passed: true,
            m4b_witness_control: ok("m4b"),
            level2_composition_control: ok("l2"),
            adversarial_rejections: (1..=6).map(|i| ok(&format!("adv_{i}"))).collect(),
            dr61_tamper_checks: (1..=5).map(|i| ok(&format!("tamper_{i}"))).collect(),
        }
    }

    fn mock_arm(
        horizon: u64,
        raw_evals: u64,
        t_lock: Option<u64>,
        kt_bits: f64,
        l_tot: f64,
    ) -> TransferArmOutcome {
        let h_score = CommonHorizonScore {
            horizon: 256,
            l_palette_bits: 16.0,
            l_circuit_given_palette_bits: l_tot - 16.0,
            l_facts_given_circuit_bits: 0.0,
            l_corroboration_given_circuit_bits: 0.0,
            l_total_bits: l_tot,
            target_kt_bits: kt_bits,
            target_clean_zero_error: true,
            atomic_vs_expanded_mismatches: 0,
        };
        TransferArmOutcome {
            ticks_total: horizon,
            raw_total_node_evals: raw_evals,
            consolidation_node_evals: 0,
            t_lock,
            locked_at_end: t_lock.is_some(),
            conservation_err: 1e-14,
            cliff: CliffCountersSummary::default(),
            guardrail_bound: false,
            consolidation_budget_exhausted: 0,
            m4c: M4cTelemetry::default(),
            promotions_committed: 0,
            cert_failures: 0,
            atomic_vs_expanded_mismatches: 0,
            dag_violations: 0,
            register_aliasing_violations: 0,
            unretired_stale_macros: 0,
            initial_palette_size: 1,
            final_palette_size: 1,
            active_distinct_source_families: 1,
            active_max_reuse_depth: 1,
            level2_min_net_savings_bits: None,
            unrelated_entries_retired: false,
            common_digest: "ok".to_owned(),
            common_horizons: [h_score; 3],
            common_stream_nonneg_mdl: true,
        }
    }

    fn mock_case(task: &T4TaskPairSpec, seed: u64, l2_promote: bool) -> PairedTransferCaseOutcome {
        let mut arm_a = mock_arm(task.target.horizon, 10_000, Some(2_000), 10.0, 200.0);
        arm_a.initial_palette_size = 0;
        arm_a.final_palette_size = 0;
        let mut arm_b = mock_arm(task.target.horizon, 9_500, Some(2_000), 10.0, 200.0);
        arm_b.unrelated_entries_retired = task.family == T4Family::UnrelatedControl;
        let mut arm_c = mock_arm(task.target.horizon, 9_000, Some(1_000), 8.0, 150.0);
        arm_c.m4c.macro_sprout_accepted = 1;
        arm_c.m4c.target_wake_macro_calls = 4;
        arm_c.unrelated_entries_retired = task.family == T4Family::UnrelatedControl;
        if task.family == T4Family::Level2Composite {
            arm_c.active_distinct_source_families = 2;
            if l2_promote && task.width.bits() == 2 {
                arm_c.m4c.level2_promotions_committed = 1;
                arm_c.active_max_reuse_depth = 2;
                arm_c.level2_min_net_savings_bits = Some(12.5);
            }
        }
        PairedTransferCaseOutcome {
            task_id: task.id.clone(),
            family: task.family,
            width_bits: task.width.bits(),
            regime: task.regime,
            seed,
            horizon: task.target.horizon,
            source_a: T4SourceCensusOutcome {
                source_id: task.source_a.source_id.clone(),
                task_id: task.source_a.id.clone(),
                width_bits: task.width.bits(),
                regime: task.regime,
                seed,
                source_promotion: None,
                promotions_committed: 1,
                archive_arities: vec![(1, 1)],
                consolidation_budget_exhausted: 0,
                consolidation_node_evals: 100,
                wake_total_node_evals: 500,
                raw_total_node_evals: 500,
                sleep_segments_executed: 1,
                cliff: CliffCountersSummary::default(),
                juvenile_ticks_configured: 128,
                w_diag_configured: 64,
                cones_rejected_markov_blanket: 0,
                certificate_failures: 0,
                palette_entries_count: 1,
            },
            source_b: None,
            arm_b_sources: None,
            arm_a,
            arm_b,
            arm_c,
            max_tick_diff: 0,
            raw_ratio_b: 0.95,
            raw_ratio_c: 0.90,
            transfer_excess_over_max_ab: 0,
            zero_subsidy_contained: true,
            hindsight_wake_parity_ok: true,
            cumulative_source_plus_target_evals: 9_500,
            breakeven_family_size: Some(0.5),
            common_stream_digest_identical: true,
            speedup_ac_ticks: Some(1_000),
            speedup_bc_ticks: Some(1_000),
            strict_beat_ab: task.family != T4Family::UnrelatedControl,
            target_kt_regret_ca: -2.0,
            delta_l_ac: 50.0,
            two_family_composed: task.family == T4Family::Level2Composite,
            level2_promoted: l2_promote
                && task.family == T4Family::Level2Composite
                && task.width.bits() == 2,
            arm_b_unrelated_retired: task.family == T4Family::UnrelatedControl,
            arm_c_unrelated_retired: task.family == T4Family::UnrelatedControl,
            arm_b_t_lock_regression: 0,
            arm_c_t_lock_regression: 0,
        }
    }

    #[test]
    fn verify_m4c_holdout_guard_enforces_exact_single_shot_and_closes_prior_ranges() {
        assert!(check_verify_m4c_seed_range(0, 20, 1, false).is_ok());
        assert!(check_verify_m4c_seed_range(3_200, 20, 10, false).is_ok());
        // DR #63: consumed confirmation and single-shot holdout banks are permanently closed.
        assert!(check_verify_m4c_seed_range(20_600, 20, 5, false).is_err());
        assert!(check_verify_m4c_seed_range(60_200, 20, 5, false).is_err());
        assert!(check_verify_m4c_seed_range(60_200, 20, 5, true).is_err());
        // Partial / shifted / mismatched --holdout calls must be rejected.
        assert!(check_verify_m4c_seed_range(60_200, 20, 1, true).is_err());
        assert!(check_verify_m4c_seed_range(60_200, 10, 5, true).is_err());
        assert!(check_verify_m4c_seed_range(60_201, 20, 5, true).is_err());
        assert!(check_verify_m4c_seed_range(0, 20, 5, true).is_err());
        // Closed M1-M4b ranges unconditionally rejected even with --holdout.
        for closed in [
            10_000, 20_300, 20_400, 20_500, 20_600, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
            60_200,
        ] {
            assert!(check_verify_m4c_seed_range(closed, 20, 1, false).is_err());
            assert!(check_verify_m4c_seed_range(closed, 20, 1, true).is_err());
        }
    }

    #[test]
    fn verify_m4c_gates_pass_on_clean_mock_and_reject_zero_l2_savings_or_g4c1_violation() {
        let tasks = t4_task_registry();
        let controls = mock_controls_ok();
        let owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
            .iter()
            .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
            .collect();
        let refs: Vec<Vec<&PairedTransferCaseOutcome>> =
            owned.iter().map(|row| row.iter().collect()).collect();
        let ctx = EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &refs,
            controls: &controls,
            banks: 5,
            seeds_per_bank: 20,
            enforce_pooled_cp: true,
        };

        let g1 = evaluate_g4c1(ctx);
        let g2 = evaluate_g4c2(ctx);
        let (g3, pub3) = evaluate_g4c3(ctx);
        let (g4, pub4) = evaluate_g4c4(ctx);
        let g5 = evaluate_g4c5(ctx);
        assert!(g1.passed, "{:?}", g1.failures);
        assert!(g2.passed, "{:?}", g2.failures);
        assert!(g3.passed, "{:?}", g3.failures);
        assert!(g4.passed, "{:?}", g4.failures);
        assert!(g5.passed, "{:?}", g5.failures);
        assert_eq!(pub3.len(), 16);
        assert_eq!(pub4.len(), 4);

        // Violation on universal common_stream_nonneg_mdl must fail G4C.5 even if rate >= 0.93.
        let mut bad_owned = owned.clone();
        bad_owned[0][0].arm_c.common_stream_nonneg_mdl = false;
        let bad_refs: Vec<Vec<&PairedTransferCaseOutcome>> =
            bad_owned.iter().map(|row| row.iter().collect()).collect();
        let bad_ctx = EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &bad_refs,
            controls: &controls,
            banks: 5,
            seeds_per_bank: 20,
            enforce_pooled_cp: true,
        };
        let bad_g5 = evaluate_g4c5(bad_ctx);
        assert!(!bad_g5.passed);
    }

    #[test]
    fn verify_g4c5_enforces_pooled_noisy_stratum_p95_without_false_per_task_cliff() {
        let tasks = t4_task_registry();
        let controls = mock_controls_ok();
        let noisy_indices: Vec<usize> = tasks
            .iter()
            .enumerate()
            .filter_map(|(idx, t)| (t.regime == T4Regime::Noisy).then_some(idx))
            .collect();
        assert_eq!(noisy_indices.len(), 10);

        // Single Noisy task with 7/100 (7%) regret_ca = 0.06 (> 0.05) passes per-task FWER
        // (93/100 >= 0.90) and keeps pooled Noisy-stratum p95 <= 0.05 (7/1000 = 0.7%).
        let mut single_task_cliff_owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
            .iter()
            .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
            .collect();
        let first_noisy = noisy_indices[0];
        // Spread 7 failures across all 5 banks (2, 2, 1, 1, 1) so bank homogeneity passes.
        for seed_idx in [0, 1, 20, 21, 40, 60, 80] {
            single_task_cliff_owned[first_noisy][seed_idx].target_kt_regret_ca = 0.06;
        }
        let single_refs: Vec<Vec<&PairedTransferCaseOutcome>> = single_task_cliff_owned
            .iter()
            .map(|row| row.iter().collect())
            .collect();
        let single_ctx = EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &single_refs,
            controls: &controls,
            banks: 5,
            seeds_per_bank: 20,
            enforce_pooled_cp: true,
        };
        let single_g5 = evaluate_g4c5(single_ctx);
        assert!(single_g5.passed, "{:?}", single_g5.failures);

        // 6/100 episodes per Noisy task at regret_ca = 0.06 (60/1000 = 6% pooled) still passes
        // per-task FWER (94/100 >= 0.90) but breaches pooled Noisy-stratum p95 <= 0.05.
        let mut pooled_breach_owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
            .iter()
            .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
            .collect();
        for &idx in &noisy_indices {
            for seed_idx in [0, 20, 21, 40, 60, 80] {
                pooled_breach_owned[idx][seed_idx].target_kt_regret_ca = 0.06;
            }
        }
        let pooled_refs: Vec<Vec<&PairedTransferCaseOutcome>> = pooled_breach_owned
            .iter()
            .map(|row| row.iter().collect())
            .collect();
        let pooled_ctx = EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &pooled_refs,
            controls: &controls,
            banks: 5,
            seeds_per_bank: 20,
            enforce_pooled_cp: true,
        };
        let pooled_g5 = evaluate_g4c5(pooled_ctx);
        assert!(!pooled_g5.passed);
        assert!(
            pooled_g5
                .failures
                .iter()
                .any(|f| f.contains("Noisy stratum g4c5_regret_ca_p95")),
            "{:?}",
            pooled_g5.failures
        );
    }
}
