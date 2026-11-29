use super::*;
use crate::substrate::{ScalarState, SignalSink, WireDelayMode};

#[test]
fn whole_node_counterfactual_rejects_reconvergent_cancellation() {
    let mut circuit = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let branch = circuit.add_node(Primitive::Split);
    let add = circuit.add_node(Primitive::Add);
    let sub = circuit.add_node(Primitive::Sub);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: branch,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: branch,
            port: 0,
        },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: branch,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    state.step(&compiled, &[2, 1], &mut [0]).unwrap();
    let sensitivity =
        counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(7), 0, 8).unwrap();
    assert_eq!(sensitivity.output_by_node[branch.index()][0], 0.0);
    assert_eq!(sensitivity.output_by_node[add.index()][0], 1.0);
}

#[test]
fn modular_identity_gates_remove_passive_inputs() {
    assert_eq!(
        ring_identity_input_weights(Primitive::Add, &[3, 0], &[1.0, 0.0], Width::BITS_2),
        vec![1.0, 0.0]
    );
    assert_eq!(
        ring_identity_input_weights(Primitive::Sub, &[1, 0], &[1.0, 0.0], Width::BITS_2),
        vec![1.0, 0.0]
    );
    assert_eq!(
        ring_identity_input_weights(Primitive::Add, &[0, 0], &[0.0, 1.0], Width::BITS_2),
        vec![0.0, 1.0]
    );
}

#[test]
fn ring_identity_gates_preserve_credit_for_active_zero_inputs() {
    assert_eq!(
        ring_identity_input_weights(Primitive::Add, &[3, 0], &[1.0, 1.0], Width::BITS_2),
        vec![0.5, 0.5]
    );
    assert_eq!(
        ring_identity_input_weights(Primitive::Add, &[0, 3], &[1.0, 1.0], Width::BITS_2),
        vec![0.5, 0.5]
    );
    assert_eq!(
        ring_identity_input_weights(Primitive::Sub, &[1, 0], &[1.0, 1.0], Width::BITS_2),
        vec![0.5, 0.5]
    );
    assert_eq!(
        ring_identity_input_weights(Primitive::Sub, &[0, 0], &[1.0, 1.0], Width::BITS_2),
        vec![0.5, 0.5]
    );
    // Partially inactive zero input preserves recency weighting.
    let weighted =
        ring_identity_input_weights(Primitive::Add, &[3, 0], &[1.0, 0.25], Width::BITS_2);
    assert!((weighted[0] - 0.8).abs() < 1e-12);
    assert!((weighted[1] - 0.2).abs() < 1e-12);
}

#[test]
fn multiplication_weights_equal_exact_local_perturbation_counts() {
    let weights = ring_identity_input_weights(Primitive::Mul, &[2, 1], &[1.0, 1.0], Width::BITS_2);
    assert!((weights[0] - 0.6).abs() < 1e-12);
    assert!((weights[1] - 0.4).abs() < 1e-12);
}

#[test]
fn discounted_register_ancestry_preserves_credit_through_delay_chains() {
    let mut circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let delays: Vec<NodeId> = (0..5)
        .map(|_| circuit.add_node(Primitive::delay_zero()))
        .collect();
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: delays[0],
            port: 0,
        },
    );
    for pair in delays.windows(2) {
        circuit.connect(
            SignalSource::NodeOut {
                node: pair[0],
                port: 0,
            },
            SignalSink::NodeIn {
                node: pair[1],
                port: 0,
            },
        );
    }
    circuit.connect(
        SignalSource::NodeOut {
            node: delays[4],
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut eligibility = vec![vec![0.0; delays.len()]; compiled.total_registers()];
    let active = vec![NodeActivity::default(); delays.len()];
    let mut output_shares = Vec::new();
    for _ in 0..8 {
        state.step(&compiled, &[1], &mut [0]).unwrap();
        let sensitivity =
            counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(1), 0, 8)
                .unwrap();
        let ancestry = assemble_causal_ancestry(
            &circuit,
            &compiled,
            &state,
            &sensitivity,
            &active,
            &eligibility,
            0.9,
        )
        .unwrap();
        eligibility = ancestry.next_register_eligibility;
        output_shares = ancestry.port_shares[0].clone();
    }
    let total: f64 = output_shares.iter().sum();
    let expected = [0.9f64.powi(4), 0.9f64.powi(3), 0.9f64.powi(2), 0.9, 1.0];
    let normalizer: f64 = expected.iter().sum();
    for (share, expected) in output_shares.iter().zip(expected) {
        assert!((share / total - expected / normalizer).abs() < 1e-12);
    }
}

