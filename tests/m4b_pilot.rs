use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::FiniteStateGenerator;
use arkhe::metrics::expand_macros_to_primitives;
use arkhe::rng::SeedBank;
use arkhe::structural::egraph::ExplorerConfig;
use arkhe::structural::growth::GrowthConfig;
use arkhe::structural::proof_checker::{
    ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget, ProofOutcome,
    ProofPhase, certify_and_seal_equivalence, check_equivalence_certificate,
    extract_reset_registers, search_compatible_live_state_for_lhs,
};
use arkhe::structural::sleep::{
    SleepSchedule, derived_wake_sleep_windows, verify_epistemic_mdl_conservation,
};
use arkhe::structural::{ArkheLearner, EconomyConfig, EditableCircuit};
use arkhe::substrate::{
    Circuit, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};
use arkhe::verify_m4a::{M4aRegime, M4aTaskKind, m4a0_task_registry};
use arkhe::verify_m4b::proof::recheck_promotion_archive;
use arkhe::verify_m4b::{
    run_adversarial_rejection_checks, run_combinational_positive_control, run_pilot_m4b,
};

fn assert_learner_unmutated(before: &ArkheLearner, after: &ArkheLearner) {
    assert_eq!(before.editable().circuit(), after.editable().circuit());
    assert_eq!(
        before.editable().active_palette(),
        after.editable().active_palette()
    );
    assert_eq!(
        before.editable().state().registers(),
        after.editable().state().registers()
    );
    assert_eq!(
        before.editable().structure_epoch(),
        after.editable().structure_epoch()
    );
    assert_eq!(
        before.editable().economy().nodes(),
        after.editable().economy().nodes()
    );
    assert_eq!(
        before.editable().economy().comparators().len(),
        after.editable().economy().comparators().len()
    );
    assert_eq!(before.promotion_archives(), after.promotion_archives());
    assert_eq!(
        before.consolidation_telemetry().promotions_committed,
        after.consolidation_telemetry().promotions_committed
    );
    assert!((before.cumulative_net_flux() - after.cumulative_net_flux()).abs() <= 1e-12);
    assert!(
        (before.cumulative_energy_endowed() - after.cumulative_energy_endowed()).abs() <= 1e-12
    );
    assert!((before.cumulative_energy_pruned() - after.cumulative_energy_pruned()).abs() <= 1e-12);
    assert_eq!(before.compute_ledger(), after.compute_ledger());
}

