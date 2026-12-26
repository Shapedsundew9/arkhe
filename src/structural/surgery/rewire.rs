use std::collections::BTreeSet;

use crate::rng::SeedBank;
use crate::structural::graph_edit::{cone_channel_mask, source_has_cycle};
use crate::structural::growth::ExcisionMode;
use crate::structural::sensitivity::{
    ComparatorTarget, EXACT_SENSITIVITY_MAX_BITS,
    counterfactual_sensitivity_with_comparators_audited,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, WireDelayMode,
};

use super::cones::compute_live_target_reachable;
use super::{EditableCircuit, SurgeryError, SurgeryEvalAudit};

impl EditableCircuit {
    pub(super) fn comparator_and_boundary_active_nodes(
        &self,
        past_inputs: &[Vec<u64>],
        comp_targets: &[ComparatorTarget],
        audit: &mut SurgeryEvalAudit,
    ) -> Vec<bool> {
        let node_count = self.circuit.node_count();
        let mut direct_active = vec![false; node_count];
        let mut any_latch_active = vec![false; node_count];
        let sample_count = usize::from(EXACT_SENSITIVITY_MAX_BITS) * 2;
        let est_sens = crate::structural::sensitivity::exact_wake_sensitivity_node_evals(
            &self.circuit,
            &self.compiled,
            sample_count,
            comp_targets,
        );

        let mut accumulate =
            |state: &ScalarState, tick_block: u64, audit: &mut SurgeryEvalAudit| {
                if !audit.can_afford(est_sens) {
                    audit.budget_cap_hit = true;
                    return;
                }
                if let Ok(snap) = counterfactual_sensitivity_with_comparators_audited(
                    &self.circuit,
                    &self.compiled,
                    state,
                    SeedBank::new(0),
                    tick_block,
                    sample_count,
                    comp_targets,
                    &mut audit.sensitivity_node_evals,
                ) {
                    for node in 0..node_count {
                        if snap.base.output_by_node[node].iter().any(|&s| s > 0.0)
                            || snap.comparator_eqz_by_node[node].iter().any(|&s| s > 0.0)
                        {
                            direct_active[node] = true;
                        }
                        if snap.base.latch_by_node[node].iter().any(|&s| s > 0.0) {
                            any_latch_active[node] = true;
                        }
                    }
                }
            };

        accumulate(&self.state, 0, audit);
        if !past_inputs.is_empty() && !audit.budget_cap_hit {
            let mut probe_state = self.state.clone();
            let mut pred_buf = vec![0u64; usize::from(self.circuit.num_outputs())];
            let eval_clock = crate::structural::phase_clock::enter_node_eval();
            for (idx, frame) in past_inputs.iter().enumerate() {
                if !audit.try_reserve_replay(node_count as u64) {
                    break;
                }
                if probe_state
                    .step(&self.compiled, frame, &mut pred_buf)
                    .is_err()
                {
                    break;
                }
                accumulate(&probe_state, (idx + 1) as u64, audit);
                if audit.budget_cap_hit {
                    break;
                }
            }
            drop(eval_clock);
        }

        // Propagate backwards across synchronous latch/hop edges from directly active nodes.
        let mut reverse_adj = vec![Vec::new(); node_count];
        for edge in self.circuit.edges() {
            if let (SignalSource::NodeOut { node: src, .. }, SignalSink::NodeIn { node: dst, .. }) =
                (edge.src, edge.dst)
            {
                reverse_adj[dst.index()].push(src.index());
            }
        }
        let mut active = direct_active.clone();
        let mut stack: Vec<usize> = (0..node_count).filter(|&i| direct_active[i]).collect();
        while let Some(node) = stack.pop() {
            for &pred in &reverse_adj[node] {
                if !active[pred] && (direct_active[pred] || any_latch_active[pred]) {
                    active[pred] = true;
                    stack.push(pred);
                }
            }
        }
        active
    }

