#[test]
fn r1_repro_surviving_delay_feeds_new_delay_with_and_without_snapshot() {
    let mut old = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d0 = old.add_node(Primitive::Delay { init: 0 });
    old.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    old.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let old_compiled = old.compile().unwrap();

    let mut staged = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let s_d0 = staged.add_node(Primitive::Delay { init: 0 });
    let s_d1 = staged.add_node(Primitive::Delay { init: 0 });
    staged.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: s_d0,
            port: 0,
        },
    );
    staged.connect(
        SignalSource::NodeOut {
            node: s_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: s_d1,
            port: 0,
        },
    );
    staged.connect(
        SignalSource::NodeOut {
            node: s_d1,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let staged_compiled = staged.compile().unwrap();

    let old_to_new = vec![Some(s_d0)];
    let reg_map = register_mapping(&old, &staged, &old_compiled, &staged_compiled, &old_to_new);
    assert_eq!(reg_map, vec![Some(0)]);

    // (a) Same-epoch snapshot `[3]` at `idx = 2` (`prime_start = start_idx - d_new = 2`).
    let mut obs_a = ObservationWindow::new(1, 16);
    obs_a.push_frame_with_state(&[3], 1, &[0]);
    obs_a.push_frame_with_state(&[2], 1, &[0]);
    obs_a.push_frame_with_state(&[1], 1, &[3]);
    let mut regs_a = [2u64, 0u64];
    assert_eq!(
        prime_non_surviving_registers(
            &staged,
            &staged_compiled,
            &old_to_new,
            &reg_map,
            None,
            &obs_a,
            1,
            3,
            3,
            &mut regs_a,
        ),
        PrimingOutcome::Primed
    );
    assert_eq!(regs_a, [2, 3]);

    // (b) NO same-epoch snapshot at `idx = 2` (only `[2]` at `idx = 3`); falls back to `d_full = 2`.
    let mut obs_b = ObservationWindow::new(1, 16);
    obs_b.push_frame(&[3]);
    obs_b.push_frame(&[2]);
    obs_b.push_frame_with_state(&[1], 0, &[3]);
    obs_b.push_frame_with_state(&[1], 1, &[2]);
    let mut regs_b = [2u64, 0u64];
    assert_eq!(
        prime_non_surviving_registers(
            &staged,
            &staged_compiled,
            &old_to_new,
            &reg_map,
            None,
            &obs_b,
            1,
            3,
            3,
            &mut regs_b,
        ),
        PrimingOutcome::Primed
    );
    assert_eq!(regs_b, [2, 3]);

    // End-to-end check through `evaluate_sprout_motif` for case (b) where edit happened at `idx = 3`:
    // At `idx = 3`, `d0 = 2`, primed `d1 = 3` -> `LagYhat(0, 1)` predicts `(2 + 3) mod 4 = 1 == truth[3]`.
    // At `idx = 4`, `d0 = 0`, `d1 = 2` -> `LagYhat(0, 1)` predicts `(0 + 2) mod 4 = 2 == truth[4]`.
    let mut obs_e2e = ObservationWindow::new(1, 16);
    obs_e2e.push_frame(&[3]);
    obs_e2e.push_frame(&[2]);
    obs_e2e.push_frame_with_state(&[0], 0, &[3]);
    obs_e2e.push_frame_with_state(&[1], 1, &[2]);
    obs_e2e.push_frame_with_state(&[2], 1, &[0]);
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 2,
        min_match_gain: 1,
        diagnostic_law: DiagnosticLaw::LegacyFixedScaffolding,
        ..GrowthConfig::default()
    };
    let mut editable = EditableCircuit::new(old.clone(), econ).unwrap();
    editable
        .recompile_preserving_state(old, &[Some(d0)])
        .unwrap();
    assert_eq!(editable.structure_epoch(), 1);
    let baseline = replay_current_baseline(
        &editable,
        &obs_e2e,
        &growth,
        &econ,
        0,
        false,
        &mut GrowthEvalAudit::default(),
    );
    assert_eq!(baseline.start_idx, 3);
    assert_eq!(baseline.eval_start_idx, 3);
    assert_eq!(baseline.w_replay, 2);
    assert_eq!(baseline.e_curr, 2);

    let mut budget = TickBudget::new(100);
    let mut tel = SproutTelemetry::default();
    let outcome = evaluate_sprout_motif(
        &editable,
        &obs_e2e,
        &growth,
        &econ,
        0,
        &CandidateMotif::Identity(SourceFeature::LagYhat { port: 0, tau: 1 }),
        false,
        false,
        &baseline,
        Some(&mut budget),
        Some(&mut tel),
        &mut GrowthEvalAudit::default(),
    );
    match outcome {
        SproutMotifOutcome::Accepted { e_cand, .. } => assert_eq!(e_cand, 0),
        _ => panic!("expected LagYhat(0, 1) to accept once primed to [2, 3]"),
    }
    assert_eq!(budget.consumed(), 4); // w_replay (2) + prime_steps (2)
    assert_eq!(tel.sprout_budget_exhausted, 0);
}

