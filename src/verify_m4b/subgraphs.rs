//! Bounded typed-interface subgraph extraction, §4.4 Markov-blanket boundary validation,
//! exact combinational / bounded sequential equivalence checking, and whole-graph palette pricing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::metrics::{
    MacroDef, SubgraphInstance, WholeGraphReencodingCost, circuit_code_bits_with_tax,
    elias_gamma_bits, evaluate_whole_graph_reencoding, palette_description_bits,
    replace_disjoint_subgraphs_with_macro, validate_macro_def,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, WireDelayMode,
};

/// Default bounded interface caps for Phase 1 opportunity census (`§2`, `§4.4`).
pub const DEFAULT_MAX_INTERFACE_INPUTS: usize = 4;
pub const DEFAULT_MAX_INTERFACE_OUTPUTS: usize = 2;
pub const DEFAULT_MAX_INTERFACE_PORTS: usize = 6;
pub const DEFAULT_MAX_SUBGRAPH_NODES: usize = 12;
const MAX_SUBGRAPHS_PER_ROOT: usize = 48;
const MAX_PRODUCT_STATES: usize = 4_096;
const MAX_EXHAUSTIVE_INPUT_VALUATIONS: usize = 65_536;
const MAX_SEQUENTIAL_INPUT_VALUATIONS: usize = 256;

/// Candidate category reported by the Phase 1 census.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateClass {
    /// Class (a): identical repeated cones up to port-preserving renaming / commutativity.
    RepeatedCone,
    /// Class (b): distinct held structural forms sharing a bounded typed interface.
    DistinctEquivalentForm,
}

/// Classification separating non-trivial H7 equivalences from renamings and trivial identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalenceClassification {
    /// Exact graph isomorphism with identical ordered ports (after `Add`/`Mul` commutativity).
    IdenticalPortOrdered,
    /// Graph isomorphism requiring input/output port permutation.
    PortPermutedIsomorphism,
    /// Trivial algebraic/width-specific identity (`n == 1` `Add`/`Sub` at `k=1`, subcone identity wrapper, unused input).
    TrivialIdentity,
    /// Non-trivial distinct structural forms proven equivalent over their typed interface.
    NonTrivialCombinational,
    /// Non-trivial distinct stateful structural forms proven equivalent from initial state over all port histories.
    NonTrivialSequential,
}

/// Result of independent combinational or bounded sequential equivalence verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EquivalenceVerdict {
    /// Exhaustively verified across all `2^(k*m)` combinational input valuations.
    ProvenCombinational { valuations_checked: usize },
    /// Exhaustively verified across all reachable product states `(s_a, s_b)` and inputs.
    ProvenSequential {
        reachable_product_states: usize,
        transitions_checked: usize,
    },
    /// Refuted by an explicit counterexample input trace.
    Refuted {
        tick: usize,
        counterexample_inputs: Vec<Vec<u64>>,
        out_a: Vec<u64>,
        out_b: Vec<u64>,
    },
    /// State space or input cardinality exceeded bounded verification caps.
    UnknownBudgetExceeded { reason: String },
    /// Incompatible widths, wire-delay modes, or port arities.
    IncompatibleInterface { reason: String },
}

/// Recorded typed interface & §4.4 Markov-blanket properties for a candidate subgraph / macro.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceMetadata {
    pub input_arity: u16,
    pub output_arity: u16,
    pub total_boundary_ports: u16,
    pub node_count: usize,
    pub internal_edge_count: usize,
    pub explicit_split_count: usize,
    pub register_count: usize,
    pub min_register_latency: usize,
    pub max_register_latency: usize,
    pub wire_delay: WireDelayMode,
    pub stateful_port_history_deterministic: bool,
}

/// Extracted boundary-complete subgraph inside a [`Circuit`].
#[derive(Clone, Debug)]
pub struct ExtractedSubgraph {
    pub nodes: BTreeSet<NodeId>,
    pub input_edges: Vec<(SignalSource, SignalSink)>,
    pub output_edges: Vec<(SignalSource, SignalSink)>,
    pub body: Circuit,
    pub metadata: InterfaceMetadata,
    pub port_ordered_key: String,
    pub port_permuted_key: String,
    pub canonical_body: Circuit,
    pub to_canonical_in_perm: Vec<usize>,
    pub to_canonical_out_perm: Vec<usize>,
    /// Structural path signature distinguishing non-overlapping copies in one circuit while staying
    /// invariant across snapshots when unrelated nodes elsewhere change IDs.
    pub structural_context_key: String,
}

/// Quantitative Class (a) repeated-cone dictionary compression candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepeatedConeCandidate {
    pub port_permuted_key: String,
    pub metadata: InterfaceMetadata,
    pub total_occurrences_seen: usize,
    pub non_overlapping_multiplicity: usize,
    pub strict_port_order_count: usize,
    pub port_permuted_count: usize,
    pub optimistic_removable_bits: f64,
    pub min_definition_and_call_bits: f64,
    pub optimistic_net_savings_bits: f64,
    pub whole_graph_cost: WholeGraphReencodingCost,
    pub optimistic_break_even_multiplicity: Option<usize>,
    pub exact_break_even_multiplicity: Option<usize>,
    pub occurrence_context_keys: Vec<String>,
    pub is_maximal: bool,
    #[serde(skip)]
    pub chosen_node_sets: Vec<BTreeSet<NodeId>>,
}

/// Quantitative Class (b) distinct-form equivalence candidate (H7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct H7EquivalenceCandidate {
    pub key_a: String,
    pub key_b: String,
    pub classification: EquivalenceClassification,
    pub verdict: EquivalenceVerdict,
    pub metadata_canonical: InterfaceMetadata,
    pub metadata_alt: InterfaceMetadata,
    pub disjoint_instances_total: usize,
    pub optimistic_removable_bits: f64,
    pub min_definition_and_call_bits: f64,
    pub optimistic_net_savings_bits: f64,
    pub whole_graph_cost: WholeGraphReencodingCost,
    pub optimistic_break_even_multiplicity: Option<usize>,
    pub exact_break_even_multiplicity: Option<usize>,
    pub occurrence_context_keys: Vec<String>,
    pub is_maximal: bool,
    #[serde(skip)]
    pub chosen_node_sets: Vec<BTreeSet<NodeId>>,
}

/// Interface-size sensitivity sweep row across bounded total port limits `I_max in 2..=6`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InterfaceSensitivityRow {
    pub max_total_ports: usize,
    pub admissible_subgraphs: usize,
    pub repeated_cone_groups: usize,
    pub best_repeated_optimistic_bits: Option<f64>,
    pub best_repeated_exact_bits: Option<f64>,
    pub distinct_equivalent_pairs: usize,
    pub nontrivial_h7_pairs: usize,
    pub best_h7_optimistic_bits: Option<f64>,
    pub best_h7_exact_bits: Option<f64>,
}

/// Full opportunity analysis for one [`Circuit`] snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CircuitOpportunityAnalysis {
    pub circuit_node_count: usize,
    pub circuit_edge_count: usize,
    pub circuit_l_before_bits: f64,
    pub admissible_subgraphs_count: usize,
    pub repeated_cones: Vec<RepeatedConeCandidate>,
    pub equivalence_candidates: Vec<H7EquivalenceCandidate>,
    pub nontrivial_h7_candidates: Vec<H7EquivalenceCandidate>,
    pub best_optimistic_savings_bits: Option<f64>,
    pub best_exact_savings_bits: Option<f64>,
    pub best_nontrivial_h7_optimistic_bits: Option<f64>,
    pub best_nontrivial_h7_exact_bits: Option<f64>,
    pub interface_sensitivity: Vec<InterfaceSensitivityRow>,
}

fn prim_tag(prim: Primitive) -> &'static str {
    match prim {
        Primitive::Add => "ADD",
        Primitive::Sub => "SUB",
        Primitive::Mul => "MUL",
        Primitive::Eqz => "EQZ",
        Primitive::Delay { .. } => "DLY",
        Primitive::Split => "SPL",
    }
}

fn delay_init_bits(prim: Primitive, k_bits: f64) -> f64 {
    match prim {
        Primitive::Delay { init } => {
            if init == 0 {
                1.0
            } else {
                1.0 + k_bits
            }
        }
        _ => 0.0,
    }
}

fn node_register_latency_bounds(circuit: &Circuit) -> (usize, usize) {
    let n = circuit.node_count();
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let mut best_min = usize::MAX;
    let mut best_max = 0usize;

    #[derive(Clone, Copy)]
    struct Frame {
        src: SignalSource,
        lat: usize,
    }
    for out_p in 0..circuit.num_outputs() {
        let Some(out_edge) = circuit
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        else {
            continue;
        };
        let init_hop = if is_tph {
            usize::from(out_edge.hops)
        } else {
            0
        };
        let mut stack = vec![(
            Frame {
                src: out_edge.src,
                lat: init_hop,
            },
            BTreeSet::<NodeId>::new(),
        )];
        while let Some((fr, mut path)) = stack.pop() {
            match fr.src {
                SignalSource::BoundaryIn(_) => {
                    best_min = best_min.min(fr.lat);
                    best_max = best_max.max(fr.lat);
                }
                SignalSource::NodeOut { node, .. } => {
                    if !path.insert(node) {
                        // Cycle reached: latency at least includes this cycle's registers.
                        best_min = best_min.min(fr.lat);
                        best_max = best_max.max(fr.lat);
                        continue;
                    }
                    let self_reg = usize::from(circuit.nodes()[node.index()].is_stateful());
                    let next_lat = fr.lat + self_reg;
                    for edge in circuit.edges() {
                        if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                            && dst == node
                        {
                            let hop = if is_tph { usize::from(edge.hops) } else { 0 };
                            stack.push((
                                Frame {
                                    src: edge.src,
                                    lat: next_lat + hop,
                                },
                                path.clone(),
                            ));
                        }
                    }
                }
            }
        }
    }
    if best_min == usize::MAX {
        best_min = if n == 0 { 0 } else { best_max };
    }
    (best_min, best_max)
}

