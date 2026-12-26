//! C2: can passive wake-only growth lock a periodic motif, and does a ring pay for it?

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rand::seq::SliceRandom;
use serde::Serialize;

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};
use crate::harness::action_runner::PortLockTracker;
use crate::harness::action_tasks::port_is_driven;
use crate::metrics::mdl::{circuit_code_bits, facts_code_bits};
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::growth::{effective_diagnostic_window, observation_horizon_for_width};
use crate::structural::{
    ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig, build_autonomous_ring,
    materialize_const_loop,
};
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

/// Periods of the census grid.
pub const PERIODS: [usize; 13] = [4, 5, 6, 8, 10, 12, 14, 16, 17, 20, 24, 28, 32];
/// Symbol widths of the census grid.
pub const WIDTHS: [u8; 2] = [1, 2];
/// Substitution probability of the Noisy cells.
pub const NOISE_EPSILON: f64 = 0.01;
/// Wake ticks per run.
pub const HORIZON: u64 = 2_000;
/// Trailing window of the clean-target error count.
pub const ERROR_TAIL: u64 = 512;
/// Raised `max_ring_period`.
pub const RAISED_MAX_RING_PERIOD: usize = 32;
/// Raised `max_nodes`.
pub const RAISED_MAX_NODES: usize = 48;

/// Learner arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Arm {
    /// Growth under the current limits.
    CurrentLimits,
    /// Growth under the raised limits.
    RaisedLimits,
    /// Hand-built ring under the raised limits (positive control).
    HandRing,
}

impl Arm {
    /// Every arm.
    pub const ALL: [Self; 3] = [Self::CurrentLimits, Self::RaisedLimits, Self::HandRing];

    /// Growth configuration of the arm.
    #[must_use]
    pub fn growth(self) -> GrowthConfig {
        let current = GrowthConfig::default();
        match self {
            Self::CurrentLimits => current,
            Self::RaisedLimits | Self::HandRing => GrowthConfig {
                max_ring_period: RAISED_MAX_RING_PERIOD,
                max_nodes: RAISED_MAX_NODES,
                ..current
            },
        }
    }
}

/// Cells and seeds of one run.
#[derive(Clone, Debug)]
pub struct Grid {
    /// Motif periods.
    pub periods: Vec<usize>,
    /// Symbol widths.
    pub widths: Vec<u8>,
    /// First master seed.
    pub seed_offset: u64,
    /// Seeds per cell.
    pub seeds: u64,
    /// Wake ticks per run.
    pub horizon: u64,
}

impl Grid {
    /// The census grid.
    #[must_use]
    pub fn census(seed_offset: u64, seeds: u64) -> Self {
        Self {
            periods: PERIODS.to_vec(),
            widths: WIDTHS.to_vec(),
            seed_offset,
            seeds,
            horizon: HORIZON,
        }
    }
}

/// One run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Record {
    /// Motif period.
    pub period: usize,
    /// Symbol width.
    pub k: u8,
    /// Whether observations carry substitution noise.
    pub noisy: bool,
    /// Master seed.
    pub seed: u64,
    /// Arm.
    pub arm: Arm,
    /// The motif, shared by all arms and both regimes of a seed.
    pub motif: Vec<u64>,
    /// First tick (1-based) of the `PortLockTracker` rule; solved when present.
    pub lock_tick: Option<u64>,
    /// Wake ticks among the last [`ERROR_TAIL`] whose prediction differs from the clean target.
    pub tail_clean_errors: u64,
    /// Final structure of the output cone.
    pub mechanism: String,
    /// Final node count.
    pub nodes: usize,
    /// `ring_period_bound`.
    pub ring_period_bound: u64,
    /// `sprout_blocked_max_nodes`.
    pub sprout_blocked_max_nodes: u64,
    /// `max_nodes_block_masked`.
    pub max_nodes_block_masked: u64,
    /// Total description length of the hand-built ring over `W_obs(k)` clean ticks.
    pub ring_total_bits: f64,
    /// The same for the best constant.
    pub constant_total_bits: f64,
    /// `ring_total_bits < constant_total_bits`.
    pub payable: bool,
}

/// One summary cell; Clean and Noisy are never pooled.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SummaryRow {
    /// Motif period.
    pub period: usize,
    /// Symbol width.
    pub k: u8,
    /// Regime.
    pub noisy: bool,
    /// Arm.
    pub arm: Arm,
    /// Seeds that locked.
    pub solved: usize,
    /// Seeds run.
    pub seeds: usize,
    /// Seeds whose ring is payable.
    pub payable_seeds: usize,
    /// Every seed of the cell is payable.
    pub payable: bool,
    /// Mean ring total description length in bits.
    pub ring_total_bits_mean: f64,
    /// Mean best-constant total description length in bits.
    pub constant_total_bits_mean: f64,
}

