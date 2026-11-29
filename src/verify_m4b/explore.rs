//! M4b paired A/B/C episodes, synchronised common-stream evaluation, conservative logical-work
//! metering (`G4B.1`), and finite Option D tail characterisation for the retained verifier.
//!
//! Runs paired 3-arm episodes over the 16 M4a spontaneous (`SP`) tasks cleanly separated into
//! `clean_sp`, `noisy_sp`, `fault_stress_clean`, and `fault_stress_noisy`, plus positive/negative
//! controls strictly outside SP denominators:
//! - Arm `A`: Wake-only (`SleepSchedule::None`)
//! - Arm `B`: Canonical `S-A` (`SleepSchedule::ConsistencyOnly`, `consolidation_enabled = false`)
//! - Arm `C`: Canonical `S-A` (`SleepSchedule::ConsistencyOnly`, `consolidation_enabled = true`,
//!   all explorer, probe, proof-checker, and §4.3 promotion work conservatively debited from
//!   `A`'s wake node-evaluation allowance)

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::env::FiniteStateSpec;
use crate::harness::bank_exec::run_task_seed_banks;
pub use crate::harness::bank_exec::{
    ExploreRuntimeProjection, PHASE3_RUNTIME_GATE_200_SEEDS_MAX_SECONDS,
};
use crate::harness::oracle::PortLanguageOracle;
#[cfg(test)]
pub(crate) use crate::harness::paired_runner::{
    ArmOutcome, FrozenCommonHorizonEval, FrozenHistoricalEval, archive_state_map_counts_ok,
};
pub use crate::harness::paired_runner::{
    COMMON_EVAL_HORIZONS, COMMON_EVAL_WARMUP_TICKS, COMMON_EVAL_WINDOW_TICKS,
};
pub(crate) use crate::harness::paired_runner::{
    CONSERVATION_TOL, PairedEpisodeOutcome, run_paired_episode,
};
use crate::harness::tasks::{
    M4aRegime, M4aTaskFamily, M4aTaskKind, M4aTaskSpec, m4a0_task_registry,
};
use crate::stats::{update_max_finite, update_min_finite};
use crate::structural::ConsolidationTelemetry;
use crate::verify_m4b::controls::{ControlsSuiteReport, run_phase1_controls};
use crate::verify_m4b::pilot::{
    AdversarialRejectionRow, PilotControlSummary, run_adversarial_rejection_checks,
    run_combinational_positive_control,
};

/// Finite descriptive distribution summary (`Option D`, zero `NaN`/`Infinity`/`null`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExploreDistributionStats {
    pub count: usize,
    pub mean: f64,
    pub std_dev: f64,
    pub min: f64,
    pub p05: f64,
    pub median: f64,
    pub p95: f64,
    pub max: f64,
}

fn linear_quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let idx = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    let frac = idx - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

pub(crate) fn summarize_finite(values: &[f64]) -> Option<ExploreDistributionStats> {
    let mut finite: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return None;
    }
    finite.sort_by(f64::total_cmp);
    let count = finite.len();
    let mean = finite.iter().sum::<f64>() / (count as f64);
    let std_dev = if count > 1 {
        let var = finite
            .iter()
            .map(|&v| {
                let d = v - mean;
                d * d
            })
            .sum::<f64>()
            / ((count - 1) as f64);
        var.sqrt()
    } else {
        0.0
    };
    let stats = ExploreDistributionStats {
        count,
        mean,
        std_dev,
        min: finite[0],
        p05: linear_quantile(&finite, 0.05),
        median: linear_quantile(&finite, 0.50),
        p95: linear_quantile(&finite, 0.95),
        max: finite[count - 1],
    };
    assert!(
        stats.mean.is_finite()
            && stats.std_dev.is_finite()
            && stats.min.is_finite()
            && stats.p05.is_finite()
            && stats.median.is_finite()
            && stats.p95.is_finite()
            && stats.max.is_finite(),
        "Option D summary must remain strictly finite"
    );
    Some(stats)
}

pub(crate) fn summarize_finite_or_zero(values: &[f64]) -> ExploreDistributionStats {
    summarize_finite(values).unwrap_or(ExploreDistributionStats {
        count: 0,
        mean: 0.0,
        std_dev: 0.0,
        min: 0.0,
        p05: 0.0,
        median: 0.0,
        p95: 0.0,
        max: 0.0,
    })
}

pub(crate) fn record_stats_into_tail_map(
    tail: &mut BTreeMap<String, f64>,
    prefix: &str,
    stats: &ExploreDistributionStats,
) {
    update_min_finite(tail, &format!("{prefix}_min"), stats.min);
    update_min_finite(tail, &format!("{prefix}_p05"), stats.p05);
    update_max_finite(tail, &format!("{prefix}_median"), stats.median);
    update_max_finite(tail, &format!("{prefix}_mean"), stats.mean);
    update_max_finite(tail, &format!("{prefix}_p95"), stats.p95);
    update_max_finite(tail, &format!("{prefix}_max"), stats.max);
}

/// Option D finite G4B.1 accounting, compute parity, logical work breakdown, & isolation metrics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4b1AccountingTaskSummary {
    pub raw_parity_pass_episodes: usize,
    pub max_tick_diff: u64,
    pub raw_ratio_b: ExploreDistributionStats,
    pub raw_ratio_c: ExploreDistributionStats,
    pub hist_ratio_b: ExploreDistributionStats,
    pub hist_ratio_c: ExploreDistributionStats,
    pub raw_eval_diff_c_max: i64,
    pub wake_total_node_evals_mean: f64,
    pub arm_c_raw_total_node_evals_mean: f64,
    pub arm_c_live_step_evals_mean: f64,
    pub arm_c_replay_evals_mean: f64,
    pub arm_c_sensitivity_evals_mean: f64,
    pub arm_c_consolidation_evals_mean: f64,
    pub arm_c_consolidation_evals_p95: f64,
    pub arm_c_consolidation_evals_max: u64,
    pub consolidation_budget_exhausted_episodes: usize,
    pub consolidation_budget_exhausted_total: u64,
    pub max_conservation_err: f64,
    pub conservation_violations: usize,
    pub i2_violations: usize,
    pub i6_violations: usize,
    pub i7_violations: usize,
    pub guardrail_bound_cases: usize,
    pub p95_facts_forgone_b: f64,
    pub p95_facts_forgone_c: f64,
    pub max_facts_forgone_c: u64,
    pub raw_ops_totals_c: ConsolidationRawOpsTotals,
}

/// Raw operation & charged node-eval subtotals accumulated across all Arm C episodes in a task/stratum.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsolidationRawOpsTotals {
    pub cones_seeded: usize,
    pub cone_subsets_visited: u64,
    pub cone_extracted_nodes: u64,
    pub compositions_attempted: usize,
    pub compositions_inserted: usize,
    pub matches_attempted: usize,
    pub matches_applied: usize,
    pub egraph_insertions: usize,
    pub egraph_unions: usize,
    pub extractions: usize,
    pub semantic_joins_attempted: usize,
    pub semantic_joins_verified: usize,
    pub semantic_probe_ticks_total: u64,
    pub semantic_probe_node_steps: u64,
    pub proof_checker_node_steps: u64,
    pub extraction_graph_ops: u64,
    pub live_state_search_node_steps: u64,
    pub mdl_replay_node_steps: u64,
    pub gate_check_graph_ops: u64,
    pub charged_cone_seeding_evals: u64,
    pub charged_egraph_rewrite_evals: u64,
    pub charged_semantic_probe_evals: u64,
    pub charged_proof_checker_evals: u64,
    pub charged_extraction_mdl_evals: u64,
}

