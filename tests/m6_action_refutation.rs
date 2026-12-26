//! M6 Phase 3: action ports, interventional state and sequential refutation.

use std::collections::BTreeSet;

use arkhe::env::interactive::ActionFrame;
use arkhe::env::interactive_tasks::M6TaskKind;
use arkhe::harness::action_runner::{
    ActiveUnit, EpisodeState, RunUntil, run_active_unit, run_promotion_unit,
};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::harness::m6_exclusion::{
    ExclusionAudit, cone_circuits, cone_into, excluded, signature, without_splits,
};
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use arkhe::rng::SeedBank;
use arkhe::structural::sleep::SleepSchedule;
use arkhe::structural::{
    ActionMode, ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig, HypothesisStatus,
    stack_output_binary_op, verify_epistemic_mdl_conservation,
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
        assert_eq!(arm.counterexample_buffer_evictions, 0, "{label}");
        assert_eq!(arm.record.sprout_blocked_max_nodes, 0, "{label}");
        assert_eq!(arm.probes_lock_checked, arm.interventional_ticks, "{label}");
        assert_eq!(arm.probes_without_lock, [], "{label}");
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

/// Steps one active episode under the harness audit. Returns the learner's
/// `[stored, rejections, evictions]`.
fn adv_act_6(kind: M6TaskKind, bits: u8, regime: M6Regime, schedule: SleepSchedule) -> [u64; 3] {
    let label = format!("{kind:?} k={bits} {regime:?} {schedule:?}");
    let spec = ActionTaskSpec {
        kind,
        width: Width::new(bits).unwrap(),
        regime,
    };
    let mut episode = EpisodeState::new(spec, 0, schedule, HORIZON, None).unwrap();
    episode.set_action_mode(ActionMode::EpistemicGuided);
    let mut audit = ExclusionAudit::new(&episode.learner);
    for tick in 1.. {
        episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
        audit.observe(&episode.learner, tick);
        if episode.is_finished() {
            break;
        }
    }
    assert_eq!(audit.violations(), [""; 0], "{label}");
    assert_eq!(audit.grew_while_waiting(), [""; 0], "{label}");
    episode.learner.counterexample_counters()
}

#[test]
fn promotion_units_count_the_gate_and_stay_matched_to_their_twin() {
    let spec = ActionTaskSpec {
        kind: M6TaskKind::SpuriousFork,
        width: Width::new(1).unwrap(),
        regime: M6Regime::Clean,
    };
    let mut wake = EpisodeState::new(spec, 0, SleepSchedule::None, HORIZON, None).unwrap();
    wake.run(RunUntil::End, |_| ActionFrame::Passive);
    let wake_evals = wake.learner.compute_ledger().total_node_evals();
    let runs = run_promotion_unit(spec, 0, HORIZON, wake_evals).unwrap();
    let schedules: Vec<&str> = runs.iter().map(|r| r.schedule.as_str()).collect();
    assert_eq!(schedules, ["S-A", "S-B"]);
    for run in &runs {
        assert_eq!(run.twin_substrate_ticks, HORIZON);
        assert_eq!(run.guided.substrate_ticks, HORIZON);
        assert_ne!(run.guided.pre_action_digest_identical, Some(false));
        assert!(run.guided.record.total_node_evals <= run.twin.total_node_evals);
        for err in [
            run.twin_flux_mdl_err_bits_per_symbol,
            run.twin_energy_flux_err_bits_per_symbol,
        ] {
            assert!(err <= 1e-11, "{err}");
        }
        for audit in [&run.twin_audit, &run.guided_audit] {
            assert!(audit.violations.is_empty(), "{:?}", audit.violations);
            let c = audit.counts;
            assert!(c.gate_calls_with_entry <= c.gate_calls);
        }
    }
}

/// A checker that cannot fail shows nothing: it must report a law planted after its refutation.
#[test]
fn adv_act_6_reports_a_planted_violation() {
    let spec = ActionTaskSpec {
        kind: M6TaskKind::SpuriousFork,
        width: Width::new(1).unwrap(),
        regime: M6Regime::Clean,
    };
    let mut episode =
        EpisodeState::new(spec, 0, SleepSchedule::ConsistencyOnly, HORIZON, None).unwrap();
    episode.set_action_mode(ActionMode::EpistemicGuided);
    episode.run(RunUntil::Tick(100), |_| ActionFrame::Passive);
    assert!(episode.learner.refutations().is_empty());
    let mut ports = 0..episode.learner.editable().circuit().num_outputs();
    let (port, cone) = ports
        .find_map(|q| {
            let cones = cone_circuits(episode.learner.editable(), q);
            cones.into_iter().next().map(|c| (q, c))
        })
        .expect("no live cone");

    let mut clean = ExclusionAudit::new(&episode.learner);
    clean.observe(&episode.learner, 100);
    assert!(clean.violations().is_empty());
    let mut planted = ExclusionAudit::new(&episode.learner);
    planted.ban(port, signature(&without_splits(&cone, port), port));
    planted.observe(&episode.learner, 100);
    assert!(!planted.violations().is_empty());
}

/// A learner whose target is `in0 + in1`, behind an `Eqz` if `longer` and a `Split` if `split`.
fn holding(longer: bool, split: bool) -> ArkheLearner {
    let mut c = Circuit::new(Width::new(2).unwrap(), 2, 1, WireDelayMode::Combinational);
    let sum = c.add_node(Primitive::Add);
    for port in 0..2u8 {
        c.connect(
            SignalSource::BoundaryIn(u16::from(port)),
            SignalSink::NodeIn { node: sum, port },
        );
    }
    let mut src = SignalSource::NodeOut { node: sum, port: 0 };
    for (wanted, primitive) in [(longer, Primitive::Eqz), (split, Primitive::Split)] {
        if wanted {
            let node = c.add_node(primitive);
            c.connect(src, SignalSink::NodeIn { node, port: 0 });
            src = SignalSource::NodeOut { node, port: 0 };
        }
    }
    c.connect(src, SignalSink::BoundaryOut(0));
    let editable = EditableCircuit::new(c, EconomyConfig::default()).unwrap();
    ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0)).unwrap()
}

