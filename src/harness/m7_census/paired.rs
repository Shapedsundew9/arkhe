//! `G7a.3`: each unit runs twice in one binary, event-driven search off and on, same seed.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Serialize;

use super::periods::{HORIZON, NOISE_EPSILON, balanced_motif};
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment, TierGenerator};
use crate::metrics::mdl::facts_code_bits;
use crate::rng::SeedBank;
use crate::stats::GateRegime;
use crate::stats::{PairedEffectSuiteAudit, PairedEffectTest};
use crate::structural::learner::EventSearchPort;
use crate::structural::{ArkheLearner, EconomyConfig, GrowthConfig};
use crate::substrate::{Width, WireDelayMode};

const PERIODS: [usize; 3] = [2, 3, 6];
const WIDTHS: [u8; 3] = [1, 2, 4];
/// The change of law, when a cell has one, comes after this many ticks.
const CHANGE_TICK: u64 = HORIZON / 2;
/// Holm family-wise error per stratum.
const ALPHA: f64 = 0.01;
/// Non-inferiority margin and `pi_max` of the Clean and the Noisy stratum (plan of M7a).
const CLEAN: (f64, f64) = (1e-9, 0.10);
const NOISY: (f64, f64) = (0.05, 0.15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Cell {
    noisy: bool,
    change: bool,
    period: usize,
    k: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Record {
    #[serde(flatten)]
    cell: Cell,
    seed: u64,
    /// Bits per tick of the predictions against the observations, over the whole run.
    loss_off: f64,
    loss_on: f64,
    /// Ticks from the change to the first tick on which the port suspended at the change was
    /// not suspended, or was woken.
    wake_delay: Option<u64>,
    /// Suspended at the change and still suspended at the horizon.
    missed_wake: bool,
    suspensions: u64,
    wakes_law: u64,
    wakes_epoch: u64,
    wakes_library: u64,
    wake_tests: u64,
    suspended_ticks: u64,
    lock_guard_short_buffer: u64,
    lock_blocked_by_growth_guard: u64,
    wrong_rings_suspended: u64,
    sprout_blocked_max_nodes_off: u64,
    sprout_blocked_max_nodes_on: u64,
}

struct Run {
    loss: f64,
    suspended_at_change: bool,
    wake_delay: Option<u64>,
    search: EventSearchPort,
    sprout_blocked_max_nodes: u64,
}

fn environment(
    width: Width,
    motif: Vec<u64>,
    noisy: bool,
    seeds: SeedBank,
) -> Result<NoisyEnvironment<TierGenerator>, String> {
    let generator = GeneratorConfig::T1_PeriodicMotif { motif }
        .build(width)
        .map_err(|e| e.to_string())?;
    let noise = if noisy {
        NoiseModel::IndependentSubstitution {
            epsilon: NOISE_EPSILON,
            channels: vec![0],
        }
    } else {
        NoiseModel::None
    };
    NoisyEnvironment::new(generator, noise, seeds).map_err(|e| format!("{e:?}"))
}

/// The first motif of the seed's sequence whose stream differs from the continuation of `before`.
fn changed_motif(before: &[u64], width: Width, seed: u64) -> Vec<u64> {
    let period = before.len();
    let mut continued = before.to_vec();
    continued.rotate_left((CHANGE_TICK % period as u64) as usize);
    (1u64..)
        .map(|j| balanced_motif(period, width, seed.wrapping_add(j << 32)))
        .find(|motif| *motif != continued)
        .expect("a period above 1 has at least two streams")
}

fn run_arm(cell: Cell, seed: u64, on: bool) -> Result<Run, String> {
    let width = Width::new(cell.k).map_err(|e| format!("{e:?}"))?;
    let motif = balanced_motif(cell.period, width, seed);
    let mut env = environment(width, motif.clone(), cell.noisy, SeedBank::new(seed))?;
    let growth = GrowthConfig {
        event_driven_search: on,
        ..GrowthConfig::default()
    };
    let mut learner = ArkheLearner::new_heterogeneous_with_config(
        vec![width],
        vec![width],
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        growth,
        SeedBank::new(seed),
    )
    .map_err(|e| format!("{e:?}"))?;
    let mut budget = TickBudget::new(u64::MAX);
    let (mut clean, mut observed) = ([0u64], [0u64]);
    let mut mismatches = 0;
    let (mut suspended_ticks, mut wakes) = (0, 0);
    let (mut suspended_at_change, mut wake_delay) = (false, None);
    for tick in 1..=HORIZON {
        if cell.change && tick == CHANGE_TICK + 1 {
            let next = changed_motif(&motif, width, seed);
            let noise_seed = SeedBank::new(seed.wrapping_add(1 << 32));
            env = environment(width, next, cell.noisy, noise_seed)?;
        }
        let prediction = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut observed);
        mismatches += u64::from(width.normalize(prediction[0]) != width.normalize(observed[0]));
        let _ = learner.observe(&observed, &mut budget);
        let Some(port) = learner.event_search_telemetry().pop() else {
            continue;
        };
        let counters = port.counters;
        let suspended = counters.suspended_ticks > suspended_ticks;
        let now_wakes = counters.wakes_law + counters.wakes_epoch + counters.wakes_library;
        if tick == CHANGE_TICK {
            suspended_at_change = cell.change && suspended;
        } else if suspended_at_change && wake_delay.is_none() && (!suspended || now_wakes > wakes) {
            wake_delay = Some(tick - CHANGE_TICK);
        }
        (suspended_ticks, wakes) = (counters.suspended_ticks, now_wakes);
    }
    Ok(Run {
        loss: facts_code_bits(width, HORIZON, mismatches) / HORIZON as f64,
        suspended_at_change,
        wake_delay,
        search: learner.event_search_telemetry().pop().unwrap_or_default(),
        sprout_blocked_max_nodes: learner.telemetry().sprout_blocked_max_nodes,
    })
}

fn run_unit(cell: Cell, seed: u64) -> Result<Record, String> {
    let off = run_arm(cell, seed, false)?;
    let on = run_arm(cell, seed, true)?;
    let counters = on.search.counters;
    Ok(Record {
        cell,
        seed,
        loss_off: off.loss,
        loss_on: on.loss,
        wake_delay: on.wake_delay,
        missed_wake: on.suspended_at_change && on.wake_delay.is_none(),
        suspensions: counters.suspensions,
        wakes_law: counters.wakes_law,
        wakes_epoch: counters.wakes_epoch,
        wakes_library: counters.wakes_library,
        wake_tests: counters.wake_tests,
        suspended_ticks: counters.suspended_ticks,
        lock_guard_short_buffer: counters.lock_guard_short_buffer,
        lock_blocked_by_growth_guard: counters.lock_blocked_by_growth_guard,
        wrong_rings_suspended: on
            .search
            .suspended_ring_delays
            .iter()
            .filter(|&(&delays, _)| delays as usize != cell.period)
            .map(|(_, n)| n)
            .sum(),
        sprout_blocked_max_nodes_off: off.sprout_blocked_max_nodes,
        sprout_blocked_max_nodes_on: on.sprout_blocked_max_nodes,
    })
}

fn cells() -> Vec<Cell> {
    let mut cells = Vec::new();
    for noisy in [false, true] {
        for change in [false, true] {
            for period in PERIODS {
                for k in WIDTHS {
                    cells.push(Cell {
                        noisy,
                        change,
                        period,
                        k,
                    });
                }
            }
        }
    }
    cells
}

pub(super) fn run(seed_offset: u64, seeds: u64, threads: usize) -> Result<Vec<Record>, String> {
    let units: Vec<(Cell, u64)> = cells()
        .into_iter()
        .flat_map(|cell| (seed_offset..seed_offset + seeds).map(move |seed| (cell, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, units.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(cell, seed)) = units.get(index) else {
                        break;
                    };
                    let record = run_unit(cell, seed);
                    done.lock().expect("paired results").insert(index, record);
                }
            });
        }
    });
    done.into_inner()
        .expect("paired results")
        .into_values()
        .collect()
}

