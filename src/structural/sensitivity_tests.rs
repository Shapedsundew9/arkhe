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

fn bruteforce_k8_sensitivity(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    comparators: &[ComparatorTarget],
) -> ComparatorSensitivitySnapshot {
    use crate::substrate::eval::CombOp;

    let nodes = circuit.nodes();
    let base_wires = state.wire_values();
    let ops = compiled.comb_ops();
    let out_drivers = compiled.output_drivers();
    let mut latch_sources = vec![None; compiled.total_registers()];
    for &(reg, src) in compiled.delay_latches() {
        latch_sources[reg] = Some(src);
    }
    for chain in compiled.shift_chains() {
        latch_sources[chain.base_reg] = Some(chain.src_wire);
    }

    let mut node_out_base = Vec::with_capacity(nodes.len());
    let mut next_wire = usize::from(compiled.num_inputs());
    for prim in nodes {
        node_out_base.push(next_wire);
        next_wire += usize::from(prim.output_arity());
    }

    let width = compiled.width();
    assert_eq!(width, Width::new(8).unwrap());
    let mut out_counts = vec![vec![0usize; out_drivers.len()]; nodes.len()];
    let mut latch_counts = vec![vec![0usize; latch_sources.len()]; nodes.len()];
    let mut comp_sub_counts = vec![vec![0usize; comparators.len()]; nodes.len()];
    let mut comp_eqz_counts = vec![vec![0usize; comparators.len()]; nodes.len()];

    let mut work = Vec::with_capacity(base_wires.len());
    for (n_idx, prim) in nodes.iter().enumerate() {
        let base_w = node_out_base[n_idx];
        let arity = usize::from(prim.output_arity());
        let actual = width.normalize(base_wires[base_w]);
        for alt in 0u64..256u64 {
            if alt == actual {
                continue;
            }
            work.clear();
            work.extend_from_slice(base_wires);
            for slot in 0..arity {
                work[base_w + slot] = alt;
            }
            for &op in ops {
                let op_out = match op {
                    CombOp::Add { out, .. }
                    | CombOp::Sub { out, .. }
                    | CombOp::Mul { out, .. }
                    | CombOp::Eqz { out, .. }
                    | CombOp::Trunc { out, .. }
                    | CombOp::Ext { out, .. } => out,
                    CombOp::Split { out0, .. } => out0,
                };
                if op_out == base_w {
                    continue;
                }
                match op {
                    CombOp::Add {
                        lhs,
                        rhs,
                        out,
                        width,
                    } => work[out] = width.add(work[lhs], work[rhs]),
                    CombOp::Sub {
                        lhs,
                        rhs,
                        out,
                        width,
                    } => work[out] = width.sub(work[lhs], work[rhs]),
                    CombOp::Mul {
                        lhs,
                        rhs,
                        out,
                        width,
                    } => work[out] = width.mul(work[lhs], work[rhs]),
                    CombOp::Eqz { arg, out, width } => work[out] = width.eqz(work[arg]),
                    CombOp::Split {
                        arg,
                        out0,
                        out1,
                        width,
                    } => {
                        let v = width.normalize(work[arg]);
                        work[out0] = v;
                        work[out1] = v;
                    }
                    CombOp::Trunc {
                        arg,
                        out,
                        dst_width,
                    }
                    | CombOp::Ext {
                        arg,
                        out,
                        dst_width,
                    } => {
                        work[out] = dst_width.normalize(work[arg]);
                    }
                }
            }
            for (p, &drv_opt) in out_drivers.iter().enumerate() {
                if let Some(drv) = drv_opt
                    && work[drv] != base_wires[drv]
                {
                    out_counts[n_idx][p] += 1;
                }
            }
            for (r, &src_opt) in latch_sources.iter().enumerate() {
                if let Some(src) = src_opt
                    && work[src] != base_wires[src]
                {
                    latch_counts[n_idx][r] += 1;
                }
            }
            for (m, comp) in comparators.iter().enumerate() {
                let sw = node_out_base[comp.sub_node.index()];
                let ew = node_out_base[comp.eqz_node.index()];
                if work[sw] != base_wires[sw] {
                    comp_sub_counts[n_idx][m] += 1;
                }
                if work[ew] != base_wires[ew] {
                    comp_eqz_counts[n_idx][m] += 1;
                }
            }
        }
    }
    let to_frac = |rows: Vec<Vec<usize>>| -> Vec<Vec<f64>> {
        rows.into_iter()
            .map(|r| r.into_iter().map(|c| c as f64 / 255.0).collect())
            .collect()
    };

    ComparatorSensitivitySnapshot {
        base: SensitivitySnapshot {
            output_by_node: to_frac(out_counts),
            latch_by_node: to_frac(latch_counts),
        },
        comparator_sub_by_node: to_frac(comp_sub_counts),
        comparator_eqz_by_node: to_frac(comp_eqz_counts),
    }
}

