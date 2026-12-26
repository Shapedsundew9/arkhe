//! Planted failures for every enforced bound and every non-pass status, on a one-seed dataset.

use std::sync::OnceLock;

use super::gates::{CellReport, Verdict, evaluate_g61, evaluate_g62, evaluate_g64, report_g62b};
use super::*;
use crate::env::interactive::ActionFrame;
use crate::env::interactive_tasks::M6TaskKind;
use crate::harness::action_runner::{EpisodeState, PromotionAudit, RunUntil};
use crate::harness::action_tasks::{ActionTaskSpec, M6Regime};
use crate::harness::m6_eval::{ConeReplay, RefutedCone};
use crate::harness::m6_exclusion::{ExclusionAudit, LivePromotions};
use crate::structural::ActionMode;
use crate::structural::interventions::RemovalSiteCounts;
use crate::structural::sleep::SleepSchedule;
use crate::substrate::Width;

fn spec(kind: M6TaskKind, regime: M6Regime) -> ActionTaskSpec {
    ActionTaskSpec {
        kind,
        width: Width::new(1).unwrap(),
        regime,
    }
}

/// `C1` and `C3`, `k1` Clean, seed 0.
fn data() -> M6Dataset {
    static DATA: OnceLock<M6Dataset> = OnceLock::new();
    DATA.get_or_init(|| {
        let cells = [
            spec(M6TaskKind::SpuriousFork, M6Regime::Clean),
            spec(M6TaskKind::TrueCausalChain, M6Regime::Clean),
        ];
        eval::run_dataset(&cells, 0, 1, 1, None).unwrap().0
    })
    .clone()
}

fn failed(cell: &CellReport, key: &str) -> bool {
    cell.verdict == Some(Verdict::Failed) && cell.failures.iter().any(|f| f.contains(key))
}

#[test]
fn every_exact_g61_bound_fails_when_planted() {
    let clean = evaluate_g61(&data());
    for cell in &clean.cells {
        assert_eq!(cell.verdict, Some(Verdict::Passed), "{cell:?}");
    }
    type Plant = fn(&mut M6Cell);
    let plants: [(&str, Plant); 14] = [
        ("sprout_blocked_max_nodes", |c| {
            c.passive[0].passive_arms[0].sprout_blocked_max_nodes = 1;
        }),
        ("consolidation_budget_exhausted", |c| {
            c.passive[0].passive_arms[0].consolidation_budget_exhausted = 1;
        }),
        ("g61_max_tick_diff", |c| {
            c.active[0].guided.substrate_ticks += 1
        }),
        ("g61_max_conservation_err", |c| {
            c.active[0].random.flux_mdl_err_bits_per_symbol = 1e-9;
        }),
        ("g61_max_conservation_err", |c| {
            c.promotion[0].runs[0].twin_flux_mdl_err_bits_per_symbol = 1e-9;
        }),
        ("g61_max_conservation_err", |c| {
            c.promotion[0].runs[1].twin_energy_flux_err_bits_per_symbol = 1e-9;
        }),
        ("g61_raw_ratio_i_max", |c| {
            c.active[0].guided.record.total_node_evals *= 3;
        }),
        ("g61_self_intervened_reward_abs_max", |c| {
            c.active[0].guided.self_intervened_reward_abs_max = 0.25;
        }),
        ("g61_action_port_scored_max", |c| {
            c.active[0].guided.action_port_scored_max = 1;
        }),
        ("g61_pre_action_digest_mismatches", |c| {
            c.active[0].guided.probe_digest_identical = Some(false);
        }),
        ("g61_observation_first_violations", |c| {
            c.active[0].guided.first_action_tick = Some(0);
        }),
        ("g61_observation_first_violations", |c| {
            let arm = &mut c.active[0].guided;
            arm.probes_without_lock.push((1, arm.record.wake_ticks - 1));
        }),
        ("g61_promotion_gate_unaccounted", |c| {
            c.promotion[0].runs[0].twin_audit.counts.gate_calls += 1;
        }),
        ("g61_unpaid_promotions_live", |c| {
            c.promotion[0].runs[0].guided_audit.unpaid_promotions_live = 1;
        }),
    ];
    for (key, plant) in plants {
        let mut planted = data();
        plant(&mut planted.cells[0]);
        let gate = evaluate_g61(&planted);
        assert!(failed(&gate.cells[0], key), "{key}: {:?}", gate.cells[0]);
        assert_eq!(gate.verdict, Verdict::Failed, "{key}");
    }
}

