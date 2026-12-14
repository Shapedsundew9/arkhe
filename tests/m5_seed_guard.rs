use std::process::Command;

use arkhe::stats::{
    HOLDOUT_BANKS, RESERVED_SEED_RANGES, check_m4b_exploratory_seed_range,
    check_m4c_exploratory_seed_range, check_milestone_seed_range, check_study_seed_range,
};

#[test]
fn closed_pre_m5_banks_reject_every_entry_point_and_boundary() {
    for (label, start, end) in [
        ("PreM5_Budget", 3_400u64, 3_499u64),
        ("PreM5_Noise", 3_500, 3_519),
        ("M5_Confirmation", 20_700, 20_799),
    ] {
        let spec = HOLDOUT_BANKS
            .iter()
            .find(|bank| bank.label == label)
            .expect("closed/reserved holdout bank must be registered in HOLDOUT_BANKS");
        assert_eq!((spec.start, spec.end_inclusive), (start, end));
        assert!(!spec.allow_with_flag);

        for suite in [
            "verify-m2a",
            "verify-m2b",
            "verify-m3",
            "verify-m4a",
            "verify-m4b",
            "verify-m4c",
            "verify-m5",
            "explore-m4a",
            "census-m4b",
            "explore-m4c",
            "explore-m5",
        ] {
            for holdout in [false, true] {
                for (offset, count) in [(start - 1, 2), (start, 0), (start, 1), (end, 1), (end, 2)]
                {
                    assert!(
                        check_milestone_seed_range(suite, offset, count, holdout).is_err(),
                        "{suite} must refuse {offset}..+{count} (holdout={holdout}) overlapping {label}"
                    );
                    assert!(
                        check_study_seed_range(suite, offset, count, holdout).is_err(),
                        "study({suite}) must refuse {offset}..+{count} (holdout={holdout}) overlapping {label}"
                    );
                }
            }
        }

        for check in [
            check_m4b_exploratory_seed_range,
            check_m4c_exploratory_seed_range,
        ] {
            assert!(check("custom-explorer", start - 1, 2).is_err());
            assert!(check("custom-explorer", start, 1).is_err());
            assert!(check("custom-explorer", end, 1).is_err());
        }
    }
    // Disjoint neighbours outside the closed ranges remain open.
    assert!(check_milestone_seed_range("verify-m4c", 3_399, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m4c", 3_520, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m5", 60_400, 1, false).is_ok());
    assert!(check_m4b_exploratory_seed_range("custom-explorer", 3_520, 1).is_ok());
    assert!(check_m4c_exploratory_seed_range("custom-explorer", 60_400, 1).is_ok());
}

#[test]
fn m5_holdout_is_open_strictly_for_verify_m5_with_holdout_flag() {
    let (label, start, end) = ("M5", 60_300u64, 60_399u64);
    let spec = HOLDOUT_BANKS
        .iter()
        .find(|bank| bank.label == label)
        .expect("M5 holdout bank must be registered in HOLDOUT_BANKS");
    assert_eq!((spec.start, spec.end_inclusive), (start, end));
    assert!(spec.allow_with_flag);

    // Accepted ONLY by verify-m5 with allow_holdout == true.
    assert!(check_milestone_seed_range("verify-m5", start, 100, true).is_ok());
    assert!(check_milestone_seed_range("verify-m5", start, 1, true).is_ok());
    assert!(check_milestone_seed_range("verify-m5", end, 1, true).is_ok());
    assert!(check_milestone_seed_range("verify-m5", start, 0, true).is_ok());
    // Refused by verify-m5 without --holdout, and refused when crossing closed M4c (60_299).
    for (offset, count) in [(start - 1, 2), (start, 0), (start, 1), (end, 1), (end, 2)] {
        assert!(check_milestone_seed_range("verify-m5", offset, count, false).is_err());
        assert!(check_study_seed_range("verify-m5", offset, count, false).is_err());
        assert!(check_study_seed_range("verify-m5", offset, count, true).is_err());
    }
    assert!(check_milestone_seed_range("verify-m5", start - 1, 2, true).is_err());

    // Refused unconditionally by every other suite regardless of allow_holdout.
    for suite in [
        "verify-m2a",
        "verify-m2b",
        "verify-m3",
        "verify-m4a",
        "verify-m4b",
        "verify-m4c",
        "explore-m4a",
        "census-m4b",
        "explore-m4c",
        "explore-m5",
    ] {
        for holdout in [false, true] {
            for (offset, count) in [(start - 1, 2), (start, 0), (start, 1), (end, 1), (end, 2)] {
                assert!(
                    check_milestone_seed_range(suite, offset, count, holdout).is_err(),
                    "{suite} must refuse {offset}..+{count} (holdout={holdout}) overlapping M5"
                );
                assert!(
                    check_study_seed_range(suite, offset, count, holdout).is_err(),
                    "study({suite}) must refuse {offset}..+{count} (holdout={holdout}) overlapping M5"
                );
            }
        }
    }

    for check in [
        check_m4b_exploratory_seed_range,
        check_m4c_exploratory_seed_range,
    ] {
        assert!(check("custom-explorer", start - 1, 2).is_err());
        assert!(check("custom-explorer", start, 1).is_err());
        assert!(check("custom-explorer", end, 1).is_err());
    }
}

