//! Phase 1 read-only snapshot opportunity census over M4a spontaneous tasks (`S-A`).
//!
//! Enforces strict seed-bank isolation (`HOLDOUT_BANKS`, `2220..=2419`, `2420..=2619`,
//! `20300..=20399`, `20400..=20499`, `60100..=60199`), zero mutation of `ArkheLearner`/RNG/economy, evaluator-only oracle labeling,
//! deduplication of structural occurrences across snapshots, actual-onset vs skipped-onset
//! accessibility tracking, and strict separation of `Clean`, `Noisy`, `fault_stress`, and controls.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::env::{FiniteStateGenerator, FiniteStateSpec};
use crate::metrics::circuit_code_bits_with_tax;
use crate::rng::SeedBank;
use crate::stats::check_m4b_exploratory_seed_range;
use crate::structural::{
    ArkheLearner, EconomyConfig, GrowthConfig, SleepSchedule, derived_wake_sleep_windows,
};
use crate::verify_m4a::tasks::{
    M4aRegime, M4aTaskFamily, M4aTaskKind, M4aTaskSpec, m4a0_task_registry,
};
use crate::verify_m4a::{PortLanguageOracle, label_learner_oracle};
use crate::verify_m4b::controls::{ControlsSuiteReport, run_phase1_controls};
use crate::verify_m4b::subgraphs::{
    CircuitOpportunityAnalysis, DEFAULT_MAX_INTERFACE_INPUTS, DEFAULT_MAX_INTERFACE_OUTPUTS,
    DEFAULT_MAX_INTERFACE_PORTS, DEFAULT_MAX_SUBGRAPH_NODES, EquivalenceClassification,
    InterfaceMetadata, analyze_circuit_opportunities,
};

/// Extrapolated 200-seed runtime gate ceiling in seconds (30 minutes).
pub const PHASE1_RUNTIME_GATE_200_SEEDS_MAX_SECONDS: f64 = 1_800.0;

/// Accessibility category for a deduplicated structural occurrence within one episode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OccurrenceAccessibility {
    /// Observed at least once at an actual sleep onset (just before `run_sleep_segment`).
    ActualOnsetAccessible,
    /// Observed only at skipped scheduled sleep opportunities (`has_scoreable_comparator == false`).
    SkippedOnsetOnly,
}

/// Validates `[seed_offset, seed_offset + seeds * banks)` against all closed and M4b-reserved banks.
///
/// # Errors
///
/// Returns an error if the seed span overlaps any closed holdout or M4b reserved bank, or if
/// `seeds == 0 || banks == 0`.
pub fn check_census_m4b_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
) -> Result<(), String> {
    let span_u128 = u128::from(seeds.max(1) as u64).saturating_mul(u128::from(banks.max(1) as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_m4b_exploratory_seed_range("census-m4b", seed_offset, span)?;
    if seeds == 0 || banks == 0 {
        return Err("census-m4b requires seeds >= 1 and banks >= 1".to_owned());
    }
    Ok(())
}

/// Finite descriptive distribution summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistributionStats {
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

fn summarize_finite(values: &[f64]) -> Option<DistributionStats> {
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
    Some(DistributionStats {
        count,
        mean,
        std_dev,
        min: finite[0],
        p05: linear_quantile(&finite, 0.05),
        median: linear_quantile(&finite, 0.50),
        p95: linear_quantile(&finite, 0.95),
        max: finite[count - 1],
    })
}

/// Runtime projection and 30-minute extrapolation gate status.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuntimeProjection {
    pub measured_seeds: usize,
    pub wall_clock_seconds: f64,
    pub seconds_per_seed: f64,
    pub projected_200_seeds_seconds: f64,
    pub within_30_min_gate: bool,
}

/// Representative top candidate witness recorded for inspection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepresentativeCandidate {
    pub seed: u64,
    pub candidate_class: String,
    pub classification: String,
    pub accessibility: OccurrenceAccessibility,
    pub canonical_key: String,
    pub metadata: InterfaceMetadata,
    pub multiplicity: usize,
    pub optimistic_removable_bits: f64,
    pub min_definition_and_call_bits: f64,
    pub optimistic_net_savings_bits: f64,
    pub exact_net_savings_bits: f64,
    pub l_before_bits: f64,
    pub palette_bits: f64,
    pub circuit_given_palette_bits: f64,
    pub optimistic_break_even_multiplicity: Option<usize>,
    pub exact_break_even_multiplicity: Option<usize>,
}

/// Aggregated interface-size sensitivity row for a task cell (`max_total_ports in 2..=6`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskInterfaceSensitivityRow {
    pub max_total_ports: usize,
    pub circuits_with_repeated_cone: usize,
    pub circuits_with_profitable_repeated: usize,
    pub max_repeated_optimistic_bits: Option<f64>,
    pub max_repeated_exact_bits: Option<f64>,
    pub circuits_with_nontrivial_h7: usize,
    pub circuits_with_profitable_h7: usize,
    pub max_h7_optimistic_bits: Option<f64>,
    pub max_h7_exact_bits: Option<f64>,
}

/// Per-task Phase 1 census summary across all evaluated seeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CensusTaskRow {
    pub task_id: String,
    pub kind: String,
    pub width_bits: u8,
    pub regime: String,
    pub stratum: String,
    pub is_fault_stress: bool,
    pub horizon: u64,
    pub target_port: u16,
    pub seeds_tested: usize,
    pub held_circuits: usize,
    pub episodes_with_actual_onset: usize,
    pub episodes_without_onset: usize,
    pub total_actual_onsets: u64,
    pub total_skipped_opportunities: u64,
    pub already_correct_target_port_at_end: usize,
    pub already_correct_all_ports_at_end: usize,
    pub already_correct_target_port_at_first_onset: usize,
    pub candidate_bearing_circuits_actual_onset: usize,
    pub candidate_bearing_circuits_skipped_only: usize,
    pub candidate_bearing_circuits_any: usize,
    pub repeated_cone_circuits_actual_onset: usize,
    pub repeated_cone_circuits_skipped_only: usize,
    pub repeated_cone_circuits_any: usize,
    pub repeated_cone_optimistic_profitable_circuits: usize,
    pub repeated_cone_exact_profitable_circuits: usize,
    pub nontrivial_h7_circuits_actual_onset: usize,
    pub nontrivial_h7_circuits_skipped_only: usize,
    pub nontrivial_h7_circuits_any: usize,
    pub nontrivial_h7_optimistic_profitable_circuits: usize,
    pub nontrivial_h7_exact_profitable_circuits: usize,
    pub trivial_equiv_circuits_any: usize,
    pub optimistic_profitable_circuits_actual_onset: usize,
    pub optimistic_profitable_circuits_skipped_only: usize,
    pub optimistic_profitable_circuits_any: usize,
    pub exact_profitable_circuits_actual_onset: usize,
    pub exact_profitable_circuits_skipped_only: usize,
    pub exact_profitable_circuits_any: usize,
    pub dedup_repeated_occurrences_actual_onset: usize,
    pub dedup_repeated_occurrences_skipped_only: usize,
    pub dedup_h7_occurrences_actual_onset: usize,
    pub dedup_h7_occurrences_skipped_only: usize,
    pub final_node_count_stats: Option<DistributionStats>,
    pub final_circuit_bits_stats: Option<DistributionStats>,
    pub best_optimistic_savings_stats: Option<DistributionStats>,
    pub best_exact_savings_stats: Option<DistributionStats>,
    pub best_repeated_exact_savings_stats: Option<DistributionStats>,
    pub best_h7_exact_savings_stats: Option<DistributionStats>,
    pub interface_sensitivity: Vec<TaskInterfaceSensitivityRow>,
    pub cliff_counters: CliffCountersSummary,
    pub guardrail_bound_runs: usize,
    pub top_candidates: Vec<RepresentativeCandidate>,
}

