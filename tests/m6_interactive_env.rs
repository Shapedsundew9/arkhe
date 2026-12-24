//! M6 Phase 1a: interactive environment, task families C1-C4, arm loop and `explore-m6` CLI.

use arkhe::env::interactive_tasks::{G_ADD, law_g};
use arkhe::env::{
    ActionFrame, FiniteStateGenerator, InteractiveGenerator, InteractiveNoisyEnvironment,
    M6Generator, M6TaskKind, NoisyEnvironment, PeriodicPattern,
};
use arkhe::harness::action_runner::{EpisodeState, PortLockTracker, RunUntil};
use arkhe::harness::action_tasks::{
    ActionTaskSpec, EVAL_CAUSAL_STREAM, FrozenView, M6Regime, RolloutOutcome, XSchedule, XTape,
    cone_signature, de_bruijn_sequence, eval_tape, frozen_rollout, x_db_order,
};
use arkhe::harness::m6_eval::replay_cone;
use arkhe::harness::tasks::DEFAULT_M4A_PL_HORIZON;
use arkhe::metrics::circuit_code_bits_with_tax;
use arkhe::rng::SeedBank;
use arkhe::structural::interventions::{EvidenceLock, lock_threshold_bits};
use arkhe::structural::sleep::{SleepSchedule, derived_wake_sleep_windows, run_wake_sleep_episode};
use arkhe::structural::{ArkheLearner, EconomyConfig, GrowthConfig, port_cone_register_depth};
use arkhe::substrate::{
    Circuit, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};
use std::collections::{BTreeSet, HashMap};

fn width(k: u8) -> Width {
    Width::new(k).unwrap()
}

fn spec(kind: M6TaskKind, k: u8, regime: M6Regime) -> ActionTaskSpec {
    ActionTaskSpec {
        kind,
        width: width(k),
        regime,
    }
}

#[test]
fn passive_frames_match_noisy_environment_for_every_task_width_and_regime() {
    for kind in M6TaskKind::ALL {
        for k in [1u8, 2, 4] {
            for regime in M6Regime::ALL {
                let cell = spec(kind, k, regime);
                let seed = 7;
                let mut interactive = cell.build_env(seed).unwrap();
                let seeds = SeedBank::new(seed);
                let mut reference = NoisyEnvironment::new(
                    M6Generator::new(kind, cell.width, seeds),
                    cell.noise_model().unwrap(),
                    seeds,
                )
                .unwrap();
                let n = usize::from(kind.channels());
                let (mut c1, mut o1) = (vec![0u64; n], vec![0u64; n]);
                let (mut c2, mut o2) = (vec![0u64; n], vec![0u64; n]);
                for t in 0..DEFAULT_M4A_PL_HORIZON {
                    interactive.step_frame(&ActionFrame::Passive, &mut c1, &mut o1);
                    reference.step_frame(&mut c2, &mut o2);
                    assert_eq!((&c1, &o1), (&c2, &o2), "{} tick {t}", cell.label());
                }
            }
        }
    }
}

#[test]
fn intervened_channel_is_exact_and_noise_streams_stay_tick_aligned() {
    for kind in [M6TaskKind::SpuriousFork, M6TaskKind::SpuriousComparatorPair] {
        let cell = spec(kind, 2, M6Regime::NoisyHigh);
        let a = usize::from(kind.actionable_channel());
        let (mut passive, mut active) = (cell.build_env(3).unwrap(), cell.build_env(3).unwrap());
        let n = usize::from(kind.channels());
        let (mut pc, mut po) = (vec![0u64; n], vec![0u64; n]);
        let (mut ac, mut ao) = (vec![0u64; n], vec![0u64; n]);
        for t in 0..400u64 {
            let value = (t * 3 + 1) % 4;
            let action = if t % 2 == 0 {
                ActionFrame::ChannelOverride {
                    channel: kind.actionable_channel(),
                    value,
                }
            } else {
                ActionFrame::Passive
            };
            passive.step_frame(&ActionFrame::Passive, &mut pc, &mut po);
            active.step_frame(&action, &mut ac, &mut ao);
            if t % 2 == 0 {
                assert_eq!((ac[a], ao[a]), (value, value), "exact intervened A");
                // do(A) leaves B (and C) unchanged in C1/C2, noise included (tick-aligned).
                for ch in (0..n).filter(|&c| c != a) {
                    assert_eq!((ac[ch], ao[ch]), (pc[ch], po[ch]), "{kind:?} ch{ch} t{t}");
                }
            } else {
                assert_eq!((&ac, &ao), (&pc, &po), "{kind:?} passive tick {t}");
            }
        }
    }
}

