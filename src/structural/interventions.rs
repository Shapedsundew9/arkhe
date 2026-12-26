//! Pure laws of the M6 interventional path (DR #69). Nothing here changes learner state.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::baselines::ObservationWindow;
use crate::structural::economy::{ComparatorSite, EconomyConfig};
use crate::structural::graph_edit::cone_channel_mask;
use crate::structural::growth::{
    DiagnosticBuffer, GrowthConfig, effective_diagnostic_window, observation_horizon_for_width,
    progressive_lag_bands,
};
use crate::structural::sleep::{EpistemicAuditEvent, EpistemicTraceCollector, WakeCompAudit};
use crate::structural::surgery::EditableCircuit;
use crate::substrate::{
    Circuit, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};

/// `(growth criterion met in any lag band the learner searches, buffered ticks)` of `port`
/// (DR #69.2). Draws no random numbers and charges no compute ledger. Below `window` buffered ticks
/// the lock law never reads the criterion, so it is not computed and is `false`.
pub(crate) fn growth_guard(
    diag: &DiagnosticBuffer,
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    config: GrowthConfig,
    port: u16,
    window: usize,
) -> (bool, usize) {
    if diag.len() < window {
        return (false, diag.len());
    }
    let residuals: Vec<u64> = diag
        .residuals
        .iter()
        .map(|f| f[usize::from(port)])
        .collect();
    let circuit = editable.circuit();
    let allow_cross_width = config.heterogeneous_width_enabled && circuit.is_heterogeneous();
    let mut bands = vec![(1, config.max_reactive_lag)];
    bands.extend(progressive_lag_bands(&config));
    let met = diag.growth_criterion_in_any_band(
        circuit.output_width(port),
        &residuals,
        config,
        &bands,
        port,
        |max_tau| {
            diag.build_signal_pool_with_width_mode(
                circuit,
                obs_window,
                port,
                max_tau,
                Some(editable.economy()),
                allow_cross_width,
            )
        },
    );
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

// Why only some starts are kept (DR #75.1, 2c). Write `F(s)` for the sum of start `s` in real
// arithmetic, `y_i` for match or mismatch at tick `i`, `K = 2^k`, and `p_s(y)` for the probability
// that `p_H` gives the next symbol of kind `y` (for a mismatch, one given wrong symbol) after the
// ticks `s..t`. `F(s)` depends only on the two counts of its ticks, so
// `F(s-1) - F(s) = log2(K p_s(y_{s-1}))` and `F(s) - F(s+1) = log2(K p_{s+1}(y_s))`.
// Let `y_{s-1} = y_s` and `F(s) >= F(s+1)` (`F(t+1) = 0`). Counting `y_s` raises the probability of
// its kind, `p_s(y_s) > p_{s+1}(y_s) >= 1/K`, hence `F(s-1) > F(s)`. So a maximum over all starts
// is at the first start or at a start with `y_{s-1} != y_s`. A start after a match can hold it
// (all mismatches after a match: each scores above `2^-k`), so both directions are kept.
//
// Rounding. A kept start runs the same operations as before, so its sum has the same bits, and a
// kept sum at the threshold decides. A dropped start `s` has `float(s) <= F(s) + E <= F(s*) + E <=
// float(s*) + 2E` for a kept `s*`, where `E` bounds the error of any sum of at most `n` steps. With
// unit roundoff `u`, `n < 2^32`, `log2` within 2 ulp and `B = 2k + 34 >= |step bits|`: `p` has a
// relative error of at most `2u` and `1 - p >= 1/(2n + 2)`, so one step errs by at most
// `12u(n + 1) + 5uB`, and the running sum adds at most `1.01 u n^2 B`. Hence
// `E <= 2u n (n + 3) B`. `rounding_band` is above `2E` by a factor of 2; inside it every start is
// recomputed by the old loop, so no decision rests on the bound being tight.

/// Width of the band below the threshold in which dropped starts can still decide; `ticks` is the
/// length of the longest sum.
fn rounding_band(width: Width, ticks: u32) -> f64 {
    let n = f64::from(ticks);
    4.0 * f64::EPSILON * n * (n + 3.0) * f64::from(2 * u32::from(width.bits()) + 34)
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
/// Decides `S_t = max_{s <= t} sum_{i=s..t} [log2 p_H(y_i) - log2 2^-k] >= h*`, with the counts of
/// `p_H` restarted at every start `s`. Masked ticks must not be fed. Structural edits do not reset the
/// evidence; only [`EvidenceLock::reset`] (a refutation) does.
#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceLock {
    width: Width,
    window: usize,
    threshold: f64,
    /// Per kept start `s` (the first one and every start whose tick differs from the one before
    /// it): matches, ticks and accumulated bits.
    starts: Vec<(u32, u32, f64)>,
    /// Whether the last scored tick matched. With the lengths in `starts` it gives every tick.
    last_matched: bool,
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
            last_matched: false,
            match_run: 0,
            t_lock: None,
            short_buffer: 0,
            blocked_by_guard: 0,
        }
    }

    /// The window `W_diag(k)` below which the guard buffer is too short.
    #[must_use]
    pub const fn window(&self) -> usize {
        self.window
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
        let _clock =
            crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Lock);
        if self.t_lock.is_some() {
            return false;
        }
        let matched = self.width.normalize(predicted) == self.width.normalize(observed);
        self.match_run = if matched { self.match_run + 1 } else { 0 };
        if self.starts.is_empty() || matched != self.last_matched {
            self.starts.push((0, 0, 0.0));
        }
        self.last_matched = matched;
        let mut evidence = f64::NEG_INFINITY;
        for (matches, ticks, sum) in &mut self.starts {
            *sum += lock_step_bits(self.width, *matches, *ticks, matched);
            *matches += u32::from(matched);
            *ticks += 1;
            evidence = evidence.max(*sum);
        }
        if evidence < self.threshold {
            let ticks = self.starts[0].1;
            if evidence + rounding_band(self.width, ticks) < self.threshold
                || !self.any_start_reaches_threshold()
            {
                return false;
            }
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

    /// Match or mismatch of every tick since the last reset, rebuilt from the kept starts.
    fn history(&self) -> Vec<bool> {
        let total = self.starts.first().map_or(0, |s| s.1);
        let mut matched = vec![false; total as usize];
        let (mut end, mut value) = (matched.len(), self.last_matched);
        for &(_, ticks, _) in self.starts.iter().rev() {
            let begin = (total - ticks) as usize;
            matched[begin..end].fill(value);
            (end, value) = (begin, !value);
        }
        matched
    }

    /// The loop over every start, as it ran on each tick before 2c.
    fn any_start_reaches_threshold(&self) -> bool {
        let history = self.history();
        (0..history.len()).any(|s| {
            let (mut matches, mut sum) = (0u32, 0.0);
            for (ticks, &matched) in (0u32..).zip(&history[s..]) {
                sum += lock_step_bits(self.width, matches, ticks, matched);
                matches += u32::from(matched);
            }
            sum >= self.threshold
        })
    }

    /// Discards the evidence and the lock (after a refutation). Counters are retained.
    pub fn reset(&mut self) {
        self.starts.clear();
        self.last_matched = false;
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

/// Appends one wake tick to the conservation audit, preceded by `InterventionalTick` when ports
/// are masked.
pub(crate) fn record_wake_audit(
    audit: &mut EpistemicTraceCollector,
    masked_ports: u64,
    (predictions, facts): (&[u64], &[u64]),
    (port_scored, rewards): (Vec<bool>, (&[f64], &[f64])),
    comparators: &[ComparatorSite],
    comp_audit_ids: &[u64],
    comp_alt_values: &[u64],
) {
    if masked_ports != 0 {
        audit.push(EpistemicAuditEvent::InterventionalTick { masked_ports });
    }
    let comp_evals = comparators
        .iter()
        .zip(comp_audit_ids)
        .zip(comp_alt_values)
        .map(|((comp, &comp_id), &alt_val)| WakeCompAudit {
            comp_id,
            target_port: comp.target_port,
            alt_val,
        })
        .collect();
    audit.push(EpistemicAuditEvent::WakeTick {
        preds: predictions.to_vec(),
        facts: facts.to_vec(),
        port_scored,
        comp_evals,
        rewards: (rewards.0.to_vec(), rewards.1.to_vec()),
    });
}

/// KT marginal of `matches` in `ticks` Bernoulli trials, in bits:
/// `log2 [Beta(M + 1/2, N - M + 1/2) / Beta(1/2, 1/2)]`.
#[must_use]
pub fn kt_bits(matches: u32, ticks: u32) -> f64 {
    let rising = |n: u32| (0..n).map(|i| (f64::from(i) + 0.5).log2()).sum::<f64>();
    let factorial: f64 = (1..=ticks).map(|t| f64::from(t).log2()).sum();
    rising(matches) + rising(ticks - matches) - factorial
}

/// `log2` Bernoulli likelihood of `(matches, ticks)` at match rate `theta` (`0 log 0 = 0`).
fn bernoulli_bits((matches, ticks): (u32, u32), theta: f64) -> f64 {
    let term = |n: u32, p: f64| {
        if n == 0 { 0.0 } else { f64::from(n) * p.log2() }
    };
    term(matches, theta) + term(ticks - matches, 1.0 - theta)
}

/// `Lambda` of DR #69.4 on passive and do-tick counts `(M, N)`: the KT marginals of both minus the
/// maximum likelihood under `theta_d >= theta_p`.
#[must_use]
pub fn refutation_lambda(passive: (u32, u32), intervened: (u32, u32)) -> f64 {
    let rate = |(m, n): (u32, u32)| {
        if n == 0 {
            0.0
        } else {
            f64::from(m) / f64::from(n)
        }
    };
    let ordered = passive.1 == 0
        || intervened.1 == 0
        || u64::from(intervened.0) * u64::from(passive.1)
            >= u64::from(passive.0) * u64::from(intervened.1);
    let (theta_p, theta_d) = if ordered {
        (rate(passive), rate(intervened))
    } else {
        let pooled = rate((passive.0 + intervened.0, passive.1 + intervened.1));
        (pooled, pooled)
    };
    kt_bits(passive.0, passive.1) + kt_bits(intervened.0, intervened.1)
        - bernoulli_bits(passive, theta_p)
        - bernoulli_bits(intervened, theta_d)
}

/// Threshold `L(H) + log2(j (j + 1))` of the `j`-th test on a port (DR #69.4).
#[must_use]
pub fn refutation_threshold_bits(hypothesis_bits: f64, test_index: u32) -> f64 {
    let j = f64::from(test_index);
    hypothesis_bits + (j * (j + 1.0)).log2()
}

/// Reads `(channel, lag)` of the cone rooted at the `(source, hops)` pairs that drive one boundary
/// port. A boundary read lags the target by one tick plus the registers on its path. `None` when the
/// cone reads a channel through a loop.
#[must_use]
pub fn cone_reads(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> Option<Vec<(u16, u32)>> {
    fn visit(
        circuit: &Circuit,
        src: SignalSource,
        lag: u32,
        path: &mut Vec<NodeId>,
        reads: &mut Vec<(u16, u32)>,
    ) -> Option<()> {
        match src {
            SignalSource::BoundaryIn(channel) => reads.push((channel, lag)),
            // A subcone without boundary inputs reads nothing, loops included.
            SignalSource::NodeOut { .. } if cone_channel_mask(circuit, src) == 0 => {}
            SignalSource::NodeOut { node, .. } => {
                if path.contains(&node) {
                    return None;
                }
                path.push(node);
                let delay = u32::from(matches!(
                    circuit.nodes()[node.index()],
                    Primitive::Delay { .. }
                ));
                for edge in circuit.edges() {
                    if matches!(edge.dst, SignalSink::NodeIn { node: n, .. } if n == node) {
                        let lag = lag + delay + edge_hops(circuit, edge.hops);
                        visit(circuit, edge.src, lag, path, reads)?;
                    }
                }
                path.pop();
            }
        }
        Some(())
    }
    let mut reads = Vec::new();
    for &(src, hops) in roots {
        let lag = 1 + edge_hops(circuit, hops);
        visit(circuit, src, lag, &mut Vec::new(), &mut reads)?;
    }
    Some(reads)
}

/// Counted-tick spacing `s(H) = 1 +` the largest lag between two reads of one channel, the target
/// being a read of channel `port` at lag 0.
#[must_use]
pub fn span_of_reads(port: u16, reads: &[(u16, u32)]) -> u32 {
    let all = || std::iter::once((port, 0)).chain(reads.iter().copied());
    let widest = all()
        .flat_map(|(c, a)| {
            all()
                .filter(move |&(d, _)| c == d)
                .map(move |(_, b)| a.abs_diff(b))
        })
        .max()
        .unwrap_or(0);
    widest + 1
}

/// [`span_of_reads`] of the cone of `port`. `None` when the cone reads a channel through a loop, so
/// no finite spacing exists.
#[must_use]
pub fn hypothesis_span(circuit: &Circuit, port: u16) -> Option<u32> {
    let roots: Vec<(SignalSource, u16)> = circuit
        .edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
        .map(|e| (e.src, e.hops))
        .collect();
    cone_reads(circuit, &roots).map(|reads| span_of_reads(port, &reads))
}

fn edge_hops(circuit: &Circuit, hops: u16) -> u32 {
    match circuit.wire_delay() {
        WireDelayMode::Combinational => 0,
        WireDelayMode::TicksPerHop => u32::from(hops),
    }
}

/// One scored tick of a refutation test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoredTick {
    /// Wake tick.
    pub tick: u64,
    /// Do-tick (a tap in the support of `H` read an overridden sample).
    pub intervened: bool,
    /// Prediction of `H` differed from its value at the predicted natural input (do-ticks only).
    pub changes_prediction: bool,
    /// The prediction equalled the observation.
    pub matched: bool,
}

/// Outcome of a counted tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Intervention lowered the match rate.
    Refuted,
    /// Changed predictions held up under intervention.
    Corroborated,
}

/// One test of one hypothesis `H` on a port (DR #69.4). Nothing acts on it in Phase 2.
#[derive(Clone, Debug, PartialEq)]
pub struct RefutationTest {
    hypothesis_bits: f64,
    threshold: f64,
    span: u32,
    next_counted: u64,
    passive: (u32, u32),
    intervened: (u32, u32),
    changed: (u32, u32),
    ticks: Vec<ScoredTick>,
}

impl RefutationTest {
    /// Test number `test_index` of a hypothesis with code length `hypothesis_bits` and span `span`.
    #[must_use]
    pub fn new(hypothesis_bits: f64, test_index: u32, span: u32) -> Self {
        let mut test = Self::unindexed(hypothesis_bits, span);
        test.set_index(test_index);
        test
    }

    /// A test that has seen no do-tick yet: its threshold is unreachable until
    /// [`Self::set_index`]. Without do-ticks `Lambda <= 0`, so no verdict is lost.
    #[must_use]
    pub const fn unindexed(hypothesis_bits: f64, span: u32) -> Self {
        Self {
            hypothesis_bits,
            threshold: f64::INFINITY,
            span,
            next_counted: 0,
            passive: (0, 0),
            intervened: (0, 0),
            changed: (0, 0),
            ticks: Vec::new(),
        }
    }

    /// Makes this the `test_index`-th test on its port.
    pub fn set_index(&mut self, test_index: u32) {
        self.threshold = refutation_threshold_bits(self.hypothesis_bits, test_index);
    }

    /// `L(H)` of the hypothesis under test, in bits.
    #[must_use]
    pub const fn hypothesis_bits(&self) -> f64 {
        self.hypothesis_bits
    }

    /// Records a tick and, if it is counted (at least `s(H)` after the previous counted tick,
    /// whatever its outcome), evaluates the law.
    pub fn observe(&mut self, tick: ScoredTick) -> Option<Verdict> {
        self.ticks.push(tick);
        if tick.tick < self.next_counted {
            return None;
        }
        self.next_counted = tick.tick + u64::from(self.span);
        let hit = u32::from(tick.matched);
        let count = |c: &mut (u32, u32)| *c = (c.0 + hit, c.1 + 1);
        if tick.intervened {
            count(&mut self.intervened);
            if tick.changes_prediction {
                count(&mut self.changed);
            }
        } else {
            count(&mut self.passive);
        }
        if refutation_lambda(self.passive, self.intervened) >= self.threshold {
            return Some(Verdict::Refuted);
        }
        let missed = (self.changed.1 - self.changed.0, self.changed.1);
        (refutation_lambda(self.passive, missed) >= self.threshold).then_some(Verdict::Corroborated)
    }

    /// Threshold in bits.
    #[must_use]
    pub const fn threshold_bits(&self) -> f64 {
        self.threshold
    }

    /// Every tick of the test, counted or not.
    #[must_use]
    pub fn ticks(&self) -> &[ScoredTick] {
        &self.ticks
    }
}

/// Per-port test bookkeeping of one episode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortTests {
    started: u32,
    span_unbounded: u64,
}

