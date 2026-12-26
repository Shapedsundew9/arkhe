//! C3: time and count of step, sensitivity snapshot and causal ancestry on fixed circuits.
//!
//! Every circuit has exactly `N` nodes: a chain from input 0 of blocks `Split, Split, Add, Add`
//! (each block triples its value, so no perturbation is lost), padded with `Split`s, then `K - 1`
//! `Split`s fanning the end of the chain out to the `K` outputs. Every output cone therefore
//! holds the whole chain.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

use rand::Rng;
use serde::Serialize;

use crate::rng::{SeedBank, StreamDomain};
use crate::structural::{
    EconomyConfig, EditableCircuit, GrowthConfig, assemble_causal_ancestry,
    counterfactual_sensitivity_audited, node_output_values,
};
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

/// Derived degree of one part along `N`, `K` and `k` (`None`: no exponent in `k`; the sensitivity
/// snapshot is `2^k`). Written before any timing.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Degrees {
    /// Degree in the node count.
    pub n: f64,
    /// Upper degree in the channel count.
    pub channels: f64,
    /// Whether the part enumerates `2^k` values.
    pub two_to_the_k: bool,
}

/// Step: every node once per tick.
pub const STEP_DEGREES: Degrees = Degrees {
    n: 1.0,
    channels: 1.0,
    two_to_the_k: false,
};
/// Sensitivity: every node's cone, for every candidate value.
pub const SENSITIVITY_DEGREES: Degrees = Degrees {
    n: 2.0,
    channels: 1.0,
    two_to_the_k: true,
};
/// Ancestry: per target, every live comb op times a vector of `N` ancestors.
pub const ANCESTRY_DEGREES: Degrees = Degrees {
    n: 2.0,
    channels: 1.0,
    two_to_the_k: false,
};

/// Part names with their degrees.
pub const PARTS: [(&str, Degrees); 3] = [
    ("step", STEP_DEGREES),
    ("sensitivity", SENSITIVITY_DEGREES),
    ("ancestry", ANCESTRY_DEGREES),
];

/// Circuit size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Size {
    /// Nodes.
    pub n: usize,
    /// Inputs and outputs.
    pub channels: usize,
    /// Symbol width.
    pub k: u8,
}

const fn size(n: usize, channels: usize, k: u8) -> Size {
    Size { n, channels, k }
}

/// One doubling sweep.
#[derive(Clone, Debug, Serialize)]
pub struct Sweep {
    /// Swept axis: `N`, `K`, `k`; `corner` and `probe` are not sweeps.
    pub axis: &'static str,
    /// Points, each double the previous along the axis.
    pub sizes: Vec<Size>,
}

/// What to measure and how often.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Sweeps and the corner.
    pub sweeps: Vec<Sweep>,
    /// Timing repeats per point.
    pub repeats: usize,
    /// Target duration of one repeat of one part.
    pub repeat_seconds: f64,
    /// Seed of the input values and the sampling.
    pub seed: u64,
}

impl Plan {
    /// The census sweeps.
    #[must_use]
    pub fn census(seed: u64) -> Self {
        let sweep = |axis, sizes| Sweep { axis, sizes };
        Self {
            sweeps: vec![
                sweep(
                    "N",
                    [8, 16, 32, 64, 128, 256].map(|n| size(n, 4, 1)).to_vec(),
                ),
                // DR #75.2: sizes around the step in time per evaluation. No exponent or flag.
                sweep("probe", [120, 136].map(|n| size(n, 4, 1)).to_vec()),
                sweep("K", [1, 2, 4, 8, 16].map(|c| size(32, c, 1)).to_vec()),
                sweep("k", [1, 2, 4, 8].map(|k| size(16, 2, k)).to_vec()),
                sweep("corner", [1, 4].map(|k| size(128, 16, k)).to_vec()),
            ],
            repeats: 7,
            repeat_seconds: 0.02,
            seed,
        }
    }
}

/// Median and range of the nanoseconds per tick, and the evaluations per tick.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Cost {
    /// Median over repeats.
    pub ns_median: f64,
    /// Fastest repeat.
    pub ns_min: f64,
    /// Slowest repeat.
    pub ns_max: f64,
    /// Step: nodes. Sensitivity: the node-evaluation counter. Ancestry: element updates, the
    /// count of (output, node with nonzero sensitivity) pairs times `N`.
    pub evals_per_tick: u64,
    /// `ns_median / evals_per_tick`.
    pub ns_per_eval: f64,
}

/// Measurement of one point.
#[derive(Clone, Debug, Serialize)]
pub struct Record {
    /// Sweep axis.
    pub axis: &'static str,
    /// Size built.
    pub size: Size,
    /// Ticks per repeat of step, sensitivity and ancestry.
    pub ticks: [u64; 3],
    /// Keyed by part name.
    pub cost: BTreeMap<&'static str, Cost>,
}

