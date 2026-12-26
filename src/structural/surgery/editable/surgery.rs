use super::*;

impl EditableCircuit {
    /// Applies a graph edit and installs the supplied exact old-to-new node mapping.
    ///
    /// The edit is transactional: any compilation or remapping failure leaves this
    /// `EditableCircuit` unchanged. Nodes omitted from the map are treated as new.
    pub fn edit<F>(&mut self, edit: F) -> Result<Vec<Option<NodeId>>, SurgeryError>
    where
        F: FnOnce(&mut Circuit) -> Result<Vec<Option<NodeId>>, SurgeryError>,
    {
        let mut staged = self.circuit.clone();
        let old_to_new = edit(&mut staged)?;
        self.recompile_preserving_state(staged, &old_to_new)?;
        Ok(old_to_new)
    }

    /// Declares `count` action ports before the first tick. No edge or register changes, so the
    /// structure epoch does not advance.
    pub(crate) fn declare_action_ports(&mut self, count: u16) -> Result<(), SurgeryError> {
        let circuit = self.circuit.clone().with_action_outputs(count);
        self.compiled = circuit.compile()?;
        self.circuit = circuit;
        self.lowered = Default::default();
        Ok(())
    }

    /// Recompiles `circuit`, preserving state for each explicitly mapped surviving node and edge.
    pub fn recompile_preserving_state(
        &mut self,
        circuit: Circuit,
        old_to_new_nodes: &[Option<NodeId>],
    ) -> Result<(), SurgeryError> {
        if old_to_new_nodes.len() != self.circuit.node_count() {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        let mut seen = vec![false; circuit.node_count()];
        for &mapped in old_to_new_nodes.iter().flatten() {
            let Some(slot) = seen.get_mut(mapped.index()) else {
                return Err(SurgeryError::InvalidNodeMapping);
            };
            if *slot {
                return Err(SurgeryError::InvalidNodeMapping);
            }
            *slot = true;
        }
        let compiled = circuit.compile()?;
        let register_mapping = register_mapping(
            &self.circuit,
            &circuit,
            &self.compiled,
            &compiled,
            old_to_new_nodes,
        );
        let mut registers = ScalarState::new(&compiled).registers().to_vec();
        for (old, mapped) in register_mapping.iter().enumerate() {
            if let Some(new) = mapped {
                registers[*new] = self.state.registers()[old];
            }
        }
        let mut state = ScalarState::new(&compiled);
        state.set_registers(&compiled, &registers)?;
        let node_mapping: Vec<Option<usize>> = old_to_new_nodes
            .iter()
            .map(|mapped| mapped.map(NodeId::index))
            .collect();
        let economy = self.economy.remap_structure(
            &node_mapping,
            circuit.node_count(),
            &register_mapping,
            compiled.total_registers(),
        )?;

        if self.palette_transfer_enabled {
            let (next_palette, canonical_circuit) =
                self.remap_palette_preserving_transfer(&circuit, old_to_new_nodes, &registers);
            if let Some(canon_circ) = canonical_circuit {
                let canon_compiled = canon_circ.compile()?;
                let canon_reg_map = self::register_mapping(
                    &self.circuit,
                    &canon_circ,
                    &self.compiled,
                    &canon_compiled,
                    old_to_new_nodes,
                );
                let mut canon_regs = ScalarState::new(&canon_compiled).registers().to_vec();
                for (old, mapped) in canon_reg_map.iter().enumerate() {
                    if let Some(new) = mapped {
                        canon_regs[*new] = self.state.registers()[old];
                    }
                }
                let mut canon_state = ScalarState::new(&canon_compiled);
                canon_state.set_registers(&canon_compiled, &canon_regs)?;
                let canon_econ = self.economy.remap_structure(
                    &node_mapping,
                    canon_circ.node_count(),
                    &canon_reg_map,
                    canon_compiled.total_registers(),
                )?;
                let split_tax = canon_econ.config().split_code_tax;
                let rebuilt_rt = next_palette.and_then(|rt| {
                    let mut built = ActivePaletteRuntime::build_with_tax(
                        rt.palette_circuit,
                        &canon_regs,
                        split_tax,
                    )
                    .ok()?;
                    if !self.axiom_library.is_empty() {
                        let pal_bits = self
                            .axiom_library
                            .description_bits_with_tax(split_tax)
                            .unwrap_or_else(|_| built.palette_bits());
                        built.set_palette_bits(pal_bits);
                    }
                    Some(built)
                });
                self.circuit = canon_circ;
                self.compiled = canon_compiled;
                self.state = canon_state;
                self.economy = canon_econ;
                self.palette_runtime = rebuilt_rt;
            } else {
                self.circuit = circuit;
                self.compiled = compiled;
                self.state = state;
                self.economy = economy;
                self.palette_runtime = next_palette;
            }
            self.sync_library_usage_from_runtime(self.current_tick, true);
        } else {
            let next_palette = self.remap_or_retire_palette(&circuit, old_to_new_nodes, &registers);
            self.circuit = circuit;
            self.compiled = compiled;
            self.state = state;
            self.economy = economy;
            self.palette_runtime = next_palette;
        }
        self.structure_changed();
        Ok(())
    }

    pub(super) fn palette_circuit_over_library(&self, pc: &PaletteCircuit) -> PaletteCircuit {
        let mut mapped = pc.clone();
        for mn in &mut mapped.nodes {
            if let MacroNode::Call { macro_id } = mn
                && let Some(def) = pc.palette.get(*macro_id)
                && let Some(lib_idx) = self
                    .axiom_library
                    .entries
                    .iter()
                    .position(|e| &e.def == def)
            {
                *macro_id = lib_idx;
            }
        }
        mapped.palette = self.axiom_library.level0_palette_defs();
        mapped
    }

    pub(super) fn sync_library_usage_from_runtime(
        &mut self,
        effective_tick: u64,
        bump_active_tick: bool,
    ) {
        if !self.palette_transfer_enabled || self.axiom_library.is_empty() {
            return;
        }
        let n = self.axiom_library.entries.len();
        let mut counts = vec![0usize; n];
        if let Some(ref rt) = self.palette_runtime {
            for &mn in &rt.palette_circuit.nodes {
                if let MacroNode::Call { macro_id } = mn
                    && let Some(def) = rt.palette_circuit.palette.get(macro_id)
                {
                    let lib_idx = if self
                        .axiom_library
                        .entries
                        .get(macro_id)
                        .is_some_and(|e| &e.def == def)
                    {
                        Some(macro_id)
                    } else {
                        self.axiom_library
                            .entries
                            .iter()
                            .position(|e| &e.def == def)
                    };
                    if let Some(idx) = lib_idx {
                        counts[idx] += 1;
                    }
                }
            }
        }
        let mut transitively_used = vec![false; n];
        for (idx, count) in counts.iter().copied().enumerate() {
            self.axiom_library.entries[idx].active_call_count = count;
            if count > 0 {
                transitively_used[idx] = true;
            }
        }
        for caller_id in (0..n).rev() {
            if transitively_used[caller_id]
                && let Some(ref hb) = self.axiom_library.entries[caller_id].hierarchical_body
            {
                for &mn in &hb.nodes {
                    if let MacroNode::Call { macro_id: callee } = mn
                        && callee < caller_id
                    {
                        transitively_used[callee] = true;
                    }
                }
            }
        }
        for (idx, entry) in self.axiom_library.entries.iter_mut().enumerate() {
            if transitively_used[idx] {
                if bump_active_tick {
                    entry.last_active_tick = entry.last_active_tick.max(effective_tick);
                }
                entry.idle_since_tick = None;
            } else {
                entry.idle_since_tick.get_or_insert(effective_tick);
            }
        }
    }

    fn remap_palette_preserving_transfer(
        &self,
        next_circuit: &Circuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_regs: &[u64],
    ) -> (Option<ActivePaletteRuntime>, Option<Circuit>) {
        struct IntactCall {
            base: usize,
            body_len: usize,
            macro_id: usize,
            in_sinks: Vec<(NodeId, u8, u16)>,
            out_srcs: Vec<(NodeId, u8, u16)>,
            expected_internal: Vec<Edge>,
        }

        enum ExpToPnode {
            Prim(NodeId),
            Call { pnode: NodeId, call_idx: usize },
        }

        let Some(ref rt) = self.palette_runtime else {
            return (None, None);
        };
        let old_pc = &rt.palette_circuit;
        let use_lib_palette = !self.axiom_library.is_empty();
        let mut intact_calls: Vec<IntactCall> = Vec::new();
        let mut exp_cursor = 0usize;

        for &mnode in &old_pc.nodes {
            match mnode {
                MacroNode::Primitive(_) => {
                    exp_cursor += 1;
                }
                MacroNode::Call { macro_id } => {
                    let Some(def) = old_pc.palette.get(macro_id) else {
                        return (None, None);
                    };
                    let body = &def.body;
                    let body_len = body.node_count();
                    let old_start = exp_cursor;
                    exp_cursor += body_len;

                    let mut new_exp_nodes = Vec::with_capacity(body_len);
                    let mut all_survived = true;
                    for k in 0..body_len {
                        let Some(new_id) = old_to_new_nodes.get(old_start + k).copied().flatten()
                        else {
                            all_survived = false;
                            break;
                        };
                        new_exp_nodes.push(new_id);
                    }
                    if !all_survived || new_exp_nodes.is_empty() {
                        continue;
                    }
                    let base = new_exp_nodes[0].index();
                    if !new_exp_nodes
                        .iter()
                        .enumerate()
                        .all(|(k, nid)| nid.index() == base + k)
                    {
                        continue;
                    }
                    if !(0..body_len)
                        .all(|k| next_circuit.nodes().get(base + k) == Some(&body.nodes()[k]))
                    {
                        continue;
                    }

                    let mut in_sinks: Vec<Option<(NodeId, u8, u16)>> =
                        vec![None; usize::from(def.input_arity)];
                    let mut out_srcs: Vec<Option<(NodeId, u8, u16)>> =
                        vec![None; usize::from(def.output_arity)];
                    let mut expected_internal = Vec::new();
                    let mut passthrough = false;
                    for edge in body.edges() {
                        match (edge.src, edge.dst) {
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                expected_internal.push(Edge {
                                    src: SignalSource::NodeOut {
                                        node: NodeId((base + s.index()) as u32),
                                        port: sp,
                                    },
                                    dst: SignalSink::NodeIn {
                                        node: NodeId((base + d.index()) as u32),
                                        port: dp,
                                    },
                                    hops: edge.hops,
                                });
                            }
                            (
                                SignalSource::BoundaryIn(in_p),
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                in_sinks[usize::from(in_p)] =
                                    Some((NodeId((base + d.index()) as u32), dp, edge.hops));
                            }
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::BoundaryOut(out_p),
                            ) => {
                                out_srcs[usize::from(out_p)] =
                                    Some((NodeId((base + s.index()) as u32), sp, edge.hops));
                            }
                            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                                passthrough = true;
                                break;
                            }
                        }
                    }
                    if passthrough
                        || in_sinks.iter().any(Option::is_none)
                        || out_srcs.iter().any(Option::is_none)
                    {
                        continue;
                    }
                    let in_sinks: Vec<(NodeId, u8, u16)> =
                        in_sinks.into_iter().map(Option::unwrap).collect();
                    let out_srcs: Vec<(NodeId, u8, u16)> =
                        out_srcs.into_iter().map(Option::unwrap).collect();

                    // Verify every internal body edge is untouched and no external edge taps or
                    // injects into non-interface pins of `[base..base + body_len)`.
                    let call_range = base..(base + body_len);
                    let all_internal_present = expected_internal
                        .iter()
                        .all(|exp_e| next_circuit.edges().contains(exp_e));
                    if !all_internal_present {
                        continue;
                    }
                    let mut boundary_intact = true;
                    for edge in next_circuit.edges() {
                        let src_in = matches!(
                            edge.src,
                            SignalSource::NodeOut { node, .. } if call_range.contains(&node.index())
                        );
                        let dst_in = matches!(
                            edge.dst,
                            SignalSink::NodeIn { node, .. } if call_range.contains(&node.index())
                        );
                        if src_in && dst_in {
                            if !expected_internal.contains(edge) {
                                boundary_intact = false;
                                break;
                            }
                        } else if dst_in {
                            let SignalSink::NodeIn { node, port } = edge.dst else {
                                unreachable!();
                            };
                            let matched = in_sinks.iter().any(|&(in_n, in_p, in_hops)| {
                                in_n == node
                                    && in_p == port
                                    && (next_circuit.wire_delay() != WireDelayMode::TicksPerHop
                                        || edge.hops > in_hops.saturating_sub(1))
                            });
                            if !matched {
                                boundary_intact = false;
                                break;
                            }
                        } else if src_in {
                            let SignalSource::NodeOut { node, port } = edge.src else {
                                unreachable!();
                            };
                            let matched = out_srcs.iter().any(|&(out_n, out_p, out_hops)| {
                                out_n == node
                                    && out_p == port
                                    && (next_circuit.wire_delay() != WireDelayMode::TicksPerHop
                                        || edge.hops > out_hops.saturating_sub(1))
                            });
                            if !matched {
                                boundary_intact = false;
                                break;
                            }
                        }
                    }
                    if !boundary_intact {
                        continue;
                    }

                    let resolved_macro_id = if use_lib_palette {
                        if self
                            .axiom_library
                            .entries
                            .get(macro_id)
                            .is_some_and(|e| &e.def == def)
                        {
                            macro_id
                        } else if let Some(idx) = self
                            .axiom_library
                            .entries
                            .iter()
                            .position(|e| &e.def == def)
                        {
                            idx
                        } else {
                            continue;
                        }
                    } else {
                        macro_id
                    };

                    intact_calls.push(IntactCall {
                        base,
                        body_len,
                        macro_id: resolved_macro_id,
                        in_sinks,
                        out_srcs,
                        expected_internal,
                    });
                }
            }
        }

        if intact_calls.is_empty() {
            return (None, None);
        }
        intact_calls.sort_unstable_by_key(|c| c.base);

        let n_next = next_circuit.node_count();
        let mut exp_to_pnode: Vec<Option<ExpToPnode>> = Vec::with_capacity(n_next);
        exp_to_pnode.resize_with(n_next, || None);
        let mut cand_nodes = Vec::new();
        let mut call_cursor = 0usize;
        let mut nid = 0usize;

        while nid < n_next {
            if let Some(call_idx) = (call_cursor < intact_calls.len()
                && intact_calls[call_cursor].base == nid)
                .then_some(call_cursor)
            {
                let call = &intact_calls[call_idx];
                let pnode = NodeId(cand_nodes.len() as u32);
                cand_nodes.push(MacroNode::Call {
                    macro_id: call.macro_id,
                });
                for k in 0..call.body_len {
                    exp_to_pnode[nid + k] = Some(ExpToPnode::Call { pnode, call_idx });
                }
                nid += call.body_len;
                call_cursor += 1;
            } else {
                let pnode = NodeId(cand_nodes.len() as u32);
                cand_nodes.push(MacroNode::Primitive(next_circuit.nodes()[nid]));
                exp_to_pnode[nid] = Some(ExpToPnode::Prim(pnode));
                nid += 1;
            }
        }

        let mut cand_edges = Vec::new();
        for edge in next_circuit.edges() {
            let is_call_internal = match (edge.src, edge.dst) {
                (SignalSource::NodeOut { node: sn, .. }, SignalSink::NodeIn { node: dn, .. }) => {
                    matches!(
                        (exp_to_pnode.get(sn.index()), exp_to_pnode.get(dn.index())),
                        (
                            Some(Some(ExpToPnode::Call { call_idx: c1, .. })),
                            Some(Some(ExpToPnode::Call { call_idx: c2, .. }))
                        ) if c1 == c2
                    ) && intact_calls
                        .iter()
                        .any(|c| c.expected_internal.contains(edge))
                }
                _ => false,
            };
            if is_call_internal {
                continue;
            }

            let (new_src, src_extra_hops) = match edge.src {
                SignalSource::BoundaryIn(p) => (SignalSource::BoundaryIn(p), 0u16),
                SignalSource::NodeOut { node, port } => {
                    let Some(Some(mapped)) = exp_to_pnode.get(node.index()) else {
                        return (None, None);
                    };
                    match mapped {
                        ExpToPnode::Prim(pnode) => {
                            (SignalSource::NodeOut { node: *pnode, port }, 0u16)
                        }
                        ExpToPnode::Call { pnode, call_idx } => {
                            let Some((out_p, &(_, _, out_hops))) = intact_calls[*call_idx]
                                .out_srcs
                                .iter()
                                .enumerate()
                                .find(|&(_, &(on, op, _))| on == node && op == port)
                            else {
                                return (None, None);
                            };
                            (
                                SignalSource::NodeOut {
                                    node: *pnode,
                                    port: out_p as u8,
                                },
                                out_hops,
                            )
                        }
                    }
                }
            };

            let (new_dst, dst_extra_hops) = match edge.dst {
                SignalSink::BoundaryOut(p) => (SignalSink::BoundaryOut(p), 0u16),
                SignalSink::NodeIn { node, port } => {
                    let Some(Some(mapped)) = exp_to_pnode.get(node.index()) else {
                        return (None, None);
                    };
                    match mapped {
                        ExpToPnode::Prim(pnode) => {
                            (SignalSink::NodeIn { node: *pnode, port }, 0u16)
                        }
                        ExpToPnode::Call { pnode, call_idx } => {
                            let Some((in_p, &(_, _, in_hops))) = intact_calls[*call_idx]
                                .in_sinks
                                .iter()
                                .enumerate()
                                .find(|&(_, &(in_n, in_p, _))| in_n == node && in_p == port)
                            else {
                                return (None, None);
                            };
                            (
                                SignalSink::NodeIn {
                                    node: *pnode,
                                    port: in_p as u8,
                                },
                                in_hops,
                            )
                        }
                    }
                }
            };

            let host_hops = match next_circuit.wire_delay() {
                WireDelayMode::Combinational => 0,
                WireDelayMode::TicksPerHop => edge
                    .hops
                    .saturating_sub(src_extra_hops.saturating_sub(1))
                    .saturating_sub(dst_extra_hops.saturating_sub(1))
                    .max(1),
            };
            cand_edges.push(Edge {
                src: new_src,
                dst: new_dst,
                hops: host_hops,
            });
        }

        let palette_defs = if use_lib_palette {
            self.axiom_library.level0_palette_defs()
        } else {
            old_pc.palette.clone()
        };
        let cand_pc = PaletteCircuit {
            width: next_circuit.width(),
            num_inputs: next_circuit.num_inputs(),
            num_outputs: next_circuit.num_outputs(),
            wire_delay: next_circuit.wire_delay(),
            palette: palette_defs,
            nodes: cand_nodes,
            edges: cand_edges,
        };
        let Ok(expanded) = expand_macros_to_primitives(&cand_pc) else {
            return (None, None);
        };
        // A `PaletteCircuit` has no action ports: restore the source circuit's count.
        let expanded = expanded.with_action_outputs(next_circuit.action_output_count());
        let split_tax = self.economy.config().split_code_tax;
        if &expanded == next_circuit {
            let Ok(mut built) = ActivePaletteRuntime::build_with_tax(cand_pc, next_regs, split_tax)
            else {
                return (None, None);
            };
            if use_lib_palette {
                let pal_bits = self
                    .axiom_library
                    .description_bits_with_tax(split_tax)
                    .unwrap_or_else(|_| built.palette_bits());
                built.set_palette_bits(pal_bits);
            }
            return (Some(built), None);
        }
        if circuits_differ_only_in_edge_order(&expanded, next_circuit) {
            let dummy_regs = vec![0u64; expanded.compile().map_or(0, |c| c.total_registers())];
            let Ok(built) = ActivePaletteRuntime::build_with_tax(cand_pc, &dummy_regs, split_tax)
            else {
                return (None, None);
            };
            return (Some(built), Some(expanded));
        }
        (None, None)
    }

    fn remap_or_retire_palette(
        &self,
        next_circuit: &Circuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_regs: &[u64],
    ) -> Option<ActivePaletteRuntime> {
        let rt = self.palette_runtime.as_ref()?;
        let old_pc = &rt.palette_circuit;
        let mut next_nodes = Vec::with_capacity(old_pc.nodes.len());
        let mut kept_old_to_new_pnode: Vec<Option<usize>> = vec![None; old_pc.nodes.len()];
        let mut exp_cursor = 0usize;
        for (p_idx, &mnode) in old_pc.nodes.iter().enumerate() {
            match mnode {
                MacroNode::Primitive(_) => {
                    let old_exp = NodeId(exp_cursor as u32);
                    exp_cursor += 1;
                    if let Some(new_exp) = old_to_new_nodes[old_exp.index()] {
                        kept_old_to_new_pnode[p_idx] = Some(next_nodes.len());
                        next_nodes
                            .push(MacroNode::Primitive(next_circuit.nodes()[new_exp.index()]));
                    }
                }
                MacroNode::Call { macro_id } => {
                    let body = &old_pc.palette[macro_id].body;
                    let body_len = body.node_count();
                    let old_exp_nodes: Vec<NodeId> = (exp_cursor..(exp_cursor + body_len))
                        .map(|i| NodeId(i as u32))
                        .collect();
                    exp_cursor += body_len;

                    // Verify every node in the call survived in identical order with untouched internals.
                    let all_survived = old_exp_nodes
                        .iter()
                        .all(|&n| old_to_new_nodes[n.index()].is_some());
                    if !all_survived {
                        return None;
                    }
                    let new_exp_nodes: Vec<NodeId> = old_exp_nodes
                        .iter()
                        .map(|n| old_to_new_nodes[n.index()].expect("checked"))
                        .collect();
                    let expected_base = new_exp_nodes[0].index();
                    let contiguous = new_exp_nodes
                        .iter()
                        .enumerate()
                        .all(|(k, nid)| nid.index() == expected_base + k);
                    if !contiguous {
                        return None;
                    }
                    let same_prims = old_exp_nodes.iter().zip(&new_exp_nodes).all(|(o, n)| {
                        self.circuit.nodes()[o.index()] == next_circuit.nodes()[n.index()]
                    });
                    if !same_prims {
                        return None;
                    }
                    kept_old_to_new_pnode[p_idx] = Some(next_nodes.len());
                    next_nodes.push(MacroNode::Call { macro_id });
                }
            }
        }
        // If new nodes were appended (sprouted) outside calls, retire cleanly onto flat primitives so
        // `next_circuit` edges stay authoritative; if only excisions occurred outside calls, preserve.
        if next_circuit.node_count() != exp_cursor
            && next_nodes
                .iter()
                .all(|n| !matches!(n, MacroNode::Call { .. }))
        {
            return None;
        }
        let any_calls = next_nodes
            .iter()
            .any(|n| matches!(n, MacroNode::Call { .. }));
        if !any_calls {
            return None;
        }
        let mut next_edges = Vec::new();
        for edge in &old_pc.edges {
            let new_src = match edge.src {
                SignalSource::BoundaryIn(p) => SignalSource::BoundaryIn(p),
                SignalSource::NodeOut { node, port } => {
                    let new_p = kept_old_to_new_pnode.get(node.index()).copied().flatten()?;
                    SignalSource::NodeOut {
                        node: NodeId(new_p as u32),
                        port,
                    }
                }
            };
            let new_dst = match edge.dst {
                SignalSink::BoundaryOut(p) => SignalSink::BoundaryOut(p),
                SignalSink::NodeIn { node, port } => {
                    let new_p = kept_old_to_new_pnode.get(node.index()).copied().flatten()?;
                    SignalSink::NodeIn {
                        node: NodeId(new_p as u32),
                        port,
                    }
                }
            };
            next_edges.push(crate::substrate::Edge {
                src: new_src,
                dst: new_dst,
                hops: edge.hops,
            });
        }
        let cand_pc = PaletteCircuit {
            width: next_circuit.width(),
            num_inputs: next_circuit.num_inputs(),
            num_outputs: next_circuit.num_outputs(),
            wire_delay: next_circuit.wire_delay(),
            palette: old_pc.palette.clone(),
            nodes: next_nodes,
            edges: next_edges,
        };
        let expanded = expand_macros_to_primitives(&cand_pc)
            .map(|c| c.with_action_outputs(next_circuit.action_output_count()));
        if expanded.ok().as_ref() != Some(next_circuit) {
            return None;
        }
        let any_calls = cand_pc
            .nodes
            .iter()
            .any(|n| matches!(n, MacroNode::Call { .. }));
        if !any_calls {
            return None;
        }
        ActivePaletteRuntime::build(cand_pc, next_regs).ok()
    }
}

fn edge_sort_key(e: &Edge) -> (u8, u32, u8, u8, u32, u8, u16) {
    let (sk, sn, sp) = match e.src {
        SignalSource::BoundaryIn(p) => (0, u32::from(p), 0),
        SignalSource::NodeOut { node, port } => (1, node.0, port),
    };
    let (dk, dn, dp) = match e.dst {
        SignalSink::BoundaryOut(p) => (0, u32::from(p), 0),
        SignalSink::NodeIn { node, port } => (1, node.0, port),
    };
    (sk, sn, sp, dk, dn, dp, e.hops)
}

fn circuits_differ_only_in_edge_order(a: &Circuit, b: &Circuit) -> bool {
    if a.width() != b.width()
        || a.num_inputs() != b.num_inputs()
        || a.num_outputs() != b.num_outputs()
        || a.wire_delay() != b.wire_delay()
        || a.nodes() != b.nodes()
        || a.edges().len() != b.edges().len()
    {
        return false;
    }
    let mut ea = a.edges().to_vec();
    let mut eb = b.edges().to_vec();
    ea.sort_unstable_by_key(edge_sort_key);
    eb.sort_unstable_by_key(edge_sort_key);
    ea == eb
}
