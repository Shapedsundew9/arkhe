//! The evidence lock against the loop over every start that it replaced (DR #75.1, 2c), on smoke
//! seeds `0..=19`.

use rand::Rng;

use super::*;
use crate::rng::{SeedBank, StreamDomain};

/// The lock as it was: one running sum per start tick.
struct Reference {
    lock: EvidenceLock,
    starts: Vec<(u32, u32, f64)>,
}

impl Reference {
    fn observe(
        &mut self,
        tick: u64,
        predicted: u64,
        observed: u64,
        guard: impl FnOnce() -> (bool, usize),
    ) -> bool {
        let lock = &mut self.lock;
        if lock.t_lock.is_some() {
            return false;
        }
        let matched = lock.width.normalize(predicted) == lock.width.normalize(observed);
        lock.match_run = if matched { lock.match_run + 1 } else { 0 };
        self.starts.push((0, 0, 0.0));
        let mut evidence = f64::NEG_INFINITY;
        for (matches, ticks, sum) in &mut self.starts {
            *sum += lock_step_bits(lock.width, *matches, *ticks, matched);
            *matches += u32::from(matched);
            *ticks += 1;
            evidence = evidence.max(*sum);
        }
        if evidence < lock.threshold {
            return false;
        }
        if lock.match_run < lock.window {
            let (criterion_met, buffered) = guard();
            if buffered < lock.window {
                lock.short_buffer += 1;
                return false;
            }
            if criterion_met {
                lock.blocked_by_guard += 1;
                return false;
            }
        }
        lock.t_lock = Some(tick);
        true
    }
}

/// Matches in regimes of a random error rate and length, from error-free to never right.
fn stream(seed: u64, len: usize) -> Vec<bool> {
    let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let percent = [0, 2, 10, 50, 90, 98, 100][rng.next_u64() as usize % 7];
        for _ in 0..1 + rng.next_u64() % 90 {
            out.push(rng.next_u64() % 100 < percent);
        }
    }
    out.truncate(len);
    out
}

/// Runs both locks over `matches`, comparing every tick. The guard's answers are random, and a
/// lock or a random draw resets both.
fn compare(width: Width, window: usize, threshold: Option<f64>, matches: &[bool], seed: u64) {
    let mut rng = SeedBank::new(seed).stream(StreamDomain::GeneratorInit);
    let mut lock = EvidenceLock::new(width, window);
    lock.threshold = threshold.unwrap_or(lock.threshold);
    let mut reference = Reference {
        lock: lock.clone(),
        starts: Vec::new(),
    };
    let mut since_reset = Vec::new();
    for (tick, &matched) in (0u64..).zip(matches) {
        let draw = rng.next_u64();
        let answer = (draw & 1 == 0, if draw & 6 == 0 { 0 } else { usize::MAX });
        let observed = u64::from(!matched);
        let locked = lock.observe(tick, 0, observed, || answer);
        let expected = reference.observe(tick, 0, observed, || answer);
        let at = (width.bits(), window, seed, tick);
        assert_eq!(locked, expected, "{at:?}");
        assert_eq!(lock.t_lock(), reference.lock.t_lock(), "{at:?}");
        assert_eq!(
            (
                lock.lock_guard_short_buffer(),
                lock.lock_blocked_by_growth_guard()
            ),
            (
                reference.lock.lock_guard_short_buffer(),
                reference.lock.lock_blocked_by_growth_guard()
            ),
            "{at:?}"
        );
        if reference.starts.len() > since_reset.len() {
            since_reset.push(matched);
            assert_eq!(lock.history(), since_reset, "{at:?}");
        }
        if (locked && draw & 8 == 0) || draw.is_multiple_of(977) {
            lock.reset();
            reference.lock.reset();
            reference.starts.clear();
            since_reset.clear();
            assert_eq!(lock, reference.lock);
        }
    }
}

#[test]
fn lock_equals_the_full_loop_on_random_streams_of_every_width() {
    for k in 1..=64u8 {
        let width = Width::new(k).unwrap();
        for seed in 0..4 {
            let seed = (u64::from(k) + 5 * seed) % 20;
            for window in [1, 8, 32 * usize::from(k.div_ceil(2))] {
                compare(width, window, None, &stream(seed, 700), seed);
            }
        }
    }
}

#[test]
fn lock_equals_the_full_loop_on_long_noisy_episodes() {
    for seed in 0..20 {
        let k = [1, 2, 4, 8][seed as usize % 4];
        let width = Width::new(k).unwrap();
        compare(width, 64, Some(400.0), &stream(seed, 4_000), seed);
    }
}

/// Thresholds on and next to the sums of the full loop, dropped starts included.
#[test]
fn lock_equals_the_full_loop_at_sums_near_the_threshold() {
    for seed in 0..20 {
        for k in [1, 2, 3, 8, 64] {
            let width = Width::new(k).unwrap();
            let matches = stream(seed, 120);
            let mut full = Reference {
                lock: EvidenceLock::new(width, 4),
                starts: Vec::new(),
            };
            full.lock.threshold = f64::INFINITY;
            let mut sums = Vec::new();
            for (tick, &matched) in (0u64..).zip(&matches) {
                full.observe(tick, 0, u64::from(!matched), || (true, 0));
                if tick % 9 == 0 {
                    let max = full.starts.iter().map(|s| s.2).fold(f64::MIN, f64::max);
                    let some = full.starts[full.starts.len() / 2].2;
                    sums.extend([max, some]);
                }
            }
            for sum in sums {
                for threshold in [sum.next_down(), sum, sum.next_up()] {
                    compare(width, 4, Some(threshold), &matches, seed);
                }
            }
        }
    }
}

/// An error-free window meets the threshold with equality, and a start that follows a match can be
/// the only one that reaches it.
#[test]
fn lock_keeps_the_exact_window_and_the_start_of_a_run_of_mismatches() {
    for k in [1, 2, 8] {
        let width = Width::new(k).unwrap();
        let mut lock = EvidenceLock::new(width, 32);
        for tick in 0..32 {
            assert_eq!(lock.observe(tick, 0, 0, || (true, 0)), tick == 31);
        }
    }
    // Twenty matches, then only mismatches at k = 1: `p_H` of the start after the matches learns
    // the mismatches and passes the earlier starts.
    let matches: Vec<bool> = (0..200).map(|t| t < 20).collect();
    let width = Width::new(1).unwrap();
    compare(width, 32, None, &matches, 0);
    let mut lock = EvidenceLock::new(width, 32);
    for (tick, &matched) in (0u64..).zip(&matches) {
        lock.observe(tick, 0, u64::from(!matched), || (false, usize::MAX));
    }
    assert!(lock.t_lock().is_some());
}
