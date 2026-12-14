#[test]
fn residual_diagnostics_find_structured_corrector_and_constant_offset() {
    let config = GrowthConfig {
        min_match_gain: 2,
        mi_threshold_bits: 0.0,
        ..GrowthConfig::default()
    };
    let diagnostics = diagnose_residual(
        Width::BITS_2,
        &[0, 1, 0, 1, 0, 1, 0, 1],
        &[ResidualFeature {
            name: "input".to_owned(),
            values: vec![0, 1, 0, 1, 0, 1, 0, 1],
        }],
        config,
    )
    .unwrap();
    assert!(diagnostics.growth_criterion_met);
    assert_eq!(diagnostics.best_feature.unwrap().feature_indices, vec![0]);

    let offset = diagnose_residual(Width::BITS_2, &[1, 1, 1, 1, 1, 1], &[], config).unwrap();
    assert_eq!(offset.constant_offset, Some((1, 6)));
    assert!(offset.growth_criterion_met);
}

#[test]
fn residual_diagnostics_halt_on_zero_error_and_reject_misaligned_features() {
    let config = GrowthConfig::default();
    let zero = diagnose_residual(
        Width::BITS_1,
        &[0, 0, 0, 0],
        &[ResidualFeature {
            name: "feature".to_owned(),
            values: vec![0, 1, 0, 1],
        }],
        config,
    )
    .unwrap();
    assert!(zero.zero_error);
    assert!(!zero.growth_criterion_met);

    assert_eq!(
        diagnose_residual(
            Width::BITS_1,
            &[0, 1],
            &[ResidualFeature {
                name: "short".to_owned(),
                values: vec![0],
            }],
            config,
        ),
        Err(GrowthError::TraceLengthMismatch)
    );
}

#[test]
fn materialize_candidate_on_unconnected_port_correctly_negates_and_scales() {
    use crate::substrate::WireDelayMode;

    let circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);

    // 1. Neg on unconnected port: -x mod 4
    let mut neg_circ = circuit.clone();
    materialize_candidate(
        &mut neg_circ,
        &CandidateMotif::Neg(SourceFeature::BoundaryIn(0)),
        0,
    );
    let compiled = neg_circ.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut out = [0u64];
    // For input = 1, -1 mod 4 = 3
    state.step(&compiled, &[1], &mut out).unwrap();
    assert_eq!(out[0], 3, "Neg(1) mod 4 must be 3, got {}", out[0]);

    // 2. ScaleEqz on unconnected port: 3 * Eqz(x) mod 4
    let mut scale_circ = circuit;
    materialize_candidate(
        &mut scale_circ,
        &CandidateMotif::ScaleEqz(SourceFeature::BoundaryIn(0), 3),
        0,
    );
    let compiled2 = scale_circ.compile().unwrap();
    let mut state2 = ScalarState::new(&compiled2);
    let mut out2 = [0u64];
    // For input = 0, Eqz(0) = 1, so 3 * 1 = 3 mod 4
    state2.step(&compiled2, &[0], &mut out2).unwrap();
    assert_eq!(out2[0], 3, "ScaleEqz(0, 3) must be 3, got {}", out2[0]);
}

#[test]
fn feature_pairing_includes_best_and_secondary_features() {
    let u1 = SourceFeature::BoundaryIn(0);
    let u2 = SourceFeature::LagIn { channel: 0, tau: 1 };
    let cands = generate_candidate_motifs(&u1, Some(&u2), Width::BITS_2, None, false, 1);
    assert!(cands.contains(&CandidateMotif::AddPair(u1.clone(), u2.clone())));
    assert!(cands.contains(&CandidateMotif::SubPair(u1.clone(), u2.clone())));
    assert!(cands.contains(&CandidateMotif::AddEqz(u1.clone(), u2.clone())));
}

