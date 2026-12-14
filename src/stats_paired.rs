//! Deterministic paired superiority and non-inferiority inference (`DR #67`, Charter §2.8).
//!
//! Implements [`PairedEffectTest`] with conservative sign-test tie retention, right-censored
//! `t_lock` horizon mapping, exact Wilcoxon signed-rank DP Hodges–Lehmann lower confidence
//! bounds (`N <= 200`), per-stratum Holm–Bonferroni FWER control, exact Clopper–Pearson
//! non-inferiority upper bounds, and source-cluster aggregation for `G5.4`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::stats::{
    GateRegime, binomial_lower_tail_p_value, clopper_pearson_lower_bound, percentile_sorted,
};

/// Maximum paired unit count using the exact $O(N^3 / 4)$ Wilcoxon signed-rank DP.
pub const WILCOXON_EXACT_DP_MAX_N: usize = 200;

/// Two-sided 95% normal quantile ($z_{0.975}$) used for descriptive paired lock-rate CIs.
const Z_95_TWO_SIDED: f64 = 1.959_963_984_540_054;

/// Per-pair ordinal comparison outcome relative to superiority margin `delta_0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairedOutcome {
    Win,
    Tie,
    Loss,
}

/// Specification for one paired superiority hypothesis (`G5.3a`, `G5.3b`, `G5.4`, or `G5.5`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedSuperioritySpec {
    pub hypothesis_id: String,
    pub regime: GateRegime,
    pub delta_0: f64,
    pub alpha_fwer: f64,
}

/// Deterministic paired superiority outcome with sign-test FWER and Hodges–Lehmann LCB.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedSuperiorityResult {
    pub hypothesis_id: String,
    pub regime: GateRegime,
    pub n_units: usize,
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub both_never_locked: usize,
    pub delta_0: f64,
    pub sign_test_p_value: f64,
    pub alpha_adj: f64,
    pub holm_rejected: bool,
    pub hl_estimate: f64,
    pub hl_lcb: f64,
    pub passed: bool,
    pub lock_rate_treat: f64,
    pub lock_rate_ctrl: f64,
    pub lock_rate_diff: f64,
    pub lock_rate_diff_ci_low: f64,
    pub lock_rate_diff_ci_high: f64,
    #[serde(default)]
    pub power_note: String,
}

/// Deterministic paired non-inferiority outcome using exact Clopper–Pearson upper bound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedNonInferiorityResult {
    pub hypothesis_id: String,
    pub regime: GateRegime,
    pub n_units: usize,
    pub failures: usize,
    pub delta_ni: f64,
    pub pi_max: f64,
    pub alpha_adj: f64,
    pub cp_upper_bound: f64,
    pub empirical_p95: f64,
    pub empirical_max: f64,
    pub passed: bool,
}

/// Per-stratum Holm–Bonferroni audit over superiority and non-inferiority families.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HolmBonferroniAudit {
    pub regime: GateRegime,
    pub alpha_fwer: f64,
    pub superiority: Vec<PairedSuperiorityResult>,
    pub non_inferiority: Vec<PairedNonInferiorityResult>,
    pub passed: bool,
}

/// Full paired effect audit strictly stratified by `Clean` and `Noisy` (no cross-stratum pooling).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedEffectSuiteAudit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clean: Option<HolmBonferroniAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noisy: Option<HolmBonferroniAudit>,
    pub passed: bool,
}

/// Aggregated cluster-level paired `t_lock` unit for source-clustered `G5.4` evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceClusterPair {
    pub source_id: u64,
    pub episode_count: usize,
    pub outcome: PairedOutcome,
    pub delta: f64,
    pub treat_lock_rate: f64,
    pub ctrl_lock_rate: f64,
    pub both_never_locked: bool,
}

/// Raw paired continuous observation for stratum-level evaluation with exact per-rank `hl_lcb`.
#[derive(Clone, Debug, PartialEq)]
pub struct PairedContinuousInput<'a> {
    pub spec: PairedSuperioritySpec,
    pub deltas: &'a [f64],
}

/// Raw paired `t_lock` observation for stratum-level evaluation with exact per-rank `hl_lcb`.
#[derive(Clone, Debug, PartialEq)]
pub struct PairedTLockInput<'a> {
    pub spec: PairedSuperioritySpec,
    pub pairs: &'a [(Option<usize>, Option<usize>)],
    pub horizon: usize,
}

/// Namespace for deterministic paired superiority and non-inferiority evaluation (`DR #67`).
pub struct PairedEffectTest;

