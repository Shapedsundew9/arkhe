use super::isomorphism::{
    find_structural_isomorphism_witness, has_tph_edges, isomorphism_work_units,
};
use super::symbolic::{
    checked_input_space, compute_latency_spec, map_rhs_inputs_to_lhs, outputs_match,
    verify_subcircuit_equivalence,
};
use super::*;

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

/// Extracts `subcircuit`'s exact initial reset registers cleanly normalized modulo each register width.
pub fn extract_reset_registers(circuit: &Circuit) -> Result<Vec<u64>, InvariantError> {
    let compiled = circuit.compile()?;
    Ok(ScalarState::new(&compiled)
        .registers()
        .iter()
        .zip(compiled.reg_widths())
        .map(|(&v, &rw)| rw.normalize(v))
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
        if symbolic::check_registers_normalized_per_reg(
            rhs_live_regs,
            compiled_rhs.reg_widths(),
            "rhs_live_regs",
        )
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
    let lhs_input_widths = lhs_body.input_widths();
    let rhs_input_widths = rhs_body.input_widths();
    let Some(total_inputs) = symbolic::checked_input_space_mixed(&lhs_input_widths) else {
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
        .zip(compiled_lhs.reg_widths())
        .map(|(&v, &rw)| rw.normalize(v))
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
            symbolic::decode_inputs_mixed(code, &lhs_input_widths, &mut inputs);
            if lhs_state.set_registers(&compiled_lhs, &cur).is_err()
                || lhs_state.step(&compiled_lhs, &inputs, &mut out).is_err()
            {
                return (None, evals_spent, false);
            }
            let next: Vec<u64> = lhs_state
                .registers()
                .iter()
                .zip(compiled_lhs.reg_widths())
                .map(|(&v, &rw)| rw.normalize(v))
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
        symbolic::decode_inputs_mixed(code, &rhs_input_widths, &mut rhs_inputs);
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
            symbolic::decode_inputs_mixed(code, &rhs_input_widths, &mut rhs_inputs);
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
    let mut body = if host_circuit.is_heterogeneous() {
        let in_widths: Vec<Width> = ordered_inputs
            .iter()
            .map(|&src| host_circuit.source_width(src))
            .collect();
        let out_widths: Vec<Width> = ordered_outputs
            .iter()
            .map(|&(node, port)| host_circuit.source_width(SignalSource::NodeOut { node, port }))
            .collect();
        Circuit::new_heterogeneous(in_widths, out_widths, host_circuit.wire_delay())
    } else {
        Circuit::new(
            host_circuit.width(),
            u16::try_from(ordered_inputs.len()).map_err(|_| "too many inputs".to_owned())?,
            u16::try_from(ordered_outputs.len()).map_err(|_| "too many outputs".to_owned())?,
            host_circuit.wire_delay(),
        )
    };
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
        let s_node = body.add_node_with_width(prim, host_circuit.node_input_width(h_node));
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
    let mut body = if host_circuit.is_heterogeneous() {
        let in_widths: Vec<Width> = input_edges
            .iter()
            .map(|&(src, _)| host_circuit.source_width(src))
            .collect();
        let out_widths: Vec<Width> = output_edges
            .iter()
            .map(|&(src, _)| host_circuit.source_width(src))
            .collect();
        Circuit::new_heterogeneous(in_widths, out_widths, host_circuit.wire_delay())
    } else {
        Circuit::new(
            host_circuit.width(),
            u16::try_from(input_edges.len()).map_err(|_| "too many inputs".to_owned())?,
            u16::try_from(output_edges.len()).map_err(|_| "too many outputs".to_owned())?,
            host_circuit.wire_delay(),
        )
    };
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
        let s_node = body.add_node_with_width(prim, host_circuit.node_input_width(h_node));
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
    let allow_iso = match (est_states, total_inputs) {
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
