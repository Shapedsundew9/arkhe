//! Interventional path of M6 (DR #69): hypotheses, lock state and refutation.

mod actuator;
mod gate;
mod query_planner;
mod signature;
mod state;

pub(crate) use actuator::prune_refuted_cone;
#[cfg(test)]
pub(crate) use gate::exclusion_signature;
pub(crate) use gate::{Admission, PortGate, RemovalJudgement, raw_signature_of_law};
pub(crate) use query_planner::{arm_value, roll_forward};
pub(crate) use signature::source_signature;
#[cfg(test)]
pub(crate) use state::port_cones;

pub use signature::cone_signature;
pub use state::{ActionMode, HypothesisStatus, Refutation};
pub(crate) use state::{HypothesisArm, InterventionalState, PortLaw, Shadow, cone_code_bits};
