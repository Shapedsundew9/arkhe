use super::*;

pub(super) fn closed_loop_delay_count(
    circuit: &Circuit,
    sub_node: NodeId,
    req_mask: u64,
    num_out: usize,
) -> usize {
    let n = circuit.node_count();
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let mut visited = vec![false; n];
    let mut stack = Vec::new();
    if sub_node.index() < n {
        visited[sub_node.index()] = true;
        stack.push(sub_node);
    }
    for c in 0..num_out.min(64) {
        if (req_mask & (1u64 << c)) == 0 {
            continue;
        }
        for edge in circuit.edges() {
            if edge.dst == SignalSink::BoundaryOut(c as u16)
                && let SignalSource::NodeOut { node, .. } = edge.src
                && node.index() < n
                && !visited[node.index()]
            {
                visited[node.index()] = true;
                stack.push(node);
            }
        }
    }
    let mut delay_count = 0usize;
    while let Some(dst_node) = stack.pop() {
        if matches!(
            circuit.nodes().get(dst_node.index()),
            Some(Primitive::Delay { .. })
        ) {
            delay_count += 1;
        }
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == dst_node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && src.index() < n
                && !visited[src.index()]
            {
                visited[src.index()] = true;
                stack.push(src);
            }
        }
    }
    if is_tph {
        for edge in circuit.edges() {
            let dst_active = match edge.dst {
                SignalSink::NodeIn { node, .. } => node.index() < n && visited[node.index()],
                SignalSink::BoundaryOut(c) => {
                    let idx = usize::from(c);
                    idx < num_out.min(64) && (req_mask & (1u64 << idx)) != 0
                }
            };
            if dst_active {
                delay_count += usize::from(edge.hops);
            }
        }
    }
    delay_count
}

pub(super) fn channel_mask_touches_ungrounded(mask: u64, grounded_channels: &[bool]) -> bool {
    (0..64u32).any(|bit| {
        (mask & (1u64 << bit)) != 0
            && !grounded_channels
                .get(bit as usize)
                .copied()
                .unwrap_or(false)
    })
}

pub(super) fn comparator_is_suspended_for_replay(
    comp: &ComparatorSite,
    grounded_channels: &[bool],
    schedule: SleepSchedule,
) -> bool {
    let target_grounded = grounded_channels
        .get(usize::from(comp.target_port))
        .copied()
        .unwrap_or(false);
    match schedule {
        SleepSchedule::None => true,
        SleepSchedule::ConsistencyOnly => {
            !target_grounded
                || channel_mask_touches_ungrounded(
                    comp.primary_channel_mask | comp.alt_channel_mask,
                    grounded_channels,
                )
        }
        SleepSchedule::ConsistencyReplay => !target_grounded,
    }
}

pub(super) fn closed_loop_channel_closure(
    circuit: &Circuit,
    init_mask: u64,
    num_out: usize,
) -> u64 {
    let direct_out_deps: Vec<u64> = (0..num_out.min(64))
        .map(|c| {
            circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(c as u16))
                .map_or(0, |e| {
                    crate::structural::graph_edit::cone_channel_mask(circuit, e.src)
                })
        })
        .collect();
    let mut closure = init_mask;
    loop {
        let prev = closure;
        for (c, &deps) in direct_out_deps.iter().enumerate() {
            if (closure & (1u64 << c)) != 0 {
                closure |= deps;
            }
        }
        if closure == prev {
            break;
        }
    }
    closure
}

pub(super) fn comparator_is_suspended_for_sleep(
    circuit: &Circuit,
    comp: &ComparatorSite,
    grounded_channels: &[bool],
    schedule: SleepSchedule,
) -> bool {
    let target_grounded = grounded_channels
        .get(usize::from(comp.target_port))
        .copied()
        .unwrap_or(false);
    match schedule {
        SleepSchedule::None => true,
        SleepSchedule::ConsistencyOnly | SleepSchedule::ConsistencyReplay => {
            if !target_grounded {
                return true;
            }
            let tp_bit = if usize::from(comp.target_port) < 64 {
                1u64 << comp.target_port
            } else {
                0
            };
            let leaf_mask = comp.primary_channel_mask | comp.alt_channel_mask | tp_bit;
            let full_closure =
                closed_loop_channel_closure(circuit, leaf_mask, usize::from(circuit.num_outputs()));
            channel_mask_touches_ungrounded(full_closure, grounded_channels)
        }
    }
}

