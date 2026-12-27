//! The wake law against the plain loop over every start, and the conditions that open and end a
//! suspension (DR #74 D4).

use rand::Rng;

use super::*;
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::interventions::kt_bits;

#[test]
fn wake_test_decides_as_the_plain_loop_over_every_start() {
    let mut fired = 0u32;
    let mut quiet = 0u32;
    for seed in 0..400u64 {
        let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
        let rate = [0.5, 33.0 / 65.0, 64.5 / 65.0, 0.9, 0.2][rng.next_u64() as usize % 5];
        let threshold = 0.25 * (rng.next_u64() % 80) as f64;
        let mut test = WakeTest::new(rate, threshold);
        let percent = [0, 2, 10, 50, 90, 100][rng.next_u64() as usize % 6];
        let mut matches = Vec::new();
        for tick in 0..200 {
            matches.push(rng.next_u64() % 100 >= percent);
            let got = test.observe(matches[tick]);
            // The tables only grow, so the loop above and the one below read the same bits.
            assert_eq!(got, test.any_start(), "seed {seed} tick {tick}");
            {
                let n = matches.len() as u32;
                let m = matches.iter().filter(|&&v| v).count() as u32;
                let direct = kt_bits(m, n)
                    - f64::from(m) * rate.log2()
                    - f64::from(n - m) * (1.0 - rate).log2();
                assert!((test.evidence(m, n) - direct).abs() < 1e-9);
            }
            if got {
                fired += 1;
                break;
            }
            quiet += 1;
        }
    }
    assert!(fired > 50 && quiet > 1000, "{fired} {quiet}");
}

#[test]
fn a_threshold_equal_to_the_largest_evidence_still_fires() {
    for seed in 0..100u64 {
        let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
        let matches: Vec<bool> = (0..120)
            .map(|_| !rng.next_u64().is_multiple_of(5))
            .collect();
        let mut probe = WakeTest::new(0.97, f64::INFINITY);
        let mut best = f64::NEG_INFINITY;
        for &matched in &matches {
            assert!(!probe.observe(matched));
        }
        for s in 0..matches.len() {
            let m = matches[s..].iter().filter(|&&v| v).count() as u32;
            best = best.max(probe.evidence(m, (matches.len() - s) as u32));
        }
        for (threshold, expected) in [(best, true), (best.next_up(), false)] {
            probe.threshold = threshold;
            assert_eq!(probe.any_start(), expected, "seed {seed}");
        }
    }
}

#[test]
fn wake_test_searches_far_fewer_starts_than_ticks() {
    let mut rng = SeedBank::new(3).stream(StreamDomain::GeneratorInit);
    let mut test = WakeTest::new(0.9, f64::INFINITY);
    for _ in 0..40_000 {
        test.observe(!rng.next_u64().is_multiple_of(10));
    }
    assert!(test.hull_size() < 200, "hull {}", test.hull_size());
}

/// A switched-on learner whose one port has a locked suspension lock and no suspension.
fn locked() -> ArkheLearner {
    let growth = GrowthConfig {
        event_driven_search: true,
        ..GrowthConfig::default()
    };
    let width = Width::new(1).unwrap();
    let mut learner = ArkheLearner::new(
        width,
        1,
        WireDelayMode::Combinational,
        growth,
        SeedBank::new(0),
    )
    .unwrap();
    let mut budget = TickBudget::new(u64::MAX);
    for _ in 0..2 * learner.obs_horizon() {
        let _ = PredictorBaseline::predict(&mut learner, &mut budget);
        let _ = PredictorBaseline::observe(&mut learner, &[0], &mut budget);
    }
    let event = learner.port_states[0].event.as_mut().unwrap();
    assert!(event.lock.t_lock().is_some() && event.wake.is_some());
    event.suspended = None;
    event.telemetry = EventSearchTelemetry {
        wake_tests: event.telemetry.wake_tests,
        ..EventSearchTelemetry::default()
    };
    learner
}

fn counters(learner: &ArkheLearner) -> EventSearchTelemetry {
    learner.event_search_telemetry()[0].counters
}

