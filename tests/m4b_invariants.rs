use std::collections::BTreeSet;

use arkhe::metrics::{
    MacroDef, PaletteCircuit, PaletteMdlError, SubgraphInstance, circuit_code_bits_with_tax,
    evaluate_whole_graph_reencoding, palette_circuit_code_bits_with_tax,
    replace_disjoint_subgraphs_with_macro,
};
use arkhe::structural::build_autonomous_ring_source;
use arkhe::structural::egraph::{
    ExplorerConfig, ExplorerTelemetry, canonicalize_body_up_to_ports, explore_h7_macro_proposals,
    extract_seeded_host_cones, is_trivial_h7,
};
use arkhe::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofBudget,
    ProofOutcome, ProofPhase, certify_and_seal_equivalence, extract_reset_registers,
};
use arkhe::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};
use arkhe::verify_m4b::run_phase1_controls;

fn certify_from_reset(
    lhs_body: Circuit,
    rhs_body: Circuit,
    interface: PortBijectionSpec,
) -> EquivalenceProofCertificate {
    assert_eq!(lhs_body.width(), rhs_body.width());
    assert_eq!(lhs_body.wire_delay(), rhs_body.wire_delay());

    let state_relation = ExplicitStateRelation {
        lhs_reset_regs: extract_reset_registers(&lhs_body).expect("valid lhs reset registers"),
        rhs_reset_regs: extract_reset_registers(&rhs_body).expect("valid rhs reset registers"),
        live_pairs: vec![],
    };
    let width = lhs_body.width();
    let wire_delay = lhs_body.wire_delay();
    certify_and_seal_equivalence(
        width,
        wire_delay,
        lhs_body,
        rhs_body,
        interface,
        state_relation,
        false,
        ProofBudget::default(),
    )
    .expect("independent proof check should return an outcome")
}

#[test]
fn positive_and_negative_controls_pass_at_k1_and_k2() {
    let report = run_phase1_controls();
    assert!(
        report.all_passed,
        "all k=1,2 controls must pass: {:#?}",
        report.verdicts
    );
    assert_eq!(report.verdicts.len(), 10);
    for verdict in &report.verdicts {
        assert!(
            verdict.passed,
            "control {} failed: {}",
            verdict.id, verdict.detail
        );
    }
}

#[test]
fn empty_palette_backward_reduction_is_bit_identical() {
    for width in [Width::BITS_1, Width::BITS_2] {
        let mut circuit = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let add = circuit.add_node(Primitive::Add);
        let delay = circuit.add_node(Primitive::Delay { init: 1 });
        circuit.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        circuit.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: add, port: 1 },
        );
        circuit.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn {
                node: delay,
                port: 0,
            },
        );
        circuit.connect(
            SignalSource::NodeOut {
                node: delay,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let palette = PaletteCircuit::from_level0(&circuit);
        for split_tax in [true, false] {
            let (palette_bits, circuit_bits) =
                palette_circuit_code_bits_with_tax(&palette, split_tax).unwrap();
            let raw_bits = circuit_code_bits_with_tax(&circuit, 0, split_tax);
            assert_eq!(palette_bits, 0.0);
            assert_eq!(circuit_bits.to_bits(), raw_bits.to_bits());
        }
    }
}

#[test]
fn canonical_proof_checker_rejects_phase_shift_and_proves_aligned_rings() {
    let motif = [0u64, 1, 0, 1, 0, 0];
    let shifted = [1u64, 0, 1, 0, 0, 0];

    let mut ring_a = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, source_a) = build_autonomous_ring_source(&mut ring_a, 6, &motif);
    ring_a.connect(source_a, SignalSink::BoundaryOut(0));

    let mut ring_a_clone = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, source_a_clone) = build_autonomous_ring_source(&mut ring_a_clone, 6, &motif);
    ring_a_clone.connect(source_a_clone, SignalSink::BoundaryOut(0));

    let mut shifted_ring = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, shifted_source) = build_autonomous_ring_source(&mut shifted_ring, 6, &shifted);
    shifted_ring.connect(shifted_source, SignalSink::BoundaryOut(0));

    let interface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![],
        out_perm_rhs_to_lhs: vec![0],
    };
    let ring_a_for_shift = ring_a.clone();
    let aligned = certify_from_reset(ring_a, ring_a_clone, interface.clone());
    assert!(
        matches!(&aligned.outcome, ProofOutcome::ProvenSequential { .. }),
        "aligned rings must prove from reset, got {:?}",
        aligned.outcome
    );

    let shift = certify_from_reset(ring_a_for_shift, shifted_ring, interface);
    assert!(
        matches!(
            &shift.outcome,
            ProofOutcome::Refuted {
                phase: ProofPhase::ResetBisimulation,
                tick: 0,
                ..
            }
        ),
        "phase-shifted ring must be rejected at tick 0, got {:?}",
        shift.outcome
    );
}

