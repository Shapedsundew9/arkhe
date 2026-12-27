use super::*;

#[test]
fn m5_reserved_seed_ranges_are_disjoint_from_registered_banks() {
    let existing = HOLDOUT_BANKS
        .iter()
        .chain(M4A_EXPLORATORY_BLOCKED_BANKS)
        .chain(M4B_EXPLORATORY_BLOCKED_BANKS)
        .chain(M4C_EXPLORATORY_BLOCKED_BANKS);
    for reserved in RESERVED_SEED_RANGES {
        for bank in existing.clone() {
            assert!(
                reserved.end_inclusive < bank.start || reserved.start > bank.end_inclusive,
                "{reserved:?} overlaps {bank:?}"
            );
        }
    }
    for (i, a) in RESERVED_SEED_RANGES.iter().enumerate() {
        for b in &RESERVED_SEED_RANGES[i + 1..] {
            assert!(a.end_inclusive < b.start || a.start > b.end_inclusive);
        }
    }
}

#[test]
fn milestone_seed_guard_preserves_closed_banks_zero_seeds_and_overflow_safety() {
    for label in [
        "M1",
        "M2a",
        "M2b",
        "M3",
        "M3_v2",
        "M4a",
        "M4b_Conf_v1",
        "M4b_Conf_v2",
        "M4b_Conf_v3",
        "M4b",
        "M6_Exploratory",
        "M6_Confirmation",
        "M6_Holdout",
        "M7a_Holdout",
    ] {
        let bank = HOLDOUT_BANKS
            .iter()
            .find(|bank| bank.label == label)
            .expect("consumed holdout remains registered");
        assert!(
            !bank.allow_with_flag,
            "{} should remain unconditionally closed",
            bank.label
        );
        assert!(
            check_milestone_seed_range("verify-test", bank.start, 0, true).is_err(),
            "zero-seed range at {} should still span one seed",
            bank.label
        );
    }

    assert!(
        check_milestone_seed_range("verify-test", 10_000, u64::MAX, true).is_err(),
        "a large seed span beginning in a closed bank must not wrap"
    );
}

#[test]
fn retired_m6_exploratory_bank_is_refused_to_every_suite_and_study() {
    for suite in [
        "verify-m2a",
        "verify-m2b",
        "verify-m3",
        "verify-m4a",
        "verify-m4b",
        "verify-m4c",
        "verify-m5",
        "verify-m6",
        "census-m4b",
        "explore-m4a",
        "explore-m4c",
        "explore-m5",
        "explore-m6",
        "study",
    ] {
        for holdout in [false, true] {
            for (offset, count) in [(5_000u64, 1u64), (5_199, 1), (5_000, 200)] {
                assert!(
                    check_milestone_seed_range(suite, offset, count, holdout).is_err(),
                    "{suite} must refuse {offset}..+{count} (holdout={holdout})"
                );
                assert!(check_study_seed_range(suite, offset, count, holdout).is_err());
            }
        }
    }
}

#[test]
fn no_holdout_bank_is_open() {
    let open: Vec<&str> = HOLDOUT_BANKS
        .iter()
        .filter(|bank| bank.allow_with_flag)
        .map(|bank| bank.label)
        .collect();
    assert!(open.is_empty(), "{open:?}");
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, false).is_err());
    assert!(check_milestone_seed_range("verify-m5", 60_400, 100, true).is_err());
    assert!(check_study_seed_range("verify-m6", 60_400, 100, true).is_err());
    assert!(check_study_seed_range("verify-m6", 60_400, 100, false).is_err());
}

#[test]
fn clopper_pearson_exact_boundary_cases() {
    assert_eq!(clopper_pearson_lower_bound(0, 100, 0.99), 0.0);
    let all_pass = clopper_pearson_lower_bound(20, 20, 0.99);
    let expected = 0.01f64.powf(1.0 / 20.0);
    assert!((all_pass - expected).abs() < 1e-9);
}

#[test]
fn clopper_pearson_known_intermediate_quantiles() {
    // For n=100, k=95, 99% one-sided lower bound should be ≈ 0.8697
    let p_l = clopper_pearson_lower_bound(95, 100, 0.99);
    assert!((p_l - 0.8697).abs() < 0.005, "got {p_l}");

    // For n=1000, k=950, 99% one-sided lower bound should be ≈ 0.9318
    let p_l_1000 = clopper_pearson_lower_bound(950, 1000, 0.99);
    assert!((p_l_1000 - 0.9318).abs() < 0.005, "got {p_l_1000}");
}

