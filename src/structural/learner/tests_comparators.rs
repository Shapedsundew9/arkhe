#[test]
fn stage3_forms_causal_disjoint_comparators_on_multiview_and_t1_preserving_epochs() {
    use crate::env::{
        GeneratorConfig, LfsrStage, MultiViewDriver, MultiViewTarget, MultiViewTransform,
        NoiseModel, NoisyEnvironment,
    };
    use crate::structural::graph_edit::derivation_cone_info;

    for width in [Width::BITS_1, Width::BITS_2] {
        let wire_delay = WireDelayMode::Combinational;
        let mv_cfg = GeneratorConfig::T2_MultiViewCoupled {
            driver: MultiViewDriver::Lfsr {
                stage: LfsrStage {
                    taps: vec![1, 1, 0, 1],
                    init: vec![1, 0, 1, 1],
                },
            },
            view_0: MultiViewTransform {
                delay: 1,
                mul_a: 1,
                add_b: 0,
            },
            view_1: MultiViewTransform {
                delay: 0,
                mul_a: 1,
                add_b: 1,
            },
            target: MultiViewTarget::Affine {
                lag: 2,
                mul_a: 1,
                add_b: 0,
            },
        };
        let sb = SeedBank::new(5);
        let mut env =
            NoisyEnvironment::new(mv_cfg.build(width).unwrap(), NoiseModel::None, sb).unwrap();
        let mut learner =
            ArkheLearner::new(width, 3, wire_delay, GrowthConfig::default(), sb).unwrap();
        let mut budget = TickBudget::new(200_000);
        let mut clean = [0u64; 3];
        let mut obs = [0u64; 3];
        let mut post_mismatches = 0usize;
        for t in 0..1200 {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            if t >= 700 && pred[2] != obs[2] {
                post_mismatches += 1;
            }
            learner.observe(&obs, &mut budget);
        }
        assert_eq!(
            post_mismatches, 0,
            "T2_MultiViewCoupled ({width:?}, {wire_delay:?}) must maintain 0 clean mismatches"
        );
        assert!(
            learner.redundancy_sprout_events() >= 1,
            "T2_MultiViewCoupled ({width:?}, {wire_delay:?}) must sprout Stage 3 redundancy"
        );
        assert_eq!(learner.starvation_prune_events(), 0);
        assert_eq!(learner.telemetry().sprout_blocked_max_nodes, 0);

        // Audit causal-support disjointness on comparator protecting port 2.
        let comp = learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .find(|c| c.target_port == 2)
            .expect("comparator on port 2");
        assert_eq!(
            comp.primary_channel_mask & comp.alt_channel_mask,
            0,
            "T2_MultiViewCoupled comparator must pick channel-disjoint Tier 1 route"
        );
        let circ = learner.editable().circuit();
        let pri_cone = derivation_cone_info(circ, &[SignalSink::BoundaryOut(2)]);
        let alt_cone = derivation_cone_info(
            circ,
            &[SignalSink::NodeIn {
                node: comp.sub_node,
                port: 1,
            }],
        );
        assert!(pri_cone.excl_nodes.is_disjoint(&alt_cone.excl_nodes));
        assert!(
            pri_cone
                .excl_reactive_leaves
                .is_disjoint(&alt_cone.excl_reactive_leaves)
        );
    }

    // Causal Split-primary TicksPerHop on T2_MultiViewCoupled (G2B.2 & Invariant 2).
    for width in [Width::BITS_1, Width::BITS_2] {
        let mv_cfg = GeneratorConfig::T2_MultiViewCoupled {
            driver: MultiViewDriver::Lfsr {
                stage: LfsrStage {
                    taps: vec![1, 1, 0, 0, 1, 1],
                    init: vec![1, 0, 1, 1, 0, 1],
                },
            },
            view_0: MultiViewTransform {
                delay: 1,
                mul_a: 1,
                add_b: 0,
            },
            view_1: MultiViewTransform {
                delay: 0,
                mul_a: 1,
                add_b: 0,
            },
            target: MultiViewTarget::Affine {
                lag: 4,
                mul_a: 1,
                add_b: 0,
            },
        };
        let sb = SeedBank::new(5);
        let mut env =
            NoisyEnvironment::new(mv_cfg.build(width).unwrap(), NoiseModel::None, sb).unwrap();
        let mut tph_circ = Circuit::new(width, 3, 3, WireDelayMode::TicksPerHop);
        let split_p = tph_circ.add_node(Primitive::Split);
        tph_circ.connect(
            crate::substrate::SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: split_p,
                port: 0,
            },
        );
        tph_circ.connect(
            crate::substrate::SignalSource::NodeOut {
                node: split_p,
                port: 0,
            },
            SignalSink::BoundaryOut(2),
        );
        let econ = EconomyConfig::default();
        let mut editable = EditableCircuit::new(tph_circ, econ).unwrap();
        if let Some(node_econ) = editable.economy_mut().node_mut(split_p.index()) {
            node_econ.juvenile_ticks = econ.juvenile_ticks;
        }
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), sb).unwrap();
        let mut budget = TickBudget::new(200_000);
        let mut clean = [0u64; 3];
        let mut obs = [0u64; 3];
        let mut post_mismatches = 0usize;
        for t in 0..1200 {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            if t >= 700 && pred[2] != obs[2] {
                post_mismatches += 1;
            }
            learner.observe(&obs, &mut budget);
        }
        assert_eq!(
            post_mismatches, 0,
            "Split-primary T2_MultiViewCoupled ({width:?}, TicksPerHop) must maintain 0 clean mismatches"
        );
        assert!(
            learner.redundancy_sprout_events() >= 1,
            "Split-primary T2_MultiViewCoupled ({width:?}, TicksPerHop) must sprout Stage 3 redundancy"
        );
        assert_eq!(learner.starvation_prune_events(), 0);
        assert_eq!(learner.telemetry().sprout_blocked_max_nodes, 0);
        let comp = learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .find(|c| c.target_port == 2)
            .expect("comparator on port 2 in Split-primary TicksPerHop");
        assert_eq!(comp.primary_channel_mask & comp.alt_channel_mask, 0);
        let circ = learner.editable().circuit();
        assert!(circ.edges().iter().all(|e| e.hops == 1));
        let pri_cone = derivation_cone_info(circ, &[SignalSink::BoundaryOut(2)]);
        let alt_cone = derivation_cone_info(
            circ,
            &[SignalSink::NodeIn {
                node: comp.sub_node,
                port: 1,
            }],
        );
        assert!(pri_cone.excl_nodes.is_disjoint(&alt_cone.excl_nodes));
        assert!(
            pri_cone
                .excl_reactive_leaves
                .is_disjoint(&alt_cone.excl_reactive_leaves)
        );
    }

    // K=1 multi-route T1 preserves Stage 2 epoch_snapshots identically vs redundancy_sprouting: false.
    for (is_alternating, t1_cfg) in [
        (true, GeneratorConfig::T1_Alternating { a: 0, b: 1 }),
        (
            false,
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 1],
            },
        ),
    ] {
        let run_t1 = |redundancy_sprouting: bool| {
            let sb = SeedBank::new(2);
            let mut env =
                NoisyEnvironment::new(t1_cfg.build(Width::BITS_1).unwrap(), NoiseModel::None, sb)
                    .unwrap();
            let mut learner = ArkheLearner::new(
                Width::BITS_1,
                1,
                WireDelayMode::Combinational,
                GrowthConfig {
                    redundancy_sprouting,
                    ..GrowthConfig::default()
                },
                sb,
            )
            .unwrap();
            let mut budget = TickBudget::new(200_000);
            let mut clean = [0u64; 1];
            let mut obs = [0u64; 1];
            for _ in 0..800 {
                env.step_frame(&mut clean, &mut obs);
                let _ = learner.predict(&mut budget);
                learner.observe(&obs, &mut budget);
            }
            learner
        };

        let learner = run_t1(true);
        let baseline_learner = run_t1(false);
        assert!(learner.redundancy_sprout_events() >= 1);
        assert_eq!(learner.active_comparator_count(), 1);
        assert_eq!(learner.starvation_prune_events(), 0);

        let snapshots_with_stage3 = learner.epoch_snapshots();
        let snapshots_without_stage3 = baseline_learner.epoch_snapshots();
        assert!(!snapshots_with_stage3.is_empty());
        assert_eq!(snapshots_with_stage3, snapshots_without_stage3);
        let epochs: Vec<usize> = snapshots_with_stage3.iter().map(|s| s.epoch).collect();
        if is_alternating {
            assert_eq!(epochs, vec![0]);
        } else {
            assert!(snapshots_with_stage3.len() >= 2);
        }
        assert_eq!(learner.comparator_disagreement_ticks(), 0);
        assert!(learner.comparator_agreement_ticks() > 0);
    }
}

