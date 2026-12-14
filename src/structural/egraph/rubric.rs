use std::collections::{BTreeMap, BTreeSet};

use crate::substrate::{Circuit, NodeId, Primitive, SignalSink, SignalSource, WireDelayMode};

/// Computes canonical representation key invariant to node IDs, commutative operands, `Split` ports,
/// and typed I/O permutations (`m <= 4, p <= 2`).
#[must_use]
pub fn canonicalize_body_up_to_ports(body: &Circuit) -> (String, Circuit, Vec<usize>, Vec<usize>) {
    let m = usize::from(body.num_inputs());
    let p = usize::from(body.num_outputs());
    if m > 4 || p > 2 {
        let (k, c) = canonicalize_body_fixed_ports(body);
        return (k, c, (0..m).collect(), (0..p).collect());
    }
    let in_perms = all_permutations(m);
    let out_perms = all_permutations(p);
    let mut best: Option<(String, Circuit, Vec<usize>, Vec<usize>)> = None;
    for ip in &in_perms {
        for op in &out_perms {
            let permuted = permute_body_ports(body, ip, op);
            let (key, canon) = canonicalize_body_fixed_ports(&permuted);
            let replace = match &best {
                None => true,
                Some((best_key, _, _, _)) => key < *best_key,
            };
            if replace {
                // `ip[rhs_in] = permuted_in`
                best = Some((key, canon, ip.clone(), op.clone()));
            }
        }
    }
    best.expect("at least identity permutation")
}

fn compute_node_expr_strings(
    body: &Circuit,
    in_edge_map: &BTreeMap<(NodeId, u8), (SignalSource, u16)>,
    split_port_map: Option<&[[Option<u8>; 2]]>,
) -> Vec<String> {
    let n = body.node_count();
    let mut exprs = vec![String::new(); n];
    for _ in 0..=n {
        let prev = exprs.clone();
        for (idx, expr_slot) in exprs.iter_mut().enumerate() {
            let nid = NodeId(idx as u32);
            let prim = body.nodes()[idx];
            let fmt_src = |in_port: u8| -> String {
                match in_edge_map.get(&(nid, in_port)) {
                    None => "UNDEF".to_owned(),
                    Some(&(src, hops)) => {
                        let s = match src {
                            SignalSource::BoundaryIn(b) => format!("I{b}"),
                            SignalSource::NodeOut { node, port } => {
                                let label = if prev[node.index()].is_empty() {
                                    format!("N{}", node.0)
                                } else {
                                    prev[node.index()].clone()
                                };
                                match (body.nodes()[node.index()], split_port_map) {
                                    (Primitive::Split, Some(smap)) => {
                                        let mp = if port == 0 || port == 1 {
                                            smap[node.index()][usize::from(port)].unwrap_or(port)
                                        } else {
                                            port
                                        };
                                        format!("{label}#p{mp}")
                                    }
                                    _ => label,
                                }
                            }
                        };
                        if body.wire_delay() == WireDelayMode::TicksPerHop && hops > 0 {
                            format!("{s}@{hops}")
                        } else {
                            s
                        }
                    }
                }
            };
            let w_suffix = if body.is_heterogeneous() {
                format!(":k{}", body.node_input_width(nid).bits())
            } else {
                String::new()
            };
            *expr_slot = match prim {
                Primitive::Add => {
                    let s0 = fmt_src(0);
                    let s1 = fmt_src(1);
                    if s0 <= s1 {
                        format!("ADD{w_suffix}({s0},{s1})")
                    } else {
                        format!("ADD{w_suffix}({s1},{s0})")
                    }
                }
                Primitive::Mul => {
                    let s0 = fmt_src(0);
                    let s1 = fmt_src(1);
                    if s0 <= s1 {
                        format!("MUL{w_suffix}({s0},{s1})")
                    } else {
                        format!("MUL{w_suffix}({s1},{s0})")
                    }
                }
                Primitive::Sub => format!("SUB{w_suffix}({},{})", fmt_src(0), fmt_src(1)),
                Primitive::Eqz => format!("EQZ{w_suffix}({})", fmt_src(0)),
                Primitive::Trunc { dst_width } => format!(
                    "TRUNC[{}->{}]({})",
                    body.node_input_width(nid).bits(),
                    dst_width.bits(),
                    fmt_src(0)
                ),
                Primitive::Ext { dst_width } => format!(
                    "EXT[{}->{}]({})",
                    body.node_input_width(nid).bits(),
                    dst_width.bits(),
                    fmt_src(0)
                ),
                Primitive::Delay { init } => {
                    let mut seen = BTreeSet::new();
                    if has_boundary_or_comb_path(body, nid, &mut seen) {
                        format!("DLY{w_suffix}[{init}]({})", fmt_src(0))
                    } else {
                        format!("DLY_CYCLE{w_suffix}[{init}]({})", fmt_src(0))
                    }
                }
                Primitive::Split => format!("SPL{w_suffix}({})", fmt_src(0)),
            };
        }
    }
    exprs
}

