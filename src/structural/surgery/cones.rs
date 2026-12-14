use std::collections::{BTreeSet, VecDeque};

use crate::structural::economy::EconomyState;
use crate::substrate::{Circuit, NodeId, Primitive, SignalSink, SignalSource};

use super::rewire::{remap_sink, remap_source};

/// Returns the primary-derivation upstream cone of `BoundaryOut(port)` minus all registered
/// `ComparatorSite` subgraphs (`sub_node`, `eqz_node`, and exclusive `alt` nodes).
#[must_use]
pub fn primary_cone_nodes(
    circuit: &Circuit,
    economy: &EconomyState,
    port: u16,
) -> BTreeSet<NodeId> {
    let (mut cone, _) = port_upstream_cone_and_edges(circuit, port);
    for comp in economy.comparators() {
        cone.remove(&comp.sub_node);
        cone.remove(&comp.eqz_node);
    }
    let comp_excl = comparator_exclusive_nodes(circuit, economy);
    for node in comp_excl {
        cone.remove(&node);
    }
    cone
}

/// Returns shared `Primitive::Split` fan-out tap nodes whose extra fan-out branch only exists to
/// feed registered [`ComparatorSite`] subgraphs (i.e., collapsing registered comparators reduces the
/// `Split` to `<= 1` non-comparator consumer while leaving unregistered free-rider `Split`s intact).
#[must_use]
pub fn comparator_tap_split_nodes(circuit: &Circuit, economy: &EconomyState) -> BTreeSet<NodeId> {
    let comps = economy.comparators();
    if comps.is_empty() {
        return BTreeSet::new();
    }
    let mut comp_nodes = comparator_exclusive_nodes(circuit, economy);
    for comp in comps {
        comp_nodes.insert(comp.sub_node);
        comp_nodes.insert(comp.eqz_node);
    }

    let n = circuit.node_count();
    let mut out_edges: Vec<Vec<(usize, Option<NodeId>)>> = vec![Vec::new(); n];
    for (ei, edge) in circuit.edges().iter().enumerate() {
        if let SignalSource::NodeOut { node: src, .. } = edge.src {
            let dst_node = match edge.dst {
                SignalSink::NodeIn { node, .. } => Some(node),
                SignalSink::BoundaryOut(_) => None,
            };
            out_edges[src.index()].push((ei, dst_node));
        }
    }

    let mut eliminated_edge = vec![false; circuit.edges().len()];
    for (ei, edge) in circuit.edges().iter().enumerate() {
        if let SignalSink::NodeIn { node, .. } = edge.dst
            && comp_nodes.contains(&node)
        {
            eliminated_edge[ei] = true;
        }
    }

    let mut tap_splits = BTreeSet::new();
    loop {
        let mut changed = false;
        for (idx, edges) in out_edges.iter().enumerate().take(n) {
            if circuit.nodes()[idx] != Primitive::Split {
                continue;
            }
            let node = NodeId(u32::try_from(idx).expect("node index fits in u32"));
            if comp_nodes.contains(&node) || tap_splits.contains(&node) {
                continue;
            }
            let mut surv = 0usize;
            let mut elim = 0usize;
            for &(ei, _) in edges {
                if eliminated_edge[ei] {
                    elim += 1;
                } else {
                    surv += 1;
                }
            }
            if elim > 0 && surv <= 1 {
                tap_splits.insert(node);
                changed = true;
                if surv == 0 {
                    for (ei, edge) in circuit.edges().iter().enumerate() {
                        if matches!(edge.dst, SignalSink::NodeIn { node: d, .. } if d == node)
                            && !eliminated_edge[ei]
                        {
                            eliminated_edge[ei] = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    tap_splits
}

/// Returns [`primary_cone_nodes`] excluding pure registered-comparator tap `Split` nodes from
/// [`comparator_tap_split_nodes`].
#[must_use]
pub fn primary_cone_nodes_without_comparator_taps(
    circuit: &Circuit,
    economy: &EconomyState,
    port: u16,
) -> BTreeSet<NodeId> {
    let mut cone = primary_cone_nodes(circuit, economy, port);
    for tap in comparator_tap_split_nodes(circuit, economy) {
        cone.remove(&tap);
    }
    cone
}

pub(super) fn comparator_exclusive_nodes(
    circuit: &Circuit,
    economy: &EconomyState,
) -> BTreeSet<NodeId> {
    let comps = economy.comparators();
    if comps.is_empty() {
        return BTreeSet::new();
    }
    let mut boundary_live = BTreeSet::new();
    let mut stack = Vec::new();
    for edge in circuit.edges() {
        if let SignalSink::BoundaryOut(_) = edge.dst
            && let SignalSource::NodeOut { node, .. } = edge.src
            && boundary_live.insert(node)
        {
            stack.push(node);
        }
    }
    while let Some(node) = stack.pop() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && boundary_live.insert(src)
            {
                stack.push(src);
            }
        }
    }

    let mut excl = BTreeSet::new();
    let mut c_stack: Vec<NodeId> = comps
        .iter()
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();
    while let Some(node) = c_stack.pop() {
        if boundary_live.contains(&node) || !excl.insert(node) {
            continue;
        }
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
            {
                c_stack.push(src);
            }
        }
    }
    excl
}

pub(super) fn compute_live_target_reachable(
    edges: &[(SignalSource, SignalSink)],
    node_count: usize,
    protected: &BTreeSet<NodeId>,
) -> Vec<bool> {
    let mut live = vec![false; node_count];
    let mut stack = Vec::new();
    let mut reverse_adj: Vec<Vec<NodeId>> = vec![Vec::new(); node_count];
    for &(src, dst) in edges {
        if let SignalSource::NodeOut { node: src_n, .. } = src
            && src_n.index() < node_count
        {
            match dst {
                SignalSink::BoundaryOut(_) => {
                    if !live[src_n.index()] {
                        live[src_n.index()] = true;
                        stack.push(src_n);
                    }
                }
                SignalSink::NodeIn { node: dst_n, .. } if dst_n.index() < node_count => {
                    reverse_adj[dst_n.index()].push(src_n);
                }
                _ => {}
            }
        }
    }
    for &p in protected {
        if p.index() < node_count && !live[p.index()] {
            live[p.index()] = true;
            stack.push(p);
        }
    }
    while let Some(node) = stack.pop() {
        for &pred in &reverse_adj[node.index()] {
            if !live[pred.index()] {
                live[pred.index()] = true;
                stack.push(pred);
            }
        }
    }
    live
}

pub(super) fn collect_upstream_sources_bfs(circuit: &Circuit, root: NodeId) -> Vec<SignalSource> {
    let mut sources = Vec::new();
    let mut seen_sources = BTreeSet::new();
    let mut visited_nodes: BTreeSet<NodeId> = [root].into_iter().collect();
    let mut queue = VecDeque::new();
    queue.push_back(root);
    while let Some(node) = queue.pop_front() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
            {
                if seen_sources.insert(edge.src) {
                    sources.push(edge.src);
                }
                if let SignalSource::NodeOut { node: src_n, .. } = edge.src
                    && visited_nodes.insert(src_n)
                {
                    queue.push_back(src_n);
                }
            }
        }
    }
    sources
}

pub(super) fn signal_source_frame_value(
    src: SignalSource,
    input_frame: &[u64],
    node_outs: &[u64],
    width: crate::substrate::Width,
) -> Option<u64> {
    match src {
        SignalSource::BoundaryIn(c) => input_frame.get(usize::from(c)).map(|&v| width.normalize(v)),
        SignalSource::NodeOut { node, .. } => {
            node_outs.get(node.index()).map(|&v| width.normalize(v))
        }
    }
}

pub(super) fn min_hop_distance(circuit: &Circuit, from: SignalSource, to: NodeId) -> Option<usize> {
    let node_count = circuit.node_count();
    let mut dist = vec![usize::MAX; node_count];
    let mut queue = VecDeque::new();
    for edge in circuit.edges() {
        if edge.src == from
            && let SignalSink::NodeIn { node: dst, .. } = edge.dst
            && dst.index() < node_count
        {
            let h = usize::from(edge.hops);
            if h < dist[dst.index()] {
                dist[dst.index()] = h;
                queue.push_back(dst);
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        let d = dist[cur.index()];
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: src, .. } = edge.src
                && src == cur
                && let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst.index() < node_count
            {
                let nd = d.saturating_add(usize::from(edge.hops));
                if nd < dist[dst.index()] {
                    dist[dst.index()] = nd;
                    queue.push_back(dst);
                }
            }
        }
    }
    let res = dist.get(to.index()).copied().unwrap_or(usize::MAX);
    (res != usize::MAX).then_some(res)
}

pub(crate) fn port_upstream_cone_and_edges(
    circuit: &Circuit,
    out_port: u16,
) -> (BTreeSet<NodeId>, BTreeSet<(SignalSource, SignalSink)>) {
    let mut cone_nodes = BTreeSet::new();
    let mut cone_edges = BTreeSet::new();
    let mut stack = Vec::new();
    let target = SignalSink::BoundaryOut(out_port);
    for edge in circuit.edges() {
        let (src, dst) = (edge.src, edge.dst);
        if dst == target {
            cone_edges.insert((src, dst));
            if let SignalSource::NodeOut { node, .. } = src
                && cone_nodes.insert(node)
            {
                stack.push(node);
            }
        }
    }
    while let Some(node) = stack.pop() {
        for edge in circuit.edges() {
            let (src, dst) = (edge.src, edge.dst);
            if let SignalSink::NodeIn { node: dst_node, .. } = dst
                && dst_node == node
            {
                cone_edges.insert((src, dst));
                if let SignalSource::NodeOut { node: src_node, .. } = src
                    && cone_nodes.insert(src_node)
                {
                    stack.push(src_node);
                }
            }
        }
    }
    (cone_nodes, cone_edges)
}

pub(crate) fn port_uses_boundary_in(circuit: &Circuit, out_port: u16) -> bool {
    let (_, cone_edges) = port_upstream_cone_and_edges(circuit, out_port);
    cone_edges
        .iter()
        .any(|&(src, _)| matches!(src, SignalSource::BoundaryIn(_)))
}

/// Returns true if all nodes in the upstream cone of `out_port` are mature (§2.4).
pub(crate) fn port_is_cone_mature(
    circuit: &Circuit,
    economy: &crate::structural::economy::EconomyState,
    out_port: u16,
) -> bool {
    let (cone_nodes, _) = port_upstream_cone_and_edges(circuit, out_port);
    cone_nodes.iter().all(|&node| {
        economy
            .nodes()
            .get(node.index())
            .is_none_or(|n| n.juvenile_ticks == 0)
    })
}

/// Returns true if `out_port` is not driven or has non-zero positive ancestry share (§2.4).
pub(crate) fn port_is_primed(
    circuit: &Circuit,
    ancestry: &crate::structural::sensitivity::CausalAncestry,
    out_port: u16,
) -> bool {
    let is_driven = circuit
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    !is_driven
        || ancestry
            .port_shares
            .get(out_port as usize)
            .is_some_and(|shares| shares.iter().sum::<f64>() > 0.0)
}

pub(crate) fn port_cone_changed(
    old_circuit: &Circuit,
    new_circuit: &Circuit,
    old_to_new: &[Option<NodeId>],
    out_port: u16,
) -> bool {
    let (old_nodes, old_edges) = port_upstream_cone_and_edges(old_circuit, out_port);
    let (new_nodes, new_edges) = port_upstream_cone_and_edges(new_circuit, out_port);
    if old_nodes.len() != new_nodes.len() || old_edges.len() != new_edges.len() {
        return true;
    }
    for &old_node in &old_nodes {
        let Some(new_node) = old_to_new.get(old_node.index()).copied().flatten() else {
            return true;
        };
        if !new_nodes.contains(&new_node)
            || old_circuit.nodes().get(old_node.index())
                != new_circuit.nodes().get(new_node.index())
        {
            return true;
        }
    }
    for &(src, dst) in &old_edges {
        let Some(mapped_src) = remap_source(src, old_to_new) else {
            return true;
        };
        let Some(mapped_dst) = remap_sink(dst, old_to_new) else {
            return true;
        };
        if !new_edges.contains(&(mapped_src, mapped_dst)) {
            return true;
        }
    }
    false
}

fn find_existing_width_conversion(
    circuit: &Circuit,
    src: SignalSource,
    dst_w: crate::substrate::Width,
) -> Option<SignalSource> {
    let src_w = circuit.source_width(src);
    let want_trunc = src_w.bits() > dst_w.bits();
    let matches_conv = |node: NodeId| -> bool {
        circuit.node_input_width(node) == src_w
            && match circuit.nodes().get(node.index()) {
                Some(Primitive::Trunc { dst_width }) if want_trunc => *dst_width == dst_w,
                Some(Primitive::Ext { dst_width }) if !want_trunc => *dst_width == dst_w,
                _ => false,
            }
    };
    for edge in circuit.edges() {
        if edge.src == src
            && let SignalSink::NodeIn { node, port: 0 } = edge.dst
            && matches_conv(node)
        {
            return Some(SignalSource::NodeOut { node, port: 0 });
        }
    }
    if circuit.wire_delay() == crate::substrate::WireDelayMode::Combinational {
        let mut root = src;
        let mut seen_up = BTreeSet::new();
        while let SignalSource::NodeOut { node, .. } = root {
            if circuit.nodes().get(node.index()) != Some(&Primitive::Split) || !seen_up.insert(node)
            {
                break;
            }
            if let Some(in_e) = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::NodeIn { node, port: 0 })
            {
                root = in_e.src;
            } else {
                break;
            }
        }
        let mut queue = VecDeque::from([root]);
        let mut seen = BTreeSet::new();
        while let Some(cur) = queue.pop_front() {
            for edge in circuit.edges() {
                if edge.src == cur
                    && let SignalSink::NodeIn { node, port: 0 } = edge.dst
                {
                    if matches_conv(node) {
                        return Some(SignalSource::NodeOut { node, port: 0 });
                    }
                    if circuit.nodes().get(node.index()) == Some(&Primitive::Split)
                        && seen.insert(node)
                    {
                        queue.push_back(SignalSource::NodeOut { node, port: 0 });
                        queue.push_back(SignalSource::NodeOut { node, port: 1 });
                    }
                }
            }
        }
    }
    None
}