#[test]
fn a_non_finite_twin_conservation_error_is_a_missing_item() {
    let mut planted = data();
    let run = &mut planted.cells[0].promotion[0].runs[1];
    run.twin_energy_flux_err_bits_per_symbol = f64::NAN;
    let gate = evaluate_g61(&planted);
    assert_eq!(gate.cells[0].verdict, Some(Verdict::MissingItem));
    assert_eq!(gate.cells[0].missing_keys, ["g61_max_conservation_err"]);
    assert!(!gate.passed);
}

/// A `C1` `k1` Clean `I` episode, stopped after its first refutation that leaves no port locked,
/// with the refuted port.
fn unlocked_after_refutation() -> (EpisodeState, u16) {
    let spec = spec(M6TaskKind::SpuriousFork, M6Regime::Clean);
    let schedule = SleepSchedule::ConsistencyOnly;
    let mut episode = EpisodeState::new(spec, 0, schedule, 2_000, None).unwrap();
    episode.set_action_mode(ActionMode::EpistemicGuided);
    let mut seen = 0;
    while !episode.is_finished() {
        let tick = episode.env_steps() + 1;
        episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
        let refutations = episode.learner.refutations();
        if refutations.len() > seen && !episode.port_locks().contains(&true) {
            let port = refutations[seen].port;
            return (episode, port);
        }
        seen = refutations.len();
    }
    panic!("no refutation left every port unlocked");
}

/// `G6.1` of the `C1` cell, whose `I` arm carries the lock record of `episode`.
fn g61_of(episode: &EpisodeState) -> CellReport {
    let mut planted = data();
    let arm = &mut planted.cells[0].active[0].guided;
    arm.first_action_tick = episode.first_action_tick;
    arm.interventional_ticks = episode.interventional_ticks;
    arm.probes_lock_checked = episode.probes_lock_checked;
    arm.probes_without_lock = episode.probes_without_lock.clone();
    arm.port_locked = episode.port_locks().contains(&true);
    evaluate_g61(&planted).cells.swap_remove(0)
}

#[test]
fn lock_act_refute_without_a_new_lock_is_no_violation() {
    let (episode, _) = unlocked_after_refutation();
    assert!(episode.probes_lock_checked > 0);
    assert_eq!(episode.probes_lock_checked, episode.interventional_ticks);
    assert_eq!(episode.probes_without_lock, []);
    let cell = g61_of(&episode);
    assert_eq!(cell.verdict, Some(Verdict::Passed), "{cell:?}");
}

#[test]
fn a_later_probe_without_a_lock_is_a_violation() {
    let (mut episode, port) = unlocked_after_refutation();
    assert_eq!(episode.probes_without_lock, []);
    let planted = (port, episode.env_steps() + 1);
    let locked = episode.port_locks();
    episode.note_probe_lock(&locked, port);
    episode.interventional_ticks += 1;
    while !episode.port_locks()[usize::from(port)] {
        assert!(!episode.is_finished(), "port {port} never locks again");
        let tick = episode.env_steps() + 1;
        episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
    }
    assert_eq!(episode.probes_without_lock, [planted]);
    assert!(episode.first_action_tick.is_some_and(|t| t > 0));
    let cell = g61_of(&episode);
    assert!(
        failed(&cell, "g61_observation_first_violations"),
        "{cell:?}"
    );
}

#[test]
fn a_lock_on_another_port_does_not_count() {
    let spec = spec(M6TaskKind::SpuriousFork, M6Regime::Clean);
    let mut episode = EpisodeState::new(spec, 0, SleepSchedule::None, 2_000, None).unwrap();
    episode.note_probe_lock(&[false, true], 0);
    episode.interventional_ticks += 1;
    assert_eq!(episode.probes_without_lock, [(0, 1)]);
    let mut planted = data();
    let arm = &mut planted.cells[0].active[0].guided;
    arm.first_action_tick = Some(1);
    arm.interventional_ticks = episode.interventional_ticks;
    arm.probes_lock_checked = episode.probes_lock_checked;
    arm.probes_without_lock = episode.probes_without_lock;
    arm.port_locked = true;
    let cell = &evaluate_g61(&planted).cells[0];
    assert!(failed(cell, "g61_observation_first_violations"), "{cell:?}");
}

#[test]
fn an_unmeasured_probe_is_not_a_pass() {
    let mut planted = data();
    let arm = &mut planted.cells[0].active[0].guided;
    assert!(arm.interventional_ticks > 0);
    arm.probes_lock_checked = arm.interventional_ticks - 1;
    let gate = evaluate_g61(&planted);
    let cell = &gate.cells[0];
    assert!(
        cell.missing_keys
            .iter()
            .any(|k| k == "g61_observation_first_violations"),
        "{cell:?}"
    );
    assert_ne!(cell.verdict, Some(Verdict::Passed));
    assert!(!gate.passed);
}