/// DR #70.21(8)(e): a removal leaves an excluded law, and a `Split` edit of it follows.
#[test]
fn adv_act_6_reports_a_return_by_removal_once() {
    let (longer, cut, edited) = (
        holding(true, false),
        holding(false, false),
        holding(false, true),
    );
    let [(raw, identity, _)] = &laws(cut.editable(), 0)[..] else {
        panic!("one cone");
    };
    let [(edited_raw, edited_identity, _)] = &laws(edited.editable(), 0)[..] else {
        panic!("one cone");
    };
    assert_ne!(raw, edited_raw);
    assert_eq!(identity, edited_identity);

    let mut audit = ExclusionAudit::new(&longer);
    audit.observe(&longer, 1);
    assert_eq!(audit.violations(), [""; 0]);
    // `observe` rebuilds the bans from the stored entries, so the plant is renewed for each tick.
    audit.ban(0, identity.clone());
    audit.observe(&cut, 2);
    assert_eq!(audit.violations().len(), 1);
    audit.ban(0, identity.clone());
    audit.observe(&edited, 3);
    assert_eq!(audit.violations().len(), 1, "{:?}", audit.violations());
}

#[test]
fn adv_act_6_sees_a_refuted_cone_behind_a_macro_call_only_after_expansion() {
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
    let base = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let mut editable = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
    editable
        .install_transferred_axiom_library(lib.clone())
        .unwrap();
    let mut call = editable.current_palette_circuit_over_library();
    push_call(&mut call, id, [0, 1], 0);
    editable
        .splice_macro_call_motif(call, &[], None, 64)
        .unwrap();

    // The refuted law, `in0 + in1`, written out in primitives.
    let law = add_macro(width).body;
    let refuted = [signature(&law, 0)];
    let caught = |cones: &[Circuit]| cones.iter().any(|c| excluded(c, 0, &refuted, &[]));

    // Unexpanded, the host graph holds a call and no primitive: it has no cone to judge.
    let host = editable.active_palette().expect("palette");
    let mut unexpanded = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    for node in &host.nodes {
        if let MacroNode::Primitive(primitive) = node {
            unexpanded.add_node(*primitive);
        }
    }
    assert!(
        host.nodes
            .iter()
            .all(|n| matches!(n, MacroNode::Call { .. }))
    );
    assert!(!caught(
        &cone_into(&unexpanded, SignalSink::BoundaryOut(0), 0)
            .into_iter()
            .collect::<Vec<_>>()
    ));
    assert!(caught(&cone_circuits(&editable, 0)));
}

