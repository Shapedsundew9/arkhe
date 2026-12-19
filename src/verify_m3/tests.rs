use super::*;

#[test]
fn holdout_guards_reject_m1_m2a_m2b_m3_and_m4a_ranges() {
    // M1 (10_000..=10_019), closed M2a (30_000..=30_019), closed M2b (40_000..=40_019),
    // closed M3 v1 (50_000..=50_019), closed M3 v2 (50_100..=50_199), and reserved M4a
    // (60_000..=60_099) are unconditionally rejected even with allow_holdout=true.
    for blocked in [
        10_000u32, 30_000, 40_000, 50_000, 50_100, 50_150, 60_000, 60_050,
    ] {
        assert!(
            check_milestone_seed_range("verify-m3", u64::from(blocked), u64::from(20u32), false)
                .is_err()
        );
        assert!(
            check_milestone_seed_range("verify-m3", u64::from(blocked), u64::from(20u32), true)
                .is_err()
        );
        assert!(
            check_milestone_seed_range("verify-m3", u64::from(blocked - 5), u64::from(10u32), true)
                .is_err()
        );
    }

    // Closed M3 v2 holdout 50_100..=50_199 is unconditionally rejected even with allow_holdout=true.
    let err =
        check_milestone_seed_range("verify-m3", u64::from(50_100u32), u64::from(20u32), false)
            .unwrap_err();
    assert!(err.contains("50100..=50199"));
    let err_flag =
        check_milestone_seed_range("verify-m3", u64::from(50_100u32), u64::from(100u32), true)
            .unwrap_err();
    assert!(err_flag.contains("50100..=50199"));
    assert!(
        check_milestone_seed_range("verify-m3", u64::from(50_090u32), u64::from(20u32), false)
            .is_err()
    );
    assert!(
        check_milestone_seed_range("verify-m3", u64::from(50_090u32), u64::from(20u32), true)
            .is_err()
    );

    for safe in [
        0u32, 9_980, 10_020, 20_080, 29_980, 30_020, 39_980, 40_020, 49_980, 50_020, 50_200,
        59_980, 60_500,
    ] {
        assert!(
            check_milestone_seed_range("verify-m3", u64::from(safe), u64::from(20u32), false)
                .is_ok(),
            "expected safe seed range at {safe}"
        );
    }
    assert!(check_milestone_seed_range("verify-m3", 60_200, 20, true).is_err());
    assert!(check_milestone_seed_range("verify-m3", 60_300, 20, false).is_err());
    assert!(check_milestone_seed_range("verify-m3", 60_300, 20, true).is_err());
}

#[test]
fn g31_conservation_and_transparency_single_seed() {
    let res = evaluate_g31_seed(0);
    let report = res.tally.into_report("G3.1", G31_TARGET_RATE, true, None);
    assert!(
        report.passed,
        "G3.1 single seed failed: {:?}",
        report.failures
    );
    assert!(res.max_mdl_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL);
}

#[test]
fn g35b_analytical_split_tax_theorem_exact_and_non_trivial() {
    let mut circ = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    build_autonomous_ring(&mut circ, 3, &[0, 1, 1], 0);
    let per_split = verify_analytical_split_pricing_theorem(&circ)
        .expect("ring with Split satisfies exact SPLIT-tax identity");
    assert!(
        per_split >= G35B_MIN_SPLIT_TAX_BITS,
        "expected >= {G35B_MIN_SPLIT_TAX_BITS} bits/Split, got {per_split}"
    );
}

#[test]
fn guardrail_binding_marks_gate_case_excluded_and_fails() {
    let mut tally = GateTally::default();
    let cliff = CliffCountersSummary {
        sprout_blocked_max_nodes: 1,
        ..CliffCountersSummary::default()
    };
    tally.record("test_excluded".to_owned(), true, &cliff, None);
    let report = tally.into_report("G3.2", G32_TARGET_RATE, true, None);
    assert_eq!(report.excluded_cases, 1);
    assert_eq!(report.passed_cases, 0);
    assert!(!report.passed);
}