#[test]
fn c2_and_c3_share_a_passive_stream_but_differ_under_do_a() {
    let w = width(2);
    let seeds = SeedBank::new(1);
    let mut c2 = M6Generator::new(M6TaskKind::SpuriousComparatorPair, w, seeds);
    let mut c3 = M6Generator::new(M6TaskKind::TrueCausalChain, w, seeds);
    let (mut f2, mut f3) = (vec![0u64; 3], vec![0u64; 3]);
    for _ in 0..300 {
        c2.next_clean_frame(&mut f2);
        c3.next_clean_frame(&mut f3);
        assert_eq!(f2, f3);
    }
    let override_a = ActionFrame::ChannelOverride {
        channel: 1,
        value: 3,
    };
    let (mut p2, mut p3) = (c2.clone(), c3.clone());
    let (mut n2, mut n3) = (vec![0u64; 3], vec![0u64; 3]);
    p2.next_clean_frame(&mut f2);
    p3.next_clean_frame(&mut f3);
    c2.next_frame_with_action(&override_a, &mut n2);
    c3.next_frame_with_action(&override_a, &mut n3);
    assert_eq!(n2[1], 3);
    assert_eq!(n3[1], 3);
    c2.next_clean_frame(&mut n2);
    c3.next_clean_frame(&mut n3);
    p2.next_clean_frame(&mut f2);
    p3.next_clean_frame(&mut f3);
    assert_eq!(n2[2], f2[2], "C2: B(t+1) is independent of do(A)");
    assert_eq!(n3[2], law_g(w, 3), "C3: B(t+1) = g(a*) under do(A := a*)");
}

#[test]
fn c4_query_conditions_the_output_and_passive_is_zero_query() {
    let w = width(2);
    let mut g = M6Generator::new(M6TaskKind::ActiveQueryTransducer, w, SeedBank::new(2));
    let pat = g.pattern().unwrap().clone();
    let mut out = vec![0u64; 2];
    for t in 0..20u64 {
        let q = (t % 4) + u64::from(t % 5 == 0);
        let action = if t % 3 == 0 {
            ActionFrame::Passive
        } else {
            ActionFrame::QuerySymbols(vec![q % 4])
        };
        let q_prev_expected = if t == 0 {
            0
        } else {
            ((t - 1) % 4) + u64::from((t - 1) % 5 == 0)
        };
        let prev_was_passive = t == 0 || (t - 1) % 3 == 0;
        g.next_frame_with_action(&action, &mut out);
        let q_prev = if prev_was_passive {
            0
        } else {
            q_prev_expected % 4
        };
        let s_prev = pat.at(t + pat.period() as u64 - 1);
        assert_eq!(
            out[0],
            w.add(s_prev, q_prev),
            "O(t) = s(t-1) + q(t-1) at {t}"
        );
    }
}

#[test]
fn periodic_latents_respect_ring_period_bounds_and_exogenous_driver_is_aperiodic() {
    let growth = GrowthConfig::default();
    for seed in 0..64u64 {
        for k in [1u8, 2, 4] {
            let p = PeriodicPattern::draw(width(k), SeedBank::new(seed));
            assert!((growth.min_ring_period..=growth.max_ring_period).contains(&p.period()));
            assert!(p.minimal_period() >= 2, "needs >= 2 distinct symbols");
        }
    }
    let mut g = M6Generator::new(
        M6TaskKind::SpuriousComparatorPair,
        width(1),
        SeedBank::new(0),
    );
    let mut f = vec![0u64; 3];
    let stream: Vec<u64> = (0..512)
        .map(|_| {
            g.next_clean_frame(&mut f);
            f[0]
        })
        .collect();
    for period in 1..=growth.max_ring_period {
        assert!(
            (period..stream.len()).any(|i| stream[i] != stream[i - period]),
            "driver must not be a ring-solvable period-{period} motif"
        );
    }
}

fn l_bits(c: &Circuit) -> f64 {
    circuit_code_bits_with_tax(c, 0, EconomyConfig::default().split_code_tax)
}

fn c1_spurious(w: Width) -> Circuit {
    let mut c = Circuit::new(w, 2, 2, WireDelayMode::Combinational);
    c.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(1));
    c
}

