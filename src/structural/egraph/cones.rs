use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::structural::ComparatorSite;
use crate::structural::proof_checker::extract_subcircuit_with_crossing_edges;
use crate::substrate::{Circuit, NodeId, Primitive, SignalSink, SignalSource, WireDelayMode};

use super::rubric::canonicalize_body_up_to_ports;
use super::{
    ConsolidationWorkRates, ExplorerBudget, ExplorerConfig, ExplorerTelemetry, HostConeRole,
    SeededHostCone,
};

pub(super) fn classify_causal_roles(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
) -> (BTreeSet<NodeId>, BTreeSet<NodeId>, Vec<BTreeSet<NodeId>>) {
    let protected: BTreeSet<NodeId> = comparators
        .iter()
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();

    let mut alt_arms: Vec<BTreeSet<NodeId>> = Vec::with_capacity(comparators.len());
    for comp in comparators {
        let mut arm = BTreeSet::new();
        if let Some(alt_e) = circuit.edges().iter().find(|e| {
            e.dst
                == SignalSink::NodeIn {
                    node: comp.sub_node,
                    port: 1,
                }
        }) {
            let mut stack = Vec::new();
            if let SignalSource::NodeOut { node, .. } = alt_e.src {
                stack.push(node);
            }
            while let Some(cur) = stack.pop() {
                if protected.contains(&cur) || !arm.insert(cur) {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: d, .. } = e.dst
                        && d == cur
                        && let SignalSource::NodeOut { node: s, .. } = e.src
                    {
                        stack.push(s);
                    }
                }
            }
        }
        alt_arms.push(arm);
    }

    let mut primary_exclusive = BTreeSet::new();
    for out_p in 0..circuit.num_outputs() {
        if let Some(edge) = circuit
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            let mut stack = Vec::new();
            if let SignalSource::NodeOut { node, .. } = edge.src {
                stack.push(node);
            }
            while let Some(cur) = stack.pop() {
                if protected.contains(&cur) || !primary_exclusive.insert(cur) {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: d, .. } = e.dst
                        && d == cur
                        && let SignalSource::NodeOut { node: s, .. } = e.src
                    {
                        stack.push(s);
                    }
                }
            }
        }
    }

    // Separate truly alt-exclusive vs primary-exclusive nodes (shared upstream Split stays shared).
    let alt_union: BTreeSet<NodeId> = alt_arms.iter().flat_map(|s| s.iter().copied()).collect();
    let true_primary_only: BTreeSet<NodeId> =
        primary_exclusive.difference(&alt_union).copied().collect();
    let true_alt_only: Vec<BTreeSet<NodeId>> = alt_arms
        .into_iter()
        .map(|s| s.difference(&primary_exclusive).copied().collect())
        .collect();

    (protected, true_primary_only, true_alt_only)
}

/// Extracts all admissible held bounded-interface cones from `circuit`, filtering comparator sites
/// and enforcing causal-arm separation.
#[must_use]
pub fn extract_seeded_host_cones(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    config: &ExplorerConfig,
    telemetry: &mut ExplorerTelemetry,
) -> Vec<SeededHostCone> {
    let mut budget = ExplorerBudget::new(None, ConsolidationWorkRates::default());
    extract_seeded_host_cones_budgeted(circuit, comparators, config, telemetry, &mut budget)
}

pub(super) fn compute_suspended_comparator_reachability(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    comp_susp_or_voided: &[bool],
) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let n = circuit.node_count();
    let k = comparators.len();
    let mut reaches_sub = vec![Vec::new(); k];
    let mut reaches_out = vec![Vec::new(); k];
    if !comp_susp_or_voided.iter().any(|&v| v) {
        return (reaches_sub, reaches_out);
    }

    let mut rev_adj = vec![Vec::new(); n];
    for edge in circuit.edges() {
        if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
            (edge.src, edge.dst)
        {
            rev_adj[d.index()].push(s);
        }
    }

    let bfs_from = |seeds: Vec<NodeId>| -> Vec<bool> {
        let mut mark = vec![false; n];
        let mut queue = Vec::new();
        for s in seeds {
            if !mark[s.index()] {
                mark[s.index()] = true;
                queue.push(s);
            }
        }
        while let Some(cur) = queue.pop() {
            for &prev in &rev_adj[cur.index()] {
                if !mark[prev.index()] {
                    mark[prev.index()] = true;
                    queue.push(prev);
                }
            }
        }
        mark
    };

    for (c_idx, comp) in comparators.iter().enumerate() {
        if !comp_susp_or_voided.get(c_idx).copied().unwrap_or(false) {
            continue;
        }
        reaches_sub[c_idx] = bfs_from(vec![comp.sub_node]);
        let out_seeds: Vec<NodeId> = circuit
            .edges()
            .iter()
            .filter_map(|e| match (e.src, e.dst) {
                (SignalSource::NodeOut { node, .. }, SignalSink::BoundaryOut(p))
                    if p == comp.target_port =>
                {
                    Some(node)
                }
                _ => None,
            })
            .collect();
        reaches_out[c_idx] = bfs_from(out_seeds);
    }

    (reaches_sub, reaches_out)
}

