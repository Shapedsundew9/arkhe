use super::gates_core::*;
use super::gates_robustness::*;
use super::*;

#[test]
fn holdout_guards_reject_m1_m2a_m2b_and_m3_ranges() {
    for blocked in [10_000u32, 30_000, 40_000, 50_000, 50_100, 60_000, 60_050] {
        assert!(
            check_milestone_seed_range("verify-m2b", u64::from(blocked), u64::from(20u32), false)
                .is_err()
        );
        assert!(
            check_milestone_seed_range("verify-m2b", u64::from(blocked), u64::from(20u32), true)
                .is_err()
        );
        assert!(
            check_milestone_seed_range(
                "verify-m2b",
                u64::from(blocked - 5),
                u64::from(10u32),
                true
            )
            .is_err()
        );
    }
    assert!(
        check_milestone_seed_range("verify-m2b", u64::from(39_990u32), u64::from(20u32), false)
            .is_err()
    );
    assert!(
        check_milestone_seed_range("verify-m2b", u64::from(40_000u32), u64::from(20u32), true)
            .is_err()
    );

    for safe in [
        0u32, 9_980, 10_020, 20_080, 29_980, 30_020, 39_980, 40_020, 49_980, 50_020, 50_200,
        59_980, 60_400,
    ] {
        assert!(
            check_milestone_seed_range("verify-m2b", u64::from(safe), u64::from(20u32), false)
                .is_ok(),
            "expected safe seed range at {safe}"
        );
    }
    assert!(check_milestone_seed_range("verify-m2b", 60_200, 20, true).is_err());
    assert!(check_milestone_seed_range("verify-m2b", 60_300, 20, false).is_err());
    assert!(check_milestone_seed_range("verify-m2b", 60_300, 20, true).is_err());
}

#[test]
fn g2b2_stratified_audit_rejects_concentrated_zero_task() {
    let mut agg = GateTally::default();
    let cliff = CliffCountersSummary::default();
    for seed in 0..20 {
        let mut per_seed = GateTally::default();
        for ti in 0..9 {
            per_seed.record(format!("G2B.2:Task{ti}:seed={seed}"), true, &cliff, None);
        }
        per_seed.record(
            format!("G2B.2:MV_AddEqz_k2_Comb:seed={seed}"),
            false,
            &cliff,
            Some("0 comps".to_owned()),
        );
        agg.merge_seed(per_seed);
    }
    let report = agg.into_report("G2B.2", G2B2_TARGET_RATE, true, None);
    assert!(
        !report.passed,
        "G2B.2 must fail when one task fails 0/20 despite 180/200 pooled"
    );
    assert!(!report.stratified.passed);
}

#[test]
fn g2b1a_epistemic_mdl_conservation_and_starvation_single_seed() {
    let mut max_err = 0.0f64;
    check_epistemic_mdl_for_seed(0, &mut max_err).expect("epistemic MDL conservation");
    assert!(max_err <= G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL);
    let mut max_starved_energy = 0.0f64;
    check_comparator_starvation_for_seed(0, &mut max_starved_energy)
        .expect("comparator starvation calibrated");
}

#[test]
fn g2b3_loopback_consistency_and_falsification_single_seed() {
    let tally = evaluate_g2b3_seed(0, 1_200, 300);
    let report = tally.into_report("G2B.3", G2B3_TARGET_RATE, true, None);
    assert!(
        report.passed,
        "G2B.3 single seed failures: {:?}",
        report.failures
    );
}

#[test]
fn g2b5_fault_recovery_paired_advantage_single_seed() {
    let res = evaluate_g2b5_seed(11, DEFAULT_M2B_HORIZON, DEFAULT_M2B_WARMUP);
    let adv = res.advantage_sum / (res.pair_count as f64);
    let report = res.tally.into_report("G2B.5", G2B5_TARGET_RATE, true, None);
    assert!(report.passed, "G2B.5 failures: {:?}", report.failures);
    assert!(adv >= G2B5_POST_FAULT_KT_ADVANTAGE_MIN, "adv={adv}");
}