impl PairedEffectTest {
    /// Evaluates one paired `t_lock` hypothesis (right-censored `None` conservatively mapped to `horizon`).
    #[must_use]
    pub fn evaluate_t_lock(
        spec: &PairedSuperioritySpec,
        pairs: &[(Option<usize>, Option<usize>)],
        horizon: usize,
    ) -> PairedSuperiorityResult {
        evaluate_t_lock_superiority(spec, pairs, horizon)
    }

    /// Evaluates one paired continuous hypothesis (e.g. external MDL savings `L_ctrl - L_treat`).
    #[must_use]
    pub fn evaluate_continuous(
        spec: &PairedSuperioritySpec,
        deltas: &[f64],
    ) -> PairedSuperiorityResult {
        evaluate_continuous_superiority(spec, deltas)
    }

    /// Evaluates one paired non-inferiority hypothesis (`R_treat - R_ctrl <= delta_ni`).
    #[must_use]
    pub fn evaluate_non_inferiority(
        hypothesis_id: &str,
        regime: GateRegime,
        diffs: &[f64],
        delta_ni: f64,
        pi_max: f64,
        alpha_fwer: f64,
    ) -> PairedNonInferiorityResult {
        evaluate_paired_non_inferiority(hypothesis_id, regime, diffs, delta_ni, pi_max, alpha_fwer)
    }

    /// Evaluates `Clean` and `Noisy` strata separately with Holm–Bonferroni FWER control.
    #[must_use]
    pub fn evaluate_suite(
        alpha_fwer: f64,
        mut superiority: Vec<PairedSuperiorityResult>,
        mut non_inferiority: Vec<PairedNonInferiorityResult>,
    ) -> PairedEffectSuiteAudit {
        evaluate_paired_effect_suite(alpha_fwer, &mut superiority, &mut non_inferiority)
    }
}

/// Classifies one paired `t_lock` observation with conservative right-censoring at `horizon`.
///
/// `(Some(tr), None) -> (Win, horizon - tr)`, `(None, Some(ct)) -> (Loss, -(horizon - ct))`,
/// `(None, None) -> (Tie, 0.0)`, and `(Some(tr), Some(ct))` compares `ct - tr` against `±delta_0`.
#[must_use]
pub fn classify_t_lock_pair(
    treat: Option<usize>,
    ctrl: Option<usize>,
    horizon: usize,
    delta_0: f64,
) -> (PairedOutcome, f64) {
    match (treat, ctrl) {
        (Some(tr), None) => (PairedOutcome::Win, horizon.saturating_sub(tr) as f64),
        (None, Some(ct)) => (PairedOutcome::Loss, -(horizon.saturating_sub(ct) as f64)),
        (None, None) => (PairedOutcome::Tie, 0.0),
        (Some(tr), Some(ct)) => {
            let d = (ct as f64) - (tr as f64);
            let o = if d > delta_0 {
                PairedOutcome::Win
            } else if d < -delta_0 {
                PairedOutcome::Loss
            } else {
                PairedOutcome::Tie
            };
            (o, d)
        }
    }
}

/// Classifies one continuous paired difference `delta` (e.g. `L_ctrl - L_treat`) against `±delta_0`.
#[must_use]
pub fn classify_continuous_pair(delta: f64, delta_0: f64) -> PairedOutcome {
    if !delta.is_finite() {
        return PairedOutcome::Tie;
    }
    if delta > delta_0 {
        PairedOutcome::Win
    } else if delta < -delta_0 {
        PairedOutcome::Loss
    } else {
        PairedOutcome::Tie
    }
}

/// Computes the exact conservative one-sided sign-test $p$-value $\Pr[\mathrm{Bin}(n, 0.5) \ge \text{wins}]$,
/// keeping all ties in the denominator `n`.
#[must_use]
pub fn sign_test_upper_p_value(wins: usize, n: usize) -> f64 {
    if n == 0 || wins == 0 {
        1.0
    } else {
        let w = wins.min(n);
        binomial_lower_tail_p_value(n - w, n, 0.5)
    }
}

/// Computes the exact one-sided Clopper–Pearson upper confidence bound for failure rate `failures / n`.
#[must_use]
pub fn clopper_pearson_upper_bound(failures: usize, n: usize, confidence: f64) -> f64 {
    if n == 0 || failures >= n {
        1.0
    } else {
        (1.0 - clopper_pearson_lower_bound(n - failures, n, confidence)).clamp(0.0, 1.0)
    }
}

