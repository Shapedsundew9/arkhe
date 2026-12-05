use arkhe::env::{GeneratorConfig, MultiChannelProductGenerator, NoiseModel, NoisyEnvironment};
use arkhe::metrics::MacroDef;
use arkhe::metrics::mdl::AxiomLibrary;
use arkhe::rng::SeedBank;
use arkhe::structural::growth::GrowthConfig;
use arkhe::structural::sleep::{
    SleepSchedule, run_wake_sleep_episode, verify_epistemic_mdl_conservation,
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

    let horizon = 1_024u64;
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
