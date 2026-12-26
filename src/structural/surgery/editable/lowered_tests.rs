//! M7a lowering against the reference paths, on smoke seeds `0..=19`.

use rand::Rng;

use super::*;
use crate::metrics::MacroDef;
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::growth::{GrowthConfig, scale_diagnostic_window};
use crate::structural::sensitivity::{
    counterfactual_sensitivity_with_comparators_audited, exact_wake_sensitivity_node_evals,
};
use crate::substrate::Width;

const SAMPLES: usize = 8;

/// Random graph of every primitive, ending in a `Sub`/`Eqz` pair that can be a comparator.
fn random_circuit(seed: u64, width: Width, mode: WireDelayMode) -> (Circuit, ComparatorTarget) {
    let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
    let mut c = Circuit::new(width, 2, 2, mode);
    // Every source feeds one sink, so a taken signal leaves the pool and `Split`s refill it.
    let mut pool = vec![SignalSource::BoundaryIn(0), SignalSource::BoundaryIn(1)];
    let mut take = |c: &mut Circuit, pool: &mut Vec<SignalSource>| {
        let mut at = rng.next_u64() as usize % pool.len();
        while pool.len() < 6 {
            let node = c.add_node(Primitive::Split);
            c.connect(pool.swap_remove(at), SignalSink::NodeIn { node, port: 0 });
            pool.extend([0, 1].map(|port| SignalSource::NodeOut { node, port }));
            at = rng.next_u64() as usize % pool.len();
        }
        pool.swap_remove(at)
    };
    let kinds = [
        Primitive::Add,
        Primitive::Sub,
        Primitive::Mul,
        Primitive::Eqz,
        Primitive::delay_zero(),
    ];
    for i in 0..8 {
        let prim = kinds[(seed as usize + i * 3 + i / 3) % kinds.len()];
        let node = c.add_node(prim);
        for port in 0..prim.input_arity() {
            let src = take(&mut c, &mut pool);
            c.connect(src, SignalSink::NodeIn { node, port });
        }
        pool.push(SignalSource::NodeOut { node, port: 0 });
    }
    let sub_node = c.add_node(Primitive::Sub);
    for port in 0..2 {
        let src = take(&mut c, &mut pool);
        c.connect(
            src,
            SignalSink::NodeIn {
                node: sub_node,
                port,
            },
        );
    }
    let eqz_node = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::NodeOut {
            node: sub_node,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_node,
            port: 0,
        },
    );
    for port in 0..2 {
        let src = take(&mut c, &mut pool);
        c.connect(src, SignalSink::BoundaryOut(port));
    }
    (c, ComparatorTarget { sub_node, eqz_node })
}

fn editable(c: Circuit) -> EditableCircuit {
    EditableCircuit::new(c, EconomyConfig::default()).unwrap()
}

/// Cached and reference results of the live state are equal, counts included.
fn assert_lowered_equals_reference(ed: &EditableCircuit, targets: &[ComparatorTarget], tick: u64) {
    let seeds = SeedBank::new(7);
    let mut reference_evals = 0;
    let reference = counterfactual_sensitivity_with_comparators_audited(
        ed.circuit(),
        ed.compiled(),
        ed.state(),
        seeds,
        tick,
        SAMPLES,
        targets,
        &mut reference_evals,
    )
    .unwrap();
    let mut evals = 0;
    let cached = ed
        .sensitivity_at(ed.state(), seeds, tick, SAMPLES, targets, &mut evals)
        .unwrap();
    assert_eq!((&cached, evals), (&reference, reference_evals));
    let wake = ed.wake_sensitivity(seeds, tick, SAMPLES, targets).unwrap();
    assert_eq!(
        (&wake.snapshot, wake.node_evals),
        (&reference, reference_evals)
    );
    let exact = exact_wake_sensitivity_node_evals(ed.circuit(), ed.compiled(), SAMPLES, targets);
    for _ in 0..2 {
        assert_eq!(ed.wake_sensitivity_node_evals(SAMPLES, targets), exact);
    }
}

#[test]
fn lowered_sensitivity_equals_reference_on_random_circuits_of_every_width() {
    for k in 1..=64u8 {
        let width = Width::new(k).unwrap();
        for mode in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
            let seed = u64::from(k) % 20;
            let (circuit, target) = random_circuit(seed, width, mode);
            let mut ed = editable(circuit);
            let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
            for tick in 0..6 {
                let frame = [0, 0].map(|_: u64| width.normalize(rng.next_u64() % 3));
                let mut out = [0u64; 2];
                ed.step(&frame, &mut out).unwrap();
                // The target set changes under an unchanged epoch.
                assert_lowered_equals_reference(&ed, &[target], tick);
                assert_lowered_equals_reference(&ed, &[], tick);
            }
            // A new structure epoch.
            ed.edit(|c| {
                Ok((0..c.node_count())
                    .map(|i| Some(NodeId(i as u32)))
                    .collect())
            })
            .unwrap();
            assert_lowered_equals_reference(&ed, &[target], 6);
        }
    }
}