/// Stratum-level summary keeping `Clean`, `Noisy`, and `fault_stress` strictly separated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CensusStratumSummary {
    pub stratum: String,
    pub task_count: usize,
    pub episode_count: usize,
    pub episodes_with_actual_onset: usize,
    pub episodes_without_onset: usize,
    pub already_correct_target_port_at_end: usize,
    pub candidate_bearing_circuits_actual_onset: usize,
    pub candidate_bearing_circuits_skipped_only: usize,
    pub repeated_cone_circuits_any: usize,
    pub nontrivial_h7_circuits_any: usize,
    pub optimistic_profitable_circuits_actual_onset: usize,
    pub optimistic_profitable_circuits_skipped_only: usize,
    pub exact_profitable_circuits_actual_onset: usize,
    pub exact_profitable_circuits_skipped_only: usize,
    pub dedup_repeated_occurrences_actual_onset: usize,
    pub dedup_repeated_occurrences_skipped_only: usize,
    pub dedup_h7_occurrences_actual_onset: usize,
    pub dedup_h7_occurrences_skipped_only: usize,
    pub max_optimistic_savings_bits: Option<f64>,
    pub max_exact_savings_bits: Option<f64>,
    pub guardrail_bound_runs: usize,
}

/// Complete Phase 1 opportunity census report emitted by `arkhe census-m4b`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CensusM4bReport {
    pub provenance: BuildProvenance,
    pub seed_offset: u64,
    pub seeds_per_bank: usize,
    pub banks: usize,
    pub total_seeds: usize,
    pub threads_used: usize,
    pub schedule: String,
    pub max_interface_inputs: usize,
    pub max_interface_outputs: usize,
    pub max_interface_ports: usize,
    pub max_subgraph_nodes: usize,
    pub runtime_projection: RuntimeProjection,
    pub cliff_counters_total: CliffCountersSummary,
    pub guardrail_bound_runs_total: usize,
    pub strata: Vec<CensusStratumSummary>,
    pub tasks: Vec<CensusTaskRow>,
    /// Positive/negative apparatus controls strictly excluded from spontaneous counts.
    pub controls: ControlsSuiteReport,
}

#[derive(Clone, Copy, Default)]
struct AccFlags {
    actual_onset: bool,
    skipped_slot: bool,
}

impl AccFlags {
    fn record(&mut self, is_actual_onset: bool) {
        if is_actual_onset {
            self.actual_onset = true;
        } else {
            self.skipped_slot = true;
        }
    }

    fn accessibility(self) -> OccurrenceAccessibility {
        if self.actual_onset {
            OccurrenceAccessibility::ActualOnsetAccessible
        } else {
            OccurrenceAccessibility::SkippedOnsetOnly
        }
    }
}

type PortCapStatsMap = BTreeMap<
    usize,
    (
        bool,
        bool,
        Option<f64>,
        Option<f64>,
        bool,
        bool,
        Option<f64>,
        Option<f64>,
    ),
>;

#[derive(Clone, Debug)]
struct EpisodeCensusOutcome {
    actual_onsets: u64,
    skipped_opportunities: u64,
    target_correct_at_end: bool,
    all_ports_correct_at_end: bool,
    target_correct_at_first_onset: bool,
    final_node_count: usize,
    final_circuit_bits: f64,
    cliff: CliffCountersSummary,
    guardrail_bound: bool,
    has_repeated_actual: bool,
    has_repeated_skipped_only: bool,
    has_repeated_any: bool,
    has_repeated_opt_prof: bool,
    has_repeated_exact_prof: bool,
    has_h7_actual: bool,
    has_h7_skipped_only: bool,
    has_h7_any: bool,
    has_h7_opt_prof: bool,
    has_h7_exact_prof: bool,
    has_trivial_equiv_any: bool,
    has_opt_prof_actual: bool,
    has_opt_prof_skipped_only: bool,
    has_exact_prof_actual: bool,
    has_exact_prof_skipped_only: bool,
    dedup_repeated_actual: usize,
    dedup_repeated_skipped_only: usize,
    dedup_h7_actual: usize,
    dedup_h7_skipped_only: usize,
    best_opt_any: Option<f64>,
    best_exact_any: Option<f64>,
    best_repeated_exact_any: Option<f64>,
    best_h7_exact_any: Option<f64>,
    per_port_cap_stats: PortCapStatsMap,
    best_candidates: Vec<RepresentativeCandidate>,
}

fn learner_has_scoreable_sa(learner: &ArkheLearner) -> bool {
    learner
        .editable()
        .economy()
        .comparators()
        .iter()
        .any(|comp| learner.comparator_is_scoreable_for_sleep(comp, SleepSchedule::ConsistencyOnly))
}

#[derive(Default)]
struct EpisodeAccumulator {
    epoch_cache: BTreeMap<u64, CircuitOpportunityAnalysis>,
    repeated_occ: BTreeMap<(String, String, usize), AccFlags>,
    h7_occ: BTreeMap<(String, String, usize), AccFlags>,
    has_repeated_actual: bool,
    has_repeated_skipped: bool,
    has_repeated_opt_prof: bool,
    has_repeated_exact_prof: bool,
    has_h7_actual: bool,
    has_h7_skipped: bool,
    has_h7_opt_prof: bool,
    has_h7_exact_prof: bool,
    has_trivial_equiv: bool,
    has_opt_prof_actual: bool,
    has_opt_prof_skipped: bool,
    has_exact_prof_actual: bool,
    has_exact_prof_skipped: bool,
    best_opt_any: Option<f64>,
    best_exact_any: Option<f64>,
    best_repeated_exact_any: Option<f64>,
    best_h7_exact_any: Option<f64>,
    per_port_cap_stats: PortCapStatsMap,
    witnesses: BTreeMap<(String, String), RepresentativeCandidate>,
}