pub(super) fn grounded_reactive_register_depth(
    circuit: &Circuit,
    grounded_channels: &[bool],
    active_sub_nodes: &[NodeId],
) -> usize {
    fn rec(
        circuit: &Circuit,
        node: NodeId,
        grounded_channels: &[bool],
        is_tph: bool,
        on_path: &mut [bool],
    ) -> Option<usize> {
        if on_path[node.index()] {
            return None;
        }
        on_path[node.index()] = true;
        let self_reg = usize::from(matches!(
            circuit.nodes().get(node.index()),
            Some(Primitive::Delay { .. })
        ));
        let mut max_up: Option<usize> = None;
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
            {
                let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
                let candidate = match edge.src {
                    SignalSource::BoundaryIn(c) => grounded_channels
                        .get(usize::from(c))
                        .copied()
                        .unwrap_or(false)
                        .then_some(hop_regs),
                    SignalSource::NodeOut { node: src_node, .. } => {
                        rec(circuit, src_node, grounded_channels, is_tph, on_path)
                            .map(|d| hop_regs + d)
                    }
                };
                if let Some(d) = candidate {
                    max_up = Some(max_up.map_or(d, |prev| prev.max(d)));
                }
            }
        }
        on_path[node.index()] = false;
        max_up.map(|d| self_reg + d)
    }

    let n = circuit.node_count();
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let mut on_path = vec![false; n];
    let mut max_depth = 0usize;
    let consider_edge =
        |edge: &crate::substrate::Edge, on_path: &mut [bool], max_depth: &mut usize| {
            let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
            let depth = match edge.src {
                SignalSource::BoundaryIn(c) => grounded_channels
                    .get(usize::from(c))
                    .copied()
                    .unwrap_or(false)
                    .then_some(hop_regs),
                SignalSource::NodeOut { node, .. } => {
                    rec(circuit, node, grounded_channels, is_tph, on_path).map(|d| hop_regs + d)
                }
            };
            if let Some(d) = depth {
                *max_depth = (*max_depth).max(d);
            }
        };
    for p in 0..usize::from(circuit.num_outputs()) {
        if !grounded_channels.get(p).copied().unwrap_or(false) {
            continue;
        }
        for edge in circuit.edges() {
            if edge.dst == SignalSink::BoundaryOut(p as u16) {
                consider_edge(edge, &mut on_path, &mut max_depth);
            }
        }
    }
    for &sub_node in active_sub_nodes {
        for edge in circuit.edges() {
            if matches!(edge.dst, SignalSink::NodeIn { node, .. } if node == sub_node) {
                consider_edge(edge, &mut on_path, &mut max_depth);
            }
        }
    }
    max_depth
}

pub(super) fn compute_sleep_include_latches(
    circuit: &Circuit,
    compiled: &crate::substrate::CompiledCircuit,
    comparators: &[ComparatorSite],
    include_comparators: &[bool],
    include_outputs: &[bool],
) -> Vec<bool> {
    let node_count = circuit.node_count();
    let total_regs = compiled.total_registers();
    let mut include_latches = vec![false; total_regs];
    if total_regs == 0 {
        return include_latches;
    }
    let mut active_nodes = vec![false; node_count];
    let mut stack: Vec<NodeId> = Vec::new();
    for (m, comp) in comparators.iter().enumerate() {
        if include_comparators.get(m).copied().unwrap_or(false)
            && comp.eqz_node.index() < node_count
            && !active_nodes[comp.eqz_node.index()]
        {
            active_nodes[comp.eqz_node.index()] = true;
            stack.push(comp.eqz_node);
        }
    }
    for edge in circuit.edges() {
        if let SignalSink::BoundaryOut(p) = edge.dst
            && include_outputs
                .get(usize::from(p))
                .copied()
                .unwrap_or(false)
            && let SignalSource::NodeOut { node, .. } = edge.src
            && node.index() < node_count
            && !active_nodes[node.index()]
        {
            active_nodes[node.index()] = true;
            stack.push(node);
        }
    }
    while let Some(dst_node) = stack.pop() {
        for edge in circuit.edges() {
            if matches!(edge.dst, SignalSink::NodeIn { node, .. } if node == dst_node)
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && src.index() < node_count
                && !active_nodes[src.index()]
            {
                active_nodes[src.index()] = true;
                stack.push(src);
            }
        }
    }

    let mut explicit_idx = 0usize;
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        if prim.is_stateful() {
            if explicit_idx < total_regs {
                include_latches[explicit_idx] = active_nodes[idx];
            }
            explicit_idx += 1;
        }
    }
    if circuit.wire_delay() == WireDelayMode::TicksPerHop {
        let mut edge_reg_base = compiled.explicit_delay_count();
        for edge in circuit.edges() {
            let hops = usize::from(edge.hops);
            let edge_active = match edge.dst {
                SignalSink::NodeIn { node, .. } => {
                    node.index() < node_count && active_nodes[node.index()]
                }
                SignalSink::BoundaryOut(p) => include_outputs
                    .get(usize::from(p))
                    .copied()
                    .unwrap_or(false),
            };
            if edge_active {
                for s in 0..hops {
                    if edge_reg_base + s < total_regs {
                        include_latches[edge_reg_base + s] = true;
                    }
                }
            }
            edge_reg_base += hops;
        }
    }
    include_latches
}

