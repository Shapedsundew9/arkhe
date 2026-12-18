use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::mdl::{AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{
    MacroDef, MacroNode, PaletteCircuit, WholeGraphReencodingCost, evaluate_whole_graph_reencoding,
    expand_macros_to_primitives, palette_circuit_code_bits_with_tax,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofBudget,
    ProofOutcome, certify_and_seal_equivalence_with_isomorphism, extract_reset_registers,
    extract_subcircuit_with_crossing_edges, verify_palette_circuit_disjoint_call_registers,
};
use crate::substrate::{Circuit, Edge, NodeId, Primitive, SignalSink, SignalSource};

use super::cones::{HierarchicalSeededCone, PaletteExpansionMap, passes_markov_blanket_filter};
use super::explorer_hierarchical::HierarchicalMacroProposal;
use super::graph::{DeterministicEGraph, EClassId};
use super::rubric::{all_permutations, canonicalize_body_up_to_ports};
use super::{
    ConsolidationWorkRates, EGraphMacroProposal, ExplorerBudget, ExplorerConfig,
    ExplorerDerivationKind, ExplorerTelemetry, HostConeRole, SeededHostCone,
};

pub(super) fn occam_circuit_cmp(
    ca: &Circuit,
    ka: &str,
    cb: &Circuit,
    kb: &str,
) -> std::cmp::Ordering {
    ca.node_count()
        .cmp(&cb.node_count())
        .then(ca.delay_count().cmp(&cb.delay_count()))
        .then(ka.cmp(kb))
}

pub(super) fn speculative_reserve_reached(
    has_proposal: bool,
    downstream_reserve_evals: u64,
    budget: &ExplorerBudget,
    next_cost: u64,
    telemetry: &mut ExplorerTelemetry,
) -> bool {
    if downstream_reserve_evals > 0
        && has_proposal
        && budget
            .remaining()
            .is_some_and(|r| r.saturating_sub(next_cost) < downstream_reserve_evals)
    {
        telemetry.stopped_for_downstream_reserve = true;
        telemetry.truncated = true;
        return true;
    }
    false
}

pub(super) fn remap_derivation_and_proposal_roots(
    egraph: &DeterministicEGraph,
    class_derivations: &mut BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)>,
    proposals_by_class: &mut BTreeMap<EClassId, EGraphMacroProposal>,
) {
    let prev_derivations = std::mem::take(class_derivations);
    for (old_cid, (kind, trace)) in prev_derivations {
        let root = egraph.find(old_cid);
        class_derivations
            .entry(root)
            .and_modify(|existing| {
                if matches!(existing.0, ExplorerDerivationKind::ClassARepeat)
                    && !matches!(kind, ExplorerDerivationKind::ClassARepeat)
                {
                    *existing = (kind.clone(), trace.clone());
                }
            })
            .or_insert((kind, trace));
    }
    let prev_props = std::mem::take(proposals_by_class);
    for (old_cid, prop) in prev_props {
        let root = egraph.find(old_cid);
        proposals_by_class
            .entry(root)
            .and_modify(|cur| {
                if prop.structural_cost.net_savings_bits > cur.structural_cost.net_savings_bits {
                    *cur = prop.clone();
                }
            })
            .or_insert(prop);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compose_wave_cones_budgeted(
    host_circuit: &Circuit,
    config: &ExplorerConfig,
    wave_max_nodes: usize,
    rates: ConsolidationWorkRates,
    has_proposal: bool,
    downstream_reserve_evals: u64,
    seeded: &mut Vec<SeededHostCone>,
    existing_sets: &mut BTreeSet<Vec<NodeId>>,
    egraph: &mut DeterministicEGraph,
    form_eclass: &mut BTreeMap<String, EClassId>,
    form_circuits: &mut BTreeMap<String, Circuit>,
    seeded_by_form: &mut BTreeMap<String, Vec<usize>>,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) {
    let cur_len = seeded.len();
    let mut pairs: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (i, a) in seeded.iter().enumerate().take(cur_len) {
        for (j, b) in seeded.iter().enumerate().take(cur_len).skip(i + 1) {
            let total_nodes = a.host_nodes.len() + b.host_nodes.len();
            if total_nodes > wave_max_nodes {
                continue;
            }
            if b.host_nodes.iter().any(|n| a.host_nodes.contains(n)) {
                continue;
            }
            let connected_a_to_b = a.output_edges.iter().any(|oe| b.input_edges.contains(oe));
            let connected_b_to_a = b.output_edges.iter().any(|oe| a.input_edges.contains(oe));
            if !connected_a_to_b && !connected_b_to_a {
                continue;
            }
            if !roles_compatible_for_composition(a.causal_role, b.causal_role) {
                continue;
            }
            let total_delays = a.body.delay_count() + b.body.delay_count();
            pairs.push((total_nodes, total_delays, i, j));
        }
    }
    pairs.sort();

    let mut composed_extra: Vec<SeededHostCone> = Vec::new();
    for (total_nodes, _, i, j) in pairs {
        if telemetry.budget_exhausted
            || speculative_reserve_reached(
                has_proposal,
                downstream_reserve_evals,
                budget,
                rates.composition_attempt_eval,
                telemetry,
            )
        {
            break;
        }
        if telemetry.compositions_attempted >= config.max_compositions {
            telemetry.truncated = true;
            break;
        }
        let mut union_nodes: BTreeSet<NodeId> = seeded[i].host_nodes.iter().copied().collect();
        union_nodes.extend(seeded[j].host_nodes.iter().copied());
        let ordered: Vec<NodeId> = union_nodes.iter().copied().collect();
        if existing_sets.contains(&ordered) {
            continue;
        }

        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            rates.composition_attempt_eval,
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        telemetry.compositions_attempted += 1;

        let mut in_edges = Vec::new();
        let mut out_edges = Vec::new();
        for &edge in host_circuit.edges() {
            let s_in = matches!(edge.src, SignalSource::NodeOut { node, .. } if union_nodes.contains(&node));
            let d_in =
                matches!(edge.dst, SignalSink::NodeIn { node, .. } if union_nodes.contains(&node));
            if !s_in && d_in {
                in_edges.push((edge.src, edge.dst));
            } else if s_in && !d_in {
                out_edges.push((edge.src, edge.dst));
            }
        }
        if in_edges.len() <= config.max_inputs
            && !out_edges.is_empty()
            && out_edges.len() <= config.max_outputs
            && passes_markov_blanket_filter(
                host_circuit,
                &union_nodes,
                &in_edges,
                &out_edges,
                config,
                telemetry,
            )
        {
            existing_sets.insert(ordered.clone());
            let comp_nodes_u64 = total_nodes as u64;
            if speculative_reserve_reached(
                has_proposal,
                downstream_reserve_evals,
                budget,
                comp_nodes_u64.saturating_mul(rates.cone_extracted_node_eval),
                telemetry,
            ) {
                break;
            }
            if !budget.try_charge(
                &mut telemetry.charged_cone_seeding_evals,
                comp_nodes_u64.saturating_mul(rates.cone_extracted_node_eval),
                &mut telemetry.budget_exhausted,
            ) {
                break;
            }
            telemetry.cone_extracted_nodes = telemetry
                .cone_extracted_nodes
                .saturating_add(comp_nodes_u64);
            let Ok((body, _)) = extract_subcircuit_with_crossing_edges(
                host_circuit,
                &ordered,
                &in_edges,
                &out_edges,
            ) else {
                continue;
            };
            let (ckey, cbody, in_perm, out_perm) = canonicalize_body_up_to_ports(&body);
            if !form_eclass.contains_key(&ckey)
                && let Some(cid) = egraph.insert_circuit(&cbody, &ckey, telemetry, budget)
            {
                form_eclass.insert(ckey.clone(), cid);
                form_circuits.insert(ckey.clone(), cbody.clone());
                telemetry.compositions_inserted += 1;
            }
            if telemetry.budget_exhausted {
                break;
            }
            let new_idx = seeded.len() + composed_extra.len();
            let role = merge_roles(seeded[i].causal_role, seeded[j].causal_role);
            composed_extra.push(SeededHostCone {
                host_nodes: ordered,
                input_edges: in_edges,
                output_edges: out_edges,
                body,
                canonical_key: ckey.clone(),
                canonical_body: cbody,
                in_perm_rhs_to_canon: in_perm,
                out_perm_rhs_to_canon: out_perm,
                causal_role: role,
            });
            seeded_by_form.entry(ckey).or_default().push(new_idx);
        }
    }
    seeded.extend(composed_extra);
}

pub(super) fn collect_candidate_extraction_roots(
    config: &ExplorerConfig,
    base_roots: &[EClassId],
    form_eclass: &BTreeMap<String, EClassId>,
    seeded: &[SeededHostCone],
    egraph: &DeterministicEGraph,
    class_derivations: &BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)>,
    include_all_derived: bool,
) -> Vec<EClassId> {
    let mut roots: BTreeSet<EClassId> = if include_all_derived {
        class_derivations.keys().copied().collect()
    } else {
        base_roots.iter().copied().collect()
    };
    if !config.effective_require_nontrivial_h7() {
        let mut counts: BTreeMap<EClassId, usize> = BTreeMap::new();
        for cone in seeded {
            if let Some(&cid) = form_eclass.get(&cone.canonical_key) {
                *counts.entry(egraph.find(cid)).or_insert(0) += 1;
            }
        }
        for (root_cid, cnt) in counts {
            if cnt >= 2 {
                roots.insert(root_cid);
            }
        }
    }
    roots.into_iter().collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn extract_updated_eclasses(
    host_circuit: &Circuit,
    split_code_tax: bool,
    config: &ExplorerConfig,
    rates: ConsolidationWorkRates,
    roots_to_check: &[EClassId],
    egraph: &DeterministicEGraph,
    seeded: &[SeededHostCone],
    form_eclass: &BTreeMap<String, EClassId>,
    form_circuits: &BTreeMap<String, Circuit>,
    verified_pair_certs: &BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    >,
    class_derivations: &BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)>,
    extracted_class_sigs: &mut BTreeMap<EClassId, (usize, usize)>,
    proposals_by_class: &mut BTreeMap<EClassId, EGraphMacroProposal>,
    downstream_reserve_evals: u64,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) {
    let target_set: BTreeSet<EClassId> = roots_to_check.iter().map(|c| egraph.find(*c)).collect();
    if target_set.is_empty() {
        return;
    }

    let mut cones_by_class: BTreeMap<EClassId, Vec<usize>> = BTreeMap::new();
    for (s_idx, cone) in seeded.iter().enumerate() {
        if let Some(&raw_cid) = form_eclass.get(&cone.canonical_key) {
            let root_cid = egraph.find(raw_cid);
            if target_set.contains(&root_cid) {
                cones_by_class.entry(root_cid).or_default().push(s_idx);
            }
        }
    }

    for (root_cid, cone_indices) in cones_by_class {
        if telemetry.budget_exhausted {
            break;
        }
        let mut distinct_forms: BTreeSet<String> = cone_indices
            .iter()
            .map(|&idx| seeded[idx].canonical_key.clone())
            .collect();
        let eclass_data = egraph.classes.get(&root_cid);
        if let Some(data) = eclass_data {
            distinct_forms.extend(data.cone_forms.keys().cloned());
        }
        let sig = (cone_indices.len(), distinct_forms.len());
        if extracted_class_sigs.get(&root_cid) == Some(&sig) {
            continue;
        }
        extracted_class_sigs.insert(root_cid, sig);

        let (derivation_kind, derivation_trace) = match class_derivations.get(&root_cid) {
            Some((k, t)) => (k.clone(), t.clone()),
            None => (ExplorerDerivationKind::ClassARepeat, Vec::new()),
        };

        if config.effective_require_nontrivial_h7()
            && (matches!(derivation_kind, ExplorerDerivationKind::ClassARepeat)
                || distinct_forms.len() < 2)
        {
            telemetry.excluded_class_a_repeats += 1;
            continue;
        }

        let mut candidate_bodies: Vec<(String, Circuit)> = distinct_forms
            .iter()
            .filter_map(|k| form_circuits.get(k).map(|c| (k.clone(), c.clone())))
            .collect();
        if let Some(data) = eclass_data {
            for (k, c) in &data.cone_forms {
                if !candidate_bodies.iter().any(|(ek, _)| ek == k) {
                    candidate_bodies.push((k.clone(), c.clone()));
                }
            }
        }
        candidate_bodies.sort_by(|(ka, ca), (kb, cb)| occam_circuit_cmp(ca, ka, cb, kb));

        let Some((best_key, best_body)) = candidate_bodies.first() else {
            continue;
        };
        if config.palette_transfer_enabled
            && !best_body.nodes().iter().any(|p| {
                matches!(
                    p,
                    Primitive::Add | Primitive::Sub | Primitive::Mul | Primitive::Eqz
                )
            })
        {
            telemetry.excluded_pure_shift_cones =
                telemetry.excluded_pure_shift_cones.saturating_add(1);
            continue;
        }

        let macro_def = MacroDef {
            name: format!("m4b_{:012x}", fnv1a_key(best_key)),
            input_arity: best_body.num_inputs(),
            output_arity: best_body.num_outputs(),
            wire_delay: host_circuit.wire_delay(),
            body: best_body.clone(),
        };

        let candidate_packings =
            select_candidate_disjoint_packings(seeded, &cone_indices, best_key, &distinct_forms);
        let mut best_proposal_for_class: Option<EGraphMacroProposal> = None;
        for packed_cones in candidate_packings {
            if telemetry.budget_exhausted {
                break;
            }
            if packed_cones.len() < 2
                && (matches!(derivation_kind, ExplorerDerivationKind::ClassARepeat)
                    || packed_cones.is_empty()
                    || packed_cones[0].body.node_count() <= best_body.node_count())
            {
                continue;
            }
            if config.effective_require_nontrivial_h7() {
                let distinct_in_pack: BTreeSet<&str> = packed_cones
                    .iter()
                    .map(|c| c.canonical_key.as_str())
                    .collect();
                let has_non_trivial_diff = distinct_in_pack.len() >= 2
                    || distinct_in_pack.iter().any(|&k| k != best_key.as_str());
                if !has_non_trivial_diff {
                    telemetry.excluded_class_a_repeats += 1;
                    continue;
                }
            }

            let mut instances = Vec::with_capacity(packed_cones.len());
            let mut bijections = Vec::with_capacity(packed_cones.len());
            let mut reset_certificates = Vec::new();
            let mut seen_rhs_certs: BTreeSet<(String, Vec<usize>, Vec<usize>)> = BTreeSet::new();
            let mut all_proven = true;

            for cone in &packed_cones {
                let iface = if &cone.canonical_key == best_key {
                    PortBijectionSpec {
                        in_perm_rhs_to_lhs: cone.in_perm_rhs_to_canon.clone(),
                        out_perm_rhs_to_lhs: cone.out_perm_rhs_to_canon.clone(),
                    }
                } else if let Some((_, join_iface)) =
                    verified_pair_certs.get(&(best_key.clone(), cone.canonical_key.clone()))
                {
                    let composed_in: Vec<usize> = cone
                        .in_perm_rhs_to_canon
                        .iter()
                        .map(|&canon_in| join_iface.in_perm_rhs_to_lhs[canon_in])
                        .collect();
                    let composed_out: Vec<usize> = cone
                        .out_perm_rhs_to_canon
                        .iter()
                        .map(|&canon_out| join_iface.out_perm_rhs_to_lhs[canon_out])
                        .collect();
                    PortBijectionSpec {
                        in_perm_rhs_to_lhs: composed_in,
                        out_perm_rhs_to_lhs: composed_out,
                    }
                } else {
                    match find_proven_bijection_budgeted(
                        best_body,
                        &cone.body,
                        config.proof_budget,
                        config.palette_transfer_enabled,
                        telemetry,
                        budget,
                    ) {
                        Some((cert, found_iface)) => {
                            if seen_rhs_certs.insert((
                                cone.canonical_key.clone(),
                                found_iface.in_perm_rhs_to_lhs.clone(),
                                found_iface.out_perm_rhs_to_lhs.clone(),
                            )) {
                                reset_certificates.push(cert);
                            }
                            found_iface
                        }
                        None => {
                            all_proven = false;
                            break;
                        }
                    }
                };
                if telemetry.budget_exhausted {
                    break;
                }

                if seen_rhs_certs.insert((
                    cone.canonical_key.clone(),
                    iface.in_perm_rhs_to_lhs.clone(),
                    iface.out_perm_rhs_to_lhs.clone(),
                )) {
                    let Ok(lhs_r) = extract_reset_registers(best_body) else {
                        all_proven = false;
                        break;
                    };
                    let Ok(rhs_r) = extract_reset_registers(&cone.body) else {
                        all_proven = false;
                        break;
                    };
                    let pair_nodes = (best_body.node_count().max(1) as u64)
                        .saturating_add(cone.body.node_count().max(1) as u64)
                        .saturating_mul(rates.proof_checker_transition_node_eval);
                    let clamped_budget = match budget.remaining() {
                        Some(rem) => {
                            let max_steps =
                                usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                            if max_steps == 0 {
                                telemetry.budget_exhausted = true;
                                break;
                            }
                            config.proof_budget.clamp_step_allowance(max_steps)
                        }
                        None => config.proof_budget,
                    };
                    let allow_iso = config.palette_transfer_enabled && budget.remaining().is_some();
                    let iso_max_steps = budget.remaining().map(|rem| {
                        usize::try_from(rem / rates.proof_checker_transition_node_eval.max(1))
                            .unwrap_or(usize::MAX)
                    });
                    let Ok(cert) = certify_and_seal_equivalence_with_isomorphism(
                        host_circuit.width(),
                        host_circuit.wire_delay(),
                        best_body.clone(),
                        cone.body.clone(),
                        iface.clone(),
                        ExplicitStateRelation {
                            lhs_reset_regs: lhs_r,
                            rhs_reset_regs: rhs_r,
                            live_pairs: vec![],
                        },
                        false,
                        clamped_budget,
                        allow_iso,
                        iso_max_steps,
                    ) else {
                        all_proven = false;
                        break;
                    };
                    telemetry.checker_steps += cert.checker_steps;
                    let is_iso = matches!(cert.outcome, ProofOutcome::ProvenIsomorphic { .. });
                    let step_eval_cost = if is_iso {
                        (cert.checker_steps as u64)
                            .saturating_mul(rates.proof_checker_transition_node_eval)
                    } else {
                        (cert.checker_steps as u64).saturating_mul(pair_nodes)
                    };
                    telemetry.proof_checker_node_steps = telemetry
                        .proof_checker_node_steps
                        .saturating_add(step_eval_cost);
                    budget
                        .charge_actual(&mut telemetry.charged_proof_checker_evals, step_eval_cost);
                    if !cert.outcome.is_proven() {
                        if matches!(cert.outcome, ProofOutcome::Unknown { .. }) {
                            telemetry.proof_unknown_count += 1;
                            let min_needed = if config.palette_transfer_enabled {
                                rates.proof_checker_transition_node_eval
                            } else {
                                pair_nodes
                            };
                            if budget
                                .remaining()
                                .is_some_and(|r| r < min_needed.max(pair_nodes))
                            {
                                telemetry.budget_exhausted = true;
                                break;
                            }
                        }
                        all_proven = false;
                        break;
                    }
                    reset_certificates.push(cert);
                }

                let m = usize::from(macro_def.input_arity);
                let p = usize::from(macro_def.output_arity);
                let mut input_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); m];
                for (rhs_in, &lhs_in) in iface.in_perm_rhs_to_lhs.iter().enumerate() {
                    input_edges[lhs_in] = cone.input_edges[rhs_in];
                }
                let mut output_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); p];
                for (rhs_out, &lhs_out) in iface.out_perm_rhs_to_lhs.iter().enumerate() {
                    output_edges[lhs_out] = cone.output_edges[rhs_out];
                }
                instances.push(crate::metrics::SubgraphInstance {
                    nodes: cone.host_nodes.iter().copied().collect(),
                    input_edges,
                    output_edges,
                });
                bijections.push(iface);
            }

            if telemetry.budget_exhausted {
                break;
            }
            if !all_proven || instances.is_empty() {
                continue;
            }

            let graph_ops = (host_circuit
                .node_count()
                .saturating_add(host_circuit.edges().len()))
            .max(1) as u64;
            let extract_cost = graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval);
            if !proposals_by_class.is_empty()
                && speculative_reserve_reached(
                    true,
                    downstream_reserve_evals,
                    budget,
                    extract_cost,
                    telemetry,
                )
            {
                break;
            }
            if !budget.try_charge(
                &mut telemetry.charged_extraction_mdl_evals,
                extract_cost,
                &mut telemetry.budget_exhausted,
            ) {
                break;
            }
            telemetry.extraction_graph_ops =
                telemetry.extraction_graph_ops.saturating_add(graph_ops);
            telemetry.extractions += 1;
            let Ok(pc): Result<PaletteCircuit, _> =
                replace_disjoint_subgraphs_with_macro(host_circuit, &macro_def, &instances)
            else {
                continue;
            };
            let Ok(cost) = evaluate_whole_graph_reencoding(host_circuit, &pc, split_code_tax)
            else {
                continue;
            };
            if !(cost.net_savings_bits > 0.0 && cost.net_savings_bits.is_finite()) {
                continue;
            }

            let replace = best_proposal_for_class
                .as_ref()
                .is_none_or(|cur| cost.net_savings_bits > cur.structural_cost.net_savings_bits);
            if replace {
                best_proposal_for_class = Some(EGraphMacroProposal {
                    macro_name: macro_def.name.clone(),
                    macro_def: macro_def.clone(),
                    target_origins: packed_cones,
                    origin_bijections: bijections,
                    reset_certificates,
                    structural_cost: cost,
                    derivation_kind: derivation_kind.clone(),
                    derivation_trace: derivation_trace.clone(),
                    unified_form_keys: distinct_forms.iter().cloned().collect(),
                });
            }
        }
        if let Some(best_prop) = best_proposal_for_class {
            proposals_by_class
                .entry(root_cid)
                .and_modify(|cur| {
                    if best_prop.structural_cost.net_savings_bits
                        > cur.structural_cost.net_savings_bits
                    {
                        *cur = best_prop.clone();
                    }
                })
                .or_insert(best_prop);
        }
    }
}

