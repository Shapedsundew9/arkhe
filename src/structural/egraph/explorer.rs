use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::mdl::{AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{MacroNode, PaletteCircuit};
use crate::structural::ComparatorSite;
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofOutcome,
    certify_and_seal_equivalence, extract_reset_registers,
};
use crate::substrate::{Circuit, NodeId, ScalarState, Width, WireDelayMode};

use super::cones::{
    ArityOrderKey, build_palette_expansion_map, classify_causal_roles,
    collect_candidate_sets_sorted, collect_hierarchical_candidate_sets_sorted,
    compute_suspended_comparator_reachability, extract_hierarchical_wave_cones_budgeted,
    extract_wave_cones_budgeted,
};
use super::extraction::{
    collect_candidate_extraction_roots, compose_wave_cones_budgeted,
    extract_hierarchical_equivalence_group, extract_updated_eclasses, occam_circuit_cmp,
    remap_derivation_and_proposal_roots, speculative_reserve_reached,
};
use super::graph::{DeterministicEGraph, EClassId};
use super::rubric::{all_permutations, is_one_step_supplied_rewrite, is_trivial_h7};
use super::{
    ConsolidationWorkRates, EGraphExplorationResult, EGraphMacroProposal, ExplorerBudget,
    ExplorerConfig, ExplorerDerivationKind, ExplorerTelemetry, SeededHostCone,
};

/// Deterministic semantic-signature vector invariant to `(m!, p!)` port permutations for `m <= 4, p <= 2`,
/// used strictly for O(1) candidate bucketing (never trusted as proof).
fn compute_semantic_probe_signature_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    compute_probe_signature_mode_budgeted(circuit, probe_ticks, false, telemetry, budget)
}

fn compute_diagonal_probe_signature_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    compute_probe_signature_mode_budgeted(circuit, probe_ticks, true, telemetry, budget)
}

fn canonicalize_output_trace_over_perms(
    raw_trace: &[u64],
    total_ticks: usize,
    p: usize,
    out_perms: &[Vec<usize>],
) -> Vec<u64> {
    if p <= 1 || out_perms.len() <= 1 {
        return raw_trace.to_vec();
    }
    let mut best: Option<Vec<u64>> = None;
    let mut candidate = vec![0u64; raw_trace.len()];
    for op in out_perms {
        for t in 0..total_ticks {
            let base = t * p;
            for (i, &src_out) in op.iter().enumerate() {
                candidate[base + i] = raw_trace[base + src_out];
            }
        }
        if best.as_ref().is_none_or(|b| candidate < *b) {
            best = Some(candidate.clone());
        }
    }
    best.unwrap_or_default()
}

fn compute_probe_signature_mode_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    diagonal_only: bool,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    let Ok(compiled) = circuit.compile() else {
        return Some(Vec::new());
    };
    let m = usize::from(circuit.num_inputs());
    let p = usize::from(circuit.num_outputs());
    let body_nodes = (circuit.node_count().max(1)) as u64;
    if m > 4 || p > 2 {
        return compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            None,
            diagonal_only,
            telemetry,
            budget,
        );
    }
    let out_perms = all_permutations(p);
    let total_ticks = probe_ticks.saturating_mul(2);
    if diagonal_only || m <= 1 {
        let trace = compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            None,
            diagonal_only,
            telemetry,
            budget,
        )?;
        if trace.is_empty() {
            return Some(Vec::new());
        }
        return Some(canonicalize_output_trace_over_perms(
            &trace,
            total_ticks,
            p,
            &out_perms,
        ));
    }
    let in_perms = all_permutations(m);
    let mut best: Option<Vec<u64>> = None;
    for ip in &in_perms {
        let trace = compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            Some(ip),
            false,
            telemetry,
            budget,
        )?;
        if trace.is_empty() {
            return Some(Vec::new());
        }
        let sig = canonicalize_output_trace_over_perms(&trace, total_ticks, p, &out_perms);
        if best.as_ref().is_none_or(|b| sig < *b) {
            best = Some(sig);
        }
    }
    Some(best.unwrap_or_default())
}

