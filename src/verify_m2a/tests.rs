use super::eval::*;
use super::reactive::*;
use super::*;
use crate::substrate::Primitive;

#[test]
fn holdout_guards_reject_m1_m2a_and_m2b_ranges() {
    // M1 (10000..=10019), closed M2a (30000..=30019), closed M2b (40000..=40019),
    // closed M3 v1 (50000..=50019), M3 v2 (50100..=50199), and M4a (60000..=60099)
    // are always refused even with allow_holdout=true.
    for blocked in [10_000u32, 30_000, 40_000, 50_000, 50_100, 60_000, 60_050] {
        assert!(
            check_milestone_seed_range("verify-m2a", u64::from(blocked), u64::from(20u32), false)
                .is_err()
        );
        assert!(
            check_milestone_seed_range("verify-m2a", u64::from(blocked), u64::from(20u32), true)
                .is_err()
        );
        assert!(
            check_milestone_seed_range(
                "verify-m2a",
                u64::from(blocked - 10),
                u64::from(20u32),
                true
            )
            .is_err()
        );
    }
    assert!(
        check_milestone_seed_range("verify-m2a", u64::from(29_900u32), u64::from(101u32), false)
            .is_err()
    );

    // Disjoint development ranges succeed cleanly.
    for safe in [0u32, 20, 20_080, 49_980, 50_020, 50_200, 59_980, 60_400] {
        assert!(
            check_milestone_seed_range("verify-m2a", u64::from(safe), u64::from(20u32), false)
                .is_ok()
        );
    }
    assert!(check_milestone_seed_range("verify-m2a", 60_200, 20, true).is_err());
    assert!(check_milestone_seed_range("verify-m2a", 60_300, 20, false).is_err());
    assert!(check_milestone_seed_range("verify-m2a", 60_300, 20, true).is_err());
    assert!(
        check_milestone_seed_range("verify-m2a", u64::from(20u32), u64::from(1_000u32), false)
            .is_ok()
    );
}

#[test]
fn g2a5_search_baseline_seed_ok_accepts_exact_solution_parity_only_at_100pct_match() {
    let mk = |target_kt: f64, match_rate: f64| G2a5RunMetrics {
        target_kt,
        native_prob_log_loss: None,
        target_clean_match_rate: match_rate,
        compute_ticks_consumed: 0,
        mode: BudgetAccountingMode::CandidateHistoryReplay,
    };
    // Strict >= 0.25 margin passes regardless of match rate.
    assert!(g2a5_search_baseline_seed_ok(
        &mk(0.10, 0.90),
        &mk(0.36, 0.70)
    ));
    // Smaller margin without exact 100% clean match fails.
    assert!(!g2a5_search_baseline_seed_ok(
        &mk(0.10, 0.999),
        &mk(0.10, 0.999)
    ));
    assert!(!g2a5_search_baseline_seed_ok(
        &mk(0.10, 1.0),
        &mk(0.20, 0.98)
    ));
    // Exact 100% clean-match tie within 1e-6 passes (Rec 5-a).
    assert!(g2a5_search_baseline_seed_ok(
        &mk(0.0123450, 1.0),
        &mk(0.0123455, 1.0)
    ));
    // Exceeding 1e-6 KT gap even at 100% match fails.
    assert!(!g2a5_search_baseline_seed_ok(
        &mk(0.012345, 1.0),
        &mk(0.012348, 1.0)
    ));
}

#[test]
fn causal_reactive_oracle_matches_clean_t2_and_mean_dev_helper_tracks_bias() {
    let d0 = driver_small_0();
    let d1 = driver_small_1();
    let sb = SeedBank::new(0);
    for (width, cfg) in [
        (
            Width::BITS_1,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        ),
        (
            Width::BITS_2,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        ),
    ] {
        let gen_cfg = cfg.build(width).unwrap();
        let ch = gen_cfg.channels();
        let target = usize::from(ch) - 1;
        let mut env = NoisyEnvironment::new(gen_cfg, NoiseModel::None, sb).unwrap();
        let mut oracle = CausalReactiveOracle::from_config(width, ch, &cfg);
        let sc = run_prequential_harness(
            &mut env,
            &mut oracle,
            DEFAULT_M2A_HORIZON,
            DEFAULT_M2A_WARMUP,
            DEFAULT_M2A_BUDGET,
            None,
            None,
        );
        assert_eq!(sc.per_channel[target].post_transient_clean_mismatches, 0);
    }

    let s_ok = [
        [(0.49, 0.4529), (0.60, 0.6116), (0.50, 0.50), (0.80, 0.8071)],
        [(0.42, 0.4529), (0.62, 0.6116), (0.50, 0.50), (0.81, 0.8071)],
    ];
    assert!(max_g2a4b_mean_h_reactive_dev(&s_ok) <= 0.040);
    let s_fail = [[(0.50, 0.4529), (0.61, 0.6116), (0.50, 0.50), (0.81, 0.8071)]];
    assert!(max_g2a4b_mean_h_reactive_dev(&s_fail) > 0.040);
}

#[test]
fn coprime_high_degree_lfsrs_reach_maximal_periods_and_cross_cone_bfs_detects_coupling() {
    // Verify deg 11 (2047) and deg 9 (511) drivers are full period at Width::BITS_1.
    for (driver, expected_period) in [(driver_hi_0(), 2047usize), (driver_hi_1(), 511usize)] {
        let mut gen_lfsr = GeneratorConfig::T3c_Lfsr {
            taps: driver.taps,
            init: driver.init,
        }
        .build(Width::BITS_1)
        .unwrap();
        let mut first_window = Vec::with_capacity(expected_period);
        let mut out = [0u64];
        for _ in 0..expected_period {
            gen_lfsr.next_clean_frame(&mut out);
            first_window.push(out[0]);
        }
        let mut second_window = Vec::with_capacity(expected_period);
        for _ in 0..expected_period {
            gen_lfsr.next_clean_frame(&mut out);
            second_window.push(out[0]);
        }
        assert_eq!(first_window, second_window);
        assert!(first_window[..expected_period - 1].iter().any(|&b| b != 0));
    }

    // Cross-channel cone BFS test.
    let mut circ = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let eqz = circ.add_node(Primitive::Eqz);
    circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    circ.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    assert!(circuit_target_cone_uses_cross_channel(&circ, 1));
    assert!(!circuit_target_cone_uses_cross_channel(&circ, 0));
}

#[test]
fn fast_single_seed_m2a_suite_executes_cleanly() {
    let summary =
        run_m2a_verification_suite(0, 1, DEFAULT_M2A_HORIZON, false).expect("m2a seed 0 runs");
    assert_eq!(summary.gates.len(), 5);
    assert_eq!(summary.excluded_cases, 0);
    for g in &summary.gates {
        assert!(
            g.passed,
            "gate {} failed on seed 0: {:?}",
            g.gate, g.failures
        );
    }
    assert!(summary.all_passed);
}