fn assert_snap_close(
    got: &ComparatorSensitivitySnapshot,
    expected: &ComparatorSensitivitySnapshot,
    tol: f64,
    label: &str,
) {
    for (n, (g_row, e_row)) in got
        .base
        .output_by_node
        .iter()
        .zip(&expected.base.output_by_node)
        .enumerate()
    {
        for (p, (&g, &e)) in g_row.iter().zip(e_row).enumerate() {
            assert!(
                (g - e).abs() <= tol,
                "{label} output[{n}][{p}]: got {g}, exp {e}"
            );
        }
    }
    for (n, (g_row, e_row)) in got
        .base
        .latch_by_node
        .iter()
        .zip(&expected.base.latch_by_node)
        .enumerate()
    {
        for (r, (&g, &e)) in g_row.iter().zip(e_row).enumerate() {
            assert!(
                (g - e).abs() <= tol,
                "{label} latch[{n}][{r}]: got {g}, exp {e}"
            );
        }
    }
    for (n, (g_row, e_row)) in got
        .comparator_sub_by_node
        .iter()
        .zip(&expected.comparator_sub_by_node)
        .enumerate()
    {
        for (m, (&g, &e)) in g_row.iter().zip(e_row).enumerate() {
            assert!(
                (g - e).abs() <= tol,
                "{label} comp_sub[{n}][{m}]: got {g}, exp {e}"
            );
        }
    }
    for (n, (g_row, e_row)) in got
        .comparator_eqz_by_node
        .iter()
        .zip(&expected.comparator_eqz_by_node)
        .enumerate()
    {
        for (m, (&g, &e)) in g_row.iter().zip(e_row).enumerate() {
            assert!(
                (g - e).abs() <= tol,
                "{label} comp_eqz[{n}][{m}]: got {g}, exp {e}"
            );
        }
    }
}

