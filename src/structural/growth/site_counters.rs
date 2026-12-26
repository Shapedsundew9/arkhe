//! Reporting-only counters that attribute binding events to their code site.

use serde::{Deserialize, Serialize};

/// Keys of the five per-site `lag_horizon_bound` counters, which sum to that total.
pub const LAG_SITE_KEYS: [&str; 5] = [
    "lag_bound_no_growth",
    "lag_bound_no_motif",
    "lag_bound_no_winner",
    "lag_bound_deferred_no_growth",
    "lag_bound_deferred_no_winner",
];

/// Site that left the deeper-lag check pending for the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeferredLagSite {
    /// The growth criterion was not met.
    NoGrowth,
    /// No candidate survived.
    NoWinner,
}

/// Per-site split of `lag_horizon_bound` and the `max_nodes` blocks that no total reports.
///
/// None of these enters a guardrail, an exclusion or `sprout_blocked_max_nodes`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteCounters {
    pub lag_bound_no_growth: u64,
    pub lag_bound_no_motif: u64,
    pub lag_bound_no_winner: u64,
    pub lag_bound_deferred_no_growth: u64,
    pub lag_bound_deferred_no_winner: u64,
    /// Discarded `max_nodes` blocks: a proposal still won, or the call's count was dropped.
    pub max_nodes_block_masked: u64,
}

impl SiteCounters {
    /// Sum of the five per-site lag counters.
    #[must_use]
    pub const fn lag_total(&self) -> u64 {
        self.lag_bound_no_growth
            + self.lag_bound_no_motif
            + self.lag_bound_no_winner
            + self.lag_bound_deferred_no_growth
            + self.lag_bound_deferred_no_winner
    }

    /// Records one admitted deferred check against the site that left it pending.
    pub const fn record_deferred(&mut self, site: DeferredLagSite) {
        match site {
            DeferredLagSite::NoGrowth => self.lag_bound_deferred_no_growth += 1,
            DeferredLagSite::NoWinner => self.lag_bound_deferred_no_winner += 1,
        }
    }

    /// Adds the lag site counters of `other`, leaving the masked-block count alone.
    pub const fn add_lag(&mut self, other: &Self) {
        self.lag_bound_no_growth += other.lag_bound_no_growth;
        self.lag_bound_no_motif += other.lag_bound_no_motif;
        self.lag_bound_no_winner += other.lag_bound_no_winner;
        self.lag_bound_deferred_no_growth += other.lag_bound_deferred_no_growth;
        self.lag_bound_deferred_no_winner += other.lag_bound_deferred_no_winner;
    }

    /// Adds every counter of `other`.
    pub const fn add(&mut self, other: &Self) {
        self.add_lag(other);
        self.max_nodes_block_masked += other.max_nodes_block_masked;
    }

    /// Per-counter maximum, as used by the paired suites' case records.
    #[must_use]
    pub fn max(&self, other: &Self) -> Self {
        Self {
            lag_bound_no_growth: self.lag_bound_no_growth.max(other.lag_bound_no_growth),
            lag_bound_no_motif: self.lag_bound_no_motif.max(other.lag_bound_no_motif),
            lag_bound_no_winner: self.lag_bound_no_winner.max(other.lag_bound_no_winner),
            lag_bound_deferred_no_growth: self
                .lag_bound_deferred_no_growth
                .max(other.lag_bound_deferred_no_growth),
            lag_bound_deferred_no_winner: self
                .lag_bound_deferred_no_winner
                .max(other.lag_bound_deferred_no_winner),
            max_nodes_block_masked: self
                .max_nodes_block_masked
                .max(other.max_nodes_block_masked),
        }
    }
}
