use super::*;

fn rank_stage3_candidates(candidates: &mut Vec<EvaluatedStage3Pre>) {
    // Total strict MDL ordering within each tier: lower J (`L(C) + facts_code_bits`), then error count, alt mask, nodes.
    let cmp_within_tier = |a: &EvaluatedStage3Pre, b: &EvaluatedStage3Pre| {
        a.j_cand
            .total_cmp(&b.j_cand)
            .then_with(|| a.e_alt_diag.cmp(&b.e_alt_diag))
            .then_with(|| a.alt_channel_mask.cmp(&b.alt_channel_mask))
            .then_with(|| a.staged.node_count().cmp(&b.staged.node_count()))
    };
    let mut exact_tier1 = Vec::new();
    let mut inexact_tier1 = Vec::new();
    let mut tier2 = Vec::new();
    for cand in candidates.drain(..) {
        if cand.tier == 1 && cand.e_alt_diag == 0 {
            exact_tier1.push(cand);
        } else if cand.tier == 1 {
            inexact_tier1.push(cand);
        } else {
            tier2.push(cand);
        }
    }
    exact_tier1.sort_by(cmp_within_tier);
    inexact_tier1.sort_by(cmp_within_tier);
    tier2.sort_by(cmp_within_tier);

    // Tier 1 exact (`e_alt == 0`) always has strictly highest priority; otherwise compare best
    // remaining Tier 1 vs best Tier 2 using `j_cand` (with MDL tie-break favoring Tier 1).
    candidates.extend(exact_tier1);
    let tier1_head_beats_tier2 = match (inexact_tier1.first(), tier2.first()) {
        (Some(t1), Some(t2)) => t1.j_cand <= t2.j_cand + MDL_TIE_BREAK_EPS,
        (Some(_), None) => true,
        _ => false,
    };
    if tier1_head_beats_tier2 {
        if let Some(head) = (!inexact_tier1.is_empty()).then(|| inexact_tier1.remove(0)) {
            candidates.push(head);
        }
    } else if !tier2.is_empty() {
        candidates.push(tier2.remove(0));
    }
    let mut rest: Vec<EvaluatedStage3Pre> = inexact_tier1.into_iter().chain(tier2).collect();
    rest.sort_by(|a, b| cmp_within_tier(a, b).then_with(|| a.tier.cmp(&b.tier)));
    candidates.extend(rest);
}

