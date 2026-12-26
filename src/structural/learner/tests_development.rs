#[test]
fn ticks_per_hop_multistage_tasks_run_without_missing_ancestry_panic() {
    let mut learner = ArkheLearner::new(
        Width::BITS_1,
        1,
        WireDelayMode::TicksPerHop,
        GrowthConfig::default(),
        SeedBank::new(7),
    )
    .unwrap();
    let mut budget = TickBudget::new(200_000);
    let motif = [0u64, 1, 1];
    for t in 0..800 {
        let _ = learner.predict(&mut budget);
        learner.observe(&[motif[t % 3]], &mut budget);
    }
    assert!(learner.best_circuit().unwrap().compile().is_ok());
    assert!(learner.sprout_events() >= 1);
}

#[test]
fn noisy_nonzero_constants_halt_at_zero_nodes_without_thrashing() {
    let cases = [(Width::BITS_1, 1u64), (Width::BITS_2, 3u64)];
    for (width, val) in cases {
        for seed in 0..10u64 {
            let seeds = SeedBank::new(seed);
            let mut learner = ArkheLearner::new(
                width,
                1,
                WireDelayMode::Combinational,
                GrowthConfig::default(),
                seeds,
            )
            .unwrap();
            let generator = GeneratorConfig::T1_Constant { value: val }
                .build(width)
                .unwrap();
            let mut env = NoisyEnvironment::new(
                generator,
                NoiseModel::IndependentSubstitution {
                    epsilon: 0.05,
                    channels: vec![0],
                },
                seeds,
            )
            .unwrap();
            let mut budget = TickBudget::new(300_000);
            let mut clean = [0u64];
            let mut obs = [0u64];
            for _ in 0..1024 {
                let _ = learner.predict(&mut budget);
                env.step_frame(&mut clean, &mut obs);
                learner.observe(&obs, &mut budget);
            }
            let tel = learner.telemetry();
            assert_eq!(
                tel.sprout_events,
                0,
                "width={} val={val} seed={seed} sprouted on noisy constant",
                width.bits()
            );
            assert_eq!(tel.starvation_prune_events, 0);
            assert_eq!(tel.final_node_count, 0);
        }
    }
}

#[test]
fn sparse_rare_event_ring_discovery_and_mdl_sign_convention() {
    let mut learner = ArkheLearner::new(
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(11),
    )
    .unwrap();
    let mut generator = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 0, 0, 0, 1],
    }
    .build(Width::BITS_1)
    .unwrap();
    let mut budget = TickBudget::new(300_000);
    let mut tail_matches = 0usize;
    let mut truth = [0u64];
    for t in 0..800 {
        let pred = learner.predict(&mut budget);
        generator.next_clean_frame(&mut truth);
        if t >= 400 && pred[0] == truth[0] {
            tail_matches += 1;
        }
        learner.observe(&truth, &mut budget);
    }
    let tel = learner.telemetry();
    assert!(tel.ring_closure_events >= 1);
    assert_eq!(tel.starvation_prune_events, 0);
    assert_eq!(tail_matches, 400);
    assert!(
        tel.null_calibrated_mdl_delta_bits < 0.0,
        "compression must yield negative MDL delta, got {}",
        tel.null_calibrated_mdl_delta_bits
    );
}

#[test]
fn two_channel_ring_closure_preserves_other_channel_subcircuit() {
    let mut learner = ArkheLearner::new(
        Width::BITS_1,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(23),
    )
    .unwrap();
    let mut budget = TickBudget::new(500_000);
    let motif_ch1 = [0u64, 0, 0, 0, 1];
    let mut ch0_tail_matches = 0usize;
    let mut ch1_tail_matches = 0usize;
    for t in 0..900 {
        let pred = learner.predict(&mut budget);
        let truth = [(t % 2) as u64, motif_ch1[t % 5]];
        if t >= 500 {
            if pred[0] == truth[0] {
                ch0_tail_matches += 1;
            }
            if pred[1] == truth[1] {
                ch1_tail_matches += 1;
            }
        }
        learner.observe(&truth, &mut budget);
    }
    assert!(learner.sprout_events() >= 1);
    assert!(learner.ring_closure_events() >= 1);
    assert_eq!(
        ch0_tail_matches, 400,
        "channel 0 subcircuit must survive channel 1 ring closure"
    );
    assert_eq!(
        ch1_tail_matches, 400,
        "channel 1 ring must lock phase cleanly"
    );
}

