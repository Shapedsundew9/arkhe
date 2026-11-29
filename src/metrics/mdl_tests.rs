use super::*;
use crate::metrics::NullModelKind;
use crate::substrate::{SignalSink, SignalSource, WireDelayMode};

#[test]
fn null_calibrated_mdl_rewards_an_exact_predictor_over_the_null_model() {
    let mut circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    circuit.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let facts: Vec<u64> = (0..64).map(|tick| tick % 2).collect();
    let delta = null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &facts,
        &facts,
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();
    assert!(delta < 0.0, "exact predictor should beat null, got {delta}");
}

#[test]
fn null_calibrated_mdl_rejects_mismatched_traces() {
    let circuit = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let error = null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &[0, 1],
        &[0],
        NullModelKind::LaplaceFrequency,
    )
    .unwrap_err();
    assert_eq!(
        error,
        NullCalibratedMdlError::LengthMismatch {
            facts: 2,
            predictions: 1
        }
    );
}

#[test]
fn description_debts_sum_to_circuit_code_bits() {
    let mut c1 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d = c1.add_node(Primitive::Delay { init: 1 });
    let s = c1.add_node(Primitive::Split);
    c1.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    c1.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::NodeIn { node: s, port: 0 },
    );
    c1.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c1.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::NodeIn { node: d, port: 0 },
    );

    let debts1 = circuit_node_description_debts(&c1, 0);
    let sum1: f64 = debts1.iter().sum();
    let expected1 = circuit_code_bits(&c1, 0);
    assert!((sum1 - expected1).abs() < 1e-12);
}

#[test]
#[should_panic(expected = "circuit has no nodes to own description length")]
fn description_debts_fails_on_empty_circuit() {
    let c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let _ = circuit_node_description_debts(&c, 0);
}

#[test]
#[should_panic(expected = "circuit has direct BoundaryIn -> BoundaryOut wire with no node owner")]
fn description_debts_fails_on_unowned_boundary_wire() {
    let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let _d = c.add_node(Primitive::Delay { init: 0 });
    c.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let _ = circuit_node_description_debts(&c, 0);
}

#[test]
fn split_owes_more_description_debt_than_single_output_node() {
    let mut ca = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let d = ca.add_node(Primitive::Delay { init: 0 });
    ca.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    ca.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut cb = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let s = cb.add_node(Primitive::Split);
    cb.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s, port: 0 },
    );
    cb.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    cb.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::BoundaryOut(1),
    );

    let debts_a = circuit_node_description_debts(&ca, 0);
    let debts_b = circuit_node_description_debts(&cb, 0);

    assert!(
        debts_b[s.index()] > debts_a[d.index()],
        "Split debt {} should exceed single-output node debt {}",
        debts_b[s.index()],
        debts_a[d.index()]
    );
}

#[test]
fn allocate_circuit_description_bits_empty_and_unowned_boundary() {
    // 1. Empty circuit
    let empty = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let alloc_empty = allocate_circuit_description_bits(&empty, 0, true);
    assert_eq!(alloc_empty.node_debts.len(), 0);
    assert_eq!(alloc_empty.unowned_bits, 0.0);
    assert_eq!(circuit_code_bits_with_tax(&empty, 0, true), 0.0);

    // 2. Direct BoundaryIn -> BoundaryOut with no nodes
    let mut direct = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    direct.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let alloc_direct = allocate_circuit_description_bits(&direct, 0, true);
    assert_eq!(alloc_direct.node_debts.len(), 0);
    let expected_direct = circuit_code_bits_with_tax(&direct, 0, true);
    assert!((alloc_direct.unowned_bits - expected_direct).abs() < 1e-12);

    // 3. Node-containing circuit with direct unowned wire alongside a node
    let mut hybrid = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    let d = hybrid.add_node(Primitive::Delay { init: 0 });
    hybrid.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    hybrid.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    hybrid.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
    let alloc_hybrid = allocate_circuit_description_bits(&hybrid, 0, true);
    let sum_hybrid = alloc_hybrid.node_debts.iter().sum::<f64>() + alloc_hybrid.unowned_bits;
    let expected_hybrid = circuit_code_bits_with_tax(&hybrid, 0, true);
    assert!((sum_hybrid - expected_hybrid).abs() < 1e-12);
    assert!(alloc_hybrid.unowned_bits > 0.0);

    // 4. split_code_tax toggle test
    let mut split_circ = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let s = split_circ.add_node(Primitive::Split);
    split_circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s, port: 0 },
    );
    split_circ.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    split_circ.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::BoundaryOut(1),
    );

    let alloc_taxed = allocate_circuit_description_bits(&split_circ, 0, true);
    let alloc_untaxed = allocate_circuit_description_bits(&split_circ, 0, false);
    assert!(alloc_taxed.node_debts[0] > alloc_untaxed.node_debts[0]);

    let cost_taxed = circuit_code_bits_with_tax(&split_circ, 0, true);
    let cost_untaxed = circuit_code_bits_with_tax(&split_circ, 0, false);
    assert!(cost_taxed > cost_untaxed);
    let sum_untaxed = alloc_untaxed.node_debts.iter().sum::<f64>() + alloc_untaxed.unowned_bits;
    assert!((sum_untaxed - cost_untaxed).abs() < 1e-12);
}

