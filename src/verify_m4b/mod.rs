//! Milestone M4b: Theorem Discovery and Consolidation (`census-m4b`, `pilot-m4b`, `explore-m4b`,
//! and registered confirmatory verifier `verify-m4b`).
//!
//! Shares the paired 3-arm (`A` = wake-only, `B` = canonical `S-A`, `C` = `S-A` + metered `1:1`
//! consolidation) simulation engine over M4a spontaneous tasks (`src/verify_m4a/tasks.rs`) while
//! preserving `ArkheLearner`, RNG, metabolic economy, and `golden_traces` 100% bit-identical when
//! `consolidation_enabled = false`.

pub mod census;
pub mod controls;
pub mod explore;
pub mod pilot;
pub mod proof;
pub mod subgraphs;
pub mod verify;

pub use census::{
    CensusM4bReport, CensusStratumSummary, CensusTaskRow, OccurrenceAccessibility,
    RuntimeProjection, check_census_m4b_seed_range, run_census_m4b,
};
pub use controls::{ControlVerdict, ControlsSuiteReport, run_phase1_controls};
pub use explore::{
    ConsolidationRawOpsTotals, ControlsOutsideSpSummary, CtPairedControlCheck,
    EvalHorizonSensitivityRow, ExploreDistributionStats, ExploreM4bReport,
    ExploreRuntimeProjection, G4b1AccountingTaskSummary, G4b2SoundnessTaskSummary,
    G4b3DiscoveryTaskSummary, G4b4ComparisonTaskSummary, StratumExploreSummary, TaskExploreSummary,
    check_explore_m4b_seed_range, run_explore_m4b,
};
pub use pilot::{
    AdversarialRejectionRow, PilotControlSummary, PilotM4bReport, PilotTaskSummary,
    check_pilot_m4b_seed_range, run_adversarial_rejection_checks,
    run_combinational_positive_control, run_pilot_m4b,
};
pub use proof::{
    ArchiveRecheckReport, DerivationArchiveRecord, EquivalenceLatencySpec,
    EquivalenceProofCertificate, ExplicitStateRelation, FactStatsRecord, FourTermMdlLedger,
    HeldOriginArchive, LiveStatePairSpec, LoopbackGateEvidence, OriginCausalRole,
    PortBijectionSpec, PromotionArchive, ProofBudget, ProofOutcome, ProofPhase,
    check_equivalence_certificate, recheck_promotion_archive,
};
pub use subgraphs::{
    CandidateClass, CircuitOpportunityAnalysis, EquivalenceClassification, EquivalenceVerdict,
    ExtractedSubgraph, H7EquivalenceCandidate, InterfaceMetadata, InterfaceSensitivityRow,
    RepeatedConeCandidate, analyze_circuit_opportunities, verify_combinational_equivalence,
    verify_sequential_equivalence,
};
pub use verify::{
    CleanH5ScopeBoundary, CleanH5ScopeBoundaryCell, FaultStressIsolationRow,
    G4b3TaskPublicationRow, M4bGateReport, M4bVerificationReport, check_verify_m4b_seed_range,
    run_verify_m4b,
};
