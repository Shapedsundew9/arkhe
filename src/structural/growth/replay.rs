use super::*;

/// Baseline performance summary over the replay window prior to candidate sprouting.
pub(super) struct BaselineReplayMetrics {
    pub(super) e_curr: usize,
    pub(super) e_const_mode: usize,
    pub(super) flux_curr: f64,
    pub(super) l_curr: f64,
    pub(super) facts_curr: f64,
    pub(super) driven_ports: Vec<bool>,
    pub(super) e_curr_by_port: Vec<usize>,
    pub(super) e_comp_curr: Vec<usize>,
    pub(super) comp_cone_edges: Vec<Edge>,
    pub(super) start_idx: usize,
    pub(super) eval_start_idx: usize,
    pub(super) eval_offset: usize,
    pub(super) w_diag: usize,
    pub(super) w_replay: usize,
    pub(super) num_inputs: usize,
    pub(super) can_fast_comb: bool,
    pub(super) norm_inputs: Vec<u64>,
    pub(super) out_pred_trace: Vec<u64>,
    pub(super) out_truth_trace: Vec<u64>,
    pub(super) survivor_map: Vec<Option<NodeId>>,
}

/// Returns all upstream edges feeding registered comparator cones in `TicksPerHop` mode.
///
/// Inserting a `Split` in series along any of these edges shifts register hop depth on an active
/// comparator branch. Empty when no comparators exist or wire delay is `Combinational`.
fn comparator_cone_edges(circuit: &Circuit, comparators: &[ComparatorSite]) -> Vec<Edge> {
    if comparators.is_empty() || circuit.wire_delay() != WireDelayMode::TicksPerHop {
        return Vec::new();
    }
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    for comp in comparators {
        for root in [comp.sub_node, comp.eqz_node] {
            if visited.insert(root) {
                stack.push(root);
            }
        }
    }
    let mut cone_edges = Vec::new();
    while let Some(node) = stack.pop() {
        for &edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst_node, .. } = edge.dst
                && dst_node == node
            {
                cone_edges.push(edge);
                if let SignalSource::NodeOut { node: src_node, .. } = edge.src
                    && visited.insert(src_node)
                {
                    stack.push(src_node);
                }
            }
        }
    }
    cone_edges.sort();
    cone_edges.dedup();
    cone_edges
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn replay_current_baseline(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    is_epoch_1: bool,
    audit: &mut GrowthEvalAudit,
) -> BaselineReplayMetrics {
    replay_current_baseline_with_diag_len(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        is_epoch_1,
        None,
        audit,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn replay_current_baseline_with_diag_len(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    is_epoch_1: bool,
    diag_len: Option<usize>,
    audit: &mut GrowthEvalAudit,
) -> BaselineReplayMetrics {
    let _clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    let width = editable.circuit().output_width(out_port);
    let w_diag_cap = effective_diagnostic_window(width, growth_config);
    let w_diag = diag_len
        .unwrap_or(w_diag_cap)
        .min(w_diag_cap)
        .max(growth_config.diagnostic_window)
        .min(obs_window.len());
    let max_w_replay = obs_window.len().min(w_diag.saturating_mul(2));
    let raw_start_idx = obs_window.len() - max_w_replay;
    let eval_start_idx = obs_window.len() - w_diag;
    let cur_epoch = editable.structure_epoch();
    let start_idx = (raw_start_idx..=eval_start_idx)
        .find(|&idx| {
            obs_window
                .state_snapshot_at(idx)
                .is_some_and(|(snap_epoch, _)| snap_epoch == cur_epoch)
        })
        .unwrap_or(raw_start_idx);
    let w_replay = obs_window.len() - start_idx;

    let max_sym_count = frequencies(
        obs_window.frames()[eval_start_idx..]
            .iter()
            .map(|f| width.normalize(f[usize::from(out_port)])),
    )
    .values()
    .copied()
    .max()
    .unwrap_or(0);
    let e_const_mode = w_diag.saturating_sub(max_sym_count);

    let mut curr_state = ScalarState::new(editable.compiled());
    if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(start_idx)
        && snap_epoch == editable.structure_epoch()
    {
        let _ = curr_state.set_registers(editable.compiled(), snap_regs);
    }
    let num_outputs = usize::from(editable.compiled().num_outputs());
    let num_inputs = usize::from(editable.compiled().num_inputs());
    let driven_ports: Vec<bool> = (0..num_outputs)
        .map(|q| {
            let port_u16 = u16::try_from(q).expect("output port fits in u16");
            editable
                .circuit()
                .edges()
                .iter()
                .any(|edge| edge.dst == SignalSink::BoundaryOut(port_u16))
        })
        .collect();
    let mut curr_pred = vec![0u64; num_outputs];
    let mut e_curr_by_port = vec![0usize; num_outputs];
    let comparators = editable.economy().comparators();
    let mut e_comp_curr = vec![0usize; comparators.len()];
    let comp_cone_edges = comparator_cone_edges(editable.circuit(), comparators);
    let mut curr_scorer = PointForecastScorer::new(width, economy_config.null_model);

    let can_fast_comb = comparators.is_empty()
        && editable.circuit().wire_delay() == WireDelayMode::Combinational
        && is_epoch_1
            == !driven_ports
                .get(usize::from(out_port))
                .copied()
                .unwrap_or(false);
    let mut norm_inputs = if can_fast_comb {
        Vec::with_capacity(w_replay * num_inputs)
    } else {
        Vec::new()
    };
    let mut out_pred_trace = if can_fast_comb {
        Vec::with_capacity(w_replay)
    } else {
        Vec::new()
    };
    let mut out_truth_trace = if can_fast_comb {
        Vec::with_capacity(w_replay)
    } else {
        Vec::new()
    };

    let mut e_curr = 0usize;
    let mut flux_curr = 0.0;
    let curr_node_count = editable.circuit().node_count() as u64;
    for i in 0..w_replay {
        let idx = start_idx + i;
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        let truth = &obs_window.frames()[idx];
        if !audit.try_reserve_replay(curr_node_count) {
            break;
        }
        let _ = curr_state.step(editable.compiled(), input, &mut curr_pred);
        let p_curr = if is_epoch_1 {
            0
        } else {
            curr_pred[usize::from(out_port)]
        };
        let p_truth = truth[usize::from(out_port)];
        if can_fast_comb {
            for (c, &inp) in input.iter().take(num_inputs).enumerate() {
                norm_inputs.push(editable.circuit().input_width(c as u16).normalize(inp));
            }
            out_pred_trace.push(p_curr);
            out_truth_trace.push(p_truth);
        }
        let reward_curr = if is_epoch_1 {
            curr_scorer.null_model_mut().observe_and_surprisal(p_truth);
            0.0
        } else {
            score_with_reward_mode(
                &mut curr_scorer,
                economy_config.reward_mode,
                width,
                p_curr,
                p_truth,
            )
        };
        if idx >= eval_start_idx {
            for (q, e_port) in e_curr_by_port.iter_mut().enumerate() {
                let port_w = editable.circuit().output_width(q as u16);
                if driven_ports[q]
                    && q < truth.len()
                    && port_w.normalize(curr_pred[q]) != port_w.normalize(truth[q])
                {
                    *e_port += 1;
                }
            }
            if !comparators.is_empty() {
                let wires = curr_state.wire_values();
                for (m, comp) in comparators.iter().enumerate() {
                    let sub_in = &editable.compiled().node_input_wires()[comp.sub_node.index()];
                    let comp_w = editable.circuit().output_width(comp.target_port);
                    if sub_in.len() >= 2
                        && comp_w.normalize(wires[sub_in[0]]) != comp_w.normalize(wires[sub_in[1]])
                    {
                        e_comp_curr[m] += 1;
                    }
                }
            }
            if width.normalize(p_curr) != width.normalize(p_truth) {
                e_curr += 1;
            }
            flux_curr += reward_curr;
        }
    }

    let l_curr = circuit_code_bits_with_tax(editable.circuit(), 0, economy_config.split_code_tax);
    let facts_curr = facts_code_bits(width, w_diag as u64, e_curr as u64);
    let survivor_map: Vec<Option<NodeId>> = (0..editable.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();

    BaselineReplayMetrics {
        e_curr,
        e_const_mode,
        flux_curr,
        l_curr,
        facts_curr,
        driven_ports,
        e_curr_by_port,
        e_comp_curr,
        comp_cone_edges,
        start_idx,
        eval_start_idx,
        eval_offset: eval_start_idx - start_idx,
        w_diag,
        w_replay,
        num_inputs,
        can_fast_comb,
        norm_inputs,
        out_pred_trace,
        out_truth_trace,
        survivor_map,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn replay_causal_tick(
    sim: &mut EditableCircuit,
    input: &[u64],
    truth: &[u64],
    predictions: &mut [u64],
    zeros_maint: &[f64],
    targets: &[ComparatorTarget],
    sample_count: usize,
    economy_config: &EconomyConfig,
    seed_bank: SeedBank,
    step_seed: u64,
    score_tick: bool,
    compute_ancestry: bool,
    comp_capture_idx: Option<usize>,
    sink_port: Option<usize>,
    audit: &mut GrowthEvalAudit,
) -> Option<(Vec<f64>, Option<f64>, Option<f64>)> {
    let _clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    let num_outputs = usize::from(sim.compiled().num_outputs());
    if !audit.try_reserve_replay(sim.circuit().node_count() as u64) {
        return None;
    }
    sim.step(input, predictions).ok()?;
    let node_outs = node_output_values(sim.circuit(), sim.state());
    sim.economy_mut().record_activity(&node_outs).ok()?;
    if !compute_ancestry {
        return Some((Vec::new(), None, None));
    }
    let eff_samples = sample_count.min(RING_SIM_SENSITIVITY_SAMPLES);
    let est_sens = sim.wake_sensitivity_node_evals(eff_samples, targets);
    if !audit.can_afford(est_sens) {
        audit.budget_cap_hit = true;
        return None;
    }
    if targets.is_empty() {
        let snapshot = sim
            .sensitivity_at(
                sim.state(),
                seed_bank,
                step_seed,
                eff_samples,
                &[],
                &mut audit.sensitivity_node_evals,
            )
            .ok()?
            .base;
        let ancestry = assemble_causal_ancestry(
            sim.circuit(),
            sim.compiled(),
            sim.state(),
            &snapshot,
            &sim.economy().activity(),
            sim.economy().register_eligibility(),
            economy_config.trace_discount,
        )
        .ok()?;
        if !score_tick {
            for (reg, trace) in ancestry.next_register_eligibility.iter().enumerate() {
                sim.economy_mut()
                    .set_register_eligibility(reg, trace)
                    .ok()?;
            }
            return Some((Vec::new(), None, None));
        }
        let z_sink =
            sink_port.and_then(|q| ancestry.port_shares.get(q).map(|s| s.iter().sum::<f64>()));
        let mut port_rewards = vec![0.0; num_outputs];
        for q in 0..num_outputs {
            if q < truth.len() && ancestry.port_shares[q].iter().sum::<f64>() > 0.0 {
                port_rewards[q] = sim
                    .economy_mut()
                    .score_port_single(q, predictions[q], truth[q])
                    .ok()?;
            } else if q < truth.len() {
                let _ = sim.economy_mut().observe_unconnected_port(q, truth[q]);
            }
        }
        let econ_tick = sim
            .economy_mut()
            .apply_causal_tick(&port_rewards, &ancestry, zeros_maint)
            .ok()?;
        Some((econ_tick.node_credit, None, z_sink))
    } else {
        let wires = if score_tick {
            Some(sim.state().wire_values().to_vec())
        } else {
            None
        };
        let snapshot = sim
            .sensitivity_at(
                sim.state(),
                seed_bank,
                step_seed,
                eff_samples,
                targets,
                &mut audit.sensitivity_node_evals,
            )
            .ok()?;
        let ancestry = assemble_causal_ancestry_with_comparators(
            sim.circuit(),
            sim.compiled(),
            sim.state(),
            &snapshot,
            &sim.economy().activity(),
            sim.economy().register_eligibility(),
            economy_config.trace_discount,
            targets,
            false,
        )
        .ok()?;
        let z_tick = comp_capture_idx.map(|m| {
            let comp = &sim.economy().comparators()[m];
            ancestry.comparator_shares[m]
                .iter()
                .enumerate()
                .filter(|&(u, _)| u != comp.sub_node.index() && u != comp.eqz_node.index())
                .map(|(_, &s)| s)
                .sum()
        });
        if !score_tick {
            for (reg, trace) in ancestry.base.next_register_eligibility.iter().enumerate() {
                sim.economy_mut()
                    .set_register_eligibility(reg, trace)
                    .ok()?;
            }
            return Some((Vec::new(), z_tick, None));
        }
        let z_sink = sink_port.and_then(|q| {
            ancestry
                .base
                .port_shares
                .get(q)
                .map(|s| s.iter().sum::<f64>())
        });
        let mut port_rewards = vec![0.0; num_outputs];
        for q in 0..num_outputs {
            if q < truth.len() && ancestry.base.port_shares[q].iter().sum::<f64>() > 0.0 {
                port_rewards[q] = sim
                    .economy_mut()
                    .score_port_single(q, predictions[q], truth[q])
                    .ok()?;
            } else if q < truth.len() {
                let _ = sim.economy_mut().observe_unconnected_port(q, truth[q]);
            }
        }
        let wires = wires.as_deref()?;
        let mut pri_vals = Vec::with_capacity(targets.len());
        let mut alt_vals = Vec::with_capacity(targets.len());
        let mut eqz_vals = Vec::with_capacity(targets.len());
        for comp in sim.economy().comparators() {
            let sub_in = &sim.compiled().node_input_wires()[comp.sub_node.index()];
            pri_vals.push(wires[sub_in[0]]);
            alt_vals.push(wires[sub_in[1]]);
            eqz_vals.push(node_outs[comp.eqz_node.index()]);
        }
        let fact_slice = truth.get(..num_outputs).unwrap_or(truth);
        let comp_obs = sim
            .economy_mut()
            .observe_comparators(&pri_vals, &alt_vals, &eqz_vals, Some(fact_slice))
            .ok()?;
        let econ_tick = sim
            .economy_mut()
            .apply_causal_tick_with_comparators(
                &port_rewards,
                &comp_obs.rewards,
                comp_obs.agreements,
                comp_obs.disagreements,
                &ancestry,
                zeros_maint,
            )
            .ok()?;
        Some((econ_tick.node_credit, z_tick, z_sink))
    }
}

/// Unified Stage-2 / Stage-3 decidability law for per-node debt amortization (`M2B-B1` + `M2B-C1`).
///
/// For the new-node set `V_new` (`!is_survivor`), with per-node marginal debt `ΔL_v`, measured positive
/// credit rate `r̂_v⁺` and measured mean sink causal ancestry `z_tot >= 1`:
///
/// * free-rider rejection: any `r̂_v⁺ <= 0` (or non-finite) rejects immediately;
/// * Clause (i) (subgraph epistemic crossover, anti-noise):
///   `t_cone = d_cone + ceil(Σ ΔL_v / Σ r̂_v⁺) <= 2 W_obs`;
/// * Clause (ii) (per-node causal-dilution ceiling, anti-parasite):
///   `t_juv = max(t_base, max_v (d_cone + ceil(ΔL_v / r̂_v⁺))) <= ceil(2 W_obs · max(t_base / t_juv,min, z_tot))`.
///
/// Either bound binding emits `candidate_undecidable += 1` and rejects.
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_debt_amortization_juvenile_ticks(
    is_survivor: &[bool],
    node_debts: &[f64],
    pos_credit_sums: &[f64],
    eval_ticks: usize,
    d_cone: usize,
    base_eff_juv: u32,
    z_tot: f64,
    width: Width,
    economy_config: &EconomyConfig,
    growth_config: &GrowthConfig,
    telemetry: Option<&mut SproutTelemetry>,
) -> Option<u32> {
    if eval_ticks == 0 {
        return None;
    }
    let w_obs = observation_horizon_for_width(width, economy_config, growth_config);
    let ceiling = w_obs.saturating_mul(2);
    let eval_ticks_f64 = eval_ticks as f64;
    let mut max_amort_ticks = 0usize;
    let mut sum_debt = 0.0f64;
    let mut sum_rate = 0.0f64;
    let mut undecidable = false;
    for (idx, &surv) in is_survivor.iter().enumerate() {
        if surv {
            continue;
        }
        let r_hat_plus = pos_credit_sums.get(idx).copied().unwrap_or(0.0) / eval_ticks_f64;
        if !r_hat_plus.is_finite() || r_hat_plus <= 0.0 {
            return None;
        }
        let debt_v = node_debts.get(idx).copied().unwrap_or(0.0).max(0.0);
        sum_debt += debt_v;
        sum_rate += r_hat_plus;
        if debt_v > 0.0 {
            let ceil_ticks = (debt_v / r_hat_plus).ceil();
            if !ceil_ticks.is_finite() {
                undecidable = true;
            } else {
                max_amort_ticks = max_amort_ticks.max(ceil_ticks as usize);
            }
        }
    }
    let cone_amort = if sum_debt > 0.0 {
        (sum_debt / sum_rate).ceil()
    } else {
        0.0
    };
    let t_cone_ok = cone_amort.is_finite() && (d_cone as f64) + cone_amort <= ceiling as f64;

    let t_base = f64::from(base_eff_juv);
    let t_min = f64::from(economy_config.juvenile_ticks);
    let base_ratio = if t_min > 0.0 { t_base / t_min } else { 1.0 };
    let scale = base_ratio.max(z_tot).max(1.0);
    let h_node = ((ceiling as f64) * scale).ceil();
    let t_debt = d_cone.saturating_add(max_amort_ticks);
    let t_juv = (base_eff_juv as usize).max(t_debt);
    let t_node_ok = h_node.is_finite() && (t_debt as f64) <= h_node && (t_juv as f64) <= h_node;

    if undecidable || !t_cone_ok || !t_node_ok {
        if let Some(tel) = telemetry {
            tel.candidate_undecidable += 1;
        }
        return None;
    }
    u32::try_from(t_juv).ok()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn verify_stage2_debt_amortization_and_survival(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    staged: &Circuit,
    staged_compiled: &crate::substrate::CompiledCircuit,
    baseline: &BaselineReplayMetrics,
    out_port: u16,
    d_cone: usize,
    base_eff_juv: u32,
    telemetry: Option<&mut SproutTelemetry>,
    audit: &mut GrowthEvalAudit,
) -> Option<u32> {
    let old_n = editable.circuit().node_count();
    let old_to_new: Vec<Option<NodeId>> = (0..old_n).map(|i| Some(NodeId(i as u32))).collect();
    let mut sim_template = editable.clone();
    sim_template
        .recompile_preserving_state(staged.clone(), &old_to_new)
        .ok()?;
    let mut sim_ledger = MarginalDebtLedger {
        last_committed_code_bits: baseline.l_curr,
        ..MarginalDebtLedger::default()
    };
    sim_ledger.on_sprout(
        sim_template.circuit(),
        economy_config.split_code_tax,
        &old_to_new,
    );
    sim_template.equalise_call_debts(&mut sim_ledger);
    sim_template
        .economy_mut()
        .assign_sprout_debts(&sim_ledger.node_debts);

    let num_outputs = usize::from(staged_compiled.num_outputs());
    for q in 0..num_outputs {
        if port_cone_changed(
            editable.circuit(),
            sim_template.circuit(),
            &old_to_new,
            q as u16,
        ) {
            sim_template
                .economy_mut()
                .port_scorer_mut(q)
                .reset_predictor_counts();
        }
    }

    let node_count = sim_template.circuit().node_count();
    let is_survivor: Vec<bool> = (0..node_count).map(|idx| idx < old_n).collect();
    let targets = sim_template.comparator_targets();
    let zeros_maint = vec![0.0; node_count];
    let mut predictions = vec![0u64; num_outputs];
    let seed_bank = SeedBank::new(0);
    let sample_count = growth_config.sensitivity_sample_count;
    let w_obs = obs_window.len();
    let replay_start = baseline.start_idx;
    let eval_start = baseline.eval_start_idx;

    let seed_stage2_regs = |sim_mut: &mut EditableCircuit, align_idx: usize| {
        let fresh = ScalarState::new(staged_compiled);
        let mut staged_regs = fresh.registers().to_vec();
        if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(align_idx)
            && snap_epoch == editable.structure_epoch()
        {
            let reg_map = register_mapping(
                editable.circuit(),
                staged,
                editable.compiled(),
                staged_compiled,
                &old_to_new,
            );
            for (old_r, new_r) in reg_map.iter().enumerate() {
                if let Some(nr) = new_r
                    && old_r < snap_regs.len()
                    && *nr < staged_regs.len()
                {
                    staged_regs[*nr] = snap_regs[old_r];
                }
            }
        }
        let _ = sim_mut.set_registers(&staged_regs);
    };

    // Pass 1: Replay `staged` over `obs_window` to measure per-node positive credit rate `r_hat_v^+`.
    let mut r_sim = sim_template.clone();
    for (idx, &surv) in is_survivor.iter().enumerate() {
        if !surv && let Some(node_econ) = r_sim.economy_mut().node_mut(idx) {
            node_econ.juvenile_ticks = (w_obs as u32).saturating_add(1);
        }
    }
    seed_stage2_regs(&mut r_sim, replay_start);
    let mut pos_credit_sums = vec![0.0; node_count];
    let mut z_tot_sum = 0.0f64;
    let mut eval_ticks = 0usize;
    for idx in replay_start..w_obs {
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        let truth = &obs_window.frames()[idx];
        let score_tick = idx >= eval_start;
        let compute_ancestry = d_cone > 0 || score_tick;
        let (node_credit, _, z_sink) = replay_causal_tick(
            &mut r_sim,
            input,
            truth,
            &mut predictions,
            &zeros_maint,
            &targets,
            sample_count,
            economy_config,
            seed_bank,
            idx as u64,
            score_tick,
            compute_ancestry,
            None,
            Some(usize::from(out_port)),
            audit,
        )?;
        if score_tick {
            for (v, &c) in node_credit.iter().enumerate() {
                pos_credit_sums[v] += c.max(0.0);
            }
            z_tot_sum += z_sink.unwrap_or(0.0);
            eval_ticks += 1;
        }
    }
    let z_tot = if eval_ticks > 0 {
        (z_tot_sum / eval_ticks as f64).max(1.0)
    } else {
        1.0
    };

    let t_juv = compute_debt_amortization_juvenile_ticks(
        &is_survivor,
        &sim_ledger.node_debts,
        &pos_credit_sums,
        eval_ticks,
        d_cone,
        base_eff_juv,
        z_tot,
        staged.output_width(out_port),
        economy_config,
        growth_config,
        telemetry,
    )?;

    // Pass 2: Simulate `t_juv` replay ticks with `juvenile_ticks = t_juv` on `V_new` and verify
    // `energy > sim_ledger.node_debts[idx]` for every new node prior to commit.
    let mut grad_sim = sim_template;
    let sim_circuit = grad_sim.circuit().clone();
    assign_stage3_juvenile_ticks(
        &sim_circuit,
        grad_sim.economy_mut(),
        &is_survivor,
        t_juv,
        economy_config,
        growth_config,
    );
    seed_stage2_regs(&mut grad_sim, replay_start);

    let j_ticks = t_juv as usize;
    let w_span = w_obs.saturating_sub(replay_start).max(1);
    let reactive_warmup = d_cone.min(w_span / 2);
    let settled_chunk = w_span.saturating_sub(reactive_warmup).max(1);
    let sim_node_count = sim_circuit.node_count() as u64;
    for step_idx in 0..j_ticks {
        let frame_idx = if step_idx < w_span {
            replay_start + step_idx
        } else {
            let offset = (step_idx - w_span) % settled_chunk;
            if offset == 0 {
                seed_stage2_regs(&mut grad_sim, replay_start);
                let _eval_clock = crate::structural::phase_clock::enter_node_eval();
                for w in 0..reactive_warmup {
                    let w_idx = replay_start + w;
                    let w_in = if w_idx == 0 {
                        obs_window.prior_frame()
                    } else {
                        &obs_window.frames()[w_idx - 1]
                    };
                    if !audit.try_reserve_replay(sim_node_count) {
                        return None;
                    }
                    grad_sim.step(w_in, &mut predictions).ok()?;
                }
            }
            replay_start + reactive_warmup + offset
        };
        let input = if frame_idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[frame_idx - 1]
        };
        let truth = &obs_window.frames()[frame_idx];
        replay_causal_tick(
            &mut grad_sim,
            input,
            truth,
            &mut predictions,
            &zeros_maint,
            &targets,
            sample_count,
            economy_config,
            seed_bank,
            step_idx as u64,
            true,
            true,
            None,
            None,
            audit,
        )?;
    }

    let survived = is_survivor
        .iter()
        .enumerate()
        .filter(|&(_, &surv)| !surv)
        .all(|(idx, _)| grad_sim.economy().nodes()[idx].energy > sim_ledger.node_debts[idx]);
    survived.then_some(t_juv)
}
