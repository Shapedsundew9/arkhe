use super::*;
use crate::harness::tasks::m4a0_task_registry;
use crate::stats::check_milestone_seed_range;
use crate::structural::{
    build_autonomous_ring_source, run_wake_sleep_episode_audited, splice_comparator_onto_port,
};
use crate::substrate::{Primitive, SignalSink, Width, WireDelayMode};

#[test]
fn holdout_and_confirmation_guards_reject_blocked_ranges() {
    let check = |offset, seeds| check_milestone_seed_range("explore-m4a", offset, seeds, false);
    for blocked in [
        10_000u64, 20_200, 20_300, 20_400, 20_500, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
    ] {
        assert!(check(blocked, 20).is_err());
        assert!(check(blocked + 19, 1).is_err());
        assert!(check(blocked - 5, 10).is_err());
        assert!(check(blocked, 0).is_err());
    }
    for interior in [
        20_250u64, 20_299, 20_350, 20_399, 20_450, 20_499, 20_550, 20_599, 50_150, 50_199, 60_020,
        60_099, 60_120, 60_199,
    ] {
        assert!(check(interior, 1).is_err());
    }
    for safe in [
        0u64, 20, 520, 9_980, 10_020, 20_080, 20_900, 29_980, 30_020, 59_980, 60_500,
    ] {
        assert!(
            check(safe, 20).is_ok(),
            "expected safe seed range at {safe}..+20"
        );
    }
    assert!(check(20_700, 20).is_err());
    assert!(check(60_200, 20).is_err());
    assert!(check(60_300, 20).is_err());
}

#[test]
fn recoverable_bits_helper_isolates_oracle_incorrect_comparator_structure() {
    let motif = [0u64, 1, 0, 1, 0, 0];
    let spec = crate::env::GeneratorConfig::T1_PeriodicMotif {
        motif: motif.to_vec(),
    }
    .build(Width::BITS_1)
    .unwrap()
    .to_finite_state_spec()
    .unwrap();
    let oracle = PortLanguageOracle::from_clean_spec(&spec);

    let mut c_spurious = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let (_, _, pri_src) = build_autonomous_ring_source(&mut c_spurious, 6, &motif);
    c_spurious.connect(pri_src, SignalSink::BoundaryOut(0));
    let (_, _, alt_src) = build_autonomous_ring_source(&mut c_spurious, 2, &[0, 1]);
    let sp = splice_comparator_onto_port(&mut c_spurious, 0, alt_src).unwrap();
    let mut ed_s =
        crate::structural::EditableCircuit::new(c_spurious, EconomyConfig::default()).unwrap();
    ed_s.register_comparator(sp.sub_node, sp.eqz_node, 0, 0, 0)
        .unwrap();
    let l_spurious =
        ArkheLearner::from_editable(ed_s, GrowthConfig::default(), SeedBank::new(1)).unwrap();
    let lbl_spurious = label_learner_oracle(&l_spurious, &spec, &oracle);
    let recov_spurious = compute_recoverable_comparator_bits(
        l_spurious.editable().circuit(),
        l_spurious.editable().economy().comparators(),
        &lbl_spurious,
        true,
    );
    assert!(
        recov_spurious > 0.0,
        "spurious comparator must yield positive recoverable bits, got {recov_spurious}"
    );

    let mut c_clean = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let (_, _, pri2) = build_autonomous_ring_source(&mut c_clean, 6, &motif);
    c_clean.connect(pri2, SignalSink::BoundaryOut(0));
    let (_, _, alt2) = build_autonomous_ring_source(&mut c_clean, 6, &motif);
    let sp2 = splice_comparator_onto_port(&mut c_clean, 0, alt2).unwrap();
    let mut ed_c =
        crate::structural::EditableCircuit::new(c_clean, EconomyConfig::default()).unwrap();
    ed_c.register_comparator(sp2.sub_node, sp2.eqz_node, 0, 0, 0)
        .unwrap();
    let l_clean =
        ArkheLearner::from_editable(ed_c, GrowthConfig::default(), SeedBank::new(1)).unwrap();
    let lbl_clean = label_learner_oracle(&l_clean, &spec, &oracle);
    let recov_clean = compute_recoverable_comparator_bits(
        l_clean.editable().circuit(),
        l_clean.editable().economy().comparators(),
        &lbl_clean,
        true,
    );
    assert_eq!(recov_clean, 0.0);
}