#[test]
fn s3a_neg_add_const_solves_three_x_plus_one_t2_delayed_affine_k2() {
    use crate::env::LfsrStage;
    use crate::substrate::Primitive;

    let driver = LfsrStage {
        taps: vec![0, 1, 0, 0, 1], // x^5 + x^2 + 1 primitive
        init: vec![1, 0, 1, 1, 0],
    };
    let mut generator = GeneratorConfig::T2_DelayedAffine {
        driver,
        lag: 1,
        mul_a: 3,
        add_b: 1,
    }
    .build(Width::BITS_2)
    .unwrap();

    let mut learner = ArkheLearner::new(
        Width::BITS_2,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(5),
    )
    .unwrap();
    let mut budget = TickBudget::new(200_000);
    let mut truth = [0u64, 0];
    let mut ch1_tail_matches = 0usize;
    for t in 0..1200 {
        let pred = learner.predict(&mut budget);
        generator.next_clean_frame(&mut truth);
        if t >= 700 && pred[1] == truth[1] {
            ch1_tail_matches += 1;
        }
        learner.observe(&truth, &mut budget);
    }
    assert_eq!(ch1_tail_matches, 500);
    let has_sub = learner
        .best_circuit()
        .unwrap()
        .nodes()
        .iter()
        .any(|node| matches!(node, Primitive::Sub));
    assert!(
        has_sub,
        "expected NegAddConst to materialize Primitive::Sub"
    );
}

#[test]
fn tph_arm_offset_alignment_solves_all_five_m2a_tasks() {
    use crate::env::{CrossLinearOp, CrossNonlinearOp, LfsrStage};

    let d0 = LfsrStage {
        taps: vec![0, 1, 0, 0, 1], // deg 5 primitive
        init: vec![1, 1, 0, 1, 0],
    };
    let d1 = LfsrStage {
        taps: vec![1, 0, 0, 1], // deg 4 primitive
        init: vec![1, 0, 1, 1],
    };

    let cases: Vec<(Width, &str, usize, GeneratorConfig)> = vec![
        (
            Width::BITS_2,
            "DelayedAffine(d=3)",
            2,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 3,
                mul_a: 3,
                add_b: 1,
            },
        ),
        (
            Width::BITS_2,
            "CrossSum(d=3,3)",
            3,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 3,
                op: CrossLinearOp::Add,
            },
        ),
        (
            Width::BITS_2,
            "CrossSum(d=3,5)",
            3,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 5,
                op: CrossLinearOp::Add,
            },
        ),
        (
            Width::BITS_2,
            "AddEqz(d=3,4)",
            3,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 4,
                op: CrossNonlinearOp::AddEqz,
            },
        ),
        (
            Width::BITS_2,
            "MulEqz(d=3,4)",
            3,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 4,
                op: CrossNonlinearOp::MulEqz,
            },
        ),
        (
            Width::BITS_1,
            "MulEqzPair(d=4,4)",
            3,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 4,
                lag_1: 4,
                op: CrossNonlinearOp::MulEqzPair,
            },
        ),
    ];

    for (width, label, k_ports, gen_cfg) in cases {
        let mut generator = gen_cfg.build(width).unwrap();
        let mut learner = ArkheLearner::new(
            width,
            k_ports as u16,
            WireDelayMode::TicksPerHop,
            GrowthConfig::default(),
            SeedBank::new(13),
        )
        .unwrap();
        let mut budget = TickBudget::new(250_000);
        let mut truth = vec![0u64; k_ports];
        let target_port = k_ports - 1;
        let mut tail_matches = 0usize;
        for t in 0..1600 {
            let pred = learner.predict(&mut budget);
            generator.next_clean_frame(&mut truth);
            if t >= 1100 && pred[target_port] == truth[target_port] {
                tail_matches += 1;
            }
            learner.observe(&truth, &mut budget);
        }
        let circuit = learner.best_circuit().unwrap();
        assert!(
            circuit.edges().iter().all(|e| e.hops == 1),
            "{label}: every edge in TicksPerHop must have edge.hops == 1"
        );
        assert_eq!(
            tail_matches, 500,
            "{label}: expected 500/500 tail matches, got {tail_matches}"
        );
    }
}

