use super::*;

pub(super) struct EvaluatedStage3Pre {
    pub(super) staged: Circuit,
    pub(super) old_to_new: Vec<Option<NodeId>>,
    pub(super) sub_node: NodeId,
    pub(super) eqz_node: NodeId,
    pub(super) alt_src: SignalSource,
    pub(super) alt_channel_mask: u64,
    pub(super) e_alt_diag: usize,
    pub(super) j_cand: f64,
    pub(super) tier: u8,
    pub(super) autonomous_ring: Option<(usize, Vec<u64>, Vec<NodeId>)>,
    pub(super) primary_tph_split: Option<NodeId>,
}

pub(super) fn port_comparator_root_sinks(
    _circuit: &Circuit,
    target_port: u16,
    comparator_sub_nodes: &[NodeId],
) -> Vec<SignalSink> {
    let mut sinks = vec![SignalSink::BoundaryOut(target_port)];
    for &sub_node in comparator_sub_nodes {
        sinks.push(SignalSink::NodeIn {
            node: sub_node,
            port: 1,
        });
    }
    sinks
}

pub(super) fn feature_channel_mask(sf: &SourceFeature, circuit: &Circuit) -> Option<u64> {
    match sf {
        SourceFeature::BoundaryIn(c) | SourceFeature::LagIn { channel: c, .. } => {
            if usize::from(*c) < 64 {
                Some(1u64 << c)
            } else {
                Some(0)
            }
        }
        SourceFeature::NodeOut { node, port } => Some(cone_channel_mask(
            circuit,
            SignalSource::NodeOut {
                node: *node,
                port: *port,
            },
        )),
        SourceFeature::LagYhat { .. } | SourceFeature::LagRes { .. } => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_masked_stage3_pool(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    out_port: u16,
    max_tau: u8,
    excl: &crate::structural::graph_edit::DerivationConeInfo,
    comparator_nodes: &BTreeSet<NodeId>,
    allow_cross_width: bool,
) -> Vec<ResidualFeature> {
    let circuit = editable.circuit();
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let raw = diag.build_signal_pool_with_width_mode(
        circuit,
        obs_window,
        out_port,
        max_tau,
        Some(editable.economy()),
        allow_cross_width,
    );
    raw.into_iter()
        .filter(|feat| {
            let Some(sf) = SourceFeature::parse(&feat.name) else {
                return false;
            };
            match sf {
                SourceFeature::LagYhat { .. } | SourceFeature::LagRes { .. } => false,
                SourceFeature::NodeOut { node, port } => {
                    if excl.excl_nodes.contains(&node) || comparator_nodes.contains(&node) {
                        return false;
                    }
                    // Also reject if any reactive leaf in `node`'s cone collides with `L_excl`.
                    let mut dummy_sink = Vec::new();
                    for edge in circuit.edges() {
                        if edge.src == (SignalSource::NodeOut { node, port }) {
                            dummy_sink.push(edge.dst);
                        }
                    }
                    let node_info = if let Some(&dst) = dummy_sink.first() {
                        derivation_cone_info(circuit, &[dst])
                    } else {
                        derivation_cone_info(circuit, &[])
                    };
                    node_info
                        .excl_reactive_leaves
                        .is_disjoint(&excl.excl_reactive_leaves)
                }
                SourceFeature::BoundaryIn(c) => {
                    is_tph || !excl.excl_reactive_leaves.contains(&(c, 0))
                }
                SourceFeature::LagIn { channel, tau } => {
                    is_tph
                        || !excl
                            .excl_reactive_leaves
                            .contains(&(channel, usize::from(tau)))
                }
            }
        })
        .collect()
}

pub(super) fn diagnose_stage3_values(
    width: Width,
    truth: &[u64],
    features: &[ResidualFeature],
    config: GrowthConfig,
    min_tau: u8,
    max_tau: u8,
) -> Result<ResidualDiagnostics, GrowthError> {
    if truth.is_empty() {
        return Err(GrowthError::EmptyTrace);
    }
    let truth_norm: Vec<u64> = truth.iter().map(|&v| width.normalize(v)).collect();
    let zero_error = truth_norm.iter().all(|&v| v == 0);
    let res_ctx = ResidualContext::new_with_config(&truth_norm, width, config);
    let len = truth_norm.len();

    let filter_band = min_tau > 1;
    let mut in_band_flags = vec![false; features.len()];
    if filter_band {
        for (idx, feat) in features.iter().enumerate() {
            let lag = feature_lag(feat);
            in_band_flags[idx] = lag >= min_tau && lag <= max_tau;
        }
    }

    let mut norm_pool = vec![0u64; features.len() * len];
    for (idx, feat) in features.iter().enumerate() {
        let dst = &mut norm_pool[idx * len..(idx + 1) * len];
        for (slot, &val) in dst.iter_mut().zip(&feat.values) {
            *slot = width.normalize(val);
        }
    }

    let mut scratch = DiagnosticScratch::default();
    let mut scores = score_feature_pool(
        &res_ctx,
        &truth_norm,
        features.len(),
        &norm_pool,
        filter_band.then_some(in_band_flags.as_slice()),
        &mut scratch,
    );
    scores.sort_by(|left, right| {
        right
            .corrected_mutual_information_bits
            .total_cmp(&left.corrected_mutual_information_bits)
            .then_with(|| right.match_gain.cmp(&left.match_gain))
            .then_with(|| left.feature_indices.cmp(&right.feature_indices))
    });

    let passing_count = scores
        .iter()
        .filter(|s| candidate_passes_diagnostic(s, width, len, config))
        .count();
    let cap = config.candidate_feature_cap.max(1);
    let candidate_list_truncated = passing_count > cap;
    let candidate_features: Vec<FeatureScore> = scores
        .into_iter()
        .filter(|s| candidate_passes_diagnostic(s, width, len, config))
        .take(cap)
        .collect();
    let best_feature = candidate_features.first().cloned();
    let secondary_feature = candidate_features.get(1).cloned();
    let growth_criterion_met = !zero_error && best_feature.is_some();

    Ok(ResidualDiagnostics {
        sample_count: len,
        residual_entropy_bits: res_ctx.entropy_bits,
        constant_offset: res_ctx.constant_offset,
        zero_error,
        lagged_mutual_information_bits: Vec::new(),
        best_feature,
        secondary_feature,
        candidate_features,
        growth_criterion_met,
        candidate_list_truncated,
    })
}

/// Returns `true` if every non-boundary-`Split` node in `out_port`'s upstream cone is mature.
pub(crate) fn port_primary_cone_is_mature(
    circuit: &Circuit,
    economy: &EconomyState,
    out_port: u16,
) -> bool {
    let (cone_nodes, _) = port_upstream_cone_and_edges(circuit, out_port);
    cone_nodes.iter().all(|&node| {
        is_pure_boundary_split(circuit, node)
            || economy
                .nodes()
                .get(node.index())
                .is_none_or(|n| n.juvenile_ticks == 0)
    })
}

/// Assigns Stage 3 juvenile maturation ticks to every new node (`!is_survivor`) matching the
/// checked graduation horizon `eff_juv`.
pub(crate) fn assign_stage3_juvenile_ticks(
    _circuit: &Circuit,
    economy: &mut EconomyState,
    is_survivor: &[bool],
    eff_juv: u32,
    _economy_config: &EconomyConfig,
    _growth_config: &GrowthConfig,
) {
    for (idx, &surv) in is_survivor.iter().enumerate() {
        if surv {
            continue;
        }
        if let Some(node_econ) = economy.node_mut(idx) {
            node_econ.juvenile_ticks = eff_juv;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage3_measure_z_alt_and_survive(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    primary_channel_mask: u64,
    pre: &EvaluatedStage3Pre,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<(usize, f64, u32)> {
    let staged = &pre.staged;
    let is_tph = staged.wire_delay() == WireDelayMode::TicksPerHop;
    let d_alt = source_register_depth(staged, pre.alt_src) + usize::from(is_tph);

    let mut sim = editable.clone();
    sim.recompile_preserving_state(staged.clone(), &pre.old_to_new)
        .ok()?;
    let l_curr = circuit_code_bits_with_tax(editable.circuit(), 0, economy_config.split_code_tax);
    let mut sim_ledger = MarginalDebtLedger {
        last_committed_code_bits: l_curr,
        ..MarginalDebtLedger::default()
    };
    sim_ledger.on_sprout(
        sim.circuit(),
        economy_config.split_code_tax,
        &pre.old_to_new,
    );
    sim.equalise_call_debts(&mut sim_ledger);
    sim.economy_mut()
        .assign_sprout_debts(&sim_ledger.node_debts);

    stage3_simulate_z_alt_and_survive(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn stage3_simulate_z_alt_and_survive(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    primary_channel_mask: u64,
    pre: &EvaluatedStage3Pre,
    d_alt: usize,
    mut sim: EditableCircuit,
    sim_ledger: MarginalDebtLedger,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<(usize, f64, u32)> {
    let staged = &pre.staged;
    let num_outputs = usize::from(staged.num_outputs());
    let w_replay = obs_window.len();
    let w_diag = effective_diagnostic_window(staged.output_width(out_port), growth_config)
        .min(w_replay)
        .max(1);
    let eval_start = w_replay.saturating_sub(w_diag);
    let cur_epoch = editable.structure_epoch();
    let start_idx = (0..=eval_start)
        .find(|&idx| {
            obs_window
                .state_snapshot_at(idx)
                .is_some_and(|(snap_epoch, _)| snap_epoch == cur_epoch)
        })
        .unwrap_or(0);
    let replay_frames = &obs_window.frames()[start_idx..];
    let replay_len = replay_frames.len();
    let replay_start_tick = obs_window.start_tick() + start_idx as u64;
    let replay_prior_frame = if start_idx == 0 {
        obs_window.prior_frame()
    } else {
        &obs_window.frames()[start_idx - 1]
    };
    let rel_eval_start = eval_start
        .saturating_sub(start_idx)
        .max(d_alt.min(replay_len.saturating_sub(1)));

    let mut is_survivor = vec![false; sim.circuit().node_count()];
    for &mapped in pre.old_to_new.iter().flatten() {
        if mapped.index() < is_survivor.len() {
            is_survivor[mapped.index()] = true;
        }
    }

    let comp_idx = sim
        .register_comparator(
            pre.sub_node,
            pre.eqz_node,
            out_port,
            primary_channel_mask,
            pre.alt_channel_mask,
        )
        .ok()?;

    let seed_regs = |sim_mut: &mut EditableCircuit, align_tick: u64| -> bool {
        let mut regs = sim_mut.state().registers().to_vec();
        if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(start_idx)
            && snap_epoch == editable.structure_epoch()
        {
            if let Some(split_node) = pre.primary_tph_split
                && let Some(adj_regs) =
                    crate::structural::graph_edit::advance_tph_autonomous_ring_phase(
                        editable.circuit(),
                        editable.compiled(),
                        snap_regs,
                        sim_mut.circuit(),
                        sim_mut.compiled(),
                        &pre.old_to_new,
                        out_port,
                        split_node,
                        pre.sub_node,
                    )
            {
                regs = adj_regs;
            } else {
                let reg_map = register_mapping(
                    editable.circuit(),
                    sim_mut.circuit(),
                    editable.compiled(),
                    sim_mut.compiled(),
                    &pre.old_to_new,
                );
                for (old_r, new_r) in reg_map.iter().enumerate() {
                    if let Some(nr) = new_r
                        && old_r < snap_regs.len()
                    {
                        regs[*nr] = snap_regs[old_r];
                    }
                }
            }
        }
        if let Some((period, ref mu, ref delay_nodes)) = pre.autonomous_ring {
            for (j, &delay_node) in delay_nodes.iter().enumerate() {
                let Some(reg_idx) = explicit_delay_register_index(sim_mut.circuit(), delay_node)
                else {
                    return false;
                };
                regs[reg_idx] = mu[((align_tick as usize) + (period - 1 - j)) % period];
            }
        }
        sim_mut.set_registers(&regs).is_ok()
    };

    // Pass 1: Measure empirical steady-state `Z_alt` and per-node positive credit rates `r_hat_v^+`
    // over `rel_eval_start..replay_len` (`M2B-D1` & `M2B-B1`).
    let mut z_sim = sim.clone();
    for (idx, &surv) in is_survivor.iter().enumerate() {
        if !surv && let Some(node_econ) = z_sim.economy_mut().node_mut(idx) {
            node_econ.juvenile_ticks = (replay_len as u32).saturating_add(1);
        }
    }
    if !seed_regs(&mut z_sim, replay_start_tick) {
        return None;
    }
    let targets = z_sim.comparator_targets();
    let seed_bank = SeedBank::new(0);
    let sample_count = growth_config.sensitivity_sample_count;
    let node_count = sim.circuit().node_count();
    let zeros_maint = vec![0.0; node_count];
    let mut predictions = vec![0u64; num_outputs];
    let mut z_sum = 0.0f64;
    let mut z_ticks = 0usize;
    let mut pos_credit_sums = vec![0.0; node_count];
    let mut eval_ticks = 0usize;
    for (idx, frame) in replay_frames.iter().enumerate() {
        let input = if idx == 0 {
            replay_prior_frame
        } else {
            &replay_frames[idx - 1]
        };
        let score_tick = idx >= rel_eval_start;
        let compute_ancestry = d_alt > 0 || score_tick;
        let (node_credit, z_tick, _) = replay_causal_tick(
            &mut z_sim,
            input,
            frame,
            &mut predictions,
            &zeros_maint,
            &targets,
            sample_count,
            economy_config,
            seed_bank,
            idx as u64,
            score_tick,
            compute_ancestry,
            Some(comp_idx),
            None,
            audit,
        )?;
        if score_tick {
            if let Some(zt) = z_tick {
                z_sum += zt;
                z_ticks += 1;
            }
            for (v, &c) in node_credit.iter().enumerate() {
                pos_credit_sums[v] += c.max(0.0);
            }
            eval_ticks += 1;
        }
    }
    let z_alt = if z_ticks > 0 {
        z_sum / (z_ticks as f64)
    } else {
        0.0
    };
    let base_eff_juv =
        effective_comparator_juvenile_ticks(d_alt, z_alt, economy_config, growth_config);
    let eff_juv = if economy_config.juvenile_ticks > 0 && is_survivor.iter().any(|&s| !s) {
        compute_debt_amortization_juvenile_ticks(
            &is_survivor,
            &sim_ledger.node_debts,
            &pos_credit_sums,
            eval_ticks,
            d_alt,
            base_eff_juv,
            (z_alt + COMPARATOR_PRIMITIVE_COUNT as f64).max(1.0),
            staged.output_width(out_port),
            economy_config,
            growth_config,
            Some(telemetry),
        )?
    } else {
        base_eff_juv
    };

    // Pass 2: Simulate buffered graduation survival across `eff_juv` ticks.
    let sim_circuit = sim.circuit().clone();
    assign_stage3_juvenile_ticks(
        &sim_circuit,
        sim.economy_mut(),
        &is_survivor,
        eff_juv,
        economy_config,
        growth_config,
    );
    if eff_juv == 0 {
        let ok = is_survivor
            .iter()
            .enumerate()
            .filter(|&(_, &surv)| !surv)
            .all(|(idx, _)| sim.economy().nodes()[idx].energy > sim_ledger.node_debts[idx]);
        return ok.then_some((d_alt, z_alt, eff_juv));
    }

    if !seed_regs(&mut sim, replay_start_tick) {
        return None;
    }
    let j_ticks = eff_juv as usize;
    let ring_period = pre.autonomous_ring.as_ref().map(|(p, _, _)| *p);
    let cycle_len = ring_period
        .map(|p| (replay_len - (replay_len % p)).max(p).min(replay_len))
        .unwrap_or(replay_len);
    let reactive_warmup = d_alt.min(replay_len / 2);
    let settled_chunk = replay_len.saturating_sub(reactive_warmup).max(1);

    let sim_node_count = sim_circuit.node_count() as u64;
    for step_idx in 0..j_ticks {
        let frame_idx = if ring_period.is_some() {
            step_idx % cycle_len
        } else if step_idx < replay_len {
            step_idx
        } else {
            let offset = (step_idx - replay_len) % settled_chunk;
            if offset == 0 {
                // Re-prime reactive delay registers cleanly on a shadow pass to avoid wrap discontinuity.
                if !seed_regs(&mut sim, replay_start_tick) {
                    return None;
                }
                let _eval_clock = crate::structural::phase_clock::enter_node_eval();
                for w in 0..reactive_warmup {
                    let w_in = if w == 0 {
                        replay_prior_frame
                    } else {
                        &replay_frames[w - 1]
                    };
                    if !audit.try_reserve_replay(sim_node_count) {
                        return None;
                    }
                    sim.step(w_in, &mut predictions).ok()?;
                }
            }
            reactive_warmup + offset
        };

        let input = if frame_idx == 0 {
            replay_prior_frame
        } else {
            &replay_frames[frame_idx - 1]
        };
        let truth = &replay_frames[frame_idx];
        replay_causal_tick(
            &mut sim,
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
        .all(|(idx, _)| sim.economy().nodes()[idx].energy > sim_ledger.node_debts[idx]);
    survived.then_some((d_alt, z_alt, eff_juv))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_stage3_candidate_pre(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    primary_channel_mask: u64,
    excl: &crate::structural::graph_edit::DerivationConeInfo,
    baseline: &BaselineReplayMetrics,
    e_null_diag: usize,
    staged: Circuit,
    spliced: crate::structural::graph_edit::SplicedComparator,
    alt_src: SignalSource,
    autonomous_ring: Option<(usize, Vec<u64>, Vec<NodeId>)>,
    blocked_by_max_nodes: &mut usize,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<Result<EvaluatedStage3Pre, ()>> {
    let max_nodes = effective_max_nodes(staged.num_inputs(), growth_config);
    if staged.node_count() > max_nodes {
        *blocked_by_max_nodes += 1;
        return None;
    }

    // TicksPerHop structural phase safety: disallow inserting an uncompensated `Split` on any
    // pre-existing active source edge (which adds +1 register hop and causes live flush errors).
    if staged.wire_delay() == WireDelayMode::TicksPerHop {
        let pre_circuit = editable.circuit();
        let pre_count = pre_circuit.node_count();
        let allowed_ring_split = spliced
            .inserted_split
            .filter(|_| spliced.primary_autonomous_shifted);
        for idx in pre_count..staged.node_count() {
            if staged.nodes()[idx] != Primitive::Split {
                continue;
            }
            let new_split = NodeId(u32::try_from(idx).expect("fits in u32"));
            if Some(new_split) == allowed_ring_split {
                continue;
            }
            let Some(in_edge) = staged.edges().iter().find(|e| {
                e.dst
                    == SignalSink::NodeIn {
                        node: new_split,
                        port: 0,
                    }
            }) else {
                continue;
            };
            if pre_circuit.edges().iter().any(|e| e.src == in_edge.src) {
                return None;
            }
        }
    }

    // Layer 2 exact post-materialization causal-support disjointness audit.
    let alt_cone = derivation_cone_info(
        &staged,
        &[SignalSink::NodeIn {
            node: spliced.sub_node,
            port: 1,
        }],
    );
    if !alt_cone
        .excl_reactive_leaves
        .is_disjoint(&excl.excl_reactive_leaves)
    {
        return None;
    }
    if alt_cone
        .excl_nodes
        .iter()
        .any(|n| excl.excl_nodes.contains(n))
    {
        return None;
    }

    let old_to_new: Vec<Option<NodeId>> = (0..editable.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let protected_new_node = spliced
        .inserted_split
        .filter(|_| spliced.primary_autonomous_shifted);
    let start_snap = obs_window
        .state_snapshot_at(baseline.start_idx)
        .filter(|&(snap_epoch, _)| snap_epoch == editable.structure_epoch());
    let priming_plan = if start_snap.is_some() {
        match plan_non_surviving_register_priming(
            &staged,
            &old_to_new,
            protected_new_node,
            obs_window,
            editable.structure_epoch(),
            baseline.start_idx,
            baseline.eval_start_idx,
        ) {
            PrimingPlanOutcome::NotNeeded => None,
            PrimingPlanOutcome::Ready(plan) => Some(plan),
            PrimingPlanOutcome::Unavailable => {
                telemetry.candidate_undecidable += 1;
                return None;
            }
        }
    } else {
        None
    };
    let prime_steps = priming_plan.as_ref().map_or(0, |p| p.prime_steps);
    let prime_eval_cost = (prime_steps as u64).saturating_mul(staged.node_count() as u64);
    if !audit.can_afford(prime_eval_cost) {
        audit.budget_cap_hit = true;
        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        return Some(Err(()));
    }
    if !budget.try_consume((baseline.w_replay + prime_steps) as u64) {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        return Some(Err(()));
    }

    let Ok(staged_compiled) = staged.compile() else {
        return None;
    };
    let mut state = ScalarState::new(&staged_compiled);
    let seed_autonomous_ring_at = |idx: usize, regs: &mut [u64]| -> bool {
        if let Some((period, ref mu, ref delay_nodes)) = autonomous_ring {
            let align_tick = (obs_window.start_tick() as usize) + idx;
            for (j, &delay_node) in delay_nodes.iter().enumerate() {
                let Some(reg_idx) = explicit_delay_register_index(&staged, delay_node) else {
                    return false;
                };
                regs[reg_idx] = mu[(align_tick + (period - 1 - j)) % period];
            }
        }
        true
    };
    if let Some((_, snap_regs)) = start_snap {
        let reg_map = register_mapping(
            editable.circuit(),
            &staged,
            editable.compiled(),
            &staged_compiled,
            &old_to_new,
        );
        let seed_snapshot_regs = |snap: &[u64], regs: &mut Vec<u64>| {
            if let Some(split_node) = protected_new_node
                && let Some(adj_regs) =
                    crate::structural::graph_edit::advance_tph_autonomous_ring_phase(
                        editable.circuit(),
                        editable.compiled(),
                        snap,
                        &staged,
                        &staged_compiled,
                        &old_to_new,
                        out_port,
                        split_node,
                        spliced.sub_node,
                    )
            {
                *regs = adj_regs;
            } else {
                map_snapshot_regs_into(&reg_map, snap, regs);
            }
        };

        let mut regs = state.registers().to_vec();
        seed_snapshot_regs(snap_regs, &mut regs);
        if let Some(ref plan) = priming_plan {
            let structure_epoch = editable.structure_epoch();
            let mut ring_ok = true;
            if !prime_non_surviving_registers_with_plan(
                plan,
                &staged,
                &staged_compiled,
                &reg_map,
                protected_new_node,
                obs_window,
                baseline.start_idx,
                &mut regs,
                audit,
                |prime_idx, shadow| {
                    let mut shadow_regs = shadow.registers().to_vec();
                    if let Some((prime_epoch, prime_snap_regs)) =
                        obs_window.state_snapshot_at(prime_idx)
                        && prime_epoch == structure_epoch
                    {
                        seed_snapshot_regs(prime_snap_regs, &mut shadow_regs);
                    }
                    if !seed_autonomous_ring_at(prime_idx, &mut shadow_regs) {
                        ring_ok = false;
                        return false;
                    }
                    let _ = shadow.set_registers(&staged_compiled, &shadow_regs);
                    true
                },
            ) || !ring_ok
            {
                return None;
            }
        }
        if !seed_autonomous_ring_at(baseline.start_idx, &mut regs) {
            return None;
        }
        let _ = state.set_registers(&staged_compiled, &regs);
    } else if autonomous_ring.is_some() {
        let mut regs = state.registers().to_vec();
        if !seed_autonomous_ring_at(baseline.start_idx, &mut regs) {
            return None;
        }
        let _ = state.set_registers(&staged_compiled, &regs);
    }

    let num_outputs = usize::from(staged_compiled.num_outputs());
    let out_idx = usize::from(out_port);
    let mut pred = vec![0u64; num_outputs];
    let mut e_cand_by_port = vec![0usize; num_outputs];
    let mut e_alt_diag = 0usize;
    let mut disagree_diag = 0usize;
    let mut flux_alt = 0.0f64;
    let sub_alt_wire = staged_compiled.node_input_wires()[spliced.sub_node.index()][1];
    let out_w = staged.output_width(out_port);
    let mut alt_scorer = PointForecastScorer::new(
        out_w,
        editable.economy().scorers()[out_idx].null_model().kind(),
    );
    *alt_scorer.null_model_mut() = editable.economy().scorers()[out_idx].null_model().clone();

    let staged_nodes = staged.node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for i in 0..baseline.w_replay {
        let idx = baseline.start_idx + i;
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        let truth = &obs_window.frames()[idx];
        if !audit.try_reserve_replay(staged_nodes) {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            return Some(Err(()));
        }
        if state.step(&staged_compiled, input, &mut pred).is_err() {
            return None;
        }
        if idx >= baseline.eval_start_idx {
            for q in 0..num_outputs {
                let port_w = staged.output_width(q as u16);
                if baseline.driven_ports.get(q).copied().unwrap_or(false)
                    && q < truth.len()
                    && port_w.normalize(pred[q]) != port_w.normalize(truth[q])
                {
                    e_cand_by_port[q] += 1;
                }
            }
            let alt_val = state.wire_values()[sub_alt_wire];
            if out_w.normalize(alt_val) != out_w.normalize(truth[out_idx]) {
                e_alt_diag += 1;
            }
            if out_w.normalize(alt_val) != out_w.normalize(pred[out_idx]) {
                disagree_diag += 1;
            }
            flux_alt += score_with_reward_mode(
                &mut alt_scorer,
                economy_config.reward_mode,
                out_w,
                alt_val,
                truth[out_idx],
            );
        }
    }
    drop(replay_clock);

    // All-Port Non-Regression Guard (∀ q in 0..K including q == target_port).
    if (0..num_outputs).any(|q| e_cand_by_port[q] > baseline.e_curr_by_port[q]) {
        return None;
    }
    if baseline.e_curr_by_port[out_idx] == 0 && e_alt_diag > 0 {
        return None;
    }
    let eval_len_usize = baseline
        .w_replay
        .saturating_sub(baseline.eval_start_idx.saturating_sub(baseline.start_idx));
    if flux_alt <= 0.0
        || !alt_errors_beat_ref(
            out_w,
            eval_len_usize,
            e_alt_diag,
            e_null_diag,
            growth_config,
        )
    {
        return None;
    }

    let l_cand = circuit_code_bits_with_tax(&staged, 0, economy_config.split_code_tax);
    if e_alt_diag > baseline.e_curr_by_port[out_idx]
        && disagree_diag.saturating_mul(2) >= eval_len_usize
    {
        return None;
    }
    let eval_len = eval_len_usize as u64;
    let j_cand = l_cand + facts_code_bits(out_w, eval_len, e_alt_diag as u64);
    let alt_channel_mask = if autonomous_ring.is_some() {
        0
    } else {
        cone_channel_mask(&staged, alt_src)
    };
    let tier = if (alt_channel_mask & primary_channel_mask) == 0 {
        1
    } else {
        2
    };
    if e_alt_diag > 0 && tier != 1 {
        return None;
    }

    Some(Ok(EvaluatedStage3Pre {
        staged,
        old_to_new,
        sub_node: spliced.sub_node,
        eqz_node: spliced.eqz_node,
        alt_src,
        alt_channel_mask,
        e_alt_diag,
        j_cand,
        tier,
        autonomous_ring,
        primary_tph_split: spliced
            .primary_autonomous_shifted
            .then_some(spliced.inserted_split)
            .flatten(),
    }))
}