/// Checks that abstracting `nodes` as a single atomic node creates no external combinational
/// feedback path from any `output_edges` sink back to any `input_edges` source.
fn abstraction_is_combinationally_acyclic(
    circuit: &Circuit,
    nodes: &BTreeSet<NodeId>,
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
) -> bool {
    if circuit.wire_delay() == WireDelayMode::TicksPerHop {
        return true;
    }
    let mut targets: BTreeSet<NodeId> = BTreeSet::new();
    for &(src, _) in input_edges {
        if let SignalSource::NodeOut { node, .. } = src {
            targets.insert(node);
        }
    }
    if targets.is_empty() {
        return true;
    }

    // Walk backward combinationally from `targets` outside `nodes` to see if any `output_edges`
    // consumer is reached without passing through a `Delay`.
    let mut visited = BTreeSet::new();
    let mut stack: Vec<NodeId> = targets.into_iter().collect();
    while let Some(cur) = stack.pop() {
        if nodes.contains(&cur) || !visited.insert(cur) {
            continue;
        }
        if circuit.nodes()[cur.index()].is_stateful() {
            continue;
        }
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == cur
                && let SignalSource::NodeOut { node: src, .. } = edge.src
            {
                if nodes.contains(&src) {
                    // An output edge of `nodes` combinationally reaches an input edge of `nodes`.
                    if output_edges.iter().any(|&(os, _)| os == edge.src) {
                        return false;
                    }
                } else {
                    stack.push(src);
                }
            }
        }
    }
    true
}

fn canonicalize_body_fixed_ports(body: &Circuit) -> (String, Circuit) {
    let n = body.node_count();
    let mut rank: Vec<String> = vec![String::new(); n];
    // Iterative structural rank propagation (handles DAGs and bounded Delay cycles).
    for _pass in 0..=n.min(16) {
        let mut next_rank = Vec::with_capacity(n);
        for (idx, &prim) in body.nodes().iter().enumerate() {
            let nid = NodeId(idx as u32);
            let mut in_ranks: Vec<String> = Vec::with_capacity(usize::from(prim.input_arity()));
            for p in 0..prim.input_arity() {
                let s = body
                    .edges()
                    .iter()
                    .find(|e| e.dst == SignalSink::NodeIn { node: nid, port: p })
                    .map(|e| match e.src {
                        SignalSource::BoundaryIn(c) => format!("I{c}"),
                        SignalSource::NodeOut { node, port } => {
                            let src_prim = body.nodes()[node.index()];
                            if prim.is_stateful() {
                                // Break rank recursion at Delay to avoid unbounded expansion.
                                if src_prim == Primitive::Split {
                                    format!("N{}:*", prim_tag(src_prim))
                                } else {
                                    format!("N{}#{port}", prim_tag(src_prim))
                                }
                            } else if src_prim == Primitive::Split {
                                format!("({}):*", rank[node.index()])
                            } else {
                                format!("({}):{port}", rank[node.index()])
                            }
                        }
                    })
                    .unwrap_or_else(|| "?".to_owned());
                in_ranks.push(s);
            }
            if prim.is_commutative() && in_ranks.len() == 2 && in_ranks[1] < in_ranks[0] {
                in_ranks.swap(0, 1);
            }
            let init_suffix = match prim {
                Primitive::Delay { init } => format!("@{init}"),
                _ => String::new(),
            };
            next_rank.push(format!(
                "{}{init_suffix}({})",
                prim_tag(prim),
                in_ranks.join(",")
            ));
        }
        rank = next_rank;
    }

    let mut visited: Vec<Option<usize>> = vec![None; n];
    let mut order: Vec<NodeId> = Vec::with_capacity(n);
    let mut canon_tokens: Vec<String> = Vec::new();
    let mut split_port_order: Vec<[Option<u8>; 2]> = vec![[None, None]; n];

    fn assign_split_port(
        body: &Circuit,
        split_port_order: &mut [[Option<u8>; 2]],
        node: NodeId,
        port: u8,
    ) -> u8 {
        if body.nodes()[node.index()] != Primitive::Split {
            return port;
        }
        let slots = &mut split_port_order[node.index()];
        if slots[0] == Some(port) {
            return 0;
        }
        if slots[1] == Some(port) {
            return 1;
        }
        if slots[0].is_none() {
            slots[0] = Some(port);
            return 0;
        }
        if slots[1].is_none() {
            slots[1] = Some(port);
            return 1;
        }
        port
    }

    fn dfs(
        body: &Circuit,
        src: SignalSource,
        rank: &[String],
        visited: &mut [Option<usize>],
        order: &mut Vec<NodeId>,
        tokens: &mut Vec<String>,
        split_port_order: &mut [[Option<u8>; 2]],
    ) -> String {
        match src {
            SignalSource::BoundaryIn(c) => format!("I{c}"),
            SignalSource::NodeOut { node, port } => {
                if let Some(cid) = visited[node.index()] {
                    let cp = assign_split_port(body, split_port_order, node, port);
                    return format!("v{cid}.{cp}");
                }
                let cid = order.len();
                visited[node.index()] = Some(cid);
                order.push(node);
                let prim = body.nodes()[node.index()];
                let mut child_srcs: Vec<(u8, SignalSource)> = (0..prim.input_arity())
                    .filter_map(|p| {
                        body.edges()
                            .iter()
                            .find(|e| e.dst == SignalSink::NodeIn { node, port: p })
                            .map(|e| (p, e.src))
                    })
                    .collect();
                if prim.is_commutative() && child_srcs.len() == 2 {
                    let key_for = |s: SignalSource| match s {
                        SignalSource::BoundaryIn(c) => format!("0:I{c}"),
                        SignalSource::NodeOut { node: sn, port: sp } => {
                            if body.nodes()[sn.index()] == Primitive::Split {
                                format!("1:{}:*", rank[sn.index()])
                            } else {
                                format!("1:{}:{sp}", rank[sn.index()])
                            }
                        }
                    };
                    if key_for(child_srcs[1].1) < key_for(child_srcs[0].1) {
                        child_srcs.swap(0, 1);
                    }
                }
                let mut args = Vec::with_capacity(child_srcs.len());
                for (_, cs) in child_srcs {
                    args.push(dfs(
                        body,
                        cs,
                        rank,
                        visited,
                        order,
                        tokens,
                        split_port_order,
                    ));
                }
                let init_tag = match prim {
                    Primitive::Delay { init } => format!("@{init}"),
                    _ => String::new(),
                };
                tokens.push(format!(
                    "v{cid}={}{init_tag}({})",
                    prim_tag(prim),
                    args.join(",")
                ));
                let cp = assign_split_port(body, split_port_order, node, port);
                format!("v{cid}.{cp}")
            }
        }
    }

    let mut out_refs = Vec::with_capacity(usize::from(body.num_outputs()));
    for out_p in 0..body.num_outputs() {
        let out_src = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
            .map(|e| e.src);
        let tok = out_src
            .map(|s| {
                dfs(
                    body,
                    s,
                    &rank,
                    &mut visited,
                    &mut order,
                    &mut canon_tokens,
                    &mut split_port_order,
                )
            })
            .unwrap_or_else(|| "UNDRIVEN".to_owned());
        out_refs.push(format!("O{out_p}={tok}"));
    }

    // Build canonical Circuit with nodes ordered by `order` and normalized commutative inputs.
    let mut old_to_new: Vec<Option<NodeId>> = vec![None; n];
    let mut canon_circ = Circuit::new(
        body.width(),
        body.num_inputs(),
        body.num_outputs(),
        body.wire_delay(),
    );
    for (new_idx, &old_nid) in order.iter().enumerate() {
        old_to_new[old_nid.index()] = Some(NodeId(new_idx as u32));
        canon_circ.add_node(body.nodes()[old_nid.index()]);
    }
    // Also preserve any unvisited nodes deterministically (should be empty for boundary-complete cones).
    for (old_idx, slot) in old_to_new.iter_mut().enumerate() {
        if slot.is_none() {
            let nid = canon_circ.add_node(body.nodes()[old_idx]);
            *slot = Some(nid);
        }
    }
    let map_src = |src: SignalSource| -> SignalSource {
        match src {
            SignalSource::BoundaryIn(c) => SignalSource::BoundaryIn(c),
            SignalSource::NodeOut { node, port } => {
                let mapped_port = if body.nodes()[node.index()] == Primitive::Split {
                    let slots = split_port_order[node.index()];
                    if slots[0] == Some(port) {
                        0
                    } else if slots[1] == Some(port) {
                        1
                    } else {
                        port
                    }
                } else {
                    port
                };
                SignalSource::NodeOut {
                    node: old_to_new[node.index()].expect("node mapped"),
                    port: mapped_port,
                }
            }
        }
    };
    for &old_nid in &order {
        let prim = body.nodes()[old_nid.index()];
        let new_dst = old_to_new[old_nid.index()].expect("node mapped");
        let mut in_edges: Vec<(u8, SignalSource, u16)> = (0..prim.input_arity())
            .filter_map(|p| {
                body.edges()
                    .iter()
                    .find(|e| {
                        e.dst
                            == SignalSink::NodeIn {
                                node: old_nid,
                                port: p,
                            }
                    })
                    .map(|e| (p, e.src, e.hops))
            })
            .collect();
        if prim.is_commutative() && in_edges.len() == 2 {
            let key_for = |s: SignalSource| match s {
                SignalSource::BoundaryIn(c) => format!("0:I{c}"),
                SignalSource::NodeOut { node: sn, port: sp } => {
                    if body.nodes()[sn.index()] == Primitive::Split {
                        format!("1:{}:*", rank[sn.index()])
                    } else {
                        format!("1:{}:{sp}", rank[sn.index()])
                    }
                }
            };
            if key_for(in_edges[1].1) < key_for(in_edges[0].1) {
                in_edges.swap(0, 1);
            }
        }
        for (new_port, (_, src, hops)) in in_edges.into_iter().enumerate() {
            canon_circ.connect_hops(
                map_src(src),
                SignalSink::NodeIn {
                    node: new_dst,
                    port: new_port as u8,
                },
                hops,
            );
        }
    }
    for out_p in 0..body.num_outputs() {
        if let Some(edge) = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            canon_circ.connect_hops(map_src(edge.src), SignalSink::BoundaryOut(out_p), edge.hops);
        }
    }

    let key = format!(
        "W{}:I{}O{}:{};{}",
        body.width().bits(),
        body.num_inputs(),
        body.num_outputs(),
        canon_tokens.join(";"),
        out_refs.join(",")
    );
    (key, canon_circ)
}

fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut res = Vec::new();
    let mut cur: Vec<usize> = (0..n).collect();
    fn heap_perm(k: usize, cur: &mut [usize], out: &mut Vec<Vec<usize>>) {
        if k == 1 {
            out.push(cur.to_vec());
            return;
        }
        for i in 0..k {
            heap_perm(k - 1, cur, out);
            if k.is_multiple_of(2) {
                cur.swap(i, k - 1);
            } else {
                cur.swap(0, k - 1);
            }
        }
    }
    heap_perm(n, &mut cur, &mut res);
    res
}

fn permute_body_ports(body: &Circuit, in_perm: &[usize], out_perm: &[usize]) -> Circuit {
    let mut inv_in = vec![0u16; in_perm.len()];
    for (canon_i, &orig_i) in in_perm.iter().enumerate() {
        inv_in[orig_i] = canon_i as u16;
    }
    let mut inv_out = vec![0u16; out_perm.len()];
    for (canon_o, &orig_o) in out_perm.iter().enumerate() {
        inv_out[orig_o] = canon_o as u16;
    }
    let mut out = Circuit::new(
        body.width(),
        body.num_inputs(),
        body.num_outputs(),
        body.wire_delay(),
    );
    for &p in body.nodes() {
        out.add_node(p);
    }
    for edge in body.edges() {
        let src = match edge.src {
            SignalSource::BoundaryIn(c) => SignalSource::BoundaryIn(inv_in[usize::from(c)]),
            other => other,
        };
        let dst = match edge.dst {
            SignalSink::BoundaryOut(c) => SignalSink::BoundaryOut(inv_out[usize::from(c)]),
            other => other,
        };
        out.connect_hops(src, dst, edge.hops);
    }
    out
}

fn canonicalize_up_to_ports(body: &Circuit) -> (String, Circuit, Vec<usize>, Vec<usize>) {
    let m = usize::from(body.num_inputs());
    let p = usize::from(body.num_outputs());
    if m > 4 || p > 2 {
        let (key, c) = canonicalize_body_fixed_ports(body);
        return (key, c, (0..m).collect(), (0..p).collect());
    }
    let in_perms = permutations(m);
    let out_perms = permutations(p);
    let mut best: Option<(String, Circuit, Vec<usize>, Vec<usize>)> = None;
    for ip in &in_perms {
        for op in &out_perms {
            let permuted = permute_body_ports(body, ip, op);
            let (key, canon_c) = canonicalize_body_fixed_ports(&permuted);
            let replace = match &best {
                None => true,
                Some((best_key, _, _, _)) => key < *best_key,
            };
            if replace {
                best = Some((key, canon_c, ip.clone(), op.clone()));
            }
        }
    }
    best.expect("at least identity permutation evaluated")
}

fn structural_upstream_expr(
    circuit: &Circuit,
    src: SignalSource,
    depth_rem: usize,
    seen: &mut BTreeSet<NodeId>,
) -> String {
    match src {
        SignalSource::BoundaryIn(c) => format!("BIn({c})"),
        SignalSource::NodeOut { node, port } => {
            let prim = circuit.nodes()[node.index()];
            if depth_rem == 0 || !seen.insert(node) {
                return format!("{}@..:{port}", prim_tag(prim));
            }
            let mut args = Vec::with_capacity(usize::from(prim.input_arity()));
            for ip in 0..prim.input_arity() {
                let arg = circuit
                    .edges()
                    .iter()
                    .find(|e| e.dst == SignalSink::NodeIn { node, port: ip })
                    .map(|e| structural_upstream_expr(circuit, e.src, depth_rem - 1, seen))
                    .unwrap_or_else(|| "?".to_owned());
                args.push(arg);
            }
            seen.remove(&node);
            format!("{}({}):{port}", prim_tag(prim), args.join(","))
        }
    }
}

fn structural_downstream_path(
    circuit: &Circuit,
    dst: SignalSink,
    depth_rem: usize,
    seen: &mut BTreeSet<NodeId>,
) -> String {
    match dst {
        SignalSink::BoundaryOut(c) => format!("BOut({c})"),
        SignalSink::NodeIn { node, port } => {
            let prim = circuit.nodes()[node.index()];
            if depth_rem == 0 || !seen.insert(node) {
                return format!("->{}:in{port}", prim_tag(prim));
            }
            let mut nexts: Vec<String> = circuit
                .edges()
                .iter()
                .filter_map(|e| match e.src {
                    SignalSource::NodeOut { node: sn, port: sp } if sn == node => Some(format!(
                        "p{sp}{}",
                        structural_downstream_path(circuit, e.dst, depth_rem - 1, seen)
                    )),
                    _ => None,
                })
                .collect();
            seen.remove(&node);
            nexts.sort();
            format!("->{}[in{port}]({})", prim_tag(prim), nexts.join("|"))
        }
    }
}

fn build_extracted_subgraph(
    circuit: &Circuit,
    nodes: &BTreeSet<NodeId>,
    max_inputs: usize,
    max_outputs: usize,
    max_ports: usize,
) -> Option<ExtractedSubgraph> {
    if nodes.is_empty() {
        return None;
    }

    // Ensure weak connectivity of `nodes`.
    let first = *nodes.iter().next()?;
    let mut reached = BTreeSet::new();
    let mut q = VecDeque::new();
    reached.insert(first);
    q.push_back(first);
    while let Some(u) = q.pop_front() {
        for edge in circuit.edges() {
            if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
                (edge.src, edge.dst)
            {
                if s == u && nodes.contains(&d) && reached.insert(d) {
                    q.push_back(d);
                } else if d == u && nodes.contains(&s) && reached.insert(s) {
                    q.push_back(s);
                }
            }
        }
    }
    if reached.len() != nodes.len() {
        return None;
    }

    let mut input_edges: Vec<(SignalSource, SignalSink)> = Vec::new();
    let mut output_edges: Vec<(SignalSource, SignalSink)> = Vec::new();
    let mut internal_edges: Vec<(SignalSource, SignalSink, u16)> = Vec::new();

    for edge in circuit.edges() {
        let src_in =
            matches!(edge.src, SignalSource::NodeOut { node, .. } if nodes.contains(&node));
        let dst_in = matches!(edge.dst, SignalSink::NodeIn { node, .. } if nodes.contains(&node));
        match (src_in, dst_in) {
            (true, true) => internal_edges.push((edge.src, edge.dst, edge.hops)),
            (false, true) => input_edges.push((edge.src, edge.dst)),
            (true, false) => output_edges.push((edge.src, edge.dst)),
            (false, false) => {}
        }
    }

    if output_edges.is_empty()
        || input_edges.len() > max_inputs
        || output_edges.len() > max_outputs
        || input_edges.len() + output_edges.len() > max_ports
    {
        return None;
    }

    // Deterministic ordering of crossing inputs and outputs.
    input_edges.sort();
    output_edges.sort();

    if !abstraction_is_combinationally_acyclic(circuit, nodes, &input_edges, &output_edges) {
        return None;
    }

    let mut body = Circuit::new(
        circuit.width(),
        input_edges.len() as u16,
        output_edges.len() as u16,
        circuit.wire_delay(),
    );
    let mut orig_to_body: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for &nid in nodes {
        let bid = body.add_node(circuit.nodes()[nid.index()]);
        orig_to_body.insert(nid, bid);
    }
    let mut hops_of: BTreeMap<(SignalSource, SignalSink), u16> = BTreeMap::new();
    for edge in circuit.edges() {
        hops_of.insert((edge.src, edge.dst), edge.hops);
    }

    for (src, dst, hops) in &internal_edges {
        let (
            SignalSource::NodeOut { node: sn, port: sp },
            SignalSink::NodeIn { node: dn, port: dp },
        ) = (*src, *dst)
        else {
            continue;
        };
        body.connect_hops(
            SignalSource::NodeOut {
                node: orig_to_body[&sn],
                port: sp,
            },
            SignalSink::NodeIn {
                node: orig_to_body[&dn],
                port: dp,
            },
            *hops,
        );
    }
    for (in_p, &(src, dst)) in input_edges.iter().enumerate() {
        let SignalSink::NodeIn { node: dn, port: dp } = dst else {
            return None;
        };
        let hops = hops_of.get(&(src, dst)).copied().unwrap_or(0);
        body.connect_hops(
            SignalSource::BoundaryIn(in_p as u16),
            SignalSink::NodeIn {
                node: orig_to_body[&dn],
                port: dp,
            },
            hops,
        );
    }
    for (out_p, &(src, dst)) in output_edges.iter().enumerate() {
        let SignalSource::NodeOut { node: sn, port: sp } = src else {
            return None;
        };
        let hops = hops_of.get(&(src, dst)).copied().unwrap_or(0);
        body.connect_hops(
            SignalSource::NodeOut {
                node: orig_to_body[&sn],
                port: sp,
            },
            SignalSink::BoundaryOut(out_p as u16),
            hops,
        );
    }

    let test_def = MacroDef {
        name: "candidate".to_owned(),
        input_arity: body.num_inputs(),
        output_arity: body.num_outputs(),
        wire_delay: body.wire_delay(),
        body: body.clone(),
    };
    if validate_macro_def(0, &test_def, circuit.width(), circuit.wire_delay()).is_err() {
        return None;
    }

    let (port_ordered_key, _) = canonicalize_body_fixed_ports(&body);
    let (port_permuted_key, canonical_body, to_canonical_in_perm, to_canonical_out_perm) =
        canonicalize_up_to_ports(&body);
    let (min_lat, max_lat) = node_register_latency_bounds(&body);

    let mut seen_up = BTreeSet::new();
    let in_ctx: Vec<String> = input_edges
        .iter()
        .map(|&(src, _)| structural_upstream_expr(circuit, src, 4, &mut seen_up))
        .collect();
    let mut seen_dn = BTreeSet::new();
    let out_ctx: Vec<String> = output_edges
        .iter()
        .map(|&(_, dst)| structural_downstream_path(circuit, dst, 4, &mut seen_dn))
        .collect();
    let structural_context_key = format!(
        "{port_ordered_key}|in=[{}]|out=[{}]",
        in_ctx.join(";"),
        out_ctx.join(";")
    );

    let metadata = InterfaceMetadata {
        input_arity: body.num_inputs(),
        output_arity: body.num_outputs(),
        total_boundary_ports: body.num_inputs().saturating_add(body.num_outputs()),
        node_count: body.node_count(),
        internal_edge_count: internal_edges.len(),
        explicit_split_count: body.split_count(),
        register_count: body.delay_count(),
        min_register_latency: min_lat,
        max_register_latency: max_lat,
        wire_delay: body.wire_delay(),
        stateful_port_history_deterministic: true,
    };

    Some(ExtractedSubgraph {
        nodes: nodes.clone(),
        input_edges,
        output_edges,
        body,
        metadata,
        port_ordered_key,
        port_permuted_key,
        canonical_body,
        to_canonical_in_perm,
        to_canonical_out_perm,
        structural_context_key,
    })
}