#[test]
fn c1a_epoch1_cross_channel_selection_solves_nonlinear_mul_eqz() {
    use crate::env::{CrossNonlinearOp, LfsrStage};

    let d0 = LfsrStage {
        taps: vec![0, 1, 0, 0, 1],
        init: vec![1, 0, 1, 1, 0],
    };
    let d1 = LfsrStage {
        taps: vec![1, 0, 0, 1],
        init: vec![1, 1, 0, 1],
    };
    let mut generator = GeneratorConfig::T2_CrossNonlinear {
        driver_0: d0,
        driver_1: d1,
        lag_0: 1,
        lag_1: 2,
        op: CrossNonlinearOp::MulEqz,
    }
    .build(Width::BITS_2)
    .unwrap();

    let mut learner = ArkheLearner::new(
        Width::BITS_2,
        3,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(17),
    )
    .unwrap();
    let mut budget = TickBudget::new(200_000);
    let mut truth = [0u64; 3];
    let mut tail_matches = 0usize;
    for t in 0..1200 {
        let pred = learner.predict(&mut budget);
        generator.next_clean_frame(&mut truth);
        if t >= 700 && pred[2] == truth[2] {
            tail_matches += 1;
        }
        learner.observe(&truth, &mut budget);
    }
    assert!(learner.sprout_events() >= 1);
    assert_eq!(tail_matches, 500);
}

