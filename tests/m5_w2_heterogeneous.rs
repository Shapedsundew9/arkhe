//! Milestone M5 Phase 4b tests for heterogeneous W2 growth, surgery, pruning, learner locking,
//! ExternalStreamMdlScorer accounting, conservation, `run_w2_heterogeneous_case`,
//! and adversarial suites `adv_w2_1..adv_w2_4`.

use std::collections::BTreeSet;

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::W1NoiseSpec;
use arkhe::harness::transfer_runner::AuditStatus;
use arkhe::harness::width_runner::{W1_CONSERVATION_TOL, run_w2_heterogeneous_case};
use arkhe::harness::width_tasks::{
    W2TaskFamily, WidthSweepMode, build_coupled_w2_stream, w2_heterogeneous_tasks,
    width_task_registry,
};
use arkhe::metrics::mdl::{TruncLiftError, lift_ring_fragment_trunc};
use arkhe::metrics::{
    ExternalStreamMdlScorer, NullCalibratedMdlError, allocate_circuit_description_bits,
};
use arkhe::rng::SeedBank;
use arkhe::structural::EconomyConfig;
use arkhe::structural::egraph::canonicalize_body_up_to_ports;
use arkhe::structural::graph_edit::{
    prune_starved_preserving_healthy_split_branches, splice_comparator_onto_port,
};
use arkhe::structural::growth::GrowthConfig;
use arkhe::structural::learner::ArkheLearner;
use arkhe::structural::sleep::{SleepSchedule, verify_epistemic_mdl_conservation};
use arkhe::structural::surgery::EditableCircuit;
use arkhe::substrate::{
    Circuit, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

#[test]
fn w2_task_registry_and_coupled_streams_preserve_digest_and_backward_defaults() {
    assert!(!GrowthConfig::default().heterogeneous_width_enabled);
    assert_eq!(width_task_registry(WidthSweepMode::All).len(), 87);
    assert!(width_task_registry(WidthSweepMode::W2Heterogeneous).is_empty());

    let w2_tasks = w2_heterogeneous_tasks();
    assert_eq!(w2_tasks.len(), 24);
    for task in &w2_tasks {
        let stream = build_coupled_w2_stream(task, 7).expect("valid W2 stream");
        assert!(
            stream.common_stream_digest_identical,
            "digest mismatch on {}",
            task.id
        );
        assert_eq!(stream.channel_widths, task.channel_widths);
        assert_eq!(stream.clean_words.len(), task.horizon as usize);
        assert_eq!(stream.observed_words.len(), task.horizon as usize);
        for (cw, ow) in stream.clean_words.iter().zip(&stream.observed_words) {
            for ((&cv, &ov), &w) in cw.iter().zip(ow).zip(&task.channel_widths) {
                assert_eq!(cv, w.normalize(cv));
                assert_eq!(ov, w.normalize(ov));
            }
        }
    }
}

#[test]
fn w2_end_to_end_heterogeneous_learner_and_explore_sweep_clean_and_noisy() {
    let w2_tasks = w2_heterogeneous_tasks();
    let picks = [
        "W2:ext_coupling:k2_k8:clean",
        "W2:ext_coupling:k1_k4:coupled_noisy",
        "W2:trunc_coupling:k2_k8:clean",
        "W2:trunc_coupling:k1_k4:coupled_noisy",
        "W2:mixed_bank:k2_k8:clean",
        "W2:mixed_bank:k2_k4:coupled_noisy",
    ];
    for id in picks {
        let task = w2_tasks
            .iter()
            .find(|t| t.id == id)
            .unwrap_or_else(|| panic!("missing task {id}"));
        let res = run_w2_heterogeneous_case(task, 0).expect("W2 paired run");
        assert!(res.common_stream_digest_identical, "{id} digest");
        assert_eq!(res.het.typing_errors, 0, "{id} het typing errors");
        assert_eq!(res.hom.typing_errors, 0, "{id} hom typing errors");
        assert_eq!(res.het.proof_errors, 0, "{id} het proof errors");
        assert_eq!(res.hom.proof_errors, 0, "{id} hom proof errors");
        assert_eq!(res.het.arm.tick_diff, 0, "{id} het tick diff");
        assert_eq!(res.hom.arm.tick_diff, 0, "{id} hom tick diff");
        assert_eq!(
            res.het.arm.audit_status,
            AuditStatus::Clear,
            "{id} het audit"
        );
        assert_eq!(
            res.hom.arm.audit_status,
            AuditStatus::Clear,
            "{id} hom audit"
        );
        assert!(
            res.het.arm.max_abs_conservation_err <= W1_CONSERVATION_TOL,
            "{id} het conservation {}",
            res.het.arm.max_abs_conservation_err
        );
        assert!(
            res.hom.arm.max_abs_conservation_err <= W1_CONSERVATION_TOL,
            "{id} hom conservation {}",
            res.hom.arm.max_abs_conservation_err
        );
        assert!(res.het.width_tag_and_conv_bits > 0.0, "{id} width tag");
        if task.noise.is_clean() {
            assert!(res.het.arm.locked, "{id} het should lock cleanly");
            assert!(
                res.het.arm.post_lock_clean_match_rate > 0.99,
                "{id} het post-lock clean accuracy {}",
                res.het.arm.post_lock_clean_match_rate
            );
            assert!(
                res.het.trunc_ext_nodes >= 1,
                "{id} het should materialize Trunc/Ext nodes (got {})",
                res.het.trunc_ext_nodes
            );
        }
    }

    // Smoke run_w2_heterogeneous_case directly across all 24 cells for seed 0.
    assert_eq!(w2_tasks.len(), 24);
    let mut typing_errors_total = 0u64;
    let mut proof_errors_total = 0u64;
    let mut max_conservation_err = 0.0f64;
    for task in &w2_tasks {
        let res = run_w2_heterogeneous_case(task, 0).expect("w2-heterogeneous smoke");
        assert!(res.common_stream_digest_identical, "{} digest", task.id);
        assert_eq!(res.het.arm.tick_diff, 0, "{} het tick diff", task.id);
        assert_eq!(res.hom.arm.tick_diff, 0, "{} hom tick diff", task.id);
        typing_errors_total += res.het.typing_errors + res.hom.typing_errors;
        proof_errors_total += res.het.proof_errors + res.hom.proof_errors;
        max_conservation_err = max_conservation_err
            .max(res.het.arm.max_abs_conservation_err)
            .max(res.hom.arm.max_abs_conservation_err);
    }
    assert_eq!(typing_errors_total, 0);
    assert_eq!(proof_errors_total, 0);
    assert!(max_conservation_err <= W1_CONSERVATION_TOL);
}

#[test]
fn adv_w2_1_cross_width_mismatch_comparator_and_ext_trunc_asymmetry_rejected() {
    let w2 = Width::new(2).unwrap();
    let w8 = Width::new(8).unwrap();

    // Direct unequal-width boundary wires fail compilation.
    let mut direct_wide_to_narrow =
        Circuit::new_heterogeneous(vec![w8], vec![w2], WireDelayMode::Combinational);
    direct_wide_to_narrow.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    assert!(direct_wide_to_narrow.compile().is_err());

    let mut direct_narrow_to_wide =
        Circuit::new_heterogeneous(vec![w2], vec![w8], WireDelayMode::Combinational);
    direct_narrow_to_wide.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    assert!(direct_narrow_to_wide.compile().is_err());

    // Registering a w8 comparator against a w2 target port is rejected by EditableCircuit.
    let mut c = Circuit::new_heterogeneous(vec![w2, w8], vec![w2], WireDelayMode::Combinational);
    let d2 = c.add_node_with_width(Primitive::Delay { init: 1 }, w2);
    let sp2 = c.add_node_with_width(Primitive::Split, w2);
    let d8 = c.add_node_with_width(Primitive::Delay { init: 5 }, w8);
    let sp8 = c.add_node_with_width(Primitive::Split, w8);
    let sub8 = c.add_node_with_width(Primitive::Sub, w8);
    let eqz8 = c.add_node_with_width(Primitive::Eqz, w8);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: sp2, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: sp8, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp8, port: 0 },
        SignalSink::NodeIn { node: d8, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp8, port: 1 },
        SignalSink::NodeIn {
            node: sub8,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut { node: d8, port: 0 },
        SignalSink::NodeIn {
            node: sub8,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sub8,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz8,
            port: 0,
        },
    );
    let mut ed = EditableCircuit::new(c, EconomyConfig::default()).expect("valid base circuit");
    assert!(ed.register_comparator(sub8, eqz8, 0, 1, 2).is_err());

    // Ext(Trunc(y)) != y whenever y >= 2^k_lo (forbids bogus cancellation rewrite).
    let mut ext_trunc =
        Circuit::new_heterogeneous(vec![w8], vec![w8], WireDelayMode::Combinational);
    let tr = ext_trunc.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let ex = ext_trunc.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    ext_trunc.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: tr, port: 0 },
    );
    ext_trunc.connect(
        SignalSource::NodeOut { node: tr, port: 0 },
        SignalSink::NodeIn { node: ex, port: 0 },
    );
    ext_trunc.connect(
        SignalSource::NodeOut { node: ex, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let comp = ext_trunc.compile().unwrap();
    let mut st = ScalarState::new(&comp);
    let mut out = [0u64; 1];
    st.step(&comp, &[0x2A], &mut out).unwrap();
    assert_ne!(out[0], 0x2A);
    assert_eq!(out[0], 0x2A & 0b11);
}

#[test]
fn adv_w2_2_pruning_forbids_cross_width_bypass_and_trunc_lifting_rejects_het_and_conv() {
    let w2 = Width::new(2).unwrap();
    let w8 = Width::new(8).unwrap();

    // Cross-width circuit with healthy Trunc + Ext path alongside a starved Split/Delay branch.
    let mut c =
        Circuit::new_heterogeneous(vec![w8, w2], vec![w2, w8], WireDelayMode::Combinational);
    let tr = c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let ex = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let dead_d = c.add_node_with_width(Primitive::Delay { init: 1 }, w8);
    let sp_w8 = c.add_node_with_width(Primitive::Split, w8);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_w8,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_w8,
            port: 0,
        },
        SignalSink::NodeIn { node: tr, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_w8,
            port: 1,
        },
        SignalSink::NodeIn {
            node: dead_d,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut { node: tr, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: ex, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: ex, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    assert!(c.compile().is_ok());

    // Marking `tr`, `ex`, or `dead_d` starved must never bypass unequal widths directly.
    let starved = BTreeSet::from([tr, ex, dead_d]);
    let pruned_opt =
        prune_starved_preserving_healthy_split_branches(&c, &starved, &BTreeSet::new());
    if let Some((pruned, _)) = pruned_opt {
        assert!(
            pruned.compile().is_ok(),
            "pruned circuit must remain width-typed"
        );
        for edge in pruned.edges() {
            assert_eq!(pruned.source_width(edge.src), pruned.sink_width(edge.dst));
        }
    }

    // Splicing a comparator onto a narrow output port in a heterogeneous circuit uses target_port width w2.
    let mut comp_c =
        Circuit::new_heterogeneous(vec![w8, w2], vec![w2], WireDelayMode::Combinational);
    let c_tr = comp_c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    comp_c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: c_tr,
            port: 0,
        },
    );
    comp_c.connect(
        SignalSource::NodeOut {
            node: c_tr,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let sp_cmp = splice_comparator_onto_port(&mut comp_c, 0, SignalSource::BoundaryIn(1))
        .expect("splice comparator onto heterogeneous port 0");
    assert_eq!(comp_c.node_input_width(sp_cmp.sub_node), w2);
    assert_eq!(comp_c.node_input_width(sp_cmp.eqz_node), w2);
    assert!(comp_c.compile().is_ok());
    let mut comp_ed = EditableCircuit::new(comp_c, EconomyConfig::default()).unwrap();
    assert!(
        comp_ed
            .register_comparator(sp_cmp.sub_node, sp_cmp.eqz_node, 0, 1, 2)
            .is_ok()
    );

    // lift_ring_fragment_trunc must reject both Trunc/Ext nodes and heterogeneous pure-ring circuits.
    assert!(matches!(
        lift_ring_fragment_trunc(&c, Width::BITS_1),
        Err(TruncLiftError::NonRingPrimitive { .. })
    ));
    let mut het_ring =
        Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
    het_ring.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    het_ring.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
    assert!(matches!(
        lift_ring_fragment_trunc(&het_ring, Width::BITS_1),
        Err(TruncLiftError::InvalidStructure(_))
    ));
}

#[test]
fn adv_w2_3_external_mdl_anti_evasion_and_heterogeneous_conservation_holds() {
    let w2 = Width::new(2).unwrap();
    let w8 = Width::new(8).unwrap();

    // ExternalStreamMdlScorer rejects mismatched channel counts cleanly.
    let mut scorer = ExternalStreamMdlScorer::new(vec![w2, w8]);
    assert!(matches!(
        scorer.observe_tick(&[1], &[1, 10]),
        Err(NullCalibratedMdlError::PortCountMismatch {
            expected: 2,
            actual: 1
        })
    ));
    assert!(scorer.observe_tick(&[1, 10], &[1, 10]).is_ok());

    // Heterogeneous circuit cannot evade explicit width tags & conversion node cost, nor leave unowned debt.
    let mut het = Circuit::new_heterogeneous(vec![w2, w8], vec![w8], WireDelayMode::Combinational);
    let ex = het.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let add = het.add_node_with_width(Primitive::Add, w8);
    het.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: ex, port: 0 },
    );
    het.connect(
        SignalSource::NodeOut { node: ex, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    het.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 1 },
    );
    het.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let bd = scorer.breakdown(&het, 0.0, 0, true);
    assert!(bd.width_tag_and_conv_bits > 0.0);
    assert_eq!(bd.trunc_ext_nodes, 1);
    let alloc = allocate_circuit_description_bits(&het, 0, true);
    assert_eq!(alloc.unowned_bits, 0.0);

    // Epistemic conservation holds <= 1e-11 over wake+sleep on noisy heterogeneous learner.
    let mut learner = ArkheLearner::new_heterogeneous_with_config(
        vec![w2, w8, w8],
        vec![w2, w8, w8],
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        GrowthConfig {
            heterogeneous_width_enabled: true,
            sleep_schedule: SleepSchedule::ConsistencyReplay,
            ..GrowthConfig::default()
        },
        SeedBank::new(19),
    )
    .expect("het learner init");
    learner.enable_epistemic_audit();
    let noisy_task = w2_heterogeneous_tasks()
        .into_iter()
        .find(|t| t.family == W2TaskFamily::MultiChannelMixedBank && t.noise != W1NoiseSpec::Clean)
        .expect("mixed_bank noisy task");
    let stream = build_coupled_w2_stream(&noisy_task, 19).unwrap();
    let mut budget = TickBudget::new(u64::MAX / 4);
    for ow in stream.observed_words.iter().take(600) {
        let _ = learner.predict(&mut budget);
        let frame = [
            w2.normalize(ow[0]),
            w8.normalize(ow[1]),
            w8.normalize(ow[2]),
        ];
        let _ = learner.observe(&frame, &mut budget);
    }
    let audit = learner.take_epistemic_audit().unwrap();
    let rep = verify_epistemic_mdl_conservation(
        &audit,
        &learner,
        learner.compute_ledger().total_substrate_ticks(),
    );
    let err = rep
        .flux_mdl_err_bits_per_symbol
        .max(rep.energy_flux_err_bits_per_symbol);
    assert!(err <= W1_CONSERVATION_TOL, "conservation err {err}");
}

