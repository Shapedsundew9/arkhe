use std::collections::BTreeSet;

use crate::metrics::circuit_code_bits_with_tax;
use crate::structural::economy::EconomyConfig;
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

use super::{EditableCircuit, MarginalDebtLedger};

fn oscillator_circuit() -> (Circuit, [NodeId; 5]) {
    let mut circuit = Circuit::new(Width::BITS_2, 0, 2, WireDelayMode::TicksPerHop);
    let delay0 = circuit.add_node(Primitive::delay_zero());
    let split0 = circuit.add_node(Primitive::Split);
    let removable = circuit.add_node(Primitive::Eqz);
    let delay1 = circuit.add_node(Primitive::delay_zero());
    let split1 = circuit.add_node(Primitive::Split);
    for (source, sink) in [
        (
            SignalSource::NodeOut {
                node: delay0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: split0,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: split0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: delay0,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: split0,
                port: 1,
            },
            SignalSink::BoundaryOut(0),
        ),
        (
            SignalSource::NodeOut {
                node: delay1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: removable,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: removable,
                port: 0,
            },
            SignalSink::NodeIn {
                node: split1,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: split1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: delay1,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: split1,
                port: 1,
            },
            SignalSink::BoundaryOut(1),
        ),
    ] {
        circuit.connect(source, sink);
    }
    (circuit, [delay0, split0, removable, delay1, split1])
}

#[test]
fn recompilation_preserves_delay_phase_and_unchanged_hop_registers() {
    let (circuit, nodes) = oscillator_circuit();
    let mut editable = EditableCircuit::new(circuit, EconomyConfig::default()).unwrap();
    let compiled = editable.compiled().clone();
    editable
        .state_mut()
        .set_registers(&compiled, &[1, 2, 3, 0, 1, 2, 3, 0, 1])
        .unwrap();

    let mapping = editable
        .edit(|circuit| {
            let mapping = circuit.remove_nodes(&BTreeSet::from([nodes[2]]));
            let source = mapping[nodes[3].index()].unwrap();
            let sink = mapping[nodes[4].index()].unwrap();
            circuit.connect(
                SignalSource::NodeOut {
                    node: source,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: sink,
                    port: 0,
                },
            );
            Ok(mapping)
        })
        .unwrap();

    assert_eq!(mapping[nodes[2].index()], None);
    assert_eq!(editable.state().registers(), &[1, 2, 3, 0, 1, 0, 1, 0]);
    assert!(editable.circuit().compile().is_ok());
}

