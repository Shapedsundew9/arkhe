use std::collections::BTreeSet;

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::FiniteStateGenerator;
use arkhe::metrics::{
    MacroDef, PaletteCircuit, PaletteMdlError, SubgraphInstance, circuit_code_bits_with_tax,
    palette_circuit_code_bits_with_tax, replace_disjoint_subgraphs_with_macro,
};
use arkhe::rng::SeedBank;
use arkhe::structural::{
    ArkheLearner, EconomyConfig, GrowthConfig, SleepSchedule, build_autonomous_ring_source,
    run_wake_sleep_episode, run_wake_sleep_episode_with_cap,
};
use arkhe::substrate::{
    Circuit, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};
use arkhe::verify_m4a::{M4aRegime, M4aTaskFamily, M4aTaskKind, m4a0_task_registry};
use arkhe::verify_m4b::{
    EquivalenceClassification, EquivalenceVerdict, analyze_circuit_opportunities,
    check_census_m4b_seed_range, run_census_m4b, run_phase1_controls,
    verify_combinational_equivalence, verify_sequential_equivalence,
};

#[test]
fn positive_and_negative_controls_pass_at_k1_and_k2() {
    let report = run_phase1_controls();
    assert!(
        report.all_passed,
        "all k=1,2 controls must pass: {:#?}",
        report.verdicts
    );
    assert_eq!(report.verdicts.len(), 10);
    for v in &report.verdicts {
        assert!(v.passed, "control {} failed: {}", v.id, v.detail);
    }
}

#[test]
fn empty_palette_backward_reduction_is_bit_identical() {
    for width in [Width::BITS_1, Width::BITS_2] {
        let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let add = c.add_node(Primitive::Add);
        let dly = c.add_node(Primitive::Delay { init: 1 });
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        c.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: add, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let pc = PaletteCircuit::from_level0(&c);
        for split_tax in [true, false] {
            let (p_bits, c_bits) = palette_circuit_code_bits_with_tax(&pc, split_tax).unwrap();
            let raw_bits = circuit_code_bits_with_tax(&c, 0, split_tax);
            assert_eq!(p_bits, 0.0);
            assert_eq!(c_bits.to_bits(), raw_bits.to_bits());
        }
    }
}

#[test]
fn sequential_verifier_rejects_phase_shift_and_proves_aligned_rings() {
    let motif = [0u64, 1, 0, 1, 0, 0];
    let shifted = [1u64, 0, 1, 0, 0, 0];

    let mut r_a = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, src_a) = build_autonomous_ring_source(&mut r_a, 6, &motif);
    r_a.connect(src_a, SignalSink::BoundaryOut(0));

    let mut r_a_clone = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, src_ac) = build_autonomous_ring_source(&mut r_a_clone, 6, &motif);
    r_a_clone.connect(src_ac, SignalSink::BoundaryOut(0));

    let mut r_shifted = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
    let (_, _, src_s) = build_autonomous_ring_source(&mut r_shifted, 6, &shifted);
    r_shifted.connect(src_s, SignalSink::BoundaryOut(0));

    assert!(matches!(
        verify_sequential_equivalence(&r_a, &r_a_clone, &[], &[0]),
        EquivalenceVerdict::ProvenSequential { .. }
    ));

    let shift_verdict = verify_sequential_equivalence(&r_a, &r_shifted, &[], &[0]);
    assert!(
        matches!(shift_verdict, EquivalenceVerdict::Refuted { tick: 0, .. }),
        "1-tick phase shift must be rejected at tick 0, got {shift_verdict:?}"
    );
}

#[test]
fn x_minus_y_vs_y_minus_x_passes_at_k1_and_refutes_at_k2_on_1_0() {
    for (width, expect_equiv) in [(Width::BITS_1, true), (Width::BITS_2, false)] {
        let mut lhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let s1 = lhs.add_node(Primitive::Sub);
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: s1, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: s1, port: 1 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: s1, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let s2 = rhs.add_node(Primitive::Sub);
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: s2, port: 1 },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: s2, port: 0 },
        );
        rhs.connect(
            SignalSource::NodeOut { node: s2, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let verdict = verify_combinational_equivalence(&lhs, &rhs, &[0, 1], &[0]);
        if expect_equiv {
            assert!(matches!(
                verdict,
                EquivalenceVerdict::ProvenCombinational {
                    valuations_checked: 4
                }
            ));
        } else {
            match verdict {
                EquivalenceVerdict::Refuted {
                    counterexample_inputs,
                    out_a,
                    out_b,
                    ..
                } => {
                    assert_eq!(counterexample_inputs, vec![vec![1, 0]]);
                    assert_eq!(out_a, vec![1]);
                    assert_eq!(out_b, vec![3]);
                }
                other => panic!("expected Refuted at k=2 on (1,0), got {other:?}"),
            }
        }
    }
}

