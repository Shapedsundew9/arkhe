//! Milestone M5 Phase 3 tests: ring-fragment `TRUNC` theorem lifting ($k' \to k$, $k < k'$),
//! zero-resaturation certificate verification, adversarial rejections (`adv_trunc_1..adv_trunc_6`),
//! and cross-width transfer harness parity & `SourceAccountingAudit`.

use arkhe::harness::t4_tasks::T4Regime;
use arkhe::harness::trunc_transfer::{
    hoist_trunc_sources, run_trunc_transfer_case, summarize_trunc_transfer, trunc_transfer_tasks,
};
use arkhe::metrics::mdl::{
    AxiomEntry, AxiomLibrary, MacroDef, MacroNode, PaletteEntry, TruncLiftError,
    is_ring_fragment_primitive, lift_axiom_entry_in_library_trunc, lift_axiom_entry_trunc,
    lift_macro_def_trunc, lift_palette_entry_trunc, lift_ring_fragment_trunc,
};
use arkhe::rng::SeedBank;
use arkhe::structural::proof_checker::{
    CertTruncLiftError, ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget,
    ProofOutcome, certify_and_seal_equivalence, certify_and_seal_equivalence_with_isomorphism,
    check_equivalence_certificate, lift_axiom_library_trunc, lift_equivalence_certificate_trunc,
    verify_axiom_library,
};
use arkhe::structural::{ArkheLearner, EconomyConfig, GrowthConfig};
use arkhe::substrate::{
    Circuit, Edge, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

fn w(bits: u8) -> Width {
    Width::new(bits).expect("valid width")
}

/// Combinational ring circuit: `out = (in0 + in1) * (in0 - in1)` using `SPLIT`, `ADD`, `SUB`, `MUL`.
fn build_ring_comb_circuit(width: Width, swap_mul_inputs: bool) -> Circuit {
    let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let s0 = c.add_node(Primitive::Split);
    let s1 = c.add_node(Primitive::Split);
    let add = c.add_node(Primitive::Add);
    let sub = c.add_node(Primitive::Sub);
    let mul = c.add_node(Primitive::Mul);

    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: s1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 1 },
        SignalSink::NodeIn { node: sub, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    if swap_mul_inputs {
        c.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: mul, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: mul, port: 1 },
        );
    } else {
        c.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: mul, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: mul, port: 1 },
        );
    }
    c.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