impl PortTests {
    /// Starts the next test of the cone of `port`; a cone without finite span is not tested and
    /// counts in `refutation_span_unbounded`.
    pub fn start(
        &mut self,
        circuit: &Circuit,
        port: u16,
        hypothesis_bits: f64,
    ) -> Option<RefutationTest> {
        let Some(span) = hypothesis_span(circuit, port) else {
            self.span_unbounded += 1;
            return None;
        };
        self.started += 1;
        Some(RefutationTest::new(hypothesis_bits, self.started, span))
    }

    /// `refutation_span_unbounded`.
    #[must_use]
    pub const fn refutation_span_unbounded(&self) -> u64 {
        self.span_unbounded
    }
}

/// One refutation: the refuting test with its context and aftermath (DR #69.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterexample {
    /// Cone signature of the refuted hypothesis, every `Split` bypassed (DR #70.17).
    pub signature: String,
    /// The refuted law: its cone as a circuit that drives the port, for its price `L(H_j)` (taken
    /// with every `Split` bypassed) and its predictions (DR #70.21(4)). It keeps its `Split` nodes,
    /// which a circuit needs to run.
    pub law: Circuit,
    /// Index of the refuting test on the port.
    pub test_index: u32,
    /// Every tick of the refuting test, matches and misses.
    pub ticks: Vec<ScoredTick>,
    /// Frames before the test, newest last (at most `W_obs(k)`).
    pub context: Vec<Vec<u64>>,
    /// Frames from the first test tick through `t`, the last overridden tick the test read.
    pub test_frames: Vec<Vec<u64>>,
    /// Frames `t+1..=t+L+1` after the last probe at `t`, `L = deepening_max_lag` (DR #70.16).
    pub after_last_probe: Vec<Vec<u64>>,
    /// Overridden-channel mask of each frame of `context ++ test_frames ++ after_last_probe`.
    pub masks: Vec<u64>,
}