#[test]
fn pruning_zero_corrector_bypasses_add_and_preserves_surviving_state() {
    let mut circuit = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let base_delay = circuit.add_node(Primitive::delay_zero());
    let base_split = circuit.add_node(Primitive::Split);
    let zero_delay = circuit.add_node(Primitive::delay_zero());
    let zero_split = circuit.add_node(Primitive::Split);
    let corrector_add = circuit.add_node(Primitive::Add);
    for (source, sink) in [
        (
            SignalSource::NodeOut {
                node: base_delay,
                port: 0,
            },
            SignalSink::NodeIn {
                node: base_split,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: base_split,
                port: 0,
            },
            SignalSink::NodeIn {
                node: base_delay,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: zero_delay,
                port: 0,
            },
            SignalSink::NodeIn {
                node: zero_split,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: zero_split,
                port: 0,
            },
            SignalSink::NodeIn {
                node: zero_delay,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: base_split,
                port: 1,
            },
            SignalSink::NodeIn {
                node: corrector_add,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: zero_split,
                port: 1,
            },
            SignalSink::NodeIn {
                node: corrector_add,
                port: 1,
            },
        ),
        (
            SignalSource::NodeOut {
                node: corrector_add,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        ),
    ] {
        circuit.connect(source, sink);
    }
    let economy_config = EconomyConfig {
        initial_energy: 0.1,
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(circuit, economy_config).unwrap();
    let compiled = editable.compiled().clone();
    editable
        .state_mut()
        .set_registers(&compiled, &[1, 0])
        .unwrap();
    editable
        .economy_mut()
        .apply_tick(&[0.0], &[vec![0.0; 5]], &[0.0, 0.0, 0.2, 0.0, 0.0])
        .unwrap();

    let mapping = editable.prune_starved_nodes().unwrap();

    assert_eq!(mapping[zero_delay.index()], None);
    assert_eq!(mapping[zero_split.index()], None);
    assert_eq!(mapping[corrector_add.index()], None);
    assert_eq!(editable.state().registers(), &[1]);
    let mut output = [0];
    let compiled = editable.compiled().clone();
    editable
        .state_mut()
        .step(&compiled, &[], &mut output)
        .unwrap();
    assert_eq!(output, [1], "edges: {:?}", editable.circuit().edges());
}

#[test]
fn coordinate_free_stacking_eqz_and_addself() {
    use crate::structural::graph_edit::{stack_output_binary_op, tap_source};
    let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);

    // 1. First neuron: Eqz(x) connected to BoundaryOut(0)
    let eqz = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    stack_output_binary_op(
        &mut circuit,
        Primitive::Add,
        0,
        SignalSource::NodeOut { node: eqz, port: 0 },
    );

    assert!(circuit.compile().is_ok());

    // 2. Stack corrector: AddSelf(x) = x + x (mod 4)
    let tapped = tap_source(&mut circuit, SignalSource::BoundaryIn(0));
    let split_self = circuit.add_node(Primitive::Split);
    let add_self = circuit.add_node(Primitive::Add);
    circuit.connect(
        tapped,
        SignalSink::NodeIn {
            node: split_self,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_self,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add_self,
            port: 0,
        },
    );
    let tapped_self = tap_source(
        &mut circuit,
        SignalSource::NodeOut {
            node: split_self,
            port: 1,
        },
    );
    circuit.connect(
        tapped_self,
        SignalSink::NodeIn {
            node: add_self,
            port: 1,
        },
    );

    stack_output_binary_op(
        &mut circuit,
        Primitive::Add,
        0,
        SignalSource::NodeOut {
            node: add_self,
            port: 0,
        },
    );

    let compiled = circuit.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut out = [0u64];

    // Verify truth table: EQZ(x) + 2x (mod 4)
    // x = 0: 1 + 0 = 1
    // x = 1: 0 + 2 = 2
    // x = 2: 0 + 4 = 0
    // x = 3: 0 + 6 = 2
    let expected = [1, 2, 0, 2];
    for (x, &exp) in expected.iter().enumerate() {
        state.step(&compiled, &[x as u64], &mut out).unwrap();
        assert_eq!(out[0], exp, "x={x}: expected {exp}, got {}", out[0]);
    }
}

#[test]
fn marginal_debt_ledger_telescoping_exact_conservation() {
    let mut ledger = MarginalDebtLedger::new();
    let mut circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);

    // Step 1: Add node 0
    let n0 = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: n0, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: n0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    ledger.on_sprout(&circuit, true, &[None]);
    let l1 = circuit_code_bits_with_tax(&circuit, 0, true);
    assert!((ledger.node_debts.iter().sum::<f64>() - l1).abs() < 1e-12);

    // Step 2: Add node 1 (Delay)
    let _ = circuit.add_node(Primitive::Delay { init: 0 });
    ledger.on_sprout(&circuit, true, &[Some(NodeId(0)), None]);
    let l2 = circuit_code_bits_with_tax(&circuit, 0, true);
    assert!((ledger.node_debts.iter().sum::<f64>() - l2).abs() < 1e-12);
}

#[test]
fn prune_zero_sensitivity_mature_nodes_excises_idle_const_loop() {
    let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let eqz = circuit.add_node(Primitive::Eqz);
    let zero_delay = circuit.add_node(Primitive::Delay { init: 0 });
    let zero_split = circuit.add_node(Primitive::Split);
    let add = circuit.add_node(Primitive::Add);

    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: zero_delay,
            port: 0,
        },
        SignalSink::NodeIn {
            node: zero_split,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: zero_split,
            port: 0,
        },
        SignalSink::NodeIn {
            node: zero_delay,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: zero_split,
            port: 1,
        },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let economy_config = EconomyConfig {
        initial_energy: 10.0,
        juvenile_ticks: 10,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(circuit, economy_config).unwrap();

    let mut past_inputs = Vec::new();
    let mut past_preds = Vec::new();
    for t in 0..64 {
        let x = (t % 4) as u64;
        let mut out = [0u64];
        let compiled = editable.compiled().clone();
        editable
            .state_mut()
            .step(&compiled, &[x], &mut out)
            .unwrap();
        past_inputs.push(vec![x]);
        past_preds.push(out.to_vec());
    }

    let mut idle_nodes = BTreeSet::new();
    idle_nodes.insert(zero_delay);
    idle_nodes.insert(zero_split);

    let mapping = editable
        .prune_zero_sensitivity_mature_nodes(&idle_nodes, &past_inputs, &past_preds, true)
        .unwrap();

    assert_eq!(mapping[zero_delay.index()], None);
    assert_eq!(mapping[zero_split.index()], None);
    assert_eq!(mapping[add.index()], None);
    assert!(mapping[eqz.index()].is_some());

    // Verify output is bit-exact to original truth table
    let compiled = editable.compiled().clone();
    for x in 0..4u64 {
        let mut out = [0u64];
        editable
            .state_mut()
            .step(&compiled, &[x], &mut out)
            .unwrap();
        let exp = if x == 0 { 1 } else { 0 };
        assert_eq!(out[0], exp);
    }
}