fn c1_true(w: Width, pattern: &PeriodicPattern) -> Circuit {
    let p = pattern.minimal_period();
    let mut c = Circuit::new(w, 2, 2, WireDelayMode::Combinational);
    let nodes: Vec<_> = (0..p)
        .map(|i| {
            c.add_node(Primitive::Delay {
                init: pattern.symbols()[i],
            })
        })
        .collect();
    for i in 0..p {
        c.connect(
            SignalSource::NodeOut {
                node: nodes[i],
                port: 0,
            },
            SignalSink::NodeIn {
                node: nodes[(i + 1) % p],
                port: 0,
            },
        );
    }
    c.connect(
        SignalSource::NodeOut {
            node: nodes[0],
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    c
}

fn c2_cone(w: Width, spurious: bool) -> Circuit {
    let mut c = Circuit::new(w, 3, 3, WireDelayMode::Combinational);
    let konst = c.add_node(Primitive::Delay { init: G_ADD });
    let add = c.add_node(Primitive::Add);
    let node_out = |node| SignalSource::NodeOut { node, port: 0 };
    c.connect(
        node_out(konst),
        SignalSink::NodeIn {
            node: konst,
            port: 0,
        },
    );
    c.connect(node_out(konst), SignalSink::NodeIn { node: add, port: 1 });
    c.connect(node_out(add), SignalSink::BoundaryOut(2));
    if spurious {
        c.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: add, port: 0 },
        );
    } else {
        let lag = c.add_node(Primitive::delay_zero());
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: lag, port: 0 },
        );
        c.connect(node_out(lag), SignalSink::NodeIn { node: add, port: 0 });
    }
    c
}

#[test]
fn l_spurious_lt_l_true_c1() {
    for k in [1u8, 2, 4] {
        for seed in 0..16u64 {
            let w = width(k);
            let pattern = PeriodicPattern::draw(w, SeedBank::new(seed));
            let (s, t) = (l_bits(&c1_spurious(w)), l_bits(&c1_true(w, &pattern)));
            assert!(
                s < t,
                "C1 k={k} seed={seed}: L(spurious)={s} !< L(true)={t}"
            );
        }
    }
}

#[test]
fn l_spurious_lt_l_true_c2() {
    for k in [1u8, 2, 4] {
        let w = width(k);
        let (s, t) = (l_bits(&c2_cone(w, true)), l_bits(&c2_cone(w, false)));
        assert!(s < t, "C2 k={k}: L(spurious)={s} !< L(true)={t}");
    }
}

#[test]
fn lock_tracker_requires_a_driven_clean_streak_and_resets_on_a_miss() {
    let mut t = PortLockTracker::new(3);
    assert!(!t.update(1, true, true));
    assert!(!t.update(2, true, true));
    assert!(!t.update(3, false, true), "undriven port breaks the streak");
    assert!(!t.update(4, true, true));
    assert!(!t.update(5, true, true));
    assert!(t.update(6, true, true));
    assert_eq!(t.t_lock(), Some(6));
    assert!(t.holds_lock());
    assert!(!t.update(7, true, false));
    assert!(!t.holds_lock());
    assert_eq!(t.t_lock(), Some(6), "first lock tick is retained");
}

#[test]
fn passive_arm_loop_reproduces_run_wake_sleep_episode() {
    let cell = spec(M6TaskKind::SpuriousComparatorPair, 1, M6Regime::NoisyLow);
    let horizon = 640;
    for schedule in [SleepSchedule::None, SleepSchedule::ConsistencyOnly] {
        let seed = 11;
        let mut state = EpisodeState::new(cell, seed, schedule, horizon, None).unwrap();
        state.enable_trace();
        state.run(RunUntil::End, |_| ActionFrame::Passive);

        let sb = SeedBank::new(seed);
        let mut env = NoisyEnvironment::new(
            M6Generator::new(cell.kind, cell.width, sb),
            cell.noise_model().unwrap(),
            sb,
        )
        .unwrap();
        let growth = GrowthConfig {
            sleep_schedule: schedule,
            ..GrowthConfig::default()
        };
        let mut learner = ArkheLearner::new_with_config(
            cell.width,
            cell.kind.channels(),
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            growth,
            sb,
        )
        .unwrap();
        let report = run_wake_sleep_episode(&mut learner, &mut env, horizon, 0, u64::MAX);

        let trace = state.trace().unwrap();
        assert_eq!(trace.predictions, report.wake_predictions, "{schedule:?}");
        assert_eq!(trace.observations, report.wake_observations, "{schedule:?}");
        assert_eq!(trace.clean_frames, report.wake_clean_frames, "{schedule:?}");
        assert_eq!(
            state.learner.compute_ledger(),
            report.compute_ledger,
            "{schedule:?}"
        );
        assert_eq!(
            state.learner.sleep_telemetry(),
            report.sleep_telemetry,
            "{schedule:?}"
        );
    }
}

#[test]
fn explore_m6_cli_enforces_owner_scoped_seed_ranges() {
    let run = |offset: &str, seeds: &str, banks: &str| {
        arkhe::run_with_args([
            "arkhe",
            "explore-m6",
            "--seed-offset",
            offset,
            "--seeds",
            seeds,
            "--banks",
            banks,
            "--dry-run",
        ])
    };
    assert!(run("0", "20", "1").is_ok(), "0..=19");
    assert!(run("5000", "20", "5").is_ok(), "5000..=5099");
    for refused in ["5200", "20800", "60400"] {
        assert!(run(refused, "1", "1").is_err(), "{refused} must be refused");
    }
    assert!(
        arkhe::run_with_args(["arkhe", "explore-m6", "--holdout"]).is_err(),
        "no --holdout flag"
    );
}