#[test]
fn stage3_halts_cleanly_on_noisy_constant_non_redundant_t2_and_resists_5pct_thrashing() {
    use crate::env::{CrossNonlinearOp, GeneratorConfig, LfsrStage, NoiseModel, NoisyEnvironment};

    // 1. NoisyConstant halts at 0 nodes / 0 redundancy sprouts.
    for value in [0u64, 1] {
        let sb = SeedBank::new(3);
        let mut env = NoisyEnvironment::new(
            GeneratorConfig::T1_Constant { value }
                .build(Width::BITS_1)
                .unwrap(),
            NoiseModel::IndependentSubstitution {
                epsilon: 0.05,
                channels: vec![0],
            },
            sb,
        )
        .unwrap();
        let mut learner = ArkheLearner::new(
            Width::BITS_1,
            1,
            WireDelayMode::Combinational,
            GrowthConfig::default(),
            sb,
        )
        .unwrap();
        let mut budget = TickBudget::new(100_000);
        let mut clean = [0u64; 1];
        let mut obs = [0u64; 1];
        for _ in 0..500 {
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.predict(&mut budget);
            learner.observe(&obs, &mut budget);
        }
        assert_eq!(learner.editable().circuit().node_count(), 0);
        assert_eq!(learner.redundancy_sprout_events(), 0);
        assert_eq!(learner.active_comparator_count(), 0);
    }

    // 2a. Genuinely non-redundant T2_CrossNonlinear (deg 11 x deg 9, period 1,046,017) halts at 0 comparators on channel 2.
    {
        let non_red_cfg = GeneratorConfig::T2_CrossNonlinear {
            driver_0: LfsrStage {
                taps: vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1],
                init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
            },
            driver_1: LfsrStage {
                taps: vec![0, 0, 0, 1, 0, 0, 0, 0, 1],
                init: vec![1, 1, 0, 1, 0, 1, 1, 0, 1],
            },
            lag_0: 1,
            lag_1: 2,
            op: CrossNonlinearOp::MulEqz,
        };
        let sb_nr = SeedBank::new(4);
        let mut env_nr = NoisyEnvironment::new(
            non_red_cfg.build(Width::BITS_1).unwrap(),
            NoiseModel::None,
            sb_nr,
        )
        .unwrap();
        let mut learner_nr = ArkheLearner::new(
            Width::BITS_1,
            3,
            WireDelayMode::Combinational,
            GrowthConfig::default(),
            sb_nr,
        )
        .unwrap();
        let mut budget_nr = TickBudget::new(200_000);
        let mut clean_nr = [0u64; 3];
        let mut obs_nr = [0u64; 3];
        for _ in 0..800 {
            env_nr.step_frame(&mut clean_nr, &mut obs_nr);
            let _ = learner_nr.predict(&mut budget_nr);
            learner_nr.observe(&obs_nr, &mut budget_nr);
        }
        assert!(
            learner_nr
                .editable()
                .economy()
                .comparators()
                .iter()
                .all(|c| c.target_port != 2),
            "non-redundant T2_CrossNonlinear (deg 11 x deg 9) target port 2 must form 0 comparators"
        );
    }

    // 2b. Short-period T2_CrossNonlinear (deg 4 x deg 4, ch2 period 21) forms a valid causal-disjoint
    //     port-2 comparator (primary {ch0, ch1} vs alt {ch2} = 0b100) with 0 starvation/disagreement prunes.
    {
        let short_cfg = GeneratorConfig::T2_CrossNonlinear {
            driver_0: LfsrStage {
                taps: vec![1, 1, 0, 1],
                init: vec![1, 0, 0, 1],
            },
            driver_1: LfsrStage {
                taps: vec![1, 0, 1, 1],
                init: vec![1, 1, 0, 1],
            },
            lag_0: 1,
            lag_1: 2,
            op: CrossNonlinearOp::MulEqz,
        };
        let sb_sp = SeedBank::new(4);
        let mut env_sp = NoisyEnvironment::new(
            short_cfg.build(Width::BITS_1).unwrap(),
            NoiseModel::None,
            sb_sp,
        )
        .unwrap();
        let mut learner_sp = ArkheLearner::new(
            Width::BITS_1,
            3,
            WireDelayMode::Combinational,
            GrowthConfig::default(),
            sb_sp,
        )
        .unwrap();
        let mut budget_sp = TickBudget::new(200_000);
        let mut clean_sp = [0u64; 3];
        let mut obs_sp = [0u64; 3];
        for _ in 0..800 {
            env_sp.step_frame(&mut clean_sp, &mut obs_sp);
            let _ = learner_sp.predict(&mut budget_sp);
            learner_sp.observe(&obs_sp, &mut budget_sp);
        }
        let port2_comps: Vec<_> = learner_sp
            .editable()
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == 2)
            .collect();
        assert_eq!(
            port2_comps.len(),
            1,
            "short-period deg 4 x deg 4 target port 2 must form 1 comparator"
        );
        assert_eq!(
            port2_comps[0].primary_channel_mask & port2_comps[0].alt_channel_mask,
            0,
            "port 2 comparator source masks must be disjoint"
        );
        assert_eq!(
            port2_comps[0].alt_channel_mask, 0b100,
            "port 2 alt derivation must route via channel 2 self-history (0b100)"
        );
        assert_eq!(learner_sp.starvation_prune_events(), 0);
        assert_eq!(learner_sp.disagreement_prune_events(), 0);
    }

    // 3. NoisyAlternating (eps=0.05) forms comparator without sprout/prune thrashing.
    let sb_na = SeedBank::new(0);
    let mut env_na = NoisyEnvironment::new(
        GeneratorConfig::T1_Alternating { a: 0, b: 1 }
            .build(Width::BITS_1)
            .unwrap(),
        NoiseModel::IndependentSubstitution {
            epsilon: 0.05,
            channels: vec![0],
        },
        sb_na,
    )
    .unwrap();
    let mut learner_na = ArkheLearner::new(
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        sb_na,
    )
    .unwrap();
    let mut budget_na = TickBudget::new(200_000);
    let mut clean_na = [0u64; 1];
    let mut obs_na = [0u64; 1];
    for _ in 0..1600 {
        env_na.step_frame(&mut clean_na, &mut obs_na);
        let _ = learner_na.predict(&mut budget_na);
        learner_na.observe(&obs_na, &mut budget_na);
    }
    assert_eq!(learner_na.redundancy_sprout_events(), 1);
    assert_eq!(learner_na.active_comparator_count(), 1);
    assert_eq!(learner_na.disagreement_prune_events(), 0);
    assert_eq!(learner_na.starvation_prune_events(), 0);
}