fn collect_bounded_cones_for_root(
    circuit: &Circuit,
    root: NodeId,
    max_nodes: usize,
    out: &mut BTreeSet<BTreeSet<NodeId>>,
) {
    // 1. Depth-truncated backward cones (`depth = 1..=6`).
    for max_depth in 1..=6usize {
        let mut set = BTreeSet::new();
        let mut q = VecDeque::new();
        set.insert(root);
        q.push_back((root, 0usize));
        while let Some((cur, d)) = q.pop_front() {
            if d >= max_depth || set.len() >= max_nodes {
                continue;
            }
            for edge in circuit.edges() {
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst == cur
                    && let SignalSource::NodeOut { node: src, .. } = edge.src
                    && set.len() < max_nodes
                    && set.insert(src)
                {
                    q.push_back((src, d + 1));
                }
            }
        }
        out.insert(set);
    }

    // 2. Full backward cone back to BoundaryIn (for full comparator / port cone equivalence checks).
    {
        let mut full = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(cur) = stack.pop() {
            if !full.insert(cur) {
                continue;
            }
            for edge in circuit.edges() {
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst == cur
                    && let SignalSource::NodeOut { node: src, .. } = edge.src
                {
                    stack.push(src);
                }
            }
        }
        out.insert(full);
    }

    // 3. Combinational-only backward cone (stopping at Delay boundaries).
    {
        let mut comb = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(cur) = stack.pop() {
            if !comb.insert(cur) {
                continue;
            }
            if circuit.nodes()[cur.index()].is_stateful() {
                continue;
            }
            for edge in circuit.edges() {
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst == cur
                    && let SignalSource::NodeOut { node: src, .. } = edge.src
                    && !circuit.nodes()[src.index()].is_stateful()
                {
                    stack.push(src);
                }
            }
        }
        out.insert(comb);
    }

    // 4. Connected small frontier expansion around `root` (up to `max_nodes` and capped per root).
    let mut bfs_subsets: Vec<BTreeSet<NodeId>> = vec![BTreeSet::from([root])];
    let mut visited_sets: BTreeSet<BTreeSet<NodeId>> = BTreeSet::from([BTreeSet::from([root])]);
    let mut idx = 0usize;
    while idx < bfs_subsets.len() && visited_sets.len() < MAX_SUBGRAPHS_PER_ROOT {
        let cur_set = bfs_subsets[idx].clone();
        idx += 1;
        if cur_set.len() >= max_nodes {
            continue;
        }
        let mut neighbors = BTreeSet::new();
        for edge in circuit.edges() {
            if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
                (edge.src, edge.dst)
            {
                if cur_set.contains(&d) && !cur_set.contains(&s) {
                    neighbors.insert(s);
                }
                if cur_set.contains(&s) && !cur_set.contains(&d) {
                    neighbors.insert(d);
                }
            }
        }
        for nb in neighbors {
            let mut next_set = cur_set.clone();
            next_set.insert(nb);
            if visited_sets.insert(next_set.clone()) {
                out.insert(next_set.clone());
                bfs_subsets.push(next_set);
                if visited_sets.len() >= MAX_SUBGRAPHS_PER_ROOT {
                    break;
                }
            }
        }
    }
}

/// Extracts all admissible bounded-interface subgraphs from `circuit`.
#[must_use]
pub fn extract_admissible_subgraphs(
    circuit: &Circuit,
    max_inputs: usize,
    max_outputs: usize,
    max_ports: usize,
    max_subgraph_nodes: usize,
) -> Vec<ExtractedSubgraph> {
    let mut candidate_sets: BTreeSet<BTreeSet<NodeId>> = BTreeSet::new();
    for idx in 0..circuit.node_count() {
        collect_bounded_cones_for_root(
            circuit,
            NodeId(idx as u32),
            max_subgraph_nodes,
            &mut candidate_sets,
        );
    }

    // Also include Split-closure expansions when an upstream Split feeds multiple inputs of `set`.
    let extra_splits: Vec<BTreeSet<NodeId>> = candidate_sets
        .iter()
        .filter_map(|set| {
            let mut extended = set.clone();
            let mut changed = false;
            for edge in circuit.edges() {
                if let (
                    SignalSource::NodeOut { node: s, .. },
                    SignalSink::NodeIn { node: d, .. },
                ) = (edge.src, edge.dst)
                    && set.contains(&d)
                    && !set.contains(&s)
                    && circuit.nodes()[s.index()] == Primitive::Split
                {
                    let both_into_set = circuit
                        .edges()
                        .iter()
                        .filter(|e2| matches!(e2.src, SignalSource::NodeOut { node, .. } if node == s))
                        .all(|e2| matches!(e2.dst, SignalSink::NodeIn { node: d2, .. } if set.contains(&d2)));
                    if both_into_set {
                        extended.insert(s);
                        changed = true;
                    }
                }
            }
            changed.then_some(extended)
        })
        .collect();
    candidate_sets.extend(extra_splits);

    let mut extracted = Vec::new();
    for set in candidate_sets {
        if let Some(sub) =
            build_extracted_subgraph(circuit, &set, max_inputs, max_outputs, max_ports)
        {
            extracted.push(sub);
        }
    }
    extracted
}

/// Independently verifies exact combinational equivalence over all `2^(k*m)` input valuations
/// under the explicit port bijections (`in_perm_b_to_a[port_b] = port_a`).
#[must_use]
pub fn verify_combinational_equivalence(
    body_a: &Circuit,
    body_b: &Circuit,
    in_perm_b_to_a: &[usize],
    out_perm_b_to_a: &[usize],
) -> EquivalenceVerdict {
    if body_a.width() != body_b.width() {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: format!(
                "width mismatch: k={} vs k={}",
                body_a.width().bits(),
                body_b.width().bits()
            ),
        };
    }
    if body_a.wire_delay() != body_b.wire_delay() {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "wire_delay mode mismatch".to_owned(),
        };
    }
    let m = usize::from(body_a.num_inputs());
    let p = usize::from(body_a.num_outputs());
    if usize::from(body_b.num_inputs()) != m || usize::from(body_b.num_outputs()) != p {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: format!(
                "arity mismatch: ({},{}) vs ({},{})",
                m,
                p,
                body_b.num_inputs(),
                body_b.num_outputs()
            ),
        };
    }
    if body_a.delay_count() > 0
        || body_b.delay_count() > 0
        || body_a.wire_delay() == WireDelayMode::TicksPerHop
    {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "combinational verifier received stateful circuit; use sequential verifier"
                .to_owned(),
        };
    }
    if in_perm_b_to_a.len() != m || out_perm_b_to_a.len() != p {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "port bijection length mismatch".to_owned(),
        };
    }
    let Ok(comp_a) = body_a.compile() else {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "body_a failed §2.5 compilation".to_owned(),
        };
    };
    let Ok(comp_b) = body_b.compile() else {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "body_b failed §2.5 compilation".to_owned(),
        };
    };

    let width = body_a.width();
    if width.bits() > 8 {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: "width > 8 bits exceeds exhaustive combinational cap".to_owned(),
        };
    }
    let card = 1usize << width.bits();
    let Some(total_vals) = card.checked_pow(m as u32) else {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: "input valuation space overflowed usize".to_owned(),
        };
    };
    if total_vals > MAX_EXHAUSTIVE_INPUT_VALUATIONS {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: format!(
                "valuation count {total_vals} exceeds cap {MAX_EXHAUSTIVE_INPUT_VALUATIONS}"
            ),
        };
    }

    let mut st_a = ScalarState::new(&comp_a);
    let mut st_b = ScalarState::new(&comp_b);
    let mut in_a = vec![0u64; m];
    let mut in_b = vec![0u64; m];
    let mut out_a = vec![0u64; p];
    let mut out_b = vec![0u64; p];

    for val_idx in 0..total_vals {
        let mut tmp = val_idx;
        for slot in &mut in_a {
            *slot = (tmp % card) as u64;
            tmp /= card;
        }
        for (port_b, &port_a) in in_perm_b_to_a.iter().enumerate() {
            in_b[port_b] = in_a[port_a];
        }
        if st_a.step(&comp_a, &in_a, &mut out_a).is_err()
            || st_b.step(&comp_b, &in_b, &mut out_b).is_err()
        {
            return EquivalenceVerdict::IncompatibleInterface {
                reason: "step evaluation failed".to_owned(),
            };
        }
        let mapped_b: Vec<u64> = out_perm_b_to_a
            .iter()
            .map(|&port_a| out_a[port_a])
            .collect();
        for port_b in 0..p {
            if width.normalize(out_b[port_b]) != width.normalize(mapped_b[port_b]) {
                let reordered_out_b: Vec<u64> = (0..p)
                    .map(|pa| {
                        let pb = out_perm_b_to_a.iter().position(|&x| x == pa).unwrap_or(0);
                        out_b[pb]
                    })
                    .collect();
                return EquivalenceVerdict::Refuted {
                    tick: 0,
                    counterexample_inputs: vec![in_a],
                    out_a,
                    out_b: reordered_out_b,
                };
            }
        }
    }

    EquivalenceVerdict::ProvenCombinational {
        valuations_checked: total_vals,
    }
}

