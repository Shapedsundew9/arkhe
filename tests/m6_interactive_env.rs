//! M6 Phase 1a: interactive environment, task families C1-C4, arm loop and `explore-m6` CLI.

use arkhe::env::interactive_tasks::{G_ADD, law_g};
use arkhe::env::{
    ActionFrame, FiniteStateGenerator, InteractiveGenerator, M6Generator, M6TaskKind,
    NoisyEnvironment, PeriodicPattern,
};
use arkhe::harness::action_runner::{EpisodeState, PortLockTracker, RunUntil};
use arkhe::harness::action_tasks::{ActionTaskSpec, M6Regime};
use arkhe::harness::tasks::DEFAULT_M4A_PL_HORIZON;
use arkhe::metrics::circuit_code_bits_with_tax;
use arkhe::rng::SeedBank;
use arkhe::structural::sleep::{SleepSchedule, run_wake_sleep_episode};
use arkhe::structural::{ArkheLearner, EconomyConfig, GrowthConfig};
use arkhe::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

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
            out[1],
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