    pub(super) fn build_pruned_circuit_with_mode(
        &self,
        initially_removed: &BTreeSet<NodeId>,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
        past_node_outputs: Option<&[Vec<u64>]>,
    ) -> Result<(Circuit, Vec<Option<NodeId>>), SurgeryError> {
        if excision_mode == ExcisionMode::BaselineD1b1 {
            return self.build_pruned_circuit_baseline_d1b1(initially_removed);
        }

        let node_count = self.circuit.node_count();
        let w_diag = diagnostic_window.max(1);
        let gamma = self.economy.config().trace_discount;
        let decay_floor = gamma.powi(w_diag as i32) * (1.0 + 1e-9);

        let protected_sub_nodes: BTreeSet<NodeId> = self
            .economy
            .comparators()
            .iter()
            .map(|comp| comp.sub_node)
            .collect();
        let protected_comp_nodes: BTreeSet<NodeId> = self
            .economy
            .comparators()
            .iter()
            .flat_map(|comp| [comp.sub_node, comp.eqz_node])
            .collect();

        let mut logical_edges: Vec<(SignalSource, SignalSink)> = self
            .circuit
            .edges()
            .iter()
            .map(|e| (e.src, e.dst))
            .collect();
        let mut bypasses = Vec::new();
        let mut direct_bypass_ports: BTreeSet<u16> = BTreeSet::new();

        let mut orig_split_out_count = vec![0usize; node_count];
        for edge in self.circuit.edges() {
            if let SignalSource::NodeOut { node, .. } = edge.src
                && node.index() < node_count
            {
                orig_split_out_count[node.index()] += 1;
            }
        }

        let mut additive_zero_sources = BTreeSet::new();
        let mut multiplicative_one_sources = BTreeSet::new();
        for &node in initially_removed {
            if protected_comp_nodes.contains(&node) {
                continue;
            }
            let act = self
                .economy
                .nodes()
                .get(node.index())
                .map(|n| n.activity)
                .unwrap_or_default();
            let node_w = self.circuit.node_output_width(node);
            let act_recorded = act.ever_nonzero() || act.ever_non_one();
            let buf_zero = past_node_outputs.is_some_and(|frames| {
                !frames.is_empty()
                    && frames
                        .iter()
                        .all(|f| f.get(node.index()).map(|&v| node_w.normalize(v)) == Some(0))
            });
            let buf_one = past_node_outputs.is_some_and(|frames| {
                !frames.is_empty()
                    && frames
                        .iter()
                        .all(|f| f.get(node.index()).map(|&v| node_w.normalize(v)) == Some(1))
            });
            let is_zero = buf_zero
                || (act_recorded && (!act.ever_nonzero() || act.nonzero_weight <= decay_floor))
                || (!act_recorded
                    && matches!(
                        self.circuit.nodes().get(node.index()),
                        Some(Primitive::Delay { init: 0 })
                    ));
            let is_one = buf_one
                || (act_recorded && (!act.ever_non_one() || act.non_one_weight <= decay_floor))
                || (!act_recorded
                    && matches!(
                        self.circuit.nodes().get(node.index()),
                        Some(Primitive::Delay { init: 1 })
                    ));
            if is_zero && !is_one {
                additive_zero_sources.insert(node);
            } else if is_one && !is_zero {
                multiplicative_one_sources.insert(node);
            } else if is_zero {
                additive_zero_sources.insert(node);
            }
        }

        // Propagate constant identity sources through Split/zero-Mul ahead of initializing `removed`,
        // so non-constant Split taps and identity-bypassable Add/Sub/Mul consumers can be deferred.
        loop {
            let mut propagated = false;
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if protected_comp_nodes.contains(&node) {
                    continue;
                }
                match primitive {
                    Primitive::Split => {
                        if let Some(src_node) =
                            input_source(&logical_edges, node, 0).and_then(source_node)
                        {
                            if additive_zero_sources.contains(&src_node) {
                                propagated |= additive_zero_sources.insert(node);
                            } else if multiplicative_one_sources.contains(&src_node) {
                                propagated |= multiplicative_one_sources.insert(node);
                            }
                        }
                    }
                    Primitive::Mul => {
                        let zero_in = (0..2).any(|p| {
                            input_source(&logical_edges, node, p)
                                .and_then(source_node)
                                .is_some_and(|s| additive_zero_sources.contains(&s))
                        });
                        if zero_in {
                            propagated |= additive_zero_sources.insert(node);
                        }
                    }
                    _ => {}
                }
            }
            if !propagated {
                break;
            }
        }

