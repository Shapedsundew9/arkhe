use super::*;
use crate::metrics::mdl::AxiomLibrary;
use crate::metrics::{MacroDef, MacroNode};
use crate::structural::proof_checker::verify_palette_circuit_disjoint_call_registers;
use crate::structural::sleep::verify_epistemic_mdl_conservation;

fn next_prng(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state >> 32
}

fn macro_three_tap_sum(width: Width) -> MacroDef {
    // y(t) = in(t) + in(t-1) + in(t-2) over BoundaryIn(0) (6 primitives)
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let s0 = body.add_node(Primitive::Split);
    let d1 = body.add_node(Primitive::Delay { init: 0 });
    let s1 = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::Delay { init: 0 });
    let add1 = body.add_node(Primitive::Add);
    let add2 = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s0, port: 1 },
        SignalSink::NodeIn {
            node: add1,
            port: 0,
        },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn {
            node: add1,
            port: 1,
        },
    );
    body.connect(
        SignalSource::NodeOut {
            node: add1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add2,
            port: 0,
        },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn {
            node: add2,
            port: 1,
        },
    );
    body.connect(
        SignalSource::NodeOut {
            node: add2,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "three_tap_sum".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn macro_two_tap_delay_sum(width: Width) -> MacroDef {
    // y(t) = in(t-1) + in(t-2) (4 primitives)
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::Delay { init: 0 });
    let s = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::Delay { init: 0 });
    let add = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "two_tap_delay_sum".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn macro_two_tap_eqz_delay_sum(width: Width) -> MacroDef {
    // y(t) = in(t-1) + eqz(in(t-2)) (5 primitives)
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::Delay { init: 0 });
    let s = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::Delay { init: 0 });
    let eqz = body.add_node(Primitive::Eqz);
    let add = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "two_tap_eqz_delay_sum".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

#[test]
fn phase2b_direct_atomic_macro_sprout_and_conservation() {
    let width = Width::new(4).unwrap();
    let m1 = macro_three_tap_sum(width);
    let expanded_node_count = m1.body.node_count() as u64;
    let mut target = wp1_accepted_macro_fixture();
    let ticks = 160u64;
    let audit = target.take_epistemic_audit().unwrap();
    let report = verify_epistemic_mdl_conservation(&audit, &target, ticks);
    let tel = target.m4c_telemetry();
    assert!(tel.macro_sprout_attempts >= 1);
    assert!(tel.macro_sprout_accepted >= 1);
    assert!(tel.target_wake_macro_calls >= 1);
    assert!(tel.macro_candidate_evals >= expanded_node_count);
    assert!(
        target
            .editable()
            .active_palette()
            .is_some_and(|pc| pc.nodes.iter().any(|n| matches!(n, MacroNode::Call { .. })))
    );
    assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
    assert!(report.flux_mdl_err_bits_per_symbol <= 1e-11);
    assert!(report.energy_flux_err_bits_per_symbol <= 1e-11);
}

#[test]
fn phase2b_parity_barrier_collapse_macro_plus_feature() {
    let width = Width::BITS_1;
    let econ = EconomyConfig {
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 32,
        sprout_interval: 8,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let m1 = macro_two_tap_delay_sum(width);
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(m1, Some("source_lfsr".to_owned()), 0)
        .unwrap();

    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        3,
        WireDelayMode::Combinational,
        econ,
        growth,
        SeedBank::new(77),
        lib,
    )
    .unwrap();

    let mut budget = TickBudget::new(u64::MAX);
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    let mut d0_m1 = 0u64;
    let mut d0_m2 = 0u64;
    let mut d0_m3 = 0u64;
    let mut d1_m1 = 0u64;
    let mut d1_m2 = 0u64;
    let mut tail_errors = 0usize;
    for t in 0..160u64 {
        let pred = target.predict(&mut budget);
        let ch2 = width.normalize(d0_m2 ^ d0_m3 ^ d1_m2);
        if t >= 128 && pred[2] != ch2 {
            tail_errors += 1;
        }
        let d0 = width.normalize(next_prng(&mut rng));
        let d1 = width.normalize(next_prng(&mut rng));
        let _ = target.observe(&[d0, d1, ch2], &mut budget);
        d0_m3 = d0_m2;
        d0_m2 = d0_m1;
        d0_m1 = d0;
        d1_m2 = d1_m1;
        d1_m1 = d1;
    }

    let tel = target.m4c_telemetry();
    assert!(tel.macro_sprout_accepted >= 1);
    assert!(tel.target_wake_macro_calls >= 1);
    assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
    assert_eq!(tail_errors, 0);
}