impl ConsolidationRawOpsTotals {
    fn accumulate(&mut self, c: &ConsolidationTelemetry) {
        self.cones_seeded += c.explorer.cones_seeded;
        self.cone_subsets_visited += c.explorer.cone_subsets_visited;
        self.cone_extracted_nodes += c.explorer.cone_extracted_nodes;
        self.compositions_attempted += c.explorer.compositions_attempted;
        self.compositions_inserted += c.explorer.compositions_inserted;
        self.matches_attempted += c.explorer.matches_attempted;
        self.matches_applied += c.explorer.matches_applied;
        self.egraph_insertions += c.explorer.egraph_insertions;
        self.egraph_unions += c.explorer.egraph_unions;
        self.extractions += c.explorer.extractions;
        self.semantic_joins_attempted += c.explorer.semantic_joins_attempted;
        self.semantic_joins_verified += c.explorer.semantic_joins_verified;
        self.semantic_probe_ticks_total += c.explorer.semantic_probe_ticks_total;
        self.semantic_probe_node_steps += c.explorer.semantic_probe_node_steps;
        self.proof_checker_node_steps += c.explorer.proof_checker_node_steps;
        self.extraction_graph_ops += c.explorer.extraction_graph_ops;
        self.live_state_search_node_steps += c.live_state_search_node_steps;
        self.mdl_replay_node_steps += c.mdl_replay_node_steps;
        self.gate_check_graph_ops += c.gate_check_graph_ops;
        self.charged_cone_seeding_evals += c.explorer.charged_cone_seeding_evals;
        self.charged_egraph_rewrite_evals += c.explorer.charged_egraph_rewrite_evals;
        self.charged_semantic_probe_evals += c.explorer.charged_semantic_probe_evals;
        self.charged_proof_checker_evals += c.explorer.charged_proof_checker_evals;
        self.charged_extraction_mdl_evals += c.explorer.charged_extraction_mdl_evals;
    }

    fn merge(&mut self, o: &Self) {
        self.cones_seeded += o.cones_seeded;
        self.cone_subsets_visited += o.cone_subsets_visited;
        self.cone_extracted_nodes += o.cone_extracted_nodes;
        self.compositions_attempted += o.compositions_attempted;
        self.compositions_inserted += o.compositions_inserted;
        self.matches_attempted += o.matches_attempted;
        self.matches_applied += o.matches_applied;
        self.egraph_insertions += o.egraph_insertions;
        self.egraph_unions += o.egraph_unions;
        self.extractions += o.extractions;
        self.semantic_joins_attempted += o.semantic_joins_attempted;
        self.semantic_joins_verified += o.semantic_joins_verified;
        self.semantic_probe_ticks_total += o.semantic_probe_ticks_total;
        self.semantic_probe_node_steps += o.semantic_probe_node_steps;
        self.proof_checker_node_steps += o.proof_checker_node_steps;
        self.extraction_graph_ops += o.extraction_graph_ops;
        self.live_state_search_node_steps += o.live_state_search_node_steps;
        self.mdl_replay_node_steps += o.mdl_replay_node_steps;
        self.gate_check_graph_ops += o.gate_check_graph_ops;
        self.charged_cone_seeding_evals += o.charged_cone_seeding_evals;
        self.charged_egraph_rewrite_evals += o.charged_egraph_rewrite_evals;
        self.charged_semantic_probe_evals += o.charged_semantic_probe_evals;
        self.charged_proof_checker_evals += o.charged_proof_checker_evals;
        self.charged_extraction_mdl_evals += o.charged_extraction_mdl_evals;
    }
}

/// Option D finite G4B.2 sound-replacement & rejection accounting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct G4b2SoundnessTaskSummary {
    pub installed_macro_episodes: usize,
    pub installed_macros_total: u64,
    pub max_certificate_failures_among_installed: u64,
    pub total_certificate_failures: u64,
    pub lost_locks_sleep_b: usize,
    pub lost_locks_sleep_c: usize,
    pub lost_locks_vs_a_target_b: usize,
    pub lost_locks_vs_a_target_c: usize,
    pub max_output_mismatches_atomic_vs_expanded: u64,
    pub max_archive_replay_mismatches: usize,
    pub duplicated_support_violations: u64,
    pub state_map_violations: u64,
    pub rejected_proof_count: u64,
    pub unknown_proof_count: u64,
    pub rejected_gate1_loopback: u64,
    pub rejected_gate2_fact_stats: u64,
    pub rejected_gate3_nonpositive_b: u64,
    pub rejected_gate3_data_invariant: u64,
    pub rejected_gate4_causal_or_shared_state: u64,
    pub rejected_unmappable_state: u64,
    pub excluded_class_a_repeats: usize,
    pub excluded_trivial_identities: usize,
    pub excluded_one_step_rewrites: usize,
}

/// Option D finite G4B.3 H7 discovery, deployment lifecycle, & conditional/unconditional savings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4b3DiscoveryTaskSummary {
    pub seeds_total: usize,
    pub onset_episodes: usize,
    pub no_onset_episodes: usize,
    pub total_actual_sleep_segments: u64,
    pub total_skipped_sleep_slots: u64,
    pub proposed_episodes: usize,
    pub total_proposals: u64,
    pub proved_episodes: usize,
    pub total_joins_verified: usize,
    pub installed_episodes: usize,
    pub total_promotions_committed: u64,
    pub wake_used_episodes: usize,
    pub qualifying_h7_pass_episodes: usize,
    pub unconditional_h7_pass_rate: f64,
    pub peak_egraph_nodes: usize,
    pub peak_egraph_classes: usize,
    pub p95_proof_work_evals: f64,
    pub unconditional_net_bits_stats: ExploreDistributionStats,
    /// Conditional realised promotion savings across promoted episodes; omitted when `installed_macro_episodes == 0`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditional_promoted_b_stats: Option<ExploreDistributionStats>,
    pub total_wake_macro_call_ticks_c: u64,
    pub total_wake_macro_calls_c: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_onset_wake_tick_stats: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_birth_wake_tick_stats: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_refutation_wake_tick_stats: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_proof_verified_wake_tick_stats: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_promotion_wake_tick_stats: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_wake_call_wake_tick_stats: Option<ExploreDistributionStats>,
}

/// Option D finite G4B.4 common-stream & historical terminal comparison (`A` vs `C` and `B` vs `C`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G4b4ComparisonTaskSummary {
    pub common_stream_digest_all_identical: bool,
    pub arm_a_target_correct_end_count: usize,
    pub arm_b_target_correct_end_count: usize,
    pub arm_c_target_correct_end_count: usize,
    pub arm_a_common_clean_zero_error_count: usize,
    pub arm_b_common_clean_zero_error_count: usize,
    pub arm_c_common_clean_zero_error_count: usize,
    pub arm_a_common_l_total_mean: f64,
    pub arm_b_common_l_total_mean: f64,
    pub arm_c_common_l_total_mean: f64,
    pub delta_ac_total_bits: ExploreDistributionStats,
    pub delta_bc_total_bits: ExploreDistributionStats,
    pub delta_ac_palette_bits_mean: f64,
    pub delta_ac_circuit_given_palette_bits_mean: f64,
    pub delta_ac_facts_given_circuit_bits_mean: f64,
    pub delta_ac_corroboration_given_circuit_bits_mean: f64,
    pub delta_bc_palette_bits_mean: f64,
    pub delta_bc_circuit_given_palette_bits_mean: f64,
    pub delta_bc_facts_given_circuit_bits_mean: f64,
    pub delta_bc_corroboration_given_circuit_bits_mean: f64,
    pub target_kt_regret_ca_bits: ExploreDistributionStats,
    pub target_kt_regret_cb_bits: ExploreDistributionStats,
    pub delta_ac_negative_tail_count: usize,
    pub delta_bc_negative_tail_count: usize,
    pub already_correct_a_episodes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_ac_already_correct_subset: Option<ExploreDistributionStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_bc_already_correct_subset: Option<ExploreDistributionStats>,
    pub hist_delta_ac_eval_l_bits: ExploreDistributionStats,
    pub hist_delta_bc_eval_l_bits: ExploreDistributionStats,
}

/// Complete per-task Option D summary row in `explore-m4b`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskExploreSummary {
    pub task_id: String,
    pub kind: String,
    pub width_bits: u8,
    pub regime: String,
    pub stratum: String,
    pub is_fault_stress: bool,
    pub horizon: u64,
    pub seeds_total: usize,
    pub g4b1: G4b1AccountingTaskSummary,
    pub g4b2: G4b2SoundnessTaskSummary,
    pub g4b3: G4b3DiscoveryTaskSummary,
    pub g4b4: G4b4ComparisonTaskSummary,
    pub tail_metrics: BTreeMap<String, f64>,
}