/// Exponents of one part along one sweep.
#[derive(Clone, Debug, Serialize)]
pub struct SummaryRow {
    /// Swept axis.
    pub axis: &'static str,
    /// Part.
    pub part: &'static str,
    /// `log2(c(2x) / c(x))` of the median time.
    pub exponents: Vec<f64>,
    /// The same of the evaluation counts.
    pub count_exponents: Vec<f64>,
    /// Derived degree (`None` on the `k` axis, which is reported against `2^k`).
    pub derived_degree: Option<f64>,
    /// On the `k` axis, `log2` of the `2^k` ratio of each step (zero for parts without `2^k`).
    pub two_to_the_k_exponents: Option<Vec<f64>>,
    /// The exponent rises at every step and ends above the derived degree.
    pub flagged: bool,
}

/// Builds the fixed circuit of one size.
///
/// # Errors
///
/// Returns a message when the size cannot hold the fan-out or the width is invalid.
pub fn build_circuit(at: Size) -> Result<Circuit, String> {
    let fanout = at.channels.saturating_sub(1);
    if at.channels == 0 || at.n <= fanout {
        return Err(format!("no circuit of size {at:?}"));
    }
    let width = Width::new(at.k).map_err(|e| format!("{e:?}"))?;
    let channels = u16::try_from(at.channels).map_err(|e| e.to_string())?;
    let mut c = Circuit::new(width, channels, channels, WireDelayMode::Combinational);
    let out = |node, port| SignalSource::NodeOut { node, port };
    let into = |node, port| SignalSink::NodeIn { node, port };
    let chain = at.n - fanout;
    let mut value = SignalSource::BoundaryIn(0);
    for _ in 0..chain / 4 {
        let [s1, s2] = [(); 2].map(|()| c.add_node(Primitive::Split));
        let [a1, a2] = [(); 2].map(|()| c.add_node(Primitive::Add));
        c.connect(value, into(s1, 0));
        c.connect(out(s1, 1), into(s2, 0));
        c.connect(out(s1, 0), into(a1, 0));
        c.connect(out(s2, 0), into(a1, 1));
        c.connect(out(a1, 0), into(a2, 0));
        c.connect(out(s2, 1), into(a2, 1));
        value = out(a2, 0);
    }
    for _ in 0..chain % 4 {
        let split = c.add_node(Primitive::Split);
        c.connect(value, into(split, 0));
        value = out(split, 0);
    }
    for port in 0..channels - 1 {
        let split = c.add_node(Primitive::Split);
        c.connect(value, into(split, 0));
        c.connect(out(split, 0), SignalSink::BoundaryOut(port));
        value = out(split, 1);
    }
    c.connect(value, SignalSink::BoundaryOut(channels - 1));
    Ok(c)
}

fn time_repeats(repeats: usize, seconds: f64, mut tick: impl FnMut(u64)) -> (u64, [f64; 3]) {
    let probe = Instant::now();
    tick(0);
    let once = probe.elapsed().as_secs_f64().max(1e-9);
    let ticks = ((seconds / once) as u64).clamp(1, 100_000);
    let mut ns: Vec<f64> = (0..repeats.max(1))
        .map(|_| {
            let start = Instant::now();
            for t in 0..ticks {
                tick(t);
            }
            start.elapsed().as_nanos() as f64 / ticks as f64
        })
        .collect();
    ns.sort_by(f64::total_cmp);
    (ticks, [ns[ns.len() / 2], ns[0], ns[ns.len() - 1]])
}

fn cost([ns_median, ns_min, ns_max]: [f64; 3], evals_per_tick: u64) -> Cost {
    Cost {
        ns_median,
        ns_min,
        ns_max,
        evals_per_tick,
        ns_per_eval: ns_median / evals_per_tick.max(1) as f64,
    }
}