pub(super) fn find_proven_bijection_budgeted(
    lhs: &Circuit,
    rhs: &Circuit,
    budget_cfg: ProofBudget,
    allow_structural_isomorphism: bool,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<(EquivalenceProofCertificate, PortBijectionSpec)> {
    let m = usize::from(lhs.num_inputs());
    let p = usize::from(lhs.num_outputs());
    let Ok(lhs_r) = extract_reset_registers(lhs) else {
        return None;
    };
    let Ok(rhs_r) = extract_reset_registers(rhs) else {
        return None;
    };
    let pair_nodes = (lhs.node_count().max(1) as u64)
        .saturating_add(rhs.node_count().max(1) as u64)
        .saturating_mul(budget.rates.proof_checker_transition_node_eval);
    for ip in all_permutations(m) {
        if ip
            .iter()
            .enumerate()
            .any(|(rp, &lp)| rhs.input_width(rp as u16) != lhs.input_width(lp as u16))
        {
            continue;
        }
        for op in all_permutations(p) {
            if op
                .iter()
                .enumerate()
                .any(|(rp, &lp)| rhs.output_width(rp as u16) != lhs.output_width(lp as u16))
            {
                continue;
            }
            let clamped = match budget.remaining() {
                Some(rem) => {
                    let max_steps = usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                    if max_steps == 0 {
                        telemetry.budget_exhausted = true;
                        return None;
                    }
                    budget_cfg.clamp_step_allowance(max_steps)
                }
                None => budget_cfg,
            };
            let iso_max_steps = budget.remaining().map(|rem| {
                usize::try_from(rem / budget.rates.proof_checker_transition_node_eval.max(1))
                    .unwrap_or(usize::MAX)
            });
            let iface = PortBijectionSpec {
                in_perm_rhs_to_lhs: ip.clone(),
                out_perm_rhs_to_lhs: op,
            };
            let Ok(cert) = certify_and_seal_equivalence_with_isomorphism(
                lhs.width(),
                lhs.wire_delay(),
                lhs.clone(),
                rhs.clone(),
                iface.clone(),
                ExplicitStateRelation {
                    lhs_reset_regs: lhs_r.clone(),
                    rhs_reset_regs: rhs_r.clone(),
                    live_pairs: vec![],
                },
                false,
                clamped,
                allow_structural_isomorphism,
                iso_max_steps,
            ) else {
                continue;
            };
            telemetry.checker_steps += cert.checker_steps;
            let eval_cost = if matches!(cert.outcome, ProofOutcome::ProvenIsomorphic { .. }) {
                (cert.checker_steps as u64)
                    .saturating_mul(budget.rates.proof_checker_transition_node_eval)
            } else {
                (cert.checker_steps as u64).saturating_mul(pair_nodes)
            };
            telemetry.proof_checker_node_steps =
                telemetry.proof_checker_node_steps.saturating_add(eval_cost);
            budget.charge_actual(&mut telemetry.charged_proof_checker_evals, eval_cost);
            match cert.outcome {
                ref o if o.is_proven() => {
                    return Some((cert, iface));
                }
                ProofOutcome::Unknown { .. } => {
                    telemetry.proof_unknown_count += 1;
                    if budget.remaining().is_some_and(|r| r < pair_nodes) {
                        telemetry.budget_exhausted = true;
                        return None;
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn roles_compatible_for_composition(a: HostConeRole, b: HostConeRole) -> bool {
    match (a, b) {
        (HostConeRole::PrimaryOnly, HostConeRole::AltOnly(_))
        | (HostConeRole::AltOnly(_), HostConeRole::PrimaryOnly) => false,
        (HostConeRole::AltOnly(ca), HostConeRole::AltOnly(cb)) => ca == cb,
        _ => true,
    }
}

fn merge_roles(a: HostConeRole, b: HostConeRole) -> HostConeRole {
    match (a, b) {
        (HostConeRole::PrimaryOnly, _) | (_, HostConeRole::PrimaryOnly) => {
            HostConeRole::PrimaryOnly
        }
        (HostConeRole::AltOnly(c), _) | (_, HostConeRole::AltOnly(c)) => HostConeRole::AltOnly(c),
        _ => HostConeRole::InterfacePreserving,
    }
}

pub(super) fn select_candidate_disjoint_packings(
    seeded: &[SeededHostCone],
    indices: &[usize],
    preferred_key: &str,
    distinct_forms: &BTreeSet<String>,
) -> Vec<Vec<SeededHostCone>> {
    let mut packings: Vec<Vec<SeededHostCone>> = Vec::new();
    let mut seen_sigs: BTreeSet<Vec<Vec<NodeId>>> = BTreeSet::new();

    let push_packing = |pack: Vec<SeededHostCone>,
                        packings: &mut Vec<Vec<SeededHostCone>>,
                        seen_sigs: &mut BTreeSet<Vec<Vec<NodeId>>>| {
        if pack.is_empty() {
            return;
        }
        let mut sig: Vec<Vec<NodeId>> = pack.iter().map(|c| c.host_nodes.clone()).collect();
        sig.sort();
        if seen_sigs.insert(sig) {
            packings.push(pack);
        }
    };

    // Packing 1: Largest-first non-preferred-first greedy (original rule).
    push_packing(
        select_disjoint_cones_with_order(seeded, indices, preferred_key, true),
        &mut packings,
        &mut seen_sigs,
    );
    // Packing 2: Smallest-first non-preferred-first greedy (avoids oversized overlapping cone blocking >= 2 disjoint sites).
    push_packing(
        select_disjoint_cones_with_order(seeded, indices, preferred_key, false),
        &mut packings,
        &mut seen_sigs,
    );

    // Packing 3+: For each distinct non-preferred form, anchor a genuine disjoint pair `(alt, partner)`
    // and greedily fill all compatible disjoint instances.
    let mut fill_order: Vec<usize> = indices.to_vec();
    fill_order.sort_by(|&a, &b| {
        let ca = &seeded[a];
        let cb = &seeded[b];
        let score_a = usize::from(ca.canonical_key != preferred_key);
        let score_b = usize::from(cb.canonical_key != preferred_key);
        score_b
            .cmp(&score_a)
            .then(cb.host_nodes.len().cmp(&ca.host_nodes.len()))
            .then(ca.host_nodes.cmp(&cb.host_nodes))
    });

    for alt_key in distinct_forms {
        if alt_key == preferred_key || packings.len() >= 6 {
            continue;
        }
        let mut best_pair: Option<(usize, usize)> = None;
        for &ia in &fill_order {
            if seeded[ia].canonical_key != *alt_key {
                continue;
            }
            for &ib in &fill_order {
                if ia == ib {
                    continue;
                }
                if seeded[ia]
                    .host_nodes
                    .iter()
                    .all(|n| !seeded[ib].host_nodes.contains(n))
                {
                    let prefer_partner = seeded[ib].canonical_key == preferred_key;
                    if prefer_partner || best_pair.is_none() {
                        best_pair = Some((ia, ib));
                        if prefer_partner {
                            break;
                        }
                    }
                }
            }
            if best_pair.is_some() {
                break;
            }
        }
        if let Some((ia, ib)) = best_pair {
            let mut chosen = Vec::new();
            let mut occupied: BTreeSet<NodeId> = BTreeSet::new();
            for seed_idx in [ia, ib] {
                occupied.extend(seeded[seed_idx].host_nodes.iter().copied());
                chosen.push(seeded[seed_idx].clone());
            }
            for &idx in &fill_order {
                let cand = &seeded[idx];
                if cand.host_nodes.iter().all(|n| !occupied.contains(n)) {
                    occupied.extend(cand.host_nodes.iter().copied());
                    chosen.push(cand.clone());
                }
            }
            push_packing(chosen, &mut packings, &mut seen_sigs);
        }
    }

    packings
}

fn select_disjoint_cones_with_order(
    seeded: &[SeededHostCone],
    indices: &[usize],
    preferred_key: &str,
    largest_first: bool,
) -> Vec<SeededHostCone> {
    let mut ordered: Vec<usize> = indices.to_vec();
    ordered.sort_by(|&a, &b| {
        let ca = &seeded[a];
        let cb = &seeded[b];
        let score_a = usize::from(ca.canonical_key != preferred_key);
        let score_b = usize::from(cb.canonical_key != preferred_key);
        let len_ord = if largest_first {
            cb.host_nodes.len().cmp(&ca.host_nodes.len())
        } else {
            ca.host_nodes.len().cmp(&cb.host_nodes.len())
        };
        score_b
            .cmp(&score_a)
            .then(len_ord)
            .then(ca.host_nodes.cmp(&cb.host_nodes))
    });

    let mut chosen = Vec::new();
    let mut occupied: BTreeSet<NodeId> = BTreeSet::new();
    for idx in ordered {
        let cand = &seeded[idx];
        if cand.host_nodes.iter().all(|n| !occupied.contains(n)) {
            occupied.extend(cand.host_nodes.iter().copied());
            chosen.push(cand.clone());
        }
    }
    chosen
}

pub(super) fn fnv1a_key(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in s.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Clone, Debug)]
pub(super) struct HierarchicalSubgraphInstance {
    pub pnodes: Vec<NodeId>,
    pub p_input_edges: Vec<(SignalSource, SignalSink)>,
    pub p_output_edges: Vec<(SignalSource, SignalSink)>,
}

#[derive(Clone, Debug)]
pub(super) struct PromotedHierarchicalPalette {
    pub pc: PaletteCircuit,
    pub new_macro_id: usize,
    pub old_exp_to_new_exp: Vec<Option<NodeId>>,
    pub new_pnode_to_old_pnode: Vec<Option<usize>>,
}

pub(super) fn replace_disjoint_pnodes_with_hierarchical_macro(
    host_pc: &PaletteCircuit,
    exp_map: &PaletteExpansionMap,
    expanded_node_count: usize,
    new_macro_def: &MacroDef,
    instances: &[HierarchicalSubgraphInstance],
) -> Result<PromotedHierarchicalPalette, String> {
    if instances.is_empty() {
        return Err("cannot replace empty instance list".to_owned());
    }
    let p_len = host_pc.nodes.len();
    let mut replaced_p_owner: Vec<Option<usize>> = vec![None; p_len];
    for (inst_idx, inst) in instances.iter().enumerate() {
        if inst.pnodes.is_empty()
            || inst.p_input_edges.len() != usize::from(new_macro_def.input_arity)
            || inst.p_output_edges.len() != usize::from(new_macro_def.output_arity)
        {
            return Err("invalid hierarchical instance arity or empty nodes".to_owned());
        }
        for &pnode in &inst.pnodes {
            if pnode.index() >= p_len || replaced_p_owner[pnode.index()].is_some() {
                return Err("overlapping or out-of-range pnode instance".to_owned());
            }
            replaced_p_owner[pnode.index()] = Some(inst_idx);
        }

        let mut expected_in = BTreeSet::new();
        let mut expected_out = BTreeSet::new();
        for edge in &host_pc.edges {
            let src_in = matches!(
                edge.src,
                SignalSource::NodeOut { node, .. } if replaced_p_owner[node.index()] == Some(inst_idx)
            );
            let dst_in = matches!(
                edge.dst,
                SignalSink::NodeIn { node, .. } if replaced_p_owner[node.index()] == Some(inst_idx)
            );
            if !src_in && dst_in {
                expected_in.insert((edge.src, edge.dst));
            } else if src_in && !dst_in {
                expected_out.insert((edge.src, edge.dst));
            }
        }
        let seen_in: BTreeSet<(SignalSource, SignalSink)> =
            inst.p_input_edges.iter().copied().collect();
        let seen_out: BTreeSet<(SignalSource, SignalSink)> =
            inst.p_output_edges.iter().copied().collect();
        if seen_in != expected_in || seen_out != expected_out {
            return Err("hierarchical boundary edge mismatch against host_pc".to_owned());
        }
    }

    let new_macro_id = host_pc.palette.len();
    let mut palette = host_pc.palette.clone();
    palette.push(new_macro_def.clone());

    let mut nodes = Vec::new();
    let mut pnode_to_new_pnode: Vec<Option<NodeId>> = vec![None; p_len];
    let mut new_pnode_to_old_pnode: Vec<Option<usize>> = Vec::new();
    let mut old_exp_to_new_exp: Vec<Option<NodeId>> = vec![None; expanded_node_count];
    let mut new_exp_cursor = 0usize;

    for (old_p_idx, &mnode) in host_pc.nodes.iter().enumerate() {
        if replaced_p_owner[old_p_idx].is_none() {
            let new_p_id = NodeId(nodes.len() as u32);
            pnode_to_new_pnode[old_p_idx] = Some(new_p_id);
            new_pnode_to_old_pnode.push(Some(old_p_idx));
            nodes.push(mnode);
            for &old_exp in &exp_map.pnode_exp_nodes[old_p_idx] {
                old_exp_to_new_exp[old_exp.index()] = Some(NodeId(new_exp_cursor as u32));
                new_exp_cursor += 1;
            }
        }
    }

    let mut new_call_pnodes = Vec::with_capacity(instances.len());
    for _ in instances {
        let new_p_id = NodeId(nodes.len() as u32);
        new_call_pnodes.push(new_p_id);
        new_pnode_to_old_pnode.push(None);
        nodes.push(MacroNode::Call {
            macro_id: new_macro_id,
        });
    }

    let mut in_lookup = BTreeMap::new();
    let mut out_lookup = BTreeMap::new();
    for (inst_idx, inst) in instances.iter().enumerate() {
        for (port_idx, &(src, dst)) in inst.p_input_edges.iter().enumerate() {
            in_lookup.insert((src, dst), (new_call_pnodes[inst_idx], port_idx as u8));
        }
        for (port_idx, &(src, dst)) in inst.p_output_edges.iter().enumerate() {
            out_lookup.insert((src, dst), (new_call_pnodes[inst_idx], port_idx as u8));
        }
    }

    let mut edges = Vec::with_capacity(host_pc.edges.len());
    for &edge in &host_pc.edges {
        let src_owner = match edge.src {
            SignalSource::BoundaryIn(_) => None,
            SignalSource::NodeOut { node, .. } => replaced_p_owner[node.index()],
        };
        let dst_owner = match edge.dst {
            SignalSink::BoundaryOut(_) => None,
            SignalSink::NodeIn { node, .. } => replaced_p_owner[node.index()],
        };
        if let (Some(so), Some(do_)) = (src_owner, dst_owner)
            && so == do_
        {
            continue;
        }
        let new_src = match edge.src {
            SignalSource::BoundaryIn(p) => SignalSource::BoundaryIn(p),
            SignalSource::NodeOut { node, port } => {
                if replaced_p_owner[node.index()].is_some() {
                    let &(c_pnode, c_port) = out_lookup
                        .get(&(edge.src, edge.dst))
                        .ok_or_else(|| "missing hierarchical output lookup".to_owned())?;
                    SignalSource::NodeOut {
                        node: c_pnode,
                        port: c_port,
                    }
                } else {
                    let new_p_id = pnode_to_new_pnode[node.index()]
                        .ok_or_else(|| "unmapped surviving pnode src".to_owned())?;
                    SignalSource::NodeOut {
                        node: new_p_id,
                        port,
                    }
                }
            }
        };
        let new_dst = match edge.dst {
            SignalSink::BoundaryOut(p) => SignalSink::BoundaryOut(p),
            SignalSink::NodeIn { node, port } => {
                if replaced_p_owner[node.index()].is_some() {
                    let &(c_pnode, c_port) = in_lookup
                        .get(&(edge.src, edge.dst))
                        .ok_or_else(|| "missing hierarchical input lookup".to_owned())?;
                    SignalSink::NodeIn {
                        node: c_pnode,
                        port: c_port,
                    }
                } else {
                    let new_p_id = pnode_to_new_pnode[node.index()]
                        .ok_or_else(|| "unmapped surviving pnode dst".to_owned())?;
                    SignalSink::NodeIn {
                        node: new_p_id,
                        port,
                    }
                }
            }
        };
        edges.push(Edge {
            src: new_src,
            dst: new_dst,
            hops: edge.hops,
        });
    }

    let pc = PaletteCircuit {
        width: host_pc.width,
        num_inputs: host_pc.num_inputs,
        num_outputs: host_pc.num_outputs,
        wire_delay: host_pc.wire_delay,
        palette,
        nodes,
        edges,
    };
    let _ = expand_macros_to_primitives(&pc).map_err(|e| format!("{e}"))?;
    let _ = verify_palette_circuit_disjoint_call_registers(&pc)?;
    Ok(PromotedHierarchicalPalette {
        pc,
        new_macro_id,
        old_exp_to_new_exp,
        new_pnode_to_old_pnode,
    })
}

pub(super) fn evaluate_hierarchical_whole_graph_cost(
    axiom_library: &AxiomLibrary,
    host_pc: &PaletteCircuit,
    promoted_pc: &PaletteCircuit,
    new_macro_def: &MacroDef,
    new_hb: &HierarchicalMacroBody,
    split_code_tax: bool,
) -> Result<WholeGraphReencodingCost, String> {
    let before_pal_bits = axiom_library
        .description_bits_with_tax(split_code_tax)
        .map_err(|e| format!("{e}"))?;
    let (_, before_circ_bits) =
        palette_circuit_code_bits_with_tax(host_pc, split_code_tax).map_err(|e| format!("{e}"))?;
    let l_before_bits = before_pal_bits + before_circ_bits;

    let mut next_lib = axiom_library.clone();
    next_lib.split_code_tax = split_code_tax;
    let pushed_id = next_lib
        .push_verified_hierarchical(
            new_macro_def.name.clone(),
            new_macro_def.body.width(),
            new_macro_def.input_arity,
            new_macro_def.output_arity,
            new_macro_def.wire_delay,
            new_hb.nodes.clone(),
            new_hb.edges.clone(),
            None,
            0,
        )
        .map_err(|e| format!("{e}"))?;
    if next_lib.entries[pushed_id].def.body != new_macro_def.body {
        return Err("expanded hierarchical macro body disagrees with MacroDef.body".to_owned());
    }
    next_lib.validate_acyclic().map_err(|e| format!("{e}"))?;

    let palette_bits = next_lib
        .description_bits_with_tax(split_code_tax)
        .map_err(|e| format!("{e}"))?;
    let (_, circuit_given_palette_bits) =
        palette_circuit_code_bits_with_tax(promoted_pc, split_code_tax)
            .map_err(|e| format!("{e}"))?;
    let l_after_bits = palette_bits + circuit_given_palette_bits;
    let net_savings_bits = l_before_bits - l_after_bits;

    Ok(WholeGraphReencodingCost {
        l_before_bits,
        palette_bits,
        circuit_given_palette_bits,
        l_after_bits,
        net_savings_bits,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn extract_hierarchical_equivalence_group(
    axiom_library: &AxiomLibrary,
    host_pc: &PaletteCircuit,
    exp_map: &PaletteExpansionMap,
    expanded_circuit: &Circuit,
    split_code_tax: bool,
    config: &ExplorerConfig,
    rates: ConsolidationWorkRates,
    hier_cones: &[HierarchicalSeededCone],
    base_cones: &[SeededHostCone],
    group_indices: &[usize],
    verified_pair_certs: &BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    >,
    derivation_kind: ExplorerDerivationKind,
    derivation_trace: Vec<String>,
    downstream_reserve_evals: u64,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<HierarchicalMacroProposal> {
    if group_indices.len() < 2 {
        return None;
    }
    let mut distinct_forms = BTreeSet::new();
    let mut candidates: Vec<(usize, usize, usize, &HierarchicalSeededCone)> = Vec::new();
    for &idx in group_indices {
        let hc = &hier_cones[idx];
        distinct_forms.insert(hc.base.canonical_key.clone());
        candidates.push((
            hc.canon_hb.nodes.len(),
            hc.canon_hb.edges.len(),
            usize::MAX - hc.reuse_depth,
            hc,
        ));
    }
    candidates.sort_by(|a, b| {
        (a.0, a.1, a.2)
            .cmp(&(b.0, b.1, b.2))
            .then_with(|| a.3.base.canonical_key.cmp(&b.3.base.canonical_key))
            .then_with(|| a.3.pnodes.cmp(&b.3.pnodes))
    });
    let best_hc = candidates.first()?.3;
    if config.palette_transfer_enabled
        && !best_hc.canon_hb.nodes.iter().any(|mn| {
            matches!(
                mn,
                MacroNode::Call { .. }
                    | MacroNode::Primitive(
                        Primitive::Add | Primitive::Sub | Primitive::Mul | Primitive::Eqz
                    )
            )
        })
    {
        telemetry.excluded_pure_shift_cones = telemetry.excluded_pure_shift_cones.saturating_add(1);
        return None;
    }
    let best_key = &best_hc.base.canonical_key;
    let best_m = best_hc.base.canonical_body.num_inputs();
    let best_p = best_hc.base.canonical_body.num_outputs();
    let best_body = super::cones::expand_hierarchical_body_with_palette(
        host_pc,
        &best_hc.canon_hb,
        best_m,
        best_p,
    )
    .ok()?;
    let hb_sig = format!("{:?}:{:?}", best_hc.canon_hb.nodes, best_hc.canon_hb.edges);
    let macro_def = MacroDef {
        name: format!("m4c_l2_{:012x}", fnv1a_key(&format!("{best_key}:{hb_sig}"))),
        input_arity: best_m,
        output_arity: best_p,
        wire_delay: host_pc.wire_delay,
        body: best_body,
    };

    let candidate_packings =
        select_candidate_disjoint_packings(base_cones, group_indices, best_key, &distinct_forms);
    let mut best_prop: Option<HierarchicalMacroProposal> = None;

    for packed_cones in candidate_packings {
        if telemetry.budget_exhausted {
            break;
        }
        if packed_cones.len() < 2 {
            continue;
        }

        let mut packed_hcs: Vec<&HierarchicalSeededCone> = Vec::with_capacity(packed_cones.len());
        let mut map_ok = true;
        for pc_cone in &packed_cones {
            if let Some(&idx) = group_indices.iter().find(|&&i| {
                hier_cones[i].base.host_nodes == pc_cone.host_nodes
                    && hier_cones[i].base.input_edges == pc_cone.input_edges
                    && hier_cones[i].base.output_edges == pc_cone.output_edges
            }) {
                packed_hcs.push(&hier_cones[idx]);
            } else {
                map_ok = false;
                break;
            }
        }
        if !map_ok {
            continue;
        }

        let mut bijections = Vec::with_capacity(packed_hcs.len());
        let mut reset_certificates = Vec::new();
        let mut seen_rhs_certs: BTreeSet<(String, Vec<usize>, Vec<usize>)> = BTreeSet::new();
        let mut all_proven = true;

        for hc in &packed_hcs {
            let cone = &hc.base;
            let iface = if &cone.canonical_key == best_key {
                PortBijectionSpec {
                    in_perm_rhs_to_lhs: cone.in_perm_rhs_to_canon.clone(),
                    out_perm_rhs_to_lhs: cone.out_perm_rhs_to_canon.clone(),
                }
            } else if let Some((_, join_iface)) =
                verified_pair_certs.get(&(best_key.clone(), cone.canonical_key.clone()))
            {
                let composed_in = cone
                    .in_perm_rhs_to_canon
                    .iter()
                    .map(|&ci| join_iface.in_perm_rhs_to_lhs[ci])
                    .collect();
                let composed_out = cone
                    .out_perm_rhs_to_canon
                    .iter()
                    .map(|&co| join_iface.out_perm_rhs_to_lhs[co])
                    .collect();
                PortBijectionSpec {
                    in_perm_rhs_to_lhs: composed_in,
                    out_perm_rhs_to_lhs: composed_out,
                }
            } else {
                match find_proven_bijection_budgeted(
                    &macro_def.body,
                    &cone.body,
                    config.proof_budget,
                    config.palette_transfer_enabled,
                    telemetry,
                    budget,
                ) {
                    Some((cert, found_iface)) => {
                        if seen_rhs_certs.insert((
                            cone.canonical_key.clone(),
                            found_iface.in_perm_rhs_to_lhs.clone(),
                            found_iface.out_perm_rhs_to_lhs.clone(),
                        )) {
                            reset_certificates.push(cert);
                        }
                        found_iface
                    }
                    None => {
                        all_proven = false;
                        break;
                    }
                }
            };
            if telemetry.budget_exhausted {
                break;
            }

            if seen_rhs_certs.insert((
                cone.canonical_key.clone(),
                iface.in_perm_rhs_to_lhs.clone(),
                iface.out_perm_rhs_to_lhs.clone(),
            )) {
                let Ok(lhs_r) = extract_reset_registers(&macro_def.body) else {
                    all_proven = false;
                    break;
                };
                let Ok(rhs_r) = extract_reset_registers(&cone.body) else {
                    all_proven = false;
                    break;
                };
                let pair_nodes = (macro_def.body.node_count().max(1) as u64)
                    .saturating_add(cone.body.node_count().max(1) as u64)
                    .saturating_mul(rates.proof_checker_transition_node_eval);
                let clamped_budget = match budget.remaining() {
                    Some(rem) => {
                        let max_steps =
                            usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                        if max_steps == 0 {
                            telemetry.budget_exhausted = true;
                            break;
                        }
                        config.proof_budget.clamp_step_allowance(max_steps)
                    }
                    None => config.proof_budget,
                };
                let iso_max_steps = budget.remaining().map(|rem| {
                    usize::try_from(rem / rates.proof_checker_transition_node_eval.max(1))
                        .unwrap_or(usize::MAX)
                });
                let Ok(cert) = certify_and_seal_equivalence_with_isomorphism(
                    host_pc.width,
                    host_pc.wire_delay,
                    macro_def.body.clone(),
                    cone.body.clone(),
                    iface.clone(),
                    ExplicitStateRelation {
                        lhs_reset_regs: lhs_r,
                        rhs_reset_regs: rhs_r,
                        live_pairs: vec![],
                    },
                    false,
                    clamped_budget,
                    config.palette_transfer_enabled,
                    iso_max_steps,
                ) else {
                    all_proven = false;
                    break;
                };
                telemetry.checker_steps += cert.checker_steps;
                let step_eval_cost =
                    if matches!(cert.outcome, ProofOutcome::ProvenIsomorphic { .. }) {
                        (cert.checker_steps as u64)
                            .saturating_mul(rates.proof_checker_transition_node_eval)
                    } else {
                        (cert.checker_steps as u64).saturating_mul(pair_nodes)
                    };
                telemetry.proof_checker_node_steps = telemetry
                    .proof_checker_node_steps
                    .saturating_add(step_eval_cost);
                budget.charge_actual(&mut telemetry.charged_proof_checker_evals, step_eval_cost);
                if !cert.outcome.is_proven() {
                    if matches!(cert.outcome, ProofOutcome::Unknown { .. }) {
                        telemetry.proof_unknown_count += 1;
                        if budget.remaining().is_some_and(|r| r < pair_nodes) {
                            telemetry.budget_exhausted = true;
                            break;
                        }
                    }
                    all_proven = false;
                    break;
                }
                reset_certificates.push(cert);
            }
            bijections.push(iface);
        }
        if telemetry.budget_exhausted {
            break;
        }
        if !all_proven || bijections.len() < 2 {
            continue;
        }

        let m = usize::from(macro_def.input_arity);
        let p = usize::from(macro_def.output_arity);
        let pnode_instances: Vec<HierarchicalSubgraphInstance> = packed_hcs
            .iter()
            .zip(&bijections)
            .map(|(hc, iface)| {
                let mut p_input_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); m];
                for (rhs_in, &lhs_in) in iface.in_perm_rhs_to_lhs.iter().enumerate() {
                    p_input_edges[lhs_in] = hc.p_input_edges[rhs_in];
                }
                let mut p_output_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); p];
                for (rhs_out, &lhs_out) in iface.out_perm_rhs_to_lhs.iter().enumerate() {
                    p_output_edges[lhs_out] = hc.p_output_edges[rhs_out];
                }
                HierarchicalSubgraphInstance {
                    pnodes: hc.pnodes.clone(),
                    p_input_edges,
                    p_output_edges,
                }
            })
            .collect();

        let graph_ops = (expanded_circuit
            .node_count()
            .saturating_add(expanded_circuit.edges().len()))
        .max(1) as u64;
        let extract_cost = graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval);
        if best_prop.is_some()
            && speculative_reserve_reached(
                true,
                downstream_reserve_evals,
                budget,
                extract_cost,
                telemetry,
            )
        {
            break;
        }
        if !budget.try_charge(
            &mut telemetry.charged_extraction_mdl_evals,
            extract_cost,
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        telemetry.extraction_graph_ops = telemetry.extraction_graph_ops.saturating_add(graph_ops);
        telemetry.extractions += 1;

        let Ok(PromotedHierarchicalPalette {
            pc: promoted_pc,
            new_macro_id,
            old_exp_to_new_exp,
            new_pnode_to_old_pnode,
        }) = replace_disjoint_pnodes_with_hierarchical_macro(
            host_pc,
            exp_map,
            expanded_circuit.node_count(),
            &macro_def,
            &pnode_instances,
        )
        else {
            continue;
        };
        let Ok(cost) = evaluate_hierarchical_whole_graph_cost(
            axiom_library,
            host_pc,
            &promoted_pc,
            &macro_def,
            &best_hc.canon_hb,
            split_code_tax,
        ) else {
            continue;
        };
        if !(cost.net_savings_bits > 0.0 && cost.net_savings_bits.is_finite()) {
            continue;
        }

        let replace = best_prop
            .as_ref()
            .is_none_or(|cur| cost.net_savings_bits > cur.base.structural_cost.net_savings_bits);
        if replace {
            best_prop = Some(HierarchicalMacroProposal {
                base: EGraphMacroProposal {
                    macro_name: macro_def.name.clone(),
                    macro_def: macro_def.clone(),
                    target_origins: packed_cones,
                    origin_bijections: bijections,
                    reset_certificates,
                    structural_cost: cost,
                    derivation_kind: derivation_kind.clone(),
                    derivation_trace: derivation_trace.clone(),
                    unified_form_keys: distinct_forms.iter().cloned().collect(),
                },
                hierarchical_body: best_hc.canon_hb.clone(),
                reuse_depth: best_hc.reuse_depth,
                promoted_palette_circuit: promoted_pc,
                new_macro_id,
                old_exp_to_new_exp,
                new_pnode_to_old_pnode,
            });
        }
    }
    best_prop
}
