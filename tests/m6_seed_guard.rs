//! Phase 0b: global, owner-scoped M6 seed protection (reserved banks and the M6 holdout).

use arkhe::stats::{
    HOLDOUT_BANKS, RESERVED_SEED_RANGES, check_m4b_exploratory_seed_range,
    check_m4c_exploratory_seed_range, check_milestone_seed_range, check_study_seed_range,
};
use arkhe::verify_m6::check_verify_m6_seed_range;

const SUITES: [&str; 12] = [
    "verify-m2a",
    "verify-m2b",
    "verify-m3",
    "verify-m4a",
    "verify-m4b",
    "verify-m4c",
    "verify-m5",
    "census-m4b",
    "explore-m4a",
    "explore-m4c",
    "explore-m5",
    "custom-explorer",
];

/// (label, owner, start, end_inclusive)
const M6_RANGES: [(&str, &str, u64, u64); 2] = [
    ("M6_Exploratory", "explore-m6", 5_000, 5_199),
    ("M6_LockedDev", "verify-m6", 5_200, 5_399),
];

#[test]
fn m6_reservations_are_registered_with_expected_owners() {
    for (label, owner, start, end) in M6_RANGES {
        let spec = RESERVED_SEED_RANGES
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("{label} must be registered"));
        assert_eq!(spec.owner, owner);
        assert_eq!((spec.start, spec.end_inclusive), (start, end));
    }
}

#[test]
fn m6_holdout_is_registered_and_sealed() {
    let spec = HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M6_Holdout")
        .expect("M6_Holdout must be registered");
    assert_eq!((spec.start, spec.end_inclusive), (60_400, 60_499));
    assert!(!spec.allow_with_flag);
    for needle in ["DR #71", "closed"] {
        assert!(spec.status_note.contains(needle), "{needle}");
    }
}

#[test]
fn owner_isolation_between_explore_m6_and_verify_m6() {
    // explore-m6 owns 5_000..=5_199 only.
    for seed in [5_000u64, 5_100, 5_199] {
        assert!(check_milestone_seed_range("explore-m6", seed, 1, false).is_ok());
        assert!(check_milestone_seed_range("verify-m6", seed, 1, false).is_err());
    }
    for seed in [5_200u64, 5_399, 20_800, 20_899] {
        assert!(check_milestone_seed_range("explore-m6", seed, 1, false).is_err());
    }
    // verify-m6 owns 5_200..=5_399 only; the sealed confirmation bank is closed to it.
    for seed in [5_200u64, 5_300, 5_399] {
        assert!(check_milestone_seed_range("verify-m6", seed, 1, false).is_ok());
    }
    assert!(check_milestone_seed_range("verify-m6", 5_000, 200, false).is_err());
    assert!(check_milestone_seed_range("explore-m6", 5_000, 200, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 5_200, 200, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 20_800, 100, false).is_err());
    // A range straddling the owner boundary is refused for either owner.
    assert!(check_milestone_seed_range("explore-m6", 5_150, 100, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 5_150, 100, false).is_err());
}

#[test]
fn m6_ranges_are_closed_to_every_other_suite_and_study_at_every_boundary() {
    for (label, _owner, start, end) in M6_RANGES {
        for suite in SUITES {
            for holdout in [false, true] {
                for (offset, count) in [(start - 1, 2), (start, 1), (end, 1), (end, 2), (start, 0)]
                {
                    assert!(
                        check_milestone_seed_range(suite, offset, count, holdout).is_err(),
                        "{suite} must not access {label} at {offset}..+{count} (holdout={holdout})"
                    );
                }
            }
            assert!(check_study_seed_range(suite, start, 1, false).is_err());
            assert!(check_study_seed_range(suite, end, 1, false).is_err());
        }
    }
}

#[test]
fn owner_boundaries_start_minus_one_start_end_and_end_plus_one() {
    // 5_000..=5_199 (explore-m6): 4_999 free, 5_200 is verify-m6's.
    assert!(check_milestone_seed_range("explore-m6", 4_999, 1, false).is_ok());
    assert!(check_milestone_seed_range("explore-m6", 4_999, 2, false).is_ok());
    assert!(check_milestone_seed_range("explore-m6", 5_000, 1, false).is_ok());
    assert!(check_milestone_seed_range("explore-m6", 5_199, 1, false).is_ok());
    assert!(check_milestone_seed_range("explore-m6", 5_199, 2, false).is_err());
    assert!(check_milestone_seed_range("explore-m6", 5_200, 1, false).is_err());
    // 5_200..=5_399 (verify-m6): 5_199 belongs to explore-m6, 5_400 free.
    assert!(check_milestone_seed_range("verify-m6", 5_199, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 5_199, 2, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 5_200, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 5_399, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 5_399, 2, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 5_400, 1, false).is_ok());
    // 20_800..=20_899 (sealed): 20_799 is the closed M4b bank, 20_900 free.
    assert!(check_milestone_seed_range("verify-m6", 20_799, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 20_800, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 20_899, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 20_899, 2, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 20_900, 1, false).is_ok());
    // The first seed past each range is free for unrelated suites.
    for suite in SUITES {
        assert!(check_milestone_seed_range(suite, 5_400, 1, false).is_ok());
        assert!(check_milestone_seed_range(suite, 20_900, 1, false).is_ok());
    }
}