/// Ensures `src` outputs width `dst_w` by reusing an existing matching `Trunc`/`Ext` node when
/// available or appending a new `Trunc`/`Ext` node after `tap_source`.
pub(crate) fn ensure_signal_width(
    circuit: &mut Circuit,
    src: SignalSource,
    dst_w: crate::substrate::Width,
) -> SignalSource {
    let src_w = circuit.source_width(src);
    if src_w == dst_w {
        return src;
    }
    if let Some(existing) = find_existing_width_conversion(circuit, src, dst_w) {
        return existing;
    }
    let tapped = crate::structural::graph_edit::tap_source(circuit, src);
    let prim = if src_w.bits() > dst_w.bits() {
        Primitive::Trunc { dst_width: dst_w }
    } else {
        Primitive::Ext { dst_width: dst_w }
    };
    let conv = circuit.add_node_with_width(prim, src_w);
    circuit.connect(
        tapped,
        SignalSink::NodeIn {
            node: conv,
            port: 0,
        },
    );
    SignalSource::NodeOut {
        node: conv,
        port: 0,
    }
}

/// Ensures `src` matches `dst_w` (converting via `Trunc`/`Ext` if needed) and taps it for fanout.
pub(crate) fn tap_source_with_width(
    circuit: &mut Circuit,
    src: SignalSource,
    dst_w: crate::substrate::Width,
) -> SignalSource {
    let typed = ensure_signal_width(circuit, src, dst_w);
    crate::structural::graph_edit::tap_source(circuit, typed)
}
