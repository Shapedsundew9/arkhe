//! The period function, the rows against a run's own telemetry, and the report forms. Tests that
//! need the switch set it, so they hold whatever its default is.

use std::collections::BTreeMap;

use super::*;
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};
use crate::harness::t4_tasks::t4_task_registry;
use crate::harness::transfer_runner::{event_table, run_t4_seed_batch_with_threads};
use crate::rng::SeedBank;
use crate::structural::growth::GrowthConfig;
use crate::substrate::{Width, WireDelayMode};

/// A law whose state `s` emits `frames[s]` and steps on, the last state returning to `back_to`.
fn law(width: Width, frames: &[&[u64]], back_to: usize) -> FiniteStateSpec {
    let next = |s: usize| {
        if s + 1 < frames.len() { s + 1 } else { back_to }
    };
    FiniteStateSpec {
        width,
        channels: frames[0].len() as u16,
        num_states: frames.len(),
        initial_state: 0,
        transitions: (0..frames.len())
            .map(|s| (next(s), frames[s].to_vec()))
            .collect(),
        scope: EpsilonMachineScope::StationaryProcess,
    }
}

#[test]
fn a_period_is_read_from_the_law_per_port_after_the_transient() {
    let motif = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 1, 1],
    };
    let generator = motif.build(Width::BITS_1).unwrap();
    assert_eq!(generator_periods(&generator), [Some(3)]);
    // The motif repeats inside its nominal period.
    let repeated = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 1, 0, 1, 0, 1],
    };
    let generator = repeated.build(Width::BITS_1).unwrap();
    assert_eq!(generator_periods(&generator), [Some(2)]);

    // Two ports with different periods.
    let two = law(Width::BITS_1, &[&[0, 0], &[1, 0], &[0, 1], &[1, 1]], 0);
    assert_eq!(spec_periods(&two), [Some(2), Some(4)]);

    // The first two states are a transient.
    let late = law(Width::BITS_2, &[&[3], &[3], &[0], &[1], &[2]], 2);
    assert_eq!(spec_periods(&late), [Some(3)]);

    // Bit 0 of `0,1,2,3` has period 2 and bit 1 period 4.
    let count = law(Width::BITS_2, &[&[0], &[1], &[2], &[3]], 0);
    assert_eq!(spec_bit_period(&count, 0, 0), Some(2));
    assert_eq!(spec_bit_period(&count, 0, 1), Some(4));
}

#[test]
fn no_period_without_a_stationary_exported_law() {
    let mut staged = law(Width::BITS_1, &[&[0], &[1]], 0);
    staged.scope = EpsilonMachineScope::CurriculumFinalStage {
        stage_index: 1,
        total_stages: 2,
        ticks_per_stage: 8,
    };
    assert_eq!(spec_periods(&staged), [None]);
    assert_eq!(spec_bit_period(&staged, 0, 0), None);

    // The interactive generators export no law; `C4` has no passive one either.
    let m6 = |kind| M6Generator::new(kind, Width::BITS_2, SeedBank::new(0));
    assert!(generator_periods(&m6(M6TaskKind::SpuriousFork)).is_empty());
    assert!(passive_periods(&m6(M6TaskKind::ActiveQueryTransducer)).is_empty());
    assert!(
        passive_periods(&m6(M6TaskKind::SpuriousFork))
            .iter()
            .all(Option::is_some)
    );

    // A walked stream: period 3, and a ramp that never repeats.
    let frames: Vec<Vec<u64>> = (0..64).map(|t| vec![t % 3, t]).collect();
    assert_eq!(stream_periods(&frames), [Some(3), None]);
}

/// A switched-on or switched-off learner after `ticks` of a periodic motif.
fn run(switch: bool, seed: u64, ticks: u64) -> (ArkheLearner, Vec<Option<u32>>) {
    let config = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 0, 1],
    };
    let generator = config.build(Width::BITS_1).unwrap();
    let periods = generator_periods(&generator);
    let seeds = SeedBank::new(seed);
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds).unwrap();
    let growth = GrowthConfig {
        event_driven_search: switch,
        ..GrowthConfig::default()
    };
    let mut learner = ArkheLearner::new(
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        growth,
        seeds,
    )
    .unwrap();
    let mut budget = TickBudget::new(u64::MAX);
    let (mut clean, mut obs) = (vec![0u64], vec![0u64]);
    for _ in 0..ticks {
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.predict(&mut budget);
        let _ = learner.observe(&obs, &mut budget);
    }
    (learner, periods)
}

