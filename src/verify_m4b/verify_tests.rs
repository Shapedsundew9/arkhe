use super::*;
use crate::harness::tasks::m4a0_task_registry;
use crate::structural::ConsolidationTelemetry;
use crate::verify_m4b::controls::{ControlVerdict, ControlsSuiteReport};
use crate::verify_m4b::pilot::{AdversarialRejectionRow, PilotControlSummary};
use crate::verify_m4b::types::CtPairedControlCheck;
use crate::verify_m4b::types::{ArmOutcome, FrozenCommonHorizonEval, FrozenHistoricalEval};

fn mock_controls_ok() -> ControlsOutsideSpSummary {
    ControlsOutsideSpSummary {
        all_passed: true,
        phase1_controls: ControlsSuiteReport {
            all_passed: true,
            verdicts: (0..10)
                .map(|i| ControlVerdict {
                    id: format!("ctrl_{i}"),
                    width_bits: 1,
                    passed: true,
                    detail: "ok".to_owned(),
                    l_before_bits: None,
                    l_after_bits: None,
                    net_savings_bits: None,
                    optimistic_net_savings_bits: None,
                })
                .collect(),
        },
        combinational_positive_control: PilotControlSummary {
            label: "comb_distrib_k2".to_owned(),
            promoted: true,
            b_savings_bits: 147.78,
            l_palette_bits: 48.39,
            l_circuit_before_bits: 590.84,
            l_circuit_after_bits: 394.67,
            data_terms_invariant: true,
            atomic_wake_ticks_checked: 16,
            atomic_vs_expanded_mismatches: 0,
            expanded_eval_per_wake_step: 22,
            archive_recheck_passed: true,
            i4_energy_flux_err: 1e-14,
        },
        adversarial_rejections: (0..6)
            .map(|i| AdversarialRejectionRow {
                id: format!("adv_{i}"),
                description: "ok".to_owned(),
                rejected: true,
                zero_learner_mutation: true,
                diagnostic: "ok".to_owned(),
            })
            .collect(),
        ct_paired_controls: (1..=3)
            .map(|i| CtPairedControlCheck {
                task_id: format!("CT:CT{i}:k1:clean"),
                seed: 0,
                max_tick_diff: 0,
                raw_ratio_b: 1.0,
                raw_ratio_c: 1.0,
                promotions_committed_c: 0,
                actual_sleep_segments_c: 0,
                delta_bc_total_bits: 0.0,
                conservation_err_c: 1e-14,
                passed: true,
            })
            .collect(),
    }
}

fn mock_arm(l_tot: f64, raw_evals: u64, promoted: bool) -> ArmOutcome {
    let mut consol = ConsolidationTelemetry::default();
    if promoted {
        consol.promotions_committed = 1;
        consol.atomic_wake_steps_executed = 100;
    }
    let horizon_eval = FrozenCommonHorizonEval {
        l_palette_bits: if promoted { 64.0 } else { 0.0 },
        l_circuit_given_palette_bits: l_tot - if promoted { 64.0 } else { 0.0 } - 50.0,
        l_facts_given_circuit_bits: 50.0,
        l_corroboration_given_circuit_bits: 0.0,
        l_total_bits: l_tot,
        target_kt_bits: 0.0,
        target_clean_zero_error: true,
        atomic_vs_expanded_mismatches: 0,
    };
    ArmOutcome {
        ticks_total: 8_000,
        historical_node_evals: raw_evals,
        live_step_node_evals: raw_evals,
        candidate_replay_node_evals: 0,
        sensitivity_node_evals: 0,
        consolidation_node_evals: 0,
        raw_total_node_evals: raw_evals,
        consolidation: consol,
        facts_forgone: 0,
        actual_sleep_segments: 2,
        skipped_sleep_slots: 0,
        conservation_err: 1e-13,
        cliff: CliffCountersSummary::default(),
        event_run: Default::default(),
        guardrail_bound: false,
        target_correct_at_end: true,
        sleep_lost_locks: 0,
        i6_ok: true,
        i7_ok: true,
        candidate_birth_wake_tick: Some(100),
        first_sleep_onset_wake_tick: Some(256),
        first_refutation_wake_tick: None,
        first_proof_verified_wake_tick: promoted.then_some(256),
        first_promotion_wake_tick: promoted.then_some(256),
        first_wake_call_wake_tick: promoted.then_some(257),
        total_wake_macro_call_ticks: if promoted { 100 } else { 0 },
        total_wake_macro_calls: if promoted { 200 } else { 0 },
        archive_count: usize::from(promoted),
        archive_recheck_failed: 0,
        archive_max_replay_mismatches: 0,
        min_promoted_b_bits: promoted.then_some(38.0),
        sum_promoted_b_bits: if promoted { 38.0 } else { 0.0 },
        state_map_violations: 0,
        duplicated_support_violations: 0,
        qualifying_h7_discovery: promoted,
        hist_eval: FrozenHistoricalEval {
            eval_l_epistemic_bits: l_tot,
        },
        common_digest: "deadbeef".to_owned(),
        common_horizons: [horizon_eval; 3],
    }
}