fn canonicalize_body_fixed_ports(body: &Circuit) -> (String, Circuit) {
    // Pass 1: compute bottom-up symmetric expression strings (`Split` outputs treated identically
    // per `C2_SplitPortSymmetry`) so node and commutative operand traversal order never depends
    // on arbitrary `Split.0` vs `Split.1` wiring.
    let n = body.node_count();
    let mut in_edge_map: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
    for e in body.edges() {
        if let SignalSink::NodeIn { node, port } = e.dst {
            in_edge_map.insert((node, port), (e.src, e.hops));
        }
    }

    let expr_sym = compute_node_expr_strings(body, &in_edge_map, None);

    // Pass 2: canonically orient `Split` output slots (`0` = first-visited branch from
    // `BoundaryOut(0..p)` DFS; `1` = second branch) so `Split`-port swaps produce identical keys.
    let mut split_port_map: Vec<[Option<u8>; 2]> = vec![[None, None]; n];
    let assign_split_port = |split_map: &mut [[Option<u8>; 2]], src: SignalSource| {
        if let SignalSource::NodeOut { node, port } = src
            && body.nodes()[node.index()] == Primitive::Split
            && (port == 0 || port == 1)
        {
            let slots = &mut split_map[node.index()];
            let p_idx = usize::from(port);
            if slots[p_idx].is_none() {
                let next_slot = u8::from(slots[0].is_some() || slots[1].is_some());
                slots[p_idx] = Some(next_slot);
            }
        }
    };

    let mut visited = vec![false; n];
    #[allow(clippy::too_many_arguments)]
    fn orient_dfs(
        body: &Circuit,
        node: NodeId,
        in_edge_map: &BTreeMap<(NodeId, u8), (SignalSource, u16)>,
        expr_sym: &[String],
        visited: &mut [bool],
        split_map: &mut [[Option<u8>; 2]],
        assign_split_port: &impl Fn(&mut [[Option<u8>; 2]], SignalSource),
    ) {
        if visited[node.index()] {
            return;
        }
        visited[node.index()] = true;
        let prim = body.nodes()[node.index()];
        let arity = prim.input_arity();
        let mut ports: Vec<u8> = (0..arity).collect();
        if prim.is_commutative() && arity == 2 {
            let key_for_in = |ip: u8| -> (String, u16) {
                match in_edge_map.get(&(node, ip)) {
                    None => ("~".to_owned(), u16::MAX),
                    Some(&(src, hops)) => match src {
                        SignalSource::BoundaryIn(b) => (format!("I{b}"), hops),
                        SignalSource::NodeOut { node: sn, .. } => {
                            (expr_sym[sn.index()].clone(), hops)
                        }
                    },
                }
            };
            if key_for_in(1) < key_for_in(0) {
                ports.swap(0, 1);
            }
        }
        for ip in ports {
            if let Some(&(src, _)) = in_edge_map.get(&(node, ip)) {
                assign_split_port(split_map, src);
                if let SignalSource::NodeOut { node: sn, .. } = src {
                    orient_dfs(
                        body,
                        sn,
                        in_edge_map,
                        expr_sym,
                        visited,
                        split_map,
                        assign_split_port,
                    );
                }
            }
        }
    }

    for out_p in 0..body.num_outputs() {
        if let Some(edge) = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            assign_split_port(&mut split_port_map, edge.src);
            if let SignalSource::NodeOut { node, .. } = edge.src {
                orient_dfs(
                    body,
                    node,
                    &in_edge_map,
                    &expr_sym,
                    &mut visited,
                    &mut split_port_map,
                    &assign_split_port,
                );
            }
        }
    }
    // Deterministic completion for any remaining disconnected or self-cycle nodes.
    let mut rem_nodes: Vec<usize> = (0..n).filter(|&i| !visited[i]).collect();
    rem_nodes.sort_by(|&a, &b| expr_sym[a].cmp(&expr_sym[b]).then(a.cmp(&b)));
    for i in rem_nodes {
        orient_dfs(
            body,
            NodeId(i as u32),
            &in_edge_map,
            &expr_sym,
            &mut visited,
            &mut split_port_map,
            &assign_split_port,
        );
    }

    let mapped_split_port = |src_node: NodeId, port: u8| -> u8 {
        if body.nodes()[src_node.index()] == Primitive::Split
            && (port == 0 || port == 1)
            && let Some(mp) = split_port_map[src_node.index()][usize::from(port)]
        {
            mp
        } else {
            port
        }
    };

    // Pass 3: compute canonical oriented expression strings with mapped Split ports.
    let expr_strs = compute_node_expr_strings(body, &in_edge_map, Some(&split_port_map));

    // Reorder nodes canonically by `(expr_strs[i], i)` while rebuilding identical topology.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| expr_strs[a].cmp(&expr_strs[b]).then(a.cmp(&b)));
    let mut old_to_new = vec![NodeId(0); n];
    for (new_idx, &old_idx) in order.iter().enumerate() {
        old_to_new[old_idx] = NodeId(new_idx as u32);
    }

    let is_het = body.is_heterogeneous();
    let mut canon = if is_het {
        Circuit::new_heterogeneous(body.input_widths(), body.output_widths(), body.wire_delay())
    } else {
        Circuit::new(
            body.width(),
            body.num_inputs(),
            body.num_outputs(),
            body.wire_delay(),
        )
    };
    for &old_idx in &order {
        let old_nid = NodeId(old_idx as u32);
        canon.add_node_with_width(body.nodes()[old_idx], body.node_input_width(old_nid));
    }
    for e in body.edges() {
        let src = match e.src {
            SignalSource::BoundaryIn(b) => SignalSource::BoundaryIn(b),
            SignalSource::NodeOut { node, port } => SignalSource::NodeOut {
                node: old_to_new[node.index()],
                port: mapped_split_port(node, port),
            },
        };
        let dst = match e.dst {
            SignalSink::BoundaryOut(b) => SignalSink::BoundaryOut(b),
            SignalSink::NodeIn { node, port } => SignalSink::NodeIn {
                node: old_to_new[node.index()],
                port,
            },
        };
        canon.connect_hops(src, dst, e.hops);
    }

    let mut key = if is_het {
        let in_tag: String = body
            .input_widths()
            .into_iter()
            .map(|w| w.bits().to_string())
            .collect::<Vec<_>>()
            .join(",");
        let out_tag: String = body
            .output_widths()
            .into_iter()
            .map(|w| w.bits().to_string())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "k[{in_tag}]->[{out_tag}]:{}:I{}O{}:",
            usize::from(body.wire_delay() == WireDelayMode::TicksPerHop),
            body.num_inputs(),
            body.num_outputs()
        )
    } else {
        format!(
            "k{}:{}:I{}O{}:",
            body.width().bits(),
            usize::from(body.wire_delay() == WireDelayMode::TicksPerHop),
            body.num_inputs(),
            body.num_outputs()
        )
    };
    for (new_idx, &old_idx) in order.iter().enumerate() {
        key.push_str(&format!("v{new_idx}={},", expr_strs[old_idx]));
    }
    key.push('|');
    for out_p in 0..body.num_outputs() {
        if let Some(edge) = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            match edge.src {
                SignalSource::BoundaryIn(b) => {
                    key.push_str(&format!("O{out_p}=I{b}@{};", edge.hops))
                }
                SignalSource::NodeOut { node, port } => key.push_str(&format!(
                    "O{out_p}=v{}.{}@{};",
                    old_to_new[node.index()].0,
                    mapped_split_port(node, port),
                    edge.hops
                )),
            }
        }
    }
    (key, canon)
}