#[allow(clippy::too_many_arguments)]
fn compute_raw_probe_trace_budgeted(
    compiled: &crate::substrate::CompiledCircuit,
    width: Width,
    body_nodes: u64,
    m: usize,
    p: usize,
    probe_ticks: usize,
    in_perm: Option<&[usize]>,
    diagonal_inputs: bool,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    let mut state = ScalarState::new(compiled);
    let mut out = vec![0u64; p];
    let mut sig = Vec::with_capacity(probe_ticks * 2 * p);
    let step_eval_cost = body_nodes.saturating_mul(budget.rates.semantic_probe_node_eval);

    for stream in 0..2u64 {
        state.reset(compiled);
        let mut lcg = 0x9e37_79b9_7f4a_7c15u64 ^ (stream.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let mut raw_inputs = vec![0u64; m];
        let mut mapped_inputs = vec![0u64; m];
        for _ in 0..probe_ticks {
            if !budget.try_charge(
                &mut telemetry.charged_semantic_probe_evals,
                step_eval_cost,
                &mut telemetry.budget_exhausted,
            ) {
                return None;
            }
            telemetry.semantic_probe_ticks_total =
                telemetry.semantic_probe_ticks_total.saturating_add(1);
            telemetry.semantic_probe_node_steps = telemetry
                .semantic_probe_node_steps
                .saturating_add(body_nodes);

            if diagonal_inputs {
                lcg = lcg
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let sym = width.normalize(lcg >> 32);
                mapped_inputs.fill(sym);
            } else {
                for inp in &mut raw_inputs {
                    lcg = lcg
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    *inp = width.normalize(lcg >> 32);
                }
                if let Some(ip) = in_perm {
                    for (i, &target) in ip.iter().enumerate() {
                        mapped_inputs[target] = raw_inputs[i];
                    }
                } else {
                    mapped_inputs.copy_from_slice(&raw_inputs);
                }
            }
            if state.step(compiled, &mapped_inputs, &mut out).is_err() {
                return Some(Vec::new());
            }
            sig.extend_from_slice(&out);
        }
    }
    Some(sig)
}

/// Executes deterministic equality saturation + compatible cone composition + bounded semantic
/// signature join discovery + charged whole-graph extraction on `host_circuit`.
#[must_use]
pub fn explore_h7_macro_proposals(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
) -> EGraphExplorationResult {
    explore_h7_macro_proposals_budgeted(
        host_circuit,
        comparators,
        split_code_tax,
        config,
        None,
        ConsolidationWorkRates::default(),
    )
}

/// Budgeted twin of [`explore_h7_macro_proposals`] charging every consolidation operation against
/// `max_node_evals` using `rates` and halting cleanly on exhaustion (`telemetry.budget_exhausted`).
#[must_use]
pub fn explore_h7_macro_proposals_budgeted(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
    max_node_evals: Option<u64>,
    rates: ConsolidationWorkRates,
) -> EGraphExplorationResult {
    explore_h7_macro_proposals_budgeted_with_gate1(
        host_circuit,
        comparators,
        split_code_tax,
        config,
        max_node_evals,
        rates,
        None,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn explore_h7_macro_proposals_budgeted_with_gate1(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
    max_node_evals: Option<u64>,
    rates: ConsolidationWorkRates,
    route_susp_or_voided: Option<&[bool]>,
    downstream_reserve_evals: u64,
) -> EGraphExplorationResult {
    let mut telemetry = ExplorerTelemetry::default();
    let mut budget = ExplorerBudget::new(max_node_evals, rates);
    let (protected, primary_only, alt_only_list) = classify_causal_roles(host_circuit, comparators);

    let reach_storage = if let Some(flags) = route_susp_or_voided
        && flags.iter().any(|&v| v)
    {
        let graph_ops = (host_circuit
            .node_count()
            .saturating_add(host_circuit.edges().len()))
        .max(1) as u64;
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval),
            &mut telemetry.budget_exhausted,
        ) {
            return EGraphExplorationResult {
                proposals: Vec::new(),
                telemetry,
            };
        }
        Some(compute_suspended_comparator_reachability(
            host_circuit,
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

    let ordered_candidates = collect_candidate_sets_sorted(host_circuit, &protected, config);
    let mut cand_cursor = 0usize;

    let mut seeded: Vec<SeededHostCone> = Vec::new();
    let mut existing_sets: BTreeSet<Vec<NodeId>> = BTreeSet::new();
    let mut egraph = DeterministicEGraph::new(config.max_egraph_nodes, config.max_egraph_classes);
    let mut form_eclass: BTreeMap<String, EClassId> = BTreeMap::new();
    let mut form_circuits: BTreeMap<String, Circuit> = BTreeMap::new();
    let mut seeded_by_form: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut diag_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut probe_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut checked_join_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut verified_pair_certs: BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    > = BTreeMap::new();
    let mut class_derivations: BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)> =
        BTreeMap::new();
    let mut proposals_by_class: BTreeMap<EClassId, EGraphMacroProposal> = BTreeMap::new();
    let mut extracted_class_sigs: BTreeMap<EClassId, (usize, usize)> = BTreeMap::new();

    let half_cap = (config.max_subgraph_nodes / 2).max(1);
    let wave_caps: Vec<usize> = vec![config.max_subgraph_nodes];

    'waves: for &wave_max_nodes in &wave_caps {
        if telemetry.budget_exhausted
            || speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            break 'waves;
        }

        let wave_cones = extract_wave_cones_budgeted(
            host_circuit,
            config,
            &protected,
            &primary_only,
            &alt_only_list,
            gate1_filter,
            &ordered_candidates,
            &mut cand_cursor,
            wave_max_nodes,
            !proposals_by_class.is_empty(),
            downstream_reserve_evals,
            &mut telemetry,
            &mut budget,
        );

        for cone in wave_cones {
            if !existing_sets.insert(cone.host_nodes.clone()) {
                continue;
            }
            if speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                rates.egraph_insert_eval,
                &mut telemetry,
            ) {
                break;
            }
            if !form_eclass.contains_key(&cone.canonical_key) {
                if telemetry.budget_exhausted {
                    break;
                }
                if let Some(cid) = egraph.insert_circuit(
                    &cone.canonical_body,
                    &cone.canonical_key,
                    &mut telemetry,
                    &mut budget,
                ) {
                    form_eclass.insert(cone.canonical_key.clone(), cid);
                    form_circuits.insert(cone.canonical_key.clone(), cone.canonical_body.clone());
                } else {
                    break;
                }
            }
            let idx = seeded.len();
            seeded_by_form
                .entry(cone.canonical_key.clone())
                .or_default()
                .push(idx);
            seeded.push(cone);
        }

        if seeded.is_empty() {
            continue;
        }

        // Compose adjacent disjoint seeded cones up to `wave_max_nodes` in Occam size order.
        if !telemetry.budget_exhausted {
            compose_wave_cones_budgeted(
                host_circuit,
                config,
                wave_max_nodes,
                rates,
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &mut seeded,
                &mut existing_sets,
                &mut egraph,
                &mut form_eclass,
                &mut form_circuits,
                &mut seeded_by_form,
                &mut telemetry,
                &mut budget,
            );
        }

        if !telemetry.budget_exhausted
            && !speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            egraph.run_elementary_rewrites(
                host_circuit.width(),
                config.max_rewrite_steps,
                &mut telemetry,
                &mut budget,
            );
        }
        if !telemetry.budget_exhausted {
            egraph.rebuild(&mut telemetry, &mut budget);
        }
        remap_derivation_and_proposal_roots(
            &egraph,
            &mut class_derivations,
            &mut proposals_by_class,
        );

        // Immediately extract any multi-step algebraic rewrite discoveries already unified.
        let mut keys_by_class: BTreeMap<EClassId, Vec<String>> = BTreeMap::new();
        for (ckey, &raw_cid) in &form_eclass {
            let root_cid = egraph.find(raw_cid);
            keys_by_class
                .entry(root_cid)
                .or_default()
                .push(ckey.clone());
        }
        let mut rewrite_roots: Vec<EClassId> = Vec::new();
        for (root_cid, form_keys) in &keys_by_class {
            if form_keys.len() >= 2 {
                let tags = egraph
                    .classes
                    .get(root_cid)
                    .map(|d| d.derivation_tags.clone())
                    .unwrap_or_default();
                if !tags.iter().any(|t| t.starts_with('R')) {
                    continue;
                }
                let lhs = &form_circuits[&form_keys[0]];
                let rhs = &form_circuits[&form_keys[1]];
                if is_trivial_h7(lhs, rhs) {
                    telemetry.excluded_trivial_identities += 1;
                } else if is_one_step_supplied_rewrite(lhs, rhs) {
                    telemetry.excluded_one_step_rewrites += 1;
                } else {
                    class_derivations
                        .insert(*root_cid, (ExplorerDerivationKind::MultiStepRewrite, tags));
                    rewrite_roots.push(*root_cid);
                }
            }
        }
        let initial_extract_roots = collect_candidate_extraction_roots(
            config,
            &rewrite_roots,
            &form_eclass,
            &seeded,
            &egraph,
            &class_derivations,
            false,
        );
        if !initial_extract_roots.is_empty() && !telemetry.budget_exhausted {
            extract_updated_eclasses(
                host_circuit,
                split_code_tax,
                config,
                rates,
                &initial_extract_roots,
                &egraph,
                &seeded,
                &form_eclass,
                &form_circuits,
                &verified_pair_certs,
                &class_derivations,
                &mut extracted_class_sigs,
                &mut proposals_by_class,
                downstream_reserve_evals,
                &mut telemetry,
                &mut budget,
            );
        }

        // Group canonical forms by typed interface `(m, p, tph)` and process in Occam `(m + p, min_nodes)` order.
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
                let order_key = (
                    usize::from(m) + usize::from(p),
                    first.node_count(),
                    first.delay_count(),
                    m,
                    p,
                    tph,
                );
                (order_key, keys)
            })
            .collect();
        arity_groups.sort_by_key(|a| a.0);

        'arity: for ((_, _, _, m, p, _), keys) in arity_groups {
            if telemetry.budget_exhausted
                || speculative_reserve_reached(
                    !proposals_by_class.is_empty(),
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
            let mut diag_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
            let mut sig_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
            let split_idx = keys.partition_point(|k| form_circuits[k].node_count() <= half_cap);
            let tier_slices: [&[String]; 2] = if split_idx > 0 && split_idx < keys.len() {
                [&keys[..split_idx], &keys[split_idx..]]
            } else {
                [&keys[..], &[][..]]
            };

            for tier_keys in tier_slices {
                if tier_keys.is_empty()
                    || telemetry.budget_exhausted
                    || speculative_reserve_reached(
                        !proposals_by_class.is_empty(),
                        downstream_reserve_evals,
                        &budget,
                        0,
                        &mut telemetry,
                    )
                {
                    break;
                }

                if m <= 1 {
                    for ckey in tier_keys {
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
                            !proposals_by_class.is_empty(),
                            downstream_reserve_evals,
                            &budget,
                            0,
                            &mut telemetry,
                        ) {
                            break;
                        }
                        let cbody = &form_circuits[ckey];
                        let Some(sig) = compute_semantic_probe_signature_budgeted(
                            cbody,
                            config.semantic_probe_ticks,
                            &mut telemetry,
                            &mut budget,
                        ) else {
                            break;
                        };
                        probe_sig_cache.insert(ckey.clone(), sig.clone());
                        if !sig.is_empty() {
                            sig_buckets.entry(sig).or_default().push(ckey.clone());
                        }
                    }
                } else {
                    for ckey in tier_keys {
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
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            )
                        {
                            break;
                        }
                        let cbody = &form_circuits[ckey];
                        let Some(dsig) = compute_diagonal_probe_signature_budgeted(
                            cbody,
                            config.semantic_probe_ticks,
                            &mut telemetry,
                            &mut budget,
                        ) else {
                            break;
                        };
                        diag_sig_cache.insert(ckey.clone(), dsig.clone());
                        if !dsig.is_empty() {
                            diag_buckets.entry(dsig).or_default().push(ckey.clone());
                        }
                    }
                    let mut diag_groups: Vec<Vec<String>> = diag_buckets
                        .values()
                        .filter(|bk| bk.len() >= 2)
                        .cloned()
                        .map(|mut bk| {
                            bk.sort_by(|a, b| {
                                occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b)
                            });
                            bk
                        })
                        .collect();
                    diag_groups.sort_by(|a, b| {
                        occam_circuit_cmp(
                            &form_circuits[&a[0]],
                            &a[0],
                            &form_circuits[&b[0]],
                            &b[0],
                        )
                    });
                    'diag: for bucket_keys in diag_groups {
                        for ckey in bucket_keys {
                            if let Some(cached) = probe_sig_cache.get(&ckey) {
                                if !cached.is_empty() {
                                    let entry = sig_buckets.entry(cached.clone()).or_default();
                                    if !entry.contains(&ckey) {
                                        entry.push(ckey);
                                    }
                                }
                                continue;
                            }
                            if telemetry.budget_exhausted
                                || speculative_reserve_reached(
                                    !proposals_by_class.is_empty(),
                                    downstream_reserve_evals,
                                    &budget,
                                    0,
                                    &mut telemetry,
                                )
                            {
                                break 'diag;
                            }
                            let cbody = &form_circuits[&ckey];
                            let Some(sig) = compute_semantic_probe_signature_budgeted(
                                cbody,
                                config.semantic_probe_ticks,
                                &mut telemetry,
                                &mut budget,
                            ) else {
                                break 'diag;
                            };
                            probe_sig_cache.insert(ckey.clone(), sig.clone());
                            if !sig.is_empty() {
                                sig_buckets.entry(sig).or_default().push(ckey);
                            }
                        }
                    }
                }

                let mut sorted_sig_buckets: Vec<Vec<String>> = sig_buckets
                    .values()
                    .filter(|bkeys| bkeys.len() >= 2)
                    .cloned()
                    .map(|mut bkeys| {
                        bkeys.sort_by(|a, b| {
                            occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b)
                        });
                        bkeys
                    })
                    .collect();
                sorted_sig_buckets.sort_by(|a, b| {
                    occam_circuit_cmp(&form_circuits[&a[0]], &a[0], &form_circuits[&b[0]], &b[0])
                });

                for bkeys in sorted_sig_buckets {
                    if telemetry.budget_exhausted
                        || speculative_reserve_reached(
                            !proposals_by_class.is_empty(),
                            downstream_reserve_evals,
                            &budget,
                            0,
                            &mut telemetry,
                        )
                    {
                        break 'arity;
                    }
                    let mut pair_order: Vec<(bool, usize, usize, usize, usize)> = Vec::new();
                    for i in 0..bkeys.len() {
                        for j in (i + 1)..bkeys.len() {
                            let pair_norm = if bkeys[i] <= bkeys[j] {
                                (bkeys[i].clone(), bkeys[j].clone())
                            } else {
                                (bkeys[j].clone(), bkeys[i].clone())
                            };
                            if checked_join_pairs.contains(&pair_norm) {
                                continue;
                            }
                            let lhs_cones = seeded_by_form
                                .get(&bkeys[i])
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let rhs_cones = seeded_by_form
                                .get(&bkeys[j])
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let has_disjoint = lhs_cones.iter().any(|&ia| {
                                rhs_cones.iter().any(|&ib| {
                                    let ha = &seeded[ia].host_nodes;
                                    let hb = &seeded[ib].host_nodes;
                                    ha.iter().all(|n| !hb.contains(n))
                                })
                            });
                            let na = form_circuits[&bkeys[i]].node_count();
                            let nb = form_circuits[&bkeys[j]].node_count();
                            pair_order.push((has_disjoint, na.max(nb), na + nb, i, j));
                        }
                    }
                    pair_order.sort_by(|a, b| {
                        b.0.cmp(&a.0)
                            .then(a.1.cmp(&b.1))
                            .then(a.2.cmp(&b.2))
                            .then(a.3.cmp(&b.3))
                            .then(a.4.cmp(&b.4))
                    });

                    let mut newly_merged_roots = Vec::new();
                    'outer: for (has_disjoint, _, _, i, j) in pair_order {
                        if telemetry.budget_exhausted
                            || speculative_reserve_reached(
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            )
                        {
                            break 'outer;
                        }
                        if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                            telemetry.truncated = true;
                            break 'outer;
                        }
                        let lhs_key = &bkeys[i];
                        let rhs_key = &bkeys[j];
                        if lhs_key == rhs_key {
                            telemetry.excluded_class_a_repeats += 1;
                            continue;
                        }
                        let pair_norm = if lhs_key <= rhs_key {
                            (lhs_key.clone(), rhs_key.clone())
                        } else {
                            (rhs_key.clone(), lhs_key.clone())
                        };
                        if !checked_join_pairs.insert(pair_norm) {
                            continue;
                        }
                        let Some(&lhs_cid) = form_eclass.get(lhs_key) else {
                            continue;
                        };
                        let Some(&rhs_cid) = form_eclass.get(rhs_key) else {
                            continue;
                        };
                        if egraph.find(lhs_cid) == egraph.find(rhs_cid) {
                            continue;
                        }
                        let lhs_body = &form_circuits[lhs_key];
                        let rhs_body = &form_circuits[rhs_key];

                        if is_trivial_h7(lhs_body, rhs_body) {
                            telemetry.excluded_trivial_identities += 1;
                            continue;
                        }
                        if is_one_step_supplied_rewrite(lhs_body, rhs_body) {
                            telemetry.excluded_one_step_rewrites += 1;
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

                        'pair_perm: for ip in &in_perms {
                            for op in &out_perms {
                                if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                                    telemetry.truncated = true;
                                    break 'outer;
                                }
                                let clamped_proof_budget = match budget.remaining() {
                                    Some(rem) => {
                                        let min_needed =
                                            pair_nodes.saturating_add(rates.egraph_union_eval);
                                        if !proposals_by_class.is_empty()
                                            && downstream_reserve_evals > 0
                                        {
                                            let avail =
                                                rem.saturating_sub(downstream_reserve_evals);
                                            if avail < min_needed {
                                                telemetry.stopped_for_downstream_reserve = true;
                                                telemetry.truncated = true;
                                                break 'outer;
                                            }
                                            let max_steps = usize::try_from(
                                                avail.saturating_sub(rates.egraph_union_eval)
                                                    / pair_nodes.max(1),
                                            )
                                            .unwrap_or(usize::MAX);
                                            config.proof_budget.clamp_step_allowance(max_steps)
                                        } else {
                                            if rem < min_needed {
                                                telemetry.budget_exhausted = true;
                                                break 'outer;
                                            }
                                            let max_steps = usize::try_from(
                                                rem.saturating_sub(rates.egraph_union_eval)
                                                    / pair_nodes.max(1),
                                            )
                                            .unwrap_or(usize::MAX);
                                            config.proof_budget.clamp_step_allowance(max_steps)
                                        }
                                    }
                                    None => config.proof_budget,
                                };
                                telemetry.semantic_joins_attempted += 1;
                                let iface = PortBijectionSpec {
                                    in_perm_rhs_to_lhs: ip.clone(),
                                    out_perm_rhs_to_lhs: op.clone(),
                                };
                                let Ok(cert) = certify_and_seal_equivalence(
                                    host_circuit.width(),
                                    host_circuit.wire_delay(),
                                    lhs_body.clone(),
                                    rhs_body.clone(),
                                    iface.clone(),
                                    ExplicitStateRelation {
                                        lhs_reset_regs: lhs_reset.clone(),
                                        rhs_reset_regs: rhs_reset.clone(),
                                        live_pairs: vec![],
                                    },
                                    false,
                                    clamped_proof_budget,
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
                                        let Some(merged) = egraph.union(
                                            lhs_cid,
                                            rhs_cid,
                                            &format!("semantic_join:{lhs_key}=={rhs_key}"),
                                            &mut telemetry,
                                            &mut budget,
                                        ) else {
                                            break 'outer;
                                        };
                                        verified_pair_certs.insert(
                                            (lhs_key.clone(), rhs_key.clone()),
                                            (cert, iface),
                                        );
                                        class_derivations.insert(
                                            merged,
                                            (
                                                ExplorerDerivationKind::SemanticSignatureJoin,
                                                vec![
                                                    format!("semantic_join:{lhs_key}"),
                                                    format!("held_alt:{rhs_key}"),
                                                ],
                                            ),
                                        );
                                        newly_merged_roots.push(merged);
                                        break 'pair_perm;
                                    }
                                    ProofOutcome::Unknown { .. } => {
                                        telemetry.proof_unknown_count += 1;
                                        if budget.remaining().is_some_and(|r| r < pair_nodes) {
                                            telemetry.budget_exhausted = true;
                                            break 'outer;
                                        }
                                    }
                                    ProofOutcome::Refuted { .. }
                                    | ProofOutcome::Incompatible { .. } => {
                                        telemetry.proof_refuted_count += 1;
                                    }
                                }
                            }
                        }
                        if has_disjoint
                            && !newly_merged_roots.is_empty()
                            && !telemetry.budget_exhausted
                        {
                            egraph.rebuild(&mut telemetry, &mut budget);
                            remap_derivation_and_proposal_roots(
                                &egraph,
                                &mut class_derivations,
                                &mut proposals_by_class,
                            );
                            let extract_roots: Vec<EClassId> = newly_merged_roots
                                .drain(..)
                                .map(|c| egraph.find(c))
                                .collect();
                            extract_updated_eclasses(
                                host_circuit,
                                split_code_tax,
                                config,
                                rates,
                                &extract_roots,
                                &egraph,
                                &seeded,
                                &form_eclass,
                                &form_circuits,
                                &verified_pair_certs,
                                &class_derivations,
                                &mut extracted_class_sigs,
                                &mut proposals_by_class,
                                downstream_reserve_evals,
                                &mut telemetry,
                                &mut budget,
                            );
                            if speculative_reserve_reached(
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            ) {
                                break 'outer;
                            }
                        }
                    }
                    if !newly_merged_roots.is_empty() && !telemetry.budget_exhausted {
                        egraph.rebuild(&mut telemetry, &mut budget);
                        remap_derivation_and_proposal_roots(
                            &egraph,
                            &mut class_derivations,
                            &mut proposals_by_class,
                        );
                        let extract_roots: Vec<EClassId> = newly_merged_roots
                            .into_iter()
                            .map(|c| egraph.find(c))
                            .collect();
                        extract_updated_eclasses(
                            host_circuit,
                            split_code_tax,
                            config,
                            rates,
                            &extract_roots,
                            &egraph,
                            &seeded,
                            &form_eclass,
                            &form_circuits,
                            &verified_pair_certs,
                            &class_derivations,
                            &mut extracted_class_sigs,
                            &mut proposals_by_class,
                            downstream_reserve_evals,
                            &mut telemetry,
                            &mut budget,
                        );
                    }
                }
            }
        }

        // Sweep any derived classes whose forms or disjoint occurrences grew in this wave.
        if !telemetry.budget_exhausted
            && !speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            remap_derivation_and_proposal_roots(
                &egraph,
                &mut class_derivations,
                &mut proposals_by_class,
            );
            let all_derived = collect_candidate_extraction_roots(
                config,
                &[],
                &form_eclass,
                &seeded,
                &egraph,
                &class_derivations,
                true,
            );
            extract_updated_eclasses(
                host_circuit,
                split_code_tax,
                config,
                rates,
                &all_derived,
                &egraph,
                &seeded,
                &form_eclass,
                &form_circuits,
                &verified_pair_certs,
                &class_derivations,
                &mut extracted_class_sigs,
                &mut proposals_by_class,
                downstream_reserve_evals,
                &mut telemetry,
                &mut budget,
            );
        }
    }

    telemetry.egraph_nodes = egraph.total_enodes;
    telemetry.egraph_classes = egraph.classes.len();

    remap_derivation_and_proposal_roots(&egraph, &mut class_derivations, &mut proposals_by_class);
    let mut proposals: Vec<EGraphMacroProposal> = proposals_by_class.into_values().collect();
    proposals.sort_by(|a, b| {
        b.structural_cost
            .net_savings_bits
            .total_cmp(&a.structural_cost.net_savings_bits)
            .then_with(|| a.macro_name.cmp(&b.macro_name))
    });

    EGraphExplorationResult {
        proposals,
        telemetry,
    }
}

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
mod level2_tests {
    use super::*;
    use crate::metrics::MacroDef;
    use crate::metrics::expand_macros_to_primitives;
    use crate::structural::proof_checker::{
        ProofBudget, verify_axiom_library, verify_palette_circuit_disjoint_call_registers,
    };
    use crate::substrate::{Edge, Primitive, SignalSink, SignalSource};

