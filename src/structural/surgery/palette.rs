use std::collections::BTreeSet;

use crate::metrics::PaletteCircuit;
use crate::substrate::{
    Circuit, CompiledCircuit, EvalError, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
};

use super::SurgeryError;

/// Isolated runtime state owning one atomic `MacroNode::Call` invocation's private registers.
#[derive(Clone, Debug)]
pub struct MacroCallRuntime {
    /// Index of this `MacroNode::Call` inside `ActivePaletteRuntime::palette_circuit.nodes`.
    pub palette_node_index: usize,
    /// Index of the immutable `MacroDef` in `palette`.
    pub macro_id: usize,
    /// Flat expanded Level-0 `NodeId`s in `EditableCircuit::circuit` corresponding to this call.
    pub expanded_nodes: Vec<NodeId>,
    /// Indices into `EditableCircuit::state.registers()` corresponding 1:1 to `private_state.registers()`.
    pub expanded_register_indices: Vec<usize>,
    /// Precomputed for each output `0..output_arity`: subset of macro `0..input_arity` with comb path.
    output_comb_deps: Vec<Vec<u16>>,
    compiled_body: CompiledCircuit,
    pub(super) private_state: ScalarState,
}

impl MacroCallRuntime {
    /// Snapshot of this call instance's own private registers (`DELAY` + internal `TicksPerHop` edge regs).
    #[must_use]
    pub fn private_registers(&self) -> &[u64] {
        self.private_state.registers()
    }
}

/// Active priced palette execution engine alongside the flat expanded host circuit.
#[derive(Clone, Debug)]
pub struct ActivePaletteRuntime {
    pub(super) palette_circuit: PaletteCircuit,
    pub(super) call_runtimes: Vec<MacroCallRuntime>,
    /// `(palette_node_idx, expanded_reg_idx, value)` for host `MacroNode::Primitive(Delay)` nodes.
    host_delay_regs: Vec<(usize, usize, u64)>,
    /// `(palette_edge_idx, expanded_reg_indices, shift_buffer)` for host `TicksPerHop` edges (`hops > 0`).
    host_tph_edges: Vec<(usize, Vec<usize>, Vec<u64>)>,
    /// Total expanded Level-0 primitives evaluated per tick (never undercharged as 1 eval per macro).
    pub(super) expanded_primitive_count: usize,
    /// Per-macro expanded Level-0 primitive count (`1:1` Option 1 compute metering).
    macro_expanded_node_counts: Vec<usize>,
    /// Cached `L(palette)` bits synchronized with the active palette/library.
    palette_bits: f64,
}

impl ActivePaletteRuntime {
    fn compute_output_comb_deps(body: &Circuit) -> Vec<Vec<u16>> {
        let m = usize::from(body.num_inputs());
        let p = usize::from(body.num_outputs());
        let mut deps = vec![Vec::new(); p];
        for (in_p, slot) in (0..m).enumerate() {
            let _ = slot;
            // BFS purely over combinational paths inside `body` from `BoundaryIn(in_p)`.
            let mut visited_nodes = BTreeSet::new();
            let mut queue = std::collections::VecDeque::new();
            for edge in body.edges() {
                if body.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop
                    && edge.hops > 0
                {
                    continue;
                }
                if edge.src == SignalSource::BoundaryIn(in_p as u16) {
                    match edge.dst {
                        SignalSink::BoundaryOut(out_p) => {
                            if let Some(d) = deps.get_mut(usize::from(out_p)) {
                                d.push(in_p as u16);
                            }
                        }
                        SignalSink::NodeIn { node, .. } => {
                            if !matches!(body.nodes()[node.index()], Primitive::Delay { .. })
                                && visited_nodes.insert(node)
                            {
                                queue.push_back(node);
                            }
                        }
                    }
                }
            }
            while let Some(cur) = queue.pop_front() {
                for edge in body.edges() {
                    if body.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop
                        && edge.hops > 0
                    {
                        continue;
                    }
                    if let SignalSource::NodeOut { node, .. } = edge.src
                        && node == cur
                    {
                        match edge.dst {
                            SignalSink::BoundaryOut(out_p) => {
                                if let Some(d) = deps.get_mut(usize::from(out_p)) {
                                    d.push(in_p as u16);
                                }
                            }
                            SignalSink::NodeIn { node: next_n, .. } => {
                                if !matches!(body.nodes()[next_n.index()], Primitive::Delay { .. })
                                    && visited_nodes.insert(next_n)
                                {
                                    queue.push_back(next_n);
                                }
                            }
                        }
                    }
                }
            }
        }
        for d in &mut deps {
            d.sort_unstable();
            d.dedup();
        }
        deps
    }

