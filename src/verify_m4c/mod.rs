//! Milestone M4c Phase 4 Confirmatory Verification Suite (`arkhe verify-m4c`, `DR #62` Locked).
//!
//! Reuses the canonical paired 3-arm (`Arm A` = scratch Level-0, `Arm B` = unrelated palette,
//! `Arm C` = spontaneous self-learned transfer) simulation engine from
//! [`crate::harness::transfer_runner`], scores all five pre-registered `DR #62` gates
//! (`G4C.1`–`G4C.5`) via [`crate::stats::evaluate_stratified_from_bank_maps`] with finite Option D
//! `tail_metrics`, runs embedded `G4C.2` controls (`controls`), and enforces strict holdout &
//! partial-bank isolation (`60_200..=60_299`, consumed and permanently sealed under `DR #63`).

pub mod controls;
pub mod verify;

pub use controls::{
    M4cControlCheck, M4cControlsSummary, run_adversarial_adv1_through_adv6, run_dr61_tamper_checks,
    run_level2_composition_control, run_m4b_witness_control, run_m4c_embedded_controls,
};
pub use verify::{
    G4c3TaskPublicationRow, G4c4ScopeRow, M4cGateReport, M4cLevel2WitnessExport,
    M4cVerificationReport, VERIFY_M4C_HOLDOUT_BANKS, check_verify_m4c_seed_range, run_verify_m4c,
    run_verify_m4c_with_witness,
};
