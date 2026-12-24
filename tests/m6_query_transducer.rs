//! M6 stage 4b `C4` code (DR #70.12): layout, coverage query and planted-cone refutation.
//!
//! The planted cones exercise the mechanism of DR #69.4 only. They are no evidence that arm `I`
//! refutes laws on `C4`: a cone grown while every tick is a query has no passive tick in its test,
//! so `Lambda <= 0`, and a query-blind cone gets no test.

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::interactive_tasks::M6TaskKind;
use arkhe::env::{ActionFrame, M6Generator, PeriodicPattern};
use arkhe::harness::action_runner::{EpisodeState, RunUntil};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::harness::m6_explore::select_cells;
use arkhe::rng::SeedBank;
use arkhe::structural::sleep::SleepSchedule;
use arkhe::structural::{ActionMode, ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig};
use arkhe::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

const TICKS: u64 = 600;
const SEED: u64 = 3;

fn spec(k: u8, regime: M6Regime) -> ActionTaskSpec {
    ActionTaskSpec {
        kind: M6TaskKind::ActiveQueryTransducer,
        width: Width::new(k).unwrap(),
        regime,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Planted {
    /// `s(t) + q(t)`.
    True,
    /// `s(t) + q(t-1)`.
    WrongLag,
    /// `s(t)`: the ring alone.
    QueryBlind,
}

/// A delay ring emitting `s(t)` for the prediction of tick `t + 1`, under the planted law.
fn planted(width: Width, pattern: &PeriodicPattern, law: Planted) -> Circuit {
    let mut circuit =
        Circuit::new(width, 2, 1, WireDelayMode::Combinational).with_action_outputs(1);
    let period = pattern.period();
    let ring: Vec<_> = (0..period)
        .map(|i| {
            let init = pattern.at((2 * period - 2 - i) as u64);
            circuit.add_node(Primitive::Delay { init })
        })
        .collect();
    let split = circuit.add_node(Primitive::Split);
    let out = |node, port| SignalSource::NodeOut { node, port };
    let into = |node, port| SignalSink::NodeIn { node, port };
    for pair in ring.windows(2) {
        circuit.connect(out(pair[0], 0), into(pair[1], 0));
    }
    circuit.connect(out(ring[period - 1], 0), into(split, 0));
    circuit.connect(out(split, 0), into(ring[0], 0));
    let s = out(split, 1);
    let query = match law {
        Planted::QueryBlind => None,
        Planted::True => Some(SignalSource::BoundaryIn(1)),
        Planted::WrongLag => {
            let delay = circuit.add_node(Primitive::Delay { init: 0 });
            circuit.connect(SignalSource::BoundaryIn(1), into(delay, 0));
            Some(out(delay, 0))
        }
    };
    let root = query.map_or(s, |query| {
        let add = circuit.add_node(Primitive::Add);
        circuit.connect(s, into(add, 0));
        circuit.connect(query, into(add, 1));
        out(add, 0)
    });
    circuit.connect(root, SignalSink::BoundaryOut(0));
    circuit
}

struct Run {
    learner: ArkheLearner,
    lock_tick: Option<u64>,
    /// `(observed tick, symbol)` of every query.
    queries: Vec<(u64, u64)>,
}

fn drive(cell: ActionTaskSpec, law: Planted, mode: ActionMode, budget: Option<u64>) -> Run {
    let mut env = cell.build_env(SEED).unwrap();
    let generator: &M6Generator = env.generator();
    let circuit = planted(cell.width, generator.pattern().unwrap(), law);
    // Growth and starvation are frozen in this fixture only: either would remove the planted cone
    // before a verdict.
    let economy = EconomyConfig {
        juvenile_ticks: u32::try_from(TICKS).unwrap(),
        ..EconomyConfig::default()
    };
    let editable = EditableCircuit::new(circuit, economy).unwrap();
    let growth = GrowthConfig {
        sprout_interval: u64::MAX,
        redundancy_sprouting: false,
        ..GrowthConfig::default()
    };
    let mut learner = ArkheLearner::from_editable(editable, growth, SeedBank::new(SEED)).unwrap();
    learner.set_action_mode(mode, &[1], TICKS);
    if let Some(budget) = budget {
        learner.set_action_budget(budget);
    }
    let mut ticks = TickBudget::new(u64::MAX);
    let (mut clean, mut obs) = (vec![0u64; 2], vec![0u64; 2]);
    let (mut lock_tick, mut queries) = (None, Vec::new());
    for t in 0..TICKS {
        let _ = learner.predict(&mut ticks);
        let action = learner.plan_query();
        if let ActionFrame::QuerySymbols(q) = &action {
            queries.push((t, q[0]));
            learner.mask_intervened_ports(1 << 1);
        }
        env.step_frame(&action, &mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut ticks);
        lock_tick = lock_tick.or(learner.port_lock_tick(0));
    }
    Run {
        learner,
        lock_tick,
        queries,
    }
}

#[test]
fn every_arm_has_two_inputs_one_output_and_one_action_port() {
    let kind = M6TaskKind::ActiveQueryTransducer;
    assert_eq!((kind.channels(), kind.outputs()), (2, 1));
    assert_eq!((kind.target_port(), kind.actionable_channel()), (0, 1));
    for k in [1u8, 2, 4] {
        for regime in M6Regime::ALL {
            let cell = spec(k, regime);
            assert_eq!(cell.noisy_channels(), [0], "port 0 is scored, `Q` is not");
            for schedule in [
                SleepSchedule::None,
                SleepSchedule::ConsistencyOnly,
                SleepSchedule::ConsistencyReplay,
            ] {
                let arm = EpisodeState::new(cell, SEED, schedule, 64, None).unwrap();
                let circuit = arm.learner.editable().circuit();
                assert_eq!(
                    (
                        circuit.num_inputs(),
                        circuit.num_outputs(),
                        circuit.action_output_count()
                    ),
                    (2, 1, 1)
                );
                assert_eq!(arm.learner.editable().economy().scorers().len(), 1);
            }
        }
    }
}

#[test]
fn queries_start_at_the_lock_and_cover_every_block_of_the_alphabet() {
    for k in [1u8, 2, 4] {
        let cell = spec(k, M6Regime::Clean);
        let run = drive(cell, Planted::True, ActionMode::EpistemicGuided, None);
        let lock = run.lock_tick.expect("the true cone locks");
        // The lock tick is 1-based, so it is the index of the first tick planned with a lock.
        let ticks: Vec<u64> = run.queries.iter().map(|&(t, _)| t).collect();
        assert_eq!(ticks, (lock..TICKS).collect::<Vec<u64>>(), "k={k}");
        let alphabet = 1usize << k;
        for block in run.queries.chunks_exact(alphabet) {
            let mut symbols: Vec<u64> = block.iter().map(|&(_, q)| q).collect();
            symbols.sort_unstable();
            assert_eq!(symbols, (0..alphabet as u64).collect::<Vec<u64>>(), "k={k}");
        }
        let counts = run.learner.query_counts();
        assert_eq!(counts.iter().sum::<u64>(), run.queries.len() as u64);
        assert_eq!(
            run.learner.compute_ledger().action_query_node_evals,
            0,
            "the coverage query evaluates no node"
        );
        let again = drive(cell, Planted::True, ActionMode::EpistemicGuided, None);
        assert_eq!(run.queries, again.queries, "same seed, same queries");

        let count = run.queries.len() as u64 - 7;
        let random = drive(
            cell,
            Planted::True,
            ActionMode::RandomExploratory,
            Some(count),
        );
        assert_eq!(random.queries.len() as u64, count);
    }
}

#[test]
fn a_wrong_lag_cone_is_refuted_by_queries_and_the_true_cone_is_not() {
    for k in [1u8, 2, 4] {
        for regime in [M6Regime::Clean, M6Regime::NoisyLow] {
            let cell = spec(k, regime);
            let at = format!("k={k} {}", regime.label());
            let wrong = drive(cell, Planted::WrongLag, ActionMode::EpistemicGuided, None);
            let lock = wrong
                .lock_tick
                .expect("the wrong lag fits every passive tick");
            let first = wrong.learner.refutations().first().expect(&at);
            assert_eq!(first.port, 0, "{at}");
            assert!(first.tick >= lock, "{at}");

            let right = drive(cell, Planted::True, ActionMode::EpistemicGuided, None);
            assert!(!right.queries.is_empty(), "{at}");
            assert_eq!(right.learner.tests_started(), [(0, 1)], "{at}");
            assert!(right.learner.refutations().is_empty(), "{at}");

            let blind = drive(cell, Planted::QueryBlind, ActionMode::EpistemicGuided, None);
            assert!(!blind.queries.is_empty(), "{at}");
            assert!(blind.learner.tests_started().is_empty(), "{at}");
            assert!(blind.learner.refutations().is_empty(), "{at}");
        }
    }
}

#[test]
fn a_query_arm_runs_to_the_horizon_and_queries_count_as_actions() {
    let cell = spec(1, M6Regime::Clean);
    let run = || {
        let mut arm =
            EpisodeState::new(cell, SEED, SleepSchedule::ConsistencyOnly, 600, None).unwrap();
        arm.set_action_mode(ActionMode::EpistemicGuided);
        arm.run(RunUntil::End, |_| ActionFrame::Passive);
        (arm.elapsed_ticks(), arm.learner.query_counts().to_vec())
    };
    let (ticks, counts) = run();
    assert_eq!(ticks, 600);
    assert_eq!(run().1, counts);
}

#[test]
fn active_mode_takes_query_cells_only_when_tasks_names_them() {
    let ids = |active, tasks: &[&str]| {
        let tasks: Vec<String> = tasks.iter().map(|&t| t.to_owned()).collect();
        let mut ids: Vec<&str> = select_cells(active, &tasks)
            .unwrap()
            .iter()
            .map(|c| c.kind.id())
            .collect();
        ids.dedup();
        ids
    };
    assert_eq!(ids(true, &[]), ["C1", "C2", "C3"]);
    assert_eq!(ids(true, &["C4"]), ["C4"]);
    assert_eq!(ids(false, &[]), ["C1", "C2", "C3", "C4"]);
    assert!(select_cells(true, &["C5".to_owned()]).is_err());
}
