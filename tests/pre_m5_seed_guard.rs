use std::process::Command;

use arkhe::stats::{
    HOLDOUT_BANKS, PRE_M5_DIAGNOSTIC_RANGES, PreM5DiagnosticOwner,
    check_m4b_exploratory_seed_range, check_m4c_exploratory_seed_range, check_milestone_seed_range,
    check_pre_m5_diagnostic_seed_range, check_study_seed_range,
};

#[test]
fn reservations_reject_unrelated_suites_studies_and_boundary_overlaps() {
    for suite in [
        "verify-m2a",
        "verify-m4c",
        "explore-m4a",
        "census-m4b",
        "m4c_phase1_census",
        "pre-m5-budget-diagnostic",
        "pre-m5-noise-diagnostic",
    ] {
        for holdout in [false, true] {
            for (start, count) in [
                (3_399, 2),
                (3_400, 0),
                (3_499, 1),
                (3_499, 2),
                (3_500, 1),
                (3_519, 1),
                (3_399, 122),
            ] {
                assert!(check_milestone_seed_range(suite, start, count, holdout).is_err());
                assert!(check_study_seed_range(suite, start, count, holdout).is_err());
            }
        }
        if suite == "m4c_phase1_census" {
            assert!(check_milestone_seed_range(suite, 3_399, 1, false).is_err());
        } else {
            assert!(check_milestone_seed_range(suite, 3_399, 1, false).is_ok());
        }
        assert!(check_milestone_seed_range(suite, 3_520, 1, false).is_ok());
        assert!(check_study_seed_range(suite, 3_399, 1, false).is_ok());
        assert!(check_study_seed_range(suite, 3_520, 1, false).is_ok());
        assert!(check_milestone_seed_range(suite, u64::MAX, 2, false).is_err());
        assert!(check_milestone_seed_range(suite, u64::MAX, 1, false).is_ok());
        assert!(check_milestone_seed_range(suite, u64::MAX, 0, false).is_ok());
    }
    for check in [
        check_m4b_exploratory_seed_range,
        check_m4c_exploratory_seed_range,
    ] {
        assert!(check("custom-explorer", 3_399, 2).is_err());
        assert!(check("custom-explorer", 3_519, 1).is_err());
        assert!(check("custom-explorer", 3_520, 1).is_ok());
    }
}

#[test]
fn historic_confirmations_and_overflow_are_closed_for_every_guard() {
    for (start, end) in [(20_000, 20_079), (20_100, 20_699)] {
        for holdout in [false, true] {
            for (offset, count) in [(start - 1, 2), (start, 1), (end, 1)] {
                assert!(check_milestone_seed_range("verify-m4c", offset, count, holdout).is_err());
                assert!(check_study_seed_range("study", offset, count, holdout).is_err());
                for owner in [PreM5DiagnosticOwner::Budget, PreM5DiagnosticOwner::Noise] {
                    assert!(
                        check_pre_m5_diagnostic_seed_range(owner, offset, count, holdout).is_err()
                    );
                }
            }
            assert!(check_milestone_seed_range("verify-m4c", start - 1, 1, holdout).is_ok());
            assert!(check_milestone_seed_range("verify-m4c", end + 1, 1, holdout).is_ok());
        }
    }
    for seeds in [2, 3_402] {
        assert!(check_study_seed_range("study", u64::MAX, seeds, false).is_err());
        assert!(
            check_pre_m5_diagnostic_seed_range(
                PreM5DiagnosticOwner::Budget,
                u64::MAX,
                seeds,
                false
            )
            .is_err()
        );
        assert!(check_m4c_exploratory_seed_range("explorer", u64::MAX, seeds).is_err());
    }
}

#[test]
fn only_dedicated_owners_can_use_their_reservations_and_never_holdouts() {
    for reservation in PRE_M5_DIAGNOSTIC_RANGES {
        let owner = reservation.owner;
        let other = match owner {
            PreM5DiagnosticOwner::Budget => PreM5DiagnosticOwner::Noise,
            PreM5DiagnosticOwner::Noise => PreM5DiagnosticOwner::Budget,
        };
        let count = reservation.end_inclusive - reservation.start + 1;
        assert!(check_pre_m5_diagnostic_seed_range(owner, reservation.start, count, false).is_ok());
        for seed in [reservation.start, reservation.end_inclusive] {
            assert!(check_pre_m5_diagnostic_seed_range(owner, seed, 0, false).is_ok());
            assert!(check_pre_m5_diagnostic_seed_range(other, seed, 1, false).is_err());
            assert!(check_pre_m5_diagnostic_seed_range(owner, seed, 1, true).is_err());
        }
        assert!(
            check_pre_m5_diagnostic_seed_range(other, reservation.start - 1, 2, false).is_err()
        );
        for bank in HOLDOUT_BANKS {
            for holdout in [false, true] {
                assert!(check_pre_m5_diagnostic_seed_range(owner, bank.start, 1, holdout).is_err());
                assert!(
                    check_pre_m5_diagnostic_seed_range(owner, bank.end_inclusive, 1, holdout)
                        .is_err()
                );
            }
        }
    }
    assert!(
        check_pre_m5_diagnostic_seed_range(PreM5DiagnosticOwner::Budget, 3_499, 2, false).is_err()
    );
    assert!(
        check_pre_m5_diagnostic_seed_range(PreM5DiagnosticOwner::Noise, 3_499, 2, false).is_err()
    );
}

#[test]
fn cli_and_study_refuse_reserved_ranges_even_with_holdout() {
    for seed in ["3400", "3500"] {
        for extra in [vec![], vec!["--holdout"], vec!["--study-budget-scale", "2"]] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args(["verify-m2a", "--seed-offset", seed, "--seeds", "1"])
                .args(extra)
                .output()
                .expect("spawn verifier for refusal only");
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("diagnostic reservation"));
        }
    }
}