#[test]
fn offsets_near_u64_max_overflow_and_are_refused() {
    for suite in ["verify-m6", "explore-m6", "verify-m5", "census-m4b"] {
        assert!(check_milestone_seed_range(suite, u64::MAX, 2, false).is_err());
        assert!(check_milestone_seed_range(suite, u64::MAX - 1, 3, false).is_err());
        assert!(check_milestone_seed_range(suite, 1, u64::MAX, false).is_err());
    }
    assert!(check_study_seed_range("study", u64::MAX, 2, false).is_err());
    assert!(check_study_seed_range("study", u64::MAX - 1, 3, false).is_err());
}

#[test]
fn holdout_flag_is_refused_on_every_m6_range_and_the_m6_holdout() {
    assert!(check_milestone_seed_range("explore-m6", 0, 1, true).is_err());
    assert!(check_milestone_seed_range("explore-m6", 5_000, 1, true).is_err());
    let error = check_milestone_seed_range("explore-m6", 5_100, 1, true).unwrap_err();
    assert!(error.contains("--holdout"), "{error}");
    for (_label, owner, start, end) in M6_RANGES {
        for seed in [start, end] {
            assert!(check_milestone_seed_range(owner, seed, 1, true).is_err());
            assert!(check_study_seed_range(owner, seed, 1, true).is_err());
            for suite in SUITES {
                assert!(check_milestone_seed_range(suite, seed, 1, true).is_err());
            }
        }
    }
    for suite in SUITES.into_iter().chain(["explore-m6", "study"]) {
        for allow in [false, true] {
            for (seed, count) in [
                (60_400u64, 1),
                (60_450, 1),
                (60_499, 1),
                (60_400, 100),
                (60_399, 2),
                (60_499, 2),
            ] {
                assert!(
                    check_milestone_seed_range(suite, seed, count, allow).is_err(),
                    "{suite} must refuse M6_Holdout {seed}..+{count} (allow={allow})"
                );
                assert!(check_study_seed_range(suite, seed, count, allow).is_err());
            }
        }
    }
    for allow in [false, true] {
        assert!(check_study_seed_range("verify-m6", 60_400, 100, allow).is_err());
    }
    for suite in ["verify-m6", "verify-m5", "census-m4b"] {
        assert!(check_milestone_seed_range(suite, 60_500, 1, false).is_ok());
    }
}

#[test]
fn verify_m6_refuses_the_sealed_holdout_whole_and_in_part() {
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, false).is_err());
    // Partial, shifted and longer ranges.
    for (offset, count) in [
        (60_400u64, 0),
        (60_400, 1),
        (60_400, 20),
        (60_400, 99),
        (60_401, 99),
        (60_401, 100),
        (60_399, 100),
        (60_399, 101),
        (60_400, 101),
        (60_400, 200),
        (60_499, 1),
    ] {
        for allow in [false, true] {
            assert!(
                check_milestone_seed_range("verify-m6", offset, count, allow).is_err(),
                "{offset}..+{count} (allow={allow})"
            );
        }
    }
}

#[test]
fn verify_m6_guard_refuses_the_sealed_holdout_in_every_shape() {
    assert!(check_verify_m6_seed_range(60_400, 20, 5, true).is_err());
    assert!(check_verify_m6_seed_range(60_400, 20, 5, false).is_err());
    for (seeds, banks) in [
        (100, 1),
        (1, 100),
        (50, 2),
        (2, 50),
        (25, 4),
        (4, 25),
        (10, 10),
        (5, 20),
        (20, 4),
        (20, 6),
        (0, 5),
        (20, 0),
        (usize::MAX, 2),
    ] {
        assert!(
            check_verify_m6_seed_range(60_400, seeds, banks, true).is_err(),
            "{seeds} x {banks} must be refused"
        );
    }
    for offset in [60_399u64, 60_401] {
        assert!(check_verify_m6_seed_range(offset, 20, 5, true).is_err());
    }
}

