//! Online closed-loop coordinate-free neurogenesis learner (Milestone 1b, Hypothesis H2).

use std::collections::{BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::baselines::{ObservationWindow, PredictorBaseline, TickBudget};
use crate::config::ArkheM1Telemetry;
use crate::env::{FiniteStateGenerator, NoisyEnvironment};
use crate::metrics::PointForecastScorer;
use crate::metrics::circuit_code_bits_with_tax;
use crate::metrics::facts_code_bits;
use crate::metrics::mdl::AxiomLibrary;
use crate::rng::SeedBank;
use crate::structural::economy::{
    ComparatorSite, EconomyConfig, EconomyState, EconomyTick, ExecutionPhase,
    score_with_reward_mode,
};
use crate::structural::graph_edit::{
    advance_tph_autonomous_ring_phase, comparator_exclusive_arm_nodes, excise_comparator_branch,
    is_pure_boundary_split, prune_starved_preserving_healthy_split_branches,
    swap_comparator_driver,
};
use crate::structural::growth::{
    AutonomousRingProposal, BudgetExhaustionSource, DiagnosticBuffer, ExcisionMode, GrowthConfig,
    GrowthError, GrowthEvalAudit, MacroScreenCache, RedundancySproutProposal, ScoredSproutProposal,
    SproutTelemetry, assign_stage3_juvenile_ticks, check_deeper_lag_for_port_audited,
    diagnose_residual, diagnostic_buffer_capacity_for_width, effective_diagnostic_window,
    effective_juvenile_ticks, evaluate_comparator_ring_promotion_audited,
    observation_horizon_for_width, port_cone_register_depth, port_primary_cone_is_mature,
    propose_autonomous_delay_ring_scored_audited, propose_redundancy_sprout_audited_with_macro,
    propose_sprout_band_scored_internal_audited_with_macro_cache,
};
use crate::structural::live::node_output_values;
use crate::structural::promotion::{
    ConsolidationTelemetry, PromotionArchive, PromotionSegmentContext,
    evaluate_charter_43_promotion_budgeted,
};
use crate::structural::proof_checker::{ProofBudget, verify_axiom_library};
use crate::structural::sensitivity::{
    CausalAncestry, ComparatorCausalAncestry, ComparatorSensitivitySnapshot, ComparatorTarget,
    SensitivitySnapshot, SleepSensitivityMask, assemble_causal_ancestry,
    assemble_causal_ancestry_sleep_masked, assemble_causal_ancestry_with_comparators,
    counterfactual_sensitivity_audited, counterfactual_sensitivity_sleep_masked_audited,
    counterfactual_sensitivity_with_comparators_audited, exact_wake_sensitivity_node_evals,
};
use crate::structural::sleep::{
    ComputeLedger, EpistemicAuditEvent, EpistemicTraceCollector, FactBuffer, SleepCompAudit,
    SleepSchedule, SleepSegmentReport, SleepTelemetry, WakeCompAudit, WakeSleepEpisodeReport,
    compose_old_to_new, run_wake_sleep_episode as sleep_run_wake_sleep_episode,
    run_wake_sleep_episode_with_cap as sleep_run_wake_sleep_episode_with_cap,
    two_sample_kt_match_test,
};
use crate::structural::surgery::{
    EditableCircuit, MarginalDebtLedger, SurgeryEvalAudit, explicit_delay_register_index,
    port_cone_changed, port_is_cone_mature, port_is_primed, port_upstream_cone_and_edges,
    register_mapping,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Telemetry record capturing residual entropy and diagnostic mutual information across growth epochs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GrowthEpochSnapshot {
    /// Output port for which this snapshot was captured.
    #[serde(default)]
    pub port: u16,
    /// Global evaluation tick at which this snapshot was captured.
    pub tick: u64,
    /// Sequential epoch counter (0 = pre-sprout 1, 1 = post-sprout 1 / pre-sprout 2, 2 = post-sprout 2).
    pub epoch: usize,
    /// Prequential KT residual loss over the diagnostic window (bits per symbol).
    pub kt_loss_bits_per_symbol: f64,
    /// Empirical residual entropy $H(R)$ in bits over the diagnostic window.
    pub residual_entropy_bits: f64,
    /// Diagnostic plug-in mutual information $\hat{I}(R; U^*)$ with the selected candidate feature, if applicable.
    pub best_feature_mi_bits: Option<f64>,
    /// Active circuit node count.
    pub node_count: usize,
}

/// Developmental state maintained independently for each output port (§2.4).
#[derive(Clone, Debug)]
pub struct PortDevelopmentalState {
    pub diagnostic_buffer: DiagnosticBuffer,
    pub ticks_since_last_check: u64,
    pub port_sprout_events: u64,
    pub epoch_snapshots: Vec<GrowthEpochSnapshot>,
    pub replay_ticks_consumed: u64,
    pub stage2_checks_completed: u64,
    pub stage2_mature_at_tick: u64,
    pub stage2_exhausted: bool,
    pub stage3_exhausted: bool,
    pub scored_last_observe: bool,
    pub last_stage2_macro_screen: Option<(u64, usize, bool)>,
    pub last_stage2_macro_screen_tick: u64,
    pub growth_telemetry: PortGrowthTelemetry,
}

impl PortDevelopmentalState {
    #[must_use]
    pub fn new(diagnostic_window: usize) -> Self {
        Self {
            diagnostic_buffer: DiagnosticBuffer::new(diagnostic_window),
            ticks_since_last_check: 0,
            port_sprout_events: 0,
            epoch_snapshots: Vec::new(),
            replay_ticks_consumed: 0,
            stage2_checks_completed: 0,
            stage2_mature_at_tick: 0,
            stage2_exhausted: false,
            stage3_exhausted: false,
            scored_last_observe: false,
            last_stage2_macro_screen: None,
            last_stage2_macro_screen_tick: 0,
            growth_telemetry: PortGrowthTelemetry::default(),
        }
    }
}

/// Summary report returned by [`ArkheLearner::run_offline_loopback`] (`M2B-D3`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfflineLoopbackReport {
    /// Total unsupervised loopback sleep ticks executed.
    pub ticks: u64,
    /// Comparator agreement ticks (`eqz == 1`) observed during this loopback run.
    pub comparator_agreement_ticks: u64,
    /// Comparator disagreement ticks (`eqz == 0`) observed during this loopback run.
    pub comparator_disagreement_ticks: u64,
    /// Cumulative net comparator flux (in bits) accumulated during this loopback run.
    pub sleep_comparator_flux: f64,
    /// Maximum circular distance $d_{\mathbb{Z}_{2^k}}(\text{primary}, \text{alt})$ seen on any comparator.
    pub max_circular_discrepancy: u64,
    /// Number of minority faulty branches pruned during 3-route loopback consensus.
    pub minority_routes_pruned: u64,
    /// Whether any comparator disagreement was observed during this loopback run.
    pub contradiction_detected: bool,
}

#[derive(Clone, Debug)]
struct ComparatorWakeWindow {
    sub_node: NodeId,
    capacity: usize,
    disagree: VecDeque<bool>,
    r_primary: VecDeque<f64>,
    r_alt: VecDeque<f64>,
    e_primary: VecDeque<bool>,
    e_alt: VecDeque<bool>,
}

impl ComparatorWakeWindow {
    fn new(sub_node: NodeId, capacity: usize) -> Self {
        Self {
            sub_node,
            capacity,
            disagree: VecDeque::with_capacity(capacity),
            r_primary: VecDeque::with_capacity(capacity),
            r_alt: VecDeque::with_capacity(capacity),
            e_primary: VecDeque::with_capacity(capacity),
            e_alt: VecDeque::with_capacity(capacity),
        }
    }

    fn clear(&mut self) {
        self.disagree.clear();
        self.r_primary.clear();
        self.r_alt.clear();
        self.e_primary.clear();
        self.e_alt.clear();
    }

    fn is_full(&self) -> bool {
        self.disagree.len() >= self.capacity
    }

    fn push(&mut self, disagree: bool, r_primary: f64, r_alt: f64, e_primary: bool, e_alt: bool) {
        if self.capacity == 0 {
            return;
        }
        if self.disagree.len() >= self.capacity {
            self.disagree.pop_front();
            self.r_primary.pop_front();
            self.r_alt.pop_front();
            self.e_primary.pop_front();
            self.e_alt.pop_front();
        }
        self.disagree.push_back(disagree);
        self.r_primary.push_back(r_primary);
        self.r_alt.push_back(r_alt);
        self.e_primary.push_back(e_primary);
        self.e_alt.push_back(e_alt);
    }

    fn swap_primary_alt(&mut self) {
        std::mem::swap(&mut self.r_primary, &mut self.r_alt);
        std::mem::swap(&mut self.e_primary, &mut self.e_alt);
    }

    fn disagreement_count(&self) -> usize {
        self.disagree.iter().filter(|&&d| d).count()
    }

    fn flux_primary(&self) -> f64 {
        self.r_primary.iter().sum()
    }

    fn flux_alt(&self) -> f64 {
        self.r_alt.iter().sum()
    }

    fn disagreement_count_tail(&self, w: usize) -> usize {
        let start = self.disagree.len().saturating_sub(w);
        self.disagree.iter().skip(start).filter(|&&d| d).count()
    }

    fn e_primary_count_tail(&self, w: usize) -> usize {
        let start = self.e_primary.len().saturating_sub(w);
        self.e_primary.iter().skip(start).filter(|&&e| e).count()
    }

    fn e_alt_count_tail(&self, w: usize) -> usize {
        let start = self.e_alt.len().saturating_sub(w);
        self.e_alt.iter().skip(start).filter(|&&e| e).count()
    }

    fn flux_primary_tail(&self, w: usize) -> f64 {
        let start = self.r_primary.len().saturating_sub(w);
        self.r_primary.iter().skip(start).sum()
    }

    fn flux_alt_tail(&self, w: usize) -> f64 {
        let start = self.r_alt.len().saturating_sub(w);
        self.r_alt.iter().skip(start).sum()
    }
}

#[derive(Clone)]
enum PendingSnapshot {
    Base {
        ancestry: CausalAncestry,
        snapshot: SensitivitySnapshot,
    },
    WithComparators {
        ancestry: ComparatorCausalAncestry,
        snapshot: ComparatorSensitivitySnapshot,
    },
}

/// Mode governing maturation and description-debt billing for externally injected edits (`M3-E3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InjectionMode {
    /// Injected nodes enter mature (`juvenile_ticks = 0`, `debt_paid = true`,
    /// `energy = initial_energy`), and $L(C_{\text{post}}) - L(C_{\text{pre}})$ is credited
    /// to `exogenous_injection_bits`.
    Established,
    /// Injected nodes enter as juveniles (`debt_paid = false`), charged marginal debt via
    /// [`MarginalDebtLedger::on_sprout`], leaving `exogenous_injection_bits` unchanged.
    Juvenile,
}