fn cone_touches_suspended_comparator(
    set: &BTreeSet<NodeId>,
    causal_role: HostConeRole,
    comp_susp_or_voided: &[bool],
    reaches_sub: &[Vec<bool>],
    reaches_out: &[Vec<bool>],
) -> bool {
    match causal_role {
        HostConeRole::AltOnly(c_idx) => comp_susp_or_voided.get(c_idx).copied().unwrap_or(false),
        HostConeRole::InterfacePreserving => {
            comp_susp_or_voided
                .iter()
                .enumerate()
                .any(|(c_idx, &susp)| {
                    susp && set
                        .iter()
                        .any(|&n| reaches_sub[c_idx].get(n.index()).copied().unwrap_or(false))
                })
        }
        HostConeRole::PrimaryOnly => {
            comp_susp_or_voided
                .iter()
                .enumerate()
                .any(|(c_idx, &susp)| {
                    susp && set.iter().any(|&n| {
                        reaches_sub[c_idx].get(n.index()).copied().unwrap_or(false)
                            || reaches_out[c_idx].get(n.index()).copied().unwrap_or(false)
                    })
                })
        }
    }
}

pub(super) fn collect_candidate_sets_sorted(
    circuit: &Circuit,
    protected: &BTreeSet<NodeId>,
    config: &ExplorerConfig,
) -> Vec<(usize, usize, BTreeSet<NodeId>)> {
    let n = circuit.node_count();
    let mut candidate_sets: BTreeSet<BTreeSet<NodeId>> = BTreeSet::new();

    for idx in 0..n {
        let root = NodeId(idx as u32);
        if protected.contains(&root) {
            continue;
        }
        // 1. Depth-truncated backward cones (`depth = 1..=6.min(max_subgraph_nodes)`).
        let max_depth_cap = config.max_subgraph_nodes.clamp(1, 6);
        for max_depth in 1..=max_depth_cap {
            let mut set = BTreeSet::new();
            let mut q = VecDeque::new();
            set.insert(root);
            q.push_back((root, 0usize));
            while let Some((cur, d)) = q.pop_front() {
                if d >= max_depth || set.len() >= config.max_subgraph_nodes {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                        && set.len() < config.max_subgraph_nodes
                        && set.insert(src)
                    {
                        q.push_back((src, d + 1));
                    }
                }
            }
            candidate_sets.insert(set);
        }

        // 2. Full backward cone (reaches BoundaryIn or full autonomous ring closure if `<= max_subgraph_nodes`).
        {
            let mut full = BTreeSet::new();
            let mut stack = vec![root];
            let mut overflowed = false;
            while let Some(cur) = stack.pop() {
                if full.contains(&cur) {
                    continue;
                }
                if full.len() >= config.max_subgraph_nodes {
                    overflowed = true;
                    break;
                }
                full.insert(cur);
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                    {
                        stack.push(src);
                    }
                }
            }
            if !overflowed && !full.is_empty() {
                candidate_sets.insert(full);
            }
        }

        // 3. Combinational-only backward cone (stopping at stateful Delay nodes).
        {
            let mut comb = BTreeSet::new();
            let mut stack = vec![root];
            let mut overflowed = false;
            while let Some(cur) = stack.pop() {
                if comb.contains(&cur) {
                    continue;
                }
                if comb.len() >= config.max_subgraph_nodes {
                    overflowed = true;
                    break;
                }
                comb.insert(cur);
                if circuit.nodes()[cur.index()].is_stateful() {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                        && !circuit.nodes()[src.index()].is_stateful()
                    {
                        stack.push(src);
                    }
                }
            }
            if !overflowed && !comb.is_empty() {
                candidate_sets.insert(comb);
            }
        }

        // 4. Connected frontier BFS in canonical neighbor order up to `config.max_cones_per_root`.
        let mut bfs: Vec<BTreeSet<NodeId>> = vec![BTreeSet::from([root])];
        let mut visited: BTreeSet<BTreeSet<NodeId>> = BTreeSet::from([BTreeSet::from([root])]);
        let mut cursor = 0usize;
        while cursor < bfs.len() && visited.len() < config.max_cones_per_root {
            let cur_set = bfs[cursor].clone();
            cursor += 1;
            candidate_sets.insert(cur_set.clone());
            if cur_set.len() >= config.max_subgraph_nodes {
                continue;
            }
            let mut neighbors = BTreeSet::new();
            for e in circuit.edges() {
                if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
                    (e.src, e.dst)
                {
                    if cur_set.contains(&d) && !cur_set.contains(&s) && !protected.contains(&s) {
                        neighbors.insert(s);
                    }
                    if cur_set.contains(&s) && !cur_set.contains(&d) && !protected.contains(&d) {
                        neighbors.insert(d);
                    }
                }
            }
            for nb in neighbors {
                let mut next = cur_set.clone();
                next.insert(nb);
                if visited.insert(next.clone()) {
                    candidate_sets.insert(next.clone());
                    bfs.push(next);
                    if visited.len() >= config.max_cones_per_root {
                        break;
                    }
                }
            }
        }

        // 5. Downstream Split-fork pair closures: `{Split} U forward_branch0_prefix U forward_branch1_prefix`
        // (strictly forward along `Split.{0, 1}` single-input chain segments up to `max_subgraph_nodes`).
        if circuit.nodes()[idx] == Primitive::Split {
            let chain_prefixes = |start_edge: Option<(NodeId, bool)>| -> Vec<Vec<NodeId>> {
                let mut prefixes = vec![Vec::new()];
                let mut cur = start_edge.map(|(n, _)| n);
                let mut chain = Vec::new();
                while let Some(node) = cur {
                    if node == root
                        || protected.contains(&node)
                        || chain.contains(&node)
                        || chain.len() + 1 >= config.max_subgraph_nodes
                    {
                        break;
                    }
                    chain.push(node);
                    prefixes.push(chain.clone());
                    let mut next_nodes: Vec<NodeId> = circuit
                        .edges()
                        .iter()
                        .filter_map(|e| match (e.src, e.dst) {
                            (
                                SignalSource::NodeOut { node: s, .. },
                                SignalSink::NodeIn { node: d, .. },
                            ) if s == node => Some(d),
                            _ => None,
                        })
                        .collect();
                    next_nodes.sort();
                    next_nodes.dedup();
                    cur = if next_nodes.len() == 1 {
                        Some(next_nodes[0])
                    } else {
                        None
                    };
                }
                prefixes
            };
            let b0 = circuit.edges().iter().find_map(|e| match (e.src, e.dst) {
                (
                    SignalSource::NodeOut { node: s, port: 0 },
                    SignalSink::NodeIn { node: d, .. },
                ) if s == root => Some((d, false)),
                _ => None,
            });
            let b1 = circuit.edges().iter().find_map(|e| match (e.src, e.dst) {
                (
                    SignalSource::NodeOut { node: s, port: 1 },
                    SignalSink::NodeIn { node: d, .. },
                ) if s == root => Some((d, false)),
                _ => None,
            });
            let p0 = chain_prefixes(b0);
            let p1 = chain_prefixes(b1);
            let mut added_pairs = 0usize;
            for a in &p0 {
                for b in &p1 {
                    if added_pairs >= config.max_cones_per_root {
                        break;
                    }
                    if 1 + a.len() + b.len() <= config.max_subgraph_nodes {
                        let mut set = BTreeSet::from([root]);
                        set.extend(a.iter().copied());
                        set.extend(b.iter().copied());
                        if set.len() > 1 && candidate_sets.insert(set) {
                            added_pairs += 1;
                        }
                    }
                }
            }
        }
    }

    // 2. Upstream Split-closure: include a Split node whose BOTH branches enter the cone.
    let split_closures: Vec<BTreeSet<NodeId>> = candidate_sets
        .iter()
        .filter_map(|set| {
            let mut ext = set.clone();
            let mut added = false;
            for e in circuit.edges() {
                if let (
                    SignalSource::NodeOut { node: s, .. },
                    SignalSink::NodeIn { node: d, .. },
                ) = (e.src, e.dst)
                    && set.contains(&d)
                    && !set.contains(&s)
                    && !protected.contains(&s)
                    && circuit.nodes()[s.index()] == Primitive::Split
                    && ext.len() < config.max_subgraph_nodes
                {
                    let all_branches_in = circuit
                        .edges()
                        .iter()
                        .filter(|e2| matches!(e2.src, SignalSource::NodeOut { node, .. } if node == s))
                        .all(|e2| matches!(e2.dst, SignalSink::NodeIn { node: d2, .. } if set.contains(&d2)));
                    if all_branches_in {
                        ext.insert(s);
                        added = true;
                    }
                }
            }
            added.then_some(ext)
        })
        .collect();
    candidate_sets.extend(split_closures);

    let mut ordered: Vec<(usize, usize, BTreeSet<NodeId>)> = candidate_sets
        .into_iter()
        .map(|set| {
            let delays = set
                .iter()
                .filter(|&&node| circuit.nodes()[node.index()].is_stateful())
                .count();
            (set.len(), delays, set)
        })
        .collect();
    ordered.sort();
    ordered
}