pub(super) fn alt_cone_is_mature(
    circuit: &Circuit,
    economy: &EconomyState,
    comp: &ComparatorSite,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![comp.sub_node, comp.eqz_node];
    while let Some(node) = stack.pop() {
        if !visited.insert(node) {
            continue;
        }
        let Some(econ) = economy.nodes().get(node.index()) else {
            return false;
        };
        let is_comb_split = circuit.wire_delay() == WireDelayMode::Combinational
            && matches!(circuit.nodes().get(node.index()), Some(Primitive::Split));
        if !is_pure_boundary_split(circuit, node) && !is_comb_split && econ.juvenile_ticks > 0 {
            return false;
        }
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, port } = edge.dst
                && dst == node
            {
                if node == comp.sub_node && port == 0 {
                    continue;
                }
                if let SignalSource::NodeOut { node: src, .. } = edge.src {
                    stack.push(src);
                }
            }
        }
    }
    true
}

pub(super) fn collect_suspended_protected_nodes(
    circuit: &Circuit,
    comps: &[ComparatorSite],
    is_suspended: &[bool],
    grounded_channels: &[bool],
) -> BTreeSet<NodeId> {
    let mut protected = BTreeSet::new();
    for (comp_idx, comp) in comps.iter().enumerate() {
        if !is_suspended.get(comp_idx).copied().unwrap_or(false) {
            continue;
        }
        protected.insert(comp.sub_node);
        protected.insert(comp.eqz_node);
        let target_port_subs: Vec<NodeId> = comps
            .iter()
            .filter(|c| c.target_port == comp.target_port)
            .map(|c| c.sub_node)
            .collect();
        let surviving_comp_nodes: Vec<(NodeId, NodeId)> = comps
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (i != comp_idx).then_some((c.sub_node, c.eqz_node)))
            .collect();
        if let Some(alt_excl) = comparator_exclusive_arm_nodes(
            circuit,
            comp.sub_node,
            comp.eqz_node,
            comp.target_port,
            false,
            &target_port_subs,
            &surviving_comp_nodes,
        ) {
            protected.extend(alt_excl);
        }
        let target_ungrounded = !grounded_channels
            .get(usize::from(comp.target_port))
            .copied()
            .unwrap_or(false);
        let primary_touches_ungrounded =
            channel_mask_touches_ungrounded(comp.primary_channel_mask, grounded_channels);
        if (target_ungrounded || primary_touches_ungrounded)
            && let Some(pri_excl) = comparator_exclusive_arm_nodes(
                circuit,
                comp.sub_node,
                comp.eqz_node,
                comp.target_port,
                true,
                &target_port_subs,
                &surviving_comp_nodes,
            )
        {
            protected.extend(pri_excl);
        }
    }
    protected
}