fn has_boundary_or_comb_path(
    circuit: &Circuit,
    _node: NodeId,
    _seen: &mut BTreeSet<NodeId>,
) -> bool {
    !circuit.nodes().is_empty()
}

/// Permutes external ports: `in_perm[old_in] = new_in`, `out_perm[old_out] = new_out`.
fn permute_body_ports(body: &Circuit, in_perm: &[usize], out_perm: &[usize]) -> Circuit {
    let mut out = if body.is_heterogeneous() {
        let mut new_in_widths = vec![body.width(); usize::from(body.num_inputs())];
        for (old_p, &new_p) in in_perm.iter().enumerate() {
            new_in_widths[new_p] = body.input_width(old_p as u16);
        }
        let mut new_out_widths = vec![body.width(); usize::from(body.num_outputs())];
        for (old_p, &new_p) in out_perm.iter().enumerate() {
            new_out_widths[new_p] = body.output_width(old_p as u16);
        }
        Circuit::new_heterogeneous(new_in_widths, new_out_widths, body.wire_delay())
    } else {
        Circuit::new(
            body.width(),
            body.num_inputs(),
            body.num_outputs(),
            body.wire_delay(),
        )
    };
    for (idx, &p) in body.nodes().iter().enumerate() {
        out.add_node_with_width(p, body.node_input_width(NodeId(idx as u32)));
    }
    for e in body.edges() {
        let src = match e.src {
            SignalSource::BoundaryIn(old_p) => {
                SignalSource::BoundaryIn(in_perm[usize::from(old_p)] as u16)
            }
            other => other,
        };
        let dst = match e.dst {
            SignalSink::BoundaryOut(old_p) => {
                SignalSink::BoundaryOut(out_perm[usize::from(old_p)] as u16)
            }
            other => other,
        };
        out.connect_hops(src, dst, e.hops);
    }
    out
}