#[test]
fn channel_independence_weight_matches_overlap_law() {
    assert!((channel_independence_weight(0b01, 0b10) - 1.0).abs() < 1e-15);
    assert!((channel_independence_weight(0b00, 0b01) - 1.0).abs() < 1e-15);
    assert!((channel_independence_weight(0b01, 0b01) - 0.5).abs() < 1e-15);
    assert!((channel_independence_weight(0b11, 0b11) - (1.0 / 3.0)).abs() < 1e-15);
}

#[test]
fn epistemic_mdl_reduces_bit_identically_when_comparators_empty() {
    let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d = circuit.add_node(Primitive::Delay { init: 0 });
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: d, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let facts: Vec<u64> = (0..80).map(|t| (t * 3 + 1) % 4).collect();
    let preds: Vec<u64> = (0..80)
        .map(|t| if t % 7 == 0 { 0 } else { (t * 3 + 1) % 4 })
        .collect();
    let phases = vec![EpistemicTickPhase::Wake; facts.len()];

    for kind in [NullModelKind::LaplaceFrequency, NullModelKind::RepeatLast] {
        let legacy = null_calibrated_mdl_delta(&circuit, 1.5, 2, &facts, &preds, kind).unwrap();
        let epistemic = epistemic_null_calibrated_mdl_delta(
            &circuit,
            1.5,
            2,
            &[facts.as_slice()],
            &[preds.as_slice()],
            &phases,
            &[],
            kind,
        )
        .unwrap();
        assert_eq!(
            epistemic.to_bits(),
            legacy.to_bits(),
            "epistemic MDL must be bit-identical when comparators are empty ({kind:?})"
        );
    }
}

#[test]
fn epistemic_mdl_sleep_uses_iota_only_on_agreement_and_freezes_null() {
    let circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let wake_len = 64usize;
    let sleep_len = 32usize;
    let total = wake_len + sleep_len;
    let facts: Vec<u64> = (0..total).map(|t| (t % 2) as u64).collect();
    let boundary_preds = facts.clone();
    let pri_preds = facts.clone();
    let alt_preds = facts.clone();
    let mut phases = vec![EpistemicTickPhase::Wake; wake_len];
    phases.extend(std::iter::repeat_n(EpistemicTickPhase::Sleep, sleep_len));

    let wake_only_delta = epistemic_null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &[&facts[..wake_len]],
        &[&boundary_preds[..wake_len]],
        &phases[..wake_len],
        &[],
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();

    let comp_disjoint = EpistemicComparatorTrace {
        target_port: 0,
        registered_at_tick: 0,
        primary_channel_mask: 0b01,
        alt_channel_mask: 0b10,
        primary_predictions: &pri_preds,
        alt_predictions: &alt_preds,
    };
    let comp_shared = EpistemicComparatorTrace {
        primary_channel_mask: 0b01,
        alt_channel_mask: 0b01,
        ..comp_disjoint
    };

    let delta_no_comp_wake_sleep = epistemic_null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &[facts.as_slice()],
        &[boundary_preds.as_slice()],
        &phases,
        &[],
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();
    // Boundary rewards are disabled during Sleep, so M=0 MDL matches Wake-only.
    assert_eq!(
        delta_no_comp_wake_sleep.to_bits(),
        wake_only_delta.to_bits()
    );

    let delta_disjoint = epistemic_null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &[facts.as_slice()],
        &[boundary_preds.as_slice()],
        &phases,
        &[comp_disjoint],
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();
    let delta_shared = epistemic_null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &[facts.as_slice()],
        &[boundary_preds.as_slice()],
        &phases,
        &[comp_shared],
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();

    // Both gain extra Wake and Sleep comparator reward, and disjoint Sleep agreement pays 2x shared.
    assert!(delta_disjoint < delta_shared);
    assert!(delta_shared < delta_no_comp_wake_sleep);
}