/// Single-register stateful ring circuit for `ProvenSequential` verification across $k' \in \{4, 8\}$:
/// `out(t) = DELAY(init)(in0) + in0` (with `swap_add` permuting the `Add` inputs).
fn build_single_reg_stateful_circuit(width: Width, init: u64, swap_add: bool) -> Circuit {
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let s0 = c.add_node(Primitive::Split);
    let d0 = c.add_node(Primitive::Delay { init });
    let add = c.add_node(Primitive::Add);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    if swap_add {
        c.connect(
            SignalSource::NodeOut { node: s0, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
    } else {
        c.connect(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::NodeIn { node: add, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: s0, port: 1 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
    }
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

/// Stateful ring circuit with non-zero `DELAY { init }`:
/// `out(t) = (DELAY(init_a)(in0) * DELAY(init_b)(in0)) + in0` (`permute_delays` swaps `d0`/`d1` indices for isomorphism).
fn build_ring_stateful_circuit(
    width: Width,
    init_a: u64,
    init_b: u64,
    wire_delay: WireDelayMode,
    permute_delays: bool,
) -> Circuit {
    let mut c = Circuit::new(width, 1, 1, wire_delay);
    let s0 = c.add_node(Primitive::Split);
    let s1 = c.add_node(Primitive::Split);
    let (d0, d1) = if permute_delays {
        let d1 = c.add_node(Primitive::Delay { init: init_b });
        let d0 = c.add_node(Primitive::Delay { init: init_a });
        (d0, d1)
    } else {
        let d0 = c.add_node(Primitive::Delay { init: init_a });
        let d1 = c.add_node(Primitive::Delay { init: init_b });
        (d0, d1)
    };
    let mul = c.add_node(Primitive::Mul);
    let add = c.add_node(Primitive::Add);

    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: d0, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 1 },
        SignalSink::NodeIn { node: s1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn { node: mul, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: mul, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

fn build_eqz_circuit(width: Width) -> Circuit {
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let eqz = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eqz, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

#[test]
fn positive_ring_lifts_homomorphism_and_certificates_across_all_width_pairs() {
    let width_pairs = [(4u8, 1u8), (4, 2), (8, 1), (8, 2), (8, 4)];
    let budget = ProofBudget::default();

    for &(src_bits, dst_bits) in &width_pairs {
        let src_w = w(src_bits);
        let dst_w = w(dst_bits);
        let dst_mask = dst_w.mask();

        // 1. Combinational ring circuit lift + rollout homomorphism + certificate lift.
        let src_comb_lhs = build_ring_comb_circuit(src_w, false);
        let src_comb_rhs = build_ring_comb_circuit(src_w, true);
        let dst_comb_lhs = lift_ring_fragment_trunc(&src_comb_lhs, dst_w)
            .expect("combinational ring circuit must lift");

        let c_src = src_comb_lhs.compile().unwrap();
        let c_dst = dst_comb_lhs.compile().unwrap();
        let mut s_src = ScalarState::new(&c_src);
        let mut s_dst = ScalarState::new(&c_dst);
        let mut out_src = [0u64; 1];
        let mut out_dst = [0u64; 1];
        for tick in 0..32u64 {
            let x0 = src_w.normalize(tick.wrapping_mul(37).wrapping_add(5));
            let x1 = src_w.normalize(tick.wrapping_mul(19).wrapping_add(11));
            s_src.step(&c_src, &[x0, x1], &mut out_src).unwrap();
            s_dst
                .step(&c_dst, &[x0 & dst_mask, x1 & dst_mask], &mut out_dst)
                .unwrap();
            assert_eq!(
                out_src[0] & dst_mask,
                out_dst[0],
                "combinational homomorphism failed for {src_bits}->{dst_bits} at tick {tick}"
            );
        }

        let comb_cert = certify_and_seal_equivalence(
            src_w,
            WireDelayMode::Combinational,
            src_comb_lhs,
            src_comb_rhs,
            PortBijectionSpec {
                in_perm_rhs_to_lhs: vec![0, 1],
                out_perm_rhs_to_lhs: vec![0],
            },
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            budget,
        )
        .expect("seal combinational cert");
        assert!(comb_cert.outcome.is_proven());
        let lifted_comb_cert = lift_equivalence_certificate_trunc(&comb_cert, dst_w, budget)
            .expect("lift combinational cert");
        let (recheck, _, _, _) = check_equivalence_certificate(&lifted_comb_cert, budget);
        assert!(recheck.is_proven());

        // 2. Stateful DELAY circuit with non-zero init > dst.mask(), Combinational & TicksPerHop,
        //    multi-tick homomorphism, ProvenSequential, and ProvenIsomorphic certificate lifting.
        let init_a = src_w.normalize(0xAB); // 11 at k'=4 (>1, >3), 171 at k'=8 (>1, >3, >15)
        let init_b = src_w.normalize(0x57);
        for mode in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
            let src_seq_lhs = build_ring_stateful_circuit(src_w, init_a, init_b, mode, false);
            let src_seq_rhs = build_ring_stateful_circuit(src_w, init_a, init_b, mode, true);
            let dst_seq_lhs =
                lift_ring_fragment_trunc(&src_seq_lhs, dst_w).expect("stateful ring circuit lift");

            // Check masked DELAY inits in lifted circuit.
            for &prim in dst_seq_lhs.nodes() {
                if let Primitive::Delay { init } = prim {
                    assert!(init <= dst_mask);
                    assert!(init == (init_a & dst_mask) || init == (init_b & dst_mask));
                }
            }

            // Multi-tick rollout homomorphism check (outputs & registers mod 2^k).
            let cs = src_seq_lhs.compile().unwrap();
            let cd = dst_seq_lhs.compile().unwrap();
            let mut ss = ScalarState::new(&cs);
            let mut sd = ScalarState::new(&cd);
            let mut os = [0u64; 1];
            let mut od = [0u64; 1];
            for tick in 0..64u64 {
                let x = src_w.normalize(tick.wrapping_mul(53).wrapping_add(7));
                ss.step(&cs, &[x], &mut os).unwrap();
                sd.step(&cd, &[x & dst_mask], &mut od).unwrap();
                assert_eq!(
                    os[0] & dst_mask,
                    od[0],
                    "stateful homomorphism failed ({mode:?}, {src_bits}->{dst_bits}, tick={tick})"
                );
                for (r_src, r_dst) in ss.registers().iter().zip(sd.registers().iter()) {
                    assert_eq!(r_src & dst_mask, *r_dst);
                }
            }

            // ProvenSequential certificate lift (1-register ring circuit, non-zero reset + live_pairs).
            let seq_1r_lhs = build_single_reg_stateful_circuit(src_w, init_a, false);
            let seq_1r_rhs = build_single_reg_stateful_circuit(src_w, init_a, true);
            let c1r = seq_1r_lhs.compile().unwrap();
            let live_1r = vec![src_w.normalize(0x2D)];
            let seq_cert = certify_and_seal_equivalence(
                src_w,
                WireDelayMode::Combinational,
                seq_1r_lhs,
                seq_1r_rhs,
                PortBijectionSpec {
                    in_perm_rhs_to_lhs: vec![0],
                    out_perm_rhs_to_lhs: vec![0],
                },
                ExplicitStateRelation {
                    lhs_reset_regs: ScalarState::new(&c1r).registers().to_vec(),
                    rhs_reset_regs: ScalarState::new(&c1r).registers().to_vec(),
                    live_pairs: vec![LiveStatePairSpec {
                        instance_index: 0,
                        lhs_live_regs: live_1r.clone(),
                        rhs_live_regs: live_1r,
                    }],
                },
                true,
                budget,
            )
            .expect("seal sequential cert");
            assert!(matches!(
                seq_cert.outcome,
                ProofOutcome::ProvenSequential { .. }
            ));
            let lifted_seq_cert = lift_equivalence_certificate_trunc(&seq_cert, dst_w, budget)
                .expect("lift sequential cert");
            let (recheck_seq, _, _, _) = check_equivalence_certificate(&lifted_seq_cert, budget);
            assert!(recheck_seq.is_proven());

            // ProvenIsomorphic certificate lift (preserving non-trivial node_perm_rhs_to_lhs across Combinational & TicksPerHop).
            let cr = src_seq_rhs.compile().unwrap();
            let src_regs = cs.total_registers();
            let mut live_lhs = vec![0u64; src_regs];
            for (idx, slot) in live_lhs.iter_mut().enumerate() {
                *slot = src_w.normalize((idx as u64 + 3) * 17);
            }
            let mut live_rhs = live_lhs.clone();
            // When Delay nodes 2 and 3 are swapped in src_seq_rhs, their first two explicit Delay registers swap.
            live_rhs.swap(0, 1);
            let iso_cert = certify_and_seal_equivalence_with_isomorphism(
                src_w,
                mode,
                src_seq_lhs,
                src_seq_rhs,
                PortBijectionSpec {
                    in_perm_rhs_to_lhs: vec![0],
                    out_perm_rhs_to_lhs: vec![0],
                },
                ExplicitStateRelation {
                    lhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
                    rhs_reset_regs: ScalarState::new(&cr).registers().to_vec(),
                    live_pairs: vec![LiveStatePairSpec {
                        instance_index: 0,
                        lhs_live_regs: live_lhs,
                        rhs_live_regs: live_rhs,
                    }],
                },
                true,
                budget,
                true,
                None,
            )
            .expect("seal isomorphic cert");
            assert!(matches!(
                iso_cert.outcome,
                ProofOutcome::ProvenIsomorphic { .. }
            ));
            assert!(iso_cert.node_perm_rhs_to_lhs.is_some());
            let lifted_iso_cert = lift_equivalence_certificate_trunc(&iso_cert, dst_w, budget)
                .expect("lift isomorphic cert");
            assert!(matches!(
                lifted_iso_cert.outcome,
                ProofOutcome::ProvenIsomorphic { .. }
            ));
            let (recheck_iso, _, _, _) = check_equivalence_certificate(&lifted_iso_cert, budget);
            assert!(recheck_iso.is_proven());
        }
    }
}

#[test]
fn positive_level2_hierarchical_library_lift_filters_non_ring_and_verifies_zero_resat() {
    let budget = ProofBudget::default();
    for &(src_bits, dst_bits) in &[(4u8, 1u8), (4, 2), (8, 1), (8, 2), (8, 4)] {
        let src_w = w(src_bits);
        let dst_w = w(dst_bits);

        // Build Level-1 ring macro m0: Delay(init_nonzero) + in0
        let mut m0_body = Circuit::new(src_w, 1, 1, WireDelayMode::Combinational);
        let s0 = m0_body.add_node(Primitive::Split);
        let d0 = m0_body.add_node(Primitive::Delay { init: 0x2D });
        let a0 = m0_body.add_node(Primitive::Add);
        m0_body
            .connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: s0, port: 0 },
            )
            .connect(
                SignalSource::NodeOut { node: s0, port: 0 },
                SignalSink::NodeIn { node: d0, port: 0 },
            )
            .connect(
                SignalSource::NodeOut { node: d0, port: 0 },
                SignalSink::NodeIn { node: a0, port: 0 },
            )
            .connect(
                SignalSource::NodeOut { node: s0, port: 1 },
                SignalSink::NodeIn { node: a0, port: 1 },
            )
            .connect(
                SignalSource::NodeOut { node: a0, port: 0 },
                SignalSink::BoundaryOut(0),
            );
        let m0 = MacroDef {
            name: "ring_delay_add".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: m0_body,
        };

        // Build Level-1 non-ring macro m1 (Eqz): MUST be rejected!
        let m1 = MacroDef {
            name: "eqz_non_ring".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: build_eqz_circuit(src_w),
        };

        // Build Level-1 ring macro m2: in0 * in1
        let mut m2_body = Circuit::new(src_w, 2, 1, WireDelayMode::Combinational);
        let mul = m2_body.add_node(Primitive::Mul);
        m2_body
            .connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: mul, port: 0 },
            )
            .connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: mul, port: 1 },
            )
            .connect(
                SignalSource::NodeOut { node: mul, port: 0 },
                SignalSink::BoundaryOut(0),
            );
        let m2 = MacroDef {
            name: "ring_mul".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: m2_body,
        };

        // Build hierarchical palette with:
        // 0: m0 (ring)
        // 1: m1 (eqz - rejected)
        // 2: m2 (ring)
        // 3: l2_ring (calls 0 and 2 -> survives with remapped calls 0 and 1, reuse_depth = 2)
        // 4: l2_tainted (calls 0 and 1 -> rejected transitively!)
        let mut palette = arkhe::metrics::mdl::Palette::new();
        let id0 = palette.push_level1(m0).unwrap();
        let id1 = palette.push_level1(m1).unwrap();
        let id2 = palette.push_level1(m2).unwrap();
        let id3 = palette
            .push_hierarchical(
                "l2_ring_composite",
                src_w,
                2,
                1,
                WireDelayMode::Combinational,
                vec![
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Call { macro_id: id2 },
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
                        src: SignalSource::BoundaryIn(1),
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
            )
            .unwrap();
        let id4 = palette
            .push_hierarchical(
                "l2_tainted_composite",
                src_w,
                1,
                1,
                WireDelayMode::Combinational,
                vec![
                    MacroNode::Call { macro_id: id0 },
                    MacroNode::Call { macro_id: id1 },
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
                        src: SignalSource::NodeOut {
                            node: NodeId(1),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
            )
            .unwrap();

        let mut lib = AxiomLibrary::new(true);
        for (idx, pe) in palette.entries.into_iter().enumerate() {
            lib.entries.push(AxiomEntry {
                expanded_node_count: pe.def.body.node_count(),
                def: pe.def,
                hierarchical_body: pe.hierarchical_body,
                reuse_depth: pe.reuse_depth,
                source_family: Some(format!("fam_{idx}")),
                last_active_tick: 10,
                idle_since_tick: Some(10),
                active_call_count: 0,
            });
        }
        let src_certs = verify_axiom_library(&lib, budget).expect("verify source axiom library");
        let lifted = lift_axiom_library_trunc(&lib, &src_certs, dst_w, budget)
            .expect("lift mixed ring+eqz library");

        assert_eq!(lifted.egraph_resaturation_steps, 0);
        assert_eq!(lifted.counters.trunc_lifts_attempted, 5);
        assert_eq!(lifted.counters.trunc_lifts_rejected_non_ring, 2);
        assert_eq!(lifted.counters.trunc_lifts_verified, 3);
        assert_eq!(lifted.id_map, vec![Some(0), None, Some(1), Some(2), None]);
        assert_eq!(lifted.library.len(), 3);
        assert_eq!(lifted.library.max_reuse_depth(), 2);

        let l2_entry = &lifted.library.entries[2];
        assert_eq!(l2_entry.def.name, "l2_ring_composite");
        assert_eq!(l2_entry.reuse_depth, 2);
        assert_eq!(
            l2_entry.expanded_node_count,
            lib.entries[id3].expanded_node_count
        );
        assert_eq!(l2_entry.source_family.as_deref(), Some("fam_3"));
        let hb = l2_entry.hierarchical_body.as_ref().unwrap();
        assert_eq!(
            hb.nodes,
            vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Call { macro_id: 1 },
            ]
        );
        // Verify remapped Level-2 entry expands & checks cleanly with ArkheLearner at dst_w.
        verify_axiom_library(&lifted.library, budget).expect("re-verify lifted library");
        let transferred = lifted.library.clone_for_transfer(None);
        let learner = ArkheLearner::new_with_transferred_palette(
            dst_w,
            2,
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig {
                palette_transfer_enabled: true,
                ..GrowthConfig::default()
            },
            SeedBank::new(1),
            transferred,
        )
        .expect("install lifted Level-2 library onto target ArkheLearner");
        assert_eq!(learner.editable().atomic_vs_expanded_mismatches(), 0);
        let _ = id4;
    }
}

#[test]
fn adv_trunc_1_direct_eqz_in_level1_macro_rejected() {
    let w4 = w(4);
    let w2 = w(2);
    let eqz_c = build_eqz_circuit(w4);

    assert!(matches!(
        lift_ring_fragment_trunc(&eqz_c, w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ));

    let def = MacroDef {
        name: "eqz_l1".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: eqz_c.clone(),
    };
    assert!(matches!(
        lift_macro_def_trunc(&def, w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ));
    assert!(matches!(
        lift_palette_entry_trunc(&PaletteEntry::level1(def.clone()), w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ));
    assert!(matches!(
        lift_axiom_entry_trunc(&AxiomEntry::from_level1(def, None, 0), w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ));

    let cert = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        eqz_c.clone(),
        eqz_c,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        lift_equivalence_certificate_trunc(&cert, w2, ProofBudget::default()),
        Err(CertTruncLiftError::RingLift(
            TruncLiftError::NonRingPrimitive {
                primitive: Primitive::Eqz,
                ..
            }
        ))
    ));
}

#[test]
fn adv_trunc_2_invalid_width_direction_and_non_ring_guard_rejected() {
    assert!(is_ring_fragment_primitive(Primitive::Add));
    assert!(is_ring_fragment_primitive(Primitive::Sub));
    assert!(is_ring_fragment_primitive(Primitive::Mul));
    assert!(is_ring_fragment_primitive(Primitive::Delay { init: 0 }));
    assert!(is_ring_fragment_primitive(Primitive::Split));
    assert!(!is_ring_fragment_primitive(Primitive::Eqz));

    let w2 = w(2);
    let w4 = w(4);
    let w8 = w(8);
    let c4 = build_ring_comb_circuit(w4, false);
    assert!(matches!(
        lift_ring_fragment_trunc(&c4, w4),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ));
    assert!(matches!(
        lift_ring_fragment_trunc(&c4, w8),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ));

    let cert4 = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        lift_equivalence_certificate_trunc(&cert4, w4, ProofBudget::default()),
        Err(CertTruncLiftError::InvalidWidthDirection { .. })
    ));
    assert!(matches!(
        lift_equivalence_certificate_trunc(&cert4, w8, ProofBudget::default()),
        Err(CertTruncLiftError::InvalidWidthDirection { .. })
    ));

    let c2 = build_ring_comb_circuit(w2, false);
    assert!(matches!(
        lift_ring_fragment_trunc(&c2, w4),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ));
}

#[test]
fn adv_trunc_3_level2_transitive_eqz_rejected() {
    let w4 = w(4);
    let w2 = w(2);
    let budget = ProofBudget::default();

    let mut palette = arkhe::metrics::mdl::Palette::new();
    let eqz_id = palette
        .push_level1(MacroDef {
            name: "callee_eqz".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: build_eqz_circuit(w4),
        })
        .unwrap();

    // Top-level hierarchical_body uses ONLY Primitive::Add + Call(callee_eqz).
    let l2_id = palette
        .push_hierarchical(
            "caller_ring_shell_calling_eqz",
            w4,
            2,
            1,
            WireDelayMode::Combinational,
            vec![
                MacroNode::Call { macro_id: eqz_id },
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
                    src: SignalSource::BoundaryIn(1),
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
        )
        .unwrap();

    let mut lib = AxiomLibrary::new(true);
    for pe in palette.entries {
        lib.entries.push(AxiomEntry {
            expanded_node_count: pe.def.body.node_count(),
            def: pe.def,
            hierarchical_body: pe.hierarchical_body,
            reuse_depth: pe.reuse_depth,
            source_family: None,
            last_active_tick: 0,
            idle_since_tick: None,
            active_call_count: 0,
        });
    }

    // Direct entry lift must reject transitive EQZ.
    assert!(lift_axiom_entry_in_library_trunc(&lib, l2_id, w2).is_err());

    // Even if someone masks def.body to ring-only while hierarchical_body calls eqz_id, both checks reject.
    let mut disguised = lib.clone();
    disguised.entries[l2_id].def.body = build_ring_comb_circuit(w4, false);
    disguised.entries[l2_id].expanded_node_count = disguised.entries[l2_id].def.body.node_count();
    assert!(matches!(
        lift_axiom_entry_in_library_trunc(&disguised, l2_id, w2),
        Err(TruncLiftError::TransitiveNonRingCallee { .. })
    ));

    // Library lift rejects both callee_eqz and caller_ring_shell_calling_eqz.
    let certs = verify_axiom_library(&lib, budget).unwrap();
    let lifted = lift_axiom_library_trunc(&lib, &certs, w2, budget).unwrap();
    assert_eq!(lifted.id_map, vec![None, None]);
    assert_eq!(lifted.counters.trunc_lifts_rejected_non_ring, 2);
    assert_eq!(lifted.counters.trunc_lifts_verified, 0);
    assert!(lifted.library.is_empty());
}

#[test]
fn adv_trunc_4_unmasked_delay_init_rejected() {
    let w4 = w(4);
    let w2 = w(2);
    let budget = ProofBudget::default();

    // Create a valid k'=4 stateful certificate, then tamper Delay { init } > mask via JSON.
    let c4 = build_ring_stateful_circuit(w4, 3, 5, WireDelayMode::Combinational, false);
    let cs = c4.compile().unwrap();
    let cert4 = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            rhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![2, 4],
                rhs_live_regs: vec![2, 4],
            }],
        },
        true,
        budget,
    )
    .unwrap();

    // 1. Source circuit with unmasked DELAY init (> w4.mask() = 15) deserialized from JSON.
    let mut json_val = serde_json::to_value(&cert4).unwrap();
    json_val["lhs_body"]["nodes"][2] = serde_json::json!({ "Delay": { "init": 19 } });
    let tampered_src_cert: arkhe::structural::proof_checker::EquivalenceProofCertificate =
        serde_json::from_value(json_val).unwrap();
    assert!(matches!(
        lift_ring_fragment_trunc(&tampered_src_cert.lhs_body, w2),
        Err(TruncLiftError::UnmaskedDelayInit { init: 19, .. })
    ));
    assert!(matches!(
        lift_equivalence_certificate_trunc(&tampered_src_cert, w2, budget),
        Err(CertTruncLiftError::InvalidState(_))
    ));

    // 2. Lifted certificate at dst=k2 whose DELAY init was tampered to 7 (> dst.mask() = 3)
    //    must also be rejected by check_equivalence_certificate!
    let lifted_cert = lift_equivalence_certificate_trunc(&cert4, w2, budget).unwrap();
    let mut lifted_json = serde_json::to_value(&lifted_cert).unwrap();
    lifted_json["lhs_body"]["nodes"][2] = serde_json::json!({ "Delay": { "init": 7 } });
    let tampered_lifted_cert: arkhe::structural::proof_checker::EquivalenceProofCertificate =
        serde_json::from_value(lifted_json).unwrap();
    let (outcome, _, _, _) = check_equivalence_certificate(&tampered_lifted_cert, budget);
    assert!(matches!(outcome, ProofOutcome::Incompatible { .. }));

    // 3. Unmasked state_relation reset/live value (> width.mask()) rejected before lifting.
    let mut bad_state_cert = cert4;
    bad_state_cert.state_relation.live_pairs[0].lhs_live_regs[0] = 99;
    assert!(matches!(
        lift_equivalence_certificate_trunc(&bad_state_cert, w2, budget),
        Err(CertTruncLiftError::InvalidState(_))
    ));
}

