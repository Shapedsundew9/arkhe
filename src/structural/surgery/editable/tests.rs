use super::*;
use crate::metrics::MacroDef;
use crate::structural::growth::GrowthConfig;
use crate::substrate::Width;

fn stateful_acc_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
    // y[t] = x[t] + Delay(y[t-1])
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

fn binary_prim_macro(name: &str, prim: Primitive, width: Width) -> MacroDef {
    let mut body = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let op = body.add_node(prim);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: op, port: 0 },
    );
    body.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: op, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: op, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: name.to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

#[test]
fn persistent_axiom_library_and_calls_survive_sprout_and_prune_when_enabled() {
    let width = Width::new(4).unwrap();
    let acc = stateful_acc_macro(width, WireDelayMode::Combinational);
    let pc = PaletteCircuit {
        width,
        num_inputs: 5,
        num_outputs: 3,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![acc],
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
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
                    node: NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(2),
                dst: SignalSink::NodeIn {
                    node: NodeId(2),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(3),
                dst: SignalSink::NodeIn {
                    node: NodeId(2),
                    port: 1,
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
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(1),
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(2),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(2),
                hops: 0,
            },
        ],
    };

    // Control: palette_transfer_enabled == false keeps exact M4b retirement on sprout.
    let mut ed_m4b = EditableCircuit::new_with_growth(
        Circuit::new(width, 5, 3, WireDelayMode::Combinational),
        EconomyConfig::default(),
        &GrowthConfig::default(),
    )
    .unwrap();
    ed_m4b
        .apply_macro_promotion(pc.clone(), &[], &[0, 0])
        .unwrap();
    assert!(ed_m4b.active_palette().is_some());
    ed_m4b
        .edit(|circ| {
            let n_old = circ.node_count();
            let extra = circ.add_node(Primitive::Delay { init: 0 });
            circ.connect(
                SignalSource::BoundaryIn(4),
                SignalSink::NodeIn {
                    node: extra,
                    port: 0,
                },
            );
            Ok((0..n_old).map(|i| Some(NodeId(i as u32))).collect())
        })
        .unwrap();
    assert!(ed_m4b.active_palette().is_none());
    assert!(ed_m4b.axiom_library().is_empty());

    // M4c mode: palette_transfer_enabled == true preserves AxiomLibrary + MacroNode::Calls.
    let growth_m4c = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut ed = EditableCircuit::new_with_growth(
        Circuit::new(width, 5, 3, WireDelayMode::Combinational),
        EconomyConfig::default(),
        &growth_m4c,
    )
    .unwrap();
    ed.install_active_palette(pc, &[], &[0, 0], 10).unwrap();
    assert_eq!(ed.axiom_library().len(), 1);
    assert_eq!(ed.axiom_library().entries[0].active_call_count, 2);
    assert_eq!(ed.axiom_library().entries[0].last_active_tick, 10);

    let mut out = [0u64; 3];
    ed.step(&[2, 3, 1, 2, 0], &mut out).unwrap();
    assert_eq!(out, [2, 3, 3]);
    ed.step(&[1, 4, 2, 2, 0], &mut out).unwrap();
    assert_eq!(out, [3, 7, 4]);
    assert_eq!(
        ed.per_call_private_registers(),
        vec![(0, vec![3]), (1, vec![7])]
    );

    // Wake sprout appending a new Add wired downstream of Call 1 (nodes 3..6, out node 4 port 1).
    ed.set_current_tick(25);
    ed.edit(|circ| {
        let n_old = circ.node_count();
        let mut next = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
        for &prim in circ.nodes() {
            next.add_node(prim);
        }
        for &edge in circ.edges() {
            if edge.dst != SignalSink::BoundaryOut(1) {
                next.connect_hops(edge.src, edge.dst, edge.hops);
            }
        }
        let sprouted_add = next.add_node(Primitive::Add);
        next.connect(
            SignalSource::NodeOut {
                node: NodeId(4),
                port: 1,
            },
            SignalSink::NodeIn {
                node: sprouted_add,
                port: 0,
            },
        );
        next.connect(
            SignalSource::BoundaryIn(4),
            SignalSink::NodeIn {
                node: sprouted_add,
                port: 1,
            },
        );
        next.connect(
            SignalSource::NodeOut {
                node: sprouted_add,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );
        *circ = next;
        Ok((0..n_old).map(|i| Some(NodeId(i as u32))).collect())
    })
    .unwrap();

    let post_sprout_pc = ed.active_palette().expect("calls survive wake sprout");
    assert_eq!(
        post_sprout_pc.nodes,
        vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
            MacroNode::Primitive(Primitive::Add),
            MacroNode::Primitive(Primitive::Add),
        ]
    );
    assert_eq!(ed.axiom_library().len(), 1);
    assert_eq!(ed.axiom_library().entries[0].active_call_count, 2);
    assert_eq!(ed.axiom_library().entries[0].last_active_tick, 25);
    assert_eq!(
        ed.per_call_private_registers(),
        vec![(0, vec![3]), (1, vec![7])]
    );
    ed.step(&[1, 1, 2, 3, 4], &mut out).unwrap();
    // Call0 -> (3+1)=4, Call1 -> (7+1)=8, sprouted_add -> (8+4)=12, PrimAdd -> 2+3=5.
    assert_eq!(out, [4, 12, 5]);

    // Partial prune: excise Call0 (nodes 0..3) and unused Add (node 6), keeping Call1 (3..6) and node 7.
    ed.set_current_tick(40);
    ed.edit(|circ| {
        let mut next = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
        // Map old 3..6 -> 0..3, old 7 -> 3.
        let mut map = vec![None; circ.node_count()];
        for (slot, &prim) in map[3..6].iter_mut().zip(&circ.nodes()[3..6]) {
            let new_id = next.add_node(prim);
            *slot = Some(new_id);
        }
        let new_sprout = next.add_node(circ.nodes()[7]);
        map[7] = Some(new_sprout);

        for &edge in circ.edges() {
            if edge.dst == SignalSink::BoundaryOut(0) || edge.dst == SignalSink::BoundaryOut(2) {
                continue;
            }
            let src = match edge.src {
                SignalSource::BoundaryIn(p) => Some(SignalSource::BoundaryIn(p)),
                SignalSource::NodeOut { node, port } => {
                    map[node.index()].map(|new_n| SignalSource::NodeOut { node: new_n, port })
                }
            };
            let dst = match edge.dst {
                SignalSink::BoundaryOut(p) => Some(SignalSink::BoundaryOut(p)),
                SignalSink::NodeIn { node, port } => {
                    map[node.index()].map(|new_n| SignalSink::NodeIn { node: new_n, port })
                }
            };
            if let (Some(s), Some(d)) = (src, dst) {
                next.connect_hops(s, d, edge.hops);
            }
        }
        next.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        *circ = next;
        Ok(map)
    })
    .unwrap();

    let post_prune_pc = ed
        .active_palette()
        .expect("surviving Call1 remains active after partial prune");
    assert_eq!(
        post_prune_pc.nodes,
        vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Primitive(Primitive::Add),
        ]
    );
    assert_eq!(ed.axiom_library().len(), 1);
    assert_eq!(ed.axiom_library().entries[0].active_call_count, 1);
    assert_eq!(ed.axiom_library().entries[0].last_active_tick, 40);
    assert_eq!(ed.per_call_private_registers(), vec![(0, vec![8])]);
    ed.step(&[2, 3, 0, 0, 5], &mut out).unwrap();
    // BoundaryOut(0)=2, Call1 -> (8+3)=11, sprouted_add -> (11+5)=16 (mod 16 = 0).
    assert_eq!(out, [2, 0, 0]);

    // Full call prune: excise remaining Call1 -> active_palette becomes None, yet AxiomLibrary persists!
    ed.set_current_tick(50);
    ed.edit(|circ| {
        let map = vec![None; circ.node_count()];
        *circ = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
        Ok(map)
    })
    .unwrap();
    assert!(ed.active_palette().is_none());
    assert_eq!(ed.axiom_library().len(), 1);
    assert_eq!(ed.axiom_library().entries[0].active_call_count, 0);
    assert_eq!(ed.axiom_library().entries[0].last_active_tick, 40);
    assert!(ed.palette_bits() > 0.0);
}