/// The exact unpaid-live check, from the planted learner state to `G6.1`.
#[test]
fn a_planted_unpaid_install_fails_g61_and_a_paid_one_does_not() {
    let learner = crate::harness::action_runner::EpisodeState::new(
        spec(M6TaskKind::SpuriousFork, M6Regime::Clean),
        0,
        crate::structural::sleep::SleepSchedule::None,
        10,
        None,
    )
    .unwrap()
    .learner;
    // `(call sites, applied, committed, unpaid)` after one step.
    for (after, verdict) in [
        ((1, 1, 1, 0), Verdict::Passed),
        ((0, 1, 1, 1), Verdict::Failed),
        ((1, 1, 0, 0), Verdict::Failed),
    ] {
        let mut audit = ExclusionAudit::new(&learner);
        let state = LivePromotions::planted(after.0, after.1, after.2, after.3);
        audit.observe_state(None, state);
        let mut planted = data();
        planted.cells[0].promotion[0].runs[0]
            .guided_audit
            .unpaid_promotions_live = audit.live_promotions().1;
        assert_eq!(
            evaluate_g61(&planted).cells[0].verdict,
            Some(verdict),
            "{after:?}"
        );
    }
}

/// `DR #70.24`(2): under consolidation the counter is a binding, not a `G6.1` clause.
#[test]
fn promotion_budget_exhaustion_is_reported_and_leaves_g61_unchanged() {
    let mut planted = data();
    let counts = &mut planted.cells[0].promotion[0].runs[0].twin_audit.counts;
    counts.consolidation_budget_exhausted += 5;
    let report = build_report(planted.clone(), 0, 1, 1.0);
    assert_eq!(report.gates[0].cells[0].verdict, Some(Verdict::Passed));
    assert!(report.bindings_requiring_disposition["consolidation_budget_exhausted"] >= 5);
    assert_eq!(
        report.consolidation_exhausted_units["C1/k1/clean/S-A/P-S"],
        1
    );
    let run = &mut planted.cells[0].promotion[0].runs[0];
    run.guided.record.total_node_evals = run.twin.total_node_evals + 1;
    assert!(failed(
        &evaluate_g61(&planted).cells[0],
        "g61_raw_ratio_i_max"
    ));
    assert!(!report.passed);
    assert!(
        report.controls.iter().all(|c| c.passed),
        "{:?}",
        report.controls
    );
}

/// `data()` with no gate call in any consolidating arm.
fn unjudged() -> M6Dataset {
    let mut base = data();
    for run in &mut base.cells[0].promotion[0].runs {
        run.twin_audit = PromotionAudit::default();
        run.guided_audit = PromotionAudit::default();
    }
    base
}

/// `DR #70.24`(5).
#[test]
fn a_promotion_cell_without_a_completed_judgement_is_not_exercised() {
    let base = unjudged();
    // `(calls, with entry, unpaid, pending)`.
    for (counts, exercised) in [
        ((3, 3, 3, 0), false),
        ((3, 3, 0, 3), false),
        ((3, 0, 0, 0), false),
        ((3, 3, 1, 1), true),
    ] {
        let mut planted = base.clone();
        let c = &mut planted.cells[0].promotion[0].runs[0].twin_audit.counts;
        c.gate_calls = counts.0;
        c.gate_calls_with_entry = counts.1;
        c.gate_rejected_unpaid = counts.2;
        c.gate_rejected_pending = counts.3;
        c.gate_rejected_excluded = u64::from(exercised);
        let cell = evaluate_g62(&planted, &[]).cells.remove(0);
        let mut notes = cell.notes.iter();
        let note = notes.find(|n| n.starts_with("promotion half")).unwrap();
        assert!(note.contains("on 1 of 1 units (seeds)"), "{note}");
        let rows = report_g62b(&planted);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let expected = if exercised {
            "exercised"
        } else {
            "not exercised"
        };
        assert_eq!(rows[0].exercise, expected, "{counts:?}: {rows:?}");
        assert_eq!(rows[0].completed_judgements > 0, exercised, "{rows:?}");
        assert_eq!(rows[0].excluded_twin, u64::from(exercised), "{rows:?}");
        assert_eq!(rows[0].excluded_i, 0, "{rows:?}");
    }
}

