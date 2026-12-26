use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::baselines::DEFAULT_MAX_CERTIFY_JOINT_STEPS;
use crate::structural::graph_edit::{cone_channel_mask, source_has_cycle};
use crate::structural::sensitivity::{ComparatorTarget, EXACT_SENSITIVITY_MAX_BITS};
use crate::substrate::{
    Circuit, CompiledCircuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
    WireDelayMode,
};

use super::SurgeryEvalAudit;
use super::cones::port_upstream_cone_and_edges;
use super::editable::edge_register_bases;
use super::rewire::node_out_bases;

pub(super) fn detect_fixed_point_const_loops(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    audit: &mut SurgeryEvalAudit,
) -> BTreeMap<NodeId, u64> {
    let mut result = BTreeMap::new();
    let node_count = circuit.node_count();
    let wires = state.wire_values();
    let out_bases = node_out_bases(circuit);

    // 1. Canonical 2-node closed ConstLoop(c): Delay{init: c} <-> Split holding `c`.
    let mut inputs_of: Vec<Vec<SignalSource>> = vec![Vec::new(); node_count];
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node: dst, .. } = edge.dst
            && dst.index() < node_count
        {
            inputs_of[dst.index()].push(edge.src);
        }
    }
    let mut delay_reg_of = vec![None; node_count];
    let mut next_r = 0usize;
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        if prim.is_stateful() {
            delay_reg_of[idx] = Some(next_r);
            next_r += 1;
        }
    }
    for (d_idx, prim) in circuit.nodes().iter().enumerate() {
        let node_w =
            circuit.node_input_width(NodeId(u32::try_from(d_idx).expect("node index fits")));
        if let Primitive::Delay { init } = *prim
            && let [SignalSource::NodeOut { node: sp, .. }] = inputs_of[d_idx].as_slice()
            && circuit.nodes().get(sp.index()) == Some(&Primitive::Split)
            && let [SignalSource::NodeOut { node: d_back, .. }] = inputs_of[sp.index()].as_slice()
            && d_back.index() == d_idx
            && let Some(reg_idx) = delay_reg_of[d_idx]
            && state.registers().get(reg_idx).copied() == Some(node_w.normalize(init))
        {
            let c = node_w.normalize(init);
            result.insert(NodeId(u32::try_from(d_idx).expect("fits")), c);
            result.insert(*sp, c);
        }
    }

    // 2. Closed autonomous subgraphs with 0 BoundaryIn inputs whose live registers are a
    // step-1 fixed point (handles TicksPerHop `materialize_const_loop` and settled constants).
    let mut zero_in_probe = state.clone();
    let zeros_in = vec![0u64; usize::from(compiled.num_inputs())];
    let mut dummy_out = vec![0u64; usize::from(compiled.num_outputs())];
    if !audit.try_reserve_replay(node_count as u64) {
        return result;
    }
    if zero_in_probe
        .step(compiled, &zeros_in, &mut dummy_out)
        .is_ok()
    {
        // Identify nodes with zero BoundaryIn paths AND zero changing registers in their upstream cone.
        let mut has_boundary_in = vec![false; node_count];
        let mut stack = Vec::new();
        for (idx, ins) in inputs_of.iter().enumerate() {
            if ins.iter().any(|s| matches!(s, SignalSource::BoundaryIn(_))) {
                has_boundary_in[idx] = true;
                stack.push(NodeId(u32::try_from(idx).expect("fits")));
            }
        }
        // Any explicit Delay or TicksPerHop edge whose register changed on `step` is not fixed.
        let pre_regs = state.registers();
        let post_regs = zero_in_probe.registers();
        for (idx, reg_opt) in delay_reg_of.iter().enumerate() {
            if let Some(r) = reg_opt
                && pre_regs.get(*r) != post_regs.get(*r)
                && !has_boundary_in[idx]
            {
                has_boundary_in[idx] = true;
                stack.push(NodeId(u32::try_from(idx).expect("fits")));
            }
        }
        if circuit.wire_delay() == WireDelayMode::TicksPerHop {
            let bases = edge_register_bases(circuit, compiled.explicit_delay_count());
            for (e_idx, edge) in circuit.edges().iter().enumerate() {
                let base = bases[e_idx];
                let changed = (0..usize::from(edge.hops))
                    .any(|s| pre_regs.get(base + s) != post_regs.get(base + s));
                if changed
                    && let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst.index() < node_count
                    && !has_boundary_in[dst.index()]
                {
                    has_boundary_in[dst.index()] = true;
                    stack.push(dst);
                }
            }
        }
        while let Some(n) = stack.pop() {
            for edge in circuit.edges() {
                if let SignalSource::NodeOut { node: src, .. } = edge.src
                    && src == n
                    && let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst.index() < node_count
                    && !has_boundary_in[dst.index()]
                {
                    has_boundary_in[dst.index()] = true;
                    stack.push(dst);
                }
            }
        }
        // Any node with !has_boundary_in[idx] and valid current wire output is fixed-point constant.
        if !wires.is_empty() {
            let probe_wires = zero_in_probe.wire_values();
            for (idx, &flag) in has_boundary_in.iter().enumerate() {
                let nid = NodeId(u32::try_from(idx).expect("fits"));
                if !flag
                    && let Some(&w) = out_bases.get(idx)
                    && w < probe_wires.len()
                {
                    result.entry(nid).or_insert_with(|| {
                        circuit.node_output_width(nid).normalize(probe_wires[w])
                    });
                }
            }
        }
    }

    result
}