#[test]
fn phase2b_two_macro_wake_composition_and_disjoint_registers() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig {
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 32,
        sprout_interval: 8,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let m1 = macro_two_tap_delay_sum(width);
    let m2 = macro_two_tap_eqz_delay_sum(width);
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(m1, Some("source_a".to_owned()), 0)
        .unwrap();
    lib.push_verified_level1(m2, Some("source_b".to_owned()), 0)
        .unwrap();

    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        3,
        WireDelayMode::Combinational,
        econ,
        growth,
        SeedBank::new(91),
        lib,
    )
    .unwrap();

    let mut budget = TickBudget::new(u64::MAX);
    let mut rng = 0xCAFE_BABE_DEAD_BEEFu64;
    let mut d0_m1 = 0u64;
    let mut d0_m2 = 0u64;
    let mut d0_m3 = 0u64;
    let mut d1_m1 = 0u64;
    let mut d1_m2 = 0u64;
    let mut d1_m3 = 0u64;
    let mut tail_errors = 0usize;
    for t in 0..160u64 {
        let pred = target.predict(&mut budget);
        let m1_val = width.add(d0_m2, d0_m3);
        let m2_val = width.add(d1_m2, width.eqz(d1_m3));
        let ch2 = width.add(m1_val, m2_val);
        if t >= 128 && pred[2] != ch2 {
            tail_errors += 1;
        }
        let d0 = width.normalize(next_prng(&mut rng));
        let d1 = width.normalize(next_prng(&mut rng));
        let _ = target.observe(&[d0, d1, ch2], &mut budget);
        d0_m3 = d0_m2;
        d0_m2 = d0_m1;
        d0_m1 = d0;
        d1_m3 = d1_m2;
        d1_m2 = d1_m1;
        d1_m1 = d1;
    }

    let tel = target.m4c_telemetry();
    assert!(tel.macro_sprout_accepted >= 1);
    assert!(tel.target_wake_macro_calls >= 2);
    assert!(
        target
            .editable()
            .axiom_library()
            .active_distinct_source_families()
            >= 2
    );
    let active_pc = target.editable().active_palette().unwrap();
    assert!(verify_palette_circuit_disjoint_call_registers(active_pc).is_ok());
    assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
    assert_eq!(tail_errors, 0);
}

#[test]
fn phase2b_disabled_palette_transfer_never_attempts_macro_sprouts() {
    let learner = wp1_no_macro_attempt_fixture();

    let tel = learner.m4c_telemetry();
    assert_eq!(tel.macro_sprout_attempts, 0);
    assert_eq!(tel.macro_sprout_accepted, 0);
    assert_eq!(tel.target_wake_macro_calls, 0);
    assert_eq!(tel.macro_candidate_evals, 0);
    assert!(learner.editable().active_palette().is_none());
}
pub(crate) fn wp1_accepted_macro_fixture() -> ArkheLearner {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig {
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 32,
        sprout_interval: 8,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(
        macro_three_tap_sum(width),
        Some("source_direct".to_owned()),
        0,
    )
    .unwrap();
    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        2,
        WireDelayMode::Combinational,
        econ,
        growth,
        SeedBank::new(42),
        lib,
    )
    .unwrap();
    target.enable_epistemic_audit();

    let mut budget = TickBudget::new(u64::MAX);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut d0_m1 = 0u64;
    let mut d0_m2 = 0u64;
    let mut d0_m3 = 0u64;
    for _ in 0..160u64 {
        let _ = target.predict(&mut budget);
        let y = width.normalize(d0_m1 + d0_m2 + d0_m3);
        let d0 = width.normalize(next_prng(&mut rng));
        let _ = target.observe(&[d0, y], &mut budget);
        d0_m3 = d0_m2;
        d0_m2 = d0_m1;
        d0_m1 = d0;
    }
    target
}

pub(crate) fn wp1_no_macro_attempt_fixture() -> ArkheLearner {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let growth_disabled = GrowthConfig {
        diagnostic_window: 32,
        sprout_interval: 8,
        palette_transfer_enabled: false,
        ..GrowthConfig::default()
    };
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(
        macro_three_tap_sum(width),
        Some("source_disabled".to_owned()),
        0,
    )
    .unwrap();
    let mut editable = EditableCircuit::new(
        Circuit::new(width, 2, 2, WireDelayMode::Combinational),
        econ,
    )
    .unwrap();
    editable.install_validated_axiom_library(lib).unwrap();
    editable.set_palette_transfer_enabled(false);
    let mut learner =
        ArkheLearner::from_editable(editable, growth_disabled, SeedBank::new(5)).unwrap();

    let mut budget = TickBudget::new(u64::MAX);
    let mut rng = 0x5555_AAAA_3333_CCCCu64;
    let mut d0_m1 = 0u64;
    let mut d0_m2 = 0u64;
    let mut d0_m3 = 0u64;
    for _ in 0..80u64 {
        let _ = learner.predict(&mut budget);
        let y = width.normalize(d0_m1 + d0_m2 + d0_m3);
        let d0 = width.normalize(next_prng(&mut rng));
        let _ = learner.observe(&[d0, y], &mut budget);
        d0_m3 = d0_m2;
        d0_m2 = d0_m1;
        d0_m1 = d0;
    }
    learner
}