#[test]
fn a_planted_violation_in_an_unexercised_promotion_cell_fails_g62a() {
    type Plant = fn(&mut M6Cell);
    let plants: [(&str, Plant); 2] = [
        ("g62_refuted_spurious_promotions", |c| {
            let audit = &mut c.promotion[0].runs[0].twin_audit;
            audit.violations.push("planted".to_owned());
        }),
        ("g62_refuted_spurious_resprouts", |c| {
            c.active[0].guided.violations.push("planted".to_owned());
        }),
    ];
    for (key, plant) in plants {
        let mut planted = unjudged();
        plant(&mut planted.cells[0]);
        let report = build_report(planted, 0, 1, 0.0);
        assert_eq!(report.g62b[0].exercise, "not exercised");
        let gate = &report.gates[1];
        assert!(failed(&gate.cells[0], key), "{key}: {:?}", gate.cells[0]);
        assert_eq!(gate.verdict, Verdict::Failed, "{key}");
        assert!(!gate.passed && !report.passed, "{key}");
    }
}

#[test]
fn an_unexercised_promotion_cell_alone_does_not_block_g62a() {
    let mut planted = unjudged();
    // The short run judges no removal edit, which alone is "not exercised".
    let removal = RemovalSiteCounts {
        judged: 1,
        ..RemovalSiteCounts::default()
    };
    planted.cells[0].active[0].guided.removal_gate.push(removal);
    let report = build_report(planted, 0, 1, 0.0);
    let gate = &report.gates[1];
    assert_eq!(gate.hypothesis_id, "G6.2a");
    assert_eq!(gate.verdict, Verdict::Passed, "{gate:?}");
    assert!(gate.passed);
    let row = &report.g62b[0];
    assert_eq!((row.excluded_twin, row.excluded_i), (0, 0));
    assert_eq!(row.completed_judgements, 0);
    assert_eq!(row.exercise, "not exercised");
}

#[test]
fn every_g62_bound_fails_when_planted() {
    let control = M6ControlCheck {
        id: "ADV-ACT-1".to_owned(),
        passed: false,
        detail: String::new(),
    };
    let gate = evaluate_g62(&data(), &[control]);
    assert!(failed(&gate.cells[0], "g62_adv_controls_failed"));

    let mut planted = data();
    let cell = &mut planted.cells[0];
    cell.passive[0].passive_arms[0].sprout_blocked_max_nodes = 1;
    cell.active[0].guided.violations.push("planted".to_owned());
    cell.active[0].random.counterexample_buffer_evictions = 1;
    cell.promotion[0].runs[0]
        .twin_audit
        .violations
        .push("planted".to_owned());
    let gate = evaluate_g62(&planted, &[]);
    for key in [
        "sprout_blocked_max_nodes",
        "g62_refuted_spurious_resprouts",
        "g62_refuted_spurious_promotions",
        "g62_counterexample_buffer_evictions",
    ] {
        assert!(failed(&gate.cells[0], key), "{key}: {:?}", gate.cells[0]);
    }
    // No removal edit judged anywhere: never a pass.
    let mut none = data();
    for unit in none.cells.iter_mut().flat_map(|c| &mut c.active) {
        unit.guided.removal_gate.clear();
        unit.random.removal_gate.clear();
    }
    for run in &mut none.cells[0].promotion[0].runs {
        run.guided.removal_gate.clear();
    }
    assert!(!evaluate_g62(&none, &[]).passed);
}

fn cone(passive_matches: u64, hypothesis_bits: f64) -> RefutedCone {
    RefutedCone {
        port: 2,
        tick: 100,
        test_index: 1,
        hypothesis_bits,
        cone: String::new(),
        registers: Vec::new(),
        env_tick: 100,
        env_state: String::new(),
        clean_frame: Vec::new(),
        replay: ConeReplay {
            do_ticks: 8,
            passive_matches,
            do_matches: 8,
            wrongful: Some(true),
        },
    }
}

#[test]
fn a_clean_wrongful_refutation_of_an_exact_law_fails_g64_and_triggers_the_stop_rule() {
    let mut planted = data();
    planted.cells[1].active[0]
        .guided
        .refuted_cones
        .push(cone(8, 3.0));
    let cell = &evaluate_g64(&planted).cells[0];
    for key in [
        "g64_wrongful_refutations_total",
        "g64_min_refuted_hypothesis_bits",
    ] {
        assert!(failed(cell, key), "{key}: {cell:?}");
    }
    let stop = gates::stop_rule_failures(&planted);
    assert!(stop.contains(&"C3/k1/clean seed=0".to_owned()), "{stop:?}");
    // An inexact law is reported, not counted against the Clean bound.
    let mut inexact = data();
    inexact.cells[1].active[0]
        .guided
        .refuted_cones
        .push(cone(7, 8.0));
    let cell = &evaluate_g64(&inexact).cells[0];
    assert!(!failed(cell, "g64_wrongful"), "{cell:?}");
    assert!(cell.notes.iter().any(|n| n.contains("Level 2")));
}

