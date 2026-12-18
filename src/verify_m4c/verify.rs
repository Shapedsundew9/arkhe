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
    /// Independent forward-only Rule-5 audit; retained gate verdicts above are unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_accounting_audit: Option<crate::harness::transfer_runner::SourceAccountingAudit>,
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

#[path = "gates.rs"]
mod gates;

use gates::{EvalSlice, evaluate_g4c1, evaluate_g4c2, evaluate_g4c3, evaluate_g4c4, evaluate_g4c5};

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

    let src_a = &source_cache[&SourceCacheKey::from_subtask(&l2_task.source_a, ep.seed)];
    let src_b = l2_task
        .source_b
        .as_ref()
        .map(|sb| &source_cache[&SourceCacheKey::from_subtask(sb, ep.seed)]);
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
    let source_accounting_audit =
        crate::harness::transfer_runner::audit_source_accounting(&tasks, &source_cache, &outcomes);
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
        source_accounting_audit: Some(source_accounting_audit),
        level2_witness_exported,
    })
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
