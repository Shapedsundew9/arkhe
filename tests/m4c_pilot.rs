use arkhe::env::{GeneratorConfig, MultiChannelProductGenerator, NoiseModel, NoisyEnvironment};
use arkhe::metrics::MacroDef;
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::rng::SeedBank;
use arkhe::structural::growth::{GrowthConfig, observation_horizon_for_width};
use arkhe::structural::sleep::{
    SleepSchedule, derived_wake_sleep_windows, run_wake_sleep_episode,
    verify_epistemic_mdl_conservation,
};
use arkhe::structural::{ArkheLearner, EconomyConfig};
use arkhe::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};
use arkhe::verify_m4c::controls::{
    run_adversarial_adv1_through_adv6, run_dr61_tamper_checks, run_level2_composition_control,
    run_m4b_witness_control,
};

fn macro_triple_delayed(width: Width) -> MacroDef {
    // y(t) = 3 * x(t-2)
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::delay_zero());
    let s1 = body.add_node(Primitive::Split);
    let s2 = body.add_node(Primitive::Split);
    let a1 = body.add_node(Primitive::Add);
    let a2 = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: s2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s2, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s2, port: 1 },
        SignalSink::NodeIn { node: a1, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "m4c_triple_delayed".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

#[test]
fn m4c_pilot_m4b_witness_wake_speedup_control() {
    let check = run_m4b_witness_control();
    assert!(check.passed, "{}: {}", check.id, check.detail);
}

#[test]
fn m4c_pilot_level2_composition_and_sleep_promotion_control() {
    let check = run_level2_composition_control();
    assert!(check.passed, "{}: {}", check.id, check.detail);
}

#[test]
fn m4c_pilot_w_obs_usage_retirement_control() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let unused_macro = macro_triple_delayed(width);
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(unused_macro, Some("unrelated_src".to_owned()), 0)
        .unwrap();
    let expected_bits = lib.description_bits_with_tax(econ.split_code_tax).unwrap();
    assert!(expected_bits > 0.0);

    let g0 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![1, 4, 2, 7, 11],
    }
    .build(width)
    .unwrap();
    let g1 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![3, 5, 8, 1, 12],
    }
    .build(width)
    .unwrap();
    let mut env = NoisyEnvironment::new(
        MultiChannelProductGenerator::new(vec![g0, g1]).unwrap(),
        NoiseModel::None,
        SeedBank::new(109),
    )
    .unwrap();

    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        2,
        WireDelayMode::Combinational,
        econ,
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
        SeedBank::new(110),
        lib,
    )
    .unwrap();
    target.enable_epistemic_audit();

    let w_obs = observation_horizon_for_width(width, &econ, target.growth_config()) as u64;
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ, target.growth_config());
    let cycle = w_wake + w_sleep;
    let horizon = (2 + w_obs.div_ceil(cycle) + 1) * cycle;
    let report = run_wake_sleep_episode(&mut target, &mut env, horizon, 0, u64::MAX);
    assert!(report.sleep_telemetry.sleep_segments_executed >= 1);

    let m4c = target.m4c_telemetry();
    assert!(m4c.palette_entries_retired >= 1, "m4c={m4c:?}");
    assert!(m4c.palette_bits_reclaimed > 0.0);
    assert!((m4c.palette_bits_reclaimed - expected_bits).abs() <= 1e-11);
    assert!(target.editable().axiom_library().is_empty());
    assert!((target.editable().palette_bits() - 0.0).abs() <= 1e-12);

    let audit = target.take_epistemic_audit().unwrap();
    let i4 = verify_epistemic_mdl_conservation(
        &audit,
        &target,
        target.compute_ledger().total_substrate_ticks(),
    );
    assert!(
        i4.flux_mdl_err_bits_per_symbol <= 1e-11 && i4.energy_flux_err_bits_per_symbol <= 1e-11,
        "conservation error after W_obs retirement: {i4:?}"
    );
}

#[test]
fn m4c_pilot_adversarial_adv1_through_adv6_zero_mutation() {
    let checks = run_adversarial_adv1_through_adv6();
    assert_eq!(checks.len(), 6);
    for check in checks {
        assert!(check.passed, "{}: {}", check.id, check.detail);
    }
}

#[test]
fn m4c_pilot_dr61_proven_isomorphic_tamper_checks() {
    let checks = run_dr61_tamper_checks();
    assert_eq!(checks.len(), 5);
    for check in checks {
        assert!(check.passed, "{}: {}", check.id, check.detail);
    }
}

#[test]
fn archived_m4c_level2_witness_replays_and_verifies_independently() {
    use arkhe::structural::proof_checker::{
        ProofBudget, check_equivalence_certificate, verify_axiom_library,
        verify_palette_circuit_disjoint_call_registers,
    };
    use arkhe::verify_m4c::M4cLevel2WitnessExport;

    let raw = include_str!("../docs/evidence/m4c/reusable_axiom_m4c_level2_witness.json");
    let w: M4cLevel2WitnessExport =
        serde_json::from_str(raw).expect("valid archived M4c Level-2 witness");
    assert_eq!(w.task_id, "T4:Level2Composite:k2:clean");
    assert_eq!(w.seed, 60_200);
    assert_eq!(w.provenance.git_dirty, Some(false));

    verify_axiom_library(&w.final_library, ProofBudget::default())
        .expect("archived final_library re-verifies");
    let arch = &w.promotion_archive;
    assert!(!arch.certificates.is_empty());
    for cert in arch.certificates.iter().chain(&w.certificates) {
        let (out, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
        assert!(out.is_proven(), "witness certificate failed: {out:?}");
    }
    let expanded = arkhe::metrics::mdl::expand_macros_to_primitives(&arch.promoted_palette_circuit)
        .expect("promoted palette circuit expands");
    assert_eq!(expanded, arch.expanded_after_circuit);
    arch.expanded_after_circuit
        .compile()
        .expect("expanded_after_circuit compiles");
    verify_palette_circuit_disjoint_call_registers(&arch.promoted_palette_circuit)
        .expect("disjoint per-call registers");
    assert!(arch.gate3_mdl_ledger.savings_b_bits > 0.0);
    assert!(arch.gate3_mdl_ledger.data_terms_invariant);

    let entry = &w.final_library.entries[arch.palette_macro_id];
    assert!(entry.reuse_depth >= 2 && w.reuse_depth >= 2);
    assert!(w.final_library.active_distinct_source_families() >= 2);
    assert!(w.active_distinct_source_families >= 2);
    assert!(w.net_savings_bits > 0.0);
}
