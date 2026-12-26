use super::*;

fn strip_circuit_for_ring(
    base: &Circuit,
    out_port: u16,
    comparators: &[ComparatorSite],
) -> (Circuit, Vec<Option<NodeId>>, Vec<NodeId>) {
    let (target_cone, _) = port_upstream_cone_and_edges(base, out_port);
    let mut protected_nodes = BTreeSet::new();
    for q in 0..base.num_outputs() {
        if q != out_port {
            let (other_cone, _) = port_upstream_cone_and_edges(base, q);
            protected_nodes.extend(other_cone);
        }
    }

    let collect_upstream = |root: SignalSource, out: &mut BTreeSet<NodeId>| {
        let mut stack = Vec::new();
        if let SignalSource::NodeOut { node, .. } = root
            && out.insert(node)
        {
            stack.push(node);
        }
        while let Some(node) = stack.pop() {
            for edge in base.edges() {
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst == node
                    && let SignalSource::NodeOut { node: src, .. } = edge.src
                    && out.insert(src)
                {
                    stack.push(src);
                }
            }
        }
    };

    let mut detached_subs = Vec::new();
    let mut sub0_edges_to_detach = Vec::new();
    for comp in comparators {
        protected_nodes.insert(comp.sub_node);
        protected_nodes.insert(comp.eqz_node);
        if comp.target_port == out_port {
            if let Some(alt_edge) = base.edges().iter().find(|e| {
                e.dst
                    == SignalSink::NodeIn {
                        node: comp.sub_node,
                        port: 1,
                    }
            }) {
                collect_upstream(alt_edge.src, &mut protected_nodes);
            }
            if let Some(pri_edge) = base.edges().iter().find(|e| {
                e.dst
                    == SignalSink::NodeIn {
                        node: comp.sub_node,
                        port: 0,
                    }
            }) {
                detached_subs.push(comp.sub_node);
                sub0_edges_to_detach.push((pri_edge.src, pri_edge.dst));
            }
        } else {
            for port in [0u8, 1u8] {
                if let Some(edge) = base.edges().iter().find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: comp.sub_node,
                            port,
                        }
                }) {
                    collect_upstream(edge.src, &mut protected_nodes);
                }
            }
        }
    }

    let removed: BTreeSet<NodeId> = target_cone
        .into_iter()
        .filter(|node| !protected_nodes.contains(node))
        .collect();

    let mut stripped = base.clone();
    let old_out_edges: Vec<(SignalSource, SignalSink)> = stripped
        .edges()
        .iter()
        .filter_map(|e| (e.dst == SignalSink::BoundaryOut(out_port)).then_some((e.src, e.dst)))
        .collect();
    for (src, dst) in old_out_edges {
        stripped.disconnect(src, dst);
    }
    for (src, dst) in sub0_edges_to_detach {
        stripped.disconnect(src, dst);
    }
    let old_to_new = stripped.remove_nodes(&removed);
    let reattach_subs: Vec<NodeId> = detached_subs
        .into_iter()
        .filter_map(|sub| old_to_new.get(sub.index()).copied().flatten())
        .collect();
    (stripped, old_to_new, reattach_subs)
}