#[test]
fn c2a_ring_before_deepening_closes_ring_first_and_locks_deep_lags() {
    use crate::env::LfsrStage;

    // 1. Rare-event period-5 ring closes via C2-a Stage 0 -> Ring BEFORE any deepening step.
    let mut ring_learner = ArkheLearner::new(
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(11),
    )
    .unwrap();
    let mut ring_gen = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 0, 0, 0, 1],
    }
    .build(Width::BITS_1)
    .unwrap();
    let mut ring_budget = TickBudget::new(200_000);
    let mut truth1 = [0u64];
    let mut ring_tail = 0usize;
    for t in 0..800 {
        let pred = ring_learner.predict(&mut ring_budget);
        ring_gen.next_clean_frame(&mut truth1);
        if t >= 400 && pred[0] == truth1[0] {
            ring_tail += 1;
        }
        ring_learner.observe(&truth1, &mut ring_budget);
    }
    let ring_tel = ring_learner.telemetry();
    assert!(ring_tel.ring_closure_events >= 1);
    assert_eq!(
        ring_tel.lag_deepening_steps, 0,
        "ring closure must run before progressive lag deepening"
    );
    assert_eq!(ring_tail, 400);

    // 2. Non-aliasing deep T2 tasks (d = 5, 6, 8) lock via progressive deepening.
    let driver = LfsrStage {
        taps: vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1], // x^11 + x^9 + 1 primitive (taps at lags 9, 11)
        init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
    };
    for width in [Width::BITS_1, Width::BITS_2] {
        for lag in [5usize, 6, 8] {
            let mut gen_deep = GeneratorConfig::T2_DelayedAffine {
                driver: driver.clone(),
                lag,
                mul_a: 1,
                add_b: 1,
            }
            .build(width)
            .unwrap();
            let mut learner = ArkheLearner::new(
                width,
                2,
                WireDelayMode::Combinational,
                GrowthConfig::default(),
                SeedBank::new(19 + lag as u64),
            )
            .unwrap();
            let mut budget = TickBudget::new(200_000);
            let mut truth = [0u64; 2];
            let mut tail = 0usize;
            for t in 0..1600 {
                let pred = learner.predict(&mut budget);
                gen_deep.next_clean_frame(&mut truth);
                if t >= 1100 && pred[1] == truth[1] {
                    tail += 1;
                }
                learner.observe(&truth, &mut budget);
            }
            let tel = learner.telemetry();
            assert!(
                tel.lag_deepening_steps >= 1,
                "k={} lag={lag}: expected lag_deepening_steps >= 1",
                width.bits()
            );
            assert_eq!(
                tail,
                500,
                "k={} lag={lag}: expected 500/500 tail matches, got {tail}",
                width.bits()
            );
        }
    }

    // 3. Unreachable deep lag (d = 15 > deepening_max_lag = 12) at Width::BITS_1 with
    //    default GrowthConfig emits lag_horizon_bound at most once per multi-band check.
    let mut gen_unreach = GeneratorConfig::T2_DelayedAffine {
        driver,
        lag: 15,
        mul_a: 1,
        add_b: 0,
    }
    .build(Width::BITS_1)
    .unwrap();
    let mut learner_unreach = ArkheLearner::new(
        Width::BITS_1,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(41),
    )
    .unwrap();
    let mut budget_unreach = TickBudget::new(200_000);
    let mut truth_u = [0u64; 2];
    for _ in 0..180 {
        let _ = learner_unreach.predict(&mut budget_unreach);
        gen_unreach.next_clean_frame(&mut truth_u);
        learner_unreach.observe(&truth_u, &mut budget_unreach);
    }
    let tel_u = learner_unreach.telemetry();
    assert!(tel_u.lag_deepening_steps >= 2);
    assert!(tel_u.lag_horizon_bound >= 1);
    assert_eq!(tel_u.sites.lag_total(), tel_u.lag_horizon_bound);
}

#[test]
fn s2_per_port_tick_budget_fairness_prevents_starvation_and_redistributes_idle_share() {
    use crate::env::LfsrStage;

    // 1. Noisy unlearnable channel 0 must not starve learnable channel 1.
    let mut noisy_ch0 = NoisyEnvironment::new(
        GeneratorConfig::T1_Constant { value: 0 }
            .build(Width::BITS_2)
            .unwrap(),
        NoiseModel::IndependentSubstitution {
            epsilon: 0.75,
            channels: vec![0],
        },
        SeedBank::new(71),
    )
    .unwrap();
    let mut alt_ch1 = GeneratorConfig::T1_Alternating { a: 0, b: 1 }
        .build(Width::BITS_2)
        .unwrap();
    let mut learner = ArkheLearner::new(
        Width::BITS_2,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(73),
    )
    .unwrap();
    let mut budget = TickBudget::new(100_000);
    let mut c0 = [0u64];
    let mut o0 = [0u64];
    let mut c1 = [0u64];
    let mut ch1_tail = 0usize;
    for t in 0..900 {
        let pred = learner.predict(&mut budget);
        noisy_ch0.step_frame(&mut c0, &mut o0);
        alt_ch1.next_clean_frame(&mut c1);
        if t >= 400 && pred[1] == c1[0] {
            ch1_tail += 1;
        }
        learner.observe(&[o0[0], c1[0]], &mut budget);
    }
    assert_eq!(
        ch1_tail, 500,
        "learnable channel 1 must lock despite noisy channel 0 consuming its port share"
    );

    // 2. Idle zero_error port 0 redistributes its unused share to deep active port 1.
    let mut gen_deep = GeneratorConfig::T2_DelayedAffine {
        driver: LfsrStage {
            taps: vec![1, 0, 0, 0, 0, 0, 1],
            init: vec![1, 0, 1, 1, 0, 1, 0],
        },
        lag: 15,
        mul_a: 1,
        add_b: 1,
    }
    .build(Width::BITS_2)
    .unwrap();
    let mut const0 = GeneratorConfig::T1_Constant { value: 0 }
        .build(Width::BITS_2)
        .unwrap();
    let mut idle_learner = ArkheLearner::new(
        Width::BITS_2,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(79),
    )
    .unwrap();
    let total_budget = 6_000u64;
    let mut idle_budget = TickBudget::new(total_budget);
    let mut f0 = [0u64];
    let mut f_deep = [0u64; 2];
    for _ in 0..500 {
        let _ = idle_learner.predict(&mut idle_budget);
        const0.next_clean_frame(&mut f0);
        gen_deep.next_clean_frame(&mut f_deep);
        idle_learner.observe(&[f0[0], f_deep[1]], &mut idle_budget);
    }
    assert_eq!(idle_learner.port_states[0].replay_ticks_consumed, 0);
    assert!(
        idle_learner.port_states[1].replay_ticks_consumed > total_budget / 2,
        "active port 1 ({}) should inherit unused budget beyond base_share ({})",
        idle_learner.port_states[1].replay_ticks_consumed,
        total_budget / 2
    );
}