pub(super) fn compute_r5a_primary_share(
    circuit: &Circuit,
    comps: &[ComparatorSite],
    comp_idx: usize,
    port_shares: &[Vec<f64>],
) -> Option<Vec<f64>> {
    let comp = &comps[comp_idx];
    let tp = usize::from(comp.target_port);
    let mut pri_share = port_shares.get(tp)?.clone();
    if comp.sub_node.index() < pri_share.len() {
        pri_share[comp.sub_node.index()] = 0.0;
    }
    if comp.eqz_node.index() < pri_share.len() {
        pri_share[comp.eqz_node.index()] = 0.0;
    }
    let target_port_subs: Vec<NodeId> = comps
        .iter()
        .filter(|c| c.target_port == comp.target_port)
        .map(|c| c.sub_node)
        .collect();
    let surviving_comp_nodes: Vec<(NodeId, NodeId)> = comps
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (i != comp_idx).then_some((c.sub_node, c.eqz_node)))
        .collect();
    if let Some(alt_excl) = comparator_exclusive_arm_nodes(
        circuit,
        comp.sub_node,
        comp.eqz_node,
        comp.target_port,
        false,
        &target_port_subs,
        &surviving_comp_nodes,
    ) {
        for node in alt_excl {
            if node.index() < pri_share.len() {
                pri_share[node.index()] = 0.0;
            }
        }
    }
    let sum: f64 = pri_share.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return None;
    }
    let inv = 1.0 / sum;
    for s in &mut pri_share {
        *s *= inv;
    }
    Some(pri_share)
}

pub(super) fn apply_sleep_disagreement_reference_immunity(
    circuit: &Circuit,
    comps: &[ComparatorSite],
    comp_idx: usize,
    r5a_primary_at_fault: bool,
    port_shares: &[Vec<f64>],
    comp_share: &mut [f64],
) -> bool {
    let comp = &comps[comp_idx];
    if r5a_primary_at_fault {
        if let Some(pri_share) = compute_r5a_primary_share(circuit, comps, comp_idx, port_shares) {
            let n = comp_share.len().min(pri_share.len());
            comp_share[..n].copy_from_slice(&pri_share[..n]);
            if comp_share.len() > n {
                comp_share[n..].fill(0.0);
            }
            return true;
        }
        if comp.sub_node.index() < comp_share.len() {
            comp_share[comp.sub_node.index()] = 0.0;
        }
        if comp.eqz_node.index() < comp_share.len() {
            comp_share[comp.eqz_node.index()] = 0.0;
        }
        let target_port_subs: Vec<NodeId> = comps
            .iter()
            .filter(|c| c.target_port == comp.target_port)
            .map(|c| c.sub_node)
            .collect();
        let surviving_comp_nodes: Vec<(NodeId, NodeId)> = comps
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (i != comp_idx).then_some((c.sub_node, c.eqz_node)))
            .collect();
        if let Some(alt_excl) = comparator_exclusive_arm_nodes(
            circuit,
            comp.sub_node,
            comp.eqz_node,
            comp.target_port,
            false,
            &target_port_subs,
            &surviving_comp_nodes,
        ) {
            for node in alt_excl {
                if node.index() < comp_share.len() {
                    comp_share[node.index()] = 0.0;
                }
            }
        }
    } else {
        let (pri_cone, _) = port_upstream_cone_and_edges(circuit, comp.target_port);
        for node in pri_cone {
            if node.index() < comp_share.len() {
                comp_share[node.index()] = 0.0;
            }
        }
    }
    let sum: f64 = comp_share.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        comp_share.fill(0.0);
        return false;
    }
    let inv = 1.0 / sum;
    for s in comp_share.iter_mut() {
        *s *= inv;
    }
    true
}