fn mock_passing_outcomes(
    tasks: &[M4aTaskSpec],
    total_seeds: usize,
) -> Vec<Vec<PairedEpisodeOutcome>> {
    tasks
        .iter()
        .map(|t| {
            (0..total_seeds)
                .map(|seed_idx| {
                    let promoted = t.id == "SP:Period6_LagRedundancy:k1:clean"
                        || (G4B3_NOISY_GATED_TASKS.contains(&t.id.as_str()) && seed_idx % 10 == 0);
                    let l_a = 240.0;
                    let l_b = 240.0;
                    let l_c = if promoted { 202.0 } else { 240.0 };
                    PairedEpisodeOutcome {
                        a: mock_arm(l_a, 1_000, false),
                        b: mock_arm(l_b, 900, false),
                        c: mock_arm(l_c, 900, promoted),
                        max_tick_diff: 0,
                        raw_ratio_b: 0.9,
                        raw_ratio_c: 0.9,
                        hist_ratio_b: 0.9,
                        hist_ratio_c: 0.9,
                        raw_eval_diff_c: -100,
                        i2_ok: true,
                        common_stream_digest_identical: true,
                    }
                })
                .collect()
        })
        .collect()
}

fn assert_json_strictly_finite_and_no_null(val: &serde_json::Value) {
    match val {
        serde_json::Value::Null => panic!("unexpected JSON null in M4bVerificationReport"),
        serde_json::Value::Number(n) => {
            assert!(
                n.as_f64().is_some_and(f64::is_finite),
                "non-finite JSON number"
            );
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                assert_json_strictly_finite_and_no_null(v);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                assert_json_strictly_finite_and_no_null(v);
            }
        }
        serde_json::Value::Bool(_) | serde_json::Value::String(_) => {}
    }
}

#[test]
fn verify_m4b_holdout_and_partial_range_guards() {
    for closed in [
        10_000u64, 20_300, 20_400, 20_500, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
    ] {
        for allow in [false, true] {
            assert!(check_verify_m4b_seed_range(closed, 20, 1, allow).is_err());
            assert!(check_verify_m4b_seed_range(closed, 0, 1, allow).is_err());
            assert!(check_verify_m4b_seed_range(closed - 5, 10, 1, allow).is_err());
        }
    }
    // Consumed M4b holdout 60_100..=60_199 and confirmation 20_500..=20_599 are unconditionally
    // rejected even when --holdout is passed (exact or partial overlaps).
    for (offset, seeds, banks) in [
        (60_100, 20, 5),
        (60_100, 5, 1),
        (60_150, 20, 1),
        (60_199, 1, 1),
        (60_095, 10, 1),
        (60_195, 10, 1),
        (60_020, 20, 5),
        (60_100, 0, 5),
        (60_100, 20, 1),
        (60_100, 100, 1),
        (60_100, 25, 4),
        (60_100, 20, 6),
        (60_090, 20, 1),
        (60_110, 20, 1),
        (60_190, 20, 1),
        (20_300, 20, 5),
        (20_400, 20, 5),
        (20_500, 20, 5),
        (20_500, 5, 1),
        (20_495, 10, 1),
        (20_595, 10, 1),
        (20_500, 0, 5),
    ] {
        for allow in [false, true] {
            assert!(
                check_verify_m4b_seed_range(offset, seeds, banks, allow).is_err(),
                "must unconditionally reject ({offset}, {seeds}, {banks}) with allow_holdout={allow}"
            );
        }
    }
    // With --holdout: non-holdout ranges are also rejected.
    for (offset, seeds, banks) in [
        (0, 20, 1),
        (2_220, 20, 10),
        (2_420, 20, 10),
        (60_200, 20, 1),
    ] {
        assert!(
            check_verify_m4b_seed_range(offset, seeds, banks, true).is_err(),
            "with --holdout must reject non-holdout ({offset}, {seeds}, {banks})"
        );
    }
    // Safe non-holdout banks without --holdout.
    for (offset, seeds, banks) in [
        (0, 20, 1),
        (2_220, 20, 10),
        (2_420, 20, 10),
        (20_900, 20, 5),
        (60_500, 20, 1),
    ] {
        assert!(check_verify_m4b_seed_range(offset, seeds, banks, false).is_ok());
    }
    assert!(check_verify_m4b_seed_range(60_400, 20, 1, false).is_err());
    assert!(check_verify_m4b_seed_range(20_700, 20, 5, false).is_err());
    assert!(check_verify_m4b_seed_range(60_200, 20, 1, false).is_err());
    assert!(check_verify_m4b_seed_range(60_300, 20, 1, false).is_err());
    assert!(check_verify_m4b_seed_range(60_300, 20, 5, true).is_err());
}