/// Checks whether an existing autonomous delay-ring comparator branch (`comp.alt_channel_mask == 0`
/// with cyclic support) strictly beats a noisy reactive primary driver on `out_port` over the
/// current structure epoch's replay span, allowing Stage 2 to promote the ring via handoff without
/// duplicating autonomous cycles or breaking existing comparators.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_comparator_ring_promotion_audited(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<(usize, usize, f64)> {
    let circuit = editable.circuit();
    let has_port_driver = circuit
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    if !has_port_driver || !port_uses_boundary_in(circuit, out_port) {
        return None;
    }

    let comparators = editable.economy().comparators();
    let candidate_indices: Vec<usize> = comparators
        .iter()
        .enumerate()
        .filter_map(|(idx, comp)| {
            if comp.target_port != out_port || comp.alt_channel_mask != 0 {
                return None;
            }
            let alt_src = circuit
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: comp.sub_node,
                            port: 1,
                        }
                })
                .map(|e| e.src)?;
            source_has_cycle(circuit, alt_src).then_some(idx)
        })
        .collect();
    if candidate_indices.is_empty() {
        return None;
    }

    let w_diag = growth_config.diagnostic_window.max(1);
    let epoch = editable.structure_epoch();
    let start_idx = (0..obs_window.len()).find(|&idx| {
        obs_window
            .state_snapshot_at(idx)
            .is_some_and(|(snap_epoch, _)| snap_epoch == epoch)
    })?;
    let w_replay = obs_window.len().saturating_sub(start_idx);
    if w_replay < w_diag {
        return None;
    }
    let (_, snap_regs) = obs_window.state_snapshot_at(start_idx)?;
    let eval_diag_start = obs_window.len() - w_diag;

    if !budget.try_consume(w_replay as u64) {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        return None;
    }

    let width = circuit.width();
    let num_outputs = usize::from(editable.compiled().num_outputs());
    let out_idx = usize::from(out_port);
    let driven_ports: Vec<bool> = (0..num_outputs)
        .map(|q| {
            let port_u16 = u16::try_from(q).expect("output port fits in u16");
            circuit
                .edges()
                .iter()
                .any(|edge| edge.dst == SignalSink::BoundaryOut(port_u16))
        })
        .collect();

    let mut curr_state = ScalarState::new(editable.compiled());
    if curr_state
        .set_registers(editable.compiled(), snap_regs)
        .is_err()
    {
        return None;
    }
    let mut curr_pred = vec![0u64; num_outputs];
    let mut e_curr = 0usize;
    let mut e_curr_diag = 0usize;
    let mut e_curr_by_port = vec![0usize; num_outputs];
    let mut e_comp_curr = vec![0usize; comparators.len()];
    let mut curr_scorer = PointForecastScorer::new(width, economy_config.null_model);
    let mut flux_curr = 0.0;

    let curr_nodes = circuit.node_count() as u64;
    for (i, frame) in obs_window.frames().iter().enumerate().skip(start_idx) {
        let input = if i == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[i - 1]
        };
        if !audit.try_reserve_replay(curr_nodes) {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            return None;
        }
        if curr_state
            .step(editable.compiled(), input, &mut curr_pred)
            .is_err()
        {
            return None;
        }
        let p_curr = curr_pred[out_idx];
        let p_truth = frame[out_idx];
        if p_curr != p_truth {
            e_curr += 1;
            if i >= eval_diag_start {
                e_curr_diag += 1;
            }
        }
        for (q, e_port) in e_curr_by_port.iter_mut().enumerate() {
            if driven_ports[q] && curr_pred[q] != frame[q] {
                *e_port += 1;
            }
        }
        let wires = curr_state.wire_values();
        for (m, comp) in comparators.iter().enumerate() {
            let sub_in = &editable.compiled().node_input_wires()[comp.sub_node.index()];
            if sub_in.len() >= 2
                && width.normalize(wires[sub_in[0]]) != width.normalize(wires[sub_in[1]])
            {
                e_comp_curr[m] += 1;
            }
        }
        flux_curr += score_with_reward_mode(
            &mut curr_scorer,
            economy_config.reward_mode,
            width,
            p_curr,
            p_truth,
        );
    }

    if e_curr_diag == 0 {
        return None;
    }

    let l_curr = circuit_code_bits_with_tax(circuit, 0, economy_config.split_code_tax);
    let j_curr = l_curr + facts_code_bits(width, w_replay as u64, e_curr as u64);
    let max_nodes = effective_max_nodes(circuit.num_inputs(), growth_config);
    let target_port_subs: Vec<NodeId> = comparators
        .iter()
        .filter(|c| c.target_port == out_port)
        .map(|c| c.sub_node)
        .collect();
    let pre_n = circuit.node_count();
    let identity_map: Vec<Option<NodeId>> = (0..pre_n).map(|i| Some(NodeId(i as u32))).collect();

    let mut best: Option<(usize, usize, f64, f64)> = None;
    for comp_idx in candidate_indices {
        let comp = &comparators[comp_idx];
        let mut swapped = circuit.clone();
        if !swap_comparator_driver(&mut swapped, out_port, comp.sub_node, &target_port_subs) {
            continue;
        }
        if swapped.node_count() > max_nodes {
            telemetry.sprout_blocked_max_nodes += 1;
            continue;
        }
        let Ok(swapped_compiled) = swapped.compile() else {
            continue;
        };
        if !budget.try_consume(w_replay as u64) {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
            break;
        }

        let reg_map = register_mapping(
            circuit,
            &swapped,
            editable.compiled(),
            &swapped_compiled,
            &identity_map,
        );
        let mut cand_state = ScalarState::new(&swapped_compiled);
        let mut cand_regs = cand_state.registers().to_vec();
        for (old_r, new_r) in reg_map.iter().enumerate() {
            if let Some(nr) = new_r
                && old_r < snap_regs.len()
            {
                cand_regs[*nr] = snap_regs[old_r];
            }
        }
        if cand_state
            .set_registers(&swapped_compiled, &cand_regs)
            .is_err()
        {
            continue;
        }

        let mut cand_pred = vec![0u64; num_outputs];
        let mut e_cand = 0usize;
        let mut e_cand_diag = 0usize;
        let mut e_cand_by_port = vec![0usize; num_outputs];
        let mut e_comp_cand = vec![0usize; comparators.len()];
        let mut cand_scorer = PointForecastScorer::new(width, economy_config.null_model);
        let mut flux_cand = 0.0;
        let mut ok = true;

        let swapped_nodes = swapped.node_count() as u64;
        for (i, frame) in obs_window.frames().iter().enumerate().skip(start_idx) {
            let input = if i == 0 {
                obs_window.prior_frame()
            } else {
                &obs_window.frames()[i - 1]
            };
            if !audit.try_reserve_replay(swapped_nodes) {
                telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                ok = false;
                break;
            }
            if cand_state
                .step(&swapped_compiled, input, &mut cand_pred)
                .is_err()
            {
                ok = false;
                break;
            }
            let p_cand = cand_pred[out_idx];
            if p_cand != frame[out_idx] {
                e_cand += 1;
                if i >= eval_diag_start {
                    e_cand_diag += 1;
                }
            }
            for (q, e_port) in e_cand_by_port.iter_mut().enumerate() {
                if driven_ports[q] && cand_pred[q] != frame[q] {
                    *e_port += 1;
                    if q != out_idx && *e_port > e_curr_by_port[q] {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            let wires = cand_state.wire_values();
            for (m, c) in comparators.iter().enumerate() {
                let sub_in = &swapped_compiled.node_input_wires()[c.sub_node.index()];
                if sub_in.len() >= 2
                    && width.normalize(wires[sub_in[0]]) != width.normalize(wires[sub_in[1]])
                {
                    e_comp_cand[m] += 1;
                    if e_comp_cand[m] > e_comp_curr[m] {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            flux_cand += score_with_reward_mode(
                &mut cand_scorer,
                economy_config.reward_mode,
                width,
                p_cand,
                frame[out_idx],
            );
        }

        if !ok || e_cand >= e_curr || flux_cand <= flux_curr {
            continue;
        }
        if swapped.node_count() > pre_n && e_cand + growth_config.min_match_gain > e_curr {
            continue;
        }
        let l_cand = circuit_code_bits_with_tax(&swapped, 0, economy_config.split_code_tax);
        let j_cand = l_cand + facts_code_bits(width, w_replay as u64, e_cand as u64);
        if j_cand >= j_curr {
            continue;
        }

        let delta_flux = flux_cand - flux_curr;
        let rank_scale = sprout_rank_scale(swapped.num_inputs(), w_diag, economy_config);
        let j_cand_diag =
            l_cand + rank_scale * facts_code_bits(width, w_diag as u64, e_cand_diag as u64);

        let is_better = match best {
            None => true,
            Some((_, _, prev_j, prev_flux)) => {
                is_better_mdl(j_cand_diag, delta_flux, prev_j, prev_flux)
            }
        };
        if is_better {
            best = Some((comp_idx, e_cand_diag, j_cand_diag, delta_flux));
        }
    }

    best.map(|(idx, e_diag, j_diag, _)| (idx, e_diag, j_diag))
}

/// Searches for a causal-disjoint Stage 3 backup derivation and comparator (`M2B-D2`).
#[allow(clippy::too_many_arguments)]
pub fn propose_redundancy_sprout(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
) -> Result<Option<RedundancySproutProposal>, GrowthError> {
    propose_redundancy_sprout_audited(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        telemetry,
        &mut GrowthEvalAudit::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_redundancy_sprout_audited(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Result<Option<RedundancySproutProposal>, GrowthError> {
    if !growth_config.redundancy_sprouting || !growth_config.is_valid() {
        return Ok(None);
    }
    let circuit = editable.circuit();
    let out_idx = usize::from(out_port);
    let Some(prim_edge) = circuit
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(out_port))
    else {
        return Ok(None);
    };
    if diag.len() < growth_config.diagnostic_window {
        return Ok(None);
    }

    let comparator_subs: Vec<NodeId> = editable
        .economy()
        .comparators()
        .iter()
        .filter(|c| c.target_port == out_port)
        .map(|c| c.sub_node)
        .collect();
    let mut comparator_all_nodes = BTreeSet::new();
    for c in editable.economy().comparators() {
        comparator_all_nodes.insert(c.sub_node);
        comparator_all_nodes.insert(c.eqz_node);
    }
    let root_sinks = port_comparator_root_sinks(circuit, out_port, &comparator_subs);
    let excl = derivation_cone_info(circuit, &root_sinks);
    let primary_channel_mask = cone_channel_mask(circuit, prim_edge.src);

    let baseline = replay_current_baseline(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        false,
        audit,
    );
    if audit.budget_cap_hit {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        return Ok(None);
    }
    let truth_slice: Vec<u64> = diag.truth.iter().map(|f| f[out_idx]).collect();
    let modal_counts = {
        let mut counts = BTreeMap::<u64, usize>::new();
        for &v in &truth_slice {
            *counts.entry(circuit.width().normalize(v)).or_insert(0) += 1;
        }
        counts.values().copied().max().unwrap_or(0)
    };
    let e_null_diag = truth_slice.len().saturating_sub(modal_counts);

    let mut candidates: Vec<EvaluatedStage3Pre> = Vec::new();
    let mut budget_hit = false;
    let mut blocked_by_max_nodes = 0usize;

    // 1. Autonomous delay-ring backup iff `!HasAutonomousCycle(p)` (Tier 1 vs reactive primary).
    if !excl.has_autonomous_cycle && circuit.wire_delay() == WireDelayMode::Combinational {
        let w_replay = obs_window.len();
        let w_diag = growth_config.diagnostic_window.max(1);
        let eval_start = w_replay.saturating_sub(w_diag);
        let start_tick = obs_window.start_tick() as usize;
        for p in growth_config.min_ring_period..=growth_config.max_ring_period {
            let mut phase_counts = vec![BTreeMap::<u64, usize>::new(); p];
            for (t, frame) in obs_window.frames().iter().enumerate() {
                let sym = circuit.width().normalize(frame[out_idx]);
                let phase = (start_tick + t) % p;
                *phase_counts[phase].entry(sym).or_insert(0) += 1;
            }
            let mut mu = Vec::with_capacity(p);
            let mut ring_e = 0usize;
            for pc in &phase_counts {
                let (best_sym, _) = pc
                    .iter()
                    .max_by(|(s_a, c_a), (s_b, c_b)| c_a.cmp(c_b).then_with(|| s_b.cmp(s_a)))
                    .map(|(&s, &c)| (s, c))
                    .unwrap_or((0, 0));
                mu.push(best_sym);
            }
            for (t, frame) in obs_window.frames().iter().enumerate().skip(eval_start) {
                let phase = (start_tick + t) % p;
                if circuit.width().normalize(frame[out_idx]) != mu[phase] {
                    ring_e += 1;
                }
            }
            if ring_e + growth_config.min_match_gain > e_null_diag {
                continue;
            }
            let mut staged = circuit.clone();
            let (delays, _split, ring_src) = build_autonomous_ring_source(&mut staged, p, &mu);
            if let Some(spliced) = splice_comparator_onto_port(&mut staged, out_port, ring_src) {
                match evaluate_stage3_candidate_pre(
                    editable,
                    obs_window,
                    growth_config,
                    economy_config,
                    budget,
                    out_port,
                    primary_channel_mask,
                    &excl,
                    &baseline,
                    e_null_diag,
                    staged,
                    spliced,
                    ring_src,
                    Some((p, mu, delays)),
                    &mut blocked_by_max_nodes,
                    telemetry,
                    audit,
                ) {
                    Some(Ok(eval)) => candidates.push(eval),
                    Some(Err(())) => {
                        budget_hit = true;
                        break;
                    }
                    None => {}
                }
            }
        }
    }

    // 2. Reactive causal-disjoint search over progressive lag bands (multi-channel deepening mirrors Stage 2).
    if !budget_hit && budget.remaining() > 0 {
        let mut bands = Vec::new();
        let max_lag = growth_config.max_reactive_lag;
        bands.push((1u8, max_lag));
        let deepen_max = growth_config.deepening_max_lag.max(max_lag);
        if circuit.num_outputs() > 1 && deepen_max > max_lag {
            let mut prev = max_lag;
            for &cap in &[6u8, 12u8, deepen_max] {
                let c_cap = cap.min(deepen_max);
                if c_cap > prev {
                    bands.push((prev + 1, c_cap));
                    prev = c_cap;
                }
            }
        }

        'band_loop: for (min_tau, max_tau) in bands {
            if budget.remaining() == 0 {
                break;
            }
            let masked_pool = build_masked_stage3_pool(
                editable,
                obs_window,
                diag,
                out_port,
                max_tau,
                &excl,
                &comparator_all_nodes,
            );
            if masked_pool.is_empty() {
                continue;
            }
            let tier1_pool: Vec<ResidualFeature> = masked_pool
                .iter()
                .filter(|f| {
                    SourceFeature::parse(&f.name)
                        .and_then(|sf| feature_channel_mask(&sf, circuit))
                        .is_some_and(|m| (m & primary_channel_mask) == 0)
                })
                .cloned()
                .collect();

            let mut pools: Vec<&[ResidualFeature]> = Vec::new();
            if !tier1_pool.is_empty() && tier1_pool.len() < masked_pool.len() {
                pools.push(&tier1_pool);
            }
            pools.push(&masked_pool);

            let mut evaluated_motifs = BTreeSet::<String>::new();
            let iterative_deepening = crate::harness::study::candidate_iterative_deepening_active();
            for pool in pools {
                let mut current_cap = growth_config.candidate_feature_cap;
                loop {
                    let mut cfg = *growth_config;
                    cfg.candidate_feature_cap = current_cap;
                    let Ok(diag_vals) = diagnose_stage3_values(
                        circuit.width(),
                        &truth_slice,
                        pool,
                        cfg,
                        min_tau,
                        max_tau,
                    ) else {
                        break;
                    };
                    if current_cap == growth_config.candidate_feature_cap
                        && diag_vals.candidate_list_truncated
                    {
                        telemetry.candidate_list_truncated += 1;
                    }
                    for feat_score in &diag_vals.candidate_features {
                        let Some(u1) =
                            SourceFeature::parse(&pool[feat_score.feature_indices[0]].name)
                        else {
                            continue;
                        };
                        let u2 = feat_score
                            .feature_indices
                            .get(1)
                            .and_then(|&idx| SourceFeature::parse(&pool[idx].name));
                        let motifs = generate_candidate_motifs(
                            &u1,
                            u2.as_ref(),
                            circuit.width(),
                            diag_vals.constant_offset,
                            true,
                            circuit.num_inputs(),
                        );
                        for motif in motifs {
                            if matches!(motif, CandidateMotif::ConstLoop(_)) {
                                continue;
                            }
                            let key = format!("{motif:?}");
                            if !evaluated_motifs.insert(key) {
                                continue;
                            }
                            let mut staged = circuit.clone();
                            let alt_src =
                                materialize_motif_with_stack(&mut staged, &motif, out_port, false);
                            let Some(spliced) =
                                splice_comparator_onto_port(&mut staged, out_port, alt_src)
                            else {
                                continue;
                            };
                            match evaluate_stage3_candidate_pre(
                                editable,
                                obs_window,
                                growth_config,
                                economy_config,
                                budget,
                                out_port,
                                primary_channel_mask,
                                &excl,
                                &baseline,
                                e_null_diag,
                                staged,
                                spliced,
                                alt_src,
                                None,
                                &mut blocked_by_max_nodes,
                                telemetry,
                                audit,
                            ) {
                                Some(Ok(eval)) => candidates.push(eval),
                                Some(Err(())) => {
                                    break 'band_loop;
                                }
                                None => {}
                            }
                        }
                    }
                    if candidates.iter().any(|c| c.tier == 1 && c.e_alt_diag == 0) {
                        break;
                    }
                    if !iterative_deepening
                        || !candidates.is_empty()
                        || !diag_vals.candidate_list_truncated
                        || audit.budget_cap_hit
                    {
                        break;
                    }
                    let next_cap = current_cap.saturating_mul(2);
                    if next_cap <= current_cap {
                        break;
                    }
                    current_cap = next_cap;
                }
                if candidates.iter().any(|c| c.tier == 1 && c.e_alt_diag == 0) {
                    break;
                }
            }

            if candidates.iter().any(|c| c.tier == 1 && c.e_alt_diag == 0) {
                break;
            }
        }
    }

    if candidates.is_empty() {
        if blocked_by_max_nodes > 0 {
            telemetry.sprout_blocked_max_nodes += 1;
        }
        return Ok(None);
    }

    // Rank candidates using Tier 1 > Tier 2 + error/J priority with a strict total order.
    rank_stage3_candidates(&mut candidates);

    for cand in candidates {
        if audit.budget_cap_hit {
            break;
        }
        if let Some((d_alt, z_alt, eff_juv)) = stage3_measure_z_alt_and_survive(
            editable,
            obs_window,
            growth_config,
            economy_config,
            out_port,
            primary_channel_mask,
            &cand,
            telemetry,
            audit,
        ) {
            let old_nodes = cand.old_to_new.len();
            let new_nodes = (old_nodes..cand.staged.node_count())
                .map(|i| NodeId(u32::try_from(i).expect("fits in u32")))
                .collect();
            return Ok(Some(RedundancySproutProposal {
                circuit: cand.staged,
                old_to_new: cand.old_to_new,
                sub_node: cand.sub_node,
                eqz_node: cand.eqz_node,
                new_nodes,
                d_alt,
                z_alt,
                effective_juvenile_ticks: eff_juv,
                primary_channel_mask,
                alt_channel_mask: cand.alt_channel_mask,
                e_alt_diag: cand.e_alt_diag,
                j_cand: cand.j_cand,
                tier: cand.tier,
                autonomous_ring: cand.autonomous_ring,
                primary_tph_split: cand.primary_tph_split,
            }));
        }
        if audit.budget_cap_hit {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            break;
        }
    }

    Ok(None)
}