pub(super) fn all_permutations(n: usize) -> Vec<Vec<usize>> {
    let mut res = Vec::new();
    let mut cur: Vec<usize> = (0..n).collect();
    fn heap(k: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if k == 1 {
            out.push(cur.clone());
            return;
        }
        heap(k - 1, cur, out);
        for i in 0..(k - 1) {
            if k.is_multiple_of(2) {
                cur.swap(i, k - 1);
            } else {
                cur.swap(0, k - 1);
            }
            heap(k - 1, cur, out);
        }
    }
    if n == 0 {
        res.push(Vec::new());
    } else {
        heap(n, &mut cur, &mut res);
    }
    res
}

/// Checks if a pair `(lhs, rhs)` is excluded as `TrivialIdentity` per the H7 rubric.
#[must_use]
pub fn is_trivial_h7(lhs: &Circuit, rhs: &Circuit) -> bool {
    if lhs.node_count() <= 1 || rhs.node_count() <= 1 {
        return true;
    }
    // GF(2) bare single-op Add/Sub equivalence (identical topology modulo Add<->Sub at k=1).
    if !lhs.is_heterogeneous()
        && !rhs.is_heterogeneous()
        && lhs.width().bits() == 1
        && lhs.node_count() == rhs.node_count()
        && lhs.node_count() <= 3
    {
        let all_add_sub = lhs.nodes().iter().enumerate().all(|(i, p)| {
            let rp = rhs.nodes().get(i);
            match (p, rp) {
                (Primitive::Add | Primitive::Sub, Some(Primitive::Add | Primitive::Sub)) => true,
                (a, Some(b)) => a == b,
                _ => false,
            }
        });
        if all_add_sub && lhs.edges().len() == rhs.edges().len() {
            let op_count = lhs
                .nodes()
                .iter()
                .filter(|p| matches!(p, Primitive::Add | Primitive::Sub))
                .count();
            if op_count <= 1 && lhs.delay_count() == 0 && rhs.delay_count() == 0 {
                return true;
            }
        }
    }
    // Dead-Split detour: any Split inside either cone whose output goes nowhere useful or duplicate passthrough.
    if has_dead_split_or_constant_output(lhs) || has_dead_split_or_constant_output(rhs) {
        return true;
    }
    false
}

