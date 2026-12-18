use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::mdl::{AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{MacroNode, PaletteCircuit};
use crate::structural::ComparatorSite;
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofOutcome,
    certify_and_seal_equivalence, extract_reset_registers,
};
use crate::substrate::{Circuit, NodeId, WireDelayMode};

use super::cones::{
    ArityOrderKey, build_palette_expansion_map, classify_causal_roles,
    collect_hierarchical_candidate_sets_sorted, compute_suspended_comparator_reachability,
    extract_hierarchical_wave_cones_budgeted,
};
use super::explorer::{
    compute_diagonal_probe_signature_budgeted, compute_semantic_probe_signature_budgeted,
};
use super::extraction::{
    extract_hierarchical_equivalence_group, occam_circuit_cmp, speculative_reserve_reached,
};
use super::rubric::{all_permutations, is_one_step_supplied_rewrite, is_trivial_h7};
use super::{
    ConsolidationWorkRates, EGraphMacroProposal, ExplorerBudget, ExplorerConfig,
    ExplorerDerivationKind, ExplorerTelemetry, SeededHostCone,
};

/// Level-2 hierarchical macro consolidation proposal enclosing active [`MacroNode::Call`] sites.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HierarchicalMacroProposal {
    pub base: EGraphMacroProposal,
    pub hierarchical_body: HierarchicalMacroBody,
    pub reuse_depth: usize,
    pub promoted_palette_circuit: PaletteCircuit,
    pub new_macro_id: usize,
    pub old_exp_to_new_exp: Vec<Option<NodeId>>,
    pub new_pnode_to_old_pnode: Vec<Option<usize>>,
}