        let mut removed = BTreeSet::new();
        for &node in initially_removed {
            let prim = self.circuit.nodes().get(node.index()).copied();
            let defer_split = prim == Some(Primitive::Split)
                && !additive_zero_sources.contains(&node)
                && !multiplicative_one_sources.contains(&node)
                && input_source(&logical_edges, node, 0)
                    .and_then(source_node)
                    .is_none_or(|src| src != node);
            let defer_consumer = !protected_sub_nodes.contains(&node)
                && match prim {
                    Some(Primitive::Add) => (0..2).any(|p| {
                        input_source(&logical_edges, node, p)
                            .and_then(source_node)
                            .is_some_and(|s| additive_zero_sources.contains(&s))
                    }),
                    Some(Primitive::Sub) => input_source(&logical_edges, node, 1)
                        .and_then(source_node)
                        .is_some_and(|s| additive_zero_sources.contains(&s)),
                    Some(Primitive::Mul) => (0..2).any(|p| {
                        input_source(&logical_edges, node, p)
                            .and_then(source_node)
                            .is_some_and(|s| multiplicative_one_sources.contains(&s))
                    }),
                    _ => false,
                };
            if !defer_split && !defer_consumer {
                removed.insert(node);
            }
        }

        loop {
            let mut outer_changed = false;

            // 1. Propagate additive-0 and multiplicative-1 sources forward through Split and zero-Mul.
            loop {
                let mut propagated = false;
                for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                    let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                    if protected_comp_nodes.contains(&node) {
                        continue;
                    }
                    match primitive {
                        Primitive::Split => {
                            if let Some(src_node) =
                                input_source(&logical_edges, node, 0).and_then(source_node)
                            {
                                if additive_zero_sources.contains(&src_node) {
                                    propagated |= additive_zero_sources.insert(node);
                                    propagated |= removed.insert(node);
                                } else if multiplicative_one_sources.contains(&src_node) {
                                    propagated |= multiplicative_one_sources.insert(node);
                                    propagated |= removed.insert(node);
                                }
                            }
                        }
                        Primitive::Mul => {
                            let zero_in = (0..2).any(|p| {
                                input_source(&logical_edges, node, p)
                                    .and_then(source_node)
                                    .is_some_and(|s| additive_zero_sources.contains(&s))
                            });
                            if zero_in {
                                propagated |= additive_zero_sources.insert(node);
                                propagated |= removed.insert(node);
                            }
                        }
                        _ => {}
                    }
                }
                if !propagated {
                    break;
                }
            }