#[test]
fn synthetic_m4b_gates_evaluate_stratified_fwer_and_detect_violations() {
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
        .collect();
    let conf_meta = VerifyRunMeta {
        seed_offset: 20_400,
        seeds_per_bank: 20,
        banks: 5,
        threads_used: 1,
        wall_clock_seconds: 0.1,
    };
    let baseline = mock_passing_outcomes(&tasks, 100);
    let rep_ok = evaluate_all_gates_from_outcomes(&tasks, &baseline, mock_controls_ok(), conf_meta);
    assert!(rep_ok.overall_passed);
    assert!(rep_ok.all_passed);
    assert!(rep_ok.enforce_pooled_cp);
    assert_eq!(rep_ok.excluded_cases, 0);
    assert_eq!(rep_ok.gates.len(), 5);
    assert_eq!(rep_ok.g4b3_all_task_publication.len(), 16);
    assert_eq!(rep_ok.g4b4a_fault_stress_isolation.len(), 4);
    assert_eq!(
        rep_ok.g4b4b_clean_h5_scope_boundary.active_clean_h5_cells,
        1
    );
    assert_eq!(rep_ok.g4b4b_clean_h5_scope_boundary.zero_delta_tie_cells, 5);
    let json_val = serde_json::to_value(&rep_ok).unwrap();
    assert_json_strictly_finite_and_no_null(&json_val);
    let json_str = serde_json::to_string(&rep_ok).unwrap();
    assert!(!json_str.contains("NaN") && !json_str.contains("Infinity"));

    // Single-bank fast/smoke (`banks == 1`) sets enforce_pooled_cp = false and passes at 20/20.
    let smoke = mock_passing_outcomes(&tasks, 20);
    let rep_smoke = evaluate_all_gates_from_outcomes(
        &tasks,
        &smoke,
        mock_controls_ok(),
        VerifyRunMeta {
            seed_offset: 0,
            seeds_per_bank: 20,
            banks: 1,
            threads_used: 1,
            wall_clock_seconds: 0.1,
        },
    );
    assert!(!rep_smoke.enforce_pooled_cp);
    assert!(rep_smoke.overall_passed);

    // 1. Guardrail exclusion marks CaseOutcome::Excluded and fails G4B.1 + overall.
    let mut excl = mock_passing_outcomes(&tasks, 100);
    excl[0][0].c.cliff.sprout_blocked_max_nodes = 1;
    excl[0][0].c.guardrail_bound = true;
    let rep_excl = evaluate_all_gates_from_outcomes(&tasks, &excl, mock_controls_ok(), conf_meta);
    assert!(!rep_excl.overall_passed);
    assert!(rep_excl.excluded_cases > 0);
    assert!(!rep_excl.gates[0].passed);

    // 2. Raw overrun fails G4B.1.
    let mut overrun = mock_passing_outcomes(&tasks, 100);
    overrun[0][0].c.raw_total_node_evals = 1_001;
    overrun[0][0].raw_eval_diff_c = 1;
    overrun[0][0].raw_ratio_c = 1.001;
    let rep_over =
        evaluate_all_gates_from_outcomes(&tasks, &overrun, mock_controls_ok(), conf_meta);
    assert!(!rep_over.gates[0].passed);
    assert!(!rep_over.overall_passed);

    // 3. Archive certificate failure fails G4B.2.
    let mut cert_fail = mock_passing_outcomes(&tasks, 100);
    let p6_idx = tasks
        .iter()
        .position(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
        .unwrap();
    cert_fail[p6_idx][0].c.archive_recheck_failed = 1;
    let rep_cert =
        evaluate_all_gates_from_outcomes(&tasks, &cert_fail, mock_controls_ok(), conf_meta);
    assert!(!rep_cert.gates[1].passed);
    assert!(!rep_cert.overall_passed);

    // 4. SP:MV_Periodic:k2:noisy is re-scoped out of G4B.3 positive-H7 gating (DR #66d Ruling 2b):
    // 0/100 promotions passes G4B.3, valid G4B.2-passing promotions also pass G4B.3, while
    // missing SP:Period6_LagRedundancy:k1:noisy still fails G4B.3.
    let mut mv_valid_promo = mock_passing_outcomes(&tasks, 100);
    let mvk2_idx = tasks
        .iter()
        .position(|t| t.id == "SP:MV_Periodic:k2:noisy")
        .unwrap();
    mv_valid_promo[mvk2_idx][0].c = mock_arm(202.0, 900, true);
    let rep_mv_ok =
        evaluate_all_gates_from_outcomes(&tasks, &mv_valid_promo, mock_controls_ok(), conf_meta);
    assert!(rep_mv_ok.gates[2].passed);
    assert!(rep_mv_ok.overall_passed);

    let mut no_p6_noisy = mock_passing_outcomes(&tasks, 100);
    let p6_noisy_idx = tasks
        .iter()
        .position(|t| t.id == "SP:Period6_LagRedundancy:k1:noisy")
        .unwrap();
    for ep in &mut no_p6_noisy[p6_noisy_idx] {
        ep.c = mock_arm(240.0, 900, false);
    }
    let rep_mv =
        evaluate_all_gates_from_outcomes(&tasks, &no_p6_noisy, mock_controls_ok(), conf_meta);
    assert!(!rep_mv.gates[2].passed);
    assert!(!rep_mv.overall_passed);

    // 5. False-positive promotion on Class-(a) specificity cell SP:MV_Lfsr:k2:clean fails G4B.3.
    let mut fp_cls_a = mock_passing_outcomes(&tasks, 100);
    let lfsr_k2_idx = tasks
        .iter()
        .position(|t| t.id == "SP:MV_Lfsr:k2:clean")
        .unwrap();
    fp_cls_a[lfsr_k2_idx][0].c = mock_arm(202.0, 900, true);
    let rep_fp = evaluate_all_gates_from_outcomes(&tasks, &fp_cls_a, mock_controls_ok(), conf_meta);
    assert!(!rep_fp.gates[2].passed);
    assert!(!rep_fp.overall_passed);

    // 6. G4B.4a rejects Noisy task with p05(L_B - L_C) < -1e-9.
    let mut bad_p05 = mock_passing_outcomes(&tasks, 100);
    for ep in bad_p05[mvk2_idx].iter_mut().take(10) {
        ep.c.common_horizons[1].l_total_bits = 245.0;
    }
    let rep_p05 = evaluate_all_gates_from_outcomes(&tasks, &bad_p05, mock_controls_ok(), conf_meta);
    assert!(!rep_p05.gates[3].passed);
    assert!(!rep_p05.overall_passed);

    // 7. G4B.4a rejects fault_stress |L_B - L_C| > 1e-9.
    let mut bad_fault = mock_passing_outcomes(&tasks, 100);
    let cf_idx = tasks
        .iter()
        .position(|t| t.id == "SP:ChannelFault:k1:clean")
        .unwrap();
    bad_fault[cf_idx][0].c.common_horizons[1].l_total_bits = 241.0;
    let rep_fault =
        evaluate_all_gates_from_outcomes(&tasks, &bad_fault, mock_controls_ok(), conf_meta);
    assert!(!rep_fault.gates[3].passed);
    assert!(!rep_fault.overall_passed);

    // 8. G4B.4b rejects non-zero clean error on Arm A even with positive L_A - L_C.
    let mut bad_h5 = mock_passing_outcomes(&tasks, 100);
    for ep in &mut bad_h5[p6_idx] {
        ep.a.common_horizons[1].target_clean_zero_error = false;
    }
    let rep_h5 = evaluate_all_gates_from_outcomes(&tasks, &bad_h5, mock_controls_ok(), conf_meta);
    assert!(!rep_h5.gates[4].passed);
    assert!(!rep_h5.overall_passed);
}

#[test]
fn g4b1_rejects_uncontained_consolidation_excess_over_max_ab() {
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
        .collect();
    let dev_meta = VerifyRunMeta {
        seed_offset: 2_420,
        seeds_per_bank: 20,
        banks: 10,
        threads_used: 1,
        wall_clock_seconds: 0.1,
    };
    let noisy_idx = tasks
        .iter()
        .position(|t| t.id == "SP:Period6_LagRedundancy:k1:noisy")
        .unwrap();
    let mut uncontained = mock_passing_outcomes(&tasks, 200);
    let ep = &mut uncontained[noisy_idx][0];
    ep.a.raw_total_node_evals = 1_000;
    ep.b.raw_total_node_evals = 1_010;
    ep.c.raw_total_node_evals = 1_011;
    ep.raw_ratio_b = 1.010;
    ep.raw_ratio_c = 1.011;
    ep.raw_eval_diff_c = 11;

    let rep = evaluate_all_gates_from_outcomes(&tasks, &uncontained, mock_controls_ok(), dev_meta);
    assert!(
        !rep.gates[0].passed,
        "G4B.1 must fail immediately when raw_C > max(raw_A, raw_B)"
    );
    assert!(!rep.overall_passed);
    let noisy_task = rep.gates[0]
        .stratified
        .noisy
        .as_ref()
        .unwrap()
        .tasks
        .iter()
        .find(|t| t.task_label == "SP:Period6_LagRedundancy:k1:noisy")
        .unwrap();
    assert_eq!(
        noisy_task
            .tail_metrics
            .get("g4b1_consolidation_excess_over_max_ab_max")
            .copied(),
        Some(1.0)
    );
}

#[test]
fn g4b1_accepts_noisy_hindsight_s_a_overrun_when_consolidation_contained() {
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
        .collect();
    let dev_meta = VerifyRunMeta {
        seed_offset: 2_420,
        seeds_per_bank: 20,
        banks: 10,
        threads_used: 1,
        wall_clock_seconds: 0.1,
    };
    let noisy_idx = tasks
        .iter()
        .position(|t| t.id == "SP:Period6_LagRedundancy:k1:noisy")
        .unwrap();
    let mut contained = mock_passing_outcomes(&tasks, 200);
    let ep = &mut contained[noisy_idx][157];
    ep.a.raw_total_node_evals = 319_944;
    ep.b.raw_total_node_evals = 322_996;
    ep.c.raw_total_node_evals = 322_996;
    ep.raw_ratio_b = 322_996.0 / 319_944.0;
    ep.raw_ratio_c = 322_996.0 / 319_944.0;
    ep.raw_eval_diff_c = 3_052;

    let rep = evaluate_all_gates_from_outcomes(&tasks, &contained, mock_controls_ok(), dev_meta);
    assert!(
        rep.gates[0].passed,
        "G4B.1 Noisy must accept 1/200 raw_B == raw_C > raw_A when consolidation excess == 0: {:?}",
        rep.gates[0].failures
    );
    assert!(rep.overall_passed);
    let noisy_task = rep.gates[0]
        .stratified
        .noisy
        .as_ref()
        .unwrap()
        .tasks
        .iter()
        .find(|t| t.task_label == "SP:Period6_LagRedundancy:k1:noisy")
        .unwrap();
    assert_eq!(
        noisy_task
            .tail_metrics
            .get("g4b1_consolidation_excess_over_max_ab_max")
            .copied(),
        Some(0.0)
    );
    assert_eq!(
        noisy_task
            .tail_metrics
            .get("g4b1_raw_overrun_episodes")
            .copied(),
        Some(1.0)
    );
    assert_eq!(
        noisy_task
            .tail_metrics
            .get("g4b1_raw_eval_diff_c_max")
            .copied(),
        Some(3_052.0)
    );
    assert!(
        noisy_task
            .tail_metrics
            .get("g4b1_raw_ratio_c_max")
            .copied()
            .is_some_and(|v| v > 1.0 && v.is_finite())
    );

    // Identical 1/200 overrun on a Clean task must STILL fail Clean exact_mode=true.
    let clean_idx = tasks
        .iter()
        .position(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
        .unwrap();
    let mut clean_overrun = mock_passing_outcomes(&tasks, 200);
    let cep = &mut clean_overrun[clean_idx][0];
    cep.a.raw_total_node_evals = 319_944;
    cep.b.raw_total_node_evals = 322_996;
    cep.c.raw_total_node_evals = 322_996;
    cep.raw_ratio_b = 322_996.0 / 319_944.0;
    cep.raw_ratio_c = 322_996.0 / 319_944.0;
    cep.raw_eval_diff_c = 3_052;
    let rep_clean_fail =
        evaluate_all_gates_from_outcomes(&tasks, &clean_overrun, mock_controls_ok(), dev_meta);
    assert!(
        !rep_clean_fail.gates[0].passed,
        "Clean G4B.1 must remain 1.0 exact even when consolidation_excess == 0"
    );
    assert!(!rep_clean_fail.overall_passed);
}

#[test]
fn g4b4b_dr65_allows_kt_corroboration_growth_and_rejects_non_corrob_drift_or_decrease() {
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == crate::harness::tasks::M4aTaskFamily::Sp)
        .collect();
    let conf_meta = VerifyRunMeta {
        seed_offset: 20_400,
        seeds_per_bank: 20,
        banks: 5,
        threads_used: 1,
        wall_clock_seconds: 0.1,
    };
    let lfsr_idx = tasks
        .iter()
        .position(|t| t.id == "SP:MV_Lfsr:k1:clean")
        .unwrap();

    // 1. Positive: non-gated SP:MV_Lfsr:k1:clean with constant structural+fact savings (+484.909b)
    //    plus monotone KT corroboration savings (+4.327, +4.826, +5.326b) passes and classifies active.
    let mut pos = mock_passing_outcomes(&tasks, 100);
    let corrob = [4.327f64, 4.826f64, 5.326f64];
    for ep in &mut pos[lfsr_idx] {
        for (h_i, &c_sav) in corrob.iter().enumerate() {
            ep.a.common_horizons[h_i].l_corroboration_given_circuit_bits = c_sav;
            ep.a.common_horizons[h_i].l_total_bits = 720.0 + c_sav;
            ep.c.common_horizons[h_i].l_corroboration_given_circuit_bits = 0.0;
            ep.c.common_horizons[h_i].l_total_bits = 235.091;
        }
    }
    let rep_pos = evaluate_all_gates_from_outcomes(&tasks, &pos, mock_controls_ok(), conf_meta);
    assert!(rep_pos.gates[4].passed, "DR #65 positive G4B.4b must pass");
    assert!(
        rep_pos
            .g4b4b_clean_h5_scope_boundary
            .horizon_invariance_verified
    );
    assert_eq!(
        rep_pos.g4b4b_clean_h5_scope_boundary.active_clean_h5_cells,
        2
    );
    assert_eq!(
        rep_pos.g4b4b_clean_h5_scope_boundary.zero_delta_tie_cells,
        4
    );
    let lfsr_cell = rep_pos
        .g4b4b_clean_h5_scope_boundary
        .cells
        .iter()
        .find(|c| c.task_id == "SP:MV_Lfsr:k1:clean")
        .unwrap();
    assert_eq!(lfsr_cell.scope_classification, "active_clean_h5_superior");

    // 2. Negative (h_nc_means drift): non-corroboration delta drifts across horizons -> fails.
    let mut drift_nc = pos.clone();
    for ep in &mut drift_nc[lfsr_idx] {
        ep.c.common_horizons[2].l_total_bits -= 0.01;
    }
    let rep_drift =
        evaluate_all_gates_from_outcomes(&tasks, &drift_nc, mock_controls_ok(), conf_meta);
    assert!(!rep_drift.gates[4].passed);
    assert!(
        !rep_drift
            .g4b4b_clean_h5_scope_boundary
            .horizon_invariance_verified
    );
    assert!(!rep_drift.overall_passed);

    // 3. Negative (h_means decrease): total delta decreases across horizons even with invariant h_nc -> fails.
    let mut dec_tot = pos;
    for ep in &mut dec_tot[lfsr_idx] {
        ep.a.common_horizons[2].l_corroboration_given_circuit_bits = 1.0;
        ep.a.common_horizons[2].l_total_bits = 721.0;
    }
    let rep_dec = evaluate_all_gates_from_outcomes(&tasks, &dec_tot, mock_controls_ok(), conf_meta);
    assert!(!rep_dec.gates[4].passed);
    assert!(
        !rep_dec
            .g4b4b_clean_h5_scope_boundary
            .horizon_invariance_verified
    );
    assert!(!rep_dec.overall_passed);
}
