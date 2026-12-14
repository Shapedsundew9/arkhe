use super::symbolic::{
    check_registers_normalized_per_reg, compute_io_register_latencies, compute_latency_spec,
    validate_bijection, validate_port_width_compatibility, verify_subcircuit_equivalence,
};
use super::*;

pub(super) fn has_tph_edges(circuit: &Circuit) -> bool {
    circuit.wire_delay() == WireDelayMode::TicksPerHop && circuit.edges().iter().any(|e| e.hops > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IsomorphismBijections {
    pub(super) node_perm_rhs_to_lhs: Vec<usize>,
    pub(super) reg_perm_rhs_to_lhs: Vec<usize>,
}

pub(super) fn sink_slot(dst: SignalSink, num_outputs: usize) -> usize {
    match dst {
        SignalSink::BoundaryOut(o) => usize::from(o),
        SignalSink::NodeIn { node, port } => num_outputs + 2 * node.index() + usize::from(port),
    }
}

pub(super) fn isomorphism_work_units(
    lhs_body: &Circuit,
    rhs_body: &Circuit,
    reg_count: usize,
) -> usize {
    lhs_body
        .node_count()
        .saturating_add(rhs_body.node_count())
        .saturating_add(lhs_body.edges().len())
        .saturating_add(rhs_body.edges().len())
        .saturating_add(reg_count)
        .max(1)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn verify_structural_isomorphism_internal(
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
    validate_port_width_compatibility(lhs_body, rhs_body, interface).map_err(incompat)?;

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
        let l_nid = NodeId(u32::try_from(l_idx).expect("fits"));
        let r_nid = NodeId(u32::try_from(r_idx).expect("fits"));
        let l_prim = lhs_body.nodes()[l_idx];
        let r_prim = rhs_body.nodes()[r_idx];
        let l_w = lhs_body.node_input_width(l_nid);
        let r_w = rhs_body.node_input_width(r_nid);
        if l_prim != r_prim || l_w != r_w || l_prim != l_prim.normalized(l_w) {
            return Err(incompat(format!(
                "primitive/width mismatch at rhs node {r_idx} (k={}) -> lhs node {l_idx} (k={}): {r_prim:?} vs {l_prim:?}",
                r_w.bits(),
                l_w.bits()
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
        check_registers_normalized_per_reg(
            &lp.lhs_live_regs,
            compiled_lhs.reg_widths(),
            &format!("live_pairs[{idx}].lhs_live_regs"),
        )
        .map_err(incompat)?;
        check_registers_normalized_per_reg(
            &lp.rhs_live_regs,
            compiled_rhs.reg_widths(),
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
pub(super) fn find_structural_isomorphism_witness(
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