#[allow(clippy::too_many_arguments)]
fn simulate_ring_juvenile_survival(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    staged: &Circuit,
    old_to_new: &[Option<NodeId>],
    ring_delay_nodes: &[NodeId],
    period: usize,
    mu: &[u64],
    out_port: u16,
    l_curr: f64,
    economy_config: &EconomyConfig,
    audit: &mut GrowthEvalAudit,
) -> bool {
    let j_ticks = economy_config.juvenile_ticks as usize;
    let mut sim = editable.clone();
    if sim
        .recompile_preserving_state(staged.clone(), old_to_new)
        .is_err()
    {
        return false;
    }
    let mut sim_ledger = MarginalDebtLedger {
        last_committed_code_bits: l_curr,
        ..MarginalDebtLedger::default()
    };
    sim_ledger.on_sprout(sim.circuit(), economy_config.split_code_tax, old_to_new);

    let mut is_survivor = vec![false; sim.circuit().node_count()];
    for &mapped in old_to_new.iter().flatten() {
        if mapped.index() < is_survivor.len() {
            is_survivor[mapped.index()] = true;
        }
    }

    if j_ticks == 0 {
        return is_survivor
            .iter()
            .enumerate()
            .filter(|(_, surv)| !**surv)
            .all(|(idx, _)| economy_config.initial_energy > sim_ledger.node_debts[idx]);
    }

    let w_replay = obs_window.len();
    let start_offset = w_replay.saturating_sub(j_ticks);
    let align_tick = obs_window.start_tick() + (start_offset as u64);

    let mut regs = sim.state().registers().to_vec();
    for (j, &delay_node) in ring_delay_nodes.iter().enumerate() {
        let Some(reg_idx) = explicit_delay_register_index(sim.circuit(), delay_node) else {
            return false;
        };
        regs[reg_idx] = mu[((align_tick as usize) + (period - 1 - j)) % period];
    }
    if sim.set_registers(&regs).is_err() {
        return false;
    }

    let out_idx = usize::from(out_port);
    sim.economy_mut()
        .port_scorer_mut(out_idx)
        .reset_predictor_counts();

    let cycle_len = (w_replay - (w_replay % period)).max(period).min(w_replay);
    let num_ports = sim.economy().scorers().len();
    let mut predictions = vec![0u64; usize::from(sim.compiled().num_outputs())];
    let zeros_maint = vec![0.0; sim.circuit().node_count()];
    let seed_bank = SeedBank::new(0);

    let sim_node_count = sim.circuit().node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for step_idx in 0..j_ticks {
        let frame_idx = if start_offset + step_idx < w_replay {
            start_offset + step_idx
        } else {
            (start_offset + step_idx) % cycle_len
        };
        let input = if frame_idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[frame_idx - 1]
        };
        let truth = &obs_window.frames()[frame_idx];
        if !audit.try_reserve_replay(sim_node_count) {
            return false;
        }
        if sim.step(input, &mut predictions).is_err() {
            return false;
        }
        let node_outputs = node_output_values(sim.circuit(), sim.state());
        if sim.economy_mut().record_activity(&node_outputs).is_err() {
            return false;
        }
        let est_sens = exact_wake_sensitivity_node_evals(
            sim.circuit(),
            sim.compiled(),
            RING_SIM_SENSITIVITY_SAMPLES,
            &[],
        );
        if !audit.can_afford(est_sens) {
            audit.budget_cap_hit = true;
            return false;
        }
        let Ok(snapshot) = counterfactual_sensitivity_audited(
            sim.circuit(),
            sim.compiled(),
            sim.state(),
            seed_bank,
            step_idx as u64,
            RING_SIM_SENSITIVITY_SAMPLES,
            &mut audit.sensitivity_node_evals,
        ) else {
            return false;
        };
        let Ok(ancestry) = assemble_causal_ancestry(
            sim.circuit(),
            sim.compiled(),
            sim.state(),
            &snapshot,
            &sim.economy().activity(),
            sim.economy().register_eligibility(),
            economy_config.trace_discount,
        ) else {
            return false;
        };

        let mut port_rewards = vec![0.0; num_ports];
        if ancestry.port_shares[out_idx].iter().sum::<f64>() > 0.0 {
            let Ok(r) =
                sim.economy_mut()
                    .score_port_single(out_idx, predictions[out_idx], truth[out_idx])
            else {
                return false;
            };
            port_rewards[out_idx] = r;
        } else {
            let _ = sim
                .economy_mut()
                .observe_unconnected_port(out_idx, truth[out_idx]);
        }

        if sim
            .economy_mut()
            .apply_causal_tick(&port_rewards, &ancestry, &zeros_maint)
            .is_err()
        {
            return false;
        }
    }
    drop(replay_clock);

    for (idx, &surv) in is_survivor.iter().enumerate() {
        if !surv && sim.economy().nodes()[idx].energy <= sim_ledger.node_debts[idx] {
            return false;
        }
    }
    true
}