/// Stratum-level summary (clean SP, noisy SP, fault-stress clean/noisy; never pooled across strata).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StratumExploreSummary {
    pub stratum: String,
    pub tasks_count: usize,
    pub episodes_total: usize,
    pub is_fault_stress: bool,
    pub raw_parity_pass_episodes: usize,
    pub max_tick_diff: u64,
    pub max_raw_ratio_b: f64,
    pub max_raw_ratio_c: f64,
    pub max_hist_ratio_c: f64,
    pub max_conservation_err: f64,
    pub guardrail_bound_cases: usize,
    pub i2_violations: usize,
    pub i6_violations: usize,
    pub i7_violations: usize,
    pub consolidation_budget_exhausted_episodes: usize,
    pub installed_macro_episodes: usize,
    pub qualifying_h7_pass_episodes: usize,
    pub unconditional_h7_pass_rate: f64,
    pub min_task_qualifying_h7_rate: f64,
    pub max_task_qualifying_h7_rate: f64,
    pub total_certificate_failures: u64,
    pub lost_locks_sleep_b: usize,
    pub lost_locks_sleep_c: usize,
    pub max_atomic_output_mismatches: u64,
    pub delta_ac_total_bits_stats: ExploreDistributionStats,
    pub delta_bc_total_bits_stats: ExploreDistributionStats,
    pub max_target_kt_regret_ca_bits: f64,
    pub max_target_kt_regret_cb_bits: f64,
    pub delta_ac_negative_tail_episodes: usize,
    pub delta_bc_negative_tail_episodes: usize,
    pub tail_metrics: BTreeMap<String, f64>,
}

/// Sensitivity of common-stream MDL savings & target regret across $W_{\text{eval}} \in \{128, 256, 512\}$.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvalHorizonSensitivityRow {
    pub stratum: String,
    pub w_eval: u64,
    pub episodes: usize,
    pub delta_ac_total_bits: ExploreDistributionStats,
    pub delta_bc_total_bits: ExploreDistributionStats,
    pub target_kt_regret_ca_p95: f64,
    pub target_kt_regret_cb_p95: f64,
}

/// End-to-end paired A/B/C verification result on one non-SP control task (`CT1`/`CT2`/`CT3`), outside SP denominators.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CtPairedControlCheck {
    pub task_id: String,
    pub seed: u64,
    pub max_tick_diff: u64,
    pub raw_ratio_b: f64,
    pub raw_ratio_c: f64,
    pub promotions_committed_c: u64,
    pub actual_sleep_segments_c: u64,
    pub delta_bc_total_bits: f64,
    pub conservation_err_c: f64,
    pub passed: bool,
}

/// All positive and negative controls run strictly outside SP denominators.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlsOutsideSpSummary {
    pub all_passed: bool,
    pub phase1_controls: ControlsSuiteReport,
    pub combinational_positive_control: PilotControlSummary,
    pub adversarial_rejections: Vec<AdversarialRejectionRow>,
    pub ct_paired_controls: Vec<CtPairedControlCheck>,
}

pub(crate) fn task_stratum(task: &M4aTaskSpec) -> (&'static str, bool) {
    match (task.regime, task.kind) {
        (M4aRegime::Clean, M4aTaskKind::SpChannelFault) => ("fault_stress_clean", true),
        (M4aRegime::Noisy, M4aTaskKind::SpChannelFault) => ("fault_stress_noisy", true),
        (M4aRegime::Clean, _) => ("clean_sp", false),
        (M4aRegime::Noisy, _) => ("noisy_sp", false),
    }
}

