//! Unit tests for Milestone M5 `verify-m5` registry, seed guards, controls, gates, and witness.

use super::eval::{M5BatchDataset, run_m5_batch};
use super::gates::evaluate_g51;
use super::registry::{
    g53a_locked_tasks, g53b_locked_tasks, g54_locked_tasks, g55_locked_tasks, k8_audit_locked_tasks,
};
use super::{
    M5CliffCounters, M5TruncWitnessExport, VERIFY_M5_HOLDOUT_BANKS, check_verify_m5_seed_range,
    run_m5_embedded_controls, verify_m5_trunc_witness,
};
use crate::config::{BuildProvenance, CliffCountersSummary};
use crate::harness::width_runner::W1_CONSERVATION_TOL;
use crate::metrics::mdl::{AxiomEntry, AxiomLibrary, MacroDef, TruncLiftCounters};
use crate::stats::{GateRegime, HOLDOUT_BANKS};
use crate::structural::proof_checker::{
    ExplicitStateRelation, PortBijectionSpec, ProofBudget, certify_and_seal_equivalence,
    lift_axiom_library_trunc, verify_axiom_library,
};
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

#[test]
fn locked_registry_matches_dr67_cell_counts_and_excludes_legacy_scaffolding() {
    let g53a = g53a_locked_tasks();
    assert_eq!(g53a.len(), 24);
    assert_eq!(
        g53a.iter()
            .filter(|t| t.regime == GateRegime::Clean)
            .count(),
        12
    );
    assert_eq!(
        g53a.iter()
            .filter(|t| t.regime == GateRegime::Noisy)
            .count(),
        12
    );
    assert!(g53a.iter().all(|t| !t.id.contains("indep_bit_noisy")));
    assert!(g53a.iter().all(|t| !t.id.contains("T3b_CounterModN")));

    let g53b = g53b_locked_tasks();
    assert_eq!(g53b.len(), 16);
    assert_eq!(g53b.iter().filter(|t| t.is_primary).count(), 14);
    assert_eq!(g53b.iter().filter(|t| !t.is_primary).count(), 2);
    assert!(
        g53b.iter()
            .filter(|t| !t.is_primary)
            .all(|t| t.spec.id.contains("T2_MultiView:k4"))
    );

    let g54 = g54_locked_tasks();
    assert_eq!(g54.len(), 2);
    assert!(g54.iter().all(|t| t.dst_width.bits() == 1));

    let g55 = g55_locked_tasks();
    assert_eq!(g55.len(), 11);
    assert_eq!(g55.iter().filter(|t| t.is_primary).count(), 4);
    assert_eq!(g55.iter().filter(|t| !t.is_primary).count(), 7);
    assert_eq!(
        g55.iter()
            .filter(|t| t.is_primary && t.spec.regime == GateRegime::Clean)
            .count(),
        3
    );
    assert_eq!(
        g55.iter()
            .filter(|t| t.is_primary && t.spec.regime == GateRegime::Noisy)
            .count(),
        1
    );

    let k8 = k8_audit_locked_tasks();
    assert_eq!(k8.len(), 4);
}

#[test]
fn verify_m5_seed_guard_enforces_exact_holdout_and_closed_ranges() {
    assert_eq!(VERIFY_M5_HOLDOUT_BANKS, HOLDOUT_BANKS);
    assert!(check_verify_m5_seed_range(0, 20, 1, false).is_ok());
    assert!(check_verify_m5_seed_range(4_200, 20, 10, false).is_ok());
    // Refuses sealed M5_Confirmation (20_700..=20_799), retired exploratory M5 range (4_000..=4_199),
    // and consumed M5 holdout (60_300..=60_399) both with and without --holdout.
    assert!(check_verify_m5_seed_range(20_700, 20, 5, false).is_err());
    assert!(check_verify_m5_seed_range(4_000, 20, 1, false).is_err());
    assert!(check_verify_m5_seed_range(4_000, 20, 1, true).is_err());
    assert!(check_verify_m5_seed_range(60_300, 20, 5, false).is_err());
    assert!(check_verify_m5_seed_range(60_300, 20, 5, true).is_err());
    assert!(check_verify_m5_seed_range(60_300, 20, 1, true).is_err());
    assert!(check_verify_m5_seed_range(60_300, 100, 1, true).is_err());
    assert!(check_verify_m5_seed_range(60_301, 20, 5, true).is_err());
    assert!(check_verify_m5_seed_range(4_200, 20, 10, true).is_err());
    assert!(check_verify_m5_seed_range(20_700, 20, 5, true).is_err());
    assert!(check_verify_m5_seed_range(60_200, 20, 5, true).is_err());
    assert!(check_verify_m5_seed_range(0, 0, 1, false).is_err());
    assert!(check_verify_m5_seed_range(0, 1, 0, false).is_err());
}