#[test]
fn reuse_needs_equal_epoch_wires_and_targets_and_narrow_wires() {
    let seeds = SeedBank::new(1);
    for k in [1u8, 8, 9] {
        let width = Width::new(k).unwrap();
        let (circuit, target) = random_circuit(3, width, WireDelayMode::Combinational);
        let mut ed = editable(circuit);
        let mut out = [0u64; 2];
        ed.step(&[1, 1], &mut out).unwrap();
        let get = |ed: &EditableCircuit, targets: &[ComparatorTarget]| {
            ed.wake_sensitivity(seeds, 0, SAMPLES, targets).unwrap()
        };
        let first = get(&ed, &[target]);
        assert!(!first.reused);
        let second = get(&ed, &[target]);
        assert_eq!(second.reused, k <= 8);
        assert_eq!(
            (second.snapshot, second.node_evals),
            (first.snapshot, first.node_evals)
        );
        // Another target set.
        assert!(!get(&ed, &[]).reused);
        assert!(!get(&ed, &[target]).reused);
        // Another epoch, same graph and values.
        let regs = ed.state().registers().to_vec();
        ed.set_registers(&regs).unwrap();
        assert!(!get(&ed, &[target]).reused);
        // One input wire differs.
        let before = ed.state().wire_values().to_vec();
        ed.step(&[0, 1], &mut out).unwrap();
        assert_ne!(before, ed.state().wire_values());
        assert!(!get(&ed, &[target]).reused);
        // A clone starts without the cache.
        assert!(!get(&ed.clone(), &[target]).reused);
    }
}

fn accumulator(name: &str, width: Width) -> MacroDef {
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let add = body.add_node(Primitive::Add);
    let split = body.add_node(Primitive::Split);
    let delay = body.add_node(Primitive::delay_zero());
    let into = |node, port| SignalSink::NodeIn { node, port };
    let out = |node, port| SignalSource::NodeOut { node, port };
    body.connect(SignalSource::BoundaryIn(0), into(add, 0));
    body.connect(out(delay, 0), into(add, 1));
    body.connect(out(add, 0), into(split, 0));
    body.connect(out(split, 0), into(delay, 0));
    body.connect(out(split, 1), SignalSink::BoundaryOut(0));
    MacroDef {
        name: name.to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

/// `calls` accumulator calls, one per port.
fn calls_palette(lib: &AxiomLibrary, width: Width, calls: &[usize]) -> PaletteCircuit {
    let mut edges = Vec::new();
    for (i, _) in calls.iter().enumerate() {
        let node = NodeId(i as u32);
        edges.push(Edge {
            src: SignalSource::BoundaryIn(i as u16),
            dst: SignalSink::NodeIn { node, port: 0 },
            hops: 0,
        });
        edges.push(Edge {
            src: SignalSource::NodeOut { node, port: 0 },
            dst: SignalSink::BoundaryOut(i as u16),
            hops: 0,
        });
    }
    PaletteCircuit {
        width,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes: calls
            .iter()
            .map(|&macro_id| MacroNode::Call { macro_id })
            .collect(),
        edges,
    }
}

#[test]
fn dropping_the_atomic_step_keeps_the_private_registers() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    let a = lib
        .push_verified_level1(accumulator("a", width), Some("f".to_owned()), 0)
        .unwrap();
    let base = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let mut both = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
    both.install_transferred_axiom_library(lib.clone()).unwrap();
    both.splice_macro_call_motif(calls_palette(&lib, width, &[a]), &[], None, 1)
        .unwrap();
    let mut dropped = both.clone();
    dropped.set_atomic_shadow_always(false);

    let run = |both: &mut EditableCircuit, dropped: &mut EditableCircuit| {
        // Well past W_diag(4) ticks of the epoch.
        for t in 0..300u64 {
            let frame = [t % 7, (t * 3) % 5];
            let (mut x, mut y) = ([0u64; 2], [0u64; 2]);
            both.step(&frame, &mut x).unwrap();
            dropped.step(&frame, &mut y).unwrap();
            assert_eq!(x, y);
            assert_eq!(
                both.per_call_private_registers(),
                dropped.per_call_private_registers()
            );
            assert_eq!(both.state().registers(), dropped.state().registers());
        }
        assert_eq!(dropped.atomic_vs_expanded_mismatches(), 0);
        let window = scale_diagnostic_window(width, dropped.diagnostic_window);
        assert!(window < 300, "{window}");
        assert_eq!(dropped.atomic_window.1, window);
        assert!(!dropped.atomic_step_due());
    };
    run(&mut both, &mut dropped);

    // An edit beside the call.
    for ed in [&mut both, &mut dropped] {
        ed.edit(|c| {
            let n = c.node_count();
            let node = c.add_node(Primitive::Split);
            c.connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node, port: 0 },
                SignalSink::BoundaryOut(1),
            );
            Ok((0..n).map(|i| Some(NodeId(i as u32))).collect())
        })
        .unwrap();
    }
    run(&mut both, &mut dropped);

    // A promotion: two calls replace the graph.
    for ed in [&mut both, &mut dropped] {
        let nodes = vec![None; ed.circuit().node_count()];
        ed.splice_macro_call_motif(calls_palette(&lib, width, &[a, a]), &nodes, None, 2)
            .unwrap();
    }
    assert_eq!(both.per_call_private_registers().len(), 2);
    run(&mut both, &mut dropped);

    // A dissolution: every call is removed.
    for ed in [&mut both, &mut dropped] {
        ed.edit(|c| {
            let map = vec![None; c.node_count()];
            *c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
            Ok(map)
        })
        .unwrap();
        assert!(ed.active_palette().is_none());
    }
    let (mut x, mut y) = ([0u64; 2], [0u64; 2]);
    both.step(&[1, 2], &mut x).unwrap();
    dropped.step(&[1, 2], &mut y).unwrap();
    assert_eq!(x, y);
}