pub(crate) fn summarize_task_outcomes(
    task: &M4aTaskSpec,
    outcomes: &[PairedEpisodeOutcome],
) -> TaskExploreSummary {
    let (stratum, is_fault_stress) = task_stratum(task);
    let n = outcomes.len();
    let n_f = n.max(1) as f64;

    let mut raw_parity_pass = 0usize;
    let mut max_tick_diff = 0u64;
    let mut raw_ratios_b = Vec::with_capacity(n);
    let mut raw_ratios_c = Vec::with_capacity(n);
    let mut hist_ratios_b = Vec::with_capacity(n);
    let mut hist_ratios_c = Vec::with_capacity(n);
    let mut raw_eval_diff_c_max = i64::MIN;
    let mut wake_evals_sum = 0.0f64;
    let mut c_raw_sum = 0.0f64;
    let mut c_live_sum = 0.0f64;
    let mut c_replay_sum = 0.0f64;
    let mut c_sens_sum = 0.0f64;
    let mut c_cons_vec = Vec::with_capacity(n);
    let mut budget_exhausted_ep = 0usize;
    let mut budget_exhausted_tot = 0u64;
    let mut max_cons_err = 0.0f64;
    let mut cons_violations = 0usize;
    let mut i2_violations = 0usize;
    let mut i6_violations = 0usize;
    let mut i7_violations = 0usize;
    let mut guardrail_cases = 0usize;
    let mut forgone_b = Vec::with_capacity(n);
    let mut forgone_c = Vec::with_capacity(n);
    let mut max_forgone_c = 0u64;
    let mut raw_ops_totals_c = ConsolidationRawOpsTotals::default();

    let mut installed_ep = 0usize;
    let mut installed_tot = 0u64;
    let mut max_cert_fail = 0u64;
    let mut tot_cert_fail = 0u64;
    let mut lost_sleep_b = 0usize;
    let mut lost_sleep_c = 0usize;
    let mut lost_vs_a_b = 0usize;
    let mut lost_vs_a_c = 0usize;
    let mut max_atomic_mis = 0u64;
    let mut max_arch_replay_mis = 0usize;
    let mut dup_sup_viol = 0u64;
    let mut state_map_viol = 0u64;
    let mut rej_proof = 0u64;
    let mut unk_proof = 0u64;
    let mut rej_g1 = 0u64;
    let mut rej_g2 = 0u64;
    let mut rej_g3_b = 0u64;
    let mut rej_g3_inv = 0u64;
    let mut rej_g4 = 0u64;
    let mut rej_unmap = 0u64;
    let mut excl_class_a = 0usize;
    let mut excl_triv = 0usize;
    let mut excl_one_step = 0usize;

    let mut onset_ep = 0usize;
    let mut tot_segs = 0u64;
    let mut tot_skips = 0u64;
    let mut prop_ep = 0usize;
    let mut tot_props = 0u64;
    let mut proved_ep = 0usize;
    let mut tot_joins_ver = 0usize;
    let mut wake_used_ep = 0usize;
    let mut qual_h7_ep = 0usize;
    let mut peak_eg_nodes = 0usize;
    let mut peak_eg_classes = 0usize;
    let mut proof_work_vec = Vec::with_capacity(n);
    let mut uncond_b_vec = Vec::with_capacity(n);
    let mut cond_b_vec = Vec::new();
    let mut tot_wake_call_ticks = 0u64;
    let mut tot_wake_calls = 0u64;
    let mut onset_ticks = Vec::new();
    let mut birth_ticks = Vec::new();
    let mut refut_ticks = Vec::new();
    let mut proof_ticks = Vec::new();
    let mut promo_ticks = Vec::new();
    let mut call_ticks = Vec::new();

    let mut digest_all_ok = true;
    let mut a_ok_end = 0usize;
    let mut b_ok_end = 0usize;
    let mut c_ok_end = 0usize;
    let mut a_clean0 = 0usize;
    let mut b_clean0 = 0usize;
    let mut c_clean0 = 0usize;
    let mut a_ltot_sum = 0.0f64;
    let mut b_ltot_sum = 0.0f64;
    let mut c_ltot_sum = 0.0f64;
    let mut dac_tot = Vec::with_capacity(n);
    let mut dbc_tot = Vec::with_capacity(n);
    let mut dac_pal = 0.0f64;
    let mut dac_cir = 0.0f64;
    let mut dac_fac = 0.0f64;
    let mut dac_cor = 0.0f64;
    let mut dbc_pal = 0.0f64;
    let mut dbc_cir = 0.0f64;
    let mut dbc_fac = 0.0f64;
    let mut dbc_cor = 0.0f64;
    let mut reg_ca = Vec::with_capacity(n);
    let mut reg_cb = Vec::with_capacity(n);
    let mut dac_neg = 0usize;
    let mut dbc_neg = 0usize;
    let mut dac_already_ok = Vec::new();
    let mut dbc_already_ok = Vec::new();
    let mut hist_dac = Vec::with_capacity(n);
    let mut hist_dbc = Vec::with_capacity(n);

    for ep in outcomes {
        max_tick_diff = max_tick_diff.max(ep.max_tick_diff);
        if ep.max_tick_diff == 0
            && ep.raw_eval_diff_c <= 0
            && ep.raw_ratio_b <= 1.0 + 1e-12
            && ep.raw_ratio_c <= 1.0 + 1e-12
        {
            raw_parity_pass += 1;
        }
        raw_ratios_b.push(ep.raw_ratio_b);
        raw_ratios_c.push(ep.raw_ratio_c);
        hist_ratios_b.push(ep.hist_ratio_b);
        hist_ratios_c.push(ep.hist_ratio_c);
        raw_eval_diff_c_max = raw_eval_diff_c_max.max(ep.raw_eval_diff_c);
        wake_evals_sum += ep.a.raw_total_node_evals as f64;
        c_raw_sum += ep.c.raw_total_node_evals as f64;
        c_live_sum += ep.c.live_step_node_evals as f64;
        c_replay_sum += ep.c.candidate_replay_node_evals as f64;
        c_sens_sum += ep.c.sensitivity_node_evals as f64;
        c_cons_vec.push(ep.c.consolidation_node_evals as f64);

        let ce = &ep.c.consolidation;
        if ce.consolidation_budget_exhausted > 0 {
            budget_exhausted_ep += 1;
            budget_exhausted_tot += ce.consolidation_budget_exhausted;
        }
        let ep_cons_err =
            ep.a.conservation_err
                .max(ep.b.conservation_err)
                .max(ep.c.conservation_err);
        max_cons_err = max_cons_err.max(ep_cons_err);
        if ep_cons_err > CONSERVATION_TOL || !ep_cons_err.is_finite() {
            cons_violations += 1;
        }
        if !ep.i2_ok {
            i2_violations += 1;
        }
        if !ep.b.i6_ok || !ep.c.i6_ok {
            i6_violations += 1;
        }
        if !ep.b.i7_ok || !ep.c.i7_ok {
            i7_violations += 1;
        }
        if ep.a.guardrail_bound || ep.b.guardrail_bound || ep.c.guardrail_bound {
            guardrail_cases += 1;
        }
        forgone_b.push(ep.b.facts_forgone as f64);
        forgone_c.push(ep.c.facts_forgone as f64);
        max_forgone_c = max_forgone_c.max(ep.c.facts_forgone);
        raw_ops_totals_c.accumulate(ce);

        if ce.promotions_committed > 0 {
            installed_ep += 1;
            installed_tot += ce.promotions_committed;
            if let Some(min_b) = ep.c.min_promoted_b_bits {
                cond_b_vec.push(min_b);
            }
            uncond_b_vec.push(ep.c.sum_promoted_b_bits);
        } else {
            uncond_b_vec.push(0.0);
        }
        max_cert_fail = max_cert_fail.max(ep.c.archive_recheck_failed);
        tot_cert_fail += ep.c.archive_recheck_failed;
        lost_sleep_b += ep.b.sleep_lost_locks;
        lost_sleep_c += ep.c.sleep_lost_locks;
        if ep.a.target_correct_at_end && !ep.b.target_correct_at_end {
            lost_vs_a_b += 1;
        }
        if ep.a.target_correct_at_end && !ep.c.target_correct_at_end {
            lost_vs_a_c += 1;
        }
        max_atomic_mis = max_atomic_mis.max(ep.c.common_horizons[1].atomic_vs_expanded_mismatches);
        max_arch_replay_mis = max_arch_replay_mis.max(ep.c.archive_max_replay_mismatches);
        dup_sup_viol += ep.c.duplicated_support_violations;
        state_map_viol += ep.c.state_map_violations;
        rej_proof += ce.promotions_rejected_proof + (ce.explorer.proof_refuted_count as u64);
        unk_proof +=
            ce.promotions_rejected_proof_unknown + (ce.explorer.proof_unknown_count as u64);
        rej_g1 += ce.promotions_rejected_gate1_loopback;
        rej_g2 += ce.promotions_rejected_gate2_fact_stats;
        rej_g3_b += ce.promotions_rejected_gate3_nonpositive_b;
        rej_g3_inv += ce.promotions_rejected_gate3_data_invariant;
        rej_g4 += ce.promotions_rejected_gate4_causal_or_shared_state;
        rej_unmap += ce.promotions_rejected_unmappable_state;
        excl_class_a += ce.explorer.excluded_class_a_repeats;
        excl_triv += ce.explorer.excluded_trivial_identities;
        excl_one_step += ce.explorer.excluded_one_step_rewrites;

        if ep.c.actual_sleep_segments > 0 {
            onset_ep += 1;
        }
        tot_segs += ep.c.actual_sleep_segments;
        tot_skips += ep.c.skipped_sleep_slots;
        if ce.proposals_generated > 0 {
            prop_ep += 1;
            tot_props += ce.proposals_generated;
        }
        if ce.explorer.semantic_joins_verified > 0 {
            proved_ep += 1;
            tot_joins_ver += ce.explorer.semantic_joins_verified;
        }
        if ce.promotions_committed > 0 && ce.atomic_wake_steps_executed > 0 {
            wake_used_ep += 1;
        }
        if ep.c.qualifying_h7_discovery {
            qual_h7_ep += 1;
        }
        peak_eg_nodes = peak_eg_nodes.max(ce.explorer.egraph_nodes);
        peak_eg_classes = peak_eg_classes.max(ce.explorer.egraph_classes);
        proof_work_vec.push(
            (ce.explorer.charged_proof_checker_evals + ce.live_state_search_node_steps) as f64,
        );
        tot_wake_call_ticks += ep.c.total_wake_macro_call_ticks;
        tot_wake_calls += ep.c.total_wake_macro_calls;
        if let Some(t) = ep.c.first_sleep_onset_wake_tick {
            onset_ticks.push(t as f64);
        }
        if let Some(t) = ep.c.candidate_birth_wake_tick {
            birth_ticks.push(t as f64);
        }
        if let Some(t) = ep.c.first_refutation_wake_tick {
            refut_ticks.push(t as f64);
        }
        if let Some(t) = ep.c.first_proof_verified_wake_tick {
            proof_ticks.push(t as f64);
        }
        if let Some(t) = ep.c.first_promotion_wake_tick {
            promo_ticks.push(t as f64);
        }
        if let Some(t) = ep.c.first_wake_call_wake_tick {
            call_ticks.push(t as f64);
        }

        digest_all_ok &= ep.common_stream_digest_identical;
        if ep.a.target_correct_at_end {
            a_ok_end += 1;
        }
        if ep.b.target_correct_at_end {
            b_ok_end += 1;
        }
        if ep.c.target_correct_at_end {
            c_ok_end += 1;
        }

        // Primary W_eval = 256 common stream (`index 1`).
        let ca = &ep.a.common_horizons[1];
        let cb = &ep.b.common_horizons[1];
        let cc = &ep.c.common_horizons[1];
        if ca.target_clean_zero_error {
            a_clean0 += 1;
        }
        if cb.target_clean_zero_error {
            b_clean0 += 1;
        }
        if cc.target_clean_zero_error {
            c_clean0 += 1;
        }
        a_ltot_sum += ca.l_total_bits;
        b_ltot_sum += cb.l_total_bits;
        c_ltot_sum += cc.l_total_bits;

        let d_ac = ca.l_total_bits - cc.l_total_bits;
        let d_bc = cb.l_total_bits - cc.l_total_bits;
        dac_tot.push(d_ac);
        dbc_tot.push(d_bc);
        if d_ac < -1e-9 {
            dac_neg += 1;
        }
        if d_bc < -1e-9 {
            dbc_neg += 1;
        }
        if ep.a.target_correct_at_end {
            dac_already_ok.push(d_ac);
            dbc_already_ok.push(d_bc);
        }
        dac_pal += ca.l_palette_bits - cc.l_palette_bits;
        dac_cir += ca.l_circuit_given_palette_bits - cc.l_circuit_given_palette_bits;
        dac_fac += ca.l_facts_given_circuit_bits - cc.l_facts_given_circuit_bits;
        dac_cor += ca.l_corroboration_given_circuit_bits - cc.l_corroboration_given_circuit_bits;
        dbc_pal += cb.l_palette_bits - cc.l_palette_bits;
        dbc_cir += cb.l_circuit_given_palette_bits - cc.l_circuit_given_palette_bits;
        dbc_fac += cb.l_facts_given_circuit_bits - cc.l_facts_given_circuit_bits;
        dbc_cor += cb.l_corroboration_given_circuit_bits - cc.l_corroboration_given_circuit_bits;

        reg_ca.push(cc.target_kt_bits - ca.target_kt_bits);
        reg_cb.push(cc.target_kt_bits - cb.target_kt_bits);
        hist_dac.push(ep.a.hist_eval.eval_l_epistemic_bits - ep.c.hist_eval.eval_l_epistemic_bits);
        hist_dbc.push(ep.b.hist_eval.eval_l_epistemic_bits - ep.c.hist_eval.eval_l_epistemic_bits);
    }

    let raw_ratio_b_stats = summarize_finite_or_zero(&raw_ratios_b);
    let raw_ratio_c_stats = summarize_finite_or_zero(&raw_ratios_c);
    let hist_ratio_b_stats = summarize_finite_or_zero(&hist_ratios_b);
    let hist_ratio_c_stats = summarize_finite_or_zero(&hist_ratios_c);
    let c_cons_stats = summarize_finite_or_zero(&c_cons_vec);
    let forgone_b_stats = summarize_finite_or_zero(&forgone_b);
    let forgone_c_stats = summarize_finite_or_zero(&forgone_c);
    let proof_work_stats = summarize_finite_or_zero(&proof_work_vec);
    let uncond_b_stats = summarize_finite_or_zero(&uncond_b_vec);
    let cond_b_stats = summarize_finite(&cond_b_vec);
    let dac_stats = summarize_finite_or_zero(&dac_tot);
    let dbc_stats = summarize_finite_or_zero(&dbc_tot);
    let reg_ca_stats = summarize_finite_or_zero(&reg_ca);
    let reg_cb_stats = summarize_finite_or_zero(&reg_cb);
    let hist_dac_stats = summarize_finite_or_zero(&hist_dac);
    let hist_dbc_stats = summarize_finite_or_zero(&hist_dbc);

    let mut tail_metrics = BTreeMap::new();
    update_max_finite(
        &mut tail_metrics,
        "g4b1_max_tick_diff",
        max_tick_diff as f64,
    );
    record_stats_into_tail_map(&mut tail_metrics, "g4b1_raw_ratio_b", &raw_ratio_b_stats);
    record_stats_into_tail_map(&mut tail_metrics, "g4b1_raw_ratio_c", &raw_ratio_c_stats);
    record_stats_into_tail_map(&mut tail_metrics, "g4b1_hist_ratio_c", &hist_ratio_c_stats);
    update_max_finite(
        &mut tail_metrics,
        "g4b1_raw_eval_diff_c_max",
        raw_eval_diff_c_max as f64,
    );
    update_max_finite(&mut tail_metrics, "g4b1_max_conservation_err", max_cons_err);
    update_max_finite(
        &mut tail_metrics,
        "g4b1_p95_facts_forgone_c",
        forgone_c_stats.p95,
    );
    update_max_finite(
        &mut tail_metrics,
        "g4b2_max_cert_failures",
        max_cert_fail as f64,
    );
    update_max_finite(
        &mut tail_metrics,
        "g4b2_lost_locks_sleep_c",
        lost_sleep_c as f64,
    );
    update_max_finite(
        &mut tail_metrics,
        "g4b2_max_atomic_mismatches",
        max_atomic_mis as f64,
    );
    update_max_finite(
        &mut tail_metrics,
        "g4b3_p95_proof_work",
        proof_work_stats.p95,
    );
    update_max_finite(
        &mut tail_metrics,
        "g4b3_uncond_net_bits_mean",
        uncond_b_stats.mean,
    );
    record_stats_into_tail_map(&mut tail_metrics, "g4b4_delta_ac", &dac_stats);
    record_stats_into_tail_map(&mut tail_metrics, "g4b4_delta_bc", &dbc_stats);
    update_max_finite(&mut tail_metrics, "g4b4_regret_ca_p95", reg_ca_stats.p95);
    update_max_finite(&mut tail_metrics, "g4b4_regret_ca_max", reg_ca_stats.max);
    update_max_finite(&mut tail_metrics, "g4b4_regret_cb_p95", reg_cb_stats.p95);
    update_max_finite(&mut tail_metrics, "g4b4_regret_cb_max", reg_cb_stats.max);
    assert!(tail_metrics.values().all(|v| v.is_finite()));

    let g4b1 = G4b1AccountingTaskSummary {
        raw_parity_pass_episodes: raw_parity_pass,
        max_tick_diff,
        raw_ratio_b: raw_ratio_b_stats,
        raw_ratio_c: raw_ratio_c_stats,
        hist_ratio_b: hist_ratio_b_stats,
        hist_ratio_c: hist_ratio_c_stats,
        raw_eval_diff_c_max: if raw_eval_diff_c_max == i64::MIN {
            0
        } else {
            raw_eval_diff_c_max
        },
        wake_total_node_evals_mean: wake_evals_sum / n_f,
        arm_c_raw_total_node_evals_mean: c_raw_sum / n_f,
        arm_c_live_step_evals_mean: c_live_sum / n_f,
        arm_c_replay_evals_mean: c_replay_sum / n_f,
        arm_c_sensitivity_evals_mean: c_sens_sum / n_f,
        arm_c_consolidation_evals_mean: c_cons_stats.mean,
        arm_c_consolidation_evals_p95: c_cons_stats.p95,
        arm_c_consolidation_evals_max: c_cons_stats.max.round() as u64,
        consolidation_budget_exhausted_episodes: budget_exhausted_ep,
        consolidation_budget_exhausted_total: budget_exhausted_tot,
        max_conservation_err: max_cons_err,
        conservation_violations: cons_violations,
        i2_violations,
        i6_violations,
        i7_violations,
        guardrail_bound_cases: guardrail_cases,
        p95_facts_forgone_b: forgone_b_stats.p95,
        p95_facts_forgone_c: forgone_c_stats.p95,
        max_facts_forgone_c: max_forgone_c,
        raw_ops_totals_c,
    };

    let g4b2 = G4b2SoundnessTaskSummary {
        installed_macro_episodes: installed_ep,
        installed_macros_total: installed_tot,
        max_certificate_failures_among_installed: max_cert_fail,
        total_certificate_failures: tot_cert_fail,
        lost_locks_sleep_b: lost_sleep_b,
        lost_locks_sleep_c: lost_sleep_c,
        lost_locks_vs_a_target_b: lost_vs_a_b,
        lost_locks_vs_a_target_c: lost_vs_a_c,
        max_output_mismatches_atomic_vs_expanded: max_atomic_mis,
        max_archive_replay_mismatches: max_arch_replay_mis,
        duplicated_support_violations: dup_sup_viol,
        state_map_violations: state_map_viol,
        rejected_proof_count: rej_proof,
        unknown_proof_count: unk_proof,
        rejected_gate1_loopback: rej_g1,
        rejected_gate2_fact_stats: rej_g2,
        rejected_gate3_nonpositive_b: rej_g3_b,
        rejected_gate3_data_invariant: rej_g3_inv,
        rejected_gate4_causal_or_shared_state: rej_g4,
        rejected_unmappable_state: rej_unmap,
        excluded_class_a_repeats: excl_class_a,
        excluded_trivial_identities: excl_triv,
        excluded_one_step_rewrites: excl_one_step,
    };

    let g4b3 = G4b3DiscoveryTaskSummary {
        seeds_total: n,
        onset_episodes: onset_ep,
        no_onset_episodes: n.saturating_sub(onset_ep),
        total_actual_sleep_segments: tot_segs,
        total_skipped_sleep_slots: tot_skips,
        proposed_episodes: prop_ep,
        total_proposals: tot_props,
        proved_episodes: proved_ep,
        total_joins_verified: tot_joins_ver,
        installed_episodes: installed_ep,
        total_promotions_committed: installed_tot,
        wake_used_episodes: wake_used_ep,
        qualifying_h7_pass_episodes: qual_h7_ep,
        unconditional_h7_pass_rate: (qual_h7_ep as f64) / n_f,
        peak_egraph_nodes: peak_eg_nodes,
        peak_egraph_classes: peak_eg_classes,
        p95_proof_work_evals: proof_work_stats.p95,
        unconditional_net_bits_stats: uncond_b_stats,
        conditional_promoted_b_stats: cond_b_stats,
        total_wake_macro_call_ticks_c: tot_wake_call_ticks,
        total_wake_macro_calls_c: tot_wake_calls,
        first_onset_wake_tick_stats: summarize_finite(&onset_ticks),
        candidate_birth_wake_tick_stats: summarize_finite(&birth_ticks),
        first_refutation_wake_tick_stats: summarize_finite(&refut_ticks),
        first_proof_verified_wake_tick_stats: summarize_finite(&proof_ticks),
        first_promotion_wake_tick_stats: summarize_finite(&promo_ticks),
        first_wake_call_wake_tick_stats: summarize_finite(&call_ticks),
    };

    let g4b4 = G4b4ComparisonTaskSummary {
        common_stream_digest_all_identical: digest_all_ok,
        arm_a_target_correct_end_count: a_ok_end,
        arm_b_target_correct_end_count: b_ok_end,
        arm_c_target_correct_end_count: c_ok_end,
        arm_a_common_clean_zero_error_count: a_clean0,
        arm_b_common_clean_zero_error_count: b_clean0,
        arm_c_common_clean_zero_error_count: c_clean0,
        arm_a_common_l_total_mean: a_ltot_sum / n_f,
        arm_b_common_l_total_mean: b_ltot_sum / n_f,
        arm_c_common_l_total_mean: c_ltot_sum / n_f,
        delta_ac_total_bits: dac_stats,
        delta_bc_total_bits: dbc_stats,
        delta_ac_palette_bits_mean: dac_pal / n_f,
        delta_ac_circuit_given_palette_bits_mean: dac_cir / n_f,
        delta_ac_facts_given_circuit_bits_mean: dac_fac / n_f,
        delta_ac_corroboration_given_circuit_bits_mean: dac_cor / n_f,
        delta_bc_palette_bits_mean: dbc_pal / n_f,
        delta_bc_circuit_given_palette_bits_mean: dbc_cir / n_f,
        delta_bc_facts_given_circuit_bits_mean: dbc_fac / n_f,
        delta_bc_corroboration_given_circuit_bits_mean: dbc_cor / n_f,
        target_kt_regret_ca_bits: reg_ca_stats,
        target_kt_regret_cb_bits: reg_cb_stats,
        delta_ac_negative_tail_count: dac_neg,
        delta_bc_negative_tail_count: dbc_neg,
        already_correct_a_episodes: a_ok_end,
        delta_ac_already_correct_subset: summarize_finite(&dac_already_ok),
        delta_bc_already_correct_subset: summarize_finite(&dbc_already_ok),
        hist_delta_ac_eval_l_bits: hist_dac_stats,
        hist_delta_bc_eval_l_bits: hist_dbc_stats,
    };

    TaskExploreSummary {
        task_id: task.id.clone(),
        kind: format!("{:?}", task.kind),
        width_bits: task.width.bits(),
        regime: format!("{:?}", task.regime),
        stratum: stratum.to_owned(),
        is_fault_stress,
        horizon: task.horizon,
        seeds_total: n,
        g4b1,
        g4b2,
        g4b3,
        g4b4,
        tail_metrics,
    }
}