#[test]
fn verify_m6_holdout_flag_is_refused_on_every_bank() {
    // Development (5_200..=5_399) and the sealed bank (20_800..=20_899) refuse --holdout.
    for offset in [5_200u64, 5_300, 5_399, 20_800, 20_899] {
        assert!(check_verify_m6_seed_range(offset, 1, 1, true).is_err());
        assert!(check_verify_m6_seed_range(offset, 20, 5, true).is_err());
    }
    assert!(check_verify_m6_seed_range(0, 20, 5, true).is_err());
    assert!(check_verify_m6_seed_range(0, 20, 1, false).is_ok());
    // Every holdout bank stays closed.
    for spec in HOLDOUT_BANKS {
        assert!(!spec.allow_with_flag, "{}", spec.label);
        for (offset, count) in [(spec.start, 1), (spec.end_inclusive, 1), (spec.start, 100)] {
            assert!(
                check_milestone_seed_range("verify-m6", offset, count, true).is_err(),
                "{} must stay closed",
                spec.label
            );
        }
        assert!(check_verify_m6_seed_range(spec.start, 20, 5, true).is_err());
    }
}

#[test]
fn verify_m5_holdout_flag_no_longer_opens_any_bank() {
    for seed in [60_400u64, 60_499, 60_300] {
        assert!(check_milestone_seed_range("verify-m5", seed, 1, true).is_err());
    }
    assert!(check_milestone_seed_range("verify-m5", 4_200, 1, false).is_ok());
    assert!(check_milestone_seed_range("verify-m5", 4_200, 1, true).is_err());
}

#[test]
fn m6_confirmation_is_refused_with_and_without_the_holdout_flag() {
    let bank = [(20_800u64, 1u64), (20_850, 1), (20_899, 1), (20_800, 100)];
    for suite in SUITES.into_iter().chain(["verify-m6", "explore-m6"]) {
        for allow in [false, true] {
            for (offset, count) in bank {
                assert!(
                    check_milestone_seed_range(suite, offset, count, allow).is_err(),
                    "{suite} must refuse {offset}..+{count} (allow={allow})"
                );
                assert!(check_study_seed_range(suite, offset, count, allow).is_err());
            }
        }
    }
    for check in [
        check_m4b_exploratory_seed_range,
        check_m4c_exploratory_seed_range,
    ] {
        for (offset, count) in [(20_800, 1), (20_899, 1), (20_799, 2)] {
            assert!(
                check("custom-explorer", offset, count).is_err(),
                "exploratory guard must refuse {offset}..+{count}"
            );
        }
    }
}

#[test]
fn m6_holdout_is_refused_with_and_without_the_holdout_flag() {
    let bank = [(60_400u64, 1u64), (60_450, 1), (60_499, 1), (60_400, 100)];
    for suite in SUITES.into_iter().chain(["verify-m6", "explore-m6"]) {
        for allow in [false, true] {
            for (offset, count) in bank {
                assert!(
                    check_milestone_seed_range(suite, offset, count, allow).is_err(),
                    "{suite} must refuse {offset}..+{count} (allow={allow})"
                );
                assert!(check_study_seed_range(suite, offset, count, allow).is_err());
            }
        }
        assert!(check_milestone_seed_range(suite, 60_500, 1, false).is_ok());
        assert!(check_study_seed_range(suite, 60_500, 1, false).is_ok());
    }
    for check in [
        check_m4b_exploratory_seed_range,
        check_m4c_exploratory_seed_range,
    ] {
        for (offset, count) in [(60_400, 1), (60_499, 1), (60_399, 2)] {
            assert!(
                check("custom-explorer", offset, count).is_err(),
                "exploratory guard must refuse {offset}..+{count}"
            );
        }
        assert!(check("custom-explorer", 60_500, 1).is_ok());
    }
}

#[test]
fn no_holdout_bank_is_open_and_no_reservation_changed() {
    let reserved: Vec<_> = RESERVED_SEED_RANGES
        .iter()
        .map(|r| (r.label, r.owner, r.start, r.end_inclusive))
        .collect();
    assert_eq!(
        reserved,
        [
            ("M5_LockedDev", "verify-m5", 4_200, 4_399),
            ("M6_Exploratory", "explore-m6", 5_000, 5_199),
            ("M6_LockedDev", "verify-m6", 5_200, 5_399),
        ]
    );
    assert!(check_milestone_seed_range("verify-m6", 5_200, 200, false).is_ok());
    assert!(check_milestone_seed_range("verify-m6", 20_799, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m6", 20_900, 1, false).is_ok());

    let holdout = HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M6_Holdout")
        .expect("M6_Holdout must be registered");
    assert_eq!((holdout.start, holdout.end_inclusive), (60_400, 60_499));
    let open: Vec<&str> = HOLDOUT_BANKS
        .iter()
        .filter(|b| b.allow_with_flag)
        .map(|b| b.label)
        .collect();
    assert!(open.is_empty(), "{open:?}");
}
