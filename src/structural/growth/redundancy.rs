use super::*;

struct Stage3CandidateEntry {
    pre: EvaluatedStage3Pre,
    palette_circuit: Option<PaletteCircuit>,
    macro_calls_added: u64,
}

fn rank_stage3_candidates(candidates: &mut Vec<Stage3CandidateEntry>) {
    // Total strict MDL ordering within each tier: lower J (`L(C) + facts_code_bits`), then error count, alt mask, nodes.
    let cmp_within_tier = |a: &Stage3CandidateEntry, b: &Stage3CandidateEntry| {
        a.pre
            .j_cand
            .total_cmp(&b.pre.j_cand)
            .then_with(|| a.pre.e_alt_diag.cmp(&b.pre.e_alt_diag))
            .then_with(|| a.pre.alt_channel_mask.cmp(&b.pre.alt_channel_mask))
            .then_with(|| a.pre.staged.node_count().cmp(&b.pre.staged.node_count()))
    };
    let mut exact_tier1 = Vec::new();
    let mut inexact_tier1 = Vec::new();
    let mut tier2 = Vec::new();
    for cand in candidates.drain(..) {
        if cand.pre.tier == 1 && cand.pre.e_alt_diag == 0 {
            exact_tier1.push(cand);
        } else if cand.pre.tier == 1 {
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
        (Some(t1), Some(t2)) => t1.pre.j_cand <= t2.pre.j_cand + MDL_TIE_BREAK_EPS,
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
    let mut rest: Vec<Stage3CandidateEntry> = inexact_tier1.into_iter().chain(tier2).collect();
    rest.sort_by(|a, b| cmp_within_tier(a, b).then_with(|| a.pre.tier.cmp(&b.pre.tier)));
    candidates.extend(rest);
}

#[allow(clippy::too_many_arguments)]
fn stage3_measure_z_alt_and_survive_with_palette(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    primary_channel_mask: u64,
    pre: &EvaluatedStage3Pre,
    staged_pc: Option<&PaletteCircuit>,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<(usize, f64, u32)> {
    let staged = &pre.staged;
    let alt_src = staged
        .edges()
        .iter()
        .find(|e| {
            e.dst
                == SignalSink::NodeIn {
                    node: pre.sub_node,
                    port: 1,
                }
        })?
        .src;
    let is_tph = staged.wire_delay() == WireDelayMode::TicksPerHop;
    let d_alt = source_register_depth(staged, alt_src) + usize::from(is_tph);

    let l_curr = editable.active_code_bits_with_tax(economy_config.split_code_tax);
    let l_cand = staged_code_bits_over_palette(
        editable,
        staged,
        staged_pc,
        &pre.old_to_new,
        economy_config.split_code_tax,
    );
    let mut sim = editable.clone();
    if let Some(pc) = staged_pc {
        sim.splice_macro_call_motif(pc.clone(), &pre.old_to_new, None, editable.current_tick())
            .ok()?;
    } else {
        sim.recompile_preserving_state(staged.clone(), &pre.old_to_new)
            .ok()?;
    }
    let mut sim_ledger = MarginalDebtLedger {
        last_committed_code_bits: l_curr,
        ..MarginalDebtLedger::default()
    };
    sim_ledger.on_sprout_with_code_bits(
        sim.circuit(),
        economy_config.split_code_tax,
        &pre.old_to_new,
        l_curr,
        l_cand,
    );
    sim.equalise_call_debts(&mut sim_ledger);
    sim.economy_mut()
        .assign_sprout_debts(&sim_ledger.node_debts);

    super::redundancy_eval::stage3_simulate_z_alt_and_survive(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        primary_channel_mask,
        pre,
        d_alt,
        sim,
        sim_ledger,
        telemetry,
        audit,
    )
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

    let width = circuit.output_width(out_port);
    let w_diag = effective_diagnostic_window(width, growth_config)
        .min(obs_window.len())
        .max(1);
    let epoch = editable.structure_epoch();
    let start_idx = (0..obs_window.len()).find(|&idx| {
        obs_window
            .state_snapshot_at(idx)
            .is_some_and(|(snap_epoch, _)| snap_epoch == epoch)
    })?;
    let w_replay = obs_window.len().saturating_sub(start_idx);
    if w_replay < growth_config.diagnostic_window {
        return None;
    }
    let w_diag = w_diag.min(w_replay).max(1);
    let (_, snap_regs) = obs_window.state_snapshot_at(start_idx)?;
    let eval_diag_start = obs_window.len() - w_diag;

    if !budget.try_consume(w_replay as u64) {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        return None;
    }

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
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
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
    drop(replay_clock);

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
        let replay_clock =
            crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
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
                let port_w = swapped.output_width(q as u16);
                if driven_ports[q] && port_w.normalize(cand_pred[q]) != port_w.normalize(frame[q]) {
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
                let comp_w = swapped.output_width(c.target_port);
                if sub_in.len() >= 2
                    && comp_w.normalize(wires[sub_in[0]]) != comp_w.normalize(wires[sub_in[1]])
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
        drop(replay_clock);

        if !ok || e_cand >= e_curr || flux_cand <= flux_curr {
            continue;
        }
        let min_gain = derived_min_match_gain(width, w_diag);
        if swapped.node_count() > pre_n && e_cand.saturating_add(min_gain) > e_curr {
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
    propose_redundancy_sprout_audited_with_macro(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        telemetry,
        audit,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_redundancy_sprout_audited_with_macro(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
    allow_macro_screen: bool,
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

    let baseline = replay_current_baseline_with_diag_len(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        false,
        Some(diag.len()),
        audit,
    );
    if audit.budget_cap_hit {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        return Ok(None);
    }
    let out_w = circuit.output_width(out_port);
    let allow_cross_width = growth_config.heterogeneous_width_enabled && circuit.is_heterogeneous();
    let truth_slice: Vec<u64> = diag.truth.iter().map(|f| f[out_idx]).collect();
    let modal_counts = {
        let mut counts = BTreeMap::<u64, usize>::new();
        for &v in &truth_slice {
            *counts.entry(out_w.normalize(v)).or_insert(0) += 1;
        }
        counts.values().copied().max().unwrap_or(0)
    };
    let e_null_diag = truth_slice.len().saturating_sub(modal_counts);

    let palette_active =
        growth_config.palette_transfer_enabled && !editable.axiom_library().is_empty();
    let eval_len_stage3 = baseline
        .w_replay
        .saturating_sub(baseline.eval_start_idx.saturating_sub(baseline.start_idx))
        as u64;
    let rescore_j_with_palette =
        |eval: &mut EvaluatedStage3Pre, staged_pc: Option<&PaletteCircuit>| {
            if palette_active {
                let l_cand_pal = staged_code_bits_over_palette(
                    editable,
                    &eval.staged,
                    staged_pc,
                    &eval.old_to_new,
                    economy_config.split_code_tax,
                );
                eval.j_cand = l_cand_pal
                    + facts_code_bits(
                        eval.staged.output_width(out_port),
                        eval_len_stage3,
                        eval.e_alt_diag as u64,
                    );
            }
        };

    let mut candidates: Vec<Stage3CandidateEntry> = Vec::new();
    let mut budget_hit = false;
    let mut blocked_by_max_nodes = 0usize;

    // 1. Autonomous delay-ring backup iff `!HasAutonomousCycle(p)` (Tier 1 vs reactive primary).
    if !excl.has_autonomous_cycle && circuit.wire_delay() == WireDelayMode::Combinational {
        let w_replay = obs_window.len();
        let w_diag = baseline.w_diag.max(1);
        let eval_start = w_replay.saturating_sub(w_diag);
        let start_tick = obs_window.start_tick() as usize;
        for p in growth_config.min_ring_period..=growth_config.max_ring_period {
            let mut phase_counts = vec![BTreeMap::<u64, usize>::new(); p];
            for (t, frame) in obs_window.frames().iter().enumerate() {
                let sym = out_w.normalize(frame[out_idx]);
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
                if out_w.normalize(frame[out_idx]) != mu[phase] {
                    ring_e += 1;
                }
            }
            if !alt_errors_beat_ref(out_w, w_diag, ring_e, e_null_diag, growth_config) {
                continue;
            }
            let mut staged = circuit.clone();
            let (delays, _split, ring_src) =
                build_autonomous_ring_source_with_width(&mut staged, p, &mu, out_w);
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
                    Some(Ok(mut eval)) if audit.admits_stage3(editable, &eval) => {
                        rescore_j_with_palette(&mut eval, None);
                        candidates.push(Stage3CandidateEntry {
                            pre: eval,
                            palette_circuit: None,
                            macro_calls_added: 0,
                        });
                    }
                    Some(Ok(_)) => {}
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

        let mut macro_cache = MacroScreenCache::default();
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
                allow_cross_width,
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
                    let Ok(diag_vals) =
                        diagnose_stage3_values(out_w, &truth_slice, pool, cfg, min_tau, max_tau)
                    else {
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
                            out_w,
                            diag_vals.constant_offset,
                            true,
                            circuit.num_inputs(),
                        );
                        for motif in motifs {
                            if matches!(motif, CandidateMotif::ConstLoop(_)) {
                                continue;
                            }
                            if circuit.is_heterogeneous()
                                && !allow_cross_width
                                && super::motifs::motif_any_source(&motif, |sf| match sf {
                                    SourceFeature::BoundaryIn(ch)
                                    | SourceFeature::LagIn { channel: ch, .. } => {
                                        circuit.input_width(*ch) != out_w
                                    }
                                    SourceFeature::NodeOut { node, .. } => {
                                        circuit.node_output_width(*node) != out_w
                                    }
                                    SourceFeature::LagYhat { port, .. }
                                    | SourceFeature::LagRes { port, .. } => {
                                        circuit.output_width(*port) != out_w
                                    }
                                })
                            {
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
                                Some(Ok(mut eval)) if audit.admits_stage3(editable, &eval) => {
                                    rescore_j_with_palette(&mut eval, None);
                                    candidates.push(Stage3CandidateEntry {
                                        pre: eval,
                                        palette_circuit: None,
                                        macro_calls_added: 0,
                                    });
                                }
                                Some(Ok(_)) => {}
                                Some(Err(())) => {
                                    break 'band_loop;
                                }
                                None => {}
                            }
                        }
                    }
                    if candidates
                        .iter()
                        .any(|c| c.pre.tier == 1 && c.pre.e_alt_diag == 0)
                    {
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
                if palette_active
                    && allow_macro_screen
                    && !candidates
                        .iter()
                        .any(|c| c.pre.tier == 1 && c.pre.e_alt_diag == 0)
                    && !audit.budget_cap_hit
                    && budget.remaining() > 0
                    && let Ok(base_diag) = diagnose_stage3_values(
                        out_w,
                        &truth_slice,
                        pool,
                        *growth_config,
                        min_tau,
                        max_tau,
                    )
                {
                    let w_diag = baseline.w_diag.max(1);
                    let width = out_w;
                    let off = truth_slice.len().saturating_sub(w_diag);
                    let target_eval: Vec<u64> = truth_slice[off..]
                        .iter()
                        .map(|&v| width.normalize(v))
                        .collect();
                    let e_cand_upper =
                        max_admissible_alt_errors(width, w_diag, e_null_diag, growth_config);
                    let _macro_clock = crate::structural::phase_clock::enter_search(
                        crate::structural::phase_clock::SearchPart::Macro,
                    );
                    let macro_candidates = screen_macro_candidates_cached(
                        &MacroScreenRequest {
                            editable,
                            obs_window,
                            features: pool,
                            diagnostics: &base_diag,
                            target_eval: &target_eval,
                            e_cand_upper,
                            growth_config,
                            out_port,
                            min_tau,
                            max_tau,
                            is_epoch_1: true,
                            baseline: &baseline,
                        },
                        budget,
                        telemetry,
                        audit,
                        Some(&mut macro_cache),
                    );
                    for motif in macro_candidates {
                        if audit.budget_cap_hit || budget.remaining() == 0 {
                            break;
                        }
                        let key = format!("{motif:?}");
                        if !evaluated_motifs.insert(key) {
                            continue;
                        }
                        let Some((staged_pc, staged, spliced, alt_src, macro_calls_added)) =
                            materialize_macro_alt_with_comparator(editable, &motif, out_port)
                        else {
                            continue;
                        };
                        telemetry.macro_sprout_attempts =
                            telemetry.macro_sprout_attempts.saturating_add(1);
                        let evals_before = audit.candidate_replay_node_evals;
                        let pre_res = evaluate_stage3_candidate_pre(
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
                        );
                        telemetry.macro_candidate_evals =
                            telemetry.macro_candidate_evals.saturating_add(
                                audit
                                    .candidate_replay_node_evals
                                    .saturating_sub(evals_before),
                            );
                        match pre_res {
                            Some(Ok(mut eval)) if audit.admits_stage3(editable, &eval) => {
                                rescore_j_with_palette(&mut eval, Some(&staged_pc));
                                candidates.push(Stage3CandidateEntry {
                                    pre: eval,
                                    palette_circuit: Some(staged_pc),
                                    macro_calls_added,
                                });
                            }
                            Some(Ok(_)) => {}
                            Some(Err(())) => {
                                break 'band_loop;
                            }
                            None => {}
                        }
                    }
                }
                if candidates
                    .iter()
                    .any(|c| c.pre.tier == 1 && c.pre.e_alt_diag == 0)
                {
                    break;
                }
            }

            if candidates
                .iter()
                .any(|c| c.pre.tier == 1 && c.pre.e_alt_diag == 0)
            {
                break;
            }
        }
    }

    if candidates.is_empty() {
        let rejections = telemetry
            .candidate_rejections
            .get_or_insert_with(CandidateRejectionTelemetry::default);
        rejections.total += 1;
        rejections.no_admissible_candidate += 1;
        if diag
            .residuals
            .iter()
            .any(|frame| frame[usize::from(out_port)] != 0)
        {
            rejections.after_observed_disagreement += 1;
        }
        if blocked_by_max_nodes > 0 {
            telemetry.sprout_blocked_max_nodes += 1;
        }
        return Ok(None);
    }
    if blocked_by_max_nodes > 0 {
        telemetry.sites.max_nodes_block_masked += 1;
    }

    // Rank candidates using Tier 1 > Tier 2 + error/J priority with a strict total order.
    rank_stage3_candidates(&mut candidates);

    for cand in candidates {
        if audit.budget_cap_hit {
            break;
        }
        let measure_res = if palette_active {
            let evals_before = audit.candidate_replay_node_evals;
            let res = stage3_measure_z_alt_and_survive_with_palette(
                editable,
                obs_window,
                growth_config,
                economy_config,
                out_port,
                primary_channel_mask,
                &cand.pre,
                cand.palette_circuit.as_ref(),
                telemetry,
                audit,
            );
            if cand.macro_calls_added > 0 {
                telemetry.macro_candidate_evals = telemetry.macro_candidate_evals.saturating_add(
                    audit
                        .candidate_replay_node_evals
                        .saturating_sub(evals_before),
                );
            }
            res
        } else {
            stage3_measure_z_alt_and_survive(
                editable,
                obs_window,
                growth_config,
                economy_config,
                out_port,
                primary_channel_mask,
                &cand.pre,
                telemetry,
                audit,
            )
        };
        if let Some((d_alt, z_alt, eff_juv)) = measure_res {
            let old_nodes = cand.pre.old_to_new.len();
            let new_nodes = (old_nodes..cand.pre.staged.node_count())
                .map(|i| NodeId(u32::try_from(i).expect("fits in u32")))
                .collect();
            return Ok(Some(RedundancySproutProposal {
                circuit: cand.pre.staged,
                old_to_new: cand.pre.old_to_new,
                sub_node: cand.pre.sub_node,
                eqz_node: cand.pre.eqz_node,
                new_nodes,
                d_alt,
                z_alt,
                effective_juvenile_ticks: eff_juv,
                primary_channel_mask,
                alt_channel_mask: cand.pre.alt_channel_mask,
                e_alt_diag: cand.pre.e_alt_diag,
                j_cand: cand.pre.j_cand,
                tier: cand.pre.tier,
                autonomous_ring: cand.pre.autonomous_ring,
                primary_tph_split: cand.pre.primary_tph_split,
                palette_circuit: cand.palette_circuit,
                macro_calls_added: cand.macro_calls_added,
            }));
        }
        if audit.budget_cap_hit {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            break;
        }
    }

    Ok(None)
}

impl GrowthEvalAudit {
    /// Whether the exclusion gate admits a stage-3 candidate; an unpaid replay refuses it too.
    fn admits_stage3(&mut self, editable: &EditableCircuit, eval: &EvaluatedStage3Pre) -> bool {
        let map = Some(eval.old_to_new.as_slice());
        self.admit(editable, &eval.staged, map, Some(eval.sub_node)) == Admission::Admit
    }
}
