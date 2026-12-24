//! The price of a disguised variant at the gate (DR #70.21(4), (5)).
//!
//! Port 2 is the target; a frame is `[in0, in1, y]` and every boundary read lags `y` by one tick.

use super::*;
use crate::structural::{EconomyConfig, GrowthConfig};
use crate::substrate::{Width, WireDelayMode};

const CONTEXT: usize = 8;

fn out(node: NodeId, port: u8) -> SignalSource {
    SignalSource::NodeOut { node, port }
}

fn input(channel: u16) -> SignalSource {
    SignalSource::BoundaryIn(channel)
}

fn node(c: &mut Circuit, primitive: Primitive, inputs: &[SignalSource]) -> SignalSource {
    let node = c.add_node(primitive);
    for (port, &src) in (0u8..).zip(inputs) {
        c.connect(src, SignalSink::NodeIn { node, port });
    }
    out(node, 0)
}

fn fan(c: &mut Circuit, src: SignalSource) -> (SignalSource, SignalSource) {
    let first = node(c, Primitive::Split, &[src]);
    let SignalSource::NodeOut { node, .. } = first else {
        unreachable!("a node output")
    };
    (first, out(node, 1))
}

/// A `Delay` that feeds itself, so it holds `init` for ever.
fn constant(c: &mut Circuit, init: u64) -> SignalSource {
    let delay = c.add_node(Primitive::Delay { init });
    let (back, held) = fan(c, out(delay, 0));
    c.connect(
        back,
        SignalSink::NodeIn {
            node: delay,
            port: 0,
        },
    );
    held
}

fn build(k: u8, body: impl FnOnce(&mut Circuit) -> SignalSource) -> Circuit {
    let width = Width::new(k).unwrap();
    let mut c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    let src = body(&mut c);
    c.connect(src, SignalSink::BoundaryOut(2));
    c
}

fn in0(k: u8) -> Circuit {
    build(k, |_| input(0))
}

/// `in1 + D1`, where `D1` holds 1.
fn successor(c: &mut Circuit) -> SignalSource {
    let one = constant(c, 1);
    node(c, Primitive::Add, &[input(1), one])
}

/// `Sub(Delay0(^0), in0)`.
fn negation(k: u8) -> Circuit {
    build(k, |c| {
        let zero = constant(c, 0);
        node(c, Primitive::Sub, &[zero, input(0)])
    })
}

/// `Sub(Add(in0, D1), D1)`.
fn round_trip(k: u8) -> Circuit {
    build(k, |c| {
        let one = constant(c, 1);
        let (a, b) = fan(c, one);
        let sum = node(c, Primitive::Add, &[input(0), a]);
        node(c, Primitive::Sub, &[sum, b])
    })
}

/// `Mul(in0, D1)`.
fn times_one(k: u8) -> Circuit {
    build(k, |c| {
        let one = constant(c, 1);
        node(c, Primitive::Mul, &[input(0), one])
    })
}

/// `Add(in0, Mul(tap, D0))`: the value of `in0`, with one more read.
fn extra_read(k: u8, tap: u16, delays: usize) -> Circuit {
    build(k, |c| {
        let zero = constant(c, 0);
        let mut src = input(tap);
        let mut first = input(0);
        if tap == 0 {
            (first, src) = (out(c.add_node(Primitive::Split), 0), out(NodeId(2), 1));
            let SignalSource::NodeOut { node, .. } = first else {
                unreachable!("a node output")
            };
            c.connect(input(0), SignalSink::NodeIn { node, port: 0 });
        }
        for _ in 0..delays {
            src = node(c, Primitive::Delay { init: 0 }, &[src]);
        }
        let none = node(c, Primitive::Mul, &[src, zero]);
        node(c, Primitive::Add, &[first, none])
    })
}

/// An entry of `law`: `frame(i)` gives `(in0, in1, overridden channels)` of tick `i`, and `target`
/// the `y` that follows such a tick.
fn entry(
    law: &Circuit,
    scored: usize,
    mut frame: impl FnMut(usize) -> (u64, u64, u64),
    mut target: impl FnMut((u64, u64, u64)) -> u64,
) -> Counterexample {
    let mut frames = Vec::new();
    let mut masks = Vec::new();
    let mut y = 0;
    for i in 0..CONTEXT + scored {
        let now = frame(i);
        frames.push(vec![now.0, now.1, y]);
        masks.push(now.2);
        y = target(now);
    }
    Counterexample {
        law: law.clone(),
        signature: identity(law),
        test_index: 1,
        ticks: Vec::new(),
        test_frames: frames.split_off(CONTEXT),
        context: frames,
        after_last_probe: Vec::new(),
        masks,
    }
}