#[test]
fn adv_trunc_5_width_tamper_rejected() {
    let w4 = w(4);
    let w2 = w(2);
    let budget = ProofBudget::default();
    let c4 = build_ring_comb_circuit(w4, false);
    let mut cert = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        budget,
    )
    .unwrap();

    // Mismatch rhs_body width against cert.width.
    cert.rhs_body = build_ring_comb_circuit(w2, false);
    assert!(matches!(
        lift_equivalence_certificate_trunc(&cert, w2, budget),
        Err(CertTruncLiftError::WidthMismatch(_))
    ));

    // Also verify lift_axiom_library_trunc rejects width-tampered cert.
    let mut lib = AxiomLibrary::new(true);
    lib.entries.push(AxiomEntry::from_level1(
        MacroDef {
            name: "m_comb".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: build_ring_comb_circuit(w4, false),
        },
        None,
        0,
    ));
    assert!(matches!(
        lift_axiom_library_trunc(&lib, &[cert], w2, budget),
        Err(CertTruncLiftError::WidthMismatch(_))
    ));
}

#[test]
fn adv_trunc_6_certificate_tamper_rejected() {
    let w4 = w(4);
    let w2 = w(2);
    let budget = ProofBudget::default();
    let c4 = build_ring_stateful_circuit(w4, 3, 5, WireDelayMode::Combinational, false);
    let cs = c4.compile().unwrap();
    let iso_cert = certify_and_seal_equivalence_with_isomorphism(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            rhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![1, 2],
                rhs_live_regs: vec![1, 2],
            }],
        },
        true,
        budget,
        true,
        None,
    )
    .unwrap();

    // 1. Corrupted node_perm_rhs_to_lhs (swaps two Distinct nodes / non-isomorphic perm).
    let mut bad_perm = iso_cert.clone();
    bad_perm.node_perm_rhs_to_lhs = Some(vec![1, 0, 2, 3, 4, 5]);
    assert!(matches!(
        lift_equivalence_certificate_trunc(&bad_perm, w2, budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ));

    // 2. Tampered live state relation (lhs != rhs under pi_R, even if mod-2 equal at target!).
    let mut bad_live = iso_cert.clone();
    bad_live.state_relation.live_pairs[0].lhs_live_regs[0] = 5; // 5 != 1 at k'=4, even though 5&1 == 1&1 at k=1
    assert!(matches!(
        lift_equivalence_certificate_trunc(&bad_live, w(1), budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ));

    // 3. Tampered reset state relation.
    let mut bad_reset = iso_cert.clone();
    bad_reset.state_relation.lhs_reset_regs[0] ^= 1;
    assert!(matches!(
        lift_equivalence_certificate_trunc(&bad_reset, w2, budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ));

    // 4. Non-proven ProofOutcome variants rejected.
    for non_proven in [
        ProofOutcome::Unknown {
            reason: "tampered".to_owned(),
            transitions_checked: 0,
            product_states_visited: 0,
        },
        ProofOutcome::Incompatible {
            detail: "tampered".to_owned(),
        },
        ProofOutcome::Refuted {
            phase: arkhe::structural::proof_checker::ProofPhase::Combinational,
            tick: 0,
            input_vec_rhs: vec![0],
            expected_lhs_in_rhs_order: vec![0],
            actual_rhs: vec![1],
            detail: "tampered".to_owned(),
        },
    ] {
        let mut bad_outcome = iso_cert.clone();
        bad_outcome.outcome = non_proven;
        assert!(matches!(
            lift_equivalence_certificate_trunc(&bad_outcome, w2, budget),
            Err(CertTruncLiftError::UnprovenSourceCertificate(_))
        ));
    }
}

#[test]
fn trunc_transfer_harness_short_pair_satisfies_accounting_and_parity() {
    let tasks: Vec<_> = trunc_transfer_tasks()
        .into_iter()
        .filter(|t| {
            t.family_label == "RhythmRecombination"
                && ((t.src_width.bits() == 4
                    && t.dst_width.bits() == 2
                    && t.regime == T4Regime::Clean)
                    || (t.src_width.bits() == 8
                        && t.dst_width.bits() == 4
                        && t.regime == T4Regime::Noisy))
        })
        .collect();
    assert_eq!(tasks.len(), 2);

    let seeds = [0u64];
    let cache = hoist_trunc_sources(&tasks, &seeds);
    let mut cases = Vec::with_capacity(tasks.len());
    for task in &tasks {
        let c = run_trunc_transfer_case(task, 0, &cache).expect("run trunc transfer case");
        assert!(c.common_stream_digest_identical);
        assert_eq!(c.egraph_resaturation_steps, 0);
        assert_eq!(c.lift_errors, 0);
        assert_eq!(c.arm_a.cert_failures, 0);
        assert_eq!(c.arm_b.cert_failures, 0);
        assert_eq!(c.arm_c.cert_failures, 0);
        assert_eq!(c.arm_a.atomic_vs_expanded_mismatches, 0);
        assert_eq!(c.arm_b.atomic_vs_expanded_mismatches, 0);
        assert_eq!(c.arm_c.atomic_vs_expanded_mismatches, 0);
        assert!(c.parity_c_le_max_ab, "raw_C must be <= max(raw_A, raw_B)");
        cases.push(c);
    }

    let summary = summarize_trunc_transfer(&tasks, &cache, &cases);
    summary
        .source_accounting
        .require_complete_for_diagnostics()
        .expect("SourceAccountingAudit must be complete");
    assert_eq!(summary.cert_failures, 0);
    assert_eq!(summary.atomic_vs_expanded_mismatches, 0);
    assert_eq!(summary.egraph_resaturation_steps, 0);
    assert_eq!(summary.parity_violations_c_gt_max_ab, 0);
    assert!(summary.max_conservation_err <= 1e-11);
    assert_eq!(summary.max_tick_diff, 0);
}

#[test]
fn archived_m5_trunc_witness_replays_and_verifies_independently() {
    use arkhe::metrics::mdl::lift_ring_fragment_trunc;
    use arkhe::structural::proof_checker::{
        ProofBudget, check_equivalence_certificate, verify_axiom_library,
    };
    use arkhe::verify_m5::{M5TruncWitnessExport, verify_m5_trunc_witness};

    let raw = include_str!("../docs/evidence/m5/reusable_axiom_m5_trunc_witness.json");
    let w: M5TruncWitnessExport =
        serde_json::from_str(raw).expect("valid archived M5 TRUNC witness");
    assert_eq!(w.schema_version, 1);
    assert_eq!(w.task_id, "TRUNC:RhythmRecombination:k4->k1:clean");
    assert_eq!(w.seed, 60_300);
    assert_eq!(w.src_width_bits, 4);
    assert_eq!(w.dst_width_bits, 1);
    assert_eq!(w.provenance.git_dirty, Some(false));
    assert_eq!(w.egraph_resaturation_steps, 0);
    assert!(w.lift_counters.trunc_lifts_verified >= 1);
    assert_eq!(w.lift_counters.trunc_lifts_rejected_non_ring, 0);
    assert!(w.speedup_ac_ticks.is_some_and(|s| s > 0));
    assert!(w.speedup_bc_ticks.is_some_and(|s| s > 0));

    verify_m5_trunc_witness(&w).expect("archived M5 TRUNC witness independently verifies");

    verify_axiom_library(&w.source_library, ProofBudget::default())
        .expect("source_library re-verifies");
    verify_axiom_library(&w.lifted_library, ProofBudget::default())
        .expect("lifted_library re-verifies");
    assert!(!w.source_certificates.is_empty());
    assert!(!w.lifted_certificates.is_empty());
    for cert in w.source_certificates.iter().chain(&w.lifted_certificates) {
        let (out, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
        assert!(out.is_proven(), "witness certificate failed: {out:?}");
    }

    let dst_w = Width::new(w.dst_width_bits).expect("valid dst width");
    assert_eq!(
        w.source_library.entries.len(),
        w.lifted_library.entries.len()
    );
    for (src_entry, dst_entry) in w
        .source_library
        .entries
        .iter()
        .zip(&w.lifted_library.entries)
    {
        let relifted_body = lift_ring_fragment_trunc(&src_entry.def.body, dst_w)
            .expect("ring fragment trunc-lifts");
        assert_eq!(relifted_body, dst_entry.def.body);
        assert_eq!(dst_entry.def.body.width(), dst_w);
        let src_compiled = src_entry.def.body.compile().expect("src body compiles");
        let dst_compiled = dst_entry.def.body.compile().expect("dst body compiles");

        let mut src_sim = ScalarState::new(&src_compiled);
        let mut dst_sim = ScalarState::new(&dst_compiled);
        let mut src_out = vec![0u64; usize::from(src_entry.def.output_arity)];
        let mut dst_out = vec![0u64; usize::from(dst_entry.def.output_arity)];
        for t in 0..32u64 {
            let inp: Vec<u64> = (0..src_entry.def.input_arity)
                .map(|c| {
                    (t.wrapping_mul(3).wrapping_add(u64::from(c) + 1))
                        & src_entry.def.body.width().mask()
                })
                .collect();
            let dst_inp: Vec<u64> = inp.iter().map(|&v| dst_w.normalize(v)).collect();
            src_sim.step(&src_compiled, &inp, &mut src_out).unwrap();
            dst_sim.step(&dst_compiled, &dst_inp, &mut dst_out).unwrap();
            let expected: Vec<u64> = src_out.iter().map(|&v| dst_w.normalize(v)).collect();
            assert_eq!(
                dst_out, expected,
                "TRUNC rollout homomorphism failed at t={t}"
            );
        }
    }
}
