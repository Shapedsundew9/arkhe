//! Removal of a refuted single cone.

use std::collections::BTreeSet;

use crate::structural::economy::ComparatorSite;
use crate::substrate::{Circuit, NodeId, Primitive, SignalSink, SignalSource};

fn live_nodes(circuit: &Circuit, comparators: &[ComparatorSite]) -> BTreeSet<NodeId> {
    let mut stack: Vec<NodeId> = comparators
        .iter()
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();
    stack.extend(circuit.edges().iter().filter_map(|e| match (e.src, e.dst) {
        (SignalSource::NodeOut { node, .. }, SignalSink::BoundaryOut(_)) => Some(node),
        _ => None,
    }));
    let mut live = BTreeSet::new();
    while let Some(node) = stack.pop() {
        if live.insert(node) {
            stack.extend(circuit.edges().iter().filter_map(|e| match (e.src, e.dst) {
                (SignalSource::NodeOut { node: src, .. }, SignalSink::NodeIn { node: dst, .. })
                    if dst == node =>
                {
                    Some(src)
                }
                _ => None,
            }));
        }
    }
    live
}

/// Disconnects `BoundaryOut(port)`, bypasses every `Split` left with one consumer and removes the
/// nodes that no longer reach a boundary output or a comparator.
pub(crate) fn prune_refuted_cone(
    circuit: &Circuit,
    port: u16,
    comparators: &[ComparatorSite],
) -> Option<(Circuit, Vec<Option<NodeId>>)> {
    let mut work = circuit.clone();
    let sink = SignalSink::BoundaryOut(port);
    let drivers: Vec<SignalSource> = circuit
        .edges()
        .iter()
        .filter_map(|e| (e.dst == sink).then_some(e.src))
        .collect();
    if drivers.is_empty() {
        return None;
    }
    for src in drivers {
        work.disconnect(src, sink);
    }
    let mut bypassed = BTreeSet::new();
    loop {
        let live = live_nodes(&work, comparators);
        let consumed = |dst: SignalSink| match dst {
            SignalSink::BoundaryOut(_) => true,
            SignalSink::NodeIn { node, .. } => live.contains(&node),
        };
        let lone = live.iter().copied().find_map(|split| {
            if work.nodes()[split.index()] != Primitive::Split || bypassed.contains(&split) {
                return None;
            }
            let uses: Vec<_> = work
                .edges()
                .iter()
                .filter(|e| {
                    matches!(e.src, SignalSource::NodeOut { node, .. } if node == split)
                        && consumed(e.dst)
                })
                .map(|e| (e.src, e.dst, e.hops))
                .collect();
            let feed = work
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: split,
                            port: 0,
                        }
                })
                .map(|e| (e.src, e.hops))?;
            (uses.len() == 1).then(|| (split, feed, uses[0]))
        });
        let Some((split, (feed, feed_hops), (src, dst, hops))) = lone else {
            let dead: BTreeSet<NodeId> = (0..work.node_count())
                .map(|i| NodeId(i as u32))
                .filter(|n| !live.contains(n) || bypassed.contains(n))
                .collect();
            let old_to_new = work.remove_nodes(&dead);
            work.compile().ok()?;
            return Some((work, old_to_new));
        };
        work.disconnect(src, dst);
        work.disconnect(
            feed,
            SignalSink::NodeIn {
                node: split,
                port: 0,
            },
        );
        work.connect_hops(feed, dst, feed_hops + hops);
        bypassed.insert(split);
    }
}
