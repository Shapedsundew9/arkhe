//! Transactional graph edits that preserve live register phases and node economy.

use std::fmt;

use crate::structural::economy::EconomyError;
use crate::substrate::EvalError;

mod certify;
mod cones;
mod editable;
mod palette;
mod prune;
mod rewire;

pub use cones::{
    comparator_tap_split_nodes, primary_cone_nodes, primary_cone_nodes_without_comparator_taps,
};
pub use editable::{EditableCircuit, MarginalDebtLedger};
pub use palette::{ActivePaletteRuntime, MacroCallRuntime};

pub(crate) use cones::{
    port_cone_changed, port_is_cone_mature, port_is_primed, port_upstream_cone_and_edges,
    port_uses_boundary_in, tap_source_with_width,
};
pub(crate) use editable::register_mapping;
pub(crate) use rewire::explicit_delay_register_index;

/// Audited node-evaluation counters recorded during structural verification and pruning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SurgeryEvalAudit {
    pub replay_node_evals: u64,
    pub sensitivity_node_evals: u64,
    pub max_additional_node_evals: Option<u64>,
    pub budget_cap_hit: bool,
}

impl SurgeryEvalAudit {
    #[must_use]
    pub const fn total_evals(&self) -> u64 {
        self.replay_node_evals
            .saturating_add(self.sensitivity_node_evals)
    }

    #[must_use]
    pub fn can_afford(&self, additional: u64) -> bool {
        self.max_additional_node_evals
            .is_none_or(|cap| self.total_evals().saturating_add(additional) <= cap)
    }

    pub fn try_reserve_replay(&mut self, additional: u64) -> bool {
        if !self.can_afford(additional) {
            self.budget_cap_hit = true;
            return false;
        }
        self.replay_node_evals = self.replay_node_evals.saturating_add(additional);
        true
    }
}

/// Errors returned by a state-preserving circuit edit.
#[derive(Debug)]
pub enum SurgeryError {
    /// The edited circuit violated a substrate invariant.
    Substrate(crate::substrate::InvariantError),
    /// Node or register economy state could not be remapped.
    Economy(EconomyError),
    /// The new scalar state rejected its preserved register values.
    Evaluation(EvalError),
    /// A node map was not a partial one-to-one mapping into the edited circuit.
    InvalidNodeMapping,
}

impl fmt::Display for SurgeryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Substrate(error) => write!(f, "surgery produced an invalid circuit: {error}"),
            Self::Economy(error) => write!(f, "surgery economy remap failed: {error}"),
            Self::Evaluation(error) => write!(f, "surgery register remap failed: {error}"),
            Self::InvalidNodeMapping => write!(f, "invalid old-to-new node mapping"),
        }
    }
}

impl std::error::Error for SurgeryError {}

impl From<crate::substrate::InvariantError> for SurgeryError {
    fn from(value: crate::substrate::InvariantError) -> Self {
        Self::Substrate(value)
    }
}

impl From<EconomyError> for SurgeryError {
    fn from(value: EconomyError) -> Self {
        Self::Economy(value)
    }
}

impl From<EvalError> for SurgeryError {
    fn from(value: EvalError) -> Self {
        Self::Evaluation(value)
    }
}

#[cfg(test)]
mod tests;