/// Removal edits under the exclusion rule at one site (DR #70.21).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalSiteCounts {
    /// Removal site.
    pub site: String,
    /// Edits that would leave a new law on a port with a stored or a pending entry.
    pub judged: u64,
    /// Excluded cones or comparator arms removed with their edit.
    pub remnants_removed: u64,
    /// Edits not committed because an entry of the port waited for its tail.
    pub deferred_pending: u64,
    /// `removal_gate_unpaid`: edits not committed because a replay could not be paid.
    pub removal_gate_unpaid: u64,
}

/// Counterexamples of one scored port, `floor(T_wake / W_diag(k))` entries (DR #69.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterexampleBuffer {
    capacity: usize,
    context_frames: usize,
    tail_frames: usize,
    entries: VecDeque<Counterexample>,
    evictions: u64,
}

impl CounterexampleBuffer {
    /// Creates the buffer of a port of `width` for an episode of `wake_ticks` wake ticks.
    #[must_use]
    pub fn new(
        width: Width,
        wake_ticks: u64,
        economy: &EconomyConfig,
        growth: &GrowthConfig,
    ) -> Self {
        Self {
            capacity: wake_ticks as usize / effective_diagnostic_window(width, growth).max(1),
            context_frames: observation_horizon_for_width(width, economy, growth),
            tail_frames: usize::from(growth.deepening_max_lag) + 1,
            entries: VecDeque::new(),
            evictions: 0,
        }
    }