#[test]
fn chi_squared_known_critical_values() {
    // df = 1: critical value for p = 0.05 is 3.841
    let p1 = chi_squared_p_value(1, 3.84146);
    assert!((p1 - 0.05).abs() < 0.001, "got {p1}");

    // df = 4: critical value for p = 0.05 is 9.488
    let p4 = chi_squared_p_value(4, 9.48773);
    assert!((p4 - 0.05).abs() < 0.001, "got {p4}");

    // df = 9: critical value for p = 0.01 is 21.666
    let p9 = chi_squared_p_value(9, 21.666);
    assert!((p9 - 0.01).abs() < 0.001, "got {p9}");
}

#[test]
fn multi_bank_evaluation_homogeneous_vs_clustered() {
    // 10 banks of 20 seeds, 19/20 in each bank (total 190/200)
    let homogeneous: Vec<BankSample> = (0..10).map(|_| BankSample::new(19, 20)).collect();
    let res_hom = evaluate_multi_bank_gate(&homogeneous, 0.85);
    assert!(res_hom.passed);
    assert!(res_hom.pooled.passes_pooled);
    assert!(res_hom.distribution.passes_homogeneity);
    assert!(res_hom.distribution.p_value > 0.99);

    // Clustered failure: 9 banks at 20/20, 1 bank at 10/20 (total 190/200)
    // Pooled count is identical (190/200), but distribution is severely clustered!
    let mut clustered: Vec<BankSample> = (0..9).map(|_| BankSample::new(20, 20)).collect();
    clustered.push(BankSample::new(10, 20));
    let res_clustered = evaluate_multi_bank_gate(&clustered, 0.85);
    assert!(res_clustered.pooled.passes_pooled);
    assert!(
        !res_clustered.distribution.passes_homogeneity,
        "clustered failures should be rejected by homogeneity test"
    );
    assert!(
        !res_clustered.passed,
        "overall gate must fail when homogeneity is rejected"
    );
}

#[test]
fn binomial_lower_tail_p_value_matches_direct_combinatoric_sums() {
    let direct_cdf = |k: usize, n: usize, p: f64| -> f64 {
        let mut sum = 0.0f64;
        let mut log_binom = 0.0f64;
        let log_p = p.ln();
        let log_q = (1.0 - p).ln();
        for i in 0..=k {
            if i > 0 {
                log_binom += ((n - i + 1) as f64).ln() - (i as f64).ln();
            }
            sum += (log_binom + (i as f64) * log_p + ((n - i) as f64) * log_q).exp();
        }
        sum.clamp(0.0, 1.0)
    };

    let p0_20 = binomial_lower_tail_p_value(0, 20, 0.90);
    assert!(
        (p0_20 - 1e-20).abs() <= 1e-29,
        "expected ~1e-20, got {p0_20:e}"
    );
    for k in [5usize, 13, 17, 19, 20] {
        let got = binomial_lower_tail_p_value(k, 20, 0.90);
        let exp = direct_cdf(k, 20, 0.90);
        let rel = if exp == 0.0 {
            got.abs()
        } else {
            (got - exp).abs() / exp
        };
        assert!(rel < 1e-9, "n=20 k={k}: got={got}, exp={exp}");
    }

    let p0_100 = binomial_lower_tail_p_value(0, 100, 0.90);
    assert!(
        (p0_100 - 1e-100).abs() <= 1e-109,
        "expected ~1e-100, got {p0_100:e}"
    );
    for k in [50usize, 78, 85, 90, 99, 100] {
        let got = binomial_lower_tail_p_value(k, 100, 0.90);
        let exp = direct_cdf(k, 100, 0.90);
        let rel = if exp == 0.0 {
            got.abs()
        } else {
            (got - exp).abs() / exp
        };
        assert!(rel < 1e-9, "n=100 k={k}: got={got}, exp={exp}");
    }
}