#[test]
fn r1_priming_surviving_cyclic_ring_feeds_new_delay() {
    // Surviving period-3 autonomous ring [1, 2, 3] feeding a newly added Delay { init: 0 }.
    let mut old = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let (ring_delays, ring_split) = build_autonomous_ring(&mut old, 3, &[1, 2, 3], 0);
    let old_compiled = old.compile().unwrap();

    let mut sim = ScalarState::new(&old_compiled);
    let mut obs = ObservationWindow::new(1, 16);
    let mut pred = [0u64];
    for _ in 0..4 {
        let pre_regs = sim.registers().to_vec();
        sim.step(&old_compiled, &[0], &mut pred).unwrap();
        obs.push_frame_with_state(&pred, 0, &pre_regs);
    }
    // Snapshot at `idx = 2` holds [2, 1, 3] (r2 = 3); snapshot at `idx = 3` holds [3, 2, 1] (r2 = 1).
    assert_eq!(obs.state_snapshot_at(2).unwrap().1, &[2, 1, 3]);
    assert_eq!(obs.state_snapshot_at(3).unwrap().1, &[3, 2, 1]);

    let mut staged = old.clone();
    let d_new = staged.add_node(Primitive::Delay { init: 0 });
    let tapped = tap_source(
        &mut staged,
        SignalSource::NodeOut {
            node: ring_split,
            port: 1,
        },
    );
    staged.connect(
        tapped,
        SignalSink::NodeIn {
            node: d_new,
            port: 0,
        },
    );
    let staged_compiled = staged.compile().unwrap();

    let mut old_to_new: Vec<Option<NodeId>> = (0..old.node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let reg_map = register_mapping(&old, &staged, &old_compiled, &staged_compiled, &old_to_new);
    let d_new_reg = explicit_delay_register_index(&staged, d_new).unwrap();
    assert_eq!(ring_delays.len(), 3);

    let mut regs = vec![0u64; staged_compiled.total_registers()];
    map_snapshot_regs_into(&reg_map, obs.state_snapshot_at(3).unwrap().1, &mut regs);
    assert_eq!(regs[d_new_reg], 0);

    assert_eq!(
        prime_non_surviving_registers(
            &staged,
            &staged_compiled,
            &old_to_new,
            &reg_map,
            None,
            &obs,
            0,
            3,
            3,
            &mut regs,
        ),
        PrimingOutcome::Primed
    );
    // Surviving ring registers at idx = 3 stay [3, 2, 1]; new Delay primed from idx = 2 ring output (3).
    assert_eq!(regs[..3], [3, 2, 1]);
    assert_eq!(regs[d_new_reg], 3);

    // Second check: TicksPerHop Stage 3 `primary_autonomous_shifted` with reactive `alt_src` Delay.
    let mut tph_old = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::TicksPerHop);
    let tph_d0 = tph_old.add_node(Primitive::Delay { init: 1 });
    let tph_d1 = tph_old.add_node(Primitive::Delay { init: 2 });
    let tph_split = tph_old.add_node(Primitive::Split);
    tph_old.connect(
        SignalSource::NodeOut {
            node: tph_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: tph_d1,
            port: 0,
        },
    );
    tph_old.connect(
        SignalSource::NodeOut {
            node: tph_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: tph_split,
            port: 0,
        },
    );
    tph_old.connect(
        SignalSource::NodeOut {
            node: tph_split,
            port: 0,
        },
        SignalSink::NodeIn {
            node: tph_d0,
            port: 0,
        },
    );
    tph_old.connect(
        SignalSource::NodeOut {
            node: tph_split,
            port: 1,
        },
        SignalSink::BoundaryOut(0),
    );
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 1,
        min_match_gain: 1,
        ..GrowthConfig::default()
    };
    let tph_editable = EditableCircuit::new(tph_old, econ).unwrap();
    let mut tph_sim = ScalarState::new(tph_editable.compiled());
    let mut tph_obs = ObservationWindow::new(2, 16);
    let mut tph_pred = [0u64];
    let mut ch1_hist = Vec::new();
    for t in 0..8usize {
        let pre_regs = tph_sim.registers().to_vec();
        let ch1 = ((t % 3) + 1) as u64;
        ch1_hist.push(ch1);
        let prev_ch1 = if t == 0 { 0 } else { ch1_hist[t - 1] };
        tph_sim
            .step(tph_editable.compiled(), &[0, prev_ch1], &mut tph_pred)
            .unwrap();
        // Frame carries pre-ring output on port 0 shifted by 1 tick vs post-splice, wait:
        // `advance_tph_autonomous_ring_phase` keeps `BoundaryOut(0)` phase-aligned to pre-splice!
        tph_obs.push_frame_with_state(&[tph_pred[0], ch1], 0, &pre_regs);
    }
    // Check with `start_idx = 6, eval_start_idx = 6` (`BaselineReplayMetrics` manually aligned or via replay):
    let tph_baseline = BaselineReplayMetrics {
        e_curr: 1,
        e_const_mode: 1,
        flux_curr: 0.0,
        l_curr: 0.0,
        facts_curr: 0.0,
        driven_ports: vec![true],
        e_curr_by_port: vec![1],
        e_comp_curr: Vec::new(),
        comp_cone_edges: Vec::new(),
        start_idx: 6,
        eval_start_idx: 6,
        eval_offset: 0,
        w_diag: 2,
        w_replay: 2,
        num_inputs: 2,
        can_fast_comb: false,
        norm_inputs: Vec::new(),
        out_pred_trace: Vec::new(),
        out_truth_trace: Vec::new(),
        survivor_map: (0..tph_editable.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect(),
    };
    let mut tph_staged = tph_editable.circuit().clone();
    let alt_delay = tph_staged.add_node(Primitive::Delay { init: 0 });
    tph_staged.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: alt_delay,
            port: 0,
        },
    );
    let alt_src = SignalSource::NodeOut {
        node: alt_delay,
        port: 0,
    };
    let spliced = splice_comparator_onto_port(&mut tph_staged, 0, alt_src).unwrap();
    assert!(spliced.primary_autonomous_shifted);
    // Verify snapshot-loader closure primes `alt_delay` + `alt_delay -> sub.in(1)` without
    // disturbing the shifted primary autonomous ring phase.
    old_to_new = (0..tph_editable.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let excl = derivation_cone_info(tph_editable.circuit(), &[SignalSink::BoundaryOut(0)]);
    let PrimingPlanOutcome::Ready(plan) = plan_non_surviving_register_priming(
        &tph_staged,
        &old_to_new,
        spliced.inserted_split,
        &tph_obs,
        0,
        tph_baseline.start_idx,
        tph_baseline.eval_start_idx,
    ) else {
        panic!("priming plan needed for TPH alt Delay");
    };
    assert_eq!(plan.prime_steps, 4); // BoundaryIn(1) -[1]-> alt_delay(1) -[1]-> sub_node -[1]-> eqz_node
    let mut tph_budget = TickBudget::new((tph_baseline.w_replay + plan.prime_steps) as u64);
    let mut tph_tel = SproutTelemetry::default();
    let mut blocked = 0usize;
    let _ = evaluate_stage3_candidate_pre(
        &tph_editable,
        &tph_obs,
        &growth,
        &econ,
        &mut tph_budget,
        0,
        0,
        &excl,
        &tph_baseline,
        2,
        tph_staged,
        spliced,
        alt_src,
        None,
        &mut blocked,
        &mut tph_tel,
        &mut GrowthEvalAudit::default(),
    );
    assert_eq!(
        tph_budget.consumed(),
        (tph_baseline.w_replay + plan.prime_steps) as u64
    );
    assert_eq!(tph_tel.sprout_budget_exhausted, 0);
}

