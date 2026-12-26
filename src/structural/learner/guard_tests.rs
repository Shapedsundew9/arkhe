//! The growth guard before its cheaper form, kept as the reference of both (DR #76 Phase 4).

use super::*;
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::growth::{diagnose_residual_with_band, progressive_lag_bands};
use crate::structural::interventions::EvidenceLock;
use rand::Rng;
use rand_chacha::ChaCha8Rng;

fn old_growth_guard(learner: &ArkheLearner, port: u16) -> (bool, usize) {
    let diag = &learner.port_states[usize::from(port)].diagnostic_buffer;
    let config = learner.growth_config;
    let residuals: Vec<u64> = diag
        .residuals
        .iter()
        .map(|f| f[usize::from(port)])
        .collect();
    let circuit = learner.editable.circuit();
    let port_w = circuit.output_width(port);
    let allow_cross_width = config.heterogeneous_width_enabled && circuit.is_heterogeneous();
    let mut bands = vec![(1, config.max_reactive_lag)];
    bands.extend(progressive_lag_bands(&config));
    let met = bands.into_iter().any(|(min_tau, max_tau)| {
        let features = diag.build_signal_pool_with_width_mode(
            circuit,
            &learner.obs_window,
            port,
            max_tau,
            Some(learner.editable.economy()),
            allow_cross_width,
        );
        diagnose_residual_with_band(
            port_w, &residuals, &features, config, min_tau, max_tau, port,
        )
        .is_ok_and(|d| d.growth_criterion_met)
    });
    (met, diag.len())
}

#[derive(Default)]
struct Seen {
    met: u64,
    unmet: u64,
    short: u64,
    blocked: u64,
    locks: u64,
}

/// One learner on a two-channel stream of regimes: a law of one input at a lag (or a period of the
/// port itself), an error rate from none to always, and a length. Both guards feed one lock each.
fn run(width: Width, seed: u64, ticks: u64, periodic: bool, seen: &mut Seen) {
    let mut learner = ArkheLearner::new(
        width,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(seed),
    )
    .unwrap();
    let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
    let mut budget = TickBudget::new(u64::MAX);
    let window = learner.effective_diag_window().min(12);
    let mut locks = (
        EvidenceLock::new(width, window),
        EvidenceLock::new(width, window),
    );
    let mut history: Vec<[u64; 2]> = Vec::new();
    let (mut left, mut noise, mut lag, mut channel, mut offset) = (0u64, 0, 1usize, 0usize, 0u64);
    for tick in 0..ticks {
        if left == 0 {
            left = 20 + rng.next_u64() % 120;
            noise = [0, 0, 3, 10, 30, 100][rng.next_u64() as usize % 6];
            lag = 1 + rng.next_u64() as usize % 7;
            channel = rng.next_u64() as usize % 2;
            offset = rng.next_u64() % 2;
        }
        left -= 1;
        let input = |rng: &mut ChaCha8Rng, c: u64| {
            if periodic {
                width.normalize((tick % (3 + c)) * (1 + c))
            } else {
                width.normalize(rng.next_u64())
            }
        };
        let inputs = [input(&mut rng, 0), input(&mut rng, 1)];
        history.push(inputs);
        let mut target = history
            .len()
            .checked_sub(1 + lag)
            .map_or(0, |i| history[i][channel]);
        target = width.add(target, offset);
        if rng.next_u64() % 100 < noise {
            target = width.normalize(rng.next_u64());
        }
        let prediction = PredictorBaseline::predict(&mut learner, &mut budget);
        let mut frame = inputs.to_vec();
        frame.resize(usize::from(learner.editable.circuit().num_inputs()), 0);
        let mut truth = vec![target; prediction.len()];
        truth.truncate(prediction.len());
        let _ = PredictorBaseline::observe(&mut learner, &truth, &mut budget);

        let diag_len = learner.port_states[0].diagnostic_buffer.len();
        let old = old_growth_guard(&learner, 0);
        let new = learner.lock_growth_guard(0, window);
        assert_eq!(new.1, old.1, "seed {seed} tick {tick}");
        assert_eq!(
            new.0,
            old.0 && diag_len >= window,
            "seed {seed} tick {tick}"
        );
        // With no window floor, the verdict itself is compared.
        assert_eq!(
            learner.lock_growth_guard(0, 0),
            old,
            "seed {seed} tick {tick}"
        );
        if diag_len >= window {
            seen.met += u64::from(old.0);
            seen.unmet += u64::from(!old.0);
        }
        // A masked tick feeds neither lock.
        if rng.next_u64().is_multiple_of(16) {
            continue;
        }
        let a = locks.0.observe(tick, prediction[0], truth[0], || old);
        let b = locks.1.observe(tick, prediction[0], truth[0], || new);
        assert_eq!(a, b, "seed {seed} tick {tick}");
        assert_eq!(locks.0, locks.1, "seed {seed} tick {tick}");
        if a || rng.next_u64().is_multiple_of(200) {
            seen.locks += u64::from(a);
            locks.0.reset();
            locks.1.reset();
        }
    }
    seen.short += locks.0.lock_guard_short_buffer();
    seen.blocked += locks.0.lock_blocked_by_growth_guard();
}

#[test]
fn cheaper_growth_guard_matches_the_old_one_tick_by_tick() {
    let mut seen = Seen::default();
    for (k, ticks) in [(1, 500), (2, 500), (4, 400), (8, 300)] {
        for seed in 0..3 {
            run(Width::new(k).unwrap(), seed, ticks, seed == 2, &mut seen);
        }
    }
    assert!(seen.met > 0 && seen.unmet > 0, "both verdicts must occur");
    assert!(seen.short > 0 && seen.blocked > 0 && seen.locks > 0);
}