#[test]
fn hoisted_baseline_set_excision_mode_matches_fresh_baseline_settle() {
    let tasks = injection_task_panel();
    let task = &tasks[0];
    let vle_snap = settle_injection_snapshot(
        task,
        WireDelayMode::Combinational,
        0.0,
        ExcisionMode::VerifiedLocalExcision,
        true,
        0,
    );
    assert!(vle_snap.settled);
    assert_eq!(vle_snap.learner.starvation_prune_events(), 0);
    assert_eq!(vle_snap.learner.idle_prune_events(), 0);
    assert_eq!(vle_snap.learner.local_excision_events(), 0);

    let mut hoisted_snap = vle_snap.clone();
    hoisted_snap
        .learner
        .set_excision_mode(ExcisionMode::BaselineD1b1);
    let fresh_snap = settle_injection_snapshot(
        task,
        WireDelayMode::Combinational,
        0.0,
        ExcisionMode::BaselineD1b1,
        true,
        0,
    );

    for class in [DetourClass::D0Dead, DetourClass::D5CancelSub] {
        let hoisted_res = run_detour_from_settled(
            hoisted_snap.clone(),
            task,
            WireDelayMode::Combinational,
            InjectionMode::Established,
            class,
        );
        let fresh_res = run_detour_from_settled(
            fresh_snap.clone(),
            task,
            WireDelayMode::Combinational,
            InjectionMode::Established,
            class,
        );
        assert_eq!(hoisted_res.settled, fresh_res.settled);
        assert_eq!(
            hoisted_res.excised_within_w_obs,
            fresh_res.excised_within_w_obs
        );
        assert_eq!(hoisted_res.collapsed, fresh_res.collapsed);
        assert_eq!(hoisted_res.excise_dt, fresh_res.excise_dt);
        assert_eq!(
            hoisted_res.final_total_code_bits.to_bits(),
            fresh_res.final_total_code_bits.to_bits()
        );
        assert_eq!(hoisted_res.primary_restored, fresh_res.primary_restored);
        assert_eq!(
            hoisted_res.comparator_preserved,
            fresh_res.comparator_preserved
        );
        assert_eq!(
            hoisted_res.post_excision_clean_mismatches,
            fresh_res.post_excision_clean_mismatches
        );
        assert_eq!(
            hoisted_res.post_excision_kt_excess.to_bits(),
            fresh_res.post_excision_kt_excess.to_bits()
        );
        assert_eq!(
            hoisted_res.post_inj_clean_mismatches,
            fresh_res.post_inj_clean_mismatches
        );
        assert_eq!(hoisted_res.cliff, fresh_res.cliff);
    }
}

#[test]
fn prefix_shared_noisy_settle_matches_fresh_noisy_settle() {
    let tasks = injection_task_panel();
    for label in ["T2_CrossSum(k=1)", "T2_MultiViewCoupled(k=1)"] {
        let task = tasks
            .iter()
            .find(|t| t.label == label)
            .expect("task present");
        let clean_snap = settle_injection_snapshot(
            task,
            WireDelayMode::Combinational,
            0.0,
            ExcisionMode::VerifiedLocalExcision,
            true,
            0,
        );
        let shared_snap = settle_noisy_from_clean_prefix(&clean_snap, task, 0.05, 0);
        let fresh_snap = settle_injection_snapshot(
            task,
            WireDelayMode::Combinational,
            0.05,
            ExcisionMode::VerifiedLocalExcision,
            true,
            0,
        );
        assert_eq!(shared_snap.settled, fresh_snap.settled);
        assert_eq!(shared_snap.env.tick(), fresh_snap.env.tick());
        assert_eq!(shared_snap.budget.consumed(), fresh_snap.budget.consumed());
        assert_eq!(
            shared_snap.learner.editable().circuit().nodes(),
            fresh_snap.learner.editable().circuit().nodes()
        );
        assert_eq!(
            shared_snap.learner.editable().circuit().edges(),
            fresh_snap.learner.editable().circuit().edges()
        );
        assert_eq!(
            shared_snap.learner.editable().state().registers(),
            fresh_snap.learner.editable().state().registers()
        );
        assert_eq!(
            shared_snap.learner.telemetry(),
            fresh_snap.learner.telemetry()
        );
        assert_eq!(
            shared_snap.pre_inj_total_code_bits.to_bits(),
            fresh_snap.pre_inj_total_code_bits.to_bits()
        );
    }
}

#[test]
fn g31_conservation_handles_seed23_starved_unconnected_probe() {
    let res = evaluate_g31_seed(23);
    let report = res.tally.into_report("G3.1", G31_TARGET_RATE, true, None);
    assert!(report.passed, "G3.1 seed=23 failed: {:?}", report.failures);
    assert!(res.max_mdl_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL);
}