#[test]
fn stratified_gate_audit_rejects_concentrated_failure_and_separates_regimes() {
    // 1. Single-bank 20-seed concentrated failure: 9 tasks 20/20, 1 task 0/20 (90% pooled).
    let mut clean_20: Vec<TaskBankInput> = (0..9)
        .map(|i| TaskBankInput {
            task_label: format!("CleanTask{i}"),
            regime: GateRegime::Clean,
            banks: vec![BankSample::new(20, 20)],
            tail_metrics: std::collections::BTreeMap::new(),
        })
        .collect();
    clean_20.push(TaskBankInput {
        task_label: "BrokenCleanTask".to_owned(),
        regime: GateRegime::Clean,
        banks: vec![BankSample::new(0, 20)],
        tail_metrics: std::collections::BTreeMap::new(),
    });
    let audit_20 = evaluate_stratified_gate_audit(
        &clean_20,
        Some(&[BankSample::new(0, 20)]),
        0.90,
        0.90,
        false,
    );
    assert!(!audit_20.passed);
    let clean_s20 = audit_20.clean.as_ref().unwrap();
    assert!(!clean_s20.passed);
    assert_eq!(
        clean_s20.worst_task_label.as_deref(),
        Some("BrokenCleanTask")
    );
    assert!(
        !clean_s20
            .tasks
            .iter()
            .find(|t| t.task_label == "BrokenCleanTask")
            .unwrap()
            .passes_fwer_binomial
    );

    // 2. 5-bank 100-seed concentrated failure in Clean AND Noisy: 9 tasks 100/100, 1 task 0/100.
    for regime in [GateRegime::Clean, GateRegime::Noisy] {
        let mut inputs: Vec<TaskBankInput> = (0..9)
            .map(|i| TaskBankInput {
                task_label: format!("Ok{i}"),
                regime,
                banks: vec![BankSample::new(20, 20); 5],
                tail_metrics: std::collections::BTreeMap::new(),
            })
            .collect();
        inputs.push(TaskBankInput {
            task_label: "Broken100".to_owned(),
            regime,
            banks: vec![BankSample::new(0, 20); 5],
            tail_metrics: std::collections::BTreeMap::new(),
        });
        let audit_100 = evaluate_stratified_gate_audit(
            &inputs,
            (regime == GateRegime::Clean)
                .then(|| vec![BankSample::new(0, 20); 5])
                .as_deref(),
            0.90,
            0.90,
            true,
        );
        assert!(!audit_100.passed);
    }

    // 3. Healthy heterogeneous Noisy tasks: 9 tasks 100/100, 1 hard task 92/100 (across 5 uniform banks) passes.
    let mut noisy_ok: Vec<TaskBankInput> = (0..9)
        .map(|i| TaskBankInput {
            task_label: format!("NoisyEasy{i}"),
            regime: GateRegime::Noisy,
            banks: vec![BankSample::new(20, 20); 5],
            tail_metrics: std::collections::BTreeMap::new(),
        })
        .collect();
    noisy_ok.push(TaskBankInput {
        task_label: "NoisyHard".to_owned(),
        regime: GateRegime::Noisy,
        banks: vec![
            BankSample::new(19, 20),
            BankSample::new(18, 20),
            BankSample::new(19, 20),
            BankSample::new(18, 20),
            BankSample::new(18, 20),
        ],
        tail_metrics: std::collections::BTreeMap::new(),
    });
    let audit_ok = evaluate_stratified_gate_audit(&noisy_ok, None, 0.90, 0.85, true);
    assert!(
        audit_ok.passed,
        "heterogeneous healthy noisy tasks must pass"
    );

    // 4. Per-task bank-clustered failure ([20,20,20,20,10]/20) fails per-task homogeneity despite 90/100 >= 0.85.
    let clustered = vec![TaskBankInput {
        task_label: "BankClustered".to_owned(),
        regime: GateRegime::Noisy,
        banks: vec![
            BankSample::new(20, 20),
            BankSample::new(20, 20),
            BankSample::new(20, 20),
            BankSample::new(20, 20),
            BankSample::new(10, 20),
        ],
        tail_metrics: std::collections::BTreeMap::new(),
    }];
    let audit_clustered = evaluate_stratified_gate_audit(&clustered, None, 0.90, 0.85, true);
    assert!(!audit_clustered.passed);
    assert!(
        !audit_clustered.noisy.as_ref().unwrap().tasks[0]
            .distribution
            .passes_homogeneity
    );
}