/// Aggregates target-level `t_lock` pairs by independent `source_id` cluster (`G5.4`), ensuring
/// shared source axioms never inflate `n_units` beyond the number of independent source seeds `N_s`.
#[must_use]
pub fn aggregate_source_clusters(
    observations: &[(u64, Option<usize>, Option<usize>)],
    horizon: usize,
    delta_0: f64,
) -> Vec<SourceClusterPair> {
    let mut by_source: BTreeMap<u64, (usize, f64, usize, usize)> = BTreeMap::new();
    for &(source_id, treat, ctrl) in observations {
        let (_, delta) = classify_t_lock_pair(treat, ctrl, horizon, delta_0);
        let entry = by_source.entry(source_id).or_insert((0, 0.0, 0, 0));
        entry.0 += 1;
        entry.1 += delta;
        if treat.is_some() {
            entry.2 += 1;
        }
        if ctrl.is_some() {
            entry.3 += 1;
        }
    }

    by_source
        .into_iter()
        .map(|(source_id, (count, delta_sum, tr_locks, ct_locks))| {
            let count_f = count as f64;
            let mean_delta = delta_sum / count_f;
            let outcome = classify_continuous_pair(mean_delta, delta_0);
            SourceClusterPair {
                source_id,
                episode_count: count,
                outcome,
                delta: mean_delta,
                treat_lock_rate: (tr_locks as f64) / count_f,
                ctrl_lock_rate: (ct_locks as f64) / count_f,
                both_never_locked: tr_locks == 0 && ct_locks == 0,
            }
        })
        .collect()
}

/// Aggregates continuous paired differences by independent `source_id` cluster.
#[must_use]
pub fn aggregate_continuous_source_clusters(
    observations: &[(u64, f64)],
    delta_0: f64,
) -> Vec<(u64, PairedOutcome, f64)> {
    let mut by_source: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
    for &(source_id, delta) in observations {
        let d = if delta.is_finite() { delta } else { 0.0 };
        let entry = by_source.entry(source_id).or_insert((0, 0.0));
        entry.0 += 1;
        entry.1 += d;
    }

    by_source
        .into_iter()
        .map(|(source_id, (count, sum))| {
            let mean_delta = sum / (count as f64);
            (
                source_id,
                classify_continuous_pair(mean_delta, delta_0),
                mean_delta,
            )
        })
        .collect()
}

/// Computes the exact Wilcoxon signed-rank upper-tail probability vector `upper[s] = P(W^+ >= s)`
/// for `0 <= s <= n*(n+1)/2` using $O(N^3 / 4)$ integer-sum DP.
#[must_use]
pub fn wilcoxon_signed_rank_upper_tail(n: usize) -> Vec<f64> {
    let max_sum = n * (n + 1) / 2;
    let mut dp = vec![0.0_f64; max_sum + 1];
    dp[0] = 1.0;
    let mut cur_max = 0usize;
    for r in 1..=n {
        let next_max = cur_max + r;
        for s in (r..=next_max).rev() {
            dp[s] = 0.5 * (dp[s] + dp[s - r]);
        }
        for val in dp.iter_mut().take(r) {
            *val *= 0.5;
        }
        cur_max = next_max;
    }

    let mut upper = vec![0.0_f64; max_sum + 1];
    let mut acc = 0.0_f64;
    for s in (0..=max_sum).rev() {
        acc += dp[s];
        upper[s] = acc.min(1.0);
    }
    upper
}

