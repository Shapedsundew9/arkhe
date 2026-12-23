//! Pure laws of the M6 interventional path (DR #69). Nothing here changes learner state.

use crate::baselines::ObservationWindow;
use crate::structural::growth::{
    DiagnosticBuffer, GrowthConfig, diagnose_residual_with_band, progressive_lag_bands,
};
use crate::structural::surgery::EditableCircuit;
use crate::substrate::Width;

/// `(growth criterion met in any lag band the learner searches, buffered ticks)` of `port`
/// (DR #69.2). Draws no random numbers and charges no compute ledger.
pub(crate) fn growth_guard(
    diag: &DiagnosticBuffer,
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    config: GrowthConfig,
    port: u16,
) -> (bool, usize) {
    let residuals: Vec<u64> = diag
        .residuals
        .iter()
        .map(|f| f[usize::from(port)])
        .collect();
    let circuit = editable.circuit();
    let port_w = circuit.output_width(port);
    let allow_cross_width = config.heterogeneous_width_enabled && circuit.is_heterogeneous();
    let mut bands = vec![(1, config.max_reactive_lag)];
    bands.extend(progressive_lag_bands(&config));
    let met = bands.into_iter().any(|(min_tau, max_tau)| {
        let features = diag.build_signal_pool_with_width_mode(
            circuit,
            obs_window,
            port,
            max_tau,
            Some(editable.economy()),
            allow_cross_width,
        );
        diagnose_residual_with_band(
            port_w, &residuals, &features, config, min_tau, max_tau, port,
        )
        .is_ok_and(|d| d.growth_criterion_met)
    });
    (met, diag.len())
}

/// Evidence in bits of one scored tick under the lock law (DR #69.2): the predicted symbol has the
/// `q_hat` probability `(M + 1/2) / (n + 2^k / 2)`, the remaining mass is uniform on the other
/// symbols, and the null is `2^-k`.
fn lock_step_bits(width: Width, matches: u32, ticks: u32, matched: bool) -> f64 {
    let k = f64::from(width.bits());
    let symbols = k.exp2();
    let p = (f64::from(matches) + 0.5) / (f64::from(ticks) + 0.5 * symbols);
    let p_y = if matched {
        p
    } else {
        (1.0 - p) / (symbols - 1.0)
    };
    p_y.log2() + k
}

/// Lock threshold `h*(k) = k W + sum_{i<W} log2((i + 1/2) / (i + 2^k / 2))`: the evidence of an
/// error-free run of `W = window` scored ticks (DR #69.2). It is accumulated by the same operations
/// as the running statistic, so such a run meets it exactly at its `W`-th tick.
#[must_use]
pub fn lock_threshold_bits(width: Width, window: usize) -> f64 {
    (0..window as u32).fold(0.0, |sum, i| sum + lock_step_bits(width, i, i, true))
}

/// Evidence-based lock trigger of one port (DR #69.2).
///
/// Holds `S_t = max_{s <= t} sum_{i=s..t} [log2 p_H(y_i) - log2 2^-k]`, with the counts of `p_H`
/// restarted at every start `s`. Masked ticks must not be fed. Structural edits do not reset the
/// evidence; only [`EvidenceLock::reset`] (a refutation) does.
#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceLock {
    width: Width,
    window: usize,
    threshold: f64,
    /// Per start `s`: matches, ticks and accumulated bits.
    starts: Vec<(u32, u32, f64)>,
    /// Trailing run of scored matches.
    match_run: usize,
    t_lock: Option<u64>,
    short_buffer: u64,
    blocked_by_guard: u64,
}

impl EvidenceLock {
    /// Creates a trigger for a port of `width` with `window = W_diag(k)`.
    #[must_use]
    pub fn new(width: Width, window: usize) -> Self {
        Self {
            width,
            window,
            threshold: lock_threshold_bits(width, window),
            starts: Vec::new(),
            match_run: 0,
            t_lock: None,
            short_buffer: 0,
            blocked_by_guard: 0,
        }
    }

    /// Feeds one scored tick (`predicted` against the observed `y`, never a clean target); returns
    /// `true` on the tick the lock is first established.
    ///
    /// `guard` returns `(growth criterion met in any searched lag band, diagnostic buffer length)`.
    /// It is consulted only when the evidence suffices and the last `W` scored ticks are not all
    /// matches: such a window has zero error, so it passes whatever the buffer holds.
    pub fn observe(
        &mut self,
        tick: u64,
        predicted: u64,
        observed: u64,
        guard: impl FnOnce() -> (bool, usize),
    ) -> bool {
        if self.t_lock.is_some() {
            return false;
        }
        let matched = self.width.normalize(predicted) == self.width.normalize(observed);
        self.match_run = if matched { self.match_run + 1 } else { 0 };
        self.starts.push((0, 0, 0.0));
        let mut evidence = f64::NEG_INFINITY;
        for (matches, ticks, sum) in &mut self.starts {
            *sum += lock_step_bits(self.width, *matches, *ticks, matched);
            *matches += u32::from(matched);
            *ticks += 1;
            evidence = evidence.max(*sum);
        }
        if evidence < self.threshold {
            return false;
        }
        if self.match_run < self.window {
            let (criterion_met, buffered) = guard();
            if buffered < self.window {
                self.short_buffer += 1;
                return false;
            }
            if criterion_met {
                self.blocked_by_guard += 1;
                return false;
            }
        }
        self.t_lock = Some(tick);
        true
    }

    /// Discards the evidence and the lock (after a refutation). Counters are retained.
    pub fn reset(&mut self) {
        self.starts.clear();
        self.match_run = 0;
        self.t_lock = None;
    }

    /// Tick at which the lock was established, if any.
    #[must_use]
    pub const fn t_lock(&self) -> Option<u64> {
        self.t_lock
    }

    /// `lock_guard_short_buffer`: ticks withheld because the guard was undecided.
    #[must_use]
    pub const fn lock_guard_short_buffer(&self) -> u64 {
        self.short_buffer
    }

    /// `lock_blocked_by_growth_guard`: ticks withheld because the growth criterion was met.
    #[must_use]
    pub const fn lock_blocked_by_growth_guard(&self) -> u64 {
        self.blocked_by_guard
    }
}