fn step(learner: &mut ArkheLearner, truth: u64) {
    let mut budget = TickBudget::new(u64::MAX);
    let _ = PredictorBaseline::predict(learner, &mut budget);
    let _ = PredictorBaseline::observe(learner, &[truth], &mut budget);
}

/// Adds an `Eqz` of the input, which opens a new structure epoch.
fn edit_with(learner: &mut ArkheLearner) {
    let mut circuit = learner.editable.circuit().clone();
    let node = circuit.add_node_with_width(Primitive::Eqz, Width::new(1).unwrap());
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node, port: 0 },
    );
    let old: Vec<Option<NodeId>> = (0..learner.editable.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let new = NodeId(old.len() as u32);
    learner
        .apply_external_edit(circuit, &old, &[new], InjectionMode::Juvenile)
        .unwrap();
}

const COMPLETE: SearchRun = SearchRun {
    suspended: false,
    found: false,
    failed: false,
    cut: false,
    bands_run: 0,
    truncated: false,
};

#[test]
fn only_a_locked_port_with_a_complete_search_is_suspended() {
    let mut learner = locked();
    let incomplete = [
        SearchRun {
            found: true,
            ..COMPLETE
        },
        SearchRun {
            failed: true,
            ..COMPLETE
        },
        SearchRun {
            cut: true,
            ..COMPLETE
        },
        SearchRun {
            suspended: true,
            ..COMPLETE
        },
    ];
    for run in incomplete {
        learner.note_search(0, run, false);
        assert!(!learner.search_suspended(0), "{run:?}");
    }
    // A deeper band that did not run.
    learner.note_search(0, COMPLETE, true);
    assert!(!learner.search_suspended(0));
    // No lock.
    let mut unlocked = learner.clone();
    unlocked.reset_event_lock(0);
    unlocked.note_search(0, COMPLETE, false);
    assert!(!unlocked.search_suspended(0));
    // A window that is not full.
    let mut short = learner.clone();
    short.obs_window = ObservationWindow::new(1, short.obs_horizon());
    short.note_search(0, COMPLETE, false);
    assert!(!short.search_suspended(0));
    // All met.
    learner.note_search(
        0,
        SearchRun {
            truncated: true,
            ..COMPLETE
        },
        false,
    );
    assert!(learner.search_suspended(0));
    assert_eq!(counters(&learner).suspensions, 1);
    assert_eq!(counters(&learner).truncated_suspensions, 1);
    assert_eq!(
        learner.port_states()[0].growth_telemetry.event_search,
        Some(counters(&learner))
    );
}

#[test]
fn a_window_that_crosses_an_epoch_does_not_suspend() {
    let mut learner = locked();
    let epoch = learner.editable.structure_epoch();
    edit_with(&mut learner);
    assert_ne!(learner.editable.structure_epoch(), epoch);
    learner.note_search(0, COMPLETE, false);
    assert!(!learner.search_suspended(0));
    for _ in 0..4 * learner.obs_horizon() {
        step(&mut learner, 0);
    }
    learner.port_states[0].event.as_mut().unwrap().suspended = None;
    learner.note_search(0, COMPLETE, false);
    assert!(learner.search_suspended(0));
}

#[test]
fn each_of_the_three_ends_works() {
    // The wake law: the law of the port changes. It also resets the lock.
    let mut law = locked();
    law.note_search(0, COMPLETE, false);
    for _ in 0..3 {
        step(&mut law, 1);
    }
    assert!(!law.search_suspended(0));
    assert_eq!(counters(&law).wakes_law, 1);
    assert!(
        law.port_states[0]
            .event
            .as_ref()
            .unwrap()
            .lock
            .t_lock()
            .is_none()
    );

    // An edit: the suspension ends and the lock stays.
    let mut edit = locked();
    edit.note_search(0, COMPLETE, false);
    edit_with(&mut edit);
    assert!(!edit.search_suspended(0));
    step(&mut edit, 0);
    assert_eq!(counters(&edit).wakes_epoch, 1);
    assert!(
        edit.port_states[0]
            .event
            .as_ref()
            .unwrap()
            .lock
            .t_lock()
            .is_some()
    );

    // A library change: the stored entries no longer equal the library's.
    let mut library = locked();
    library.note_search(0, COMPLETE, false);
    let event = library.port_states[0].event.as_mut().unwrap();
    event.suspended.as_mut().unwrap().library.push(MacroDef {
        name: "other".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: Circuit::new(Width::new(1).unwrap(), 1, 1, WireDelayMode::Combinational),
    });
    assert!(!library.search_suspended(0));
    step(&mut library, 0);
    assert_eq!(counters(&library).wakes_library, 1);
}

