//! M6 Phase 3: action ports, interventional state and sequential refutation.

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::interactive::ActionFrame;
use arkhe::env::interactive_tasks::M6TaskKind;
use arkhe::harness::action_runner::{EpisodeState, RunUntil};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use arkhe::structural::sleep::SleepSchedule;
use arkhe::structural::{
    ActionMode, EconomyConfig, EditableCircuit, GrowthConfig, stack_output_binary_op,
};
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

const HORIZON: u64 = 2_000;

fn clean_episode(kind: M6TaskKind, seed: u64, mode: ActionMode) -> EpisodeState {
    let spec = ActionTaskSpec {
        kind,
        width: Width::new(1).unwrap(),
        regime: M6Regime::Clean,
    };
    let mut episode =
        EpisodeState::new(spec, seed, SleepSchedule::ConsistencyOnly, HORIZON, None).unwrap();
    episode.learner.set_action_mode(mode);
    episode
}

#[test]
fn interventional_state_leaves_passive_behaviour_unchanged() {
    let mut off = clean_episode(M6TaskKind::SpuriousFork, 3, ActionMode::Disabled);
    let mut on = clean_episode(M6TaskKind::SpuriousFork, 3, ActionMode::EpistemicGuided);
    off.run(RunUntil::End, |_| ActionFrame::Passive);
    on.run(RunUntil::End, |_| ActionFrame::Passive);
    assert_eq!(
        off.learner.editable().circuit(),
        on.learner.editable().circuit()
    );
    assert_eq!(off.learner.compute_ledger(), on.learner.compute_ledger());
    assert_eq!(off.learner.telemetry(), on.learner.telemetry());
    let target = M6TaskKind::SpuriousFork.target_port();
    assert_eq!(on.learner.port_lock_tick(target), on.t_lock());
    assert!(on.learner.refutations().is_empty());
    assert!(
        on.learner
            .hypothesis_status()
            .iter()
            .all(|h| h.ticks.1 == 0)
    );
}

/// Passive until the lock, then `do(A)` with alternating values on every other tick.
fn refutations_under_overrides(kind: M6TaskKind, seed: u64) -> usize {
    let mut episode = clean_episode(kind, seed, ActionMode::EpistemicGuided);
    episode.run(RunUntil::FirstLock, |_| ActionFrame::Passive);
    assert!(episode.t_lock().is_some(), "no lock on {kind:?}");
    let channel = kind.actionable_channel();
    let channels = usize::from(kind.channels());
    let (mut clean, mut observed) = (vec![0u64; channels], vec![0u64; channels]);
    let mut budget = TickBudget::new(u64::MAX);
    for tick in 0..400u64 {
        let _ = episode.learner.predict(&mut budget);
        let action = if tick % 2 == 0 {
            episode.learner.mask_intervened_ports(1 << channel);
            ActionFrame::ChannelOverride {
                channel,
                value: (tick / 2) % 3 % 2,
            }
        } else {
            ActionFrame::Passive
        };
        episode.env.step_frame(&action, &mut clean, &mut observed);
        let _ = episode.learner.observe(&observed, &mut budget);
    }
    let target = kind.target_port();
    let on_target = episode.learner.refutations().iter();
    on_target.filter(|r| r.port == target).count()
}

#[test]
fn overrides_refute_the_spurious_law_and_never_a_true_clean_law() {
    assert!(refutations_under_overrides(M6TaskKind::SpuriousFork, 3) > 0);
    assert_eq!(
        refutations_under_overrides(M6TaskKind::TrueCausalChain, 3),
        0
    );
}