/// Collects the `X-dB` query tape of one `C4` generator over `len` ticks.
fn x_db_queries(k: u8, len: usize) -> Vec<u64> {
    let w = width(k);
    let seeds = SeedBank::new(0);
    let generator = M6Generator::new(M6TaskKind::ActiveQueryTransducer, w, seeds);
    let mut tape = XTape::new(
        XSchedule::DeBruijn,
        M6TaskKind::ActiveQueryTransducer,
        w,
        seeds,
    );
    (0..len)
        .map(|_| match tape.next_action(&generator) {
            ActionFrame::QuerySymbols(v) => v[0],
            other => panic!("X-dB emits queries, got {other:?}"),
        })
        .collect()
}

/// `true` if `q_t - q_(t-d)` takes one value over the whole cycle.
fn lag_difference_is_constant(w: Width, cycle: &[u64], d: usize) -> bool {
    let n = cycle.len();
    let diff = |t: usize| w.normalize(cycle[t].wrapping_sub(cycle[(t + n - d % n) % n]));
    (1..n).all(|t| diff(t) == diff(0))
}

/// `true` if the query-blind law `O(t+1) = O(t+1-P) + P` fits `C4` under the repeated `queries`.
fn query_blind_law_fits(k: u8, period: usize, queries: &[u64]) -> bool {
    let w = width(k);
    let mut g = (0..256u64)
        .map(|seed| M6Generator::new(M6TaskKind::ActiveQueryTransducer, w, SeedBank::new(seed)))
        .find(|g| g.pattern().unwrap().period() == period)
        .expect("a seed with the requested ring period");
    let mut out = vec![0u64; 2];
    let o: Vec<u64> = (0..2 * queries.len() + 2 * period)
        .map(|t| {
            let action = ActionFrame::QuerySymbols(vec![queries[t % queries.len()]]);
            g.next_frame_with_action(&action, &mut out);
            out[0]
        })
        .collect();
    // Skip the cold-start `q_(-1) = 0` output.
    (period + 1..o.len()).all(|t| o[t] == w.add(o[t - period], period as u64))
}

#[test]
fn x_db_tape_has_the_derived_order_and_covers_every_word_once() {
    let growth = GrowthConfig::default();
    for (k, n) in [(1u8, 5usize), (2, 3), (4, 2)] {
        assert_eq!(x_db_order(width(k), &growth), n, "k={k}");
        let period = 1usize << (usize::from(k) * n);
        let q = x_db_queries(k, 2 * period);
        assert_eq!(q[..period], q[period..], "k={k}: tape period");
        let words: BTreeSet<Vec<u64>> = (0..period)
            .map(|t| (0..n).map(|i| q[(t + i) % period]).collect())
            .collect();
        assert_eq!(words.len(), period, "k={k}: every length-{n} word once");
    }
}

#[test]
fn x_db_breaks_the_lag_and_query_blind_aliases_of_order_one() {
    let growth = GrowthConfig::default();
    for k in [1u8, 2, 4] {
        let w = width(k);
        let period = 1usize << (usize::from(k) * x_db_order(w, &growth));
        let derived = x_db_queries(k, period);
        let order_one = de_bruijn_sequence(1 << k, 1);
        for d in 1..=usize::from(growth.deepening_max_lag) {
            assert!(!lag_difference_is_constant(w, &derived, d), "k={k} d={d}");
            assert!(lag_difference_is_constant(w, &order_one, d), "k={k} d={d}");
        }
        for p in growth.min_ring_period..=growth.max_ring_period {
            assert!(!query_blind_law_fits(k, p, &derived), "k={k} P={p}");
            assert!(query_blind_law_fits(k, p, &order_one), "k={k} P={p}");
        }
    }
}

/// Rewires every fan-out of 2 through a `SPLIT` so a length-counting cone (`c2_cone`, `c1_true`)
/// compiles and evaluates.
fn split_fan_out(c: &Circuit) -> Circuit {
    let mut out = Circuit::new(c.width(), c.num_inputs(), c.num_outputs(), c.wire_delay());
    for node in c.nodes() {
        out.add_node(*node);
    }
    let mut split = HashMap::new();
    for edge in c.edges() {
        let fan_out = c.edges().iter().filter(|e| e.src == edge.src).count();
        assert!(fan_out <= 2);
        let src = if fan_out == 2 {
            let (node, used) = split.entry(edge.src).or_insert_with(|| {
                let node = out.add_node(Primitive::Split);
                out.connect(edge.src, SignalSink::NodeIn { node, port: 0 });
                (node, 0u8)
            });
            *used += 1;
            SignalSource::NodeOut {
                node: *node,
                port: *used - 1,
            }
        } else {
            edge.src
        };
        out.connect(src, edge.dst);
    }
    out
}