#[test]
fn g64_regret_tails_not_exercised_and_the_noisy_limit() {
    let mut planted = data();
    let guided = &mut planted.cells[1].active[0].guided;
    guided.record.l_eval_passive += 1.0;
    guided.record.l_eval_causal += 1.0;
    let cell = &evaluate_g64(&planted).cells[0];
    for key in ["g64_passive_regret_diff_p95", "g64_causal_regret_diff_p95"] {
        assert!(failed(cell, key), "{key}: {cell:?}");
    }

    let mut idle = data();
    idle.cells[1].active[0].guided.judgements.clear();
    let gate = evaluate_g64(&idle);
    assert!(!gate.passed);

    // The same units as a gated Noisy cell, at a seed count without a ruled limit.
    let mut noisy = data();
    noisy.cells[1].spec = spec(M6TaskKind::TrueCausalChain, M6Regime::NoisyHigh);
    let cell = &evaluate_g64(&noisy).cells[0];
    assert!(
        cell.notes.iter().any(|n| n == "no ruled limit at 1 seeds"),
        "{cell:?}"
    );
    assert_ne!(cell.verdict, Some(Verdict::Passed));
}

#[test]
fn a_gated_key_without_data_is_a_missing_item() {
    let mut planted = data();
    planted.cells[0].active[0].guided.eligible = false;
    let gate = gates::evaluate_g63a(&planted);
    let cell = &gate.cells[0];
    assert!(
        cell.missing_keys
            .iter()
            .any(|k| k == "g63a_refutation_rate_i"),
        "{cell:?}"
    );
    assert!(!gate.passed);
    // One seed cannot reach the Holm level: the gated speed-up fails.
    let ticks = gates::evaluate_g63b(&data());
    assert!(failed(&ticks.cells[0], "g63b_paired_p_value"));
}

#[test]
fn verdicts_order_from_pass_to_fail() {
    use Verdict::{Failed, MissingItem, NoRuledLimit, NotExercised, Passed, Undecided};
    let order = [
        Passed,
        NotExercised,
        NoRuledLimit,
        Undecided,
        MissingItem,
        Failed,
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn the_trace_names_the_suite_and_the_run_refuses_a_bad_shape_first() {
    let report = build_report(data(), 0, 1, 1.0);
    let path = std::env::temp_dir().join(format!("verify_m6_trace_{}.jsonl", std::process::id()));
    write_binding_trace(&report, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(!text.is_empty());
    assert!(text.lines().all(|l| l.contains("\"suite\":\"verify-m6\"")));
    assert!(run_verify_m6(0, 0, 1, false, None).is_err());
    let witness = std::env::temp_dir().join(format!("verify_m6_w_{}.json", std::process::id()));
    let exported = witness::export_causal_witness(&report.active_records, &witness).unwrap();
    std::fs::remove_file(&witness).unwrap();
    assert_eq!((exported.task.as_str(), exported.seed), ("C1", 0));
    assert!(witness::export_causal_witness(&[], &witness).is_err());
}

#[test]
fn a_planted_loss_fails_the_superiority_bounds_and_the_rate() {
    let mut planted = data();
    let unit = &mut planted.cells[0].active[0];
    unit.guided.eligible = true;
    unit.guided.record.l_eval_causal += 10.0;
    unit.guided.record.true_mechanism_recovered = false;
    (unit.guided_latency, unit.random_latency) = (None, Some(1));
    let cell = &gates::evaluate_g63a(&planted).cells[0];
    for key in [
        "g63a_causal_kt_advantage_vs_ps_hl_lcb",
        "g63a_causal_kt_advantage_vs_pw_hl_lcb",
    ] {
        assert!(failed(cell, key), "{key}: {cell:?}");
    }
    let cell = &gates::evaluate_g63b(&planted).cells[0];
    assert!(failed(cell, "g63b_speedup_refutation_hl_lcb"), "{cell:?}");

    let mut lost = data();
    lost.cells[1].active[0]
        .guided
        .record
        .true_mechanism_recovered = false;
    let cell = &evaluate_g64(&lost).cells[0];
    assert!(failed(cell, "rate audit of the stratum"), "{cell:?}");
}
