//! Event-driven search (DR #74 D4): a locked port whose complete search found nothing stops
//! searching for new candidates until the wake law, an edit or a library change.
//!
//! Each port has its own suspension [`EvidenceLock`], separate from the locks of `m6`. Excision,
//! pruning, the comparator handoff, Stage 3 and sleep do not look at anything here.

use std::collections::{BTreeMap, VecDeque};

use super::*;
use crate::metrics::mdl::MacroDef;
use crate::structural::action::cone_code_bits;
use crate::structural::graph_edit::source_has_cycle;
use crate::structural::growth::progressive_lag_bands;
use crate::structural::interventions::{EvidenceLock, refutation_threshold_bits};

/// Counters of one port's event-driven search. All are zero until the switch is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSearchTelemetry {
    pub suspensions: u64,
    /// Firings of the wake law, each of which also resets the port's suspension lock.
    pub wakes_law: u64,
    /// Suspensions ended by a structure-epoch change.
    pub wakes_epoch: u64,
    /// Suspensions ended by an axiom-library change.
    pub wakes_library: u64,
    /// Tests opened; one test lasts from a lock to the reset of that lock.
    pub wake_tests: u64,
    /// Observed ticks that ended with the port suspended.
    pub suspended_ticks: u64,
    /// Suspensions whose complete search had a truncated candidate list.
    pub truncated_suspensions: u64,
    pub lock_guard_short_buffer: u64,
    pub lock_blocked_by_growth_guard: u64,
}

/// Telemetry of one port, as a report lists it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventSearchPort {
    pub port: u16,
    #[serde(flatten)]
    pub counters: EventSearchTelemetry,
    /// Suspensions of this port by the delay count of its accepted ring (ports with no ring are
    /// not listed). A harness that knows the true period counts the wrong rings from this.
    pub suspended_ring_delays: BTreeMap<u32, u64>,
}

/// What one Stage-2 search of a port did, filled in by the search.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SearchRun {
    /// The port was suspended, so the search for new candidates did not run.
    pub suspended: bool,
    /// A candidate (or a handoff) was proposed, whether or not it was committed.
    pub found: bool,
    /// A part returned an error.
    pub failed: bool,
    /// A part was cut by a budget or a replay bound, or a macro screen was skipped.
    pub cut: bool,
    pub bands_run: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
struct Suspension {
    epoch: u64,
    library: Vec<MacroDef>,
}

/// State of one port: the suspension lock, its wake test and the suspension.
#[derive(Clone, Debug)]
pub struct EventSearch {
    lock: EvidenceLock,
    /// Matches of the last `W_diag(k)` scored ticks, for the locked rate.
    recent: VecDeque<bool>,
    wake: Option<WakeTest>,
    suspended: Option<Suspension>,
    telemetry: EventSearchTelemetry,
    ring_delays: BTreeMap<u32, u64>,
}

impl EventSearch {
    fn new(width: Width, window: usize) -> Self {
        Self {
            lock: EvidenceLock::new(width, window),
            recent: VecDeque::with_capacity(window),
            wake: None,
            suspended: None,
            telemetry: EventSearchTelemetry::default(),
            ring_delays: BTreeMap::new(),
        }
    }

    fn telemetry(&self) -> EventSearchTelemetry {
        EventSearchTelemetry {
            lock_guard_short_buffer: self.lock.lock_guard_short_buffer(),
            lock_blocked_by_growth_guard: self.lock.lock_blocked_by_growth_guard(),
            ..self.telemetry
        }
    }

    /// Discards the lock, its test and the suspension. Counters are retained.
    fn reset(&mut self) {
        self.lock.reset();
        self.recent.clear();
        self.wake = None;
        self.suspended = None;
    }
}