#[test]
fn r5_priming_steps_metered_in_stage2_and_stage3_budget() {
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 2,
        min_match_gain: 1,
        max_reactive_lag: 4,
        ..GrowthConfig::default()
    };

    // 1. Stage 2 (`evaluate_sprout_motif`): `obs.len() = 8`, `w_diag = 2` => `start_idx = 4`,
    //    `eval_start_idx = 6`, `w_replay = 4`, `eval_offset = 2`. Motif `LagIn(0, 3)` has
    //    `d_new = 3 > eval_offset = 2`, so `prime_start = 4 - 3 = 1` and `prime_steps = 3`.
    let mut circ1 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let c1_d0 = circ1.add_node(Primitive::Delay { init: 0 });
    circ1.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: c1_d0,
            port: 0,
        },
    );
    circ1.connect(
        SignalSource::NodeOut {
            node: c1_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let editable1 = EditableCircuit::new(circ1, econ).unwrap();
    let mut obs1_p4 = ObservationWindow::new(1, 16);
    let mut sim1_p4 = ScalarState::new(editable1.compiled());
    let mut pred1 = [0u64];
    let p4 = [0u64, 1, 2, 3];
    for t in 0..8usize {
        let pre_regs = sim1_p4.registers().to_vec();
        let prev = if t == 0 { 0 } else { p4[(t - 1) % 4] };
        sim1_p4
            .step(editable1.compiled(), &[prev], &mut pred1)
            .unwrap();
        obs1_p4.push_frame_with_state(&[p4[t % 4]], 0, &pre_regs);
    }
    let baseline1 = replay_current_baseline(
        &editable1,
        &obs1_p4,
        &growth,
        &econ,
        0,
        false,
        &mut GrowthEvalAudit::default(),
    );
    assert_eq!(baseline1.start_idx, 4);
    assert_eq!(baseline1.eval_start_idx, 6);
    assert_eq!(baseline1.w_replay, 4);

    let motif = CandidateMotif::Identity(SourceFeature::LagIn { channel: 0, tau: 3 });
    let mut budget_short = TickBudget::new(baseline1.w_replay as u64);
    let mut tel_short = SproutTelemetry::default();
    let out_short = evaluate_sprout_motif(
        &editable1,
        &obs1_p4,
        &growth,
        &econ,
        0,
        &motif,
        false,
        false,
        &baseline1,
        Some(&mut budget_short),
        Some(&mut tel_short),
        &mut GrowthEvalAudit::default(),
    );
    assert!(matches!(out_short, SproutMotifOutcome::OutOfBudget));
    assert_eq!(tel_short.sprout_budget_exhausted, 1);
    assert_eq!(tel_short.replay_budget_exhausted, 1);
    assert_eq!(tel_short.eval_cap_exhausted, 0);
    assert!(tel_short.budget_exhausted_split_consistent());

    let mut budget_ample = TickBudget::new(u64::MAX);
    let mut tel_capped = SproutTelemetry::default();
    let mut zero_cap_audit = GrowthEvalAudit {
        max_additional_node_evals: Some(0),
        ..GrowthEvalAudit::default()
    };
    let out_capped = evaluate_sprout_motif(
        &editable1,
        &obs1_p4,
        &growth,
        &econ,
        0,
        &motif,
        false,
        false,
        &baseline1,
        Some(&mut budget_ample),
        Some(&mut tel_capped),
        &mut zero_cap_audit,
    );
    assert!(matches!(out_capped, SproutMotifOutcome::OutOfBudget));
    assert_eq!(tel_capped.sprout_budget_exhausted, 1);
    assert_eq!(tel_capped.eval_cap_exhausted, 1);
    assert_eq!(tel_capped.replay_budget_exhausted, 0);
    assert!(tel_capped.budget_exhausted_split_consistent());

    let expected_prime_steps1 = 3usize;
    let mut budget_exact = TickBudget::new((baseline1.w_replay + expected_prime_steps1) as u64);
    let mut tel_exact = SproutTelemetry::default();
    let out_exact = evaluate_sprout_motif(
        &editable1,
        &obs1_p4,
        &growth,
        &econ,
        0,
        &motif,
        false,
        false,
        &baseline1,
        Some(&mut budget_exact),
        Some(&mut tel_exact),
        &mut GrowthEvalAudit::default(),
    );
    assert!(!matches!(out_exact, SproutMotifOutcome::OutOfBudget));
    assert_eq!(tel_exact.sprout_budget_exhausted, 0);
    assert_eq!(
        budget_exact.consumed(),
        (baseline1.w_replay + expected_prime_steps1) as u64
    );
    assert_eq!(budget_exact.remaining(), 0);

    // 2. Stage 3 (`evaluate_stage3_candidate_pre`): primary on ch0, disjoint 3-Delay alt on ch1.
    let mut circ3 = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let c3_d0 = circ3.add_node(Primitive::Delay { init: 0 });
    circ3.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: c3_d0,
            port: 0,
        },
    );
    circ3.connect(
        SignalSource::NodeOut {
            node: c3_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let editable3 = EditableCircuit::new(circ3, econ).unwrap();
    let mut obs3 = ObservationWindow::new(2, 16);
    let mut sim3 = ScalarState::new(editable3.compiled());
    let mut pred3 = [0u64];
    for t in 0..8usize {
        let pre_regs = sim3.registers().to_vec();
        let prev0 = if t == 0 { 0 } else { p4[(t - 1) % 4] };
        let prev1 = if t == 0 { 0 } else { p4[(t - 1) % 4] };
        sim3.step(editable3.compiled(), &[prev0, prev1], &mut pred3)
            .unwrap();
        // Truth matches channel 1 delayed by 4 (3 delays + input boundary step), while ch0 lags by 1.
        let y_alt = p4[(t + 1) % 4];
        let ch1 = p4[(t + 1) % 4];
        obs3.push_frame_with_state(&[y_alt, ch1], 0, &pre_regs);
    }
    let baseline3 = replay_current_baseline(
        &editable3,
        &obs3,
        &growth,
        &econ,
        0,
        false,
        &mut GrowthEvalAudit::default(),
    );
    assert_eq!(baseline3.start_idx, 4);
    assert_eq!(baseline3.eval_start_idx, 6);
    assert_eq!(baseline3.w_replay, 4);

    let mut staged3 = editable3.circuit().clone();
    let a0 = staged3.add_node(Primitive::Delay { init: 0 });
    let a1 = staged3.add_node(Primitive::Delay { init: 0 });
    let a2 = staged3.add_node(Primitive::Delay { init: 0 });
    staged3.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: a0, port: 0 },
    );
    staged3.connect(
        SignalSource::NodeOut { node: a0, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    staged3.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    let alt_src = SignalSource::NodeOut { node: a2, port: 0 };
    let spliced3 = splice_comparator_onto_port(&mut staged3, 0, alt_src).unwrap();
    let excl3 = derivation_cone_info(editable3.circuit(), &[SignalSink::BoundaryOut(0)]);
    let primary_mask3 = cone_channel_mask(
        editable3.circuit(),
        SignalSource::NodeOut {
            node: c3_d0,
            port: 0,
        },
    );

    let mut b3_short = TickBudget::new(baseline3.w_replay as u64);
    let mut t3_short = SproutTelemetry::default();
    let mut blocked3 = 0usize;
    let res_short = evaluate_stage3_candidate_pre(
        &editable3,
        &obs3,
        &growth,
        &econ,
        &mut b3_short,
        0,
        primary_mask3,
        &excl3,
        &baseline3,
        2,
        staged3.clone(),
        spliced3,
        alt_src,
        None,
        &mut blocked3,
        &mut t3_short,
        &mut GrowthEvalAudit::default(),
    );
    assert!(matches!(res_short, Some(Err(()))));
    assert_eq!(t3_short.sprout_budget_exhausted, 1);
    assert_eq!(t3_short.replay_budget_exhausted, 1);
    assert!(t3_short.budget_exhausted_split_consistent());

    let expected_prime_steps3 = 3usize;
    let mut b3_exact = TickBudget::new((baseline3.w_replay + expected_prime_steps3) as u64);
    let mut t3_exact = SproutTelemetry::default();
    let res_exact = evaluate_stage3_candidate_pre(
        &editable3,
        &obs3,
        &growth,
        &econ,
        &mut b3_exact,
        0,
        primary_mask3,
        &excl3,
        &baseline3,
        2,
        staged3,
        spliced3,
        alt_src,
        None,
        &mut blocked3,
        &mut t3_exact,
        &mut GrowthEvalAudit::default(),
    );
    assert!(!matches!(res_exact, Some(Err(()))));
    assert_eq!(t3_exact.sprout_budget_exhausted, 0);
    assert_eq!(
        b3_exact.consumed(),
        (baseline3.w_replay + expected_prime_steps3) as u64
    );
    assert_eq!(b3_exact.remaining(), 0);
}

#[test]
fn r1_residual_surviving_cyclic_ring_missing_or_mismatched_snapshot_unavailable() {
    // Exact R1 Residual reproducer: surviving period-3 cyclic ring [1, 2, 3] feeding a new
    // Delay { init: 0 }. At `start_idx = eval_start_idx = 3`, live registers are `[3, 2, 1]`.
    let mut old = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let (ring_delays, ring_split) = build_autonomous_ring(&mut old, 3, &[1, 2, 3], 0);
    assert_eq!(ring_delays.len(), 3);
    let old_compiled = old.compile().unwrap();

    let mut sim = ScalarState::new(&old_compiled);
    let mut obs_missing = ObservationWindow::new(1, 16);
    let mut obs_mismatch = ObservationWindow::new(1, 16);
    let mut pred = [0u64];
    let structure_epoch = 1u64;
    for t in 0..4usize {
        let pre_regs = sim.registers().to_vec();
        sim.step(&old_compiled, &[0], &mut pred).unwrap();
        if t < 3 {
            obs_missing.push_frame(&pred);
            obs_mismatch.push_frame_with_state(&pred, structure_epoch - 1, &pre_regs);
        } else {
            obs_missing.push_frame_with_state(&pred, structure_epoch, &pre_regs);
            obs_mismatch.push_frame_with_state(&pred, structure_epoch, &pre_regs);
        }
    }
    assert!(obs_missing.state_snapshot_at(2).is_none());
    assert_eq!(
        obs_missing.state_snapshot_at(3).unwrap(),
        (1, [3, 2, 1].as_slice())
    );
    assert_eq!(
        obs_mismatch.state_snapshot_at(2).unwrap(),
        (0, [2, 1, 3].as_slice())
    );
    assert_eq!(
        obs_mismatch.state_snapshot_at(3).unwrap(),
        (1, [3, 2, 1].as_slice())
    );

    let mut staged = old.clone();
    let d_new = staged.add_node(Primitive::Delay { init: 0 });
    let tapped = tap_source(
        &mut staged,
        SignalSource::NodeOut {
            node: ring_split,
            port: 1,
        },
    );
    staged.connect(
        tapped,
        SignalSink::NodeIn {
            node: d_new,
            port: 0,
        },
    );
    let staged_compiled = staged.compile().unwrap();

    let old_to_new: Vec<Option<NodeId>> = (0..old.node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let reg_map = register_mapping(&old, &staged, &old_compiled, &staged_compiled, &old_to_new);
    let d_new_reg = explicit_delay_register_index(&staged, d_new).unwrap();

    // (a) Missing earlier snapshots (`None` at idx < 3): must return Unavailable and keep regs unchanged.
    let mut regs_missing = vec![0u64; staged_compiled.total_registers()];
    map_snapshot_regs_into(
        &reg_map,
        obs_missing.state_snapshot_at(3).unwrap().1,
        &mut regs_missing,
    );
    let expected_unchanged = regs_missing.clone();
    assert_eq!(expected_unchanged[..3], [3, 2, 1]);
    assert_eq!(expected_unchanged[d_new_reg], 0);
    assert_eq!(
        prime_non_surviving_registers(
            &staged,
            &staged_compiled,
            &old_to_new,
            &reg_map,
            None,
            &obs_missing,
            structure_epoch,
            3,
            3,
            &mut regs_missing,
        ),
        PrimingOutcome::Unavailable
    );
    assert_eq!(regs_missing, expected_unchanged);
    assert_ne!(regs_missing[d_new_reg], 1);

    // (b) Mismatched-epoch earlier snapshot (`structure_epoch - 1` at idx = 2): must return Unavailable and keep regs unchanged.
    let mut regs_mismatch = expected_unchanged.clone();
    assert_eq!(
        prime_non_surviving_registers(
            &staged,
            &staged_compiled,
            &old_to_new,
            &reg_map,
            None,
            &obs_mismatch,
            structure_epoch,
            3,
            3,
            &mut regs_mismatch,
        ),
        PrimingOutcome::Unavailable
    );
    assert_eq!(regs_mismatch, expected_unchanged);
    assert_ne!(regs_mismatch[d_new_reg], 1);
}

#[test]
fn r1_residual_stage2_and_stage3_reject_cyclic_source_without_matching_snapshot() {
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 2,
        min_match_gain: 1,
        diagnostic_law: DiagnosticLaw::LegacyFixedScaffolding,
        ..GrowthConfig::default()
    };

    // Surviving period-3 cyclic ring [1, 2, 3] on port 0 in a 2-input, 1-output circuit.
    let mut old = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    build_autonomous_ring(&mut old, 3, &[1, 2, 3], 0);
    let mut editable = EditableCircuit::new(old.clone(), econ).unwrap();
    let old_to_new: Vec<Option<NodeId>> = (0..old.node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    editable
        .recompile_preserving_state(old, &old_to_new)
        .unwrap();
    assert_eq!(editable.structure_epoch(), 1);

    let mut sim = ScalarState::new(editable.compiled());
    let mut obs_missing = ObservationWindow::new(2, 16);
    let mut obs_mismatch = ObservationWindow::new(2, 16);
    let mut pred = [0u64];
    for t in 0..5usize {
        let pre_regs = sim.registers().to_vec();
        let ch1 = ((t % 3) + 1) as u64;
        sim.step(editable.compiled(), &[0, ch1], &mut pred).unwrap();
        let frame = [pred[0], ch1];
        if t < 3 {
            obs_missing.push_frame(&frame);
            obs_mismatch.push_frame_with_state(&frame, 0, &pre_regs);
        } else {
            obs_missing.push_frame_with_state(&frame, 1, &pre_regs);
            obs_mismatch.push_frame_with_state(&frame, 1, &pre_regs);
        }
    }

    for (label, obs) in [("missing", &obs_missing), ("mismatched", &obs_mismatch)] {
        let baseline = replay_current_baseline(
            &editable,
            obs,
            &growth,
            &econ,
            0,
            false,
            &mut GrowthEvalAudit::default(),
        );
        assert_eq!(baseline.start_idx, 3, "{label}: start_idx");
        assert_eq!(baseline.eval_start_idx, 3, "{label}: eval_start_idx");
        assert_eq!(baseline.w_replay, 2, "{label}: w_replay");

        // 1. Stage 2 (`evaluate_sprout_motif`): `LagYhat(0, 1)` creates a Delay fed by the cyclic ring.
        let mut s2_budget = TickBudget::new(100);
        let mut s2_tel = SproutTelemetry::default();
        let s2_out = evaluate_sprout_motif(
            &editable,
            obs,
            &growth,
            &econ,
            0,
            &CandidateMotif::Identity(SourceFeature::LagYhat { port: 0, tau: 1 }),
            false,
            false,
            &baseline,
            Some(&mut s2_budget),
            Some(&mut s2_tel),
            &mut GrowthEvalAudit::default(),
        );
        assert!(
            matches!(
                s2_out,
                SproutMotifOutcome::Rejected(_)
            ),
            "{label}: expected Stage 2 rejection"
        );
        assert_eq!(
            s2_tel.candidate_undecidable, 1,
            "{label}: Stage 2 undecidable"
        );
        assert_eq!(
            s2_tel.sprout_budget_exhausted, 0,
            "{label}: Stage 2 budget exhausted"
        );
        assert_eq!(
            s2_budget.consumed(),
            0,
            "{label}: Stage 2 zero unmetered budget consumed"
        );
        assert_eq!(s2_budget.remaining(), 100);

        // 2. Stage 3 (`evaluate_stage3_candidate_pre`):
        // 2a. 2-input, 2-output Combinational circuit: reactive primary on port 0, surviving
        //     period-3 cyclic ring on port 1 (`ring_out`), comparator spliced onto port 0
        //     whose `alt_delay` reads `ring_out` (`ring_out -> alt_delay -> Sub.in(1)`).
        let mut comb_old = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
        comb_old.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        let (_comb_ring_delays, comb_ring_split) =
            build_autonomous_ring(&mut comb_old, 3, &[1, 2, 3], 1);
        let mut comb_editable = EditableCircuit::new(comb_old.clone(), econ).unwrap();
        let comb_old_to_new: Vec<Option<NodeId>> = (0..comb_old.node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        comb_editable
            .recompile_preserving_state(comb_old, &comb_old_to_new)
            .unwrap();
        assert_eq!(comb_editable.structure_epoch(), 1);

        let mut comb_sim = ScalarState::new(comb_editable.compiled());
        let mut comb_obs_missing = ObservationWindow::new(2, 16);
        let mut comb_obs_mismatch = ObservationWindow::new(2, 16);
        let mut comb_pred = [0u64; 2];
        for t in 0..5usize {
            let pre_regs = comb_sim.registers().to_vec();
            let ch0 = ((t + 1) % 4) as u64;
            comb_sim
                .step(comb_editable.compiled(), &[ch0, 0], &mut comb_pred)
                .unwrap();
            let frame = [comb_pred[0], comb_pred[1]];
            if t < 3 {
                comb_obs_missing.push_frame(&frame);
                comb_obs_mismatch.push_frame_with_state(&frame, 0, &pre_regs);
            } else {
                comb_obs_missing.push_frame_with_state(&frame, 1, &pre_regs);
                comb_obs_mismatch.push_frame_with_state(&frame, 1, &pre_regs);
            }
        }
        let comb_obs = match label {
            "missing" => &comb_obs_missing,
            "mismatched" => &comb_obs_mismatch,
            _ => unreachable!(),
        };
        let comb_baseline = replay_current_baseline(
            &comb_editable,
            comb_obs,
            &growth,
            &econ,
            0,
            false,
            &mut GrowthEvalAudit::default(),
        );
        assert_eq!(comb_baseline.start_idx, 3, "{label}: comb start_idx");
        assert_eq!(
            comb_baseline.eval_start_idx, 3,
            "{label}: comb eval_start_idx"
        );
        assert_eq!(comb_baseline.w_replay, 2, "{label}: comb w_replay");

        let mut staged3_comb = comb_editable.circuit().clone();
        let comb_alt_delay = staged3_comb.add_node(Primitive::Delay { init: 0 });
        let ring_tap = tap_source(
            &mut staged3_comb,
            SignalSource::NodeOut {
                node: comb_ring_split,
                port: 1,
            },
        );
        staged3_comb.connect(
            ring_tap,
            SignalSink::NodeIn {
                node: comb_alt_delay,
                port: 0,
            },
        );
        let comb_alt_src = SignalSource::NodeOut {
            node: comb_alt_delay,
            port: 0,
        };
        let spliced3_comb =
            splice_comparator_onto_port(&mut staged3_comb, 0, comb_alt_src).unwrap();
        let excl3_comb =
            derivation_cone_info(comb_editable.circuit(), &[SignalSink::BoundaryOut(0)]);
        let mut s3_comb_budget = TickBudget::new(100);
        let mut s3_comb_tel = SproutTelemetry::default();
        let mut blocked3_comb = 0usize;
        let s3_comb_res = evaluate_stage3_candidate_pre(
            &comb_editable,
            comb_obs,
            &growth,
            &econ,
            &mut s3_comb_budget,
            0,
            0,
            &excl3_comb,
            &comb_baseline,
            2,
            staged3_comb,
            spliced3_comb,
            comb_alt_src,
            None,
            &mut blocked3_comb,
            &mut s3_comb_tel,
            &mut GrowthEvalAudit::default(),
        );
        assert!(
            s3_comb_res.is_none(),
            "{label}: expected Combinational Stage 3 rejection"
        );
        assert_eq!(blocked3_comb, 0, "{label}: Comb Stage 3 max_nodes");
        assert_eq!(
            s3_comb_tel.candidate_undecidable, 1,
            "{label}: Comb Stage 3 undecidable"
        );
        assert_eq!(
            s3_comb_tel.sprout_budget_exhausted, 0,
            "{label}: Comb Stage 3 budget exhausted"
        );
        assert_eq!(
            s3_comb_budget.consumed(),
            0,
            "{label}: Comb Stage 3 zero unmetered budget consumed"
        );
        assert_eq!(s3_comb_budget.remaining(), 100);

        // 2b. TicksPerHop circuit with a surviving autonomous ring on port 0
        //     (`tph_d0 -> tph_d1 -> tph_split -> BoundaryOut(0)`) and Stage 3 comparator
        //     (`BoundaryIn(1) -> alt_delay`, creating non-surviving hop-delayed edge
        //     `sub_node -[1]-> eqz_node`) with missing / mismatched-epoch earlier snapshots.
        let mut tph_old = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::TicksPerHop);
        let tph_d0 = tph_old.add_node(Primitive::Delay { init: 1 });
        let tph_d1 = tph_old.add_node(Primitive::Delay { init: 2 });
        let tph_split = tph_old.add_node(Primitive::Split);
        tph_old.connect(
            SignalSource::NodeOut {
                node: tph_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: tph_d1,
                port: 0,
            },
        );
        tph_old.connect(
            SignalSource::NodeOut {
                node: tph_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: tph_split,
                port: 0,
            },
        );
        tph_old.connect(
            SignalSource::NodeOut {
                node: tph_split,
                port: 0,
            },
            SignalSink::NodeIn {
                node: tph_d0,
                port: 0,
            },
        );
        tph_old.connect(
            SignalSource::NodeOut {
                node: tph_split,
                port: 1,
            },
            SignalSink::BoundaryOut(0),
        );
        let mut tph_editable = EditableCircuit::new(tph_old.clone(), econ).unwrap();
        let tph_old_to_new: Vec<Option<NodeId>> = (0..tph_old.node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        tph_editable
            .recompile_preserving_state(tph_old, &tph_old_to_new)
            .unwrap();
        assert_eq!(tph_editable.structure_epoch(), 1);

        let mut tph_sim = ScalarState::new(tph_editable.compiled());
        let mut tph_obs_missing = ObservationWindow::new(2, 16);
        let mut tph_obs_mismatch = ObservationWindow::new(2, 16);
        let mut tph_pred = [0u64];
        for t in 0..5usize {
            let pre_regs = tph_sim.registers().to_vec();
            let ch1 = ((t % 3) + 1) as u64;
            tph_sim
                .step(tph_editable.compiled(), &[0, ch1], &mut tph_pred)
                .unwrap();
            let frame = [tph_pred[0], ch1];
            if t < 3 {
                tph_obs_missing.push_frame(&frame);
                tph_obs_mismatch.push_frame_with_state(&frame, 0, &pre_regs);
            } else {
                tph_obs_missing.push_frame_with_state(&frame, 1, &pre_regs);
                tph_obs_mismatch.push_frame_with_state(&frame, 1, &pre_regs);
            }
        }
        let tph_obs = match label {
            "missing" => &tph_obs_missing,
            "mismatched" => &tph_obs_mismatch,
            _ => unreachable!(),
        };
        let tph_baseline = replay_current_baseline(
            &tph_editable,
            tph_obs,
            &growth,
            &econ,
            0,
            false,
            &mut GrowthEvalAudit::default(),
        );
        assert_eq!(tph_baseline.start_idx, 3, "{label}: tph start_idx");
        assert_eq!(
            tph_baseline.eval_start_idx, 3,
            "{label}: tph eval_start_idx"
        );
        assert_eq!(tph_baseline.w_replay, 2, "{label}: tph w_replay");

        let mut staged3_tph = tph_editable.circuit().clone();
        let tph_alt_delay = staged3_tph.add_node(Primitive::Delay { init: 0 });
        staged3_tph.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: tph_alt_delay,
                port: 0,
            },
        );
        let tph_alt_src = SignalSource::NodeOut {
            node: tph_alt_delay,
            port: 0,
        };
        let spliced3_tph = splice_comparator_onto_port(&mut staged3_tph, 0, tph_alt_src).unwrap();
        assert!(spliced3_tph.primary_autonomous_shifted);
        let excl3_tph = derivation_cone_info(tph_editable.circuit(), &[SignalSink::BoundaryOut(0)]);
        let mut s3_tph_budget = TickBudget::new(100);
        let mut s3_tph_tel = SproutTelemetry::default();
        let mut blocked3_tph = 0usize;
        let s3_tph_res = evaluate_stage3_candidate_pre(
            &tph_editable,
            tph_obs,
            &growth,
            &econ,
            &mut s3_tph_budget,
            0,
            0,
            &excl3_tph,
            &tph_baseline,
            2,
            staged3_tph,
            spliced3_tph,
            tph_alt_src,
            None,
            &mut blocked3_tph,
            &mut s3_tph_tel,
            &mut GrowthEvalAudit::default(),
        );
        assert!(
            s3_tph_res.is_none(),
            "{label}: expected TicksPerHop Stage 3 rejection"
        );
        assert_eq!(blocked3_tph, 0, "{label}: TPH Stage 3 max_nodes");
        assert_eq!(
            s3_tph_tel.candidate_undecidable, 1,
            "{label}: TPH Stage 3 undecidable"
        );
        assert_eq!(
            s3_tph_tel.sprout_budget_exhausted, 0,
            "{label}: TPH Stage 3 budget exhausted"
        );
        assert_eq!(
            s3_tph_budget.consumed(),
            0,
            "{label}: TPH Stage 3 zero unmetered budget consumed"
        );
        assert_eq!(s3_tph_budget.remaining(), 100);
    }
}

#[test]
fn r1_residual_combinational_join_with_cyclic_primary_and_reactive_delay_still_primes() {
    // Surviving period-3 cyclic ring [1, 2, 3] on port 0 in a 2-input, 1-output Combinational circuit.
    let mut old = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let (ring_delays, _ring_split) = build_autonomous_ring(&mut old, 3, &[1, 2, 3], 0);
    assert_eq!(ring_delays.len(), 3);
    let old_compiled = old.compile().unwrap();

    let mut sim = ScalarState::new(&old_compiled);
    let mut obs_missing = ObservationWindow::new(2, 16);
    let mut obs_mismatch = ObservationWindow::new(2, 16);
    let mut pred = [0u64];
    let structure_epoch = 1u64;
    for t in 0..4usize {
        let pre_regs = sim.registers().to_vec();
        let ch1 = ((t % 3) + 1) as u64;
        sim.step(&old_compiled, &[0, ch1], &mut pred).unwrap();
        let frame = [pred[0], ch1];
        if t < 3 {
            obs_missing.push_frame(&frame);
            obs_mismatch.push_frame_with_state(&frame, structure_epoch - 1, &pre_regs);
        } else {
            obs_missing.push_frame_with_state(&frame, structure_epoch, &pre_regs);
            obs_mismatch.push_frame_with_state(&frame, structure_epoch, &pre_regs);
        }
    }
    assert!(obs_missing.state_snapshot_at(2).is_none());
    assert_eq!(
        obs_missing.state_snapshot_at(3).unwrap(),
        (1, [3, 2, 1].as_slice())
    );
    assert_eq!(
        obs_mismatch.state_snapshot_at(2).unwrap(),
        (0, [2, 1, 3].as_slice())
    );
    assert_eq!(
        obs_mismatch.state_snapshot_at(3).unwrap(),
        (1, [3, 2, 1].as_slice())
    );

    let old_to_new: Vec<Option<NodeId>> = (0..old.node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let start_idx = 3usize;
    // At step `idx = start_idx - 1 = 2`, the input fed to `step` is `frames[start_idx - 2][1] = frames[1][1] = 2`.
    let expected_reactive_ch1 = obs_missing.frames()[start_idx - 2][1];
    assert_eq!(expected_reactive_ch1, 2);

    // (a) Stage 3 comparator `Sub(ring_out, alt_delay)` where `alt_delay` reads `BoundaryIn(1)`.
    let mut staged3 = old.clone();
    let alt_delay = staged3.add_node(Primitive::Delay { init: 0 });
    staged3.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: alt_delay,
            port: 0,
        },
    );
    let alt_src = SignalSource::NodeOut {
        node: alt_delay,
        port: 0,
    };
    let spliced3 = splice_comparator_onto_port(&mut staged3, 0, alt_src).unwrap();
    let staged3_compiled = staged3.compile().unwrap();
    let reg_map3 = register_mapping(
        &old,
        &staged3,
        &old_compiled,
        &staged3_compiled,
        &old_to_new,
    );
    let alt_delay_reg = explicit_delay_register_index(&staged3, alt_delay).unwrap();
    let protected3 = spliced3
        .inserted_split
        .filter(|_| spliced3.primary_autonomous_shifted);

    // (b) Stage 2 combinational `Add(ring_out, Delay(BoundaryIn(1)))`.
    let mut staged2 = old.clone();
    let stage2_delay = staged2.add_node(Primitive::Delay { init: 0 });
    staged2.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: stage2_delay,
            port: 0,
        },
    );
    let _stage2_add = stack_output_binary_op(
        &mut staged2,
        Primitive::Add,
        0,
        SignalSource::NodeOut {
            node: stage2_delay,
            port: 0,
        },
    );
    let staged2_compiled = staged2.compile().unwrap();
    let reg_map2 = register_mapping(
        &old,
        &staged2,
        &old_compiled,
        &staged2_compiled,
        &old_to_new,
    );
    let stage2_delay_reg = explicit_delay_register_index(&staged2, stage2_delay).unwrap();

    for (label, obs) in [("missing", &obs_missing), ("mismatched", &obs_mismatch)] {
        let mut regs3 = vec![0u64; staged3_compiled.total_registers()];
        map_snapshot_regs_into(
            &reg_map3,
            obs.state_snapshot_at(start_idx).unwrap().1,
            &mut regs3,
        );
        assert_eq!(regs3[..3], [3, 2, 1], "{label}: Stage 3 initial ring regs");
        assert_eq!(
            regs3[alt_delay_reg], 0,
            "{label}: Stage 3 initial alt_delay"
        );
        assert_eq!(
            prime_non_surviving_registers(
                &staged3,
                &staged3_compiled,
                &old_to_new,
                &reg_map3,
                protected3,
                obs,
                structure_epoch,
                start_idx,
                start_idx,
                &mut regs3,
            ),
            PrimingOutcome::Primed,
            "{label}: Stage 3 must prime"
        );
        assert_eq!(
            regs3[..3],
            [3, 2, 1],
            "{label}: Stage 3 preserves surviving ring regs"
        );
        assert_eq!(
            regs3[alt_delay_reg], expected_reactive_ch1,
            "{label}: Stage 3 primes alt_delay to exact BoundaryIn(1) at start_idx - 1"
        );

        let mut regs2 = vec![0u64; staged2_compiled.total_registers()];
        map_snapshot_regs_into(
            &reg_map2,
            obs.state_snapshot_at(start_idx).unwrap().1,
            &mut regs2,
        );
        assert_eq!(regs2[..3], [3, 2, 1], "{label}: Stage 2 initial ring regs");
        assert_eq!(
            regs2[stage2_delay_reg], 0,
            "{label}: Stage 2 initial new Delay"
        );
        assert_eq!(
            prime_non_surviving_registers(
                &staged2,
                &staged2_compiled,
                &old_to_new,
                &reg_map2,
                None,
                obs,
                structure_epoch,
                start_idx,
                start_idx,
                &mut regs2,
            ),
            PrimingOutcome::Primed,
            "{label}: Stage 2 must prime"
        );
        assert_eq!(
            regs2[..3],
            [3, 2, 1],
            "{label}: Stage 2 preserves surviving ring regs"
        );
        assert_eq!(
            regs2[stage2_delay_reg], expected_reactive_ch1,
            "{label}: Stage 2 primes new Delay to exact BoundaryIn(1) at start_idx - 1"
        );
    }
}
