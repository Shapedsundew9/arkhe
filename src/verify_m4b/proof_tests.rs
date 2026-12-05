use super::*;
use crate::metrics::MacroDef;
use crate::structural::proof_checker::{certify_and_seal_equivalence, extract_reset_registers};
use crate::substrate::{Circuit, Primitive, Width, WireDelayMode};

type CrossingEdgeList = Vec<(SignalSource, SignalSink)>;

struct RetimingConesHostFixture {
    circuit: Circuit,
    n0: Vec<NodeId>,
    n1: Vec<NodeId>,
    in0: CrossingEdgeList,
    out0: CrossingEdgeList,
    in1: CrossingEdgeList,
    out1: CrossingEdgeList,
    comp_sub: NodeId,
    comp_eqz: NodeId,
}

fn build_two_retiming_cones_host() -> RetimingConesHostFixture {
    let mut c = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let top_sp = c.add_node(Primitive::Split);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: top_sp,
            port: 0,
        },
    );

    let i0_d0 = c.add_node(Primitive::delay_zero());
    let i0_sp = c.add_node(Primitive::Split);
    let i0_d1 = c.add_node(Primitive::delay_zero());
    let i0_d2 = c.add_node(Primitive::delay_zero());
    c.connect(
        SignalSource::NodeOut {
            node: top_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_d0,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i0_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_sp,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i0_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut {
            node: i0_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i0_d1,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i0_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_d2,
            port: 0,
        },
    );

    let i1_sp = c.add_node(Primitive::Split);
    let i1_d0 = c.add_node(Primitive::delay_zero());
    let i1_d1 = c.add_node(Primitive::delay_zero());
    let i1_d2 = c.add_node(Primitive::delay_zero());
    let i1_d3 = c.add_node(Primitive::delay_zero());
    c.connect(
        SignalSource::NodeOut {
            node: top_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i1_sp,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d0,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i1_d1,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d2,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d3,
            port: 0,
        },
    );

    let comp_sub = c.add_node(Primitive::Sub);
    let comp_eqz = c.add_node(Primitive::Eqz);
    let join_add = c.add_node(Primitive::Add);
    c.connect(
        SignalSource::NodeOut {
            node: i0_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_d3,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: comp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_eqz,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: comp_eqz,
            port: 0,
        },
        SignalSink::NodeIn {
            node: join_add,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: i1_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: join_add,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: join_add,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    let in0 = vec![(
        SignalSource::NodeOut {
            node: top_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_d0,
            port: 0,
        },
    )];
    let out0 = vec![
        (
            SignalSource::NodeOut {
                node: i0_sp,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        ),
        (
            SignalSource::NodeOut {
                node: i0_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 0,
            },
        ),
    ];
    let in1 = vec![(
        SignalSource::NodeOut {
            node: top_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i1_sp,
            port: 0,
        },
    )];
    let out1 = vec![
        (
            SignalSource::NodeOut {
                node: i1_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: join_add,
                port: 1,
            },
        ),
        (
            SignalSource::NodeOut {
                node: i1_d3,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 1,
            },
        ),
    ];

    RetimingConesHostFixture {
        circuit: c,
        n0: vec![i0_d0, i0_sp, i0_d1, i0_d2],
        n1: vec![i1_sp, i1_d0, i1_d1, i1_d2, i1_d3],
        in0,
        out0,
        in1,
        out1,
        comp_sub,
        comp_eqz,
    }
}

#[test]
fn independent_archive_recheck_passes_and_rejects_tampering() {
    let RetimingConesHostFixture {
        circuit: orig,
        n0,
        n1,
        in0,
        out0,
        in1,
        out1,
        comp_sub,
        comp_eqz,
    } = build_two_retiming_cones_host();
    let (canon_body, _) = extract_subcircuit_with_crossing_edges(&orig, &n0, &in0, &out0).unwrap();
    let (alt_body, _) = extract_subcircuit_with_crossing_edges(&orig, &n1, &in1, &out1).unwrap();
    let macro_def = MacroDef {
        name: "retiming_lag3".to_owned(),
        input_arity: 1,
        output_arity: 2,
        wire_delay: WireDelayMode::Combinational,
        body: canon_body.clone(),
    };

    let inst0 = SubgraphInstance {
        nodes: n0.iter().copied().collect(),
        input_edges: in0.clone(),
        output_edges: out0.clone(),
    };
    let inst1 = SubgraphInstance {
        nodes: n1.iter().copied().collect(),
        input_edges: in1.clone(),
        output_edges: out1.clone(),
    };
    let pc = replace_disjoint_subgraphs_with_macro(&orig, &macro_def, &[inst0, inst1]).unwrap();
    let expanded = expand_macros_to_primitives(&pc).unwrap();
    let cost = evaluate_whole_graph_reencoding(&orig, &pc, true).unwrap();
    assert!(cost.net_savings_bits > 0.0);

    let id_iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0],
        out_perm_rhs_to_lhs: vec![0, 1],
    };
    let cert0 = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        canon_body.clone(),
        canon_body.clone(),
        id_iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: extract_reset_registers(&canon_body).unwrap(),
            rhs_reset_regs: extract_reset_registers(&canon_body).unwrap(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![0, 0, 0],
                rhs_live_regs: vec![0, 0, 0],
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();
    let cert1 = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        canon_body.clone(),
        alt_body.clone(),
        id_iface.clone(),
        ExplicitStateRelation {
            lhs_reset_regs: extract_reset_registers(&canon_body).unwrap(),
            rhs_reset_regs: extract_reset_registers(&alt_body).unwrap(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 1,
                lhs_live_regs: vec![0, 0, 0],
                rhs_live_regs: vec![0, 0, 0, 0],
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();

    let call_slots: Vec<(usize, Vec<u64>)> = pc
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| matches!(n, MacroNode::Call { .. }).then_some((i, vec![0, 0, 0])))
        .collect();

    let archive = PromotionArchive {
        schema_version: 1,
        provenance_label: "unit_retiming".to_owned(),
        promotion_tick: 128,
        original_circuit: orig,
        comparator_sites_before: vec![(comp_sub, comp_eqz, 0)],
        comparator_sites_after: vec![(NodeId(4), NodeId(5), 0)],
        macro_def,
        palette_macro_id: 0,
        held_origins: vec![
            HeldOriginArchive {
                instance_index: 0,
                host_nodes: n0,
                input_edges: in0,
                output_edges: out0,
                port_bijection: id_iface.clone(),
                orig_body: canon_body,
                causal_role: OriginCausalRole::PrimaryOnly,
            },
            HeldOriginArchive {
                instance_index: 1,
                host_nodes: n1,
                input_edges: in1,
                output_edges: out1,
                port_bijection: id_iface,
                orig_body: alt_body,
                causal_role: OriginCausalRole::AltOnly {
                    comparator_index: 0,
                },
            },
        ],
        derivation: DerivationArchiveRecord {
            kind: "SemanticSignatureJoin".to_owned(),
            axiom_set_version: "level0_v1".to_owned(),
            derivation_trace: vec!["semantic_join:retiming_lag3".to_owned()],
            canonical_key: "retiming_lag3".to_owned(),
        },
        promoted_palette_circuit: pc,
        expanded_after_circuit: expanded,
        certificates: vec![cert0, cert1],
        host_pre_promotion_regs: vec![0; 7],
        host_post_promotion_regs: vec![0; 6],
        per_call_private_regs: call_slots,
        gate1_loopback: LoopbackGateEvidence {
            segment_loopback_disagreements: 0,
            active_agreeing_comparators: 1,
            suspended_comparators_on_routes: 0,
            loopback_eval_ticks: 64,
        },
        gate2_fact_stats: FactStatsRecord {
            wake_buffer_frames: 64,
            wake_buffer_fact_means: vec![0.5, 0.5],
            sleep_loopback_frames: 64,
            sleep_loopback_fact_means: vec![0.5, 0.5],
            sb_kt_match_required: false,
            sb_kt_match_passed: None,
        },
        gate3_mdl_ledger: FourTermMdlLedger::from_components(
            true,
            0.0,
            cost.l_before_bits,
            12.0,
            5.0,
            cost.palette_bits,
            cost.circuit_given_palette_bits,
            12.0,
            5.0,
        ),
        replay_inputs_and_facts: Some((
            vec![vec![1], vec![0], vec![1], vec![1]],
            vec![vec![0, 0]; 4],
        )),
    };

    let report = recheck_promotion_archive(&archive, ProofBudget::default());
    assert!(
        report.passed,
        "unexpected archive failures: {:?}",
        report.errors
    );
    assert_eq!(report.replay_output_mismatches, 0);

    let mut tampered_regs = archive.clone();
    tampered_regs.certificates[1].state_relation.live_pairs[0].rhs_live_regs[0] = 1;
    assert!(!recheck_promotion_archive(&tampered_regs, ProofBudget::default()).passed);

    let mut tampered_ledger = archive;
    tampered_ledger
        .gate3_mdl_ledger
        .l_circuit_given_palette_after_bits -= 5.0;
    tampered_ledger.gate3_mdl_ledger.savings_b_bits += 5.0;
    assert!(!recheck_promotion_archive(&tampered_ledger, ProofBudget::default()).passed);
}