#[test]
fn cochran_rare_failure_permutation_fallback_handles_sparse_and_clustered_banks() {
    // Reproduces 983/1000 across 50 banks of 20 seeds (38x20, 9x19, 1x18, 2x17):
    // E_fail = 0.34 < 5.0 triggers conditional permutation (exact tail p >= 0.01).
    let mut banks = Vec::with_capacity(50);
    banks.extend((0..38).map(|_| BankSample::new(20, 20)));
    banks.extend((0..9).map(|_| BankSample::new(19, 20)));
    banks.push(BankSample::new(18, 20));
    banks.extend((0..2).map(|_| BankSample::new(17, 20)));
    let res_rare = evaluate_multi_bank_gate(&banks, 0.85);
    assert!(res_rare.pooled.passes_pooled);
    assert!(
        res_rare.distribution.passes_homogeneity,
        "expected conditional permutation p >= 0.01, got chi2={} p={}",
        res_rare.distribution.chi_squared, res_rare.distribution.p_value
    );
    assert!(res_rare.passed);

    // Truly clustered rare failures: 48x(20/20) + 1x(19/20) + 1x(4/20) = 983/1000.
    let mut clustered_rare = Vec::with_capacity(50);
    clustered_rare.extend((0..48).map(|_| BankSample::new(20, 20)));
    clustered_rare.push(BankSample::new(19, 20));
    clustered_rare.push(BankSample::new(4, 20));
    let res_clustered_rare = evaluate_multi_bank_gate(&clustered_rare, 0.85);
    assert!(
        !res_clustered_rare.distribution.passes_homogeneity,
        "severely clustered rare failures must still fail homogeneity (p={})",
        res_clustered_rare.distribution.p_value
    );
    assert!(!res_clustered_rare.passed);
}

#[test]
fn classify_case_outcome_marks_guardrail_binding_excluded() {
    let guardrail_counters = CliffCountersSummary {
        sprout_blocked_max_nodes: 1,
        ..CliffCountersSummary::default()
    };
    assert_eq!(
        classify_case_outcome(true, &guardrail_counters),
        CaseOutcome::Excluded
    );

    let search_bound_counters = CliffCountersSummary {
        lag_horizon_bound: 2,
        ..CliffCountersSummary::default()
    };
    assert_eq!(
        classify_case_outcome(true, &search_bound_counters),
        CaseOutcome::Passed
    );
    assert_eq!(
        classify_case_outcome(false, &search_bound_counters),
        CaseOutcome::Failed
    );
}

#[test]
fn classify_case_outcome_keeps_budget_and_search_bound_cases() {
    let non_guardrail = CliffCountersSummary {
        sprout_budget_exhausted: 4,
        replay_budget_exhausted: 1,
        eval_cap_exhausted: 1,
        episode_envelope_exhausted: 1,
        surgery_cap_exhausted: 1,
        candidate_list_truncated: 3,
        lag_horizon_bound: 2,
        ring_period_bound: 5,
        ..CliffCountersSummary::default()
    };
    assert!(!non_guardrail.guardrail_bound());
    assert_eq!(
        classify_case_outcome(true, &non_guardrail),
        CaseOutcome::Passed
    );
    assert_eq!(
        classify_case_outcome(false, &non_guardrail),
        CaseOutcome::Failed
    );

    let blocked = CliffCountersSummary {
        sprout_blocked_max_nodes: 1,
        ..non_guardrail
    };
    assert!(blocked.guardrail_bound());
    assert_eq!(classify_case_outcome(true, &blocked), CaseOutcome::Excluded);
    assert_eq!(
        classify_case_outcome(false, &blocked),
        CaseOutcome::Excluded
    );
}

#[test]
fn r3_clean_stratum_rejects_failed_pooled_homogeneity_even_when_conjunction_passes() {
    let inputs: Vec<TaskBankInput> = (0..5)
        .map(|i| TaskBankInput {
            task_label: format!("CleanTask{i}"),
            regime: GateRegime::Clean,
            banks: vec![BankSample::new(199, 200), BankSample::new(195, 200)],
            tail_metrics: std::collections::BTreeMap::from([(
                "max_target_kt_bits".to_owned(),
                0.0,
            )]),
        })
        .collect();
    let conj_banks = [BankSample::new(195, 200), BankSample::new(195, 200)];
    let audit = evaluate_stratified_gate_audit(&inputs, Some(&conj_banks), 0.90, 0.90, true);
    let clean = audit.clean.as_ref().expect("clean stratum present");
    assert!(!clean.pooled_multi_bank.passed);
    assert!(!clean.passed);
    assert!(!audit.passed);
}