fn summarize_stratum(
    stratum: &str,
    is_fault_stress: bool,
    task_rows: &[&TaskExploreSummary],
    task_episodes: &[&[PairedEpisodeOutcome]],
) -> StratumExploreSummary {
    let mut raw_parity_pass = 0usize;
    let mut max_tick_diff = 0u64;
    let mut max_raw_b = 0.0f64;
    let mut max_raw_c = 0.0f64;
    let mut max_hist_c = 0.0f64;
    let mut max_cons_err = 0.0f64;
    let mut guardrail_cases = 0usize;
    let mut i2_viol = 0usize;
    let mut i6_viol = 0usize;
    let mut i7_viol = 0usize;
    let mut budget_ex_ep = 0usize;
    let mut installed_ep = 0usize;
    let mut qual_ep = 0usize;
    let mut tot_cert_fail = 0u64;
    let mut lost_b = 0usize;
    let mut lost_c = 0usize;
    let mut max_atomic_mis = 0u64;
    let mut min_task_h7 = 1.0f64;
    let mut max_task_h7 = 0.0f64;
    let mut max_reg_ca = f64::NEG_INFINITY;
    let mut max_reg_cb = f64::NEG_INFINITY;
    let mut dac_neg_ep = 0usize;
    let mut dbc_neg_ep = 0usize;
    let mut episodes_total = 0usize;
    let mut dac_all = Vec::new();
    let mut dbc_all = Vec::new();
    let mut tail_metrics = BTreeMap::new();
    let mut raw_ops = ConsolidationRawOpsTotals::default();

    for row in task_rows {
        episodes_total += row.seeds_total;
        raw_parity_pass += row.g4b1.raw_parity_pass_episodes;
        max_tick_diff = max_tick_diff.max(row.g4b1.max_tick_diff);
        max_raw_b = max_raw_b.max(row.g4b1.raw_ratio_b.max);
        max_raw_c = max_raw_c.max(row.g4b1.raw_ratio_c.max);
        max_hist_c = max_hist_c.max(row.g4b1.hist_ratio_c.max);
        max_cons_err = max_cons_err.max(row.g4b1.max_conservation_err);
        guardrail_cases += row.g4b1.guardrail_bound_cases;
        i2_viol += row.g4b1.i2_violations;
        i6_viol += row.g4b1.i6_violations;
        i7_viol += row.g4b1.i7_violations;
        budget_ex_ep += row.g4b1.consolidation_budget_exhausted_episodes;
        raw_ops.merge(&row.g4b1.raw_ops_totals_c);
        installed_ep += row.g4b2.installed_macro_episodes;
        qual_ep += row.g4b3.qualifying_h7_pass_episodes;
        tot_cert_fail += row.g4b2.total_certificate_failures;
        lost_b += row.g4b2.lost_locks_sleep_b;
        lost_c += row.g4b2.lost_locks_sleep_c;
        max_atomic_mis = max_atomic_mis.max(row.g4b2.max_output_mismatches_atomic_vs_expanded);
        min_task_h7 = min_task_h7.min(row.g4b3.unconditional_h7_pass_rate);
        max_task_h7 = max_task_h7.max(row.g4b3.unconditional_h7_pass_rate);
        max_reg_ca = max_reg_ca.max(row.g4b4.target_kt_regret_ca_bits.max);
        max_reg_cb = max_reg_cb.max(row.g4b4.target_kt_regret_cb_bits.max);
        dac_neg_ep += row.g4b4.delta_ac_negative_tail_count;
        dbc_neg_ep += row.g4b4.delta_bc_negative_tail_count;
        for (k, &v) in &row.tail_metrics {
            if k.contains("_min") || k.contains("_p05") {
                update_min_finite(&mut tail_metrics, k, v);
            } else {
                update_max_finite(&mut tail_metrics, k, v);
            }
        }
    }

    for eps in task_episodes {
        for ep in *eps {
            dac_all
                .push(ep.a.common_horizons[1].l_total_bits - ep.c.common_horizons[1].l_total_bits);
            dbc_all
                .push(ep.b.common_horizons[1].l_total_bits - ep.c.common_horizons[1].l_total_bits);
        }
    }

    StratumExploreSummary {
        stratum: stratum.to_owned(),
        tasks_count: task_rows.len(),
        episodes_total,
        is_fault_stress,
        raw_parity_pass_episodes: raw_parity_pass,
        max_tick_diff,
        max_raw_ratio_b: max_raw_b,
        max_raw_ratio_c: max_raw_c,
        max_hist_ratio_c: max_hist_c,
        max_conservation_err: max_cons_err,
        guardrail_bound_cases: guardrail_cases,
        i2_violations: i2_viol,
        i6_violations: i6_viol,
        i7_violations: i7_viol,
        consolidation_budget_exhausted_episodes: budget_ex_ep,
        installed_macro_episodes: installed_ep,
        qualifying_h7_pass_episodes: qual_ep,
        unconditional_h7_pass_rate: (qual_ep as f64) / (episodes_total.max(1) as f64),
        min_task_qualifying_h7_rate: if task_rows.is_empty() {
            0.0
        } else {
            min_task_h7
        },
        max_task_qualifying_h7_rate: max_task_h7,
        total_certificate_failures: tot_cert_fail,
        lost_locks_sleep_b: lost_b,
        lost_locks_sleep_c: lost_c,
        max_atomic_output_mismatches: max_atomic_mis,
        delta_ac_total_bits_stats: summarize_finite_or_zero(&dac_all),
        delta_bc_total_bits_stats: summarize_finite_or_zero(&dbc_all),
        max_target_kt_regret_ca_bits: if max_reg_ca.is_finite() {
            max_reg_ca
        } else {
            0.0
        },
        max_target_kt_regret_cb_bits: if max_reg_cb.is_finite() {
            max_reg_cb
        } else {
            0.0
        },
        delta_ac_negative_tail_episodes: dac_neg_ep,
        delta_bc_negative_tail_episodes: dbc_neg_ep,
        tail_metrics,
    }
}