#[test]
fn deep_d6_exact_rule_beats_transient_lossy_stage0_correlation_at_t63() {
    use crate::env::LfsrStage;

    let mut gen_deep = GeneratorConfig::T2_DelayedAffine {
        driver: LfsrStage {
            taps: vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1],
            init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
        },
        lag: 6,
        mul_a: 1,
        add_b: 1,
    }
    .build(Width::BITS_1)
    .unwrap();
    let mut learner = ArkheLearner::new(
        Width::BITS_1,
        2,
        WireDelayMode::Combinational,
        GrowthConfig::default(),
        SeedBank::new(0),
    )
    .unwrap();
    let mut budget = TickBudget::new(200_000);
    let mut truth = [0u64; 2];
    let mut mismatches_after_70 = 0usize;
    for t in 0..800 {
        let pred = learner.predict(&mut budget);
        gen_deep.next_clean_frame(&mut truth);
        if t >= 70 && pred[1] != truth[1] {
            mismatches_after_70 += 1;
        }
        learner.observe(&truth, &mut budget);
    }
    let tel = learner.telemetry();
    assert_eq!(
        mismatches_after_70, 0,
        "deep d=6 must immediately lock after t=63 without stalling on transient Stage-0 correlation"
    );
    assert!(tel.lag_deepening_steps >= 1);
    assert_eq!(tel.starvation_prune_events, 0);
}