/// End-of-training state of a hand-built circuit fed `ticks` clean passive frames.
fn warmed_state(
    c: &Circuit,
    env: &mut InteractiveNoisyEnvironment<M6Generator>,
    ticks: usize,
) -> (Vec<u64>, Vec<u64>) {
    let compiled = c.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let channels = usize::from(env.generator().channels());
    let (mut prev, mut pred) = (vec![0u64; channels], vec![0u64; channels]);
    let (mut clean, mut obs) = (vec![0u64; channels], vec![0u64; channels]);
    for _ in 0..ticks {
        state.step(&compiled, &prev, &mut pred).unwrap();
        env.step_frame(&ActionFrame::Passive, &mut clean, &mut obs);
        prev.clone_from(&obs);
    }
    (state.registers().to_vec(), prev)
}

fn rollout(
    c: &Circuit,
    env: &InteractiveNoisyEnvironment<M6Generator>,
    target: u16,
    registers: &[u64],
    prev: &[u64],
    tape: &[ActionFrame],
) -> RolloutOutcome {
    let compiled = c.compile().unwrap();
    let view = FrozenView::from_parts(c, &compiled, registers, prev);
    frozen_rollout(view, env, target, None, tape)
}

#[test]
fn warm_up_forgives_corrupted_pre_rollout_context_of_the_true_c2_cone() {
    let w = width(2);
    let cell = spec(M6TaskKind::SpuriousComparatorPair, 2, M6Regime::Clean);
    let c = split_fan_out(&c2_cone(w, false));
    let mut env = cell.build_env(1).unwrap();
    let (regs, mut prev) = warmed_state(&c, &mut env, 32);
    prev[0] = w.add(prev[0], 1);
    let tape = vec![ActionFrame::Passive; 64];

    let out = rollout(&c, &env, 2, &regs, &prev, &tape);
    assert_eq!(port_cone_register_depth(&c, 2), 1);
    assert_eq!(out.warmup_ticks, 2);
    assert!(out.exact_on_clean_inputs);

    // Without the warm-up the same roll-out is inexact: replay its first `W` ticks.
    let compiled = c.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    state.set_registers(&compiled, &regs).unwrap();
    let mut replay = env.clone();
    let (mut input, mut pred) = (prev.clone(), vec![0u64; 3]);
    let (mut clean, mut obs) = (vec![0u64; 3], vec![0u64; 3]);
    let mismatches = (0..out.warmup_ticks)
        .filter(|_| {
            state.step(&compiled, &input, &mut pred).unwrap();
            replay.step_frame(&ActionFrame::Passive, &mut clean, &mut obs);
            input.clone_from(&clean);
            pred[2] != clean[2]
        })
        .count();
    assert_eq!(mismatches, 1);
    // Losses still use every tick.
    assert_eq!(out.target_mismatches, 1);

    // A warm-up covering the whole tape certifies nothing.
    assert!(!rollout(&c, &env, 2, &regs, &prev, &tape[..2]).exact_on_clean_inputs);
}

#[test]
fn warm_up_does_not_rescue_the_spurious_c2_cone_or_a_wrong_phase_ring() {
    let w = width(2);
    let cell = spec(M6TaskKind::SpuriousComparatorPair, 2, M6Regime::Clean);
    let c = split_fan_out(&c2_cone(w, true));
    let mut env = cell.build_env(1).unwrap();
    let (regs, prev) = warmed_state(&c, &mut env, 32);
    let tape = eval_tape(cell.kind, w, 1, EVAL_CAUSAL_STREAM, 64);
    let out = rollout(&c, &env, 2, &regs, &prev, &tape);
    assert_eq!(out.warmup_ticks, port_cone_register_depth(&c, 2) as u64 + 1);
    assert!(!out.exact_on_clean_inputs);

    let cell = spec(M6TaskKind::SpuriousFork, 2, M6Regime::Clean);
    let mut env = cell.build_env(1).unwrap();
    let pattern = env.generator().pattern().unwrap().clone();
    let c = split_fan_out(&c1_true(w, &pattern));
    let p = pattern.minimal_period();
    let ticks = 32;
    let (_, prev) = warmed_state(&c, &mut env, ticks);
    // The ring reads node `(-t) mod p` at step `t` and must emit `U(ticks + t - 1)`.
    let phase = |shift: usize| -> Vec<u64> {
        (0..p)
            .map(|i| pattern.symbols()[(ticks + shift + p - 1 - i) % p])
            .collect()
    };
    let tape = vec![ActionFrame::Passive; 64];
    let right = rollout(&c, &env, 1, &phase(0), &prev, &tape);
    assert_eq!(port_cone_register_depth(&c, 1), p);
    assert_eq!(right.warmup_ticks, p as u64 + 1);
    assert!(right.exact_on_clean_inputs, "right-phase control");
    assert!(!rollout(&c, &env, 1, &phase(1), &prev, &tape).exact_on_clean_inputs);
}