            // 2. Bypass Add/Sub consumers of additive-0 and Mul consumers of multiplicative-1.
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let consumer = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&consumer) || protected_sub_nodes.contains(&consumer) {
                    continue;
                }
                let (Some(s0), Some(s1)) = (
                    input_source(&logical_edges, consumer, 0),
                    input_source(&logical_edges, consumer, 1),
                ) else {
                    continue;
                };
                let s0_zero = source_node(s0).is_some_and(|n| additive_zero_sources.contains(&n));
                let s1_zero = source_node(s1).is_some_and(|n| additive_zero_sources.contains(&n));
                let s0_one =
                    source_node(s0).is_some_and(|n| multiplicative_one_sources.contains(&n));
                let s1_one =
                    source_node(s1).is_some_and(|n| multiplicative_one_sources.contains(&n));
                let s0_removed = source_node(s0).is_some_and(|n| removed.contains(&n));
                let s1_removed = source_node(s1).is_some_and(|n| removed.contains(&n));

                let bypass_survivor = match primitive {
                    Primitive::Add => {
                        if s0_zero && s1_zero {
                            additive_zero_sources.insert(consumer);
                            removed.insert(consumer);
                            outer_changed = true;
                            None
                        } else if s1_zero && !s0_removed {
                            Some(s0)
                        } else if s0_zero && !s1_removed {
                            Some(s1)
                        } else {
                            None
                        }
                    }
                    Primitive::Sub => {
                        if s0_zero && s1_zero {
                            additive_zero_sources.insert(consumer);
                            removed.insert(consumer);
                            outer_changed = true;
                            None
                        } else if s1_zero && !s0_removed {
                            Some(s0)
                        } else {
                            None
                        }
                    }
                    Primitive::Mul => {
                        if s0_one && s1_one {
                            multiplicative_one_sources.insert(consumer);
                            removed.insert(consumer);
                            outer_changed = true;
                            None
                        } else if s1_one && !s0_removed {
                            Some(s0)
                        } else if s0_one && !s1_removed {
                            Some(s1)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };

                let Some(survivor) = bypass_survivor else {
                    continue;
                };
                let outputs = output_sinks(&logical_edges, consumer);
                if outputs.len() > 1
                    || outputs.iter().any(|&out| {
                        self.circuit.source_width(survivor) != self.circuit.sink_width(out)
                    })
                {
                    continue;
                }
                removed.insert(consumer);
                logical_edges
                    .retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));
                for output in outputs {
                    if let (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(p)) =
                        (survivor, output)
                    {
                        direct_bypass_ports.insert(p);
                    }
                    logical_edges.push((survivor, output));
                    bypasses.push((survivor, output));
                }
                outer_changed = true;
            }

            logical_edges.retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));

            // 3. Remove any node missing an input.
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) {
                    continue;
                }
                if (0..primitive.input_arity())
                    .any(|port| input_source(&logical_edges, node, port).is_none())
                {
                    removed.insert(node);
                    outer_changed = true;
                }
            }
            logical_edges.retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));

            // 4. Transitive dead-cone sweep: mature non-comparator nodes that can no longer
            // reach any BoundaryOut or registered ComparatorSite.
            let live_from_targets =
                compute_live_target_reachable(&logical_edges, node_count, &protected_comp_nodes);
            for (index, live) in live_from_targets.iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) || protected_comp_nodes.contains(&node) {
                    continue;
                }
                let is_mature = self
                    .economy
                    .nodes()
                    .get(index)
                    .is_none_or(|n| n.juvenile_ticks == 0);
                if (is_mature || initially_removed.contains(&node)) && !*live {
                    removed.insert(node);
                    outer_changed = true;
                }
            }
            logical_edges.retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));

            // 5. Collapse any Primitive::Split left with <= 1 surviving output sink.
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) || primitive != Primitive::Split {
                    continue;
                }
                let outputs = output_sinks(&logical_edges, node);
                if outputs.len() > 1 {
                    continue;
                }
                if let Some(output) = outputs.first().copied() {
                    let Some(input) = input_source(&logical_edges, node, 0) else {
                        removed.insert(node);
                        outer_changed = true;
                        continue;
                    };
                    if source_node(input).is_some_and(|src| removed.contains(&src))
                        || self.circuit.source_width(input) != self.circuit.sink_width(output)
                    {
                        continue;
                    }
                    if matches!(
                        (input, output),
                        (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
                    ) && !initially_removed.contains(&node)
                    {
                        continue;
                    }
                    if self.circuit.wire_delay() == WireDelayMode::TicksPerHop {
                        let lost_branch = orig_split_out_count[index] > 1;
                        let auto_in = cone_channel_mask(&self.circuit, input) == 0
                            && source_has_cycle(&self.circuit, input);
                        if !initially_removed.contains(&node) && !(lost_branch && auto_in) {
                            continue;
                        }
                    }
                    logical_edges.retain(|(source, sink)| {
                        !matches!(source, SignalSource::NodeOut { node: cur, .. } if *cur == node)
                            && !matches!(sink, SignalSink::NodeIn { node: cur, .. } if *cur == node)
                    });
                    if matches!(
                        (input, output),
                        (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
                    ) {
                        removed.insert(node);
                        outer_changed = true;
                        break;
                    }
                    logical_edges.push((input, output));
                    bypasses.push((input, output));
                    removed.insert(node);
                    outer_changed = true;
                    break;
                } else {
                    removed.insert(node);
                    outer_changed = true;
                    break;
                }
            }

            if !outer_changed {
                let mut forced_any = false;
                for &node in initially_removed {
                    if !protected_comp_nodes.contains(&node) && removed.insert(node) {
                        forced_any = true;
                    }
                }
                if forced_any {
                    logical_edges
                        .retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));
                    continue;
                }
                break;
            }
        }

        let mut staged = self.circuit.clone();
        let old_to_new = staged.remove_nodes(&removed);
        for (source, sink) in bypasses {
            let Some(source) = remap_source(source, &old_to_new) else {
                continue;
            };
            let Some(sink) = remap_sink(sink, &old_to_new) else {
                continue;
            };
            if !staged
                .edges()
                .iter()
                .any(|e| e.src == source && e.dst == sink)
            {
                staged.connect(source, sink);
            }
        }

        let mut direct_wires = Vec::new();
        for edge in staged.edges() {
            if matches!(
                (edge.src, edge.dst),
                (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
            ) {
                direct_wires.push((edge.src, edge.dst));
            }
        }
        for (src, dst) in direct_wires {
            staged.disconnect(src, dst);
            let wrap_bypass =
                matches!(dst, SignalSink::BoundaryOut(p) if direct_bypass_ports.contains(&p));
            if (wrap_bypass || !staged.nodes().is_empty())
                && staged.source_width(src) == staged.sink_width(dst)
            {
                let split = staged.add_node_with_width(Primitive::Split, staged.source_width(src));
                staged.connect(
                    src,
                    SignalSink::NodeIn {
                        node: split,
                        port: 0,
                    },
                );
                staged.connect(
                    SignalSource::NodeOut {
                        node: split,
                        port: 0,
                    },
                    dst,
                );
            }
        }

        Ok((staged, old_to_new))
    }

    fn build_pruned_circuit_baseline_d1b1(
        &self,
        initially_removed: &BTreeSet<NodeId>,
    ) -> Result<(Circuit, Vec<Option<NodeId>>), SurgeryError> {
        let mut removed = initially_removed.clone();
        let mut logical_edges: Vec<(SignalSource, SignalSink)> = self
            .circuit
            .edges()
            .iter()
            .map(|e| (e.src, e.dst))
            .collect();
        let mut bypasses = Vec::new();

        let mut inactive_zero_nodes: BTreeSet<NodeId> = initially_removed
            .iter()
            .copied()
            .filter(|&node| {
                matches!(
                    self.circuit.nodes().get(node.index()),
                    Some(Primitive::Delay { init: 0 })
                ) && !self.economy.nodes()[node.index()].activity.ever_nonzero()
            })
            .collect();

        loop {
            let mut propagated = false;
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if primitive == Primitive::Split
                    && input_source(&logical_edges, node, 0)
                        .and_then(source_node)
                        .is_some_and(|source| inactive_zero_nodes.contains(&source))
                {
                    propagated |= inactive_zero_nodes.insert(node);
                }
            }
            if !propagated {
                break;
            }
        }

        let protected_sub_nodes: BTreeSet<NodeId> = self
            .economy
            .comparators()
            .iter()
            .map(|comp| comp.sub_node)
            .collect();

        for zero_node in inactive_zero_nodes.iter().copied() {
            let consumers: Vec<(NodeId, u8)> = logical_edges
                .iter()
                .filter_map(|(source, sink)| {
                    if let (
                        SignalSource::NodeOut { node, .. },
                        SignalSink::NodeIn {
                            node: consumer,
                            port,
                        },
                    ) = (*source, *sink)
                        && node == zero_node
                    {
                        Some((consumer, port))
                    } else {
                        None
                    }
                })
                .collect();
            for (consumer, port) in consumers {
                if removed.contains(&consumer) || protected_sub_nodes.contains(&consumer) {
                    continue;
                }
                let Some(&primitive) = self.circuit.nodes().get(consumer.index()) else {
                    continue;
                };
                let other_port = match (primitive, port) {
                    (Primitive::Add, 0) => Some(1),
                    (Primitive::Add, 1) | (Primitive::Sub, 1) => Some(0),
                    _ => None,
                };
                let Some(other_port) = other_port else {
                    continue;
                };
                let Some(other_source) = input_source(&logical_edges, consumer, other_port) else {
                    continue;
                };
                if source_node(other_source).is_some_and(|node| {
                    removed.contains(&node) || inactive_zero_nodes.contains(&node)
                }) {
                    continue;
                }
                let outputs = output_sinks(&logical_edges, consumer);
                if outputs.len() != 1 {
                    continue;
                }
                let output = outputs[0];

                if matches!(
                    (other_source, output),
                    (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
                ) {
                    if initially_removed.contains(&consumer) {
                        removed.insert(consumer);
                        logical_edges
                            .retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));
                    } else {
                        continue;
                    }
                } else {
                    removed.insert(consumer);
                    logical_edges
                        .retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));
                    logical_edges.push((other_source, output));
                    bypasses.push((other_source, output));
                }
            }
        }

        loop {
            logical_edges.retain(|(source, sink)| !edge_touches_nodes(*source, *sink, &removed));
            let mut changed = false;
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) {
                    continue;
                }
                if (0..primitive.input_arity())
                    .any(|port| input_source(&logical_edges, node, port).is_none())
                {
                    removed.insert(node);
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) || primitive != Primitive::Split {
                    continue;
                }
                let outputs = output_sinks(&logical_edges, node);
                if outputs.len() > 1 {
                    continue;
                }
                if let Some(output) = outputs.first().copied()
                    && let Some(input) = input_source(&logical_edges, node, 0)
                    && !source_node(input).is_some_and(|source| removed.contains(&source))
                {
                    if matches!(
                        (input, output),
                        (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
                    ) {
                        if initially_removed.contains(&node) {
                            logical_edges.retain(|(source, sink)| {
                                !matches!(source, SignalSource::NodeOut { node: current, .. } if *current == node)
                                    && !matches!(sink, SignalSink::NodeIn { node: current, .. } if *current == node)
                            });
                            removed.insert(node);
                            changed = true;
                            break;
                        } else {
                            continue;
                        }
                    }
                    logical_edges.retain(|(source, sink)| {
                        !matches!(source, SignalSource::NodeOut { node: current, .. } if *current == node)
                            && !matches!(sink, SignalSink::NodeIn { node: current, .. } if *current == node)
                    });
                    logical_edges.push((input, output));
                    bypasses.push((input, output));
                }
                removed.insert(node);
                changed = true;
                break;
            }
            if !changed {
                break;
            }
        }

        let mut staged = self.circuit.clone();
        let old_to_new = staged.remove_nodes(&removed);
        for (source, sink) in bypasses {
            let Some(source) = remap_source(source, &old_to_new) else {
                continue;
            };
            let Some(sink) = remap_sink(sink, &old_to_new) else {
                continue;
            };
            staged.connect(source, sink);
        }

        let mut direct_wires = Vec::new();
        for edge in staged.edges() {
            if matches!(
                (edge.src, edge.dst),
                (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
            ) {
                direct_wires.push((edge.src, edge.dst));
            }
        }
        for (src, dst) in direct_wires {
            staged.disconnect(src, dst);
            if !staged.nodes().is_empty() && staged.source_width(src) == staged.sink_width(dst) {
                let split = staged.add_node_with_width(Primitive::Split, staged.source_width(src));
                staged.connect(
                    src,
                    SignalSink::NodeIn {
                        node: split,
                        port: 0,
                    },
                );
                staged.connect(
                    SignalSource::NodeOut {
                        node: split,
                        port: 0,
                    },
                    dst,
                );
            }
        }

        Ok((staged, old_to_new))
    }

    pub(super) fn build_passthrough_bypass_candidate(
        &self,
        v: NodeId,
        x: SignalSource,
        protected: &BTreeSet<NodeId>,
    ) -> Option<(Circuit, Vec<Option<NodeId>>, BTreeSet<NodeId>)> {
        let node_count = self.circuit.node_count();
        let mut logical_edges: Vec<(SignalSource, SignalSink)> = self
            .circuit
            .edges()
            .iter()
            .map(|e| (e.src, e.dst))
            .collect();
        let v_sinks = output_sinks(&logical_edges, v);
        if v_sinks.is_empty()
            || v_sinks
                .iter()
                .any(|&sink| self.circuit.source_width(x) != self.circuit.sink_width(sink))
        {
            return None;
        }

        let mut orig_split_out_count = vec![0usize; node_count];
        for edge in self.circuit.edges() {
            if let SignalSource::NodeOut { node, .. } = edge.src
                && node.index() < node_count
            {
                orig_split_out_count[node.index()] += 1;
            }
        }

        logical_edges
            .retain(|(src, _)| !matches!(src, SignalSource::NodeOut { node, .. } if *node == v));
        for &sink in &v_sinks {
            logical_edges.push((x, sink));
        }

        // Compute nodes no longer reaching any BoundaryOut or protected comparator site.
        let live = compute_live_target_reachable(&logical_edges, node_count, protected);
        let mut removed = BTreeSet::new();
        for (idx, &is_live) in live.iter().enumerate() {
            if !is_live {
                removed.insert(NodeId(u32::try_from(idx).expect("fits in u32")));
            }
        }
        logical_edges.retain(|(src, dst)| !edge_touches_nodes(*src, *dst, &removed));

        // Ensure surviving fanout on `x` is valid (switching free Split port or inserting Split).
        let mut x_chosen = x;
        let x_out_edges: Vec<SignalSink> = logical_edges
            .iter()
            .filter_map(|(src, dst)| (*src == x_chosen).then_some(*dst))
            .collect();
        let mut need_extra_split = false;
        if x_out_edges.len() > 1 {
            if let SignalSource::NodeOut { node: xn, port: xp } = x_chosen
                && self.circuit.nodes().get(xn.index()) == Some(&Primitive::Split)
            {
                let other_src = SignalSource::NodeOut {
                    node: xn,
                    port: 1 - xp,
                };
                if !logical_edges.iter().any(|(src, _)| *src == other_src) && v_sinks.len() == 1 {
                    logical_edges.retain(|(src, dst)| !(*src == x_chosen && *dst == v_sinks[0]));
                    logical_edges.push((other_src, v_sinks[0]));
                    x_chosen = other_src;
                } else {
                    need_extra_split = true;
                }
            } else {
                need_extra_split = true;
            }
        }
        if need_extra_split && self.circuit.wire_delay() == WireDelayMode::TicksPerHop {
            return None;
        }

        let mut bypasses: Vec<(SignalSource, SignalSink)> =
            v_sinks.iter().map(|&sink| (x_chosen, sink)).collect();
        let mut direct_bypass_ports = BTreeSet::new();
        for &sink in &v_sinks {
            if let (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(p)) = (x_chosen, sink) {
                direct_bypass_ports.insert(p);
            }
        }

        // Iteratively remove disconnected nodes and collapse degenerate Split nodes.
        loop {
            logical_edges.retain(|(src, dst)| !edge_touches_nodes(*src, *dst, &removed));
            let mut changed = false;
            for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                if removed.contains(&node) {
                    continue;
                }
                if (0..primitive.input_arity())
                    .any(|port| input_source(&logical_edges, node, port).is_none())
                {
                    removed.insert(node);
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            if !need_extra_split {
                for (index, &primitive) in self.circuit.nodes().iter().enumerate() {
                    let node = NodeId(u32::try_from(index).expect("node count fits in u32"));
                    if removed.contains(&node) || primitive != Primitive::Split {
                        continue;
                    }
                    let outputs = output_sinks(&logical_edges, node);
                    if outputs.len() > 1 {
                        continue;
                    }
                    if let Some(output) = outputs.first().copied() {
                        let Some(input) = input_source(&logical_edges, node, 0) else {
                            removed.insert(node);
                            changed = true;
                            break;
                        };
                        if source_node(input).is_some_and(|src| removed.contains(&src)) {
                            continue;
                        }
                        if matches!(
                            (input, output),
                            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
                        ) {
                            continue;
                        }
                        if self.circuit.wire_delay() == WireDelayMode::TicksPerHop {
                            let lost_branch = orig_split_out_count[index] > 1;
                            let auto_in = cone_channel_mask(&self.circuit, input) == 0
                                && source_has_cycle(&self.circuit, input);
                            if !(lost_branch && auto_in) {
                                continue;
                            }
                        }
                        logical_edges.retain(|(src, dst)| {
                            !matches!(src, SignalSource::NodeOut { node: cur, .. } if *cur == node)
                                && !matches!(dst, SignalSink::NodeIn { node: cur, .. } if *cur == node)
                        });
                        logical_edges.push((input, output));
                        bypasses.push((input, output));
                    }
                    removed.insert(node);
                    changed = true;
                    break;
                }
            }
            if !changed {
                break;
            }
        }

        let excised_set = removed.clone();
        let mut staged = self.circuit.clone();
        let old_to_new = staged.remove_nodes(&removed);
        if need_extra_split {
            let mapped_x = remap_source(x_chosen, &old_to_new)?;
            let existing_sinks: Vec<SignalSink> = staged
                .edges()
                .iter()
                .filter_map(|e| (e.src == mapped_x).then_some(e.dst))
                .collect();
            let sp = staged.add_node_with_width(Primitive::Split, staged.source_width(mapped_x));
            for old_dst in existing_sinks {
                staged.disconnect(mapped_x, old_dst);
                staged.connect(SignalSource::NodeOut { node: sp, port: 0 }, old_dst);
            }
            staged.connect(mapped_x, SignalSink::NodeIn { node: sp, port: 0 });
            for &sink in &v_sinks {
                let mapped_sink = remap_sink(sink, &old_to_new)?;
                staged.connect(SignalSource::NodeOut { node: sp, port: 1 }, mapped_sink);
            }
        } else {
            for (src, sink) in bypasses {
                let Some(r_src) = remap_source(src, &old_to_new) else {
                    continue;
                };
                let Some(r_sink) = remap_sink(sink, &old_to_new) else {
                    continue;
                };
                if !staged
                    .edges()
                    .iter()
                    .any(|e| e.src == r_src && e.dst == r_sink)
                {
                    staged.connect(r_src, r_sink);
                }
            }
        }

        let mut direct_wires = Vec::new();
        for edge in staged.edges() {
            if matches!(
                (edge.src, edge.dst),
                (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_))
            ) {
                direct_wires.push((edge.src, edge.dst));
            }
        }
        for (src, dst) in direct_wires {
            staged.disconnect(src, dst);
            let wrap_bypass =
                matches!(dst, SignalSink::BoundaryOut(p) if direct_bypass_ports.contains(&p));
            if (wrap_bypass || !staged.nodes().is_empty())
                && staged.source_width(src) == staged.sink_width(dst)
            {
                let split = staged.add_node_with_width(Primitive::Split, staged.source_width(src));
                staged.connect(
                    src,
                    SignalSink::NodeIn {
                        node: split,
                        port: 0,
                    },
                );
                staged.connect(
                    SignalSource::NodeOut {
                        node: split,
                        port: 0,
                    },
                    dst,
                );
            }
        }

        Some((staged, old_to_new, excised_set))
    }
}