// The wake law (DR #74 D4, in the form of DR #69.4, on the match indicator of DR #69.2 ticks).
//
// Locked rate: `theta = (M + 1/2) / (W + 1)` on the `M` matches of the last `W = W_diag(k)` scored
// ticks up to the lock. It is fixed for the test. One test: it opens at a lock and ends when the
// lock is reset, by this law or by a refutation; `j` counts the tests of the port. Edits and masked
// ticks do not end it. At each later scored tick `t` the law fires when, for some start `s` after
// the lock tick, `F(s) = KT(m, e) - log2 [theta^m (1 - theta)^e] >= L_min + log2 j(j+1)`, with `m`
// matches and `e` mismatches in `s..=t`. `L_min` is the code length of a one-wire law, the shortest
// circuit that can be added to a port.
//
// Why only the hull is searched. `KT(m, e) = log2 B(m + 1/2, e + 1/2) - log2 B(1/2, 1/2)`, and the
// Beta function is log-convex in its two arguments (Hölder), so `F` is convex in `(m, e)`: the null
// term is linear. A convex function takes its maximum over a finite set at a vertex of the set's
// convex hull. With `P_i` the matches in the first `i` ticks after the lock, the start after tick
// `i` has `(m, e)` equal to an affine image of `(t, P_t) - (i, P_i)`, so its maximiser is a hull
// vertex of the points `(i, P_i)`, `i < t`. Both chains are kept by the monotone-chain rule in
// exact integers; each tick costs the hull size, which is `O(t^(2/3))` at worst for a path of
// unit steps, not `O(t)`.
//
// Rounding. `F` is a function of the two counts alone, read from prefix tables that only grow, so
// the plain loop over every start gets the same bits for the same start. A start off the hull has
// `float(s) <= F(s) + E <= F(v) + E <= float(v) + 2E` for a vertex `v`, where `E` bounds the error
// of `F`. `band` is above `2E`; inside it every start is evaluated, so no decision rests on the
// bound being tight.
#[derive(Clone, Debug)]
pub(super) struct WakeTest {
    hit_bits: f64,
    miss_bits: f64,
    pub(super) threshold: f64,
    /// `P_i` for `i` in `0..=t`.
    matches: Vec<u32>,
    lower: Vec<(u32, u32)>,
    upper: Vec<(u32, u32)>,
    /// `sum_{i<c} log2(i + 1/2)` and `sum_{i=1..=n} log2 i`.
    rising: Vec<f64>,
    factorial: Vec<f64>,
}

/// Twice the signed area of `(o, a, p)`: positive for a left turn.
fn turn(o: (u32, u32), a: (u32, u32), p: (u32, u32)) -> i64 {
    let d = |to: (u32, u32)| {
        (
            i64::from(to.0) - i64::from(o.0),
            i64::from(to.1) - i64::from(o.1),
        )
    };
    let ((ax, ay), (px, py)) = (d(a), d(p));
    ax * py - ay * px
}

impl WakeTest {
    pub(super) fn new(rate: f64, threshold: f64) -> Self {
        Self {
            hit_bits: rate.log2(),
            miss_bits: (1.0 - rate).log2(),
            threshold,
            matches: vec![0],
            lower: Vec::new(),
            upper: Vec::new(),
            rising: vec![0.0],
            factorial: vec![0.0],
        }
    }

    /// `F` of the suffix with `m` matches in `n` ticks.
    fn evidence(&self, m: u32, n: u32) -> f64 {
        let e = n - m;
        self.rising[m as usize] + self.rising[e as usize]
            - self.factorial[n as usize]
            - (f64::from(m) * self.hit_bits + f64::from(e) * self.miss_bits)
    }