#[test]
fn adversarial_a_to_f_rejections_and_zero_learner_mutation() {
    let rows = run_adversarial_rejection_checks();
    assert_eq!(rows.len(), 6);
    for row in &rows {
        assert!(
            row.rejected && row.zero_learner_mutation,
            "adversarial check failed: {row:?}"
        );
    }

    // Extra deep check (a): x - y vs y - x explicitly gives `(1, 0) -> 1 vs 3` at k=2.
    let sub_only = |w: Width, swap: bool| {
        let mut c = Circuit::new(w, 2, 1, WireDelayMode::Combinational);
        let s = c.add_node(Primitive::Sub);
        let (p0, p1) = if swap { (1, 0) } else { (0, 1) };
        c.connect(
            SignalSource::BoundaryIn(p0),
            SignalSink::NodeIn { node: s, port: 0 },
        );
        c.connect(
            SignalSource::BoundaryIn(p1),
            SignalSink::NodeIn { node: s, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c
    };
    let cert_k2 = certify_and_seal_equivalence(
        Width::BITS_2,
        WireDelayMode::Combinational,
        sub_only(Width::BITS_2, false),
        sub_only(Width::BITS_2, true),
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    )
    .unwrap();
    match cert_k2.outcome {
        ProofOutcome::Refuted {
            input_vec_rhs,
            expected_lhs_in_rhs_order,
            actual_rhs,
            ..
        } => {
            assert_eq!(input_vec_rhs, vec![1, 0]);
            assert_eq!(expected_lhs_in_rhs_order, vec![1]);
            assert_eq!(actual_rhs, vec![3]);
        }
        other => panic!("expected k=2 x-y vs y-x refutation, got {other:?}"),
    }

    // Extra check (b): 1-tick phase shift live learner holds shifted oscillators and keeps 0 mutation.
    let mut osc_host = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let c1 = osc_host.add_node(Primitive::Delay { init: 1 });
    let sp_c1 = osc_host.add_node(Primitive::Split);
    osc_host.connect(
        SignalSource::NodeOut { node: c1, port: 0 },
        SignalSink::NodeIn {
            node: sp_c1,
            port: 0,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp_c1,
            port: 0,
        },
        SignalSink::NodeIn { node: c1, port: 0 },
    );
    let sp_c1b = osc_host.add_node(Primitive::Split);
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp_c1,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_c1b,
            port: 0,
        },
    );
    // Primary toggle init=0 vs Alt toggle init=1
    let d0 = osc_host.add_node(Primitive::Delay { init: 0 });
    let add0 = osc_host.add_node(Primitive::Add);
    let sp0 = osc_host.add_node(Primitive::Split);
    osc_host.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn {
            node: add0,
            port: 0,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp_c1b,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add0,
            port: 1,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: add0,
            port: 0,
        },
        SignalSink::NodeIn { node: sp0, port: 0 },
    );
    osc_host.connect(
        SignalSource::NodeOut { node: sp0, port: 0 },
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    let sp0_b = osc_host.add_node(Primitive::Split);
    osc_host.connect(
        SignalSource::NodeOut { node: sp0, port: 1 },
        SignalSink::NodeIn {
            node: sp0_b,
            port: 0,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp0_b,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let d1 = osc_host.add_node(Primitive::Delay { init: 1 });
    let add1 = osc_host.add_node(Primitive::Add);
    let sp1 = osc_host.add_node(Primitive::Split);
    osc_host.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn {
            node: add1,
            port: 0,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp_c1b,
            port: 1,
        },
        SignalSink::NodeIn {
            node: add1,
            port: 1,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: add1,
            port: 0,
        },
        SignalSink::NodeIn { node: sp1, port: 0 },
    );
    osc_host.connect(
        SignalSource::NodeOut { node: sp1, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );

    let c_sub = osc_host.add_node(Primitive::Sub);
    let c_eqz = osc_host.add_node(Primitive::Eqz);
    osc_host.connect(
        SignalSource::NodeOut {
            node: sp0_b,
            port: 1,
        },
        SignalSink::NodeIn {
            node: c_sub,
            port: 0,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut { node: sp1, port: 1 },
        SignalSink::NodeIn {
            node: c_sub,
            port: 1,
        },
    );
    osc_host.connect(
        SignalSource::NodeOut {
            node: c_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: c_eqz,
            port: 0,
        },
    );

    let growth_no_consol = GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        ..GrowthConfig::default()
    };
    let growth = GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        consolidation_enabled: true,
        ..GrowthConfig::default()
    };
    let mut ed_nc = EditableCircuit::new_with_growth(
        osc_host.clone(),
        EconomyConfig::default(),
        &growth_no_consol,
    )
    .unwrap();
    ed_nc.register_comparator(c_sub, c_eqz, 0, 1, 1).unwrap();
    let mut learner_nc =
        ArkheLearner::from_editable(ed_nc, growth_no_consol, SeedBank::new(5)).unwrap();
    let _ = learner_nc.run_sleep_segment(8);

    let mut ed =
        EditableCircuit::new_with_growth(osc_host, EconomyConfig::default(), &growth).unwrap();
    ed.register_comparator(c_sub, c_eqz, 0, 1, 1).unwrap();
    let mut learner = ArkheLearner::from_editable(ed, growth, SeedBank::new(5)).unwrap();
    let before = learner.clone();
    let _ = learner.run_sleep_segment(8);
    assert_eq!(before.editable().circuit(), learner.editable().circuit());
    assert_eq!(
        before.editable().active_palette(),
        learner.editable().active_palette()
    );
    assert_eq!(
        before.editable().state().registers(),
        learner.editable().state().registers()
    );
    assert_eq!(
        before.editable().structure_epoch(),
        learner.editable().structure_epoch()
    );
    assert_learner_unmutated(&learner_nc, &learner);
    assert_eq!(learner.consolidation_telemetry().promotions_committed, 0);

    // Extra check (e): Single-call negative saving (`B < 0`) rejected cleanly in learner with 0 mutation.
    let mut small = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let sd0 = small.add_node(Primitive::delay_zero());
    let sd1 = small.add_node(Primitive::delay_zero());
    small.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sd0, port: 0 },
    );
    small.connect(
        SignalSource::NodeOut { node: sd0, port: 0 },
        SignalSink::NodeIn { node: sd1, port: 0 },
    );
    small.connect(
        SignalSource::NodeOut { node: sd1, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let ed_small_nc = EditableCircuit::new_with_growth(
        small.clone(),
        EconomyConfig::default(),
        &growth_no_consol,
    )
    .unwrap();
    let mut l_small_nc =
        ArkheLearner::from_editable(ed_small_nc, growth_no_consol, SeedBank::new(9)).unwrap();
    let _ = l_small_nc.run_sleep_segment(8);

    let ed_small =
        EditableCircuit::new_with_growth(small, EconomyConfig::default(), &growth).unwrap();
    let mut l_small = ArkheLearner::from_editable(ed_small, growth, SeedBank::new(9)).unwrap();
    let b_small = l_small.clone();
    let _ = l_small.run_sleep_segment(8);
    assert_eq!(b_small.editable().circuit(), l_small.editable().circuit());
    assert_eq!(
        b_small.editable().active_palette(),
        l_small.editable().active_palette()
    );
    assert_eq!(
        b_small.editable().state().registers(),
        l_small.editable().state().registers()
    );
    assert_eq!(
        b_small.editable().structure_epoch(),
        l_small.editable().structure_epoch()
    );
    assert_learner_unmutated(&l_small_nc, &l_small);
}

#[test]
fn adversarial_c_unmappable_live_state_and_d_per_call_register_isolation() {
    // 1. Verify Period6 canonical vs alt with inconsistent live state (d0 != d1) is unmappable.
    let mut canon = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let c_d0 = canon.add_node(Primitive::delay_zero());
    let c_sp = canon.add_node(Primitive::Split);
    let c_d1 = canon.add_node(Primitive::delay_zero());
    let c_d2 = canon.add_node(Primitive::delay_zero());
    canon.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: c_d0,
            port: 0,
        },
    );
    canon.connect(
        SignalSource::NodeOut {
            node: c_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: c_sp,
            port: 0,
        },
    );
    canon.connect(
        SignalSource::NodeOut {
            node: c_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    canon.connect(
        SignalSource::NodeOut {
            node: c_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: c_d1,
            port: 0,
        },
    );
    canon.connect(
        SignalSource::NodeOut {
            node: c_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: c_d2,
            port: 0,
        },
    );
    canon.connect(
        SignalSource::NodeOut {
            node: c_d2,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    let mut alt = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let a_sp = alt.add_node(Primitive::Split);
    let a_d0 = alt.add_node(Primitive::delay_zero());
    let a_d1 = alt.add_node(Primitive::delay_zero());
    let a_d2 = alt.add_node(Primitive::delay_zero());
    let a_d3 = alt.add_node(Primitive::delay_zero());
    alt.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: a_sp,
            port: 0,
        },
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d0,
            port: 0,
        },
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_d1,
            port: 0,
        },
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d2,
            port: 0,
        },
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d3,
            port: 0,
        },
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    alt.connect(
        SignalSource::NodeOut {
            node: a_d3,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![0],
        out_perm_rhs_to_lhs: vec![0, 1],
    };
    assert!(
        search_compatible_live_state_for_lhs(
            &canon,
            &alt,
            &iface,
            &[1, 0, 0, 0],
            ProofBudget::default(),
        )
        .is_none()
    );
    let bad_cert = certify_and_seal_equivalence(
        Width::BITS_1,
        WireDelayMode::Combinational,
        canon.clone(),
        alt.clone(),
        iface,
        ExplicitStateRelation {
            lhs_reset_regs: extract_reset_registers(&canon).unwrap(),
            rhs_reset_regs: extract_reset_registers(&alt).unwrap(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![1, 0, 0],
                rhs_live_regs: vec![1, 0, 0, 0],
            }],
        },
        true,
        ProofBudget::default(),
    )
    .unwrap();
    let (out, _, _, _) = check_equivalence_certificate(&bad_cert, ProofBudget::default());
    assert!(matches!(
        out,
        ProofOutcome::Refuted {
            phase: ProofPhase::LiveStateBisimulation,
            ..
        }
    ));

    // 2. Construct TWO sequential macro call instances sharing ONE MacroDef and prove
    //    their private registers evolve independently and NEVER cross-contaminate!
    let mut two_call_host = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    let macro_def = arkhe::metrics::MacroDef {
        name: "dly_pair".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: {
            let mut b = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
            let d0 = b.add_node(Primitive::delay_zero());
            b.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: d0, port: 0 },
            );
            b.connect(
                SignalSource::NodeOut { node: d0, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            b
        },
    };
    let pc = arkhe::metrics::PaletteCircuit {
        width: Width::BITS_1,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![macro_def],
        nodes: vec![
            arkhe::metrics::MacroNode::Call { macro_id: 0 },
            arkhe::metrics::MacroNode::Call { macro_id: 0 },
        ],
        edges: vec![
            arkhe::substrate::Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            arkhe::substrate::Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
            arkhe::substrate::Edge {
                src: SignalSource::BoundaryIn(1),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            arkhe::substrate::Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(1),
                hops: 0,
            },
        ],
    };
    let _ = &mut two_call_host;
    let init_circ = expand_macros_to_primitives(&pc).unwrap();
    let mut editable = EditableCircuit::new(init_circ, EconomyConfig::default()).unwrap();
    editable
        .apply_macro_promotion(pc, &[None, None], &[0, 0])
        .unwrap();
    let mut out_tick = [0u64; 2];
    editable.step(&[1, 0], &mut out_tick).unwrap();
    let priv_regs = editable.per_call_private_registers();
    assert_eq!(priv_regs.len(), 2);
    assert_eq!(priv_regs[0].1, vec![1]);
    assert_eq!(priv_regs[1].1, vec![0]);
    editable.step(&[0, 1], &mut out_tick).unwrap();
    assert_eq!(out_tick, [1, 0]);
    let priv_regs2 = editable.per_call_private_registers();
    assert_eq!(priv_regs2[0].1, vec![0]);
    assert_eq!(priv_regs2[1].1, vec![1]);
}