#[test]
fn episode_runner_matches_canonical_run_wake_sleep_episode_audited() {
    let tasks = m4a0_task_registry();
    let task = tasks
        .iter()
        .find(|t| {
            t.kind == M4aTaskKind::SpMultiViewPeriodic
                && t.width == Width::BITS_2
                && t.regime == M4aRegime::Clean
        })
        .unwrap();
    let mut short_task = task.clone();
    short_task.horizon = 1_024;
    let spec = short_task.to_clean_finite_state_spec().unwrap();
    let oracle = PortLanguageOracle::from_clean_spec(&spec);

    for schedule in [
        SleepSchedule::None,
        SleepSchedule::ConsistencyOnly,
        SleepSchedule::ConsistencyReplay,
    ] {
        let sb = SeedBank::new(5);
        let mut env_ref = short_task.build_environment(sb).unwrap();
        let mut learner_ref = ArkheLearner::new_with_config(
            short_task.width,
            3,
            short_task.wire_delay,
            EconomyConfig::default(),
            GrowthConfig {
                sleep_schedule: schedule,
                ..GrowthConfig::default()
            },
            sb,
        )
        .unwrap();
        let (rep_ref, cons_ref) = run_wake_sleep_episode_audited(
            &mut learner_ref,
            &mut env_ref,
            short_task.horizon,
            64,
            short_task.horizon * 100,
        );

        let out = run_arm_episode(
            &short_task,
            &spec,
            &oracle,
            5,
            schedule,
            None,
            &[],
            Some(short_task.horizon as usize),
            false,
            None,
        );

        assert_eq!(out.episode_ticks, rep_ref.total_substrate_ticks);
        assert_eq!(out.env_steps, rep_ref.env_steps);
        assert_eq!(out.wake_preds_prefix, rep_ref.wake_predictions);
        assert_eq!(out.wake_obs_prefix, rep_ref.wake_observations);
        assert_eq!(out.sleep_telemetry, rep_ref.sleep_telemetry);
        assert_eq!(
            out.episode_total_node_evals,
            rep_ref.compute_ledger.total_node_evals()
        );
        assert_eq!(
            out.cumulative_net_flux.to_bits(),
            learner_ref.cumulative_net_flux().to_bits()
        );
        assert!(
            out.epistemic_mdl_err <= CONSERVATION_TOL
                && cons_ref.flux_mdl_err_bits_per_symbol <= CONSERVATION_TOL
        );
    }
}

#[test]
fn paired_m4a_single_seed_determinism_and_invariants() {
    let tasks = m4a0_task_registry();
    assert_eq!(tasks.len(), 36);
    for task in &tasks {
        let spec = task.to_clean_finite_state_spec().unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);
        let pair = run_paired_task_seed(task, &spec, &oracle, 0, false);
        for arm in [&pair.wake, &pair.sa, &pair.sb] {
            assert!(arm.epistemic_mdl_err <= CONSERVATION_TOL, "{}", task.id);
            let expected_ticks = if arm.pl_settled { task.horizon } else { 0 };
            assert_eq!(arm.episode_ticks, expected_ticks, "{}", task.id);
        }
        assert!(
            pair.i2_sa_pre_onset_ok && pair.i2_sb_pre_onset_ok,
            "{}",
            task.id
        );
        assert!(pair.sa.i6_ok && pair.sb.i6_ok, "{}", task.id);
        assert!(pair.sa.i7_ok && pair.sb.i7_ok, "{}", task.id);
    }

    // Verify deterministic reproducibility across repeated paired executions on SP, PL, and CT.
    for kind in [
        M4aTaskKind::SpPeriod6LagRedundancy,
        M4aTaskKind::Pl1ShortCycle,
        M4aTaskKind::Ct1ExogenousLfsr,
    ] {
        let task = tasks
            .iter()
            .find(|t| t.kind == kind && t.width == Width::BITS_1 && t.regime == M4aRegime::Clean)
            .unwrap();
        let spec = task.to_clean_finite_state_spec().unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);
        let r1 = run_paired_task_seed(task, &spec, &oracle, 3, false);
        let r2 = run_paired_task_seed(task, &spec, &oracle, 3, false);
        assert_eq!(
            r1.sa.cumulative_net_flux.to_bits(),
            r2.sa.cumulative_net_flux.to_bits()
        );
        assert_eq!(
            r1.sb.cumulative_net_flux.to_bits(),
            r2.sb.cumulative_net_flux.to_bits()
        );
        assert_eq!(r1.sa.final_node_count, r2.sa.final_node_count);
        assert_eq!(r1.sb.final_node_count, r2.sb.final_node_count);
    }
    let _ = Primitive::Eqz;
}