impl EpisodeAccumulator {
    fn observe_snapshot(
        &mut self,
        seed: u64,
        learner: &ArkheLearner,
        is_actual_onset: bool,
        split_code_tax: bool,
    ) {
        let epoch = learner.editable().structure_epoch();
        let analysis = self
            .epoch_cache
            .entry(epoch)
            .or_insert_with(|| {
                analyze_circuit_opportunities(
                    learner.editable().circuit(),
                    DEFAULT_MAX_INTERFACE_INPUTS,
                    DEFAULT_MAX_INTERFACE_OUTPUTS,
                    DEFAULT_MAX_INTERFACE_PORTS,
                    split_code_tax,
                )
            })
            .clone();

        if !analysis.repeated_cones.is_empty() {
            if is_actual_onset {
                self.has_repeated_actual = true;
            } else {
                self.has_repeated_skipped = true;
            }
        }
        if !analysis.nontrivial_h7_candidates.is_empty() {
            if is_actual_onset {
                self.has_h7_actual = true;
            } else {
                self.has_h7_skipped = true;
            }
        }
        if analysis
            .equivalence_candidates
            .iter()
            .any(|e| e.classification == EquivalenceClassification::TrivialIdentity)
        {
            self.has_trivial_equiv = true;
        }

        if let Some(bo) = analysis.best_optimistic_savings_bits {
            self.best_opt_any = Some(self.best_opt_any.map_or(bo, |prev| prev.max(bo)));
            if bo > 0.0 {
                if is_actual_onset {
                    self.has_opt_prof_actual = true;
                } else {
                    self.has_opt_prof_skipped = true;
                }
            }
        }
        if let Some(be) = analysis.best_exact_savings_bits {
            self.best_exact_any = Some(self.best_exact_any.map_or(be, |prev| prev.max(be)));
            if be > 0.0 {
                if is_actual_onset {
                    self.has_exact_prof_actual = true;
                } else {
                    self.has_exact_prof_skipped = true;
                }
            }
        }

        for rep in &analysis.repeated_cones {
            if rep.optimistic_net_savings_bits > 0.0 {
                self.has_repeated_opt_prof = true;
            }
            if rep.whole_graph_cost.net_savings_bits > 0.0 {
                self.has_repeated_exact_prof = true;
            }
            let b = rep.whole_graph_cost.net_savings_bits;
            self.best_repeated_exact_any =
                Some(self.best_repeated_exact_any.map_or(b, |prev| prev.max(b)));

            if rep.is_maximal {
                let mut ctx_counts: BTreeMap<&str, usize> = BTreeMap::new();
                for ctx in &rep.occurrence_context_keys {
                    let ord = ctx_counts.entry(ctx.as_str()).or_insert(0);
                    let occ_key = (rep.port_permuted_key.clone(), ctx.clone(), *ord);
                    *ord += 1;
                    self.repeated_occ
                        .entry(occ_key)
                        .or_default()
                        .record(is_actual_onset);
                }
            }

            let w_key = ("repeated".to_owned(), rep.port_permuted_key.clone());
            let cand = RepresentativeCandidate {
                seed,
                candidate_class: "repeated_cone".to_owned(),
                classification: "identical_or_port_permuted".to_owned(),
                accessibility: if is_actual_onset {
                    OccurrenceAccessibility::ActualOnsetAccessible
                } else {
                    OccurrenceAccessibility::SkippedOnsetOnly
                },
                canonical_key: rep.port_permuted_key.clone(),
                metadata: rep.metadata.clone(),
                multiplicity: rep.non_overlapping_multiplicity,
                optimistic_removable_bits: rep.optimistic_removable_bits,
                min_definition_and_call_bits: rep.min_definition_and_call_bits,
                optimistic_net_savings_bits: rep.optimistic_net_savings_bits,
                exact_net_savings_bits: rep.whole_graph_cost.net_savings_bits,
                l_before_bits: rep.whole_graph_cost.l_before_bits,
                palette_bits: rep.whole_graph_cost.palette_bits,
                circuit_given_palette_bits: rep.whole_graph_cost.circuit_given_palette_bits,
                optimistic_break_even_multiplicity: rep.optimistic_break_even_multiplicity,
                exact_break_even_multiplicity: rep.exact_break_even_multiplicity,
            };
            self.witnesses
                .entry(w_key)
                .and_modify(|prev| {
                    if is_actual_onset {
                        prev.accessibility = OccurrenceAccessibility::ActualOnsetAccessible;
                    }
                    if cand.exact_net_savings_bits > prev.exact_net_savings_bits {
                        *prev = cand.clone();
                    }
                })
                .or_insert(cand);
        }

        for h7 in &analysis.nontrivial_h7_candidates {
            if h7.optimistic_net_savings_bits > 0.0 {
                self.has_h7_opt_prof = true;
            }
            if h7.whole_graph_cost.net_savings_bits > 0.0 {
                self.has_h7_exact_prof = true;
            }
            let b = h7.whole_graph_cost.net_savings_bits;
            self.best_h7_exact_any = Some(self.best_h7_exact_any.map_or(b, |prev| prev.max(b)));

            let pair_key = format!("{}<=>{}", h7.key_a, h7.key_b);
            if h7.is_maximal {
                let mut ctx_counts: BTreeMap<&str, usize> = BTreeMap::new();
                for ctx in &h7.occurrence_context_keys {
                    let ord = ctx_counts.entry(ctx.as_str()).or_insert(0);
                    let occ_key = (pair_key.clone(), ctx.clone(), *ord);
                    *ord += 1;
                    self.h7_occ
                        .entry(occ_key)
                        .or_default()
                        .record(is_actual_onset);
                }
            }

            let w_key = ("nontrivial_h7".to_owned(), pair_key.clone());
            let cand = RepresentativeCandidate {
                seed,
                candidate_class: "distinct_equivalent_form".to_owned(),
                classification: format!("{:?}", h7.classification),
                accessibility: if is_actual_onset {
                    OccurrenceAccessibility::ActualOnsetAccessible
                } else {
                    OccurrenceAccessibility::SkippedOnsetOnly
                },
                canonical_key: pair_key,
                metadata: h7.metadata_canonical.clone(),
                multiplicity: h7.disjoint_instances_total,
                optimistic_removable_bits: h7.optimistic_removable_bits,
                min_definition_and_call_bits: h7.min_definition_and_call_bits,
                optimistic_net_savings_bits: h7.optimistic_net_savings_bits,
                exact_net_savings_bits: h7.whole_graph_cost.net_savings_bits,
                l_before_bits: h7.whole_graph_cost.l_before_bits,
                palette_bits: h7.whole_graph_cost.palette_bits,
                circuit_given_palette_bits: h7.whole_graph_cost.circuit_given_palette_bits,
                optimistic_break_even_multiplicity: h7.optimistic_break_even_multiplicity,
                exact_break_even_multiplicity: h7.exact_break_even_multiplicity,
            };
            self.witnesses
                .entry(w_key)
                .and_modify(|prev| {
                    if is_actual_onset {
                        prev.accessibility = OccurrenceAccessibility::ActualOnsetAccessible;
                    }
                    if cand.exact_net_savings_bits > prev.exact_net_savings_bits {
                        *prev = cand.clone();
                    }
                })
                .or_insert(cand);
        }

        for row in &analysis.interface_sensitivity {
            let slot = self
                .per_port_cap_stats
                .entry(row.max_total_ports)
                .or_insert((false, false, None, None, false, false, None, None));
            if row.repeated_cone_groups > 0 {
                slot.0 = true;
            }
            if row.best_repeated_exact_bits.is_some_and(|b| b > 0.0) {
                slot.1 = true;
            }
            if let Some(o) = row.best_repeated_optimistic_bits {
                slot.2 = Some(slot.2.map_or(o, |p| p.max(o)));
            }
            if let Some(e) = row.best_repeated_exact_bits {
                slot.3 = Some(slot.3.map_or(e, |p| p.max(e)));
            }
            if row.nontrivial_h7_pairs > 0 {
                slot.4 = true;
            }
            if row.best_h7_exact_bits.is_some_and(|b| b > 0.0) {
                slot.5 = true;
            }
            if let Some(o) = row.best_h7_optimistic_bits {
                slot.6 = Some(slot.6.map_or(o, |p| p.max(o)));
            }
            if let Some(e) = row.best_h7_exact_bits {
                slot.7 = Some(slot.7.map_or(e, |p| p.max(e)));
            }
        }
    }
}