#[test]
fn g32_trajectory_unit_aggregation_reduces_detours_and_preserves_raw_counts() {
    let zero_cliff = CliffCountersSummary::default();
    let blocked_cliff = CliffCountersSummary {
        sprout_blocked_max_nodes: 1,
        ..CliffCountersSummary::default()
    };
    let obs = vec![
        TrajectoryDetourObservation {
            settle_group_idx: 0,
            detour_class: DetourClass::D0Dead,
            functional_ok: true,
            excise_dt: Some(12),
            post_excision_kt_excess: 0.001,
            post_excision_paired_kt_diff: 0.001,
            cliff: &zero_cliff,
            detail: None,
        },
        TrajectoryDetourObservation {
            settle_group_idx: 0,
            detour_class: DetourClass::D1AddZero,
            functional_ok: true,
            excise_dt: Some(18),
            post_excision_kt_excess: 0.002,
            post_excision_paired_kt_diff: 0.002,
            cliff: &zero_cliff,
            detail: None,
        },
        TrajectoryDetourObservation {
            settle_group_idx: 1,
            detour_class: DetourClass::D0Dead,
            functional_ok: true,
            excise_dt: Some(5),
            post_excision_kt_excess: 0.001,
            post_excision_paired_kt_diff: 0.001,
            cliff: &zero_cliff,
            detail: None,
        },
        TrajectoryDetourObservation {
            settle_group_idx: 1,
            detour_class: DetourClass::D7bAgreementGate,
            functional_ok: false,
            excise_dt: None,
            post_excision_kt_excess: f64::INFINITY,
            post_excision_paired_kt_diff: f64::INFINITY,
            cliff: &zero_cliff,
            detail: Some("paired_diff=inf".to_owned()),
        },
        TrajectoryDetourObservation {
            settle_group_idx: 2,
            detour_class: DetourClass::D0Dead,
            functional_ok: false,
            excise_dt: None,
            post_excision_kt_excess: f64::INFINITY,
            post_excision_paired_kt_diff: f64::INFINITY,
            cliff: &zero_cliff,
            detail: Some("miss".to_owned()),
        },
        TrajectoryDetourObservation {
            settle_group_idx: 2,
            detour_class: DetourClass::D2OneFire,
            functional_ok: true,
            excise_dt: Some(40),
            post_excision_kt_excess: 0.003,
            post_excision_paired_kt_diff: 0.003,
            cliff: &blocked_cliff,
            detail: None,
        },
    ];

    let mut tally = GateTally::default();
    let (max_dt, raw_passed, raw_total) = record_injection_trajectory_units(
        "G3.2",
        7,
        3,
        obs,
        |g| format!("Task{g}(Combinational,eps=0.05)"),
        |_| GateRegime::Noisy,
        &mut tally,
    );
    assert_eq!(max_dt, Some(40));
    assert_eq!(raw_passed, 3);
    assert_eq!(raw_total, 6);
    assert_eq!(tally.passed_cases, 1);
    assert_eq!(tally.failed_cases, 1);
    assert_eq!(tally.excluded_cases, 1);
    assert_eq!(tally.total_cases(), 3);
    assert_eq!(tally.bank_sample(), BankSample::new(1, 3));
    assert_eq!(
        format_excise_raw_summary(max_dt, raw_passed, raw_total),
        "max_excise_dt=40 ticks; raw_detours=3/6"
    );
}

#[test]
fn g34_stratified_audit_rejects_concentrated_single_task_failure() {
    let mut agg = GateTally::default();
    let cliff = CliffCountersSummary::default();
    for seed in 0..20 {
        let mut per_seed = GateTally::default();
        for ti in 0..9 {
            per_seed.record_with_regime(
                format!("G3.4:NoisyTask{ti}:seed={seed}"),
                GateRegime::Noisy,
                true,
                &cliff,
                None,
            );
        }
        per_seed.record_with_regime(
            format!("G3.4:BrokenNoisyTask:seed={seed}"),
            GateRegime::Noisy,
            false,
            &cliff,
            Some("comp_per_port=2".to_owned()),
        );
        per_seed.record_tail_max("G3.4:BrokenNoisyTask", "max_comp_per_port_8000", 2.0);
        agg.merge_seed(per_seed);
    }
    let report = agg.into_report("G3.4", G34_TARGET_RATE, true, None);
    assert!(
        !report.passed,
        "G3.4 must fail when one noisy task fails 0/20 despite 90% pooled"
    );
    assert!(!report.stratified.passed);
}