#[derive(Serialize)]
pub(super) struct Configuration {
    cells: Vec<Cell>,
    horizon: u64,
    change_tick: u64,
    noise_epsilon: f64,
    alpha: f64,
    clean_margin_and_pi_max: (f64, f64),
    noisy_margin_and_pi_max: (f64, f64),
}

pub(super) fn configuration() -> Configuration {
    Configuration {
        cells: cells(),
        horizon: HORIZON,
        change_tick: CHANGE_TICK,
        noise_epsilon: NOISE_EPSILON,
        alpha: ALPHA,
        clean_margin_and_pi_max: CLEAN,
        noisy_margin_and_pi_max: NOISY,
    }
}

/// One cell's totals.
#[derive(Serialize)]
struct CellTotals {
    #[serde(flatten)]
    cell: Cell,
    seeds: usize,
    mean_loss_difference: f64,
    suspensions: u64,
    suspended_ticks: u64,
    wakes_law: u64,
    wrong_rings_suspended: u64,
    missed_wakes: Vec<u64>,
}

/// One stratum: its Holm-corrected verdicts and the wake delays of its change cells.
#[derive(Serialize)]
struct Stratum {
    noisy: bool,
    verdicts: PairedEffectSuiteAudit,
    woken: usize,
    wake_delay_median: Option<u64>,
    wake_delay_p95: Option<u64>,
    wake_delay_max: Option<u64>,
    /// `(period, k, seed)` of every missed wake.
    missed_wakes: Vec<(usize, u8, u64)>,
}