#[test]
fn stage3_respects_cross_port_budget_and_juvenile_sibling_non_starvation() {
    use crate::substrate::SignalSource;
    // Port 0 solved (mature); Port 1 unsolved with juvenile node blocks Stage 3 on Port 0.
    let width = Width::BITS_1;
    let mut circ = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let eq0 = circ.add_node(Primitive::Eqz);
    circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eq0, port: 0 },
    );
    circ.connect(
        SignalSource::NodeOut { node: eq0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let d1 = circ.add_node(Primitive::Delay { init: 0 });
    circ.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    circ.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::BoundaryOut(1),
    );

    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();
    let mut editable = EditableCircuit::new(circ, econ).unwrap();
    // Make node 0 (port 0) mature and node 1 (port 1) juvenile.
    editable.economy_mut().node_mut(0).unwrap().juvenile_ticks = 0;
    editable.economy_mut().node_mut(1).unwrap().juvenile_ticks = 128;

    let mut learner = ArkheLearner::from_editable(editable, growth, SeedBank::new(7)).unwrap();
    assert!(learner.sibling_has_juvenile_nodes(0));

    // Feed alternating port 0 and noisy/unsolved port 1; Stage 3 must wait until sibling matures.
    let mut budget = TickBudget::new(20_000);
    for t in 0..80u64 {
        let a = t % 2;
        let b = if t % 3 == 0 { 1 } else { 0 };
        let _ = learner.predict(&mut budget);
        learner.observe(&[a, b], &mut budget);
        if learner.sibling_has_juvenile_nodes(0) {
            assert_eq!(learner.redundancy_sprout_events(), 0);
        }
    }
}

