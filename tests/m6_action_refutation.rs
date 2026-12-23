//! M6 Phase 3: action ports, interventional state and sequential refutation.

use arkhe::env::interactive::ActionFrame;
use arkhe::env::interactive_tasks::M6TaskKind;
use arkhe::harness::action_runner::{ActiveUnit, EpisodeState, RunUntil, run_active_unit};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use arkhe::structural::sleep::SleepSchedule;
use arkhe::structural::{
    ActionMode, EconomyConfig, EditableCircuit, GrowthConfig, stack_output_binary_op,
    verify_epistemic_mdl_conservation,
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
    episode.set_action_mode(mode);
    episode
}

fn active_unit(kind: M6TaskKind, bits: u8, regime: M6Regime, seed: u64) -> ActiveUnit {
    let spec = ActionTaskSpec {
        kind,
        width: Width::new(bits).unwrap(),
        regime,
    };
    let unit = run_active_unit(spec, seed, HORIZON).unwrap();
    for arm in [&unit.guided, &unit.random] {
        let label = format!("{kind:?} k={bits} {regime:?} {}", arm.record.arm);
        // `G6.1`: no information advantage before acting, no extra ticks or node evals.
        assert_ne!(arm.pre_action_digest_identical, Some(false), "{label}");
        assert!(
            arm.record.total_node_evals <= unit.twin.total_node_evals,
            "{label}"
        );
        assert_eq!(arm.substrate_ticks, unit.twin_substrate_ticks, "{label}");
        assert_eq!(arm.substrate_ticks, HORIZON, "{label}");
        assert_eq!(arm.refutation_actuation_failed, 0, "{label}");
        assert_eq!(arm.record.sprout_blocked_max_nodes, 0, "{label}");
        let first = arm.first_action_tick;
        assert!(
            first > unit.twin.t_lock_trigger || first.is_none(),
            "{label}"
        );
    }
    assert!(unit.random.interventional_ticks <= unit.guided.interventional_ticks);
    unit
}

fn target_refutations(unit: &ActiveUnit, kind: M6TaskKind) -> usize {
    let target = kind.target_port();
    let on_target = unit.guided.refutations.iter();
    on_target.filter(|&&(port, _)| port == target).count()
}

#[test]
fn guided_probes_refute_spurious_laws_on_c1_and_c2() {
    for kind in [M6TaskKind::SpuriousFork, M6TaskKind::SpuriousComparatorPair] {
        for bits in [1, 2] {
            for regime in [M6Regime::Clean, M6Regime::NoisyLow] {
                let unit = active_unit(kind, bits, regime, 0);
                assert!(
                    target_refutations(&unit, kind) > 0,
                    "{kind:?} k={bits} {regime:?}"
                );
            }
        }
    }
}

#[test]
fn guided_probes_never_refute_a_true_clean_law_on_c3() {
    for bits in [1, 2] {
        for seed in 0..4 {
            let unit = active_unit(M6TaskKind::TrueCausalChain, bits, M6Regime::Clean, seed);
            assert!(unit.guided.first_action_tick.is_some());
            assert!(unit.guided.refutations.is_empty(), "k={bits} seed={seed}");
            assert!(unit.random.refutations.is_empty(), "k={bits} seed={seed}");
        }
    }
}

#[test]
fn active_arms_never_exceed_the_twin_on_wide_noisy_units() {
    // The twin has at most 11 node evals to spare here, too few for one probe (plan §3.2).
    for kind in [
        M6TaskKind::SpuriousComparatorPair,
        M6TaskKind::TrueCausalChain,
    ] {
        for seed in [0, 2, 3] {
            let unit = active_unit(kind, 4, M6Regime::NoisyLow, seed);
            for arm in [&unit.guided, &unit.random] {
                assert_eq!(arm.interventional_ticks, 0, "{kind:?} seed={seed}");
            }
        }
    }
}

#[test]
fn conservation_holds_across_probes_and_actuators() {
    for kind in [M6TaskKind::SpuriousFork, M6TaskKind::SpuriousComparatorPair] {
        let mut episode = clean_episode(kind, 0, ActionMode::EpistemicGuided);
        episode.learner.enable_epistemic_audit();
        let start = episode.learner.compute_ledger().total_substrate_ticks();
        episode.run(RunUntil::End, |_| ActionFrame::Passive);
        assert!(!episode.learner.refutations().is_empty());
        let ticks = episode.learner.compute_ledger().total_substrate_ticks() - start;
        let audit = episode.learner.take_epistemic_audit().unwrap();
        let report = verify_epistemic_mdl_conservation(&audit, &episode.learner, ticks);
        assert!(
            report.flux_mdl_err_bits_per_symbol <= 1e-11
                && report.energy_flux_err_bits_per_symbol <= 1e-11,
            "{kind:?}: {report:?}"
        );
    }
}