#[test]
fn joint_mdl_selects_lower_mdl_autonomous_ring_and_preserves_lower_mdl_reactive_primary() {
    use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};
    use crate::structural::growth::ring_beats_reactive_mdl;

    assert!(ring_beats_reactive_mdl(0, 20.0, 0, 20.0));
    assert!(ring_beats_reactive_mdl(0, 18.0, 0, 25.0));
    assert!(!ring_beats_reactive_mdl(0, 22.0, 0, 10.0));
    assert!(ring_beats_reactive_mdl(3, 30.0, 4, 35.0));
    assert!(!ring_beats_reactive_mdl(3, 30.0, 3, 30.0));

    let run_clean_t1 = |width: Width, gen_cfg: GeneratorConfig, ticks: u64, seed: u64| {
        let sb = SeedBank::new(seed);
        let generator = gen_cfg.build(width).unwrap();
        let mut env = NoisyEnvironment::new(generator, NoiseModel::None, sb).unwrap();
        let mut learner = ArkheLearner::new_with_config(
            width,
            1,
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig::default(),
            sb,
        )
        .unwrap();
        let mut budget = TickBudget::new(u64::MAX);
        let mut clean = [0u64; 1];
        let mut obs = [0u64; 1];
        let mut tail_err = 0usize;
        for t in 0..ticks {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            if t + 64 >= ticks && pred[0] != clean[0] {
                tail_err += 1;
            }
            learner.observe(&obs, &mut budget);
        }
        assert_eq!(tail_err, 0);
        learner
    };

    // Period-6 k=2 ([0, 1, 3, 0, 1, 2]): 7-node 6-ring beats 11-node reactive via Joint MDL.
    let period6 = run_clean_t1(
        Width::BITS_2,
        GeneratorConfig::T1_PeriodicMotif {
            motif: vec![0, 1, 3, 0, 1, 2],
        },
        400,
        0,
    );
    assert!(period6.ring_closure_events() >= 1);
    assert_eq!(period6.editable().economy().comparators().len(), 0);
    assert_eq!(period6.editable().circuit().node_count(), 7);
    assert_eq!(
        crate::structural::graph_edit::cone_channel_mask(
            period6.editable().circuit(),
            SignalSource::NodeOut {
                node: NodeId(0),
                port: 0
            },
        ),
        0
    );

    // Alt_k1 ([0, 1]): 1-node Eqz(in0) beats 3-node 2-ring on clean-window MDL
    // (Stage 3 later adds the 2-ring as a backup comparator, keeping primary cone == 1 node).
    let alt = run_clean_t1(
        Width::BITS_1,
        GeneratorConfig::T1_Alternating { a: 0, b: 1 },
        400,
        20,
    );
    assert_eq!(alt.ring_closure_events(), 0);
    assert_eq!(
        crate::structural::surgery::primary_cone_nodes_without_comparator_taps(
            alt.editable().circuit(),
            alt.editable().economy(),
            0,
        )
        .len(),
        1
    );
    assert!(crate::structural::surgery::port_uses_boundary_in(
        alt.editable().circuit(),
        0
    ));
}

/// Two ports, each copying the other channel through a delay, with a comparator on port 1
/// (as in `tests/m6_substrate_conservation.rs`, which cannot read the audit events), except that
/// the alternative is `in1`, not a constant 0: a constant forecast is never paid.
fn comparator_learner() -> ArkheLearner {
    let input = SignalSource::BoundaryIn;
    let output = |node| SignalSource::NodeOut { node, port: 0 };
    let width = Width::new(2).unwrap();
    let mut c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let d0 = c.add_node(Primitive::delay_zero());
    let d1 = c.add_node(Primitive::delay_zero());
    c.connect(input(1), SignalSink::NodeIn { node: d0, port: 0 });
    c.connect(output(d0), SignalSink::BoundaryOut(0));
    c.connect(input(0), SignalSink::NodeIn { node: d1, port: 0 });
    c.connect(output(d1), SignalSink::BoundaryOut(1));
    let spliced = crate::structural::splice_comparator_onto_port(&mut c, 1, input(1)).unwrap();
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(c, econ).unwrap();
    editable
        .register_comparator(spliced.sub_node, spliced.eqz_node, 1, 1, 0)
        .unwrap();
    ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0)).unwrap()
}