pub(super) fn certify_combinational_passthrough(
    circuit: &Circuit,
    v: NodeId,
    x: SignalSource,
    excised_set: &BTreeSet<NodeId>,
    const_loops: &BTreeMap<NodeId, u64>,
) -> Option<bool> {
    let width = circuit.width();
    let k = width.bits();
    if k > EXACT_SENSITIVITY_MAX_BITS {
        return None;
    }
    let node_count = circuit.node_count();
    let mut node_inputs: Vec<Vec<SignalSource>> = vec![Vec::new(); node_count];
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        node_inputs[idx].resize(usize::from(prim.input_arity()), SignalSource::BoundaryIn(0));
    }
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node, port } = edge.dst
            && node.index() < node_count
            && usize::from(port) < node_inputs[node.index()].len()
        {
            node_inputs[node.index()][usize::from(port)] = edge.src;
        }
    }

    let collect_comb_ancestors = |start: SignalSource| -> BTreeSet<SignalSource> {
        let mut anc = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(src) = stack.pop() {
            if !anc.insert(src) {
                continue;
            }
            if let SignalSource::NodeOut { node, .. } = src {
                if const_loops.contains_key(&node) {
                    continue;
                }
                if !circuit.nodes()[node.index()].is_stateful() {
                    for &inp in &node_inputs[node.index()] {
                        stack.push(inp);
                    }
                }
            }
        }
        anc
    };

    let anc_x = collect_comb_ancestors(x);
    let mut anc_s_other = BTreeSet::new();
    for &s_node in excised_set {
        if const_loops.contains_key(&s_node) {
            continue;
        }
        for &inp in &node_inputs[s_node.index()] {
            let in_s =
                matches!(inp, SignalSource::NodeOut { node, .. } if excised_set.contains(&node));
            if !in_s && inp != x {
                anc_s_other.extend(collect_comb_ancestors(inp));
            }
        }
    }
    let shared_roots: BTreeSet<SignalSource> = anc_x.intersection(&anc_s_other).copied().collect();

    // Canonicalize Split sources when building the symbolic DAG.
    let mut free_var_index: BTreeMap<SignalSource, usize> = BTreeMap::new();
    let mut memo_roots_check = vec![None; node_count];

    fn has_shared_ancestor(
        src: SignalSource,
        node_inputs: &[Vec<SignalSource>],
        const_loops: &BTreeMap<NodeId, u64>,
        shared_roots: &BTreeSet<SignalSource>,
        circuit: &Circuit,
        memo: &mut [Option<bool>],
    ) -> bool {
        if shared_roots.contains(&src) {
            return true;
        }
        let SignalSource::NodeOut { node, .. } = src else {
            return false;
        };
        if const_loops.contains_key(&node) || circuit.nodes()[node.index()].is_stateful() {
            return false;
        }
        if let Some(cached) = memo[node.index()] {
            return cached;
        }
        memo[node.index()] = Some(false);
        let res = node_inputs[node.index()].iter().any(|&inp| {
            has_shared_ancestor(inp, node_inputs, const_loops, shared_roots, circuit, memo)
        });
        memo[node.index()] = Some(res);
        res
    }

    #[derive(Clone, Debug)]
    enum SymExpr {
        Const(u64),
        Var(usize),
        Eqz(usize, crate::substrate::Width),
        Add(usize, usize, crate::substrate::Width),
        Sub(usize, usize, crate::substrate::Width),
        Mul(usize, usize, crate::substrate::Width),
        Trunc(usize, crate::substrate::Width),
        Ext(usize, crate::substrate::Width),
    }

    #[allow(clippy::too_many_arguments)]
    fn build_expr(
        src: SignalSource,
        circuit: &Circuit,
        node_inputs: &[Vec<SignalSource>],
        excised_set: &BTreeSet<NodeId>,
        const_loops: &BTreeMap<NodeId, u64>,
        shared_roots: &BTreeSet<SignalSource>,
        memo_shared: &mut [Option<bool>],
        free_var_index: &mut BTreeMap<SignalSource, usize>,
        free_var_widths: &mut Vec<crate::substrate::Width>,
        exprs: &mut Vec<SymExpr>,
        src_cache: &mut BTreeMap<SignalSource, usize>,
    ) -> usize {
        if let Some(&id) = src_cache.get(&src) {
            return id;
        }
        let res = match src {
            SignalSource::BoundaryIn(_) => {
                let var_idx = if let Some(&existing) = free_var_index.get(&src) {
                    existing
                } else {
                    let idx = free_var_widths.len();
                    free_var_index.insert(src, idx);
                    free_var_widths.push(circuit.source_width(src));
                    idx
                };
                let id = exprs.len();
                exprs.push(SymExpr::Var(var_idx));
                id
            }
            SignalSource::NodeOut { node, .. } => {
                if let Some(&c) = const_loops.get(&node) {
                    let id = exprs.len();
                    exprs.push(SymExpr::Const(c));
                    id
                } else if circuit.nodes()[node.index()] == Primitive::Split {
                    let inp = node_inputs[node.index()][0];
                    build_expr(
                        inp,
                        circuit,
                        node_inputs,
                        excised_set,
                        const_loops,
                        shared_roots,
                        memo_shared,
                        free_var_index,
                        free_var_widths,
                        exprs,
                        src_cache,
                    )
                } else if circuit.nodes()[node.index()].is_stateful() {
                    let canon = SignalSource::NodeOut { node, port: 0 };
                    let var_idx = if let Some(&existing) = free_var_index.get(&canon) {
                        existing
                    } else {
                        let idx = free_var_widths.len();
                        free_var_index.insert(canon, idx);
                        free_var_widths.push(circuit.source_width(canon));
                        idx
                    };
                    let id = exprs.len();
                    exprs.push(SymExpr::Var(var_idx));
                    id
                } else {
                    let in_s = excised_set.contains(&node);
                    let expand_for_shared = !shared_roots.contains(&src)
                        && has_shared_ancestor(
                            src,
                            node_inputs,
                            const_loops,
                            shared_roots,
                            circuit,
                            memo_shared,
                        );
                    if !in_s && !expand_for_shared {
                        let canon = SignalSource::NodeOut { node, port: 0 };
                        let var_idx = if let Some(&existing) = free_var_index.get(&canon) {
                            existing
                        } else {
                            let idx = free_var_widths.len();
                            free_var_index.insert(canon, idx);
                            free_var_widths.push(circuit.source_width(canon));
                            idx
                        };
                        let id = exprs.len();
                        exprs.push(SymExpr::Var(var_idx));
                        id
                    } else {
                        let ins = &node_inputs[node.index()];
                        let prim = circuit.nodes()[node.index()];
                        let node_w = circuit.node_input_width(node);
                        match prim {
                            Primitive::Eqz => {
                                let a = build_expr(
                                    ins[0],
                                    circuit,
                                    node_inputs,
                                    excised_set,
                                    const_loops,
                                    shared_roots,
                                    memo_shared,
                                    free_var_index,
                                    free_var_widths,
                                    exprs,
                                    src_cache,
                                );
                                let id = exprs.len();
                                exprs.push(SymExpr::Eqz(a, node_w));
                                id
                            }
                            Primitive::Trunc { dst_width } => {
                                let a = build_expr(
                                    ins[0],
                                    circuit,
                                    node_inputs,
                                    excised_set,
                                    const_loops,
                                    shared_roots,
                                    memo_shared,
                                    free_var_index,
                                    free_var_widths,
                                    exprs,
                                    src_cache,
                                );
                                let id = exprs.len();
                                exprs.push(SymExpr::Trunc(a, dst_width));
                                id
                            }
                            Primitive::Ext { dst_width } => {
                                let a = build_expr(
                                    ins[0],
                                    circuit,
                                    node_inputs,
                                    excised_set,
                                    const_loops,
                                    shared_roots,
                                    memo_shared,
                                    free_var_index,
                                    free_var_widths,
                                    exprs,
                                    src_cache,
                                );
                                let id = exprs.len();
                                exprs.push(SymExpr::Ext(a, dst_width));
                                id
                            }
                            Primitive::Add | Primitive::Sub | Primitive::Mul => {
                                let a = build_expr(
                                    ins[0],
                                    circuit,
                                    node_inputs,
                                    excised_set,
                                    const_loops,
                                    shared_roots,
                                    memo_shared,
                                    free_var_index,
                                    free_var_widths,
                                    exprs,
                                    src_cache,
                                );
                                let b = build_expr(
                                    ins[1],
                                    circuit,
                                    node_inputs,
                                    excised_set,
                                    const_loops,
                                    shared_roots,
                                    memo_shared,
                                    free_var_index,
                                    free_var_widths,
                                    exprs,
                                    src_cache,
                                );
                                let id = exprs.len();
                                let node_expr = match prim {
                                    Primitive::Add => SymExpr::Add(a, b, node_w),
                                    Primitive::Sub => SymExpr::Sub(a, b, node_w),
                                    Primitive::Mul => SymExpr::Mul(a, b, node_w),
                                    _ => unreachable!(),
                                };
                                exprs.push(node_expr);
                                id
                            }
                            Primitive::Split | Primitive::Delay { .. } => unreachable!(),
                        }
                    }
                }
            }
        };
        src_cache.insert(src, res);
        res
    }

    let mut exprs = Vec::new();
    let mut src_cache = BTreeMap::new();
    let mut free_var_widths = Vec::new();
    let v_id = build_expr(
        SignalSource::NodeOut { node: v, port: 0 },
        circuit,
        &node_inputs,
        excised_set,
        const_loops,
        &shared_roots,
        &mut memo_roots_check,
        &mut free_var_index,
        &mut free_var_widths,
        &mut exprs,
        &mut src_cache,
    );
    let x_id = build_expr(
        x,
        circuit,
        &node_inputs,
        excised_set,
        const_loops,
        &shared_roots,
        &mut memo_roots_check,
        &mut free_var_index,
        &mut free_var_widths,
        &mut exprs,
        &mut src_cache,
    );

    let num_vars = free_var_index.len();
    if num_vars > usize::from(EXACT_SENSITIVITY_MAX_BITS) {
        return None;
    }

    let mut total_assignments = 1usize;
    for &vw in &free_var_widths {
        let card = usize::try_from(vw.cardinality()).ok()?;
        total_assignments = total_assignments.checked_mul(card)?;
    }
    let mut var_vals = vec![0u64; num_vars];
    let mut eval_vals = vec![0u64; exprs.len()];

    for assign in 0..total_assignments {
        let mut rem = assign;
        for (slot, &vw) in var_vals.iter_mut().zip(&free_var_widths) {
            let card = vw.cardinality() as usize;
            *slot = (rem % card) as u64;
            rem /= card;
        }
        for (i, expr) in exprs.iter().enumerate() {
            eval_vals[i] = match *expr {
                SymExpr::Const(c) => c,
                SymExpr::Var(vi) => var_vals[vi],
                SymExpr::Eqz(a, w) => w.eqz(eval_vals[a]),
                SymExpr::Add(a, b, w) => w.add(eval_vals[a], eval_vals[b]),
                SymExpr::Sub(a, b, w) => w.sub(eval_vals[a], eval_vals[b]),
                SymExpr::Mul(a, b, w) => w.mul(eval_vals[a], eval_vals[b]),
                SymExpr::Trunc(a, dst_w) | SymExpr::Ext(a, dst_w) => dst_w.normalize(eval_vals[a]),
            };
        }
        if eval_vals[v_id] != eval_vals[x_id] {
            return Some(false);
        }
    }
    Some(true)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn verify_replay_and_comparators(
    orig_circuit: &Circuit,
    orig_compiled: &CompiledCircuit,
    orig_init_regs: &[u64],
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    staged_init_regs: &[u64],
    old_to_new: &[Option<NodeId>],
    comp_targets: &[ComparatorTarget],
    past_inputs: &[Vec<u64>],
    past_predictions: &[Vec<u64>],
    audit: &mut SurgeryEvalAudit,
) -> bool {
    let mut staged_state = ScalarState::new(staged_compiled);
    if staged_state
        .set_registers(staged_compiled, staged_init_regs)
        .is_err()
    {
        return false;
    }
    let surviving_eqz_wires: Vec<(usize, usize)> = if comp_targets.is_empty() {
        Vec::new()
    } else {
        let orig_bases = node_out_bases(orig_circuit);
        let staged_bases = node_out_bases(staged);
        comp_targets
            .iter()
            .filter_map(|target| {
                let mapped_eqz = old_to_new.get(target.eqz_node.index()).copied().flatten()?;
                Some((
                    orig_bases[target.eqz_node.index()],
                    staged_bases[mapped_eqz.index()],
                ))
            })
            .collect()
    };
    let mut orig_probe = if surviving_eqz_wires.is_empty() {
        None
    } else {
        let mut st = ScalarState::new(orig_compiled);
        if st.set_registers(orig_compiled, orig_init_regs).is_err() {
            return false;
        }
        Some(st)
    };
    let mut orig_pred = vec![0u64; usize::from(orig_circuit.num_outputs())];
    let mut staged_pred = vec![0u64; usize::from(staged.num_outputs())];
    let orig_nodes = orig_circuit.node_count() as u64;
    let staged_nodes = staged.node_count() as u64;
    let _eval_clock = crate::structural::phase_clock::enter_node_eval();
    for (frame_idx, input_frame) in past_inputs.iter().enumerate() {
        let step_evals =
            staged_nodes.saturating_add(if orig_probe.is_some() { orig_nodes } else { 0 });
        if !audit.try_reserve_replay(step_evals) {
            return false;
        }
        if staged_state
            .step(staged_compiled, input_frame, &mut staged_pred)
            .is_err()
        {
            return false;
        }
        if frame_idx < past_predictions.len() && staged_pred != past_predictions[frame_idx] {
            return false;
        }
        if let Some(ref mut orig_st) = orig_probe {
            if orig_st
                .step(orig_compiled, input_frame, &mut orig_pred)
                .is_err()
            {
                return false;
            }
            for &(orig_wire, staged_wire) in &surviving_eqz_wires {
                if staged_state.wire_values()[staged_wire] != orig_st.wire_values()[orig_wire] {
                    return false;
                }
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub(super) fn certify_bounded_joint_state_equivalence(
    orig_circuit: &Circuit,
    orig_compiled: &CompiledCircuit,
    orig_init_regs: &[u64],
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    staged_init_regs: &[u64],
    old_to_new: &[Option<NodeId>],
    comp_targets: &[ComparatorTarget],
    audit: &mut SurgeryEvalAudit,
) -> bool {
    let num_in = usize::from(orig_circuit.num_inputs());

    let mut active_in_channels = Vec::new();
    for ch in 0..num_in {
        let src = SignalSource::BoundaryIn(u16::try_from(ch).expect("fits"));
        let used_orig = circuit_uses_boundary_in(orig_circuit, src);
        let used_staged = circuit_uses_boundary_in(staged, src);
        if used_orig || used_staged {
            let ch_w = orig_circuit.input_width(u16::try_from(ch).expect("fits"));
            if ch_w.bits() > EXACT_SENSITIVITY_MAX_BITS {
                return false;
            }
            active_in_channels.push((ch, 1usize << ch_w.bits()));
        }
    }

    if active_in_channels.len() > usize::from(EXACT_SENSITIVITY_MAX_BITS) {
        return false;
    }
    let mut total_in_combos = 1usize;
    for &(_, card) in &active_in_channels {
        let Some(next) = total_in_combos.checked_mul(card) else {
            return false;
        };
        total_in_combos = next;
    }
    if total_in_combos > 64 {
        return false;
    }

    let surviving_eqz_wires: Vec<(usize, usize)> = if comp_targets.is_empty() {
        Vec::new()
    } else {
        let orig_bases = node_out_bases(orig_circuit);
        let staged_bases = node_out_bases(staged);
        comp_targets
            .iter()
            .filter_map(|target| {
                let mapped_eqz = old_to_new.get(target.eqz_node.index()).copied().flatten()?;
                Some((
                    orig_bases[target.eqz_node.index()],
                    staged_bases[mapped_eqz.index()],
                ))
            })
            .collect()
    };

    let mut visited: BTreeSet<(Vec<u64>, Vec<u64>)> = BTreeSet::new();
    let mut queue: VecDeque<(Vec<u64>, Vec<u64>)> = VecDeque::new();
    let start_key = (orig_init_regs.to_vec(), staged_init_regs.to_vec());
    visited.insert(start_key.clone());
    queue.push_back(start_key);

    let mut orig_state = ScalarState::new(orig_compiled);
    let mut staged_state = ScalarState::new(staged_compiled);
    let mut orig_out = vec![0u64; usize::from(orig_circuit.num_outputs())];
    let mut staged_out = vec![0u64; usize::from(staged.num_outputs())];
    let mut input_buf = vec![0u64; num_in];
    let mut steps = 0usize;

    let orig_nodes = orig_circuit.node_count() as u64;
    let staged_nodes = staged.node_count() as u64;
    let _eval_clock = crate::structural::phase_clock::enter_node_eval();
    while let Some((orig_regs, staged_regs)) = queue.pop_front() {
        for assign in 0..total_in_combos {
            steps += 1;
            if steps > DEFAULT_MAX_CERTIFY_JOINT_STEPS {
                return false;
            }
            input_buf.fill(0);
            let mut rem = assign;
            for &(ch, card) in &active_in_channels {
                input_buf[ch] = (rem % card) as u64;
                rem /= card;
            }
            if orig_state.set_registers(orig_compiled, &orig_regs).is_err()
                || staged_state
                    .set_registers(staged_compiled, &staged_regs)
                    .is_err()
            {
                return false;
            }
            if !audit.try_reserve_replay(orig_nodes.saturating_add(staged_nodes)) {
                return false;
            }
            if orig_state
                .step(orig_compiled, &input_buf, &mut orig_out)
                .is_err()
                || staged_state
                    .step(staged_compiled, &input_buf, &mut staged_out)
                    .is_err()
            {
                return false;
            }
            if orig_out != staged_out {
                return false;
            }
            for &(orig_wire, staged_wire) in &surviving_eqz_wires {
                if staged_state.wire_values()[staged_wire] != orig_state.wire_values()[orig_wire] {
                    return false;
                }
            }
            let next_key = (
                orig_state.registers().to_vec(),
                staged_state.registers().to_vec(),
            );
            if visited.insert(next_key.clone()) {
                queue.push_back(next_key);
            }
        }
    }

    true
}

fn circuit_uses_boundary_in(circuit: &Circuit, target: SignalSource) -> bool {
    let mut live_nodes = BTreeSet::new();
    let mut stack = Vec::new();
    for edge in circuit.edges() {
        if matches!(edge.dst, SignalSink::BoundaryOut(_)) {
            if edge.src == target {
                return true;
            }
            if let SignalSource::NodeOut { node, .. } = edge.src
                && live_nodes.insert(node)
            {
                stack.push(node);
            }
        }
    }
    while let Some(node) = stack.pop() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
            {
                if edge.src == target {
                    return true;
                }
                if let SignalSource::NodeOut { node: src, .. } = edge.src
                    && live_nodes.insert(src)
                {
                    stack.push(src);
                }
            }
        }
    }
    false
}

pub(super) fn align_tph_autonomous_after_prune(
    orig_circuit: &Circuit,
    orig_compiled: &CompiledCircuit,
    orig_regs: &[u64],
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    remapped_regs: &[u64],
    audit: &mut SurgeryEvalAudit,
) -> Option<Vec<u64>> {
    if orig_circuit.wire_delay() != WireDelayMode::TicksPerHop {
        return None;
    }
    let num_outputs = usize::from(orig_circuit.num_outputs());
    let num_inputs = usize::from(orig_circuit.num_inputs());
    let zeros_in = vec![0u64; num_inputs];
    let orig_nodes = orig_circuit.node_count() as u64;
    let staged_nodes = staged.node_count() as u64;

    let mut orig_state = ScalarState::new(orig_compiled);
    orig_state.set_registers(orig_compiled, orig_regs).ok()?;
    let mut orig_seq = vec![Vec::with_capacity(64); num_outputs];
    let mut out_buf = vec![0u64; num_outputs];
    for _ in 0..64 {
        if !audit.try_reserve_replay(orig_nodes) {
            return None;
        }
        orig_state
            .step(orig_compiled, &zeros_in, &mut out_buf)
            .ok()?;
        for (p, &val) in out_buf.iter().enumerate() {
            orig_seq[p].push(val);
        }
    }

    let mut final_regs = remapped_regs.to_vec();
    let mut changed_any = false;

    // Collect delay and edge register indices for staged circuit.
    let mut delay_reg_of = vec![None; staged.node_count()];
    let mut next_d = 0usize;
    for (idx, prim) in staged.nodes().iter().enumerate() {
        if prim.is_stateful() {
            delay_reg_of[idx] = Some(next_d);
            next_d += 1;
        }
    }
    let staged_edge_bases = edge_register_bases(staged, staged_compiled.explicit_delay_count());

    for port in 0..orig_circuit.num_outputs() {
        let p_idx = usize::from(port);
        let Some(orig_driver) = orig_circuit
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(port))
            .map(|e| e.src)
        else {
            continue;
        };
        let Some(staged_driver) = staged
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(port))
            .map(|e| e.src)
        else {
            continue;
        };
        let is_auto = cone_channel_mask(orig_circuit, orig_driver) == 0
            && source_has_cycle(orig_circuit, orig_driver)
            && cone_channel_mask(staged, staged_driver) == 0
            && source_has_cycle(staged, staged_driver);
        if !is_auto {
            continue;
        }

        // Check if already aligned at s = 0.
        let mut check0 = ScalarState::new(staged_compiled);
        check0.set_registers(staged_compiled, &final_regs).ok()?;
        let mut already_ok = true;
        for &exp in &orig_seq[p_idx] {
            if !audit.try_reserve_replay(staged_nodes) {
                return None;
            }
            check0.step(staged_compiled, &zeros_in, &mut out_buf).ok()?;
            if out_buf[p_idx] != exp {
                already_ok = false;
                break;
            }
        }
        if already_ok {
            continue;
        }

        // Collect all register indices inside port's autonomous cone in `staged`.
        let (cone_nodes, cone_edges) = port_upstream_cone_and_edges(staged, port);
        let mut cone_regs = Vec::new();
        for &n in &cone_nodes {
            if let Some(r) = delay_reg_of[n.index()] {
                cone_regs.push(r);
            }
        }
        for (e_idx, edge) in staged.edges().iter().enumerate() {
            if cone_edges.contains(&(edge.src, edge.dst)) {
                let base = staged_edge_bases[e_idx];
                for s in 0..usize::from(edge.hops) {
                    cone_regs.push(base + s);
                }
            }
        }

        // Search shifts s in 1..=128 (starting after flushing at least 1 step so new edges populate).
        let mut probe = ScalarState::new(staged_compiled);
        probe.set_registers(staged_compiled, &final_regs).ok()?;
        let mut reg_history = Vec::with_capacity(192);
        let mut out_history = Vec::with_capacity(192);
        for _ in 0..192 {
            reg_history.push(probe.registers().to_vec());
            if !audit.try_reserve_replay(staged_nodes) {
                return None;
            }
            probe.step(staged_compiled, &zeros_in, &mut out_buf).ok()?;
            out_history.push(out_buf[p_idx]);
        }
        let mut found_s = None;
        for s in 1..=128usize {
            if out_history[s..s + 64] == orig_seq[p_idx][..] {
                found_s = Some(s);
                break;
            }
        }
        if let Some(s) = found_s {
            for r in cone_regs {
                if r < final_regs.len() && r < reg_history[s].len() {
                    final_regs[r] = reg_history[s][r];
                }
            }
            changed_any = true;
        }
    }

    changed_any.then_some(final_regs)
}