fn subtraction_body(width: Width, reverse_operands: bool) -> Circuit {
    let mut circuit = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let sub = circuit.add_node(Primitive::Sub);
    let (port0_input, port1_input) = if reverse_operands { (1, 0) } else { (0, 1) };
    circuit.connect(
        SignalSource::BoundaryIn(port0_input),
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(port1_input),
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    circuit
}

#[test]
fn x_minus_y_vs_y_minus_x_passes_at_k1_and_refutes_at_k2_on_1_0() {
    let interface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0, 1],
        out_perm_rhs_to_lhs: vec![0],
    };

    let k1 = certify_from_reset(
        subtraction_body(Width::BITS_1, false),
        subtraction_body(Width::BITS_1, true),
        interface.clone(),
    );
    assert_eq!(
        k1.outcome,
        ProofOutcome::ProvenCombinational {
            valuations_checked: 4
        }
    );

    let k2 = certify_from_reset(
        subtraction_body(Width::BITS_2, false),
        subtraction_body(Width::BITS_2, true),
        interface,
    );
    match &k2.outcome {
        ProofOutcome::Refuted {
            phase,
            input_vec_rhs,
            expected_lhs_in_rhs_order,
            actual_rhs,
            ..
        } => {
            assert_eq!(*phase, ProofPhase::Combinational);
            assert_eq!(input_vec_rhs.as_slice(), &[1, 0]);
            assert_eq!(expected_lhs_in_rhs_order.as_slice(), &[1]);
            assert_eq!(actual_rhs.as_slice(), &[3]);
        }
        other => panic!("expected k=2 refutation at (1,0), got {other:?}"),
    }
}

