//! The per-task table of event-driven search that suite reports carry (DR #74 D4, DR #75.3, plan
//! 3.3), and the true period of the stream a port predicts.
//!
//! The table is report only: no gate, exclusion, budget, ledger count or binding reads it. It is
//! empty, and so absent from a report, while the switch is off.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::env::generator::{EpsilonMachineScope, FiniteStateGenerator, FiniteStateSpec};
use crate::env::interactive_tasks::{M6Generator, M6TaskKind};
use crate::structural::learner::{ArkheLearner, EventSearchPort, EventSearchTelemetry};

/// Smallest `d >= 1` with `cycle[i] == cycle[(i + d) % len]` for every `i`; `cycle` is one whole
/// cycle of a periodic stream, so `d` divides its length.
fn cycle_period<T: PartialEq>(cycle: &[T]) -> u32 {
    let len = cycle.len();
    let repeats = |d: usize| (0..len).all(|i| cycle[i] == cycle[(i + d) % len]);
    let period = (1..len).find(|&d| len.is_multiple_of(d) && repeats(d));
    u32::try_from(period.unwrap_or(len)).unwrap_or(u32::MAX)
}

/// The emitted frames of one cycle of a clean law, after its transient; `None` if it is not
/// stationary.
fn cycle_frames(spec: &FiniteStateSpec) -> Option<Vec<&[u64]>> {
    if spec.scope != EpsilonMachineScope::StationaryProcess {
        return None;
    }
    let mut visited = BTreeMap::new();
    let mut trajectory = Vec::new();
    let mut state = spec.initial_state;
    let start = loop {
        if let Some(&first) = visited.get(&state) {
            break first;
        }
        visited.insert(state, trajectory.len());
        trajectory.push(state);
        state = spec.transitions[state].0;
    };
    Some(
        trajectory[start..]
            .iter()
            .map(|&s| spec.transitions[s].1.as_slice())
            .collect(),
    )
}

/// The period of `symbol` of each frame of the law's cycle.
fn law_period(spec: &FiniteStateSpec, symbol: impl Fn(&[u64]) -> u64) -> Option<u32> {
    let cycle: Vec<u64> = cycle_frames(spec)?.into_iter().map(symbol).collect();
    Some(cycle_period(&cycle))
}

/// The true period of each channel of a clean law.
#[must_use]
pub fn spec_periods(spec: &FiniteStateSpec) -> Vec<Option<u32>> {
    (0..usize::from(spec.channels))
        .map(|c| law_period(spec, |frame| spec.width.normalize(frame[c])))
        .collect()
}

/// The true period of one bit of one channel, which a bit-sliced port predicts.
#[must_use]
pub fn spec_bit_period(spec: &FiniteStateSpec, channel: usize, bit: u8) -> Option<u32> {
    law_period(spec, |frame| (frame[channel] >> bit) & 1)
}

/// The true period of each channel of a generator; empty if its law cannot be exported.
#[must_use]
pub fn generator_periods<G: FiniteStateGenerator + ?Sized>(generator: &G) -> Vec<Option<u32>> {
    generator
        .to_finite_state_spec()
        .map_or_else(|_| Vec::new(), |spec| spec_periods(&spec))
}

/// Frames before the passive `m6` stream is periodic: its delay lines are two ticks deep.
const M6_PASSIVE_TRANSIENT: usize = 4;
/// Upper bound on the states of a passive `m6` law: the 7-bit driver's, or the pattern's.
const M6_PASSIVE_STATES: usize = 128;

/// The true period of each channel of the passive stream of an `m6` task. The interactive
/// generators export no table, but their passive law is a finite-state one, walked here. `C4`
/// answers the learner's queries, so it has none.
#[must_use]
pub fn passive_periods(generator: &M6Generator) -> Vec<Option<u32>> {
    let kind = generator.kind();
    if kind == M6TaskKind::ActiveQueryTransducer {
        return Vec::new();
    }
    let mut twin = generator.clone();
    let channels = usize::from(kind.channels());
    let mut frame = vec![0u64; channels];
    for _ in 0..M6_PASSIVE_TRANSIENT {
        twin.next_clean_frame(&mut frame);
    }
    // A period of at most `M6_PASSIVE_STATES` that holds over twice as many ticks is the stream's.
    let frames: Vec<Vec<u64>> = (0..3 * M6_PASSIVE_STATES)
        .map(|_| {
            twin.next_clean_frame(&mut frame);
            frame.clone()
        })
        .collect();
    (0..channels)
        .map(|c| {
            (1..=M6_PASSIVE_STATES)
                .find(|&d| (0..2 * M6_PASSIVE_STATES).all(|t| frames[t][c] == frames[t + d][c]))
                .map(|d| d as u32)
        })
        .collect()
}