#[test]
fn wake_disagreement_triggers_handoff_and_refutation_prune_within_64_ticks() {
    use crate::env::{
        GeneratorConfig, LfsrStage, MultiViewDriver, MultiViewTarget, MultiViewTransform,
        NoiseModel, NoisyEnvironment,
    };

    for width in [Width::BITS_1, Width::BITS_2] {
        let fault_tick = 1000u64;
        let cfg = GeneratorConfig::T2_MultiViewCoupled {
            driver: MultiViewDriver::Lfsr {
                stage: LfsrStage {
                    taps: vec![1, 1, 0, 1],
                    init: vec![1, 0, 1, 1],
                },
            },
            // ch0 has shorter lag (tau = 1) so Stage 2 locks ch0 first; ch1 has tau = 2 so Stage 3 uses ch1.
            view_0: MultiViewTransform {
                delay: 1,
                mul_a: 1,
                add_b: 0,
            },
            view_1: MultiViewTransform {
                delay: 0,
                mul_a: 1,
                add_b: 1,
            },
            target: MultiViewTarget::Affine {
                lag: 2,
                mul_a: 1,
                add_b: 0,
            },
        };
        let fault_eps = 1.0 - 1.0 / (2.0f64.powi(i32::from(width.bits())));
        let noise = NoiseModel::ChannelFaultSchedule {
            base_epsilon: 0.0,
            base_channels: Vec::new(),
            fault_tick,
            fault_epsilon: fault_eps,
            fault_channels: vec![0],
        };
        let sb = SeedBank::new(11);
        let mut env = NoisyEnvironment::new(cfg.build(width).unwrap(), noise, sb).unwrap();
        let mut learner = ArkheLearner::new(
            width,
            3,
            WireDelayMode::Combinational,
            GrowthConfig::default(),
            sb,
        )
        .unwrap();
        let mut budget = TickBudget::new(200_000);
        let mut clean = [0u64; 3];
        let mut obs = [0u64; 3];
        let mut recovered_mismatches = 0usize;
        for t in 0..1400 {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            if t >= fault_tick + 64 && pred[2] != clean[2] {
                recovered_mismatches += 1;
            }
            learner.observe(&obs, &mut budget);
        }
        assert!(
            learner.redundancy_sprout_events() >= 1,
            "pre-fault redundancy must form"
        );
        assert!(
            learner.driver_handoff_events() >= 1,
            "fault on primary ch0 must trigger driver handoff ({width:?})"
        );
        assert!(
            learner.disagreement_prune_events() >= 1,
            "fault on primary ch0 must prune broken ch0 route ({width:?})"
        );
        assert_eq!(
            recovered_mismatches, 0,
            "target port 2 must recover 0 clean error within <= 64 ticks ({width:?})"
        );
    }
}

#[test]
fn offline_loopback_detects_deceptive_contradiction_freezes_null_and_prunes_minority_of_3() {
    use crate::structural::build_autonomous_ring_source;
    use crate::structural::graph_edit::splice_comparator_onto_port;
    use crate::substrate::SignalSource;

    // 1. Deceptive lag-2 vs period-6 [0, 1, 0, 1, 0, 0] (Charter §1.3) offline falsification + frozen null.
    {
        let width = Width::BITS_1;
        let mut circ = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        // Primary: deceptive lag-2 reactive predictor Delay(Delay(BoundaryIn(0)))
        let d1 = circ.add_node(Primitive::Delay { init: 0 });
        let d2 = circ.add_node(Primitive::Delay { init: 1 });
        circ.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        circ.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        circ.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        // Alt: exact period-6 autonomous delay ring [0, 1, 0, 1, 0, 0]
        let motif = [0u64, 1, 0, 1, 0, 0];
        let (_, _, ring_src) = build_autonomous_ring_source(&mut circ, 6, &motif);
        let spliced = splice_comparator_onto_port(&mut circ, 0, ring_src).unwrap();
        let econ = EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        };
        let mut editable = EditableCircuit::new(circ, econ).unwrap();
        let comp_idx = editable
            .register_comparator(spliced.sub_node, spliced.eqz_node, 0, 1, 0)
            .unwrap();
        let _ = comp_idx;

        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0))
                .unwrap();
        let mut budget = TickBudget::new(20_000);
        // Seed wake null model cleanly over 24 ticks (before W_diag=64 refutation prunes lag-2).
        for t in 0..24 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[motif[t % 6]], &mut budget);
        }
        let wake_null_before = (
            learner.editable().economy().scorers()[0]
                .null_model()
                .probability(0)
                .to_bits(),
            learner.editable().economy().scorers()[0]
                .null_model()
                .probability(1)
                .to_bits(),
            learner.editable().economy().scorers()[0]
                .null_model()
                .last_symbol(),
        );

        let report = learner.run_offline_loopback(128);
        let wake_null_after = (
            learner.editable().economy().scorers()[0]
                .null_model()
                .probability(0)
                .to_bits(),
            learner.editable().economy().scorers()[0]
                .null_model()
                .probability(1)
                .to_bits(),
            learner.editable().economy().scorers()[0]
                .null_model()
                .last_symbol(),
        );
        assert_eq!(
            wake_null_before, wake_null_after,
            "Sleep loopback must keep wake NullModel frozen"
        );
        assert!(report.contradiction_detected);
        assert!(report.comparator_disagreement_ticks >= 1);
        assert!(report.max_circular_discrepancy >= 1);
        assert!(report.sleep_comparator_flux < 0.0);
    }

    // 2. 3-route majority pruning: tests BOTH minority faulty alt AND minority faulty primary.
    for primary_is_minority in [false, true] {
        let width = Width::BITS_1;
        let mut circ = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let (_, _, r1) = build_autonomous_ring_source(&mut circ, 2, &[0, 1]);
        let (_, _, r2) = build_autonomous_ring_source(&mut circ, 2, &[0, 1]);
        // Faulty 3rd route: constant-0 delay loop `[0, 0]` (disagrees on odd ticks).
        let (_, _, r_fault) = build_autonomous_ring_source(&mut circ, 2, &[0, 0]);

        let (pri, alt_a, alt_b) = if primary_is_minority {
            (r_fault, r1, r2)
        } else {
            (r1, r2, r_fault)
        };
        circ.connect(pri, SignalSink::BoundaryOut(0));
        let sp_a = splice_comparator_onto_port(&mut circ, 0, alt_a).unwrap();
        let sp_b = splice_comparator_onto_port(&mut circ, 0, alt_b).unwrap();

        let econ = EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        };
        let mut editable = EditableCircuit::new(circ, econ).unwrap();
        editable
            .register_comparator(sp_a.sub_node, sp_a.eqz_node, 0, 1 << 60, 1 << 61)
            .unwrap();
        editable
            .register_comparator(sp_b.sub_node, sp_b.eqz_node, 0, 1 << 60, 1 << 62)
            .unwrap();
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(9))
                .unwrap();
        let mut budget = TickBudget::new(20_000);
        // Warm wake NullModel for 16 ticks (< W_diag=64) so comparators stay intact until Sleep.
        for t in 0..16 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[(t % 2) as u64], &mut budget);
        }
        assert_eq!(learner.active_comparator_count(), 2);

        let report = learner.run_offline_loopback(128);
        assert_eq!(report.minority_routes_pruned, 1);
        assert_eq!(
            learner.active_comparator_count(),
            1,
            "exact 1 surviving comparator between the 2 agreeing true routes must remain"
        );
        // After pruning the faulty minority route, a second loopback sees zero disagreement.
        let clean_report = learner.run_offline_loopback(64);
        assert!(!clean_report.contradiction_detected);
        assert_eq!(clean_report.comparator_disagreement_ticks, 0);
        assert_eq!(clean_report.max_circular_discrepancy, 0);
    }
}

