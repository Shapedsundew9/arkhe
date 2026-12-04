use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::{
    MacroDef, PaletteCircuit, evaluate_whole_graph_reencoding,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofBudget,
    ProofOutcome, certify_and_seal_equivalence, extract_reset_registers,
    extract_subcircuit_with_crossing_edges,
};
use crate::substrate::{Circuit, NodeId, SignalSink, SignalSource};

use super::cones::passes_markov_blanket_filter;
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
                    let Ok(cert) = certify_and_seal_equivalence(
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
                    ) else {
                        all_proven = false;
                        break;
                    };
                    telemetry.checker_steps += cert.checker_steps;
                    let step_eval_cost = (cert.checker_steps as u64).saturating_mul(pair_nodes);
                    telemetry.proof_checker_node_steps = telemetry
                        .proof_checker_node_steps
                        .saturating_add(step_eval_cost);
                    budget
                        .charge_actual(&mut telemetry.charged_proof_checker_evals, step_eval_cost);
                    if !matches!(
                        cert.outcome,
                        ProofOutcome::ProvenCombinational { .. }
                            | ProofOutcome::ProvenSequential { .. }
                    ) {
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

fn find_proven_bijection_budgeted(
    lhs: &Circuit,
    rhs: &Circuit,
    budget_cfg: ProofBudget,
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
        for op in all_permutations(p) {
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
            let iface = PortBijectionSpec {
                in_perm_rhs_to_lhs: ip.clone(),
                out_perm_rhs_to_lhs: op,
            };
            let Ok(cert) = certify_and_seal_equivalence(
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
            ) else {
                continue;
            };
            telemetry.checker_steps += cert.checker_steps;
            let eval_cost = (cert.checker_steps as u64).saturating_mul(pair_nodes);
            telemetry.proof_checker_node_steps =
                telemetry.proof_checker_node_steps.saturating_add(eval_cost);
            budget.charge_actual(&mut telemetry.charged_proof_checker_evals, eval_cost);
            match cert.outcome {
                ProofOutcome::ProvenCombinational { .. }
                | ProofOutcome::ProvenSequential { .. } => {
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

fn select_candidate_disjoint_packings(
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

fn fnv1a_key(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in s.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
