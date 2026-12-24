//! M6 Phase 3: action ports, interventional state and sequential refutation.

use std::collections::{BTreeMap, BTreeSet};

use arkhe::env::interactive::ActionFrame;
use arkhe::env::interactive_tasks::M6TaskKind;
use arkhe::harness::action_runner::{ActiveUnit, EpisodeState, RunUntil, run_active_unit};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::metrics::{
    MacroDef, MacroNode, PaletteCircuit, circuit_code_bits_with_tax, expand_macros_to_primitives,
};
use arkhe::structural::action::cone_signature;
use arkhe::structural::interventions::{
    Counterexample, RefutationTest, ScoredTick, Verdict, cone_reads, span_of_reads,
};
use arkhe::structural::sleep::SleepSchedule;
use arkhe::structural::{
    ActionMode, EconomyConfig, EditableCircuit, GrowthConfig, HypothesisStatus,
    stack_output_binary_op, verify_epistemic_mdl_conservation,
};
use arkhe::substrate::{
    Circuit, Edge, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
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

/// The cones of `port` as circuits of their own, each driving `port`: both arms of every
/// comparator on it, or else its driver. Macro calls are expanded first (DR #70.18).
fn cone_circuits(editable: &EditableCircuit, port: u16) -> Vec<Circuit> {
    let circuit = &editable.expand_macros_to_primitives().unwrap();
    // Comparator `Sub` ids index the live nodes, so the expansion must keep them in place.
    assert_eq!(circuit.nodes(), editable.circuit().nodes());
    let comparators = editable.economy().comparators().iter();
    let mut sinks: Vec<SignalSink> = comparators
        .filter(|c| c.target_port == port)
        .flat_map(|c| {
            [0, 1].map(|input| SignalSink::NodeIn {
                node: c.sub_node,
                port: input,
            })
        })
        .collect();
    if sinks.is_empty() {
        sinks.push(SignalSink::BoundaryOut(port));
    }
    sinks
        .into_iter()
        .filter_map(|sink| cone_into(circuit, sink, port))
        .collect()
}

/// The cone feeding `sink` as a circuit of its own driving `port`.
fn cone_into(circuit: &Circuit, sink: SignalSink, port: u16) -> Option<Circuit> {
    let roots: Vec<&Edge> = circuit.edges().iter().filter(|e| e.dst == sink).collect();
    let mut members = BTreeSet::new();
    let mut stack: Vec<SignalSource> = roots.iter().map(|e| e.src).collect();
    while let Some(src) = stack.pop() {
        if let SignalSource::NodeOut { node, .. } = src
            && members.insert(node)
        {
            let inputs = circuit
                .edges()
                .iter()
                .filter(|e| matches!(e.dst, SignalSink::NodeIn { node: n, .. } if n == node));
            stack.extend(inputs.map(|e| e.src));
        }
    }
    let ids: Vec<NodeId> = members.into_iter().collect();
    let mut cone = Circuit::new(
        circuit.width(),
        circuit.num_inputs(),
        circuit.num_outputs(),
        circuit.wire_delay(),
    );
    for &node in &ids {
        cone.add_node_with_width(
            circuit.nodes()[node.index()],
            circuit.node_input_width(node),
        );
    }
    let id = |node: NodeId| NodeId(u32::try_from(ids.binary_search(&node).unwrap()).unwrap());
    let source = |src: SignalSource| match src {
        SignalSource::NodeOut { node, port } => SignalSource::NodeOut {
            node: id(node),
            port,
        },
        boundary @ SignalSource::BoundaryIn(_) => boundary,
    };
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node, port } = edge.dst
            && ids.binary_search(&node).is_ok()
        {
            let sink = SignalSink::NodeIn {
                node: id(node),
                port,
            };
            cone.connect_hops(source(edge.src), sink, edge.hops);
        }
    }
    for edge in &roots {
        cone.connect_hops(source(edge.src), SignalSink::BoundaryOut(port), edge.hops);
    }
    (!roots.is_empty()).then_some(cone)
}

/// The test's own reading of DR #70.17: every reader of a `Split` reads that `Split`'s source, hops
/// added up. M6 circuits hold no loop of only `Split` nodes, so one fails the test.
fn without_splits(cone: &Circuit, port: u16) -> Circuit {
    let mut bare = cone.clone();
    for edge in cone.edges() {
        let (mut src, mut hops) = (edge.src, edge.hops);
        let mut passed = BTreeSet::new();
        while let SignalSource::NodeOut { node, .. } = src
            && cone.nodes()[node.index()] == Primitive::Split
        {
            assert!(passed.insert(node), "loop of only Split nodes");
            let input = SignalSink::NodeIn { node, port: 0 };
            let feed = cone.edges().iter().find(|e| e.dst == input).unwrap();
            (src, hops) = (feed.src, hops + feed.hops);
        }
        bare.disconnect(edge.src, edge.dst);
        bare.connect_hops(src, edge.dst, hops);
    }
    cone_into(&bare, SignalSink::BoundaryOut(port), port).unwrap()
}

fn signature(cone: &Circuit, port: u16) -> String {
    cone_signature(cone, port, 0).unwrap().0
}

