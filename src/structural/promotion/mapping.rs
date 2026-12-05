use super::*;

pub(super) fn collect_forward_sinks(
    circuit: &Circuit,
    host_nodes: &[NodeId],
) -> BTreeSet<SignalSink> {
    let mut fwd_nodes: BTreeSet<NodeId> = host_nodes.iter().copied().collect();
    let mut queue: Vec<NodeId> = host_nodes.to_vec();
    let mut reached_sinks: BTreeSet<SignalSink> = BTreeSet::new();
    while let Some(cur) = queue.pop() {
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: s, .. } = edge.src
                && s == cur
            {
                reached_sinks.insert(edge.dst);
                if let SignalSink::NodeIn { node: d, .. } = edge.dst
                    && fwd_nodes.insert(d)
                {
                    queue.push(d);
                }
            }
        }
    }
    reached_sinks
}

pub(super) fn persistent_before_mdl_bits(
    editable: &EditableCircuit,
    pre_circuit: &Circuit,
    split_code_tax: bool,
) -> Result<(f64, f64), String> {
    let lib = editable.axiom_library();
    let pal_bits = lib
        .description_bits_with_tax(split_code_tax)
        .map_err(|e| format!("{e}"))?;
    let aligned_pc = if let Some(pc) = editable.active_palette() {
        let mut pc_to_lib = Vec::with_capacity(pc.palette.len());
        for def in &pc.palette {
            let lib_idx = lib
                .entries
                .iter()
                .position(|e| &e.def == def)
                .ok_or_else(|| "active palette entry missing from AxiomLibrary".to_owned())?;
            pc_to_lib.push(lib_idx);
        }
        let mut mapped = pc.clone();
        for mn in &mut mapped.nodes {
            if let MacroNode::Call { macro_id } = mn {
                *macro_id = *pc_to_lib
                    .get(*macro_id)
                    .ok_or_else(|| "invalid palette macro_id".to_owned())?;
            }
        }
        mapped.palette = lib.level0_palette_defs();
        mapped
    } else {
        PaletteCircuit {
            width: pre_circuit.width(),
            num_inputs: pre_circuit.num_inputs(),
            num_outputs: pre_circuit.num_outputs(),
            wire_delay: pre_circuit.wire_delay(),
            palette: lib.level0_palette_defs(),
            nodes: pre_circuit
                .nodes()
                .iter()
                .copied()
                .map(MacroNode::Primitive)
                .collect(),
            edges: pre_circuit.edges().to_vec(),
        }
    };
    let (_, circ_bits) = palette_circuit_code_bits_with_tax(&aligned_pc, split_code_tax)
        .map_err(|e| format!("{e}"))?;
    Ok((pal_bits, circ_bits))
}

pub(super) fn persistent_after_mdl_bits(
    editable: &EditableCircuit,
    promoted_pc: &PaletteCircuit,
    split_code_tax: bool,
    promotion_tick: u64,
) -> Result<(f64, f64), String> {
    let mut next_lib: AxiomLibrary = editable.axiom_library().clone();
    next_lib.split_code_tax = split_code_tax;
    let mut pc_to_lib = Vec::with_capacity(promoted_pc.palette.len());
    for def in &promoted_pc.palette {
        if let Some(lib_idx) = next_lib.entries.iter().position(|e| &e.def == def) {
            pc_to_lib.push(lib_idx);
        } else {
            let lib_idx = next_lib.entries.len();
            next_lib
                .entries
                .push(AxiomEntry::from_level1(def.clone(), None, promotion_tick));
            pc_to_lib.push(lib_idx);
        }
    }
    let mut aligned_pc = promoted_pc.clone();
    for mn in &mut aligned_pc.nodes {
        if let MacroNode::Call { macro_id } = mn {
            *macro_id = *pc_to_lib
                .get(*macro_id)
                .ok_or_else(|| "invalid promoted macro_id".to_owned())?;
        }
    }
    aligned_pc.palette = next_lib.level0_palette_defs();
    let pal_bits = next_lib
        .description_bits_with_tax(split_code_tax)
        .map_err(|e| format!("{e}"))?;
    let (_, circ_bits) = palette_circuit_code_bits_with_tax(&aligned_pc, split_code_tax)
        .map_err(|e| format!("{e}"))?;
    Ok((pal_bits, circ_bits))
}