#[test]
fn d1b1_retains_comparator_cone_and_prunes_truly_idle_node() {
    let mut circuit = Circuit::new(Width::BITS_1, 3, 1, WireDelayMode::Combinational);
    let p_d = circuit.add_node(Primitive::Delay { init: 0 });
    let split_p = circuit.add_node(Primitive::Split);
    let a_d1 = circuit.add_node(Primitive::Delay { init: 0 });
    let a_d2 = circuit.add_node(Primitive::Delay { init: 0 });
    let sub = circuit.add_node(Primitive::Sub);
    let eqz = circuit.add_node(Primitive::Eqz);
    let dead_idle = circuit.add_node(Primitive::Delay { init: 0 });

    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: p_d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: p_d, port: 0 },
        SignalSink::NodeIn {
            node: split_p,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: a_d1,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: a_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d2,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: a_d2,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn {
            node: dead_idle,
            port: 0,
        },
    );

    let mut editable = EditableCircuit::new(circuit, EconomyConfig::default()).unwrap();
    editable
        .register_comparator(sub, eqz, 0, 0b01, 0b10)
        .unwrap();

    // Warm up Delay latches, then record an aligned periodic window so staged replay matches state.
    let compiled_init = editable.compiled().clone();
    for t in 0..4u64 {
        let mut out = [0u64];
        editable
            .state_mut()
            .step(&compiled_init, &[t % 2, (t + 1) % 2, t % 2], &mut out)
            .unwrap();
    }
    let mut past_inputs = Vec::new();
    let mut past_preds = Vec::new();
    for t in 4..36u64 {
        let x0 = t % 2;
        let x1 = (t + 1) % 2;
        let mut out = [0u64];
        editable
            .state_mut()
            .step(&compiled_init, &[x0, x1, x0], &mut out)
            .unwrap();
        past_inputs.push(vec![x0, x1, x0]);
        past_preds.push(out.to_vec());
    }

    // Simulate caller passing all non-boundary-sensitive nodes in idle_nodes.
    let mut idle_nodes = BTreeSet::new();
    idle_nodes.insert(a_d1);
    idle_nodes.insert(a_d2);
    idle_nodes.insert(sub);
    idle_nodes.insert(eqz);
    idle_nodes.insert(dead_idle);

    let mapping = editable
        .prune_zero_sensitivity_mature_nodes(&idle_nodes, &past_inputs, &past_preds, true)
        .unwrap();

    assert_eq!(mapping[dead_idle.index()], None);
    let new_sub = mapping[sub.index()].expect("sub_node must survive D1b.1");
    let new_eqz = mapping[eqz.index()].expect("eqz_node must survive D1b.1");
    assert!(
        mapping[a_d1.index()].is_some(),
        "alt delay 1 must survive D1b.1"
    );
    assert!(
        mapping[a_d2.index()].is_some(),
        "alt delay 2 must survive D1b.1"
    );
    assert_eq!(editable.economy().comparators().len(), 1);
    assert_eq!(editable.economy().comparators()[0].sub_node, new_sub);
    assert_eq!(editable.economy().comparators()[0].eqz_node, new_eqz);
}

#[test]
fn inactive_zero_alt_does_not_bypass_registered_comparator_sub_node() {
    let mut circuit = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let p_d = circuit.add_node(Primitive::Delay { init: 0 });
    let split_p = circuit.add_node(Primitive::Split);
    let zero_alt = circuit.add_node(Primitive::Delay { init: 0 });
    let sub = circuit.add_node(Primitive::Sub);
    let eqz = circuit.add_node(Primitive::Eqz);

    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: p_d, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: p_d, port: 0 },
        SignalSink::NodeIn {
            node: split_p,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split_p,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: zero_alt,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: zero_alt,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );

    let config = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(circuit, config).unwrap();
    editable
        .register_comparator(sub, eqz, 0, 0b01, 0b10)
        .unwrap();

    // Force zero_alt to starve while primary keeps positive energy (zero_alt never emitted non-zero).
    editable.economy_mut().nodes_mut()[zero_alt.index()].energy = 0.0;
    let mapping = editable.prune_starved_nodes().unwrap();

    assert_eq!(mapping[zero_alt.index()], None);
    assert_eq!(mapping[sub.index()], None);
    assert_eq!(mapping[eqz.index()], None);
    assert_eq!(mapping[split_p.index()], None);
    assert!(mapping[p_d.index()].is_some());
    assert!(editable.economy().comparators().is_empty());
    assert_eq!(editable.circuit().node_count(), 1);
}