pub(super) fn sleep_comp_is_active(
    circuit: &Circuit,
    comp: &ComparatorSite,
    comp_idx: usize,
    is_suspended: &[bool],
    r5a_primary_at_fault: &[bool],
    grounded_channels: &[bool],
    schedule: SleepSchedule,
) -> bool {
    !is_suspended.get(comp_idx).copied().unwrap_or(true)
        || (!comparator_is_suspended_for_sleep(circuit, comp, grounded_channels, schedule)
            && r5a_primary_at_fault.get(comp_idx).copied().unwrap_or(false))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn remap_sleep_loop_state_after_edit(
    post_comps: &[ComparatorSite],
    post_circuit: &Circuit,
    pre_comps: &[ComparatorSite],
    step_map: &[Option<NodeId>],
    grounded_channels: &[bool],
    schedule: SleepSchedule,
    promoted_pri_port: Option<u16>,
    is_suspended: &mut Vec<bool>,
    r5a_primary_at_fault: &mut Vec<bool>,
    segment_loopback_disagreements: &mut Vec<u64>,
    escrowed_by_comp: &mut Vec<Vec<EscrowedSleepAgreement>>,
    dropped_escrow_ids: &mut Vec<u64>,
    voided_agreement_flux_bits: &mut f64,
) {
    let post_node_count = post_circuit.node_count();
    let old_suspended = is_suspended.clone();
    let old_r5a = r5a_primary_at_fault.clone();
    let old_lb_dis = segment_loopback_disagreements.clone();
    let old_escrow = std::mem::take(escrowed_by_comp);

    let mut next_susp = Vec::with_capacity(post_comps.len());
    let mut next_r5a = Vec::with_capacity(post_comps.len());
    let mut next_lb_dis = Vec::with_capacity(post_comps.len());
    let mut next_escrow: Vec<Vec<EscrowedSleepAgreement>> = vec![Vec::new(); post_comps.len()];
    let mut old_matched = vec![false; pre_comps.len()];

    for (new_idx, comp) in post_comps.iter().enumerate() {
        let base_susp =
            comparator_is_suspended_for_sleep(post_circuit, comp, grounded_channels, schedule);
        if let Some(old_idx) = pre_comps.iter().position(|old_c| {
            step_map
                .get(old_c.sub_node.index())
                .copied()
                .flatten()
                .is_some_and(|mapped| mapped == comp.sub_node)
        }) {
            old_matched[old_idx] = true;
            next_susp.push(old_suspended[old_idx] || base_susp);
            let r5a = match promoted_pri_port {
                Some(tp) if comp.target_port == tp => false,
                _ => old_r5a[old_idx],
            };
            next_r5a.push(r5a);
            next_lb_dis.push(old_lb_dis[old_idx]);
            for mut entry in old_escrow[old_idx].iter().cloned() {
                let mut next_shares = vec![0.0; post_node_count];
                for (oi, mapped) in step_map.iter().enumerate() {
                    if let Some(new_id) = mapped
                        && oi < entry.node_shares.len()
                        && new_id.index() < post_node_count
                    {
                        next_shares[new_id.index()] += entry.node_shares[oi];
                    }
                }
                if next_shares.iter().sum::<f64>() > 0.0 {
                    entry.node_shares = next_shares;
                    next_escrow[new_idx].push(entry);
                } else {
                    *voided_agreement_flux_bits += entry.reward;
                    dropped_escrow_ids.push(entry.id);
                }
            }
        } else {
            next_susp.push(base_susp);
            next_r5a.push(false);
            next_lb_dis.push(0);
        }
    }

    for (old_idx, matched) in old_matched.iter().enumerate() {
        if !*matched {
            for entry in &old_escrow[old_idx] {
                *voided_agreement_flux_bits += entry.reward;
                dropped_escrow_ids.push(entry.id);
            }
        }
    }

    *is_suspended = next_susp;
    *r5a_primary_at_fault = next_r5a;
    *segment_loopback_disagreements = next_lb_dis;
    *escrowed_by_comp = next_escrow;
}

pub(super) fn comparator_cone_is_mature(
    circuit: &Circuit,
    economy: &EconomyState,
    comp: &ComparatorSite,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![comp.sub_node, comp.eqz_node];
    while let Some(node) = stack.pop() {
        if !visited.insert(node) {
            continue;
        }
        let Some(econ) = economy.nodes().get(node.index()) else {
            return false;
        };
        let is_comb_split = circuit.wire_delay() == WireDelayMode::Combinational
            && matches!(circuit.nodes().get(node.index()), Some(Primitive::Split));
        if !is_pure_boundary_split(circuit, node) && !is_comb_split && econ.juvenile_ticks > 0 {
            return false;
        }
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let crate::substrate::SignalSource::NodeOut { node: src, .. } = edge.src
            {
                stack.push(src);
            }
        }
    }
    true
}

pub(super) fn port_comparators_mature(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
) -> bool {
    economy
        .comparators()
        .iter()
        .filter(|c| c.target_port == target_port)
        .all(|c| comparator_cone_is_mature(circuit, economy, c))
}

