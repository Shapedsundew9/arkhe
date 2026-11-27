//! Milestone M4b Phase 1: Opportunity Census, Uniquely-Decodable Palette Accounting,
//! Bounded Interface Equivalence Checking, and Positive/Negative Controls.
//!
//! Strictly read-only instrumentation over M4a spontaneous tasks (`src/verify_m4a/tasks.rs`)
//! under reference schedule **S-A** (`ConsistencyOnly`), preserving `ArkheLearner`, RNG,
//! metabolic economy, and `golden_traces` 100% bit-identical.

pub mod census;
pub mod controls;
pub mod subgraphs;

pub use census::{
    CensusM4bReport, CensusStratumSummary, CensusTaskRow, OccurrenceAccessibility,
    RuntimeProjection, check_census_m4b_seed_range, run_census_m4b,
};
pub use controls::{ControlVerdict, ControlsSuiteReport, run_phase1_controls};
pub use subgraphs::{
    CandidateClass, CircuitOpportunityAnalysis, EquivalenceClassification, EquivalenceVerdict,
    ExtractedSubgraph, H7EquivalenceCandidate, InterfaceMetadata, InterfaceSensitivityRow,
    RepeatedConeCandidate, analyze_circuit_opportunities, verify_combinational_equivalence,
    verify_sequential_equivalence,
};