/// Exact primitive period of a cyclic word.
#[must_use]
pub fn primitive_period(word: &[u64]) -> usize {
    (1..=word.len())
        .find(|&d| {
            word.len().is_multiple_of(d)
                && (0..word.len()).all(|i| word[i] == word[(i + d) % word.len()])
        })
        .unwrap_or(word.len())
}

/// Symbols as balanced as `period` allows, in seeded random order, with primitive period `period`.
#[must_use]
pub fn balanced_motif(period: usize, width: Width, seed: u64) -> Vec<u64> {
    let symbols = 1u64 << width.bits();
    let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
    loop {
        // The shuffled alphabet decides which symbols get the extra occurrences.
        let mut alphabet: Vec<u64> = (0..symbols).collect();
        alphabet.shuffle(&mut rng);
        let mut motif: Vec<u64> = alphabet.iter().copied().cycle().take(period).collect();
        motif.shuffle(&mut rng);
        if primitive_period(&motif) == period {
            return motif;
        }
    }
}

fn ring_circuit(width: Width, motif: &[u64]) -> Circuit {
    let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    build_autonomous_ring(&mut circuit, motif.len(), motif, 0);
    circuit
}

/// Total description lengths of the hand-built ring and of the best constant over `W_obs(k)`
/// clean ticks of the motif.
#[must_use]
pub fn description_lengths(width: Width, motif: &[u64]) -> (f64, f64) {
    let ticks =
        observation_horizon_for_width(width, &EconomyConfig::default(), &GrowthConfig::default());
    let ring =
        circuit_code_bits(&ring_circuit(width, motif), 0) + facts_code_bits(width, ticks as u64, 0);
    let constant = (0..1u64 << width.bits())
        .map(|value| {
            let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
            let source = materialize_const_loop(&mut circuit, value);
            circuit.connect(source, SignalSink::BoundaryOut(0));
            let mismatches = (0..ticks)
                .filter(|t| motif[t % motif.len()] != value)
                .count();
            circuit_code_bits(&circuit, 0) + facts_code_bits(width, ticks as u64, mismatches as u64)
        })
        .fold(f64::INFINITY, f64::min);
    (ring, constant)
}

/// Names the structure that drives the output: `undriven`, `ring`, `lag` (delays fed from the
/// input), `combinational-input` or `constant`, with the delays in the cone.
#[must_use]
pub fn mechanism(circuit: &Circuit) -> String {
    let edges = circuit.edges();
    let source_of = |sink: SignalSink| edges.iter().find(|e| e.dst == sink).map(|e| e.src);
    let Some(driver) = source_of(SignalSink::BoundaryOut(0)) else {
        return "undriven".to_owned();
    };
    // Depth-first walk of the cone: 1 = on the path, 2 = done.
    let mut state = vec![0u8; circuit.node_count()];
    let (mut cycle, mut reads_input, mut delays) = (false, false, 0usize);
    let mut stack = vec![(driver, false)];
    while let Some((source, leaving)) = stack.pop() {
        let SignalSource::NodeOut { node, .. } = source else {
            reads_input = true;
            continue;
        };
        let i = node.index();
        if leaving {
            state[i] = 2;
            continue;
        }
        match state[i] {
            1 => cycle = true,
            0 => {
                state[i] = 1;
                let primitive = circuit.nodes()[i];
                delays += usize::from(matches!(primitive, Primitive::Delay { .. }));
                stack.push((source, true));
                for port in 0..primitive.input_arity() {
                    if let Some(src) = source_of(SignalSink::NodeIn { node, port }) {
                        stack.push((src, false));
                    }
                }
            }
            _ => {}
        }
    }
    let kind = match (cycle, reads_input, delays) {
        (true, false, _) => "ring",
        (true, true, _) => "ring+input",
        (false, true, 0) => "combinational-input",
        (false, true, _) => "lag",
        (false, false, _) => "constant",
    };
    format!("{kind}(delays={delays})")
}

struct Unit {
    period: usize,
    k: u8,
    noisy: bool,
    seed: u64,
    arm: Arm,
}

fn learner_for(unit: &Unit, width: Width, motif: &[u64]) -> Result<ArkheLearner, String> {
    let growth = unit.arm.growth();
    let economy = EconomyConfig::default();
    let seeds = SeedBank::new(unit.seed);
    if unit.arm != Arm::HandRing {
        return ArkheLearner::new_heterogeneous_with_config(
            vec![width],
            vec![width],
            WireDelayMode::Combinational,
            economy,
            growth,
            seeds,
        )
        .map_err(|e| format!("{e:?}"));
    }
    let mut editable =
        EditableCircuit::new_with_growth(ring_circuit(width, motif), economy, &growth)
            .map_err(|e| format!("{e:?}"))?;
    for node in editable.economy_mut().nodes_mut() {
        node.juvenile_ticks = 0;
        node.debt_paid = true;
    }
    ArkheLearner::from_editable(editable, growth, seeds).map_err(|e| format!("{e:?}"))
}