#[test]
fn adv_act_6_no_excluded_hypothesis_returns() {
    let mut total = [0u64; 3];
    for kind in [M6TaskKind::SpuriousFork, M6TaskKind::SpuriousComparatorPair] {
        for bits in [1, 2] {
            for regime in [M6Regime::Clean, M6Regime::NoisyLow] {
                for schedule in [
                    SleepSchedule::ConsistencyOnly,
                    SleepSchedule::ConsistencyReplay,
                ] {
                    let counters = adv_act_6(kind, bits, regime, schedule);
                    println!("{kind:?} k={bits} {regime:?} {schedule:?}: {counters:?}");
                    assert!(counters[0] > 0, "{kind:?} k={bits} {regime:?} {schedule:?}");
                    for (sum, n) in total.iter_mut().zip(counters) {
                        *sum += n;
                    }
                }
            }
        }
    }
    assert_eq!(total[2], 0, "counterexample_buffer_evictions");
}

/// The raw cones of `port` with their `Split`-free signatures (DR #70.20).
fn laws(editable: &EditableCircuit, port: u16) -> Vec<(String, String, Circuit)> {
    cone_circuits(editable, port)
        .into_iter()
        .map(|cone| {
            let identity = signature(&without_splits(&cone, port), port);
            (signature(&cone, port), identity, cone)
        })
        .collect()
}

/// Every unit of the two `DR #70.20` integration tests.
fn split_edit_units() -> impl Iterator<Item = ActionTaskSpec> {
    let kinds = [
        M6TaskKind::SpuriousFork,
        M6TaskKind::SpuriousComparatorPair,
        M6TaskKind::TrueCausalChain,
    ];
    kinds.into_iter().flat_map(|kind| {
        [1, 2].into_iter().flat_map(move |bits| {
            [M6Regime::Clean, M6Regime::NoisyLow].map(|regime| ActionTaskSpec {
                kind,
                width: Width::new(bits).unwrap(),
                regime,
            })
        })
    })
}