#[test]
fn switched_off_no_lock_is_fed_and_no_key_is_written() {
    let width = Width::new(1).unwrap();
    let mut learner = ArkheLearner::new(
        width,
        1,
        WireDelayMode::Combinational,
        GrowthConfig {
            event_driven_search: false,
            ..GrowthConfig::default()
        },
        SeedBank::new(0),
    )
    .unwrap();
    for _ in 0..200 {
        step(&mut learner, 0);
    }
    assert!(learner.port_states[0].event.is_none());
    assert!(
        learner.port_states[0]
            .growth_telemetry
            .event_search
            .is_none()
    );
    let json = serde_json::to_string(&learner.telemetry()).unwrap();
    assert!(!json.contains("event_search"), "{json}");
    let config = serde_json::to_string(&GrowthConfig::default()).unwrap();
    assert!(!config.contains("event_driven_search"), "{config}");
}

/// Two views of one driver, so that Stage 3 can protect the target, with a fault on channel 0
/// from tick 1000.
fn faulted_multiview() -> crate::env::NoisyEnvironment<crate::env::TierGenerator> {
    use crate::env::{
        GeneratorConfig, LfsrStage, MultiViewDriver, MultiViewTarget, MultiViewTransform,
        NoiseModel, NoisyEnvironment,
    };
    let view = |delay, add_b| MultiViewTransform {
        delay,
        mul_a: 1,
        add_b,
    };
    let generator = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::Lfsr {
            stage: LfsrStage {
                taps: vec![1, 1, 0, 1],
                init: vec![1, 0, 1, 1],
            },
        },
        view_0: view(1, 0),
        view_1: view(0, 1),
        target: MultiViewTarget::Affine {
            lag: 2,
            mul_a: 1,
            add_b: 0,
        },
    }
    .build(Width::BITS_1)
    .unwrap();
    let noise = NoiseModel::ChannelFaultSchedule {
        base_epsilon: 0.0,
        base_channels: Vec::new(),
        fault_tick: 1000,
        fault_epsilon: 0.5,
        fault_channels: vec![0],
    };
    NoisyEnvironment::new(generator, noise, SeedBank::new(11)).unwrap()
}

fn multiview_learner(event_driven_search: bool) -> ArkheLearner {
    let growth = GrowthConfig {
        event_driven_search,
        ..GrowthConfig::default()
    };
    ArkheLearner::new(
        Width::BITS_1,
        3,
        WireDelayMode::Combinational,
        growth,
        SeedBank::new(11),
    )
    .unwrap()
}

/// Suspends every port that has a driver.
fn suspend_driven_ports(learner: &mut ArkheLearner) {
    let epoch = learner.editable.structure_epoch();
    let library = learner.editable.axiom_library().level0_palette_defs();
    let driven: Vec<bool> = (0..learner.port_states.len())
        .map(|p| {
            let sink = SignalSink::BoundaryOut(p as u16);
            let edges = learner.editable.circuit().edges();
            edges.iter().any(|e| e.dst == sink)
        })
        .collect();
    for (state, driven) in learner.port_states.iter_mut().zip(driven) {
        if let Some(event) = state.event.as_mut().filter(|_| driven) {
            event.suspended = Some(Suspension {
                epoch,
                library: library.clone(),
            });
        }
    }
}