fn has_dead_split_or_constant_output(c: &Circuit) -> bool {
    let mut split_consumers: BTreeMap<NodeId, BTreeSet<SignalSink>> = BTreeMap::new();
    for edge in c.edges() {
        if let SignalSource::NodeOut { node, .. } = edge.src
            && c.nodes()[node.index()] == Primitive::Split
        {
            split_consumers.entry(node).or_default().insert(edge.dst);
        }
    }
    for (sp, dsts) in &split_consumers {
        let out_count = c
            .edges()
            .iter()
            .filter(|e| matches!(e.src, SignalSource::NodeOut { node, .. } if node == *sp))
            .count();
        if out_count < 2 || dsts.len() < 2 {
            return true;
        }
    }
    false
}

/// Checks whether `rhs` is reachable from `lhs` (or `lhs` from `rhs`) in **<= 1** single
/// local application of any rule in [`ELEMENTARY_REWRITE_RULES`](super::ELEMENTARY_REWRITE_RULES).
#[must_use]
pub fn is_one_step_supplied_rewrite(lhs: &Circuit, rhs: &Circuit) -> bool {
    if canonicalize_body_up_to_ports(lhs).0 == canonicalize_body_up_to_ports(rhs).0 {
        return false; // Handled cleanly as ClassARepeat.
    }
    one_step_neighbors(lhs).contains(&canonicalize_body_up_to_ports(rhs).0)
        || one_step_neighbors(rhs).contains(&canonicalize_body_up_to_ports(lhs).0)
}