#[test]
fn m4b_exploratory_seed_guard_rejects_closed_and_reserved_banks() {
    for blocked in [
        10_000u64, 2_220, 2_300, 2_419, 2_420, 2_500, 2_619, 20_300, 20_350, 20_399, 20_400,
        20_450, 20_499, 20_500, 20_550, 20_599, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
        60_150, 60_199,
    ] {
        assert!(
            check_milestone_seed_range("census-m4b", blocked, 1, false).is_err(),
            "must reject blocked seed {blocked}"
        );
        assert!(
            check_milestone_seed_range("census-m4b", blocked, 0, false).is_err(),
            "must reject 0-span on blocked seed {blocked}"
        );
    }
    // Boundary overlaps from just below
    for (start, len) in [
        (2_215u64, 10),
        (2_415, 10),
        (20_295, 10),
        (20_395, 10),
        (20_495, 10),
        (60_095, 10),
    ] {
        assert!(check_milestone_seed_range("census-m4b", start, len, false).is_err());
    }
    // Safe exploratory banks
    for (start, len) in [
        (0u64, 20),
        (20, 200),
        (2_200, 20),
        (2_620, 20),
        (20_080, 20),
        (60_500, 20),
    ] {
        assert!(
            check_milestone_seed_range("census-m4b", start, len, false).is_ok(),
            "expected safe exploratory range {start}..+{len}"
        );
    }
    // M5 reserved and holdout banks are globally refused for census-m4b.
    for (start, len) in [
        (3_400u64, 20),
        (3_500, 20),
        (4_000, 20),
        (4_200, 20),
        (20_700, 20),
        (60_300, 20),
    ] {
        assert!(check_milestone_seed_range("census-m4b", start, len, false).is_err());
        assert!(check_milestone_seed_range("census-m4b", start, len, true).is_err());
    }
    assert!(check_milestone_seed_range("census-m4b", 60_200, 20, false).is_err());
    assert!(check_milestone_seed_range("census-m4b", 60_200, 20, true).is_err());
    // DR #63 / Phase 5: M4c holdout 60_200..=60_299 and consumed confirmation
    // 20_600..=20_699 are permanently unconditionally closed for every suite.
    assert!(check_milestone_seed_range("verify-m4c", 60_200, 100, false).is_err());
    assert!(check_milestone_seed_range("verify-m4c", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m4c", 60_250, 1, true).is_err());
    assert!(check_milestone_seed_range("verify-m4c", 20_600, 100, false).is_err());
    assert!(check_milestone_seed_range("verify-m4c", 20_600, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m4b", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m4b", 60_200, 20, true).is_err());
    assert!(check_milestone_seed_range("verify-m4a", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m3", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m2b", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m2a", 60_200, 100, true).is_err());
    assert!(check_milestone_seed_range("explore-m4c", 60_200, 100, true).is_err());
    assert!(check_study_seed_range("study-m4c", 60_200, 100, false).is_err());
    assert!(check_study_seed_range("study-m4c", 60_200, 100, true).is_err());
    // DR #53 / DR #54 / DR #56 / Phase 5: M4b holdout 60100..=60199 and consumed confirmation
    // 20300..=20599 are permanently unconditionally closed (`allow_with_flag: false`), and
    // 2420..=2619 remains blocked in exploratory commands.
    assert!(check_seed_range_holdouts("verify-m4b", 60_100, 100, false, HOLDOUT_BANKS).is_err());
    assert!(check_seed_range_holdouts("verify-m4b", 60_100, 100, true, HOLDOUT_BANKS).is_err());
    assert!(check_seed_range_holdouts("verify-m4b", 60_000, 100, true, HOLDOUT_BANKS).is_err());
    assert!(check_seed_range_holdouts("verify-m4b", 20_300, 100, true, HOLDOUT_BANKS).is_err());
    assert!(check_seed_range_holdouts("verify-m4b", 20_400, 100, true, HOLDOUT_BANKS).is_err());
    assert!(check_seed_range_holdouts("verify-m4b", 20_500, 100, true, HOLDOUT_BANKS).is_err());
    // Phase 6 immediate seal: M5_Confirmation (20_700..=20_799) is permanently unconditionally closed.
    assert!(check_milestone_seed_range("verify-m5", 20_700, 100, false).is_err());
    assert!(check_milestone_seed_range("verify-m5", 20_700, 100, true).is_err());
    assert!(check_study_seed_range("verify-m5", 20_700, 100, false).is_err());
    // Phase 7 immediate seal: M5_HOLDOUT (60_300..=60_399) and retired M5_Exploratory (4_000..=4_199)
    // are permanently unconditionally closed for every suite even with --holdout.
    for (start, len) in [(4_000u64, 200), (60_300, 100)] {
        assert!(check_milestone_seed_range("verify-m5", start, len, false).is_err());
        assert!(check_milestone_seed_range("verify-m5", start, len, true).is_err());
        assert!(check_milestone_seed_range("verify-m4c", start, len, true).is_err());
        assert!(check_milestone_seed_range("explore-m5", start, len, true).is_err());
        assert!(check_study_seed_range("verify-m5", start, len, true).is_err());
    }
}

#[test]
fn paired_effect_sign_test_critical_boundary_and_tie_retention() {
    let alpha_clean = 0.01 / 38.0;
    let p68 = sign_test_upper_p_value(68, 100);
    let p67 = sign_test_upper_p_value(67, 100);
    assert!((p68 - 0.000204388).abs() < 1e-6, "p68={p68}");
    assert!(p68 <= alpha_clean);
    assert!(p67 > alpha_clean);

    // 20 wins, 80 ties, 0 losses must NOT pass superiority (ties retained in N).
    let mut pairs = vec![(Some(100), Some(200)); 20];
    pairs.extend(vec![(Some(100), Some(100)); 80]);
    let spec = PairedSuperioritySpec {
        hypothesis_id: "adversarial_ties".to_owned(),
        regime: GateRegime::Clean,
        delta_0: 0.0,
        alpha_fwer: 0.01,
    };
    let res = PairedEffectTest::evaluate_t_lock(&spec, &pairs, 2000);
    assert_eq!(res.n_units, 100);
    assert_eq!((res.wins, res.ties, res.losses), (20, 80, 0));
    assert!(res.sign_test_p_value > 0.99);
    assert!(!res.holm_rejected);
    assert!(!res.passed);
    assert!(res.hl_lcb <= 0.0);
}

#[test]
fn paired_effect_right_censored_t_lock_and_all_none_ties() {
    let (out_win, d_win) = classify_t_lock_pair(Some(128), None, 2000, 0.0);
    assert_eq!(out_win, PairedOutcome::Win);
    assert!((d_win - 1872.0).abs() < 1e-12);

    let (out_loss, d_loss) = classify_t_lock_pair(None, Some(128), 2000, 0.0);
    assert_eq!(out_loss, PairedOutcome::Loss);
    assert!((d_loss + 1872.0).abs() < 1e-12);

    let (out_tie, d_tie) = classify_t_lock_pair(None, None, 2000, 0.0);
    assert_eq!(out_tie, PairedOutcome::Tie);
    assert!((d_tie - 0.0).abs() < 1e-12);

    let spec = PairedSuperioritySpec {
        hypothesis_id: "censored_ctrl".to_owned(),
        regime: GateRegime::Clean,
        delta_0: 0.0,
        alpha_fwer: 0.01 / 38.0,
    };
    let all_win_vs_none = vec![(Some(128), None); 100];
    let res_win = PairedEffectTest::evaluate_t_lock(&spec, &all_win_vs_none, 2000);
    assert_eq!(res_win.wins, 100);
    assert_eq!(res_win.both_never_locked, 0);
    assert!(res_win.hl_lcb.is_finite() && res_win.hl_lcb > 0.0);
    assert!((res_win.lock_rate_diff - 1.0).abs() < 1e-12);
    assert!(res_win.passed);

    let all_none = vec![(None, None); 100];
    let res_none = PairedEffectTest::evaluate_t_lock(&spec, &all_none, 2000);
    assert_eq!((res_none.ties, res_none.both_never_locked), (100, 100));
    assert!(res_none.hl_estimate.is_finite() && res_none.hl_lcb.is_finite());
    assert!((res_none.hl_lcb - 0.0).abs() < 1e-12);
    assert!(!res_none.passed);
}

#[test]
fn wilcoxon_dp_hodges_lehmann_accuracy_monotonicity_and_speed() {
    // Exact N = 4 sanity: max sum = 10, P(W^+ >= 10) = 1/16 = 0.0625.
    let upper4 = wilcoxon_signed_rank_upper_tail(4);
    assert!((upper4[0] - 1.0).abs() < 1e-12);
    assert!((upper4[10] - 0.0625).abs() < 1e-12);
    let small = [10.0, 20.0, 30.0, 40.0];
    let (est4, lcb4) = hodges_lehmann_estimate_and_lcb(&small, 0.07);
    assert!((est4 - 25.0).abs() < 1e-12);
    assert!((lcb4 - 10.0).abs() < 1e-12);

    // All-equal positive deltas and all-zero ties.
    let pos = vec![5.0; 100];
    let (est_pos, lcb_pos) = hodges_lehmann_estimate_and_lcb(&pos, 0.01 / 38.0);
    assert!((est_pos - 5.0).abs() < 1e-12);
    assert!((lcb_pos - 5.0).abs() < 1e-12);

    let zeros = vec![0.0; 100];
    let (est_z, lcb_z) = hodges_lehmann_estimate_and_lcb(&zeros, 0.01 / 38.0);
    assert!((est_z - 0.0).abs() < 1e-12);
    assert!((lcb_z - 0.0).abs() < 1e-12);

    // Empty input remains finite.
    assert_eq!(hodges_lehmann_estimate_and_lcb(&[], 0.01), (0.0, 0.0));

    // Mixed sign deltas + monotonicity in alpha & shift + N=100 latency < 5 ms.
    let mixed: Vec<f64> = (0..100)
        .map(|i| if i < 10 { -3.0 } else { (i as f64) * 0.5 })
        .collect();
    let shifted: Vec<f64> = mixed.iter().map(|&d| d + 2.0).collect();

    let t0 = std::time::Instant::now();
    let (est_m, lcb_strict) = hodges_lehmann_estimate_and_lcb(&mixed, 0.01 / 38.0);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (_, lcb_loose) = hodges_lehmann_estimate_and_lcb(&mixed, 0.05);
    let (est_s, lcb_shifted) = hodges_lehmann_estimate_and_lcb(&shifted, 0.01 / 38.0);
    assert!(lcb_strict.is_finite() && lcb_strict <= lcb_loose && lcb_loose <= est_m);
    assert!((est_s - (est_m + 2.0)).abs() < 1e-12);
    assert!((lcb_shifted - (lcb_strict + 2.0)).abs() < 1e-12);
    assert!(
        elapsed_ms < 5.0,
        "N=100 exact Wilcoxon DP + HL LCB took {elapsed_ms:.3} ms (limit 5 ms)"
    );
}

#[test]
fn holm_bonferroni_step_down_propagates_failure_and_never_pools_strata() {
    let mut clean_results = vec![
        PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: "h1_strong".to_owned(),
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: 0.01 / 3.0,
            },
            &vec![10.0; 100],
        ),
        PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: "h2_fail".to_owned(),
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: 0.01 / 3.0,
            },
            &[vec![10.0; 60], vec![-1.0; 40]].concat(),
        ),
        PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: "h3_blocked".to_owned(),
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: 0.01 / 3.0,
            },
            &[vec![10.0; 62], vec![-1.0; 38]].concat(),
        ),
    ];
    // Force h3 to appear after h2 in p-value order while still checking step-down propagation.
    apply_holm_bonferroni_superiority(&mut clean_results, 0.01);
    assert!(clean_results[0].holm_rejected && clean_results[0].passed);
    assert!(!clean_results[1].holm_rejected && !clean_results[1].passed);
    assert!(!clean_results[2].holm_rejected && !clean_results[2].passed);

    // Clean passes while Noisy fails -> strata remain separate and suite fails.
    let mut sup = vec![
        PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: "clean_ok".to_owned(),
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: 0.01,
            },
            &vec![5.0; 100],
        ),
        PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: "noisy_fail".to_owned(),
                regime: GateRegime::Noisy,
                delta_0: 0.0,
                alpha_fwer: 0.01,
            },
            &[vec![5.0; 50], vec![-5.0; 50]].concat(),
        ),
    ];
    let mut ni = vec![PairedEffectTest::evaluate_non_inferiority(
        "clean_ni",
        GateRegime::Clean,
        &vec![0.0; 100],
        1e-9,
        0.10,
        0.01,
    )];
    let suite = evaluate_paired_effect_suite(0.01, &mut sup, &mut ni);
    assert!(suite.clean.as_ref().is_some_and(|c| c.passed));
    assert!(suite.noisy.as_ref().is_some_and(|n| !n.passed));
    assert!(!suite.passed);
}

