use super::*;

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::metrics::mdl::{AxiomEntry, HierarchicalMacroBody, MacroDef, PaletteEntry};
    use crate::structural::egraph::canonicalize_body_up_to_ports;
    use crate::substrate::Edge;

    fn stateful_acc_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        // y[t] = (x[t] + Delay(y[t-1]))
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let add = body.add_node(Primitive::Add);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_acc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    #[test]
    fn level2_palette_and_axiom_library_verify_dag_equivalence_and_disjoint_call_registers() {
        let width = Width::BITS_2;
        let wire_delay = WireDelayMode::Combinational;
        let level1 = stateful_acc_macro(width, wire_delay);

        let mut lib = AxiomLibrary::new(true);
        let id0 = lib
            .push_verified_level1(level1.clone(), Some("src_a".to_owned()), 10)
            .unwrap();
        assert_eq!(id0, 0);

        // Level-2 caller invokes two independent instances of `level1` (`id0`) and sums outputs.
        let id1 = lib
            .push_verified_hierarchical(
                "pair_acc_l2",
                width,
                2,
                1,
                wire_delay,
                vec![
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Primitive(Primitive::Add),
                ],
                vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::BoundaryIn(1),
                        dst: SignalSink::NodeIn {
                            node: NodeId(1),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(1),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 1,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(2),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
                Some("src_a".to_owned()),
                20,
            )
            .unwrap();
        assert_eq!(id1, 1);
        assert_eq!(lib.max_reuse_depth(), 2);

        let certs = verify_axiom_library(&lib, ProofBudget::default())
            .expect("Level-1 & Level-2 AxiomLibrary certifies");
        assert_eq!(certs.len(), 2);
        assert!(matches!(
            certs[1].outcome,
            ProofOutcome::ProvenSequential { .. }
        ));

        // Two Level-2 Call sites in a host PaletteCircuit => 4 strictly disjoint Delay registers.
        let host_pc = PaletteCircuit {
            width,
            num_inputs: 4,
            num_outputs: 1,
            wire_delay,
            palette: lib.level0_palette_defs(),
            nodes: vec![
                MacroNode::Call { macro_id: id1 },
                MacroNode::Call { macro_id: id1 },
                MacroNode::Primitive(Primitive::Add),
            ],
            edges: vec![
                Edge {
                    src: SignalSource::BoundaryIn(0),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(1),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(2),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(3),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(0),
                        port: 0,
                    },
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(2),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        };
        let call_regs = verify_palette_circuit_disjoint_call_registers(&host_pc)
            .expect("multi-call Level-2 registers are disjoint");
        assert_eq!(call_regs, vec![vec![0, 1], vec![2, 3]]);

        // Cycle / callee_id >= caller_id MUST be rejected.
        let mut cyclic_pal = lib.to_palette();
        cyclic_pal.entries[0] = PaletteEntry {
            def: level1,
            hierarchical_body: Some(HierarchicalMacroBody {
                nodes: vec![MacroNode::Call { macro_id: 1 }],
                edges: vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
            }),
            reuse_depth: 2,
        };
        assert!(verify_palette_dag_and_expansions(&cyclic_pal, ProofBudget::default()).is_err());

        let cyclic_lib = AxiomLibrary {
            entries: vec![AxiomEntry {
                def: cyclic_pal.entries[0].def.clone(),
                hierarchical_body: cyclic_pal.entries[0].hierarchical_body.clone(),
                reuse_depth: 2,
                expanded_node_count: cyclic_pal.entries[0].def.body.node_count(),
                source_family: None,
                last_active_tick: 0,
                idle_since_tick: Some(0),
                active_call_count: 0,
            }],
            split_code_tax: true,
        };
        assert!(verify_axiom_library(&cyclic_lib, ProofBudget::default()).is_err());
    }

    #[test]
    fn class_a_repeat_self_equivalence_zero_and_tph_at_k1_and_k2() {
        for width in [Width::BITS_1, Width::BITS_2] {
            for wire_delay in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
                // Host circuit containing two non-commutative Sub+Delay cones with swapped input ports.
                let mut host = Circuit::new(width, 2, 2, wire_delay);
                let sp0 = host.add_node(Primitive::Split);
                let sp1 = host.add_node(Primitive::Split);
                // Cone A: (I0 - Delay(I1)) -> O0
                let d_a = host.add_node(Primitive::delay_zero());
                let sub_a = host.add_node(Primitive::Sub);
                // Cone B (swapped inputs): (I1 - Delay(I0)) -> O1
                let d_b = host.add_node(Primitive::delay_zero());
                let sub_b = host.add_node(Primitive::Sub);

                host.connect(
                    SignalSource::BoundaryIn(0),
                    SignalSink::NodeIn { node: sp0, port: 0 },
                );
                host.connect(
                    SignalSource::BoundaryIn(1),
                    SignalSink::NodeIn { node: sp1, port: 0 },
                );
                // Cone A edges
                host.connect(
                    SignalSource::NodeOut { node: sp0, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_a,
                        port: 0,
                    },
                );
                host.connect(
                    SignalSource::NodeOut { node: sp1, port: 0 },
                    SignalSink::NodeIn { node: d_a, port: 0 },
                );
                host.connect(
                    SignalSource::NodeOut { node: d_a, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_a,
                        port: 1,
                    },
                );
                host.connect(
                    SignalSource::NodeOut {
                        node: sub_a,
                        port: 0,
                    },
                    SignalSink::BoundaryOut(0),
                );
                // Cone B edges (swapped)
                host.connect(
                    SignalSource::NodeOut { node: sp1, port: 1 },
                    SignalSink::NodeIn {
                        node: sub_b,
                        port: 0,
                    },
                );
                host.connect(
                    SignalSource::NodeOut { node: sp0, port: 1 },
                    SignalSink::NodeIn { node: d_b, port: 0 },
                );
                host.connect(
                    SignalSource::NodeOut { node: d_b, port: 0 },
                    SignalSink::NodeIn {
                        node: sub_b,
                        port: 1,
                    },
                );
                host.connect(
                    SignalSource::NodeOut {
                        node: sub_b,
                        port: 0,
                    },
                    SignalSink::BoundaryOut(1),
                );

                let (body_a, _) = extract_subcircuit_with_crossing_edges(
                    &host,
                    &[d_a, sub_a],
                    &[
                        (
                            SignalSource::NodeOut { node: sp0, port: 0 },
                            SignalSink::NodeIn {
                                node: sub_a,
                                port: 0,
                            },
                        ),
                        (
                            SignalSource::NodeOut { node: sp1, port: 0 },
                            SignalSink::NodeIn { node: d_a, port: 0 },
                        ),
                    ],
                    &[(
                        SignalSource::NodeOut {
                            node: sub_a,
                            port: 0,
                        },
                        SignalSink::BoundaryOut(0),
                    )],
                )
                .expect("extract cone A succeeds under both Zero and TicksPerHop");

                let (body_b, _) = extract_subcircuit_with_crossing_edges(
                    &host,
                    &[d_b, sub_b],
                    &[
                        (
                            SignalSource::NodeOut { node: sp0, port: 1 },
                            SignalSink::NodeIn { node: d_b, port: 0 },
                        ),
                        (
                            SignalSource::NodeOut { node: sp1, port: 1 },
                            SignalSink::NodeIn {
                                node: sub_b,
                                port: 0,
                            },
                        ),
                    ],
                    &[(
                        SignalSource::NodeOut {
                            node: sub_b,
                            port: 0,
                        },
                        SignalSink::BoundaryOut(1),
                    )],
                )
                .expect("extract cone B succeeds under both Zero and TicksPerHop");

                let (key_a, canon_a, in_a, out_a) = canonicalize_body_up_to_ports(&body_a);
                let (key_b, _canon_b, in_b, out_b) = canonicalize_body_up_to_ports(&body_b);
                assert_eq!(key_a, key_b, "ClassARepeat canonical_key == best_key");

                // Drive rhs bodies to obtain reachable live states at k=1,2 and Zero/TicksPerHop.
                let step_live = |c: &Circuit| -> Vec<u64> {
                    let comp = c.compile().unwrap();
                    let mut st = ScalarState::new(&comp);
                    let mut out = vec![0u64; usize::from(c.num_outputs())];
                    for t in 0..3u64 {
                        st.step(
                            &comp,
                            &[width.normalize(t + 1), width.normalize(t)],
                            &mut out,
                        )
                        .unwrap();
                    }
                    st.registers().to_vec()
                };

                for (rhs_body, in_perm, out_perm) in
                    [(&body_a, in_a, out_a), (&body_b, in_b, out_b)]
                {
                    let iface = PortBijectionSpec {
                        in_perm_rhs_to_lhs: in_perm,
                        out_perm_rhs_to_lhs: out_perm,
                    };
                    let lhs_reset = extract_reset_registers(&canon_a).unwrap();
                    let rhs_reset = extract_reset_registers(rhs_body).unwrap();
                    let rhs_live = step_live(rhs_body);
                    let lhs_live = search_compatible_live_state_for_lhs(
                        &canon_a,
                        rhs_body,
                        &iface,
                        &rhs_live,
                        ProofBudget::default(),
                    )
                    .expect("ClassARepeat live state mapping exists");

                    let cert = certify_and_seal_equivalence(
                        width,
                        wire_delay,
                        canon_a.clone(),
                        rhs_body.clone(),
                        iface,
                        ExplicitStateRelation {
                            lhs_reset_regs: lhs_reset,
                            rhs_reset_regs: rhs_reset,
                            live_pairs: vec![LiveStatePairSpec {
                                instance_index: 0,
                                lhs_live_regs: lhs_live,
                                rhs_live_regs: rhs_live,
                            }],
                        },
                        true,
                        ProofBudget::default(),
                    )
                    .unwrap();
                    assert!(
                        matches!(cert.outcome, ProofOutcome::ProvenSequential { .. }),
                        "width={width:?} wire_delay={wire_delay:?} outcome={:?}",
                        cert.outcome
                    );
                    let (rechecked, _, _, _) =
                        check_equivalence_certificate(&cert, ProofBudget::default());
                    assert!(
                        matches!(rechecked, ProofOutcome::ProvenSequential { .. }),
                        "recheck failed for width={width:?} wire_delay={wire_delay:?}: {rechecked:?}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod dr61_isomorphism_tests {
    use super::*;

    fn build_sub_delay_pair(width: Width, wire_delay: WireDelayMode) -> (Circuit, Circuit) {
        // lhs: dly(0) -> sub.in[1], in[0] -> sub.in[0], in[1] -> dly(1) -> ... wait:
        // y = in[0] - delay(in[1]) (nodes in lhs: [Delay(0), Sub(1)]; in rhs: [Sub(0), Delay(1)]).
        let mut lhs = Circuit::new(width, 2, 1, wire_delay);
        let l_dly = lhs.add_node(Primitive::Delay {
            init: 1 & width.mask(),
        });
        let l_sub = lhs.add_node(Primitive::Sub);
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: l_dly,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: l_sub,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: l_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: l_sub,
                port: 1,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: l_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(width, 2, 1, wire_delay);
        let r_sub = rhs.add_node(Primitive::Sub);
        let r_dly = rhs.add_node(Primitive::Delay {
            init: 1 & width.mask(),
        });
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_sub,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_sub,
                port: 1,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: r_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        (lhs, rhs)
    }

    fn build_two_delay_permuted_pair(width: Width) -> (Circuit, Circuit, PortBijectionSpec) {
        // lhs: d0(in[0]) + d1(in[1]) (nodes: [Delay(0), Delay(1), Add(2)])
        // rhs: d1(in[0]) + d0(in[1]) with in_perm = [1, 0] (nodes: [Delay_for_in1(0), Delay_for_in0(1), Add(2)])
        // Wait: in rhs, node 0 gets in[0] (which maps to lhs in[1] -> lhs node 1!),
        // and node 1 gets in[1] (which maps to lhs in[0] -> lhs node 0!).
        // So pi_R swaps registers [0 <-> 1] while both Add inputs preserve exact ports if lhs is in[1] + in[0] or rhs Add has port0 <- node1, port1 <- node0.
        let mut lhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let ld0 = lhs.add_node(Primitive::delay_zero());
        let ld1 = lhs.add_node(Primitive::delay_zero());
        let ladd = lhs.add_node(Primitive::Add);
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: ld0, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: ld1, port: 0 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: ld0, port: 0 },
            SignalSink::NodeIn {
                node: ladd,
                port: 0,
            },
        );
        lhs.connect(
            SignalSource::NodeOut { node: ld1, port: 0 },
            SignalSink::NodeIn {
                node: ladd,
                port: 1,
            },
        );
        lhs.connect(
            SignalSource::NodeOut {
                node: ladd,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let rd_a = rhs.add_node(Primitive::delay_zero()); // receives rhs in[0] -> lhs in[1] -> ld1
        let rd_b = rhs.add_node(Primitive::delay_zero()); // receives rhs in[1] -> lhs in[0] -> ld0
        let radd = rhs.add_node(Primitive::Add);
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: rd_a,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: rd_b,
                port: 0,
            },
        );
        // Preserve exact Add port order: port 0 <- rd_b (== ld0), port 1 <- rd_a (== ld1).
        rhs.connect(
            SignalSource::NodeOut {
                node: rd_b,
                port: 0,
            },
            SignalSink::NodeIn {
                node: radd,
                port: 0,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: rd_a,
                port: 0,
            },
            SignalSink::NodeIn {
                node: radd,
                port: 1,
            },
        );
        rhs.connect(
            SignalSource::NodeOut {
                node: radd,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        (lhs, rhs, iface)
    }

    #[test]
    fn dr61_legacy_default_stays_bfs_and_serde_backward_compatible() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let legacy = certify_and_seal_equivalence(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs.clone(),
            rhs.clone(),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset.clone(),
                rhs_reset_regs: rhs_reset.clone(),
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            legacy.outcome,
            ProofOutcome::ProvenSequential { .. }
        ));
        assert!(legacy.node_perm_rhs_to_lhs.is_none());

        // Strip `node_perm_rhs_to_lhs` in JSON to verify serde backward-compatibility.
        let mut val = serde_json::to_value(&legacy).unwrap();
        val.as_object_mut().unwrap().remove("node_perm_rhs_to_lhs");
        let parsed: EquivalenceProofCertificate = serde_json::from_value(val).unwrap();
        assert_eq!(parsed, legacy);
        let (rechecked, _, _, _) = check_equivalence_certificate(&parsed, ProofBudget::default());
        assert!(matches!(rechecked, ProofOutcome::ProvenSequential { .. }));
    }

    #[test]
    fn dr61_isomorphism_live_mapping_and_seal_work_in_linear_ops() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let rhs_live = vec![3, 1];
        let (lhs_live_opt, spent, exhausted) =
            search_compatible_live_state_for_lhs_metered_with_isomorphism(
                &lhs,
                &rhs,
                &iface,
                &rhs_live,
                ProofBudget::default(),
                None,
                true,
            );
        assert!(!exhausted);
        let lhs_live = lhs_live_opt.expect("pi_R maps rhs_live=[3,1] to lhs_live=[1,3]");
        assert_eq!(lhs_live, vec![1, 3]);
        let expected_min_work =
            (lhs.node_count() + rhs.node_count() + lhs.edges().len() + rhs.edges().len() + 2)
                as u64;
        assert!(spent >= expected_min_work);
        assert_eq!(spent, expected_min_work);

        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: lhs_live,
                    rhs_live_regs: rhs_live,
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert_eq!(
            cert.outcome,
            ProofOutcome::ProvenIsomorphic {
                nodes_verified: 6,
                edges_verified: 10,
                registers_verified: 2,
                live_pairs_verified: 1,
            }
        );
        assert_eq!(cert.node_perm_rhs_to_lhs, Some(vec![1, 0, 2]));
        assert_eq!(cert.checker_steps as u64, expected_min_work);

        let (rechecked, recheck_steps, _, _) =
            check_equivalence_certificate(&cert, ProofBudget::default());
        assert_eq!(rechecked, cert.outcome);
        assert_eq!(recheck_steps as u64, expected_min_work);
    }

    #[test]
    fn dr61_tamper_1_rejects_mutated_primitive_and_delay_init() {
        let (lhs, rhs) = build_sub_delay_pair(Width::BITS_2, WireDelayMode::Combinational);
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![2],
                    rhs_live_regs: vec![2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert!(cert.outcome.is_proven());

        // (a) Mutate Primitive::Sub -> Primitive::Add in rhs_body.
        let mut tampered_prim = cert.clone();
        let mut mutated_rhs = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        let r_add = mutated_rhs.add_node(Primitive::Add);
        let r_dly = mutated_rhs.add_node(Primitive::Delay { init: 1 });
        mutated_rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        mutated_rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_add,
                port: 0,
            },
        );
        mutated_rhs.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_add,
                port: 1,
            },
        );
        mutated_rhs.connect(
            SignalSource::NodeOut {
                node: r_add,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        tampered_prim.rhs_body = mutated_rhs;
        let (out_prim, _, _, _) =
            check_equivalence_certificate(&tampered_prim, ProofBudget::default());
        assert!(
            !out_prim.is_proven(),
            "mutated Primitive must be rejected: {out_prim:?}"
        );
        assert!(matches!(out_prim, ProofOutcome::Incompatible { .. }));

        // (b) Mutate Delay.init in rhs_body (and even update rhs_reset_regs to match).
        let mut tampered_init = cert.clone();
        assert!(tampered_init.rhs_body.set_delay_init(NodeId(1), 3));
        tampered_init.state_relation.rhs_reset_regs = vec![3];
        let (out_init, _, _, _) =
            check_equivalence_certificate(&tampered_init, ProofBudget::default());
        assert!(
            !out_init.is_proven(),
            "mutated Delay.init must be rejected: {out_init:?}"
        );
        assert!(matches!(out_init, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_2_rejects_swapped_sub_input_ports() {
        let (lhs, rhs) = build_sub_delay_pair(Width::BITS_2, WireDelayMode::Combinational);
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![2],
                    rhs_live_regs: vec![2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // Rebuild rhs with Sub input ports 0 <-> 1 swapped (`Delay - in1` instead of `in1 - Delay`).
        let mut swapped = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        let r_sub = swapped.add_node(Primitive::Sub);
        let r_dly = swapped.add_node(Primitive::Delay { init: 1 });
        swapped.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_dly,
                port: 0,
            },
        );
        swapped.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: r_sub,
                port: 1,
            },
        );
        swapped.connect(
            SignalSource::NodeOut {
                node: r_dly,
                port: 0,
            },
            SignalSink::NodeIn {
                node: r_sub,
                port: 0,
            },
        );
        swapped.connect(
            SignalSource::NodeOut {
                node: r_sub,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let mut tampered = cert;
        tampered.rhs_body = swapped;
        let (out, _, _, _) = check_equivalence_certificate(&tampered, ProofBudget::default());
        assert!(
            !out.is_proven(),
            "swapped Sub ports must be rejected: {out:?}"
        );
        assert!(matches!(out, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_3_rejects_mutated_ticks_per_hop_edge_hops() {
        let mut lhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let l_eqz = lhs.add_node(Primitive::Eqz);
        lhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: l_eqz,
                port: 0,
            },
            2,
        );
        lhs.connect_hops(
            SignalSource::NodeOut {
                node: l_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );

        let mut rhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let r_eqz = rhs.add_node(Primitive::Eqz);
        rhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: r_eqz,
                port: 0,
            },
            2,
        );
        rhs.connect_hops(
            SignalSource::NodeOut {
                node: r_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );

        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        };
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            lhs.clone(),
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset.clone(),
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 0, 2],
                    rhs_live_regs: vec![1, 0, 2],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();
        assert!(matches!(
            cert.outcome,
            ProofOutcome::ProvenIsomorphic { .. }
        ));

        // Tamper TicksPerHop edge hops (2 -> 3 on BoundaryIn->Eqz, 1 -> 0? No, keep >=1: 1 -> 2),
        // even updating rhs_reset_regs & latency to match the mutated rhs.
        let mut tampered_rhs = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        let tr_eqz = tampered_rhs.add_node(Primitive::Eqz);
        tampered_rhs.connect_hops(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: tr_eqz,
                port: 0,
            },
            3,
        );
        tampered_rhs.connect_hops(
            SignalSource::NodeOut {
                node: tr_eqz,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
            1,
        );
        let mut tampered = cert;
        tampered.latency = compute_latency_spec(&lhs, &tampered_rhs).unwrap();
        tampered.state_relation.rhs_reset_regs = extract_reset_registers(&tampered_rhs).unwrap();
        tampered.state_relation.live_pairs[0].rhs_live_regs = vec![1, 0, 0, 2];
        tampered.rhs_body = tampered_rhs;
        let (out, _, _, _) = check_equivalence_certificate(&tampered, ProofBudget::default());
        assert!(
            !out.is_proven(),
            "mutated TicksPerHop edge.hops must be rejected: {out:?}"
        );
        assert!(matches!(out, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr61_tamper_4_rejects_tampered_node_perm_and_port_bijection() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // (a) Missing node_perm_rhs_to_lhs witness.
        let mut missing_perm = cert.clone();
        missing_perm.node_perm_rhs_to_lhs = None;
        let (out_none, _, _, _) =
            check_equivalence_certificate(&missing_perm, ProofBudget::default());
        assert!(!out_none.is_proven());

        // (b) Non-bijective node_perm_rhs_to_lhs.
        let mut dup_perm = cert.clone();
        dup_perm.node_perm_rhs_to_lhs = Some(vec![0, 0, 2]);
        let (out_dup, _, _, _) = check_equivalence_certificate(&dup_perm, ProofBudget::default());
        assert!(!out_dup.is_proven());

        // (c) Swapped valid node_perm_rhs_to_lhs (0 <-> 1).
        let mut swapped_perm = cert.clone();
        swapped_perm.node_perm_rhs_to_lhs = Some(vec![0, 1, 2]);
        let (out_swap, _, _, _) =
            check_equivalence_certificate(&swapped_perm, ProofBudget::default());
        assert!(!out_swap.is_proven());

        // (d) Tampered PortBijectionSpec (in_perm_rhs_to_lhs = [0, 1] instead of [1, 0]).
        let mut bad_iface = cert;
        bad_iface.interface.in_perm_rhs_to_lhs = vec![0, 1];
        let (out_iface, _, _, _) =
            check_equivalence_certificate(&bad_iface, ProofBudget::default());
        assert!(!out_iface.is_proven());
    }

    #[test]
    fn dr61_tamper_5_rejects_mismatched_live_pairs_under_pi_r() {
        let (lhs, rhs, iface) = build_two_delay_permuted_pair(Width::BITS_2);
        let lhs_reset = extract_reset_registers(&lhs).unwrap();
        let rhs_reset = extract_reset_registers(&rhs).unwrap();
        let cert = certify_and_seal_equivalence_with_isomorphism(
            Width::BITS_2,
            WireDelayMode::Combinational,
            lhs,
            rhs,
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: lhs_reset,
                rhs_reset_regs: rhs_reset,
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![1, 3],
                    rhs_live_regs: vec![3, 1],
                }],
            },
            true,
            ProofBudget::default(),
            true,
            None,
        )
        .unwrap();

        // Tamper lhs_live_regs so lhs_live[pi_R(r)] != rhs_live[r].
        let mut bad_live = cert.clone();
        bad_live.state_relation.live_pairs[0].lhs_live_regs = vec![3, 1];
        let (out_live, _, _, _) = check_equivalence_certificate(&bad_live, ProofBudget::default());
        assert!(
            !out_live.is_proven(),
            "mismatched live_pairs must be rejected: {out_live:?}"
        );
        assert!(matches!(out_live, ProofOutcome::Incompatible { .. }));

        // Also reject empty live_pairs when stateful.
        let mut empty_live = cert;
        empty_live.state_relation.live_pairs.clear();
        let (out_empty, _, _, _) =
            check_equivalence_certificate(&empty_live, ProofBudget::default());
        assert!(!out_empty.is_proven());
        assert!(matches!(out_empty, ProofOutcome::Incompatible { .. }));
    }

    #[test]
    fn dr66c_level1_large_state_palette_entry_certifies_via_structural_isomorphism() {
        use crate::metrics::MacroDef;
        use crate::metrics::mdl::AxiomLibrary;

        let width = Width::BITS_2;
        let wire_delay = WireDelayMode::Combinational;
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let split = body.add_node(Primitive::Split);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: split,
                port: 0,
            },
        );
        let mut prev = SignalSource::NodeOut {
            node: split,
            port: 0,
        };
        for _ in 0..7 {
            let d = body.add_node(Primitive::delay_zero());
            body.connect(prev, SignalSink::NodeIn { node: d, port: 0 });
            prev = SignalSource::NodeOut { node: d, port: 0 };
        }
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::NodeOut {
                node: split,
                port: 1,
            },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(prev, SignalSink::NodeIn { node: add, port: 1 });
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let def = MacroDef {
            name: "deep_lag7_l1".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        };
        let mut lib = AxiomLibrary::new(true);
        let id = lib
            .push_verified_level1(def, Some("src_l1_large".to_owned()), 10)
            .expect("Level-1 entry accepted");
        assert!(lib.entries[id].hierarchical_body.is_none());

        let certs = verify_axiom_library(&lib, ProofBudget::default())
            .expect("Level-1 entry with 2^(2*7) > 4096 states must certify via isomorphism");
        assert_eq!(certs.len(), 1);
        assert!(
            matches!(certs[0].outcome, ProofOutcome::ProvenIsomorphic { .. }),
            "expected ProvenIsomorphic for Level-1 entry exceeding ProofBudget, got {:?}",
            certs[0].outcome
        );
    }

    #[test]
    fn w2_width_typed_equivalence_checks_and_rejections() {
        let (w2, w4, wd) = (
            Width::BITS_2,
            Width::new(4).unwrap(),
            WireDelayMode::Combinational,
        );

        // 1. Cross-width equivalence: Trunc_2(Add_4(Ext_4(in0), Ext_4(in1))) == Add_2(in0, in1).
        let mut lhs = Circuit::new_heterogeneous(vec![w2, w2], vec![w2], wd);
        let e0 = lhs.add_node_with_width(Primitive::Ext { dst_width: w4 }, w2);
        let e1 = lhs.add_node_with_width(Primitive::Ext { dst_width: w4 }, w2);
        let add4 = lhs.add_node_with_width(Primitive::Add, w4);
        let t2 = lhs.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w4);
        for (s, d) in [
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: e0, port: 0 },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: e1, port: 0 },
            ),
            (
                SignalSource::NodeOut { node: e0, port: 0 },
                SignalSink::NodeIn {
                    node: add4,
                    port: 0,
                },
            ),
            (
                SignalSource::NodeOut { node: e1, port: 0 },
                SignalSink::NodeIn {
                    node: add4,
                    port: 1,
                },
            ),
            (
                SignalSource::NodeOut {
                    node: add4,
                    port: 0,
                },
                SignalSink::NodeIn { node: t2, port: 0 },
            ),
            (
                SignalSource::NodeOut { node: t2, port: 0 },
                SignalSink::BoundaryOut(0),
            ),
        ] {
            lhs.connect(s, d);
        }

        let mut rhs = Circuit::new(w2, 2, 1, wd);
        let add2 = rhs.add_node(Primitive::Add);
        for (s, d) in [
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn {
                    node: add2,
                    port: 0,
                },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn {
                    node: add2,
                    port: 1,
                },
            ),
            (
                SignalSource::NodeOut {
                    node: add2,
                    port: 0,
                },
                SignalSink::BoundaryOut(0),
            ),
        ] {
            rhs.connect(s, d);
        }

        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        };
        let empty_rel = ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        };
        let sealed = certify_and_seal_equivalence(
            w2,
            wd,
            lhs.clone(),
            rhs,
            iface.clone(),
            empty_rel.clone(),
            false,
            ProofBudget::default(),
        )
        .expect("Trunc(Add_4(Ext, Ext)) == Add_2 certifies");
        assert!(matches!(
            sealed.outcome,
            ProofOutcome::ProvenCombinational {
                valuations_checked: 16
            }
        ));
        assert!(
            check_equivalence_certificate(&sealed, ProofBudget::default())
                .0
                .is_proven()
        );

        // 2. Reject TRUNC lifting on certificates containing Trunc/Ext.
        assert!(matches!(
            lift_equivalence_certificate_trunc(&sealed, Width::BITS_1, ProofBudget::default()),
            Err(CertTruncLiftError::RingLift(
                crate::metrics::mdl::TruncLiftError::NonRingPrimitive { .. }
            ))
        ));

        // 3. Reject port-width mismatches when mixed-width ports are permuted incompatibly.
        let mut het_a = Circuit::new_heterogeneous(vec![w2, w4], vec![w2, w4], wd);
        het_a.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        het_a.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
        let het_b = het_a.clone();
        let bad_iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![1, 0],
            out_perm_rhs_to_lhs: vec![0, 1],
        };
        let (bad_out, _, _, _) = verify_subcircuit_equivalence(
            w4,
            wd,
            &het_a,
            &het_b,
            &bad_iface,
            &compute_latency_spec(&het_a, &het_a).unwrap(),
            &empty_rel,
            false,
            ProofBudget::default(),
        );
        assert!(matches!(bad_out, ProofOutcome::Incompatible { .. }));

        // 4. Stateful mixed-width equivalence: Trunc_2(Delay_4{init:1}(Ext_4(in0))) == Delay_2{init:1}(in0).
        let mut s_lhs = Circuit::new_heterogeneous(vec![w2], vec![w2], wd);
        let se = s_lhs.add_node_with_width(Primitive::Ext { dst_width: w4 }, w2);
        let sd4 = s_lhs.add_node_with_width(Primitive::Delay { init: 1 }, w4);
        let st2 = s_lhs.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w4);
        s_lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: se, port: 0 },
        );
        s_lhs.connect(
            SignalSource::NodeOut { node: se, port: 0 },
            SignalSink::NodeIn { node: sd4, port: 0 },
        );
        s_lhs.connect(
            SignalSource::NodeOut { node: sd4, port: 0 },
            SignalSink::NodeIn { node: st2, port: 0 },
        );
        s_lhs.connect(
            SignalSource::NodeOut { node: st2, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let mut s_rhs = Circuit::new(w2, 1, 1, wd);
        let sd2 = s_rhs.add_node(Primitive::Delay { init: 1 });
        s_rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sd2, port: 0 },
        );
        s_rhs.connect(
            SignalSource::NodeOut { node: sd2, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let s_cert = certify_and_seal_equivalence(
            w2,
            wd,
            s_lhs,
            s_rhs,
            PortBijectionSpec {
                in_perm_rhs_to_lhs: vec![0],
                out_perm_rhs_to_lhs: vec![0],
            },
            ExplicitStateRelation {
                lhs_reset_regs: vec![1],
                rhs_reset_regs: vec![1],
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: vec![3],
                    rhs_live_regs: vec![3],
                }],
            },
            true,
            ProofBudget::default(),
        )
        .expect("stateful Ext->Delay4->Trunc2 == Delay2 certifies");
        assert!(matches!(
            s_cert.outcome,
            ProofOutcome::ProvenSequential { .. }
        ));
        assert!(
            check_equivalence_certificate(&s_cert, ProofBudget::default())
                .0
                .is_proven()
        );
    }
}