#[test]
fn g35b_exempts_noisy_solvability_for_seed156_t2_cross_sum() {
    let spec = spontaneous_panel()
        .into_iter()
        .find(|s| {
            s.label == "T2_CrossSum(k=1)"
                && s.wire_delay == WireDelayMode::Combinational
                && s.epsilon > 0.0
        })
        .expect("noisy T2_CrossSum(k=1) spec present");
    let res = run_spontaneous_case(&spec, true, 156);
    assert_eq!(res.cliff.sprout_blocked_max_nodes, 0);
    assert!(g35b_solvability_ok(spec.epsilon, &res));
    assert!(g35b_analytical_tax_ok(&res));
}

#[test]
fn multiview_k2_noisy_seeds_535_812_833_clear_stage3_without_max_nodes_block() {
    let spec = spontaneous_panel()
        .into_iter()
        .find(|s| {
            s.label == "T2_MultiViewCoupled(k=2)"
                && s.wire_delay == WireDelayMode::Combinational
                && s.epsilon > 0.0
        })
        .expect("noisy T2_MultiViewCoupled(k=2) spec present");
    for seed in [535u64, 812, 833] {
        for split_tax in [true, false] {
            let res = run_spontaneous_case(&spec, split_tax, seed);
            assert_eq!(
                res.cliff.sprout_blocked_max_nodes, 0,
                "seed={seed}, split_tax={split_tax} hit sprout_blocked_max_nodes"
            );
        }
    }
}

#[test]
fn g32_multiview_oracle_uses_valid_view_equivalence_class_regret() {
    use crate::env::tiers::{MultiViewDriver, MultiViewTarget, MultiViewTransform};

    let width = Width::BITS_2;
    let driver = MultiViewDriver::PeriodicMotif {
        motif: vec![0, 1, 2, 3],
    };
    let view_0 = MultiViewTransform {
        delay: 0,
        mul_a: 1,
        add_b: 0,
    };
    let view_1 = MultiViewTransform {
        delay: 1,
        mul_a: 3,
        add_b: 1,
    };
    let target = MultiViewTarget::Affine {
        lag: 2,
        mul_a: 3,
        add_b: 1,
    };
    let gen_cfg = GeneratorConfig::T2_MultiViewCoupled {
        driver,
        view_0,
        view_1,
        target,
    };
    let task = TaskSpec {
        label: "T2_MV_Unit",
        tier: "T2_MultiViewCoupled",
        width,
        target_port: 2,
        is_multiview: true,
        is_autonomous_t1: false,
        tph_ring_motif: None,
        comb_cfg: gen_cfg.clone(),
        tph_cfg: None,
        noise_channels: vec![0, 1],
        split_tax_ablate_inj: false,
    };
    let mut env = NoisyEnvironment::new(
        gen_cfg.build(width).unwrap(),
        NoiseModel::None,
        SeedBank::new(7),
    )
    .unwrap();
    let mut oracle = M3BayesOracle::from_task(&task, &gen_cfg, 3);
    let mut clean = [0u64; 3];
    let mut obs = [0u64; 3];
    for t in 0..20 {
        env.step_frame(&mut clean, &mut obs);
        let (p0, p1_opt) = oracle.predict_target_views(&clean);
        let p1 = p1_opt.expect("MultiView oracle tracks view_1");
        if t >= 3 {
            assert_eq!(p0, clean[2]);
            assert_eq!(p1, clean[2]);
        }
        oracle.observe(&obs);
    }

    // Valid-view equivalence-class regret: kt_learner - max(kt_v0, kt_v1) <= 0.040.
    // Even if ch1 experiences higher finite-sample noise than ch0 (e.g. 68 vs 40 over 960),
    // a learner tracking ch1 gets paired_diff == 0.0, and a learner tracking ch0 gets <= 0.0.
    let (kt_ch1, diff_ch1) = paired_oracle_kt_diff(width, 960, 68, 40, Some(68));
    assert!(diff_ch1.abs() <= 1e-12);
    assert!(diff_ch1 <= G32_NOISY_KT_DIFF_MAX);
    assert!(kt_ch1 > 0.0);

    let (_, diff_ch0) = paired_oracle_kt_diff(width, 960, 40, 40, Some(68));
    assert!(diff_ch0 < 0.0);
    assert!(diff_ch0 <= G32_NOISY_KT_DIFF_MAX);

    // A corrupted/broken predictor exceeds both views and fails tolerance.
    let (_, diff_broken) = paired_oracle_kt_diff(width, 960, 140, 40, Some(68));
    assert!(diff_broken > G32_NOISY_KT_DIFF_MAX);
}

