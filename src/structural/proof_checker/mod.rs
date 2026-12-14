//! Independent equivalence proof checker for bounded Level-0 subcircuits.
//!
//! Architectural isolation invariant: this module depends **only** on `crate::substrate` and does
//! **not** import or inspect `crate::structural::egraph`, `crate::structural::learner`,
//! `crate::verify_m4a::oracle`, or sampled rollout caches. Any candidate equivalence must be
//! certified solely from the two expanded Level-0 [`Circuit`] bodies, typed port bijections,
//! latency bounds, and explicit reset/live register relations.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::metrics::mdl::{
    AxiomLibrary, MacroNode, Palette, PaletteCircuit, expand_macros_to_primitives,
};
use crate::substrate::{
    Circuit, EvalError, InvariantError, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
    Width, WireDelayMode,
};

/// Exact verification resource caps (`proof_unknown` emitted on exhaustion; never promoted).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofBudget {
    /// Maximum exhaustive `2^(k*m)` input combinations verified for combinational pairs.
    pub max_input_valuations: usize,
    /// Maximum exhaustive `2^(k*m)` input transitions checked per reachable product state.
    pub max_sequential_input_valuations: usize,
    /// Maximum reachable `(lhs_regs, rhs_regs)` product states explored from a start pair.
    pub max_product_states: usize,
    /// Maximum total `(product_state, input)` transitions evaluated across all start pairs.
    pub max_transitions: usize,
}

impl ProofBudget {
    /// Returns a copy whose per-call valuation/transition caps do not exceed `max_step_allowance`.
    #[must_use]
    pub fn clamp_step_allowance(self, max_step_allowance: usize) -> Self {
        Self {
            max_input_valuations: self.max_input_valuations.min(max_step_allowance),
            max_sequential_input_valuations: self
                .max_sequential_input_valuations
                .min(max_step_allowance),
            max_product_states: self.max_product_states.min(max_step_allowance.max(1)),
            max_transitions: self.max_transitions.min(max_step_allowance),
        }
    }
}

impl Default for ProofBudget {
    fn default() -> Self {
        Self {
            max_input_valuations: 65_536,
            max_sequential_input_valuations: 256,
            max_product_states: 4_096,
            max_transitions: 131_072,
        }
    }
}

/// Typed bijection relating `rhs` ports onto `lhs` ports (`perm[rhs_port] = lhs_port`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortBijectionSpec {
    /// Bijection mapping `rhs` input index `0..m` to `lhs` input index `0..m`.
    pub in_perm_rhs_to_lhs: Vec<usize>,
    /// Bijection mapping `rhs` output index `0..p` to `lhs` output index `0..p`.
    pub out_perm_rhs_to_lhs: Vec<usize>,
}

/// Structural register count and I/O register latency metadata audited against both subcircuits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquivalenceLatencySpec {
    /// Expected number of state registers (`DELAY` + `TicksPerHop` edge regs) in `lhs_body`.
    pub lhs_register_count: usize,
    /// Expected number of state registers (`DELAY` + `TicksPerHop` edge regs) in `rhs_body`.
    pub rhs_register_count: usize,
    /// Shortest `BoundaryIn -> BoundaryOut` register depth of `lhs_body` (`None` if autonomous).
    pub lhs_min_register_latency: Option<u16>,
    /// Longest `BoundaryIn -> BoundaryOut` register depth of `lhs_body` (`None` if autonomous).
    pub lhs_max_register_latency: Option<u16>,
    /// Shortest `BoundaryIn -> BoundaryOut` register depth of `rhs_body` (`None` if autonomous).
    pub rhs_min_register_latency: Option<u16>,
    /// Longest `BoundaryIn -> BoundaryOut` register depth of `rhs_body` (`None` if autonomous).
    pub rhs_max_register_latency: Option<u16>,
}

/// Explicit per-instance live register correspondence `(lhs_live_regs, rhs_live_regs)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveStatePairSpec {
    /// Host call/instance index this live-state witness certifies.
    pub instance_index: usize,
    /// Canonical `lhs_body` register assignment (length == `lhs_register_count`).
    pub lhs_live_regs: Vec<u64>,
    /// Replaced host instance `rhs_body` register values (length == `rhs_register_count`).
    pub rhs_live_regs: Vec<u64>,
}

/// Explicit initial-reset and live-state relations verified from tick 0 by product bisimulation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplicitStateRelation {
    /// Declared reset register values of `lhs_body`.
    pub lhs_reset_regs: Vec<u64>,
    /// Declared reset register values of `rhs_body`.
    pub rhs_reset_regs: Vec<u64>,
    /// One explicit pair per live host instance (empty allowed only for pure combinational or reset-only explorer discovery checks).
    pub live_pairs: Vec<LiveStatePairSpec>,
}

/// Which verification phase produced a counterexample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofPhase {
    /// Exhaustive `2^(k*m)` combinational input valuation sweep.
    Combinational,
    /// Reachable product-state bisimulation starting at declared reset states.
    ResetBisimulation,
    /// Reachable product-state bisimulation starting at mapped live host registers.
    LiveStateBisimulation,
}

