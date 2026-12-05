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

/// Computes exact `(min_register_latency, max_register_latency)` from `BoundaryIn` to `BoundaryOut`.
///
/// Accounts for both explicit `Primitive::Delay` registers (`+1` tick) and `WireDelayMode::TicksPerHop`
/// edge `hops`. Returns `(None, None)` when outputs do not causally depend on any `BoundaryIn`.
#[must_use]
pub fn compute_io_register_latencies(circuit: &Circuit) -> (Option<u16>, Option<u16>) {
    // Topological forward relaxation guarantees every causal Dependency path is visited once.
    // Cycles break only across registers (`DELAY` or `hops > 0`). We propagate direct path lengths
    // modulo acyclic combinational DAG, then relax bounded multi-hop register depths up to `node_count + 2`.
    let n = circuit.node_count();
    let max_iters = n.saturating_add(circuit.edges().len()).saturating_add(2);
    let mut node_min: Vec<Option<u16>> = vec![None; n];
    let mut node_max: Vec<Option<u16>> = vec![None; n];

    let hop_cost = |hops: u16| -> u16 {
        match circuit.wire_delay() {
            WireDelayMode::Combinational => 0,
            WireDelayMode::TicksPerHop => hops,
        }
    };

    for _ in 0..max_iters {
        let mut changed = false;
        for edge in circuit.edges() {
            let edge_reg = hop_cost(edge.hops);
            let (src_min, src_max) = match edge.src {
                SignalSource::BoundaryIn(_) => (Some(0u16), Some(0u16)),
                SignalSource::NodeOut { node, .. } => {
                    let is_delay = matches!(
                        circuit.nodes().get(node.index()),
                        Some(Primitive::Delay { .. })
                    );
                    let reg_add = u16::from(is_delay);
                    (
                        node_min[node.index()].map(|v| v.saturating_add(reg_add)),
                        node_max[node.index()].map(|v| v.saturating_add(reg_add)),
                    )
                }
            };
            if let (Some(s_min), Some(s_max)) = (src_min, src_max)
                && let SignalSink::NodeIn { node: dst, .. } = edge.dst
            {
                let cand_min = s_min.saturating_add(edge_reg);
                let cand_max = s_max.saturating_add(edge_reg);
                let slot_min = &mut node_min[dst.index()];
                if slot_min.is_none_or(|cur| cand_min < cur) {
                    *slot_min = Some(cand_min);
                    changed = true;
                }
                let slot_max = &mut node_max[dst.index()];
                if slot_max.is_none_or(|cur| cand_max > cur) {
                    *slot_max = Some(cand_max);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    let mut out_min: Option<u16> = None;
    let mut out_max: Option<u16> = None;
    for edge in circuit.edges() {
        if let SignalSink::BoundaryOut(_) = edge.dst {
            let edge_reg = hop_cost(edge.hops);
            let (src_min, src_max) = match edge.src {
                SignalSource::BoundaryIn(_) => (Some(0u16), Some(0u16)),
                SignalSource::NodeOut { node, .. } => {
                    let is_delay = matches!(
                        circuit.nodes().get(node.index()),
                        Some(Primitive::Delay { .. })
                    );
                    let reg_add = u16::from(is_delay);
                    (
                        node_min[node.index()].map(|v| v.saturating_add(reg_add)),
                        node_max[node.index()].map(|v| v.saturating_add(reg_add)),
                    )
                }
            };
            if let (Some(s_min), Some(s_max)) = (src_min, src_max) {
                let c_min = s_min.saturating_add(edge_reg);
                let c_max = s_max.saturating_add(edge_reg);
                out_min = Some(out_min.map_or(c_min, |cur| cur.min(c_min)));
                out_max = Some(out_max.map_or(c_max, |cur| cur.max(c_max)));
            }
        }
    }
    (out_min, out_max)
}

/// Computes audited [`EquivalenceLatencySpec`] directly from two valid Level-0 circuits.
pub fn compute_latency_spec(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
) -> Result<EquivalenceLatencySpec, InvariantError> {
    let compiled_lhs = lhs_body.compile()?;
    let compiled_rhs = rhs_body.compile()?;
    let (lhs_min, lhs_max) = compute_io_register_latencies(lhs_body);
    let (rhs_min, rhs_max) = compute_io_register_latencies(rhs_body);
    Ok(EquivalenceLatencySpec {
        lhs_register_count: compiled_lhs.total_registers(),
        rhs_register_count: compiled_rhs.total_registers(),
        lhs_min_register_latency: lhs_min,
        lhs_max_register_latency: lhs_max,
        rhs_min_register_latency: rhs_min,
        rhs_max_register_latency: rhs_max,
    })
}

fn validate_bijection(perm: &[usize], expected_len: usize, label: &str) -> Result<(), String> {
    if perm.len() != expected_len {
        return Err(format!(
            "{label} length {} mismatches arity {expected_len}",
            perm.len()
        ));
    }
    let mut seen = vec![false; expected_len];
    for &mapped in perm {
        if mapped >= expected_len {
            return Err(format!(
                "{label} index {mapped} out of range 0..{expected_len}"
            ));
        }
        if seen[mapped] {
            return Err(format!("{label} is not injective: duplicate {mapped}"));
        }
        seen[mapped] = true;
    }
    Ok(())
}

fn checked_input_space(width: Width, num_inputs: usize) -> Option<usize> {
    let bits = usize::from(width.bits()).checked_mul(num_inputs)?;
    if bits >= usize::BITS as usize {
        return None;
    }
    1usize.checked_shl(bits as u32)
}

fn decode_inputs(mut code: usize, width: Width, num_inputs: usize, out: &mut [u64]) {
    let card = width.cardinality() as usize;
    for slot in out.iter_mut().take(num_inputs) {
        *slot = (code % card) as u64;
        code /= card;
    }
}

fn map_rhs_inputs_to_lhs(rhs_inputs: &[u64], in_perm_rhs_to_lhs: &[usize], lhs_inputs: &mut [u64]) {
    for (rhs_port, &lhs_port) in in_perm_rhs_to_lhs.iter().enumerate() {
        lhs_inputs[lhs_port] = rhs_inputs[rhs_port];
    }
}

fn outputs_match(
    lhs_out: &[u64],
    rhs_out: &[u64],
    out_perm_rhs_to_lhs: &[usize],
) -> (bool, Vec<u64>) {
    let mut expected_lhs_in_rhs_order = Vec::with_capacity(rhs_out.len());
    let mut all_eq = true;
    for (rhs_port, &lhs_port) in out_perm_rhs_to_lhs.iter().enumerate() {
        let lhs_val = lhs_out[lhs_port];
        expected_lhs_in_rhs_order.push(lhs_val);
        if lhs_val != rhs_out[rhs_port] {
            all_eq = false;
        }
    }
    (all_eq, expected_lhs_in_rhs_order)
}

fn check_registers_normalized(
    regs: &[u64],
    expected_len: usize,
    width: Width,
    label: &str,
) -> Result<(), String> {
    if regs.len() != expected_len {
        return Err(format!(
            "{label} register vector length {} != expected {expected_len}",
            regs.len()
        ));
    }
    for (idx, &v) in regs.iter().enumerate() {
        if v != width.normalize(v) {
            return Err(format!(
                "{label}[{idx}]={v} exceeds bit-width k={}",
                width.bits()
            ));
        }
    }
    Ok(())
}

/// Evaluates equivalence between two primitive subcircuits under explicit port bijections,
/// latency expectations, and explicit reset/live state relations without trusting any explorer.
///
/// When `require_live_states` is `true` and either circuit has registers (`total_registers() > 0`),
/// `state_relation.live_pairs` must be non-empty; each declared live pair is proven bisimilar
/// across all `2^(k*m)` inputs from tick 0 alongside the reset state pair.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn verify_subcircuit_equivalence(
    width: Width,
    wire_delay: WireDelayMode,
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
    latency: &EquivalenceLatencySpec,
    state_relation: &ExplicitStateRelation,
    require_live_states: bool,
    budget: ProofBudget,
) -> (ProofOutcome, usize, usize, usize) {
    if lhs_body.width() != width || rhs_body.width() != width {
        return (
            ProofOutcome::Incompatible {
                detail: format!(
                    "circuit width mismatch: cert={} lhs={} rhs={}",
                    width.bits(),
                    lhs_body.width().bits(),
                    rhs_body.width().bits()
                ),
            },
            0,
            0,
            0,
        );
    }
    if lhs_body.wire_delay() != wire_delay || rhs_body.wire_delay() != wire_delay {
        return (
            ProofOutcome::Incompatible {
                detail: "wire_delay mismatch against certificate".to_owned(),
            },
            0,
            0,
            0,
        );
    }
    if lhs_body.num_inputs() != rhs_body.num_inputs()
        || lhs_body.num_outputs() != rhs_body.num_outputs()
    {
        return (
            ProofOutcome::Incompatible {
                detail: format!(
                    "interface arity mismatch: lhs I{}O{} vs rhs I{}O{}",
                    lhs_body.num_inputs(),
                    lhs_body.num_outputs(),
                    rhs_body.num_inputs(),
                    rhs_body.num_outputs()
                ),
            },
            0,
            0,
            0,
        );
    }
    let m = usize::from(lhs_body.num_inputs());
    let p = usize::from(lhs_body.num_outputs());
    if p == 0 {
        return (
            ProofOutcome::Incompatible {
                detail: "subcircuit must have at least one output port".to_owned(),
            },
            0,
            0,
            0,
        );
    }
    if let Err(err) = validate_bijection(&interface.in_perm_rhs_to_lhs, m, "in_perm_rhs_to_lhs") {
        return (ProofOutcome::Incompatible { detail: err }, 0, 0, 0);
    }
    if let Err(err) = validate_bijection(&interface.out_perm_rhs_to_lhs, p, "out_perm_rhs_to_lhs") {
        return (ProofOutcome::Incompatible { detail: err }, 0, 0, 0);
    }

    let compiled_lhs = match lhs_body.compile() {
        Ok(c) => c,
        Err(err) => {
            return (
                ProofOutcome::Incompatible {
                    detail: format!("lhs_body compile invariant error: {err}"),
                },
                0,
                0,
                0,
            );
        }
    };
    let compiled_rhs = match rhs_body.compile() {
        Ok(c) => c,
        Err(err) => {
            return (
                ProofOutcome::Incompatible {
                    detail: format!("rhs_body compile invariant error: {err}"),
                },
                0,
                0,
                0,
            );
        }
    };

    let (actual_lhs_min, actual_lhs_max) = compute_io_register_latencies(lhs_body);
    let (actual_rhs_min, actual_rhs_max) = compute_io_register_latencies(rhs_body);
    let expected_latency = EquivalenceLatencySpec {
        lhs_register_count: compiled_lhs.total_registers(),
        rhs_register_count: compiled_rhs.total_registers(),
        lhs_min_register_latency: actual_lhs_min,
        lhs_max_register_latency: actual_lhs_max,
        rhs_min_register_latency: actual_rhs_min,
        rhs_max_register_latency: actual_rhs_max,
    };
    if *latency != expected_latency {
        return (
            ProofOutcome::Incompatible {
                detail: format!(
                    "tampered or stale latency metadata: cert={latency:?} vs actual={expected_latency:?}"
                ),
            },
            0,
            0,
            0,
        );
    }

    let lhs_reg_count = compiled_lhs.total_registers();
    let rhs_reg_count = compiled_rhs.total_registers();

    // Verify reset registers equal declared primitive initial values exactly.
    let true_lhs_reset: Vec<u64> = ScalarState::new(&compiled_lhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    let true_rhs_reset: Vec<u64> = ScalarState::new(&compiled_rhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    if state_relation.lhs_reset_regs != true_lhs_reset
        || state_relation.rhs_reset_regs != true_rhs_reset
    {
        return (
            ProofOutcome::Incompatible {
                detail:
                    "state_relation reset registers do not match compiled circuit initial values"
                        .to_owned(),
            },
            0,
            0,
            0,
        );
    }
    for (idx, lp) in state_relation.live_pairs.iter().enumerate() {
        if let Err(detail) = check_registers_normalized(
            &lp.lhs_live_regs,
            lhs_reg_count,
            width,
            &format!("live_pairs[{idx}].lhs_live_regs"),
        ) {
            return (ProofOutcome::Incompatible { detail }, 0, 0, 0);
        }
        if let Err(detail) = check_registers_normalized(
            &lp.rhs_live_regs,
            rhs_reg_count,
            width,
            &format!("live_pairs[{idx}].rhs_live_regs"),
        ) {
            return (ProofOutcome::Incompatible { detail }, 0, 0, 0);
        }
    }

    let Some(total_inputs) = checked_input_space(width, m) else {
        return (
            ProofOutcome::Unknown {
                reason: format!(
                    "input space 2^({} * {m}) overflows machine usize",
                    width.bits()
                ),
                transitions_checked: 0,
                product_states_visited: 0,
            },
            0,
            0,
            0,
        );
    };

    if lhs_reg_count == 0 && rhs_reg_count == 0 {
        if total_inputs > budget.max_input_valuations {
            return (
                ProofOutcome::Unknown {
                    reason: format!(
                        "combinational input space {total_inputs} exceeds max_input_valuations {}",
                        budget.max_input_valuations
                    ),
                    transitions_checked: 0,
                    product_states_visited: 0,
                },
                0,
                0,
                0,
            );
        }
        let mut lhs_state = ScalarState::new(&compiled_lhs);
        let mut rhs_state = ScalarState::new(&compiled_rhs);
        let mut rhs_inputs = vec![0u64; m];
        let mut lhs_inputs = vec![0u64; m];
        let mut lhs_out = vec![0u64; p];
        let mut rhs_out = vec![0u64; p];

        for code in 0..total_inputs {
            decode_inputs(code, width, m, &mut rhs_inputs);
            map_rhs_inputs_to_lhs(&rhs_inputs, &interface.in_perm_rhs_to_lhs, &mut lhs_inputs);
            if let Err(err) = lhs_state.step(&compiled_lhs, &lhs_inputs, &mut lhs_out) {
                return (
                    ProofOutcome::Incompatible {
                        detail: format!("lhs eval failed: {err}"),
                    },
                    code,
                    0,
                    code,
                );
            }
            if let Err(err) = rhs_state.step(&compiled_rhs, &rhs_inputs, &mut rhs_out) {
                return (
                    ProofOutcome::Incompatible {
                        detail: format!("rhs eval failed: {err}"),
                    },
                    code,
                    0,
                    code,
                );
            }
            let (ok, expected_lhs) =
                outputs_match(&lhs_out, &rhs_out, &interface.out_perm_rhs_to_lhs);
            if !ok {
                return (
                    ProofOutcome::Refuted {
                        phase: ProofPhase::Combinational,
                        tick: 0,
                        input_vec_rhs: rhs_inputs,
                        expected_lhs_in_rhs_order: expected_lhs,
                        actual_rhs: rhs_out,
                        detail: format!(
                            "combinational output mismatch at input valuation {code}/{total_inputs}"
                        ),
                    },
                    code + 1,
                    0,
                    code + 1,
                );
            }
        }
        return (
            ProofOutcome::ProvenCombinational {
                valuations_checked: total_inputs,
            },
            total_inputs,
            0,
            total_inputs,
        );
    }

    // Stateful / DELAY / TicksPerHop cones: require live pairs when certifying a promotion.
    if require_live_states && state_relation.live_pairs.is_empty() {
        return (
            ProofOutcome::Incompatible {
                detail: "stateful promotion proof requires explicit live state relation pairs"
                    .to_owned(),
            },
            0,
            0,
            0,
        );
    }
    if total_inputs > budget.max_sequential_input_valuations {
        return (
            ProofOutcome::Unknown {
                reason: format!(
                    "per-state input space {total_inputs} exceeds max_sequential_input_valuations {}",
                    budget.max_sequential_input_valuations
                ),
                transitions_checked: 0,
                product_states_visited: 0,
            },
            0,
            0,
            0,
        );
    }

    let mut total_transitions = 0usize;
    let mut max_or_sum_states = 0usize;

    let run_bisimulation = |phase: ProofPhase,
                            start_lhs: Vec<u64>,
                            start_rhs: Vec<u64>,
                            total_transitions: &mut usize|
     -> Result<usize, ProofOutcome> {
        let mut visited: BTreeSet<(Vec<u64>, Vec<u64>)> = BTreeSet::new();
        let mut queue: VecDeque<(Vec<u64>, Vec<u64>, usize)> = VecDeque::new();
        visited.insert((start_lhs.clone(), start_rhs.clone()));
        queue.push_back((start_lhs, start_rhs, 0));

        let mut lhs_state = ScalarState::new(&compiled_lhs);
        let mut rhs_state = ScalarState::new(&compiled_rhs);
        let mut rhs_inputs = vec![0u64; m];
        let mut lhs_inputs = vec![0u64; m];
        let mut lhs_out = vec![0u64; p];
        let mut rhs_out = vec![0u64; p];

        while let Some((cur_lhs, cur_rhs, tick)) = queue.pop_front() {
            for code in 0..total_inputs {
                if *total_transitions >= budget.max_transitions {
                    return Err(ProofOutcome::Unknown {
                        reason: format!(
                            "transition budget {} exhausted during {phase:?}",
                            budget.max_transitions
                        ),
                        transitions_checked: *total_transitions,
                        product_states_visited: visited.len(),
                    });
                }
                *total_transitions += 1;

                if let Err(err) = lhs_state
                    .set_registers(&compiled_lhs, &cur_lhs)
                    .and_then(|()| rhs_state.set_registers(&compiled_rhs, &cur_rhs))
                {
                    return Err(ProofOutcome::Incompatible {
                        detail: format!("register injection failure ({err})"),
                    });
                }

                decode_inputs(code, width, m, &mut rhs_inputs);
                map_rhs_inputs_to_lhs(&rhs_inputs, &interface.in_perm_rhs_to_lhs, &mut lhs_inputs);

                if let Err(err) = lhs_state
                    .step(&compiled_lhs, &lhs_inputs, &mut lhs_out)
                    .and_then(|()| rhs_state.step(&compiled_rhs, &rhs_inputs, &mut rhs_out))
                {
                    return Err(ProofOutcome::Incompatible {
                        detail: format!("stateful step error ({err})"),
                    });
                }

                let (ok, expected_lhs) =
                    outputs_match(&lhs_out, &rhs_out, &interface.out_perm_rhs_to_lhs);
                if !ok {
                    return Err(ProofOutcome::Refuted {
                        phase,
                        tick,
                        input_vec_rhs: rhs_inputs,
                        expected_lhs_in_rhs_order: expected_lhs,
                        actual_rhs: rhs_out,
                        detail: format!(
                            "bisimulation counterexample in {phase:?} at tick {tick}, state=({cur_lhs:?}, {cur_rhs:?})"
                        ),
                    });
                }

                let next_lhs: Vec<u64> = lhs_state
                    .registers()
                    .iter()
                    .map(|&v| width.normalize(v))
                    .collect();
                let next_rhs: Vec<u64> = rhs_state
                    .registers()
                    .iter()
                    .map(|&v| width.normalize(v))
                    .collect();
                if visited.insert((next_lhs.clone(), next_rhs.clone())) {
                    if visited.len() > budget.max_product_states {
                        return Err(ProofOutcome::Unknown {
                            reason: format!(
                                "product state cap {} exceeded during {phase:?}",
                                budget.max_product_states
                            ),
                            transitions_checked: *total_transitions,
                            product_states_visited: visited.len(),
                        });
                    }
                    queue.push_back((next_lhs, next_rhs, tick + 1));
                }
            }
        }
        Ok(visited.len())
    };

    let reset_states = match run_bisimulation(
        ProofPhase::ResetBisimulation,
        state_relation.lhs_reset_regs.clone(),
        state_relation.rhs_reset_regs.clone(),
        &mut total_transitions,
    ) {
        Ok(n) => n,
        Err(outcome) => {
            let visited_count = match &outcome {
                ProofOutcome::Unknown {
                    product_states_visited,
                    ..
                } => *product_states_visited,
                _ => 0,
            };
            return (outcome, total_transitions, visited_count, 0);
        }
    };
    max_or_sum_states += reset_states;

    let mut live_states = Vec::with_capacity(state_relation.live_pairs.len());
    for lp in &state_relation.live_pairs {
        match run_bisimulation(
            ProofPhase::LiveStateBisimulation,
            lp.lhs_live_regs.clone(),
            lp.rhs_live_regs.clone(),
            &mut total_transitions,
        ) {
            Ok(n) => {
                max_or_sum_states += n;
                live_states.push(n);
            }
            Err(outcome) => {
                let extra = match &outcome {
                    ProofOutcome::Unknown {
                        product_states_visited,
                        ..
                    } => *product_states_visited,
                    _ => 0,
                };
                return (outcome, total_transitions, max_or_sum_states + extra, 0);
            }
        }
    }

    (
        ProofOutcome::ProvenSequential {
            reset_states_visited: reset_states,
            live_states_visited: live_states,
            total_transitions,
        },
        total_transitions,
        max_or_sum_states,
        0,
    )
}

/// Independently verifies a serialized [`EquivalenceProofCertificate`].
///
/// Never trusts `cert.outcome`, `cert.checker_steps`, or any external e-graph claims: recomputes
/// the full combinational, reset+live product-state bisimulation, or `O(|V|+|E|)` structural
/// isomorphism proof from scratch and requires BOTH recorded reset and live state coverage when
/// stateful (`total_registers > 0`).
#[must_use]
pub fn check_equivalence_certificate(
    cert: &EquivalenceProofCertificate,
    budget: ProofBudget,
) -> (ProofOutcome, usize, usize, usize) {
    let require_live = cert.lhs_body.delay_count() > 0
        || cert.rhs_body.delay_count() > 0
        || has_tph_edges(&cert.lhs_body)
        || has_tph_edges(&cert.rhs_body);
    if let ProofOutcome::ProvenIsomorphic { .. } = cert.outcome {
        let Some(ref pi_v) = cert.node_perm_rhs_to_lhs else {
            return (
                ProofOutcome::Incompatible {
                    detail: "ProvenIsomorphic certificate missing node_perm_rhs_to_lhs witness"
                        .to_owned(),
                },
                0,
                0,
                0,
            );
        };
        return match verify_structural_isomorphism_internal(
            cert.width,
            cert.wire_delay,
            &cert.lhs_body,
            &cert.rhs_body,
            &cert.interface,
            &cert.latency,
            &cert.state_relation,
            require_live,
            pi_v,
        ) {
            Ok(bijections) => {
                let reg_count = bijections.reg_perm_rhs_to_lhs.len();
                let work = isomorphism_work_units(&cert.lhs_body, &cert.rhs_body, reg_count);
                if work > budget.max_transitions {
                    return (
                        ProofOutcome::Unknown {
                            reason: format!(
                                "isomorphism verification work {work} exceeds transition budget {}",
                                budget.max_transitions
                            ),
                            transitions_checked: 0,
                            product_states_visited: 0,
                        },
                        0,
                        0,
                        0,
                    );
                }
                let expected = ProofOutcome::ProvenIsomorphic {
                    nodes_verified: cert.lhs_body.node_count() + cert.rhs_body.node_count(),
                    edges_verified: cert.lhs_body.edges().len() + cert.rhs_body.edges().len(),
                    registers_verified: reg_count,
                    live_pairs_verified: cert.state_relation.live_pairs.len(),
                };
                if cert.outcome != expected {
                    return (
                        ProofOutcome::Incompatible {
                            detail: format!(
                                "ProvenIsomorphic outcome field disagrees with recomputed witness: cert={:?} vs actual={expected:?}",
                                cert.outcome
                            ),
                        },
                        0,
                        0,
                        0,
                    );
                }
                (expected, work, 0, 0)
            }
            Err(outcome) => (outcome, 0, 0, 0),
        };
    }

    let (outcome, steps, states, val_checked) = verify_subcircuit_equivalence(
        cert.width,
        cert.wire_delay,
        &cert.lhs_body,
        &cert.rhs_body,
        &cert.interface,
        &cert.latency,
        &cert.state_relation,
        require_live,
        budget,
    );
    let outcome = match outcome {
        ProofOutcome::ProvenCombinational { .. } | ProofOutcome::ProvenSequential { .. } => {
            // Reject tampered certificates claiming a mismatched previously sealed outcome kind.
            match (&cert.outcome, &outcome) {
                (
                    ProofOutcome::ProvenCombinational { .. },
                    ProofOutcome::ProvenCombinational { .. },
                )
                | (ProofOutcome::ProvenSequential { .. }, ProofOutcome::ProvenSequential { .. }) => {
                    outcome
                }
                _ => ProofOutcome::Incompatible {
                    detail: "certificate outcome field disagrees with freshly recomputed proof"
                        .to_owned(),
                },
            }
        }
        other => other,
    };
    (outcome, steps, states, val_checked)
}

fn has_tph_edges(circuit: &Circuit) -> bool {
    circuit.wire_delay() == WireDelayMode::TicksPerHop && circuit.edges().iter().any(|e| e.hops > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IsomorphismBijections {
    node_perm_rhs_to_lhs: Vec<usize>,
    reg_perm_rhs_to_lhs: Vec<usize>,
}

fn sink_slot(dst: SignalSink, num_outputs: usize) -> usize {
    match dst {
        SignalSink::BoundaryOut(o) => usize::from(o),
        SignalSink::NodeIn { node, port } => num_outputs + 2 * node.index() + usize::from(port),
    }
}

fn isomorphism_work_units(lhs_body: &Circuit, rhs_body: &Circuit, reg_count: usize) -> usize {
    lhs_body
        .node_count()
        .saturating_add(rhs_body.node_count())
        .saturating_add(lhs_body.edges().len())
        .saturating_add(rhs_body.edges().len())
        .saturating_add(reg_count)
        .max(1)
}

#[allow(clippy::too_many_arguments)]
fn verify_structural_isomorphism_internal(
    width: Width,
    wire_delay: WireDelayMode,
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
    latency: &EquivalenceLatencySpec,
    state_relation: &ExplicitStateRelation,
    require_live_states: bool,
    node_perm_rhs_to_lhs: &[usize],
) -> Result<IsomorphismBijections, ProofOutcome> {
    let incompat = |detail: String| ProofOutcome::Incompatible { detail };
    if lhs_body.width() != width || rhs_body.width() != width {
        return Err(incompat(format!(
            "circuit width mismatch: cert={} lhs={} rhs={}",
            width.bits(),
            lhs_body.width().bits(),
            rhs_body.width().bits()
        )));
    }
    if lhs_body.wire_delay() != wire_delay || rhs_body.wire_delay() != wire_delay {
        return Err(incompat(
            "wire_delay mismatch against certificate".to_owned(),
        ));
    }
    if lhs_body.num_inputs() != rhs_body.num_inputs()
        || lhs_body.num_outputs() != rhs_body.num_outputs()
    {
        return Err(incompat(format!(
            "interface arity mismatch: lhs I{}O{} vs rhs I{}O{}",
            lhs_body.num_inputs(),
            lhs_body.num_outputs(),
            rhs_body.num_inputs(),
            rhs_body.num_outputs()
        )));
    }
    let m = usize::from(lhs_body.num_inputs());
    let p = usize::from(lhs_body.num_outputs());
    if p == 0 {
        return Err(incompat(
            "subcircuit must have at least one output port".to_owned(),
        ));
    }
    validate_bijection(&interface.in_perm_rhs_to_lhs, m, "in_perm_rhs_to_lhs").map_err(incompat)?;
    validate_bijection(&interface.out_perm_rhs_to_lhs, p, "out_perm_rhs_to_lhs")
        .map_err(incompat)?;

    let compiled_lhs = lhs_body
        .compile()
        .map_err(|err| incompat(format!("lhs_body compile invariant error: {err}")))?;
    let compiled_rhs = rhs_body
        .compile()
        .map_err(|err| incompat(format!("rhs_body compile invariant error: {err}")))?;

    let (actual_lhs_min, actual_lhs_max) = compute_io_register_latencies(lhs_body);
    let (actual_rhs_min, actual_rhs_max) = compute_io_register_latencies(rhs_body);
    let expected_latency = EquivalenceLatencySpec {
        lhs_register_count: compiled_lhs.total_registers(),
        rhs_register_count: compiled_rhs.total_registers(),
        lhs_min_register_latency: actual_lhs_min,
        lhs_max_register_latency: actual_lhs_max,
        rhs_min_register_latency: actual_rhs_min,
        rhs_max_register_latency: actual_rhs_max,
    };
    if *latency != expected_latency {
        return Err(incompat(format!(
            "tampered or stale latency metadata: cert={latency:?} vs actual={expected_latency:?}"
        )));
    }
    if expected_latency.lhs_register_count != expected_latency.rhs_register_count
        || expected_latency.lhs_min_register_latency != expected_latency.rhs_min_register_latency
        || expected_latency.lhs_max_register_latency != expected_latency.rhs_max_register_latency
    {
        return Err(incompat(
            "isomorphic subcircuits must have identical register counts and I/O register latencies"
                .to_owned(),
        ));
    }

    if lhs_body.node_count() != rhs_body.node_count() {
        return Err(incompat(format!(
            "isomorphic vertex count mismatch: lhs={} vs rhs={}",
            lhs_body.node_count(),
            rhs_body.node_count()
        )));
    }
    if lhs_body.edges().len() != rhs_body.edges().len() {
        return Err(incompat(format!(
            "isomorphic edge count mismatch: lhs={} vs rhs={}",
            lhs_body.edges().len(),
            rhs_body.edges().len()
        )));
    }
    let n = rhs_body.node_count();
    validate_bijection(node_perm_rhs_to_lhs, n, "node_perm_rhs_to_lhs").map_err(incompat)?;
    for (r_idx, &l_idx) in node_perm_rhs_to_lhs.iter().enumerate() {
        let l_prim = lhs_body.nodes()[l_idx];
        let r_prim = rhs_body.nodes()[r_idx];
        if l_prim != r_prim || l_prim != l_prim.normalized(width) {
            return Err(incompat(format!(
                "primitive mismatch at rhs node {r_idx} -> lhs node {l_idx}: {r_prim:?} vs {l_prim:?}"
            )));
        }
    }

    let total_sink_slots = p + 2 * n;
    let mut lhs_by_sink: Vec<Option<(SignalSource, u16)>> = vec![None; total_sink_slots];
    for edge in lhs_body.edges() {
        let slot = sink_slot(edge.dst, p);
        let Some(entry) = lhs_by_sink.get_mut(slot) else {
            return Err(incompat("lhs edge sink slot out of bounds".to_owned()));
        };
        if entry.is_some() {
            return Err(incompat(format!("duplicate lhs edge sink {:?}", edge.dst)));
        }
        *entry = Some((edge.src, edge.hops));
    }
    let mut matched_slots = vec![false; total_sink_slots];
    for edge in rhs_body.edges() {
        let mapped_src = match edge.src {
            SignalSource::BoundaryIn(b) => {
                let l_in = *interface
                    .in_perm_rhs_to_lhs
                    .get(usize::from(b))
                    .ok_or_else(|| incompat(format!("rhs BoundaryIn({b}) out of range")))?;
                SignalSource::BoundaryIn(
                    u16::try_from(l_in)
                        .map_err(|_| incompat("mapped BoundaryIn overflow".to_owned()))?,
                )
            }
            SignalSource::NodeOut { node, port } => {
                let l_node = *node_perm_rhs_to_lhs
                    .get(node.index())
                    .ok_or_else(|| incompat(format!("rhs node {:?} out of range", node)))?;
                SignalSource::NodeOut {
                    node: NodeId(
                        u32::try_from(l_node)
                            .map_err(|_| incompat("mapped NodeId overflow".to_owned()))?,
                    ),
                    port,
                }
            }
        };
        let mapped_dst = match edge.dst {
            SignalSink::BoundaryOut(o) => {
                let l_out = *interface
                    .out_perm_rhs_to_lhs
                    .get(usize::from(o))
                    .ok_or_else(|| incompat(format!("rhs BoundaryOut({o}) out of range")))?;
                SignalSink::BoundaryOut(
                    u16::try_from(l_out)
                        .map_err(|_| incompat("mapped BoundaryOut overflow".to_owned()))?,
                )
            }
            SignalSink::NodeIn { node, port } => {
                let l_node = *node_perm_rhs_to_lhs
                    .get(node.index())
                    .ok_or_else(|| incompat(format!("rhs node {:?} out of range", node)))?;
                SignalSink::NodeIn {
                    node: NodeId(
                        u32::try_from(l_node)
                            .map_err(|_| incompat("mapped NodeId overflow".to_owned()))?,
                    ),
                    port,
                }
            }
        };
        let slot = sink_slot(mapped_dst, p);
        let Some((l_src, l_hops)) = lhs_by_sink.get(slot).copied().flatten() else {
            return Err(incompat(format!(
                "missing lhs edge for mapped sink {mapped_dst:?}"
            )));
        };
        if matched_slots[slot] {
            return Err(incompat(format!(
                "duplicate mapped sink {mapped_dst:?} in rhs edges"
            )));
        }
        matched_slots[slot] = true;
        if l_src != mapped_src || l_hops != edge.hops {
            return Err(incompat(format!(
                "edge mismatch at mapped sink {mapped_dst:?}: rhs->lhs ({mapped_src:?}, hops={}) vs lhs ({l_src:?}, hops={l_hops})",
                edge.hops
            )));
        }
    }

    let reg_count = compiled_rhs.total_registers();
    let lhs_layout = compiled_register_layout(lhs_body);
    let rhs_layout = compiled_register_layout(rhs_body);
    if lhs_layout.len() != reg_count || rhs_layout.len() != reg_count {
        return Err(incompat(
            "compiled_register_layout length mismatch against total_registers".to_owned(),
        ));
    }
    let mut lhs_delay_reg: Vec<Option<usize>> = vec![None; n];
    let mut lhs_edge_reg_base: Vec<Option<usize>> = vec![None; total_sink_slots];
    for (l_reg_idx, origin) in lhs_layout.iter().enumerate() {
        match *origin {
            RegisterOrigin::ExplicitDelay { node } => {
                lhs_delay_reg[node.index()] = Some(l_reg_idx);
            }
            RegisterOrigin::EdgeHopStage { dst, stage, .. } => {
                let slot = sink_slot(dst, p);
                if stage == 0 {
                    lhs_edge_reg_base[slot] = Some(l_reg_idx);
                } else if lhs_edge_reg_base[slot]
                    .is_none_or(|base| base + usize::from(stage) != l_reg_idx)
                {
                    return Err(incompat(
                        "non-contiguous TicksPerHop register layout in lhs_body".to_owned(),
                    ));
                }
            }
        }
    }

    let mut reg_perm_rhs_to_lhs = Vec::with_capacity(reg_count);
    for origin in rhs_layout {
        match origin {
            RegisterOrigin::ExplicitDelay { node } => {
                let l_node = node_perm_rhs_to_lhs[node.index()];
                let l_reg = lhs_delay_reg[l_node].ok_or_else(|| {
                    incompat(format!("missing Delay register at lhs node {l_node}"))
                })?;
                reg_perm_rhs_to_lhs.push(l_reg);
            }
            RegisterOrigin::EdgeHopStage { dst, stage, .. } => {
                let mapped_dst = match dst {
                    SignalSink::BoundaryOut(o) => SignalSink::BoundaryOut(
                        u16::try_from(interface.out_perm_rhs_to_lhs[usize::from(o)])
                            .map_err(|_| incompat("mapped BoundaryOut overflow".to_owned()))?,
                    ),
                    SignalSink::NodeIn { node, port } => SignalSink::NodeIn {
                        node: NodeId(
                            u32::try_from(node_perm_rhs_to_lhs[node.index()])
                                .map_err(|_| incompat("mapped NodeId overflow".to_owned()))?,
                        ),
                        port,
                    },
                };
                let slot = sink_slot(mapped_dst, p);
                let base = lhs_edge_reg_base[slot].ok_or_else(|| {
                    incompat(format!(
                        "missing TicksPerHop edge register base at {mapped_dst:?}"
                    ))
                })?;
                reg_perm_rhs_to_lhs.push(base + usize::from(stage));
            }
        }
    }
    validate_bijection(&reg_perm_rhs_to_lhs, reg_count, "reg_perm_rhs_to_lhs").map_err(incompat)?;

    let true_lhs_reset: Vec<u64> = ScalarState::new(&compiled_lhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    let true_rhs_reset: Vec<u64> = ScalarState::new(&compiled_rhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    if state_relation.lhs_reset_regs != true_lhs_reset
        || state_relation.rhs_reset_regs != true_rhs_reset
    {
        return Err(incompat(
            "state_relation reset registers do not match compiled circuit initial values"
                .to_owned(),
        ));
    }
    for (r_idx, &l_idx) in reg_perm_rhs_to_lhs.iter().enumerate() {
        if state_relation.lhs_reset_regs[l_idx] != state_relation.rhs_reset_regs[r_idx] {
            return Err(incompat(format!(
                "reset register mismatch under pi_R: lhs[{l_idx}]={} != rhs[{r_idx}]={}",
                state_relation.lhs_reset_regs[l_idx], state_relation.rhs_reset_regs[r_idx]
            )));
        }
    }

    if require_live_states && reg_count > 0 && state_relation.live_pairs.is_empty() {
        return Err(incompat(
            "stateful ProvenIsomorphic proof requires explicit live state relation pairs"
                .to_owned(),
        ));
    }
    for (idx, lp) in state_relation.live_pairs.iter().enumerate() {
        check_registers_normalized(
            &lp.lhs_live_regs,
            reg_count,
            width,
            &format!("live_pairs[{idx}].lhs_live_regs"),
        )
        .map_err(incompat)?;
        check_registers_normalized(
            &lp.rhs_live_regs,
            reg_count,
            width,
            &format!("live_pairs[{idx}].rhs_live_regs"),
        )
        .map_err(incompat)?;
        for (r_idx, &l_idx) in reg_perm_rhs_to_lhs.iter().enumerate() {
            if lp.lhs_live_regs[l_idx] != lp.rhs_live_regs[r_idx] {
                return Err(incompat(format!(
                    "live_pairs[{idx}] mismatch under pi_R: lhs_live_regs[{l_idx}]={} != rhs_live_regs[{r_idx}]={}",
                    lp.lhs_live_regs[l_idx], lp.rhs_live_regs[r_idx]
                )));
            }
        }
    }

    Ok(IsomorphismBijections {
        node_perm_rhs_to_lhs: node_perm_rhs_to_lhs.to_vec(),
        reg_perm_rhs_to_lhs,
    })
}

/// Deterministically constructs an exact `O(|V| + |E|)` graph-isomorphism witness
/// `(node_perm_rhs_to_lhs, reg_perm_rhs_to_lhs)` between `lhs_body` and `rhs_body`
/// under `interface`, returning `None` if the two circuits are not strictly structurally
/// isomorphic (so non-isomorphic rewrites fall back cleanly to full BFS).
#[must_use]
fn find_structural_isomorphism_witness(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
) -> Option<(Vec<usize>, Vec<usize>)> {
    let width = lhs_body.width();
    let wire_delay = lhs_body.wire_delay();
    if rhs_body.width() != width
        || rhs_body.wire_delay() != wire_delay
        || lhs_body.num_inputs() != rhs_body.num_inputs()
        || lhs_body.num_outputs() != rhs_body.num_outputs()
        || lhs_body.node_count() != rhs_body.node_count()
        || lhs_body.edges().len() != rhs_body.edges().len()
    {
        return None;
    }
    let m = usize::from(lhs_body.num_inputs());
    let p = usize::from(lhs_body.num_outputs());
    let n = lhs_body.node_count();
    if p == 0
        || validate_bijection(&interface.in_perm_rhs_to_lhs, m, "in_perm").is_err()
        || validate_bijection(&interface.out_perm_rhs_to_lhs, p, "out_perm").is_err()
    {
        return None;
    }

    let compiled_lhs = lhs_body.compile().ok()?;
    let compiled_rhs = rhs_body.compile().ok()?;
    let latency = EquivalenceLatencySpec {
        lhs_register_count: compiled_lhs.total_registers(),
        rhs_register_count: compiled_rhs.total_registers(),
        lhs_min_register_latency: compute_io_register_latencies(lhs_body).0,
        lhs_max_register_latency: compute_io_register_latencies(lhs_body).1,
        rhs_min_register_latency: compute_io_register_latencies(rhs_body).0,
        rhs_max_register_latency: compute_io_register_latencies(rhs_body).1,
    };

    type IncomingEdgeTables = (
        Vec<Option<(SignalSource, u16)>>,
        Vec<[Option<(SignalSource, u16)>; 2]>,
    );
    let build_incoming = |circuit: &Circuit| -> Option<IncomingEdgeTables> {
        let mut out_in = vec![None; p];
        let mut node_in = vec![[None; 2]; n];
        for e in circuit.edges() {
            match e.dst {
                SignalSink::BoundaryOut(o) => {
                    let slot = out_in.get_mut(usize::from(o))?;
                    if slot.is_some() {
                        return None;
                    }
                    *slot = Some((e.src, e.hops));
                }
                SignalSink::NodeIn { node, port } => {
                    let row = node_in.get_mut(node.index())?;
                    let slot = row.get_mut(usize::from(port))?;
                    if slot.is_some() {
                        return None;
                    }
                    *slot = Some((e.src, e.hops));
                }
            }
        }
        Some((out_in, node_in))
    };

    let (lhs_out_in, lhs_node_in) = build_incoming(lhs_body)?;
    let (rhs_out_in, rhs_node_in) = build_incoming(rhs_body)?;

    let mut rhs_to_lhs: Vec<Option<usize>> = vec![None; n];
    let mut lhs_used = vec![false; n];
    let mut queue = VecDeque::new();

    let match_edge = |r_edge: Option<(SignalSource, u16)>,
                      l_edge: Option<(SignalSource, u16)>,
                      rhs_to_lhs: &mut [Option<usize>],
                      lhs_used: &mut [bool],
                      queue: &mut VecDeque<usize>|
     -> bool {
        match (r_edge, l_edge) {
            (None, None) => true,
            (Some((r_src, r_hops)), Some((l_src, l_hops))) => {
                if r_hops != l_hops {
                    return false;
                }
                match (r_src, l_src) {
                    (SignalSource::BoundaryIn(rb), SignalSource::BoundaryIn(lb)) => {
                        interface.in_perm_rhs_to_lhs.get(usize::from(rb)) == Some(&usize::from(lb))
                    }
                    (
                        SignalSource::NodeOut { node: rn, port: rp },
                        SignalSource::NodeOut { node: ln, port: lp },
                    ) => {
                        if rp != lp || rn.index() >= n || ln.index() >= n {
                            return false;
                        }
                        if let Some(prev) = rhs_to_lhs[rn.index()] {
                            return prev == ln.index();
                        }
                        if lhs_used[ln.index()] {
                            return false;
                        }
                        let r_prim = rhs_body.nodes()[rn.index()];
                        let l_prim = lhs_body.nodes()[ln.index()];
                        if l_prim != r_prim || l_prim != l_prim.normalized(width) {
                            return false;
                        }
                        rhs_to_lhs[rn.index()] = Some(ln.index());
                        lhs_used[ln.index()] = true;
                        queue.push_back(rn.index());
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    };

    for (r_out, &l_out) in interface.out_perm_rhs_to_lhs.iter().enumerate() {
        if !match_edge(
            rhs_out_in[r_out],
            lhs_out_in[l_out],
            &mut rhs_to_lhs,
            &mut lhs_used,
            &mut queue,
        ) {
            return None;
        }
    }

    while let Some(r_idx) = queue.pop_front() {
        let l_idx = rhs_to_lhs[r_idx]?;
        let arity = rhs_body.nodes()[r_idx].input_arity();
        for port in 0..arity {
            let p_idx = usize::from(port);
            if !match_edge(
                rhs_node_in[r_idx][p_idx],
                lhs_node_in[l_idx][p_idx],
                &mut rhs_to_lhs,
                &mut lhs_used,
                &mut queue,
            ) {
                return None;
            }
        }
    }

    // Match any remaining isolated/dead nodes deterministically by canonical index order.
    let mut unvisited_lhs = lhs_used
        .iter()
        .enumerate()
        .filter_map(|(idx, &used)| (!used).then_some(idx));
    for slot in &mut rhs_to_lhs {
        if slot.is_none() {
            *slot = Some(unvisited_lhs.next()?);
        }
    }
    let node_perm: Vec<usize> = rhs_to_lhs.into_iter().collect::<Option<Vec<usize>>>()?;
    let lhs_reset: Vec<u64> = ScalarState::new(&compiled_lhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    let rhs_reset: Vec<u64> = ScalarState::new(&compiled_rhs)
        .registers()
        .iter()
        .map(|&v| width.normalize(v))
        .collect();
    let state_rel = ExplicitStateRelation {
        lhs_reset_regs: lhs_reset,
        rhs_reset_regs: rhs_reset,
        live_pairs: Vec::new(),
    };
    let bijections = verify_structural_isomorphism_internal(
        width, wire_delay, lhs_body, rhs_body, interface, &latency, &state_rel, false, &node_perm,
    )
    .ok()?;
    Some((
        bijections.node_perm_rhs_to_lhs,
        bijections.reg_perm_rhs_to_lhs,
    ))
}

/// Seals a fresh [`EquivalenceProofCertificate`] by invoking the independent proof checker.
#[allow(clippy::too_many_arguments)]
pub fn certify_and_seal_equivalence(
    width: Width,
    wire_delay: WireDelayMode,
    lhs_body: Circuit,
    rhs_body: Circuit,
    interface: PortBijectionSpec,
    state_relation: ExplicitStateRelation,
    require_live_states: bool,
    budget: ProofBudget,
) -> Result<EquivalenceProofCertificate, InvariantError> {
    certify_and_seal_equivalence_with_isomorphism(
        width,
        wire_delay,
        lhs_body,
        rhs_body,
        interface,
        state_relation,
        require_live_states,
        budget,
        false,
        None,
    )
}

/// Seals a fresh [`EquivalenceProofCertificate`], optionally using the `O(|V|+|E|)`
/// [`ProofOutcome::ProvenIsomorphic`] fast path (`allow_structural_isomorphism == true`;
/// `DR #61` strictly behind `palette_transfer_enabled`) before falling back to product-state BFS.
#[allow(clippy::too_many_arguments)]
pub fn certify_and_seal_equivalence_with_isomorphism(
    width: Width,
    wire_delay: WireDelayMode,
    lhs_body: Circuit,
    rhs_body: Circuit,
    interface: PortBijectionSpec,
    state_relation: ExplicitStateRelation,
    require_live_states: bool,
    budget: ProofBudget,
    allow_structural_isomorphism: bool,
    max_isomorphism_work: Option<usize>,
) -> Result<EquivalenceProofCertificate, InvariantError> {
    let latency = compute_latency_spec(&lhs_body, &rhs_body)?;
    if allow_structural_isomorphism
        && let Some((pi_v, pi_r)) =
            find_structural_isomorphism_witness(&lhs_body, &rhs_body, &interface)
    {
        let reg_count = pi_r.len();
        let work = isomorphism_work_units(&lhs_body, &rhs_body, reg_count);
        let iso_cap = max_isomorphism_work.unwrap_or(budget.max_transitions);
        if work > iso_cap {
            return Ok(EquivalenceProofCertificate {
                width,
                wire_delay,
                lhs_body,
                rhs_body,
                interface,
                latency,
                state_relation,
                outcome: ProofOutcome::Unknown {
                    reason: format!(
                        "isomorphism verification work {work} exceeds budget {iso_cap}"
                    ),
                    transitions_checked: 0,
                    product_states_visited: 0,
                },
                checker_steps: 0,
                product_states_visited: 0,
                combinational_valuations_checked: 0,
                node_perm_rhs_to_lhs: None,
            });
        }
        match verify_structural_isomorphism_internal(
            width,
            wire_delay,
            &lhs_body,
            &rhs_body,
            &interface,
            &latency,
            &state_relation,
            require_live_states,
            &pi_v,
        ) {
            Ok(_) => {
                let outcome = ProofOutcome::ProvenIsomorphic {
                    nodes_verified: lhs_body.node_count() + rhs_body.node_count(),
                    edges_verified: lhs_body.edges().len() + rhs_body.edges().len(),
                    registers_verified: reg_count,
                    live_pairs_verified: state_relation.live_pairs.len(),
                };
                return Ok(EquivalenceProofCertificate {
                    width,
                    wire_delay,
                    lhs_body,
                    rhs_body,
                    interface,
                    latency,
                    state_relation,
                    outcome,
                    checker_steps: work,
                    product_states_visited: 0,
                    combinational_valuations_checked: 0,
                    node_perm_rhs_to_lhs: Some(pi_v),
                });
            }
            Err(outcome) => {
                return Ok(EquivalenceProofCertificate {
                    width,
                    wire_delay,
                    lhs_body,
                    rhs_body,
                    interface,
                    latency,
                    state_relation,
                    outcome,
                    checker_steps: 0,
                    product_states_visited: 0,
                    combinational_valuations_checked: 0,
                    node_perm_rhs_to_lhs: None,
                });
            }
        }
    }

    let (outcome, checker_steps, product_states_visited, combinational_valuations_checked) =
        verify_subcircuit_equivalence(
            width,
            wire_delay,
            &lhs_body,
            &rhs_body,
            &interface,
            &latency,
            &state_relation,
            require_live_states,
            budget,
        );
    Ok(EquivalenceProofCertificate {
        width,
        wire_delay,
        lhs_body,
        rhs_body,
        interface,
        latency,
        state_relation,
        outcome,
        checker_steps,
        product_states_visited,
        combinational_valuations_checked,
        node_perm_rhs_to_lhs: None,
    })
}

/// Compiled edge shift-register layout helper for extracting/injecting body registers from a host circuit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyHostRegisterMap {
    /// For each register index `0..total_regs(body)`, the corresponding register index in `host`.
    pub body_reg_to_host_reg: Vec<usize>,
}

/// Computes `explicit_delay_reg_idx` + `TicksPerHop` edge shift-register indices matching
/// `Circuit::compile()` in `src/substrate/invariants.rs` so host registers map 1:1 into subcircuits.
#[must_use]
pub fn compiled_register_layout(circuit: &Circuit) -> Vec<RegisterOrigin> {
    let mut origins = Vec::new();
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        if matches!(prim, Primitive::Delay { .. }) {
            origins.push(RegisterOrigin::ExplicitDelay {
                node: NodeId(idx as u32),
            });
        }
    }
    if circuit.wire_delay() == WireDelayMode::TicksPerHop {
        for (edge_idx, edge) in circuit.edges().iter().enumerate() {
            for stage in 0..edge.hops {
                origins.push(RegisterOrigin::EdgeHopStage {
                    edge_idx,
                    src: edge.src,
                    dst: edge.dst,
                    stage,
                });
            }
        }
    }
    origins
}

/// Provenance of one compiled register slot inside `ScalarState::registers()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RegisterOrigin {
    /// Register owned by an explicit `Primitive::Delay`.
    ExplicitDelay { node: NodeId },
    /// Pipeline shift stage owned by a `TicksPerHop` edge `src -> dst`.
    EdgeHopStage {
        edge_idx: usize,
        src: SignalSource,
        dst: SignalSink,
        stage: u16,
    },
}

/// Maps `subcircuit` registers directly onto `host` registers using explicit node bijection `sub_to_host_nodes`.
///
/// Returns `None` if any `subcircuit` register has no unambiguous corresponding register in `host`.
pub fn map_subcircuit_registers_to_host(
    subcircuit: &Circuit,
    host: &Circuit,
    sub_to_host_nodes: &[NodeId],
) -> Result<BodyHostRegisterMap, String> {
    let sub_layout = compiled_register_layout(subcircuit);
    let host_layout = compiled_register_layout(host);
    if sub_to_host_nodes.len() != subcircuit.node_count() {
        return Err("sub_to_host_nodes length mismatch".to_owned());
    }
    let mut host_delay_reg: BTreeMap<NodeId, usize> = BTreeMap::new();
    let mut host_edge_reg: BTreeMap<(SignalSource, SignalSink, u16), usize> = BTreeMap::new();
    for (h_reg_idx, origin) in host_layout.into_iter().enumerate() {
        match origin {
            RegisterOrigin::ExplicitDelay { node } => {
                host_delay_reg.insert(node, h_reg_idx);
            }
            RegisterOrigin::EdgeHopStage {
                src, dst, stage, ..
            } => {
                host_edge_reg.insert((src, dst, stage), h_reg_idx);
            }
        }
    }

    let map_signal_src = |src: SignalSource| -> Option<SignalSource> {
        match src {
            SignalSource::NodeOut { node, port } => Some(SignalSource::NodeOut {
                node: *sub_to_host_nodes.get(node.index())?,
                port,
            }),
            SignalSource::BoundaryIn(_) => None,
        }
    };
    let map_signal_sink = |dst: SignalSink| -> Option<SignalSink> {
        match dst {
            SignalSink::NodeIn { node, port } => Some(SignalSink::NodeIn {
                node: *sub_to_host_nodes.get(node.index())?,
                port,
            }),
            SignalSink::BoundaryOut(_) => None,
        }
    };

    let mut body_reg_to_host_reg = Vec::with_capacity(sub_layout.len());
    for origin in sub_layout {
        match origin {
            RegisterOrigin::ExplicitDelay { node } => {
                let h_node = *sub_to_host_nodes
                    .get(node.index())
                    .ok_or_else(|| "missing host node".to_owned())?;
                let h_reg = *host_delay_reg
                    .get(&h_node)
                    .ok_or_else(|| format!("host node {:?} is not a Delay register", h_node))?;
                body_reg_to_host_reg.push(h_reg);
            }
            RegisterOrigin::EdgeHopStage {
                src, dst, stage, ..
            } => {
                let h_src = map_signal_src(src).ok_or_else(|| {
                    "boundary source cannot own internal TicksPerHop register".to_owned()
                })?;
                let h_dst = map_signal_sink(dst).ok_or_else(|| {
                    "boundary sink cannot own internal TicksPerHop register".to_owned()
                })?;
                let h_reg = *host_edge_reg.get(&(h_src, h_dst, stage)).ok_or_else(|| {
                    format!(
                        "missing host TicksPerHop register for edge {h_src:?} -> {h_dst:?} stage {stage}"
                    )
                })?;
                body_reg_to_host_reg.push(h_reg);
            }
        }
    }
    Ok(BodyHostRegisterMap {
        body_reg_to_host_reg,
    })
}

/// Extracts `subcircuit`'s exact initial reset registers cleanly normalized modulo `width`.
pub fn extract_reset_registers(circuit: &Circuit) -> Result<Vec<u64>, InvariantError> {
    let compiled = circuit.compile()?;
    Ok(ScalarState::new(&compiled)
        .registers()
        .iter()
        .map(|&v| circuit.width().normalize(v))
        .collect())
}

/// Finds a valid candidate `lhs_live_regs` assignment for `lhs_body` that is bisimilar to
/// `(rhs_body, rhs_live_regs)` across reachable states of `lhs_body` from reset (bounded BFS).
///
/// Note: Any candidate returned here MUST STILL pass [`check_equivalence_certificate`] inside the
/// independent proof checker; the checker never trusts this search!
#[must_use]
pub fn search_compatible_live_state_for_lhs(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
    rhs_live_regs: &[u64],
    budget: ProofBudget,
) -> Option<Vec<u64>> {
    search_compatible_live_state_for_lhs_metered(
        lhs_body,
        rhs_body,
        interface,
        rhs_live_regs,
        budget,
        None,
    )
    .0
}

/// Metered twin of [`search_compatible_live_state_for_lhs`] returning
/// `(found_lhs_live_regs, actual_node_evals_spent, budget_exhausted)`.
///
/// Guarantees `actual_node_evals_spent <= max_node_evals` whenever `max_node_evals` is `Some`.
#[must_use]
pub fn search_compatible_live_state_for_lhs_metered(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
    rhs_live_regs: &[u64],
    budget: ProofBudget,
    max_node_evals: Option<u64>,
) -> (Option<Vec<u64>>, u64, bool) {
    search_compatible_live_state_for_lhs_metered_with_isomorphism(
        lhs_body,
        rhs_body,
        interface,
        rhs_live_regs,
        budget,
        max_node_evals,
        false,
    )
}

/// Metered live-state search optionally using the `O(|V|+|E|+R)` structural-isomorphism
/// register bijection `lhs_live_regs[pi_R(r)] = rhs_live_regs[r]` (`allow_structural_isomorphism
/// == true`; `DR #61` strictly behind `palette_transfer_enabled`), falling back to reachable-state
/// BFS for non-isomorphic rewrites.
#[must_use]
pub fn search_compatible_live_state_for_lhs_metered_with_isomorphism(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
    rhs_live_regs: &[u64],
    budget: ProofBudget,
    max_node_evals: Option<u64>,
    allow_structural_isomorphism: bool,
) -> (Option<Vec<u64>>, u64, bool) {
    let mut evals_spent = 0u64;
    let try_spend = |spent: &mut u64, delta: u64| -> bool {
        let next = spent.saturating_add(delta);
        if let Some(cap) = max_node_evals
            && next > cap
        {
            return false;
        }
        *spent = next;
        true
    };

    let Ok(compiled_lhs) = lhs_body.compile() else {
        return (None, evals_spent, false);
    };
    let Ok(compiled_rhs) = rhs_body.compile() else {
        return (None, evals_spent, false);
    };
    if compiled_lhs.total_registers() == 0 && compiled_rhs.total_registers() == 0 {
        return (Some(Vec::new()), evals_spent, false);
    }

    if allow_structural_isomorphism
        && let Some((_, pi_r)) = find_structural_isomorphism_witness(lhs_body, rhs_body, interface)
    {
        let reg_count = pi_r.len();
        if check_registers_normalized(rhs_live_regs, reg_count, rhs_body.width(), "rhs_live_regs")
            .is_err()
        {
            return (None, evals_spent, false);
        }
        let work = isomorphism_work_units(lhs_body, rhs_body, reg_count) as u64;
        if !try_spend(&mut evals_spent, work) {
            return (None, evals_spent, true);
        }
        let mut lhs_live_regs = vec![0u64; reg_count];
        for (r_idx, &l_idx) in pi_r.iter().enumerate() {
            lhs_live_regs[l_idx] = rhs_live_regs[r_idx];
        }
        return (Some(lhs_live_regs), evals_spent, false);
    }

    let lhs_nodes = (lhs_body.node_count().max(1)) as u64;
    let rhs_nodes = (rhs_body.node_count().max(1)) as u64;
    let pair_nodes = lhs_nodes.saturating_add(rhs_nodes);

    let m = usize::from(lhs_body.num_inputs());
    let p = usize::from(lhs_body.num_outputs());
    let Some(total_inputs) = checked_input_space(lhs_body.width(), m) else {
        return (None, evals_spent, false);
    };
    if total_inputs > budget.max_sequential_input_valuations {
        return (None, evals_spent, false);
    }

    // Enumerate reachable states of `lhs_body` starting from its declared reset registers.
    let mut lhs_state = ScalarState::new(&compiled_lhs);
    let lhs_reset: Vec<u64> = lhs_state
        .registers()
        .iter()
        .map(|&v| lhs_body.width().normalize(v))
        .collect();
    let mut reachable_lhs: BTreeSet<Vec<u64>> = BTreeSet::new();
    let mut queue: VecDeque<Vec<u64>> = VecDeque::new();
    reachable_lhs.insert(lhs_reset.clone());
    queue.push_back(lhs_reset);

    let mut inputs = vec![0u64; m];
    let mut out = vec![0u64; p];
    while let Some(cur) = queue.pop_front() {
        for code in 0..total_inputs {
            if !try_spend(&mut evals_spent, lhs_nodes) {
                return (None, evals_spent, true);
            }
            decode_inputs(code, lhs_body.width(), m, &mut inputs);
            if lhs_state.set_registers(&compiled_lhs, &cur).is_err()
                || lhs_state.step(&compiled_lhs, &inputs, &mut out).is_err()
            {
                return (None, evals_spent, false);
            }
            let next: Vec<u64> = lhs_state
                .registers()
                .iter()
                .map(|&v| lhs_body.width().normalize(v))
                .collect();
            if reachable_lhs.insert(next.clone()) {
                if reachable_lhs.len() >= budget.max_product_states {
                    break;
                }
                queue.push_back(next);
            }
        }
        if reachable_lhs.len() >= budget.max_product_states {
            break;
        }
    }

    // Fast filter: keep only `lhs` states whose 1-step outputs match `rhs_live_regs` across all inputs,
    // then hand the candidate directly to the independent product-state checker.
    let mut rhs_state = ScalarState::new(&compiled_rhs);
    let mut rhs_inputs = vec![0u64; m];
    let mut rhs_out = vec![0u64; p];
    let mut rhs_one_step: Vec<Vec<u64>> = Vec::with_capacity(total_inputs);
    for code in 0..total_inputs {
        if !try_spend(&mut evals_spent, rhs_nodes) {
            return (None, evals_spent, true);
        }
        if rhs_state
            .set_registers(&compiled_rhs, rhs_live_regs)
            .is_err()
        {
            return (None, evals_spent, false);
        }
        decode_inputs(code, rhs_body.width(), m, &mut rhs_inputs);
        if rhs_state
            .step(&compiled_rhs, &rhs_inputs, &mut rhs_out)
            .is_err()
        {
            return (None, evals_spent, false);
        }
        rhs_one_step.push(rhs_out.clone());
    }

    let Ok(latency) = compute_latency_spec(lhs_body, rhs_body) else {
        return (None, evals_spent, false);
    };
    let Ok(lhs_reset) = extract_reset_registers(lhs_body) else {
        return (None, evals_spent, false);
    };
    let Ok(rhs_reset) = extract_reset_registers(rhs_body) else {
        return (None, evals_spent, false);
    };

    for cand_lhs in reachable_lhs {
        let mut quick_ok = true;
        for (code, rhs_expected) in rhs_one_step.iter().enumerate() {
            if !try_spend(&mut evals_spent, lhs_nodes) {
                return (None, evals_spent, true);
            }
            decode_inputs(code, rhs_body.width(), m, &mut rhs_inputs);
            map_rhs_inputs_to_lhs(&rhs_inputs, &interface.in_perm_rhs_to_lhs, &mut inputs);
            if lhs_state.set_registers(&compiled_lhs, &cand_lhs).is_err()
                || lhs_state.step(&compiled_lhs, &inputs, &mut out).is_err()
            {
                return (None, evals_spent, false);
            }
            let (matches, _) = outputs_match(&out, rhs_expected, &interface.out_perm_rhs_to_lhs);
            if !matches {
                quick_ok = false;
                break;
            }
        }
        if !quick_ok {
            continue;
        }
        let clamped_budget = if let Some(cap) = max_node_evals {
            let rem = cap.saturating_sub(evals_spent);
            let allowed_steps = usize::try_from(rem / pair_nodes).unwrap_or(usize::MAX);
            if allowed_steps == 0 {
                return (None, evals_spent, true);
            }
            budget.clamp_step_allowance(allowed_steps)
        } else {
            budget
        };
        let rel = ExplicitStateRelation {
            lhs_reset_regs: lhs_reset.clone(),
            rhs_reset_regs: rhs_reset.clone(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: cand_lhs.clone(),
                rhs_live_regs: rhs_live_regs.to_vec(),
            }],
        };
        let (outcome, verif_steps, _, _) = verify_subcircuit_equivalence(
            lhs_body.width(),
            lhs_body.wire_delay(),
            lhs_body,
            rhs_body,
            interface,
            &latency,
            &rel,
            true,
            clamped_budget,
        );
        evals_spent = evals_spent.saturating_add((verif_steps as u64).saturating_mul(pair_nodes));
        if max_node_evals.is_some_and(|cap| evals_spent >= cap)
            && matches!(outcome, ProofOutcome::Unknown { .. })
        {
            return (None, evals_spent, true);
        }
        if matches!(outcome, ProofOutcome::ProvenSequential { .. }) {
            return (Some(cand_lhs), evals_spent, false);
        }
    }
    (None, evals_spent, false)
}

/// Reconstructs a canonical-port subcircuit directly from `host_circuit` given an exact ordered
/// node subset, ordered external inputs (`ordered_inputs[in_port] = host_src`), and ordered
/// outputs (`ordered_outputs[out_port] = (host_node, host_port)`).
///
/// External boundary edges are normalized to `hops = 0` (`Combinational`) or `hops = 1` (`TicksPerHop`);
/// internal edges within `nodes` keep exact `hops`.
pub fn extract_subcircuit_with_port_order(
    host_circuit: &Circuit,
    nodes: &[NodeId],
    ordered_inputs: &[SignalSource],
    ordered_outputs: &[(NodeId, u8)],
) -> Result<(Circuit, Vec<NodeId>), String> {
    let mut sub_to_host: Vec<NodeId> = Vec::with_capacity(nodes.len());
    let mut host_to_sub: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let mut body = Circuit::new(
        host_circuit.width(),
        u16::try_from(ordered_inputs.len()).map_err(|_| "too many inputs".to_owned())?,
        u16::try_from(ordered_outputs.len()).map_err(|_| "too many outputs".to_owned())?,
        host_circuit.wire_delay(),
    );
    let boundary_hops = match host_circuit.wire_delay() {
        WireDelayMode::Combinational => 0,
        WireDelayMode::TicksPerHop => 1,
    };
    for &h_node in nodes {
        let Some(&prim) = host_circuit.nodes().get(h_node.index()) else {
            return Err(format!("node {:?} out of host range", h_node));
        };
        if host_to_sub.contains_key(&h_node) {
            return Err(format!("duplicate node {:?} in extract list", h_node));
        }
        let s_node = body.add_node(prim);
        host_to_sub.insert(h_node, s_node);
        sub_to_host.push(h_node);
    }

    let mut input_slot_of: BTreeMap<SignalSource, u16> = BTreeMap::new();
    for (idx, &src) in ordered_inputs.iter().enumerate() {
        let slot = u16::try_from(idx).map_err(|_| "input arity overflow".to_owned())?;
        if input_slot_of.insert(src, slot).is_some() {
            return Err(format!("duplicate external input source {src:?}"));
        }
    }

    for &edge in host_circuit.edges() {
        let SignalSink::NodeIn {
            node: h_dst,
            port: dst_port,
        } = edge.dst
        else {
            continue;
        };
        let Some(&s_dst) = host_to_sub.get(&h_dst) else {
            continue;
        };
        let (s_src, hops) = match edge.src {
            SignalSource::NodeOut {
                node: h_src,
                port: src_port,
            } => {
                if let Some(&s_src_node) = host_to_sub.get(&h_src) {
                    (
                        SignalSource::NodeOut {
                            node: s_src_node,
                            port: src_port,
                        },
                        edge.hops,
                    )
                } else {
                    let Some(&in_slot) = input_slot_of.get(&edge.src) else {
                        return Err(format!(
                            "edge {:?} -> {:?} crosses boundary without matching ordered_inputs",
                            edge.src, edge.dst
                        ));
                    };
                    (SignalSource::BoundaryIn(in_slot), boundary_hops)
                }
            }
            SignalSource::BoundaryIn(_) => {
                let Some(&in_slot) = input_slot_of.get(&edge.src) else {
                    return Err(format!(
                        "boundary input {:?} -> {:?} missing from ordered_inputs",
                        edge.src, edge.dst
                    ));
                };
                (SignalSource::BoundaryIn(in_slot), boundary_hops)
            }
        };
        body.connect_hops(
            s_src,
            SignalSink::NodeIn {
                node: s_dst,
                port: dst_port,
            },
            hops,
        );
    }

    for (out_idx, &(h_out_node, h_out_port)) in ordered_outputs.iter().enumerate() {
        let out_slot = u16::try_from(out_idx).map_err(|_| "output arity overflow".to_owned())?;
        let Some(&s_out_node) = host_to_sub.get(&h_out_node) else {
            return Err(format!(
                "ordered output ({h_out_node:?}, {h_out_port}) outside extracted nodes"
            ));
        };
        body.connect(
            SignalSource::NodeOut {
                node: s_out_node,
                port: h_out_port,
            },
            SignalSink::BoundaryOut(out_slot),
        );
    }

    body.compile()
        .map_err(|err| format!("extracted subcircuit invariant failure: {err}"))?;
    Ok((body, sub_to_host))
}

/// Reconstructs a subcircuit from explicit ordered host crossing edges `(input_edges, output_edges)`
/// matching `SubgraphInstance` in `crate::metrics::mdl` 1:1.
pub fn extract_subcircuit_with_crossing_edges(
    host_circuit: &Circuit,
    nodes: &[NodeId],
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
) -> Result<(Circuit, Vec<NodeId>), String> {
    let mut sub_to_host: Vec<NodeId> = Vec::with_capacity(nodes.len());
    let mut host_to_sub: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let mut body = Circuit::new(
        host_circuit.width(),
        u16::try_from(input_edges.len()).map_err(|_| "too many inputs".to_owned())?,
        u16::try_from(output_edges.len()).map_err(|_| "too many outputs".to_owned())?,
        host_circuit.wire_delay(),
    );
    let boundary_hops = match host_circuit.wire_delay() {
        WireDelayMode::Combinational => 0,
        WireDelayMode::TicksPerHop => 1,
    };
    for &h_node in nodes {
        let Some(&prim) = host_circuit.nodes().get(h_node.index()) else {
            return Err(format!("node {:?} out of host range", h_node));
        };
        if host_to_sub.contains_key(&h_node) {
            return Err(format!("duplicate node {:?} in extract list", h_node));
        }
        let s_node = body.add_node(prim);
        host_to_sub.insert(h_node, s_node);
        sub_to_host.push(h_node);
    }

    let mut input_slot_by_edge: BTreeMap<(SignalSource, SignalSink), u16> = BTreeMap::new();
    for (idx, &(src, dst)) in input_edges.iter().enumerate() {
        let slot = u16::try_from(idx).map_err(|_| "input arity overflow".to_owned())?;
        if input_slot_by_edge.insert((src, dst), slot).is_some() {
            return Err(format!("duplicate crossing input edge {src:?} -> {dst:?}"));
        }
    }

    for &edge in host_circuit.edges() {
        let SignalSink::NodeIn {
            node: h_dst,
            port: dst_port,
        } = edge.dst
        else {
            continue;
        };
        let Some(&s_dst) = host_to_sub.get(&h_dst) else {
            continue;
        };
        let src_inside = matches!(
            edge.src,
            SignalSource::NodeOut { node: h_src, .. } if host_to_sub.contains_key(&h_src)
        );
        let (s_src, hops) = if src_inside {
            let SignalSource::NodeOut { node: h_src, port } = edge.src else {
                unreachable!();
            };
            (
                SignalSource::NodeOut {
                    node: host_to_sub[&h_src],
                    port,
                },
                edge.hops,
            )
        } else {
            let Some(&in_slot) = input_slot_by_edge.get(&(edge.src, edge.dst)) else {
                return Err(format!(
                    "crossing incoming edge {:?} -> {:?} missing from input_edges",
                    edge.src, edge.dst
                ));
            };
            (SignalSource::BoundaryIn(in_slot), boundary_hops)
        };
        body.connect_hops(
            s_src,
            SignalSink::NodeIn {
                node: s_dst,
                port: dst_port,
            },
            hops,
        );
    }

    for (out_idx, &(src, dst)) in output_edges.iter().enumerate() {
        let out_slot = u16::try_from(out_idx).map_err(|_| "output arity overflow".to_owned())?;
        let exists = host_circuit
            .edges()
            .iter()
            .any(|e| e.src == src && e.dst == dst);
        if !exists {
            return Err(format!(
                "crossing output edge {src:?} -> {dst:?} not found in host circuit"
            ));
        }
        let SignalSource::NodeOut {
            node: h_out_node,
            port: h_out_port,
        } = src
        else {
            return Err(format!("output edge {src:?} must originate inside nodes"));
        };
        let Some(&s_out_node) = host_to_sub.get(&h_out_node) else {
            return Err(format!(
                "output edge source {h_out_node:?} outside extracted nodes"
            ));
        };
        body.connect(
            SignalSource::NodeOut {
                node: s_out_node,
                port: h_out_port,
            },
            SignalSink::BoundaryOut(out_slot),
        );
    }

    body.compile()
        .map_err(|err| format!("extracted subcircuit invariant failure: {err}"))?;
    Ok((body, sub_to_host))
}

/// Validates that `ScalarState` register step error surfaces cleanly if passed invalid slice.
#[must_use]
pub fn scalar_state_register_mismatch(err: &EvalError) -> bool {
    matches!(err, EvalError::RegisterCountMismatch { .. })
}

/// Verifies that every `MacroNode::Call` inside `pc` owns strictly disjoint private registers
/// (`Delay` + internal `TicksPerHop` edge shift registers) from all other calls and host primitives.
///
/// Returns the per-call host register index lists in deterministic `pc.nodes` call order.
pub fn verify_palette_circuit_disjoint_call_registers(
    pc: &PaletteCircuit,
) -> Result<Vec<Vec<usize>>, String> {
    let expanded = expand_macros_to_primitives(pc).map_err(|e| e.to_string())?;
    let host_layout = compiled_register_layout(&expanded);
    let mut delay_reg_by_node: BTreeMap<NodeId, usize> = BTreeMap::new();
    let mut edge_reg_by_key: BTreeMap<(SignalSource, SignalSink, u16), usize> = BTreeMap::new();
    for (reg_idx, origin) in host_layout.into_iter().enumerate() {
        match origin {
            RegisterOrigin::ExplicitDelay { node } => {
                delay_reg_by_node.insert(node, reg_idx);
            }
            RegisterOrigin::EdgeHopStage {
                src, dst, stage, ..
            } => {
                edge_reg_by_key.insert((src, dst, stage), reg_idx);
            }
        }
    }

    let mut used_regs = BTreeSet::new();
    let mut exp_cursor = 0usize;
    for &mn in &pc.nodes {
        match mn {
            MacroNode::Primitive(prim) => {
                if prim.is_stateful() {
                    let nid = NodeId(exp_cursor as u32);
                    let reg = *delay_reg_by_node
                        .get(&nid)
                        .ok_or_else(|| format!("missing expanded Delay register for {nid:?}"))?;
                    if !used_regs.insert(reg) {
                        return Err(format!("host Delay node {nid:?} aliases register {reg}"));
                    }
                }
                exp_cursor += 1;
            }
            MacroNode::Call { macro_id } => {
                let def = pc
                    .palette
                    .get(macro_id)
                    .ok_or_else(|| format!("invalid macro_id {macro_id}"))?;
                exp_cursor += def.body.node_count();
            }
        }
    }

    let mut per_call_regs = Vec::new();
    exp_cursor = 0;
    for &mn in &pc.nodes {
        match mn {
            MacroNode::Primitive(_) => {
                exp_cursor += 1;
            }
            MacroNode::Call { macro_id } => {
                let def = &pc.palette[macro_id];
                let body = &def.body;
                let body_len = body.node_count();
                let exp_nodes: Vec<NodeId> = (exp_cursor..(exp_cursor + body_len))
                    .map(|i| NodeId(i as u32))
                    .collect();
                exp_cursor += body_len;

                let mut call_regs = Vec::new();
                if pc.wire_delay == WireDelayMode::Combinational {
                    let mapped = map_subcircuit_registers_to_host(body, &expanded, &exp_nodes)?;
                    call_regs.extend(mapped.body_reg_to_host_reg);
                } else {
                    for (local_idx, &prim) in body.nodes().iter().enumerate() {
                        if prim.is_stateful() {
                            let h_node = exp_nodes[local_idx];
                            let reg = *delay_reg_by_node.get(&h_node).ok_or_else(|| {
                                format!("missing Delay register for call node {h_node:?}")
                            })?;
                            call_regs.push(reg);
                        }
                    }
                    for edge in body.edges() {
                        if let (
                            SignalSource::NodeOut { node: s, port: sp },
                            SignalSink::NodeIn { node: d, port: dp },
                        ) = (edge.src, edge.dst)
                        {
                            let h_src = SignalSource::NodeOut {
                                node: exp_nodes[s.index()],
                                port: sp,
                            };
                            let h_dst = SignalSink::NodeIn {
                                node: exp_nodes[d.index()],
                                port: dp,
                            };
                            for stage in 0..edge.hops {
                                let reg =
                                    *edge_reg_by_key.get(&(h_src, h_dst, stage)).ok_or_else(|| {
                                        format!("missing TicksPerHop edge register {h_src:?}->{h_dst:?}@{stage}")
                                    })?;
                                call_regs.push(reg);
                            }
                        }
                    }
                }

                let mut local_seen = BTreeSet::new();
                for &reg in &call_regs {
                    if !local_seen.insert(reg) || !used_regs.insert(reg) {
                        return Err(format!(
                            "register aliasing detected on macro_id {macro_id}: register {reg}"
                        ));
                    }
                }
                per_call_regs.push(call_regs);
            }
        }
    }
    Ok(per_call_regs)
}

/// Validates acyclicity, hierarchical depth metadata, disjoint call registers, and Level-0
/// expansion equivalence (`certify_and_seal_equivalence` + `check_equivalence_certificate`)
/// for a single [`Palette`] entry `macro_id`.
pub fn verify_palette_entry_expansion(
    palette: &Palette,
    macro_id: usize,
    budget: ProofBudget,
) -> Result<EquivalenceProofCertificate, String> {
    palette.validate_acyclic().map_err(|e| e.to_string())?;
    let entry = palette
        .entries
        .get(macro_id)
        .ok_or_else(|| format!("macro_id {macro_id} out of range {}", palette.len()))?;
    let expected_depth = palette.reuse_depth(macro_id).map_err(|e| e.to_string())?;
    if entry.reuse_depth != expected_depth {
        return Err(format!(
            "macro_id {macro_id} reuse_depth {} disagrees with DAG depth {expected_depth}",
            entry.reuse_depth
        ));
    }

    let expanded_body = palette
        .expand_macro_to_level0(macro_id)
        .map_err(|e| e.to_string())?;

    if let Some(ref hb) = entry.hierarchical_body
        && hb
            .nodes
            .iter()
            .any(|mn| matches!(mn, MacroNode::Call { .. }))
    {
        let pc = PaletteCircuit {
            width: entry.def.body.width(),
            num_inputs: entry.def.input_arity,
            num_outputs: entry.def.output_arity,
            wire_delay: entry.def.wire_delay,
            palette: palette.level0_defs()[..macro_id].to_vec(),
            nodes: hb.nodes.clone(),
            edges: hb.edges.clone(),
        };
        let _ = verify_palette_circuit_disjoint_call_registers(&pc)?;
    }

    let m = usize::from(entry.def.input_arity);
    let p = usize::from(entry.def.output_arity);
    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: (0..m).collect(),
        out_perm_rhs_to_lhs: (0..p).collect(),
    };
    let lhs_reset = extract_reset_registers(&entry.def.body).map_err(|e| e.to_string())?;
    let rhs_reset = extract_reset_registers(&expanded_body).map_err(|e| e.to_string())?;
    let is_stateful = entry.def.body.delay_count() > 0
        || expanded_body.delay_count() > 0
        || has_tph_edges(&entry.def.body)
        || has_tph_edges(&expanded_body);
    let total_inputs = checked_input_space(entry.def.body.width(), m);
    let reg_count = lhs_reset.len().max(rhs_reset.len());
    let est_states = reg_count
        .checked_mul(usize::from(entry.def.body.width().bits()))
        .and_then(|bits| {
            if bits < usize::BITS as usize {
                1usize.checked_shl(bits as u32)
            } else {
                None
            }
        });
    let allow_iso = entry.hierarchical_body.is_some()
        && match (est_states, total_inputs) {
            (Some(states), Some(inputs)) => {
                states > budget.max_product_states
                    || states.saturating_mul(inputs).saturating_mul(2) >= budget.max_transitions
                    || inputs > budget.max_sequential_input_valuations
            }
            _ => true,
        };
    let live_pairs = if is_stateful {
        let (lhs_live_opt, _, _) = search_compatible_live_state_for_lhs_metered_with_isomorphism(
            &entry.def.body,
            &expanded_body,
            &iface,
            &rhs_reset,
            budget,
            None,
            allow_iso,
        );
        let lhs_live = lhs_live_opt.ok_or_else(|| {
            format!("failed to find bisimilar live state for macro {macro_id} Level-0 expansion")
        })?;
        vec![LiveStatePairSpec {
            instance_index: 0,
            lhs_live_regs: lhs_live,
            rhs_live_regs: rhs_reset.clone(),
        }]
    } else {
        Vec::new()
    };

    let cert = certify_and_seal_equivalence_with_isomorphism(
        entry.def.body.width(),
        entry.def.wire_delay,
        entry.def.body.clone(),
        expanded_body,
        iface,
        ExplicitStateRelation {
            lhs_reset_regs: lhs_reset,
            rhs_reset_regs: rhs_reset,
            live_pairs,
        },
        is_stateful,
        budget,
        allow_iso,
        None,
    )
    .map_err(|e| format!("macro {macro_id} certificate seal failed: {e}"))?;
    if !cert.outcome.is_proven() {
        return Err(format!(
            "macro {macro_id} expansion equivalence uncertified: {:?}",
            cert.outcome
        ));
    }
    let (rechecked, _, _, _) = check_equivalence_certificate(&cert, budget);
    if !rechecked.is_proven() {
        return Err(format!(
            "macro {macro_id} certificate independent recheck failed: {rechecked:?}"
        ));
    }
    Ok(cert)
}

/// Validates full DAG acyclicity (`callee_id < caller_id`) and certifies Level-0 expansion
/// equivalence for every entry in `palette`.
pub fn verify_palette_dag_and_expansions(
    palette: &Palette,
    budget: ProofBudget,
) -> Result<Vec<EquivalenceProofCertificate>, String> {
    palette.validate_acyclic().map_err(|e| e.to_string())?;
    (0..palette.len())
        .map(|macro_id| verify_palette_entry_expansion(palette, macro_id, budget))
        .collect()
}

/// Validates DAG acyclicity, Level-0 expansion equivalence, disjoint call registers, and
/// `expanded_node_count` metadata for every entry in an [`AxiomLibrary`].
pub fn verify_axiom_library(
    library: &AxiomLibrary,
    budget: ProofBudget,
) -> Result<Vec<EquivalenceProofCertificate>, String> {
    let palette = library.to_palette();
    let certs = verify_palette_dag_and_expansions(&palette, budget)?;
    for (macro_id, (entry, cert)) in library.entries.iter().zip(&certs).enumerate() {
        if entry.expanded_node_count != cert.rhs_body.node_count() {
            return Err(format!(
                "axiom {macro_id} expanded_node_count {} disagrees with Level-0 count {}",
                entry.expanded_node_count,
                cert.rhs_body.node_count()
            ));
        }
    }
    Ok(certs)
}

#[cfg(test)]
#[path = "proof_checker_tests.rs"]
mod tests;

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::metrics::mdl::{AxiomEntry, HierarchicalMacroBody, MacroDef, PaletteEntry};
    use crate::structural::egraph::canonicalize_body_up_to_ports;
    use crate::substrate::Edge;

    fn stateful_acc_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        // y[t] = (x[t] + Delay(y[t-1]))
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let add = body.add_node(Primitive::Add);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_acc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    #[test]
    fn level2_palette_and_axiom_library_verify_dag_equivalence_and_disjoint_call_registers() {
        let width = Width::BITS_2;
        let wire_delay = WireDelayMode::Combinational;
        let level1 = stateful_acc_macro(width, wire_delay);

        let mut lib = AxiomLibrary::new(true);
        let id0 = lib
            .push_verified_level1(level1.clone(), Some("src_a".to_owned()), 10)
            .unwrap();
        assert_eq!(id0, 0);

        // Level-2 caller invokes two independent instances of `level1` (`id0`) and sums outputs.
        let id1 = lib
            .push_verified_hierarchical(
                "pair_acc_l2",
                width,
                2,
                1,
                wire_delay,
                vec![
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Primitive(Primitive::Add),
                ],
                vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::BoundaryIn(1),
                        dst: SignalSink::NodeIn {
                            node: NodeId(1),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(1),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 1,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(2),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
                Some("src_a".to_owned()),
                20,
            )
            .unwrap();
        assert_eq!(id1, 1);
        assert_eq!(lib.max_reuse_depth(), 2);

        let certs = verify_axiom_library(&lib, ProofBudget::default())
            .expect("Level-1 & Level-2 AxiomLibrary certifies");
        assert_eq!(certs.len(), 2);
        assert!(matches!(
            certs[1].outcome,
            ProofOutcome::ProvenSequential { .. }
        ));

        // Two Level-2 Call sites in a host PaletteCircuit => 4 strictly disjoint Delay registers.
        let host_pc = PaletteCircuit {
            width,
            num_inputs: 4,
            num_outputs: 1,
            wire_delay,
            palette: lib.level0_palette_defs(),
            nodes: vec![
                MacroNode::Call { macro_id: id1 },
                MacroNode::Call { macro_id: id1 },
                MacroNode::Primitive(Primitive::Add),
            ],
            edges: vec![
                Edge {
                    src: SignalSource::BoundaryIn(0),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(1),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(2),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(3),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(0),
                        port: 0,
                    },
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(2),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        };
        let call_regs = verify_palette_circuit_disjoint_call_registers(&host_pc)
            .expect("multi-call Level-2 registers are disjoint");
        assert_eq!(call_regs, vec![vec![0, 1], vec![2, 3]]);

        // Cycle / callee_id >= caller_id MUST be rejected.
        let mut cyclic_pal = lib.to_palette();
        cyclic_pal.entries[0] = PaletteEntry {
            def: level1,
            hierarchical_body: Some(HierarchicalMacroBody {
                nodes: vec![MacroNode::Call { macro_id: 1 }],
                edges: vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
            }),
            reuse_depth: 2,
        };
        assert!(verify_palette_dag_and_expansions(&cyclic_pal, ProofBudget::default()).is_err());

        let cyclic_lib = AxiomLibrary {
            entries: vec![AxiomEntry {
                def: cyclic_pal.entries[0].def.clone(),
                hierarchical_body: cyclic_pal.entries[0].hierarchical_body.clone(),
                reuse_depth: 2,
                expanded_node_count: cyclic_pal.entries[0].def.body.node_count(),
                source_family: None,
                last_active_tick: 0,
                idle_since_tick: Some(0),
                active_call_count: 0,
            }],
            split_code_tax: true,
        };
        assert!(verify_axiom_library(&cyclic_lib, ProofBudget::default()).is_err());
    }

    #[test]
    fn class_a_repeat_self_equivalence_zero_and_tph_at_k1_and_k2() {
        for width in [Width::BITS_1, Width::BITS_2] {
            for wire_delay in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
                // Host circuit containing two non-commutative Sub+Delay cones with swapped input ports.
                let mut host = Circuit::new(width, 2, 2, wire_delay);
                let sp0 = host.add_node(Primitive::Split);
                let sp1 = host.add_node(Primitive::Split);
                // Cone A: (I0 - Delay(I1)) -> O0
                let d_a = host.add_node(Primitive::delay_zero());
                let sub_a = host.add_node(Primitive::Sub);
                // Cone B (swapped inputs): (I1 - Delay(I0)) -> O1
                let d_b = host.add_node(Primitive::delay_zero());
                let sub_b = host.add_node(Primitive::Sub);

                host.connect(
                    SignalSource::BoundaryIn(0),
                    SignalSink::NodeIn { node: sp0, port: 0 },
                );
                host.connect(
                    SignalSource::BoundaryIn(1),
                    SignalSink::NodeIn { node: sp1, port: 0 },
                );
                // Cone A edges
                host.connect(
                    SignalSource::NodeOut { node: sp0, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_a,
                        port: 0,
                    },
                );
                host.connect(
                    SignalSource::NodeOut { node: sp1, port: 0 },
                    SignalSink::NodeIn { node: d_a, port: 0 },
                );
                host.connect(
                    SignalSource::NodeOut { node: d_a, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_a,
                        port: 1,
                    },
                );
                host.connect(
                    SignalSource::NodeOut {
                        node: sub_a,
                        port: 0,
                    },
                    SignalSink::BoundaryOut(0),
                );
                // Cone B edges (swapped)
                host.connect(
                    SignalSource::NodeOut { node: sp1, port: 1 },
                    SignalSink::NodeIn {
                        node: sub_b,
                        port: 0,
                    },
                );
                host.connect(
                    SignalSource::NodeOut { node: sp0, port: 1 },
                    SignalSink::NodeIn { node: d_b, port: 0 },
                );
                host.connect(
                    SignalSource::NodeOut { node: d_b, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_b,
                        port: 1,
                    },
                );
                host.connect(
                    SignalSource::NodeOut {
                        node: sub_b,
                        port: 0,
                    },
                    SignalSink::BoundaryOut(1),
                );

                let (body_a, _) = extract_subcircuit_with_crossing_edges(
                    &host,
                    &[d_a, sub_a],
                    &[
                        (
                            SignalSource::NodeOut { node: sp0, port: 0 },
                            SignalSink::NodeIn {
                                node: sub_a,
                                port: 0,
                            },
                        ),
                        (
                            SignalSource::NodeOut { node: sp1, port: 0 },
                            SignalSink::NodeIn { node: d_a, port: 0 },
                        ),
                    ],
                    &[(
                        SignalSource::NodeOut {
                            node: sub_a,
                            port: 0,
                        },
                        SignalSink::BoundaryOut(0),
                    )],
                )
                .expect("extract cone A succeeds under both Zero and TicksPerHop");

                let (body_b, _) = extract_subcircuit_with_crossing_edges(
                    &host,
                    &[d_b, sub_b],
                    &[
                        (
                            SignalSource::NodeOut { node: sp0, port: 1 },
                            SignalSink::NodeIn { node: d_b, port: 0 },
                        ),
                        (
                            SignalSource::NodeOut { node: sp1, port: 1 },
                            SignalSink::NodeIn {
                                node: sub_b,
                                port: 0,
                            },
                        ),
                    ],
                    &[(
                        SignalSource::NodeOut {
                            node: sub_b,
                            port: 0,
                        },
                        SignalSink::BoundaryOut(1),
                    )],
                )
                .expect("extract cone B succeeds under both Zero and TicksPerHop");

                let (key_a, canon_a, in_a, out_a) = canonicalize_body_up_to_ports(&body_a);
                let (key_b, _canon_b, in_b, out_b) = canonicalize_body_up_to_ports(&body_b);
                assert_eq!(key_a, key_b, "ClassARepeat canonical_key == best_key");

                // Drive rhs bodies to obtain reachable live states at k=1,2 and Zero/TicksPerHop.
                let step_live = |c: &Circuit| -> Vec<u64> {
                    let comp = c.compile().unwrap();
                    let mut st = ScalarState::new(&comp);
                    let mut out = vec![0u64; usize::from(c.num_outputs())];
                    for t in 0..3u64 {
                        st.step(
                            &comp,
                            &[width.normalize(t + 1), width.normalize(t)],
                            &mut out,
                        )
                        .unwrap();
                    }
                    st.registers().to_vec()
                };

                for (rhs_body, in_perm, out_perm) in
                    [(&body_a, in_a, out_a), (&body_b, in_b, out_b)]
                {
                    let iface = PortBijectionSpec {
                        in_perm_rhs_to_lhs: in_perm,
                        out_perm_rhs_to_lhs: out_perm,
                    };
                    let lhs_reset = extract_reset_registers(&canon_a).unwrap();
                    let rhs_reset = extract_reset_registers(rhs_body).unwrap();
                    let rhs_live = step_live(rhs_body);
                    let lhs_live = search_compatible_live_state_for_lhs(
                        &canon_a,
                        rhs_body,
                        &iface,
                        &rhs_live,
                        ProofBudget::default(),
                    )
                    .expect("ClassARepeat live state mapping exists");

                    let cert = certify_and_seal_equivalence(
                        width,
                        wire_delay,
                        canon_a.clone(),
                        rhs_body.clone(),
                        iface,
                        ExplicitStateRelation {
                            lhs_reset_regs: lhs_reset,
                            rhs_reset_regs: rhs_reset,
                            live_pairs: vec![LiveStatePairSpec {
                                instance_index: 0,
                                lhs_live_regs: lhs_live,
                                rhs_live_regs: rhs_live,
                            }],
                        },
                        true,
                        ProofBudget::default(),
                    )
                    .unwrap();
                    assert!(
                        matches!(cert.outcome, ProofOutcome::ProvenSequential { .. }),
                        "width={width:?} wire_delay={wire_delay:?} outcome={:?}",
                        cert.outcome
                    );
                    let (rechecked, _, _, _) =
                        check_equivalence_certificate(&cert, ProofBudget::default());
                    assert!(
                        matches!(rechecked, ProofOutcome::ProvenSequential { .. }),
                        "recheck failed for width={width:?} wire_delay={wire_delay:?}: {rechecked:?}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod dr61_isomorphism_tests {
    use super::*;

    fn build_sub_delay_pair(width: Width, wire_delay: WireDelayMode) -> (Circuit, Circuit) {
        // lhs: dly(0) -> sub.in[1], in[0] -> sub.in[0], in[1] -> dly(1) -> ... wait:
        // y = in[0] - delay(in[1]) (nodes in lhs: [Delay(0), Sub(1)]; in rhs: [Sub(0), Delay(1)]).
        let mut lhs = Circuit::new(width, 2, 1, wire_delay);
        let l_dly = lhs.add_node(Primitive::Delay {
            init: 1 & width.mask(),
        });
        let l_sub = lhs.add_node(Primitive::Sub);
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: l_dly,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: l_sub,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: l_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: l_sub,
                port: 1,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: l_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(width, 2, 1, wire_delay);
        let r_sub = rhs.add_node(Primitive::Sub);
        let r_dly = rhs.add_node(Primitive::Delay {
            init: 1 & width.mask(),
        });
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_sub,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_sub,
                port: 1,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: r_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        (lhs, rhs)
    }

    fn build_two_delay_permuted_pair(width: Width) -> (Circuit, Circuit, PortBijectionSpec) {
        // lhs: d0(in[0]) + d1(in[1]) (nodes: [Delay(0), Delay(1), Add(2)])
        // rhs: d1(in[0]) + d0(in[1]) with in_perm = [1, 0] (nodes: [Delay_for_in1(0), Delay_for_in0(1), Add(2)])
        // Wait: in rhs, node 0 gets in[0] (which maps to lhs in[1] -> lhs node 1!),
        // and node 1 gets in[1] (which maps to lhs in[0] -> lhs node 0!).
        // So pi_R swaps registers [0 <-> 1] while both Add inputs preserve exact ports if lhs is in[1] + in[0] or rhs Add has port0 <- node1, port1 <- node0.
        let mut lhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let ld0 = lhs.add_node(Primitive::delay_zero());
        let ld1 = lhs.add_node(Primitive::delay_zero());
        let ladd = lhs.add_node(Primitive::Add);
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: ld0, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: ld1, port: 0 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: ld0, port: 0 },
            SignalSink::NodeIn {
                node: ladd,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::NodeOut { node: ld1, port: 0 },
            SignalSink::NodeIn {
                node: ladd,
                port: 1,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: ladd,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let rd_a = rhs.add_node(Primitive::delay_zero()); // receives rhs in[0] -> lhs in[1] -> ld1
        let rd_b = rhs.add_node(Primitive::delay_zero()); // receives rhs in[1] -> lhs in[0] -> ld0
        let radd = rhs.add_node(Primitive::Add);
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: rd_a,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: rd_b,
                port: 0,
            },
        );
        // Preserve exact Add port order: port 0 <- rd_b (== ld0), port 1 <- rd_a (== ld1).
        rhs.connect(
            SignalSource::NodeOut {
                node: rd_b,
                port: 0,
            },
            SignalSink::NodeIn {
                node: radd,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: rd_a,
                port: 0,
            },
            SignalSink::NodeIn {
                node: radd,
                port: 1,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: radd,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        (lhs, rhs, iface)
    }

    #[test]
    fn dr61_legacy_default_stays_bfs_and_serde_backward_compatible() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let legacy = certify_and_seal_equivalence(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs.clone(),
            rhs.clone(),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset.clone(),
                rhs_reset_regs: rhs_reset.clone(),
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            legacy.outcome,
            ProofOutcome::ProvenSequential { .. }
        ));
        assert!(legacy.node_perm_rhs_to_lhs.is_none());

        // Strip `node_perm_rhs_to_lhs` in JSON to verify serde backward-compatibility.
        let mut val = serde_json::to_value(&legacy).unwrap();
        val.as_object_mut().unwrap().remove("node_perm_rhs_to_lhs");
        let parsed: EquivalenceProofCertificate = serde_json::from_value(val).unwrap();
        assert_eq!(parsed, legacy);
        let (rechecked, _, _, _) = check_equivalence_certificate(&parsed, ProofBudget::default());
        assert!(matches!(rechecked, ProofOutcome::ProvenSequential { .. }));
    }

    #[test]
    fn dr61_isomorphism_live_mapping_and_seal_work_in_linear_ops() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let rhs_live = vec![3, 1];
        let (lhs_live_opt, spent, exhausted) =
            search_compatible_live_state_for_lhs_metered_with_isomorphism(
                &lhs,
                &rhs,
                &iface,
                &rhs_live,
                ProofBudget::default(),
                None,
                true,
            );
        assert!(!exhausted);
        let lhs_live = lhs_live_opt.expect("pi_R maps rhs_live=[3,1] to lhs_live=[1,3]");
        assert_eq!(lhs_live, vec![1, 3]);
        let expected_min_work =
            (lhs.node_count() + rhs.node_count() + lhs.edges().len() + rhs.edges().len() + 2)
                as u64;
        assert!(spent >= expected_min_work);
        assert_eq!(spent, expected_min_work);

        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: lhs_live,
                    rhs_live_regs: rhs_live,
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert_eq!(
            cert.outcome,
            ProofOutcome::ProvenIsomorphic {
                nodes_verified: 6,
                edges_verified: 10,
                registers_verified: 2,
                live_pairs_verified: 1,
            }
        );
        assert_eq!(cert.node_perm_rhs_to_lhs, Some(vec![1, 0, 2]));
        assert_eq!(cert.checker_steps as u64, expected_min_work);

        let (rechecked, recheck_steps, _, _) =
            check_equivalence_certificate(&cert, ProofBudget::default());
        assert_eq!(rechecked, cert.outcome);
        assert_eq!(recheck_steps as u64, expected_min_work);
    }

    #[test]
    fn dr61_tamper_1_rejects_mutated_primitive_and_delay_init() {
        let (lhs, rhs) = build_sub_delay_pair(Width::BITS_2, WireDelayMode::Combinational);
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![2],
                    rhs_live_regs: vec![2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert!(cert.outcome.is_proven());

        // (a) Mutate Primitive::Sub -> Primitive::Add in rhs_body.
        let mut tampered_prim = cert.clone();
        let mut mutated_rhs = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        let r_add = mutated_rhs.add_node(Primitive::Add);
        let r_dly = mutated_rhs.add_node(Primitive::Delay { init: 1 });
        mutated_rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        mutated_rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_add,
                port: 0,
            },
        );
        mutated_rhs.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_add,
                port: 1,
            },
        );
        mutated_rhs.connect(
            SignalSource::NodeOut {
                node: r_add,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        tampered_prim.rhs_body = mutated_rhs;
        let (out_prim, _, _, _) =
            check_equivalence_certificate(&tampered_prim, ProofBudget::default());
        assert!(
            !out_prim.is_proven(),
            "mutated Primitive must be rejected: {out_prim:?}"
        );
        assert!(matches!(out_prim, ProofOutcome::Incompatible { .. }));

        // (b) Mutate Delay.init in rhs_body (and even update rhs_reset_regs to match).
        let mut tampered_init = cert.clone();
        assert!(tampered_init.rhs_body.set_delay_init(NodeId(1), 3));
        tampered_init.state_relation.rhs_reset_regs = vec![3];
        let (out_init, _, _, _) =
            check_equivalence_certificate(&tampered_init, ProofBudget::default());
        assert!(
            !out_init.is_proven(),
            "mutated Delay.init must be rejected: {out_init:?}"
        );
        assert!(matches!(out_init, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_2_rejects_swapped_sub_input_ports() {
        let (lhs, rhs) = build_sub_delay_pair(Width::BITS_2, WireDelayMode::Combinational);
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![2],
                    rhs_live_regs: vec![2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // Rebuild rhs with Sub input ports 0 <-> 1 swapped (`Delay - in1` instead of `in1 - Delay`).
        let mut swapped = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        let r_sub = swapped.add_node(Primitive::Sub);
        let r_dly = swapped.add_node(Primitive::Delay { init: 1 });
        swapped.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        swapped.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_sub,
                port: 1,
            },
        );
        swapped.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_sub,
                port: 0,
            },
        );
        swapped.connect(
            SignalSource::NodeOut {
                node: r_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let mut tampered = cert;
        tampered.rhs_body = swapped;
        let (out, _, _, _) = check_equivalence_certificate(&tampered, ProofBudget::default());
        assert!(
            !out.is_proven(),
            "swapped Sub ports must be rejected: {out:?}"
        );
        assert!(matches!(out, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_3_rejects_mutated_ticks_per_hop_edge_hops() {
        let mut lhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let l_eqz = lhs.add_node(Primitive::Eqz);
        lhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: l_eqz,
                port: 0,
            },
            2,
        );
        lhs.connect_hops(
            SignalSource::NodeOut {
                node: l_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );

        let mut rhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let r_eqz = rhs.add_node(Primitive::Eqz);
        rhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_eqz,
                port: 0,
            },
            2,
        );
        rhs.connect_hops(
            SignalSource::NodeOut {
                node: r_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );

        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            lhs.clone(),
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset.clone(),
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 0, 2],
                    rhs_live_regs: vec![1, 0, 2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert!(matches!(
            cert.outcome,
            ProofOutcome::ProvenIsomorphic { .. }
        ));

        // Tamper TicksPerHop edge hops (2 -> 3 on BoundaryIn->Eqz, 1 -> 0? No, keep >=1: 1 -> 2),
        // even updating rhs_reset_regs & latency to match the mutated rhs.
        let mut tampered_rhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let tr_eqz = tampered_rhs.add_node(Primitive::Eqz);
        tampered_rhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: tr_eqz,
                port: 0,
            },
            3,
        );
        tampered_rhs.connect_hops(
            SignalSource::NodeOut {
                node: tr_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );
        let mut tampered = cert;
        tampered.latency = compute_latency_spec(&lhs, &tampered_rhs).unwrap();
        tampered.state_relation.rhs_reset_regs = extract_reset_registers(&tampered_rhs).unwrap();
        tampered.state_relation.live_pairs[0].rhs_live_regs = vec![1, 0, 0, 2];
        tampered.rhs_body = tampered_rhs;
        let (out, _, _, _) = check_equivalence_certificate(&tampered, ProofBudget::default());
        assert!(
            !out.is_proven(),
            "mutated TicksPerHop edge.hops must be rejected: {out:?}"
        );
        assert!(matches!(out, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_4_rejects_tampered_node_perm_and_port_bijection() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // (a) Missing node_perm_rhs_to_lhs witness.
        let mut missing_perm = cert.clone();
        missing_perm.node_perm_rhs_to_lhs = None;
        let (out_none, _, _, _) =
            check_equivalence_certificate(&missing_perm, ProofBudget::default());
        assert!(!out_none.is_proven());

        // (b) Non-bijective node_perm_rhs_to_lhs.
        let mut dup_perm = cert.clone();
        dup_perm.node_perm_rhs_to_lhs = Some(vec![0, 0, 2]);
        let (out_dup, _, _, _) = check_equivalence_certificate(&dup_perm, ProofBudget::default());
        assert!(!out_dup.is_proven());

        // (c) Swapped valid node_perm_rhs_to_lhs (0 <-> 1).
        let mut swapped_perm = cert.clone();
        swapped_perm.node_perm_rhs_to_lhs = Some(vec![0, 1, 2]);
        let (out_swap, _, _, _) =
            check_equivalence_certificate(&swapped_perm, ProofBudget::default());
        assert!(!out_swap.is_proven());

        // (d) Tampered PortBijectionSpec (in_perm_rhs_to_lhs = [0, 1] instead of [1, 0]).
        let mut bad_iface = cert;
        bad_iface.interface.in_perm_rhs_to_lhs = vec![0, 1];
        let (out_iface, _, _, _) =
            check_equivalence_certificate(&bad_iface, ProofBudget::default());
        assert!(!out_iface.is_proven());
    }

    #[test]
    fn dr61_tamper_5_rejects_mismatched_live_pairs_under_pi_r() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // Tamper lhs_live_regs so lhs_live[pi_R(r)] != rhs_live[r].
        let mut bad_live = cert.clone();
        bad_live.state_relation.live_pairs[0].lhs_live_regs = vec![3, 1];
        let (out_live, _, _, _) = check_equivalence_certificate(&bad_live, ProofBudget::default());
        assert!(
            !out_live.is_proven(),
            "mismatched live_pairs must be rejected: {out_live:?}"
        );
        assert!(matches!(out_live, ProofOutcome::Incompatible { .. }));

        // Also reject empty live_pairs when stateful.
        let mut empty_live = cert;
        empty_live.state_relation.live_pairs.clear();
        let (out_empty, _, _, _) =
            check_equivalence_certificate(&empty_live, ProofBudget::default());
        assert!(!out_empty.is_proven());
        assert!(matches!(out_empty, ProofOutcome::Incompatible { .. }));
    }
}