#[test]
fn stage3_handoff_and_excision_run_on_a_suspended_port() {
    let mut env = faulted_multiview();
    let mut learner = multiview_learner(true);
    let mut budget = TickBudget::new(200_000);
    let (mut clean, mut observed) = ([0u64; 3], [0u64; 3]);
    let mut suspended_before_stage3 = false;
    for _ in 0..1400 {
        env.step_frame(&mut clean, &mut observed);
        let _ = PredictorBaseline::predict(&mut learner, &mut budget);
        suspend_driven_ports(&mut learner);
        suspended_before_stage3 |=
            learner.redundancy_sprout_events() == 0 && learner.search_suspended(2);
        let _ = PredictorBaseline::observe(&mut learner, &observed, &mut budget);
    }
    assert!(suspended_before_stage3);
    assert!(learner.redundancy_sprout_events() >= 1, "Stage 3");
    assert!(learner.driver_handoff_events() >= 1, "handoff");
    assert!(learner.disagreement_prune_events() >= 1, "excision");
}

#[test]
fn switched_on_equals_switched_off_until_the_first_suspension() {
    let width = Width::new(1).unwrap();
    let learner = |event_driven_search| {
        let growth = GrowthConfig {
            event_driven_search,
            ..GrowthConfig::default()
        };
        ArkheLearner::new(
            width,
            1,
            WireDelayMode::Combinational,
            growth,
            SeedBank::new(1),
        )
        .unwrap()
    };
    let (mut off, mut on) = (learner(false), learner(true));
    let (mut budget_off, mut budget_on) = (TickBudget::new(200_000), TickBudget::new(200_000));
    let mut suspended_at = None;
    for tick in 0..1000 {
        let observed = [[0u64, 0, 1][tick % 3]];
        let a = PredictorBaseline::predict(&mut off, &mut budget_off);
        let b = PredictorBaseline::predict(&mut on, &mut budget_on);
        assert_eq!(a, b, "tick {tick}");
        let _ = PredictorBaseline::observe(&mut off, &observed, &mut budget_off);
        let _ = PredictorBaseline::observe(&mut on, &observed, &mut budget_on);
        let mut telemetry = on.telemetry();
        if telemetry
            .event_search
            .iter()
            .any(|p| p.counters.suspensions > 0)
        {
            suspended_at = Some(tick);
            break;
        }
        telemetry.event_search.clear();
        assert_eq!(telemetry, off.telemetry(), "tick {tick}");
        assert_eq!(budget_on.consumed(), budget_off.consumed(), "tick {tick}");
        assert_eq!(on.editable.circuit(), off.editable.circuit(), "tick {tick}");
    }
    assert!(suspended_at.is_some_and(|t| t > 64), "{suspended_at:?}");
}

/// Loopback still prunes the minority route of three on a suspended port.
#[test]
fn sleep_runs_on_a_suspended_port() {
    use crate::structural::build_autonomous_ring_source;
    use crate::structural::graph_edit::splice_comparator_onto_port;

    let width = Width::new(1).unwrap();
    let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = circuit.add_node(Primitive::Delay { init: 0 });
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let (_, _, right) = build_autonomous_ring_source(&mut circuit, 2, &[0, 1]);
    let first = splice_comparator_onto_port(&mut circuit, 0, right).unwrap();
    let (_, _, wrong) = build_autonomous_ring_source(&mut circuit, 6, &[0, 1, 0, 1, 0, 0]);
    let second = splice_comparator_onto_port(&mut circuit, 0, wrong).unwrap();
    let mut editable = EditableCircuit::new(circuit, EconomyConfig::default()).unwrap();
    for spliced in [first, second] {
        editable
            .register_comparator(spliced.sub_node, spliced.eqz_node, 0, 0b1, 0)
            .unwrap();
    }
    let growth = GrowthConfig {
        event_driven_search: true,
        ..GrowthConfig::default()
    };
    let mut learner = ArkheLearner::from_editable(editable, growth, SeedBank::new(0)).unwrap();
    for t in 0..60u64 {
        step(&mut learner, t % 2);
        suspend_driven_ports(&mut learner);
    }
    suspend_driven_ports(&mut learner);
    assert!(learner.search_suspended(0));
    let report = learner.run_offline_loopback(128);
    assert_eq!(report.minority_routes_pruned, 1, "{report:?}");
}