fn run_single_sp_seed_census(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
) -> EpisodeCensusOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_wake = GrowthConfig::default();
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_wake);
    let sb = SeedBank::new(seed);
    let split_code_tax = econ_cfg.split_code_tax;

    // Step 1: Run paired wake-only prefix to get exact R2 `wake_node_evals` ceiling and `sa_fork`
    // (100% bit-identical to `explore-m4a` / `verify-m4a` canonical S-A trajectory).
    let mut env_wake = task.build_environment(sb).expect("valid M4a environment");
    let channels = env_wake.generator().channels();
    let mut wake_learner = ArkheLearner::new_with_config(
        task.width,
        channels,
        task.wire_delay,
        econ_cfg,
        growth_wake,
        sb,
    )
    .expect("valid ArkheLearner");
    let total_budget = task.horizon.saturating_mul(100);
    let mut wake_budget = TickBudget::new(total_budget);
    let start_ledger_wake = wake_learner.compute_ledger();
    let start_ticks_wake = start_ledger_wake.total_substrate_ticks();
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];

    let mut acc = EpisodeAccumulator::default();
    let mut wake_in_seg = 0u64;
    let mut pre_onset_skipped = 0u64;
    let mut sa_fork: Option<(
        ArkheLearner,
        crate::env::NoisyEnvironment<crate::env::TierGenerator>,
        TickBudget,
    )> = None;

    loop {
        let elapsed_before = wake_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks_wake);
        if elapsed_before >= task.horizon {
            break;
        }
        let _ = wake_learner.predict(&mut wake_budget);
        env_wake.step_frame(&mut clean, &mut obs);
        let _ = wake_learner.observe(&obs, &mut wake_budget);
        wake_in_seg += 1;

        let elapsed = wake_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks_wake);
        if task.horizon.saturating_sub(elapsed) == 0 {
            break;
        }

        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            if sa_fork.is_none() {
                if learner_has_scoreable_sa(&wake_learner) {
                    sa_fork = Some((wake_learner.clone(), env_wake.clone(), wake_budget));
                } else {
                    pre_onset_skipped += 1;
                    acc.observe_snapshot(seed, &wake_learner, false, split_code_tax);
                }
            }
        }
    }

    let wake_node_evals = wake_learner
        .compute_ledger()
        .total_node_evals()
        .saturating_sub(start_ledger_wake.total_node_evals());

    // Step 2: If onset occurred, resume canonical S-A from `sa_fork` with R2 `wake_node_evals` cap.
    let (final_learner, actual_onsets, skipped_opportunities, target_correct_at_first_onset) =
        if let Some((mut sa_learner, mut sa_env, mut sa_budget)) = sa_fork {
            sa_learner.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
            sa_learner.add_skipped_sleep_segments(pre_onset_skipped);
            sa_learner.set_episode_node_eval_envelope(
                Some(
                    start_ledger_wake
                        .total_node_evals()
                        .saturating_add(wake_node_evals),
                ),
                Some(start_ticks_wake.saturating_add(task.horizon)),
            );

            let mut wake_seg = 0u64;
            let mut enter_immediately = true;
            let mut actual_onsets = 0u64;
            let mut skipped_after = 0u64;
            let mut first_onset_target_ok = false;

            loop {
                if !enter_immediately {
                    let elapsed_before = sa_learner
                        .compute_ledger()
                        .total_substrate_ticks()
                        .saturating_sub(start_ticks_wake);
                    if elapsed_before >= task.horizon {
                        break;
                    }
                    let _ = sa_learner.predict(&mut sa_budget);
                    sa_env.step_frame(&mut clean, &mut obs);
                    let _ = sa_learner.observe(&obs, &mut sa_budget);
                    wake_seg += 1;
                }
                let resumed = enter_immediately;
                enter_immediately = false;

                let elapsed = sa_learner
                    .compute_ledger()
                    .total_substrate_ticks()
                    .saturating_sub(start_ticks_wake);
                let remaining = task.horizon.saturating_sub(elapsed);
                if remaining == 0 {
                    break;
                }

                if resumed || wake_seg >= w_wake {
                    wake_seg = 0;
                    if sa_learner.has_scoreable_comparator_for_sleep() {
                        if actual_onsets == 0 {
                            let lbl = label_learner_oracle(&sa_learner, spec, oracle);
                            first_onset_target_ok = lbl
                                .oracle_correct_ports
                                .get(usize::from(task.target_port))
                                .copied()
                                .unwrap_or(false);
                        }
                        acc.observe_snapshot(seed, &sa_learner, true, split_code_tax);
                        actual_onsets += 1;
                        let seg_ticks = w_sleep.min(remaining);
                        let _ = sa_learner.run_sleep_segment(seg_ticks);
                    } else {
                        acc.observe_snapshot(seed, &sa_learner, false, split_code_tax);
                        skipped_after += 1;
                        sa_learner.record_skipped_sleep_segment();
                    }
                }
            }

            (
                sa_learner,
                actual_onsets,
                pre_onset_skipped + skipped_after,
                first_onset_target_ok,
            )
        } else {
            (wake_learner, 0u64, pre_onset_skipped, false)
        };

    let end_labels = label_learner_oracle(&final_learner, spec, oracle);
    let target_correct_at_end = end_labels
        .oracle_correct_ports
        .get(usize::from(task.target_port))
        .copied()
        .unwrap_or(false);
    let all_ports_correct_at_end = !end_labels.oracle_correct_ports.is_empty()
        && end_labels.oracle_correct_ports.iter().all(|&ok| ok);

    let tel = final_learner.telemetry();
    let cliff = CliffCountersSummary::from(&tel);
    let guardrail_bound = cliff.guardrail_bound();

    let mut dedup_repeated_actual = 0usize;
    let mut dedup_repeated_skipped_only = 0usize;
    for flags in acc.repeated_occ.values() {
        match flags.accessibility() {
            OccurrenceAccessibility::ActualOnsetAccessible => dedup_repeated_actual += 1,
            OccurrenceAccessibility::SkippedOnsetOnly => dedup_repeated_skipped_only += 1,
        }
    }

    let mut dedup_h7_actual = 0usize;
    let mut dedup_h7_skipped_only = 0usize;
    for flags in acc.h7_occ.values() {
        match flags.accessibility() {
            OccurrenceAccessibility::ActualOnsetAccessible => dedup_h7_actual += 1,
            OccurrenceAccessibility::SkippedOnsetOnly => dedup_h7_skipped_only += 1,
        }
    }

    let mut best_candidates: Vec<RepresentativeCandidate> = acc.witnesses.into_values().collect();
    best_candidates.sort_by(|a, b| {
        b.exact_net_savings_bits
            .total_cmp(&a.exact_net_savings_bits)
            .then_with(|| {
                b.optimistic_net_savings_bits
                    .total_cmp(&a.optimistic_net_savings_bits)
            })
    });
    best_candidates.truncate(3);

    EpisodeCensusOutcome {
        actual_onsets,
        skipped_opportunities,
        target_correct_at_end,
        all_ports_correct_at_end,
        target_correct_at_first_onset,
        final_node_count: final_learner.editable().circuit().node_count(),
        final_circuit_bits: circuit_code_bits_with_tax(
            final_learner.editable().circuit(),
            0,
            split_code_tax,
        ),
        cliff,
        guardrail_bound,
        has_repeated_actual: acc.has_repeated_actual,
        has_repeated_skipped_only: !acc.has_repeated_actual && acc.has_repeated_skipped,
        has_repeated_any: acc.has_repeated_actual || acc.has_repeated_skipped,
        has_repeated_opt_prof: acc.has_repeated_opt_prof,
        has_repeated_exact_prof: acc.has_repeated_exact_prof,
        has_h7_actual: acc.has_h7_actual,
        has_h7_skipped_only: !acc.has_h7_actual && acc.has_h7_skipped,
        has_h7_any: acc.has_h7_actual || acc.has_h7_skipped,
        has_h7_opt_prof: acc.has_h7_opt_prof,
        has_h7_exact_prof: acc.has_h7_exact_prof,
        has_trivial_equiv_any: acc.has_trivial_equiv,
        has_opt_prof_actual: acc.has_opt_prof_actual,
        has_opt_prof_skipped_only: !acc.has_opt_prof_actual && acc.has_opt_prof_skipped,
        has_exact_prof_actual: acc.has_exact_prof_actual,
        has_exact_prof_skipped_only: !acc.has_exact_prof_actual && acc.has_exact_prof_skipped,
        dedup_repeated_actual,
        dedup_repeated_skipped_only,
        dedup_h7_actual,
        dedup_h7_skipped_only,
        best_opt_any: acc.best_opt_any,
        best_exact_any: acc.best_exact_any,
        best_repeated_exact_any: acc.best_repeated_exact_any,
        best_h7_exact_any: acc.best_h7_exact_any,
        per_port_cap_stats: acc.per_port_cap_stats,
        best_candidates,
    }
}

