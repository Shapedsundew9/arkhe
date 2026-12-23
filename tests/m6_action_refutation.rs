//! M6 Phase 3: action ports, interventional state and sequential refutation.

use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use arkhe::structural::{EconomyConfig, EditableCircuit, GrowthConfig, stack_output_binary_op};
use arkhe::substrate::{
    Circuit, Edge, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};

fn add_macro(width: Width) -> MacroDef {
    let mut body = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let node = body.add_node(Primitive::Add);
    for port in 0..2u8 {
        body.connect(
            SignalSource::BoundaryIn(u16::from(port)),
            SignalSink::NodeIn { node, port },
        );
    }
    body.connect(
        SignalSource::NodeOut { node, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "add_pair".to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

/// Appends `Call(macro_id)` over `inputs` driving `BoundaryOut(out)`.
fn push_call(pc: &mut PaletteCircuit, macro_id: usize, inputs: [u16; 2], out: u16) {
    let node = NodeId(u32::try_from(pc.nodes.len()).unwrap());
    pc.nodes.push(MacroNode::Call { macro_id });
    for (port, input) in (0u8..).zip(inputs) {
        pc.edges.push(Edge {
            src: SignalSource::BoundaryIn(input),
            dst: SignalSink::NodeIn { node, port },
            hops: 0,
        });
    }
    pc.edges.push(Edge {
        src: SignalSource::NodeOut { node, port: 0 },
        dst: SignalSink::BoundaryOut(out),
        hops: 0,
    });
}

#[test]
fn action_port_count_survives_macro_splice_promotion_and_edit() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    let id = lib
        .push_verified_level1(add_macro(width), Some("family".to_owned()), 0)
        .unwrap();
    let base = Circuit::new(width, 5, 2, WireDelayMode::Combinational).with_action_outputs(1);
    let mut editable = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
    editable
        .install_transferred_axiom_library(lib.clone())
        .unwrap();
    let assert_kept = |ed: &EditableCircuit, calls: usize| {
        assert_eq!(ed.circuit().action_output_count(), 1);
        let pc = ed.active_palette().expect("palette kept");
        let live = pc.nodes.iter();
        assert_eq!(
            live.filter(|n| matches!(n, MacroNode::Call { .. })).count(),
            calls
        );
    };

    let mut first = PaletteCircuit {
        width,
        num_inputs: 5,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    push_call(&mut first, id, [0, 1], 0);
    editable
        .splice_macro_call_motif(first, &[], None, 64)
        .unwrap();
    assert_kept(&editable, 1);

    let mut second = editable.current_palette_circuit_over_library();
    push_call(&mut second, id, [2, 3], 1);
    let identity = |ed: &EditableCircuit| -> Vec<Option<NodeId>> {
        (0..ed.circuit().node_count())
            .map(|i| Some(NodeId(u32::try_from(i).unwrap())))
            .collect()
    };
    let map = identity(&editable);
    let registers = expand_macros_to_primitives(&second)
        .unwrap()
        .compile()
        .unwrap()
        .total_registers();
    editable
        .apply_macro_promotion(second, &map, &vec![0; registers])
        .unwrap();
    assert_kept(&editable, 2);

    let map = identity(&editable);
    editable
        .edit(|circuit| {
            stack_output_binary_op(circuit, Primitive::Add, 1, SignalSource::BoundaryIn(4));
            Ok(map.clone())
        })
        .unwrap();
    assert_kept(&editable, 2);
}
