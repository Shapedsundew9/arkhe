//! Canonical cone signatures (DR #69.6): the identity of one hypothesis.

use crate::substrate::{Circuit, NodeId, SignalSink, SignalSource};

fn source_expr(
    circuit: &Circuit,
    src: SignalSource,
    hops: u16,
    on_path: &mut Vec<NodeId>,
) -> String {
    let hop = if hops > 0 {
        format!("@{hops}")
    } else {
        String::new()
    };
    match src {
        SignalSource::BoundaryIn(c) => format!("in{c}{hop}"),
        SignalSource::NodeOut { node, port } => {
            // A back-reference names its target by distance up the path, not by node id.
            if let Some(up) = on_path.iter().rev().position(|&n| n == node) {
                return format!("^{up}{hop}");
            }
            on_path.push(node);
            let mut inputs: Vec<(u8, String)> = circuit
                .edges()
                .iter()
                .filter_map(|e| match e.dst {
                    SignalSink::NodeIn { node: n, port: p } if n == node => {
                        Some((p, e.src, e.hops))
                    }
                    _ => None,
                })
                .map(|(p, s, h)| (p, source_expr(circuit, s, h, on_path)))
                .collect();
            on_path.pop();
            inputs.sort();
            let args: Vec<String> = inputs.into_iter().map(|(_, s)| s).collect();
            format!(
                "{:?}.{port}({}){hop}",
                circuit.nodes()[node.index()],
                args.join(",")
            )
        }
    }
}

/// Canonical, node-id-free signature of the subcone at `src` behind `hops` registers.
#[must_use]
pub(crate) fn source_signature(circuit: &Circuit, src: SignalSource, hops: u16) -> String {
    source_expr(circuit, src, hops, &mut Vec::new())
}

/// Canonical, node-id-free structural signature of `port`'s causal cone and whether the cone
/// depends on boundary input channel `input` (`None` if the port is undriven).
#[must_use]
pub fn cone_signature(circuit: &Circuit, port: u16, input: u16) -> Option<(String, bool)> {
    let mut exprs: Vec<String> = Vec::new();
    let mut mask = 0u64;
    for edge in circuit
        .edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
    {
        exprs.push(source_expr(circuit, edge.src, edge.hops, &mut Vec::new()));
        mask |= crate::structural::cone_channel_mask(circuit, edge.src);
    }
    if exprs.is_empty() {
        return None;
    }
    exprs.sort();
    let depends = usize::from(input) < 64 && (mask >> input) & 1 == 1;
    Some((exprs.join("|"), depends))
}