#[test]
fn adv_w2_4_heterogeneous_flag_gate_and_canonical_key_isolation() {
    let w2 = Width::new(2).unwrap();
    let w8 = Width::new(8).unwrap();

    // When heterogeneous_width_enabled == false, learner never introduces Trunc/Ext nodes.
    let task = w2_heterogeneous_tasks()
        .into_iter()
        .find(|t| t.id == "W2:trunc_coupling:k2_k8:clean")
        .unwrap();
    let stream = build_coupled_w2_stream(&task, 3).unwrap();
    let mut gated_learner = ArkheLearner::new_heterogeneous_with_config(
        stream.channel_widths.clone(),
        stream.channel_widths.clone(),
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        GrowthConfig::default(), // heterogeneous_width_enabled == false
        SeedBank::new(3),
    )
    .expect("het gated init");
    let mut budget = TickBudget::new(u64::MAX / 4);
    for ow in stream.observed_words.iter().take(600) {
        let _ = gated_learner.predict(&mut budget);
        let _ = gated_learner.observe(ow, &mut budget);
    }
    let trunc_ext_count = gated_learner
        .editable()
        .circuit()
        .nodes()
        .iter()
        .filter(|p| matches!(p, Primitive::Trunc { .. } | Primitive::Ext { .. }))
        .count();
    assert_eq!(
        trunc_ext_count, 0,
        "default flag must block Trunc/Ext sprouting"
    );
    assert!(gated_learner.editable().circuit().compile().is_ok());

    // Canonicalizer keeps heterogeneous Trunc vs uniform circuits strictly distinct.
    let mut het = Circuit::new_heterogeneous(vec![w8], vec![w2], WireDelayMode::Combinational);
    let tr = het.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    het.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: tr, port: 0 },
    );
    het.connect(
        SignalSource::NodeOut { node: tr, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut hom = Circuit::new(w2, 1, 1, WireDelayMode::Combinational);
    hom.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));

    let (k_het, canon_het, _, _) = canonicalize_body_up_to_ports(&het);
    let (k_hom, _, _, _) = canonicalize_body_up_to_ports(&hom);
    assert_ne!(k_het, k_hom);
    assert!(canon_het.compile().is_ok());
}
