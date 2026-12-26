//! The verdict of the lock law's growth guard (DR #69.2), without the rest of the diagnosis.

// Why the verdict is the one of `diagnose_residual_with_band` in every band, to the last bit.
// `zero_error` and the constant offset depend on the residuals only, so they settle all bands
// (`zero_error`) or the first one (offset, `min_tau <= 1`) before any feature is built. Otherwise a
// band passes iff the first score in the sort order passes. That order is corrected information
// (`total_cmp`), then match gain, then keys the test never reads, so only the maximum of the first
// two is needed. A score is a pure function of the residuals, the band's code penalty (from the
// counts of the whole pool) and its ordered feature columns, so equal columns are scored once. The
// pool of a band is the prefix, up to its `max_tau`, of the pool of the deepest band. No sum is
// updated in place: every score is computed by the same function from the same inputs as before.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::*;

/// The last verdict of a buffer and everything it was computed from. A lookup compares all of it,
/// so no window slide, masked tick, reset, edit or clone needs an invalidation.
#[derive(Debug, Default)]
pub(in crate::structural::growth) struct GuardMemo(Mutex<Option<GuardEntry>>);

impl Clone for GuardMemo {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.lock().clone()))
    }
}

impl GuardMemo {
    fn lock(&self) -> MutexGuard<'_, Option<GuardEntry>> {
        // The entry is written whole, so a poisoned lock still holds a consistent one.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone, Debug)]
struct GuardEntry {
    width: Width,
    config: GrowthConfig,
    out_port: u16,
    residuals: Vec<u64>,
    features: Vec<ResidualFeature>,
    met: bool,
}

impl DiagnosticBuffer {
    /// `growth_criterion_met` of any band in `bands`. `pool(max_tau)` builds the signal pool.
    /// `bands` must be in rising order and start with the reactive band (`min_tau == 1`).
    pub(crate) fn growth_criterion_in_any_band(
        &self,
        width: Width,
        residuals: &[u64],
        config: GrowthConfig,
        bands: &[(u8, u8)],
        out_port: u16,
        pool: impl FnOnce(u8) -> Vec<ResidualFeature>,
    ) -> bool {
        if !config.is_valid() || residuals.is_empty() {
            return false;
        }
        let residuals: Vec<u64> = residuals.iter().map(|&v| width.normalize(v)).collect();
        if residuals.iter().all(|&v| v == 0) {
            return false;
        }
        let res_ctx = ResidualContext::new_with_config(&residuals, width, config);
        if res_ctx.constant_offset.is_some() && bands.iter().any(|&(min_tau, _)| min_tau <= 1) {
            return true;
        }
        let max_tau = bands.iter().map(|&(_, max)| max).max().unwrap_or(0);
        let features = pool(max_tau);
        if let Some(entry) = self.guard_memo.lock().as_ref()
            && entry.width == width
            && entry.config == config
            && entry.out_port == out_port
            && entry.residuals == residuals
            && entry.features == features
        {
            return entry.met;
        }
        let met = any_band_passes(&res_ctx, &residuals, &features, width, bands, out_port);
        *self.guard_memo.lock() = Some(GuardEntry {
            width,
            config,
            out_port,
            residuals,
            features,
            met,
        });
        met
    }
}

/// Whether the top score of any band passes `candidate_passes_diagnostic`.
fn any_band_passes(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    features: &[ResidualFeature],
    width: Width,
    bands: &[(u8, u8)],
    out_port: u16,
) -> bool {
    let len = residuals.len();
    if features.iter().any(|f| f.values.len() != len) {
        return false;
    }
    let norm: Vec<u64> = features
        .iter()
        .flat_map(|f| f.values.iter().map(|&v| width.normalize(v)))
        .collect();
    let column = |idx: usize| &norm[idx * len..(idx + 1) * len];
    let mut ids: HashMap<&[u64], usize> = HashMap::new();
    let class: Vec<usize> = (0..features.len())
        .map(|idx| {
            let next = ids.len();
            *ids.entry(column(idx)).or_insert(next)
        })
        .collect();
    let classes = ids.len();
    let lags: Vec<u8> = features.iter().map(feature_lag).collect();
    let mut scratch = DiagnosticScratch::default();
    bands.iter().any(|&(min_tau, max_tau)| {
        let n = lags
            .iter()
            .position(|&lag| lag > max_tau)
            .unwrap_or(lags.len());
        let in_band: Vec<bool> = (0..n)
            .map(|idx| {
                min_tau <= 1
                    || (lags[idx] >= min_tau
                        && SourceFeature::parse(&features[idx].name)
                            .is_some_and(|sf| source_is_cross_channel(&sf, out_port)))
            })
            .collect();
        let k = in_band.iter().filter(|&&b| b).count();
        let (f1, f2) = if min_tau > 1 {
            (k, k.saturating_mul(k.saturating_sub(1)) / 2 + k * (n - k))
        } else {
            (n, n.saturating_mul(n.saturating_sub(1)) / 2)
        };
        let (delta_single, delta_pair) = pool_index_code_bits(f1, f2);
        let mut seen_single = vec![false; classes];
        let mut seen_pair = vec![false; classes * classes];
        let mut top: Option<(f64, usize)> = None;
        let mut offer = |score: FeatureScore| {
            let (bits, gain) = (score.corrected_mutual_information_bits, score.match_gain);
            if top.is_none_or(|(b, g)| bits.total_cmp(&b).then(gain.cmp(&g)).is_gt()) {
                top = Some((bits, gain));
            }
        };
        for first in 0..n {
            if in_band[first] && !std::mem::replace(&mut seen_single[class[first]], true) {
                offer(score_singleton_with_context(
                    res_ctx,
                    residuals,
                    first,
                    column(first),
                    delta_single,
                    &mut scratch,
                ));
            }
            for second in (first + 1)..n {
                let key = class[first] * classes + class[second];
                if (in_band[first] || in_band[second])
                    && !std::mem::replace(&mut seen_pair[key], true)
                {
                    offer(score_pair_with_context(
                        res_ctx,
                        residuals,
                        first,
                        second,
                        column(first),
                        column(second),
                        delta_pair,
                        &mut scratch,
                    ));
                }
            }
        }
        top.is_some_and(|(bits, gain)| bits > 0.0 && gain >= derived_min_match_gain(width, len))
    })
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