fn build_two_input_macro_body(width: Width) -> Circuit {
    // f(x, y) = EQZ(SUB(ADD(x, y), MUL(x, y))) using splits for x and y (6 nodes).
    let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let sx = c.add_node(Primitive::Split);
    let sy = c.add_node(Primitive::Split);
    let add = c.add_node(Primitive::Add);
    let mul = c.add_node(Primitive::Mul);
    let sub = c.add_node(Primitive::Sub);
    let eqz = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sx, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: sy, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sx, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sy, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sx, port: 1 },
        SignalSink::NodeIn { node: mul, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sy, port: 1 },
        SignalSink::NodeIn { node: mul, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

#[test]
fn empty_palette_reduces_bit_identically_to_circuit_code_bits() {
    for split_tax in [true, false] {
        for width in [Width::BITS_1, Width::BITS_2] {
            let c = build_two_input_macro_body(width);
            let pc = PaletteCircuit::from_level0(&c);
            let (pal_bits, circ_bits) = palette_circuit_code_bits_with_tax(&pc, split_tax).unwrap();
            let expected = circuit_code_bits_with_tax(&c, 0, split_tax);
            assert_eq!(pal_bits, 0.0);
            assert_eq!(circ_bits.to_bits(), expected.to_bits());
            assert_eq!((pal_bits + circ_bits) - expected, 0.0);
        }
    }
}

#[test]
fn palette_retains_definition_debt_on_single_call_and_compresses_multiple_calls() {
    let width = Width::BITS_2;
    let body = build_two_input_macro_body(width);
    let def = MacroDef {
        name: "test_macro".to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: body.clone(),
    };

    // Single instance: L_after > L_before (definition debt retained).
    let inst_single = SubgraphInstance {
        nodes: (0..body.node_count() as u32).map(NodeId).collect(),
        input_edges: vec![
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
            ),
        ],
        output_edges: vec![(
            SignalSource::NodeOut {
                node: NodeId(5),
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        )],
    };
    let pc_single = replace_disjoint_subgraphs_with_macro(&body, &def, &[inst_single]).unwrap();
    let cost_single = evaluate_whole_graph_reencoding(&body, &pc_single, true).unwrap();
    assert!(
        cost_single.net_savings_bits < 0.0,
        "single call must retain definition debt (B < 0), got {}",
        cost_single.net_savings_bits
    );

    // 4 independent instances: achieves B > 0 and expands cleanly to identical semantics.
    let copies = 4usize;
    let mut host = Circuit::new(
        width,
        (copies * 2) as u16,
        copies as u16,
        WireDelayMode::Combinational,
    );
    let mut instances = Vec::new();
    for i in 0..copies {
        let base = host.node_count() as u32;
        let sx = host.add_node(Primitive::Split);
        let sy = host.add_node(Primitive::Split);
        let add = host.add_node(Primitive::Add);
        let mul = host.add_node(Primitive::Mul);
        let sub = host.add_node(Primitive::Sub);
        let eqz = host.add_node(Primitive::Eqz);
        let in0 = SignalSource::BoundaryIn((i * 2) as u16);
        let in1 = SignalSource::BoundaryIn((i * 2 + 1) as u16);
        let dst0 = SignalSink::NodeIn { node: sx, port: 0 };
        let dst1 = SignalSink::NodeIn { node: sy, port: 0 };
        let out_src = SignalSource::NodeOut { node: eqz, port: 0 };
        let out_dst = SignalSink::BoundaryOut(i as u16);
        host.connect(in0, dst0);
        host.connect(in1, dst1);
        host.connect(
            SignalSource::NodeOut { node: sx, port: 0 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: sy, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        host.connect(
            SignalSource::NodeOut { node: sx, port: 1 },
            SignalSink::NodeIn { node: mul, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: sy, port: 1 },
            SignalSink::NodeIn { node: mul, port: 1 },
        );
        host.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: mul, port: 0 },
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        host.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        host.connect(out_src, out_dst);
        instances.push(SubgraphInstance {
            nodes: (base..base + 6).map(NodeId).collect(),
            input_edges: vec![(in0, dst0), (in1, dst1)],
            output_edges: vec![(out_src, out_dst)],
        });
    }
    let pc_multi = replace_disjoint_subgraphs_with_macro(&host, &def, &instances).unwrap();
    let cost_multi = evaluate_whole_graph_reencoding(&host, &pc_multi, true).unwrap();
    assert!(
        cost_multi.net_savings_bits > 0.0,
        "4 non-overlapping 6-node calls must yield B > 0, got {}",
        cost_multi.net_savings_bits
    );
    let expanded = pc_multi.expand_to_circuit().unwrap();
    let comp_orig = host.compile().unwrap();
    let comp_exp = expanded.compile().unwrap();
    let mut st_o = crate::substrate::ScalarState::new(&comp_orig);
    let mut st_e = crate::substrate::ScalarState::new(&comp_exp);
    let mut out_o = vec![0u64; copies];
    let mut out_e = vec![0u64; copies];
    let inputs = [0u64, 1, 2, 3, 1, 2, 3, 0];
    st_o.step(&comp_orig, &inputs, &mut out_o).unwrap();
    st_e.step(&comp_exp, &inputs, &mut out_e).unwrap();
    assert_eq!(out_o, out_e);
}

#[test]
fn palette_rejects_overlap_and_hidden_external_dependencies() {
    let width = Width::BITS_1;
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let e1 = body.add_node(Primitive::Eqz);
    let e2 = body.add_node(Primitive::Eqz);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: e1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: e1, port: 0 },
        SignalSink::NodeIn { node: e2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: e2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let def = MacroDef {
        name: "double_eqz".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: body.clone(),
    };

    // Shared node 1 across two instances must be rejected.
    let inst_a = SubgraphInstance {
        nodes: BTreeSet::from([NodeId(0), NodeId(1)]),
        input_edges: vec![(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: NodeId(0),
                port: 0,
            },
        )],
        output_edges: vec![(
            SignalSource::NodeOut {
                node: NodeId(1),
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        )],
    };
    let inst_b = SubgraphInstance {
        nodes: BTreeSet::from([NodeId(1)]),
        input_edges: vec![(
            SignalSource::NodeOut {
                node: NodeId(0),
                port: 0,
            },
            SignalSink::NodeIn {
                node: NodeId(1),
                port: 0,
            },
        )],
        output_edges: vec![(
            SignalSource::NodeOut {
                node: NodeId(1),
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        )],
    };
    assert!(matches!(
        replace_disjoint_subgraphs_with_macro(&body, &def, &[inst_a, inst_b]),
        Err(PaletteMdlError::OverlappingInstances {
            shared_node: NodeId(1),
            ..
        })
    ));

    // Hidden external dependency: claim only node 1 while omitting incoming edge from node 0.
    let mut hidden_circ = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let h0 = hidden_circ.add_node(Primitive::Eqz);
    let h1 = hidden_circ.add_node(Primitive::Add);
    hidden_circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: h0, port: 0 },
    );
    hidden_circ.connect(
        SignalSource::NodeOut { node: h0, port: 0 },
        SignalSink::NodeIn { node: h1, port: 0 },
    );
    hidden_circ.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: h1, port: 1 },
    );
    hidden_circ.connect(
        SignalSource::NodeOut { node: h1, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let inst_hidden = SubgraphInstance {
        nodes: BTreeSet::from([h1]),
        input_edges: vec![(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: h1, port: 1 },
        )],
        output_edges: vec![(
            SignalSource::NodeOut { node: h1, port: 0 },
            SignalSink::BoundaryOut(0),
        )],
    };
    assert!(matches!(
        replace_disjoint_subgraphs_with_macro(&hidden_circ, &def, &[inst_hidden]),
        Err(PaletteMdlError::HiddenExternalDependency { .. })
    ));
}