    /// Feeds one scored tick after the lock; `true` when the law fires.
    pub(super) fn observe(&mut self, matched: bool) -> bool {
        let t = (self.matches.len() - 1) as u32;
        let before = self.matches[t as usize];
        let point = (t, before);
        while let [.., o, a] = self.lower[..]
            && turn(o, a, point) <= 0
        {
            self.lower.pop();
        }
        self.lower.push(point);
        while let [.., o, a] = self.upper[..]
            && turn(o, a, point) >= 0
        {
            self.upper.pop();
        }
        self.upper.push(point);
        let after = before + u32::from(matched);
        self.matches.push(after);
        let n = t + 1;
        self.rising
            .push(self.rising[t as usize] + (f64::from(t) + 0.5).log2());
        self.factorial
            .push(self.factorial[t as usize] + f64::from(n).log2());

        let best = self
            .lower
            .iter()
            .chain(&self.upper)
            .map(|&(i, p)| self.evidence(after - p, n - i))
            .fold(f64::NEG_INFINITY, f64::max);
        if best >= self.threshold {
            return true;
        }
        let steps = f64::from(n);
        let band = 16.0
            * f64::EPSILON
            * steps
            * steps
            * ((steps + 1.0).log2() - self.hit_bits - self.miss_bits + 2.0);
        best + band >= self.threshold && self.any_start()
    }

    /// The plain loop over every start.
    pub(super) fn any_start(&self) -> bool {
        let n = (self.matches.len() - 1) as u32;
        let last = self.matches[n as usize];
        (0..n).any(|i| self.evidence(last - self.matches[i as usize], n - i) >= self.threshold)
    }

    #[cfg(test)]
    pub(super) fn hull_size(&self) -> usize {
        self.lower.len() + self.upper.len()
    }
}

/// Delay nodes of the cone of `port`, when that cone holds a loop.
fn accepted_ring_delays(circuit: &Circuit, port: u16) -> Option<u32> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<NodeId> = circuit
        .edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
        .filter_map(|e| match e.src {
            SignalSource::NodeOut { node, .. } => Some(node),
            SignalSource::BoundaryIn(_) => None,
        })
        .collect();
    let mut ring = false;
    while let Some(node) = stack.pop() {
        if !seen.insert(node) {
            continue;
        }
        for edge in circuit.edges() {
            if let (SignalSink::NodeIn { node: dst, .. }, SignalSource::NodeOut { node: src, .. }) =
                (edge.dst, edge.src)
                && dst == node
            {
                ring |= source_has_cycle(circuit, edge.src);
                stack.push(src);
            }
        }
    }
    let delays = seen
        .iter()
        .filter(|n| matches!(circuit.nodes()[n.index()], Primitive::Delay { .. }))
        .count();
    ring.then_some(delays as u32)
}

impl ArkheLearner {
    fn library_is(&self, defs: &[MacroDef]) -> bool {
        let entries = &self.editable.axiom_library().entries;
        entries.len() == defs.len() && entries.iter().zip(defs).all(|(e, d)| e.def == *d)
    }

    /// Whether the search for new candidates of `port` is suspended now.
    pub(super) fn search_suspended(&self, port: usize) -> bool {
        self.port_states[port]
            .event
            .as_ref()
            .and_then(|e| e.suspended.as_ref())
            .is_some_and(|s| {
                s.epoch == self.editable.structure_epoch() && self.library_is(&s.library)
            })
    }

    /// Suspends `port` when it is locked and `run` was a complete search that found nothing on a
    /// full window of the current structure epoch. `deepens` says whether deeper lag bands apply.
    pub(super) fn note_search(&mut self, port: usize, run: SearchRun, deepens: bool) {
        if !self.growth_config.event_driven_search {
            return;
        }
        let epoch = self.editable.structure_epoch();
        let horizon = self.obs_horizon();
        let in_epoch = self
            .obs_window
            .len()
            .checked_sub(horizon)
            .is_some_and(|at| {
                self.obs_window
                    .state_snapshot_at(at)
                    .is_some_and(|(e, _)| e == epoch)
            });
        let bands = if deepens {
            progressive_lag_bands(&self.growth_config).len()
        } else {
            0
        };
        let complete = !run.suspended
            && !run.found
            && !run.failed
            && !run.cut
            && run.bands_run >= bands
            && in_epoch;
        let circuit = self.editable.circuit();
        let delays = accepted_ring_delays(circuit, port as u16);
        let library: Vec<MacroDef> = self.editable.axiom_library().level0_palette_defs();
        let Some(event) = self.port_states[port].event.as_mut() else {
            return;
        };
        if !complete || event.lock.t_lock().is_none() || event.suspended.is_some() {
            return;
        }
        event.suspended = Some(Suspension { epoch, library });
        event.telemetry.suspensions += 1;
        event.telemetry.truncated_suspensions += u64::from(run.truncated);
        if let Some(delays) = delays {
            *event.ring_delays.entry(delays).or_default() += 1;
        }
        self.publish_event_telemetry(port);
    }