#[test]
fn redundancy_sprouting_disabled_is_bit_identical_to_all_golden_fixtures() {
    use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};

    struct Fnv1a {
        hash: u128,
    }
    impl Fnv1a {
        fn new() -> Self {
            Self {
                hash: 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d,
            }
        }
        fn write(&mut self, bytes: &[u8]) {
            const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
            for &b in bytes {
                self.hash ^= u128::from(b);
                self.hash = self.hash.wrapping_mul(PRIME);
            }
        }
        fn finish_hex(&self) -> String {
            format!("{:032x}", self.hash)
        }
    }

    #[derive(Deserialize)]
    struct GoldenStub {
        trajectory_digest_fnv1a: String,
    }

    // Combinational fixtures are re-blessed under M2B-D3 + Rule 4 for Stage 3 comparators
    // (`redundancy_sprouting: true`), so pin their exact pre-M2b (8ca68a2) digests here while
    // keeping TicksPerHop fixtures checked directly against `tests/fixtures/golden/`.
    let cases = [
        (
            "alt_k1_comb_s20",
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            Width::BITS_1,
            WireDelayMode::Combinational,
            20u64,
            400u64,
            Some("fb7491d27d1417a707a3bcdea8b1a402"),
        ),
        (
            "alt_k1_tph_s20",
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            Width::BITS_1,
            WireDelayMode::TicksPerHop,
            20u64,
            400u64,
            None,
        ),
        (
            "alt_k2_comb_s21",
            GeneratorConfig::T1_Alternating { a: 0, b: 3 },
            Width::BITS_2,
            WireDelayMode::Combinational,
            21u64,
            400u64,
            Some("6040a5b86c2b7aeb8b2e8cf18cb7bc0b"),
        ),
        (
            "alt_k2_tph_s21",
            GeneratorConfig::T1_Alternating { a: 0, b: 3 },
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            21u64,
            400u64,
            None,
        ),
        (
            "motif011_k1_comb_s22",
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 1],
            },
            Width::BITS_1,
            WireDelayMode::Combinational,
            22u64,
            500u64,
            Some("b08c8033caaa77a60fb6e1aefa5144c7"),
        ),
        (
            "motif013_k2_comb_s22",
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3],
            },
            Width::BITS_2,
            WireDelayMode::Combinational,
            22u64,
            500u64,
            Some("9043490d712741f41307391cfe20fec6"),
        ),
        (
            "affine_k2_comb_s23",
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
            Width::BITS_2,
            WireDelayMode::Combinational,
            23u64,
            500u64,
            Some("2c877c12201c0b3ff82b5054377b853e"),
        ),
        (
            "affine_k2_tph_s23",
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            23u64,
            500u64,
            None,
        ),
    ];

    for (name, gen_cfg, width, wire_delay, seed, horizon, pinned_phase1_digest) in cases {
        let expected_digest = if let Some(pinned) = pinned_phase1_digest {
            pinned.to_owned()
        } else {
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
                .join("golden")
                .join(format!("{name}.json"));
            let golden: GoldenStub =
                serde_json::from_str(&std::fs::read_to_string(&path).expect("read fixture"))
                    .expect("parse fixture");
            golden.trajectory_digest_fnv1a
        };

        let seed_bank = SeedBank::new(seed);
        let generator = gen_cfg.build(width).expect("build generator");
        let mut env =
            NoisyEnvironment::new(generator, NoiseModel::None, seed_bank).expect("build env");
        let mut learner = ArkheLearner::new_with_config(
            width,
            1,
            wire_delay,
            EconomyConfig::default(),
            GrowthConfig {
                redundancy_sprouting: false,
                ..GrowthConfig::default()
            },
            seed_bank,
        )
        .expect("learner");
        let mut budget = TickBudget::new(100_000);
        let mut clean = [0u64; 1];
        let mut obs = [0u64; 1];
        let mut hasher = Fnv1a::new();
        for t in 0..horizon {
            env.step_frame(&mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            learner.observe(&obs, &mut budget);
            hasher.write(&t.to_le_bytes());
            for p in &pred {
                hasher.write(&p.to_le_bytes());
            }
            hasher.write(&learner.editable().structure_epoch().to_le_bytes());
            for n in learner.editable().economy().nodes() {
                hasher.write(&n.energy.to_bits().to_le_bytes());
            }
        }
        assert_eq!(learner.redundancy_sprout_events(), 0);
        assert_eq!(learner.active_comparator_count(), 0);
        assert_eq!(
            hasher.finish_hex(),
            expected_digest,
            "redundancy_sprouting=false must be bit-identical on {name}"
        );
    }
}