/// Encoding of one delay tap on `A = in0`.
#[derive(Clone, Copy, Debug)]
enum Tap {
    /// Hop count on the tapping edge.
    Hops(u16),
    /// Number of `Delay` nodes between `in0` and the tap.
    Delays(u8),
}

/// Where the cone's loop closes.
#[derive(Clone, Copy, Debug)]
enum Loop {
    None,
    Outer,
    Inner,
}

/// `out0 = Add(inner, in1)` with `inner = Add(back, tap(in0))`; `back` is `in2` or closes a loop on
/// the outer or the inner node. `reversed` renumbers the two adders.
fn tap_cone(tap: Tap, lp: Loop, reversed: bool) -> Circuit {
    let mut c = Circuit::new(width(2), 3, 1, WireDelayMode::TicksPerHop);
    let out = |node| SignalSource::NodeOut { node, port: 0 };
    let into = |node, port| SignalSink::NodeIn { node, port };
    let (first, second) = (c.add_node(Primitive::Add), c.add_node(Primitive::Add));
    let (outer, inner) = if reversed {
        (second, first)
    } else {
        (first, second)
    };
    let mut src = SignalSource::BoundaryIn(0);
    let mut hops = 1;
    match tap {
        Tap::Hops(h) => hops = h,
        Tap::Delays(n) => {
            for _ in 0..n {
                let d = c.add_node(Primitive::delay_zero());
                c.connect(src, into(d, 0));
                src = out(d);
            }
        }
    }
    c.connect_hops(src, into(inner, 1), hops);
    let back = match lp {
        Loop::None => SignalSource::BoundaryIn(2),
        Loop::Outer => out(outer),
        Loop::Inner => out(inner),
    };
    c.connect(back, into(inner, 0));
    c.connect(out(inner), into(outer, 0));
    c.connect(SignalSource::BoundaryIn(1), into(outer, 1));
    c.connect(out(outer), SignalSink::BoundaryOut(0));
    c
}

fn tap_signature(tap: Tap, lp: Loop, reversed: bool) -> String {
    let (sig, depends) = cone_signature(&tap_cone(tap, lp, reversed), 0, 0).unwrap();
    assert!(depends, "{tap:?} {lp:?}: the cone reads A");
    sig
}

#[test]
fn cone_signature_names_the_node_a_loop_closes_on() {
    let tap = Tap::Hops(1);
    assert_ne!(
        tap_signature(tap, Loop::Outer, false),
        tap_signature(tap, Loop::Inner, false)
    );
}

#[test]
fn cone_signature_separates_delay_taps_of_a_in_both_encodings() {
    for lp in [Loop::None, Loop::Outer, Loop::Inner] {
        for (a, b) in [
            (Tap::Hops(1), Tap::Hops(2)),
            (Tap::Delays(1), Tap::Delays(2)),
        ] {
            assert_ne!(
                tap_signature(a, lp, false),
                tap_signature(b, lp, false),
                "{lp:?} {a:?} {b:?}"
            );
        }
    }
}

#[test]
fn cone_signature_changes_with_tap_and_loop_target_alone_and_ignores_node_ids() {
    for taps in [
        [Tap::Hops(1), Tap::Hops(2)],
        [Tap::Delays(1), Tap::Delays(2)],
    ] {
        let mut seen = BTreeSet::new();
        for tap in taps {
            for lp in [Loop::Outer, Loop::Inner] {
                let sig = tap_signature(tap, lp, false);
                assert_eq!(
                    sig,
                    tap_signature(tap, lp, true),
                    "renumbered {tap:?} {lp:?}"
                );
                seen.insert(sig);
            }
        }
        assert_eq!(seen.len(), 4, "{taps:?}: {seen:?}");
    }
}

/// Coverage of `(t mod P, q_t)` (DR #70.15) within one wake window of the fork. `k = 4` is recorded
/// as incomplete and not asserted.
#[test]
fn x_db_tape_covers_every_ring_phase_and_query_pair_at_k1_and_k2() {
    let growth = GrowthConfig::default();
    let (w_wake, _) = derived_wake_sleep_windows(&EconomyConfig::default(), &growth);
    for k in [1u8, 2] {
        let q = x_db_queries(k, w_wake as usize);
        for p in growth.min_ring_period..=growth.max_ring_period {
            // The tape starts at the fork tick, so check every ring phase at the fork.
            for fork in 0..p {
                let pairs: BTreeSet<(usize, u64)> = q
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| ((fork + i) % p, v))
                    .collect();
                assert_eq!(pairs.len(), p << k, "k={k} P={p} fork={fork}");
            }
        }
    }
}

