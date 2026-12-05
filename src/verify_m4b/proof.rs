//! Independent Charter §4.3 replayable promotion archive verifier (`M4b` Phase 2).
//!
//! Never touches the e-graph explorer during [`recheck_promotion_archive`]: independently rebuilds
//! held origins from the original circuit, verifies 4-term MDL accounting on the same data and
//! scorer state, validates §4.3 loopback/fact/causal/no-shared-state invariants, invokes
//! [`check_equivalence_certificate`] from scratch, and asserts per-tick wake execution equivalence.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::metrics::{
    MacroNode, SubgraphInstance, evaluate_whole_graph_reencoding, expand_macros_to_primitives,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::proof_checker::{
    extract_subcircuit_with_crossing_edges, map_subcircuit_registers_to_host,
};
use crate::substrate::{NodeId, ScalarState, SignalSink, SignalSource};

pub use crate::structural::promotion::{
    ConsolidationTelemetry, DerivationArchiveRecord, FactStatsRecord, FourTermMdlLedger,
    HeldOriginArchive, LoopbackGateEvidence, OriginCausalRole, PromotionArchive,
    evaluate_replay_data_and_corroboration_bits,
};
pub use crate::structural::proof_checker::{
    EquivalenceLatencySpec, EquivalenceProofCertificate, ExplicitStateRelation, LiveStatePairSpec,
    PortBijectionSpec, ProofBudget, ProofOutcome, ProofPhase, check_equivalence_certificate,
};

const LEDGER_TOL_BITS: f64 = 1e-9;

/// Independent verdict produced by [`recheck_promotion_archive`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveRecheckReport {
    /// True iff EVERY independent check passed without relying on explorer claims.
    pub passed: bool,
    /// Exact failure reasons when `passed == false`.
    pub errors: Vec<String>,
    /// Recomputed `B = L_before - L_after` in bits from independent re-encoding check.
    pub recomputed_circuit_b_bits: f64,
    /// Independent proof outcomes for every certificate inside `archive.certificates`.
    pub certificate_outcomes: Vec<ProofOutcome>,
    /// Maximum per-tick output mismatch count across optional replay frames (`0` when matching).
    pub replay_output_mismatches: usize,
    /// Number of replay ticks checked independently.
    pub replay_ticks_checked: usize,
}

