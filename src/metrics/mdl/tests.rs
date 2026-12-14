use super::*;

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

    fn stateful_increment_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        // y[t] = Delay(x[t-1]) + x[t] (1 private Delay register per call site).
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_inc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    fn comb_add1_macro(width: Width) -> MacroDef {
        let mut body = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "comb_add".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    #[test]
    fn palette_description_bits_zero_diff_on_empty_and_level1_and_witness_serde() {
        let empty = Palette::new();
        assert_eq!(
            empty.description_bits(true).unwrap().to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(
            empty.description_bits(false).unwrap().to_bits(),
            0.0f64.to_bits()
        );

        let m0 = stateful_increment_macro(Width::BITS_2, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(Width::BITS_2);
        let defs = vec![m0.clone(), m1.clone()];
        let pal = Palette::from_level1_defs(&defs);
        assert_eq!(pal.max_reuse_depth().unwrap(), 1);
        for split_tax in [false, true] {
            let expected = palette_description_bits(&defs, split_tax);
            let actual = pal.description_bits(split_tax).unwrap();
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "Level-1 palette must have exact 0.0-bit diff"
            );
        }

        // Serde compatibility with M4b witness JSON (`m4b_f0f7c250777c612d`).
        let witness_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/evidence/m4b/reusable_axiom_m4b_witness.json"
        );
        let raw = std::fs::read_to_string(witness_path).expect("read M4b witness JSON");
        let val: serde_json::Value = serde_json::from_str(&raw).expect("parse witness JSON");
        let pc_val = val
            .get("promoted_palette_circuit")
            .expect("witness promoted_palette_circuit field");
        let pc_from_witness: PaletteCircuit =
            serde_json::from_value(pc_val.clone()).expect("deserialize PaletteCircuit");
        let pal_val = pc_val
            .get("palette")
            .expect("witness palette field")
            .clone();
        let defs_from_witness: Vec<MacroDef> =
            serde_json::from_value(pal_val.clone()).expect("deserialize MacroDef array");
        assert_eq!(pc_from_witness.palette, defs_from_witness);
        let entries_from_witness: Vec<PaletteEntry> =
            serde_json::from_value(pal_val).expect("deserialize PaletteEntry array");
        assert_eq!(defs_from_witness.len(), 1);
        assert_eq!(defs_from_witness[0].name, "m4b_f0f7c250777c612d");
        assert_eq!(entries_from_witness.len(), 1);
        assert!(entries_from_witness[0].hierarchical_body.is_none());
        assert_eq!(entries_from_witness[0].reuse_depth, 1);

        let witness_pal = Palette {
            entries: entries_from_witness,
        };
        witness_pal.validate_acyclic().unwrap();
        assert_eq!(
            witness_pal.description_bits(true).unwrap().to_bits(),
            palette_description_bits(&defs_from_witness, true).to_bits()
        );
        let round_trip_json = serde_json::to_string(&witness_pal).unwrap();
        let decoded_pal: Palette = serde_json::from_str(&round_trip_json).unwrap();
        assert_eq!(decoded_pal, witness_pal);
    }

    #[test]
    fn level2_hierarchical_macro_expansion_reuse_depth_and_cycle_rejection() {
        let w = Width::BITS_2;
        let m0 = stateful_increment_macro(w, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(w);
        let mut pal = Palette::new();
        let id0 = pal.push_level1(m0).unwrap();
        let id1 = pal.push_level1(m1).unwrap();
        assert_eq!(id0, 0);
        assert_eq!(id1, 1);

        // Level-2 macro calling `m0` twice in parallel and combining outputs via `m1`.
        let nodes = vec![
            MacroNode::Call { macro_id: id0 },
            MacroNode::Call { macro_id: id0 },
            MacroNode::Call { macro_id: id1 },
        ];
        let edges = vec![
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
        ];
        let id2 = pal
            .push_hierarchical(
                "level2_pair_sum",
                w,
                2,
                1,
                WireDelayMode::Combinational,
                nodes,
                edges,
            )
            .unwrap();
        assert_eq!(id2, 2);
        assert_eq!(pal.reuse_depth(id0).unwrap(), 1);
        assert_eq!(pal.reuse_depth(id2).unwrap(), 2);
        assert_eq!(pal.max_reuse_depth().unwrap(), 2);
        pal.validate_acyclic().unwrap();

        let expanded = pal.expand_macro_to_level0(id2).unwrap();
        assert_eq!(expanded.delay_count(), 2);
        assert_eq!(expanded.node_count(), 3 + 3 + 1);
        assert!(pal.description_bits(true).unwrap().is_finite());

        // Verify disjoint private internal registers across both calls to `m0`.
        let compiled_l2 = expanded.compile().unwrap();
        assert_eq!(compiled_l2.total_registers(), 2);
        let mut state_l2 = crate::substrate::ScalarState::new(&compiled_l2);
        let mut out_l2 = [0u64; 1];
        state_l2.step(&compiled_l2, &[1, 3], &mut out_l2).unwrap();
        assert_eq!(out_l2, [0]); // (0+1) + (0+3) = 4 mod 4 = 0
        assert_eq!(state_l2.registers(), &[1, 3]);
        state_l2.step(&compiled_l2, &[2, 0], &mut out_l2).unwrap();
        assert_eq!(out_l2, [2]); // (1+2) + (3+0) = 6 mod 4 = 2
        assert_eq!(state_l2.registers(), &[2, 0]);

        // Forward reference `callee_id >= caller_id` must be rejected.
        let bad_res = pal.push_hierarchical(
            "bad_forward",
            w,
            1,
            1,
            WireDelayMode::Combinational,
            vec![MacroNode::Call { macro_id: 3 }],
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
                    src: SignalSource::NodeOut {
                        node: NodeId(0),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        );
        assert!(matches!(
            bad_res,
            Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: 3,
                callee_id: 3
            })
        ));

        // Direct cycle mutated into existing palette entry must be rejected by validate_acyclic and expand.
        let mut cyclic_pal = pal.clone();
        cyclic_pal.entries[0].hierarchical_body = Some(HierarchicalMacroBody {
            nodes: vec![MacroNode::Call { macro_id: 2 }],
            edges: vec![],
        });
        assert!(matches!(
            cyclic_pal.validate_acyclic(),
            Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: 0,
                callee_id: 2
            })
        ));
        assert!(matches!(
            cyclic_pal.expand_macro_to_level0(2),
            Err(PaletteMdlError::CyclicMacroDependency { .. })
        ));
    }

    #[test]
    fn axiom_library_w_obs_retirement_boundary_and_level2_blocker() {
        let w = Width::BITS_2;
        let m0 = stateful_increment_macro(w, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(w);
        let w_obs = 256u64;

        let mut lib = AxiomLibrary::new(true);
        let id0 = lib
            .push_verified_level1(m0, Some("fam_a".to_owned()), 0)
            .unwrap();
        let id1 = lib
            .push_verified_level1(m1, Some("fam_b".to_owned()), 0)
            .unwrap();
        let _id2 = lib
            .push_verified_hierarchical(
                "l2_call",
                w,
                1,
                1,
                WireDelayMode::Combinational,
                vec![MacroNode::Call { macro_id: id0 }],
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
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
                Some("fam_ab".to_owned()),
                0,
            )
            .unwrap();
        assert_eq!(lib.len(), 3);
        assert_eq!(lib.distinct_source_families(), 3);

        // Keep `id2` active while `id0` and `id1` have active_call_count == 0.
        lib.record_call_usage(&[0, 0, 1], 10);
        // At w_obs - 1 = 255: `id1` (last_active_tick=0) must survive (`255 - 0 < 256`).
        let (ret_255, bits_255) = lib.retire_unused_axioms(w_obs - 1, w_obs);
        assert_eq!(ret_255, 0);
        assert_eq!(bits_255, 0.0);
        assert_eq!(lib.len(), 3);

        // At w_obs = 256: `id1` retires, while `id0` stays alive because `id2` (active) depends on `id0`!
        let l_before = lib.description_bits().unwrap();
        let (ret_256, bits_256, remap) =
            lib.retire_unused_axioms_with_remapping(w_obs, w_obs, true);
        let l_after = lib.description_bits().unwrap();
        assert_eq!(ret_256, 1);
        assert!((bits_256 - (l_before - l_after)).abs() <= 1e-12);
        assert_eq!(remap, vec![Some(0), None, Some(1)]);
        assert_eq!(lib.len(), 2);
        assert_eq!(lib.entries[1].def.name, "l2_call");
        assert_eq!(
            lib.entries[1].hierarchical_body.as_ref().unwrap().nodes[0],
            MacroNode::Call { macro_id: 0 }
        );
        lib.validate_acyclic().unwrap();
        assert_eq!(id1, 1);

        // Now mark `id2` inactive at tick 256 (last_active_tick was 10 for both id0 and id2).
        lib.record_call_usage(&[0, 0], 256);
        // At tick 10 + w_obs - 1 = 265: both survive.
        let (ret_265, _) = lib.retire_unused_axioms(10 + w_obs - 1, w_obs);
        assert_eq!(ret_265, 0);
        // At tick 10 + w_obs = 266: `id2` retires first, unblocking `id0` which retires too -> exact full L(palette) reclaimed!
        let l_before_all = lib.description_bits().unwrap();
        let (ret_266, bits_266) = lib.retire_unused_axioms(10 + w_obs, w_obs);
        assert_eq!(ret_266, 2);
        assert!((bits_266 - l_before_all).abs() <= 1e-12);
        assert!(lib.is_empty());
        assert_eq!(lib.description_bits().unwrap(), 0.0);
    }

    #[test]
    fn active_distinct_source_families_counts_transitive_hierarchical_callees() {
        let width = Width::BITS_2;
        let mut lib = AxiomLibrary::new(true);
        let mut unary = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d = unary.add_node(Primitive::delay_zero());
        unary.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        unary.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let id_a = lib
            .push_verified_level1(
                MacroDef {
                    name: "src_a_fn".to_owned(),
                    input_arity: 1,
                    output_arity: 1,
                    wire_delay: WireDelayMode::Combinational,
                    body: unary.clone(),
                },
                Some("family_a".to_owned()),
                0,
            )
            .unwrap();
        let id_b = lib
            .push_verified_level1(
                MacroDef {
                    name: "src_b_fn".to_owned(),
                    input_arity: 1,
                    output_arity: 1,
                    wire_delay: WireDelayMode::Combinational,
                    body: unary,
                },
                Some("family_b".to_owned()),
                0,
            )
            .unwrap();
        let id_l2 = lib
            .push_verified_hierarchical(
                "l2_composed",
                width,
                2,
                1,
                WireDelayMode::Combinational,
                vec![
                    MacroNode::Call { macro_id: id_a },
                    MacroNode::Call { macro_id: id_b },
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
                None,
                0,
            )
            .unwrap();
        assert_eq!(id_l2, 2);
        assert_eq!(lib.active_distinct_source_families(), 0);
        lib.record_call_usage(&[0, 0, 2], 10);
        assert_eq!(lib.active_distinct_source_families(), 2);
        lib.record_call_usage(&[0, 0, 0], 20);
        assert_eq!(lib.active_distinct_source_families(), 0);
    }

    #[test]
    fn w2_heterogeneous_circuit_code_bits_allocation_and_external_mdl() {
        let w2 = Width::BITS_2;
        let w8 = Width::new(8).unwrap();

        // Heterogeneous circuit: In(0): w2, In(1): w8 -> Out(0): w2, Out(1): w8.
        let mut het =
            Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
        let d2 = het.add_node_with_width(Primitive::Delay { init: 1 }, w2);
        let t2 = het.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
        let add2 = het.add_node_with_width(Primitive::Add, w2);
        let ext8 = het.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
        let sp2 = het.add_node_with_width(Primitive::Split, w2);
        let sp8 = het.add_node_with_width(Primitive::Split, w8);
        het.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        het.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: sp8, port: 0 },
        );
        het.connect(
            SignalSource::NodeOut { node: sp8, port: 0 },
            SignalSink::NodeIn { node: t2, port: 0 },
        );
        het.connect(
            SignalSource::NodeOut { node: sp8, port: 1 },
            SignalSink::BoundaryOut(1),
        );
        het.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn {
                node: add2,
                port: 0,
            },
        );
        het.connect(
            SignalSource::NodeOut { node: t2, port: 0 },
            SignalSink::NodeIn {
                node: add2,
                port: 1,
            },
        );
        het.connect(
            SignalSource::NodeOut {
                node: add2,
                port: 0,
            },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        het.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        het.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn {
                node: ext8,
                port: 0,
            },
        );
        // Disconnect direct sp8.1 -> BoundaryOut(1) and route through ext8 for an Ext node check:
        het.disconnect(
            SignalSource::NodeOut { node: sp8, port: 1 },
            SignalSink::BoundaryOut(1),
        );
        let add8 = het.add_node_with_width(Primitive::Add, w8);
        het.connect(
            SignalSource::NodeOut { node: sp8, port: 1 },
            SignalSink::NodeIn {
                node: add8,
                port: 0,
            },
        );
        het.connect(
            SignalSource::NodeOut {
                node: ext8,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add8,
                port: 1,
            },
        );
        het.connect(
            SignalSource::NodeOut {
                node: add8,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );
        assert!(het.compile().is_ok());

        // Debt allocation must sum identically to circuit_code_bits_with_tax.
        let total = circuit_code_bits_with_tax(&het, 0, true);
        let alloc = allocate_circuit_description_bits(&het, 0, true);
        assert_eq!(alloc.unowned_bits, 0.0);
        let sum_debts: f64 = alloc.node_debts.iter().sum();
        assert!((sum_debts - total).abs() <= 1e-12);

        // ExternalStreamMdlScorer: identical canonical stream across het vs uniform w8 arm.
        let mut hom = Circuit::new(w8, 2, 2, WireDelayMode::Combinational);
        let hd = hom.add_node(Primitive::Delay { init: 1 });
        hom.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: hd, port: 0 },
        );
        hom.connect(
            SignalSource::NodeOut { node: hd, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        hom.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));

        let obs_ch0 = [1u64, 2, 3, 0, 1, 2, 3, 0];
        let obs_ch1 = [10u64, 20, 30, 40, 50, 60, 70, 80];
        let pred_ch0 = [1u64, 2, 0, 0, 1, 2, 3, 0];
        let pred_ch1 = [10u64, 20, 30, 40, 50, 61, 70, 80];

        let mut scorer_het = ExternalStreamMdlScorer::new(vec![w2, w8]);
        scorer_het
            .observe_traces(&[&pred_ch0, &pred_ch1], &[&obs_ch0, &obs_ch1])
            .unwrap();
        let bd_het = scorer_het.breakdown(&het, 0.0, 0, true);

        let mut scorer_hom = ExternalStreamMdlScorer::new(vec![w2, w8]);
        for t in 0..obs_ch0.len() {
            scorer_hom
                .observe_tick(&[pred_ch0[t], pred_ch1[t]], &[obs_ch0[t], obs_ch1[t]])
                .unwrap();
        }
        let bd_hom = scorer_hom.breakdown(&hom, 0.0, 0, true);

        assert_eq!(bd_het.l_data_ext_bits, bd_hom.l_data_ext_bits);
        assert!(bd_het.width_tag_and_conv_bits > 0.0);
        assert_eq!(bd_het.trunc_ext_nodes, 2);
        assert!(
            (bd_het.l_total_ext_bits - (bd_het.l_struct_bits + bd_het.l_data_ext_bits)).abs()
                < 1e-12
        );
        assert_eq!(bd_hom.width_tag_and_conv_bits, 0.0);
        assert_eq!(bd_hom.trunc_ext_nodes, 0);

        // Ring-fragment TRUNC lifting rejects Trunc, Ext, and heterogeneous circuits.
        assert!(matches!(
            lift_ring_fragment_trunc(&het, Width::BITS_1),
            Err(TruncLiftError::NonRingPrimitive { .. })
        ));
        let mut het_ring_only =
            Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
        het_ring_only.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        het_ring_only.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
        assert!(matches!(
            lift_ring_fragment_trunc(&het_ring_only, Width::BITS_1),
            Err(TruncLiftError::InvalidStructure(_))
        ));
    }
}
