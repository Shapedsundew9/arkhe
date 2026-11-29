use super::*;

fn build_period6_canonical_retiming() -> Circuit {
    // I0 -> DLY@0 -> SPL -> (O0, DLY@0 -> DLY@0 -> O1)  [4 nodes, 3 regs]
    let mut c = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let d0 = c.add_node(Primitive::delay_zero());
    let sp = c.add_node(Primitive::Split);
    let d1 = c.add_node(Primitive::delay_zero());
    let d2 = c.add_node(Primitive::delay_zero());
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    c
}

fn build_period6_alt_retiming() -> Circuit {
    // I0 -> SPL -> (DLY@0 -> O0, DLY@0 -> DLY@0 -> DLY@0 -> O1) [5 nodes, 4 regs]
    let mut c = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let sp = c.add_node(Primitive::Split);
    let d0 = c.add_node(Primitive::delay_zero());
    let d1 = c.add_node(Primitive::delay_zero());
    let d2 = c.add_node(Primitive::delay_zero());
    let d3 = c.add_node(Primitive::delay_zero());
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: d3, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut { node: d3, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    c
}

fn sub_circuit(width: Width, swap_inputs: bool) -> Circuit {
    let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let sub = c.add_node(Primitive::Sub);
    let (p0, p1) = if swap_inputs { (1, 0) } else { (0, 1) };
    c.connect(
        SignalSource::BoundaryIn(p0),
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(p1),
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

#[test]
fn x_sub_y_vs_y_sub_x_proven_at_k1_and_refuted_at_k2() {
    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0, 1],
        out_perm_rhs_to_lhs: vec![0],
    };
    let cert_k1 = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        sub_circuit(Width::BITS_1, false),
        sub_circuit(Width::BITS_1, true),
        iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    assert_eq!(
        cert_k1.outcome,
        ProofOutcome::ProvenCombinational {
            valuations_checked: 4
        }
    );
    let (rechecked_k1, _, _, _) = check_equivalence_certificate(&cert_k1, ProofBudget::default());
    assert_eq!(rechecked_k1, cert_k1.outcome);

    let cert_k2 = certify_and_seal_equivalence(
        Width::BITS_2,
        WireDelayMode::Combinational,
        sub_circuit(Width::BITS_2, false),
        sub_circuit(Width::BITS_2, true),
        iface,
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    match cert_k2.outcome {
        ProofOutcome::Refuted {
            phase: ProofPhase::Combinational,
            input_vec_rhs,
            expected_lhs_in_rhs_order,
            actual_rhs,
            ..
        } => {
            // First counterexample at code=1: (x=1, y=0) => 1-0=1 vs 0-1=3 (mod 4)
            assert_eq!(input_vec_rhs, vec![1, 0]);
            assert_eq!(expected_lhs_in_rhs_order, vec![1]);
            assert_eq!(actual_rhs, vec![3]);
        }
        other => panic!("expected combinational counterexample, got {other:?}"),
    }
}

#[test]
fn sequential_retiming_proves_valid_live_map_and_refutes_unmappable_or_phase_shift() {
    let lhs = build_period6_canonical_retiming();
    let rhs = build_period6_alt_retiming();
    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0],
        out_perm_rhs_to_lhs: vec![0, 1],
    };

    // Valid live state for rhs has d0 == d1 (e.g. [1, 1, 0, 1]) -> maps cleanly to lhs [1, 0, 1].
    let mapped = search_compatible_live_state_for_lhs(
        &lhs,
        &rhs,
        &iface,
        &[1, 1, 0, 1],
        ProofBudget::default(),
    )
    .expect("consistent live retiming state maps uniquely");
    assert_eq!(mapped, vec![1, 0, 1]);

    let cert = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        lhs.clone(),
        rhs.clone(),
        iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: vec![0, 0, 0],
            rhs_reset_regs: vec![0, 0, 0, 0],
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: mapped,
                rhs_live_regs: vec![1, 1, 0, 1],
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        cert.outcome,
        ProofOutcome::ProvenSequential { .. }
    ));
    let (rechecked, _, _, _) = check_equivalence_certificate(&cert, ProofBudget::default());
    assert_eq!(rechecked, cert.outcome);

    // Unmappable live state (d0 = 1, d1 = 0) has no bisimilar lhs state.
    assert!(
        search_compatible_live_state_for_lhs(
            &lhs,
            &rhs,
            &iface,
            &[1, 0, 0, 0],
            ProofBudget::default(),
        )
        .is_none()
    );
    let bad_live_cert = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        lhs,
        rhs,
        iface,
        ExplicitStateRelation {
            lhs_reset_regs: vec![0, 0, 0],
            rhs_reset_regs: vec![0, 0, 0, 0],
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![1, 0, 0],
                rhs_live_regs: vec![1, 0, 0, 0],
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        bad_live_cert.outcome,
        ProofOutcome::Refuted {
            phase: ProofPhase::LiveStateBisimulation,
            ..
        }
    ));
}