#[test]
fn mul_zero_detour_receives_no_additive_credit() {
    let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    // ConstLoop(1) for b: db -> sb -> (db, mul.in0)
    let db = circuit.add_node(Primitive::Delay { init: 1 });
    let sb = circuit.add_node(Primitive::Split);
    // ConstLoop(0) for z: dz -> sz -> (dz, mul.in1)
    let dz = circuit.add_node(Primitive::Delay { init: 0 });
    let sz = circuit.add_node(Primitive::Split);
    let mul = circuit.add_node(Primitive::Mul);
    let add = circuit.add_node(Primitive::Add);

    // Wire b loop
    circuit.connect(
        SignalSource::NodeOut { node: db, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: sb, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sb, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: db, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sb, port: 1 },
        crate::substrate::SignalSink::NodeIn { node: mul, port: 0 },
    );

    // Wire z loop
    circuit.connect(
        SignalSource::NodeOut { node: dz, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: sz, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sz, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: dz, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sz, port: 1 },
        crate::substrate::SignalSink::NodeIn { node: mul, port: 1 },
    );

    // Wire add and output
    circuit.connect(
        SignalSource::BoundaryIn(0),
        crate::substrate::SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        crate::substrate::SignalSink::BoundaryOut(0),
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut outputs = [0u64];
    state.step(&compiled, &[0], &mut outputs).unwrap();

    let sensitivity =
        counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(1), 0, 8).unwrap();
    let activity = vec![
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        },
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        },
        NodeActivity {
            nonzero_weight: 0.0,
            non_one_weight: 1.0,
        },
        NodeActivity {
            nonzero_weight: 0.0,
            non_one_weight: 1.0,
        },
        NodeActivity {
            nonzero_weight: 0.0,
            non_one_weight: 1.0,
        },
        NodeActivity {
            nonzero_weight: 0.0,
            non_one_weight: 0.0,
        },
    ];
    let eligibility = vec![vec![0.0; circuit.node_count()]; compiled.total_registers()];
    let ancestry = assemble_causal_ancestry(
        &circuit,
        &compiled,
        &state,
        &sensitivity,
        &activity,
        &eligibility,
        0.9,
    )
    .unwrap();

    assert_eq!(ancestry.port_shares[0][mul.index()], 0.0);
    assert_eq!(ancestry.port_shares[0][dz.index()], 0.0);
    assert_eq!(ancestry.port_shares[0][sz.index()], 0.0);
}

#[test]
fn nonzero_constant_keeps_credit() {
    let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d = circuit.add_node(Primitive::Delay { init: 1 });
    let s = circuit.add_node(Primitive::Split);
    let add = circuit.add_node(Primitive::Add);

    circuit.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: s, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        crate::substrate::SignalSink::NodeIn { node: d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        crate::substrate::SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(0),
        crate::substrate::SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        crate::substrate::SignalSink::BoundaryOut(0),
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut outputs = [0u64];
    state.step(&compiled, &[0], &mut outputs).unwrap();

    let sensitivity =
        counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(1), 0, 8).unwrap();
    let activity = vec![
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        },
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        },
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        },
    ];
    let eligibility = vec![vec![0.0; circuit.node_count()]; compiled.total_registers()];
    let ancestry = assemble_causal_ancestry(
        &circuit,
        &compiled,
        &state,
        &sensitivity,
        &activity,
        &eligibility,
        0.9,
    )
    .unwrap();

    assert!(ancestry.port_shares[0][d.index()] > 0.0);
    assert!(ancestry.port_shares[0][s.index()] > 0.0);
}

#[test]
fn recurrent_loop_ancestry_entries_are_clamped_at_most_one() {
    let mut circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let d = circuit.add_node(Primitive::Delay { init: 1 });
    let s = circuit.add_node(Primitive::Split);
    let add = circuit.add_node(Primitive::Add);
    circuit.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::NodeIn { node: s, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::NodeIn { node: d, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut eligibility = vec![vec![0.0; circuit.node_count()]; compiled.total_registers()];
    let activity = vec![
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 0.0,
        };
        circuit.node_count()
    ];
    let mut outputs = [0u64];

    for t in 0..100 {
        let input = t % 2;
        state.step(&compiled, &[input], &mut outputs).unwrap();
        let sensitivity =
            counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(1), t, 8)
                .unwrap();
        let ancestry = assemble_causal_ancestry(
            &circuit,
            &compiled,
            &state,
            &sensitivity,
            &activity,
            &eligibility,
            0.9,
        )
        .unwrap();

        for &share in &ancestry.port_shares[0] {
            assert!(
                share <= 1.0 + 1e-12,
                "tick {t}: port share {share} exceeded 1.0"
            );
        }
        for trace in &ancestry.next_register_eligibility {
            for &val in trace {
                assert!(
                    val <= 1.0 + 1e-12,
                    "tick {t}: register eligibility {val} exceeded 1.0"
                );
            }
        }
        eligibility = ancestry.next_register_eligibility;
    }
}