#[test]
fn retire_unused_axioms_boundary_remapping_and_level2_protection() {
    let width = Width::new(4).unwrap();
    let mut lib = AxiomLibrary::new(true);
    let m0 = binary_prim_macro("add", Primitive::Add, width);
    let m1 = binary_prim_macro("sub_unused", Primitive::Sub, width);
    let m3 = binary_prim_macro("mul_active", Primitive::Mul, width);

    let id0 = lib
        .push_verified_level1(m0, Some("fam_a".to_owned()), 0)
        .unwrap();
    let id1 = lib
        .push_verified_level1(m1, Some("fam_b".to_owned()), 0)
        .unwrap();
    let id2 = lib
        .push_verified_hierarchical(
            "l2_add_add",
            width,
            3,
            1,
            WireDelayMode::Combinational,
            vec![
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
                        node: NodeId(0),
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
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(2),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
            Some("fam_l2".to_owned()),
            0,
        )
        .unwrap();
    let id3 = lib
        .push_verified_level1(m3, Some("fam_c".to_owned()), 0)
        .unwrap();
    assert_eq!((id0, id1, id2, id3), (0, 1, 2, 3));

    let mut ed = EditableCircuit::new_with_growth(
        Circuit::new(width, 5, 2, WireDelayMode::Combinational),
        EconomyConfig::default(),
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    ed.install_transferred_axiom_library(lib.clone()).unwrap();
    let initial_pal_bits = ed.palette_bits();
    assert!((initial_pal_bits - lib.description_bits_with_tax(true).unwrap()).abs() < 1e-11);
    assert!(
        (ed.active_code_bits_with_tax(true) - initial_pal_bits).abs() < 1e-11,
        "fresh transferred circuit pays exact L(palette) bits from tick 0"
    );
    assert_eq!(ed.expanded_node_count(id2), Some(2));
    assert_eq!(ed.expanded_node_count(id3), Some(1));

    // Activate Calls to m2 (Level-2, depends on m0) and m3; m1 stays completely unreferenced.
    let active_pc = PaletteCircuit {
        width,
        num_inputs: 5,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes: vec![
            MacroNode::Call { macro_id: id2 },
            MacroNode::Call { macro_id: id3 },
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
                    node: NodeId(0),
                    port: 2,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(3),
                dst: SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(4),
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
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(1),
                hops: 0,
            },
        ],
    };
    ed.install_active_palette(active_pc, &[], &[], 0).unwrap();

    let w_obs = 256;
    assert_eq!(ed.retire_unused_axioms(w_obs - 1, w_obs), (0, 0.0));
    assert_eq!(ed.axiom_library().len(), 4);

    let bits_before = ed.palette_bits();
    let (retired, reclaimed) = ed.retire_unused_axioms(w_obs, w_obs);
    assert_eq!(retired, 1);
    assert!(reclaimed > 0.0);
    let bits_after = ed.palette_bits();
    assert!((bits_before - bits_after - reclaimed).abs() < 1e-11);
    assert_eq!(ed.axiom_library().len(), 3);
    assert!(ed.axiom_library().validate_acyclic().is_ok());
    // m0 (0), m2 (1), m3 (2) survived; active calls in PaletteCircuit remapped 2 -> 1, 3 -> 2.
    let rt_pc = ed.active_palette().expect("active calls remain");
    assert_eq!(
        rt_pc.nodes,
        vec![
            MacroNode::Call { macro_id: 1 },
            MacroNode::Call { macro_id: 2 },
        ]
    );
    assert_eq!(ed.expanded_node_count(1), Some(2));
    assert_eq!(ed.expanded_node_count(2), Some(1));

    let mut out = [0u64; 2];
    ed.step(&[2, 3, 4, 5, 6], &mut out).unwrap();
    // (2+3)+4 = 9, 5*6 = 30 mod 16 = 14.
    assert_eq!(out, [9, 14]);

    // Prune all active calls at tick 256; all remaining entries stay until 256 + 255 and retire at 256 + 256.
    ed.edit(|circ| {
        let n = circ.node_count();
        *circ = Circuit::new(width, 5, 2, WireDelayMode::Combinational);
        Ok(vec![None; n])
    })
    .unwrap();
    assert!(ed.active_palette().is_none());
    assert_eq!(ed.retire_unused_axioms(256 + w_obs - 1, w_obs), (0, 0.0));
    let (retired2, reclaimed2) = ed.retire_unused_axioms(256 + w_obs, w_obs);
    assert_eq!(retired2, 3);
    assert!((bits_after - reclaimed2).abs() < 1e-11);
    assert!(ed.axiom_library().is_empty());
    assert_eq!(ed.palette_bits(), 0.0);
}

#[test]
fn splice_macro_call_motif_registers_calls_preserves_state_and_verifies_parity() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let acc_a = stateful_acc_macro(width, WireDelayMode::Combinational);
    let mut acc_b = stateful_acc_macro(width, WireDelayMode::Combinational);
    acc_b.name = "stateful_acc_b".to_owned();
    let add_c = binary_prim_macro("add_pair", Primitive::Add, width);

    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    let id_a = lib
        .push_verified_level1(acc_a, Some("family_a".to_owned()), 0)
        .unwrap();
    let id_b = lib
        .push_verified_level1(acc_b, Some("family_b".to_owned()), 0)
        .unwrap();
    let id_c = lib
        .push_verified_level1(add_c, Some("family_b".to_owned()), 0)
        .unwrap();

    let base = Circuit::new(width, 4, 2, WireDelayMode::Combinational);
    let mut ed = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
    ed.install_transferred_axiom_library(lib.clone()).unwrap();
    let l0 = ed.active_code_bits_with_tax(econ.split_code_tax);
    assert!((l0 - lib.description_bits_with_tax(econ.split_code_tax).unwrap()).abs() < 1e-11);

    // Reject malformed mappings without mutating state.
    let bad_pc = PaletteCircuit {
        width,
        num_inputs: 4,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes: vec![MacroNode::Call { macro_id: id_a }],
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
    };
    assert!(matches!(
        ed.splice_macro_call_motif(bad_pc.clone(), &[Some(NodeId(0))], None, 64),
        Err(SurgeryError::InvalidNodeMapping)
    ));
    assert!(matches!(
        ed.splice_macro_call_motif(bad_pc.clone(), &[], Some(&[1, 2, 3]), 64),
        Err(SurgeryError::InvalidNodeMapping)
    ));
    assert!(ed.active_palette().is_none());

    // Splice first stateful macro call onto port 0 at tick 64.
    ed.splice_macro_call_motif(bad_pc.clone(), &[], None, 64)
        .unwrap();
    assert_eq!(ed.active_expanded_node_count(), 3);
    assert_eq!(ed.axiom_library().entries[id_a].active_call_count, 1);
    assert_eq!(ed.axiom_library().entries[id_a].last_active_tick, 64);
    assert_eq!(ed.axiom_library().entries[id_a].idle_since_tick, None);
    assert_eq!(ed.axiom_library().entries[id_b].active_call_count, 0);
    assert_eq!(ed.axiom_library().active_distinct_source_families(), 1);
    let pc1 = ed.active_palette().expect("active palette registered");
    assert_eq!(pc1.nodes, vec![MacroNode::Call { macro_id: id_a }]);
    assert!(verify_palette_circuit_disjoint_call_registers(pc1).is_ok());

    let l1 = ed.active_code_bits_with_tax(econ.split_code_tax);
    assert!((ed.palette_code_bits_for(pc1, econ.split_code_tax).unwrap() - l1).abs() < 1e-11);
    let mut ledger = MarginalDebtLedger::new();
    ledger.on_sprout_with_code_bits(ed.circuit(), econ.split_code_tax, &[], l0, l1);
    let sum_debts: f64 = ledger.node_debts.iter().sum();
    assert!((sum_debts - (l1 - l0)).abs() < 1e-11);

    // Accumulate live register state on Call A: 0 -> 2 -> 5 -> 6 (mod 16).
    let mut out = [0u64; 2];
    ed.step(&[2, 0, 0, 0], &mut out).unwrap();
    assert_eq!(out[0], 2);
    ed.step(&[3, 0, 0, 0], &mut out).unwrap();
    assert_eq!(out[0], 5);
    ed.step(&[1, 0, 0, 0], &mut out).unwrap();
    assert_eq!(out[0], 6);
    assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);

    // Second splice: keep Call A alive and compose Call B + Call C onto port 1 at tick 96.
    let mut pc2 = ed.current_palette_circuit_over_library();
    let b_idx = NodeId(pc2.nodes.len() as u32);
    pc2.nodes.push(MacroNode::Call { macro_id: id_b });
    let c_idx = NodeId(pc2.nodes.len() as u32);
    pc2.nodes.push(MacroNode::Call { macro_id: id_c });
    pc2.edges.push(Edge {
        src: SignalSource::BoundaryIn(1),
        dst: SignalSink::NodeIn {
            node: b_idx,
            port: 0,
        },
        hops: 0,
    });
    pc2.edges.push(Edge {
        src: SignalSource::NodeOut {
            node: b_idx,
            port: 0,
        },
        dst: SignalSink::NodeIn {
            node: c_idx,
            port: 0,
        },
        hops: 0,
    });
    pc2.edges.push(Edge {
        src: SignalSource::BoundaryIn(2),
        dst: SignalSink::NodeIn {
            node: c_idx,
            port: 1,
        },
        hops: 0,
    });
    pc2.edges.push(Edge {
        src: SignalSource::NodeOut {
            node: c_idx,
            port: 0,
        },
        dst: SignalSink::BoundaryOut(1),
        hops: 0,
    });
    let old_to_new: Vec<Option<NodeId>> = (0..ed.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    ed.splice_macro_call_motif(pc2, &old_to_new, None, 96)
        .unwrap();
    assert_eq!(ed.active_expanded_node_count(), 7);
    assert_eq!(ed.axiom_library().active_distinct_source_families(), 2);
    assert_eq!(ed.axiom_library().entries[id_a].active_call_count, 1);
    assert_eq!(ed.axiom_library().entries[id_b].active_call_count, 1);
    assert_eq!(ed.axiom_library().entries[id_c].active_call_count, 1);
    assert_eq!(ed.axiom_library().entries[id_b].last_active_tick, 96);

    let rt_pc2 = ed.active_palette().expect("multi-call palette active");
    assert!(verify_palette_circuit_disjoint_call_registers(rt_pc2).is_ok());
    // Call A preserved register=6; Call B starts at 0.
    ed.step(&[4, 2, 5, 0], &mut out).unwrap();
    assert_eq!(out, [10, 7]);
    ed.step(&[1, 3, 2, 0], &mut out).unwrap();
    assert_eq!(out, [11, 7]);
    assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);

    // Subsequent Level-0 primitive edit preserves all three MacroNode::Calls via remap_palette_preserving_transfer.
    let mut post_out = [0u64; 2];
    ed.edit(|circ| {
        let n = circ.node_count();
        let tap = circ.add_node(Primitive::Eqz);
        circ.connect(
            SignalSource::BoundaryIn(3),
            SignalSink::NodeIn { node: tap, port: 0 },
        );
        let mut map: Vec<Option<NodeId>> = (0..n).map(|i| Some(NodeId(i as u32))).collect();
        let _ = tap;
        let _ = &mut map;
        Ok(map)
    })
    .unwrap();
    assert_eq!(ed.axiom_library().active_distinct_source_families(), 2);
    assert_eq!(ed.active_palette().unwrap().nodes.len(), 4);
    ed.step(&[2, 1, 1, 0], &mut post_out).unwrap();
    assert_eq!(post_out, [13, 7]);
    assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);
}