/// Pattern draws recorded before the decoupling from `GrowthConfig` (DR #69.7): FNV-1a over
/// `(P, symbols)` for `k = 1, 2, 4` and seeds `0..256`, plus three literal draws.
#[test]
fn periodic_pattern_draws_are_unchanged_by_the_decoupling() {
    let draw = |k, seed| PeriodicPattern::draw(width(k), SeedBank::new(seed));
    assert_eq!(draw(1, 0).symbols(), [0, 1, 1, 1, 1]);
    assert_eq!(draw(2, 0).symbols(), [1, 2, 3, 3, 2]);
    assert_eq!(draw(4, 0).symbols(), [7, 11, 13, 15, 10]);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for k in [1u8, 2, 4] {
        for seed in 0..256 {
            let pattern = draw(k, seed);
            let words = std::iter::once(pattern.period() as u64);
            for word in words.chain(pattern.symbols().iter().copied()) {
                hash = (hash ^ word).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    assert_eq!(hash, 0xf034_c7f1_9a6a_964b);
}

/// Feeds `matches` to a fresh trigger with a fixed guard reading; returns it.
fn drive_lock(k: u8, matches: &[bool], guard: (bool, usize)) -> EvidenceLock {
    let w = width(k);
    let window = arkhe::structural::effective_diagnostic_window(w, &GrowthConfig::default());
    let mut lock = EvidenceLock::new(w, window);
    for (t, &hit) in matches.iter().enumerate() {
        lock.observe(t as u64 + 1, 0, u64::from(!hit), || guard);
    }
    lock
}

#[test]
fn lock_threshold_matches_the_ruled_values() {
    for (k, window, bits) in [(1u8, 64, 60.17), (2, 64, 118.15), (4, 128, 470.66)] {
        let got =
            arkhe::structural::effective_diagnostic_window(width(k), &GrowthConfig::default());
        assert_eq!(got, window, "k={k}");
        let h = lock_threshold_bits(width(k), window);
        assert!((h - bits).abs() < 0.005, "k={k}: h*={h}");
    }
}

#[test]
fn an_error_free_window_locks_at_its_last_tick_whatever_the_guard_says() {
    for (k, window) in [(1u8, 64usize), (2, 64), (4, 128)] {
        // A fresh run, a run after misses, and a buffer just emptied by a structural edit.
        for (lead, guard) in [(0, (true, 0)), (200, (true, window)), (7, (false, 0))] {
            let mut matches = vec![false; lead];
            matches.extend(vec![true; window]);
            assert_eq!(
                drive_lock(k, &matches, guard).t_lock(),
                Some((lead + window) as u64),
                "k={k} lead={lead} {guard:?}"
            );
            matches.pop();
            assert_eq!(drive_lock(k, &matches, guard).t_lock(), None);
        }
    }
}

#[test]
fn a_run_with_errors_locks_only_through_the_growth_guard() {
    // One error at k = 1: the evidence reaches h* at the 72nd tick from the start of the run.
    let mut matches = vec![true; 100];
    matches[30] = false;
    let quiet = drive_lock(1, &matches, (false, 64));
    assert_eq!(quiet.t_lock(), Some(72));
    assert_eq!(quiet.lock_guard_short_buffer(), 0);
    assert_eq!(quiet.lock_blocked_by_growth_guard(), 0);

    // Undecided and blocking guards withhold the lock until the 64 ticks after the error match.
    let short = drive_lock(1, &matches, (false, 63));
    assert_eq!(short.t_lock(), Some(31 + 64));
    assert_eq!(short.lock_guard_short_buffer(), 31 + 64 - 72);
    assert_eq!(short.lock_blocked_by_growth_guard(), 0);
    let blocked = drive_lock(1, &matches, (true, 64));
    assert_eq!(blocked.t_lock(), Some(31 + 64));
    assert_eq!(blocked.lock_blocked_by_growth_guard(), 31 + 64 - 72);
    assert_eq!(blocked.lock_guard_short_buffer(), 0);
}

#[test]
fn a_refutation_reset_discards_the_evidence() {
    let mut lock = drive_lock(1, &[true; 64], (false, 64));
    assert_eq!(lock.t_lock(), Some(64));
    lock.reset();
    assert_eq!(lock.t_lock(), None);
    for t in 65..128 {
        assert!(!lock.observe(t, 0, 0, || (false, 64)), "t={t}");
    }
    assert!(lock.observe(128, 0, 0, || (false, 64)));
}

#[test]
fn reading_the_growth_guard_does_not_change_the_learner() {
    let cell = spec(M6TaskKind::SpuriousFork, 2, M6Regime::NoisyHigh);
    let run = |probe: bool| {
        let episode =
            EpisodeState::new(cell, 3, SleepSchedule::ConsistencyOnly, 600, None).unwrap();
        let (mut learner, mut env) = (episode.learner.clone(), episode.env.clone());
        let mut budget = arkhe::baselines::TickBudget::new(u64::MAX);
        let (mut clean, mut obs) = (vec![0u64; 2], vec![0u64; 2]);
        let mut predictions = Vec::new();
        for _ in 0..600 {
            predictions.push(arkhe::baselines::PredictorBaseline::predict(
                &mut learner,
                &mut budget,
            ));
            env.step_frame(&ActionFrame::Passive, &mut clean, &mut obs);
            let _ = arkhe::baselines::PredictorBaseline::observe(&mut learner, &obs, &mut budget);
            if probe {
                let _ = learner.lock_growth_guard(1);
            }
        }
        (
            predictions,
            learner.editable().circuit().clone(),
            learner.editable().state().registers().to_vec(),
            format!("{:?}", learner.compute_ledger()),
            format!("{:?}", learner.telemetry()),
        )
    };
    let (quiet, probed) = (run(false), run(true));
    assert!(quiet.1.node_count() > 0, "the run must grow structure");
    assert_eq!(quiet, probed);
}

/// DR #71.1: the replay of a refuted cone. An exact true law with a ring that reads `A` ties 1
/// against 1 (wrongful), the spurious copy of `A` matches less under do(A).
#[test]
fn cone_replay_calls_an_exact_ring_law_wrongful_and_a_spurious_law_not() {
    let w = width(2);
    let cell = spec(M6TaskKind::SpuriousFork, 2, M6Regime::Clean);
    let mut env = cell.build_env(1).unwrap();
    let pattern = env.generator().pattern().unwrap().clone();
    let ring = c1_true(w, &pattern);
    let p = pattern.minimal_period();
    let ticks = 32;
    let (_, prev) = warmed_state(&split_fan_out(&ring), &mut env, ticks);
    let mut registers: Vec<u64> = (0..p)
        .map(|i| pattern.symbols()[(ticks + p - 1 - i) % p])
        .collect();
    let tape = eval_tape(cell.kind, w, 1, EVAL_CAUSAL_STREAM, 64);
    let replay =
        |c: &Circuit, registers: &[u64]| replay_cone(c, registers, 1, 0, &env, &prev, &tape);

    // A law that reads no `A` has no do-tick.
    assert_eq!(replay(&split_fan_out(&ring), &registers).wrongful, None);

    // The ring plus `x - x` of the delayed `A`: exact, and its support holds `A`.
    let mut exact = Circuit::new(w, 2, 2, WireDelayMode::Combinational);
    for node in ring.nodes() {
        exact.add_node(*node);
    }
    for edge in ring.edges() {
        if !matches!(edge.dst, SignalSink::BoundaryOut(_)) {
            exact.connect(edge.src, edge.dst);
        }
    }
    let node_out = |node, port| SignalSource::NodeOut { node, port };
    let ring_out = ring.edges().iter().find_map(|e| match e.dst {
        SignalSink::BoundaryOut(_) => Some(e.src),
        SignalSink::NodeIn { .. } => None,
    });
    let lag = exact.add_node(Primitive::delay_zero());
    let split = exact.add_node(Primitive::Split);
    let sub = exact.add_node(Primitive::Sub);
    let add = exact.add_node(Primitive::Add);
    let into = |node, port| SignalSink::NodeIn { node, port };
    exact.connect(SignalSource::BoundaryIn(0), into(lag, 0));
    exact.connect(node_out(lag, 0), into(split, 0));
    exact.connect(node_out(split, 0), into(sub, 0));
    exact.connect(node_out(split, 1), into(sub, 1));
    // The ring node now fans out to the ring and to the adder.
    exact.connect(ring_out.unwrap(), into(add, 0));
    exact.connect(node_out(sub, 0), into(add, 1));
    exact.connect(node_out(add, 0), SignalSink::BoundaryOut(1));
    let exact = split_fan_out(&exact);
    registers.push(0);
    let out = replay(&exact, &registers);
    assert!(out.do_ticks > 0);
    assert_eq!(
        (out.passive_matches, out.do_matches),
        (out.do_ticks, out.do_ticks)
    );
    assert_eq!(out.wrongful, Some(true));

    let mut spurious = Circuit::new(w, 2, 2, WireDelayMode::Combinational);
    spurious.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(1));
    let out = replay(&spurious, &[]);
    assert_eq!(out.passive_matches, out.do_ticks);
    assert!(out.do_matches < out.passive_matches);
    assert_eq!(out.wrongful, Some(false));
}