pub(crate) fn run_ct_paired_controls(seed: u64) -> (Vec<CtPairedControlCheck>, bool) {
    let ct_ids = [
        "CT:CT1_ExogenousLfsr:k1:clean",
        "CT:CT2_RareEventCorrect:k1:clean",
        "CT:CT3_NoComparator:k1:clean",
    ];
    let registry = m4a0_task_registry();
    let mut out = Vec::with_capacity(ct_ids.len());
    let mut all_strict_ok = true;
    for id in ct_ids {
        if let Some(task) = registry.iter().find(|t| t.id == id) {
            let spec = task.to_clean_finite_state_spec().expect("valid CT spec");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            let ep = run_paired_episode(task, &spec, &oracle, seed);
            let expect_no_promo = matches!(
                task.kind,
                M4aTaskKind::Ct1ExogenousLfsr | M4aTaskKind::Ct3NoComparator
            );
            let max_cons_err =
                ep.a.conservation_err
                    .max(ep.b.conservation_err)
                    .max(ep.c.conservation_err);
            let g4b1_ok = ep.max_tick_diff == 0
                && ep.b.raw_total_node_evals <= ep.a.raw_total_node_evals
                && ep.c.raw_total_node_evals <= ep.a.raw_total_node_evals
                && ep.raw_eval_diff_c <= 0
                && ep.raw_ratio_b.is_finite()
                && ep.raw_ratio_c.is_finite()
                && ep.raw_ratio_b <= 1.0
                && ep.raw_ratio_c <= 1.0
                && ep.i2_ok
                && ep.b.i6_ok
                && ep.c.i6_ok
                && ep.b.i7_ok
                && ep.c.i7_ok
                && !ep.a.guardrail_bound
                && !ep.b.guardrail_bound
                && !ep.c.guardrail_bound
                && max_cons_err.is_finite()
                && max_cons_err <= CONSERVATION_TOL;
            let g4b2_ok = ep.c.archive_recheck_failed == 0
                && ep.c.archive_count == ep.c.consolidation.promotions_committed as usize
                && ep.c.archive_max_replay_mismatches == 0
                && ep.c.common_horizons[1].atomic_vs_expanded_mismatches == 0
                && ep.c.common_horizons[2].atomic_vs_expanded_mismatches == 0
                && ep.c.sleep_lost_locks == 0
                && ep.c.duplicated_support_violations == 0
                && ep.c.state_map_violations == 0
                && ep.common_stream_digest_identical
                && (!expect_no_promo || ep.c.consolidation.promotions_committed == 0);
            let passed = g4b1_ok && g4b2_ok;
            all_strict_ok &= passed;
            out.push(CtPairedControlCheck {
                task_id: task.id.clone(),
                seed,
                max_tick_diff: ep.max_tick_diff,
                raw_ratio_b: ep.raw_ratio_b,
                raw_ratio_c: ep.raw_ratio_c,
                promotions_committed_c: ep.c.consolidation.promotions_committed,
                actual_sleep_segments_c: ep.c.actual_sleep_segments,
                delta_bc_total_bits: ep.b.common_horizons[1].l_total_bits
                    - ep.c.common_horizons[1].l_total_bits,
                conservation_err_c: ep.c.conservation_err,
                passed,
            });
        }
    }
    let ok = out.len() == ct_ids.len() && all_strict_ok;
    (out, ok)
}

