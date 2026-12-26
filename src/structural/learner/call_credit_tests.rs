//! A live macro call is one node (plan 3.2), in a running learner: energy and debt are conserved
//! and the members of a call stay equal. Seeds `0..=19`.

use rand::Rng;

use super::*;
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::metrics::mdl::AxiomLibrary;
use crate::metrics::{MacroDef, MacroNode, PaletteCircuit};
use crate::rng::StreamDomain;
use crate::structural::verify_epistemic_mdl_conservation;
use crate::substrate::{Circuit, Edge, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

fn pin(node: u32, port: u8) -> SignalSink {
    SignalSink::NodeIn {
        node: NodeId(node),
        port,
    }
}

fn out(node: u32, port: u8) -> SignalSource {
    SignalSource::NodeOut {
        node: NodeId(node),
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

/// `(x + (x - x), Delay(x))`: the first output is a passthrough that a proof can excise.
fn pass_and_delay() -> MacroDef {
    let mut body = Circuit::new(Width::BITS_2, 1, 2, WireDelayMode::Combinational);
    let [a, b, c] = [(); 3].map(|()| body.add_node(Primitive::Split).0);
    let sub = body.add_node(Primitive::Sub).0;
    let add = body.add_node(Primitive::Add).0;
    let delay = body.add_node(Primitive::delay_zero()).0;
    body.connect(SignalSource::BoundaryIn(0), pin(a, 0));
    body.connect(out(a, 0), pin(delay, 0));
    body.connect(out(a, 1), pin(b, 0));
    body.connect(out(b, 0), pin(c, 0));
    body.connect(out(b, 1), pin(add, 0));
    body.connect(out(c, 0), pin(sub, 0));
    body.connect(out(c, 1), pin(sub, 1));
    body.connect(out(sub, 0), pin(add, 1));
    body.connect(out(add, 0), SignalSink::BoundaryOut(0));
    body.connect(out(delay, 0), SignalSink::BoundaryOut(1));
    define("pass_and_delay", body)
}

/// `Delay(x) + Delay(Delay(x))`, with an `Eqz` on the longer tap if asked.
fn tap_sum(with_eqz: bool) -> MacroDef {
    let mut body = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::delay_zero()).0;
    let split = body.add_node(Primitive::Split).0;
    let d2 = body.add_node(Primitive::delay_zero()).0;
    let add = body.add_node(Primitive::Add).0;
    body.connect(SignalSource::BoundaryIn(0), pin(d1, 0));
    body.connect(out(d1, 0), pin(split, 0));
    body.connect(out(split, 0), pin(d2, 0));
    body.connect(out(split, 1), pin(add, 0));
    if with_eqz {
        let eqz = body.add_node(Primitive::Eqz).0;
        body.connect(out(d2, 0), pin(eqz, 0));
        body.connect(out(eqz, 0), pin(add, 1));
    } else {
        body.connect(out(d2, 0), pin(add, 1));
    }
    body.connect(out(add, 0), SignalSink::BoundaryOut(0));
    define(if with_eqz { "tap_eqz" } else { "tap" }, body)
}

/// An editable circuit holding `nodes` over the library of `macros`, with these channel counts.
fn with_calls(
    macros: Vec<MacroDef>,
    (inputs, outputs): (u16, u16),
    nodes: Vec<MacroNode>,
    edges: Vec<(SignalSource, SignalSink)>,
    econ: EconomyConfig,
    growth: &GrowthConfig,
) -> EditableCircuit {
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    for (i, def) in macros.into_iter().enumerate() {
        lib.push_verified_level1(def, Some(format!("family_{i}")), 0)
            .unwrap();
    }
    let base = Circuit::new(Width::BITS_2, inputs, outputs, WireDelayMode::Combinational);
    let mut ed = EditableCircuit::new_with_growth(base, econ, growth).unwrap();
    ed.install_transferred_axiom_library(lib.clone()).unwrap();
    let pc = PaletteCircuit {
        width: Width::BITS_2,
        num_inputs: inputs,
        num_outputs: outputs,
        wire_delay: WireDelayMode::Combinational,
        palette: lib.level0_palette_defs(),
        nodes,
        edges: edges
            .into_iter()
            .map(|(src, dst)| Edge { src, dst, hops: 0 })
            .collect(),
    };
    ed.splice_macro_call_motif(pc, &[], None, 0).unwrap();
    ed
}

fn growth() -> GrowthConfig {
    GrowthConfig {
        consolidation_enabled: true,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    }
}

/// Port 0 and 1 from one call, ports 2 and 3 from one tap sum each.
fn three_calls(seed: u64) -> ArkheLearner {
    let econ = EconomyConfig {
        juvenile_ticks: 16,
        ..EconomyConfig::default()
    };
    let call = |macro_id| MacroNode::Call { macro_id };
    let input = SignalSource::BoundaryIn;
    let output = SignalSink::BoundaryOut;
    let editable = with_calls(
        vec![pass_and_delay(), tap_sum(false)],
        (4, 4),
        vec![call(0), call(1), call(1)],
        vec![
            (input(0), pin(0, 0)),
            (out(0, 0), output(0)),
            (out(0, 1), output(1)),
            (input(1), pin(1, 0)),
            (out(1, 0), output(2)),
            (input(2), pin(2, 0)),
            (out(2, 0), output(3)),
        ],
        econ,
        &growth(),
    );
    ArkheLearner::from_editable(editable, growth(), SeedBank::new(seed)).unwrap()
}

fn members(learner: &ArkheLearner) -> Vec<Vec<NodeId>> {
    learner
        .editable
        .live_call_members()
        .map(<[NodeId]>::to_vec)
        .collect()
}

fn energies(editable: &EditableCircuit) -> Vec<f64> {
    editable
        .economy()
        .nodes()
        .iter()
        .map(|n| n.energy)
        .collect()
}

/// Members of each call hold bit-equal energy, debt and grace.
fn assert_members_equal(learner: &ArkheLearner, at: &str) {
    let nodes = learner.editable.economy().nodes();
    for call in members(learner) {
        let first = call[0].index();
        for member in &call {
            let i = member.index();
            assert_eq!(
                (nodes[i].energy.to_bits(), nodes[i].juvenile_ticks),
                (nodes[first].energy.to_bits(), nodes[first].juvenile_ticks),
                "{at}"
            );
            assert_eq!(
                learner.ledger.node_debts[i].to_bits(),
                learner.ledger.node_debts[first].to_bits(),
                "{at}"
            );
        }
    }
}

/// `|dE + dL_null|` and the flux error of the audited span, in raw bits.
fn assert_conserves(learner: &mut ArkheLearner, ticks: u64, at: &str) {
    let audit = learner.take_epistemic_audit().expect("audit on");
    let report = verify_epistemic_mdl_conservation(&audit, learner, ticks);
    let raw = ticks.max(1) as f64;
    assert!(
        report.energy_flux_err_bits_per_symbol * raw <= 1e-11,
        "{at}: {report:?}"
    );
    assert!(
        report.flux_mdl_err_bits_per_symbol * raw <= 1e-11,
        "{at}: {report:?}"
    );
}

/// Ticks on which ports `0..ports - 1` mostly observe the prediction and the last port never does.
fn run(learner: &mut ArkheLearner, rng: &mut impl Rng, ticks: u64) {
    let mut budget = TickBudget::new(u64::MAX);
    for t in 0..ticks {
        let before = (learner.editable.structure_epoch(), members(learner));
        let mut truth = learner.predict(&mut budget);
        let last = truth.len() - 1;
        for (port, value) in truth.iter_mut().enumerate() {
            let draw = rng.next_u64();
            if port == last {
                *value = (*value + 1 + draw % 3) % 4;
            } else if draw.is_multiple_of(4) {
                *value = (draw >> 8) % 4;
            }
        }
        let _ = learner.observe(&truth, &mut budget);
        // Membership changes only with the structure epoch.
        if members(learner) != before.1 {
            assert_ne!(learner.editable.structure_epoch(), before.0);
        }
        assert_members_equal(learner, &format!("tick {t}"));
    }
}

/// Excises the proven passthrough on port 0, and accounts for it as the wake path does.
fn excise_passthrough(learner: &mut ArkheLearner, rng: &mut impl Rng) {
    let ports = usize::from(learner.editable.circuit().num_inputs());
    let regs = learner.editable.state().registers().to_vec();
    let mut sim = learner.editable.clone();
    let (mut inputs, mut preds, mut node_outs) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..32 {
        let frame: Vec<u64> = (0..ports).map(|_| rng.next_u64() % 4).collect();
        let mut pred = vec![0; ports];
        sim.step(&frame, &mut pred).unwrap();
        let mut wire = ports;
        let outs: Vec<u64> = sim
            .circuit()
            .nodes()
            .iter()
            .map(|p| {
                let value = sim.state().wire_values()[wire];
                wire += usize::from(p.output_arity());
                value
            })
            .collect();
        inputs.push(frame);
        preds.push(pred);
        node_outs.push(outs);
    }
    // Ends the grace period early; a proven excision needs mature nodes.
    for node in learner.editable.economy_mut().nodes_mut() {
        node.juvenile_ticks = 0;
    }
    let pre_energies = energies(&learner.editable);
    let calls = members(learner).len();
    let map = learner
        .editable
        .excise_verified_passthrough_subgraphs(0, &inputs, &preds, &node_outs, Some(&regs), true)
        .unwrap()
        .expect("x + (x - x) is proven equal to x");
    assert_eq!(members(learner).len(), calls - 1, "the call dissolved");
    let post = energies(&learner.editable);
    let mut survivors = 0;
    for (old, new) in map.iter().enumerate() {
        if let Some(new) = new {
            assert_eq!(post[new.index()].to_bits(), pre_energies[old].to_bits());
            survivors += 1;
        }
    }
    assert!(survivors > 0 && survivors < map.len());
    learner.record_structure_energy_delta(&pre_energies, &map);
    learner.ledger.on_prune(
        learner.editable.circuit(),
        learner.economy_config.split_code_tax,
        &map,
    );
}

#[test]
fn several_calls_conserve_through_payouts_starvation_dissolution_and_rollback() {
    for seed in 0..=19u64 {
        let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
        let mut learner = three_calls(seed);
        assert_eq!(members(&learner).len(), 3);
        learner.enable_epistemic_audit();
        run(&mut learner, &mut rng, 12);
        assert!(learner.cumulative_net_flux() != 0.0, "seed {seed}");

        // Rollback to a clone, then the clone and the original both go on.
        let mut clone = learner.clone();
        let mut clone_rng = SeedBank::new(seed + 100).stream(StreamDomain::GeneratorInit);
        excise_passthrough(&mut learner, &mut rng);
        run(&mut learner, &mut rng, 4);
        assert_conserves(&mut learner, 16, &format!("seed {seed} dissolution"));

        let mut ticks = 12;
        while clone.port_starvation_prune_events[3] == 0 {
            run(&mut clone, &mut clone_rng, 16);
            ticks += 16;
            assert!(ticks < 2_000, "seed {seed}: port 3 did not starve");
        }
        assert!(members(&clone).len() < 3, "seed {seed}: no call starved");
        assert_conserves(&mut clone, ticks, &format!("seed {seed} starvation"));
    }
}

/// Replaced instances' energy goes to the new calls; debts are the exact code shares.
fn assert_promotion(learner: &mut ArkheLearner, level2: u64, at: &str) {
    let total: f64 = energies(&learner.editable).iter().sum();
    let mut mapping: Vec<_> = (0..learner.editable.circuit().node_count())
        .map(|n| Some(NodeId(n as u32)))
        .collect();
    learner.enable_epistemic_audit();
    learner.run_sleep_consolidation(
        SleepSchedule::ConsistencyOnly,
        &std::collections::BTreeMap::new(),
        &[],
        &[false; 3],
        false,
        None,
        &[],
        &mut mapping,
    );
    assert_eq!(learner.consolidation_telemetry().promotions_committed, 1);
    assert_eq!(learner.m4c_telemetry().level2_promotions_committed, level2);
    assert!(!members(learner).is_empty());
    let after: f64 = energies(&learner.editable).iter().sum();
    assert!((after - total).abs() <= 1e-11, "{at}: {total} -> {after}");
    assert_members_equal(learner, at);

    let shares = learner.editable.call_code_shares(true);
    let palette = learner.editable.active_palette().unwrap().clone();
    let per_node = palette.node_code_bit_shares(true).unwrap();
    let (_, circuit_bits) = crate::metrics::palette_circuit_code_bits_with_tax(&palette, true)
        .expect("palette circuit");
    assert!((per_node.iter().sum::<f64>() - circuit_bits).abs() <= 1e-11);
    for (call, bits) in shares {
        let debts: f64 = call
            .iter()
            .map(|m| learner.ledger.node_debts[m.index()])
            .sum();
        assert!((debts - bits).abs() <= 1e-11, "{at}: {debts} != {bits}");
    }
    assert_conserves(learner, 1, at);
}

fn facts(learner: &ArkheLearner, seed: u64) -> FactBuffer {
    let inputs = usize::from(learner.editable.circuit().num_inputs());
    let mut facts = FactBuffer::new(learner.editable.circuit().num_inputs(), 16);
    let regs = learner.editable.state().registers().to_vec();
    for t in 0..16u64 {
        let frame: Vec<u64> = (0..inputs as u64).map(|c| (seed + t + c) % 4).collect();
        facts.push_frame_with_state(&frame, 0, &regs);
    }
    facts
}

fn ground(learner: &mut ArkheLearner) {
    for port in 0..3 {
        for value in 0..3 {
            learner
                .editable
                .economy_mut()
                .port_scorer_mut(port)
                .observe(value, value);
        }
    }
}

/// Unequal energies, so that a sum taken over the wrong nodes shows.
fn spread_energies(learner: &mut ArkheLearner, seed: u64) {
    let calls = members(learner);
    for (i, node) in learner
        .editable
        .economy_mut()
        .nodes_mut()
        .iter_mut()
        .enumerate()
    {
        let owner = calls
            .iter()
            .position(|call| call.contains(&NodeId(i as u32)));
        node.energy = 1.0 + ((seed as usize + owner.map_or(i, |c| 100 + c)) % 7) as f64 / 3.0;
    }
}

#[test]
fn promotions_of_both_levels_keep_the_energy_sum_and_charge_code_shares() {
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    for seed in 0..=19u64 {
        // Level 1: three copies of one cone become three calls.
        let (circuit, buffer) =
            crate::structural::promotion::tests::build_three_copy_4node_circuit(false);
        let editable = EditableCircuit::new(circuit, econ).unwrap();
        let mut learner =
            ArkheLearner::from_editable(editable, growth(), SeedBank::new(seed)).unwrap();
        learner.fact_buffer = buffer;
        ground(&mut learner);
        spread_energies(&mut learner, seed);
        assert_promotion(&mut learner, 0, &format!("seed {seed} level 1"));

        // Level 2: three instances of two calls and an `Add` become three calls of one body.
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for inst in 0..3u16 {
            let base = nodes.len() as u32;
            nodes.push(MacroNode::Call { macro_id: 0 });
            nodes.push(MacroNode::Call { macro_id: 1 });
            nodes.push(MacroNode::Primitive(Primitive::Add));
            edges.extend([
                (SignalSource::BoundaryIn(inst), pin(base, 0)),
                (SignalSource::BoundaryIn(3 + inst), pin(base + 1, 0)),
                (out(base, 0), pin(base + 2, 0)),
                (out(base + 1, 0), pin(base + 2, 1)),
                (out(base + 2, 0), SignalSink::BoundaryOut(inst)),
            ]);
        }
        let editable = with_calls(
            vec![tap_sum(false), tap_sum(true)],
            (6, 3),
            nodes,
            edges,
            econ,
            &growth(),
        );
        let mut learner =
            ArkheLearner::from_editable(editable, growth(), SeedBank::new(seed)).unwrap();
        learner.fact_buffer = facts(&learner, seed);
        ground(&mut learner);
        spread_energies(&mut learner, seed);
        assert_promotion(&mut learner, 1, &format!("seed {seed} level 2"));
    }
}