    /// Active [`PaletteCircuit`] backing this runtime.
    #[must_use]
    pub const fn palette_circuit(&self) -> &PaletteCircuit {
        &self.palette_circuit
    }

    /// Isolated call runtimes for each active `MacroNode::Call` node.
    #[must_use]
    pub fn call_runtimes(&self) -> &[MacroCallRuntime] {
        &self.call_runtimes
    }

    /// Total expanded Level-0 primitives evaluated per synchronous tick (`1:1` Option 1 metering).
    #[must_use]
    pub const fn expanded_primitive_count(&self) -> usize {
        self.expanded_primitive_count
    }

    /// Expanded Level-0 node count for macro `macro_id`, if present in this runtime's palette.
    #[must_use]
    pub fn expanded_node_count(&self, macro_id: usize) -> Option<usize> {
        self.macro_expanded_node_counts.get(macro_id).copied()
    }

    /// Slice of expanded Level-0 node counts aligned 1:1 with `palette_circuit.palette`.
    #[must_use]
    pub fn macro_expanded_node_counts(&self) -> &[usize] {
        &self.macro_expanded_node_counts
    }

    /// Current cached `L(palette)` description length in bits.
    #[must_use]
    pub const fn palette_bits(&self) -> f64 {
        self.palette_bits
    }

    /// Per-macro active `MacroNode::Call` instance counts aligned with `palette_circuit.palette`.
    #[must_use]
    pub fn active_call_counts(&self) -> Vec<usize> {
        let mut counts = vec![0usize; self.palette_circuit.palette.len()];
        for &mn in &self.palette_circuit.nodes {
            if let crate::metrics::MacroNode::Call { macro_id } = mn
                && let Some(slot) = counts.get_mut(macro_id)
            {
                *slot += 1;
            }
        }
        counts
    }

    /// Updates the cached `L(palette)` description length in bits.
    pub fn set_palette_bits(&mut self, bits: f64) {
        self.palette_bits = bits;
    }

    pub(super) fn build(
        palette_circuit: PaletteCircuit,
        flat_regs: &[u64],
    ) -> Result<Self, SurgeryError> {
        Self::build_with_tax(palette_circuit, flat_regs, true)
    }

