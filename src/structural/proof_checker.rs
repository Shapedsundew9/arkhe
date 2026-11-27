//! Independent equivalence proof checker for bounded Level-0 subcircuits.
//!
//! Architectural isolation invariant: this module depends **only** on `crate::substrate` and does
//! **not** import or inspect `crate::structural::egraph`, `crate::structural::learner`,
//! `crate::verify_m4a::oracle`, or sampled rollout caches. Any candidate equivalence must be
//! certified solely from the two expanded Level-0 [`Circuit`] bodies, typed port bijections,
//! latency bounds, and explicit reset/live register relations.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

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
/// the full combinational or reset+live product-state bisimulation proof from scratch and requires
/// BOTH recorded reset and live state coverage when stateful (`total_registers > 0`).
#[must_use]
pub fn check_equivalence_certificate(
    cert: &EquivalenceProofCertificate,
    budget: ProofBudget,
) -> (ProofOutcome, usize, usize, usize) {
    let require_live = cert.lhs_body.delay_count() > 0
        || cert.rhs_body.delay_count() > 0
        || has_tph_edges(&cert.lhs_body)
        || has_tph_edges(&cert.rhs_body);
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
    let latency = compute_latency_spec(&lhs_body, &rhs_body)?;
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
/// External boundary edges are normalized to `hops = 0`; internal edges within `nodes` keep exact `hops`.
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
                    (SignalSource::BoundaryIn(in_slot), 0)
                }
            }
            SignalSource::BoundaryIn(_) => {
                let Some(&in_slot) = input_slot_of.get(&edge.src) else {
                    return Err(format!(
                        "boundary input {:?} -> {:?} missing from ordered_inputs",
                        edge.src, edge.dst
                    ));
                };
                (SignalSource::BoundaryIn(in_slot), 0)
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
            (SignalSource::BoundaryIn(in_slot), 0)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn build_period6_canonical_retiming() -> Circuit {
        // I0 -> DLY@0 -> SPL -> (O0, DLY@0 -> DLY@0 -> O1)  [4 nodes, 3 regs]
        let mut c = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let d0 = c.add_node(Primitive::delay_zero());
        let sp = c.add_node(Primitive::Split);
        let d1 = c.add_node(Primitive::delay_zero());
        let d2 = c.add_node(Primitive::delay_zero());
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d0, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::BoundaryOut(1),
        );
        c
    }

    fn build_period6_alt_retiming() -> Circuit {
        // I0 -> SPL -> (DLY@0 -> O0, DLY@0 -> DLY@0 -> DLY@0 -> O1) [5 nodes, 4 regs]
        let mut c = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let sp = c.add_node(Primitive::Split);
        let d0 = c.add_node(Primitive::delay_zero());
        let d1 = c.add_node(Primitive::delay_zero());
        let d2 = c.add_node(Primitive::delay_zero());
        let d3 = c.add_node(Primitive::delay_zero());
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: d0, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn { node: d3, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c.connect(
            SignalSource::NodeOut { node: d3, port: 0 },
            SignalSink::BoundaryOut(1),
        );
        c
    }

    fn sub_circuit(width: Width, swap_inputs: bool) -> Circuit {
        let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let sub = c.add_node(Primitive::Sub);
        let (p0, p1) = if swap_inputs { (1, 0) } else { (0, 1) };
        c.connect(
            SignalSource::BoundaryIn(p0),
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        c.connect(
            SignalSource::BoundaryIn(p1),
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c
    }

    #[test]
    fn x_sub_y_vs_y_sub_x_proven_at_k1_and_refuted_at_k2() {
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        };
        let cert_k1 = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            sub_circuit(Width::BITS_1, false),
            sub_circuit(Width::BITS_1, true),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .unwrap();
        assert_eq!(
            cert_k1.outcome,
            ProofOutcome::ProvenCombinational {
                valuations_checked: 4
            }
        );
        let (rechecked_k1, _, _, _) =
            check_equivalence_certificate(&cert_k1, ProofBudget::default());
        assert_eq!(rechecked_k1, cert_k1.outcome);

        let cert_k2 = certify_and_seal_equivalence(
            Width::BITS_2,
            WireDelayMode::Combinational,
            sub_circuit(Width::BITS_2, false),
            sub_circuit(Width::BITS_2, true),
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .unwrap();
        match cert_k2.outcome {
            ProofOutcome::Refuted {
                phase: ProofPhase::Combinational,
                input_vec_rhs,
                expected_lhs_in_rhs_order,
                actual_rhs,
                ..
            } => {
                // First counterexample at code=1: (x=1, y=0) => 1-0=1 vs 0-1=3 (mod 4)
                assert_eq!(input_vec_rhs, vec![1, 0]);
                assert_eq!(expected_lhs_in_rhs_order, vec![1]);
                assert_eq!(actual_rhs, vec![3]);
            }
            other => panic!("expected combinational counterexample, got {other:?}"),
        }
    }

    #[test]
    fn sequential_retiming_proves_valid_live_map_and_refutes_unmappable_or_phase_shift() {
        let lhs = build_period6_canonical_retiming();
        let rhs = build_period6_alt_retiming();
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0, 1],
        };

        // Valid live state for rhs has d0 == d1 (e.g. [1, 1, 0, 1]) -> maps cleanly to lhs [1, 0, 1].
        let mapped = search_compatible_live_state_for_lhs(
            &lhs,
            &rhs,
            &iface,
            &[1, 1, 0, 1],
            ProofBudget::default(),
        )
        .expect("consistent live retiming state maps uniquely");
        assert_eq!(mapped, vec![1, 0, 1]);

        let cert = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            lhs.clone(),
            rhs.clone(),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: vec![0, 0, 0],
                rhs_reset_regs: vec![0, 0, 0, 0],
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: mapped,
                    rhs_live_regs: vec![1, 1, 0, 1],
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            cert.outcome,
            ProofOutcome::ProvenSequential { .. }
        ));
        let (rechecked, _, _, _) = check_equivalence_certificate(&cert, ProofBudget::default());
        assert_eq!(rechecked, cert.outcome);

        // Unmappable live state (d0 = 1, d1 = 0) has no bisimilar lhs state.
        assert!(
            search_compatible_live_state_for_lhs(
                &lhs,
                &rhs,
                &iface,
                &[1, 0, 0, 0],
                ProofBudget::default(),
            )
            .is_none()
        );
        let bad_live_cert = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: vec![0, 0, 0],
                rhs_reset_regs: vec![0, 0, 0, 0],
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 0, 0],
                    rhs_live_regs: vec![1, 0, 0, 0],
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            bad_live_cert.outcome,
            ProofOutcome::Refuted {
                phase: ProofPhase::LiveStateBisimulation,
                ..
            }
        ));
    }

    #[test]
    fn tph_edge_shift_equivalence_and_phase_shift_refutation() {
        // Under TicksPerHop (all edges hops >= 1):
        // Circuit A: BoundaryIn(0) --(1)--> Split0 --(2)--> Split1 --(1)--> BoundaryOut(0) [total latency 4 ticks, 4 edge regs]
        // Circuit B: BoundaryIn(0) --(1)--> Split0 --(1)--> Delay@0 --(1)--> BoundaryOut(0) [total latency 4 ticks: 3 edge regs + 1 Delay reg]
        let mut tph_edge_pipe = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::TicksPerHop);
        let sp0 = tph_edge_pipe.add_node(Primitive::Split);
        let sp1 = tph_edge_pipe.add_node(Primitive::Split);
        tph_edge_pipe.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp0, port: 0 },
            1,
        );
        tph_edge_pipe.connect_hops(
            SignalSource::NodeOut { node: sp0, port: 0 },
            SignalSink::NodeIn { node: sp1, port: 0 },
            2,
        );
        tph_edge_pipe.connect_hops(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::BoundaryOut(0),
            1,
        );

        let mut dly_pipe = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::TicksPerHop);
        let b_sp = dly_pipe.add_node(Primitive::Split);
        let d0 = dly_pipe.add_node(Primitive::delay_zero());
        dly_pipe.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: b_sp,
                port: 0,
            },
            1,
        );
        dly_pipe.connect_hops(
            SignalSource::NodeOut {
                node: b_sp,
                port: 0,
            },
            SignalSink::NodeIn { node: d0, port: 0 },
            1,
        );
        dly_pipe.connect_hops(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::BoundaryOut(0),
            1,
        );

        // Drive both pipelines through 2 non-zero ticks to obtain reachable live states with active pipeline regs.
        let c_a = tph_edge_pipe.compile().unwrap();
        let c_b = dly_pipe.compile().unwrap();
        let mut s_a = ScalarState::new(&c_a);
        let mut s_b = ScalarState::new(&c_b);
        let mut out = [0u64; 1];
        for inp in [1u64, 0, 1] {
            s_a.step(&c_a, &[inp], &mut out).unwrap();
            s_b.step(&c_b, &[inp], &mut out).unwrap();
        }
        let live_lhs = s_a.registers().to_vec();
        let live_rhs = s_b.registers().to_vec();
        assert_eq!(live_lhs.len(), 4);
        assert_eq!(live_rhs.len(), 4);

        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let cert_tph = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::TicksPerHop,
            tph_edge_pipe.clone(),
            dly_pipe.clone(),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: vec![0, 0, 0, 0],
                rhs_reset_regs: vec![0, 0, 0, 0],
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: live_lhs,
                    rhs_live_regs: live_rhs,
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            cert_tph.outcome,
            ProofOutcome::ProvenSequential { .. }
        ));

        // 1-tick phase shift (same autonomous orbit {0, 1} shifted by 1 tick):
        // Reset state 0 -> 1 -> 0 vs 1 -> 0 -> 1 must be REFUTED at tick 0!
        let mut ring_zero = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let d_a = ring_zero.add_node(Primitive::delay_zero());
        let d_const = ring_zero.add_node(Primitive::Delay { init: 1 });
        let sp_const = ring_zero.add_node(Primitive::Split);
        let add_a = ring_zero.add_node(Primitive::Add);
        let sp_out_a = ring_zero.add_node(Primitive::Split);
        ring_zero.connect(
            SignalSource::NodeOut {
                node: d_const,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_const,
                port: 0,
            },
        );
        ring_zero.connect(
            SignalSource::NodeOut {
                node: sp_const,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_const,
                port: 0,
            },
        );
        ring_zero.connect(
            SignalSource::NodeOut { node: d_a, port: 0 },
            SignalSink::NodeIn {
                node: add_a,
                port: 0,
            },
        );
        ring_zero.connect(
            SignalSource::NodeOut {
                node: sp_const,
                port: 1,
            },
            SignalSink::NodeIn {
                node: add_a,
                port: 1,
            },
        );
        ring_zero.connect(
            SignalSource::NodeOut {
                node: add_a,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_out_a,
                port: 0,
            },
        );
        ring_zero.connect(
            SignalSource::NodeOut {
                node: sp_out_a,
                port: 0,
            },
            SignalSink::NodeIn { node: d_a, port: 0 },
        );
        ring_zero.connect(
            SignalSource::NodeOut {
                node: sp_out_a,
                port: 1,
            },
            SignalSink::BoundaryOut(0),
        );

        // Rebuild identical ring with initial register = 1 (1-tick phase shift on identical orbit).
        let ring_one = {
            let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
            let d_a = c.add_node(Primitive::Delay { init: 1 });
            let d_const = c.add_node(Primitive::Delay { init: 1 });
            let sp_const = c.add_node(Primitive::Split);
            let add_a = c.add_node(Primitive::Add);
            let sp_out_a = c.add_node(Primitive::Split);
            c.connect(
                SignalSource::NodeOut {
                    node: d_const,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: sp_const,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_const,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: d_const,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut { node: d_a, port: 0 },
                SignalSink::NodeIn {
                    node: add_a,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_const,
                    port: 1,
                },
                SignalSink::NodeIn {
                    node: add_a,
                    port: 1,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: add_a,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: sp_out_a,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_out_a,
                    port: 0,
                },
                SignalSink::NodeIn { node: d_a, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_out_a,
                    port: 1,
                },
                SignalSink::BoundaryOut(0),
            );
            c
        };

        let reset_a = extract_reset_registers(&ring_zero).unwrap();
        let reset_b = extract_reset_registers(&ring_one).unwrap();
        let phase_cert = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            ring_zero,
            ring_one,
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: reset_a,
                rhs_reset_regs: reset_b,
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            phase_cert.outcome,
            ProofOutcome::Refuted {
                phase: ProofPhase::ResetBisimulation,
                tick: 0,
                ..
            }
        ));

        // Exhausted proof budget returns Unknown cleanly.
        let tight_budget = ProofBudget {
            max_product_states: 1,
            ..ProofBudget::default()
        };
        let (unknown_out, _, _, _) = check_equivalence_certificate(&cert_tph, tight_budget);
        assert!(matches!(unknown_out, ProofOutcome::Unknown { .. }));
    }
}