fn measure(axis: &'static str, at: Size, plan: &Plan) -> Result<Record, String> {
    let economy = EconomyConfig::default();
    let growth = GrowthConfig {
        max_nodes: 256,
        ..GrowthConfig::default()
    };
    let mut editable = EditableCircuit::new_with_growth(build_circuit(at)?, economy, &growth)
        .map_err(|e| format!("{e:?}"))?;
    let seeds = SeedBank::new(plan.seed);
    let mut rng = seeds.stream(StreamDomain::GeneratorInit);
    let width = editable.circuit().width();
    let frames: Vec<Vec<u64>> = (0..64)
        .map(|_| {
            (0..at.channels)
                .map(|_| width.normalize(rng.next_u64()))
                .collect()
        })
        .collect();
    let mut outputs = vec![0u64; at.channels];

    let (step_ticks, step_ns) = time_repeats(plan.repeats, plan.repeat_seconds, |t| {
        let frame = &frames[(t % 64) as usize];
        editable.step(frame, &mut outputs).expect("census step");
        black_box(&outputs);
    });
    let node_outputs = node_output_values(editable.circuit(), editable.state());
    editable
        .economy_mut()
        .record_activity(&node_outputs)
        .map_err(|e| format!("{e:?}"))?;

    let samples = growth.sensitivity_sample_count;
    let mut evals = 0u64;
    let (sens_ticks, sens_ns) = time_repeats(plan.repeats, plan.repeat_seconds, |t| {
        evals = 0;
        black_box(
            counterfactual_sensitivity_audited(
                editable.circuit(),
                editable.compiled(),
                editable.state(),
                seeds,
                t,
                samples,
                &mut evals,
            )
            .expect("census sensitivity"),
        );
    });
    let snapshot = counterfactual_sensitivity_audited(
        editable.circuit(),
        editable.compiled(),
        editable.state(),
        seeds,
        0,
        samples,
        &mut 0,
    )
    .map_err(|e| format!("{e:?}"))?;
    let activity = editable.economy().activity();
    let (anc_ticks, anc_ns) = time_repeats(plan.repeats, plan.repeat_seconds, |_| {
        black_box(
            assemble_causal_ancestry(
                editable.circuit(),
                editable.compiled(),
                editable.state(),
                &snapshot,
                &activity,
                editable.economy().register_eligibility(),
                economy.trace_discount,
            )
            .expect("census ancestry"),
        );
    });
    let live: usize = snapshot
        .output_by_node
        .iter()
        .map(|row| row.iter().filter(|&&v| v != 0.0).count())
        .sum();
    Ok(Record {
        axis,
        size: at,
        ticks: [step_ticks, sens_ticks, anc_ticks],
        cost: BTreeMap::from([
            ("step", cost(step_ns, at.n as u64)),
            ("sensitivity", cost(sens_ns, evals)),
            ("ancestry", cost(anc_ns, (live * at.n) as u64)),
        ]),
    })
}

/// Measures every point, one after another on the calling thread.
///
/// # Errors
///
/// Returns a message if a circuit cannot be built.
pub fn run(plan: &Plan) -> Result<Vec<Record>, String> {
    plan.sweeps
        .iter()
        .flat_map(|s| s.sizes.iter().map(|&at| (s.axis, at)))
        .map(|(axis, at)| measure(axis, at, plan))
        .collect()
}

/// The flag rule: the exponent rises at every step and ends above the derived degree.
#[must_use]
pub fn flagged(exponents: &[f64], degree: f64) -> bool {
    exponents.len() >= 2
        && exponents.windows(2).all(|w| w[1] > w[0])
        && exponents.last().is_some_and(|&e| e > degree)
}

fn doubling_exponents(costs: &[f64]) -> Vec<f64> {
    costs.windows(2).map(|w| (w[1] / w[0]).log2()).collect()
}

/// Exponents and flags per sweep and part.
#[must_use]
pub fn summarise(records: &[Record]) -> Vec<SummaryRow> {
    let mut rows = Vec::new();
    for axis in ["N", "K", "k"] {
        let points: Vec<&Record> = records.iter().filter(|r| r.axis == axis).collect();
        for (part, degrees) in PARTS {
            let times: Vec<f64> = points.iter().map(|r| r.cost[part].ns_median).collect();
            let counts: Vec<f64> = points
                .iter()
                .map(|r| r.cost[part].evals_per_tick as f64)
                .collect();
            let exponents = doubling_exponents(&times);
            let derived_degree = match axis {
                "N" => Some(degrees.n),
                "K" => Some(degrees.channels),
                _ => None,
            };
            let two_to_the_k_exponents = (axis == "k").then(|| {
                points
                    .windows(2)
                    .map(|w| {
                        if degrees.two_to_the_k {
                            f64::from(w[1].size.k) - f64::from(w[0].size.k)
                        } else {
                            0.0
                        }
                    })
                    .collect()
            });
            rows.push(SummaryRow {
                axis,
                part,
                flagged: derived_degree.is_some_and(|d| flagged(&exponents, d)),
                exponents,
                count_exponents: doubling_exponents(&counts),
                derived_degree,
                two_to_the_k_exponents,
            });
        }
    }
    rows
}

/// The configuration block of the report.
#[must_use]
pub fn configuration(plan: &Plan) -> serde_json::Value {
    serde_json::json!({
        "sweeps": plan.sweeps,
        "repeats": plan.repeats,
        "repeat_seconds": plan.repeat_seconds,
        "degrees": PARTS.iter().copied().collect::<BTreeMap<_, _>>(),
        "sensitivity_sample_count": GrowthConfig::default().sensitivity_sample_count,
    })
}