#[test]
fn stage2_promotes_autonomous_ring_comparator_on_noisy_alternating() {
    for seed in [1u64, 3u64] {
        let sb = SeedBank::new(seed);
        let cfg = GeneratorConfig::T1_Alternating { a: 0, b: 3 };
        let generator = cfg.build(Width::BITS_2).unwrap();
        let mut env = NoisyEnvironment::new(
            generator,
            NoiseModel::IndependentSubstitution {
                epsilon: 0.05,
                channels: vec![0],
            },
            sb,
        )
        .unwrap();
        let mut learner = ArkheLearner::new_with_config(
            Width::BITS_2,
            1,
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig::default(),
            sb,
        )
        .unwrap();
        let mut budget = TickBudget::new(50_000);
        let mut clean = [0u64];
        let mut obs = [0u64];
        let mut post_warmup_clean_mismatches = 0u64;
        for t in 0..2_000u64 {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            if t >= 600 && pred[0] != clean[0] {
                post_warmup_clean_mismatches += 1;
            }
            learner.observe(&obs, &mut budget);
        }
        assert!(
            learner.active_comparator_count() >= 1,
            "seed={seed} should retain autonomous-vs-reactive comparator"
        );
        assert!(
            learner.driver_handoff_events() >= 1 || learner.ring_closure_events() >= 1,
            "seed={seed} must promote autonomous ring over noisy reactive driver"
        );
        assert_eq!(learner.starvation_prune_events(), 0);
        if seed == 3 {
            assert_eq!(
                learner.disagreement_prune_events(),
                0,
                "seed={seed} should avoid false refutation pruning of reactive peer"
            );
        }
        assert_eq!(
            post_warmup_clean_mismatches, 0,
            "seed={seed} must settle cleanly to zero clean mismatches after ring handoff"
        );
    }
}