#[test]
fn comparator_wake_isolation_and_sleep_symmetry() {
    use crate::substrate::{SignalSink, WireDelayMode};

    // Circuit: primary Delay(p_d), alt Delay(a_d), sub = SUB(p_d, a_d), eqz = EQZ(sub)
    let mut circuit = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let p_d = circuit.add_node(Primitive::Delay { init: 0 });
    let a_d = circuit.add_node(Primitive::Delay { init: 0 });
    let split_p = circuit.add_node(Primitive::Split);
    let sub = circuit.add_node(Primitive::Sub);
    let eqz = circuit.add_node(Primitive::Eqz);

    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: p_d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: p_d, port: 0 },
        SignalSink::NodeIn {
            node: split_p,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: a_d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: a_d, port: 0 },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut outputs = [0u64];
    state.step(&compiled, &[1, 1], &mut outputs).unwrap();

    let target = ComparatorTarget {
        sub_node: sub,
        eqz_node: eqz,
    };
    let legacy =
        counterfactual_sensitivity(&circuit, &compiled, &state, SeedBank::new(3), 0, 8).unwrap();
    let snap = counterfactual_sensitivity_with_comparators(
        &circuit,
        &compiled,
        &state,
        SeedBank::new(3),
        0,
        8,
        &[target],
    )
    .unwrap();
    assert_eq!(snap.base, legacy);

    // Both Delay nodes and sub/eqz change eqz_node when perturbed on k=1.
    assert!((snap.comparator_eqz_by_node[p_d.index()][0] - 1.0).abs() < 1e-12);
    assert!((snap.comparator_eqz_by_node[a_d.index()][0] - 1.0).abs() < 1e-12);
    assert!((snap.comparator_eqz_by_node[sub.index()][0] - 1.0).abs() < 1e-12);
    assert!((snap.comparator_eqz_by_node[eqz.index()][0] - 1.0).abs() < 1e-12);
    // Boundary output sensitivity ignores alt/sub/eqz.
    assert_eq!(snap.base.output_by_node[a_d.index()][0], 0.0);
    assert_eq!(snap.base.output_by_node[sub.index()][0], 0.0);
    assert_eq!(snap.base.output_by_node[eqz.index()][0], 0.0);

    let eligibility = vec![vec![0.0; circuit.node_count()]; compiled.total_registers()];
    let activity = vec![
        NodeActivity {
            nonzero_weight: 0.0,
            non_one_weight: 0.0,
        };
        circuit.node_count()
    ];

    // Wake: primary cone receives 0.0 from comparator even though p_d == 0 and a_d == 0.
    let wake_ancestry = assemble_causal_ancestry_with_comparators(
        &circuit,
        &compiled,
        &state,
        &snap,
        &activity,
        &eligibility,
        0.9,
        &[target],
        false,
    )
    .unwrap();
    let wake_shares = &wake_ancestry.comparator_shares[0];
    assert_eq!(wake_shares[p_d.index()], 0.0);
    assert_eq!(wake_shares[split_p.index()], 0.0);
    assert!((wake_shares[a_d.index()] - 1.0).abs() < 1e-12);
    assert!((wake_shares[sub.index()] - 1.0).abs() < 1e-12);
    assert!((wake_shares[eqz.index()] - 1.0).abs() < 1e-12);

    // Sleep: symmetric 0.5 weights at sub_node share credit across primary and alt equally.
    let sleep_ancestry = assemble_causal_ancestry_with_comparators(
        &circuit,
        &compiled,
        &state,
        &snap,
        &activity,
        &eligibility,
        0.9,
        &[target],
        true,
    )
    .unwrap();
    let sleep_shares = &sleep_ancestry.comparator_shares[0];
    assert!((sleep_shares[p_d.index()] - 0.5).abs() < 1e-12);
    assert!((sleep_shares[split_p.index()] - 0.5).abs() < 1e-12);
    assert!((sleep_shares[a_d.index()] - 0.5).abs() < 1e-12);
    assert!((sleep_shares[sub.index()] - 1.0).abs() < 1e-12);
    assert!((sleep_shares[eqz.index()] - 1.0).abs() < 1e-12);
}