    fn publish_event_telemetry(&mut self, port: usize) {
        let state = &mut self.port_states[port];
        state.growth_telemetry.event_search = state.event.as_ref().map(|e| e.telemetry());
    }

    /// A refutation at `port` resets its suspension lock as well (DR #69.2).
    pub(super) fn reset_event_lock(&mut self, port: usize) {
        if let Some(event) = self.port_states[port].event.as_mut() {
            event.reset();
        }
    }

    /// Ends stale suspensions, then feeds the wake test or the suspension lock of every port with
    /// the observed tick. Ports in `masked` are not fed.
    pub(super) fn feed_event_search(&mut self, predictions: &[u64], truth: &[u64], masked: u64) {
        let epoch = self.editable.structure_epoch();
        for p in 0..self.port_states.len() {
            let port = p as u16;
            let width = self.editable.circuit().output_width(port);
            let window = effective_diagnostic_window(width, &self.growth_config);
            let mut event = self.port_states[p]
                .event
                .take()
                .unwrap_or_else(|| Box::new(EventSearch::new(width, window)));
            if let Some(s) = &event.suspended {
                if s.epoch != epoch {
                    event.telemetry.wakes_epoch += 1;
                    event.suspended = None;
                } else if !self.library_is(&s.library) {
                    event.telemetry.wakes_library += 1;
                    event.suspended = None;
                }
            }
            if p >= 64 || (masked >> p) & 1 == 0 {
                self.feed_port(&mut event, port, predictions[p], truth[p]);
            }
            event.telemetry.suspended_ticks += u64::from(event.suspended.is_some());
            self.port_states[p].event = Some(event);
            self.publish_event_telemetry(p);
        }
    }

    fn feed_port(&self, event: &mut EventSearch, port: u16, predicted: u64, observed: u64) {
        let width = self.editable.circuit().output_width(port);
        let matched = width.normalize(predicted) == width.normalize(observed);
        if let Some(wake) = event.wake.as_mut() {
            if wake.observe(matched) {
                event.telemetry.wakes_law += 1;
                event.reset();
            }
            return;
        }
        let window = event.lock.window();
        if event.recent.len() == window {
            event.recent.pop_front();
        }
        event.recent.push_back(matched);
        let locked = event.lock.observe(self.tick, predicted, observed, || {
            self.lock_growth_guard(port, window)
        });
        if locked {
            event.telemetry.wake_tests += 1;
            let matches = event.recent.iter().filter(|&&m| m).count();
            let rate = (matches as f64 + 0.5) / (event.recent.len() as f64 + 1.0);
            let circuit = self.editable.circuit();
            let shortest = cone_code_bits(
                circuit,
                port,
                &[(SignalSource::BoundaryIn(0), 0)],
                self.economy_config.split_code_tax,
            );
            let test = u32::try_from(event.telemetry.wake_tests).unwrap_or(u32::MAX);
            event.wake = Some(WakeTest::new(
                rate,
                refutation_threshold_bits(shortest, test),
            ));
        }
    }

    /// Per-port telemetry of the event-driven search; empty while the switch is off.
    #[must_use]
    pub fn event_search_telemetry(&self) -> Vec<EventSearchPort> {
        self.port_states
            .iter()
            .enumerate()
            .filter_map(|(p, state)| {
                state.event.as_ref().map(|e| EventSearchPort {
                    port: p as u16,
                    counters: e.telemetry(),
                    suspended_ring_delays: e.ring_delays.clone(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "event_search_tests.rs"]
mod tests;