/// Acklam inverse standard normal CDF for `p in (0, 1)` used only when `n > WILCOXON_EXACT_DP_MAX_N`.
fn inverse_normal_cdf(p: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969_683_028_665_376e+01,
        2.209_460_984_245_205e+02,
        -2.759_285_104_469_687e+02,
        1.383_577_518_672_69e+02,
        -3.066_479_806_614_716e+01,
        2.506_628_277_459_239e+00,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e+01,
        1.615_858_368_580_409e+02,
        -1.556_989_798_598_866e+02,
        6.680_131_188_771_972e+01,
        -1.328_068_155_288_572e+01,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-03,
        -3.223_964_580_411_365e-01,
        -2.400_758_277_161_838e+00,
        -2.549_732_539_343_734e+00,
        4.374_664_141_464_968e+00,
        2.938_163_982_698_783e+00,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-03,
        3.224_671_290_700_398e-01,
        2.445_134_137_142_996e+00,
        3.754_408_661_907_416e+00,
    ];

    let p_clamped = p.clamp(1e-15, 1.0 - 1e-15);
    let p_low = 0.02425;
    let p_high = 1.0 - p_low;
    if p_clamped < p_low {
        let q = (-2.0 * p_clamped.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p_clamped <= p_high {
        let q = p_clamped - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p_clamped).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

fn wilcoxon_critical_upper_rank_sum(n: usize, alpha_one_sided: f64) -> usize {
    let max_sum = n * (n + 1) / 2;
    if max_sum == 0 {
        return 0;
    }
    if alpha_one_sided <= 0.0 {
        return max_sum;
    }
    if alpha_one_sided >= 1.0 {
        return 1;
    }
    if n <= WILCOXON_EXACT_DP_MAX_N {
        let upper = wilcoxon_signed_rank_upper_tail(n);
        for (c, &p_val) in upper.iter().enumerate().skip(1) {
            if p_val <= alpha_one_sided {
                return c;
            }
        }
        max_sum
    } else {
        let nf = n as f64;
        let mu = nf * (nf + 1.0) / 4.0;
        let sigma = (nf * (nf + 1.0) * (2.0 * nf + 1.0) / 24.0).sqrt();
        let z = inverse_normal_cdf(1.0 - alpha_one_sided);
        ((mu + z * sigma).ceil() as usize).clamp(1, max_sum)
    }
}

/// Computes the exact Hodges–Lehmann median estimate and one-sided `(1 - alpha_one_sided)` lower
/// confidence bound over all $N(N+1)/2$ Walsh averages $(d_i + d_j)/2$ (`i <= j`).
///
/// Guarantees finite outputs (never `NaN` or `Infinity`), returning `(0.0, 0.0)` when `deltas` is empty.
#[must_use]
pub fn hodges_lehmann_estimate_and_lcb(deltas: &[f64], alpha_one_sided: f64) -> (f64, f64) {
    let clean: Vec<f64> = deltas
        .iter()
        .map(|&d| if d.is_finite() { d } else { 0.0 })
        .collect();
    let n = clean.len();
    if n == 0 {
        return (0.0, 0.0);
    }

    let m = n * (n + 1) / 2;
    let mut walsh = Vec::with_capacity(m);
    for i in 0..n {
        for j in i..n {
            walsh.push(0.5 * (clean[i] + clean[j]));
        }
    }
    walsh.sort_by(f64::total_cmp);

    let hl_estimate = if m % 2 == 1 {
        walsh[m / 2]
    } else {
        0.5 * (walsh[m / 2 - 1] + walsh[m / 2])
    };
    let crit_c = wilcoxon_critical_upper_rank_sum(n, alpha_one_sided);
    let idx = m.saturating_sub(crit_c).min(m - 1);
    let hl_lcb = walsh[idx];

    (
        if hl_estimate.is_finite() {
            hl_estimate
        } else {
            0.0
        },
        if hl_lcb.is_finite() { hl_lcb } else { 0.0 },
    )
}

fn wilson_score_interval(successes: usize, n: usize, z: f64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 0.0);
    }
    let nf = n as f64;
    let p = (successes as f64) / nf;
    let z2 = z * z;
    let denom = 1.0 + z2 / nf;
    let center = (p + z2 / (2.0 * nf)) / denom;
    let half = (z * ((p * (1.0 - p) + z2 / (4.0 * nf)) / nf).sqrt()) / denom;
    (
        (center - half).clamp(0.0, 1.0),
        (center + half).clamp(0.0, 1.0),
    )
}

/// Newcombe Method 10 paired difference confidence interval for `p_treat - p_ctrl`.
fn paired_proportion_diff_ci(
    n11: usize,
    n10: usize,
    n01: usize,
    n00: usize,
    z: f64,
) -> (f64, f64, f64, f64, f64) {
    let n = n11 + n10 + n01 + n00;
    if n == 0 {
        return (0.0, 0.0, 0.0, 0.0, 0.0);
    }
    let nf = n as f64;
    let t_locks = n11 + n10;
    let c_locks = n11 + n01;
    let p1 = (t_locks as f64) / nf;
    let p2 = (c_locks as f64) / nf;
    let diff = p1 - p2;

    let (l1, u1) = wilson_score_interval(t_locks, n, z);
    let (l2, u2) = wilson_score_interval(c_locks, n, z);

    let denom_sq =
        (t_locks as f64) * ((n01 + n00) as f64) * (c_locks as f64) * ((n10 + n00) as f64);
    let phi = if denom_sq > 0.0 {
        let num = (n11 as f64) * (n00 as f64) - (n10 as f64) * (n01 as f64);
        (num / denom_sq.sqrt()).clamp(-1.0, 1.0)
    } else {
        0.0
    };

    let d_low_sq =
        ((p1 - l1).powi(2) - 2.0 * phi * (p1 - l1) * (u2 - p2) + (u2 - p2).powi(2)).max(0.0);
    let d_high_sq =
        ((u1 - p1).powi(2) - 2.0 * phi * (u1 - p1) * (p2 - l2) + (p2 - l2).powi(2)).max(0.0);

    let ci_low = (diff - d_low_sq.sqrt()).clamp(-1.0, 1.0);
    let ci_high = (diff + d_high_sq.sqrt()).clamp(-1.0, 1.0);
    (p1, p2, diff, ci_low, ci_high)
}