#[test]
fn shared_interior_overlap_rejected_without_double_counting() {
    let mut circuit = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let add = circuit.add_node(Primitive::Add);
    let split = circuit.add_node(Primitive::Split);
    let eq0 = circuit.add_node(Primitive::Eqz);
    let eq1 = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::NodeIn { node: eq0, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn { node: eq1, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: eq0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut { node: eq1, port: 0 },
        SignalSink::BoundaryOut(1),
    );

    let mut macro_body = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let body_add = macro_body.add_node(Primitive::Add);
    let body_eq = macro_body.add_node(Primitive::Eqz);
    macro_body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: body_add,
            port: 0,
        },
    );
    macro_body.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: body_add,
            port: 1,
        },
    );
    macro_body.connect(
        SignalSource::NodeOut {
            node: body_add,
            port: 0,
        },
        SignalSink::NodeIn {
            node: body_eq,
            port: 0,
        },
    );
    macro_body.connect(
        SignalSource::NodeOut {
            node: body_eq,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let macro_def = MacroDef {
        name: "eq_add".to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: macro_body,
    };

    let instance0 = SubgraphInstance {
        nodes: BTreeSet::from([add, split, eq0]),
        input_edges: vec![
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: add, port: 0 },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: add, port: 1 },
            ),
        ],
        output_edges: vec![(
            SignalSource::NodeOut { node: eq0, port: 0 },
            SignalSink::BoundaryOut(0),
        )],
    };
    let instance1 = SubgraphInstance {
        nodes: BTreeSet::from([add, split, eq1]),
        input_edges: vec![
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: add, port: 0 },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: add, port: 1 },
            ),
        ],
        output_edges: vec![(
            SignalSource::NodeOut { node: eq1, port: 0 },
            SignalSink::BoundaryOut(1),
        )],
    };
    assert!(matches!(
        replace_disjoint_subgraphs_with_macro(&circuit, &macro_def, &[instance0, instance1]),
        Err(PaletteMdlError::OverlappingInstances { .. })
    ));

    // The canonical explorer emits only positive whole-graph proposals; shared interiors cannot
    // become two profitable occurrences by being counted twice.
    let exploration = explore_h7_macro_proposals(
        &circuit,
        &[],
        true,
        &ExplorerConfig {
            max_subgraph_nodes: 6,
            ..ExplorerConfig::default()
        },
    );
    assert!(
        exploration.proposals.is_empty(),
        "shared Add/Split interiors must not produce profitable proposals: {:#?}",
        exploration.proposals
    );

    // Preserve the separate hidden-edge guard: an omitted incoming dependency is not a boundary.
    let width = Width::BITS_1;
    let mut hidden_macro_body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let eq1 = hidden_macro_body.add_node(Primitive::Eqz);
    let eq2 = hidden_macro_body.add_node(Primitive::Eqz);
    hidden_macro_body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eq1, port: 0 },
    );
    hidden_macro_body.connect(
        SignalSource::NodeOut { node: eq1, port: 0 },
        SignalSink::NodeIn { node: eq2, port: 0 },
    );
    hidden_macro_body.connect(
        SignalSource::NodeOut { node: eq2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let hidden_macro = MacroDef {
        name: "double_eqz".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: hidden_macro_body,
    };

    let mut hidden_circuit = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let source = hidden_circuit.add_node(Primitive::Eqz);
    let target = hidden_circuit.add_node(Primitive::Add);
    hidden_circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: source,
            port: 0,
        },
    );
    hidden_circuit.connect(
        SignalSource::NodeOut {
            node: source,
            port: 0,
        },
        SignalSink::NodeIn {
            node: target,
            port: 0,
        },
    );
    hidden_circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: target,
            port: 1,
        },
    );
    hidden_circuit.connect(
        SignalSource::NodeOut {
            node: target,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let hidden_instance = SubgraphInstance {
        nodes: BTreeSet::from([target]),
        input_edges: vec![(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: target,
                port: 1,
            },
        )],
        output_edges: vec![(
            SignalSource::NodeOut {
                node: target,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        )],
    };
    assert!(matches!(
        replace_disjoint_subgraphs_with_macro(&hidden_circuit, &hidden_macro, &[hidden_instance]),
        Err(PaletteMdlError::HiddenExternalDependency { .. })
    ));
}

#[test]
fn planted_1_node_repeated_sub_cannot_compress_and_breaks_even_none() {
    let width = Width::BITS_2;
    let mut host = Circuit::new(width, 4, 2, WireDelayMode::Combinational);
    let mut instances = Vec::new();
    for index in 0..2u16 {
        let sub = host.add_node(Primitive::Sub);
        let input0 = SignalSource::BoundaryIn(index * 2);
        let input1 = SignalSource::BoundaryIn(index * 2 + 1);
        let input0_sink = SignalSink::NodeIn { node: sub, port: 0 };
        let input1_sink = SignalSink::NodeIn { node: sub, port: 1 };
        let output = (
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::BoundaryOut(index),
        );
        host.connect(input0, input0_sink);
        host.connect(input1, input1_sink);
        host.connect(output.0, output.1);
        instances.push(SubgraphInstance {
            nodes: BTreeSet::from([sub]),
            input_edges: vec![(input0, input0_sink), (input1, input1_sink)],
            output_edges: vec![output],
        });
    }

    let def = MacroDef {
        name: "single_sub".to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: subtraction_body(width, false),
    };
    let palette = replace_disjoint_subgraphs_with_macro(&host, &def, &instances).unwrap();
    let cost = evaluate_whole_graph_reencoding(&host, &palette, true).unwrap();
    assert!(
        cost.net_savings_bits <= 0.0,
        "two one-node SUB calls must not repay the macro-definition debt, got {}",
        cost.net_savings_bits
    );
}

fn split_delay_body(delay_port: u8) -> Circuit {
    let mut circuit = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let split = circuit.add_node(Primitive::Split);
    let delay = circuit.add_node(Primitive::Delay { init: 0 });
    let direct_port = if delay_port == 0 { 1 } else { 0 };
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: delay_port,
        },
        SignalSink::NodeIn {
            node: delay,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: direct_port,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: delay,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    circuit
}

fn split_add_sub_body(op: Primitive) -> Circuit {
    let mut circuit = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    let split = circuit.add_node(Primitive::Split);
    let arithmetic = circuit.add_node(op);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: arithmetic,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn {
            node: arithmetic,
            port: 1,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: arithmetic,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    circuit
}

#[test]
fn split_port_mirror_merges_repeated_while_dead_split_and_k1_add_sub_are_trivial() {
    let mirror_a = split_delay_body(0);
    let mirror_b = split_delay_body(1);
    assert_eq!(
        canonicalize_body_up_to_ports(&mirror_a).0,
        canonicalize_body_up_to_ports(&mirror_b).0,
        "Split-port mirrors must share one canonical form"
    );

    let mut mirror_host = Circuit::new(Width::BITS_1, 2, 4, WireDelayMode::Combinational);
    for copy in 0..2usize {
        let split = mirror_host.add_node(Primitive::Split);
        let delay = mirror_host.add_node(Primitive::Delay { init: 0 });
        mirror_host.connect(
            SignalSource::BoundaryIn(copy as u16),
            SignalSink::NodeIn {
                node: split,
                port: 0,
            },
        );
        let (delay_port, direct_port) = if copy == 0 { (0, 1) } else { (1, 0) };
        mirror_host.connect(
            SignalSource::NodeOut {
                node: split,
                port: delay_port,
            },
            SignalSink::NodeIn {
                node: delay,
                port: 0,
            },
        );
        mirror_host.connect(
            SignalSource::NodeOut {
                node: split,
                port: direct_port,
            },
            SignalSink::BoundaryOut((copy * 2) as u16),
        );
        mirror_host.connect(
            SignalSource::NodeOut {
                node: delay,
                port: 0,
            },
            SignalSink::BoundaryOut((copy * 2 + 1) as u16),
        );
    }

    let mut extraction_telemetry = ExplorerTelemetry::default();
    let seeded_cones = extract_seeded_host_cones(
        &mirror_host,
        &[],
        &ExplorerConfig::default(),
        &mut extraction_telemetry,
    );
    let mirror_key = canonicalize_body_up_to_ports(&mirror_a).0;
    let mirror_occurrences: Vec<_> = seeded_cones
        .iter()
        .filter(|cone| cone.body.node_count() == 2 && cone.canonical_key == mirror_key)
        .collect();
    assert_eq!(
        mirror_occurrences.len(),
        2,
        "both Split-port mirrors must be extracted under their shared canonical key: {mirror_occurrences:#?}"
    );
    let mut seen_host_nodes = BTreeSet::new();
    for cone in &mirror_occurrences {
        for &node in &cone.host_nodes {
            assert!(
                seen_host_nodes.insert(node),
                "repeated canonical cones must have disjoint host interiors: {mirror_occurrences:#?}"
            );
        }
    }

    let mirror_exploration =
        explore_h7_macro_proposals(&mirror_host, &[], true, &ExplorerConfig::default());
    assert!(
        mirror_exploration
            .proposals
            .iter()
            .all(|proposal| proposal.macro_def.body.node_count() != 2),
        "Class (a) Split-port repeats must not become nontrivial H7 proposals: {:#?}",
        mirror_exploration.proposals
    );

    let width = Width::BITS_2;
    let mut clean = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let clean_delay = clean.add_node(Primitive::Delay { init: 0 });
    let clean_eq = clean.add_node(Primitive::Eqz);
    clean.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: clean_delay,
            port: 0,
        },
    );
    clean.connect(
        SignalSource::NodeOut {
            node: clean_delay,
            port: 0,
        },
        SignalSink::NodeIn {
            node: clean_eq,
            port: 0,
        },
    );
    clean.connect(
        SignalSource::NodeOut {
            node: clean_eq,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let mut dead_split = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let split = dead_split.add_node(Primitive::Split);
    let delay = dead_split.add_node(Primitive::Delay { init: 0 });
    let eq = dead_split.add_node(Primitive::Eqz);
    dead_split.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    // Split output 0 is intentionally unused.
    dead_split.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn {
            node: delay,
            port: 0,
        },
    );
    dead_split.connect(
        SignalSource::NodeOut {
            node: delay,
            port: 0,
        },
        SignalSink::NodeIn { node: eq, port: 0 },
    );
    dead_split.connect(
        SignalSource::NodeOut { node: eq, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    assert!(is_trivial_h7(&clean, &dead_split));

    assert!(is_trivial_h7(
        &split_add_sub_body(Primitive::Add),
        &split_add_sub_body(Primitive::Sub)
    ));
}

#[test]
fn sequential_split_retiming_is_proven_as_nontrivial() {
    let width = Width::BITS_2;
    let mut split_after_delay = Circuit::new(width, 1, 2, WireDelayMode::Combinational);
    let delay = split_after_delay.add_node(Primitive::Delay { init: 0 });
    let split = split_after_delay.add_node(Primitive::Split);
    split_after_delay.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: delay,
            port: 0,
        },
    );
    split_after_delay.connect(
        SignalSource::NodeOut {
            node: delay,
            port: 0,
        },
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    split_after_delay.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    split_after_delay.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::BoundaryOut(1),
    );

    let mut delays_after_split = Circuit::new(width, 1, 2, WireDelayMode::Combinational);
    let split = delays_after_split.add_node(Primitive::Split);
    let delay_a = delays_after_split.add_node(Primitive::Delay { init: 0 });
    let delay_b = delays_after_split.add_node(Primitive::Delay { init: 0 });
    delays_after_split.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    delays_after_split.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::NodeIn {
            node: delay_a,
            port: 0,
        },
    );
    delays_after_split.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn {
            node: delay_b,
            port: 0,
        },
    );
    delays_after_split.connect(
        SignalSource::NodeOut {
            node: delay_a,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    delays_after_split.connect(
        SignalSource::NodeOut {
            node: delay_b,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    assert!(!is_trivial_h7(&split_after_delay, &delays_after_split));
    let certificate = certify_from_reset(
        split_after_delay,
        delays_after_split,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0, 1],
        },
    );
    assert!(
        matches!(&certificate.outcome, ProofOutcome::ProvenSequential { .. }),
        "one-register/two-register retiming must be independently proven, got {:?}",
        certificate.outcome
    );
}