/// Independently verifies an archived macro promotion WITHOUT invoking or trusting the explorer.
#[must_use]
pub fn recheck_promotion_archive(
    archive: &PromotionArchive,
    budget: ProofBudget,
) -> ArchiveRecheckReport {
    let mut errors = Vec::new();
    let mut certificate_outcomes = Vec::new();
    let mut recomputed_circuit_b_bits = 0.0f64;
    let mut replay_output_mismatches = 0usize;
    let mut replay_ticks_checked = 0usize;

    // 1. Gate (i): unrefuted loopback and non-suspended comparator discipline.
    if archive.gate1_loopback.segment_loopback_disagreements != 0 {
        errors.push(format!(
            "Gate(i) failed: segment_loopback_disagreements = {}",
            archive.gate1_loopback.segment_loopback_disagreements
        ));
    }
    if archive.gate1_loopback.suspended_comparators_on_routes != 0 {
        errors.push(format!(
            "Gate(i) failed: {} suspended comparator(s) on promoted routes (suspended != agreeing)",
            archive.gate1_loopback.suspended_comparators_on_routes
        ));
    }
    if archive.gate1_loopback.active_agreeing_comparators == 0
        || archive.gate1_loopback.loopback_eval_ticks == 0
    {
        errors.push(
            "Gate(i) failed: zero active non-suspended agreeing comparator evaluations recorded"
                .to_owned(),
        );
    }

    // 2. Gate (ii): recorded fact stats (and S-B KT match when grounded).
    if archive.gate2_fact_stats.wake_buffer_frames == 0 {
        errors.push("Gate(ii) failed: zero wake buffer frames recorded".to_owned());
    }
    if archive.gate2_fact_stats.sb_kt_match_required
        && archive.gate2_fact_stats.sb_kt_match_passed != Some(true)
    {
        errors
            .push("Gate(ii) failed: S-B free-run vs wake-buffer KT match did not pass".to_owned());
    }

    // 3. Independently expand promoted PaletteCircuit and validate §2.5 invariants.
    match expand_macros_to_primitives(&archive.promoted_palette_circuit) {
        Ok(expanded) => {
            if expanded != archive.expanded_after_circuit {
                errors.push(
                    "expanded_after_circuit disagrees with expand_macros_to_primitives(promoted_palette_circuit)"
                        .to_owned(),
                );
            }
            if let Err(err) = expanded.compile() {
                errors.push(format!("expanded_after_circuit fails §2.5 compile: {err}"));
            }
        }
        Err(err) => errors.push(format!("promoted_palette_circuit expansion failed: {err}")),
    }

    // 4. Rebuild held origins from original_circuit directly, assert disjointness and no comparator overlap.
    if archive.held_origins.is_empty() {
        errors.push("held_origins must be non-empty".to_owned());
    }
    let protected_comp_nodes: BTreeSet<NodeId> = archive
        .comparator_sites_before
        .iter()
        .flat_map(|&(sub_n, eqz_n, _)| [sub_n, eqz_n])
        .collect();
    let mut used_host_nodes: BTreeSet<NodeId> = BTreeSet::new();
    let mut expected_instances: Vec<SubgraphInstance> =
        Vec::with_capacity(archive.held_origins.len());

    let orig_compiled = match archive.original_circuit.compile() {
        Ok(c) => c,
        Err(err) => {
            errors.push(format!("original_circuit failed compile: {err}"));
            return ArchiveRecheckReport {
                passed: false,
                errors,
                recomputed_circuit_b_bits,
                certificate_outcomes,
                replay_output_mismatches,
                replay_ticks_checked,
            };
        }
    };
    if archive.host_pre_promotion_regs.len() != orig_compiled.total_registers() {
        errors.push(format!(
            "host_pre_promotion_regs len {} != expected {}",
            archive.host_pre_promotion_regs.len(),
            orig_compiled.total_registers()
        ));
    }

    for (expected_idx, origin) in archive.held_origins.iter().enumerate() {
        if origin.instance_index != expected_idx {
            errors.push(format!(
                "origin instance_index {} != expected {expected_idx}",
                origin.instance_index
            ));
        }
        for &n in &origin.host_nodes {
            if protected_comp_nodes.contains(&n) {
                errors.push(format!(
                    "origin {expected_idx} touches protected comparator node {n:?}"
                ));
            }
            if !used_host_nodes.insert(n) {
                errors.push(format!(
                    "origin {expected_idx} overlaps another origin on node {n:?}"
                ));
            }
        }
        match extract_subcircuit_with_crossing_edges(
            &archive.original_circuit,
            &origin.host_nodes,
            &origin.input_edges,
            &origin.output_edges,
        ) {
            Ok((rebuilt_body, _)) => {
                if rebuilt_body != origin.orig_body {
                    errors.push(format!(
                        "origin {expected_idx} orig_body does not match original_circuit extraction"
                    ));
                }
            }
            Err(err) => errors.push(format!(
                "origin {expected_idx} extraction from original_circuit failed: {err}"
            )),
        }

        let m = usize::from(archive.macro_def.input_arity);
        let p = usize::from(archive.macro_def.output_arity);
        let mut macro_input_edges =
            vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0),); m];
        if origin.port_bijection.in_perm_rhs_to_lhs.len() != m || origin.input_edges.len() != m {
            errors.push(format!(
                "origin {expected_idx} input arity/bijection mismatch"
            ));
        } else {
            for (rhs_in, &lhs_in) in origin.port_bijection.in_perm_rhs_to_lhs.iter().enumerate() {
                if let Some(slot) = macro_input_edges.get_mut(lhs_in) {
                    *slot = origin.input_edges[rhs_in];
                }
            }
        }

        let mut macro_output_edges =
            vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0),); p];
        if origin.port_bijection.out_perm_rhs_to_lhs.len() != p || origin.output_edges.len() != p {
            errors.push(format!(
                "origin {expected_idx} output arity/bijection mismatch"
            ));
        } else {
            for (rhs_out, &lhs_out) in origin.port_bijection.out_perm_rhs_to_lhs.iter().enumerate()
            {
                if let Some(slot) = macro_output_edges.get_mut(lhs_out) {
                    *slot = origin.output_edges[rhs_out];
                }
            }
        }

        expected_instances.push(SubgraphInstance {
            nodes: origin.host_nodes.iter().copied().collect(),
            input_edges: macro_input_edges,
            output_edges: macro_output_edges,
        });
    }

    if archive.comparator_sites_before.len() != archive.comparator_sites_after.len() {
        errors.push(format!(
            "comparator count changed across promotion ({} -> {}), rejecting possible comparator drop/duplication",
            archive.comparator_sites_before.len(),
            archive.comparator_sites_after.len()
        ));
    }

    // 5. Recompute PaletteCircuit reconstruction and check distinct per-call private registers.
    if archive.palette_macro_id == 0 {
        match replace_disjoint_subgraphs_with_macro(
            &archive.original_circuit,
            &archive.macro_def,
            &expected_instances,
        ) {
            Ok(rebuilt_pc) => {
                if rebuilt_pc != archive.promoted_palette_circuit {
                    errors.push(
                        "promoted_palette_circuit disagrees with deterministic macro substitution"
                            .to_owned(),
                    );
                }
            }
            Err(err) => errors.push(format!("macro substitution reconstruction failed: {err}")),
        }
    }

    let call_indices: Vec<usize> = archive
        .promoted_palette_circuit
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(idx, node)| match node {
            MacroNode::Call { .. } => Some(idx),
            MacroNode::Primitive(_) => None,
        })
        .collect();
    if call_indices.len() != archive.per_call_private_regs.len() {
        errors.push(format!(
            "per_call_private_regs count {} != MacroNode::Call count {}",
            archive.per_call_private_regs.len(),
            call_indices.len()
        ));
    } else {
        let mut seen_call_slots = BTreeSet::new();
        for (slot_idx, regs) in &archive.per_call_private_regs {
            if !seen_call_slots.insert(*slot_idx) {
                errors.push(format!(
                    "duplicate private register state on call node {slot_idx}"
                ));
            }
            match archive.promoted_palette_circuit.nodes.get(*slot_idx) {
                Some(MacroNode::Call { macro_id }) => {
                    if let Some(def) = archive.promoted_palette_circuit.palette.get(*macro_id) {
                        if let Ok(compiled_def) = def.body.compile()
                            && regs.len() != compiled_def.total_registers()
                        {
                            errors.push(format!(
                                "call slot {slot_idx} private register length {} != {}",
                                regs.len(),
                                compiled_def.total_registers()
                            ));
                        }
                    } else {
                        errors.push(format!(
                            "call slot {slot_idx} references missing macro {macro_id}"
                        ));
                    }
                }
                _ => errors.push(format!(
                    "per_call_private_regs index {slot_idx} is not a Call"
                )),
            }
        }
    }

    // 6. Independently recompute MDL terms and check strict B > 0 & invariant data terms.
    match evaluate_whole_graph_reencoding(
        &archive.original_circuit,
        &archive.promoted_palette_circuit,
        archive.gate3_mdl_ledger.split_code_tax,
    ) {
        Ok(cost) => {
            recomputed_circuit_b_bits = cost.net_savings_bits;
            let ledger = &archive.gate3_mdl_ledger;
            if archive.palette_macro_id == 0
                && (cost.l_before_bits
                    - (ledger.l_palette_before_bits + ledger.l_circuit_given_palette_before_bits))
                    .abs()
                    > LEDGER_TOL_BITS
            {
                errors.push(format!(
                    "tampered before circuit cost: recomputed={} vs ledger={}",
                    cost.l_before_bits,
                    ledger.l_palette_before_bits + ledger.l_circuit_given_palette_before_bits
                ));
            }
            if (cost.palette_bits - ledger.l_palette_after_bits).abs() > LEDGER_TOL_BITS {
                errors.push(format!(
                    "tampered L(palette): recomputed={} vs ledger={}",
                    cost.palette_bits, ledger.l_palette_after_bits
                ));
            }
            if (cost.circuit_given_palette_bits - ledger.l_circuit_given_palette_after_bits).abs()
                > LEDGER_TOL_BITS
            {
                errors.push(format!(
                    "tampered L(circuit|palette): recomputed={} vs ledger={}",
                    cost.circuit_given_palette_bits, ledger.l_circuit_given_palette_after_bits
                ));
            }
            let expected_b = ledger.l_total_before_bits - ledger.l_total_after_bits;
            if (expected_b - ledger.savings_b_bits).abs() > LEDGER_TOL_BITS {
                errors.push(
                    "4-term ledger arithmetic inconsistency (L_before - L_after != B)".to_owned(),
                );
            }
            if !(ledger.savings_b_bits > 0.0 && ledger.savings_b_bits.is_finite()) {
                errors.push(format!(
                    "Gate(iii) failed: 4-term savings B={} <= 0",
                    ledger.savings_b_bits
                ));
            }
            if !ledger.data_terms_invariant
                || (ledger.l_facts_given_circuit_after_bits
                    - ledger.l_facts_given_circuit_before_bits)
                    .abs()
                    > LEDGER_TOL_BITS
                || (ledger.l_corroboration_given_circuit_after_bits
                    - ledger.l_corroboration_given_circuit_before_bits)
                    .abs()
                    > LEDGER_TOL_BITS
            {
                errors.push(
                    "Gate(iii) failed: substitution altered data or corroboration terms".to_owned(),
                );
            }
        }
        Err(err) => errors.push(format!("whole-graph MDL re-encoding failed: {err}")),
    }

    // 7. Independently verify every certificate AND live register correspondence.
    if archive.certificates.is_empty() {
        errors.push("archive must include at least one equivalence proof certificate".to_owned());
    }
    let mut certified_instances = BTreeSet::new();
    for (c_idx, cert) in archive.certificates.iter().enumerate() {
        if cert.lhs_body != archive.macro_def.body {
            errors.push(format!(
                "certificate {c_idx} lhs_body does not equal archived macro_def.body"
            ));
        }
        let (outcome, _, _, _) = check_equivalence_certificate(cert, budget);
        let ok = matches!(
            outcome,
            ProofOutcome::ProvenCombinational { .. } | ProofOutcome::ProvenSequential { .. }
        );
        if !ok {
            errors.push(format!(
                "certificate {c_idx} independent verification failed: {outcome:?}"
            ));
        }
        certificate_outcomes.push(outcome);

        for lp in &cert.state_relation.live_pairs {
            certified_instances.insert(lp.instance_index);
            if let Some(origin) = archive.held_origins.get(lp.instance_index) {
                match map_subcircuit_registers_to_host(
                    &origin.orig_body,
                    &archive.original_circuit,
                    &origin.host_nodes,
                ) {
                    Ok(reg_map) => {
                        let actual_host_slice: Vec<u64> = reg_map
                            .body_reg_to_host_reg
                            .iter()
                            .filter_map(|&h| archive.host_pre_promotion_regs.get(h).copied())
                            .collect();
                        if actual_host_slice != lp.rhs_live_regs {
                            errors.push(format!(
                                "certificate {c_idx} live pair instance {} rhs_live_regs {:?} != host snapshot {:?}",
                                lp.instance_index, lp.rhs_live_regs, actual_host_slice
                            ));
                        }
                    }
                    Err(err) => errors.push(format!(
                        "register mapping check failed for instance {}: {err}",
                        lp.instance_index
                    )),
                }
            } else {
                errors.push(format!(
                    "certificate {c_idx} references invalid instance_index {}",
                    lp.instance_index
                ));
            }
        }
        if cert.lhs_body.delay_count() == 0 && cert.rhs_body.delay_count() == 0 {
            for origin in &archive.held_origins {
                if origin.orig_body == cert.rhs_body {
                    certified_instances.insert(origin.instance_index);
                }
            }
        }
    }
    for origin in &archive.held_origins {
        if !certified_instances.contains(&origin.instance_index) {
            errors.push(format!(
                "origin {} lacks an independent proof certificate",
                origin.instance_index
            ));
        }
    }

    // 8. Independent per-tick replay parity between pre-promotion original circuit and expanded after circuit.
    if let Some((ref inputs_seq, _)) = archive.replay_inputs_and_facts {
        let Ok(compiled_after) = archive.expanded_after_circuit.compile() else {
            errors.push("expanded_after_circuit compile error in replay".to_owned());
            return ArchiveRecheckReport {
                passed: false,
                errors,
                recomputed_circuit_b_bits,
                certificate_outcomes,
                replay_output_mismatches,
                replay_ticks_checked,
            };
        };
        let mut s_before = ScalarState::new(&orig_compiled);
        let mut s_after = ScalarState::new(&compiled_after);
        if s_before
            .set_registers(&orig_compiled, &archive.host_pre_promotion_regs)
            .is_err()
            || s_after
                .set_registers(&compiled_after, &archive.host_post_promotion_regs)
                .is_err()
        {
            errors.push("replay register injection failed".to_owned());
        } else {
            let p = usize::from(archive.original_circuit.num_outputs());
            let mut out_b = vec![0u64; p];
            let mut out_a = vec![0u64; p];
            for inputs in inputs_seq {
                replay_ticks_checked += 1;
                if s_before.step(&orig_compiled, inputs, &mut out_b).is_err()
                    || s_after.step(&compiled_after, inputs, &mut out_a).is_err()
                {
                    errors.push("replay step failed".to_owned());
                    break;
                }
                if out_b != out_a {
                    replay_output_mismatches += 1;
                }
            }
            if replay_output_mismatches > 0 {
                errors.push(format!(
                    "replay output mismatch across {replay_output_mismatches}/{replay_ticks_checked} ticks"
                ));
            }
        }
    }

    ArchiveRecheckReport {
        passed: errors.is_empty(),
        errors,
        recomputed_circuit_b_bits,
        certificate_outcomes,
        replay_output_mismatches,
        replay_ticks_checked,
    }
}

#[cfg(test)]
#[path = "proof_tests.rs"]
mod tests;