#[test]
fn non_inferiority_clopper_pearson_upper_bounds_match_dr67() {
    let alpha_clean = 0.01 / 24.0;
    let cp_f0 = clopper_pearson_upper_bound(0, 100, 1.0 - alpha_clean);
    let cp_f1_m24 = clopper_pearson_upper_bound(1, 100, 1.0 - alpha_clean);
    let cp_f1_m38 = clopper_pearson_upper_bound(1, 100, 1.0 - 0.01 / 38.0);
    let cp_f2_m24 = clopper_pearson_upper_bound(2, 100, 1.0 - alpha_clean);
    assert!((cp_f0 - 0.07493).abs() < 5e-4, "cp_f0={cp_f0}");
    assert!(cp_f0 < 0.10);
    assert!((0.097..0.10).contains(&cp_f1_m24), "cp_f1_m24={cp_f1_m24}");
    assert!(cp_f1_m38 > 0.10, "cp_f1_m38={cp_f1_m38}");
    assert!(cp_f2_m24 > 0.10);

    let alpha_noisy_m20 = 0.01 / 20.0;
    let cp_n3_m20 = clopper_pearson_upper_bound(3, 100, 1.0 - alpha_noisy_m20);
    let cp_n4_m20 = clopper_pearson_upper_bound(4, 100, 1.0 - alpha_noisy_m20);
    let cp_n5_m20 = clopper_pearson_upper_bound(5, 100, 1.0 - alpha_noisy_m20);
    assert!(cp_n3_m20 < 0.15, "cp_n3_m20={cp_n3_m20}");
    assert!(cp_n4_m20 < 0.15, "cp_n4_m20={cp_n4_m20}");
    assert!(cp_n5_m20 > 0.15, "cp_n5_m20={cp_n5_m20}");

    let alpha_noisy_m32 = 0.01 / 32.0;
    let cp_n3_m32 = clopper_pearson_upper_bound(3, 100, 1.0 - alpha_noisy_m32);
    let cp_n4_m32 = clopper_pearson_upper_bound(4, 100, 1.0 - alpha_noisy_m32);
    assert!(cp_n3_m32 < 0.15, "cp_n3_m32={cp_n3_m32}");
    assert!(cp_n4_m32 > 0.15, "cp_n4_m32={cp_n4_m32}");

    let mut noisy_f4: Vec<PairedNonInferiorityResult> = (0..20)
        .map(|i| {
            let mut diffs = vec![0.0; 100];
            for d in diffs.iter_mut().take(4) {
                *d = 0.06;
            }
            PairedEffectTest::evaluate_non_inferiority(
                &format!("n_{i}"),
                GateRegime::Noisy,
                &diffs,
                0.05,
                0.15,
                alpha_noisy_m20,
            )
        })
        .collect();
    apply_holm_bonferroni_non_inferiority(&mut noisy_f4, 0.01);
    assert!(noisy_f4.iter().all(|r| r.passed));

    let mut noisy_f5 = noisy_f4;
    for r in &mut noisy_f5 {
        r.failures = 5;
    }
    apply_holm_bonferroni_non_inferiority(&mut noisy_f5, 0.01);
    assert!(noisy_f5.iter().all(|r| !r.passed));
}