#[test]
fn k8_algebraic_tree_fast_path_matches_bruteforce_across_ops() {
    // Tree circuit at k=8 covering Delay, Add, Sub, Mul (odd, even zero-divisor, 0), Eqz (0 and != 0),
    // Split (non-reconvergent), and a Comparator site SUB(primary, alt) -> EQZ.
    let mut circuit = Circuit::new(Width::new(8).unwrap(), 8, 3, WireDelayMode::Combinational);
    let d_x = circuit.add_node(Primitive::Delay { init: 5 });
    let d_odd = circuit.add_node(Primitive::Delay { init: 3 });
    let d_even = circuit.add_node(Primitive::Delay { init: 4 });
    let d_zero = circuit.add_node(Primitive::Delay { init: 0 });
    let d_pri = circuit.add_node(Primitive::Delay { init: 17 });
    let d_alt = circuit.add_node(Primitive::Delay { init: 9 });
    let sp_pri = circuit.add_node(Primitive::Split);
    let add_0 = circuit.add_node(Primitive::Add);
    let mul_odd = circuit.add_node(Primitive::Mul);
    let mul_even = circuit.add_node(Primitive::Mul);
    let sub_tree = circuit.add_node(Primitive::Sub);
    let eqz_zero = circuit.add_node(Primitive::Eqz);
    let sub_comp = circuit.add_node(Primitive::Sub);
    let eqz_comp = circuit.add_node(Primitive::Eqz);

    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d_x, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: d_odd,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn {
            node: d_even,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(3),
        SignalSink::NodeIn {
            node: d_zero,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(4),
        SignalSink::NodeIn {
            node: d_pri,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(5),
        SignalSink::NodeIn {
            node: d_alt,
            port: 0,
        },
    );

    // Port 0 pure tree: (((d_x + d_odd) - d_even) * BoundaryIn(6)) * BoundaryIn(7)
    circuit.connect(
        SignalSource::NodeOut { node: d_x, port: 0 },
        SignalSink::NodeIn {
            node: add_0,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: d_odd,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add_0,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: add_0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sub_tree,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: d_even,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sub_tree,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sub_tree,
            port: 0,
        },
        SignalSink::NodeIn {
            node: mul_odd,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(6),
        SignalSink::NodeIn {
            node: mul_odd,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: mul_odd,
            port: 0,
        },
        SignalSink::NodeIn {
            node: mul_even,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(7),
        SignalSink::NodeIn {
            node: mul_even,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: mul_even,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    // Port 1 pure tree: eqz_zero(d_zero)
    circuit.connect(
        SignalSource::NodeOut {
            node: d_zero,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_zero,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: eqz_zero,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    // Port 2 + Comparator: d_pri -> Split -> (BoundaryOut(2), sub_comp.0); d_alt -> sub_comp.1 -> eqz_comp
    circuit.connect(
        SignalSource::NodeOut {
            node: d_pri,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_pri,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sub_comp,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: d_alt,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sub_comp,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sub_comp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_comp,
            port: 0,
        },
    );

    let compiled = circuit.compile().unwrap();
    let target = ComparatorTarget {
        sub_node: sub_comp,
        eqz_node: eqz_comp,
    };

    for step_in in [
        [7u64, 5, 4, 0, 17, 9, 3, 4],
        [0, 3, 128, 0, 42, 42, 7, 0],
        [19, 1, 2, 19, 0, 1, 5, 8],
    ] {
        let mut state = ScalarState::new(&compiled);
        state.step(&compiled, &step_in, &mut [0, 0, 0]).unwrap();
        let expected = bruteforce_k8_sensitivity(&circuit, &compiled, &state, &[target]);
        let mut evals = 0u64;
        let got = counterfactual_sensitivity_with_mode_audited(
            &circuit,
            &compiled,
            &state,
            SeedBank::new(17),
            0,
            8,
            &[target],
            SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
            &mut evals,
        )
        .unwrap();
        assert_snap_close(&got, &expected, 1e-15, "k8_tree");
        let est = exact_wake_sensitivity_node_evals_with_mode(
            &circuit,
            &compiled,
            8,
            &[target],
            SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        );
        assert_eq!(
            evals, est,
            "k8 exact eval count must match wake reservation"
        );
    }
}

#[test]
fn k8_reconvergent_diamond_and_chained_eqz_match_bruteforce_and_conserve_mdl() {
    // 1. Reconvergent Split diamond: y = (x * x) + x in Z_256
    let mut diamond = Circuit::new(Width::new(8).unwrap(), 1, 1, WireDelayMode::Combinational);
    let d = diamond.add_node(Primitive::Delay { init: 7 });
    let sp1 = diamond.add_node(Primitive::Split);
    let sp2 = diamond.add_node(Primitive::Split);
    let mul = diamond.add_node(Primitive::Mul);
    let add = diamond.add_node(Primitive::Add);
    diamond.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::NodeIn { node: sp1, port: 0 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: sp1, port: 0 },
        SignalSink::NodeIn { node: sp2, port: 0 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: sp2, port: 0 },
        SignalSink::NodeIn { node: mul, port: 0 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: sp2, port: 1 },
        SignalSink::NodeIn { node: mul, port: 1 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: sp1, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    diamond.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let d_compiled = diamond.compile().unwrap();
    let mut d_state = ScalarState::new(&d_compiled);
    d_state.step(&d_compiled, &[11], &mut [0]).unwrap();
    let d_expected = bruteforce_k8_sensitivity(&diamond, &d_compiled, &d_state, &[]);
    let d_got = counterfactual_sensitivity_with_comparators(
        &diamond,
        &d_compiled,
        &d_state,
        SeedBank::new(5),
        0,
        8,
        &[],
    )
    .unwrap();
    assert_snap_close(&d_got, &d_expected, 1e-15, "k8_diamond");
    // Exact brute force for Delay node d: over v in 0..256 != 7, check (v*v + v) mod 256 != 56
    let mut d_changes = 0usize;
    for v in 0u64..256 {
        if v != 7 && (v * v + v) % 256 != 56 {
            d_changes += 1;
        }
    }
    assert!((d_got.base.output_by_node[d.index()][0] - (d_changes as f64 / 255.0)).abs() <= 1e-15);

    // Epistemic MDL conservation: Economy::apply_causal_tick must conserve net_flux (<= 1e-11).
    let activity = vec![
        NodeActivity {
            nonzero_weight: 1.0,
            non_one_weight: 1.0,
        };
        diamond.node_count()
    ];
    let elig = vec![vec![0.0; diamond.node_count()]; d_compiled.total_registers()];
    let anc = assemble_causal_ancestry(
        &diamond,
        &d_compiled,
        &d_state,
        &d_got.base,
        &activity,
        &elig,
        0.9,
    )
    .unwrap();
    let mut econ = crate::structural::economy::EconomyState::new(
        crate::structural::economy::EconomyConfig::default(),
        diamond.width(),
        diamond.node_count(),
        1,
        d_compiled.total_registers(),
        640,
    )
    .unwrap();
    let zeros = vec![0.0; diamond.node_count()];
    let tick = econ.apply_causal_tick(&[1.0], &anc, &zeros).unwrap();
    let credit_sum: f64 = tick.node_credit.iter().sum();
    let delta_sum: f64 = tick.node_delta.iter().sum();
    assert!(
        (credit_sum - tick.net_flux).abs() <= 1e-11,
        "credit conservation drift={}",
        credit_sum - tick.net_flux
    );
    assert!(
        ((delta_sum + tick.clipped_bits + tick.maintenance) - tick.net_flux).abs() <= 1e-11,
        "energy conservation drift"
    );

    // 2. Chained non-bijective EQZ(EQZ(d)) at k=8.
    let mut eqz_chain = Circuit::new(Width::new(8).unwrap(), 1, 1, WireDelayMode::Combinational);
    let dc = eqz_chain.add_node(Primitive::Delay { init: 9 });
    let e1 = eqz_chain.add_node(Primitive::Eqz);
    let e2 = eqz_chain.add_node(Primitive::Eqz);
    eqz_chain.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: dc, port: 0 },
    );
    eqz_chain.connect(
        SignalSource::NodeOut { node: dc, port: 0 },
        SignalSink::NodeIn { node: e1, port: 0 },
    );
    eqz_chain.connect(
        SignalSource::NodeOut { node: e1, port: 0 },
        SignalSink::NodeIn { node: e2, port: 0 },
    );
    eqz_chain.connect(
        SignalSource::NodeOut { node: e2, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let e_compiled = eqz_chain.compile().unwrap();
    let mut e_state = ScalarState::new(&e_compiled);
    e_state.step(&e_compiled, &[1], &mut [0]).unwrap();
    let e_expected = bruteforce_k8_sensitivity(&eqz_chain, &e_compiled, &e_state, &[]);
    let e_got = counterfactual_sensitivity_with_comparators(
        &eqz_chain,
        &e_compiled,
        &e_state,
        SeedBank::new(9),
        0,
        8,
        &[],
    )
    .unwrap();
    assert_snap_close(&e_got, &e_expected, 1e-15, "k8_chained_eqz");
    assert!((e_got.base.output_by_node[dc.index()][0] - 1.0 / 255.0).abs() <= 1e-15);
}

#[test]
fn k8_exact_vs_sampled_override_eliminates_eqz_comparator_sampling_error() {
    let mut circuit = Circuit::new(Width::new(8).unwrap(), 2, 1, WireDelayMode::Combinational);
    let d_pri = circuit.add_node(Primitive::Delay { init: 13 });
    let sp_pri = circuit.add_node(Primitive::Split);
    let d_alt = circuit.add_node(Primitive::Delay { init: 42 });
    let sub = circuit.add_node(Primitive::Sub);
    let eqz = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: d_pri,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: d_alt,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: d_pri,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_pri,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: d_alt,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    state.step(&compiled, &[1, 2], &mut [0]).unwrap();
    let target = ComparatorTarget {
        sub_node: sub,
        eqz_node: eqz,
    };

    let mut exact_evals = 0u64;
    let exact_snap = counterfactual_sensitivity_with_mode_audited(
        &circuit,
        &compiled,
        &state,
        SeedBank::new(1),
        0,
        8,
        &[target],
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        &mut exact_evals,
    )
    .unwrap();
    assert!((exact_snap.comparator_eqz_by_node[d_pri.index()][0] - 1.0 / 255.0).abs() <= 1e-15);
    assert!((exact_snap.comparator_eqz_by_node[d_alt.index()][0] - 1.0 / 255.0).abs() <= 1e-15);
    assert_eq!(
        exact_evals,
        exact_wake_sensitivity_node_evals_with_mode(
            &circuit,
            &compiled,
            8,
            &[target],
            SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        )
    );

    let mut sampled_evals = 0u64;
    let sampled_snap = counterfactual_sensitivity_with_mode_audited(
        &circuit,
        &compiled,
        &state,
        SeedBank::new(1),
        0,
        8,
        &[target],
        SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
        &mut sampled_evals,
    )
    .unwrap();
    let sampled_val = sampled_snap.comparator_eqz_by_node[d_alt.index()][0];
    assert!(
        (sampled_val - 1.0 / 255.0).abs() > 1e-3,
        "sampled(8) must exhibit quantized error vs exact 1/255, got {sampled_val}"
    );
    assert_eq!(
        sampled_evals,
        exact_wake_sensitivity_node_evals_with_mode(
            &circuit,
            &compiled,
            8,
            &[target],
            SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
        )
    );
}
