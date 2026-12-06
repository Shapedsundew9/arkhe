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
        (60_400, 20),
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
}
