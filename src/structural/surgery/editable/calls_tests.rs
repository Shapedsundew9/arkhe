//! A live macro call is one node (plan 3.2), on circuits with hand-placed calls.

use std::collections::BTreeSet;

use super::*;
use crate::metrics::MacroDef;
use crate::rng::SeedBank;
use crate::structural::growth::{ExcisionMode, GrowthConfig};
use crate::structural::sensitivity::{
    counterfactual_sensitivity_with_comparators_audited, exact_wake_sensitivity_node_evals,
};
use crate::substrate::Width;

fn width(bits: u8) -> Width {
    Width::new(bits).unwrap()
}

fn out(node: usize, port: u8) -> SignalSource {
    SignalSource::NodeOut {
        node: NodeId(node as u32),
        port,
    }
}

fn pin(node: usize, port: u8) -> SignalSink {
    SignalSink::NodeIn {
        node: NodeId(node as u32),
        port,
    }
}

fn define(name: &str, body: Circuit) -> MacroDef {
    MacroDef {
        name: name.to_owned(),
        input_arity: body.num_inputs(),
        output_arity: body.num_outputs(),
        wire_delay: body.wire_delay(),
        body,
    }
}

/// `y[t] = x[t] + Delay(y[t-1])`: expanded as `Add`, `Split`, `Delay`.
fn accumulator(bits: u8) -> MacroDef {
    let mut body = Circuit::new(width(bits), 1, 1, WireDelayMode::Combinational);
    let add = body.add_node(Primitive::Add).index();
    let split = body.add_node(Primitive::Split).index();
    let delay = body.add_node(Primitive::delay_zero()).index();
    body.connect(SignalSource::BoundaryIn(0), pin(add, 0));
    body.connect(out(delay, 0), pin(add, 1));
    body.connect(out(add, 0), pin(split, 0));
    body.connect(out(split, 0), pin(delay, 0));
    body.connect(out(split, 1), SignalSink::BoundaryOut(0));
    define("accumulator", body)
}

/// `(Delay(x), Eqz(x))`: expanded as `Split`, `Delay`, `Eqz`, two outputs.
fn two_taps() -> MacroDef {
    let mut body = Circuit::new(width(4), 1, 2, WireDelayMode::Combinational);
    let split = body.add_node(Primitive::Split).index();
    let delay = body.add_node(Primitive::delay_zero()).index();
    let eqz = body.add_node(Primitive::Eqz).index();
    body.connect(SignalSource::BoundaryIn(0), pin(split, 0));
    body.connect(out(split, 0), pin(delay, 0));
    body.connect(out(split, 1), pin(eqz, 0));
    body.connect(out(delay, 0), SignalSink::BoundaryOut(0));
    body.connect(out(eqz, 0), SignalSink::BoundaryOut(1));
    define("two_taps", body)
}

/// A circuit of 4 inputs and 2 outputs holding `nodes` over the library of `macros`.
fn with_calls(
    macros: Vec<MacroDef>,
    nodes: Vec<MacroNode>,
    edges: Vec<(SignalSource, SignalSink)>,
) -> EditableCircuit {
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let width = macros[0].body.width();
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    for (i, def) in macros.into_iter().enumerate() {
        lib.push_verified_level1(def, Some(format!("family_{i}")), 0)
            .unwrap();
    }
    let base = Circuit::new(width, 4, 2, WireDelayMode::Combinational);
    let mut ed = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
    ed.install_transferred_axiom_library(lib.clone()).unwrap();
    let pc = PaletteCircuit {
        width,
        num_inputs: 4,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes,
        edges: edges
            .into_iter()
            .map(|(src, dst)| Edge { src, dst, hops: 0 })
            .collect(),
    };
    ed.splice_macro_call_motif(pc, &[], None, 0).unwrap();
    // Mature, so that the dead-cone sweep sees every node.
    for node in ed.economy.nodes_mut() {
        node.juvenile_ticks = 0;
    }
    ed
}

fn call(macro_id: usize) -> MacroNode {
    MacroNode::Call { macro_id }
}

fn members(ed: &EditableCircuit) -> Vec<BTreeSet<NodeId>> {
    ed.live_call_members()
        .map(|m| m.iter().copied().collect())
        .collect()
}

fn prune(ed: &mut EditableCircuit, idle: &BTreeSet<NodeId>) -> Vec<Option<NodeId>> {
    ed.prune_zero_sensitivity_mature_nodes(idle, &[], &[], false)
        .unwrap()
}

/// Whether the build alone, without the whole-call rule, would cut a call.
fn build_cuts_a_call(ed: &EditableCircuit, idle: &BTreeSet<NodeId>) -> bool {
    let (_, map) = ed
        .build_pruned_circuit_with_mode(
            idle,
            ExcisionMode::VerifiedLocalExcision,
            ed.diagnostic_window,
            None,
        )
        .unwrap();
    !ed.partly_removed_calls(&map).is_empty()
}