#[test]
fn combinational_positive_control_promotes_executes_atomically_and_rechecks() {
    let ctrl = run_combinational_positive_control();
    assert!(ctrl.promoted, "control failed to promote: {ctrl:?}");
    assert!(ctrl.b_savings_bits > 0.0);
    assert!(ctrl.data_terms_invariant);
    assert!(ctrl.atomic_wake_ticks_checked >= 16);
    assert_eq!(ctrl.atomic_vs_expanded_mismatches, 0);
    assert!(ctrl.expanded_eval_per_wake_step > 1);
    assert!(ctrl.archive_recheck_passed);
    assert!(ctrl.i4_energy_flux_err <= 1e-10);
}

#[test]
fn spontaneous_period6_sa_end_to_end_discovery_promotion_atomic_wake_and_replay() {
    let task = m4a0_task_registry()
        .into_iter()
        .find(|t| {
            t.kind == M4aTaskKind::SpPeriod6LagRedundancy
                && t.width == Width::BITS_1
                && t.regime == M4aRegime::Clean
        })
        .expect("SpPeriod6LagRedundancy:k1:Clean in registry");

    let econ_cfg = EconomyConfig::default();
    let growth_wake = GrowthConfig::default();
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_wake);
    let sb = SeedBank::new(0);
    let mut env = task.build_environment(sb).unwrap();
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        task.width,
        channels,
        task.wire_delay,
        econ_cfg,
        growth_wake,
        sb,
    )
    .unwrap();
    let mut budget = TickBudget::new(task.horizon * 200);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];

    let mut wake_in_seg = 0u64;
    let mut onset_reached = false;
    while learner.tick() < task.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        wake_in_seg += 1;
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            let comps = learner.editable().economy().comparators();
            if !onset_reached
                && comps.iter().any(|c| {
                    learner.comparator_is_scoreable_for_sleep(c, SleepSchedule::ConsistencyOnly)
                })
            {
                onset_reached = true;
                learner.enable_epistemic_audit();
                learner.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
                learner.enable_consolidation_for_fork(ExplorerConfig::default());
                let _ = learner.run_sleep_segment(w_sleep);
                break;
            }
        }
    }
    assert!(onset_reached, "seed 0 should reach S-A onset on Period6");
    assert!(
        learner.consolidation_telemetry().promotions_committed >= 1,
        "expected spontaneous H7 promotion on Period6_LagRedundancy:k1:clean seed 0, tel={:?}",
        learner.consolidation_telemetry()
    );
    let archive = &learner.promotion_archives()[0];
    assert!(archive.gate3_mdl_ledger.savings_b_bits > 0.0);
    assert!(archive.gate3_mdl_ledger.data_terms_invariant);
    assert!(archive.per_call_private_regs.len() >= 2);
    assert!(recheck_promotion_archive(archive, ProofBudget::default()).passed);

    // Step remaining wake ticks atomically and prove bit-exact output & register parity with expanded.
    let exp = expand_macros_to_primitives(learner.editable().active_palette().unwrap()).unwrap();
    let comp = exp.compile().unwrap();
    let mut shadow_state = ScalarState::new(&comp);
    shadow_state
        .set_registers(&comp, learner.editable().state().registers())
        .unwrap();

    for _ in 0..64 {
        let prev_in = learner.prev_observed_frame().to_vec();
        let eval_before = learner.compute_ledger().live_step_node_evals;
        let atomic_pred = learner.predict(&mut budget);
        let mut shadow_pred = vec![0u64; usize::from(channels)];
        shadow_state
            .step(&comp, &prev_in, &mut shadow_pred)
            .unwrap();
        assert_eq!(atomic_pred, shadow_pred);
        assert_eq!(
            learner.compute_ledger().live_step_node_evals - eval_before,
            exp.node_count() as u64,
            "promoted macro calls MUST charge expanded primitive node evaluations"
        );
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
    }

    let audit = learner.take_epistemic_audit().unwrap();
    let i4 = verify_epistemic_mdl_conservation(&audit, &learner, w_sleep + 64);
    assert!(i4.energy_flux_err_bits_per_symbol <= 1e-10);
    assert!(i4.flux_mdl_err_bits_per_symbol <= 1e-10);
}