pub(crate) fn run_sp_episodes_parallel(
    seed_offset: u64,
    total_seeds: usize,
    threads: Option<usize>,
) -> (Vec<M4aTaskSpec>, Vec<Vec<PairedEpisodeOutcome>>, usize, f64) {
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == M4aTaskFamily::Sp)
        .collect();
    let task_meta: Vec<(FiniteStateSpec, PortLanguageOracle)> = tasks
        .iter()
        .map(|t| {
            let spec = t
                .to_clean_finite_state_spec()
                .expect("registered SP task exports cleanly");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            (spec, oracle)
        })
        .collect();

    let execution = run_task_seed_banks(
        &tasks,
        &task_meta,
        seed_offset,
        total_seeds,
        threads,
        |task, (spec, oracle), seed| run_paired_episode(task, spec, oracle, seed),
    );
    (
        tasks,
        execution.results_by_task,
        execution.threads_used,
        execution.wall_clock_seconds,
    )
}

pub(crate) fn build_strata_and_horizon_sensitivity(
    task_rows: &[TaskExploreSummary],
    per_task_outcomes: &[Vec<PairedEpisodeOutcome>],
) -> (Vec<StratumExploreSummary>, Vec<EvalHorizonSensitivityRow>) {
    let stratum_order = [
        ("clean_sp", false),
        ("noisy_sp", false),
        ("fault_stress_clean", true),
        ("fault_stress_noisy", true),
    ];
    let mut strata = Vec::with_capacity(stratum_order.len());
    let mut eval_horizon_sensitivity = Vec::new();
    for (stratum_name, is_fault) in stratum_order {
        let mut s_rows = Vec::new();
        let mut s_eps = Vec::new();
        for (idx, row) in task_rows.iter().enumerate() {
            if row.stratum == stratum_name {
                s_rows.push(row);
                s_eps.push(per_task_outcomes[idx].as_slice());
            }
        }
        strata.push(summarize_stratum(stratum_name, is_fault, &s_rows, &s_eps));

        for (h_idx, &h_val) in COMMON_EVAL_HORIZONS.iter().enumerate() {
            let mut dac = Vec::new();
            let mut dbc = Vec::new();
            let mut reg_ca = Vec::new();
            let mut reg_cb = Vec::new();
            for eps in &s_eps {
                for ep in *eps {
                    let ca = &ep.a.common_horizons[h_idx];
                    let cb = &ep.b.common_horizons[h_idx];
                    let cc = &ep.c.common_horizons[h_idx];
                    dac.push(ca.l_total_bits - cc.l_total_bits);
                    dbc.push(cb.l_total_bits - cc.l_total_bits);
                    reg_ca.push(cc.target_kt_bits - ca.target_kt_bits);
                    reg_cb.push(cc.target_kt_bits - cb.target_kt_bits);
                }
            }
            let rca = summarize_finite_or_zero(&reg_ca);
            let rcb = summarize_finite_or_zero(&reg_cb);
            eval_horizon_sensitivity.push(EvalHorizonSensitivityRow {
                stratum: stratum_name.to_owned(),
                w_eval: h_val,
                episodes: dac.len(),
                delta_ac_total_bits: summarize_finite_or_zero(&dac),
                delta_bc_total_bits: summarize_finite_or_zero(&dbc),
                target_kt_regret_ca_p95: rca.p95,
                target_kt_regret_cb_p95: rcb.p95,
            });
        }
    }
    (strata, eval_horizon_sensitivity)
}