/// Evaluates one paired `t_lock` superiority hypothesis with conservative horizon censoring.
#[must_use]
pub fn evaluate_t_lock_superiority(
    spec: &PairedSuperioritySpec,
    pairs: &[(Option<usize>, Option<usize>)],
    horizon: usize,
) -> PairedSuperiorityResult {
    let n_units = pairs.len();
    let mut wins = 0usize;
    let mut ties = 0usize;
    let mut losses = 0usize;
    let mut both_never_locked = 0usize;
    let mut n11 = 0usize;
    let mut n10 = 0usize;
    let mut n01 = 0usize;
    let mut n00 = 0usize;
    let mut deltas = Vec::with_capacity(n_units);

    for &(treat, ctrl) in pairs {
        match (treat.is_some(), ctrl.is_some()) {
            (true, true) => n11 += 1,
            (true, false) => n10 += 1,
            (false, true) => n01 += 1,
            (false, false) => {
                n00 += 1;
                both_never_locked += 1;
            }
        }
        let (outcome, d) = classify_t_lock_pair(treat, ctrl, horizon, spec.delta_0);
        match outcome {
            PairedOutcome::Win => wins += 1,
            PairedOutcome::Tie => ties += 1,
            PairedOutcome::Loss => losses += 1,
        }
        deltas.push(d);
    }

    let sign_test_p_value = sign_test_upper_p_value(wins, n_units);
    let alpha_adj = spec.alpha_fwer.clamp(0.0, 1.0);
    let (hl_estimate, hl_lcb) = hodges_lehmann_estimate_and_lcb(&deltas, alpha_adj);
    let (
        lock_rate_treat,
        lock_rate_ctrl,
        lock_rate_diff,
        lock_rate_diff_ci_low,
        lock_rate_diff_ci_high,
    ) = paired_proportion_diff_ci(n11, n10, n01, n00, Z_95_TWO_SIDED);
    let holm_rejected = n_units > 0 && sign_test_p_value <= alpha_adj;
    let passed = holm_rejected && hl_lcb > spec.delta_0;

    PairedSuperiorityResult {
        hypothesis_id: spec.hypothesis_id.clone(),
        regime: spec.regime,
        n_units,
        wins,
        ties,
        losses,
        both_never_locked,
        delta_0: spec.delta_0,
        sign_test_p_value,
        alpha_adj,
        holm_rejected,
        hl_estimate,
        hl_lcb,
        passed,
        lock_rate_treat,
        lock_rate_ctrl,
        lock_rate_diff,
        lock_rate_diff_ci_low,
        lock_rate_diff_ci_high,
        power_note: String::new(),
    }
}