/// One wake tick with `masked` ports declared overridden; returns the prediction and the fact.
fn tick(learner: &mut ArkheLearner, t: u64, masked: u64) -> (Vec<u64>, [u64; 2]) {
    let mut budget = TickBudget::new(u64::MAX);
    let prediction = learner.predict(&mut budget);
    learner.mask_intervened_ports(masked);
    let frame = [t % 3, (t / 2) % 4];
    let _ = learner.observe(&frame, &mut budget);
    (prediction, frame)
}

#[test]
fn the_wake_audit_holds_the_rewards_and_mask_the_economy_used() {
    const TICKS: u64 = 40;
    let mut learner = comparator_learner();
    learner.enable_epistemic_audit();
    let mode = learner.economy_config.reward_mode;
    let mut port_paid = [false; 2];
    let mut port_masked = [false; 2];
    let mut comp_paid = false;
    let mut comp_masked = false;

    for t in 0..TICKS {
        let mask = [0u64, 0b10, 0, 0b01, 0b11][(t % 5) as usize];
        let economy = learner.editable().economy();
        let mut port_scorers = economy.scorers().to_vec();
        let mut comp_scorers: Vec<PointForecastScorer> = economy
            .comparators()
            .iter()
            .map(|c| c.scorer.clone())
            .collect();
        let flux = learner.cumulative_net_flux();
        let seen = learner.epistemic_audit.as_ref().unwrap().events.len();

        let (prediction, frame) = tick(&mut learner, t, mask);
        let events = &learner.epistemic_audit.as_ref().unwrap().events[seen..];

        // 1. Mask.
        let wake: Vec<usize> = (0..events.len())
            .filter(|&i| matches!(events[i], EpistemicAuditEvent::WakeTick { .. }))
            .collect();
        assert_eq!(wake.len(), 1, "tick {t}: one WakeTick");
        let interventions: Vec<(usize, u64)> = events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| match event {
                EpistemicAuditEvent::InterventionalTick { masked_ports } => {
                    Some((i, *masked_ports))
                }
                _ => None,
            })
            .collect();
        if mask == 0 {
            assert!(interventions.is_empty(), "tick {t}: no mask");
        } else {
            assert_eq!(
                interventions,
                [(wake[0].wrapping_sub(1), mask)],
                "tick {t}: mask"
            );
        }
        let EpistemicAuditEvent::WakeTick {
            preds,
            facts,
            port_scored,
            comp_evals,
            rewards: (port_rewards, comp_rewards),
        } = &events[wake[0]]
        else {
            unreachable!()
        };
        assert_eq!(preds, &prediction, "tick {t}: predictions");
        assert_eq!(facts.as_slice(), &frame[..], "tick {t}: facts");

        // 2. Port rewards.
        assert_eq!(port_rewards.len(), port_scorers.len(), "tick {t}");
        for (p, (scorer, reward)) in port_scorers.iter_mut().zip(port_rewards).enumerate() {
            let masked = mask >> p & 1 == 1;
            let expected = if masked || !port_scored[p] {
                0.0
            } else {
                let width = scorer.width();
                score_with_reward_mode(scorer, mode, width, prediction[p], frame[p])
            };
            assert_eq!(
                reward.to_bits(),
                expected.to_bits(),
                "tick {t}: port {p} reward"
            );
            port_masked[p] |= masked;
            port_paid[p] |= !masked && *reward != 0.0;
        }

        // 3. Comparator rewards.
        assert_eq!(comp_evals.len(), comp_scorers.len(), "tick {t}");
        assert_eq!(
            comp_rewards.len(),
            comp_evals.len(),
            "tick {t}: one reward per comparator"
        );
        for ((eval, scorer), reward) in comp_evals.iter().zip(&mut comp_scorers).zip(comp_rewards) {
            let target = usize::from(eval.target_port);
            let masked = mask >> target & 1 == 1;
            let expected = if masked {
                0.0
            } else {
                let width = scorer.width();
                score_with_reward_mode(scorer, mode, width, eval.alt_val, frame[target])
            };
            assert_eq!(
                reward.to_bits(),
                expected.to_bits(),
                "tick {t}: comparator reward"
            );
            comp_masked |= masked;
            comp_paid |= !masked && *reward != 0.0;
        }

        // 4. Flux.
        let audited: f64 = port_rewards.iter().chain(comp_rewards).sum();
        let change = learner.cumulative_net_flux() - flux;
        assert!(
            (audited - change).abs() <= 1e-11,
            "tick {t}: audited {audited} != flux change {change}"
        );
    }

    assert_eq!(port_paid, [true; 2], "each port was paid");
    assert_eq!(port_masked, [true; 2], "each port was masked");
    assert!(comp_paid && comp_masked, "comparator paid and masked");
    assert_eq!(learner.editable().economy().comparators().len(), 1);
    let audit = learner.take_epistemic_audit().unwrap();
    let report = verify_epistemic_mdl_conservation(&audit, &learner, TICKS);
    assert_eq!(report.masked_reward_abs_max, 0.0);
}