/// Independently verifies sequential equivalence from declared initial register states via finite
/// product-state reachability exploration across all `(2^k)^m` input symbols per state.
#[must_use]
pub fn verify_sequential_equivalence(
    body_a: &Circuit,
    body_b: &Circuit,
    in_perm_b_to_a: &[usize],
    out_perm_b_to_a: &[usize],
) -> EquivalenceVerdict {
    if body_a.width() != body_b.width() || body_a.wire_delay() != body_b.wire_delay() {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "width or wire_delay mismatch".to_owned(),
        };
    }
    let m = usize::from(body_a.num_inputs());
    let p = usize::from(body_a.num_outputs());
    if usize::from(body_b.num_inputs()) != m || usize::from(body_b.num_outputs()) != p {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "port arity mismatch".to_owned(),
        };
    }
    if in_perm_b_to_a.len() != m || out_perm_b_to_a.len() != p {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "port bijection length mismatch".to_owned(),
        };
    }
    let Ok(comp_a) = body_a.compile() else {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "body_a failed compilation".to_owned(),
        };
    };
    let Ok(comp_b) = body_b.compile() else {
        return EquivalenceVerdict::IncompatibleInterface {
            reason: "body_b failed compilation".to_owned(),
        };
    };

    let width = body_a.width();
    if width.bits() > 8 {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: "width > 8 bits exceeds sequential cap".to_owned(),
        };
    }
    let card = 1usize << width.bits();
    let Some(total_inputs) = card.checked_pow(m as u32) else {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: "input space overflowed".to_owned(),
        };
    };
    if total_inputs > MAX_SEQUENTIAL_INPUT_VALUATIONS {
        return EquivalenceVerdict::UnknownBudgetExceeded {
            reason: format!(
                "sequential input cardinality {total_inputs} exceeds cap {MAX_SEQUENTIAL_INPUT_VALUATIONS}"
            ),
        };
    }

    type ProductStateBackptr = ((Vec<u64>, Vec<u64>), Vec<u64>);
    let init_a = ScalarState::new(&comp_a).registers().to_vec();
    let init_b = ScalarState::new(&comp_b).registers().to_vec();
    let mut visited: BTreeMap<(Vec<u64>, Vec<u64>), Option<ProductStateBackptr>> = BTreeMap::new();
    let mut queue = VecDeque::new();
    let start_key = (init_a, init_b);
    visited.insert(start_key.clone(), None);
    queue.push_back(start_key);

    let mut st_a = ScalarState::new(&comp_a);
    let mut st_b = ScalarState::new(&comp_b);
    let mut in_a = vec![0u64; m];
    let mut in_b = vec![0u64; m];
    let mut out_a = vec![0u64; p];
    let mut out_b = vec![0u64; p];
    let mut transitions_checked = 0usize;

    while let Some((ra, rb)) = queue.pop_front() {
        for val_idx in 0..total_inputs {
            let mut tmp = val_idx;
            for slot in &mut in_a {
                *slot = (tmp % card) as u64;
                tmp /= card;
            }
            for (port_b, &port_a) in in_perm_b_to_a.iter().enumerate() {
                in_b[port_b] = in_a[port_a];
            }
            let _ = st_a.set_registers(&comp_a, &ra);
            let _ = st_b.set_registers(&comp_b, &rb);
            if st_a.step(&comp_a, &in_a, &mut out_a).is_err()
                || st_b.step(&comp_b, &in_b, &mut out_b).is_err()
            {
                return EquivalenceVerdict::IncompatibleInterface {
                    reason: "step evaluation failed".to_owned(),
                };
            }
            transitions_checked += 1;

            let mismatch = out_perm_b_to_a
                .iter()
                .enumerate()
                .any(|(pb, &pa)| width.normalize(out_b[pb]) != width.normalize(out_a[pa]));
            if mismatch {
                let mut trace = vec![in_a.clone()];
                let mut cur = (ra, rb);
                while let Some(Some((prev, inp))) = visited.get(&cur) {
                    trace.push(inp.clone());
                    cur = prev.clone();
                }
                trace.reverse();
                let reordered_out_b: Vec<u64> = (0..p)
                    .map(|pa| {
                        let pb = out_perm_b_to_a.iter().position(|&x| x == pa).unwrap_or(0);
                        out_b[pb]
                    })
                    .collect();
                return EquivalenceVerdict::Refuted {
                    tick: trace.len() - 1,
                    counterexample_inputs: trace,
                    out_a,
                    out_b: reordered_out_b,
                };
            }

            let next_key = (st_a.registers().to_vec(), st_b.registers().to_vec());
            if !visited.contains_key(&next_key) {
                if visited.len() >= MAX_PRODUCT_STATES {
                    return EquivalenceVerdict::UnknownBudgetExceeded {
                        reason: format!(
                            "reachable product states exceeded cap {MAX_PRODUCT_STATES}"
                        ),
                    };
                }
                visited.insert(
                    next_key.clone(),
                    Some(((ra.clone(), rb.clone()), in_a.clone())),
                );
                queue.push_back(next_key);
            }
        }
    }

    EquivalenceVerdict::ProvenSequential {
        reachable_product_states: visited.len(),
        transitions_checked,
    }
}

fn verify_body_equivalence(
    body_a: &Circuit,
    body_b: &Circuit,
    in_perm_b_to_a: &[usize],
    out_perm_b_to_a: &[usize],
) -> EquivalenceVerdict {
    if body_a.delay_count() == 0
        && body_b.delay_count() == 0
        && body_a.wire_delay() == WireDelayMode::Combinational
    {
        verify_combinational_equivalence(body_a, body_b, in_perm_b_to_a, out_perm_b_to_a)
    } else {
        verify_sequential_equivalence(body_a, body_b, in_perm_b_to_a, out_perm_b_to_a)
    }
}

/// Evaluates semantic probe vector on a compiled body for fast pre-filtering before full proof.
fn semantic_probe_signature(body: &Circuit) -> Option<Vec<u64>> {
    let comp = body.compile().ok()?;
    let width = body.width();
    let m = usize::from(body.num_inputs());
    let p = usize::from(body.num_outputs());
    let card = 1usize << width.bits().min(4);
    let mut st = ScalarState::new(&comp);
    let mut out = vec![0u64; p];
    let mut sig = Vec::new();
    let max_probes = 16usize;
    let probe_count = if body.delay_count() == 0 {
        card.saturating_pow(m as u32).min(max_probes)
    } else {
        8usize
    };
    let mut inp = vec![0u64; m];
    for step in 0..probe_count {
        if body.delay_count() == 0 {
            st.reset(&comp);
            let mut t = step;
            for slot in &mut inp {
                *slot = width.normalize((t % card) as u64);
                t /= card;
            }
        } else {
            for (i, slot) in inp.iter_mut().enumerate() {
                *slot = width.normalize((step.wrapping_mul(3).wrapping_add(i)) as u64);
            }
        }
        st.step(&comp, &inp, &mut out).ok()?;
        sig.extend_from_slice(&out);
    }
    Some(sig)
}

fn select_disjoint_instances<'a>(subs: &[&'a ExtractedSubgraph]) -> Vec<&'a ExtractedSubgraph> {
    if subs.is_empty() {
        return Vec::new();
    }
    // Greedy-by-savings-then-earliest-index, with exact branch-and-bound when <= 16.
    if subs.len() <= 16 {
        fn rec(
            idx: usize,
            subs: &[&ExtractedSubgraph],
            used: &mut BTreeSet<NodeId>,
            cur: &mut Vec<usize>,
            cur_weight: usize,
            best: &mut Vec<usize>,
            best_weight: &mut usize,
        ) {
            if idx == subs.len() {
                if cur_weight > *best_weight {
                    *best_weight = cur_weight;
                    *best = cur.clone();
                }
                return;
            }
            // Optimistic upper bound pruning.
            let rem_weight: usize = subs[idx..]
                .iter()
                .map(|s| s.nodes.len() + s.metadata.internal_edge_count)
                .sum();
            if cur_weight + rem_weight <= *best_weight {
                return;
            }
            let can_take = subs[idx].nodes.iter().all(|n| !used.contains(n));
            if can_take {
                for &n in &subs[idx].nodes {
                    used.insert(n);
                }
                cur.push(idx);
                let w = subs[idx].nodes.len() + subs[idx].metadata.internal_edge_count;
                rec(idx + 1, subs, used, cur, cur_weight + w, best, best_weight);
                cur.pop();
                for &n in &subs[idx].nodes {
                    used.remove(&n);
                }
            }
            rec(idx + 1, subs, used, cur, cur_weight, best, best_weight);
        }
        let mut used = BTreeSet::new();
        let mut cur = Vec::new();
        let mut best = Vec::new();
        let mut best_w = 0usize;
        rec(0, subs, &mut used, &mut cur, 0, &mut best, &mut best_w);
        return best.into_iter().map(|i| subs[i]).collect();
    }

    let mut order: Vec<usize> = (0..subs.len()).collect();
    order.sort_by(|&a, &b| {
        let wa = subs[a].nodes.len() + subs[a].metadata.internal_edge_count;
        let wb = subs[b].nodes.len() + subs[b].metadata.internal_edge_count;
        wb.cmp(&wa).then_with(|| a.cmp(&b))
    });
    let mut used: BTreeSet<NodeId> = BTreeSet::new();
    let mut chosen = Vec::new();
    for idx in order {
        if subs[idx].nodes.iter().all(|n| !used.contains(n)) {
            used.extend(subs[idx].nodes.iter().copied());
            chosen.push(subs[idx]);
        }
    }
    chosen
}