fn task_stratum(task: &M4aTaskSpec) -> (&'static str, bool) {
    let is_fault = task.kind == M4aTaskKind::SpChannelFault;
    let stratum = match (task.regime, is_fault) {
        (M4aRegime::Clean, false) => "clean_sp",
        (M4aRegime::Noisy, false) => "noisy_sp",
        (M4aRegime::Clean, true) => "fault_stress_clean",
        (M4aRegime::Noisy, true) => "fault_stress_noisy",
    };
    (stratum, is_fault)
}

fn kind_label(kind: M4aTaskKind) -> &'static str {
    match kind {
        M4aTaskKind::SpMultiViewPeriodic => "MV_Periodic",
        M4aTaskKind::SpMultiViewLfsr => "MV_Lfsr",
        M4aTaskKind::SpPeriod6LagRedundancy => "Period6_LagRedundancy",
        M4aTaskKind::SpChannelFault => "ChannelFault",
        _ => "Other",
    }
}

fn regime_label(regime: M4aRegime) -> &'static str {
    match regime {
        M4aRegime::Clean => "clean",
        M4aRegime::Noisy => "noisy",
    }
}

/// Runs the Phase 1 read-only snapshot census on the 16 M4a spontaneous (`SP`) tasks under **S-A**
/// plus separate positive/negative controls across `[seed_offset, seed_offset + seeds * banks)`.
///
/// # Errors
///
/// Returns an error if the seed range overlaps any permanently closed or M4b-reserved bank.
pub fn run_census_m4b(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    threads: Option<usize>,
) -> Result<CensusM4bReport, String> {
    check_census_m4b_seed_range(seed_offset, seeds, banks)?;
    let total_seeds = seeds * banks;

    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == M4aTaskFamily::Sp)
        .collect();
    let task_meta: Vec<(FiniteStateSpec, PortLanguageOracle)> = tasks
        .iter()
        .map(|t| {
            let spec = t
                .to_clean_finite_state_spec()
                .expect("registered SP task spec exports cleanly");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            (spec, oracle)
        })
        .collect();

    let default_threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .max(1);
    let requested_threads = threads.unwrap_or(default_threads).max(1);

    let mut work_items = Vec::with_capacity(tasks.len() * total_seeds);
    for seed_idx in 0..total_seeds {
        for task_idx in 0..tasks.len() {
            work_items.push((task_idx, seed_idx));
        }
    }
    let threads_used = requested_threads.min(work_items.len()).max(1);

    let slots: Vec<Vec<Mutex<Option<EpisodeCensusOutcome>>>> = (0..tasks.len())
        .map(|_| (0..total_seeds).map(|_| Mutex::new(None)).collect())
        .collect();
    let next_idx = AtomicUsize::new(0);

    let overall_start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads_used {
            let next_ref = &next_idx;
            let items_ref = &work_items;
            let tasks_ref = &tasks;
            let meta_ref = &task_meta;
            let slots_ref = &slots;
            s.spawn(move || {
                loop {
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    if idx >= items_ref.len() {
                        break;
                    }
                    let (task_idx, seed_idx) = items_ref[idx];
                    let seed = seed_offset.saturating_add(seed_idx as u64);
                    let res = run_single_sp_seed_census(
                        &tasks_ref[task_idx],
                        &meta_ref[task_idx].0,
                        &meta_ref[task_idx].1,
                        seed,
                    );
                    *slots_ref[task_idx][seed_idx]
                        .lock()
                        .expect("census-m4b slot lock") = Some(res);
                }
            });
        }
    });
    let wall_clock_seconds = overall_start.elapsed().as_secs_f64();

    let controls = run_phase1_controls();

    let seconds_per_seed = wall_clock_seconds / (total_seeds as f64);
    let projected_200_seeds_seconds = seconds_per_seed * 200.0;
    let runtime_projection = RuntimeProjection {
        measured_seeds: total_seeds,
        wall_clock_seconds,
        seconds_per_seed,
        projected_200_seeds_seconds,
        within_30_min_gate: projected_200_seeds_seconds
            <= PHASE1_RUNTIME_GATE_200_SEEDS_MAX_SECONDS,
    };

    let mut task_rows = Vec::with_capacity(tasks.len());
    let mut cliff_totals = CliffCountersSummary::default();
    let mut guardrail_runs_total = 0usize;

    for (task_idx, task) in tasks.iter().enumerate() {
        let outcomes: Vec<EpisodeCensusOutcome> = slots[task_idx]
            .iter()
            .map(|m| m.lock().expect("slot").take().expect("computed"))
            .collect();
        let (stratum, is_fault_stress) = task_stratum(task);

        let mut cliff = CliffCountersSummary::default();
        let mut guardrail_bound_runs = 0usize;
        let mut episodes_with_actual_onset = 0usize;
        let mut total_actual_onsets = 0u64;
        let mut total_skipped_opportunities = 0u64;
        let mut target_ok_end = 0usize;
        let mut all_ok_end = 0usize;
        let mut target_ok_onset = 0usize;

        let mut cand_actual = 0usize;
        let mut cand_skipped_only = 0usize;
        let mut cand_any = 0usize;
        let mut rep_actual = 0usize;
        let mut rep_skipped_only = 0usize;
        let mut rep_any = 0usize;
        let mut rep_opt_prof = 0usize;
        let mut rep_exact_prof = 0usize;
        let mut h7_actual = 0usize;
        let mut h7_skipped_only = 0usize;
        let mut h7_any = 0usize;
        let mut h7_opt_prof = 0usize;
        let mut h7_exact_prof = 0usize;
        let mut triv_any = 0usize;
        let mut opt_prof_actual = 0usize;
        let mut opt_prof_skipped_only = 0usize;
        let mut opt_prof_any = 0usize;
        let mut exact_prof_actual = 0usize;
        let mut exact_prof_skipped_only = 0usize;
        let mut exact_prof_any = 0usize;
        let mut dedup_rep_actual = 0usize;
        let mut dedup_rep_skipped = 0usize;
        let mut dedup_h7_actual = 0usize;
        let mut dedup_h7_skipped = 0usize;

        let mut node_counts = Vec::with_capacity(outcomes.len());
        let mut circ_bits = Vec::with_capacity(outcomes.len());
        let mut best_opts = Vec::new();
        let mut best_exacts = Vec::new();
        let mut best_rep_exacts = Vec::new();
        let mut best_h7_exacts = Vec::new();
        let mut all_top_cands = Vec::new();

        for o in &outcomes {
            cliff.accumulate(&o.cliff);
            cliff_totals.accumulate(&o.cliff);
            if o.guardrail_bound {
                guardrail_bound_runs += 1;
                guardrail_runs_total += 1;
            }
            if o.actual_onsets > 0 {
                episodes_with_actual_onset += 1;
            }
            total_actual_onsets += o.actual_onsets;
            total_skipped_opportunities += o.skipped_opportunities;
            if o.target_correct_at_end {
                target_ok_end += 1;
            }
            if o.all_ports_correct_at_end {
                all_ok_end += 1;
            }
            if o.target_correct_at_first_onset {
                target_ok_onset += 1;
            }

            let has_cand_actual = o.has_repeated_actual || o.has_h7_actual;
            let has_cand_any = o.has_repeated_any || o.has_h7_any;
            let has_cand_skipped_only = has_cand_any && !has_cand_actual;
            if has_cand_actual {
                cand_actual += 1;
            }
            if has_cand_skipped_only {
                cand_skipped_only += 1;
            }
            if has_cand_any {
                cand_any += 1;
            }
            if o.has_repeated_actual {
                rep_actual += 1;
            }
            if o.has_repeated_skipped_only {
                rep_skipped_only += 1;
            }
            if o.has_repeated_any {
                rep_any += 1;
            }
            if o.has_repeated_opt_prof {
                rep_opt_prof += 1;
            }
            if o.has_repeated_exact_prof {
                rep_exact_prof += 1;
            }
            if o.has_h7_actual {
                h7_actual += 1;
            }
            if o.has_h7_skipped_only {
                h7_skipped_only += 1;
            }
            if o.has_h7_any {
                h7_any += 1;
            }
            if o.has_h7_opt_prof {
                h7_opt_prof += 1;
            }
            if o.has_h7_exact_prof {
                h7_exact_prof += 1;
            }
            if o.has_trivial_equiv_any {
                triv_any += 1;
            }
            if o.has_opt_prof_actual {
                opt_prof_actual += 1;
            }
            if o.has_opt_prof_skipped_only {
                opt_prof_skipped_only += 1;
            }
            if o.has_opt_prof_actual || o.has_opt_prof_skipped_only {
                opt_prof_any += 1;
            }
            if o.has_exact_prof_actual {
                exact_prof_actual += 1;
            }
            if o.has_exact_prof_skipped_only {
                exact_prof_skipped_only += 1;
            }
            if o.has_exact_prof_actual || o.has_exact_prof_skipped_only {
                exact_prof_any += 1;
            }
            dedup_rep_actual += o.dedup_repeated_actual;
            dedup_rep_skipped += o.dedup_repeated_skipped_only;
            dedup_h7_actual += o.dedup_h7_actual;
            dedup_h7_skipped += o.dedup_h7_skipped_only;

            node_counts.push(o.final_node_count as f64);
            circ_bits.push(o.final_circuit_bits);
            if let Some(v) = o.best_opt_any {
                best_opts.push(v);
            }
            if let Some(v) = o.best_exact_any {
                best_exacts.push(v);
            }
            if let Some(v) = o.best_repeated_exact_any {
                best_rep_exacts.push(v);
            }
            if let Some(v) = o.best_h7_exact_any {
                best_h7_exacts.push(v);
            }
            all_top_cands.extend(o.best_candidates.iter().cloned());
        }

        all_top_cands.sort_by(|a, b| {
            b.exact_net_savings_bits
                .total_cmp(&a.exact_net_savings_bits)
                .then_with(|| {
                    b.optimistic_net_savings_bits
                        .total_cmp(&a.optimistic_net_savings_bits)
                })
                .then_with(|| a.seed.cmp(&b.seed))
        });
        let mut seen_keys = BTreeSet::new();
        let mut top_candidates = Vec::new();
        for c in all_top_cands {
            if seen_keys.insert((c.candidate_class.clone(), c.canonical_key.clone())) {
                top_candidates.push(c);
                if top_candidates.len() >= 3 {
                    break;
                }
            }
        }

        let mut interface_sensitivity = Vec::new();
        for port_cap in 2..=DEFAULT_MAX_INTERFACE_PORTS {
            let mut circ_rep = 0usize;
            let mut circ_rep_prof = 0usize;
            let mut max_rep_opt: Option<f64> = None;
            let mut max_rep_ex: Option<f64> = None;
            let mut circ_h7 = 0usize;
            let mut circ_h7_prof = 0usize;
            let mut max_h7_opt: Option<f64> = None;
            let mut max_h7_ex: Option<f64> = None;
            for o in &outcomes {
                if let Some(&(r_has, r_prof, ro, re, h_has, h_prof, ho, he)) =
                    o.per_port_cap_stats.get(&port_cap)
                {
                    if r_has {
                        circ_rep += 1;
                    }
                    if r_prof {
                        circ_rep_prof += 1;
                    }
                    if let Some(v) = ro {
                        max_rep_opt = Some(max_rep_opt.map_or(v, |p| p.max(v)));
                    }
                    if let Some(v) = re {
                        max_rep_ex = Some(max_rep_ex.map_or(v, |p| p.max(v)));
                    }
                    if h_has {
                        circ_h7 += 1;
                    }
                    if h_prof {
                        circ_h7_prof += 1;
                    }
                    if let Some(v) = ho {
                        max_h7_opt = Some(max_h7_opt.map_or(v, |p| p.max(v)));
                    }
                    if let Some(v) = he {
                        max_h7_ex = Some(max_h7_ex.map_or(v, |p| p.max(v)));
                    }
                }
            }
            interface_sensitivity.push(TaskInterfaceSensitivityRow {
                max_total_ports: port_cap,
                circuits_with_repeated_cone: circ_rep,
                circuits_with_profitable_repeated: circ_rep_prof,
                max_repeated_optimistic_bits: max_rep_opt,
                max_repeated_exact_bits: max_rep_ex,
                circuits_with_nontrivial_h7: circ_h7,
                circuits_with_profitable_h7: circ_h7_prof,
                max_h7_optimistic_bits: max_h7_opt,
                max_h7_exact_bits: max_h7_ex,
            });
        }

        task_rows.push(CensusTaskRow {
            task_id: task.id.clone(),
            kind: kind_label(task.kind).to_owned(),
            width_bits: task.width.bits(),
            regime: regime_label(task.regime).to_owned(),
            stratum: stratum.to_owned(),
            is_fault_stress,
            horizon: task.horizon,
            target_port: task.target_port,
            seeds_tested: total_seeds,
            held_circuits: total_seeds,
            episodes_with_actual_onset,
            episodes_without_onset: total_seeds - episodes_with_actual_onset,
            total_actual_onsets,
            total_skipped_opportunities,
            already_correct_target_port_at_end: target_ok_end,
            already_correct_all_ports_at_end: all_ok_end,
            already_correct_target_port_at_first_onset: target_ok_onset,
            candidate_bearing_circuits_actual_onset: cand_actual,
            candidate_bearing_circuits_skipped_only: cand_skipped_only,
            candidate_bearing_circuits_any: cand_any,
            repeated_cone_circuits_actual_onset: rep_actual,
            repeated_cone_circuits_skipped_only: rep_skipped_only,
            repeated_cone_circuits_any: rep_any,
            repeated_cone_optimistic_profitable_circuits: rep_opt_prof,
            repeated_cone_exact_profitable_circuits: rep_exact_prof,
            nontrivial_h7_circuits_actual_onset: h7_actual,
            nontrivial_h7_circuits_skipped_only: h7_skipped_only,
            nontrivial_h7_circuits_any: h7_any,
            nontrivial_h7_optimistic_profitable_circuits: h7_opt_prof,
            nontrivial_h7_exact_profitable_circuits: h7_exact_prof,
            trivial_equiv_circuits_any: triv_any,
            optimistic_profitable_circuits_actual_onset: opt_prof_actual,
            optimistic_profitable_circuits_skipped_only: opt_prof_skipped_only,
            optimistic_profitable_circuits_any: opt_prof_any,
            exact_profitable_circuits_actual_onset: exact_prof_actual,
            exact_profitable_circuits_skipped_only: exact_prof_skipped_only,
            exact_profitable_circuits_any: exact_prof_any,
            dedup_repeated_occurrences_actual_onset: dedup_rep_actual,
            dedup_repeated_occurrences_skipped_only: dedup_rep_skipped,
            dedup_h7_occurrences_actual_onset: dedup_h7_actual,
            dedup_h7_occurrences_skipped_only: dedup_h7_skipped,
            final_node_count_stats: summarize_finite(&node_counts),
            final_circuit_bits_stats: summarize_finite(&circ_bits),
            best_optimistic_savings_stats: summarize_finite(&best_opts),
            best_exact_savings_stats: summarize_finite(&best_exacts),
            best_repeated_exact_savings_stats: summarize_finite(&best_rep_exacts),
            best_h7_exact_savings_stats: summarize_finite(&best_h7_exacts),
            interface_sensitivity,
            cliff_counters: cliff,
            guardrail_bound_runs,
            top_candidates,
        });
    }

    let strata_names = [
        "clean_sp",
        "noisy_sp",
        "fault_stress_clean",
        "fault_stress_noisy",
    ];
    let mut strata = Vec::new();
    for sname in strata_names {
        let rows: Vec<&CensusTaskRow> = task_rows.iter().filter(|r| r.stratum == sname).collect();
        if rows.is_empty() {
            continue;
        }
        let max_opt = rows
            .iter()
            .filter_map(|r| r.best_optimistic_savings_stats.as_ref().map(|s| s.max))
            .max_by(f64::total_cmp);
        let max_ex = rows
            .iter()
            .filter_map(|r| r.best_exact_savings_stats.as_ref().map(|s| s.max))
            .max_by(f64::total_cmp);
        strata.push(CensusStratumSummary {
            stratum: sname.to_owned(),
            task_count: rows.len(),
            episode_count: rows.iter().map(|r| r.held_circuits).sum(),
            episodes_with_actual_onset: rows.iter().map(|r| r.episodes_with_actual_onset).sum(),
            episodes_without_onset: rows.iter().map(|r| r.episodes_without_onset).sum(),
            already_correct_target_port_at_end: rows
                .iter()
                .map(|r| r.already_correct_target_port_at_end)
                .sum(),
            candidate_bearing_circuits_actual_onset: rows
                .iter()
                .map(|r| r.candidate_bearing_circuits_actual_onset)
                .sum(),
            candidate_bearing_circuits_skipped_only: rows
                .iter()
                .map(|r| r.candidate_bearing_circuits_skipped_only)
                .sum(),
            repeated_cone_circuits_any: rows.iter().map(|r| r.repeated_cone_circuits_any).sum(),
            nontrivial_h7_circuits_any: rows.iter().map(|r| r.nontrivial_h7_circuits_any).sum(),
            optimistic_profitable_circuits_actual_onset: rows
                .iter()
                .map(|r| r.optimistic_profitable_circuits_actual_onset)
                .sum(),
            optimistic_profitable_circuits_skipped_only: rows
                .iter()
                .map(|r| r.optimistic_profitable_circuits_skipped_only)
                .sum(),
            exact_profitable_circuits_actual_onset: rows
                .iter()
                .map(|r| r.exact_profitable_circuits_actual_onset)
                .sum(),
            exact_profitable_circuits_skipped_only: rows
                .iter()
                .map(|r| r.exact_profitable_circuits_skipped_only)
                .sum(),
            dedup_repeated_occurrences_actual_onset: rows
                .iter()
                .map(|r| r.dedup_repeated_occurrences_actual_onset)
                .sum(),
            dedup_repeated_occurrences_skipped_only: rows
                .iter()
                .map(|r| r.dedup_repeated_occurrences_skipped_only)
                .sum(),
            dedup_h7_occurrences_actual_onset: rows
                .iter()
                .map(|r| r.dedup_h7_occurrences_actual_onset)
                .sum(),
            dedup_h7_occurrences_skipped_only: rows
                .iter()
                .map(|r| r.dedup_h7_occurrences_skipped_only)
                .sum(),
            max_optimistic_savings_bits: max_opt,
            max_exact_savings_bits: max_ex,
            guardrail_bound_runs: rows.iter().map(|r| r.guardrail_bound_runs).sum(),
        });
    }

    Ok(CensusM4bReport {
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_per_bank: seeds,
        banks,
        total_seeds,
        threads_used,
        schedule: "S-A (ConsistencyOnly)".to_owned(),
        max_interface_inputs: DEFAULT_MAX_INTERFACE_INPUTS,
        max_interface_outputs: DEFAULT_MAX_INTERFACE_OUTPUTS,
        max_interface_ports: DEFAULT_MAX_INTERFACE_PORTS,
        max_subgraph_nodes: DEFAULT_MAX_SUBGRAPH_NODES,
        runtime_projection,
        cliff_counters_total: cliff_totals,
        guardrail_bound_runs_total: guardrail_runs_total,
        strata,
        tasks: task_rows,
        controls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural::EditableCircuit;
    use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

    #[test]
    fn episode_accumulator_deduplicates_identical_snapshots_and_tracks_accessibility() {
        // Build a learner holding 4 identical 6-node cones and observe the same circuit across
        // 5 skipped-slot snapshots, then 1 actual-onset snapshot: total deduplicated count must
        // equal 4 (not 4 * 6 = 24), and all 4 must upgrade to ActualOnsetAccessible.
        let mut c = Circuit::new(Width::BITS_2, 8, 4, WireDelayMode::Combinational);
        for i in 0..4u16 {
            let sx = c.add_node(Primitive::Split);
            let sy = c.add_node(Primitive::Split);
            let add = c.add_node(Primitive::Add);
            let mul = c.add_node(Primitive::Mul);
            let sub = c.add_node(Primitive::Sub);
            let eqz = c.add_node(Primitive::Eqz);
            c.connect(
                SignalSource::BoundaryIn(i * 2),
                SignalSink::NodeIn { node: sx, port: 0 },
            );
            c.connect(
                SignalSource::BoundaryIn(i * 2 + 1),
                SignalSink::NodeIn { node: sy, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sx, port: 0 },
                SignalSink::NodeIn { node: add, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sy, port: 0 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: sx, port: 1 },
                SignalSink::NodeIn { node: mul, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sy, port: 1 },
                SignalSink::NodeIn { node: mul, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::NodeIn { node: sub, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: mul, port: 0 },
                SignalSink::NodeIn { node: sub, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: sub, port: 0 },
                SignalSink::NodeIn { node: eqz, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: eqz, port: 0 },
                SignalSink::BoundaryOut(i),
            );
        }

        let ed = EditableCircuit::new(c, EconomyConfig::default()).unwrap();
        let learner =
            ArkheLearner::from_editable(ed, GrowthConfig::default(), SeedBank::new(0)).unwrap();

        let mut acc_skipped = EpisodeAccumulator::default();
        for _ in 0..5 {
            acc_skipped.observe_snapshot(0, &learner, false, true);
        }
        let skipped_only_count = acc_skipped
            .repeated_occ
            .values()
            .filter(|f| f.accessibility() == OccurrenceAccessibility::SkippedOnsetOnly)
            .count();
        assert_eq!(skipped_only_count, 4);

        let mut acc_onset = EpisodeAccumulator::default();
        for _ in 0..4 {
            acc_onset.observe_snapshot(0, &learner, false, true);
        }
        acc_onset.observe_snapshot(0, &learner, true, true);
        let actual_count = acc_onset
            .repeated_occ
            .values()
            .filter(|f| f.accessibility() == OccurrenceAccessibility::ActualOnsetAccessible)
            .count();
        let skipped_leftover = acc_onset
            .repeated_occ
            .values()
            .filter(|f| f.accessibility() == OccurrenceAccessibility::SkippedOnsetOnly)
            .count();
        assert_eq!(actual_count, 4);
        assert_eq!(skipped_leftover, 0);
    }
}