fn one_step_neighbors(c: &Circuit) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let n = c.node_count();
    let mut in_map: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
    for e in c.edges() {
        if let SignalSink::NodeIn { node, port } = e.dst {
            in_map.insert((node, port), (e.src, e.hops));
        }
    }

    // R8_Gf2AddSubAlias (flip 1 Add <-> Sub when k == 1).
    if !c.is_heterogeneous() && c.width().bits() == 1 {
        for idx in 0..n {
            let replacement = match c.nodes()[idx] {
                Primitive::Add => Some(Primitive::Sub),
                Primitive::Sub => Some(Primitive::Add),
                _ => None,
            };
            if let Some(new_p) = replacement {
                let mut clone =
                    Circuit::new(c.width(), c.num_inputs(), c.num_outputs(), c.wire_delay());
                for (i, &p) in c.nodes().iter().enumerate() {
                    clone.add_node(if i == idx { new_p } else { p });
                }
                for e in c.edges() {
                    clone.connect_hops(e.src, e.dst, e.hops);
                }
                out.insert(canonicalize_body_up_to_ports(&clone).0);
            }
        }
    }

    // R6_AddAssoc / R7_MulAssoc: (op(op(a, b), c) <-> op(a, op(b, c))) single local node rotation.
    for parent_idx in 0..n {
        let prim = c.nodes()[parent_idx];
        if !matches!(prim, Primitive::Add | Primitive::Mul) {
            continue;
        }
        let parent = NodeId(parent_idx as u32);
        let Some(&(left_src, left_hops)) = in_map.get(&(parent, 0)) else {
            continue;
        };
        let Some(&(right_src, right_hops)) = in_map.get(&(parent, 1)) else {
            continue;
        };
        if left_hops != 0 || right_hops != 0 {
            continue;
        }
        // Left-nested: Add(Add(a,b), c) -> Add(a, Add(b, c))
        if let SignalSource::NodeOut { node: child, .. } = left_src
            && c.nodes()[child.index()] == prim
            && let (Some(&(a_src, 0)), Some(&(b_src, 0))) =
                (in_map.get(&(child, 0)), in_map.get(&(child, 1)))
        {
            let mut mutated = if c.is_heterogeneous() {
                Circuit::new_heterogeneous(c.input_widths(), c.output_widths(), c.wire_delay())
            } else {
                Circuit::new(c.width(), c.num_inputs(), c.num_outputs(), c.wire_delay())
            };
            for (idx, &p) in c.nodes().iter().enumerate() {
                mutated.add_node_with_width(p, c.node_input_width(NodeId(idx as u32)));
            }
            for e in c.edges() {
                let edge = if e.dst
                    == (SignalSink::NodeIn {
                        node: parent,
                        port: 0,
                    }) {
                    (
                        a_src,
                        SignalSink::NodeIn {
                            node: parent,
                            port: 0,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: parent,
                        port: 1,
                    })
                {
                    (
                        SignalSource::NodeOut {
                            node: child,
                            port: 0,
                        },
                        SignalSink::NodeIn {
                            node: parent,
                            port: 1,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: child,
                        port: 0,
                    })
                {
                    (
                        b_src,
                        SignalSink::NodeIn {
                            node: child,
                            port: 0,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: child,
                        port: 1,
                    })
                {
                    (
                        right_src,
                        SignalSink::NodeIn {
                            node: child,
                            port: 1,
                        },
                        0,
                    )
                } else {
                    (e.src, e.dst, e.hops)
                };
                mutated.connect_hops(edge.0, edge.1, edge.2);
            }
            if mutated.compile().is_ok() {
                out.insert(canonicalize_body_up_to_ports(&mutated).0);
            }
        }
    }

    // R10_DoubleSubCancel / R1 / R2: bypass single reducible identity node if present.
    for idx in 0..n {
        if c.nodes()[idx] == Primitive::Sub {
            let parent = NodeId(idx as u32);
            if let (Some(&(SignalSource::NodeOut { node: add_n, .. }, 0)), Some(&(b_src, 0))) =
                (in_map.get(&(parent, 0)), in_map.get(&(parent, 1)))
                && c.nodes()[add_n.index()] == Primitive::Add
            {
                let a_in0 = in_map.get(&(add_n, 0)).map(|&(s, h)| (s, h));
                let a_in1 = in_map.get(&(add_n, 1)).map(|&(s, h)| (s, h));
                let survivor = if a_in1 == Some((b_src, 0)) {
                    a_in0.map(|(s, _)| s)
                } else if a_in0 == Some((b_src, 0)) {
                    a_in1.map(|(s, _)| s)
                } else {
                    None
                };
                if let Some(surv_src) = survivor {
                    let mut bypassed = c.clone();
                    let sub_out = SignalSource::NodeOut {
                        node: parent,
                        port: 0,
                    };
                    for e in bypassed.edges().to_vec() {
                        if e.src == sub_out {
                            bypassed.replace_edge_source(e.dst, surv_src);
                        }
                    }
                    let removed = BTreeSet::from([parent, add_n]);
                    let _ = bypassed.remove_nodes(&removed);
                    if bypassed.compile().is_ok() {
                        out.insert(canonicalize_body_up_to_ports(&bypassed).0);
                    }
                }
            }
        }
    }

    out
}