fn make_canonical_instance(
    sub: &ExtractedSubgraph,
    in_perm_to_canon: &[usize],
    out_perm_to_canon: &[usize],
) -> SubgraphInstance {
    let input_edges = in_perm_to_canon
        .iter()
        .map(|&orig_idx| sub.input_edges[orig_idx])
        .collect();
    let output_edges = out_perm_to_canon
        .iter()
        .map(|&orig_idx| sub.output_edges[orig_idx])
        .collect();
    SubgraphInstance {
        nodes: sub.nodes.clone(),
        input_edges,
        output_edges,
    }
}

fn compute_optimistic_and_breakeven(
    original: &Circuit,
    macro_def: &MacroDef,
    instances: &[SubgraphInstance],
    whole_graph_cost: &WholeGraphReencodingCost,
    split_code_tax: bool,
) -> (f64, f64, f64, Option<usize>, Option<usize>) {
    let n_before = original.node_count();
    let m_before = original.edges().len();
    let k_bits = f64::from(original.width().bits());
    let base_node_before = (Primitive::PALETTE_SIZE as f64).log2();

    let src_ports_before = usize::from(original.num_inputs())
        + original
            .nodes()
            .iter()
            .map(|p| usize::from(p.output_arity()))
            .sum::<usize>();
    let dst_ports_before = usize::from(original.num_outputs())
        + original
            .nodes()
            .iter()
            .map(|p| usize::from(p.input_arity()))
            .sum::<usize>();
    let bit_per_wire_before = ((src_ports_before.max(1) * dst_ports_before.max(1)) as f64).log2();

    let mut removed_node_bits = 0.0f64;
    let mut removed_wire_bits = 0.0f64;
    let mut removed_nodes_total = 0usize;
    let mut removed_internal_edges_total = 0usize;
    let mut removed_src_ports_total = 0usize;
    let mut removed_dst_ports_total = 0usize;

    for inst in instances {
        removed_nodes_total += inst.nodes.len();
        for &nid in &inst.nodes {
            let prim = original.nodes()[nid.index()];
            removed_src_ports_total += usize::from(prim.output_arity());
            removed_dst_ports_total += usize::from(prim.input_arity());
            if !split_code_tax && prim == Primitive::Split {
                continue;
            }
            removed_node_bits += base_node_before + delay_init_bits(prim, k_bits);
        }
        for edge in original.edges() {
            if let (SignalSource::NodeOut { node: sn, .. }, SignalSink::NodeIn { node: dn, .. }) =
                (edge.src, edge.dst)
                && inst.nodes.contains(&sn)
                && inst.nodes.contains(&dn)
            {
                removed_internal_edges_total += 1;
                let is_untaxed_split = !split_code_tax
                    && original.nodes()[sn.index()] == Primitive::Split
                    && matches!(edge.src, SignalSource::NodeOut { port: 1, .. });
                if !is_untaxed_split {
                    removed_wire_bits += bit_per_wire_before;
                }
            }
        }
    }

    let k_calls = instances.len();
    let n_after = n_before - removed_nodes_total + k_calls;
    let m_after = m_before - removed_internal_edges_total;
    let header_before = elias_gamma_bits(n_before) + elias_gamma_bits(m_before);
    let header_after = elias_gamma_bits(n_after) + elias_gamma_bits(m_after);
    let header_saving = (header_before - header_after).max(0.0);

    let src_ports_after =
        src_ports_before - removed_src_ports_total + k_calls * usize::from(macro_def.output_arity);
    let dst_ports_after =
        dst_ports_before - removed_dst_ports_total + k_calls * usize::from(macro_def.input_arity);
    let bit_per_wire_after = ((src_ports_after.max(1) * dst_ports_after.max(1)) as f64).log2();
    let wire_repricing_saving =
        ((m_after as f64) * (bit_per_wire_before - bit_per_wire_after)).max(0.0);

    let call_node_bits = ((Primitive::PALETTE_SIZE + 1) as f64).log2();
    let optimistic_removable_bits =
        removed_node_bits + removed_wire_bits + header_saving + wire_repricing_saving;
    let min_definition_and_call_bits =
        whole_graph_cost.palette_bits + (k_calls as f64) * call_node_bits;
    let optimistic_net_savings_bits = optimistic_removable_bits - min_definition_and_call_bits;

    let avg_local_removed = (removed_node_bits + removed_wire_bits) / (k_calls.max(1) as f64);
    let per_call_gain = avg_local_removed - call_node_bits;
    let optimistic_break_even_multiplicity = if per_call_gain > 1e-12 {
        Some(((whole_graph_cost.palette_bits / per_call_gain).floor() as usize + 1).max(2))
    } else {
        None
    };

    // Exact whole-graph break-even multiplicity in this outside-node context:
    // keep outside nodes/edges fixed and scale `m` identical copies of `macro_def`.
    let n_ext = n_before - removed_nodes_total;
    let m_ext_and_bounds = m_before - removed_internal_edges_total;
    let m_body_int = macro_def
        .body
        .edges()
        .iter()
        .filter(|e| {
            matches!(e.src, SignalSource::NodeOut { .. })
                && matches!(e.dst, SignalSink::NodeIn { .. })
        })
        .count();
    let n_body = macro_def.body.node_count();
    let body_node_bits_lvl0: f64 = macro_def
        .body
        .nodes()
        .iter()
        .map(|&p| {
            if !split_code_tax && p == Primitive::Split {
                0.0
            } else {
                base_node_before + delay_init_bits(p, k_bits)
            }
        })
        .sum();
    let body_src_ports: usize = macro_def
        .body
        .nodes()
        .iter()
        .map(|p| usize::from(p.output_arity()))
        .sum();
    let body_dst_ports: usize = macro_def
        .body
        .nodes()
        .iter()
        .map(|p| usize::from(p.input_arity()))
        .sum();
    let ext_node_bits_lvl0 = {
        let mut sum = 0.0;
        let in_any_inst: BTreeSet<NodeId> = instances
            .iter()
            .flat_map(|i| i.nodes.iter().copied())
            .collect();
        for (idx, &p) in original.nodes().iter().enumerate() {
            if !in_any_inst.contains(&NodeId(idx as u32)) {
                if !split_code_tax && p == Primitive::Split {
                    continue;
                }
                sum += base_node_before + delay_init_bits(p, k_bits);
            }
        }
        sum
    };
    let ext_node_count_for_palette = {
        let in_any_inst: BTreeSet<NodeId> = instances
            .iter()
            .flat_map(|i| i.nodes.iter().copied())
            .collect();
        original
            .nodes()
            .iter()
            .enumerate()
            .filter(|(idx, p)| {
                !in_any_inst.contains(&NodeId(*idx as u32))
                    && (split_code_tax || **p != Primitive::Split)
            })
            .count()
    };
    let ext_src_ports = src_ports_before - removed_src_ports_total;
    let ext_dst_ports = dst_ports_before - removed_dst_ports_total;
    let pal_bits = palette_description_bits(std::slice::from_ref(macro_def), split_code_tax);
    let opcode_delta = call_node_bits - base_node_before;
    let ext_node_bits_lvl1 =
        ext_node_bits_lvl0 + (ext_node_count_for_palette as f64) * opcode_delta;

    let mut exact_break_even_multiplicity = None;
    for m_copies in 2..=256usize {
        let n_b = n_ext + m_copies * n_body;
        let m_b = m_ext_and_bounds + m_copies * m_body_int;
        let sp_b = ext_src_ports + m_copies * body_src_ports;
        let dp_b = ext_dst_ports + m_copies * body_dst_ports;
        let bpw_b = ((sp_b.max(1) * dp_b.max(1)) as f64).log2();
        let l_bef = elias_gamma_bits(n_b)
            + elias_gamma_bits(m_b)
            + ext_node_bits_lvl0
            + (m_copies as f64) * body_node_bits_lvl0
            + (m_b as f64) * bpw_b;

        let n_a = n_ext + m_copies;
        let m_a = m_ext_and_bounds;
        let sp_a = ext_src_ports + m_copies * usize::from(macro_def.output_arity);
        let dp_a = ext_dst_ports + m_copies * usize::from(macro_def.input_arity);
        let bpw_a = ((sp_a.max(1) * dp_a.max(1)) as f64).log2();
        let l_aft = pal_bits
            + elias_gamma_bits(n_a)
            + elias_gamma_bits(m_a)
            + ext_node_bits_lvl1
            + (m_copies as f64) * call_node_bits
            + (m_a as f64) * bpw_a;

        if l_bef - l_aft > 0.0 {
            exact_break_even_multiplicity = Some(m_copies);
            break;
        }
    }

    (
        optimistic_removable_bits,
        min_definition_and_call_bits,
        optimistic_net_savings_bits,
        optimistic_break_even_multiplicity,
        exact_break_even_multiplicity,
    )
}

fn has_dead_split_port(body: &Circuit) -> bool {
    for (idx, &prim) in body.nodes().iter().enumerate() {
        if prim == Primitive::Split {
            let nid = NodeId(idx as u32);
            let out_edges = body
                .edges()
                .iter()
                .filter(|e| matches!(e.src, SignalSource::NodeOut { node, .. } if node == nid))
                .count();
            if out_edges < 2 {
                return true;
            }
        }
    }
    false
}