/// Cumulative M4c cross-task axiom transfer, wake macro-sprouting, and retirement telemetry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct M4cTelemetry {
    pub macro_sprout_attempts: u64,
    pub macro_sprout_accepted: u64,
    /// Number of `MacroNode::Call` sites added by accepted target wake sprouts, not runtime calls.
    pub target_wake_macro_calls: u64,
    pub macro_candidate_evals: u64,
    pub cones_rejected_markov_blanket: u64,
    pub max_reuse_depth: usize,
    pub level2_promotions_committed: u64,
    pub palette_entries_retired: u64,
    pub palette_bits_reclaimed: f64,
    #[serde(default)]
    pub stage2_eval_caps: telemetry::DerivedEvalCapTelemetry,
    #[serde(default)]
    pub stage3_eval_caps: telemetry::DerivedEvalCapTelemetry,
    #[serde(default)]
    pub surgery_eval_caps: telemetry::DerivedEvalCapTelemetry,
}

type PendingPrediction = (Vec<u64>, PendingSnapshot, u64, Vec<u64>, Vec<u64>);

/// Online gradient-free closed-loop learner driving coordinate-free structural neurogenesis and metabolic economy.
#[derive(Clone)]
pub struct ArkheLearner {
    editable: EditableCircuit,
    ledger: MarginalDebtLedger,
    economy_config: EconomyConfig,
    growth_config: GrowthConfig,
    seed_bank: SeedBank,
    sample_count: usize,
    tick: u64,
    prev_observed_frame: Vec<u64>,
    pending_prediction: Option<PendingPrediction>,
    obs_window: ObservationWindow,
    port_states: Vec<PortDevelopmentalState>,
    comparator_windows: Vec<ComparatorWakeWindow>,
    sprout_events: u64,
    starvation_prune_events: u64,
    port_starvation_prune_events: Vec<u64>,
    comparator_starvation_prune_events: u64,
    idle_prune_events: u64,
    local_excision_events: usize,
    exogenous_injection_bits: f64,
    ring_closure_events: u64,
    redundancy_sprout_events: u64,
    driver_handoff_events: u64,
    disagreement_prune_events: u64,
    cumulative_net_flux: f64,
    cumulative_debt_paid: f64,
    reserve_clipped_count: u64,
    reserve_clipped_bits: f64,
    reserve_mismatch_floored: u64,
    sprout_blocked_max_nodes: u64,
    candidate_undecidable: u64,
    candidate_list_truncated: u64,
    lag_horizon_bound: u64,
    ring_period_bound: u64,
    lag_deepening_steps: u64,
    sprout_budget_exhausted: u64,
    replay_budget_exhausted: u64,
    eval_cap_exhausted: u64,
    episode_envelope_exhausted: u64,
    surgery_cap_exhausted: u64,
    total_budget_seen: Option<u64>,
    injected_detour_nodes: BTreeSet<NodeId>,
    last_wake_predictions: Option<Vec<u64>>,
    fact_buffer: FactBuffer,
    sleep_telemetry: SleepTelemetry,
    compute_ledger: ComputeLedger,
    cumulative_energy_endowed: f64,
    cumulative_energy_pruned: f64,
    cumulative_juvenile_shielded: f64,
    next_comp_audit_id: u64,
    comp_audit_ids: Vec<u64>,
    epistemic_audit: Option<EpistemicTraceCollector>,
    max_episode_node_evals: Option<u64>,
    episode_node_eval_envelope: Option<(u64, Option<u64>)>,
    last_wake_sens_evals: u64,
    sleep_port_consensus: Vec<(u64, u64, u64)>,
    consolidation_telemetry: ConsolidationTelemetry,
    m4c_telemetry: M4cTelemetry,
    promotion_archives: Vec<PromotionArchive>,
    last_completed_consolidation_key: Option<ConsolidationCacheKey>,
    last_exhausted_consolidation_budget: Option<ExhaustedConsolidationBackoff>,
}