pub(crate) fn run_controls_outside_sp(seed_offset: u64) -> ControlsOutsideSpSummary {
    let phase1_controls = run_phase1_controls();
    let combinational_positive_control = run_combinational_positive_control();
    let adversarial_rejections = run_adversarial_rejection_checks();
    let (ct_paired_controls, ct_ok) = run_ct_paired_controls(seed_offset);
    let comb_ok = combinational_positive_control.promoted
        && combinational_positive_control.b_savings_bits > 0.0
        && combinational_positive_control.data_terms_invariant
        && combinational_positive_control.atomic_vs_expanded_mismatches == 0
        && combinational_positive_control.archive_recheck_passed
        && combinational_positive_control.i4_energy_flux_err <= CONSERVATION_TOL;
    let adv_ok = adversarial_rejections.len() == 6
        && adversarial_rejections
            .iter()
            .all(|r| r.rejected && r.zero_learner_mutation);
    let all_passed = phase1_controls.all_passed && comb_ok && adv_ok && ct_ok;
    ControlsOutsideSpSummary {
        all_passed,
        phase1_controls,
        combinational_positive_control,
        adversarial_rejections,
        ct_paired_controls,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::MacroNode;
    use crate::stats::check_milestone_seed_range;
    use crate::structural::AXIOM_SET_VERSION;
    use crate::substrate::{Circuit, SignalSink};

    #[test]
    fn explore_m4b_seed_guard_blocks_closed_and_reserved_banks() {
        for blocked in [
            10_000u64, 2_220, 2_419, 2_420, 2_619, 20_300, 20_399, 20_400, 20_499, 30_000, 40_000,
            50_000, 50_100, 60_000, 60_100, 60_199,
        ] {
            assert!(check_milestone_seed_range("explore-m4b", blocked, 1, false).is_err());
            assert!(check_milestone_seed_range("explore-m4b", blocked, 0, false).is_err());
        }
        assert!(check_milestone_seed_range("explore-m4b", 0, 20, false).is_ok());
        assert!(check_milestone_seed_range("explore-m4b", 20, 200, false).is_ok());
    }

    #[test]
    fn explore_m4b_paired_abc_and_common_stream_invariants_hold_on_period6_k1() {
        let task: M4aTaskSpec = m4a0_task_registry()
            .into_iter()
            .find(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
            .expect("Period6_LagRedundancy:k1:clean");
        let spec = task.to_clean_finite_state_spec().unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);

        let ep1 = run_paired_episode(&task, &spec, &oracle, 0);
        let ep2 = run_paired_episode(&task, &spec, &oracle, 0);

        assert_eq!(ep1.max_tick_diff, 0);
        assert_eq!(ep1.a.ticks_total, task.horizon);
        assert_eq!(ep1.b.ticks_total, task.horizon);
        assert_eq!(ep1.c.ticks_total, task.horizon);
        assert!(
            ep1.raw_eval_diff_c <= 0,
            "C must maintain raw compute parity"
        );
        assert!(ep1.raw_ratio_b <= 1.0 && ep1.raw_ratio_c <= 1.0);
        assert!(ep1.i2_ok && ep1.b.i6_ok && ep1.c.i6_ok && ep1.b.i7_ok && ep1.c.i7_ok);
        assert!(ep1.common_stream_digest_identical);
        assert!(ep1.c.qualifying_h7_discovery);
        assert!(ep1.c.total_wake_macro_calls > 0);
        assert!(ep1.c.first_promotion_wake_tick.is_some());
        assert!(ep1.c.first_wake_call_wake_tick.is_some());
        assert_eq!(ep1.c.archive_recheck_failed, 0);
        assert!(ep1.c.consolidation.promotions_committed >= 1);
        assert_eq!(ep1.c.common_horizons[1].atomic_vs_expanded_mismatches, 0);

        // Identical common stream B-vs-C data & corroboration invariance; structural delta matches promotion B.
        let bc_total =
            ep1.b.common_horizons[1].l_total_bits - ep1.c.common_horizons[1].l_total_bits;
        let bc_data_diff = (ep1.b.common_horizons[1].l_facts_given_circuit_bits
            - ep1.c.common_horizons[1].l_facts_given_circuit_bits)
            .abs();
        let bc_corr_diff = (ep1.b.common_horizons[1].l_corroboration_given_circuit_bits
            - ep1.c.common_horizons[1].l_corroboration_given_circuit_bits)
            .abs();
        assert!(bc_data_diff < 1e-9);
        assert!(bc_corr_diff < 1e-9);
        assert!(bc_total > 0.0);

        // 100% deterministic across runs & JSON contains no null/NaN/Infinity.
        assert_eq!(
            ep1.c.common_horizons[1].l_total_bits,
            ep2.c.common_horizons[1].l_total_bits
        );
        let row = summarize_task_outcomes(&task, &[ep1]);
        let json = serde_json::to_string(&row).unwrap();
        assert!(!json.contains("null") && !json.contains("NaN") && !json.contains("Infinity"));
    }

    #[test]
    fn archive_state_map_counts_ok_accepts_multi_macro_promotions_and_rejects_mismatches() {
        use crate::structural::{
            DerivationArchiveRecord, FactStatsRecord, FourTermMdlLedger, HeldOriginArchive,
            LoopbackGateEvidence, OriginCausalRole, PromotionArchive,
        };
        use crate::substrate::{NodeId, Primitive, Width, WireDelayMode};
        use crate::verify_m4b::{EquivalenceProofCertificate, PortBijectionSpec};

        let mut base = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let d0 = base.add_node(Primitive::Delay { init: 0 });
        base.connect(
            crate::substrate::SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d0, port: 0 },
        );
        base.connect(
            crate::substrate::SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let macro_def = crate::metrics::MacroDef {
            name: "m".to_owned(),
            body: base.clone(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
        };
        let pc = crate::metrics::PaletteCircuit {
            width: Width::BITS_1,
            num_inputs: 1,
            num_outputs: 1,
            wire_delay: WireDelayMode::Combinational,
            palette: vec![macro_def.clone(), macro_def.clone()],
            nodes: vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Call { macro_id: 1 },
            ],
            edges: vec![],
        };
        let dummy_origin = HeldOriginArchive {
            instance_index: 0,
            host_nodes: vec![NodeId(0)],
            input_edges: vec![],
            output_edges: vec![],
            port_bijection: PortBijectionSpec {
                in_perm_rhs_to_lhs: vec![0],
                out_perm_rhs_to_lhs: vec![0],
            },
            orig_body: base.clone(),
            causal_role: OriginCausalRole::PrimaryOnly,
        };
        let arch = PromotionArchive {
            schema_version: 1,
            provenance_label: "test".to_owned(),
            promotion_tick: 100,
            original_circuit: base.clone(),
            comparator_sites_before: vec![],
            comparator_sites_after: vec![],
            macro_def,
            palette_macro_id: 1,
            held_origins: vec![dummy_origin.clone()],
            derivation: DerivationArchiveRecord {
                kind: "SemanticSignatureJoin".to_owned(),
                axiom_set_version: AXIOM_SET_VERSION.to_owned(),
                derivation_trace: vec![],
                canonical_key: "k".to_owned(),
            },
            promoted_palette_circuit: pc,
            expanded_after_circuit: base,
            certificates: Vec::<EquivalenceProofCertificate>::new(),
            host_pre_promotion_regs: vec![],
            host_post_promotion_regs: vec![],
            per_call_private_regs: vec![(0, vec![0]), (1, vec![0])],
            gate1_loopback: LoopbackGateEvidence {
                segment_loopback_disagreements: 0,
                active_agreeing_comparators: 0,
                suspended_comparators_on_routes: 0,
                loopback_eval_ticks: 0,
            },
            gate2_fact_stats: FactStatsRecord {
                wake_buffer_frames: 0,
                wake_buffer_fact_means: vec![],
                sleep_loopback_frames: 0,
                sleep_loopback_fact_means: vec![],
                sb_kt_match_required: false,
                sb_kt_match_passed: None,
            },
            gate3_mdl_ledger: FourTermMdlLedger::from_components(
                true, 0.0, 20.0, 10.0, 0.0, 5.0, 10.0, 10.0, 0.0,
            ),
            replay_inputs_and_facts: None,
        };
        // 2-macro promotion: total Call count == 2 == per_call_private_regs.len(),
        // and Call count for palette_macro_id == 1 == held_origins.len().
        assert!(archive_state_map_counts_ok(&arch));

        // Missing private register entry must still fail.
        let mut missing_priv = arch.clone();
        missing_priv.per_call_private_regs.pop();
        assert!(!archive_state_map_counts_ok(&missing_priv));

        // Mismatch between new_macro_calls (1) and held_origins.len() (2) must fail.
        let mut wrong_origins = arch;
        wrong_origins.held_origins.push(dummy_origin);
        assert!(!archive_state_map_counts_ok(&wrong_origins));
    }
}