pub(super) fn persistent_after_hierarchical_mdl_bits(
    editable: &EditableCircuit,
    promoted_pc: &PaletteCircuit,
    new_macro_def: &MacroDef,
    hierarchical_body: &HierarchicalMacroBody,
    split_code_tax: bool,
    promotion_tick: u64,
) -> Result<(f64, f64), String> {
    let mut next_lib: AxiomLibrary = editable.axiom_library().clone();
    next_lib.split_code_tax = split_code_tax;
    let caller_id = next_lib
        .push_verified_hierarchical(
            new_macro_def.name.clone(),
            new_macro_def.body.width(),
            new_macro_def.input_arity,
            new_macro_def.output_arity,
            new_macro_def.wire_delay,
            hierarchical_body.nodes.clone(),
            hierarchical_body.edges.clone(),
            None,
            promotion_tick,
        )
        .map_err(|e| format!("{e}"))?;
    if next_lib.entries[caller_id].def != *new_macro_def {
        return Err("hierarchical macro def disagrees with AxiomLibrary expansion".to_owned());
    }
    next_lib.validate_acyclic().map_err(|e| format!("{e}"))?;
    let mut pc_to_lib = Vec::with_capacity(promoted_pc.palette.len());
    for (pc_idx, def) in promoted_pc.palette.iter().enumerate() {
        if next_lib.entries.get(pc_idx).is_some_and(|e| &e.def == def) {
            pc_to_lib.push(pc_idx);
        } else if let Some(lib_idx) = next_lib.entries.iter().position(|e| &e.def == def) {
            pc_to_lib.push(lib_idx);
        } else {
            return Err("promoted palette entry missing from hierarchical AxiomLibrary".to_owned());
        }
    }
    let mut aligned_pc = promoted_pc.clone();
    for mn in &mut aligned_pc.nodes {
        if let MacroNode::Call { macro_id } = mn {
            *macro_id = *pc_to_lib
                .get(*macro_id)
                .ok_or_else(|| "invalid promoted hierarchical macro_id".to_owned())?;
        }
    }
    aligned_pc.palette = next_lib.level0_palette_defs();
    let pal_bits = next_lib
        .description_bits_with_tax(split_code_tax)
        .map_err(|e| format!("{e}"))?;
    let (_, circ_bits) = palette_circuit_code_bits_with_tax(&aligned_pc, split_code_tax)
        .map_err(|e| format!("{e}"))?;
    Ok((pal_bits, circ_bits))
}

pub(super) struct PromotedPaletteMapping {
    pub(super) pc: PaletteCircuit,
    pub(super) macro_id: usize,
    pub(super) old_exp_to_new_exp: Vec<Option<NodeId>>,
    pub(super) new_pnode_to_old_pnode: Vec<Option<usize>>,
}