#[derive(Serialize)]
pub(super) struct Summary {
    cells: Vec<CellTotals>,
    strata: Vec<Stratum>,
}

pub(super) fn summarise(records: &[Record]) -> Summary {
    let mut by_cell: BTreeMap<Cell, Vec<&Record>> = BTreeMap::new();
    for record in records {
        by_cell.entry(record.cell).or_default().push(record);
    }
    let total = |rows: &[&Record], f: fn(&Record) -> u64| rows.iter().map(|r| f(r)).sum::<u64>();
    let differences =
        |rows: &[&Record]| -> Vec<f64> { rows.iter().map(|r| r.loss_on - r.loss_off).collect() };
    let cells = by_cell
        .iter()
        .map(|(&cell, rows)| CellTotals {
            cell,
            seeds: rows.len(),
            mean_loss_difference: differences(rows).iter().sum::<f64>() / rows.len() as f64,
            suspensions: total(rows, |r| r.suspensions),
            suspended_ticks: total(rows, |r| r.suspended_ticks),
            wakes_law: total(rows, |r| r.wakes_law),
            wrong_rings_suspended: total(rows, |r| r.wrong_rings_suspended),
            missed_wakes: rows
                .iter()
                .filter(|r| r.missed_wake)
                .map(|r| r.seed)
                .collect(),
        })
        .collect();
    let strata = [false, true]
        .into_iter()
        .map(|noisy| {
            let (regime, (margin, pi_max)) = if noisy {
                (GateRegime::Noisy, NOISY)
            } else {
                (GateRegime::Clean, CLEAN)
            };
            let tests = by_cell
                .iter()
                .filter(|(cell, _)| cell.noisy == noisy)
                .map(|(cell, rows)| {
                    let id = format!(
                        "p{}:k{}:{}",
                        cell.period,
                        cell.k,
                        if cell.change { "change" } else { "stationary" }
                    );
                    PairedEffectTest::evaluate_non_inferiority(
                        &id,
                        regime,
                        &differences(rows),
                        margin,
                        pi_max,
                        ALPHA,
                    )
                })
                .collect();
            let of_stratum = || records.iter().filter(move |r| r.cell.noisy == noisy);
            let mut delays: Vec<u64> = of_stratum().filter_map(|r| r.wake_delay).collect();
            delays.sort_unstable();
            // Nearest-rank quantile.
            let at = |q: f64| {
                let rank = (q * delays.len() as f64).ceil() as usize;
                delays.get(rank.saturating_sub(1)).copied()
            };
            Stratum {
                noisy,
                verdicts: PairedEffectTest::evaluate_suite(ALPHA, Vec::new(), tests),
                woken: delays.len(),
                wake_delay_median: at(0.5),
                wake_delay_p95: at(0.95),
                wake_delay_max: at(1.0),
                missed_wakes: of_stratum()
                    .filter(|r| r.missed_wake)
                    .map(|r| (r.cell.period, r.cell.k, r.seed))
                    .collect(),
            }
        })
        .collect();
    Summary { cells, strata }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The law of a locked, suspended port changes (smoke seeds). The delays of every change
    /// cell are in the `explore-m7 --part g7a3` report.
    #[test]
    fn a_changed_law_wakes_the_suspended_port() {
        for noisy in [false, true] {
            let cell = Cell {
                noisy,
                change: true,
                period: 3,
                k: 1,
            };
            let records: Vec<Record> = (0..20).map(|s| run_unit(cell, s).unwrap()).collect();
            let delays: Vec<u64> = records.iter().filter_map(|r| r.wake_delay).collect();
            let missed: Vec<u64> = records
                .iter()
                .filter(|r| r.missed_wake)
                .map(|r| r.seed)
                .collect();
            println!("noisy {noisy}: delays {delays:?}, never woke {missed:?}");
            // Under noise no seed may be suspended at the change, so no delay is required.
            assert!(
                noisy || !delays.is_empty(),
                "no seed was suspended at the change"
            );
            assert!(missed.is_empty(), "noisy {noisy}: {missed:?}");
        }
    }
}
