//! Charter §3.1 Structural Layer (Coordinate-free dynamic graph development).

pub mod action;
pub mod economy;
pub mod egraph;
pub mod graph_edit;
pub mod growth;
pub mod interventions;
pub mod learner;
pub mod live;
pub mod phase_clock;
pub mod promotion;
pub mod proof_checker;
pub mod sensitivity;
pub mod sleep;
pub mod surgery;

pub use action::{ActionMode, HypothesisStatus, Refutation};

pub use egraph::{
    AXIOM_SET_VERSION, AxiomRuleSpec, CANONICALISATION_RULES, ConsolidationWorkRates,
    DeterministicEGraph, EGraphExplorationResult, EGraphMacroProposal, ELEMENTARY_REWRITE_RULES,
    ExplorerConfig, ExplorerDerivationKind, ExplorerTelemetry, H7ExclusionReason, HostConeRole,
    PRIMITIVE_AXIOMS, SeededHostCone, explore_h7_macro_proposals,
    explore_h7_macro_proposals_budgeted,
};

pub use economy::{
    ComparatorObservation, ComparatorSite, EconomyConfig, EconomyError, EconomyState, EconomyTick,
    ExecutionPhase, NodeEconomy, RESERVE_MISMATCH_DENOM_FLOOR, ReserveCap, RewardMode,
    channel_independence_weight,
};
pub use graph_edit::{
    DerivationConeInfo, SplicedComparator, advance_tph_autonomous_ring_phase,
    build_autonomous_ring, build_autonomous_ring_source, comparator_exclusive_arm_nodes,
    cone_channel_mask, derivation_cone_info, excise_comparator_branch, is_pure_boundary_split,
    materialize_const_loop, prune_starved_preserving_healthy_split_branches, source_register_depth,
    splice_comparator_onto_port, stack_output_binary_op, swap_comparator_driver, tap_source,
};
pub use growth::{
    AutonomousRingProposal, COMPARATOR_PRIMITIVE_COUNT, DiagnosticLaw, FeatureScore, GrowthConfig,
    GrowthError, MDL_TIE_BREAK_EPS, RING_SIM_SENSITIVITY_SAMPLES, RedundancySproutProposal,
    ResidualDiagnostics, ResidualFeature, ResidualFeedbackMode, SMALL_CONST_CANDIDATE_CAP,
    ScoredSproutProposal, SiteCounters, SproutTelemetry, diagnose_residual,
    diagnostic_buffer_capacity_for_width, effective_comparator_juvenile_ticks,
    effective_comparator_juvenile_ticks_with_primitives, effective_diagnostic_window,
    effective_juvenile_ticks, effective_max_nodes, motif_is_cross_channel, observation_horizon,
    observation_horizon_for_width, port_cone_register_depth,
    propose_autonomous_delay_ring_scored_with_telemetry,
    propose_autonomous_delay_ring_with_telemetry, propose_redundancy_sprout,
    propose_sprout_band_scored_with_telemetry, propose_sprout_band_with_telemetry,
};
pub use learner::{ArkheLearner, GrowthEpochSnapshot, OfflineLoopbackReport};
pub use live::{
    LiveCircuit, LiveError, LiveTick, node_output_values, well_mixed_description_debts,
    well_mixed_wire_steps,
};
pub use promotion::{
    ConsolidationTelemetry, DerivationArchiveRecord, FactStatsRecord, FourTermMdlLedger,
    HeldOriginArchive, LoopbackGateEvidence, OriginCausalRole, PromotionArchive,
    evaluate_charter_43_promotion, evaluate_charter_43_promotion_budgeted,
};
pub use sensitivity::{
    CausalAncestry, ComparatorCausalAncestry, ComparatorSensitivitySnapshot, ComparatorTarget,
    EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS, EXACT_SENSITIVITY_MAX_BITS, NodeActivity,
    SensitivityError, SensitivityEvaluationMode, SensitivitySnapshot, SleepSensitivityMask,
    assemble_causal_ancestry, assemble_causal_ancestry_sleep_masked,
    assemble_causal_ancestry_with_comparators, counterfactual_sensitivity,
    counterfactual_sensitivity_audited, counterfactual_sensitivity_sleep_masked_audited,
    counterfactual_sensitivity_with_comparators,
    counterfactual_sensitivity_with_comparators_audited,
    counterfactual_sensitivity_with_mode_audited, exact_wake_sensitivity_node_evals,
    exact_wake_sensitivity_node_evals_with_mode, ring_identity_input_weights, source_node_for_wire,
};
pub use sleep::{
    ComputeLedger, EpistemicConservationReport, EpistemicTraceCollector, FactBuffer, SleepSchedule,
    SleepSegmentReport, SleepTelemetry, TwoSampleKtResult, WakeSleepEpisodeReport,
    derived_wake_sleep_windows, run_wake_sleep_episode, run_wake_sleep_episode_audited,
    run_wake_sleep_episode_with_cap, two_sample_kt_match_test, verify_epistemic_mdl_conservation,
};
pub use surgery::{
    ActivePaletteRuntime, EditableCircuit, MacroCallRuntime, MarginalDebtLedger, SurgeryError,
};