pub(super) type Gate1RouteReach<'a> = (&'a [bool], &'a [Vec<bool>], &'a [Vec<bool>]);
pub(super) type ArityOrderKey = (usize, usize, usize, u16, u16, bool);

#[allow(clippy::too_many_arguments)]
pub(super) fn extract_wave_cones_budgeted(
    circuit: &Circuit,
    config: &ExplorerConfig,
    protected: &BTreeSet<NodeId>,
    primary_only: &BTreeSet<NodeId>,
    alt_only_list: &[BTreeSet<NodeId>],
    route_susp_or_voided: Option<Gate1RouteReach<'_>>,
    ordered_candidates: &[(usize, usize, BTreeSet<NodeId>)],
    cand_cursor: &mut usize,
    wave_max_nodes: usize,
    reserve_active: bool,
    downstream_reserve_evals: u64,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Vec<SeededHostCone> {
    let mut out = Vec::new();
    while *cand_cursor < ordered_candidates.len() {
        let (set_len, _, ref set) = ordered_candidates[*cand_cursor];
        if set_len > wave_max_nodes {
            break;
        }
        if reserve_active
            && downstream_reserve_evals > 0
            && budget.remaining().is_some_and(|r| {
                r.saturating_sub(budget.rates.cone_subset_visit_eval) < downstream_reserve_evals
            })
        {
            telemetry.stopped_for_downstream_reserve = true;
            telemetry.truncated = true;
            break;
        }
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            budget.rates.cone_subset_visit_eval,
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        *cand_cursor += 1;
        telemetry.cone_subsets_visited = telemetry.cone_subsets_visited.saturating_add(1);
        if set.is_empty() || set.len() > config.max_subgraph_nodes {
            continue;
        }
        if set.iter().any(|n| protected.contains(n)) {
            telemetry.cones_filtered_comparator += 1;
            continue;
        }
        let touches_primary = set.iter().any(|n| primary_only.contains(n));
        let mut alt_indices_touched = BTreeSet::new();
        for (c_idx, alt_set) in alt_only_list.iter().enumerate() {
            if set.iter().any(|n| alt_set.contains(n)) {
                alt_indices_touched.insert(c_idx);
            }
        }
        if (touches_primary && !alt_indices_touched.is_empty()) || alt_indices_touched.len() > 1 {
            telemetry.cones_filtered_causal_mix += 1;
            continue;
        }
        let causal_role = if touches_primary {
            HostConeRole::PrimaryOnly
        } else if let Some(&c_idx) = alt_indices_touched.first() {
            HostConeRole::AltOnly(c_idx)
        } else {
            HostConeRole::InterfacePreserving
        };

        if let Some((susp_flags, reaches_sub, reaches_out)) = route_susp_or_voided
            && cone_touches_suspended_comparator(
                set,
                causal_role,
                susp_flags,
                reaches_sub,
                reaches_out,
            )
        {
            telemetry.cones_filtered_gate1_route += 1;
            continue;
        }

        let mut input_edges = Vec::new();
        let mut output_edges = Vec::new();
        for &edge in circuit.edges() {
            let src_in = matches!(
                edge.src,
                SignalSource::NodeOut { node, .. } if set.contains(&node)
            );
            let dst_in = matches!(
                edge.dst,
                SignalSink::NodeIn { node, .. } if set.contains(&node)
            );
            if !src_in && dst_in {
                input_edges.push((edge.src, edge.dst));
            } else if src_in && !dst_in {
                output_edges.push((edge.src, edge.dst));
            }
        }
        let m = input_edges.len();
        let p = output_edges.len();
        if m > config.max_inputs || p == 0 || p > config.max_outputs {
            continue;
        }
        if !passes_markov_blanket_filter(
            circuit,
            set,
            &input_edges,
            &output_edges,
            config,
            telemetry,
        ) {
            continue;
        }

        let cone_nodes_u64 = set.len() as u64;
        if reserve_active
            && downstream_reserve_evals > 0
            && budget.remaining().is_some_and(|r| {
                r.saturating_sub(
                    cone_nodes_u64.saturating_mul(budget.rates.cone_extracted_node_eval),
                ) < downstream_reserve_evals
            })
        {
            telemetry.stopped_for_downstream_reserve = true;
            telemetry.truncated = true;
            break;
        }
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            cone_nodes_u64.saturating_mul(budget.rates.cone_extracted_node_eval),
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        telemetry.cone_extracted_nodes = telemetry
            .cone_extracted_nodes
            .saturating_add(cone_nodes_u64);

        let ordered_nodes: Vec<NodeId> = set.iter().copied().collect();
        let Ok((body, _)) = extract_subcircuit_with_crossing_edges(
            circuit,
            &ordered_nodes,
            &input_edges,
            &output_edges,
        ) else {
            continue;
        };
        let (canonical_key, canonical_body, in_perm_rhs_to_canon, out_perm_rhs_to_canon) =
            canonicalize_body_up_to_ports(&body);

        out.push(SeededHostCone {
            host_nodes: ordered_nodes,
            input_edges,
            output_edges,
            body,
            canonical_key,
            canonical_body,
            in_perm_rhs_to_canon,
            out_perm_rhs_to_canon,
            causal_role,
        });
    }
    out.sort_by(|a, b| {
        let ap = usize::from(a.canonical_body.num_inputs())
            + usize::from(a.canonical_body.num_outputs());
        let bp = usize::from(b.canonical_body.num_inputs())
            + usize::from(b.canonical_body.num_outputs());
        ap.cmp(&bp)
            .then_with(|| {
                a.canonical_body
                    .node_count()
                    .cmp(&b.canonical_body.node_count())
            })
            .then_with(|| {
                a.canonical_body
                    .delay_count()
                    .cmp(&b.canonical_body.delay_count())
            })
            .then_with(|| a.canonical_key.cmp(&b.canonical_key))
            .then_with(|| a.host_nodes.cmp(&b.host_nodes))
    });
    telemetry.cones_seeded = telemetry.cones_seeded.saturating_add(out.len());
    out
}

fn extract_seeded_host_cones_budgeted(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    config: &ExplorerConfig,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Vec<SeededHostCone> {
    let (protected, primary_only, alt_only_list) = classify_causal_roles(circuit, comparators);
    let ordered_candidates = collect_candidate_sets_sorted(circuit, &protected, config);
    let mut cand_cursor = 0usize;
    extract_wave_cones_budgeted(
        circuit,
        config,
        &protected,
        &primary_only,
        &alt_only_list,
        None,
        &ordered_candidates,
        &mut cand_cursor,
        config.max_subgraph_nodes,
        false,
        0,
        telemetry,
        budget,
    )
}

pub(super) fn passes_markov_blanket_filter(
    circuit: &Circuit,
    set: &BTreeSet<NodeId>,
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
    config: &ExplorerConfig,
    telemetry: &mut ExplorerTelemetry,
) -> bool {
    let m = input_edges.len();
    let p = output_edges.len();
    if !config.palette_transfer_enabled {
        return m + p <= config.max_total_ports
            && blackbox_acyclic(circuit, set, input_edges, output_edges);
    }
    if m + p > config.max_total_ports
        || m + p >= set.len()
        || !blackbox_acyclic(circuit, set, input_edges, output_edges)
        || !no_external_feedback_path(circuit, set, input_edges, output_edges)
    {
        telemetry.cones_rejected_markov_blanket =
            telemetry.cones_rejected_markov_blanket.saturating_add(1);
        return false;
    }
    true
}

/// Verifies internal `Delay` state has no hidden external feedback escaping the cone boundary:
/// no directed external path in `circuit \ set` connects any outgoing boundary edge back to any
/// incoming boundary edge (including paths through external `Delay`s or `TicksPerHop` edges).
pub(super) fn no_external_feedback_path(
    circuit: &Circuit,
    set: &BTreeSet<NodeId>,
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
) -> bool {
    let external_input_nodes: BTreeSet<NodeId> = input_edges
        .iter()
        .filter_map(|&(src, _)| match src {
            SignalSource::NodeOut { node, .. } if !set.contains(&node) => Some(node),
            _ => None,
        })
        .collect();
    if external_input_nodes.is_empty() {
        return true;
    }

    let mut ext_adj: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for edge in circuit.edges() {
        if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
            (edge.src, edge.dst)
            && !set.contains(&s)
            && !set.contains(&d)
        {
            ext_adj.entry(s).or_default().push(d);
        }
    }

    let mut queue = VecDeque::new();
    let mut seen = BTreeSet::new();
    for &(_, dst) in output_edges {
        if let SignalSink::NodeIn { node: d, .. } = dst
            && !set.contains(&d)
            && seen.insert(d)
        {
            if external_input_nodes.contains(&d) {
                return false;
            }
            queue.push_back(d);
        }
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(nexts) = ext_adj.get(&cur) {
            for &next_d in nexts {
                if external_input_nodes.contains(&next_d) {
                    return false;
                }
                if seen.insert(next_d) {
                    queue.push_back(next_d);
                }
            }
        }
    }
    true
}

pub(super) fn blackbox_acyclic(
    circuit: &Circuit,
    set: &BTreeSet<NodeId>,
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
) -> bool {
    let mut external_comb_adj: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for edge in circuit.edges() {
        if circuit.wire_delay() == WireDelayMode::TicksPerHop && edge.hops > 0 {
            continue;
        }
        if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
            (edge.src, edge.dst)
            && !set.contains(&s)
            && !set.contains(&d)
            && !matches!(circuit.nodes()[s.index()], Primitive::Delay { .. })
            && !matches!(circuit.nodes()[d.index()], Primitive::Delay { .. })
        {
            external_comb_adj.entry(s).or_default().push(d);
        }
    }

    let target_sinks: BTreeSet<SignalSink> = input_edges.iter().map(|&(_, dst)| dst).collect();
    let mut queue = VecDeque::new();
    let mut seen = BTreeSet::new();
    for &(src, dst) in output_edges {
        if target_sinks.contains(&dst) {
            return false;
        }
        let edge_hops = circuit
            .edges()
            .iter()
            .find(|e| e.src == src && e.dst == dst)
            .map_or(0, |e| e.hops);
        if circuit.wire_delay() == WireDelayMode::TicksPerHop && edge_hops > 0 {
            continue;
        }
        if let SignalSink::NodeIn { node: d, .. } = dst
            && !matches!(circuit.nodes()[d.index()], Primitive::Delay { .. })
            && seen.insert(d)
        {
            queue.push_back(d);
        }
    }
    while let Some(cur) = queue.pop_front() {
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: s, .. } = edge.src
                && s == cur
                && (circuit.wire_delay() != WireDelayMode::TicksPerHop || edge.hops == 0)
            {
                if target_sinks.contains(&edge.dst) {
                    return false;
                }
                if let SignalSink::NodeIn { node: next_d, .. } = edge.dst
                    && !matches!(circuit.nodes()[next_d.index()], Primitive::Delay { .. })
                    && seen.insert(next_d)
                {
                    queue.push_back(next_d);
                }
            }
        }
    }
    true
}