/// The period of each channel of a clean stream that has no exported law (the `m5` mixed-width
/// streams): the smallest `d` that repeats over the whole stream after its transient, seen at
/// least four times.
#[must_use]
pub fn stream_periods(frames: &[Vec<u64>]) -> Vec<Option<u32>> {
    let tail = &frames[M6_PASSIVE_TRANSIENT.min(frames.len())..];
    (0..tail.first().map_or(0, Vec::len))
        .map(|c| {
            (1..=tail.len() / 4)
                .find(|&d| (d..tail.len()).all(|t| tail[t][c] == tail[t - d][c]))
                .and_then(|d| u32::try_from(d).ok())
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
struct PortRun {
    width: u8,
    search: EventSearchPort,
    period: Option<u32>,
}

/// What one learner run contributes to the table; empty while the switch is off.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventRun {
    ports: Vec<PortRun>,
}

impl EventRun {
    /// Reads `learner` at the point where its cliff summary is made. `periods` gives the true
    /// period of the stream each port predicts, by port; a port past its end has none.
    #[must_use]
    pub fn of(learner: &ArkheLearner, periods: impl FnOnce() -> Vec<Option<u32>>) -> Self {
        let circuit = learner.editable().circuit();
        Self::from_ports(
            learner.event_search_telemetry(),
            |port| circuit.output_width(port).bits(),
            periods,
        )
    }

    /// Sets the true periods, by port, of a run read where they were not yet known.
    pub fn set_periods(&mut self, periods: impl FnOnce() -> Vec<Option<u32>>) {
        if self.ports.is_empty() {
            return;
        }
        let periods = periods();
        for port in &mut self.ports {
            let index = usize::from(port.search.port);
            port.period = periods.get(index).copied().flatten();
        }
    }

    /// As [`Self::of`], from the port telemetry an arm record holds.
    #[must_use]
    pub fn from_ports(
        ports: Vec<EventSearchPort>,
        width: impl Fn(u16) -> u8,
        periods: impl FnOnce() -> Vec<Option<u32>>,
    ) -> Self {
        if ports.is_empty() {
            return Self::default();
        }
        let periods = periods();
        let ports = ports
            .into_iter()
            .map(|search| PortRun {
                width: width(search.port),
                period: periods.get(usize::from(search.port)).copied().flatten(),
                search,
            })
            .collect();
        Self { ports }
    }
}

/// The key of one row. The arm is in it because some runs are forks of others and share their
/// first ticks, so rows of different arms are not independent and are not summed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EventRowKey {
    /// Gate or run family.
    pub family: String,
    pub arm: String,
    pub task: String,
    pub width: u8,
    pub regime: String,
    pub port: u16,
}

/// The true period of a row's port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruePeriod {
    Period(u32),
    /// The seeds of the row have different periods.
    Varies,
    NotApplicable,
}

/// The values of one row, seeds summed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRowValues {
    /// Learner runs summed.
    pub runs: u64,
    pub counters: EventSearchTelemetry,
    /// Suspensions by the delay count of the accepted ring.
    pub suspended_ring_delays: BTreeMap<u32, u64>,
    pub true_period: TruePeriod,
    /// Suspensions with a ring whose delay count is not the run's true period; `None` without one.
    pub wrong_rings_suspended: Option<u64>,
}

impl EventRowValues {
    fn of(run: &PortRun) -> Self {
        let delays = &run.search.suspended_ring_delays;
        Self {
            runs: 1,
            counters: run.search.counters,
            suspended_ring_delays: delays.clone(),
            true_period: run
                .period
                .map_or(TruePeriod::NotApplicable, TruePeriod::Period),
            wrong_rings_suspended: run.period.map(|period| {
                delays
                    .iter()
                    .filter(|&(&d, _)| d != period)
                    .map(|(_, &n)| n)
                    .sum()
            }),
        }
    }

    /// Commutative and associative; "not applicable" absorbs.
    fn add(&mut self, other: &Self) {
        self.runs += other.runs;
        add_counters(&mut self.counters, &other.counters);
        for (&delays, &n) in &other.suspended_ring_delays {
            *self.suspended_ring_delays.entry(delays).or_default() += n;
        }
        self.true_period = match (self.true_period, other.true_period) {
            (TruePeriod::NotApplicable, _) | (_, TruePeriod::NotApplicable) => {
                TruePeriod::NotApplicable
            }
            (a, b) if a == b => a,
            _ => TruePeriod::Varies,
        };
        self.wrong_rings_suspended = self
            .wrong_rings_suspended
            .zip(other.wrong_rings_suspended)
            .map(|(a, b)| a + b);
    }
}