    pub(super) fn build_with_tax(
        palette_circuit: PaletteCircuit,
        flat_regs: &[u64],
        split_code_tax: bool,
    ) -> Result<Self, SurgeryError> {
        let expanded = crate::metrics::expand_macros_to_primitives(&palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let expanded_compiled = expanded.compile()?;
        if flat_regs.len() != expanded_compiled.total_registers() {
            return Err(SurgeryError::InvalidNodeMapping);
        }

        let exp_layout = crate::structural::proof_checker::compiled_register_layout(&expanded);
        let mut exp_delay_reg = std::collections::BTreeMap::new();
        let mut exp_edge_reg = std::collections::BTreeMap::new();
        for (reg_idx, origin) in exp_layout.into_iter().enumerate() {
            match origin {
                crate::structural::proof_checker::RegisterOrigin::ExplicitDelay { node } => {
                    exp_delay_reg.insert(node, reg_idx);
                }
                crate::structural::proof_checker::RegisterOrigin::EdgeHopStage {
                    src,
                    dst,
                    stage,
                    ..
                } => {
                    exp_edge_reg.insert((src, dst, stage), reg_idx);
                }
            }
        }

        type CallInExpSinks = Vec<(usize, Vec<Vec<(SignalSink, u16)>>)>;
        let mut call_runtimes = Vec::new();
        let mut host_delay_regs = Vec::new();
        let mut palette_node_to_expanded_prim: Vec<Option<NodeId>> =
            vec![None; palette_circuit.nodes.len()];
        let mut call_in_exp_sinks: CallInExpSinks = Vec::new();
        let mut call_out_exp_srcs: Vec<(usize, Vec<(SignalSource, u16)>)> = Vec::new();

        // Mirror `expand_to_circuit` exact deterministic node allocation order.
        let mut exp_cursor = 0usize;
        for (p_idx, &mnode) in palette_circuit.nodes.iter().enumerate() {
            match mnode {
                crate::metrics::MacroNode::Primitive(prim) => {
                    let exp_id = NodeId(exp_cursor as u32);
                    palette_node_to_expanded_prim[p_idx] = Some(exp_id);
                    if matches!(prim, Primitive::Delay { .. })
                        && let Some(&r_idx) = exp_delay_reg.get(&exp_id)
                    {
                        host_delay_regs.push((p_idx, r_idx, flat_regs[r_idx]));
                    }
                    exp_cursor += 1;
                }
                crate::metrics::MacroNode::Call { macro_id } => {
                    let def = palette_circuit
                        .palette
                        .get(macro_id)
                        .ok_or(SurgeryError::InvalidNodeMapping)?;
                    let body = &def.body;
                    let compiled_body = body.compile()?;
                    let mut private_state = ScalarState::new(&compiled_body);
                    let body_len = body.node_count();
                    let exp_nodes: Vec<NodeId> = (exp_cursor..(exp_cursor + body_len))
                        .map(|i| NodeId(i as u32))
                        .collect();
                    exp_cursor += body_len;

                    let reg_map =
                        crate::structural::proof_checker::map_subcircuit_registers_to_host(
                            body, &expanded, &exp_nodes,
                        )
                        .map_err(|_| SurgeryError::InvalidNodeMapping)?;
                    let priv_regs: Vec<u64> = reg_map
                        .body_reg_to_host_reg
                        .iter()
                        .map(|&r| flat_regs[r])
                        .collect();
                    private_state.set_registers(&compiled_body, &priv_regs)?;

                    let mut in_sinks = vec![Vec::new(); usize::from(def.input_arity)];
                    let mut out_srcs = vec![None; usize::from(def.output_arity)];
                    for e in body.edges() {
                        match (e.src, e.dst) {
                            (SignalSource::BoundaryIn(p), SignalSink::NodeIn { node, port }) => {
                                in_sinks[usize::from(p)].push((
                                    SignalSink::NodeIn {
                                        node: exp_nodes[node.index()],
                                        port,
                                    },
                                    e.hops,
                                ));
                            }
                            (
                                SignalSource::NodeOut { node, port },
                                SignalSink::BoundaryOut(out_p),
                            ) => {
                                out_srcs[usize::from(out_p)] = Some((
                                    SignalSource::NodeOut {
                                        node: exp_nodes[node.index()],
                                        port,
                                    },
                                    e.hops,
                                ));
                            }
                            _ => {}
                        }
                    }
                    call_in_exp_sinks.push((p_idx, in_sinks));
                    call_out_exp_srcs.push((
                        p_idx,
                        out_srcs
                            .into_iter()
                            .map(|opt| opt.ok_or(SurgeryError::InvalidNodeMapping))
                            .collect::<Result<Vec<_>, _>>()?,
                    ));

                    call_runtimes.push(MacroCallRuntime {
                        palette_node_index: p_idx,
                        macro_id,
                        expanded_nodes: exp_nodes,
                        expanded_register_indices: reg_map.body_reg_to_host_reg,
                        output_comb_deps: Self::compute_output_comb_deps(body),
                        compiled_body,
                        private_state,
                    });
                }
            }
        }

        // Map host TicksPerHop edges onto their exact shift-register slots inside `expanded`.
        let mut host_tph_edges = Vec::new();
        if palette_circuit.wire_delay == crate::substrate::WireDelayMode::TicksPerHop {
            for (e_idx, edge) in palette_circuit.edges.iter().enumerate() {
                if edge.hops == 0 {
                    continue;
                }
                let mapped_src = match edge.src {
                    SignalSource::BoundaryIn(p) => SignalSource::BoundaryIn(p),
                    SignalSource::NodeOut { node, port } => {
                        if let Some(exp_n) = palette_node_to_expanded_prim[node.index()] {
                            SignalSource::NodeOut { node: exp_n, port }
                        } else if let Some((_, outs)) = call_out_exp_srcs
                            .iter()
                            .find(|&&(idx, _)| idx == node.index())
                        {
                            outs[usize::from(port)].0
                        } else {
                            return Err(SurgeryError::InvalidNodeMapping);
                        }
                    }
                };
                let mapped_dst = match edge.dst {
                    SignalSink::BoundaryOut(p) => SignalSink::BoundaryOut(p),
                    SignalSink::NodeIn { node, port } => {
                        if let Some(exp_n) = palette_node_to_expanded_prim[node.index()] {
                            SignalSink::NodeIn { node: exp_n, port }
                        } else if let Some((_, ins)) = call_in_exp_sinks
                            .iter()
                            .find(|&&(idx, _)| idx == node.index())
                        {
                            ins[usize::from(port)]
                                .first()
                                .ok_or(SurgeryError::InvalidNodeMapping)?
                                .0
                        } else {
                            return Err(SurgeryError::InvalidNodeMapping);
                        }
                    }
                };
                let mut reg_indices = Vec::with_capacity(usize::from(edge.hops));
                let mut vals = Vec::with_capacity(usize::from(edge.hops));
                for st in 0..edge.hops {
                    let r_idx = *exp_edge_reg
                        .get(&(mapped_src, mapped_dst, st))
                        .ok_or(SurgeryError::InvalidNodeMapping)?;
                    reg_indices.push(r_idx);
                    vals.push(flat_regs[r_idx]);
                }
                host_tph_edges.push((e_idx, reg_indices, vals));
            }
        }

        let macro_expanded_node_counts = palette_circuit
            .palette
            .iter()
            .map(|d| d.body.node_count())
            .collect();
        let palette_bits =
            crate::metrics::palette_description_bits(&palette_circuit.palette, split_code_tax);

        Ok(Self {
            palette_circuit,
            call_runtimes,
            host_delay_regs,
            host_tph_edges,
            expanded_primitive_count: expanded.node_count(),
            macro_expanded_node_counts,
            palette_bits,
        })
    }

    pub(super) fn sync_from_flat_registers(&mut self, flat_regs: &[u64]) -> Result<(), EvalError> {
        for &mut (_, reg_idx, ref mut val) in &mut self.host_delay_regs {
            if let Some(&v) = flat_regs.get(reg_idx) {
                *val = v;
            }
        }
        for &mut (_, ref reg_indices, ref mut buf) in &mut self.host_tph_edges {
            for (dst, &r_idx) in buf.iter_mut().zip(reg_indices) {
                if let Some(&v) = flat_regs.get(r_idx) {
                    *dst = v;
                }
            }
        }
        for call in &mut self.call_runtimes {
            let priv_regs: Vec<u64> = call
                .expanded_register_indices
                .iter()
                .map(|&r_idx| flat_regs.get(r_idx).copied().unwrap_or(0))
                .collect();
            call.private_state
                .set_registers(&call.compiled_body, &priv_regs)?;
        }
        Ok(())
    }

    pub(super) fn collect_flat_registers(&self, total_regs: usize) -> Vec<u64> {
        let mut regs = vec![0u64; total_regs];
        for &(_, reg_idx, val) in &self.host_delay_regs {
            if let Some(slot) = regs.get_mut(reg_idx) {
                *slot = val;
            }
        }
        for (_, reg_indices, buf) in &self.host_tph_edges {
            for (&r_idx, &val) in reg_indices.iter().zip(buf) {
                if let Some(slot) = regs.get_mut(r_idx) {
                    *slot = val;
                }
            }
        }
        for call in &self.call_runtimes {
            for (&exp_r, &priv_v) in call
                .expanded_register_indices
                .iter()
                .zip(call.private_state.registers())
            {
                if let Some(slot) = regs.get_mut(exp_r) {
                    *slot = priv_v;
                }
            }
        }
        regs
    }

    pub(super) fn step_atomic(
        &mut self,
        inputs: &[u64],
        outputs: &mut [u64],
    ) -> Result<(), EvalError> {
        let width = self.palette_circuit.width;
        let num_in = usize::from(self.palette_circuit.num_inputs);
        let num_out = usize::from(self.palette_circuit.num_outputs);
        if inputs.len() != num_in {
            return Err(EvalError::PortSliceMismatch {
                kind: "input",
                expected: num_in,
                actual: inputs.len(),
            });
        }
        if outputs.len() != num_out {
            return Err(EvalError::PortSliceMismatch {
                kind: "output",
                expected: num_out,
                actual: outputs.len(),
            });
        }

        let n_p = self.palette_circuit.nodes.len();
        let mut node_outs: Vec<Vec<Option<u64>>> = self
            .palette_circuit
            .nodes
            .iter()
            .map(|&mnode| {
                let oa = match mnode {
                    crate::metrics::MacroNode::Primitive(p) => usize::from(p.output_arity()),
                    crate::metrics::MacroNode::Call { macro_id } => {
                        usize::from(self.palette_circuit.palette[macro_id].output_arity)
                    }
                };
                vec![None; oa]
            })
            .collect();

        // Map (palette_node_idx, in_port) -> (SignalSource, edge_idx)
        let mut in_edge_lookup: Vec<Vec<Option<(SignalSource, usize)>>> = self
            .palette_circuit
            .nodes
            .iter()
            .map(|&mnode| {
                let ia = match mnode {
                    crate::metrics::MacroNode::Primitive(p) => usize::from(p.input_arity()),
                    crate::metrics::MacroNode::Call { macro_id } => {
                        usize::from(self.palette_circuit.palette[macro_id].input_arity)
                    }
                };
                vec![None; ia]
            })
            .collect();
        let mut out_edge_lookup: Vec<Option<(SignalSource, usize)>> = vec![None; num_out];
        for (e_idx, edge) in self.palette_circuit.edges.iter().enumerate() {
            match edge.dst {
                SignalSink::NodeIn { node, port } => {
                    if let Some(slot) = in_edge_lookup
                        .get_mut(node.index())
                        .and_then(|v| v.get_mut(usize::from(port)))
                    {
                        *slot = Some((edge.src, e_idx));
                    }
                }
                SignalSink::BoundaryOut(p) => {
                    if let Some(slot) = out_edge_lookup.get_mut(usize::from(p)) {
                        *slot = Some((edge.src, e_idx));
                    }
                }
            }
        }

        let mut tph_head_by_edge: Vec<Option<u64>> = vec![None; self.palette_circuit.edges.len()];
        for &(e_idx, _, ref buf) in &self.host_tph_edges {
            if let Some(&head) = buf.last() {
                tph_head_by_edge[e_idx] = Some(head);
            }
        }

        let read_edge_val =
            |src: SignalSource, e_idx: usize, node_outs: &[Vec<Option<u64>>]| -> Option<u64> {
                if let Some(head) = tph_head_by_edge[e_idx] {
                    return Some(head);
                }
                match src {
                    SignalSource::BoundaryIn(p) => {
                        inputs.get(usize::from(p)).map(|&v| width.normalize(v))
                    }
                    SignalSource::NodeOut { node, port } => node_outs
                        .get(node.index())
                        .and_then(|v| v.get(usize::from(port)))
                        .and_then(|o| *o),
                }
            };

        // Snapshot private registers of every call BEFORE any Phase 1/2 preview read.
        let pre_call_regs: Vec<Vec<u64>> = self
            .call_runtimes
            .iter()
            .map(|c| c.private_state.registers().to_vec())
            .collect();
        let mut call_index_by_pnode: Vec<Option<usize>> = vec![None; n_p];
        for (c_idx, call) in self.call_runtimes.iter().enumerate() {
            call_index_by_pnode[call.palette_node_index] = Some(c_idx);
        }

        // Phase 1: emit pure-registered host Delay outputs & pure-registered Call outputs.
        for &(p_idx, _, reg_val) in &self.host_delay_regs {
            node_outs[p_idx][0] = Some(width.normalize(reg_val));
        }
        for (c_idx, call) in self.call_runtimes.iter_mut().enumerate() {
            let p_idx = call.palette_node_index;
            if call.output_comb_deps.iter().any(Vec::is_empty) {
                let dummy_in = vec![0u64; usize::from(call.compiled_body.num_inputs())];
                let mut preview_out = vec![0u64; usize::from(call.compiled_body.num_outputs())];
                call.private_state
                    .set_registers(&call.compiled_body, &pre_call_regs[c_idx])?;
                call.private_state
                    .step(&call.compiled_body, &dummy_in, &mut preview_out)?;
                for (out_p, deps) in call.output_comb_deps.iter().enumerate() {
                    if deps.is_empty() {
                        node_outs[p_idx][out_p] = Some(preview_out[out_p]);
                    }
                }
            }
        }

        // Phase 2: topological combinational evaluation across host primitives & MacroCalls.
        for _ in 0..=n_p {
            let mut progress = false;
            for p_idx in 0..n_p {
                match self.palette_circuit.nodes[p_idx] {
                    crate::metrics::MacroNode::Primitive(Primitive::Delay { .. }) => {}
                    crate::metrics::MacroNode::Primitive(prim) => {
                        if node_outs[p_idx][0].is_some() {
                            continue;
                        }
                        let ia = usize::from(prim.input_arity());
                        let mut in_vals = [0u64; 2];
                        let mut all_ready = true;
                        for (slot_i, in_v) in in_vals.iter_mut().enumerate().take(ia) {
                            let Some(Some((src, e_idx))) =
                                in_edge_lookup.get(p_idx).and_then(|v| v.get(slot_i))
                            else {
                                all_ready = false;
                                break;
                            };
                            let Some(v) = read_edge_val(*src, *e_idx, &node_outs) else {
                                all_ready = false;
                                break;
                            };
                            *in_v = v;
                        }
                        if !all_ready {
                            continue;
                        }
                        match prim {
                            Primitive::Add => {
                                node_outs[p_idx][0] = Some(width.add(in_vals[0], in_vals[1]));
                            }
                            Primitive::Sub => {
                                node_outs[p_idx][0] = Some(width.sub(in_vals[0], in_vals[1]));
                            }
                            Primitive::Mul => {
                                node_outs[p_idx][0] = Some(width.mul(in_vals[0], in_vals[1]));
                            }
                            Primitive::Eqz => {
                                node_outs[p_idx][0] = Some(width.eqz(in_vals[0]));
                            }
                            Primitive::Split => {
                                node_outs[p_idx][0] = Some(width.normalize(in_vals[0]));
                                node_outs[p_idx][1] = Some(width.normalize(in_vals[0]));
                            }
                            Primitive::Trunc { dst_width } | Primitive::Ext { dst_width } => {
                                node_outs[p_idx][0] = Some(dst_width.normalize(in_vals[0]));
                            }
                            Primitive::Delay { .. } => unreachable!(),
                        }
                        progress = true;
                    }
                    crate::metrics::MacroNode::Call { .. } => {
                        let c_idx = call_index_by_pnode[p_idx].expect("call index valid");
                        let call = &mut self.call_runtimes[c_idx];
                        if node_outs[p_idx].iter().all(Option::is_some) {
                            continue;
                        }
                        let m = usize::from(call.compiled_body.num_inputs());
                        let p = usize::from(call.compiled_body.num_outputs());
                        let mut maybe_inputs: Vec<Option<u64>> = Vec::with_capacity(m);
                        for slot_i in 0..m {
                            let val = in_edge_lookup
                                .get(p_idx)
                                .and_then(|v| v.get(slot_i))
                                .and_then(|&opt| opt)
                                .and_then(|(src, e_idx)| read_edge_val(src, e_idx, &node_outs));
                            maybe_inputs.push(val);
                        }
                        for out_p in 0..p {
                            if node_outs[p_idx][out_p].is_some() {
                                continue;
                            }
                            let deps_ready = call.output_comb_deps[out_p]
                                .iter()
                                .all(|&in_i| maybe_inputs[usize::from(in_i)].is_some());
                            if deps_ready {
                                let preview_in: Vec<u64> =
                                    maybe_inputs.iter().map(|opt| opt.unwrap_or(0)).collect();
                                let mut preview_out = vec![0u64; p];
                                call.private_state
                                    .set_registers(&call.compiled_body, &pre_call_regs[c_idx])?;
                                call.private_state.step(
                                    &call.compiled_body,
                                    &preview_in,
                                    &mut preview_out,
                                )?;
                                node_outs[p_idx][out_p] = Some(preview_out[out_p]);
                                progress = true;
                            }
                        }
                    }
                }
            }
            if !progress {
                break;
            }
        }

        // Phase 3a: write boundary outputs.
        for (out_p, out_slot) in outputs.iter_mut().enumerate().take(num_out) {
            if let Some((src, e_idx)) = out_edge_lookup[out_p] {
                *out_slot = read_edge_val(src, e_idx, &node_outs).unwrap_or(0);
            } else {
                *out_slot = 0;
            }
        }

        // Helper for reading raw (pre-edge-shift!) signal value feeding an edge's `src`.
        let raw_source_val = |src: SignalSource, node_outs: &[Vec<Option<u64>>]| -> u64 {
            match src {
                SignalSource::BoundaryIn(p) => inputs
                    .get(usize::from(p))
                    .map_or(0, |&v| width.normalize(v)),
                SignalSource::NodeOut { node, port } => node_outs
                    .get(node.index())
                    .and_then(|v| v.get(usize::from(port)))
                    .and_then(|&o| o)
                    .unwrap_or(0),
            }
        };

        // Phase 3b: latch host Delays, host TicksPerHop edges, and every MacroCallRuntime privately.
        for &mut (p_idx, _, ref mut val) in &mut self.host_delay_regs {
            if let Some(Some((src, e_idx))) = in_edge_lookup.get(p_idx).and_then(|v| v.first()) {
                *val = read_edge_val(*src, *e_idx, &node_outs).unwrap_or(0);
            }
        }
        for &mut (e_idx, _, ref mut buf) in &mut self.host_tph_edges {
            let incoming = raw_source_val(self.palette_circuit.edges[e_idx].src, &node_outs);
            if !buf.is_empty() {
                buf.rotate_right(1);
                buf[0] = incoming;
            }
        }
        for (c_idx, call) in self.call_runtimes.iter_mut().enumerate() {
            let p_idx = call.palette_node_index;
            let m = usize::from(call.compiled_body.num_inputs());
            let p = usize::from(call.compiled_body.num_outputs());
            let mut call_in = vec![0u64; m];
            for (slot_i, in_dst) in call_in.iter_mut().enumerate().take(m) {
                if let Some(Some((src, e_idx))) =
                    in_edge_lookup.get(p_idx).and_then(|v| v.get(slot_i))
                {
                    *in_dst = read_edge_val(*src, *e_idx, &node_outs).unwrap_or(0);
                }
            }
            let mut call_out = vec![0u64; p];
            call.private_state
                .set_registers(&call.compiled_body, &pre_call_regs[c_idx])?;
            call.private_state
                .step(&call.compiled_body, &call_in, &mut call_out)?;
        }
        Ok(())
    }
}
