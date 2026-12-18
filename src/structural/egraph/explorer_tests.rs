use super::*;
use crate::metrics::MacroDef;
use crate::metrics::expand_macros_to_primitives;
use crate::structural::proof_checker::{
    ProofBudget, verify_axiom_library, verify_palette_circuit_disjoint_call_registers,
};
use crate::substrate::{Edge, Primitive, SignalSink, SignalSource, Width};

fn tap_sum_macro(width: Width, with_eqz: bool) -> MacroDef {
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::Delay { init: 0 });
    let s = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::Delay { init: 0 });
    let add = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s, port: 1 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    if with_eqz {
        let eqz = body.add_node(Primitive::Eqz);
        body.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: eqz, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
    } else {
        body.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
    }
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: if with_eqz {
            "m_eqz_delay".to_owned()
        } else {
            "m_delay_sum".to_owned()
        },
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

#[test]
fn level2_hierarchical_explorer_factors_composite_calls_and_respects_toggle() {
    let width = Width::BITS_2;
    let m1 = tap_sum_macro(width, false);
    let m2 = tap_sum_macro(width, true);
    let mut lib = AxiomLibrary::new(true);
    let id1 = lib
        .push_verified_level1(m1, Some("source_a".to_owned()), 0)
        .unwrap();
    let id2 = lib
        .push_verified_level1(m2, Some("source_b".to_owned()), 0)
        .unwrap();

    // Build 3 disjoint grounded instances of Add(M1(in_a), M2(in_b)), with instance 1 port-swapped.
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    for inst in 0..3u16 {
        let base = NodeId((nodes.len()) as u32);
        nodes.push(MacroNode::Call { macro_id: id1 }); // base + 0
        nodes.push(MacroNode::Call { macro_id: id2 }); // base + 1
        nodes.push(MacroNode::Primitive(Primitive::Add)); // base + 2
        let in_a = inst * 2;
        let in_b = inst * 2 + 1;
        edges.push(Edge {
            src: SignalSource::BoundaryIn(in_a),
            dst: SignalSink::NodeIn {
                node: base,
                port: 0,
            },
            hops: 0,
        });
        edges.push(Edge {
            src: SignalSource::BoundaryIn(in_b),
            dst: SignalSink::NodeIn {
                node: NodeId(base.0 + 1),
                port: 0,
            },
            hops: 0,
        });
        let (p0, p1) = if inst == 1 { (1, 0) } else { (0, 1) };
        edges.push(Edge {
            src: SignalSource::NodeOut {
                node: base,
                port: 0,
            },
            dst: SignalSink::NodeIn {
                node: NodeId(base.0 + 2),
                port: p0,
            },
            hops: 0,
        });
        edges.push(Edge {
            src: SignalSource::NodeOut {
                node: NodeId(base.0 + 1),
                port: 0,
            },
            dst: SignalSink::NodeIn {
                node: NodeId(base.0 + 2),
                port: p1,
            },
            hops: 0,
        });
        edges.push(Edge {
            src: SignalSource::NodeOut {
                node: NodeId(base.0 + 2),
                port: 0,
            },
            dst: SignalSink::BoundaryOut(inst),
            hops: 0,
        });
    }
    let host_pc = PaletteCircuit {
        width,
        num_inputs: 6,
        num_outputs: 3,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes,
        edges,
    };
    let expanded = expand_macros_to_primitives(&host_pc).unwrap();

    let off = explore_level2_hierarchical_proposals_budgeted(
        &lib,
        &host_pc,
        &expanded,
        &[],
        true,
        &ExplorerConfig::default(),
        None,
        ConsolidationWorkRates::canonical_v1(),
        None,
        0,
    );
    assert!(off.proposals.is_empty());

    let cfg = ExplorerConfig {
        palette_transfer_enabled: true,
        ..ExplorerConfig::default()
    };
    let res = explore_level2_hierarchical_proposals_budgeted(
        &lib,
        &host_pc,
        &expanded,
        &[],
        true,
        &cfg,
        None,
        ConsolidationWorkRates::canonical_v1(),
        None,
        0,
    );
    assert!(
        !res.proposals.is_empty(),
        "expected Level-2 hierarchical proposal, telemetry={:?}",
        res.telemetry
    );
    let prop = &res.proposals[0];
    assert!(prop.reuse_depth >= 2);
    assert!(prop.base.structural_cost.net_savings_bits > 0.0);
    assert_eq!(prop.base.target_origins.len(), 3);
    assert!(verify_palette_circuit_disjoint_call_registers(&prop.promoted_palette_circuit).is_ok());

    let mut next_lib = lib.clone();
    let caller_id = next_lib
        .push_verified_hierarchical(
            prop.base.macro_def.name.clone(),
            width,
            prop.base.macro_def.input_arity,
            prop.base.macro_def.output_arity,
            WireDelayMode::Combinational,
            prop.hierarchical_body.nodes.clone(),
            prop.hierarchical_body.edges.clone(),
            None,
            0,
        )
        .unwrap();
    assert_eq!(caller_id, 2);
    assert_eq!(next_lib.max_reuse_depth(), 2);
    assert!(next_lib.validate_acyclic().is_ok());
    assert!(verify_axiom_library(&next_lib, ProofBudget::default()).is_ok());
}