#[test]
fn two_stage_synthesis_all_four_g1b1_tasks() {
    use crate::structural::live::node_output_values;
    use crate::substrate::WireDelayMode;

    let tasks: Vec<(Width, Vec<u64>, &str)> = vec![
        (Width::BITS_1, vec![0, 1, 1], "PeriodicMotif([0,1,1])"),
        (Width::BITS_2, vec![0, 1, 3], "PeriodicMotif([0,1,3])"),
        (Width::BITS_2, vec![0, 1, 2, 3], "AffineLag1(1,1)"),
        (Width::BITS_2, vec![0, 1, 2], "CounterModN(3)"),
    ];

    for (width, period_seq, name) in tasks {
        let p_len = period_seq.len();
        let circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);

        let economy_config = EconomyConfig {
            initial_energy: 10.0,
            juvenile_ticks: 128,
            split_code_tax: true,
            ..EconomyConfig::default()
        };
        let growth_config = GrowthConfig {
            diagnostic_window: 64,
            sprout_interval: 32,
            mi_threshold_bits: 0.05,
            min_match_gain: 4,
            max_nodes: 32,
            ..GrowthConfig::default()
        };

        let mut editable = EditableCircuit::new(circuit, economy_config).unwrap();
        let mut obs_window = ObservationWindow::new(1, 128);
        let mut diag = DiagnosticBuffer::new(64);
        let mut budget = TickBudget::new(100_000);

        // Stage 0: 128 ticks with empty circuit (warmup obs_window to 2 * W_diag)
        let mut prev_sym = 0u64;
        let mut e0 = 0usize;
        for t in 0..128 {
            let truth = period_seq[t % p_len];
            let mut pred = [0u64];
            let compiled = editable.compiled().clone();
            editable
                .state_mut()
                .step(&compiled, &[prev_sym], &mut pred)
                .unwrap();
            let residual = width.sub(truth, pred[0]);
            if t >= 64 && pred[0] != truth {
                e0 += 1;
            }
            obs_window.push_frame(&[truth]);
            diag.push_frame(&[prev_sym], &[truth], &pred, &[residual], &[], &[]);
            editable
                .economy_mut()
                .port_scorer_mut(0)
                .null_model_mut()
                .observe_and_surprisal(truth);
            prev_sym = truth;
        }

        // Propose Sprout 1 (First neuron)
        let sprout1 = propose_sprout(
            &editable,
            &obs_window,
            &diag,
            &growth_config,
            &economy_config,
            &mut budget,
            0,
        )
        .unwrap();
        assert!(
            sprout1.is_some(),
            "Task {name}: expected Sprout 1 to be found"
        );
        let staged1 = sprout1.unwrap();
        let old_to_new1: Vec<Option<NodeId>> = (0..editable.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        editable
            .recompile_preserving_state(staged1, &old_to_new1)
            .unwrap();
        diag.clear();

        // Stage 1: 128 ticks (64 settling + 64 diagnostic) with Sprout 1
        let mut e1 = 0usize;
        for t in 0..128 {
            let truth = period_seq[t % p_len];
            let mut pred = [0u64];
            let compiled = editable.compiled().clone();
            editable
                .state_mut()
                .step(&compiled, &[prev_sym], &mut pred)
                .unwrap();
            let residual = width.sub(truth, pred[0]);
            if t >= 64 && pred[0] != truth {
                e1 += 1;
            }
            obs_window.push_frame(&[truth]);
            let node_outs = node_output_values(editable.circuit(), editable.state());
            if t >= 64 {
                diag.push_frame(
                    &[prev_sym],
                    &[truth],
                    &pred,
                    &[residual],
                    &node_outs,
                    &vec![true; node_outs.len()],
                );
            }
            let _ = editable
                .economy_mut()
                .port_scorer_mut(0)
                .observe(pred[0], truth);
            for node in editable.economy_mut().nodes_mut() {
                if node.juvenile_ticks > 0 {
                    node.juvenile_ticks -= 1;
                }
            }
            prev_sym = truth;
        }
        assert!(e1 < e0, "Task {name}: expected e1 ({e1}) < e0 ({e0})");

        // Propose Sprout 2 (Stacked corrector)
        let sprout2 = propose_sprout(
            &editable,
            &obs_window,
            &diag,
            &growth_config,
            &economy_config,
            &mut budget,
            0,
        )
        .unwrap();
        assert!(
            sprout2.is_some(),
            "Task {name}: expected Sprout 2 to be found"
        );
        let staged2 = sprout2.unwrap();
        let old_to_new2: Vec<Option<NodeId>> = (0..editable.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        editable
            .recompile_preserving_state(staged2, &old_to_new2)
            .unwrap();
        diag.clear();

        // Stage 2: 128 ticks (64 settling + 64 evaluation) with Sprout 2
        let mut e2 = 0usize;
        for t in 0..128 {
            let truth = period_seq[t % p_len];
            let mut pred = [0u64];
            let compiled = editable.compiled().clone();
            editable
                .state_mut()
                .step(&compiled, &[prev_sym], &mut pred)
                .unwrap();
            if t >= 64 && pred[0] != truth {
                e2 += 1;
            }
            prev_sym = truth;
        }
        assert_eq!(e2, 0, "Task {name}: expected 0 errors in Stage 2, got {e2}");
    }
}

#[test]
fn k64_width_safety_diagnose_and_materialize_without_overflow() {
    let w64 = Width::new(64).unwrap();
    let config = GrowthConfig {
        min_match_gain: 2,
        mi_threshold_bits: 0.01,
        ..GrowthConfig::default()
    };
    let residuals = vec![0, u64::MAX, 0, u64::MAX, 0, u64::MAX, 0, u64::MAX];
    let features = vec![ResidualFeature {
        name: "in:0".to_owned(),
        values: vec![1, 0, 1, 0, 1, 0, 1, 0],
    }];
    let diag = diagnose_residual(w64, &residuals, &features, config).unwrap();
    assert!(diag.growth_criterion_met);
    let best = diag.best_feature.unwrap();
    assert!(best.corrected_mutual_information_bits.is_finite());
    assert!(best.corrected_mutual_information_bits > 0.0);

    let cands = generate_candidate_motifs(
        &SourceFeature::BoundaryIn(0),
        None,
        w64,
        Some((u64::MAX, 4)),
        false,
        1,
    );
    assert!(cands.contains(&CandidateMotif::ScaleEqz(
        SourceFeature::BoundaryIn(0),
        u64::MAX
    )));

    let mut circuit = Circuit::new(w64, 1, 1, WireDelayMode::Combinational);
    materialize_candidate(
        &mut circuit,
        &CandidateMotif::Identity(SourceFeature::BoundaryIn(0)),
        0,
    );
    materialize_candidate(
        &mut circuit,
        &CandidateMotif::ScaleEqz(SourceFeature::BoundaryIn(0), u64::MAX),
        0,
    );
    assert!(circuit.compile().is_ok());
}

#[test]
fn search_bound_telemetry_detects_lag_horizon_candidate_cap_and_ring_period() {
    // 1. LagHorizonBound: port 1 depends on BoundaryIn(0) at lag tau = 5 (> max_reactive_lag = 3).
    let mut lag_obs = ObservationWindow::new(2, 192);
    let mut diag = DiagnosticBuffer::new(64);
    let mut hist = Vec::new();
    let mut state_rng = 0x1234_5678_9abc_def0u64;
    for t in 0..128usize {
        state_rng = state_rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = (state_rng >> 62) % 4;
        hist.push(x);
        let truth1 = if t >= 6 { hist[t - 6] } else { 0 };
        let frame = [x, truth1];
        let prev = if t == 0 {
            [0, 0]
        } else {
            [hist[t - 1], if t >= 7 { hist[t - 7] } else { 0 }]
        };
        lag_obs.push_frame(&frame);
        if t >= 64 {
            diag.push_frame(&prev, &frame, &[0, 0], &frame, &[], &[]);
        }
    }
    let circuit2 = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let econ = EconomyConfig::default();
    let growth_lag = GrowthConfig {
        diagnostic_window: 64,
        min_match_gain: 4,
        mi_threshold_bits: 0.05,
        max_reactive_lag: 3,
        ..GrowthConfig::default()
    };
    let editable_lag = EditableCircuit::new(circuit2.clone(), econ).unwrap();
    let mut budget = TickBudget::new(100_000);
    let mut tel_lag = SproutTelemetry::default();
    let prop_lag = propose_sprout_with_telemetry(
        &editable_lag,
        &lag_obs,
        &diag,
        &growth_lag,
        &econ,
        &mut budget,
        1,
        growth_lag.max_reactive_lag,
        &mut tel_lag,
    )
    .unwrap();
    assert!(prop_lag.is_none());
    assert_eq!(tel_lag.lag_horizon_bound, 1);

    // Uncorrelated noise residual must NOT emit LagHorizonBound.
    use crate::rng::StreamDomain;
    use rand_core::Rng;
    let mut rng_in = SeedBank::new(101).stream(StreamDomain::GeneratorInit);
    let mut rng_truth = SeedBank::new(202).stream(StreamDomain::ChannelNoise { channel: 0 });
    let mut noise_diag = DiagnosticBuffer::new(64);
    let mut noise_obs = ObservationWindow::new(1, 192);
    let mut prev_in = 0u64;
    for t in 0..128u64 {
        let in_sym = rng_in.next_u64() % 4;
        let truth = rng_truth.next_u64() % 4;
        noise_obs.push_frame(&[truth]);
        if t >= 64 {
            noise_diag.push_frame(&[prev_in], &[truth], &[0], &[truth], &[], &[]);
        }
        prev_in = in_sym;
    }
    let editable = EditableCircuit::new(circuit.clone(), econ).unwrap();
    let mut tel_noise = SproutTelemetry::default();
    let prop_noise = propose_sprout_with_telemetry(
        &editable,
        &noise_obs,
        &noise_diag,
        &growth_lag,
        &econ,
        &mut budget,
        0,
        growth_lag.max_reactive_lag,
        &mut tel_noise,
    )
    .unwrap();
    assert!(prop_noise.is_none());
    assert_eq!(tel_noise.lag_horizon_bound, 0);

    // CandidateListTruncated with multiple correlated inputs & small candidate_feature_cap.
    let mut cap_obs = ObservationWindow::new(2, 64);
    let mut cap_diag = DiagnosticBuffer::new(32);
    for t in 0..32u64 {
        let x = t % 4;
        cap_obs.push_frame(&[x, x]);
        cap_diag.push_frame(&[x, x], &[x, x], &[0, 0], &[x, x], &[], &[]);
    }
    let editable2 = EditableCircuit::new(circuit2, econ).unwrap();
    let growth_cap = GrowthConfig {
        diagnostic_window: 32,
        min_match_gain: 4,
        mi_threshold_bits: 0.05,
        candidate_feature_cap: 2,
        ..GrowthConfig::default()
    };
    let mut tel_cap = SproutTelemetry::default();
    let _ = propose_sprout_with_telemetry(
        &editable2,
        &cap_obs,
        &cap_diag,
        &growth_cap,
        &econ,
        &mut budget,
        0,
        growth_cap.max_reactive_lag,
        &mut tel_cap,
    )
    .unwrap();
    assert_eq!(tel_cap.candidate_list_truncated, 1);

    // RingPeriodBound: clean period-7 cycle exceeds max_ring_period = 6.
    let seq7 = [0u64, 1, 2, 3, 1, 2, 0];
    let econ_ring = EconomyConfig {
        initial_energy: 10.0,
        juvenile_ticks: 64,
        split_code_tax: true,
        ..EconomyConfig::default()
    };
    let growth_ring = GrowthConfig {
        diagnostic_window: 64,
        min_match_gain: 4,
        min_ring_period: 2,
        max_ring_period: 6,
        ..GrowthConfig::default()
    };
    let mut ring_obs = ObservationWindow::new(1, observation_horizon(&econ_ring, &growth_ring));
    for t in 0..128usize {
        let sym = seq7[t % 7];
        ring_obs.push_frame(&[sym]);
    }
    let editable_ring = EditableCircuit::new(circuit, econ_ring).unwrap();
    let mut tel_ring = SproutTelemetry::default();
    let prop_ring = propose_autonomous_delay_ring_with_telemetry(
        &editable_ring,
        &ring_obs,
        &growth_ring,
        &econ_ring,
        &mut budget,
        0,
        &mut tel_ring,
    );
    assert!(prop_ring.is_none());
    assert_eq!(tel_ring.ring_period_bound, 1);
}

#[test]
fn b4_max_nodes_guardrail_counts_once_without_wasting_budget() {
    let mut obs = ObservationWindow::new(1, 32);
    let mut diag = DiagnosticBuffer::new(16);
    for t in 0..16u64 {
        let x = t % 4;
        let res = 1u64;
        obs.push_frame(&[x]);
        diag.push_frame(&[x], &[x], &[0], &[res], &[], &[]);
    }
    let econ = EconomyConfig::default();
    let mut one_node = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let tap = one_node.add_node(Primitive::Delay { init: 0 });
    one_node.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: tap, port: 0 },
    );
    one_node.connect(
        SignalSource::NodeOut { node: tap, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let editable_one = EditableCircuit::new(one_node, econ).unwrap();

    let growth = GrowthConfig {
        diagnostic_window: 16,
        min_match_gain: 4,
        mi_threshold_bits: 0.01,
        max_nodes: 1,
        deepening_max_lag: 8,
        ..GrowthConfig::default()
    };
    let initial_budget = 500u64;
    let mut budget = TickBudget::new(initial_budget);
    let mut tel = SproutTelemetry::default();
    let prop = propose_sprout_with_telemetry(
        &editable_one,
        &obs,
        &diag,
        &growth,
        &econ,
        &mut budget,
        0,
        growth.max_reactive_lag,
        &mut tel,
    )
    .unwrap();
    assert!(prop.is_none());
    assert_eq!(tel.sprout_blocked_max_nodes, 1);
    assert_eq!(budget.remaining(), initial_budget);

    // Ring proposal blocked by max_nodes also consumes zero replay budget and counts once per admissible mu period.
    let econ_ring = EconomyConfig {
        initial_energy: 10.0,
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let growth_ring = GrowthConfig {
        diagnostic_window: 32,
        min_match_gain: 4,
        max_nodes: 2,
        min_ring_period: 2,
        max_ring_period: 4,
        ..GrowthConfig::default()
    };
    let mut ring_obs = ObservationWindow::new(1, observation_horizon(&econ_ring, &growth_ring));
    for t in 0..64u64 {
        ring_obs.push_frame(&[t % 2]);
    }
    let empty = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let editable_empty = EditableCircuit::new(empty, econ_ring).unwrap();
    let mut ring_budget = TickBudget::new(initial_budget);
    let mut tel_ring = SproutTelemetry::default();
    let ring_prop = propose_autonomous_delay_ring_with_telemetry(
        &editable_empty,
        &ring_obs,
        &growth_ring,
        &econ_ring,
        &mut ring_budget,
        0,
        &mut tel_ring,
    );
    assert!(ring_prop.is_none());
    // Periods 2, 3, 4 each yield a non-constant template and require p + 1 >= 3 nodes (> max_nodes = 2).
    assert_eq!(tel_ring.sprout_blocked_max_nodes, 3);
    assert_eq!(ring_budget.remaining(), initial_budget);
}

#[test]
fn s3a_neg_add_const_synthesizes_and_detects_cross_channel() {
    use crate::substrate::WireDelayMode;

    // S3-A: NegAddConst(u, 1) computes (1 - u) mod 4 == 3*u + 1 mod 4 at Width::BITS_2.
    let mut circuit = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let motif = CandidateMotif::NegAddConst(SourceFeature::BoundaryIn(0), 1);
    materialize_candidate(&mut circuit, &motif, 1);
    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut out = [0u64, 0u64];
    for x in 0..4u64 {
        state.step(&compiled, &[x, 0], &mut out).unwrap();
        let expected = (3 * x + 1) % 4;
        assert_eq!(out[1], expected, "1 - {x} mod 4 must equal {expected}");
    }

    // Cross-channel motif helper detects channel mismatch and matches same-channel motifs.
    assert!(motif_is_cross_channel(&motif, 1));
    assert!(!motif_is_cross_channel(&motif, 0));
    assert!(motif_is_cross_channel(
        &CandidateMotif::AddEqz(
            SourceFeature::BoundaryIn(1),
            SourceFeature::LagIn { channel: 0, tau: 2 },
        ),
        1,
    ));
    assert!(!motif_is_cross_channel(
        &CandidateMotif::AddEqz(
            SourceFeature::BoundaryIn(1),
            SourceFeature::LagYhat { port: 1, tau: 1 },
        ),
        1,
    ));
}

#[test]
fn d2a_effective_juvenile_ticks_and_port_cone_register_depth() {
    use crate::substrate::WireDelayMode;

    let growth = GrowthConfig::default();
    let econ_zero = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    assert_eq!(effective_juvenile_ticks(8, &econ_zero, &growth), 0);

    let econ = EconomyConfig::default();
    for d in 0..=3 {
        assert_eq!(
            effective_juvenile_ticks(d, &econ, &growth),
            econ.juvenile_ticks
        );
    }
    let d4 = effective_juvenile_ticks(4, &econ, &growth);
    let d5 = effective_juvenile_ticks(5, &econ, &growth);
    let d8 = effective_juvenile_ticks(8, &econ, &growth);
    assert_eq!(d4, 185);
    assert_eq!(d5, 244);
    assert!(d8 > d5 && d5 > d4 && d4 > econ.juvenile_ticks);

    // Unconnected port -> depth 0; 5-delay chain in Combinational -> depth 5.
    let mut circ_comb = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    assert_eq!(port_cone_register_depth(&circ_comb, 1), 0);
    materialize_candidate(
        &mut circ_comb,
        &CandidateMotif::Identity(SourceFeature::LagIn { channel: 0, tau: 5 }),
        1,
    );
    assert_eq!(port_cone_register_depth(&circ_comb, 1), 5);

    // AddConst with ConstLoop cycle does not recurse endlessly and measures the delay arm.
    let mut circ_const = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    materialize_candidate(
        &mut circ_const,
        &CandidateMotif::AddConst(SourceFeature::LagIn { channel: 0, tau: 2 }, 1),
        1,
    );
    assert_eq!(port_cone_register_depth(&circ_const, 1), 2);

    // TicksPerHop AddPair(LagIn(0, 3), LagIn(1, 5)):
    // arm 1 has BoundaryIn(1) -[1 hop]-> Delay(1 reg) -[1 hop]-> Add -[1 hop]-> Out(2) => depth 4.
    let mut circ_tph = Circuit::new(Width::BITS_2, 3, 3, WireDelayMode::TicksPerHop);
    materialize_candidate(
        &mut circ_tph,
        &CandidateMotif::AddPair(
            SourceFeature::LagIn { channel: 0, tau: 3 },
            SourceFeature::LagIn { channel: 1, tau: 5 },
        ),
        2,
    );
    assert_eq!(port_cone_register_depth(&circ_tph, 2), 4);
}

#[test]
fn effective_max_nodes_and_mixed_candidate_loop_telemetry() {
    let growth = GrowthConfig::default();
    assert_eq!(effective_max_nodes(0, &growth), growth.max_nodes);
    assert_eq!(effective_max_nodes(1, &growth), growth.max_nodes);
    assert_eq!(effective_max_nodes(2, &growth), 96);
    assert_eq!(effective_max_nodes(3, &growth), 144);
    assert_eq!(effective_max_nodes(4, &growth), 192);

    let no_stage3 = GrowthConfig {
        redundancy_sprouting: false,
        ..GrowthConfig::default()
    };
    assert_eq!(effective_max_nodes(0, &no_stage3), no_stage3.max_nodes);
    assert_eq!(effective_max_nodes(1, &no_stage3), no_stage3.max_nodes);
    assert_eq!(effective_max_nodes(2, &no_stage3), 64);
    assert_eq!(effective_max_nodes(3, &no_stage3), 96);
    assert_eq!(effective_max_nodes(4, &no_stage3), 128);

    let small_growth = GrowthConfig {
        max_nodes: 8,
        deepening_max_lag: 12,
        redundancy_sprouting: false,
        ..GrowthConfig::default()
    };
    assert_eq!(effective_max_nodes(1, &small_growth), 8);
    // floor = 2 * 12 + 8 = 32 > max_nodes (8) => K * 32.
    assert_eq!(effective_max_nodes(3, &small_growth), 96);

    let small_growth_stage3 = GrowthConfig {
        max_nodes: 8,
        deepening_max_lag: 12,
        redundancy_sprouting: true,
        ..GrowthConfig::default()
    };
    assert_eq!(effective_max_nodes(1, &small_growth_stage3), 8);
    // floor = (2 * 12 + 8) + (12 + 2 + 2) = 48 > max_nodes (8) => K * 48.
    assert_eq!(effective_max_nodes(3, &small_growth_stage3), 144);

    // Mixed loop: Eqz(BoundaryIn(0)) / Identity(LagIn(0, 2)) fit within max_nodes = 1 while
    // Eqz(LagIn(0, 2)) requires 2 nodes (BlockedMaxNodes). Proposal-level counter stays 0.
    let mixed_growth = GrowthConfig {
        diagnostic_window: 16,
        min_match_gain: 4,
        mi_threshold_bits: 0.01,
        max_nodes: 1,
        max_reactive_lag: 3,
        deepening_max_lag: 3,
        ..GrowthConfig::default()
    };
    let econ = EconomyConfig::default();
    let mut obs = ObservationWindow::new(1, 32);
    let mut diag = DiagnosticBuffer::new(16);
    for t in 0..32u64 {
        let x = t & 1;
        let prev_x = (t.wrapping_sub(1)) & 1;
        obs.push_frame(&[x]);
        if t >= 16 {
            diag.push_frame(&[prev_x], &[x], &[0], &[x], &[], &[]);
        }
    }
    let empty = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let editable = EditableCircuit::new(empty, econ).unwrap();
    let mut budget = TickBudget::new(50_000);
    let mut tel = SproutTelemetry::default();
    let prop = propose_sprout_with_telemetry(
        &editable,
        &obs,
        &diag,
        &mixed_growth,
        &econ,
        &mut budget,
        0,
        mixed_growth.max_reactive_lag,
        &mut tel,
    )
    .unwrap();
    assert!(prop.is_some());
    assert_eq!(tel.sprout_blocked_max_nodes, 0);
}

#[test]
fn shared_wire_tph_sibling_regression_is_rejected() {
    use crate::substrate::WireDelayMode;

    // ch1 cleanly learns d = 3 delay of ch0: BoundaryIn(0) -[1]-> Delay -[1]-> Out(1).
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        diagnostic_window: 32,
        min_match_gain: 4,
        mi_threshold_bits: 0.01,
        ..GrowthConfig::default()
    };
    let mut base = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::TicksPerHop);
    let d = base.add_node(Primitive::delay_zero());
    base.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    base.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    let editable = EditableCircuit::new(base, econ).unwrap();

    let mut obs = ObservationWindow::new(2, 128);
    let mut diag = DiagnosticBuffer::new(32);
    let mut lfsr = 0x15u64;
    let mut seq = Vec::new();
    for _ in 0..96 {
        let bit = lfsr & 1;
        let fb = (lfsr ^ (lfsr >> 2)) & 1;
        lfsr = (lfsr >> 1) | (fb << 4);
        seq.push(bit);
    }
    for t in 4..96usize {
        let cur = [seq[t], seq[t - 4]];
        obs.push_frame(&cur);
        if t >= 64 {
            let prev = [seq[t - 1], seq[t - 5]];
            let pred = [0, seq[t - 4]];
            let res = [cur[0], 0];
            diag.push_frame(&prev, &cur, &pred, &res, &[], &[]);
        }
    }
    let baseline = replay_current_baseline(
        &editable,
        &obs,
        &growth,
        &econ,
        0,
        true,
        &mut GrowthEvalAudit::default(),
    );
    assert_eq!(baseline.driven_ports, vec![false, true]);
    assert_eq!(baseline.e_curr_by_port[1], 0);

    // Splicing BoundaryIn(0) for port 0 via tap_source adds a Split hop and shifts port 1 from d=3 to d=4.
    let outcome = evaluate_sprout_motif(
        &editable,
        &obs,
        &growth,
        &econ,
        0,
        &CandidateMotif::Eqz(SourceFeature::BoundaryIn(0)),
        true,
        true,
        &baseline,
        None,
        None,
        &mut GrowthEvalAudit::default(),
    );
    assert!(matches!(
        outcome,
        SproutMotifOutcome::Rejected(_)
    ));
}