#[test]
fn adjacent_and_stateful_macro_calls_expand_with_independent_registers() {
    // Stateful macro: y(t) = Delay(init=1)(x(t-1)) + x(t) (2 nodes: Split, Delay{1}, Add -> 3 nodes).
    let width = Width::BITS_2;
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let sp = body.add_node(Primitive::Split);
    let dly = body.add_node(Primitive::Delay { init: 1 });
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
        SignalSource::NodeOut { node: dly, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let def = MacroDef {
        name: "stateful_step".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    };

    // Adjacent calls: Call0(BoundaryIn(0)) -> Call1 -> BoundaryOut(0)
    let pc = PaletteCircuit {
        width,
        num_inputs: 1,
        num_outputs: 1,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![def],
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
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
    };
    let expanded = pc.expand_to_circuit().unwrap();
    assert_eq!(expanded.delay_count(), 2);
    let compiled = expanded.compile().unwrap();
    let mut st = crate::substrate::ScalarState::new(&compiled);
    let mut out = [0u64; 1];
    // t=0: in=2 -> c0 = 1 + 2 = 3 -> c1 = 1 + 3 = 0 (mod 4)
    st.step(&compiled, &[2], &mut out).unwrap();
    assert_eq!(out[0], 0);
    // t=1: in=0 -> c0 = 2 + 0 = 2 -> c1 = 3 + 2 = 1 (mod 4)
    st.step(&compiled, &[0], &mut out).unwrap();
    assert_eq!(out[0], 1);
}