pub(super) fn comparator_marginal_code_bits(
    circuit: &Circuit,
    comp: &ComparatorSite,
    split_code_tax: bool,
) -> f64 {
    let full = circuit_code_bits_with_tax(circuit, 0, split_code_tax);
    let mut without = circuit.clone();
    let mut removed = BTreeSet::new();
    removed.insert(comp.sub_node);
    removed.insert(comp.eqz_node);
    without.remove_nodes(&removed);
    let reduced = circuit_code_bits_with_tax(&without, 0, split_code_tax);
    (full - reduced).max(0.0)
}

pub(super) fn compute_register_target_reachability(
    circuit: &Circuit,
    compiled: &crate::substrate::CompiledCircuit,
    economy: &EconomyState,
) -> Vec<bool> {
    let node_count = circuit.node_count();
    let mut target_reachable = vec![false; node_count];
    let mut reverse_adj = vec![Vec::new(); node_count];
    let mut stack = Vec::new();

    for edge in circuit.edges() {
        if let SignalSource::NodeOut { node: src, .. } = edge.src
            && src.index() < node_count
        {
            match edge.dst {
                SignalSink::BoundaryOut(_) => {
                    if !target_reachable[src.index()] {
                        target_reachable[src.index()] = true;
                        stack.push(src.index());
                    }
                }
                SignalSink::NodeIn { node: dst, .. } if dst.index() < node_count => {
                    reverse_adj[dst.index()].push(src.index());
                }
                _ => {}
            }
        }
    }
    for comp in economy.comparators() {
        for root in [comp.eqz_node, comp.sub_node] {
            if root.index() < node_count && !target_reachable[root.index()] {
                target_reachable[root.index()] = true;
                stack.push(root.index());
            }
        }
    }
    while let Some(node) = stack.pop() {
        for &pred in &reverse_adj[node] {
            if !target_reachable[pred] {
                target_reachable[pred] = true;
                stack.push(pred);
            }
        }
    }

    let mut reg_reachable = vec![false; compiled.total_registers()];
    let mut reg_idx = 0usize;
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        if prim.is_stateful() {
            if reg_idx < reg_reachable.len() {
                reg_reachable[reg_idx] = target_reachable[idx];
            }
            reg_idx += 1;
        }
    }
    if circuit.wire_delay() == WireDelayMode::TicksPerHop {
        let mut base = compiled.explicit_delay_count();
        for edge in circuit.edges() {
            let reaches = match edge.dst {
                SignalSink::BoundaryOut(_) => true,
                SignalSink::NodeIn { node, .. } => {
                    target_reachable.get(node.index()).copied().unwrap_or(false)
                }
            };
            for s in 0..usize::from(edge.hops) {
                if base + s < reg_reachable.len() {
                    reg_reachable[base + s] = reaches;
                }
            }
            base += usize::from(edge.hops);
        }
    }
    reg_reachable
}

pub(super) fn injected_subgraph_register_depth(
    circuit: &Circuit,
    is_surviving: &[bool],
    start: NodeId,
) -> usize {
    fn rec(circuit: &Circuit, is_surviving: &[bool], node: NodeId, on_path: &mut [bool]) -> usize {
        if is_surviving.get(node.index()).copied().unwrap_or(false) || on_path[node.index()] {
            return 0;
        }
        on_path[node.index()] = true;
        let self_reg = usize::from(matches!(
            circuit.nodes().get(node.index()),
            Some(Primitive::Delay { .. })
        ));
        let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
        let mut max_up = 0usize;
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
            {
                let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
                let up = match edge.src {
                    SignalSource::BoundaryIn(_) => hop_regs,
                    SignalSource::NodeOut { node: src_node, .. } => {
                        if on_path[src_node.index()] {
                            0
                        } else if is_surviving.get(src_node.index()).copied().unwrap_or(false) {
                            hop_regs
                        } else {
                            hop_regs + rec(circuit, is_surviving, src_node, on_path)
                        }
                    }
                };
                max_up = max_up.max(up);
            }
        }
        on_path[node.index()] = false;
        self_reg + max_up
    }

    let mut on_path = vec![false; circuit.node_count()];
    rec(circuit, is_surviving, start, &mut on_path)
}