fn identity(c: &Circuit) -> String {
    exclusion_signature(c, &port_cones(c, &[], 2)[0].1)
}

fn price(c: &Circuit) -> f64 {
    bare_cone(&bypass_splits(c), c, 2, &port_cones(c, &[], 2)[0].1, true).1
}

fn gate(entry: Counterexample) -> PortGate {
    let width = entry.law.width();
    let economy = EconomyConfig::default();
    let mut buffer = CounterexampleBuffer::new(width, 2_000, &economy, &GrowthConfig::default());
    buffer.push(entry);
    PortGate::new(2, false, Arc::new(buffer), true)
}

/// Whether a removal that leaves `candidate` as a new law of the port is excluded.
fn excluded(entry: &Counterexample, candidate: &Circuit) -> bool {
    candidate.compile().expect("the candidate runs");
    let empty = Circuit::new(candidate.width(), 3, 3, WireDelayMode::Combinational);
    let judged = gate(entry.clone()).judge_removal((&empty, &[]), candidate, &[], &mut |_| true);
    assert!(judged.new_law && !judged.unpaid && !judged.pending);
    !judged.excluded.is_empty()
}

fn value(t: usize) -> u64 {
    (t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 61
}

/// `y = in0 + Eqz(in1)`; channel 0 is overridden on every third tick, and exactly then `in1 = 0`.
/// So `in0` holds passively and fails under intervention.
fn confounded(k: u8) -> Counterexample {
    let mask = (1u64 << k) - 1;
    entry(
        &in0(k),
        36,
        |i| {
            let overridden = i >= CONTEXT && i % 3 == 0;
            (
                value(i) & mask,
                u64::from(!overridden),
                u64::from(overridden),
            )
        },
        move |(a, b, _)| (a + u64::from(b == 0)) & mask,
    )
}

#[test]
fn a_disguised_form_of_the_refuted_law_is_excluded_at_its_price() {
    let refuted = confounded(1);
    for form in [negation(1), round_trip(1), times_one(1)] {
        assert_ne!(identity(&form), refuted.signature);
        assert!(price(&form) > price(&refuted.law) + 20.0);
        assert!(excluded(&refuted, &form), "{}", identity(&form));
    }
    // The true law predicts another symbol where `in1 = 0`: it keeps its own price and holds.
    let truth = build(1, |c| {
        let flag = node(c, Primitive::Eqz, &[input(1)]);
        node(c, Primitive::Add, &[input(0), flag])
    });
    assert!(!excluded(&refuted, &truth));
    // The fifth form: `Mul(P, D1)` once `P = in1 + D1` is refuted.
    let parent = build(2, successor);
    let form = build(2, |c| {
        let p = successor(c);
        let one = constant(c, 1);
        node(c, Primitive::Mul, &[p, one])
    });
    let refuted = entry(
        &parent,
        48,
        |i| (0, value(i) & 3, u64::from(i >= CONTEXT && i % 2 == 0) << 1),
        |(_, b, mask)| (b + 1 + u64::from(mask != 0)) & 3,
    );
    assert!(excluded(&refuted, &form));
}

#[test]
fn a_variant_keeps_its_own_do_ticks_and_spacing() {
    // Only channel 1 is ever overridden, so `in0` meets no do-tick; a variant that reads `in1`
    // does, and fails there.
    let by_in1 = entry(
        &in0(1),
        36,
        |i| {
            let overridden = i >= CONTEXT && i % 3 == 0;
            (value(i) & 1, 0, u64::from(overridden) << 1)
        },
        |(a, _, mask)| a ^ u64::from(mask != 0),
    );
    assert!(!excluded(&by_in1, &round_trip(1)));
    assert!(excluded(&by_in1, &extra_read(1, 1, 0)));
    // Taps `0` and `8` of one channel: only every ninth tick counts.
    let spaced = extra_read(1, 0, 8);
    assert!(excluded(&confounded(1), &round_trip(1)));
    assert!(!excluded(&confounded(1), &spaced));
}

#[test]
fn no_reduced_price_when_two_laws_miss_with_different_symbols() {
    // Under intervention `in1 = 1` and `y = in0 + 2`: `in0` and `in0 + in1` both miss.
    let refuted = entry(
        &in0(2),
        24,
        |i| {
            let overridden = u64::from(i >= CONTEXT && i % 3 == 0);
            (value(i) & 3, overridden, overridden)
        },
        |(a, _, mask)| (a + 2 * mask) & 3,
    );
    let sum = build(2, |c| node(c, Primitive::Add, &[input(0), input(1)]));
    assert!(price(&sum) > price(&refuted.law) + 10.0);
    assert!(excluded(&refuted, &round_trip(2)));
    assert!(!excluded(&refuted, &sum));
}

// (d), the bound of DR #70.21(5). All four were fixed before the first run.
const TRIALS: u64 = 10_000;
const SCORED: usize = 40;
const NOISE_ONE_IN: u64 = 10;
const SEED: u64 = 7_021;

/// `SplitMix64`.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The smallest `q` with `P(X <= q) >= level` for `X ~ Binomial(n, p)`.
fn binomial_quantile(n: u64, p: f64, level: f64) -> u64 {
    let mut term = (n as f64 * (-p).ln_1p()).exp();
    let (mut total, mut q) = (term, 0);
    while total < level {
        term *= (n - q) as f64 / (q + 1) as f64 * p / (1.0 - p);
        q += 1;
        total += term;
    }
    q
}

/// One noisy trial: inputs and overrides of channel 0 are fair bits.
fn trial(rng: &mut u64, scored: usize, flip: impl Fn(u64, u64) -> u64) -> Counterexample {
    let noise = std::cell::Cell::new(0);
    entry(
        &in0(1),
        scored,
        |_| {
            let bits = next(rng);
            noise.set(u64::from(next(rng).is_multiple_of(NOISE_ONE_IN)));
            (bits & 1, bits >> 1 & 1, bits >> 2 & 1)
        },
        |(a, _, mask)| a ^ flip(noise.get(), mask),
    )
}

#[test]
fn a_true_law_is_excluded_no_more_often_than_the_bound() {
    let bound = (-price(&in0(1))).exp2() / 2.0;
    assert!(TRIALS as f64 * bound >= 20.0, "{bound}");
    let limit = binomial_quantile(TRIALS, bound, 1.0 - 1e-6);
    let laws = [round_trip(1), extra_read(1, 1, 0), extra_read(1, 0, 1)];
    for (law, true_law) in (0u64..).zip(&laws) {
        let mut rng = SEED + law;
        // Under `true_law` the noise is the only source of misses, on every tick alike.
        let count = (0..TRIALS)
            .filter(|_| excluded(&trial(&mut rng, SCORED, |noise, _| noise), true_law))
            .count() as u64;
        println!(
            "law {law}: {count} exclusions, upper bound {}, limit {limit}",
            TRIALS as f64 * bound
        );
        assert!(count <= limit, "law {law}: {count} > {limit}");
        // A false law, which fails under intervention only, is excluded.
        // Law 2 has no such check at this length: DR #70.23.
        if law < 2 {
            let false_world = trial(&mut rng, SCORED, |_, mask| mask);
            assert!(excluded(&false_world, true_law), "law {law}");
        }
    }
}

// The power check of DR #70.23. All constants were fixed before the first run.
const FALSE_WORLDS: usize = 200;
const POWER_SCORED: usize = 240;
const POWER_SEED: u64 = 7_024;
const POWER_PASS: usize = 195;

#[test]
fn false_laws_are_excluded_at_240_scored_ticks() {
    let laws = [round_trip(1), extra_read(1, 1, 0), extra_read(1, 0, 1)];
    let counts: Vec<usize> = (0u64..)
        .zip(&laws)
        .map(|(law, true_law)| {
            let mut rng = POWER_SEED + law;
            // `y` misses exactly on the overridden ticks.
            (0..FALSE_WORLDS)
                .filter(|_| {
                    let world = trial(&mut rng, POWER_SCORED, |_, mask| mask);
                    excluded(&world, true_law)
                })
                .count()
        })
        .collect();
    for (law, count) in counts.iter().enumerate() {
        println!("law {law}: {count} of {FALSE_WORLDS} false worlds excluded");
    }
    assert!(counts.iter().all(|&c| c >= POWER_PASS), "{counts:?}");
}