#[test]
fn source_cluster_aggregation_prevents_shared_source_n_inflation() {
    // 100 target episodes sharing only 10 source seeds must aggregate to N_s = 10,
    // which cannot pass the 0.01/38 threshold even at 10/10 wins (2^-10 = 0.0009766 > 0.000263).
    let mut obs = Vec::with_capacity(100);
    for ep in 0..100u64 {
        let source_id = ep % 10;
        obs.push((source_id, Some(100), Some(200)));
    }
    let spec = PairedSuperioritySpec {
        hypothesis_id: "g54_clustered".to_owned(),
        regime: GateRegime::Clean,
        delta_0: 0.0,
        alpha_fwer: 0.01 / 38.0,
    };
    let clustered = evaluate_clustered_t_lock_superiority(&spec, &obs, 2000);
    assert_eq!(clustered.n_units, 10);
    assert_eq!(clustered.wins, 10);
    assert!(!clustered.holm_rejected);
    assert!(!clustered.passed);

    // With 100 independent source seeds (N_s = 100), 100/100 wins passes cleanly.
    let indep_obs: Vec<(u64, Option<usize>, Option<usize>)> =
        (0..100u64).map(|s| (s, Some(100), Some(200))).collect();
    let indep = evaluate_clustered_t_lock_superiority(&spec, &indep_obs, 2000);
    assert_eq!(indep.n_units, 100);
    assert_eq!(indep.wins, 100);
    assert!(indep.passed);
}

#[test]
fn suspension_guard_counters_stay_absent_until_one_summary_has_them() {
    let off = CliffCountersSummary::default();
    let on = CliffCountersSummary {
        lock_guard_short_buffer: Some(3),
        lock_blocked_by_growth_guard: Some(0),
        ..CliffCountersSummary::default()
    };
    let text = serde_json::to_string(&off).expect("serialise");
    assert!(
        !text.contains("lock_guard") && !text.contains("lock_blocked"),
        "{text}"
    );
    let mut sum = off;
    sum.accumulate(&off);
    assert_eq!(sum.lock_guard_short_buffer, None);
    assert_eq!(off.max(&off).lock_blocked_by_growth_guard, None);
    sum.accumulate(&on);
    sum.accumulate(&on);
    assert_eq!(sum.lock_guard_short_buffer, Some(6));
    assert_eq!(sum.lock_blocked_by_growth_guard, Some(0));
    assert_eq!(off.max(&on).lock_guard_short_buffer, Some(3));
}
