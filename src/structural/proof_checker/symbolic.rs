use super::isomorphism::{isomorphism_work_units, verify_structural_isomorphism_internal};
use super::*;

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

pub(super) fn validate_bijection(
    perm: &[usize],
    expected_len: usize,
    label: &str,
) -> Result<(), String> {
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

pub(super) fn checked_input_space(width: Width, num_inputs: usize) -> Option<usize> {
    let bits = usize::from(width.bits()).checked_mul(num_inputs)?;
    if bits >= usize::BITS as usize {
        return None;
    }
    1usize.checked_shl(bits as u32)
}

pub(super) fn checked_input_space_mixed(input_widths: &[Width]) -> Option<usize> {
    let mut total_bits = 0usize;
    for &w in input_widths {
        total_bits = total_bits.checked_add(usize::from(w.bits()))?;
    }
    if total_bits >= usize::BITS as usize {
        return None;
    }
    1usize.checked_shl(total_bits as u32)
}

pub(super) fn decode_inputs_mixed(mut code: usize, input_widths: &[Width], out: &mut [u64]) {
    for (slot, &w) in out.iter_mut().zip(input_widths) {
        let card = w.cardinality() as usize;
        *slot = (code % card) as u64;
        code /= card;
    }
}

pub(super) fn validate_port_width_compatibility(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    interface: &PortBijectionSpec,
) -> Result<(), String> {
    for (rhs_port, &lhs_port) in interface.in_perm_rhs_to_lhs.iter().enumerate() {
        let rhs_w = rhs_body.input_width(u16::try_from(rhs_port).expect("port fits in u16"));
        let lhs_w = lhs_body.input_width(u16::try_from(lhs_port).expect("port fits in u16"));
        if rhs_w != lhs_w {
            return Err(format!(
                "input port width mismatch: rhs[{rhs_port}] k={} != lhs[{lhs_port}] k={}",
                rhs_w.bits(),
                lhs_w.bits()
            ));
        }
    }
    for (rhs_port, &lhs_port) in interface.out_perm_rhs_to_lhs.iter().enumerate() {
        let rhs_w = rhs_body.output_width(u16::try_from(rhs_port).expect("port fits in u16"));
        let lhs_w = lhs_body.output_width(u16::try_from(lhs_port).expect("port fits in u16"));
        if rhs_w != lhs_w {
            return Err(format!(
                "output port width mismatch: rhs[{rhs_port}] k={} != lhs[{lhs_port}] k={}",
                rhs_w.bits(),
                lhs_w.bits()
            ));
        }
    }
    Ok(())
}

pub(super) fn map_rhs_inputs_to_lhs(
    rhs_inputs: &[u64],
    in_perm_rhs_to_lhs: &[usize],
    lhs_inputs: &mut [u64],
) {
    for (rhs_port, &lhs_port) in in_perm_rhs_to_lhs.iter().enumerate() {
        lhs_inputs[lhs_port] = rhs_inputs[rhs_port];
    }
}

pub(super) fn outputs_match(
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

pub(super) fn check_registers_normalized_per_reg(
    regs: &[u64],
    reg_widths: &[Width],
    label: &str,
) -> Result<(), String> {
    if regs.len() != reg_widths.len() {
        return Err(format!(
            "{label} register vector length {} != expected {}",
            regs.len(),
            reg_widths.len()
        ));
    }
    for (idx, (&v, &rw)) in regs.iter().zip(reg_widths).enumerate() {
        if v != rw.normalize(v) {
            return Err(format!(
                "{label}[{idx}]={v} exceeds bit-width k={}",
                rw.bits()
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
    if let Err(err) = validate_port_width_compatibility(lhs_body, rhs_body, interface) {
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
    for (idx, &prim) in lhs_body.nodes().iter().enumerate() {
        let node_w = lhs_body.node_input_width(NodeId(u32::try_from(idx).expect("fits")));
        if prim != prim.normalized(node_w) {
            return (
                ProofOutcome::Incompatible {
                    detail: format!(
                        "lhs_body node {idx} ({prim:?}) has unmasked state for width k={}",
                        node_w.bits()
                    ),
                },
                0,
                0,
                0,
            );
        }
    }
    for (idx, &prim) in rhs_body.nodes().iter().enumerate() {
        let node_w = rhs_body.node_input_width(NodeId(u32::try_from(idx).expect("fits")));
        if prim != prim.normalized(node_w) {
            return (
                ProofOutcome::Incompatible {
                    detail: format!(
                        "rhs_body node {idx} ({prim:?}) has unmasked state for width k={}",
                        node_w.bits()
                    ),
                },
                0,
                0,
                0,
            );
        }
    }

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
        .zip(compiled_lhs.reg_widths())
        .map(|(&v, &rw)| rw.normalize(v))
        .collect();
    let true_rhs_reset: Vec<u64> = ScalarState::new(&compiled_rhs)
        .registers()
        .iter()
        .zip(compiled_rhs.reg_widths())
        .map(|(&v, &rw)| rw.normalize(v))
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
        if let Err(detail) = check_registers_normalized_per_reg(
            &lp.lhs_live_regs,
            compiled_lhs.reg_widths(),
            &format!("live_pairs[{idx}].lhs_live_regs"),
        ) {
            return (ProofOutcome::Incompatible { detail }, 0, 0, 0);
        }
        if let Err(detail) = check_registers_normalized_per_reg(
            &lp.rhs_live_regs,
            compiled_rhs.reg_widths(),
            &format!("live_pairs[{idx}].rhs_live_regs"),
        ) {
            return (ProofOutcome::Incompatible { detail }, 0, 0, 0);
        }
    }

    let rhs_input_widths = rhs_body.input_widths();
    let Some(total_inputs) = checked_input_space_mixed(&rhs_input_widths) else {
        return (
            ProofOutcome::Unknown {
                reason: format!(
                    "input space for widths {:?} overflows machine usize",
                    rhs_input_widths
                        .iter()
                        .map(|w| w.bits())
                        .collect::<Vec<_>>()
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
            decode_inputs_mixed(code, &rhs_input_widths, &mut rhs_inputs);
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

                decode_inputs_mixed(code, &rhs_input_widths, &mut rhs_inputs);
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
                    .zip(compiled_lhs.reg_widths())
                    .map(|(&v, &rw)| rw.normalize(v))
                    .collect();
                let next_rhs: Vec<u64> = rhs_state
                    .registers()
                    .iter()
                    .zip(compiled_rhs.reg_widths())
                    .map(|(&v, &rw)| rw.normalize(v))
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
