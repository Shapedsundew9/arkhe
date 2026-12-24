//! Milestone M6 confirmatory verification (`arkhe verify-m6`, `DR #71`).
//!
//! Holds the holdout shape of the suite and its seed guard: `M6_Holdout` (`60_400..=60_499`)
//! opens only as 5 banks of 20 seeds with `--holdout`.

use crate::stats::check_milestone_seed_range;

/// Exact single-shot M6 holdout seed offset (`60_400..=60_499`, `DR #71`).
pub const M6_HOLDOUT_SEED_OFFSET: u64 = 60_400;
/// Exact single-shot M6 holdout seeds per bank (`20`).
pub const M6_HOLDOUT_SEEDS_PER_BANK: usize = 20;
/// Exact single-shot M6 holdout bank count (`5`).
pub const M6_HOLDOUT_BANKS_COUNT: usize = 5;

/// Validates seed range and bank parameters for `verify-m6`.
///
/// `--holdout` is accepted only for the exact single-shot M6 holdout shape.
///
/// # Errors
///
/// Returns a descriptive error string on any holdout/slice violation or invalid `seeds`/`banks`.
pub fn check_verify_m6_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    allow_holdout: bool,
) -> Result<(), String> {
    if seeds == 0 || banks == 0 {
        return Err("verify-m6 requires seeds >= 1 and banks >= 1".to_owned());
    }
    let span_u128 = u128::from(seeds as u64).saturating_mul(u128::from(banks as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_milestone_seed_range("verify-m6", seed_offset, span, allow_holdout)?;
    if allow_holdout
        && (seed_offset, seeds, banks)
            != (
                M6_HOLDOUT_SEED_OFFSET,
                M6_HOLDOUT_SEEDS_PER_BANK,
                M6_HOLDOUT_BANKS_COUNT,
            )
    {
        return Err(format!(
            "refusing --holdout under verify-m6 with seed_offset={seed_offset}, seeds={seeds}, banks={banks}: --holdout is restricted to the exact single-shot M6 holdout bank (--seed-offset {M6_HOLDOUT_SEED_OFFSET} --seeds {M6_HOLDOUT_SEEDS_PER_BANK} --banks {M6_HOLDOUT_BANKS_COUNT})"
        ));
    }
    Ok(())
}
