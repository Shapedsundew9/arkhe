//! M7a phase clock (census C1). The clock is process-wide, so the tests share one lock.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::harness::m7_census::ProfileRun;
use arkhe::rng::SeedBank;
use arkhe::structural::phase_clock::{self, Phase, PhaseTotals, SearchPart};
use arkhe::structural::{ArkheLearner, EconomyConfig, GrowthConfig};
use arkhe::substrate::{Width, WireDelayMode};

static CLOCK: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    CLOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn since(before: &PhaseTotals, phase: Phase) -> (u64, u64) {
    let now = phase_clock::snapshot();
    let i = phase as usize;
    (
        now.nanos[i] - before.nanos[i],
        now.entries[i] - before.entries[i],
    )
}

fn nap() {
    std::thread::sleep(Duration::from_millis(20));
}

#[test]
fn nested_phases_are_exclusive_and_threads_add_up() {
    let _lock = exclusive();
    let before = phase_clock::snapshot();
    // Off: nothing is recorded.
    phase_clock::timed(Phase::Sleep, nap);
    assert_eq!(phase_clock::snapshot(), before);

    phase_clock::set_enabled(true);
    let outer = std::time::Instant::now();
    {
        let _sleep = phase_clock::enter(Phase::Sleep);
        for _ in 0..3 {
            phase_clock::timed(Phase::Egraph, nap);
        }
    }
    let wall = u64::try_from(outer.elapsed().as_nanos()).unwrap();
    let (sleep_ns, sleep_entries) = since(&before, Phase::Sleep);
    let (egraph_ns, egraph_entries) = since(&before, Phase::Egraph);
    assert_eq!((sleep_entries, egraph_entries), (1, 3));
    assert!(egraph_ns >= 60_000_000);
    assert!(sleep_ns + egraph_ns <= wall);
    assert!(sleep_ns < 20_000_000, "{sleep_ns}");

    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| phase_clock::timed(Phase::Planner, nap));
        }
    });
    let (planner_ns, planner_entries) = since(&before, Phase::Planner);
    assert_eq!(planner_entries, 2);
    assert!(planner_ns >= 40_000_000);
    phase_clock::set_enabled(false);
}

#[test]
fn search_entries_are_exclusive_and_only_count_inside_a_search_pass() {
    let _lock = exclusive();
    phase_clock::set_enabled(true);
    let before = phase_clock::snapshot();
    let part = |part| phase_clock::in_search(part, nap);
    // Outside a search pass, also in a replay loop inside one, nothing gets an entry.
    part(SearchPart::NodeEval);
    phase_clock::timed(Phase::Sleep, || part(SearchPart::Excision));
    let outer = std::time::Instant::now();
    phase_clock::timed(Phase::SearchPass1, || {
        phase_clock::timed(Phase::Replay, || part(SearchPart::NodeEval));
        phase_clock::in_search(SearchPart::DeepLag, || part(SearchPart::Commit));
    });
    phase_clock::timed(Phase::SearchPass2, || {
        part(SearchPart::Ring);
        phase_clock::timed(Phase::SearchStage3, || part(SearchPart::NodeEval));
        part(SearchPart::Macro);
    });
    let wall = u64::try_from(outer.elapsed().as_nanos()).unwrap();
    phase_clock::set_enabled(false);
    let entries = |p| since(&before, p).1;
    for p in [
        Phase::SearchDeepLag,
        Phase::SearchCommit,
        Phase::SearchStage3,
        Phase::SearchStage3NodeEval,
        Phase::SearchStage3Macro,
    ] {
        assert_eq!(entries(p), 1, "{p:?}");
    }
    for p in [
        Phase::SearchExcision,
        Phase::SearchRing,
        Phase::SearchNodeEval,
        Phase::SearchMacro,
    ] {
        assert_eq!(entries(p), 0, "{p:?}");
    }
    // Sleep was timed before `outer` started; every other entry lies inside it.
    let total: u64 = Phase::ALL
        .iter()
        .filter(|&&p| p != Phase::Sleep)
        .map(|&p| since(&before, p).0)
        .sum();
    assert!(total <= wall, "{total} {wall}");
    // Parents keep none of the time of their entries.
    assert!(since(&before, Phase::SearchDeepLag).0 < 20_000_000);
    assert!(since(&before, Phase::SearchStage3).0 < 20_000_000);
}

#[test]
fn learner_telemetry_is_the_same_with_the_clock_on_and_off() {
    let _lock = exclusive();
    let run = || {
        let mut learner = ArkheLearner::new_with_config(
            Width::new(2).unwrap(),
            1,
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig::default(),
            SeedBank::new(3),
        )
        .unwrap();
        let mut budget = TickBudget::new(u64::MAX);
        let motif = [0u64, 1, 3];
        let predictions: Vec<Vec<u64>> = (0..600)
            .map(|t| {
                let p = learner.predict(&mut budget);
                learner.observe(&[motif[t % motif.len()]], &mut budget);
                p
            })
            .collect();
        (
            predictions,
            learner.telemetry(),
            learner.editable().circuit().clone(),
        )
    };
    let off = run();
    let before = phase_clock::snapshot();
    let dir = std::env::temp_dir().join(format!("arkhe-m7-clock-{}", std::process::id()));
    let path = dir.join("profile.json");
    let profile = ProfileRun::start(Some(path.clone())).unwrap();
    let on = run();
    profile.write("unit", 3, 1, 1, None).unwrap();
    assert_eq!(off, on);
    for phase in [
        Phase::LiveStep,
        Phase::Sensitivity,
        Phase::Ancestry,
        Phase::SearchPass1,
        Phase::SearchShortLag,
        Phase::SearchRing,
        Phase::Replay,
        Phase::OtherWake,
    ] {
        assert!(since(&before, phase).1 > 0, "{phase:?}");
    }
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(json["phases"]["ancestry"]["nanos"].as_u64().unwrap() > 0);
    std::fs::remove_dir_all(dir).unwrap();
}