#[test]
fn consolidation_default_off_keeps_pre_m4b_trajectories_bit_identical() {
    assert!(!GrowthConfig::default().consolidation_enabled);
    let task = m4a0_task_registry()
        .into_iter()
        .find(|t| {
            t.kind == M4aTaskKind::SpPeriod6LagRedundancy
                && t.width == Width::BITS_1
                && t.regime == M4aRegime::Clean
        })
        .unwrap();
    let sb = SeedBank::new(0);
    let mut env = task.build_environment(sb).unwrap();
    let ch = env.generator().channels();
    let mut l_default = ArkheLearner::new(
        task.width,
        ch,
        task.wire_delay,
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        },
        sb,
    )
    .unwrap();
    let mut b = TickBudget::new(100_000);
    let mut c = vec![0u64; usize::from(ch)];
    let mut o = vec![0u64; usize::from(ch)];
    for _ in 0..512 {
        let _ = l_default.predict(&mut b);
        env.step_frame(&mut c, &mut o);
        let _ = l_default.observe(&o, &mut b);
    }
    let _ = l_default.run_sleep_segment(64);
    assert!(l_default.promotion_archives().is_empty());
    assert!(l_default.editable().active_palette().is_none());
}

#[test]
fn pilot_m4b_single_seed_smoke_sanity_and_invariants() {
    let report = run_pilot_m4b(0, 1, 1, Some(1)).expect("pilot_m4b seed 0");
    assert!(
        report.all_invariants_passed,
        "pilot invariants failed: {report:?}"
    );
}

#[test]
fn archived_reusable_axiom_m4b_witness_replays_and_verifies_independently() {
    let raw = include_str!("../docs/evidence/m4b/reusable_axiom_m4b_witness.json");
    let archive: arkhe::structural::PromotionArchive =
        serde_json::from_str(raw).expect("valid archived reusable M4b PromotionArchive");
    let recheck = recheck_promotion_archive(&archive, ProofBudget::default());
    assert!(
        recheck.passed && recheck.errors.is_empty(),
        "archived reusable M4b witness failed recheck_promotion_archive: {:?}",
        recheck.errors
    );
    assert!(recheck.recomputed_circuit_b_bits > 0.0);
    assert_eq!(recheck.replay_output_mismatches, 0);
    assert!(recheck.replay_ticks_checked > 0);
    assert!(archive.gate3_mdl_ledger.savings_b_bits > 0.0);
    assert!(archive.gate3_mdl_ledger.data_terms_invariant);
    assert!(archive.per_call_private_regs.len() >= 2);
    assert_eq!(archive.derivation.axiom_set_version, "arkhe_level0_v1");
    assert_ne!(archive.derivation.kind, "OneStepRewrite");
}