pub(super) fn settle_injected_tph_constant_subgraphs(
    editable: &mut EditableCircuit,
    is_surviving: &[bool],
    probe_evals: &mut u64,
) {
    let circuit = editable.circuit().clone();
    let compiled = editable.compiled().clone();
    if circuit.wire_delay() != WireDelayMode::TicksPerHop {
        return;
    }
    let node_count = circuit.node_count();
    let mut const_eligible = vec![false; node_count];
    for i in 0..node_count {
        if !is_surviving[i] && !circuit.nodes()[i].is_stateful() {
            const_eligible[i] = true;
        }
    }
    // Any node fed by BoundaryIn, a surviving node, or a Delay primitive is not a pure
    // newly-injected constant subgraph.
    let mut queue = Vec::new();
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node: dst, .. } = edge.dst
            && dst.index() < node_count
            && const_eligible[dst.index()]
        {
            let disqualified_src = match edge.src {
                SignalSource::BoundaryIn(_) => true,
                SignalSource::NodeOut { node: src, .. } => !const_eligible[src.index()],
            };
            if disqualified_src {
                const_eligible[dst.index()] = false;
                queue.push(dst);
            }
        }
    }
    while let Some(bad) = queue.pop() {
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: src, .. } = edge.src
                && src == bad
                && let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst.index() < node_count
                && const_eligible[dst.index()]
            {
                const_eligible[dst.index()] = false;
                queue.push(dst);
            }
        }
    }

    let mut settle_reg_indices = Vec::new();
    let mut base = compiled.explicit_delay_count();
    for edge in circuit.edges() {
        let hops = usize::from(edge.hops);
        if let SignalSource::NodeOut { node: src, .. } = edge.src
            && src.index() < node_count
            && const_eligible[src.index()]
        {
            for s in 0..hops {
                settle_reg_indices.push(base + s);
            }
        }
        base += hops;
    }
    if settle_reg_indices.is_empty() {
        return;
    }

    let mut probe = crate::substrate::ScalarState::new(&compiled);
    let _ = probe.set_registers(&compiled, editable.state().registers());
    let zeros_in = vec![0u64; usize::from(compiled.num_inputs())];
    let mut out = vec![0u64; usize::from(compiled.num_outputs())];
    for _ in 0..(node_count + 4) {
        *probe_evals = probe_evals.saturating_add(node_count as u64);
        if probe.step(&compiled, &zeros_in, &mut out).is_err() {
            return;
        }
    }
    let mut live_regs = editable.state().registers().to_vec();
    let probe_regs = probe.registers();
    for r in settle_reg_indices {
        if r < live_regs.len() && r < probe_regs.len() {
            live_regs[r] = probe_regs[r];
        }
    }
    let _ = editable.set_registers(&live_regs);
}

#[derive(Clone, Debug)]
pub(super) struct RecordedReplayFrame {
    pub(super) pre_regs: Vec<u64>,
    pub(super) input_buf: Vec<u64>,
    pub(super) facts: Vec<u64>,
    pub(super) pri_vals: Vec<u64>,
    pub(super) alt_vals: Vec<u64>,
    pub(super) eqz_vals: Vec<u64>,
}

pub(super) struct SleepLoopState<'a> {
    pub(super) grounded_channels: &'a [bool],
    pub(super) schedule: SleepSchedule,
    pub(super) consensus_thr: u64,
    pub(super) composed_old_to_new: &'a mut Vec<Option<NodeId>>,
    pub(super) sleep_edited: &'a mut bool,
    pub(super) minority_routes_pruned: &'a mut u64,
    pub(super) starvation_excisions: &'a mut u64,
    pub(super) is_suspended: &'a mut Vec<bool>,
    pub(super) r5a_primary_at_fault: &'a mut Vec<bool>,
    pub(super) segment_loopback_disagreements: &'a mut Vec<u64>,
    pub(super) escrowed_by_comp: &'a mut Vec<Vec<EscrowedSleepAgreement>>,
    pub(super) dropped_escrow_ids: &'a mut Vec<u64>,
    pub(super) voided_agreement_flux_bits: &'a mut f64,
}

#[derive(Clone, Debug)]
pub(super) struct EscrowedSleepAgreement {
    pub(super) id: u64,
    pub(super) reward: f64,
    pub(super) node_shares: Vec<f64>,
}