fn run_unit(unit: &Unit, horizon: u64) -> Result<Record, String> {
    let width = Width::new(unit.k).map_err(|e| format!("{e:?}"))?;
    let motif = balanced_motif(unit.period, width, unit.seed);
    let generator = GeneratorConfig::T1_PeriodicMotif {
        motif: motif.clone(),
    }
    .build(width)
    .map_err(|e| e.to_string())?;
    let noise = if unit.noisy {
        NoiseModel::IndependentSubstitution {
            epsilon: NOISE_EPSILON,
            channels: vec![0],
        }
    } else {
        NoiseModel::None
    };
    let mut env = NoisyEnvironment::new(generator, noise, SeedBank::new(unit.seed))
        .map_err(|e| format!("{e:?}"))?;
    let mut learner = learner_for(unit, width, &motif)?;
    let w_diag = effective_diagnostic_window(width, &unit.arm.growth());
    let mut lock = PortLockTracker::new(w_diag);
    let mut budget = TickBudget::new(u64::MAX);
    let (mut clean, mut observed) = ([0u64], [0u64]);
    let mut tail_clean_errors = 0;
    for tick in 1..=horizon {
        let prediction = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut observed);
        let driven = port_is_driven(learner.editable().circuit(), 0);
        let matches = width.normalize(prediction[0]) == width.normalize(clean[0]);
        let _ = learner.observe(&observed, &mut budget);
        lock.update(tick, driven, matches);
        if !matches && tick + ERROR_TAIL > horizon {
            tail_clean_errors += 1;
        }
    }
    let telemetry = learner.telemetry();
    let circuit = learner.editable().circuit();
    let (ring_total_bits, constant_total_bits) = description_lengths(width, &motif);
    Ok(Record {
        period: unit.period,
        k: unit.k,
        noisy: unit.noisy,
        seed: unit.seed,
        arm: unit.arm,
        lock_tick: lock.t_lock(),
        tail_clean_errors,
        mechanism: mechanism(circuit),
        nodes: circuit.node_count(),
        ring_period_bound: telemetry.ring_period_bound,
        sprout_blocked_max_nodes: telemetry.sprout_blocked_max_nodes,
        max_nodes_block_masked: telemetry.sites.max_nodes_block_masked,
        ring_total_bits,
        constant_total_bits,
        payable: ring_total_bits < constant_total_bits,
        motif,
    })
}

/// Runs every cell of `grid` on `threads` workers; records are in grid order.
///
/// # Errors
///
/// Returns the first unit that cannot be built.
pub fn run(grid: &Grid, threads: usize) -> Result<Vec<Record>, String> {
    let mut units = Vec::new();
    for &period in &grid.periods {
        for &k in &grid.widths {
            for noisy in [false, true] {
                for offset in 0..grid.seeds {
                    for arm in Arm::ALL {
                        units.push(Unit {
                            period,
                            k,
                            noisy,
                            seed: grid.seed_offset + offset,
                            arm,
                        });
                    }
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    let done = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, units.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(unit) = units.get(index) else {
                        break;
                    };
                    let record = run_unit(unit, grid.horizon);
                    done.lock().expect("census results").insert(index, record);
                }
            });
        }
    });
    done.into_inner()
        .expect("census results")
        .into_values()
        .collect()
}

/// Solved counts and description lengths per period, width, regime and arm.
#[must_use]
pub fn summarise(records: &[Record]) -> Vec<SummaryRow> {
    let mut cells = BTreeMap::<(usize, u8, bool, Arm), Vec<&Record>>::new();
    for r in records {
        cells
            .entry((r.period, r.k, r.noisy, r.arm))
            .or_default()
            .push(r);
    }
    cells
        .into_iter()
        .map(|((period, k, noisy, arm), rows)| {
            let n = rows.len();
            let payable_seeds = rows.iter().filter(|r| r.payable).count();
            SummaryRow {
                period,
                k,
                noisy,
                arm,
                solved: rows.iter().filter(|r| r.lock_tick.is_some()).count(),
                seeds: n,
                payable_seeds,
                payable: payable_seeds == n,
                ring_total_bits_mean: rows.iter().map(|r| r.ring_total_bits).sum::<f64>()
                    / n as f64,
                constant_total_bits_mean: rows.iter().map(|r| r.constant_total_bits).sum::<f64>()
                    / n as f64,
            }
        })
        .collect()
}

/// The configuration block of the report.
#[must_use]
pub fn configuration(grid: &Grid) -> serde_json::Value {
    serde_json::json!({
        "periods": grid.periods,
        "widths": grid.widths,
        "horizon": grid.horizon,
        "noise_epsilon": NOISE_EPSILON,
        "error_tail": ERROR_TAIL,
        "economy": EconomyConfig::default(),
        "growth_current": Arm::CurrentLimits.growth(),
        "growth_raised": Arm::RaisedLimits.growth(),
        "payable": "hand-built ring total (circuit + facts) below the best constant's over W_obs(k) clean ticks",
    })
}