#[test]
fn alt_k1_comb_s20_stage3_comparator_audit() {
    use crate::env::{GeneratorConfig, NoiseModel, NoisyEnvironment};
    use crate::structural::graph_edit::derivation_cone_info;

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    struct AuditEvent {
        tick: u64,
        kind: String,
        node_count: usize,
        details: String,
    }
    #[derive(Deserialize)]
    struct GoldenEventsStub {
        events: Vec<AuditEvent>,
    }

    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("golden")
        .join("alt_k1_comb_s20.json");
    let golden: GoldenEventsStub =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read fixture"))
            .expect("parse fixture");

    let seed_bank = SeedBank::new(20);
    let generator = GeneratorConfig::T1_Alternating { a: 0, b: 1 }
        .build(Width::BITS_1)
        .expect("build generator");
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seed_bank).expect("build env");
    let mut learner = ArkheLearner::new_with_config(
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        GrowthConfig::default(),
        seed_bank,
    )
    .expect("learner");

    let mut budget = TickBudget::new(100_000);
    let mut clean = [0u64; 1];
    let mut obs = [0u64; 1];
    let mut events = Vec::new();
    let mut prev_sprouts = 0;
    let mut prev_prunes = 0;
    let mut prev_rings = 0;

    for t in 0..400u64 {
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.predict(&mut budget);
        learner.observe(&obs, &mut budget);

        if learner.sprout_events() > prev_sprouts {
            prev_sprouts = learner.sprout_events();
            events.push(AuditEvent {
                tick: t,
                kind: "Sprout".to_owned(),
                node_count: learner.editable().circuit().node_count(),
                details: format!("sprout_events={}", learner.sprout_events()),
            });
        }
        if learner.starvation_prune_events() > prev_prunes {
            prev_prunes = learner.starvation_prune_events();
            events.push(AuditEvent {
                tick: t,
                kind: "StarvationPrune".to_owned(),
                node_count: learner.editable().circuit().node_count(),
                details: format!("prune_events={}", learner.starvation_prune_events()),
            });
        }
        if learner.ring_closure_events() > prev_rings {
            prev_rings = learner.ring_closure_events();
            events.push(AuditEvent {
                tick: t,
                kind: "RingClosure".to_owned(),
                node_count: learner.editable().circuit().node_count(),
                details: format!("ring_events={}", learner.ring_closure_events()),
            });
        }
    }

    assert_eq!(events, golden.events);
    assert!(learner.redundancy_sprout_events() >= 1);
    assert_eq!(learner.starvation_prune_events(), 0);
    assert_eq!(learner.active_comparator_count(), 1);
    assert_eq!(learner.comparator_disagreement_ticks(), 0);

    let circ = learner.editable().circuit();
    let comp = &learner.editable().economy().comparators()[0];
    let pri_cone = derivation_cone_info(circ, &[SignalSink::BoundaryOut(0)]);
    let alt_cone = derivation_cone_info(
        circ,
        &[SignalSink::NodeIn {
            node: comp.sub_node,
            port: 1,
        }],
    );
    assert!(pri_cone.excl_nodes.is_disjoint(&alt_cone.excl_nodes));
    assert!(
        pri_cone
            .excl_reactive_leaves
            .is_disjoint(&alt_cone.excl_reactive_leaves)
    );

    let nodes: Vec<String> = circ.nodes().iter().map(|n| format!("{n:?}")).collect();
    let edges: Vec<String> = circ
        .edges()
        .iter()
        .map(|e| format!("{:?} -> {:?} (hops={})", e.src, e.dst, e.hops))
        .collect();
    eprintln!(
        "alt_k1_comb_s20_audit: nodes={nodes:?} edges={edges:?} \
             redundancy_sprout_events={} starvation_prune_events={} active_comparator_count={} \
             primary_mask={} alt_mask={} agree={} disagree={}",
        learner.redundancy_sprout_events(),
        learner.starvation_prune_events(),
        learner.active_comparator_count(),
        comp.primary_channel_mask,
        comp.alt_channel_mask,
        learner.comparator_agreement_ticks(),
        learner.comparator_disagreement_ticks(),
    );
}