#[test]
fn all_golden_trace_configs_comparator_audit() {
    use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};
    use crate::structural::graph_edit::derivation_cone_info;

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    struct AuditEdge {
        src: String,
        dst: String,
        hops: u16,
    }
    #[derive(Debug, PartialEq, Eq, Deserialize)]
    struct AuditEvent {
        tick: u64,
        kind: String,
        node_count: usize,
        details: String,
    }
    #[derive(Deserialize)]
    struct GoldenFixtureStub {
        events: Vec<AuditEvent>,
        final_circuit_nodes: Vec<String>,
        final_circuit_edges: Vec<AuditEdge>,
    }

    let cases = [
        (
            "alt_k1_comb_s20",
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            Width::BITS_1,
            WireDelayMode::Combinational,
            20u64,
            400u64,
        ),
        (
            "alt_k1_tph_s20",
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            Width::BITS_1,
            WireDelayMode::TicksPerHop,
            20u64,
            400u64,
        ),
        (
            "alt_k2_comb_s21",
            GeneratorConfig::T1_Alternating { a: 0, b: 3 },
            Width::BITS_2,
            WireDelayMode::Combinational,
            21u64,
            400u64,
        ),
        (
            "alt_k2_tph_s21",
            GeneratorConfig::T1_Alternating { a: 0, b: 3 },
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            21u64,
            400u64,
        ),
        (
            "motif011_k1_comb_s22",
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 1],
            },
            Width::BITS_1,
            WireDelayMode::Combinational,
            22u64,
            500u64,
        ),
        (
            "motif013_k2_comb_s22",
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3],
            },
            Width::BITS_2,
            WireDelayMode::Combinational,
            22u64,
            500u64,
        ),
        (
            "affine_k2_comb_s23",
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
            Width::BITS_2,
            WireDelayMode::Combinational,
            23u64,
            500u64,
        ),
        (
            "affine_k2_tph_s23",
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            23u64,
            500u64,
        ),
    ];

    for (name, gen_cfg, width, wire_delay, seed, horizon) in cases {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("golden")
            .join(format!("{name}.json"));
        let golden: GoldenFixtureStub =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read fixture"))
                .expect("parse fixture");

        let sb = SeedBank::new(seed);
        let generator = gen_cfg.build(width).expect("build generator");
        let mut env = NoisyEnvironment::new(generator, NoiseModel::None, sb).expect("build env");
        let mut learner = ArkheLearner::new_with_config(
            width,
            1,
            wire_delay,
            EconomyConfig::default(),
            GrowthConfig::default(),
            sb,
        )
        .expect("learner");
        let mut budget = TickBudget::new(100_000);
        let mut clean = [0u64; 1];
        let mut obs = [0u64; 1];
        let mut events = Vec::new();
        let mut prev_sprouts = 0u64;
        let mut prev_prunes = 0u64;
        let mut prev_rings = 0u64;

        for t in 0..horizon {
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.predict(&mut budget);
            learner.observe(&obs, &mut budget);

            if learner.sprout_events() > prev_sprouts {
                prev_sprouts = learner.sprout_events();
                events.push(AuditEvent {
                    tick: t,
                    kind: "Sprout".to_owned(),
                    node_count: learner.editable().circuit().node_count(),
                    details: format!("sprout_events={}", learner.sprout_events()),
                });
            }
            if learner.starvation_prune_events() > prev_prunes {
                prev_prunes = learner.starvation_prune_events();
                events.push(AuditEvent {
                    tick: t,
                    kind: "StarvationPrune".to_owned(),
                    node_count: learner.editable().circuit().node_count(),
                    details: format!("prune_events={}", learner.starvation_prune_events()),
                });
            }
            if learner.ring_closure_events() > prev_rings {
                prev_rings = learner.ring_closure_events();
                events.push(AuditEvent {
                    tick: t,
                    kind: "RingClosure".to_owned(),
                    node_count: learner.editable().circuit().node_count(),
                    details: format!("ring_events={}", learner.ring_closure_events()),
                });
            }
        }

        assert_eq!(events, golden.events, "{name} events must match golden");
        assert_eq!(
            learner.starvation_prune_events(),
            0,
            "{name} must not starve"
        );

        let circ = learner.editable().circuit();
        let nodes: Vec<String> = circ.nodes().iter().map(|n| format!("{n:?}")).collect();
        let edges: Vec<AuditEdge> = circ
            .edges()
            .iter()
            .map(|e| AuditEdge {
                src: format!("{:?}", e.src),
                dst: format!("{:?}", e.dst),
                hops: e.hops,
            })
            .collect();

        if learner.active_comparator_count() == 0 {
            assert_eq!(nodes, golden.final_circuit_nodes, "{name} nodes");
            assert_eq!(edges, golden.final_circuit_edges, "{name} edges");
        } else {
            for comp in learner.editable().economy().comparators() {
                let pri_cone =
                    derivation_cone_info(circ, &[SignalSink::BoundaryOut(comp.target_port)]);
                let alt_cone = derivation_cone_info(
                    circ,
                    &[SignalSink::NodeIn {
                        node: comp.sub_node,
                        port: 1,
                    }],
                );
                assert!(
                    pri_cone.excl_nodes.is_disjoint(&alt_cone.excl_nodes),
                    "{name} comparator must have disjoint interior cones"
                );
                assert!(
                    pri_cone
                        .excl_reactive_leaves
                        .is_disjoint(&alt_cone.excl_reactive_leaves),
                    "{name} comparator must have disjoint causal leaves"
                );
            }
        }

        let masks: Vec<(u64, u64)> = learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .map(|c| (c.primary_channel_mask, c.alt_channel_mask))
            .collect();
        eprintln!(
            "golden_audit case={name} events_eq={} redundancy_sprout_events={} \
                 starvation_prune_events={} active_comparator_count={} masks={masks:?} \
                 agree={} disagree={} final_nodes={nodes:?}",
            events == golden.events,
            learner.redundancy_sprout_events(),
            learner.starvation_prune_events(),
            learner.active_comparator_count(),
            learner.comparator_agreement_ticks(),
            learner.comparator_disagreement_ticks(),
        );
    }
}

#[test]
fn t2_cross_nonlinear_deg11_deg9_zero_redundancy_sprouts() {
    use crate::env::{CrossNonlinearOp, GeneratorConfig, LfsrStage, NoiseModel, NoisyEnvironment};

    let driver_0 = LfsrStage {
        taps: vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1],
        init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
    };
    let driver_1 = LfsrStage {
        taps: vec![0, 0, 0, 1, 0, 0, 0, 0, 1],
        init: vec![1, 1, 0, 1, 0, 1, 1, 0, 1],
    };
    for (label, op, lag_0, lag_1, wire_delay) in [
        (
            "MulEqz(1,2,Comb)",
            CrossNonlinearOp::MulEqz,
            1,
            2,
            WireDelayMode::Combinational,
        ),
        (
            "MulEqzPair(4,4,Comb)",
            CrossNonlinearOp::MulEqzPair,
            4,
            4,
            WireDelayMode::Combinational,
        ),
        (
            "MulEqzPair(4,4,TPH)",
            CrossNonlinearOp::MulEqzPair,
            4,
            4,
            WireDelayMode::TicksPerHop,
        ),
    ] {
        let cfg = GeneratorConfig::T2_CrossNonlinear {
            driver_0: driver_0.clone(),
            driver_1: driver_1.clone(),
            lag_0,
            lag_1,
            op,
        };
        let sb = SeedBank::new(0);
        let mut env =
            NoisyEnvironment::new(cfg.build(Width::BITS_1).unwrap(), NoiseModel::None, sb).unwrap();
        let mut learner =
            ArkheLearner::new(Width::BITS_1, 3, wire_delay, GrowthConfig::default(), sb).unwrap();
        let mut budget = TickBudget::new(200_000);
        let mut clean = [0u64; 3];
        let mut obs = [0u64; 3];
        for _ in 0..2_000 {
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.predict(&mut budget);
            learner.observe(&obs, &mut budget);
        }
        assert_eq!(
            learner.redundancy_sprout_events(),
            0,
            "{label} (deg 11 x deg 9) must have zero redundancy_sprout_events"
        );
        assert_eq!(
            learner.active_comparator_count(),
            0,
            "{label} (deg 11 x deg 9) must have zero active comparators"
        );
    }
}