#[test]
fn m5_embedded_controls_pass_all_ten_adversarial_checks() {
    let summary = run_m5_embedded_controls();
    assert!(summary.all_passed, "controls failed: {summary:?}");
    assert_eq!(summary.total_checks, 10);
    assert_eq!(summary.passed_checks, 10);
    assert_eq!(summary.eqz_ext_rejections_missed, 0);
}

#[test]
fn m5_cliff_counters_explicitly_serializes_consolidation_budget_exhausted() {
    let cc = M5CliffCounters::from_parts(CliffCountersSummary::default(), 7);
    let val = serde_json::to_value(cc).expect("serialize M5CliffCounters");
    assert_eq!(val["consolidation_budget_exhausted"], 7);
    assert_eq!(val["sprout_blocked_max_nodes"], 0);
}

#[test]
fn m5_trunc_witness_roundtrip_and_tamper_rejection() {
    let w4 = Width::new(4).expect("w4");
    let w1 = Width::BITS_1;
    let mut c = Circuit::new(w4, 2, 1, WireDelayMode::Combinational);
    let add = c.add_node(Primitive::Add);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let mut src_lib = AxiomLibrary::new(true);
    src_lib.entries.push(AxiomEntry::from_level1(
        MacroDef {
            name: "ring_add".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: c.clone(),
        },
        Some("ring_rhythm_kernel".to_owned()),
        0,
    ));
    let budget = ProofBudget::default();
    let src_certs = verify_axiom_library(&src_lib, budget).expect("verify src");
    let lifted = lift_axiom_library_trunc(&src_lib, &src_certs, w1, budget).expect("lift");
    let witness = M5TruncWitnessExport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        task_id: "TRUNC:RhythmRecombination:k4->k1:clean".to_owned(),
        seed: 0,
        src_width_bits: 4,
        dst_width_bits: 1,
        source_id: "ring_rhythm_kernel".to_owned(),
        source_library: src_lib,
        source_certificates: src_certs,
        lifted_library: lifted.library,
        lifted_certificates: lifted.certificates,
        lift_counters: lifted.counters,
        egraph_resaturation_steps: lifted.egraph_resaturation_steps,
        t_lock_arm_a: Some(250),
        t_lock_arm_b: Some(250),
        t_lock_arm_c: Some(130),
        speedup_ac_ticks: Some(120),
        speedup_bc_ticks: Some(120),
    };
    let json = serde_json::to_string(&witness).expect("serialize witness");
    let decoded: M5TruncWitnessExport = serde_json::from_str(&json).expect("deserialize witness");
    verify_m5_trunc_witness(&decoded).expect("verified witness roundtrip");

    let mut bad_resat = decoded.clone();
    bad_resat.egraph_resaturation_steps = 1;
    assert!(verify_m5_trunc_witness(&bad_resat).is_err());

    let mut bad_count = decoded;
    bad_count.lift_counters = TruncLiftCounters::default();
    assert!(verify_m5_trunc_witness(&bad_count).is_err());
    let _ = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c.clone(),
        c,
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
        budget,
    )
    .expect("sanity cert");
}

#[test]
fn g51_takes_the_source_conservation_errors_into_its_maximum() {
    let tasks = g54_locked_tasks()[..1].to_vec();
    let mut ds = run_m5_batch(vec![], vec![], tasks, vec![], vec![], &[0], None, None).unwrap();
    let case = &ds.g54_by_task[0][0];
    assert!(!case.arm_b_sources.is_empty());
    for source in std::iter::once(&case.source_a).chain(&case.arm_b_sources) {
        let err = source.conservation_err.expect("audited source");
        assert!(err <= W1_CONSERVATION_TOL, "{err}");
    }
    let failed = |ds: &M5BatchDataset| evaluate_g51(ds, 1, 1, false).failed_cases;
    assert_eq!(failed(&ds), 0);
    for planted in [Some(1e-9), Some(f64::NAN), None] {
        let clean = ds.g54_by_task[0][0].clone();
        ds.g54_by_task[0][0].source_a.conservation_err = planted;
        assert_eq!(failed(&ds), 1, "source_a {planted:?}");
        ds.g54_by_task[0][0] = clean.clone();
        ds.g54_by_task[0][0].arm_b_sources[0].conservation_err = planted;
        assert_eq!(failed(&ds), 1, "arm_b {planted:?}");
        ds.g54_by_task[0][0] = clean;
    }
}