#[test]
fn shared_interior_overlap_rejected_without_double_counting() {
    let mut c = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let add = c.add_node(Primitive::Add);
    let sp = c.add_node(Primitive::Split);
    let eq0 = c.add_node(Primitive::Eqz);
    let eq1 = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: add, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::NodeIn { node: eq0, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: eq1, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: eq0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut { node: eq1, port: 0 },
        SignalSink::BoundaryOut(1),
    );

    let mut body = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let ba = body.add_node(Primitive::Add);
    let be = body.add_node(Primitive::Eqz);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: ba, port: 0 },
    );
    body.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: ba, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: ba, port: 0 },
        SignalSink::NodeIn { node: be, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: be, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let def = MacroDef {
        name: "eq_add".to_owned(),
        input_arity: 2,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    };

    let inst0 = SubgraphInstance {
        nodes: BTreeSet::from([add, sp, eq0]),
        input_edges: vec![
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: add, port: 0 },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: add, port: 1 },
            ),
        ],
        output_edges: vec![(
            SignalSource::NodeOut { node: eq0, port: 0 },
            SignalSink::BoundaryOut(0),
        )],
    };
    let inst1 = SubgraphInstance {
        nodes: BTreeSet::from([add, sp, eq1]),
        input_edges: vec![
            (
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: add, port: 0 },
            ),
            (
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: add, port: 1 },
            ),
        ],
        output_edges: vec![(
            SignalSource::NodeOut { node: eq1, port: 0 },
            SignalSink::BoundaryOut(1),
        )],
    };

    assert!(matches!(
        replace_disjoint_subgraphs_with_macro(&c, &def, &[inst0, inst1]),
        Err(PaletteMdlError::OverlappingInstances { .. })
    ));

    // Also verify the analyzer never counts shared nodes into two repeated occurrences.
    let analysis = analyze_circuit_opportunities(&c, 4, 2, 6, true);
    assert!(analysis.best_exact_savings_bits.is_none_or(|b| b <= 0.0));
}

#[test]
fn census_m4b_seed_guards_block_closed_and_reserved_ranges() {
    for blocked in [
        10_000u64, 2_220, 2_419, 2_420, 2_619, 20_300, 20_399, 20_400, 20_499, 20_500, 20_599,
        30_000, 40_000, 50_000, 50_100, 60_000, 60_100, 60_199,
    ] {
        assert!(check_census_m4b_seed_range(blocked, 1, 1).is_err());
    }
    assert!(check_census_m4b_seed_range(0, 20, 1).is_ok());
    assert!(check_census_m4b_seed_range(20, 20, 10).is_ok());
}

#[test]
fn census_m4b_smoke_single_seed_runs_readonly_and_separates_strata_and_controls() {
    let report = run_census_m4b(0, 1, 1, Some(2)).expect("single-seed census-m4b");
    assert_eq!(report.tasks.len(), 16);
    assert_eq!(report.total_seeds, 1);
    assert!(report.controls.all_passed);

    // Verify 4 strictly separated strata (`clean_sp`, `noisy_sp`, `fault_stress_clean`, `fault_stress_noisy`).
    let stratum_names: Vec<&str> = report.strata.iter().map(|s| s.stratum.as_str()).collect();
    assert_eq!(
        stratum_names,
        vec![
            "clean_sp",
            "noisy_sp",
            "fault_stress_clean",
            "fault_stress_noisy"
        ]
    );
    assert_eq!(report.strata[0].task_count, 6);
    assert_eq!(report.strata[1].task_count, 6);
    assert_eq!(report.strata[2].task_count, 2);
    assert_eq!(report.strata[3].task_count, 2);

    // Check ChannelFault tasks are strictly labeled `fault_stress`.
    for row in &report.tasks {
        if row.kind == "ChannelFault" {
            assert!(row.is_fault_stress);
            assert!(row.stratum.starts_with("fault_stress_"));
        } else {
            assert!(!row.is_fault_stress);
        }
        assert!(row.held_circuits == 1);
        assert_eq!(
            row.episodes_with_actual_onset + row.episodes_without_onset,
            row.held_circuits
        );
    }

    // Verify paired wake+S-A reference trajectory on Period6_LagRedundancy:k1:clean matches census outcome.
    let task = m4a0_task_registry()
        .into_iter()
        .find(|t| {
            t.family == M4aTaskFamily::Sp
                && t.kind == M4aTaskKind::SpPeriod6LagRedundancy
                && t.width == Width::BITS_1
                && t.regime == M4aRegime::Clean
        })
        .unwrap();
    let sb = SeedBank::new(0);
    let mut env_w = task.build_environment(sb).unwrap();
    let mut learner_w = ArkheLearner::new_with_config(
        task.width,
        env_w.generator().channels(),
        task.wire_delay,
        EconomyConfig::default(),
        GrowthConfig::default(),
        sb,
    )
    .unwrap();
    let wake_rep = run_wake_sleep_episode(
        &mut learner_w,
        &mut env_w,
        task.horizon,
        64,
        task.horizon * 100,
    );
    let mut env_sa = task.build_environment(sb).unwrap();
    let mut learner_sa = ArkheLearner::new_with_config(
        task.width,
        env_sa.generator().channels(),
        task.wire_delay,
        EconomyConfig::default(),
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        },
        sb,
    )
    .unwrap();
    let sa_rep = run_wake_sleep_episode_with_cap(
        &mut learner_sa,
        &mut env_sa,
        task.horizon,
        64,
        task.horizon * 100,
        Some(wake_rep.compute_ledger.total_node_evals()),
    );
    let census_row = report.tasks.iter().find(|r| r.task_id == task.id).unwrap();
    assert_eq!(
        census_row.total_actual_onsets,
        sa_rep.sleep_telemetry.sleep_segments_executed
    );
    assert_eq!(
        census_row.total_skipped_opportunities,
        sa_rep
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator
    );
    assert_eq!(
        census_row.final_node_count_stats.as_ref().unwrap().max as usize,
        learner_sa.editable().circuit().node_count()
    );
    // Unused imports check sanity: ensure EquivalenceClassification stays reachable.
    let _ = EquivalenceClassification::NonTrivialCombinational;
    let _ = TickBudget::new(1);
    let _ = PredictorBaseline::name(&learner_sa);
    let _ = NodeId(0);
}