#[test]
fn comparator_wake_window_tail_helpers_match_dual_timescale() {
    let mut win = ComparatorWakeWindow::new(NodeId(0), 256);
    for _ in 0..192 {
        win.push(false, 1.0, 1.0, false, false);
    }
    assert!(!win.is_full());
    assert_eq!(win.disagree.len(), 192);
    for _ in 0..64 {
        win.push(true, -1.0, 1.0, true, false);
    }
    assert!(win.is_full());
    assert_eq!(win.disagreement_count_tail(64), 64);
    assert_eq!(win.e_primary_count_tail(64), 64);
    assert_eq!(win.e_alt_count_tail(64), 0);
    assert!((win.flux_primary_tail(64) + 64.0).abs() < 1e-12);
    assert!((win.flux_alt_tail(64) - 64.0).abs() < 1e-12);
    assert_eq!(win.disagreement_count(), 64);
    assert!((win.flux_primary() - 128.0).abs() < 1e-12);
    assert!((win.flux_alt() - 256.0).abs() < 1e-12);
}

#[test]
fn m2b_b2_bankruptcy_refutation_excises_one_sided_vs_both_starved_regime_shift() {
    use crate::structural::graph_edit::splice_comparator_onto_port;
    use std::collections::BTreeSet;

    let build_two_arm_learner = || {
        let mut circ = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
        let pri_eqz = circ.add_node(Primitive::Eqz);
        circ.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: pri_eqz,
                port: 0,
            },
        );
        circ.connect(
            SignalSource::NodeOut {
                node: pri_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let alt_delay = circ.add_node(Primitive::Delay { init: 0 });
        circ.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: alt_delay,
                port: 0,
            },
        );
        let spliced = splice_comparator_onto_port(
            &mut circ,
            0,
            SignalSource::NodeOut {
                node: alt_delay,
                port: 0,
            },
        )
        .unwrap();
        let econ = EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        };
        let mut editable = EditableCircuit::new(circ, econ).unwrap();
        editable
            .register_comparator(spliced.sub_node, spliced.eqz_node, 0, 1, 2)
            .unwrap();
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0))
                .unwrap();
        let w_diag = learner.growth_config.diagnostic_window;
        for _ in 0..w_diag {
            learner.comparator_windows[0].push(true, 1.0, -1.0, false, true);
        }
        (learner, pri_eqz, alt_delay)
    };

    // 1. Both exclusive arms starved (regime shift): 1-sided bankruptcy refutation MUST NOT fire;
    //    scoped starvation counters attribute the event to port 0 and comparators.
    {
        let (mut learner, pri_eqz, alt_delay) = build_two_arm_learner();
        let mut starved_both = BTreeSet::new();
        starved_both.insert(pri_eqz);
        starved_both.insert(alt_delay);
        assert!(
            !learner.try_wake_comparator_bankruptcy_refutation(&starved_both),
            "both-starved comparator must decline 1-sided refutation"
        );
        assert_eq!(learner.active_comparator_count(), 1);
        assert_eq!(learner.disagreement_prune_events(), 0);

        let pre_circ = learner.editable.circuit().clone();
        let pre_comps = learner.editable.economy().comparators().to_vec();
        learner.record_scoped_starvation_prune(&pre_circ, &pre_comps, &starved_both);
        assert_eq!(learner.port_starvation_prune_events(), &[1, 0]);
        assert_eq!(learner.comparator_starvation_prune_events(), 1);
    }

    // 2. End-to-end observe() on 1-sided bankruptcy (alt_delay energy < 0 while pri_eqz solvent):
    //    triggers atomic 1-sided comparator refutation without recording starvation prune.
    {
        let (mut learner, pri_eqz, alt_delay) = build_two_arm_learner();
        learner
            .editable
            .economy_mut()
            .node_mut(pri_eqz.index())
            .unwrap()
            .energy = 100.0;
        learner
            .editable
            .economy_mut()
            .node_mut(alt_delay.index())
            .unwrap()
            .energy = -1.0;
        let mut budget = TickBudget::new(10_000);
        let _ = learner.predict(&mut budget);
        learner.observe(&[1, 0], &mut budget);

        assert_eq!(learner.active_comparator_count(), 0);
        assert_eq!(learner.disagreement_prune_events(), 1);
        assert_eq!(learner.starvation_prune_events(), 0);
        assert_eq!(learner.port_starvation_prune_events(), &[0, 0]);
        assert_eq!(learner.comparator_starvation_prune_events(), 0);
        // Primary BoundaryOut(0) route remains intact after alt excision.
        let mut check_budget = TickBudget::new(10_000);
        let pred = learner.predict(&mut check_budget);
        assert_eq!(pred[0], 0);
    }
}