#[test]
fn explore_trajectory_sharing_is_bit_identical_to_cold_execution() {
    let tasks = m4a0_task_registry();
    // Cover zero-onset reuse (CT1 / MV_Lfsr noisy S-A), late-onset spontaneous (SP k=2),
    // and planted falsification (PL1).
    for &(kind, regime) in &[
        (M4aTaskKind::Ct1ExogenousLfsr, M4aRegime::Clean),
        (M4aTaskKind::SpPeriod6LagRedundancy, M4aRegime::Noisy),
        (M4aTaskKind::Pl1ShortCycle, M4aRegime::Clean),
    ] {
        let task = tasks
            .iter()
            .find(|t| t.kind == kind && t.width == Width::BITS_2 && t.regime == regime)
            .or_else(|| {
                tasks
                    .iter()
                    .find(|t| t.kind == kind && t.width == Width::BITS_1 && t.regime == regime)
            })
            .expect("representative task exists");
        let spec = task.to_clean_finite_state_spec().unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);

        let paired = run_paired_task_seed(task, &spec, &oracle, 2, false);
        let cold_wake = run_arm_episode(
            task,
            &spec,
            &oracle,
            2,
            SleepSchedule::None,
            None,
            &[paired.sa.env_steps, paired.sb.env_steps],
            None,
            false,
            None,
        );
        let cold_sa = run_arm_episode(
            task,
            &spec,
            &oracle,
            2,
            SleepSchedule::ConsistencyOnly,
            None,
            &[],
            None,
            false,
            Some(cold_wake.episode_total_node_evals),
        );
        let cold_sb = run_arm_episode(
            task,
            &spec,
            &oracle,
            2,
            SleepSchedule::ConsistencyReplay,
            None,
            &[],
            None,
            false,
            Some(cold_wake.episode_total_node_evals),
        );

        for (label, shared, cold) in [
            ("wake", &paired.wake, &cold_wake),
            ("sa", &paired.sa, &cold_sa),
            ("sb", &paired.sb, &cold_sb),
        ] {
            assert_eq!(shared.episode_ticks, cold.episode_ticks, "{kind:?} {label}");
            assert_eq!(shared.env_steps, cold.env_steps, "{kind:?} {label}");
            assert_eq!(
                shared.episode_total_node_evals, cold.episode_total_node_evals,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.episode_live_step_node_evals, cold.episode_live_step_node_evals,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.episode_candidate_replay_node_evals,
                cold.episode_candidate_replay_node_evals,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.episode_sensitivity_node_evals, cold.episode_sensitivity_node_evals,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.cumulative_net_flux.to_bits(),
                cold.cumulative_net_flux.to_bits(),
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.final_circuit_code_bits.to_bits(),
                cold.final_circuit_code_bits.to_bits(),
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.frozen.eval_l_epistemic_bits.to_bits(),
                cold.frozen.eval_l_epistemic_bits.to_bits(),
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.sleep_telemetry, cold.sleep_telemetry,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.wrongful_excisions, cold.wrongful_excisions,
                "{kind:?} {label}"
            );
            assert_eq!(shared.pl_excised, cold.pl_excised, "{kind:?} {label}");
            assert_eq!(
                shared.first_onset_wake_tick, cold.first_onset_wake_tick,
                "{kind:?} {label}"
            );
            assert_eq!(
                shared.checkpoints_by_wake_step.keys().collect::<Vec<_>>(),
                cold.checkpoints_by_wake_step.keys().collect::<Vec<_>>(),
                "{kind:?} {label}"
            );
            for (step, cp_shared) in &shared.checkpoints_by_wake_step {
                let cp_cold = &cold.checkpoints_by_wake_step[step];
                assert_eq!(
                    cp_shared.cumulative_net_flux.to_bits(),
                    cp_cold.cumulative_net_flux.to_bits(),
                    "{kind:?} {label} cp {step}"
                );
                assert_eq!(
                    cp_shared.frozen.eval_l_epistemic_bits.to_bits(),
                    cp_cold.frozen.eval_l_epistemic_bits.to_bits(),
                    "{kind:?} {label} cp {step}"
                );
            }
        }
    }
}