#[test]
fn g34_shared_split_exclusion_distinguishes_multi_port_routing_from_single_port_detours() {
    use crate::structural::economy::{EconomyConfig, EconomyState};

    let width = Width::BITS_1;
    let econ_cfg = EconomyConfig::default();

    // 1. Multi-port shared Split on BoundaryIn(1): branch 0 feeds port 2 (Add), branch 1 feeds port 1.
    let mut shared_c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    let s_shared = shared_c.add_node(Primitive::Split);
    let add_p2 = shared_c.add_node(Primitive::Add);
    let delay_p1 = shared_c.add_node(Primitive::Delay { init: 0 });
    shared_c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: s_shared,
            port: 0,
        },
    );
    shared_c.connect(
        SignalSource::NodeOut {
            node: s_shared,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add_p2,
            port: 1,
        },
    );
    shared_c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: add_p2,
            port: 0,
        },
    );
    shared_c.connect(
        SignalSource::NodeOut {
            node: add_p2,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    shared_c.connect(
        SignalSource::NodeOut {
            node: s_shared,
            port: 1,
        },
        SignalSink::NodeIn {
            node: delay_p1,
            port: 0,
        },
    );
    shared_c.connect(
        SignalSource::NodeOut {
            node: delay_p1,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    let econ_shared = EconomyState::new(econ_cfg, width, shared_c.node_count(), 3, 1, 256).unwrap();
    let cone_shared = g34_primary_cone_nodes(&shared_c, &econ_shared, 2);
    assert!(!cone_shared.contains(&s_shared));
    assert!(cone_shared.contains(&add_p2));
    assert_eq!(cone_shared.len(), 1);

    // 2. Single-port Split detour reconverging inside port 2: MUST remain counted!
    let mut detour_c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    let s_detour = detour_c.add_node(Primitive::Split);
    let d_detour = detour_c.add_node(Primitive::Delay { init: 0 });
    let add_detour = detour_c.add_node(Primitive::Add);
    detour_c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: s_detour,
            port: 0,
        },
    );
    detour_c.connect(
        SignalSource::NodeOut {
            node: s_detour,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add_detour,
            port: 0,
        },
    );
    detour_c.connect(
        SignalSource::NodeOut {
            node: s_detour,
            port: 1,
        },
        SignalSink::NodeIn {
            node: d_detour,
            port: 0,
        },
    );
    detour_c.connect(
        SignalSource::NodeOut {
            node: d_detour,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add_detour,
            port: 1,
        },
    );
    detour_c.connect(
        SignalSource::NodeOut {
            node: add_detour,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    let econ_detour = EconomyState::new(econ_cfg, width, detour_c.node_count(), 3, 1, 256).unwrap();
    let cone_detour = g34_primary_cone_nodes(&detour_c, &econ_detour, 2);
    assert!(cone_detour.contains(&s_detour));
    assert!(cone_detour.contains(&d_detour));
    assert!(cone_detour.contains(&add_detour));
    assert_eq!(cone_detour.len(), 3);

    // 3. Multi-port Split feeding port 2 primary and another port's registered comparator (q = 1 != 2).
    let mut comp_c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    let s_comp_share = comp_c.add_node(Primitive::Split);
    let sub_p1 = comp_c.add_node(Primitive::Sub);
    let eqz_p1 = comp_c.add_node(Primitive::Eqz);
    comp_c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: s_comp_share,
            port: 0,
        },
    );
    comp_c.connect(
        SignalSource::NodeOut {
            node: s_comp_share,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    comp_c.connect(
        SignalSource::NodeOut {
            node: s_comp_share,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sub_p1,
            port: 1,
        },
    );
    comp_c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sub_p1,
            port: 0,
        },
    );
    comp_c.connect(
        SignalSource::NodeOut {
            node: sub_p1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_p1,
            port: 0,
        },
    );
    let mut econ_comp = EconomyState::new(econ_cfg, width, comp_c.node_count(), 3, 0, 256).unwrap();
    let _ = econ_comp.register_comparator(sub_p1, eqz_p1, 1, 0b01, 0b10);
    let cone_comp_share = g34_primary_cone_nodes(&comp_c, &econ_comp, 2);
    assert!(!cone_comp_share.contains(&s_comp_share));
    assert_eq!(cone_comp_share.len(), 0);
}