fn add_counters(into: &mut EventSearchTelemetry, from: &EventSearchTelemetry) {
    // Destructured so that a new counter cannot be left out.
    let EventSearchTelemetry {
        suspensions,
        wakes_law,
        wakes_epoch,
        wakes_library,
        wake_tests,
        suspended_ticks,
        truncated_suspensions,
        lock_guard_short_buffer,
        lock_blocked_by_growth_guard,
    } = *from;
    into.suspensions += suspensions;
    into.wakes_law += wakes_law;
    into.wakes_epoch += wakes_epoch;
    into.wakes_library += wakes_library;
    into.wake_tests += wake_tests;
    into.suspended_ticks += suspended_ticks;
    into.truncated_suspensions += truncated_suspensions;
    into.lock_guard_short_buffer += lock_guard_short_buffer;
    into.lock_blocked_by_growth_guard += lock_blocked_by_growth_guard;
}

/// Rows sorted by key. Merging is integer sums, so the order of runs and threads does not matter.
/// It serialises as a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventTable {
    rows: BTreeMap<EventRowKey, EventRowValues>,
}

impl EventTable {
    /// Adds one learner run under its labels.
    pub fn record(&mut self, family: &str, arm: &str, task: &str, regime: &str, run: &EventRun) {
        for port in &run.ports {
            let key = EventRowKey {
                family: family.to_owned(),
                arm: arm.to_owned(),
                task: task.to_owned(),
                width: port.width,
                regime: regime.to_owned(),
                port: port.search.port,
            };
            self.add_row(key, EventRowValues::of(port));
        }
    }

    fn add_row(&mut self, key: EventRowKey, values: EventRowValues) {
        match self.rows.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(values);
            }
            Entry::Occupied(mut slot) => slot.get_mut().add(&values),
        }
    }

    /// Adds every row of `other`.
    pub fn merge(&mut self, other: &Self) {
        for (key, values) in &other.rows {
            self.add_row(key.clone(), values.clone());
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Rows in key order.
    pub fn rows(&self) -> impl Iterator<Item = (&EventRowKey, &EventRowValues)> {
        self.rows.iter()
    }
}

const VARIES: &str = "varies";
const NOT_APPLICABLE: &str = "not applicable";

/// A number, or the word that says why there is none.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum NumberOr {
    Number(u64),
    Word(String),
}

#[derive(Serialize, Deserialize)]
struct Row {
    #[serde(flatten)]
    key: EventRowKey,
    runs: u64,
    #[serde(flatten)]
    counters: EventSearchTelemetry,
    suspended_ring_delays: BTreeMap<String, u64>,
    true_period: NumberOr,
    wrong_rings_suspended: NumberOr,
}

impl Serialize for EventTable {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.rows.iter().map(|(key, v)| {
            Row {
                key: key.clone(),
                runs: v.runs,
                counters: v.counters,
                suspended_ring_delays: v
                    .suspended_ring_delays
                    .iter()
                    .map(|(d, &n)| (d.to_string(), n))
                    .collect(),
                true_period: match v.true_period {
                    TruePeriod::Period(d) => NumberOr::Number(d.into()),
                    TruePeriod::Varies => NumberOr::Word(VARIES.to_owned()),
                    TruePeriod::NotApplicable => NumberOr::Word(NOT_APPLICABLE.to_owned()),
                },
                wrong_rings_suspended: v.wrong_rings_suspended.map_or_else(
                    || NumberOr::Word(NOT_APPLICABLE.to_owned()),
                    NumberOr::Number,
                ),
            }
        }))
    }
}

impl<'de> Deserialize<'de> for EventTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut table = Self::default();
        for row in Vec::<Row>::deserialize(deserializer)? {
            let mut delays = BTreeMap::new();
            for (d, n) in row.suspended_ring_delays {
                delays.insert(d.parse().map_err(D::Error::custom)?, n);
            }
            let true_period = match row.true_period {
                NumberOr::Number(d) => {
                    TruePeriod::Period(u32::try_from(d).map_err(D::Error::custom)?)
                }
                NumberOr::Word(w) if w == VARIES => TruePeriod::Varies,
                NumberOr::Word(_) => TruePeriod::NotApplicable,
            };
            let values = EventRowValues {
                runs: row.runs,
                counters: row.counters,
                suspended_ring_delays: delays,
                true_period,
                wrong_rings_suspended: match row.wrong_rings_suspended {
                    NumberOr::Number(n) => Some(n),
                    NumberOr::Word(_) => None,
                },
            };
            table.add_row(row.key, values);
        }
        Ok(table)
    }
}

#[cfg(test)]
#[path = "event_table_tests.rs"]
mod tests;