/// Result of [`check_equivalence_certificate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofOutcome {
    /// All `2^(k*m)` combinational input combinations produced identical per-port outputs.
    ProvenCombinational {
        /// Number of exhaustive input vectors verified.
        valuations_checked: usize,
    },
    /// Exact finite product-state bisimulation proved equivalence from reset AND all declared live state pairs.
    ProvenSequential {
        /// Reachable product states visited from reset.
        reset_states_visited: usize,
        /// Reachable product states visited per checked live-state pair.
        live_states_visited: Vec<usize>,
        /// Total `(product_state, input_vec)` transitions checked.
        total_transitions: usize,
    },
    /// Expanded Level-0 subcircuits are strictly graph-isomorphic under a verified vertex,
    /// port, and register bijection (`alpha`-equivalence; `DR #61`).
    ProvenIsomorphic {
        /// Number of verified vertices `|V_L| + |V_R|`.
        nodes_verified: usize,
        /// Number of verified directed edges `|E_L| + |E_R|`.
        edges_verified: usize,
        /// Number of verified compiled registers `R`.
        registers_verified: usize,
        /// Number of live-state pairs checked.
        live_pairs_verified: usize,
    },
    /// Concrete counterexample found: candidate equivalence is strictly false.
    Refuted {
        /// Phase where divergence occurred.
        phase: ProofPhase,
        /// Tick offset from the phase's start state.
        tick: usize,
        /// Witness input vector in `rhs` port order.
        input_vec_rhs: Vec<u64>,
        /// Expected `lhs` outputs in `rhs` port order.
        expected_lhs_in_rhs_order: Vec<u64>,
        /// Actual `rhs` outputs in `rhs` port order.
        actual_rhs: Vec<u64>,
        /// Human-readable counterexample summary.
        detail: String,
    },
    /// Proof budget exhausted before completing verification (`proof_unknown`: never promote).
    Unknown {
        /// Reason verification halted early.
        reason: String,
        /// Transitions completed before halting.
        transitions_checked: usize,
        /// Product states visited in the active phase before halting.
        product_states_visited: usize,
    },
    /// Invalid or tampered certificate metadata / invariants.
    Incompatible {
        /// Structural or metadata mismatch explanation.
        detail: String,
    },
}

impl ProofOutcome {
    /// Returns `true` iff this outcome certifies equivalence (`ProvenCombinational`,
    /// `ProvenSequential`, or `ProvenIsomorphic`).
    #[must_use]
    pub const fn is_proven(&self) -> bool {
        matches!(
            self,
            Self::ProvenCombinational { .. }
                | Self::ProvenSequential { .. }
                | Self::ProvenIsomorphic { .. }
        )
    }
}

/// Self-contained equivalence proof certificate verifiable independently of the explorer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquivalenceProofCertificate {
    /// Uniform wire bit-width `k`.
    pub width: Width,
    /// Uniform wire propagation model (`Combinational` vs `TicksPerHop`).
    pub wire_delay: WireDelayMode,
    /// Expanded Level-0 canonical replacement body (`MacroDef.body`).
    pub lhs_body: Circuit,
    /// Expanded Level-0 host origin subcircuit (`orig_body`).
    pub rhs_body: Circuit,
    /// Typed port bijection `rhs -> lhs`.
    pub interface: PortBijectionSpec,
    /// Audited register counts and min/max register latencies.
    pub latency: EquivalenceLatencySpec,
    /// Explicit reset and per-instance live register relations.
    pub state_relation: ExplicitStateRelation,
    /// Independent verifier outcome recorded when the certificate was sealed.
    pub outcome: ProofOutcome,
    /// Total checker steps/transitions executed when sealing.
    pub checker_steps: usize,
    /// Total product states explored across phases when sealing.
    pub product_states_visited: usize,
    /// Total combinational input valuations checked when sealing.
    pub combinational_valuations_checked: usize,
    /// Sealed `rhs -> lhs` vertex bijection (`pi_V`) when `outcome` is `ProvenIsomorphic`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_perm_rhs_to_lhs: Option<Vec<usize>>,
}

mod isomorphism;
mod symbolic;
pub mod trunc_lift;
mod verify_calls;

use isomorphism::*;

pub use isomorphism::{
    certify_and_seal_equivalence, certify_and_seal_equivalence_with_isomorphism,
};
pub use symbolic::{
    check_equivalence_certificate, compute_io_register_latencies, compute_latency_spec,
    verify_subcircuit_equivalence,
};
pub use trunc_lift::{
    CertTruncLiftError, LiftedAxiomLibrary, lift_axiom_library_trunc,
    lift_equivalence_certificate_trunc,
};
pub use verify_calls::{
    BodyHostRegisterMap, RegisterOrigin, compiled_register_layout, extract_reset_registers,
    extract_subcircuit_with_crossing_edges, extract_subcircuit_with_port_order,
    map_subcircuit_registers_to_host, scalar_state_register_mismatch,
    search_compatible_live_state_for_lhs, search_compatible_live_state_for_lhs_metered,
    search_compatible_live_state_for_lhs_metered_with_isomorphism, verify_axiom_library,
    verify_palette_circuit_disjoint_call_registers, verify_palette_dag_and_expansions,
    verify_palette_entry_expansion,
};

#[cfg(test)]
#[path = "../proof_checker_tests.rs"]
mod proof_checker_tests;
#[cfg(test)]
mod tests;