pub(super) fn build_promoted_palette_and_mapping(
    existing_palette: Option<&PaletteCircuit>,
    expanded_circuit: &Circuit,
    new_macro_def: &MacroDef,
    new_instances: &[SubgraphInstance],
) -> Result<PromotedPaletteMapping, String> {
    let n = expanded_circuit.node_count();
    let mut replaced_owner: Vec<Option<usize>> = vec![None; n];
    for (inst_idx, inst) in new_instances.iter().enumerate() {
        for &nid in &inst.nodes {
            if nid.index() >= n || replaced_owner[nid.index()].is_some() {
                return Err("invalid or overlapping instance".to_owned());
            }
            replaced_owner[nid.index()] = Some(inst_idx);
        }
    }

    if existing_palette.is_none() {
        let pc =
            replace_disjoint_subgraphs_with_macro(expanded_circuit, new_macro_def, new_instances)
                .map_err(|e| format!("{e}"))?;
        let mut old_to_new = vec![None; n];
        let mut kept_cursor = 0usize;
        for (old_idx, owner) in replaced_owner.iter().enumerate() {
            if owner.is_none() {
                old_to_new[old_idx] = Some(NodeId(kept_cursor as u32));
                kept_cursor += 1;
            }
        }
        let new_pnode_to_old_pnode = vec![None; pc.nodes.len()];
        return Ok(PromotedPaletteMapping {
            pc,
            macro_id: 0,
            old_exp_to_new_exp: old_to_new,
            new_pnode_to_old_pnode,
        });
    }

    let old_pc = existing_palette.expect("checked Some");
    let new_macro_id = old_pc.palette.len();
    let mut palette = old_pc.palette.clone();
    palette.push(new_macro_def.clone());

    // Identify which expanded nodes belonged to existing Calls vs existing Primitives.
    let mut old_exp_to_pnode: Vec<(usize, bool /*is_call*/)> = vec![(0, false); n];
    let mut cursor = 0usize;
    for (p_idx, &mnode) in old_pc.nodes.iter().enumerate() {
        match mnode {
            MacroNode::Primitive(_) => {
                old_exp_to_pnode[cursor] = (p_idx, false);
                cursor += 1;
            }
            MacroNode::Call { macro_id } => {
                let blen = old_pc.palette[macro_id].body.node_count();
                for k in 0..blen {
                    if replaced_owner[cursor + k].is_some() {
                        return Err("cannot overlap existing macro call".to_owned());
                    }
                    old_exp_to_pnode[cursor + k] = (p_idx, true);
                }
                cursor += blen;
            }
        }
    }

    let mut nodes = Vec::new();
    let mut old_exp_to_new_exp: Vec<Option<NodeId>> = vec![None; n];
    let mut pnode_to_new_pnode: Vec<Option<NodeId>> = vec![None; old_pc.nodes.len()];
    let mut new_pnode_to_old_pnode: Vec<Option<usize>> = Vec::new();
    let mut new_exp_cursor = 0usize;
    let mut exp_i = 0usize;

    for (old_p_idx, &mnode) in old_pc.nodes.iter().enumerate() {
        match mnode {
            MacroNode::Primitive(prim) => {
                if replaced_owner[exp_i].is_none() {
                    let new_p_id = NodeId(nodes.len() as u32);
                    pnode_to_new_pnode[old_p_idx] = Some(new_p_id);
                    new_pnode_to_old_pnode.push(Some(old_p_idx));
                    nodes.push(MacroNode::Primitive(prim));
                    old_exp_to_new_exp[exp_i] = Some(NodeId(new_exp_cursor as u32));
                    new_exp_cursor += 1;
                }
                exp_i += 1;
            }
            MacroNode::Call { macro_id } => {
                let blen = old_pc.palette[macro_id].body.node_count();
                let new_p_id = NodeId(nodes.len() as u32);
                pnode_to_new_pnode[old_p_idx] = Some(new_p_id);
                new_pnode_to_old_pnode.push(Some(old_p_idx));
                nodes.push(MacroNode::Call { macro_id });
                for k in 0..blen {
                    old_exp_to_new_exp[exp_i + k] = Some(NodeId((new_exp_cursor + k) as u32));
                }
                new_exp_cursor += blen;
                exp_i += blen;
            }
        }
    }

    let mut new_call_pnodes = Vec::with_capacity(new_instances.len());
    for _ in new_instances {
        let p_id = NodeId(nodes.len() as u32);
        new_pnode_to_old_pnode.push(None);
        nodes.push(MacroNode::Call {
            macro_id: new_macro_id,
        });
        new_call_pnodes.push(p_id);
    }

    // Map crossing edges cleanly across old Calls/Primitives + newly added Calls.
    let mut in_lookup = std::collections::BTreeMap::new();
    let mut out_lookup = std::collections::BTreeMap::new();
    for (inst_idx, inst) in new_instances.iter().enumerate() {
        for (port_idx, &(src, dst)) in inst.input_edges.iter().enumerate() {
            in_lookup.insert((src, dst), (new_call_pnodes[inst_idx], port_idx as u8));
        }
        for (port_idx, &(src, dst)) in inst.output_edges.iter().enumerate() {
            out_lookup.insert((src, dst), (new_call_pnodes[inst_idx], port_idx as u8));
        }
    }

    let mut call_out_exp_to_port = std::collections::BTreeMap::new();
    let mut call_in_exp_to_port = std::collections::BTreeMap::new();
    let mut cur_e = 0usize;
    for (old_p_idx, &mnode) in old_pc.nodes.iter().enumerate() {
        match mnode {
            MacroNode::Primitive(_) => cur_e += 1,
            MacroNode::Call { macro_id } => {
                let body = &old_pc.palette[macro_id].body;
                for edge in body.edges() {
                    if let (SignalSource::BoundaryIn(in_p), SignalSink::NodeIn { node, port }) =
                        (edge.src, edge.dst)
                    {
                        call_in_exp_to_port.insert(
                            (NodeId((cur_e + node.index()) as u32), port),
                            (old_p_idx, in_p as u8),
                        );
                    }
                    if let (SignalSource::NodeOut { node, port }, SignalSink::BoundaryOut(out_p)) =
                        (edge.src, edge.dst)
                    {
                        call_out_exp_to_port.insert(
                            (NodeId((cur_e + node.index()) as u32), port),
                            (old_p_idx, out_p as u8),
                        );
                    }
                }
                cur_e += body.node_count();
            }
        }
    }

    let mut edges = Vec::new();
    for edge in expanded_circuit.edges() {
        let src_owner = match edge.src {
            SignalSource::BoundaryIn(_) => None,
            SignalSource::NodeOut { node, .. } => replaced_owner[node.index()],
        };
        let dst_owner = match edge.dst {
            SignalSink::BoundaryOut(_) => None,
            SignalSink::NodeIn { node, .. } => replaced_owner[node.index()],
        };
        if let (Some(so), Some(do_)) = (src_owner, dst_owner)
            && so == do_
        {
            continue;
        }
        // Skip purely internal edges of old MacroNode::Calls.
        if let (SignalSource::NodeOut { node: sn, .. }, SignalSink::NodeIn { node: dn, .. }) =
            (edge.src, edge.dst)
        {
            let (sp, s_call) = old_exp_to_pnode[sn.index()];
            let (dp, d_call) = old_exp_to_pnode[dn.index()];
            if s_call && d_call && sp == dp {
                continue;
            }
        }

        let new_src = match edge.src {
            SignalSource::BoundaryIn(p) => SignalSource::BoundaryIn(p),
            SignalSource::NodeOut { node, port } => {
                if replaced_owner[node.index()].is_some() {
                    let &(c_pnode, c_port) = out_lookup
                        .get(&(edge.src, edge.dst))
                        .ok_or_else(|| "missing output lookup".to_owned())?;
                    SignalSource::NodeOut {
                        node: c_pnode,
                        port: c_port,
                    }
                } else if let Some(&(old_p_idx, c_port)) = call_out_exp_to_port.get(&(node, port)) {
                    let new_p_id = pnode_to_new_pnode[old_p_idx].ok_or("unmapped call")?;
                    SignalSource::NodeOut {
                        node: new_p_id,
                        port: c_port,
                    }
                } else {
                    let (old_p_idx, _) = old_exp_to_pnode[node.index()];
                    let new_p_id = pnode_to_new_pnode[old_p_idx].ok_or("unmapped prim")?;
                    SignalSource::NodeOut {
                        node: new_p_id,
                        port,
                    }
                }
            }
        };

        let new_dst = match edge.dst {
            SignalSink::BoundaryOut(p) => SignalSink::BoundaryOut(p),
            SignalSink::NodeIn { node, port } => {
                if replaced_owner[node.index()].is_some() {
                    let &(c_pnode, c_port) = in_lookup
                        .get(&(edge.src, edge.dst))
                        .ok_or_else(|| "missing input lookup".to_owned())?;
                    SignalSink::NodeIn {
                        node: c_pnode,
                        port: c_port,
                    }
                } else if let Some(&(old_p_idx, c_port)) = call_in_exp_to_port.get(&(node, port)) {
                    let new_p_id = pnode_to_new_pnode[old_p_idx].ok_or("unmapped call in")?;
                    SignalSink::NodeIn {
                        node: new_p_id,
                        port: c_port,
                    }
                } else {
                    let (old_p_idx, _) = old_exp_to_pnode[node.index()];
                    let new_p_id = pnode_to_new_pnode[old_p_idx].ok_or("unmapped prim in")?;
                    SignalSink::NodeIn {
                        node: new_p_id,
                        port,
                    }
                }
            }
        };

        edges.push(Edge {
            src: new_src,
            dst: new_dst,
            hops: edge.hops,
        });
    }

    let pc = PaletteCircuit {
        width: expanded_circuit.width(),
        num_inputs: expanded_circuit.num_inputs(),
        num_outputs: expanded_circuit.num_outputs(),
        wire_delay: expanded_circuit.wire_delay(),
        palette,
        nodes,
        edges,
    };
    let _ = expand_macros_to_primitives(&pc).map_err(|e| format!("{e}"))?;
    Ok(PromotedPaletteMapping {
        pc,
        macro_id: new_macro_id,
        old_exp_to_new_exp,
        new_pnode_to_old_pnode,
    })
}

