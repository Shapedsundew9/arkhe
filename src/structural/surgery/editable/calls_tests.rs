//! A live macro call is one node (plan 3.2), on circuits with hand-placed calls.

use std::collections::BTreeSet;

use super::*;
use crate::metrics::MacroDef;
use crate::rng::SeedBank;
use crate::structural::growth::{ExcisionMode, GrowthConfig};
use crate::structural::sensitivity::{
    CausalAncestry, ComparatorSensitivitySnapshot, assemble_causal_ancestry,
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

/// Sensitivity of the live state and the ancestry under `eligibility`, as a live tick takes them.
fn ancestry(
    ed: &EditableCircuit,
    eligibility: &[Vec<f64>],
) -> (ComparatorSensitivitySnapshot, CausalAncestry) {
    let snapshot = ed
        .wake_sensitivity(SeedBank::new(3), 1, 8, &[])
        .unwrap()
        .snapshot;
    let ancestry = ed
        .causal_ancestry(
            ed.state(),
            &snapshot.base,
            &ed.economy().activity(),
            eligibility,
            0.9,
        )
        .unwrap();
    (snapshot, ancestry)
}

/// [`ancestry`] by the free function, which knows no calls.
fn primitive_ancestry(
    ed: &EditableCircuit,
    snapshot: &ComparatorSensitivitySnapshot,
    eligibility: &[Vec<f64>],
) -> CausalAncestry {
    assemble_causal_ancestry(
        ed.circuit(),
        ed.compiled(),
        ed.state(),
        &snapshot.base,
        &ed.economy().activity(),
        eligibility,
        0.9,
    )
    .unwrap()
}

fn eligibility(ed: &EditableCircuit, seed: u64) -> Vec<Vec<f64>> {
    let n = ed.circuit().node_count() as u64;
    (0..ed.compiled().total_registers() as u64)
        .map(|r| {
            (0..n)
                .map(|i| ((seed + 3 * r + i) % 5) as f64 / 40.0)
                .collect()
        })
        .collect()
}

#[test]
fn a_one_node_call_has_the_ancestry_of_its_primitive() {
    for seed in 0..=19u64 {
        let mut body = Circuit::new(width(4), 2, 1, WireDelayMode::Combinational);
        let add = body.add_node(Primitive::Add).index();
        body.connect(SignalSource::BoundaryIn(0), pin(add, 0));
        body.connect(SignalSource::BoundaryIn(1), pin(add, 1));
        body.connect(out(add, 0), SignalSink::BoundaryOut(0));
        let mut ed = with_calls(
            vec![define("add", body)],
            vec![MacroNode::Primitive(Primitive::delay_zero()), call(0)],
            vec![
                (SignalSource::BoundaryIn(0), pin(0, 0)),
                (out(0, 0), pin(1, 0)),
                (SignalSource::BoundaryIn(1), pin(1, 1)),
                (out(1, 0), SignalSink::BoundaryOut(0)),
            ],
        );
        ed.step(&[seed % 16, 3, 0, 0], &mut [0; 2]).unwrap();
        ed.step(&[5, seed % 7, 0, 0], &mut [0; 2]).unwrap();
        assert_eq!(members(&ed)[0].len(), 1);
        let elig = eligibility(&ed, seed);
        let (snapshot, got) = ancestry(&ed, &elig);
        assert_eq!(
            got,
            primitive_ancestry(&ed, &snapshot, &elig),
            "seed {seed}"
        );
    }
}

#[test]
fn an_output_node_passes_unscaled_ancestry_to_a_member_it_feeds() {
    // out0 = Split(x), out1 = Eqz(x): the `Split` drives an output and feeds the `Eqz`.
    let mut body = Circuit::new(width(4), 1, 2, WireDelayMode::Combinational);
    let split = body.add_node(Primitive::Split).index();
    let eqz = body.add_node(Primitive::Eqz).index();
    body.connect(SignalSource::BoundaryIn(0), pin(split, 0));
    body.connect(out(split, 0), SignalSink::BoundaryOut(0));
    body.connect(out(split, 1), pin(eqz, 0));
    body.connect(out(eqz, 0), SignalSink::BoundaryOut(1));
    let mut ed = with_calls(
        vec![define("tap_eqz", body)],
        vec![MacroNode::Primitive(Primitive::delay_zero()), call(0)],
        vec![
            (SignalSource::BoundaryIn(0), pin(0, 0)),
            (out(0, 0), pin(1, 0)),
            (out(1, 0), SignalSink::BoundaryOut(0)),
            (out(1, 1), SignalSink::BoundaryOut(1)),
        ],
    );
    for seed in 0..=19u64 {
        ed.step(&[1 + seed % 15, 0, 0, 0], &mut [0; 2]).unwrap();
        ed.step(&[1, 0, 0, 0], &mut [0; 2]).unwrap();
        let elig = vec![vec![0.0; 3]];
        let (snapshot, got) = ancestry(&ed, &elig);
        let call = members(&ed).remove(0);
        let outside = (0..3).find(|i| !call.contains(&NodeId(*i))).unwrap() as usize;
        let [split, eqz] = [Primitive::Split, Primitive::Eqz].map(|p| {
            call.iter()
                .map(|m| m.index())
                .find(|&m| ed.circuit().nodes()[m] == p)
                .unwrap()
        });
        let rows = &snapshot.base.output_by_node;
        assert!(rows[split][1] < 1.0 && rows[outside][1] > 0.0);
        // The delay's share of port 1 is not scaled by the `Split`'s own sensitivity to port 1.
        assert_eq!(got.port_shares[1][outside], rows[eqz][1] * rows[outside][1]);
        for &member in &[split, eqz] {
            assert_eq!(got.port_shares[1][member], rows[eqz][1] / 2.0);
            assert_eq!(got.port_shares[0][member], rows[split][0] / 2.0);
        }
    }
}

#[test]
fn an_internal_delay_passes_its_trace_without_its_sensitivity() {
    // y = Eqz(Delay(x)).
    let mut body = Circuit::new(width(4), 1, 1, WireDelayMode::Combinational);
    let delay = body.add_node(Primitive::delay_zero()).index();
    let eqz = body.add_node(Primitive::Eqz).index();
    body.connect(SignalSource::BoundaryIn(0), pin(delay, 0));
    body.connect(out(delay, 0), pin(eqz, 0));
    body.connect(out(eqz, 0), SignalSink::BoundaryOut(0));
    let mut ed = with_calls(
        vec![define("late_eqz", body)],
        vec![call(0), MacroNode::Primitive(Primitive::Eqz)],
        vec![
            (SignalSource::BoundaryIn(0), pin(0, 0)),
            (out(0, 0), SignalSink::BoundaryOut(0)),
            (SignalSource::BoundaryIn(1), pin(1, 0)),
            (out(1, 0), SignalSink::BoundaryOut(1)),
        ],
    );
    let call = members(&ed).remove(0);
    let outside = (0..3).find(|i| !call.contains(&NodeId(*i))).unwrap() as usize;
    for seed in 0..=19u64 {
        ed.step(&[1 + seed % 15, 0, 0, 0], &mut [0; 2]).unwrap();
        let trace = 0.1 + seed as f64 / 40.0;
        let mut elig = vec![vec![0.0; 3]];
        elig[0][outside] = trace;
        let (snapshot, got) = ancestry(&ed, &elig);
        let exit = call
            .iter()
            .map(|m| m.index())
            .find(|&m| ed.circuit().nodes()[m] == Primitive::Eqz)
            .unwrap();
        let s = snapshot.base.output_by_node[exit][0];
        assert!(s > 0.0);
        assert_eq!(got.port_shares[0][outside], s * (0.9 * trace));
        for member in &call {
            assert_eq!(got.port_shares[0][member.index()], s / 2.0);
        }
    }
}

#[test]
fn without_calls_every_call_rule_is_the_identity() {
    for seed in 0..=19u64 {
        let mut ed = with_calls(
            vec![accumulator(4)],
            vec![
                MacroNode::Primitive(Primitive::delay_zero()),
                MacroNode::Primitive(Primitive::Eqz),
            ],
            vec![
                (SignalSource::BoundaryIn(0), pin(0, 0)),
                (out(0, 0), pin(1, 0)),
                (out(1, 0), SignalSink::BoundaryOut(0)),
            ],
        );
        ed.step(&[seed % 16, 0, 0, 0], &mut [0; 2]).unwrap();
        assert!(members(&ed).is_empty() && ed.call_rows_needed().is_none());
        assert!(ed.call_code_shares(true).is_empty());

        let elig = eligibility(&ed, seed);
        let (snapshot, got) = ancestry(&ed, &elig);
        assert_eq!(got, primitive_ancestry(&ed, &snapshot, &elig));
        let wake = ed.wake_sensitivity(SeedBank::new(3), 1, 8, &[]).unwrap();
        assert_eq!(wake.skipped_node_evals, 0);

        let mut ledger = MarginalDebtLedger::new();
        ledger.node_debts = vec![seed as f64, 0.3];
        ledger.debt_paid = vec![false, true];
        ed.equalise_call_debts(&mut ledger);
        assert_eq!(ledger.node_debts, [seed as f64, 0.3]);
        assert_eq!(ledger.debt_paid, [false, true]);
        ed.economy.nodes_mut()[0].juvenile_ticks = 7;
        ed.equalise_call_juvenile_ticks();
        assert_eq!(ed.economy.nodes()[0].juvenile_ticks, 7);
        assert_eq!(ed.economy.nodes()[1].juvenile_ticks, 0);
        let mut sensitive = [seed % 2 == 0, false];
        ed.share_call_verdicts(&mut sensitive);
        assert_eq!(sensitive, [seed % 2 == 0, false]);
        let mut set = BTreeSet::from([NodeId(1)]);
        ed.retain_whole_calls(&mut set);
        assert_eq!(set, BTreeSet::from([NodeId(1)]));
    }
}

#[test]
fn a_simulated_tick_and_a_live_tick_have_the_same_ancestry() {
    let mut ed = with_calls(
        vec![accumulator(4), two_taps()],
        vec![call(0), call(1)],
        vec![
            (SignalSource::BoundaryIn(0), pin(0, 0)),
            (out(0, 0), pin(1, 0)),
            (out(1, 0), SignalSink::BoundaryOut(0)),
            (out(1, 1), SignalSink::BoundaryOut(1)),
        ],
    );
    for seed in 0..=19u64 {
        ed.step(&[seed % 16, 0, 0, 0], &mut [0; 2]).unwrap();
        let elig = eligibility(&ed, seed);
        let (live_snapshot, live) = ancestry(&ed, &elig);
        let sim = ed.clone();
        let snapshot = sim
            .sensitivity_at(sim.state(), SeedBank::new(3), 1, 8, &[], &mut 0)
            .unwrap();
        assert_eq!(snapshot, live_snapshot);
        let simulated = sim
            .causal_ancestry(
                sim.state(),
                &snapshot.base,
                &sim.economy().activity(),
                &elig,
                0.9,
            )
            .unwrap();
        assert_eq!(simulated, live, "seed {seed}");
    }
}