    /// Stores one entry, trimming context and tail to their bounds. Overflow evicts the oldest
    /// entry and counts: each refutation resets the lock evidence, so it is a defect.
    pub fn push(&mut self, mut entry: Counterexample) {
        let stale = entry.context.len().saturating_sub(self.context_frames);
        entry.context.drain(..stale);
        entry.after_last_probe.truncate(self.tail_frames);
        entry.masks.drain(..stale.min(entry.masks.len()));
        let frames = entry.context.len() + entry.test_frames.len() + entry.after_last_probe.len();
        entry.masks.truncate(frames);
        self.entries.push_back(entry);
        if self.entries.len() > self.capacity {
            self.entries.pop_front();
            self.evictions += 1;
        }
    }

    /// Frames of a complete tail, `deepening_max_lag + 1`.
    #[must_use]
    pub const fn tail_frames(&self) -> usize {
        self.tail_frames
    }

    /// Bound of the context, `W_obs(k)`.
    #[must_use]
    pub const fn context_frames(&self) -> usize {
        self.context_frames
    }

    /// Derived capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Stored entries, oldest first.
    #[must_use]
    pub const fn entries(&self) -> &VecDeque<Counterexample> {
        &self.entries
    }

    /// `counterexample_buffer_evictions` (must be 0).
    #[must_use]
    pub const fn counterexample_buffer_evictions(&self) -> u64 {
        self.evictions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SeedBank;
    use crate::structural::sleep::verify_epistemic_mdl_conservation;
    use crate::structural::{ArkheLearner, GrowthConfig};
    use crate::substrate::{Width, WireDelayMode};

    /// The key `g61_self_intervened_reward_abs_max` is read from the rewards in the audit: a
    /// nonzero one on a masked port or comparator shows, one on an unmasked port does not.
    #[test]
    fn a_planted_masked_reward_is_read_from_the_audit() {
        let mut learner = ArkheLearner::new_heterogeneous_with_config(
            vec![Width::new(2).unwrap(); 2],
            vec![Width::new(2).unwrap(); 2],
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig::default(),
            SeedBank::new(0),
        )
        .unwrap();
        learner.enable_epistemic_audit();
        let audit = learner.take_epistemic_audit().unwrap();
        let max_of = |masked: u64, port: [f64; 2], comparator: f64| {
            let mut planted = audit.clone();
            record_wake_audit(
                &mut planted,
                masked,
                (&[0, 0], &[0, 0]),
                (vec![false; 2], (&port, &[])),
                &[],
                &[],
                &[],
            );
            if let Some(EpistemicAuditEvent::WakeTick {
                comp_evals,
                rewards,
                ..
            }) = planted.events.last_mut()
            {
                comp_evals.push(WakeCompAudit {
                    comp_id: 0,
                    target_port: 1,
                    alt_val: 0,
                });
                rewards.1.push(comparator);
            }
            verify_epistemic_mdl_conservation(&planted, &learner, 1).masked_reward_abs_max
        };
        assert_eq!(max_of(0b10, [3.0, 0.0], 0.0), 0.0);
        assert_eq!(max_of(0b10, [0.0, -0.5], 0.0), 0.5);
        assert_eq!(max_of(0b10, [0.0, 0.0], 0.25), 0.25);
        assert_eq!(max_of(0, [1.0, 1.0], 1.0), 0.0);
    }
}

#[cfg(test)]
#[path = "interventions_tests.rs"]
mod lock_tests;