/// Result of bounded Level-2 hierarchical exploration over a [`PaletteCircuit`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HierarchicalExplorationResult {
    pub proposals: Vec<HierarchicalMacroProposal>,
    pub telemetry: ExplorerTelemetry,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn explore_level2_hierarchical_proposals_budgeted(
    axiom_library: &AxiomLibrary,
    host_pc: &PaletteCircuit,
    expanded_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
    max_node_evals: Option<u64>,
    rates: ConsolidationWorkRates,
    route_susp_or_voided: Option<&[bool]>,
    downstream_reserve_evals: u64,
) -> HierarchicalExplorationResult {
    let mut telemetry = ExplorerTelemetry::default();
    if !config.palette_transfer_enabled
        || axiom_library.is_empty()
        || !host_pc
            .nodes
            .iter()
            .any(|mn| matches!(mn, MacroNode::Call { .. }))
    {
        return HierarchicalExplorationResult {
            proposals: Vec::new(),
            telemetry,
        };
    }

    let mut budget = ExplorerBudget::new(max_node_evals, rates);
    let Ok(exp_map) = build_palette_expansion_map(host_pc) else {
        return HierarchicalExplorationResult {
            proposals: Vec::new(),
            telemetry,
        };
    };

    let (protected, primary_only, alt_only_list) =
        classify_causal_roles(expanded_circuit, comparators);
    let mut protected_pnodes = BTreeSet::new();
    for (p_idx, exp_nodes) in exp_map.pnode_exp_nodes.iter().enumerate() {
        if exp_nodes.iter().any(|n| protected.contains(n)) {
            protected_pnodes.insert(NodeId(p_idx as u32));
        }
    }

    let reach_storage = if let Some(flags) = route_susp_or_voided
        && flags.iter().any(|&v| v)
    {
        let graph_ops = (expanded_circuit
            .node_count()
            .saturating_add(expanded_circuit.edges().len()))
        .max(1) as u64;
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval),
            &mut telemetry.budget_exhausted,
        ) {
            return HierarchicalExplorationResult {
                proposals: Vec::new(),
                telemetry,
            };
        }
        Some(compute_suspended_comparator_reachability(
            expanded_circuit,
            comparators,
            flags,
        ))
    } else {
        None
    };
    let gate1_filter = match (route_susp_or_voided, reach_storage.as_ref()) {
        (Some(flags), Some((rsub, rout))) => Some((flags, rsub.as_slice(), rout.as_slice())),
        _ => None,
    };

    let ordered_candidates =
        collect_hierarchical_candidate_sets_sorted(host_pc, &protected_pnodes, config);
    let mut cand_cursor = 0usize;
    let axiom_reuse_depths: Vec<usize> = axiom_library
        .entries
        .iter()
        .map(|e| e.reuse_depth)
        .collect();
    let hier_cones = extract_hierarchical_wave_cones_budgeted(
        host_pc,
        expanded_circuit,
        &exp_map,
        &axiom_reuse_depths,
        config,
        &protected,
        &primary_only,
        &alt_only_list,
        gate1_filter,
        &ordered_candidates,
        &mut cand_cursor,
        config.max_subgraph_nodes,
        false,
        downstream_reserve_evals,
        &mut telemetry,
        &mut budget,
    );
    if hier_cones.is_empty() {
        return HierarchicalExplorationResult {
            proposals: Vec::new(),
            telemetry,
        };
    }

    let base_cones: Vec<SeededHostCone> = hier_cones.iter().map(|c| c.base.clone()).collect();
    let mut form_circuits: BTreeMap<String, Circuit> = BTreeMap::new();
    let mut seeded_by_form: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, hc) in hier_cones.iter().enumerate() {
        form_circuits
            .entry(hc.base.canonical_key.clone())
            .or_insert_with(|| hc.base.canonical_body.clone());
        seeded_by_form
            .entry(hc.base.canonical_key.clone())
            .or_default()
            .push(idx);
    }

    let mut proposals_by_key: BTreeMap<String, HierarchicalMacroProposal> = BTreeMap::new();
    let verified_pair_certs: BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    > = BTreeMap::new();

    // 1. Direct same-canonical-key (`ClassARepeat`) multi-instance Level-2 factoring.
    for (ckey, indices) in &seeded_by_form {
        if telemetry.budget_exhausted
            || (!proposals_by_key.is_empty() && budget.remaining().is_some())
            || speculative_reserve_reached(
                !proposals_by_key.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            break;
        }
        if indices.len() < 2 {
            continue;
        }
        if let Some(prop) = extract_hierarchical_equivalence_group(
            axiom_library,
            host_pc,
            &exp_map,
            expanded_circuit,
            split_code_tax,
            config,
            rates,
            &hier_cones,
            &base_cones,
            indices,
            &verified_pair_certs,
            ExplorerDerivationKind::ClassARepeat,
            vec![format!("level2_repeat:{ckey}")],
            downstream_reserve_evals,
            &mut telemetry,
            &mut budget,
        ) {
            proposals_by_key.insert(ckey.clone(), prop);
        }
    }

    // 2. Cross-form semantic signature join over hierarchical cones (`m <= 4, p <= 2`).
    // Under a finite sleep budget, once ClassARepeat already built a strictly-saving
    // Level-2 proposal, short-circuit speculative cross-form semantic joins so
    // downstream verification and commit keep the full remaining sleep budget.
    let mut verified_pair_certs = verified_pair_certs;
    let mut merged_any = false;
    let mut uf_parent: Vec<usize> = Vec::new();
    let mut form_id: BTreeMap<String, usize> = BTreeMap::new();
    let uf_find = |parent: &mut [usize], mut x: usize| -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    };
    if proposals_by_key.is_empty() || budget.remaining().is_none() {
        let mut by_arity: BTreeMap<(u16, u16, bool), Vec<String>> = BTreeMap::new();
        for (ckey, cbody) in &form_circuits {
            by_arity
                .entry((
                    cbody.num_inputs(),
                    cbody.num_outputs(),
                    cbody.wire_delay() == WireDelayMode::TicksPerHop,
                ))
                .or_default()
                .push(ckey.clone());
        }
        let mut arity_groups: Vec<(ArityOrderKey, Vec<String>)> = by_arity
            .into_iter()
            .filter(|(_, keys)| keys.len() >= 2)
            .map(|((m, p, tph), mut keys)| {
                keys.sort_by(|a, b| occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b));
                let first = &form_circuits[&keys[0]];
                (
                    (
                        usize::from(m) + usize::from(p),
                        first.node_count(),
                        first.delay_count(),
                        m,
                        p,
                        tph,
                    ),
                    keys,
                )
            })
            .collect();
        arity_groups.sort_by_key(|a| a.0);

        let mut form_keys: Vec<String> = form_circuits.keys().cloned().collect();
        form_keys.sort();
        form_id = form_keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.clone(), i))
            .collect();
        uf_parent = (0..form_keys.len()).collect();

        let mut diag_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        let mut probe_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        let mut checked_join_pairs: BTreeSet<(String, String)> = BTreeSet::new();

        'arity: for ((_, _, _, m, p, _), keys) in arity_groups {
            if telemetry.budget_exhausted
                || speculative_reserve_reached(
                    !proposals_by_key.is_empty(),
                    downstream_reserve_evals,
                    &budget,
                    0,
                    &mut telemetry,
                )
            {
                break 'arity;
            }
            let in_perms = all_permutations(usize::from(m));
            let out_perms = all_permutations(usize::from(p));
            let mut sig_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
            if m <= 1 {
                for ckey in &keys {
                    if let Some(cached) = probe_sig_cache.get(ckey) {
                        if !cached.is_empty() {
                            sig_buckets
                                .entry(cached.clone())
                                .or_default()
                                .push(ckey.clone());
                        }
                        continue;
                    }
                    if speculative_reserve_reached(
                        !proposals_by_key.is_empty(),
                        downstream_reserve_evals,
                        &budget,
                        0,
                        &mut telemetry,
                    ) {
                        break 'arity;
                    }
                    let Some(sig) = compute_semantic_probe_signature_budgeted(
                        &form_circuits[ckey],
                        config.semantic_probe_ticks,
                        &mut telemetry,
                        &mut budget,
                    ) else {
                        break 'arity;
                    };
                    probe_sig_cache.insert(ckey.clone(), sig.clone());
                    if !sig.is_empty() {
                        sig_buckets.entry(sig).or_default().push(ckey.clone());
                    }
                }
            } else {
                let mut diag_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
                for ckey in &keys {
                    if let Some(cached) = diag_sig_cache.get(ckey) {
                        if !cached.is_empty() {
                            diag_buckets
                                .entry(cached.clone())
                                .or_default()
                                .push(ckey.clone());
                        }
                        continue;
                    }
                    if telemetry.budget_exhausted
                        || speculative_reserve_reached(
                            !proposals_by_key.is_empty(),
                            downstream_reserve_evals,
                            &budget,
                            0,
                            &mut telemetry,
                        )
                    {
                        break 'arity;
                    }
                    let Some(dsig) = compute_diagonal_probe_signature_budgeted(
                        &form_circuits[ckey],
                        config.semantic_probe_ticks,
                        &mut telemetry,
                        &mut budget,
                    ) else {
                        break 'arity;
                    };
                    diag_sig_cache.insert(ckey.clone(), dsig.clone());
                    if !dsig.is_empty() {
                        diag_buckets.entry(dsig).or_default().push(ckey.clone());
                    }
                }
                for bucket in diag_buckets.values().filter(|b| b.len() >= 2) {
                    for ckey in bucket {
                        if let Some(cached) = probe_sig_cache.get(ckey) {
                            if !cached.is_empty() {
                                sig_buckets
                                    .entry(cached.clone())
                                    .or_default()
                                    .push(ckey.clone());
                            }
                            continue;
                        }
                        if telemetry.budget_exhausted
                            || speculative_reserve_reached(
                                !proposals_by_key.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            )
                        {
                            break 'arity;
                        }
                        let Some(sig) = compute_semantic_probe_signature_budgeted(
                            &form_circuits[ckey],
                            config.semantic_probe_ticks,
                            &mut telemetry,
                            &mut budget,
                        ) else {
                            break 'arity;
                        };
                        probe_sig_cache.insert(ckey.clone(), sig.clone());
                        if !sig.is_empty() {
                            sig_buckets.entry(sig).or_default().push(ckey.clone());
                        }
                    }
                }
            }

            for bkeys in sig_buckets.into_values().filter(|b| b.len() >= 2) {
                for i in 0..bkeys.len() {
                    for j in (i + 1)..bkeys.len() {
                        if telemetry.budget_exhausted
                            || telemetry.semantic_joins_attempted >= config.max_semantic_joins
                        {
                            break 'arity;
                        }
                        let (lhs_key, rhs_key) = (&bkeys[i], &bkeys[j]);
                        let pair_norm = if lhs_key <= rhs_key {
                            (lhs_key.clone(), rhs_key.clone())
                        } else {
                            (rhs_key.clone(), lhs_key.clone())
                        };
                        if !checked_join_pairs.insert(pair_norm) {
                            continue;
                        }
                        let ra = uf_find(&mut uf_parent, form_id[lhs_key]);
                        let rb = uf_find(&mut uf_parent, form_id[rhs_key]);
                        if ra == rb {
                            continue;
                        }
                        let lhs_body = &form_circuits[lhs_key];
                        let rhs_body = &form_circuits[rhs_key];
                        if is_trivial_h7(lhs_body, rhs_body)
                            || is_one_step_supplied_rewrite(lhs_body, rhs_body)
                        {
                            continue;
                        }
                        let Ok(lhs_reset) = extract_reset_registers(lhs_body) else {
                            continue;
                        };
                        let Ok(rhs_reset) = extract_reset_registers(rhs_body) else {
                            continue;
                        };
                        let pair_nodes = (lhs_body.node_count().max(1) as u64)
                            .saturating_add(rhs_body.node_count().max(1) as u64)
                            .saturating_mul(rates.proof_checker_transition_node_eval);

                        'perm: for ip in &in_perms {
                            for op in &out_perms {
                                if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                                    break 'arity;
                                }
                                let Some(rem_steps) = (match budget.remaining() {
                                    Some(rem) => {
                                        let avail = if !proposals_by_key.is_empty() {
                                            rem.saturating_sub(downstream_reserve_evals)
                                        } else {
                                            rem
                                        };
                                        let steps = usize::try_from(avail / pair_nodes.max(1))
                                            .unwrap_or(usize::MAX);
                                        if steps == 0 {
                                            telemetry.budget_exhausted = true;
                                            None
                                        } else {
                                            Some(config.proof_budget.clamp_step_allowance(steps))
                                        }
                                    }
                                    None => Some(config.proof_budget),
                                }) else {
                                    break 'arity;
                                };
                                telemetry.semantic_joins_attempted += 1;
                                let iface = PortBijectionSpec {
                                    in_perm_rhs_to_lhs: ip.clone(),
                                    out_perm_rhs_to_lhs: op.clone(),
                                };
                                let Ok(cert) = certify_and_seal_equivalence(
                                    host_pc.width,
                                    host_pc.wire_delay,
                                    lhs_body.clone(),
                                    rhs_body.clone(),
                                    iface.clone(),
                                    ExplicitStateRelation {
                                        lhs_reset_regs: lhs_reset.clone(),
                                        rhs_reset_regs: rhs_reset.clone(),
                                        live_pairs: vec![],
                                    },
                                    false,
                                    rem_steps,
                                ) else {
                                    continue;
                                };
                                telemetry.checker_steps += cert.checker_steps;
                                let step_eval_cost =
                                    (cert.checker_steps as u64).saturating_mul(pair_nodes);
                                telemetry.proof_checker_node_steps = telemetry
                                    .proof_checker_node_steps
                                    .saturating_add(step_eval_cost);
                                budget.charge_actual(
                                    &mut telemetry.charged_proof_checker_evals,
                                    step_eval_cost,
                                );
                                match cert.outcome {
                                    ProofOutcome::ProvenCombinational { .. }
                                    | ProofOutcome::ProvenSequential { .. }
                                    | ProofOutcome::ProvenIsomorphic { .. } => {
                                        telemetry.semantic_joins_verified += 1;
                                        let ra = uf_find(&mut uf_parent, form_id[lhs_key]);
                                        let rb = uf_find(&mut uf_parent, form_id[rhs_key]);
                                        if ra != rb {
                                            uf_parent[rb] = ra;
                                            merged_any = true;
                                        }
                                        verified_pair_certs.insert(
                                            (lhs_key.clone(), rhs_key.clone()),
                                            (cert, iface),
                                        );
                                        break 'perm;
                                    }
                                    ProofOutcome::Unknown { .. } => {
                                        telemetry.proof_unknown_count += 1;
                                    }
                                    ProofOutcome::Refuted { .. }
                                    | ProofOutcome::Incompatible { .. } => {
                                        telemetry.proof_refuted_count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if merged_any && !telemetry.budget_exhausted {
        let mut merged_groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut merged_keys: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (idx, hc) in hier_cones.iter().enumerate() {
            let root = uf_find(&mut uf_parent, form_id[&hc.base.canonical_key]);
            merged_groups.entry(root).or_default().push(idx);
            let kl = merged_keys.entry(root).or_default();
            if !kl.contains(&hc.base.canonical_key) {
                kl.push(hc.base.canonical_key.clone());
            }
        }
        for (root, indices) in merged_groups {
            if telemetry.budget_exhausted {
                break;
            }
            if merged_keys[&root].len() < 2 || indices.len() < 2 {
                continue;
            }
            if let Some(prop) = extract_hierarchical_equivalence_group(
                axiom_library,
                host_pc,
                &exp_map,
                expanded_circuit,
                split_code_tax,
                config,
                rates,
                &hier_cones,
                &base_cones,
                &indices,
                &verified_pair_certs,
                ExplorerDerivationKind::SemanticSignatureJoin,
                merged_keys[&root]
                    .iter()
                    .map(|k| format!("level2_join:{k}"))
                    .collect(),
                downstream_reserve_evals,
                &mut telemetry,
                &mut budget,
            ) {
                let gkey = format!("merged:{root}");
                proposals_by_key.insert(gkey, prop);
            }
        }
    }

    let mut proposals: Vec<HierarchicalMacroProposal> = proposals_by_key.into_values().collect();
    proposals.sort_by(|a, b| {
        b.base
            .structural_cost
            .net_savings_bits
            .total_cmp(&a.base.structural_cost.net_savings_bits)
            .then_with(|| b.reuse_depth.cmp(&a.reuse_depth))
            .then_with(|| a.base.macro_name.cmp(&b.base.macro_name))
    });
    HierarchicalExplorationResult {
        proposals,
        telemetry,
    }
}

#[cfg(test)]
#[path = "explorer_tests.rs"]
mod level2_tests;