type ConsolidationCacheKey = (u64, usize, usize, u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ExhaustedConsolidationBackoff {
    key: ConsolidationCacheKey,
    min_fixed: u64,
    per_tick_delta: u64,
    extra_r3: u64,
}

mod baseline;
mod telemetry;
pub use telemetry::{DerivedEvalCapTelemetry, PortGrowthTelemetry};
mod consolidation_ops;
mod growth_bridge;
mod growth_bridge_comparators;
mod growth_bridge_rescaling;
mod sleep_actions;
mod sleep_ops;
mod sleep_ops_phases;
mod sleep_support;
mod wake;
mod wake_telemetry;
#[cfg(test)]
pub(crate) use wake::macro_wake_tests::wp1_no_macro_attempt_fixture;

use self::sleep_support::*;

impl ArkheLearner {
    /// Creates a deterministic learner in coordinate-free mode.
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if `growth` limits are invalid or substrate creation fails.
    pub fn new(
        width: Width,
        channels: u16,
        wire_delay: WireDelayMode,
        growth: GrowthConfig,
        seeds: SeedBank,
    ) -> Result<Self, GrowthError> {
        Self::new_with_config(
            width,
            channels,
            wire_delay,
            EconomyConfig::default(),
            growth,
            seeds,
        )
    }

    /// Full constructor supporting custom economy configuration.
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if configuration validation or circuit initialization fails.
    pub fn new_with_config(
        width: Width,
        channels: u16,
        wire_delay: WireDelayMode,
        economy_config: EconomyConfig,
        growth_config: GrowthConfig,
        seed_bank: SeedBank,
    ) -> Result<Self, GrowthError> {
        let circuit = Circuit::new(width, channels, channels, wire_delay);
        Self::init_from_circuit(circuit, economy_config, growth_config, seed_bank)
    }

    /// Creates a deterministic heterogeneous-width learner with explicit per-port input and output widths (`W2`).
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if `input_widths`/`output_widths` are empty, exceed `u16::MAX`,
    /// or configuration validation / circuit initialization fails.
    pub fn new_heterogeneous_with_config(
        input_widths: Vec<Width>,
        output_widths: Vec<Width>,
        wire_delay: WireDelayMode,
        economy_config: EconomyConfig,
        growth_config: GrowthConfig,
        seed_bank: SeedBank,
    ) -> Result<Self, GrowthError> {
        if input_widths.is_empty()
            || output_widths.is_empty()
            || u16::try_from(input_widths.len()).is_err()
            || u16::try_from(output_widths.len()).is_err()
        {
            return Err(GrowthError::InvalidConfig);
        }
        let circuit = Circuit::new_heterogeneous(input_widths, output_widths, wire_delay);
        Self::init_from_circuit(circuit, economy_config, growth_config, seed_bank)
    }

    fn init_from_circuit(
        circuit: Circuit,
        economy_config: EconomyConfig,
        growth_config: GrowthConfig,
        seed_bank: SeedBank,
    ) -> Result<Self, GrowthError> {
        let growth_config = crate::harness::study::apply_growth_overrides(growth_config);
        if !growth_config.is_valid() {
            return Err(GrowthError::InvalidConfig);
        }
        let num_inputs = circuit.num_inputs();
        let num_outputs = usize::from(circuit.num_outputs());
        let max_width = circuit.width();
        let editable = EditableCircuit::new_with_growth(circuit, economy_config, &growth_config)
            .map_err(|_| GrowthError::InvalidConfig)?;

        let obs_capacity =
            observation_horizon_for_width(max_width, &economy_config, &growth_config);
        let port_states = (0..num_outputs)
            .map(|p| {
                let port_w = editable.circuit().output_width(p as u16);
                let diag_capacity =
                    diagnostic_buffer_capacity_for_width(port_w, &economy_config, &growth_config);
                PortDevelopmentalState::new(diag_capacity)
            })
            .collect();
        let initial_energy_sum: f64 = editable.economy().nodes().iter().map(|n| n.energy).sum();
        let fact_capacity = (obs_capacity / 2).max(1);

        Ok(Self {
            editable,
            ledger: MarginalDebtLedger::new(),
            economy_config,
            growth_config,
            seed_bank,
            sample_count: growth_config.sensitivity_sample_count,
            tick: 0,
            prev_observed_frame: vec![0; usize::from(num_inputs)],
            pending_prediction: None,
            obs_window: ObservationWindow::new(num_inputs, obs_capacity),
            port_states,
            comparator_windows: Vec::new(),
            sprout_events: 0,
            starvation_prune_events: 0,
            port_starvation_prune_events: vec![0; num_outputs],
            comparator_starvation_prune_events: 0,
            idle_prune_events: 0,
            local_excision_events: 0,
            exogenous_injection_bits: 0.0,
            ring_closure_events: 0,
            redundancy_sprout_events: 0,
            driver_handoff_events: 0,
            disagreement_prune_events: 0,
            cumulative_net_flux: 0.0,
            cumulative_debt_paid: 0.0,
            reserve_clipped_count: 0,
            reserve_clipped_bits: 0.0,
            reserve_mismatch_floored: 0,
            sprout_blocked_max_nodes: 0,
            candidate_undecidable: 0,
            candidate_list_truncated: 0,
            lag_horizon_bound: 0,
            ring_period_bound: 0,
            lag_deepening_steps: 0,
            sprout_budget_exhausted: 0,
            replay_budget_exhausted: 0,
            eval_cap_exhausted: 0,
            episode_envelope_exhausted: 0,
            surgery_cap_exhausted: 0,
            total_budget_seen: None,
            injected_detour_nodes: BTreeSet::new(),
            last_wake_predictions: None,
            fact_buffer: FactBuffer::new(num_inputs, fact_capacity),
            sleep_telemetry: SleepTelemetry::default(),
            compute_ledger: ComputeLedger::default(),
            cumulative_energy_endowed: initial_energy_sum,
            cumulative_energy_pruned: 0.0,
            cumulative_juvenile_shielded: 0.0,
            next_comp_audit_id: 0,
            comp_audit_ids: Vec::new(),
            epistemic_audit: None,
            max_episode_node_evals: None,
            episode_node_eval_envelope: None,
            last_wake_sens_evals: 0,
            sleep_port_consensus: vec![(0, 0, 0); num_outputs],
            consolidation_telemetry: ConsolidationTelemetry::default(),
            m4c_telemetry: M4cTelemetry::default(),
            promotion_archives: Vec::new(),
            last_completed_consolidation_key: None,
            last_exhausted_consolidation_budget: None,
        })
    }

    /// Creates a completely fresh zero-state-leak learner initialized ONLY with a verified
    /// transferred [`AxiomLibrary`] (`last_active_tick = 0`, paying exact `L(palette)` bits from
    /// tick `0`).
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidAxiomLibrary`] if `library` fails DAG acyclicity,
    /// `(width, wire_delay)` compatibility, or independent [`verify_axiom_library`] checks; or
    /// [`GrowthError::InvalidConfig`] if `growth_config` is invalid.
    pub fn new_with_transferred_palette(
        width: Width,
        channels: u16,
        wire_delay: WireDelayMode,
        economy_config: EconomyConfig,
        mut growth_config: GrowthConfig,
        seed_bank: SeedBank,
        library: AxiomLibrary,
    ) -> Result<Self, GrowthError> {
        EditableCircuit::validate_transferred_axiom_library(width, wire_delay, &library)?;
        growth_config.palette_transfer_enabled = true;
        let mut learner = Self::new_with_config(
            width,
            channels,
            wire_delay,
            economy_config,
            growth_config,
            seed_bank,
        )?;
        learner.editable.install_validated_axiom_library(library)?;
        Ok(learner)
    }

    /// Constructs a learner around a pre-populated [`EditableCircuit`] (e.g., for loopback or handoff tests).
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if `growth_config` limits are invalid.
    pub fn from_editable(
        mut editable: EditableCircuit,
        growth_config: GrowthConfig,
        seed_bank: SeedBank,
    ) -> Result<Self, GrowthError> {
        let growth_config = crate::harness::study::apply_growth_overrides(growth_config);
        if !growth_config.is_valid() {
            return Err(GrowthError::InvalidConfig);
        }
        if growth_config.palette_transfer_enabled {
            editable.set_palette_transfer_enabled(true);
        }
        let economy_config = editable.economy().config();
        let width = editable.circuit().width();
        let num_inputs = editable.circuit().num_inputs();
        let num_outputs = usize::from(editable.circuit().num_outputs());
        let obs_capacity = observation_horizon_for_width(width, &economy_config, &growth_config);
        let mut ledger = MarginalDebtLedger::new();
        ledger.ensure_capacity(editable.circuit(), economy_config.split_code_tax);
        ledger.last_committed_code_bits =
            circuit_code_bits_with_tax(editable.circuit(), 0, economy_config.split_code_tax);
        for (i, node_econ) in editable.economy().nodes().iter().enumerate() {
            if i < ledger.debt_paid.len() && (node_econ.debt_paid || node_econ.juvenile_ticks == 0)
            {
                ledger.debt_paid[i] = true;
            }
        }
        let port_states = (0..num_outputs)
            .map(|p| {
                let port_w = editable.circuit().output_width(p as u16);
                let diag_capacity =
                    diagnostic_buffer_capacity_for_width(port_w, &economy_config, &growth_config);
                let mut state = PortDevelopmentalState::new(diag_capacity);
                let (cone, _) = port_upstream_cone_and_edges(editable.circuit(), p as u16);
                let max_juv = cone
                    .iter()
                    .filter_map(|n| editable.economy().nodes().get(n.index()))
                    .map(|e| u64::from(e.juvenile_ticks))
                    .max()
                    .unwrap_or(0);
                state.stage2_mature_at_tick = max_juv;
                state
            })
            .collect();
        let comparator_windows = editable
            .economy()
            .comparators()
            .iter()
            .map(|c| {
                let comp_w = editable.circuit().output_width(c.target_port);
                let comp_cap =
                    obs_capacity.max(effective_diagnostic_window(comp_w, &growth_config));
                ComparatorWakeWindow::new(c.sub_node, comp_cap)
            })
            .collect();
        let initial_energy_sum: f64 = editable.economy().nodes().iter().map(|n| n.energy).sum();
        let fact_capacity = (obs_capacity / 2).max(1);
        Ok(Self {
            editable,
            ledger,
            economy_config,
            growth_config,
            seed_bank,
            sample_count: growth_config.sensitivity_sample_count,
            tick: 0,
            prev_observed_frame: vec![0; usize::from(num_inputs)],
            pending_prediction: None,
            obs_window: ObservationWindow::new(num_inputs, obs_capacity),
            port_states,
            comparator_windows,
            sprout_events: 0,
            starvation_prune_events: 0,
            port_starvation_prune_events: vec![0; num_outputs],
            comparator_starvation_prune_events: 0,
            idle_prune_events: 0,
            local_excision_events: 0,
            exogenous_injection_bits: 0.0,
            ring_closure_events: 0,
            redundancy_sprout_events: 0,
            driver_handoff_events: 0,
            disagreement_prune_events: 0,
            cumulative_net_flux: 0.0,
            cumulative_debt_paid: 0.0,
            reserve_clipped_count: 0,
            reserve_clipped_bits: 0.0,
            reserve_mismatch_floored: 0,
            sprout_blocked_max_nodes: 0,
            candidate_undecidable: 0,
            candidate_list_truncated: 0,
            lag_horizon_bound: 0,
            ring_period_bound: 0,
            lag_deepening_steps: 0,
            sprout_budget_exhausted: 0,
            replay_budget_exhausted: 0,
            eval_cap_exhausted: 0,
            episode_envelope_exhausted: 0,
            surgery_cap_exhausted: 0,
            total_budget_seen: None,
            injected_detour_nodes: BTreeSet::new(),
            last_wake_predictions: None,
            fact_buffer: FactBuffer::new(num_inputs, fact_capacity),
            sleep_telemetry: SleepTelemetry::default(),
            compute_ledger: ComputeLedger::default(),
            cumulative_energy_endowed: initial_energy_sum,
            cumulative_energy_pruned: 0.0,
            cumulative_juvenile_shielded: 0.0,
            next_comp_audit_id: 0,
            comp_audit_ids: Vec::new(),
            epistemic_audit: None,
            max_episode_node_evals: None,
            episode_node_eval_envelope: None,
            last_wake_sens_evals: 0,
            sleep_port_consensus: vec![(0, 0, 0); num_outputs],
            consolidation_telemetry: ConsolidationTelemetry::default(),
            m4c_telemetry: M4cTelemetry::default(),
            promotion_archives: Vec::new(),
            last_completed_consolidation_key: None,
            last_exhausted_consolidation_budget: None,
        })
    }

    /// Normalized previous observed input frame for closed-loop stepping.
    #[must_use]
    pub fn prev_observed_frame(&self) -> &[u64] {
        &self.prev_observed_frame
    }

    /// Sets the normalized previous observed input frame for closed-loop stepping.
    pub fn set_prev_observed_frame(&mut self, frame: &[u64]) {
        for (c, (slot, &val)) in self.prev_observed_frame.iter_mut().zip(frame).enumerate() {
            *slot = self.editable.circuit().input_width(c as u16).normalize(val);
        }
    }

    /// Active port developmental states.
    #[must_use]
    pub fn port_states(&self) -> &[PortDevelopmentalState] {
        &self.port_states
    }

    /// Whether output `port` was driven with non-zero causal ancestry and scored
    /// during the most recent [`ArkheLearner::observe`] call.
    #[must_use]
    pub fn port_scored_last_observe(&self, port: usize) -> bool {
        self.port_states
            .get(port)
            .is_some_and(|state| state.scored_last_observe)
    }

    /// Primary port 0 diagnostic buffer (for telemetry and backward-compatible access).
    #[must_use]
    pub fn post_juvenile_diag(&self) -> &DiagnosticBuffer {
        &self.port_states[0].diagnostic_buffer
    }

    /// Current editable circuit.
    #[must_use]
    pub const fn editable(&self) -> &EditableCircuit {
        &self.editable
    }

    /// Global 0-based wake tick counter.
    #[must_use]
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    /// Mutable reference to current editable circuit.
    pub fn editable_mut(&mut self) -> &mut EditableCircuit {
        &mut self.editable
    }

    /// Configured growth limits.
    #[must_use]
    pub const fn growth_config(&self) -> &GrowthConfig {
        &self.growth_config
    }

    /// Updates the wake structural excision mode without modifying any other configuration or state.
    pub fn set_excision_mode(&mut self, mode: ExcisionMode) {
        self.growth_config.excision_mode = mode;
    }

    /// Whether developmental growth on all ports has settled (`tick >= diagnostic_window`,
    /// no active Stage 2 or Stage 3 needs on any port, and every node is mature).
    #[must_use]
    pub fn is_developmental_settled(&self) -> bool {
        self.tick >= self.growth_config.diagnostic_window as u64
            && (0..self.port_states.len())
                .all(|q| !self.port_needs_stage2(q) && !self.port_needs_stage3(q))
            && self
                .editable
                .economy()
                .nodes()
                .iter()
                .all(|n| n.juvenile_ticks == 0)
    }

    /// Configured economy parameters.
    #[must_use]
    pub const fn economy_config(&self) -> &EconomyConfig {
        &self.economy_config
    }

    /// Bounded trailing wake fact buffer (`W_obs / 2` capacity, `R6`).
    #[must_use]
    pub const fn fact_buffer(&self) -> &FactBuffer {
        &self.fact_buffer
    }

    /// Wake–sleep onset, segment, suspension, match-failure, and excision telemetry.
    #[must_use]
    pub const fn sleep_telemetry(&self) -> SleepTelemetry {
        self.sleep_telemetry
    }

    /// Equal-compute substrate tick ledger and one-sided node-evaluation audit ledger (`R2`).
    #[must_use]
    pub const fn compute_ledger(&self) -> ComputeLedger {
        self.compute_ledger
    }

    /// M4b Phase 2 explorer, Charter §4.3 gate rejection, and atomic wake macro telemetry.
    #[must_use]
    pub const fn consolidation_telemetry(&self) -> &ConsolidationTelemetry {
        &self.consolidation_telemetry
    }

    /// M4c cross-task axiom transfer, wake macro-sprouting, and retirement telemetry.
    #[must_use]
    pub const fn m4c_telemetry(&self) -> M4cTelemetry {
        self.m4c_telemetry
    }

    /// Mutable access to M4c telemetry counters for wake/sleep/consolidation modules.
    pub fn m4c_telemetry_mut(&mut self) -> &mut M4cTelemetry {
        &mut self.m4c_telemetry
    }

    /// Exports an immutable, verified, acyclic [`AxiomLibrary`] for cross-task transfer,
    /// stamping `source_family` onto entries whose provenance tag is `None` and resetting
    /// usage/tick counters (`last_active_tick = 0`, `active_call_count = 0`).
    #[must_use]
    pub fn export_verified_axiom_library(&self, source_family: Option<&str>) -> AxiomLibrary {
        let split_tax = self.economy_config.split_code_tax;
        let mut lib = if !self.editable.axiom_library().is_empty() {
            self.editable
                .axiom_library()
                .clone_for_transfer(source_family)
        } else if !self.editable.palette_transfer_enabled() {
            let mut tmp = AxiomLibrary::new(split_tax);
            if let Some(pc) = self.editable.active_palette() {
                tmp.sync_from_palette_circuit(pc, self.tick);
            } else {
                for archive in &self.promotion_archives {
                    tmp.sync_from_palette_circuit(&archive.promoted_palette_circuit, self.tick);
                }
            }
            tmp.clone_for_transfer(source_family)
        } else {
            AxiomLibrary::new(split_tax)
        };
        lib.split_code_tax = split_tax;
        if lib.is_empty() {
            return lib;
        }
        if lib.validate_acyclic().is_ok()
            && verify_axiom_library(&lib, ProofBudget::default()).is_ok()
        {
            return lib;
        }
        // Fallback: retain only independently verified entries if the library was externally mutated.
        let mut clean = AxiomLibrary::new(split_tax);
        let mut id_map = vec![None; lib.entries.len()];
        for (old_id, entry) in lib.entries.iter().enumerate() {
            let pushed = if let Some(ref hb) = entry.hierarchical_body {
                let mut remapped_nodes = Vec::with_capacity(hb.nodes.len());
                let mut ok = true;
                for &mn in &hb.nodes {
                    match mn {
                        crate::metrics::MacroNode::Primitive(p) => {
                            remapped_nodes.push(crate::metrics::MacroNode::Primitive(p));
                        }
                        crate::metrics::MacroNode::Call { macro_id } => {
                            if let Some(Some(new_callee)) = id_map.get(macro_id).copied() {
                                remapped_nodes.push(crate::metrics::MacroNode::Call {
                                    macro_id: new_callee,
                                });
                            } else {
                                ok = false;
                                break;
                            }
                        }
                    }
                }
                if ok {
                    clean
                        .push_verified_hierarchical(
                            entry.def.name.clone(),
                            entry.def.body.width(),
                            entry.def.input_arity,
                            entry.def.output_arity,
                            entry.def.wire_delay,
                            remapped_nodes,
                            hb.edges.clone(),
                            entry.source_family.clone(),
                            0,
                        )
                        .ok()
                } else {
                    None
                }
            } else {
                clean
                    .push_verified_level1(entry.def.clone(), entry.source_family.clone(), 0)
                    .ok()
            };
            if let Some(new_id) = pushed {
                if verify_axiom_library(&clean, ProofBudget::default()).is_ok() {
                    id_map[old_id] = Some(new_id);
                } else {
                    clean.entries.pop();
                }
            }
        }
        clean
    }

    /// Retires unused axioms idle for at least `w_obs` ticks on this learner and updates M4c
    /// retirement telemetry (`palette_entries_retired`, `palette_bits_reclaimed`).
    pub fn retire_unused_axioms(&mut self, w_obs: u64) -> (usize, f64) {
        let current_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
        let (retired, reclaimed) = self.editable.retire_unused_axioms(current_tick, w_obs);
        self.m4c_telemetry.palette_entries_retired = self
            .m4c_telemetry
            .palette_entries_retired
            .saturating_add(retired as u64);
        self.m4c_telemetry.palette_bits_reclaimed += reclaimed;
        (retired, reclaimed)
    }

    /// Total raw audited node-evaluation equivalents (`historical_node_evals + consolidation_node_evals`, `G4B.1`).
    #[must_use]
    pub const fn raw_total_node_evals(&self) -> u64 {
        self.compute_ledger
            .total_node_evals()
            .saturating_add(self.consolidation_telemetry.consolidation_node_evals)
    }

    /// Self-contained promotion archives produced cleanly during consolidation sleep segments.
    #[must_use]
    pub fn promotion_archives(&self) -> &[PromotionArchive] {
        &self.promotion_archives
    }

    /// Cumulative net flux (in bits) credited across wake and sleep.
    #[must_use]
    pub const fn cumulative_net_flux(&self) -> f64 {
        self.cumulative_net_flux
    }

    /// Cumulative maturity debt paid (in bits).
    #[must_use]
    pub const fn cumulative_debt_paid(&self) -> f64 {
        self.cumulative_debt_paid
    }

    /// Cumulative reserve energy bits clipped by `ReserveCap`.
    #[must_use]
    pub const fn reserve_clipped_bits(&self) -> f64 {
        self.reserve_clipped_bits
    }

    /// Cumulative initial energy endowed to initial, sprouted, and injected nodes (`I4`).
    #[must_use]
    pub const fn cumulative_energy_endowed(&self) -> f64 {
        self.cumulative_energy_endowed
    }

    /// Cumulative reserve energy carried out of the circuit by excised nodes (`I4`).
    #[must_use]
    pub const fn cumulative_energy_pruned(&self) -> f64 {
        self.cumulative_energy_pruned
    }

    /// Cumulative negative flux shielded from juvenile nodes (`I4`).
    #[must_use]
    pub const fn cumulative_juvenile_shielded(&self) -> f64 {
        self.cumulative_juvenile_shielded
    }

    /// Enables opt-in epistemic MDL audit trace collection from the current learner state (`I4`).
    pub fn enable_epistemic_audit(&mut self) {
        let comps = self.editable.economy().comparators();
        self.comp_audit_ids.clear();
        let mut initial_comparators = Vec::with_capacity(comps.len());
        for comp in comps {
            let id = self.next_comp_audit_id;
            self.next_comp_audit_id += 1;
            self.comp_audit_ids.push(id);
            initial_comparators.push((id, comp.target_port, comp.scorer.clone()));
        }
        let initial_total_energy: f64 = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .sum();
        let initial_code_bits = self
            .editable
            .active_code_bits_with_tax(self.economy_config.split_code_tax);
        self.epistemic_audit = Some(EpistemicTraceCollector::new_from_snapshot(
            self.economy_config.reward_mode,
            self.economy_config.split_code_tax,
            self.editable.economy().scorers().to_vec(),
            initial_comparators,
            initial_total_energy,
            initial_code_bits,
            self.cumulative_net_flux,
            self.exogenous_injection_bits,
            self.cumulative_debt_paid,
            self.reserve_clipped_bits,
            self.cumulative_energy_endowed,
            self.cumulative_energy_pruned,
            self.cumulative_juvenile_shielded,
        ));
    }

    /// Finishes and returns the opt-in epistemic MDL audit collector, if enabled (`I4`).
    pub fn take_epistemic_audit(&mut self) -> Option<EpistemicTraceCollector> {
        self.epistemic_audit.take()
    }

    fn sync_comp_audit_ids(&mut self) {
        let comps = self.editable.economy().comparators();
        while self.comp_audit_ids.len() < comps.len() {
            let idx = self.comp_audit_ids.len();
            let id = self.next_comp_audit_id;
            self.next_comp_audit_id += 1;
            self.comp_audit_ids.push(id);
            if let Some(audit) = self.epistemic_audit.as_mut() {
                audit.push(EpistemicAuditEvent::RegisterComparator {
                    comp_id: id,
                    target_port: comps[idx].target_port,
                });
            }
        }
    }

    fn remap_comp_audit_ids(&mut self, pre_sub_nodes: &[NodeId], old_to_new: &[Option<NodeId>]) {
        let comps = self.editable.economy().comparators();
        let mut remapped = Vec::with_capacity(comps.len());
        for comp in comps {
            if let Some(old_pos) = pre_sub_nodes.iter().position(|old_sub| {
                old_to_new
                    .get(old_sub.index())
                    .copied()
                    .flatten()
                    .is_some_and(|mapped| mapped == comp.sub_node)
            }) && let Some(&id) = self.comp_audit_ids.get(old_pos)
            {
                remapped.push(id);
            } else {
                let id = self.next_comp_audit_id;
                self.next_comp_audit_id += 1;
                if let Some(audit) = self.epistemic_audit.as_mut() {
                    audit.push(EpistemicAuditEvent::RegisterComparator {
                        comp_id: id,
                        target_port: comp.target_port,
                    });
                }
                remapped.push(id);
            }
        }
        self.comp_audit_ids = remapped;
    }

    fn record_structure_energy_delta(
        &mut self,
        pre_energies: &[f64],
        old_to_new: &[Option<NodeId>],
    ) {
        let post_nodes = self.editable.economy().nodes();
        let mut surviving = vec![false; post_nodes.len()];
        for (old_idx, mapped) in old_to_new.iter().enumerate() {
            if let Some(new_id) = mapped {
                if let Some(slot) = surviving.get_mut(new_id.index()) {
                    *slot = true;
                }
            } else if let Some(&old_e) = pre_energies.get(old_idx) {
                self.cumulative_energy_pruned += old_e;
            }
        }
        for (new_idx, node) in post_nodes.iter().enumerate() {
            if !surviving[new_idx] {
                self.cumulative_energy_endowed += node.energy;
            }
        }
    }

    fn record_juvenile_shielded(&mut self, econ_tick: &EconomyTick) {
        let actual: f64 = econ_tick.node_delta.iter().sum();
        let expected = econ_tick.net_flux - econ_tick.maintenance - econ_tick.clipped_bits;
        let diff = actual - expected;
        if diff.abs() > 1e-12 {
            self.cumulative_juvenile_shielded += diff;
        }
    }

    pub(crate) fn record_skipped_sleep_segment(&mut self) {
        self.sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator += 1;
    }

    pub(crate) fn add_skipped_sleep_segments(&mut self, count: u64) {
        self.sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator = self
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator
            .saturating_add(count);
    }

    /// Sets the active sleep schedule for an exploratory fork.
    pub fn set_sleep_schedule_for_fork(&mut self, schedule: SleepSchedule) {
        self.growth_config.sleep_schedule = schedule;
    }

    /// Enables opt-in M4b Phase 2 macro consolidation and proof explorer for an exploratory fork.
    pub fn enable_consolidation_for_fork(
        &mut self,
        explorer_config: crate::structural::egraph::ExplorerConfig,
    ) {
        self.growth_config.consolidation_enabled = true;
        if explorer_config.palette_transfer_enabled {
            self.growth_config.palette_transfer_enabled = true;
            self.editable.set_palette_transfer_enabled(true);
        }
        self.growth_config.explorer_config = explorer_config;
    }

    /// Returns `true` iff boundary channel `channel` is grounded at sleep entry (`R4`):
    /// its port is driven, its wake forecast scorer has evaluated at least one wake tick,
    /// and its calibrated forecast beats the port's null model ($\hat{q}_c > p_{\text{null},c}$).
    #[must_use]
    pub fn channel_is_grounded(&self, channel: usize) -> bool {
        let Ok(port_u16) = u16::try_from(channel) else {
            return false;
        };
        if !self.is_port_driven(port_u16) {
            return false;
        }
        let Some(scorer) = self.editable.economy().scorers().get(channel) else {
            return false;
        };
        if scorer.ticks() == 0 {
            return false;
        }
        let width = self.editable.circuit().output_width(port_u16);
        let (q_hat, p_null) = if let Some(raw_pred) = self
            .last_wake_predictions
            .as_ref()
            .and_then(|preds| preds.get(channel).copied())
        {
            let pred = width.normalize(raw_pred);
            (
                scorer.q_hat_for(pred),
                scorer.null_model().probability(pred),
            )
        } else {
            let uniform = 1.0 / (2.0f64.powi(i32::from(width.bits())));
            (scorer.q_hat(), uniform)
        };
        q_hat > p_null
    }

    /// Returns `true` iff comparator `comp` is mature, grounded, and scoreable under `schedule` (`R4`, `R7`).
    #[must_use]
    pub fn comparator_is_scoreable_for_sleep(
        &self,
        comp: &ComparatorSite,
        schedule: SleepSchedule,
    ) -> bool {
        if schedule == SleepSchedule::None {
            return false;
        }
        if !comparator_cone_is_mature(self.editable.circuit(), self.editable.economy(), comp) {
            return false;
        }
        if !self.channel_is_grounded(usize::from(comp.target_port)) {
            return false;
        }
        match schedule {
            SleepSchedule::None => false,
            SleepSchedule::ConsistencyOnly => {
                let circuit = self.editable.circuit();
                let tp_bit = if usize::from(comp.target_port) < 64 {
                    1u64 << comp.target_port
                } else {
                    0
                };
                let leaf_mask = comp.primary_channel_mask | comp.alt_channel_mask | tp_bit;
                let full_closure = closed_loop_channel_closure(
                    circuit,
                    leaf_mask,
                    usize::from(circuit.num_outputs()),
                );
                (0..64u32).all(|bit| {
                    (full_closure & (1u64 << bit)) == 0 || self.channel_is_grounded(bit as usize)
                })
            }
            SleepSchedule::ConsistencyReplay => true,
        }
    }

    /// Returns `true` iff at least one mature, grounded, scoreable comparator exists for the
    /// configured [`SleepSchedule`] (`R7`, `I2`).
    #[must_use]
    pub fn has_scoreable_comparator_for_sleep(&self) -> bool {
        let schedule = self.growth_config.sleep_schedule;
        schedule != SleepSchedule::None
            && self
                .editable
                .economy()
                .comparators()
                .iter()
                .any(|comp| self.comparator_is_scoreable_for_sleep(comp, schedule))
    }

    /// Returns `true` iff sleep consolidation is eligible under `schedule`: either
    /// comparator-backed (`has_scoreable_comparator_for_sleep`) or, when `palette_transfer_enabled == true`
    /// and `comparators.is_empty()`, at least 2 grounded channels or 1 grounded channel with
    /// at least 2 active `MacroNode::Call`s (`DR #60`).
    #[must_use]
    pub fn has_eligible_consolidation_trigger_for_schedule(&self, schedule: SleepSchedule) -> bool {
        if schedule == SleepSchedule::None {
            return false;
        }
        if self
            .editable
            .economy()
            .comparators()
            .iter()
            .any(|comp| self.comparator_is_scoreable_for_sleep(comp, schedule))
        {
            return true;
        }
        if !self.growth_config.palette_transfer_enabled {
            return false;
        }
        let lib = self.editable.axiom_library();
        if !lib.is_empty() {
            let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
            let w_obs = self.obs_horizon() as u64;
            let n_entries = lib.entries.len();
            let mut used: Vec<bool> = lib
                .entries
                .iter()
                .map(|e| e.active_call_count > 0)
                .collect();
            if let Some(pc) = self.editable.active_palette() {
                for mn in &pc.nodes {
                    if let crate::metrics::MacroNode::Call { macro_id } = *mn {
                        let lib_idx = pc
                            .palette
                            .get(macro_id)
                            .and_then(|def| lib.entries.iter().position(|e| &e.def == def))
                            .unwrap_or(macro_id);
                        if let Some(slot) = used.get_mut(lib_idx) {
                            *slot = true;
                        }
                    }
                }
            }
            for caller_id in (0..n_entries).rev() {
                if used[caller_id]
                    && let Some(ref hb) = lib.entries[caller_id].hierarchical_body
                {
                    for mn in &hb.nodes {
                        if let crate::metrics::MacroNode::Call { macro_id: callee } = *mn
                            && callee < n_entries
                        {
                            used[callee] = true;
                        }
                    }
                }
            }
            if (0..n_entries).any(|idx| {
                !used[idx] && now_tick.saturating_sub(lib.entries[idx].last_active_tick) >= w_obs
            }) {
                return true;
            }
        }
        if !self.editable.economy().comparators().is_empty() {
            return false;
        }
        let num_out = usize::from(self.editable.circuit().num_outputs());
        let grounded_count = (0..num_out)
            .filter(|&p| self.channel_is_grounded(p))
            .count();
        if grounded_count >= 2 {
            return true;
        }
        let active_macro_calls = self.editable.active_palette().map_or(0, |pc| {
            pc.nodes
                .iter()
                .filter(|n| matches!(n, crate::metrics::MacroNode::Call { .. }))
                .count()
        });
        grounded_count >= 1 && active_macro_calls >= 2
    }

    /// Returns `true` iff sleep consolidation is eligible under the configured [`SleepSchedule`] (`DR #60`).
    #[must_use]
    pub fn has_eligible_consolidation_trigger_for_sleep(&self) -> bool {
        self.has_eligible_consolidation_trigger_for_schedule(self.growth_config.sleep_schedule)
    }

    /// Configured paired wake-envelope node evaluation cap for sleep arms (`R2`), if any.
    #[must_use]
    pub const fn max_episode_node_evals(&self) -> Option<u64> {
        self.max_episode_node_evals
    }

    /// Sets the paired wake-envelope node evaluation cap for sleep arms (`R2`).
    pub fn set_max_episode_node_evals(&mut self, max_evals: Option<u64>) {
        self.max_episode_node_evals = max_evals;
    }

    /// Sets the active episode node-evaluation envelope `(cap, end_substrate_tick)` (`R2`).
    pub(crate) fn set_episode_node_eval_envelope(
        &mut self,
        max_evals: Option<u64>,
        episode_end_substrate_tick: Option<u64>,
    ) {
        self.max_episode_node_evals = max_evals;
        self.episode_node_eval_envelope = max_evals.map(|cap| (cap, episode_end_substrate_tick));
    }

    /// Runs a canonical scheduled wake–sleep episode of `total_substrate_ticks` substrate ticks (`R2`, `R7`, `I5`).
    pub fn run_wake_sleep_episode<G: FiniteStateGenerator>(
        &mut self,
        env: &mut NoisyEnvironment<G>,
        total_substrate_ticks: u64,
        warmup_ticks: u64,
        max_eval_ticks: u64,
    ) -> WakeSleepEpisodeReport {
        sleep_run_wake_sleep_episode(
            self,
            env,
            total_substrate_ticks,
            warmup_ticks,
            max_eval_ticks,
        )
    }

    /// Runs a canonical scheduled wake–sleep episode bounded by `max_episode_node_evals` (`R2`).
    pub fn run_wake_sleep_episode_with_cap<G: FiniteStateGenerator>(
        &mut self,
        env: &mut NoisyEnvironment<G>,
        total_substrate_ticks: u64,
        warmup_ticks: u64,
        max_eval_ticks: u64,
        max_episode_node_evals: Option<u64>,
    ) -> WakeSleepEpisodeReport {
        sleep_run_wake_sleep_episode_with_cap(
            self,
            env,
            total_substrate_ticks,
            warmup_ticks,
            max_eval_ticks,
            max_episode_node_evals,
        )
    }

    /// Total sprout transactions committed.
    #[must_use]
    pub const fn sprout_events(&self) -> u64 {
        self.sprout_events
    }

    /// Total starvation prunings committed.
    #[must_use]
    pub const fn starvation_prune_events(&self) -> u64 {
        self.starvation_prune_events
    }

    /// Per-output-port starvation prunings where a starved node lay in `BoundaryOut(p)`'s backward
    /// cone or in a comparator cone targeting port `p` (`M2B-B2`).
    #[must_use]
    pub fn port_starvation_prune_events(&self) -> &[u64] {
        &self.port_starvation_prune_events
    }

    /// Total starvation prunings hitting a registered comparator cone (`sub_node`, `eqz_node`, or
    /// upstream branch) (`M2B-B2`).
    #[must_use]
    pub const fn comparator_starvation_prune_events(&self) -> u64 {
        self.comparator_starvation_prune_events
    }

    /// Total causal zero-sensitivity idle prunings committed.
    #[must_use]
    pub const fn idle_prune_events(&self) -> u64 {
        self.idle_prune_events
    }

    /// Total `M3-E2` verified local pass-through excisions committed.
    #[must_use]
    pub const fn local_excision_events(&self) -> usize {
        self.local_excision_events
    }

    /// Cumulative exogenous description debt bits prepaid by `InjectionMode::Established` edits.
    #[must_use]
    pub const fn exogenous_injection_bits(&self) -> f64 {
        self.exogenous_injection_bits
    }

    /// Number of externally injected detour nodes still present in the live circuit.
    #[must_use]
    pub fn surviving_injected_detour_nodes(&self) -> usize {
        self.injected_detour_nodes.len()
    }

    /// Total autonomous ring-closure events committed.
    #[must_use]
    pub const fn ring_closure_events(&self) -> u64 {
        self.ring_closure_events
    }

    /// Total Stage 3 causal-disjoint redundancy sprouts committed.
    #[must_use]
    pub const fn redundancy_sprout_events(&self) -> u64 {
        self.redundancy_sprout_events
    }

    /// Total comparator driver handoff promotions committed in Wake.
    #[must_use]
    pub const fn driver_handoff_events(&self) -> u64 {
        self.driver_handoff_events
    }

    /// Total comparator disagreement refutation prunings committed in Wake.
    #[must_use]
    pub const fn disagreement_prune_events(&self) -> u64 {
        self.disagreement_prune_events
    }

    /// Current number of active registered comparators.
    #[must_use]
    pub fn active_comparator_count(&self) -> usize {
        self.editable.economy().comparators().len()
    }

    /// Cumulative comparator agreement ticks (`eqz == 1`) recorded in the economy.
    #[must_use]
    pub const fn comparator_agreement_ticks(&self) -> u64 {
        self.editable.economy().comparator_agreement_ticks()
    }

    /// Cumulative comparator disagreement ticks (`eqz == 0`) recorded in the economy.
    #[must_use]
    pub const fn comparator_disagreement_ticks(&self) -> u64 {
        self.editable.economy().comparator_disagreement_ticks()
    }

    /// Cumulative net flux (in bits) credited through registered comparators.
    #[must_use]
    pub const fn cumulative_comparator_flux(&self) -> f64 {
        self.editable.economy().cumulative_comparator_flux()
    }

    /// Diagnostic epoch snapshots captured for port 0 across developmental milestones.
    #[must_use]
    pub fn epoch_snapshots(&self) -> &[GrowthEpochSnapshot] {
        self.port_states
            .first()
            .map_or(&[], |state| state.epoch_snapshots.as_slice())
    }

    /// Diagnostic epoch snapshots captured for a specific output port `port`.
    #[must_use]
    pub fn port_epoch_snapshots(&self, port: u16) -> Option<&[GrowthEpochSnapshot]> {
        self.port_states
            .get(usize::from(port))
            .map(|state| state.epoch_snapshots.as_slice())
    }

    fn record_epoch_snapshot(&mut self, port_idx: usize, epoch: usize, include_mi: bool) {
        let diag_buf = &self.port_states[port_idx].diagnostic_buffer;
        let residuals: Vec<u64> = diag_buf.residuals.iter().map(|f| f[port_idx]).collect();
        let port_u16 = port_idx as u16;
        let port_w = self.editable.circuit().output_width(port_u16);
        let allow_cross_width = self.growth_config.heterogeneous_width_enabled
            && self.editable.circuit().is_heterogeneous();
        let features = diag_buf.build_signal_pool_with_width_mode(
            self.editable.circuit(),
            &self.obs_window,
            port_u16,
            self.growth_config.max_reactive_lag,
            Some(self.editable.economy()),
            allow_cross_width,
        );
        let Ok(diag_res) = diagnose_residual(port_w, &residuals, &features, self.growth_config)
        else {
            return;
        };
        let mismatches = diag_buf
            .truth
            .iter()
            .zip(&diag_buf.predictions)
            .filter(|(t, p)| port_w.normalize(t[port_idx]) != port_w.normalize(p[port_idx]))
            .count();
        let w = diag_buf.len() as u64;
        let loss = facts_code_bits(port_w, w, mismatches as u64) / (w as f64);
        let best_feature_mi_bits = if include_mi {
            diag_res
                .best_feature
                .as_ref()
                .map(|f| f.mutual_information_bits)
        } else {
            None
        };
        self.port_states[port_idx]
            .epoch_snapshots
            .push(GrowthEpochSnapshot {
                port: port_u16,
                tick: self.tick,
                epoch,
                kt_loss_bits_per_symbol: loss,
                residual_entropy_bits: diag_res.residual_entropy_bits,
                best_feature_mi_bits,
                node_count: self.editable.circuit().node_count(),
            });
    }

    /// Active marginal debt ledger.
    #[must_use]
    pub const fn ledger(&self) -> &MarginalDebtLedger {
        &self.ledger
    }

    /// Mutable reference to active marginal debt ledger.
    pub fn ledger_mut(&mut self) -> &mut MarginalDebtLedger {
        &mut self.ledger
    }

    /// Assembles current M1 telemetry summary.
    #[must_use]
    pub fn telemetry(&self) -> ArkheM1Telemetry {
        let final_node_count = self.editable.circuit().node_count();
        let final_split_count = self
            .editable
            .circuit()
            .nodes()
            .iter()
            .filter(|&&p| p == Primitive::Split)
            .count();
        let final_delay_count = self
            .editable
            .circuit()
            .nodes()
            .iter()
            .filter(|&&p| matches!(p, Primitive::Delay { .. }))
            .count();
        let final_total_energy: f64 = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .sum();
        let min_mature_node_energy = self
            .editable
            .economy()
            .nodes()
            .iter()
            .filter(|n| n.juvenile_ticks == 0)
            .map(|n| n.energy)
            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let code_bits = circuit_code_bits_with_tax(
            self.editable.circuit(),
            0,
            self.economy_config.split_code_tax,
        );
        let null_calibrated_mdl_delta_bits = code_bits - self.cumulative_net_flux;

        ArkheM1Telemetry {
            final_node_count,
            final_split_count,
            final_delay_count,
            final_total_energy,
            min_mature_node_energy,
            cumulative_net_flux: self.cumulative_net_flux,
            cumulative_maturity_debt_paid: self.cumulative_debt_paid,
            null_calibrated_mdl_delta_bits,
            sprout_events: self.sprout_events,
            ring_closure_events: self.ring_closure_events,
            starvation_prune_events: self.starvation_prune_events,
            idle_prune_events: self.idle_prune_events,
            reserve_clipped_count: self.reserve_clipped_count,
            reserve_clipped_bits: self.reserve_clipped_bits,
            sprout_blocked_max_nodes: self.sprout_blocked_max_nodes,
            candidate_undecidable: self.candidate_undecidable,
            candidate_list_truncated: self.candidate_list_truncated,
            lag_horizon_bound: self.lag_horizon_bound,
            ring_period_bound: self.ring_period_bound,
            reserve_mismatch_floored: self.reserve_mismatch_floored,
            lag_deepening_steps: self.lag_deepening_steps,
            sprout_budget_exhausted: self.sprout_budget_exhausted,
            replay_budget_exhausted: self.replay_budget_exhausted,
            eval_cap_exhausted: self.eval_cap_exhausted,
            episode_envelope_exhausted: self.episode_envelope_exhausted,
            surgery_cap_exhausted: self.surgery_cap_exhausted,
            redundancy_sprout_events: self.redundancy_sprout_events,
            active_comparator_count: self.active_comparator_count(),
            comparator_agreement_ticks: self.comparator_agreement_ticks(),
            comparator_disagreement_ticks: self.comparator_disagreement_ticks(),
            cumulative_comparator_flux: self.cumulative_comparator_flux(),
            driver_handoff_events: self.driver_handoff_events,
            disagreement_prune_events: self.disagreement_prune_events,
            local_excision_events: self.local_excision_events,
            exogenous_injection_bits: self.exogenous_injection_bits,
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_promotion_telemetry;