fn input_source(
    edges: &[(SignalSource, SignalSink)],
    node: NodeId,
    port: u8,
) -> Option<SignalSource> {
    edges
        .iter()
        .find_map(|&(source, sink)| (sink == SignalSink::NodeIn { node, port }).then_some(source))
}

fn output_sinks(edges: &[(SignalSource, SignalSink)], node: NodeId) -> Vec<SignalSink> {
    edges
        .iter()
        .filter_map(|&(source, sink)| {
            matches!(source, SignalSource::NodeOut { node: source_node, .. } if source_node == node)
                .then_some(sink)
        })
        .collect()
}

fn source_node(source: SignalSource) -> Option<NodeId> {
    match source {
        SignalSource::BoundaryIn(_) => None,
        SignalSource::NodeOut { node, .. } => Some(node),
    }
}

fn edge_touches_nodes(source: SignalSource, sink: SignalSink, removed: &BTreeSet<NodeId>) -> bool {
    source_node(source).is_some_and(|node| removed.contains(&node))
        || matches!(sink, SignalSink::NodeIn { node, .. } if removed.contains(&node))
}

pub(super) fn remap_source(
    source: SignalSource,
    mapping: &[Option<NodeId>],
) -> Option<SignalSource> {
    match source {
        SignalSource::BoundaryIn(_) => Some(source),
        SignalSource::NodeOut { node, port } => Some(SignalSource::NodeOut {
            node: mapping.get(node.index()).copied().flatten()?,
            port,
        }),
    }
}

pub(super) fn remap_sink(sink: SignalSink, mapping: &[Option<NodeId>]) -> Option<SignalSink> {
    match sink {
        SignalSink::BoundaryOut(_) => Some(sink),
        SignalSink::NodeIn { node, port } => Some(SignalSink::NodeIn {
            node: mapping.get(node.index()).copied().flatten()?,
            port,
        }),
    }
}

pub(super) fn node_out_bases(circuit: &Circuit) -> Vec<usize> {
    let mut bases = Vec::with_capacity(circuit.node_count());
    let mut next_wire = usize::from(circuit.num_inputs());
    for primitive in circuit.nodes() {
        bases.push(next_wire);
        next_wire += usize::from(primitive.output_arity());
    }
    bases
}

pub(crate) fn explicit_delay_register_index(circuit: &Circuit, target: NodeId) -> Option<usize> {
    let mut reg_idx = 0usize;
    for (idx, primitive) in circuit.nodes().iter().enumerate() {
        if primitive.is_stateful() {
            if idx == target.index() {
                return Some(reg_idx);
            }
            reg_idx += 1;
        }
    }
    None
}
