use super::mapping::*;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum ProposalCandidate<'a> {
    Level1(&'a EGraphMacroProposal),
    Level2(&'a HierarchicalMacroProposal),
}

impl<'a> ProposalCandidate<'a> {
    fn base(self) -> &'a EGraphMacroProposal {
        match self {
            Self::Level1(p) => p,
            Self::Level2(p) => &p.base,
        }
    }

    fn is_level2(self) -> bool {
        matches!(self, Self::Level2(_))
    }

    fn reuse_depth(self) -> usize {
        match self {
            Self::Level1(_) => 1,
            Self::Level2(p) => p.reuse_depth,
        }
    }
}

/// The explorers' downstream reserves of level 1 and level 2: the pre and post graph ops and
/// replay, each level's live and proof headroom, and the exclusion gate's replay of the winner
/// (`admits_promotion`), which is 0 without stored counterexamples.
pub(super) fn downstream_reserves(
    graph_and_replay: u64,
    (live, hier_live): (u64, u64),
    (pre_nodes, level2_nodes): (u64, u64),
    replay: (u64, u64),
) -> (u64, u64) {
    (
        graph_and_replay
            .saturating_add(live)
            .saturating_add(gate_replay_reserve(pre_nodes, replay)),
        graph_and_replay
            .saturating_add(hier_live)
            .saturating_add(gate_replay_reserve(level2_nodes, replay)),
    )
}

/// Upper bound of the exclusion gate's charge for a candidate of at most `nodes` nodes, from
/// `(sum cones_p * F_e, sum cones_p * F_e * n_e)` over the stored entries.
pub(super) fn gate_replay_reserve(nodes: u64, (frames, law_node_frames): (u64, u64)) -> u64 {
    nodes.saturating_mul(frames).saturating_add(law_node_frames)
}

/// Node bound of a level 2 candidate over `host`, which may exceed the host's expansion. A
/// level 1 candidate needs none: its body is the smallest form of its class by node count and the
/// replaced cones are disjoint, so it has at most `pre_nodes`. A level 2 body is the smallest by
/// palette node count `b`. With `P` host palette nodes, `len(i)` their expanded lengths,
/// `L = max(1, len)`, `E = sum max(0, len - 1)`, `C` calls and `q` replaced instances: `q b <= P`
/// (disjoint, `b` minimal), `q <= C` (each cone holds a call) and the body has at most
/// `min(b L, b + E)` nodes, hence at most `min(P L, P + (1 + C) E)` in all.
pub(super) fn level2_candidate_node_bound(host: &PaletteCircuit) -> u64 {
    let (mut longest, mut extra, mut calls) = (1u64, 0u64, 0u64);
    for node in &host.nodes {
        if let MacroNode::Call { macro_id } = *node {
            let len = host
                .palette
                .get(macro_id)
                .map_or(1, |def| def.body.node_count() as u64);
            longest = longest.max(len);
            extra = extra.saturating_add(len.saturating_sub(1));
            calls += 1;
        }
    }
    let palette_nodes = host.nodes.len() as u64;
    palette_nodes
        .saturating_mul(longest)
        .min(palette_nodes.saturating_add(calls.saturating_add(1).saturating_mul(extra)))
}