/// Evaluates one source-clustered `G5.4` paired `t_lock` superiority hypothesis (`N_unit = N_s`).
#[must_use]
pub fn evaluate_clustered_t_lock_superiority(
    spec: &PairedSuperioritySpec,
    observations: &[(u64, Option<usize>, Option<usize>)],
    horizon: usize,
) -> PairedSuperiorityResult {
    let clusters = aggregate_source_clusters(observations, horizon, spec.delta_0);
    let n_units = clusters.len();
    let mut wins = 0usize;
    let mut ties = 0usize;
    let mut losses = 0usize;
    let mut both_never_locked = 0usize;
    let mut n11 = 0usize;
    let mut n10 = 0usize;
    let mut n01 = 0usize;
    let mut n00 = 0usize;
    let mut deltas = Vec::with_capacity(n_units);

    for c in &clusters {
        match c.outcome {
            PairedOutcome::Win => wins += 1,
            PairedOutcome::Tie => ties += 1,
            PairedOutcome::Loss => losses += 1,
        }
        if c.both_never_locked {
            both_never_locked += 1;
        }
        let tr_ok = c.treat_lock_rate >= 1.0 - f64::EPSILON;
        let ct_ok = c.ctrl_lock_rate >= 1.0 - f64::EPSILON;
        match (tr_ok, ct_ok) {
            (true, true) => n11 += 1,
            (true, false) => n10 += 1,
            (false, true) => n01 += 1,
            (false, false) => n00 += 1,
        }
        deltas.push(c.delta);
    }

    let sign_test_p_value = sign_test_upper_p_value(wins, n_units);
    let alpha_adj = spec.alpha_fwer.clamp(0.0, 1.0);
    let (hl_estimate, hl_lcb) = hodges_lehmann_estimate_and_lcb(&deltas, alpha_adj);
    let (
        lock_rate_treat,
        lock_rate_ctrl,
        lock_rate_diff,
        lock_rate_diff_ci_low,
        lock_rate_diff_ci_high,
    ) = paired_proportion_diff_ci(n11, n10, n01, n00, Z_95_TWO_SIDED);
    let holm_rejected = n_units > 0 && sign_test_p_value <= alpha_adj;
    let passed = holm_rejected && hl_lcb > spec.delta_0;

    PairedSuperiorityResult {
        hypothesis_id: spec.hypothesis_id.clone(),
        regime: spec.regime,
        n_units,
        wins,
        ties,
        losses,
        both_never_locked,
        delta_0: spec.delta_0,
        sign_test_p_value,
        alpha_adj,
        holm_rejected,
        hl_estimate,
        hl_lcb,
        passed,
        lock_rate_treat,
        lock_rate_ctrl,
        lock_rate_diff,
        lock_rate_diff_ci_low,
        lock_rate_diff_ci_high,
        power_note: format!("source_clusters={n_units}"),
    }
}

/// Evaluates one continuous paired superiority hypothesis (e.g. `L_ctrl - L_treat`).
#[must_use]
pub fn evaluate_continuous_superiority(
    spec: &PairedSuperioritySpec,
    deltas: &[f64],
) -> PairedSuperiorityResult {
    let n_units = deltas.len();
    let mut wins = 0usize;
    let mut ties = 0usize;
    let mut losses = 0usize;
    let mut clean_deltas = Vec::with_capacity(n_units);

    for &delta in deltas {
        let d = if delta.is_finite() { delta } else { 0.0 };
        match classify_continuous_pair(d, spec.delta_0) {
            PairedOutcome::Win => wins += 1,
            PairedOutcome::Tie => ties += 1,
            PairedOutcome::Loss => losses += 1,
        }
        clean_deltas.push(d);
    }

    let sign_test_p_value = sign_test_upper_p_value(wins, n_units);
    let alpha_adj = spec.alpha_fwer.clamp(0.0, 1.0);
    let (hl_estimate, hl_lcb) = hodges_lehmann_estimate_and_lcb(&clean_deltas, alpha_adj);
    let holm_rejected = n_units > 0 && sign_test_p_value <= alpha_adj;
    let passed = holm_rejected && hl_lcb > spec.delta_0;
    let rate = if n_units > 0 { 1.0 } else { 0.0 };
    let (_, _, _, ci_low, ci_high) = paired_proportion_diff_ci(n_units, 0, 0, 0, Z_95_TWO_SIDED);

    PairedSuperiorityResult {
        hypothesis_id: spec.hypothesis_id.clone(),
        regime: spec.regime,
        n_units,
        wins,
        ties,
        losses,
        both_never_locked: 0,
        delta_0: spec.delta_0,
        sign_test_p_value,
        alpha_adj,
        holm_rejected,
        hl_estimate,
        hl_lcb,
        passed,
        lock_rate_treat: rate,
        lock_rate_ctrl: rate,
        lock_rate_diff: 0.0,
        lock_rate_diff_ci_low: ci_low,
        lock_rate_diff_ci_high: ci_high,
        power_note: String::new(),
    }
}