    fn tap_sum_macro(width: Width, with_eqz: bool) -> MacroDef {
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d1 = body.add_node(Primitive::Delay { init: 0 });
        let s = body.add_node(Primitive::Split);
        let d2 = body.add_node(Primitive::Delay { init: 0 });
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: s, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        if with_eqz {
            let eqz = body.add_node(Primitive::Eqz);
            body.connect(
                SignalSource::NodeOut { node: d2, port: 0 },
                SignalSink::NodeIn { node: eqz, port: 0 },
            );
            body.connect(
                SignalSource::NodeOut { node: eqz, port: 0 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
        } else {
            body.connect(
                SignalSource::NodeOut { node: d2, port: 0 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
        }
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: if with_eqz {
                "m_eqz_delay".to_owned()
            } else {
                "m_delay_sum".to_owned()
            },
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    #[test]
    fn level2_hierarchical_explorer_factors_composite_calls_and_respects_toggle() {
        let width = Width::BITS_2;
        let m1 = tap_sum_macro(width, false);
        let m2 = tap_sum_macro(width, true);
        let mut lib = AxiomLibrary::new(true);
        let id1 = lib
            .push_verified_level1(m1, Some("source_a".to_owned()), 0)
            .unwrap();
        let id2 = lib
            .push_verified_level1(m2, Some("source_b".to_owned()), 0)
            .unwrap();

        // Build 3 disjoint grounded instances of Add(M1(in_a), M2(in_b)), with instance 1 port-swapped.
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for inst in 0..3u16 {
            let base = NodeId((nodes.len()) as u32);
            nodes.push(MacroNode::Call { macro_id: id1 }); // base + 0
            nodes.push(MacroNode::Call { macro_id: id2 }); // base + 1
            nodes.push(MacroNode::Primitive(Primitive::Add)); // base + 2
            let in_a = inst * 2;
            let in_b = inst * 2 + 1;
            edges.push(Edge {
                src: SignalSource::BoundaryIn(in_a),
                dst: SignalSink::NodeIn {
                    node: base,
                    port: 0,
                },
                hops: 0,
            });
            edges.push(Edge {
                src: SignalSource::BoundaryIn(in_b),
                dst: SignalSink::NodeIn {
                    node: NodeId(base.0 + 1),
                    port: 0,
                },
                hops: 0,
            });
            let (p0, p1) = if inst == 1 { (1, 0) } else { (0, 1) };
            edges.push(Edge {
                src: SignalSource::NodeOut {
                    node: base,
                    port: 0,
                },
                dst: SignalSink::NodeIn {
                    node: NodeId(base.0 + 2),
                    port: p0,
                },
                hops: 0,
            });
            edges.push(Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(base.0 + 1),
                    port: 0,
                },
                dst: SignalSink::NodeIn {
                    node: NodeId(base.0 + 2),
                    port: p1,
                },
                hops: 0,
            });
            edges.push(Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(base.0 + 2),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(inst),
                hops: 0,
            });
        }
        let host_pc = PaletteCircuit {
            width,
            num_inputs: 6,
            num_outputs: 3,
            wire_delay: WireDelayMode::Combinational,
            palette: lib.level0_palette_defs(),
            nodes,
            edges,
        };
        let expanded = expand_macros_to_primitives(&host_pc).unwrap();

        let off = explore_level2_hierarchical_proposals_budgeted(
            &lib,
            &host_pc,
            &expanded,
            &[],
            true,
            &ExplorerConfig::default(),
            None,
            ConsolidationWorkRates::canonical_v1(),
            None,
            0,
        );
        assert!(off.proposals.is_empty());

        let cfg = ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        };
        let res = explore_level2_hierarchical_proposals_budgeted(
            &lib,
            &host_pc,
            &expanded,
            &[],
            true,
            &cfg,
            None,
            ConsolidationWorkRates::canonical_v1(),
            None,
            0,
        );
        assert!(
            !res.proposals.is_empty(),
            "expected Level-2 hierarchical proposal, telemetry={:?}",
            res.telemetry
        );
        let prop = &res.proposals[0];
        assert!(prop.reuse_depth >= 2);
        assert!(prop.base.structural_cost.net_savings_bits > 0.0);
        assert_eq!(prop.base.target_origins.len(), 3);
        assert!(
            verify_palette_circuit_disjoint_call_registers(&prop.promoted_palette_circuit).is_ok()
        );

        let mut next_lib = lib.clone();
        let caller_id = next_lib
            .push_verified_hierarchical(
                prop.base.macro_def.name.clone(),
                width,
                prop.base.macro_def.input_arity,
                prop.base.macro_def.output_arity,
                WireDelayMode::Combinational,
                prop.hierarchical_body.nodes.clone(),
                prop.hierarchical_body.edges.clone(),
                None,
                0,
            )
            .unwrap();
        assert_eq!(caller_id, 2);
        assert_eq!(next_lib.max_reuse_depth(), 2);
        assert!(next_lib.validate_acyclic().is_ok());
        assert!(verify_axiom_library(&next_lib, ProofBudget::default()).is_ok());
    }
}