fn normalize_k1_sub_to_add(body: &Circuit) -> Circuit {
    let mut out = Circuit::new(
        body.width(),
        body.num_inputs(),
        body.num_outputs(),
        body.wire_delay(),
    );
    for &p in body.nodes() {
        out.add_node(if p == Primitive::Sub {
            Primitive::Add
        } else {
            p
        });
    }
    for edge in body.edges() {
        out.connect_hops(edge.src, edge.dst, edge.hops);
    }
    out
}

fn is_trivial_equivalence(
    circuit: &Circuit,
    sub_a: &ExtractedSubgraph,
    sub_b: &ExtractedSubgraph,
) -> bool {
    let min_nodes = sub_a.body.node_count().min(sub_b.body.node_count());
    if min_nodes <= 1 {
        return true;
    }
    if sub_a.nodes.is_subset(&sub_b.nodes) || sub_b.nodes.is_subset(&sub_a.nodes) {
        return true;
    }
    if has_dead_split_port(&sub_a.body) || has_dead_split_port(&sub_b.body) {
        return true;
    }
    if circuit.width().bits() == 1 {
        let norm_a = normalize_k1_sub_to_add(&sub_a.body);
        let norm_b = normalize_k1_sub_to_add(&sub_b.body);
        if canonicalize_up_to_ports(&norm_a).0 == canonicalize_up_to_ports(&norm_b).0 {
            return true;
        }
    }
    // Check if an input port is semantically unused (constant/redundant wire wrapper) when combinational.
    if sub_a.body.delay_count() == 0 && sub_a.body.num_inputs() >= 1 && circuit.width().bits() <= 4
    {
        let width = circuit.width();
        let m = usize::from(sub_a.body.num_inputs());
        let card = 1usize << width.bits();
        if let Some(total) = card.checked_pow(m as u32)
            && total <= 256
            && let Ok(comp) = sub_a.body.compile()
        {
            let mut st = ScalarState::new(&comp);
            let mut outputs = Vec::with_capacity(total);
            let mut inp = vec![0u64; m];
            let mut out = vec![0u64; usize::from(sub_a.body.num_outputs())];
            for v in 0..total {
                let mut t = v;
                for slot in &mut inp {
                    *slot = (t % card) as u64;
                    t /= card;
                }
                if st.step(&comp, &inp, &mut out).is_ok() {
                    outputs.push(out.clone());
                }
            }
            if outputs.len() == total {
                // Constant output across all inputs => trivial constant alias.
                if outputs.windows(2).all(|w| w[0] == w[1]) {
                    return true;
                }
                // Check if any input coordinate has zero influence on outputs.
                for coord in 0..m {
                    let mut stride = 1usize;
                    for _ in 0..coord {
                        stride *= card;
                    }
                    let mut depends = false;
                    for v in 0..total {
                        if (v / stride).is_multiple_of(card) {
                            for alt in 1..card {
                                let v2 = v + alt * stride;
                                if outputs[v] != outputs[v2] {
                                    depends = true;
                                    break;
                                }
                            }
                        }
                        if depends {
                            break;
                        }
                    }
                    if !depends {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Evaluates Class (a) repeated cones and Class (b) distinct equivalent forms in `circuit`.
#[must_use]
pub fn analyze_circuit_opportunities(
    circuit: &Circuit,
    max_inputs: usize,
    max_outputs: usize,
    max_ports: usize,
    split_code_tax: bool,
) -> CircuitOpportunityAnalysis {
    let l_before_bits = circuit_code_bits_with_tax(circuit, 0, split_code_tax);
    let subs = extract_admissible_subgraphs(
        circuit,
        max_inputs,
        max_outputs,
        max_ports,
        DEFAULT_MAX_SUBGRAPH_NODES,
    );

    // Group by `port_permuted_key` for Class (a).
    let mut by_key: BTreeMap<String, Vec<&ExtractedSubgraph>> = BTreeMap::new();
    for s in &subs {
        by_key
            .entry(s.port_permuted_key.clone())
            .or_default()
            .push(s);
    }

    let mut repeated_cones = Vec::new();
    for (key, group) in &by_key {
        if group.len() < 2 {
            continue;
        }
        let rep = group[0];
        // A 1-node combinational primitive cannot yield savings even at arbitrary multiplicity.
        if rep.body.node_count() < 2 && rep.body.delay_count() == 0 {
            continue;
        }
        let chosen = select_disjoint_instances(group);
        if chosen.len() < 2 {
            continue;
        }
        let macro_def = MacroDef {
            name: format!("rep_{}", repeated_cones.len()),
            input_arity: rep.canonical_body.num_inputs(),
            output_arity: rep.canonical_body.num_outputs(),
            wire_delay: rep.canonical_body.wire_delay(),
            body: rep.canonical_body.clone(),
        };
        let instances: Vec<SubgraphInstance> = chosen
            .iter()
            .map(|s| make_canonical_instance(s, &s.to_canonical_in_perm, &s.to_canonical_out_perm))
            .collect();
        let Ok(pc) = replace_disjoint_subgraphs_with_macro(circuit, &macro_def, &instances) else {
            continue;
        };
        let Ok(cost) = evaluate_whole_graph_reencoding(circuit, &pc, split_code_tax) else {
            continue;
        };
        let (opt_rem, min_def_call, opt_net, opt_be, exact_be) = compute_optimistic_and_breakeven(
            circuit,
            &macro_def,
            &instances,
            &cost,
            split_code_tax,
        );

        let anchor_order_key = &chosen[0].port_ordered_key;
        let strict_count = chosen
            .iter()
            .filter(|s| &s.port_ordered_key == anchor_order_key)
            .count();
        let perm_count = chosen.len() - strict_count;

        repeated_cones.push(RepeatedConeCandidate {
            port_permuted_key: key.clone(),
            metadata: rep.metadata.clone(),
            total_occurrences_seen: group.len(),
            non_overlapping_multiplicity: chosen.len(),
            strict_port_order_count: strict_count,
            port_permuted_count: perm_count,
            optimistic_removable_bits: opt_rem,
            min_definition_and_call_bits: min_def_call,
            optimistic_net_savings_bits: opt_net,
            whole_graph_cost: cost,
            optimistic_break_even_multiplicity: opt_be,
            exact_break_even_multiplicity: exact_be,
            occurrence_context_keys: chosen
                .iter()
                .map(|s| s.structural_context_key.clone())
                .collect(),
            is_maximal: true,
            chosen_node_sets: chosen.iter().map(|s| s.nodes.clone()).collect(),
        });
    }
    repeated_cones.sort_by(|a, b| {
        b.whole_graph_cost
            .net_savings_bits
            .total_cmp(&a.whole_graph_cost.net_savings_bits)
    });
    for i in 0..repeated_cones.len() {
        let subsumed = (0..repeated_cones.len()).any(|j| {
            i != j
                && repeated_cones[j].metadata.node_count > repeated_cones[i].metadata.node_count
                && repeated_cones[j].whole_graph_cost.net_savings_bits
                    >= repeated_cones[i].whole_graph_cost.net_savings_bits
                && repeated_cones[i].chosen_node_sets.iter().all(|si| {
                    repeated_cones[j]
                        .chosen_node_sets
                        .iter()
                        .any(|sj| si.is_subset(sj))
                })
        });
        repeated_cones[i].is_maximal = !subsumed;
    }

    // Class (b): Compare distinct canonical classes sharing `(input_arity, output_arity, wire_delay)`.
    type PermutedProbe = (Vec<usize>, Vec<usize>, Circuit, Vec<u64>);
    #[derive(Clone)]
    struct GroupEntry<'a> {
        key: String,
        subs: Vec<&'a ExtractedSubgraph>,
        rep: &'a ExtractedSubgraph,
        permuted_probes: Vec<PermutedProbe>,
    }

    let mut by_iface: BTreeMap<(u16, u16, bool), Vec<GroupEntry<'_>>> = BTreeMap::new();
    for (key, group) in &by_key {
        let rep = group[0];
        let m = usize::from(rep.body.num_inputs());
        let p = usize::from(rep.body.num_outputs());
        let is_tph = rep.body.wire_delay() == WireDelayMode::TicksPerHop;
        let in_perms = if m <= 4 {
            permutations(m)
        } else {
            vec![(0..m).collect()]
        };
        let out_perms = if p <= 2 {
            permutations(p)
        } else {
            vec![(0..p).collect()]
        };
        let mut probes = Vec::new();
        for ip in &in_perms {
            for op in &out_perms {
                let permuted = permute_body_ports(&rep.canonical_body, ip, op);
                if let Some(sig) = semantic_probe_signature(&permuted) {
                    probes.push((ip.clone(), op.clone(), permuted, sig));
                }
            }
        }
        by_iface
            .entry((rep.body.num_inputs(), rep.body.num_outputs(), is_tph))
            .or_default()
            .push(GroupEntry {
                key: key.clone(),
                subs: group.clone(),
                rep,
                permuted_probes: probes,
            });
    }

    let mut equivalence_candidates = Vec::new();
    for entries in by_iface.values() {
        for i in 0..entries.len() {
            for j in (i + 1)..entries.len() {
                let ga = &entries[i];
                let gb = &entries[j];
                let has_disjoint_pair = ga
                    .subs
                    .iter()
                    .any(|sa| gb.subs.iter().any(|sb| sa.nodes.is_disjoint(&sb.nodes)));
                if !has_disjoint_pair {
                    continue;
                }
                let Some(probe_a) = ga.permuted_probes.first() else {
                    continue;
                };
                let mut matched_verdict: Option<(Vec<usize>, Vec<usize>, EquivalenceVerdict)> =
                    None;
                for (ip_b, op_b, _, sig_b) in &gb.permuted_probes {
                    if *sig_b != probe_a.3 {
                        continue;
                    }
                    let verdict = verify_body_equivalence(
                        &ga.rep.canonical_body,
                        &gb.rep.canonical_body,
                        ip_b,
                        op_b,
                    );
                    if matches!(
                        verdict,
                        EquivalenceVerdict::ProvenCombinational { .. }
                            | EquivalenceVerdict::ProvenSequential { .. }
                    ) {
                        matched_verdict = Some((ip_b.clone(), op_b.clone(), verdict));
                        break;
                    }
                }
                let Some((ip_b, op_b, verdict)) = matched_verdict else {
                    continue;
                };

                // Choose cheaper body as canonical macro definition.
                let cost_a = circuit_code_bits_with_tax(&ga.rep.canonical_body, 0, split_code_tax);
                let cost_b = circuit_code_bits_with_tax(&gb.rep.canonical_body, 0, split_code_tax);
                let (canon_is_a, canon_body, alt_meta, canon_meta) = if cost_a <= cost_b {
                    (
                        true,
                        ga.rep.canonical_body.clone(),
                        gb.rep.metadata.clone(),
                        ga.rep.metadata.clone(),
                    )
                } else {
                    (
                        false,
                        gb.rep.canonical_body.clone(),
                        ga.rep.metadata.clone(),
                        gb.rep.metadata.clone(),
                    )
                };

                let mut inv_ip = vec![0usize; ip_b.len()];
                for (pb, &pa) in ip_b.iter().enumerate() {
                    inv_ip[pa] = pb;
                }
                let mut inv_op = vec![0usize; op_b.len()];
                for (pb, &pa) in op_b.iter().enumerate() {
                    inv_op[pa] = pb;
                }

                // Collect disjoint occurrences across both equivalent classes.
                let mut combined_subs: Vec<&ExtractedSubgraph> = Vec::new();
                combined_subs.extend(ga.subs.iter().copied());
                combined_subs.extend(gb.subs.iter().copied());
                let chosen = select_disjoint_instances(&combined_subs);
                if chosen.is_empty() {
                    continue;
                }

                // Check triviality using representative disjoint pair if available.
                let is_trivial = {
                    let rep_a = ga.subs[0];
                    let rep_b = gb.subs[0];
                    is_trivial_equivalence(circuit, rep_a, rep_b)
                };
                let classification = if is_trivial {
                    EquivalenceClassification::TrivialIdentity
                } else if matches!(verdict, EquivalenceVerdict::ProvenCombinational { .. }) {
                    EquivalenceClassification::NonTrivialCombinational
                } else {
                    EquivalenceClassification::NonTrivialSequential
                };

                let macro_def = MacroDef {
                    name: format!("h7_eq_{}", equivalence_candidates.len()),
                    input_arity: canon_body.num_inputs(),
                    output_arity: canon_body.num_outputs(),
                    wire_delay: canon_body.wire_delay(),
                    body: canon_body,
                };

                let instances: Vec<SubgraphInstance> = chosen
                    .iter()
                    .map(|s| {
                        let is_a = s.port_permuted_key == ga.key;
                        if (canon_is_a && is_a) || (!canon_is_a && !is_a) {
                            make_canonical_instance(
                                s,
                                &s.to_canonical_in_perm,
                                &s.to_canonical_out_perm,
                            )
                        } else if canon_is_a {
                            // `s` is B, macro is A: map A_port -> B_canon_port -> orig_port
                            let ip: Vec<usize> = ip_b
                                .iter()
                                .map(|&b_canon| s.to_canonical_in_perm[b_canon])
                                .collect();
                            let op: Vec<usize> = op_b
                                .iter()
                                .map(|&b_canon| s.to_canonical_out_perm[b_canon])
                                .collect();
                            make_canonical_instance(s, &ip, &op)
                        } else {
                            // `s` is A, macro is B
                            let ip: Vec<usize> = inv_ip
                                .iter()
                                .map(|&a_canon| s.to_canonical_in_perm[a_canon])
                                .collect();
                            let op: Vec<usize> = inv_op
                                .iter()
                                .map(|&a_canon| s.to_canonical_out_perm[a_canon])
                                .collect();
                            make_canonical_instance(s, &ip, &op)
                        }
                    })
                    .collect();

                let Ok(pc) = replace_disjoint_subgraphs_with_macro(circuit, &macro_def, &instances)
                else {
                    continue;
                };
                let Ok(cost) = evaluate_whole_graph_reencoding(circuit, &pc, split_code_tax) else {
                    continue;
                };
                let (opt_rem, min_def_call, opt_net, opt_be, exact_be) =
                    compute_optimistic_and_breakeven(
                        circuit,
                        &macro_def,
                        &instances,
                        &cost,
                        split_code_tax,
                    );

                equivalence_candidates.push(H7EquivalenceCandidate {
                    key_a: ga.key.clone(),
                    key_b: gb.key.clone(),
                    classification,
                    verdict,
                    metadata_canonical: canon_meta,
                    metadata_alt: alt_meta,
                    disjoint_instances_total: chosen.len(),
                    optimistic_removable_bits: opt_rem,
                    min_definition_and_call_bits: min_def_call,
                    optimistic_net_savings_bits: opt_net,
                    whole_graph_cost: cost,
                    optimistic_break_even_multiplicity: opt_be,
                    exact_break_even_multiplicity: exact_be,
                    occurrence_context_keys: chosen
                        .iter()
                        .map(|s| s.structural_context_key.clone())
                        .collect(),
                    is_maximal: true,
                    chosen_node_sets: chosen.iter().map(|s| s.nodes.clone()).collect(),
                });
            }
        }
    }
    equivalence_candidates.sort_by(|a, b| {
        b.whole_graph_cost
            .net_savings_bits
            .total_cmp(&a.whole_graph_cost.net_savings_bits)
    });
    for i in 0..equivalence_candidates.len() {
        let subsumed = (0..equivalence_candidates.len()).any(|j| {
            i != j
                && equivalence_candidates[j].classification
                    == equivalence_candidates[i].classification
                && equivalence_candidates[j].metadata_canonical.node_count
                    > equivalence_candidates[i].metadata_canonical.node_count
                && equivalence_candidates[j].whole_graph_cost.net_savings_bits
                    >= equivalence_candidates[i].whole_graph_cost.net_savings_bits
                && equivalence_candidates[i].chosen_node_sets.iter().all(|si| {
                    equivalence_candidates[j]
                        .chosen_node_sets
                        .iter()
                        .any(|sj| si.is_subset(sj))
                })
        });
        equivalence_candidates[i].is_maximal = !subsumed;
    }

    let nontrivial_h7_candidates: Vec<H7EquivalenceCandidate> = equivalence_candidates
        .iter()
        .filter(|c| {
            matches!(
                c.classification,
                EquivalenceClassification::NonTrivialCombinational
                    | EquivalenceClassification::NonTrivialSequential
            )
        })
        .cloned()
        .collect();

    let best_optimistic_savings_bits = repeated_cones
        .iter()
        .map(|r| r.optimistic_net_savings_bits)
        .chain(
            equivalence_candidates
                .iter()
                .map(|e| e.optimistic_net_savings_bits),
        )
        .max_by(f64::total_cmp);
    let best_exact_savings_bits = repeated_cones
        .iter()
        .map(|r| r.whole_graph_cost.net_savings_bits)
        .chain(
            equivalence_candidates
                .iter()
                .map(|e| e.whole_graph_cost.net_savings_bits),
        )
        .max_by(f64::total_cmp);
    let best_nontrivial_h7_optimistic_bits = nontrivial_h7_candidates
        .iter()
        .map(|e| e.optimistic_net_savings_bits)
        .max_by(f64::total_cmp);
    let best_nontrivial_h7_exact_bits = nontrivial_h7_candidates
        .iter()
        .map(|e| e.whole_graph_cost.net_savings_bits)
        .max_by(f64::total_cmp);

    // Interface-size sensitivity sweep over `max_total_ports in 2..=max_ports`.
    let mut interface_sensitivity = Vec::new();
    for port_cap in 2..=max_ports.max(2) {
        let adm_cnt = subs
            .iter()
            .filter(|s| usize::from(s.metadata.total_boundary_ports) <= port_cap)
            .count();
        let rep_filtered: Vec<&RepeatedConeCandidate> = repeated_cones
            .iter()
            .filter(|r| usize::from(r.metadata.total_boundary_ports) <= port_cap)
            .collect();
        let eq_filtered: Vec<&H7EquivalenceCandidate> = equivalence_candidates
            .iter()
            .filter(|e| usize::from(e.metadata_canonical.total_boundary_ports) <= port_cap)
            .collect();
        let nt_filtered: Vec<&H7EquivalenceCandidate> = nontrivial_h7_candidates
            .iter()
            .filter(|e| usize::from(e.metadata_canonical.total_boundary_ports) <= port_cap)
            .collect();
        interface_sensitivity.push(InterfaceSensitivityRow {
            max_total_ports: port_cap,
            admissible_subgraphs: adm_cnt,
            repeated_cone_groups: rep_filtered.len(),
            best_repeated_optimistic_bits: rep_filtered
                .iter()
                .map(|r| r.optimistic_net_savings_bits)
                .max_by(f64::total_cmp),
            best_repeated_exact_bits: rep_filtered
                .iter()
                .map(|r| r.whole_graph_cost.net_savings_bits)
                .max_by(f64::total_cmp),
            distinct_equivalent_pairs: eq_filtered.len(),
            nontrivial_h7_pairs: nt_filtered.len(),
            best_h7_optimistic_bits: nt_filtered
                .iter()
                .map(|e| e.optimistic_net_savings_bits)
                .max_by(f64::total_cmp),
            best_h7_exact_bits: nt_filtered
                .iter()
                .map(|e| e.whole_graph_cost.net_savings_bits)
                .max_by(f64::total_cmp),
        });
    }

    CircuitOpportunityAnalysis {
        circuit_node_count: circuit.node_count(),
        circuit_edge_count: circuit.edges().len(),
        circuit_l_before_bits: l_before_bits,
        admissible_subgraphs_count: subs.len(),
        repeated_cones,
        equivalence_candidates,
        nontrivial_h7_candidates,
        best_optimistic_savings_bits,
        best_exact_savings_bits,
        best_nontrivial_h7_optimistic_bits,
        best_nontrivial_h7_exact_bits,
        interface_sensitivity,
    }
}