#[test]
fn a_split_edit_of_a_live_cone_keeps_its_test() {
    // Kept edits seen, and those among them of a test that held ticks.
    let (mut edits, mut held) = (0u32, 0u32);
    for spec in split_edit_units() {
        let mut episode =
            EpisodeState::new(spec, 0, SleepSchedule::ConsistencyOnly, HORIZON, None).unwrap();
        episode.set_action_mode(ActionMode::EpistemicGuided);
        let ports = episode.learner.editable().circuit().num_outputs();
        // Before the previous tick's step: cones, and the tests synced with them after it.
        let mut before: Vec<Vec<(String, String, Circuit)>> = vec![Vec::new(); usize::from(ports)];
        let mut synced = episode.learner.hypothesis_status();
        let mut last = before.clone();
        let mut refuted = 0;
        for tick in 1.. {
            episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
            // The tests are now synced with the cones `last` holds.
            let status = episode.learner.hypothesis_status();
            let new = &episode.learner.refutations()[refuted..];
            for port in 0..ports {
                let p = usize::from(port);
                if new.iter().any(|r| r.port == port) {
                    continue;
                }
                // Identities under which a cone has a new raw signature.
                let edited: BTreeSet<&String> = last[p]
                    .iter()
                    .filter(|(raw, ..)| before[p].iter().all(|(r, ..)| r != raw))
                    .map(|(_, identity, _)| identity)
                    .filter(|identity| before[p].iter().any(|(_, i, _)| i == *identity))
                    .collect();
                for identity in edited {
                    let of = |cones: &[(String, String, Circuit)], h: &HypothesisStatus| {
                        h.port == port
                            && cones
                                .iter()
                                .any(|(r, i, _)| *r == h.signature && i == identity)
                    };
                    let mut old: Vec<_> = synced.iter().filter(|h| of(&before[p], h)).collect();
                    let mut new: Vec<_> = status.iter().filter(|h| of(&last[p], h)).collect();
                    // One law can sit on two arms: tests and cones match one to one.
                    let pairs = old.len().min(new.len());
                    old.sort_by_key(|h| std::cmp::Reverse(h.ticks.0 + h.ticks.1));
                    new.sort_by_key(|h| h.ticks.0 + h.ticks.1);
                    let mut matched = 0;
                    for was in &old {
                        let successor = new.iter().position(|now| {
                            (was.test_index.is_none() || was.test_index == now.test_index)
                                && (was.verdict.is_none() || was.verdict == now.verdict)
                                && now.ticks.0 >= was.ticks.0
                                && now.ticks.1 >= was.ticks.1
                        });
                        if let Some(at) = successor {
                            new.remove(at);
                            matched += 1;
                            edits += 1;
                            held += u32::from(was.ticks != (0, 0));
                        }
                    }
                    assert!(
                        matched >= pairs,
                        "{spec:?} tick {tick} port {port}: {old:?} {status:?}"
                    );
                }
            }
            refuted = episode.learner.refutations().len();
            synced = status;
            before = std::mem::take(&mut last);
            last = (0..ports)
                .map(|port| laws(episode.learner.editable(), port))
                .collect();
            if episode.is_finished() {
                break;
            }
        }
    }
    println!("kept Split edits: {edits}, of tests with ticks: {held}");
    assert!(held > 0, "no Split edit of a test under way");
}

/// DR #71.1-71.4: the probe tick, the common roll-out start, the stored cones and a test index
/// that never restarts.
#[test]
fn active_records_carry_the_dr71_telemetry() {
    let kind = M6TaskKind::SpuriousFork;
    let unit = active_unit(kind, 2, M6Regime::Clean, 0);
    for arm in [&unit.guided, &unit.random] {
        let label = arm.record.arm.as_str();
        assert_eq!(arm.record.rollout_env, unit.twin.rollout_env, "{label}");
        assert!(arm.first_probe_tick <= arm.first_action_tick, "{label}");
        assert_eq!(arm.probe_digest_identical, Some(true), "{label}");

        let cones: Vec<_> = arm.refuted_cones.iter().map(|c| (c.port, c.tick)).collect();
        assert_eq!(cones, arm.refutations, "{label}");
        for &(port, refuted, _) in &arm.judgements {
            let of_port = arm.refuted_cones.iter().filter(|c| c.port == port);
            let indices: Vec<u32> = of_port.map(|c| c.test_index).collect();
            assert_eq!(indices.len() as u64, refuted, "{label} port {port}");
            let mut unique = indices.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(
                unique.len(),
                indices.len(),
                "{label} port {port}: {indices:?}"
            );
        }
    }
    assert!(unit.guided.eligible);
    let wrongful: Vec<_> = unit
        .guided
        .refuted_cones
        .iter()
        .filter(|c| c.port == kind.target_port())
        .map(|c| c.replay.wrongful)
        .collect();
    assert!(wrongful.contains(&Some(false)), "{wrongful:?}");
}