#[test]
fn planted_1_node_repeated_sub_cannot_compress_and_breaks_even_none() {
    let mut c = Circuit::new(Width::BITS_2, 4, 2, WireDelayMode::Combinational);
    for i in 0..2u16 {
        let sub = c.add_node(Primitive::Sub);
        c.connect(
            SignalSource::BoundaryIn(i * 2),
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        c.connect(
            SignalSource::BoundaryIn(i * 2 + 1),
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::BoundaryOut(i),
        );
    }
    let analysis = analyze_circuit_opportunities(&c, 4, 2, 6, true);
    assert!(analysis.best_exact_savings_bits.is_none_or(|b| b <= 0.0));
}

#[test]
fn split_port_mirror_merges_repeated_while_dead_split_and_k1_add_sub_are_trivial() {
    // 1. Two mirror copies differing only by Split.0 vs Split.1 must merge into Class (a) repeated cones.
    let mut c_mirror = Circuit::new(Width::BITS_1, 2, 4, WireDelayMode::Combinational);
    for copy in 0..2usize {
        let sp = c_mirror.add_node(Primitive::Split);
        let dly = c_mirror.add_node(Primitive::Delay { init: 0 });
        c_mirror.connect(
            SignalSource::BoundaryIn(copy as u16),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        let (p_dly, p_dir) = if copy == 0 { (0, 1) } else { (1, 0) };
        c_mirror.connect(
            SignalSource::NodeOut {
                node: sp,
                port: p_dly,
            },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        c_mirror.connect(
            SignalSource::NodeOut {
                node: sp,
                port: p_dir,
            },
            SignalSink::BoundaryOut((copy * 2) as u16),
        );
        c_mirror.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::BoundaryOut((copy * 2 + 1) as u16),
        );
    }
    let mirror_analysis = analyze_circuit_opportunities(&c_mirror, 4, 2, 6, true);
    assert!(
        mirror_analysis
            .repeated_cones
            .iter()
            .any(|r| r.metadata.node_count == 2 && r.non_overlapping_multiplicity == 2),
        "mirror Split.0/Split.1 cones must unify into Class (a) repeated cones: {:#?}",
        mirror_analysis.repeated_cones
    );
    assert!(
        mirror_analysis
            .nontrivial_h7_candidates
            .iter()
            .all(|h| h.metadata_canonical.node_count != 2),
        "mirror Split.0/Split.1 cones must not pollute nontrivial H7: {:#?}",
        mirror_analysis.nontrivial_h7_candidates
    );

    // 2. Dead Split detour (`SPL` with unconnected port 0 + `DLY -> EQZ`) vs clean (`DLY -> EQZ`) is trivial.
    let mut c_dead = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let d1 = c_dead.add_node(Primitive::Delay { init: 0 });
    let e1 = c_dead.add_node(Primitive::Eqz);
    c_dead.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    c_dead.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: e1, port: 0 },
    );
    c_dead.connect(
        SignalSource::NodeOut { node: e1, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let sp_dead = c_dead.add_node(Primitive::Split);
    let d2 = c_dead.add_node(Primitive::Delay { init: 0 });
    let e2 = c_dead.add_node(Primitive::Eqz);
    c_dead.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_dead,
            port: 0,
        },
    );
    // Intentionally leave `sp_dead.0` unconnected (dead wire detour).
    c_dead.connect(
        SignalSource::NodeOut {
            node: sp_dead,
            port: 1,
        },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    c_dead.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: e2, port: 0 },
    );
    c_dead.connect(
        SignalSource::NodeOut { node: e2, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    let dead_analysis = analyze_circuit_opportunities(&c_dead, 4, 2, 6, true);
    assert!(
        dead_analysis.nontrivial_h7_candidates.is_empty(),
        "dead Split detour must classify as TrivialIdentity, got {:#?}",
        dead_analysis.nontrivial_h7_candidates
    );

    // 3. Width-1 `SPL+ADD` vs `SPL+SUB` is an algebraic GF(2) alias (TrivialIdentity).
    let mut c_gf2 = Circuit::new(Width::BITS_1, 4, 4, WireDelayMode::Combinational);
    for idx in 0..2usize {
        let sp = c_gf2.add_node(Primitive::Split);
        let op = c_gf2.add_node(if idx == 0 {
            Primitive::Add
        } else {
            Primitive::Sub
        });
        c_gf2.connect(
            SignalSource::BoundaryIn((idx * 2) as u16),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        let (p0_src, p1_src) = if idx == 0 {
            (
                SignalSource::BoundaryIn((idx * 2 + 1) as u16),
                SignalSource::NodeOut { node: sp, port: 1 },
            )
        } else {
            (
                SignalSource::NodeOut { node: sp, port: 1 },
                SignalSource::BoundaryIn((idx * 2 + 1) as u16),
            )
        };
        c_gf2.connect(p0_src, SignalSink::NodeIn { node: op, port: 0 });
        c_gf2.connect(p1_src, SignalSink::NodeIn { node: op, port: 1 });
        c_gf2.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::BoundaryOut((idx * 2) as u16),
        );
        c_gf2.connect(
            SignalSource::NodeOut { node: op, port: 0 },
            SignalSink::BoundaryOut((idx * 2 + 1) as u16),
        );
    }
    let gf2_analysis = analyze_circuit_opportunities(&c_gf2, 4, 2, 6, true);
    assert!(
        gf2_analysis.nontrivial_h7_candidates.is_empty(),
        "k=1 ADD/SUB alias must classify as TrivialIdentity, got {:#?}",
        gf2_analysis.nontrivial_h7_candidates
    );

    // 4. Genuine sequential retiming equivalence: Split(Delay(x)) vs (Delay(Split(x).0), Delay(Split(x).1)).
    let mut c_ret = Circuit::new(Width::BITS_2, 2, 4, WireDelayMode::Combinational);
    let d_pre = c_ret.add_node(Primitive::Delay { init: 0 });
    let sp_post = c_ret.add_node(Primitive::Split);
    c_ret.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: d_pre,
            port: 0,
        },
    );
    c_ret.connect(
        SignalSource::NodeOut {
            node: d_pre,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_post,
            port: 0,
        },
    );
    c_ret.connect(
        SignalSource::NodeOut {
            node: sp_post,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    c_ret.connect(
        SignalSource::NodeOut {
            node: sp_post,
            port: 1,
        },
        SignalSink::BoundaryOut(1),
    );

    let sp_pre = c_ret.add_node(Primitive::Split);
    let d_a = c_ret.add_node(Primitive::Delay { init: 0 });
    let d_b = c_ret.add_node(Primitive::Delay { init: 0 });
    c_ret.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_pre,
            port: 0,
        },
    );
    c_ret.connect(
        SignalSource::NodeOut {
            node: sp_pre,
            port: 0,
        },
        SignalSink::NodeIn { node: d_a, port: 0 },
    );
    c_ret.connect(
        SignalSource::NodeOut {
            node: sp_pre,
            port: 1,
        },
        SignalSink::NodeIn { node: d_b, port: 0 },
    );
    c_ret.connect(
        SignalSource::NodeOut { node: d_a, port: 0 },
        SignalSink::BoundaryOut(2),
    );
    c_ret.connect(
        SignalSource::NodeOut { node: d_b, port: 0 },
        SignalSink::BoundaryOut(3),
    );

    let ret_analysis = analyze_circuit_opportunities(&c_ret, 4, 2, 6, true);
    assert!(
        ret_analysis
            .nontrivial_h7_candidates
            .iter()
            .any(|h| h.classification == EquivalenceClassification::NonTrivialSequential),
        "genuine 1-register vs 2-register retiming equivalence must classify as NonTrivialSequential: {:#?}",
        ret_analysis.equivalence_candidates
    );
}