/// DR #69.6 read independently of the learner's gate: the signature of a `refuted` cone, or the DR
/// #69.4 law on one stored entry, with signature and `L(H')` blind to `Split` (DR #70.17).
fn excluded(cone: &Circuit, port: u16, refuted: &[String], entries: &[Counterexample]) -> bool {
    let bare = without_splits(cone, port);
    if refuted.contains(&signature(&bare, port)) {
        return true;
    }
    let roots: Vec<(SignalSource, u16)> = cone
        .edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
        .map(|e| (e.src, e.hops))
        .collect();
    let Some(reads) = cone_reads(cone, &roots).filter(|r| !r.is_empty()) else {
        return false;
    };
    let bits = circuit_code_bits_with_tax(&bare, 0, EconomyConfig::default().split_code_tax);
    let compiled = cone.compile().unwrap();
    let width = cone.output_width(port);
    entries.iter().any(|entry| {
        let mut test = RefutationTest::new(bits, entry.test_index, span_of_reads(port, &reads));
        let mut state = ScalarState::new(&compiled);
        let mut input = vec![0u64; usize::from(compiled.num_inputs())];
        let mut outputs = vec![0u64; usize::from(compiled.num_outputs())];
        let frames = entry.context.iter().chain(&entry.test_frames);
        let mut verdicts = frames
            .chain(&entry.after_last_probe)
            .enumerate()
            .map(|(i, frame)| {
                state.step(&compiled, &input, &mut outputs).unwrap();
                let channels = input.len();
                input.copy_from_slice(&frame[..channels]);
                if i < entry.context.len() || entry.masks[i] >> port & 1 == 1 {
                    return None;
                }
                let intervened = reads.iter().any(|&(channel, lag)| {
                    i.checked_sub(lag as usize)
                        .is_some_and(|t| entry.masks[t] >> channel & 1 == 1)
                });
                test.observe(ScoredTick {
                    tick: i as u64,
                    intervened,
                    changes_prediction: false,
                    matched: width.normalize(outputs[usize::from(port)])
                        == width.normalize(frame[usize::from(port)]),
                })
            });
        verdicts.any(|v| v == Some(Verdict::Refuted))
    })
}

/// Steps one active episode and checks every cone that appears against the entries stored before
/// it. Returns the learner's `[stored, rejections, evictions]`.
fn adv_act_6(kind: M6TaskKind, bits: u8, regime: M6Regime, schedule: SleepSchedule) -> [u64; 3] {
    let label = format!("{kind:?} k={bits} {regime:?} {schedule:?}");
    let spec = ActionTaskSpec {
        kind,
        width: Width::new(bits).unwrap(),
        regime,
    };
    let mut episode = EpisodeState::new(spec, 0, schedule, HORIZON, None).unwrap();
    episode.set_action_mode(ActionMode::EpistemicGuided);
    let ports = episode.learner.editable().circuit().num_outputs();
    let mut live: Vec<BTreeSet<String>> = vec![BTreeSet::new(); usize::from(ports)];
    let mut entries: Vec<Vec<Counterexample>> = vec![Vec::new(); usize::from(ports)];
    // Every raw cone seen while live, and the refuted ones of each port with `Split` bypassed.
    let mut seen: Vec<BTreeMap<String, Circuit>> = vec![BTreeMap::new(); usize::from(ports)];
    let mut banned: Vec<Vec<String>> = vec![Vec::new(); usize::from(ports)];
    // Cone count and node total of each port, and whether an entry still waits for its tail.
    let mut size = vec![(0, 0); usize::from(ports)];
    let mut waited = vec![false; usize::from(ports)];
    for tick in 1.. {
        episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
        for port in 0..ports {
            let p = usize::from(port);
            let cones = cone_circuits(episode.learner.editable(), port);
            let refuted = episode.learner.refutations().iter();
            let stored = episode.learner.counterexamples(port);
            let waiting = refuted.filter(|r| r.port == port).count() > stored.len();
            let now = (
                cones.len(),
                cones.iter().map(Circuit::node_count).sum::<usize>(),
            );
            // Excision may rewrite a cone while the port waits; nothing may be added to it.
            if waiting && waited[p] {
                assert!(
                    now.0 <= size[p].0 && now.1 <= size[p].1,
                    "{label}: port {port} grew while waiting, tick {tick}"
                );
            }
            (size[p], waited[p]) = (now, waiting);
            for cone in &cones {
                if live[p].contains(&signature(cone, port)) {
                    continue;
                }
                assert!(
                    !excluded(cone, port, &banned[p], &entries[p]),
                    "{label}: port {port} regrew an excluded law at tick {tick}: {}",
                    signature(cone, port)
                );
            }
            live[p] = cones.iter().map(|cone| signature(cone, port)).collect();
            for cone in &cones {
                seen[p].insert(signature(cone, port), cone.clone());
            }
            banned[p] = stored
                .iter()
                .map(|entry| {
                    let refutations = episode.learner.refutations().iter();
                    let raw = &refutations
                        .clone()
                        .find(|r| r.port == port && r.test_index == entry.test_index)
                        .expect("an entry without a refutation")
                        .signature;
                    let cone = seen[p].get(raw).expect("a refuted cone never seen live");
                    signature(&without_splits(cone, port), port)
                })
                .collect();
            entries[p] = stored;
        }
        if episode.is_finished() {
            break;
        }
    }
    episode.learner.counterexample_counters()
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