#[test]
fn m5_reserved_ranges_are_strictly_owner_scoped_and_non_holdout() {
    let expected = [
        ("explore-m5", 4_000u64, 4_199u64),
        ("verify-m5", 4_200, 4_399),
    ];
    assert_eq!(RESERVED_SEED_RANGES.len(), expected.len());
    for (owner, start, end) in expected {
        let spec = RESERVED_SEED_RANGES
            .iter()
            .find(|r| r.start == start && r.end_inclusive == end)
            .expect("M5 reservation must be registered");
        assert_eq!(spec.owner, owner);

        let span = end - start + 1;
        // Strict owner succeeds without --holdout.
        assert!(check_milestone_seed_range(owner, start, span, false).is_ok());
        assert!(check_milestone_seed_range(owner, start, 1, false).is_ok());
        assert!(check_milestone_seed_range(owner, end, 1, false).is_ok());
        assert!(check_milestone_seed_range(owner, start, 0, false).is_ok());
        // Strict owner refuses --holdout on non-holdout reserved ranges.
        assert!(check_milestone_seed_range(owner, start, 1, true).is_err());
        assert!(check_milestone_seed_range(owner, end, 1, true).is_err());
        // Study overrides never touch reserved ranges, even under the owner's suite_id.
        assert!(check_study_seed_range(owner, start, 1, false).is_err());
        assert!(check_study_seed_range(owner, start, 1, true).is_err());

        // Cross-owner and unrelated suites fail (including boundary overlaps).
        for other in [
            "verify-m2a",
            "verify-m2b",
            "verify-m3",
            "verify-m4a",
            "verify-m4b",
            "verify-m4c",
            "census-m4b",
            "explore-m4a",
            "explore-m4c",
            if owner == "explore-m5" {
                "verify-m5"
            } else {
                "explore-m5"
            },
        ] {
            for holdout in [false, true] {
                for (offset, count) in [(start - 1, 2), (start, 0), (start, 1), (end, 1), (end, 2)]
                {
                    assert!(
                        check_milestone_seed_range(other, offset, count, holdout).is_err(),
                        "{other} must not access {owner} range {start}..={end} at {offset}..+{count}"
                    );
                }
            }
            assert!(check_study_seed_range(other, start, 1, false).is_err());
        }

        for check in [
            check_m4b_exploratory_seed_range,
            check_m4c_exploratory_seed_range,
        ] {
            assert!(check(owner, start, 1).is_err());
            assert!(check("study-runner", start - 1, 2).is_err());
            assert!(check("study-runner", end, 1).is_err());
        }
    }

    // Boundary between explore-m5 (4000..=4199) and verify-m5 (4200..=4399).
    assert!(check_milestone_seed_range("explore-m5", 4_199, 2, false).is_err());
    assert!(check_milestone_seed_range("verify-m5", 4_199, 2, false).is_err());
    assert!(check_milestone_seed_range("explore-m5", 3_999, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m5", 4_400, 1, false).is_ok());
}

#[test]
fn overflow_guards_and_cli_refusals_cover_m5_and_closed_ranges() {
    for suite in [
        "verify-m2a",
        "verify-m4c",
        "verify-m5",
        "explore-m4a",
        "explore-m5",
        "census-m4b",
    ] {
        for seeds in [2u64, 4_002, u64::MAX] {
            assert!(check_milestone_seed_range(suite, u64::MAX, seeds, false).is_err());
            assert!(check_milestone_seed_range(suite, u64::MAX, seeds, true).is_err());
            assert!(check_study_seed_range(suite, u64::MAX, seeds, false).is_err());
        }
        assert!(check_milestone_seed_range(suite, u64::MAX, 1, false).is_ok());
        assert!(check_milestone_seed_range(suite, u64::MAX, 0, false).is_ok());
    }

    for seed in ["3400", "3500", "4000", "4200", "20700", "60300"] {
        for extra in [vec![], vec!["--holdout"], vec!["--study-budget-scale", "2"]] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args(["verify-m2a", "--seed-offset", seed, "--seeds", "1"])
                .args(extra)
                .output()
                .expect("spawn verifier for refusal only");
            assert!(
                !output.status.success(),
                "verify-m2a must refuse seed {seed}"
            );
        }
    }
}
