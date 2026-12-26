//! M7a seed registrations (plan §5): owner-scoped reservations and a sealed holdout.

use arkhe::stats::{
    HOLDOUT_BANKS, RESERVED_SEED_RANGES, check_m4b_exploratory_seed_range,
    check_m4c_exploratory_seed_range, check_milestone_seed_range, check_study_seed_range,
};

/// (label, owner, start, end_inclusive)
const RESERVED: [(&str, &str, u64, u64); 3] = [
    ("M7a_Exploratory", "explore-m7", 6_000, 6_199),
    ("M7a_LockedDev", "verify-m7a", 6_200, 6_299),
    ("M7a_Confirmation", "verify-m7a", 21_000, 21_099),
];

const OTHERS: [&str; 6] = [
    "verify-m4a",
    "verify-m5",
    "verify-m6",
    "explore-m5",
    "explore-m6",
    "custom-explorer",
];

#[test]
fn m7a_ranges_are_owner_scoped() {
    for (label, owner, start, end) in RESERVED {
        let spec = RESERVED_SEED_RANGES
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("{label} must be registered"));
        assert_eq!(
            (spec.owner, spec.start, spec.end_inclusive),
            (owner, start, end)
        );

        let span = end - start + 1;
        assert!(check_milestone_seed_range(owner, start, span, false).is_ok());
        assert!(check_milestone_seed_range(owner, end, 1, false).is_ok());
        assert!(check_milestone_seed_range(owner, start, 1, true).is_err());
        assert!(check_study_seed_range(owner, start, 1, false).is_err());
        for other in OTHERS {
            for (offset, count) in [(start, 1), (end, 1), (start - 1, 2)] {
                assert!(check_milestone_seed_range(other, offset, count, false).is_err());
                assert!(check_study_seed_range(other, offset, count, false).is_err());
            }
        }
        for check in [
            check_m4b_exploratory_seed_range,
            check_m4c_exploratory_seed_range,
        ] {
            assert!(check("custom-explorer", start, 1).is_err());
        }
    }
    assert!(check_milestone_seed_range("explore-m7", 6_200, 1, false).is_err());
    assert!(check_milestone_seed_range("verify-m7a", 6_000, 1, false).is_err());
}

#[test]
fn m7a_holdout_is_refused_to_every_command() {
    let spec = HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M7a_Holdout")
        .expect("M7a_Holdout must be registered");
    assert_eq!((spec.start, spec.end_inclusive), (60_600, 60_699));
    assert!(!spec.allow_with_flag);
    assert!(spec.status_note.contains("S3"));
    for suite in OTHERS.into_iter().chain(["explore-m7", "verify-m7a"]) {
        for allow in [false, true] {
            for (offset, count) in [(60_600, 1), (60_699, 1), (60_599, 2)] {
                assert!(check_milestone_seed_range(suite, offset, count, allow).is_err());
                assert!(check_study_seed_range(suite, offset, count, allow).is_err());
            }
        }
    }
}

#[test]
fn smoke_seeds_need_no_reservation() {
    assert!(check_milestone_seed_range("explore-m7", 0, 20, false).is_ok());
}