#[test]
fn tph_edge_shift_equivalence_and_phase_shift_refutation() {
    // Under TicksPerHop (all edges hops >= 1):
    // Circuit A: BoundaryIn(0) --(1)--> Split0 --(2)--> Split1 --(1)--> BoundaryOut(0) [total latency 4 ticks, 4 edge regs]
    // Circuit B: BoundaryIn(0) --(1)--> Split0 --(1)--> Delay@0 --(1)--> BoundaryOut(0) [total latency 4 ticks: 3 edge regs + 1 Delay reg]
    let mut tph_edge_pipe = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::TicksPerHop);
    let sp0 = tph_edge_pipe.add_node(Primitive::Split);
    let sp1 = tph_edge_pipe.add_node(Primitive::Split);
    tph_edge_pipe.connect_hops(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sp0, port: 0 },
        1,
    );
    tph_edge_pipe.connect_hops(
        SignalSource::NodeOut { node: sp0, port: 0 },
        SignalSink::NodeIn { node: sp1, port: 0 },
        2,
    );
    tph_edge_pipe.connect_hops(
        SignalSource::NodeOut { node: sp1, port: 0 },
        SignalSink::BoundaryOut(0),
        1,
    );

    let mut dly_pipe = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::TicksPerHop);
    let b_sp = dly_pipe.add_node(Primitive::Split);
    let d0 = dly_pipe.add_node(Primitive::delay_zero());
    dly_pipe.connect_hops(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: b_sp,
            port: 0,
        },
        1,
    );
    dly_pipe.connect_hops(
        SignalSource::NodeOut {
            node: b_sp,
            port: 0,
        },
        SignalSink::NodeIn { node: d0, port: 0 },
        1,
    );
    dly_pipe.connect_hops(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::BoundaryOut(0),
        1,
    );

    // Drive both pipelines through 2 non-zero ticks to obtain reachable live states with active pipeline regs.
    let c_a = tph_edge_pipe.compile().unwrap();
    let c_b = dly_pipe.compile().unwrap();
    let mut s_a = ScalarState::new(&c_a);
    let mut s_b = ScalarState::new(&c_b);
    let mut out = [0u64; 1];
    for inp in [1u64, 0, 1] {
        s_a.step(&c_a, &[inp], &mut out).unwrap();
        s_b.step(&c_b, &[inp], &mut out).unwrap();
    }
    let live_lhs = s_a.registers().to_vec();
    let live_rhs = s_b.registers().to_vec();
    assert_eq!(live_lhs.len(), 4);
    assert_eq!(live_rhs.len(), 4);

    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0],
        out_perm_rhs_to_lhs: vec![0],
    };
    let cert_tph = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::TicksPerHop,
        tph_edge_pipe.clone(),
        dly_pipe.clone(),
        iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: vec![0, 0, 0, 0],
            rhs_reset_regs: vec![0, 0, 0, 0],
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: live_lhs,
                rhs_live_regs: live_rhs,
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        cert_tph.outcome,
        ProofOutcome::ProvenSequential { .. }
    ));

    // 1-tick phase shift (same autonomous orbit {0, 1} shifted by 1 tick):
    // Reset state 0 -> 1 -> 0 vs 1 -> 0 -> 1 must be REFUTED at tick 0!
    let mut ring_zero = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let d_a = ring_zero.add_node(Primitive::delay_zero());
    let d_const = ring_zero.add_node(Primitive::Delay { init: 1 });
    let sp_const = ring_zero.add_node(Primitive::Split);
    let add_a = ring_zero.add_node(Primitive::Add);
    let sp_out_a = ring_zero.add_node(Primitive::Split);
    ring_zero.connect(
        SignalSource::NodeOut {
            node: d_const,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_const,
            port: 0,
        },
    );
    ring_zero.connect(
        SignalSource::NodeOut {
            node: sp_const,
            port: 0,
        },
        SignalSink::NodeIn {
            node: d_const,
            port: 0,
        },
    );
    ring_zero.connect(
        SignalSource::NodeOut { node: d_a, port: 0 },
        SignalSink::NodeIn {
            node: add_a,
            port: 0,
        },
    );
    ring_zero.connect(
        SignalSource::NodeOut {
            node: sp_const,
            port: 1,
        },
        SignalSink::NodeIn {
            node: add_a,
            port: 1,
        },
    );
    ring_zero.connect(
        SignalSource::NodeOut {
            node: add_a,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_out_a,
            port: 0,
        },
    );
    ring_zero.connect(
        SignalSource::NodeOut {
            node: sp_out_a,
            port: 0,
        },
        SignalSink::NodeIn { node: d_a, port: 0 },
    );
    ring_zero.connect(
        SignalSource::NodeOut {
            node: sp_out_a,
            port: 1,
        },
        SignalSink::BoundaryOut(0),
    );

    // Rebuild identical ring with initial register = 1 (1-tick phase shift on identical orbit).
    let ring_one = {
        let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let d_a = c.add_node(Primitive::Delay { init: 1 });
        let d_const = c.add_node(Primitive::Delay { init: 1 });
        let sp_const = c.add_node(Primitive::Split);
        let add_a = c.add_node(Primitive::Add);
        let sp_out_a = c.add_node(Primitive::Split);
        c.connect(
            SignalSource::NodeOut {
                node: d_const,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_const,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: sp_const,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_const,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut { node: d_a, port: 0 },
            SignalSink::NodeIn {
                node: add_a,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: sp_const,
                port: 1,
            },
            SignalSink::NodeIn {
                node: add_a,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: add_a,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_out_a,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: sp_out_a,
                port: 0,
            },
            SignalSink::NodeIn { node: d_a, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut {
                node: sp_out_a,
                port: 1,
            },
            SignalSink::BoundaryOut(0),
        );
        c
    };

    let reset_a = extract_reset_registers(&ring_zero).unwrap();
    let reset_b = extract_reset_registers(&ring_one).unwrap();
    let phase_cert = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        ring_zero,
        ring_one,
        iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: reset_a,
            rhs_reset_regs: reset_b,
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        phase_cert.outcome,
        ProofOutcome::Refuted {
            phase: ProofPhase::ResetBisimulation,
            tick: 0,
            ..
        }
    ));

    // Exhausted proof budget returns Unknown cleanly.
    let tight_budget = ProofBudget {
        max_product_states: 1,
        ..ProofBudget::default()
    };
    let (unknown_out, _, _, _) = check_equivalence_certificate(&cert_tph, tight_budget);
    assert!(matches!(unknown_out, ProofOutcome::Unknown { .. }));
}