#[test]
fn idle_constant_outside_a_call_that_feeds_its_add_leaves_the_call_whole() {
    // Node 1 is an idle zero feeding the accumulator; node 2 is an unrelated idle node.
    let mut ed = with_calls(
        vec![accumulator(4)],
        vec![
            call(0),
            MacroNode::Primitive(Primitive::delay_zero()),
            MacroNode::Primitive(Primitive::delay_zero()),
        ],
        vec![
            (SignalSource::BoundaryIn(1), pin(1, 0)),
            (out(1, 0), pin(0, 0)),
            (out(0, 0), SignalSink::BoundaryOut(0)),
            (SignalSource::BoundaryIn(2), pin(2, 0)),
            (out(2, 0), SignalSink::BoundaryOut(1)),
        ],
    );
    let before = members(&ed);
    assert_eq!(before[0].len(), 3);
    let n = ed.circuit().node_count();
    let delays: BTreeSet<NodeId> = (0..n)
        .map(|i| NodeId(i as u32))
        .filter(|id| !before[0].contains(id))
        .collect();
    assert_eq!(delays.len(), 2);
    assert!(build_cuts_a_call(&ed, &delays));

    let map = prune(&mut ed, &delays);
    // Only the unrelated node goes; the call and its feeder stay.
    assert_eq!(map.iter().filter(|m| m.is_none()).count(), 1);
    assert!(before[0].iter().all(|m| map[m.index()].is_some()));
    assert_eq!(members(&ed)[0].len(), 3);
}

#[test]
fn a_call_with_some_idle_members_stays_and_a_wholly_idle_call_goes() {
    let mut ed = with_calls(
        vec![accumulator(4)],
        vec![call(0)],
        vec![
            (SignalSource::BoundaryIn(0), pin(0, 0)),
            (out(0, 0), SignalSink::BoundaryOut(0)),
        ],
    );
    let all = members(&ed).remove(0);
    for &member in &all {
        let mut some = all.clone();
        some.remove(&member);
        for idle in [BTreeSet::from([member]), some] {
            let mut kept = idle.clone();
            ed.retain_whole_calls(&mut kept);
            assert!(kept.is_empty());
            assert!(prune(&mut ed, &idle).iter().all(Option::is_some));
            assert_eq!(ed.circuit().node_count(), 3);
        }
    }
    assert!(prune(&mut ed, &all).iter().all(Option::is_none));
    assert!(members(&ed).is_empty());
}

#[test]
fn a_call_output_read_only_by_an_idle_node_is_never_cut() {
    let mut ed = with_calls(
        vec![two_taps()],
        vec![call(0), MacroNode::Primitive(Primitive::delay_zero())],
        vec![
            (SignalSource::BoundaryIn(0), pin(0, 0)),
            (out(0, 0), SignalSink::BoundaryOut(0)),
            (out(0, 1), pin(1, 0)),
            (out(1, 0), SignalSink::BoundaryOut(1)),
        ],
    );
    let taps = members(&ed).remove(0);
    let reader: BTreeSet<NodeId> = (0..ed.circuit().node_count())
        .map(|i| NodeId(i as u32))
        .filter(|id| !taps.contains(id))
        .collect();
    assert!(build_cuts_a_call(&ed, &reader));
    assert!(prune(&mut ed, &reader).iter().all(Option::is_some));
    assert_eq!(members(&ed), vec![taps]);
}

#[test]
fn skipped_members_are_charged_the_expanded_price() {
    for bits in 1..=10u8 {
        let mut ed = with_calls(
            vec![accumulator(bits)],
            vec![call(0)],
            vec![
                (SignalSource::BoundaryIn(0), pin(0, 0)),
                (out(0, 0), SignalSink::BoundaryOut(0)),
            ],
        );
        ed.step(&[1, 0, 0, 0], &mut [0; 2]).unwrap();
        let mut full_evals = 0;
        let full = counterfactual_sensitivity_with_comparators_audited(
            ed.circuit(),
            ed.compiled(),
            ed.state(),
            SeedBank::new(3),
            1,
            8,
            &[],
            &mut full_evals,
        )
        .unwrap();
        let first = ed.wake_sensitivity(SeedBank::new(3), 1, 8, &[]).unwrap();
        assert_eq!(first.node_evals, full_evals, "k={bits}");
        assert_eq!(
            first.node_evals,
            exact_wake_sensitivity_node_evals(ed.circuit(), ed.compiled(), 8, &[])
        );
        let mut sim_evals = 0;
        ed.sensitivity_at(ed.state(), SeedBank::new(3), 1, 8, &[], &mut sim_evals)
            .unwrap();
        assert_eq!(sim_evals, full_evals, "k={bits}");

        // Only the `Split` leaves the call or drives its register.
        let zeroed: Vec<usize> = ed.live_call_members().next().unwrap()[..]
            .iter()
            .map(|m| m.index())
            .filter(|&i| ed.circuit().nodes()[i] != Primitive::Split)
            .collect();
        for node in 0..ed.circuit().node_count() {
            let skipped = bits <= 8 && zeroed.contains(&node);
            for (got, want) in [
                (
                    &first.snapshot.base.output_by_node,
                    &full.base.output_by_node,
                ),
                (&first.snapshot.base.latch_by_node, &full.base.latch_by_node),
            ] {
                if skipped {
                    assert!(got[node].iter().all(|&s| s == 0.0));
                } else {
                    assert_eq!(got[node], want[node]);
                }
            }
        }
        match bits {
            // Cone of the `Add` is one operation, of the `Delay` two: 2 + 3 runs per candidate.
            1..=4 => assert_eq!(first.skipped_node_evals, 5 * ((1 << bits) - 1)),
            // The tree method: one run of each operation in the cone.
            5..=8 => assert_eq!(first.skipped_node_evals, 3),
            _ => assert_eq!(first.skipped_node_evals, 0),
        }
        let again = ed.wake_sensitivity(SeedBank::new(3), 2, 8, &[]).unwrap();
        assert_eq!(again.reused, bits <= 8);
        if again.reused {
            assert_eq!(
                (again.node_evals, again.skipped_node_evals),
                (full_evals, 0)
            );
        }
    }
}