#[test]
fn commit_sprout_rescales_diluted_cross_port_juveniles_on_shared_wire_split() {
    let width = Width::BITS_2;
    let econ = EconomyConfig::default();
    let growth = GrowthConfig::default();
    let wire = |prims: &[Primitive], edges: &[(SignalSource, SignalSink)]| -> Circuit {
        let mut c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
        for &p in prims {
            c.add_node(p);
        }
        for &(s, d) in edges {
            c.connect(s, d);
        }
        c
    };
    let n_out = |id: u32, port: u8| SignalSource::NodeOut {
        node: NodeId(id),
        port,
    };
    let n_in = |id: u32| SignalSink::NodeIn {
        node: NodeId(id),
        port: 0,
    };
    let proposal = |circuit: Circuit| crate::structural::growth::ScoredSproutProposal {
        circuit,
        e_cand: 0,
        j_cand: 10.0,
        effective_juvenile_ticks: 64,
        palette_circuit: None,
        macro_calls_added: 0,
    };
    let delay = Primitive::Delay { init: 0 };

    // Port 1 driven by `BoundaryIn(1) -> Split(0) -> Delay(1) -> Split(2) -> BoundaryOut(1)` plus
    // zero-credit `Delay(3)` on `Split(2):1`: positive-credit juveniles rescale; zero-credit do not.
    let init_circ = wire(
        &[Primitive::Split, delay, Primitive::Split, delay],
        &[
            (SignalSource::BoundaryIn(1), n_in(0)),
            (n_out(0, 0), n_in(1)),
            (n_out(1, 0), n_in(2)),
            (n_out(2, 0), SignalSink::BoundaryOut(1)),
            (n_out(2, 1), n_in(3)),
        ],
    );
    let mut learner =
        ArkheLearner::from_editable(EditableCircuit::new(init_circ, econ).unwrap(), growth, SeedBank::new(0))
            .unwrap();
    learner.tick = 10;
    learner.ledger.node_debts = vec![12.0, 0.0, 12.0, 0.0];
    learner.ledger.debt_paid = vec![false, true, false, true];
    for (idx, juv, energy, debt, paid) in [
        (0usize, 80u32, econ.initial_energy + 5.0, 12.0, false),
        (1, 0, econ.initial_energy, 0.0, true),
        (2, 80, econ.initial_energy, 12.0, false),
    ] {
        let n = learner.editable.economy_mut().node_mut(idx).unwrap();
        n.juvenile_ticks = juv;
        n.energy = energy;
        n.description_debt = debt;
        n.debt_paid = paid;
    }
    learner.port_states[1].stage2_mature_at_tick = 90;

    // Port 0 sprout splices `split_new(4)` onto `BoundaryIn(1)` upstream of `split_p1(0)`.
    let cand = wire(
        &[
            Primitive::Split,
            delay,
            Primitive::Split,
            delay,
            Primitive::Split,
            delay,
        ],
        &[
            (SignalSource::BoundaryIn(1), n_in(4)),
            (n_out(4, 0), n_in(0)),
            (n_out(4, 1), n_in(5)),
            (n_out(0, 0), n_in(1)),
            (n_out(1, 0), n_in(2)),
            (n_out(2, 0), SignalSink::BoundaryOut(1)),
            (n_out(2, 1), n_in(3)),
            (n_out(5, 0), SignalSink::BoundaryOut(0)),
        ],
    );
    assert!(learner.commit_sprout(0, proposal(cand)));

    // Port 1 cone grew 3 -> 4 nodes: positive-credit node 0 scales `ceil(80 * 4 / 3) = 107`,
    // zero-credit node 2 stays 80, mature node 1 stays 0, and new nodes 4..5 keep 64.
    let nodes = learner.editable().economy().nodes();
    assert_eq!(nodes[0].juvenile_ticks, 107);
    assert_eq!(nodes[2].juvenile_ticks, 80);
    assert_eq!(nodes[1].juvenile_ticks, 0);
    assert_eq!(nodes[4].juvenile_ticks, 64);
    assert_eq!(nodes[5].juvenile_ticks, 64);
    assert_eq!(learner.port_states[1].stage2_mature_at_tick, 10 + 107);
    assert_eq!(learner.port_states[0].stage2_mature_at_tick, 10 + 64);

    // 1-node cone (`pre_cone.len() == 1`) must NOT rescale even with `energy > initial_energy`.
    let one_node = wire(
        &[delay],
        &[
            (SignalSource::BoundaryIn(1), n_in(0)),
            (n_out(0, 0), SignalSink::BoundaryOut(1)),
        ],
    );
    let mut learner1 =
        ArkheLearner::from_editable(EditableCircuit::new(one_node, econ).unwrap(), growth, SeedBank::new(0))
            .unwrap();
    learner1.tick = 10;
    learner1.ledger.node_debts = vec![12.0];
    learner1.ledger.debt_paid = vec![false];
    let n = learner1.editable.economy_mut().node_mut(0).unwrap();
    n.juvenile_ticks = 80;
    n.energy = econ.initial_energy + 1.0;
    n.description_debt = 12.0;
    n.debt_paid = false;
    let cand1 = wire(
        &[delay, Primitive::Split, delay],
        &[
            (SignalSource::BoundaryIn(1), n_in(1)),
            (n_out(1, 0), n_in(0)),
            (n_out(1, 1), n_in(2)),
            (n_out(0, 0), SignalSink::BoundaryOut(1)),
            (n_out(2, 0), SignalSink::BoundaryOut(0)),
        ],
    );
    assert!(learner1.commit_sprout(0, proposal(cand1)));
    assert_eq!(learner1.editable().economy().nodes()[0].juvenile_ticks, 80);
}