#[test]
fn effective_comparator_juvenile_ticks_scales_and_backward_reduces() {
    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();
    assert_eq!(COMPARATOR_PRIMITIVE_COUNT, 2);
    for d in 0..=4usize {
        let base = effective_juvenile_ticks(d, &econ, &growth);
        assert_eq!(
            effective_comparator_juvenile_ticks_with_primitives(d, 0.5, 0, &econ, &growth),
            base
        );
        assert_eq!(
            effective_comparator_juvenile_ticks(d, 0.0, &econ, &growth),
            base
        );
        let scaled = effective_comparator_juvenile_ticks(d, 0.90, &econ, &growth);
        let expected = ((f64::from(base) * ((0.90 + 2.0) / 0.90)).ceil()) as u32;
        assert_eq!(scaled, expected);
        assert!(scaled > base);
    }
}

#[test]
fn growth_config_redundancy_sprouting_defaults_true_in_json() {
    let legacy: GrowthConfig = serde_json::from_str("{}").expect("legacy json deserializes");
    assert!(legacy.redundancy_sprouting);
    let disabled: GrowthConfig =
        serde_json::from_str(r#"{"redundancy_sprouting": false}"#).expect("disable flag");
    assert!(!disabled.redundancy_sprouting);
}

#[test]
fn propose_redundancy_sprout_prefers_tier1_disjoint_channel_and_blocks_duplicate() {
    let mut circuit = Circuit::new(Width::BITS_1, 3, 1, WireDelayMode::Combinational);
    let eq0 = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eq0, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: eq0, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();
    let mut editable = EditableCircuit::new(circuit, econ).expect("editable");
    let ledger = MarginalDebtLedger::new();
    let mut ledger = ledger;
    ledger.ensure_capacity(editable.circuit(), econ.split_code_tax);
    editable
        .economy_mut()
        .assign_sprout_debts(&ledger.node_debts);
    // Prime and mature primary node so Stage 3 sees live causal cone.
    let mut preds = vec![0u64; 1];
    for _ in 0..growth.diagnostic_window.max(32) {
        let _ = editable.step(&[0, 0, 0], &mut preds);
    }

    let mut obs = ObservationWindow::new(3, 256);
    for t in 0..160usize {
        let b0 = ((t + 1) % 2) as u64;
        let b1 = b0; // Channel 1 mirrors channel 0 on this window (redundant view).
        let b2 = ((t / 2) % 2) as u64;
        let frame = [b0, b1, b2];
        obs.push_frame_with_state(&frame, 0, &[]);
    }

    let mut diag_buf = DiagnosticBuffer::new(growth.diagnostic_window);
    let eval_start = obs.len() - growth.diagnostic_window;
    for t in eval_start..obs.len() {
        let prev = &obs.frames()[t - 1];
        let truth_frame = &obs.frames()[t];
        let pred = if prev[0] == 0 { 1 } else { 0 };
        diag_buf.push_frame(prev, truth_frame, &[pred], &[0], &[pred], &[true]);
    }

    let mut budget = TickBudget::new(10_000);
    let mut telemetry = SproutTelemetry::default();
    let proposal = propose_redundancy_sprout(
        &editable,
        &obs,
        &diag_buf,
        &growth,
        &econ,
        &mut budget,
        0,
        &mut telemetry,
    )
    .expect("stage 3 result")
    .expect("Stage 3 proposes cross-channel comparator");

    assert_eq!(proposal.tier, 1);
    assert_eq!(proposal.alt_channel_mask & 1u64, 0);
    assert_ne!(proposal.alt_channel_mask & (1u64 << 1), 0);
    assert_eq!(proposal.e_alt_diag, 0);
    assert!(proposal.effective_juvenile_ticks >= effective_juvenile_ticks(0, &econ, &growth));

    // Now repeat with channel 1 orthogonal to truth[0]: Stage 3 may only pick a causal-disjoint
    // non-ch0 route (never duplicating ch0).
    let mut obs_orth = ObservationWindow::new(3, 256);
    for t in 0..160usize {
        let b0 = ((t + 1) % 2) as u64;
        let b1 = ((t / 2) % 2) as u64;
        let b2 = ((t / 3) % 2) as u64;
        obs_orth.push_frame_with_state(&[b0, b1, b2], 0, &[]);
    }
    let mut diag_buf_orth = DiagnosticBuffer::new(growth.diagnostic_window);
    for t in eval_start..obs_orth.len() {
        let prev = &obs_orth.frames()[t - 1];
        let truth_frame = &obs_orth.frames()[t];
        let pred = if prev[0] == 0 { 1 } else { 0 };
        diag_buf_orth.push_frame(prev, truth_frame, &[pred], &[0], &[pred], &[true]);
    }
    let mut budget2 = TickBudget::new(10_000);
    if let Some(prop) = propose_redundancy_sprout(
        &editable,
        &obs_orth,
        &diag_buf_orth,
        &growth,
        &econ,
        &mut budget2,
        0,
        &mut telemetry,
    )
    .expect("stage 3 result")
    {
        assert_eq!(prop.alt_channel_mask & 1u64, 0);
    }
}

#[test]
fn m2b_b1_debt_amortization_law_covers_free_rider_undecidable_and_backward_reduction() {
    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();

    // 1. d <= 3 backward reduction (z_tot = 1): fast amortization keeps t_juv at the 128 floor.
    for d in 0..=3usize {
        let base = effective_juvenile_ticks(d, &econ, &growth);
        assert_eq!(base, econ.juvenile_ticks);
        let mut tel = SproutTelemetry::default();
        let got = compute_debt_amortization_juvenile_ticks(
            &[true, false, false],
            &[0.0, 5.0, 6.0],
            &[0.0, 64.0, 64.0],
            128,
            d,
            base,
            1.0,
            Width::BITS_1,
            &econ,
            &growth,
            Some(&mut tel),
        );
        assert_eq!(got, Some(128));
        assert_eq!(tel.candidate_undecidable, 0);
    }

    // 2. Zero-share free-rider rejection: zero positive credit on one new node rejects cleanly.
    let mut tel_fr = SproutTelemetry::default();
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[true, false, false],
            &[0.0, 5.0, 6.0],
            &[0.0, 64.0, 0.0],
            128,
            1,
            effective_juvenile_ticks(1, &econ, &growth),
            1.0,
            Width::BITS_1,
            &econ,
            &growth,
            Some(&mut tel_fr),
        ),
        None
    );
    assert_eq!(tel_fr.candidate_undecidable, 0);

    // 3. Stage-2 multi-node weak credit amortization: slowest new node determines t_debt > 128.
    let base2 = effective_juvenile_ticks(2, &econ, &growth);
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[false, false],
            &[5.0, 12.0],
            &[64.0, 6.4],
            128,
            2,
            base2,
            1.0,
            Width::BITS_1,
            &econ,
            &growth,
            None,
        ),
        Some(242)
    );

    // 4a. Clause (ii) (anti-parasite): a near-zero-share leaf (t_debt ~ 602) exceeds the undiluted
    //     ceiling 2 * W_obs = 512 when z_tot = 1, but survives once measured causal dilution
    //     z_tot = 4 scales the ceiling to 2048.
    let mut tel_undec = SproutTelemetry::default();
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[false, false],
            &[5.0, 12.0],
            &[64.0, 2.56],
            128,
            2,
            base2,
            1.0,
            Width::BITS_1,
            &econ,
            &growth,
            Some(&mut tel_undec),
        ),
        None
    );
    assert_eq!(tel_undec.candidate_undecidable, 1);
    let diluted = compute_debt_amortization_juvenile_ticks(
        &[false, false],
        &[5.0, 12.0],
        &[64.0, 2.56],
        128,
        2,
        base2,
        4.0,
        Width::BITS_1,
        &econ,
        &growth,
        None,
    )
    .expect("causal dilution z_tot = 4 admits the weak leaf");
    assert!((602..=603).contains(&diluted));

    // 4b. Clause (i) (anti-noise): uniformly weak correlations (cone crossover 2 + 550 > 512) are
    //     rejected even when the per-node ceiling is relaxed by z_tot = 4.
    let mut tel_noise = SproutTelemetry::default();
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[false, false],
            &[5.0, 6.0],
            &[1.28, 1.28],
            128,
            2,
            base2,
            4.0,
            Width::BITS_1,
            &econ,
            &growth,
            Some(&mut tel_noise),
        ),
        None
    );
    assert_eq!(tel_noise.candidate_undecidable, 1);

    // 4c. M2a d = 14 chain (c2a): gamma^13-attenuated leaves (t_debt = 1144 <= t_base) pass with the
    //     single code path; without base/z scaling the same cone is rejected at 512.
    let base14 = effective_juvenile_ticks(14, &econ, &growth);
    assert!(base14 > 512);
    let deep_credits = [128.0, 0.02729 * 128.0, 0.01941 * 128.0];
    let deep_debts = [12.0, 20.728, 21.931];
    let deep = compute_debt_amortization_juvenile_ticks(
        &[false, false, false],
        &deep_debts,
        &deep_credits,
        128,
        14,
        base14,
        7.71,
        Width::BITS_1,
        &econ,
        &growth,
        None,
    );
    assert_eq!(deep, Some(base14));
    let mut tel_deep = SproutTelemetry::default();
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[false, false, false],
            &deep_debts,
            &deep_credits,
            128,
            14,
            econ.juvenile_ticks,
            1.0,
            Width::BITS_1,
            &econ,
            &growth,
            Some(&mut tel_deep),
        ),
        None
    );
    assert_eq!(tel_deep.candidate_undecidable, 1);

    // 4d. Finite guards: non-finite z_tot and juvenile_ticks == 0 never loosen the law.
    let econ0 = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    assert_eq!(
        compute_debt_amortization_juvenile_ticks(
            &[false],
            &[5.0],
            &[64.0],
            128,
            1,
            0,
            f64::NAN,
            Width::BITS_1,
            &econ0,
            &growth,
            None,
        ),
        Some(11)
    );

    // 5. Circuit-level free-rider rejection via verify_stage2_debt_amortization_and_survival:
    //    useful node drives alternating BoundaryOut(0) cleanly; parasitic second node gets 0 share.
    let base_c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let editable = EditableCircuit::new(base_c, econ).unwrap();
    let mut obs = ObservationWindow::new(1, 256);
    for t in 0..256usize {
        obs.push_frame(&[(t % 2) as u64]);
    }
    let baseline = replay_current_baseline(
        &editable,
        &obs,
        &growth,
        &econ,
        0,
        true,
        &mut GrowthEvalAudit::default(),
    );
    let mut staged = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let split = staged.add_node(Primitive::Split);
    let useful = staged.add_node(Primitive::Eqz);
    let parasite = staged.add_node(Primitive::Eqz);
    staged.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    staged.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::NodeIn {
            node: useful,
            port: 0,
        },
    );
    staged.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn {
            node: parasite,
            port: 0,
        },
    );
    staged.connect(
        SignalSource::NodeOut {
            node: useful,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let staged_compiled = staged.compile().unwrap();
    assert_eq!(
        verify_stage2_debt_amortization_and_survival(
            &editable,
            &obs,
            &growth,
            &econ,
            &staged,
            &staged_compiled,
            &baseline,
            0,
            0,
            effective_juvenile_ticks(0, &econ, &growth),
            None,
            &mut GrowthEvalAudit::default(),
        ),
        None
    );
}

#[test]
fn stage3_measure_z_alt_and_survive_epoch_aligns_after_mid_window_ring_commit() {
    use crate::structural::graph_edit::splice_comparator_onto_port;
    use crate::structural::growth::redundancy_eval::{
        EvaluatedStage3Pre, stage3_measure_z_alt_and_survive,
    };

    let width = Width::BITS_1;
    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();
    let motif = [1u64, 1, 0, 0];

    // Epoch 0: reactive single-Delay circuit on port 1 before autonomous ring commit.
    let mut init_circ = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let init_delay = init_circ.add_node(Primitive::Delay { init: 0 });
    init_circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: init_delay,
            port: 0,
        },
    );
    init_circ.connect(
        SignalSource::NodeOut {
            node: init_delay,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    let mut editable = EditableCircuit::new(init_circ, econ).unwrap();
    let mut obs = ObservationWindow::new(2, 256);
    let mut pred = [0u64; 2];
    for t in 0..16usize {
        let pre_regs = editable.state().registers().to_vec();
        let frame = [motif[(t + 2) % 4], motif[t % 4]];
        editable.step(&frame, &mut pred).unwrap();
        obs.push_frame_with_state(&frame, editable.structure_epoch(), &pre_regs);
    }

    // Epoch 2: commit autonomous period-4 ring mid-window outputting `motif[t % 4]` on port 1.
    let mut ring_circ = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let d0 = ring_circ.add_node(Primitive::Delay { init: 0 });
    let d1 = ring_circ.add_node(Primitive::Delay { init: 0 });
    let d2 = ring_circ.add_node(Primitive::Delay { init: 1 });
    let d3 = ring_circ.add_node(Primitive::Delay { init: 1 });
    let ring_split = ring_circ.add_node(Primitive::Split);
    ring_circ.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    ring_circ.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    ring_circ.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: d3, port: 0 },
    );
    ring_circ.connect(
        SignalSource::NodeOut { node: d3, port: 0 },
        SignalSink::NodeIn {
            node: ring_split,
            port: 0,
        },
    );
    ring_circ.connect(
        SignalSource::NodeOut {
            node: ring_split,
            port: 0,
        },
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    ring_circ.connect(
        SignalSource::NodeOut {
            node: ring_split,
            port: 1,
        },
        SignalSink::BoundaryOut(1),
    );
    editable
        .recompile_preserving_state(ring_circ.clone(), &[None])
        .unwrap();
    editable.set_registers(&[0, 0, 1, 1]).unwrap();
    assert_eq!(editable.structure_epoch(), 2);

    for t in 16..96usize {
        let pre_regs = editable.state().registers().to_vec();
        // `BoundaryIn(0)` carries `motif[(t + 2) % 4]` so a 1-tick reactive `Delay` matches `motif[t % 4]` on port 1.
        let frame = [motif[(t + 2) % 4], motif[t % 4]];
        editable.step(&frame, &mut pred).unwrap();
        assert_eq!(pred[1], motif[t % 4]);
        obs.push_frame_with_state(&frame, editable.structure_epoch(), &pre_regs);
    }

    // Advance live registers 2 ticks out-of-phase while keeping `structure_epoch() == 2` so
    // survival depends on loading the epoch-2 snapshot at `start_idx = 16`.
    editable.step(&[0, 0], &mut pred).unwrap();
    editable.step(&[0, 0], &mut pred).unwrap();
    assert_eq!(editable.structure_epoch(), 2);

    let mut staged = ring_circ;
    let alt_delay = staged.add_node(Primitive::Delay { init: 0 });
    staged.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: alt_delay,
            port: 0,
        },
    );
    let alt_src = SignalSource::NodeOut {
        node: alt_delay,
        port: 0,
    };
    let spliced = splice_comparator_onto_port(&mut staged, 1, alt_src).unwrap();
    let old_to_new: Vec<Option<NodeId>> = (0..5).map(|i| Some(NodeId(i as u32))).collect();
    let pre = EvaluatedStage3Pre {
        staged,
        old_to_new,
        sub_node: spliced.sub_node,
        eqz_node: spliced.eqz_node,
        alt_src,
        alt_channel_mask: 1,
        e_alt_diag: 0,
        j_cand: 0.0,
        tier: 1,
        autonomous_ring: None,
        primary_tph_split: None,
    };

    let mut telemetry = SproutTelemetry::default();
    let mut audit = GrowthEvalAudit::default();
    let res = stage3_measure_z_alt_and_survive(
        &editable,
        &obs,
        &growth,
        &econ,
        1,
        0,
        &pre,
        &mut telemetry,
        &mut audit,
    );
    let (d_alt, z_alt, eff_juv) =
        res.expect("epoch-aligned Stage 3 reactive candidate must survive");
    assert_eq!(d_alt, 1);
    assert!(z_alt > 0.0, "expected positive z_alt, got {z_alt}");
    assert!(eff_juv > 0);
}