pub fn accumulate_explorer_telemetry(dst: &mut ExplorerTelemetry, src: &ExplorerTelemetry) {
    dst.cones_seeded += src.cones_seeded;
    dst.cones_filtered_comparator += src.cones_filtered_comparator;
    dst.cones_filtered_causal_mix += src.cones_filtered_causal_mix;
    dst.cones_filtered_gate1_route += src.cones_filtered_gate1_route;
    dst.cones_rejected_markov_blanket = dst
        .cones_rejected_markov_blanket
        .saturating_add(src.cones_rejected_markov_blanket);
    dst.stopped_for_downstream_reserve |= src.stopped_for_downstream_reserve;
    dst.compositions_attempted += src.compositions_attempted;
    dst.compositions_inserted += src.compositions_inserted;
    dst.matches_attempted += src.matches_attempted;
    dst.matches_applied += src.matches_applied;
    dst.egraph_insertions += src.egraph_insertions;
    dst.egraph_unions += src.egraph_unions;
    dst.egraph_nodes = dst.egraph_nodes.max(src.egraph_nodes);
    dst.egraph_classes = dst.egraph_classes.max(src.egraph_classes);
    dst.extractions += src.extractions;
    dst.semantic_joins_attempted += src.semantic_joins_attempted;
    dst.semantic_joins_verified += src.semantic_joins_verified;
    dst.checker_steps += src.checker_steps;
    dst.proof_unknown_count += src.proof_unknown_count;
    dst.proof_refuted_count += src.proof_refuted_count;
    dst.excluded_class_a_repeats += src.excluded_class_a_repeats;
    dst.excluded_trivial_identities += src.excluded_trivial_identities;
    dst.excluded_one_step_rewrites += src.excluded_one_step_rewrites;
    dst.excluded_pure_shift_cones = dst
        .excluded_pure_shift_cones
        .saturating_add(src.excluded_pure_shift_cones);
    dst.saturated |= src.saturated;
    dst.truncated |= src.truncated;
    dst.cone_subsets_visited = dst
        .cone_subsets_visited
        .saturating_add(src.cone_subsets_visited);
    dst.cone_extracted_nodes = dst
        .cone_extracted_nodes
        .saturating_add(src.cone_extracted_nodes);
    dst.semantic_probe_ticks_total = dst
        .semantic_probe_ticks_total
        .saturating_add(src.semantic_probe_ticks_total);
    dst.semantic_probe_node_steps = dst
        .semantic_probe_node_steps
        .saturating_add(src.semantic_probe_node_steps);
    dst.proof_checker_node_steps = dst
        .proof_checker_node_steps
        .saturating_add(src.proof_checker_node_steps);
    dst.extraction_graph_ops = dst
        .extraction_graph_ops
        .saturating_add(src.extraction_graph_ops);
    dst.charged_cone_seeding_evals = dst
        .charged_cone_seeding_evals
        .saturating_add(src.charged_cone_seeding_evals);
    dst.charged_egraph_rewrite_evals = dst
        .charged_egraph_rewrite_evals
        .saturating_add(src.charged_egraph_rewrite_evals);
    dst.charged_semantic_probe_evals = dst
        .charged_semantic_probe_evals
        .saturating_add(src.charged_semantic_probe_evals);
    dst.charged_proof_checker_evals = dst
        .charged_proof_checker_evals
        .saturating_add(src.charged_proof_checker_evals);
    dst.charged_extraction_mdl_evals = dst
        .charged_extraction_mdl_evals
        .saturating_add(src.charged_extraction_mdl_evals);
    dst.budget_exhausted |= src.budget_exhausted;
}