fn recorded(runs: &[EventRun]) -> EventTable {
    let mut table = EventTable::default();
    for run in runs {
        table.record("family", "arm", "task", "Clean", run);
    }
    table
}

#[test]
fn a_row_is_the_runs_own_telemetry_and_seeds_sum() {
    let (learner, periods) = run(true, 0, 4000);
    let port = &learner.event_search_telemetry()[0];
    assert!(port.counters.suspensions > 0);
    let one = EventRun::of(&learner, || periods.clone());
    let table = recorded(std::slice::from_ref(&one));
    let (key, row) = table.rows().next().unwrap();
    assert_eq!((key.width, key.port, row.runs), (1, 0, 1));
    assert_eq!(row.counters, port.counters);
    assert_eq!(row.suspended_ring_delays, port.suspended_ring_delays);
    assert_eq!(row.true_period, TruePeriod::Period(3));

    let both = recorded(&[one.clone(), one]);
    let (_, sum) = both.rows().next().unwrap();
    assert_eq!(sum.runs, 2);
    assert_eq!(sum.counters.suspensions, 2 * port.counters.suspensions);
    assert_eq!(sum.counters.wake_tests, 2 * port.counters.wake_tests);
}

fn port_run(delays: &[(u32, u64)], period: Option<u32>) -> EventRun {
    let search = EventSearchPort {
        port: 0,
        counters: EventSearchTelemetry::default(),
        suspended_ring_delays: delays.iter().copied().collect::<BTreeMap<_, _>>(),
    };
    EventRun::from_ports(vec![search], |_| 1, || vec![period])
}

#[test]
fn wrong_rings_are_counted_per_run_before_the_sum() {
    let runs = [
        port_run(&[(3, 5), (6, 2)], Some(3)),
        port_run(&[(3, 1), (4, 7)], Some(4)),
    ];
    let table = recorded(&runs);
    let (_, row) = table.rows().next().unwrap();
    assert_eq!(row.true_period, TruePeriod::Varies);
    assert_eq!(row.wrong_rings_suspended, Some(2 + 1));
    assert_eq!(row.suspended_ring_delays[&3], 6);

    let mixed = recorded(&[runs[0].clone(), port_run(&[(3, 1)], None)]);
    let (_, row) = mixed.rows().next().unwrap();
    assert_eq!(row.true_period, TruePeriod::NotApplicable);
    assert_eq!(row.wrong_rings_suspended, None);

    for (table, period, wrong) in [
        (&table, "varies", serde_json::json!(3)),
        (
            &mixed,
            "not applicable",
            serde_json::json!("not applicable"),
        ),
    ] {
        let json = serde_json::to_value(table).unwrap();
        assert_eq!(json[0]["true_period"], period);
        assert_eq!(json[0]["wrong_rings_suspended"], wrong);
        assert_eq!(&serde_json::from_value::<EventTable>(json).unwrap(), table);
    }
}

#[test]
fn the_switch_off_leaves_no_row_and_no_guard_key() {
    let (learner, periods) = run(false, 0, 500);
    let table = recorded(&[EventRun::of(&learner, || periods)]);
    assert!(table.is_empty());
    let cliff = serde_json::to_value(CliffCountersSummary::from(&learner.telemetry())).unwrap();
    for key in ["lock_guard_short_buffer", "lock_blocked_by_growth_guard"] {
        assert!(cliff.get(key).is_none(), "{key}");
    }
}

#[test]
fn the_table_does_not_depend_on_the_order_of_runs_or_threads() {
    let runs: Vec<EventRun> = (0..4)
        .map(|seed| {
            let (learner, periods) = run(true, seed, 1500);
            EventRun::of(&learner, || periods)
        })
        .collect();
    let mut reversed = EventTable::default();
    for run in runs.iter().rev() {
        reversed.merge(&recorded(std::slice::from_ref(run)));
    }
    assert_eq!(recorded(&runs), reversed);

    // A report's own table, built by one worker and by several.
    let tasks = vec![t4_task_registry().swap_remove(0)];
    let report = |threads| {
        let (cache, outcomes, _, _) = run_t4_seed_batch_with_threads(&tasks, 0, 2, Some(threads));
        event_table(&cache, &outcomes)
    };
    let table = report(1);
    assert_eq!(table, report(4));
    assert_eq!(
        table.is_empty(),
        !GrowthConfig::default().event_driven_search
    );
}