/// Budgeted Charter §4.3 evaluation exploring both Level-1 and (when active calls exist under
/// `palette_transfer_enabled`) Level-2 hierarchical macro proposals.
pub(crate) fn evaluate_charter_43_promotion_with_hierarchy_budgeted(
    editable: &EditableCircuit,
    ctx: &PromotionSegmentContext<'_>,
    telemetry: &mut ConsolidationTelemetry,
    max_consolidation_evals: Option<u64>,
) -> (Option<EvaluatedPromotion>, u64) {
    telemetry.promotion_evaluations += 1;
    let rates = ConsolidationWorkRates::canonical_v1();
    telemetry.work_rates = rates;
    let mut evals_spent = 0u64;
    let remaining_budget =
        |spent: u64| max_consolidation_evals.map(|cap| cap.saturating_sub(spent));
    let try_charge = |spent: &mut u64, delta: u64, tel: &mut ConsolidationTelemetry| -> bool {
        if let Some(cap) = max_consolidation_evals
            && spent.saturating_add(delta) > cap
        {
            tel.consolidation_budget_exhausted =
                tel.consolidation_budget_exhausted.saturating_add(1);
            return false;
        }
        *spent = spent.saturating_add(delta);
        true
    };
    let finish_none = |spent: u64, tel: &mut ConsolidationTelemetry| {
        tel.consolidation_node_evals = tel.consolidation_node_evals.saturating_add(spent);
        (None, spent)
    };

    let comparators = editable.economy().comparators();
    let total_disagreements: u64 = ctx.segment_loopback_disagreements.iter().sum();
    if total_disagreements > 0 {
        telemetry.promotions_rejected_gate1_loopback += 1;
        telemetry.promotions_rejected_observed_disagreement += 1;
        return finish_none(evals_spent, telemetry);
    }

    // Gate (i): enforce active non-suspended agreement (`suspended comparator != agreeing comparator`).
    let mut active_agreeing_comps = 0usize;
    let mut suspended_comps = 0usize;
    let mut max_active_eval_ticks = 0u64;
    for (m, _) in comparators.iter().enumerate() {
        let susp = ctx.comp_suspended_ticks.get(m).copied().unwrap_or(1);
        let act = ctx.comp_active_eval_ticks.get(m).copied().unwrap_or(0);
        let dis = ctx
            .segment_loopback_disagreements
            .get(m)
            .copied()
            .unwrap_or(0);
        if susp > 0 {
            suspended_comps += 1;
        } else if act > 0 && dis == 0 {
            active_agreeing_comps += 1;
            max_active_eval_ticks = max_active_eval_ticks.max(act);
        }
    }
    let num_in = usize::from(editable.circuit().num_inputs());
    let num_out = usize::from(editable.circuit().num_outputs());
    let comparator_free_grounded_ok = ctx.palette_transfer_enabled
        && comparators.is_empty()
        && total_disagreements == 0
        && (0..num_out).any(|p| {
            ctx.grounded_ports.get(p).copied().unwrap_or(false)
                && !ctx.voided_ports.get(p).copied().unwrap_or(false)
        });
    if active_agreeing_comps == 0 && !comparator_free_grounded_ok {
        telemetry.promotions_rejected_gate1_loopback += 1;
        telemetry.promotion_segment_no_agreement += 1;
        return finish_none(evals_spent, telemetry);
    }

    // Gate (ii): recorded wake-buffer vs sleep loopback fact stats (and S-B KT check if grounded).
    if ctx.fact_buffer.is_empty() {
        telemetry.promotions_rejected_gate2_fact_stats += 1;
        telemetry.promotion_empty_fact_buffer += 1;
        return finish_none(evals_spent, telemetry);
    }
    if ctx.sb_kt_match_required_any && ctx.sb_kt_match_passed_any != Some(true) {
        telemetry.promotions_rejected_gate2_fact_stats += 1;
        telemetry.promotion_sb_kt_mismatch_or_missing += 1;
        return finish_none(evals_spent, telemetry);
    }

    let effective_explorer_config = if ctx.palette_transfer_enabled {
        ExplorerConfig {
            palette_transfer_enabled: true,
            ..ctx.explorer_config
        }
    } else {
        ctx.explorer_config
    };

    let mut replay_inputs = Vec::with_capacity(ctx.fact_buffer.len());
    let mut replay_facts = Vec::with_capacity(ctx.fact_buffer.len());
    let mut wake_means = vec![0.0f64; num_out];
    for idx in 0..ctx.fact_buffer.len() {
        let Some(raw_in) = ctx.fact_buffer.input_for_frame(idx) else {
            telemetry.promotion_missing_replay_input += 1;
            return finish_none(evals_spent, telemetry);
        };
        let mut inp = vec![0u64; num_in];
        for (slot, &val) in inp.iter_mut().zip(raw_in) {
            *slot = editable.circuit().width().normalize(val);
        }
        let Some(raw_fact) = ctx.fact_buffer.frame_at(idx) else {
            telemetry.promotion_missing_replay_fact += 1;
            return finish_none(evals_spent, telemetry);
        };
        let mut fact = vec![0u64; num_out];
        for (p, (&val, mean_slot)) in raw_fact.iter().zip(&mut wake_means).enumerate() {
            if p < num_out {
                let norm = editable.circuit().width().normalize(val);
                fact[p] = norm;
                *mean_slot += norm as f64;
            }
        }
        replay_inputs.push(inp);
        replay_facts.push(fact);
    }
    let buf_len_f = ctx.fact_buffer.len() as f64;
    for m in &mut wake_means {
        *m /= buf_len_f;
    }
    let sleep_loopback_frames = ctx
        .free_run_preds
        .first()
        .map_or(max_active_eval_ticks as usize, Vec::len);
    let mut loopback_means = vec![0.0f64; num_out];
    for (p, preds) in ctx.free_run_preds.iter().enumerate().take(num_out) {
        if !preds.is_empty() {
            loopback_means[p] = preds.iter().sum::<u64>() as f64 / (preds.len() as f64);
        }
    }

    // Step 3: Explore bounded cones with small deterministic e-graph (`max_total_ports <= 4, max_nodes <= 12`).
    let pre_circuit = editable.circuit().clone();
    let pre_regs = editable.state().registers().to_vec();
    let existing_call_nodes: BTreeSet<NodeId> = editable
        .active_palette_runtime()
        .map(|rt| {
            let mut set = BTreeSet::new();
            let pc = editable.active_palette().expect("palette exists");
            let mut cursor = 0usize;
            for &mnode in &pc.nodes {
                match mnode {
                    MacroNode::Primitive(_) => cursor += 1,
                    MacroNode::Call { macro_id } => {
                        let blen = pc.palette[macro_id].body.node_count();
                        for k in 0..blen {
                            set.insert(NodeId((cursor + k) as u32));
                        }
                        cursor += blen;
                    }
                }
            }
            let _ = rt;
            set
        })
        .unwrap_or_default();

    let pre_graph_ops = (pre_circuit
        .node_count()
        .saturating_add(pre_circuit.edges().len()))
    .max(1) as u64;
    let pre_nodes_u64 = pre_circuit.node_count().max(1) as u64;
    let replay_est = (replay_inputs.len() as u64)
        .saturating_mul(pre_nodes_u64)
        .saturating_mul(rates.mdl_replay_node_eval);
    let comp_susp_or_voided: Vec<bool> = comparators
        .iter()
        .enumerate()
        .map(|(c_idx, comp)| {
            let susp = ctx.comp_suspended_ticks.get(c_idx).copied().unwrap_or(1);
            let tp = usize::from(comp.target_port);
            let voided = ctx.voided_ports.get(tp).copied().unwrap_or(false);
            susp > 0 || voided
        })
        .collect();
    // Deterministic Gate (iii)/(iv) downstream reserve: pre/post graph ops, pre/after 4-term replay,
    // plus live-state search and independent reset+live proof+recheck headroom (`~8 * semantic_probe_ticks * pre_nodes`).
    let live_and_proof_reserve = pre_nodes_u64
        .saturating_mul(8)
        .saturating_mul(effective_explorer_config.semantic_probe_ticks.max(1) as u64)
        .saturating_mul(rates.proof_checker_transition_node_eval);
    // DR #61 Q2 derived linear hierarchical reserve: by vertex-disjointness of packed host
    // origins (`sum(|V_i|+|E_i|) <= pre_graph_ops`), verified O(|V|+|E|) structural isomorphism
    // across live mapping, certify, and independent recheck needs at most `6 * pre_graph_ops`.
    let hier_live_and_proof_reserve = pre_graph_ops
        .saturating_mul(6)
        .saturating_mul(rates.proof_checker_transition_node_eval);
    let has_active_calls = ctx.palette_transfer_enabled
        && !editable.axiom_library().is_empty()
        && editable
            .active_palette_runtime()
            .is_some_and(|rt| !rt.call_runtimes().is_empty());
    let host_pc = has_active_calls.then(|| editable.current_palette_circuit_over_library());
    let graph_reserve = pre_graph_ops
        .saturating_mul(rates.extraction_reencoding_graph_op_eval)
        .saturating_mul(2)
        .saturating_add(replay_est.saturating_mul(2));
    let (downstream_reserve_evals, hier_downstream_reserve_evals) = downstream_reserves(
        graph_reserve,
        (live_and_proof_reserve, hier_live_and_proof_reserve),
        (
            pre_nodes_u64,
            host_pc.as_ref().map_or(0, level2_candidate_node_bound),
        ),
        (ctx.replay_cone_frames, ctx.replay_law_node_frames),
    );

    let mut any_explorer_budget_exhausted = false;
    let hier_proposals = if let Some(host_pc) = host_pc {
        let host = expand_macros_to_primitives(&host_pc)
            .map(|c| c.with_action_outputs(pre_circuit.action_output_count()));
        if host.ok().as_ref() == Some(&pre_circuit) {
            let hier_exploration = explore_level2_hierarchical_proposals_budgeted(
                editable.axiom_library(),
                &host_pc,
                &pre_circuit,
                comparators,
                ctx.split_code_tax,
                &effective_explorer_config,
                remaining_budget(evals_spent),
                rates,
                Some(&comp_susp_or_voided),
                hier_downstream_reserve_evals,
            );
            let hier_evals = hier_exploration.telemetry.charged_explorer_evals();
            evals_spent = evals_spent.saturating_add(hier_evals);
            accumulate_explorer_telemetry(&mut telemetry.explorer, &hier_exploration.telemetry);
            telemetry.cones_rejected_markov_blanket = telemetry
                .cones_rejected_markov_blanket
                .saturating_add(hier_exploration.telemetry.cones_rejected_markov_blanket);
            any_explorer_budget_exhausted |= hier_exploration.telemetry.budget_exhausted;
            hier_exploration.proposals
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let l1_proposals =
        if !any_explorer_budget_exhausted && !(has_active_calls && !hier_proposals.is_empty()) {
            let exploration = explore_h7_macro_proposals_budgeted_with_gate1(
                &pre_circuit,
                comparators,
                ctx.split_code_tax,
                &effective_explorer_config,
                remaining_budget(evals_spent),
                rates,
                Some(&comp_susp_or_voided),
                downstream_reserve_evals,
            );
            let exp_evals = exploration.telemetry.charged_explorer_evals();
            evals_spent = evals_spent.saturating_add(exp_evals);
            accumulate_explorer_telemetry(&mut telemetry.explorer, &exploration.telemetry);
            telemetry.cones_rejected_markov_blanket = telemetry
                .cones_rejected_markov_blanket
                .saturating_add(exploration.telemetry.cones_rejected_markov_blanket);
            any_explorer_budget_exhausted |= exploration.telemetry.budget_exhausted;
            exploration.proposals
        } else {
            Vec::new()
        };

    let total_proposals = l1_proposals.len() + hier_proposals.len();
    if any_explorer_budget_exhausted {
        telemetry.consolidation_budget_exhausted =
            telemetry.consolidation_budget_exhausted.saturating_add(1);
        if total_proposals == 0 {
            return finish_none(evals_spent, telemetry);
        }
    }
    telemetry.proposals_generated += total_proposals as u64;
    if total_proposals == 0 {
        telemetry.promotion_no_proposals += 1;
        return finish_none(evals_spent, telemetry);
    }

    if !try_charge(
        &mut evals_spent,
        pre_graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval),
        telemetry,
    ) {
        return finish_none(evals_spent, telemetry);
    }
    telemetry.gate_check_graph_ops = telemetry.gate_check_graph_ops.saturating_add(pre_graph_ops);

    let protected_comp_nodes: BTreeSet<NodeId> = comparators
        .iter()
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();
    let pre_comp_masks: Vec<(u64, u64)> = comparators
        .iter()
        .filter_map(|c| {
            let s0 = pre_circuit
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: c.sub_node,
                            port: 0,
                        }
                })?
                .src;
            let s1 = pre_circuit
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: c.sub_node,
                            port: 1,
                        }
                })?
                .src;
            Some((
                cone_channel_mask(&pre_circuit, s0),
                cone_channel_mask(&pre_circuit, s1),
            ))
        })
        .collect();
    if pre_comp_masks.len() != comparators.len() {
        telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
        return finish_none(evals_spent, telemetry);
    }
    let pre_out_masks: Vec<u64> = (0..num_out)
        .map(|p| {
            pre_circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(p as u16))
                .map_or(0, |e| cone_channel_mask(&pre_circuit, e.src))
        })
        .collect();

    let initial_port_scorers = editable.economy().scorers();
    let initial_comp_scorers: Vec<PointForecastScorer> =
        comparators.iter().map(|c| c.scorer.clone()).collect();
    let mut pre_replay_cache: Option<(f64, f64)> = None;

    let (l_palette_before, l_circuit_before) =
        if ctx.palette_transfer_enabled && !editable.axiom_library().is_empty() {
            match persistent_before_mdl_bits(editable, &pre_circuit, ctx.split_code_tax) {
                Ok(v) => v,
                Err(_) => {
                    telemetry.promotion_before_mdl_encoding_failed += 1;
                    return finish_none(evals_spent, telemetry);
                }
            }
        } else {
            match editable.active_palette() {
                Some(pc) => match palette_circuit_code_bits_with_tax(pc, ctx.split_code_tax) {
                    Ok(v) => v,
                    Err(_) => {
                        telemetry.promotion_before_mdl_encoding_failed += 1;
                        return finish_none(evals_spent, telemetry);
                    }
                },
                None => (
                    0.0,
                    circuit_code_bits_with_tax(&pre_circuit, 0, ctx.split_code_tax),
                ),
            }
        };

    let has_hier_candidates = !hier_proposals.is_empty();
    let mut candidates: Vec<ProposalCandidate<'_>> =
        Vec::with_capacity(l1_proposals.len() + hier_proposals.len());
    for prop in &l1_proposals {
        candidates.push(ProposalCandidate::Level1(prop));
    }
    for prop in &hier_proposals {
        candidates.push(ProposalCandidate::Level2(prop));
    }
    if has_hier_candidates {
        candidates.sort_by(|a, b| {
            b.base()
                .structural_cost
                .net_savings_bits
                .total_cmp(&a.base().structural_cost.net_savings_bits)
                .then_with(|| b.reuse_depth().cmp(&a.reuse_depth()))
                .then_with(|| a.base().macro_name.cmp(&b.base().macro_name))
        });
    }

    let existing_call_priv_by_pnode: BTreeMap<usize, Vec<u64>> =
        editable.per_call_private_registers().into_iter().collect();
    let mut best_l1: Option<EvaluatedPromotion> = None;
    let mut best_l2: Option<EvaluatedPromotion> = None;
    let mut aborted_for_budget = false;

    for cand in candidates {
        if has_hier_candidates
            && ((cand.is_level2() && best_l2.is_some()) || (!cand.is_level2() && best_l1.is_some()))
        {
            telemetry.promotion_candidates_skipped_prior_winner += 1;
            continue;
        }
        let proposal = cand.base();
        // Skip Level-1 proposals that touch an already-active Call instance's internal primitives.
        if !cand.is_level2()
            && proposal.target_origins.iter().any(|orig| {
                orig.host_nodes
                    .iter()
                    .any(|n| existing_call_nodes.contains(n))
            })
        {
            telemetry.promotion_candidates_skipped_existing_call += 1;
            continue;
        }

        telemetry.promotion_candidates_checked += 1;
        // Gate (i)/(iv): ensure no comparator on promoted routes is suspended/voided, and >= 1
        // active non-suspended comparator agrees on those promoted routes (or comparator-free
        // grounded mode under M4c), plus §3.1.7 Grounded-Cone Guard when palette_transfer_enabled.
        let mut route_touched_comp = vec![false; comparators.len()];
        let mut grounded_guard_ok = true;
        for orig in &proposal.target_origins {
            let orig_nodes_mature = !ctx.palette_transfer_enabled
                || (!orig.host_nodes.is_empty()
                    && orig.host_nodes.iter().all(|n| {
                        editable
                            .economy()
                            .nodes()
                            .get(n.index())
                            .is_some_and(|e| e.juvenile_ticks == 0)
                    }));
            if !orig_nodes_mature {
                grounded_guard_ok = false;
            }
            match orig.causal_role {
                HostConeRole::AltOnly(c_idx) => {
                    if let Some(slot) = route_touched_comp.get_mut(c_idx) {
                        *slot = true;
                    }
                    if ctx.palette_transfer_enabled {
                        let comp_ok = comparators.get(c_idx).is_some_and(|comp| {
                            let tp = usize::from(comp.target_port);
                            let g = ctx.grounded_ports.get(tp).copied().unwrap_or(false);
                            let v = ctx.voided_ports.get(tp).copied().unwrap_or(false);
                            g && !v
                                && port_is_cone_mature(
                                    &pre_circuit,
                                    editable.economy(),
                                    comp.target_port,
                                )
                        });
                        let reached_sinks = collect_forward_sinks(&pre_circuit, &orig.host_nodes);
                        let any_voided = reached_sinks.iter().any(|sink| match sink {
                            SignalSink::BoundaryOut(p) => ctx
                                .voided_ports
                                .get(usize::from(*p))
                                .copied()
                                .unwrap_or(false),
                            SignalSink::NodeIn { .. } => false,
                        });
                        if !comp_ok || any_voided {
                            grounded_guard_ok = false;
                        }
                    }
                }
                HostConeRole::PrimaryOnly | HostConeRole::InterfacePreserving => {
                    let reached_sinks = collect_forward_sinks(&pre_circuit, &orig.host_nodes);
                    for (c_idx, comp) in comparators.iter().enumerate() {
                        let touches_sub = reached_sinks.contains(&SignalSink::NodeIn {
                            node: comp.sub_node,
                            port: 0,
                        }) || reached_sinks.contains(&SignalSink::NodeIn {
                            node: comp.sub_node,
                            port: 1,
                        });
                        let touches_target_out = orig.causal_role == HostConeRole::PrimaryOnly
                            && reached_sinks.contains(&SignalSink::BoundaryOut(comp.target_port));
                        if touches_sub || touches_target_out {
                            route_touched_comp[c_idx] = true;
                        }
                    }
                    if ctx.palette_transfer_enabled {
                        let mut mature_grounded_out = 0usize;
                        let mut voided_out = 0usize;
                        for sink in &reached_sinks {
                            if let SignalSink::BoundaryOut(p) = *sink {
                                let tp = usize::from(p);
                                let voided = ctx.voided_ports.get(tp).copied().unwrap_or(false);
                                if voided {
                                    voided_out += 1;
                                    continue;
                                }
                                let grounded = ctx.grounded_ports.get(tp).copied().unwrap_or(false);
                                if grounded
                                    && port_is_cone_mature(&pre_circuit, editable.economy(), p)
                                {
                                    mature_grounded_out += 1;
                                }
                            }
                        }
                        if voided_out > 0 || mature_grounded_out == 0 {
                            grounded_guard_ok = false;
                        }
                    }
                }
            }
        }
        let mut touched_suspended_comp_count = 0usize;
        let mut touched_active_agreeing_count = 0usize;
        let mut touched_any_comp = false;
        for (c_idx, comp) in comparators.iter().enumerate() {
            if !route_touched_comp[c_idx] {
                continue;
            }
            touched_any_comp = true;
            let susp = ctx.comp_suspended_ticks.get(c_idx).copied().unwrap_or(1);
            let act = ctx.comp_active_eval_ticks.get(c_idx).copied().unwrap_or(0);
            let dis = ctx
                .segment_loopback_disagreements
                .get(c_idx)
                .copied()
                .unwrap_or(0);
            let tp = usize::from(comp.target_port);
            let voided = ctx.voided_ports.get(tp).copied().unwrap_or(false);
            if susp > 0 || voided {
                touched_suspended_comp_count += 1;
            } else if act > 0 && dis == 0 {
                touched_active_agreeing_count += 1;
            }
        }
        if (ctx.palette_transfer_enabled && !grounded_guard_ok)
            || touched_suspended_comp_count > 0
            || (!comparators.is_empty()
                && ((touched_any_comp && touched_active_agreeing_count == 0)
                    || (!touched_any_comp && suspended_comps > 0)))
        {
            telemetry.promotions_rejected_gate1_loopback += 1;
            if ctx.palette_transfer_enabled && !grounded_guard_ok {
                telemetry.promotion_candidate_ungrounded_or_immature += 1;
            }
            if touched_suspended_comp_count > 0 {
                telemetry.promotion_candidate_suspended_or_voided += 1;
            }
            if !comparators.is_empty()
                && ((touched_any_comp && touched_active_agreeing_count == 0)
                    || (!touched_any_comp && suspended_comps > 0))
            {
                telemetry.promotion_candidate_no_route_agreement += 1;
            }
            continue;
        }
        let recorded_active_agreeing_comps = if touched_any_comp {
            touched_active_agreeing_count
        } else {
            active_agreeing_comps
        };
        let recorded_suspended_comps_on_routes = if touched_any_comp {
            touched_suspended_comp_count
        } else {
            suspended_comps
        };

        // Map live wake host registers onto every origin AND find bisimilar canonical macro live states!
        let Ok(lhs_reset) = extract_reset_registers(&proposal.macro_def.body) else {
            telemetry.promotions_rejected_proof += 1;
            continue;
        };
        let is_stateful = proposal.macro_def.body.delay_count() > 0
            || proposal
                .target_origins
                .iter()
                .any(|o| o.body.delay_count() > 0)
            || (pre_circuit.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop
                && proposal
                    .target_origins
                    .iter()
                    .any(|o| o.body.edges().iter().any(|e| e.hops > 0)));

        let mut per_origin_lhs_live: Vec<Vec<u64>> =
            Vec::with_capacity(proposal.target_origins.len());
        let mut live_pairs_by_idx: Vec<(usize, Vec<u64>, Vec<u64>)> =
            Vec::with_capacity(proposal.target_origins.len());
        let mut live_map_ok = true;

        for (inst_idx, (orig, iface)) in proposal
            .target_origins
            .iter()
            .zip(&proposal.origin_bijections)
            .enumerate()
        {
            if orig
                .host_nodes
                .iter()
                .any(|n| protected_comp_nodes.contains(n))
            {
                telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
                live_map_ok = false;
                break;
            }
            let Ok(reg_map) =
                map_subcircuit_registers_to_host(&orig.body, &pre_circuit, &orig.host_nodes)
            else {
                telemetry.promotions_rejected_unmappable_state += 1;
                live_map_ok = false;
                break;
            };
            let rhs_live_regs: Vec<u64> = reg_map
                .body_reg_to_host_reg
                .iter()
                .map(|&h_r| pre_regs[h_r])
                .collect();
            let (lhs_live_opt, live_evals, live_exhausted) =
                search_compatible_live_state_for_lhs_metered_with_isomorphism(
                    &proposal.macro_def.body,
                    &orig.body,
                    iface,
                    &rhs_live_regs,
                    effective_explorer_config.proof_budget,
                    remaining_budget(evals_spent)
                        .map(|r| r / rates.live_state_search_node_eval.max(1)),
                    ctx.palette_transfer_enabled,
                );
            let live_cost = live_evals.saturating_mul(rates.live_state_search_node_eval);
            evals_spent = evals_spent.saturating_add(live_cost);
            telemetry.live_state_search_node_steps = telemetry
                .live_state_search_node_steps
                .saturating_add(live_evals);
            if live_exhausted {
                telemetry.consolidation_budget_exhausted =
                    telemetry.consolidation_budget_exhausted.saturating_add(1);
                aborted_for_budget = true;
                live_map_ok = false;
                break;
            }
            let Some(lhs_live_regs) = lhs_live_opt else {
                telemetry.promotions_rejected_unmappable_state += 1;
                live_map_ok = false;
                break;
            };
            per_origin_lhs_live.push(lhs_live_regs.clone());
            live_pairs_by_idx.push((inst_idx, lhs_live_regs, rhs_live_regs));
        }
        if aborted_for_budget {
            break;
        }
        if !live_map_ok {
            continue;
        }

        // Independently certify BOTH reset state AND ALL live states via proof_checker!
        let mut certificates = Vec::new();
        let mut proof_ok = true;
        let mut proof_budget_exhausted = false;
        for (inst_idx, ((orig, iface), (_, lhs_live, rhs_live))) in proposal
            .target_origins
            .iter()
            .zip(&proposal.origin_bijections)
            .zip(&live_pairs_by_idx)
            .enumerate()
        {
            let Ok(rhs_reset) = extract_reset_registers(&orig.body) else {
                telemetry.promotions_rejected_proof += 1;
                proof_ok = false;
                break;
            };
            let pair_nodes = (proposal.macro_def.body.node_count().max(1) as u64)
                .saturating_add(orig.body.node_count().max(1) as u64)
                .saturating_mul(rates.proof_checker_transition_node_eval);
            let clamped_proof = match remaining_budget(evals_spent) {
                Some(rem) => {
                    let max_steps = usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                    if max_steps == 0 {
                        proof_budget_exhausted = true;
                        proof_ok = false;
                        break;
                    }
                    effective_explorer_config
                        .proof_budget
                        .clamp_step_allowance(max_steps)
                }
                None => effective_explorer_config.proof_budget,
            };
            let iso_max_steps = remaining_budget(evals_spent).map(|rem| {
                usize::try_from(rem / rates.proof_checker_transition_node_eval.max(1))
                    .unwrap_or(usize::MAX)
            });
            let Ok(cert) = certify_and_seal_equivalence_with_isomorphism(
                pre_circuit.width(),
                pre_circuit.wire_delay(),
                proposal.macro_def.body.clone(),
                orig.body.clone(),
                iface.clone(),
                ExplicitStateRelation {
                    lhs_reset_regs: lhs_reset.clone(),
                    rhs_reset_regs: rhs_reset,
                    live_pairs: vec![LiveStatePairSpec {
                        instance_index: inst_idx,
                        lhs_live_regs: lhs_live.clone(),
                        rhs_live_regs: rhs_live.clone(),
                    }],
                },
                is_stateful,
                clamped_proof,
                ctx.palette_transfer_enabled,
                iso_max_steps,
            ) else {
                telemetry.promotions_rejected_proof += 1;
                proof_ok = false;
                break;
            };
            let is_iso = matches!(cert.outcome, ProofOutcome::ProvenIsomorphic { .. });
            let cert_evals = if is_iso {
                (cert.checker_steps as u64).saturating_mul(rates.proof_checker_transition_node_eval)
            } else {
                (cert.checker_steps as u64).saturating_mul(pair_nodes)
            };
            evals_spent = evals_spent.saturating_add(cert_evals);
            telemetry.explorer.checker_steps += cert.checker_steps;
            telemetry.explorer.proof_checker_node_steps = telemetry
                .explorer
                .proof_checker_node_steps
                .saturating_add(cert_evals);
            telemetry.explorer.charged_proof_checker_evals = telemetry
                .explorer
                .charged_proof_checker_evals
                .saturating_add(cert_evals);

            let recheck_unit = if is_iso {
                rates.proof_checker_transition_node_eval.max(1)
            } else {
                pair_nodes.max(1)
            };
            let clamped_recheck = match remaining_budget(evals_spent) {
                Some(rem) => {
                    let max_steps = usize::try_from(rem / recheck_unit).unwrap_or(usize::MAX);
                    if max_steps == 0 {
                        proof_budget_exhausted = true;
                        proof_ok = false;
                        break;
                    }
                    effective_explorer_config
                        .proof_budget
                        .clamp_step_allowance(max_steps)
                }
                None => effective_explorer_config.proof_budget,
            };
            let (rechecked, recheck_steps, _, _) =
                check_equivalence_certificate(&cert, clamped_recheck);
            let recheck_evals = (recheck_steps as u64).saturating_mul(recheck_unit);
            evals_spent = evals_spent.saturating_add(recheck_evals);
            telemetry.explorer.checker_steps += recheck_steps;
            telemetry.explorer.proof_checker_node_steps = telemetry
                .explorer
                .proof_checker_node_steps
                .saturating_add(recheck_evals);
            telemetry.explorer.charged_proof_checker_evals = telemetry
                .explorer
                .charged_proof_checker_evals
                .saturating_add(recheck_evals);
            match rechecked {
                ProofOutcome::ProvenCombinational { .. }
                | ProofOutcome::ProvenSequential { .. }
                | ProofOutcome::ProvenIsomorphic { .. } => {
                    certificates.push(cert);
                }
                ProofOutcome::Unknown { .. } => {
                    telemetry.promotions_rejected_proof += 1;
                    telemetry.promotions_rejected_proof_unknown += 1;
                    telemetry.explorer.proof_unknown_count += 1;
                    if remaining_budget(evals_spent).is_some_and(|r| r < recheck_unit) {
                        proof_budget_exhausted = true;
                    }
                    proof_ok = false;
                    break;
                }
                ProofOutcome::Refuted { .. } | ProofOutcome::Incompatible { .. } => {
                    telemetry.promotions_rejected_proof += 1;
                    proof_ok = false;
                    break;
                }
            }
        }
        if proof_budget_exhausted {
            telemetry.consolidation_budget_exhausted =
                telemetry.consolidation_budget_exhausted.saturating_add(1);
            aborted_for_budget = true;
            break;
        }
        if !proof_ok {
            continue;
        }

        let (promoted_pc, palette_macro_id, old_to_new_nodes, new_pnode_to_old_pnode, hier_body) =
            match cand {
                ProposalCandidate::Level1(l1_prop) => {
                    // Build SubgraphInstances with macro canonical port indices.
                    let m = usize::from(l1_prop.macro_def.input_arity);
                    let p = usize::from(l1_prop.macro_def.output_arity);
                    let instances: Vec<SubgraphInstance> = l1_prop
                        .target_origins
                        .iter()
                        .zip(&l1_prop.origin_bijections)
                        .map(|(orig, iface)| {
                            let mut input_edges =
                                vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); m];
                            for (rhs_in, &lhs_in) in iface.in_perm_rhs_to_lhs.iter().enumerate() {
                                input_edges[lhs_in] = orig.input_edges[rhs_in];
                            }
                            let mut output_edges =
                                vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); p];
                            for (rhs_out, &lhs_out) in iface.out_perm_rhs_to_lhs.iter().enumerate()
                            {
                                output_edges[lhs_out] = orig.output_edges[rhs_out];
                            }
                            SubgraphInstance {
                                nodes: orig.host_nodes.iter().copied().collect(),
                                input_edges,
                                output_edges,
                            }
                        })
                        .collect();

                    match build_promoted_palette_and_mapping(
                        editable.active_palette(),
                        &pre_circuit,
                        &l1_prop.macro_def,
                        &instances,
                    ) {
                        Ok(mapped) => (
                            mapped.pc,
                            mapped.macro_id,
                            mapped.old_exp_to_new_exp,
                            mapped.new_pnode_to_old_pnode,
                            None,
                        ),
                        Err(_) => {
                            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
                            continue;
                        }
                    }
                }
                ProposalCandidate::Level2(l2_prop) => {
                    if verify_palette_circuit_disjoint_call_registers(
                        &l2_prop.promoted_palette_circuit,
                    )
                    .is_err()
                    {
                        telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
                        continue;
                    }
                    (
                        l2_prop.promoted_palette_circuit.clone(),
                        l2_prop.new_macro_id,
                        l2_prop.old_exp_to_new_exp.clone(),
                        l2_prop.new_pnode_to_old_pnode.clone(),
                        Some(l2_prop.hierarchical_body.clone()),
                    )
                }
            };

        let Ok(expanded_after) = expand_macros_to_primitives(&promoted_pc) else {
            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
            continue;
        };
        let expanded_after = expanded_after.with_action_outputs(pre_circuit.action_output_count());
        let Ok(compiled_after) = expanded_after.compile() else {
            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
            continue;
        };

        // Verify Gate (iv): comparator nodes survive 1:1, causal channel masks invariant, no dup-corr.
        let mut comps_after_sites = Vec::with_capacity(comparators.len());
        let mut comp_sites_before = Vec::with_capacity(comparators.len());
        let mut comp_sites_after_tuples = Vec::with_capacity(comparators.len());
        let mut gate4_ok = true;
        for (c_idx, comp) in comparators.iter().enumerate() {
            comp_sites_before.push((comp.sub_node, comp.eqz_node, comp.target_port));
            let Some(new_sub) = old_to_new_nodes[comp.sub_node.index()] else {
                gate4_ok = false;
                break;
            };
            let Some(new_eqz) = old_to_new_nodes[comp.eqz_node.index()] else {
                gate4_ok = false;
                break;
            };
            let Some(s0) = expanded_after
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: new_sub,
                            port: 0,
                        }
                })
                .map(|e| e.src)
            else {
                gate4_ok = false;
                break;
            };
            let Some(s1) = expanded_after
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: new_sub,
                            port: 1,
                        }
                })
                .map(|e| e.src)
            else {
                gate4_ok = false;
                break;
            };
            let post_masks = (
                cone_channel_mask(&expanded_after, s0),
                cone_channel_mask(&expanded_after, s1),
            );
            if post_masks != pre_comp_masks[c_idx] {
                gate4_ok = false;
                break;
            }
            let mut remapped_comp = comp.clone();
            remapped_comp.sub_node = new_sub;
            remapped_comp.eqz_node = new_eqz;
            comps_after_sites.push(remapped_comp);
            comp_sites_after_tuples.push((new_sub, new_eqz, comp.target_port));
        }
        if !gate4_ok {
            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
            continue;
        }
        for (out_p, &pre_mask) in pre_out_masks.iter().enumerate() {
            let post_mask = expanded_after
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(out_p as u16))
                .map_or(0, |e| cone_channel_mask(&expanded_after, e.src));
            if post_mask != pre_mask {
                gate4_ok = false;
                break;
            }
        }
        if !gate4_ok {
            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
            continue;
        }

        // Populate post_promo_regs cleanly for surviving nodes + per-call verified private registers.
        let Ok(compiled_before) = pre_circuit.compile() else {
            telemetry.promotions_rejected_host_compile += 1;
            continue;
        };
        let reg_map = register_mapping(
            &pre_circuit,
            &expanded_after,
            &compiled_before,
            &compiled_after,
            &old_to_new_nodes,
        );
        let mut post_promo_regs = ScalarState::new(&compiled_after).registers().to_vec();
        for (old_r, mapped) in reg_map.iter().enumerate() {
            if let Some(new_r) = mapped {
                post_promo_regs[*new_r] = pre_regs[old_r];
            }
        }

        // Inject each new Call's verified private registers into `post_promo_regs` + inspect isolation.
        // Surviving Calls are mapped strictly by `new_pnode_to_old_pnode` (`old_p_idx`, never a blind cursor).
        let mut per_call_private_regs = Vec::new();
        let mut new_calls = Vec::new();
        let mut exp_cursor = 0usize;
        let mut new_call_cursor = 0usize;

        for (p_idx, &mnode) in promoted_pc.nodes.iter().enumerate() {
            match mnode {
                MacroNode::Primitive(_) => {
                    exp_cursor += 1;
                }
                MacroNode::Call { macro_id } => {
                    let body = &promoted_pc.palette[macro_id].body;
                    let body_len = body.node_count();
                    let exp_nodes: Vec<NodeId> = (exp_cursor..(exp_cursor + body_len))
                        .map(|k| NodeId(k as u32))
                        .collect();
                    exp_cursor += body_len;

                    let Ok(call_reg_map) =
                        map_subcircuit_registers_to_host(body, &expanded_after, &exp_nodes)
                    else {
                        gate4_ok = false;
                        break;
                    };
                    let priv_regs = if let Some(old_p_idx) =
                        new_pnode_to_old_pnode.get(p_idx).copied().flatten()
                    {
                        let Some(regs) = existing_call_priv_by_pnode.get(&old_p_idx) else {
                            gate4_ok = false;
                            break;
                        };
                        regs.clone()
                    } else {
                        if macro_id != palette_macro_id {
                            gate4_ok = false;
                            break;
                        }
                        let Some(regs) = per_origin_lhs_live.get(new_call_cursor) else {
                            gate4_ok = false;
                            break;
                        };
                        let Some(origin) = proposal.target_origins.get(new_call_cursor) else {
                            gate4_ok = false;
                            break;
                        };
                        new_calls.push(PromotedCall {
                            members: exp_nodes.clone(),
                            replaced: origin.host_nodes.clone(),
                        });
                        new_call_cursor += 1;
                        regs.clone()
                    };
                    if priv_regs.len() != call_reg_map.body_reg_to_host_reg.len() {
                        gate4_ok = false;
                        break;
                    }
                    for (&dst_reg_idx, &val) in
                        call_reg_map.body_reg_to_host_reg.iter().zip(&priv_regs)
                    {
                        post_promo_regs[dst_reg_idx] = val;
                    }
                    per_call_private_regs.push((p_idx, priv_regs));
                }
            }
        }
        if new_call_cursor != per_origin_lhs_live.len() {
            gate4_ok = false;
        }
        if !gate4_ok {
            telemetry.promotions_rejected_gate4_causal_or_shared_state += 1;
            continue;
        }

        // Gate (iii): 4-term epistemic MDL strictly positive & invariant data/corroboration terms.
        let post_graph_ops = (expanded_after
            .node_count()
            .saturating_add(expanded_after.edges().len()))
        .max(1) as u64;
        if !try_charge(
            &mut evals_spent,
            post_graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval),
            telemetry,
        ) {
            aborted_for_budget = true;
            break;
        }
        telemetry.gate_check_graph_ops = telemetry
            .gate_check_graph_ops
            .saturating_add(post_graph_ops);

        let Ok((l_palette_after, l_circuit_after)) = (if let Some(ref hb) = hier_body {
            persistent_after_hierarchical_mdl_bits(
                editable,
                &promoted_pc,
                &proposal.macro_def,
                hb,
                ctx.split_code_tax,
                ctx.promotion_tick,
            )
        } else if ctx.palette_transfer_enabled && !editable.axiom_library().is_empty() {
            persistent_after_mdl_bits(
                editable,
                &promoted_pc,
                ctx.split_code_tax,
                ctx.promotion_tick,
            )
        } else {
            palette_circuit_code_bits_with_tax(&promoted_pc, ctx.split_code_tax)
                .map_err(|e| format!("{e}"))
        }) else {
            telemetry.promotions_rejected_gate3_nonpositive_b += 1;
            telemetry.promotions_rejected_mdl_encoding += 1;
            continue;
        };
        let (l_facts_before, l_corr_before) = if let Some(cached) = pre_replay_cache {
            cached
        } else {
            let pre_replay_steps =
                (replay_inputs.len() as u64).saturating_mul(pre_circuit.node_count().max(1) as u64);
            if !try_charge(
                &mut evals_spent,
                pre_replay_steps.saturating_mul(rates.mdl_replay_node_eval),
                telemetry,
            ) {
                aborted_for_budget = true;
                break;
            }
            telemetry.mdl_replay_node_steps = telemetry
                .mdl_replay_node_steps
                .saturating_add(pre_replay_steps);
            let computed = evaluate_replay_data_and_corroboration_bits(
                &pre_circuit,
                &pre_regs,
                comparators,
                initial_port_scorers,
                &initial_comp_scorers,
                ctx.reward_mode,
                &replay_inputs,
                &replay_facts,
            );
            pre_replay_cache = Some(computed);
            computed
        };
        let after_replay_steps =
            (replay_inputs.len() as u64).saturating_mul(expanded_after.node_count().max(1) as u64);
        if !try_charge(
            &mut evals_spent,
            after_replay_steps.saturating_mul(rates.mdl_replay_node_eval),
            telemetry,
        ) {
            aborted_for_budget = true;
            break;
        }
        telemetry.mdl_replay_node_steps = telemetry
            .mdl_replay_node_steps
            .saturating_add(after_replay_steps);

        let (l_facts_after, l_corr_after) = evaluate_replay_data_and_corroboration_bits(
            &expanded_after,
            &post_promo_regs,
            &comps_after_sites,
            initial_port_scorers,
            &initial_comp_scorers,
            ctx.reward_mode,
            &replay_inputs,
            &replay_facts,
        );
        let ledger = FourTermMdlLedger::from_components(
            ctx.split_code_tax,
            l_palette_before,
            l_circuit_before,
            l_facts_before,
            l_corr_before,
            l_palette_after,
            l_circuit_after,
            l_facts_after,
            l_corr_after,
        );
        if !ledger.data_terms_invariant {
            telemetry.promotions_rejected_gate3_data_invariant += 1;
            continue;
        }
        if !(ledger.savings_b_bits > 0.0 && ledger.savings_b_bits.is_finite()) {
            telemetry.promotions_rejected_gate3_nonpositive_b += 1;
            if !ledger.savings_b_bits.is_finite() {
                telemetry.promotions_rejected_nonfinite_mdl += 1;
            }
            continue;
        }

        let held_origins: Vec<HeldOriginArchive> = proposal
            .target_origins
            .iter()
            .zip(&proposal.origin_bijections)
            .enumerate()
            .map(|(instance_index, (orig, iface))| HeldOriginArchive {
                instance_index,
                host_nodes: orig.host_nodes.clone(),
                input_edges: orig.input_edges.clone(),
                output_edges: orig.output_edges.clone(),
                port_bijection: iface.clone(),
                orig_body: orig.body.clone(),
                causal_role: orig.causal_role.into(),
            })
            .collect();

        let archive = PromotionArchive {
            schema_version: 1,
            provenance_label: ctx.provenance_label.to_owned(),
            promotion_tick: ctx.promotion_tick,
            original_circuit: pre_circuit.clone(),
            comparator_sites_before: comp_sites_before,
            comparator_sites_after: comp_sites_after_tuples,
            macro_def: proposal.macro_def.clone(),
            palette_macro_id,
            held_origins,
            derivation: DerivationArchiveRecord {
                kind: match proposal.derivation_kind {
                    ExplorerDerivationKind::MultiStepRewrite => "MultiStepRewrite".to_owned(),
                    ExplorerDerivationKind::SemanticSignatureJoin => {
                        "SemanticSignatureJoin".to_owned()
                    }
                    ExplorerDerivationKind::ClassARepeat => "ClassARepeat".to_owned(),
                },
                axiom_set_version: AXIOM_SET_VERSION.to_owned(),
                derivation_trace: proposal.derivation_trace.clone(),
                canonical_key: proposal.macro_name.clone(),
            },
            promoted_palette_circuit: promoted_pc,
            expanded_after_circuit: expanded_after,
            certificates,
            host_pre_promotion_regs: pre_regs.clone(),
            host_post_promotion_regs: post_promo_regs.clone(),
            per_call_private_regs,
            gate1_loopback: LoopbackGateEvidence {
                segment_loopback_disagreements: total_disagreements,
                active_agreeing_comparators: recorded_active_agreeing_comps,
                suspended_comparators_on_routes: recorded_suspended_comps_on_routes,
                loopback_eval_ticks: max_active_eval_ticks,
            },
            gate2_fact_stats: FactStatsRecord {
                wake_buffer_frames: ctx.fact_buffer.len(),
                wake_buffer_fact_means: wake_means.clone(),
                sleep_loopback_frames,
                sleep_loopback_fact_means: loopback_means.clone(),
                sb_kt_match_required: ctx.sb_kt_match_required_any,
                sb_kt_match_passed: ctx.sb_kt_match_passed_any,
            },
            gate3_mdl_ledger: ledger,
            replay_inputs_and_facts: Some((replay_inputs.clone(), replay_facts.clone())),
        };

        let evaluated = EvaluatedPromotion {
            archive,
            old_to_new_nodes,
            post_promo_regs,
            hierarchical_body: hier_body,
            new_calls,
        };
        if !has_hier_candidates {
            telemetry.promotion_evaluations_accepted += 1;
            telemetry.promotions_committed += 1;
            telemetry.consolidation_node_evals = telemetry
                .consolidation_node_evals
                .saturating_add(evals_spent);
            return (Some(evaluated), evals_spent);
        }
        if cand.is_level2() {
            best_l2 = Some(evaluated);
        } else {
            best_l1 = Some(evaluated);
        }
        if best_l1.is_some() && best_l2.is_some() {
            break;
        }
    }

    let winner = match (best_l2, best_l1) {
        (Some(l2), Some(l1)) => {
            if l2.archive.gate3_mdl_ledger.savings_b_bits
                >= l1.archive.gate3_mdl_ledger.savings_b_bits
            {
                l2
            } else {
                l1
            }
        }
        (Some(l2), None) => l2,
        (None, Some(l1)) => l1,
        (None, None) => {
            let _ = aborted_for_budget;
            return finish_none(evals_spent, telemetry);
        }
    };
    telemetry.promotion_evaluations_accepted += 1;
    telemetry.promotions_committed += 1;
    telemetry.consolidation_node_evals = telemetry
        .consolidation_node_evals
        .saturating_add(evals_spent);
    (Some(winner), evals_spent)
}