/// Evaluates autonomous delay-ring candidates in `min_ring_period..=max_ring_period` under channel noise (§4.5).
pub fn propose_autonomous_delay_ring(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
) -> Option<AutonomousRingProposal> {
    propose_autonomous_delay_ring_with_telemetry(
        editable,
        obs_window,
        growth_config,
        economy_config,
        budget,
        out_port,
        &mut SproutTelemetry::default(),
    )
}

enum RingPeriodOutcome {
    Accepted {
        proposal: AutonomousRingProposal,
        j_ring: f64,
        e_ring_diag: usize,
        j_ring_diag: f64,
    },
    Rejected,
    OutOfBudget,
}

struct RingEvalPrecomp<'a> {
    stripped: &'a Circuit,
    old_to_new: &'a [Option<NodeId>],
    reattach_subs: &'a [NodeId],
    obs_out: &'a [u64],
    ring_mdl: &'a StrippedRingCodeBase,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_ring_period(
    editable: &EditableCircuit,
    pre: &RingEvalPrecomp<'_>,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    p: usize,
    e_curr: usize,
    flux_curr: f64,
    l_curr: f64,
    j_curr: f64,
    budget: Option<&mut TickBudget>,
    telemetry: Option<&mut SproutTelemetry>,
    audit: &mut GrowthEvalAudit,
) -> RingPeriodOutcome {
    let w_replay = obs_window.len();
    let out_idx = usize::from(out_port);
    let width = editable.circuit().output_width(out_port);
    let bits = width.bits();
    let start_tick = obs_window.start_tick();
    let start_mod = (start_tick as usize) % p;
    let mut mu = vec![0u64; p];
    let mut matched = 0usize;
    let mut exact_fast_counts = false;
    if bits <= 4 {
        let card = 1usize << bits;
        let needed = p * card;
        let mut stack_counts = [0usize; 32 * 16];
        let mut heap_counts = Vec::new();
        let counts: &mut [usize] = if needed <= stack_counts.len() {
            &mut stack_counts[..needed]
        } else {
            heap_counts.resize(needed, 0);
            &mut heap_counts
        };
        let mut r = start_mod;
        for &sym in pre.obs_out {
            counts[r * card + (width.normalize(sym) as usize)] += 1;
            r += 1;
            if r == p {
                r = 0;
            }
        }
        for (r, mu_slot) in mu.iter_mut().enumerate() {
            let row = &counts[r * card..(r + 1) * card];
            let mut best_sym = 0u64;
            let mut best_cnt = row[0];
            for (sym, &cnt) in row.iter().enumerate().skip(1) {
                if cnt > best_cnt {
                    best_cnt = cnt;
                    best_sym = sym as u64;
                }
            }
            *mu_slot = best_sym;
            matched += best_cnt;
        }
        exact_fast_counts = true;
    } else {
        let mut residue_counts = vec![BTreeMap::<u64, usize>::new(); p];
        let mut r = start_mod;
        for &sym in pre.obs_out {
            *residue_counts[r].entry(sym).or_default() += 1;
            r += 1;
            if r == p {
                r = 0;
            }
        }
        for (r, counts) in residue_counts.iter().enumerate() {
            let mode = counts
                .iter()
                .max_by(|(s1, c1), (s2, c2)| c1.cmp(c2).then_with(|| s2.cmp(s1)))
                .map(|(&s, _)| s)
                .unwrap_or(0);
            mu[r] = mode;
        }
    }
    if mu.iter().all(|&v| v == mu[0]) {
        return RingPeriodOutcome::Rejected;
    }

    let max_nodes = effective_max_nodes(editable.circuit().num_inputs(), growth_config);
    if pre.stripped.nodes().len() + p + 1 + pre.reattach_subs.len() > max_nodes {
        if let Some(tel) = telemetry {
            tel.sprout_blocked_max_nodes += 1;
        }
        return RingPeriodOutcome::Rejected;
    }
    if let Some(b) = budget
        && !b.try_consume(w_replay as u64)
    {
        if let Some(tel) = telemetry {
            tel.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        }
        return RingPeriodOutcome::OutOfBudget;
    }

    let e_ring_upper = max_admissible_alt_errors(width, w_replay, e_curr, growth_config);
    if exact_fast_counts && pre.reattach_subs.is_empty() {
        let e_ring_est = w_replay - matched;
        if (e_ring_est as isize) > e_ring_upper {
            return RingPeriodOutcome::Rejected;
        }
        let l_ring_est = pre.ring_mdl.code_bits_for_ring(&mu);
        let j_ring_est = l_ring_est + facts_code_bits(width, w_replay as u64, e_ring_est as u64);
        if j_ring_est >= j_curr {
            return RingPeriodOutcome::Rejected;
        }
        let mut scorer = PointForecastScorer::new(width, economy_config.null_model);
        let mut flux_ring = 0.0;
        let mut r = start_mod;
        for &truth_sym in pre.obs_out {
            flux_ring += score_with_reward_mode(
                &mut scorer,
                economy_config.reward_mode,
                width,
                mu[r],
                truth_sym,
            );
            r += 1;
            if r == p {
                r = 0;
            }
        }
        if flux_ring <= flux_curr {
            return RingPeriodOutcome::Rejected;
        }
    }

    let mut staged = pre.stripped.clone();
    let (ring_delay_nodes, _split) = build_autonomous_ring(&mut staged, p, &mu, out_port);
    for &sub_node in pre.reattach_subs {
        let Some(cur_out_src) = staged
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_port))
            .map(|e| e.src)
        else {
            return RingPeriodOutcome::Rejected;
        };
        let tapped = tap_source(&mut staged, cur_out_src);
        staged.connect(
            tapped,
            SignalSink::NodeIn {
                node: sub_node,
                port: 0,
            },
        );
    }
    if staged.nodes().len() > max_nodes {
        if let Some(tel) = telemetry {
            tel.sprout_blocked_max_nodes += 1;
        }
        return RingPeriodOutcome::Rejected;
    }
    let old_to_new = pre.old_to_new.to_vec();

    let Ok(staged_compiled) = staged.compile() else {
        return RingPeriodOutcome::Rejected;
    };

    let mut state = ScalarState::new(&staged_compiled);
    let mut regs = state.registers().to_vec();
    if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(0)
        && snap_epoch == editable.structure_epoch()
    {
        let reg_map = register_mapping(
            editable.circuit(),
            &staged,
            editable.compiled(),
            &staged_compiled,
            &old_to_new,
        );
        for (old_r, new_r) in reg_map.iter().enumerate() {
            if let Some(nr) = new_r
                && old_r < snap_regs.len()
            {
                regs[*nr] = snap_regs[old_r];
            }
        }
    }
    let mut reg_map_ok = true;
    for (j, &delay_node) in ring_delay_nodes.iter().enumerate() {
        let Some(reg_idx) = explicit_delay_register_index(&staged, delay_node) else {
            reg_map_ok = false;
            break;
        };
        regs[reg_idx] = mu[((start_tick as usize) + (p - 1 - j)) % p];
    }
    if !reg_map_ok || state.set_registers(&staged_compiled, &regs).is_err() {
        return RingPeriodOutcome::Rejected;
    }

    let mut e_ring = 0usize;
    let mut e_ring_diag = 0usize;
    let w_diag = effective_diagnostic_window(width, growth_config)
        .min(w_replay)
        .max(1);
    let diag_start = w_replay.saturating_sub(w_diag);

    let num_outputs = usize::from(staged_compiled.num_outputs());
    let mut pred_stack = [0u64; 16];
    let mut pred_heap = Vec::new();
    let pred: &mut [u64] = if num_outputs <= pred_stack.len() {
        &mut pred_stack[..num_outputs]
    } else {
        pred_heap.resize(num_outputs, 0);
        &mut pred_heap
    };

    let mut trace_stack = [0u64; 256];
    let mut trace_heap = Vec::new();
    let p_ring_trace: &mut [u64] = if w_replay <= trace_stack.len() {
        &mut trace_stack[..w_replay]
    } else {
        trace_heap.resize(w_replay, 0);
        &mut trace_heap
    };

    let staged_nodes = staged.node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for (i, frame) in obs_window.frames().iter().enumerate() {
        let input = if i == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[i - 1]
        };
        if !audit.try_reserve_replay(staged_nodes) {
            if let Some(tel) = telemetry {
                tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            }
            return RingPeriodOutcome::OutOfBudget;
        }
        if state.step(&staged_compiled, input, pred).is_err() {
            return RingPeriodOutcome::Rejected;
        }
        let p_pred = pred[out_idx];
        p_ring_trace[i] = p_pred;
        if p_pred != frame[out_idx] {
            e_ring += 1;
            if i >= diag_start {
                e_ring_diag += 1;
            }
            if (e_ring as isize) > e_ring_upper {
                return RingPeriodOutcome::Rejected;
            }
        }
    }
    drop(replay_clock);
    if (e_ring as isize) > e_ring_upper {
        return RingPeriodOutcome::Rejected;
    }

    let out_w = staged.output_width(out_port);
    let mut scorer = PointForecastScorer::new(out_w, economy_config.null_model);
    let mut flux_ring = 0.0;
    for (i, &p_pred) in p_ring_trace.iter().enumerate() {
        flux_ring += score_with_reward_mode(
            &mut scorer,
            economy_config.reward_mode,
            out_w,
            p_pred,
            obs_window.frames()[i][out_idx],
        );
    }
    if flux_ring <= flux_curr {
        return RingPeriodOutcome::Rejected;
    }
    let l_ring = circuit_code_bits_with_tax(&staged, 0, economy_config.split_code_tax);
    let j_ring = l_ring + facts_code_bits(out_w, w_replay as u64, e_ring as u64);
    if j_ring >= j_curr {
        return RingPeriodOutcome::Rejected;
    }

    if !simulate_ring_juvenile_survival(
        editable,
        obs_window,
        &staged,
        &old_to_new,
        &ring_delay_nodes,
        p,
        &mu,
        out_port,
        l_curr,
        economy_config,
        audit,
    ) {
        if audit.budget_cap_hit {
            if let Some(tel) = telemetry {
                tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            }
            return RingPeriodOutcome::OutOfBudget;
        }
        return RingPeriodOutcome::Rejected;
    }

    let diag_eval = w_replay.min(w_diag);
    let rank_scale = sprout_rank_scale(staged.num_inputs(), diag_eval, economy_config);
    let j_ring_diag =
        l_ring + rank_scale * facts_code_bits(out_w, diag_eval as u64, e_ring_diag as u64);

    RingPeriodOutcome::Accepted {
        proposal: AutonomousRingProposal {
            candidate_circuit: staged,
            old_to_new,
            ring_delay_nodes,
            period: p,
            template: mu,
        },
        j_ring,
        e_ring_diag,
        j_ring_diag,
    }
}