/// Evaluates one paired non-inferiority hypothesis (`R_treat - R_ctrl <= delta_ni`) at `alpha_fwer`.
#[must_use]
pub fn evaluate_paired_non_inferiority(
    hypothesis_id: &str,
    regime: GateRegime,
    diffs: &[f64],
    delta_ni: f64,
    pi_max: f64,
    alpha_fwer: f64,
) -> PairedNonInferiorityResult {
    let n_units = diffs.len();
    let failures = diffs
        .iter()
        .filter(|&&d| !d.is_finite() || d > delta_ni)
        .count();
    let mut sorted: Vec<f64> = diffs.iter().copied().filter(|d| d.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let empirical_p95 = percentile_sorted(&sorted, 0.95);
    let empirical_max = sorted.last().copied().unwrap_or(0.0);
    let alpha_adj = alpha_fwer.clamp(0.0, 1.0);
    let cp_upper_bound = clopper_pearson_upper_bound(failures, n_units, 1.0 - alpha_adj);
    let passed = n_units > 0
        && cp_upper_bound <= pi_max
        && empirical_p95.is_finite()
        && empirical_max.is_finite()
        && empirical_p95 <= delta_ni;

    PairedNonInferiorityResult {
        hypothesis_id: hypothesis_id.to_owned(),
        regime,
        n_units,
        failures,
        delta_ni,
        pi_max,
        alpha_adj,
        cp_upper_bound,
        empirical_p95,
        empirical_max,
        passed,
    }
}

/// Applies step-down Holm–Bonferroni FWER adjustment across one stratum's superiority results.
///
/// Sorts indices by `sign_test_p_value` ascending (deterministic tie-break by `hypothesis_id`),
/// sets `alpha_adj = alpha_fwer / (m - r)`, propagates failure on the first unrejected rank, and
/// sets `passed = holm_rejected && hl_lcb > delta_0`.
pub fn apply_holm_bonferroni_superiority(results: &mut [PairedSuperiorityResult], alpha_fwer: f64) {
    let m = results.len();
    if m == 0 {
        return;
    }

    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| {
        results[a]
            .sign_test_p_value
            .total_cmp(&results[b].sign_test_p_value)
            .then_with(|| results[a].hypothesis_id.cmp(&results[b].hypothesis_id))
    });

    let mut all_prev_rejected = true;
    for (rank, &idx) in order.iter().enumerate() {
        let alpha_adj = (alpha_fwer / ((m - rank) as f64)).clamp(0.0, 1.0);
        let r = &mut results[idx];
        r.alpha_adj = alpha_adj;
        let rejects_here = r.n_units > 0 && r.sign_test_p_value <= alpha_adj;
        if !rejects_here {
            all_prev_rejected = false;
        }
        r.holm_rejected = all_prev_rejected;
        r.passed = r.holm_rejected && r.hl_lcb > r.delta_0;
    }
}

/// Applies step-down Holm–Bonferroni FWER adjustment across one stratum's non-inferiority results.
///
/// Sorts indices by the exact one-sided binomial lower-tail $p$-value `P(Bin(N, pi_max) <= F)`
/// ascending (tie-break by `hypothesis_id`), computes `cp_upper_bound` at `1 - alpha_adj`, and
/// passes iff step-down rejection holds, `cp_upper_bound <= pi_max`, and finite bounds hold.
pub fn apply_holm_bonferroni_non_inferiority(
    results: &mut [PairedNonInferiorityResult],
    alpha_fwer: f64,
) {
    let m = results.len();
    if m == 0 {
        return;
    }

    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| {
        let pa =
            binomial_lower_tail_p_value(results[a].failures, results[a].n_units, results[a].pi_max);
        let pb =
            binomial_lower_tail_p_value(results[b].failures, results[b].n_units, results[b].pi_max);
        pa.total_cmp(&pb)
            .then_with(|| results[a].hypothesis_id.cmp(&results[b].hypothesis_id))
    });

    let mut all_prev_rejected = true;
    for (rank, &idx) in order.iter().enumerate() {
        let alpha_adj = (alpha_fwer / ((m - rank) as f64)).clamp(0.0, 1.0);
        let r = &mut results[idx];
        r.alpha_adj = alpha_adj;
        r.cp_upper_bound = clopper_pearson_upper_bound(r.failures, r.n_units, 1.0 - alpha_adj);
        let finite_ok = r.empirical_p95.is_finite()
            && r.empirical_max.is_finite()
            && r.empirical_p95 <= r.delta_ni;
        let rejects_here = r.n_units > 0 && r.cp_upper_bound <= r.pi_max && finite_ok;
        if !rejects_here {
            all_prev_rejected = false;
        }
        r.passed = all_prev_rejected;
    }
}

fn audit_regime_stratum(
    regime: GateRegime,
    alpha_fwer: f64,
    mut superiority: Vec<PairedSuperiorityResult>,
    mut non_inferiority: Vec<PairedNonInferiorityResult>,
) -> Option<HolmBonferroniAudit> {
    if superiority.is_empty() && non_inferiority.is_empty() {
        return None;
    }
    apply_holm_bonferroni_superiority(&mut superiority, alpha_fwer);
    apply_holm_bonferroni_non_inferiority(&mut non_inferiority, alpha_fwer);
    let passed = superiority.iter().all(|r| r.passed) && non_inferiority.iter().all(|r| r.passed);
    Some(HolmBonferroniAudit {
        regime,
        alpha_fwer,
        superiority,
        non_inferiority,
        passed,
    })
}

/// Runs per-stratum Holm–Bonferroni audits for `Clean` and `Noisy` separately (never pooling across strata).
#[must_use]
pub fn evaluate_paired_effect_suite(
    alpha_fwer: f64,
    superiority: &mut [PairedSuperiorityResult],
    non_inferiority: &mut [PairedNonInferiorityResult],
) -> PairedEffectSuiteAudit {
    let mut clean_sup = Vec::new();
    let mut noisy_sup = Vec::new();
    for r in superiority.iter() {
        match r.regime {
            GateRegime::Clean => clean_sup.push(r.clone()),
            GateRegime::Noisy => noisy_sup.push(r.clone()),
        }
    }

    let mut clean_ni = Vec::new();
    let mut noisy_ni = Vec::new();
    for r in non_inferiority.iter() {
        match r.regime {
            GateRegime::Clean => clean_ni.push(r.clone()),
            GateRegime::Noisy => noisy_ni.push(r.clone()),
        }
    }

    let clean = audit_regime_stratum(GateRegime::Clean, alpha_fwer, clean_sup, clean_ni);
    let noisy = audit_regime_stratum(GateRegime::Noisy, alpha_fwer, noisy_sup, noisy_ni);

    for audit in [&clean, &noisy].into_iter().flatten() {
        for updated in &audit.superiority {
            if let Some(dst) = superiority
                .iter_mut()
                .find(|x| x.regime == updated.regime && x.hypothesis_id == updated.hypothesis_id)
            {
                *dst = updated.clone();
            }
        }
        for updated in &audit.non_inferiority {
            if let Some(dst) = non_inferiority
                .iter_mut()
                .find(|x| x.regime == updated.regime && x.hypothesis_id == updated.hypothesis_id)
            {
                *dst = updated.clone();
            }
        }
    }

    let passed = (clean.is_some() || noisy.is_some())
        && clean.as_ref().is_none_or(|c| c.passed)
        && noisy.as_ref().is_none_or(|n| n.passed);

    PairedEffectSuiteAudit {
        clean,
        noisy,
        passed,
    }
}

/// Evaluates a slice of `t_lock` hypotheses with Holm–Bonferroni step-down and exact per-rank `hl_lcb`.
#[must_use]
pub fn evaluate_t_lock_stratum(
    inputs: &[PairedTLockInput<'_>],
    alpha_fwer: f64,
) -> Vec<PairedSuperiorityResult> {
    let mut results: Vec<PairedSuperiorityResult> = inputs
        .iter()
        .map(|inp| evaluate_t_lock_superiority(&inp.spec, inp.pairs, inp.horizon))
        .collect();
    apply_holm_bonferroni_superiority(&mut results, alpha_fwer);
    for (res, inp) in results.iter_mut().zip(inputs.iter()) {
        let deltas: Vec<f64> = inp
            .pairs
            .iter()
            .map(|&(tr, ct)| classify_t_lock_pair(tr, ct, inp.horizon, inp.spec.delta_0).1)
            .collect();
        let (est, lcb) = hodges_lehmann_estimate_and_lcb(&deltas, res.alpha_adj);
        res.hl_estimate = est;
        res.hl_lcb = lcb;
        res.passed = res.holm_rejected && res.hl_lcb > res.delta_0;
    }
    results
}

/// Evaluates a slice of continuous hypotheses with Holm–Bonferroni step-down and exact per-rank `hl_lcb`.
#[must_use]
pub fn evaluate_continuous_stratum(
    inputs: &[PairedContinuousInput<'_>],
    alpha_fwer: f64,
) -> Vec<PairedSuperiorityResult> {
    let mut results: Vec<PairedSuperiorityResult> = inputs
        .iter()
        .map(|inp| evaluate_continuous_superiority(&inp.spec, inp.deltas))
        .collect();
    apply_holm_bonferroni_superiority(&mut results, alpha_fwer);
    for (res, inp) in results.iter_mut().zip(inputs.iter()) {
        let (est, lcb) = hodges_lehmann_estimate_and_lcb(inp.deltas, res.alpha_adj);
        res.hl_estimate = est;
        res.hl_lcb = lcb;
        res.passed = res.holm_rejected && res.hl_lcb > res.delta_0;
    }
    results
}