/// Evaluates autonomous delay-ring candidates with bound/guardrail telemetry (§4.5).
pub fn propose_autonomous_delay_ring_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
) -> Option<AutonomousRingProposal> {
    propose_autonomous_delay_ring_scored_with_telemetry(
        editable,
        obs_window,
        growth_config,
        economy_config,
        budget,
        out_port,
        telemetry,
    )
    .map(|(prop, _, _)| prop)
}

/// Evaluates autonomous delay-ring candidates and returns `(proposal, e_ring_diag, j_ring_diag)`.
pub fn propose_autonomous_delay_ring_scored_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
) -> Option<(AutonomousRingProposal, usize, f64)> {
    propose_autonomous_delay_ring_scored_audited(
        editable,
        obs_window,
        growth_config,
        economy_config,
        budget,
        out_port,
        telemetry,
        &mut GrowthEvalAudit::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_autonomous_delay_ring_scored_audited(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<(AutonomousRingProposal, usize, f64)> {
    if editable.circuit().wire_delay() != WireDelayMode::Combinational {
        return None;
    }
    let has_port_driver = editable
        .circuit()
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    if has_port_driver && !port_uses_boundary_in(editable.circuit(), out_port) {
        return None;
    }
    let out_w = editable.circuit().output_width(out_port);
    let w_diag = effective_diagnostic_window(out_w, growth_config)
        .min(obs_window.len())
        .max(1);
    if obs_window.len() < 2 * growth_config.diagnostic_window {
        return None;
    }

    let w_replay = obs_window.len();
    let diag_start = w_replay.saturating_sub(w_diag);
    let out_idx = usize::from(out_port);

    let mut curr_state = ScalarState::new(editable.compiled());
    if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(0)
        && snap_epoch == editable.structure_epoch()
    {
        let _ = curr_state.set_registers(editable.compiled(), snap_regs);
    }
    let mut curr_pred = vec![0u64; usize::from(editable.compiled().num_outputs())];
    let mut curr_scorer = PointForecastScorer::new(out_w, economy_config.null_model);
    let mut e_curr = 0usize;
    let mut e_curr_diag = 0usize;
    let mut flux_curr = 0.0;
    let curr_nodes = editable.circuit().node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for (i, frame) in obs_window.frames().iter().enumerate() {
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
        let p_curr = if has_port_driver {
            curr_pred[out_idx]
        } else {
            0
        };
        let p_truth = out_w.normalize(frame[out_idx]);
        if out_w.normalize(p_curr) != p_truth {
            e_curr += 1;
            if i >= diag_start {
                e_curr_diag += 1;
            }
        }
        if has_port_driver {
            flux_curr += score_with_reward_mode(
                &mut curr_scorer,
                economy_config.reward_mode,
                out_w,
                p_curr,
                p_truth,
            );
        } else {
            curr_scorer.null_model_mut().observe_and_surprisal(p_truth);
        }
    }
    drop(replay_clock);
    if e_curr_diag == 0 {
        return None;
    }

    let l_curr = circuit_code_bits_with_tax(editable.circuit(), 0, economy_config.split_code_tax);
    let j_curr = l_curr + facts_code_bits(out_w, w_replay as u64, e_curr as u64);

    let (stripped_base, old_to_new_base, reattach_subs) = strip_circuit_for_ring(
        editable.circuit(),
        out_port,
        editable.economy().comparators(),
    );
    let ring_mdl = StrippedRingCodeBase::new(&stripped_base, economy_config.split_code_tax);
    let obs_out: Vec<u64> = obs_window
        .frames()
        .iter()
        .map(|f| out_w.normalize(f[out_idx]))
        .collect();
    let ring_pre = RingEvalPrecomp {
        stripped: &stripped_base,
        old_to_new: &old_to_new_base,
        reattach_subs: &reattach_subs,
        obs_out: &obs_out,
        ring_mdl: &ring_mdl,
    };

    let mut best_ring: Option<(AutonomousRingProposal, f64, usize, f64)> = None;

    for p in growth_config.min_ring_period..=growth_config.max_ring_period {
        match evaluate_ring_period(
            editable,
            &ring_pre,
            obs_window,
            growth_config,
            economy_config,
            out_port,
            p,
            e_curr,
            flux_curr,
            l_curr,
            j_curr,
            Some(budget),
            Some(telemetry),
            audit,
        ) {
            RingPeriodOutcome::Accepted {
                proposal,
                j_ring,
                e_ring_diag,
                j_ring_diag,
            } => {
                if best_ring
                    .as_ref()
                    .is_none_or(|(_, best_j, _, _)| j_ring < *best_j)
                {
                    best_ring = Some((proposal, j_ring, e_ring_diag, j_ring_diag));
                }
            }
            RingPeriodOutcome::Rejected => {}
            RingPeriodOutcome::OutOfBudget => break,
        }
    }

    if best_ring.is_none() && !audit.budget_cap_hit {
        let probe_ceiling = (w_diag / 2).max(growth_config.max_ring_period);
        for p in (2..growth_config.min_ring_period)
            .chain((growth_config.max_ring_period + 1)..=probe_ceiling)
        {
            match evaluate_ring_period(
                editable,
                &ring_pre,
                obs_window,
                growth_config,
                economy_config,
                out_port,
                p,
                e_curr,
                flux_curr,
                l_curr,
                j_curr,
                None,
                None,
                audit,
            ) {
                RingPeriodOutcome::Accepted { .. } => {
                    telemetry.ring_period_bound += 1;
                    break;
                }
                RingPeriodOutcome::OutOfBudget => break,
                RingPeriodOutcome::Rejected => {}
            }
        }
    }

    best_ring.map(|(prop, _, e_diag, j_diag)| (prop, e_diag, j_diag))
}
