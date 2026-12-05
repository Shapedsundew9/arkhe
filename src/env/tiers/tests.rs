use super::*;
use crate::env::{NoiseModel, NoisyEnvironment, solve_epsilon_machine};
use crate::rng::SeedBank;

fn assert_spec_and_single_view_parity(
    cfg: &GeneratorConfig,
    width: Width,
    ticks: usize,
    verify_spec: bool,
) {
    let mut generator = cfg.build(width).expect("valid T2_MultiViewCoupled");
    assert_eq!(generator.channels(), 3);
    let (view_0, view_1, target) = match cfg {
        GeneratorConfig::T2_MultiViewCoupled {
            view_0,
            view_1,
            target,
            ..
        } => (
            view_0.normalized(width),
            view_1.normalized(width),
            target.normalized(width),
        ),
        other => panic!("expected T2_MultiViewCoupled, got {other:?}"),
    };

    let mut ch0_hist = Vec::with_capacity(ticks);
    let mut ch1_hist = Vec::with_capacity(ticks);
    let mut observed = Vec::with_capacity(ticks);
    let mut frame = [0u64; 3];

    for t in 0..ticks {
        generator.next_clean_frame(&mut frame);
        let pred_from_ch0 = target.predict_from_view_history(width, view_0, &ch0_hist);
        let pred_from_ch1 = target.predict_from_view_history(width, view_1, &ch1_hist);
        assert_eq!(
            pred_from_ch0, frame[2],
            "tick {t}: ch0 single-view prediction mismatch"
        );
        assert_eq!(
            pred_from_ch1, frame[2],
            "tick {t}: ch1 single-view prediction mismatch"
        );
        ch0_hist.push(frame[0]);
        ch1_hist.push(frame[1]);
        observed.push(frame.to_vec());
    }

    // Verify reset() determinism.
    generator.reset();
    for (t, expected) in observed.iter().enumerate() {
        generator.next_clean_frame(&mut frame);
        assert_eq!(&frame[..], &expected[..], "reset mismatch at tick {t}");
    }

    if verify_spec {
        let spec = generator.to_finite_state_spec().expect("finite state spec");
        assert_eq!(spec.channels, 3);
        assert_eq!(spec.width, width);
        let mut state = spec.initial_state;
        for (t, expected) in observed.iter().enumerate() {
            let (next_state, emission) = &spec.transitions[state];
            assert_eq!(
                emission, expected,
                "FiniteStateSpec emission mismatch at tick {t}"
            );
            state = *next_state;
        }
        let clean_summary = solve_epsilon_machine(&spec, &NoiseModel::None);
        assert_eq!(clean_summary.h_mu_bits_per_tick, 0.0);
        assert!(clean_summary.causal_state_count >= 1);
    }
}

#[test]
fn multiview_validation_rejects_non_invertible_duplicate_and_non_causal_configs() {
    let w1 = Width::new(1).expect("w1");
    let w2 = Width::new(2).expect("w2");
    let lfsr = MultiViewDriver::Lfsr {
        stage: LfsrStage {
            taps: vec![1, 1],
            init: vec![0, 1],
        },
    };
    let v0 = MultiViewTransform {
        delay: 0,
        mul_a: 1,
        add_b: 0,
    };
    let v1 = MultiViewTransform {
        delay: 1,
        mul_a: 3,
        add_b: 1,
    };
    let tgt = MultiViewTarget::Affine {
        lag: 2,
        mul_a: 1,
        add_b: 0,
    };

    let even_ch0 = GeneratorConfig::T2_MultiViewCoupled {
        driver: lfsr.clone(),
        view_0: MultiViewTransform {
            delay: 0,
            mul_a: 2,
            add_b: 0,
        },
        view_1: v1,
        target: tgt,
    };
    assert_eq!(
        even_ch0.build(w2).unwrap_err(),
        GeneratorError::NonInvertibleViewMultiplier {
            channel: 0,
            mul_a: 2,
        }
    );

    let even_ch1 = GeneratorConfig::T2_MultiViewCoupled {
        driver: lfsr.clone(),
        view_0: v0,
        view_1: MultiViewTransform {
            delay: 1,
            mul_a: 0,
            add_b: 1,
        },
        target: tgt,
    };
    assert_eq!(
        even_ch1.build(w1).unwrap_err(),
        GeneratorError::NonInvertibleViewMultiplier {
            channel: 1,
            mul_a: 0,
        }
    );

    // Distinct raw add_b that collide modulo 2^k must be rejected as DuplicateViewTransform.
    let dup_views = GeneratorConfig::T2_MultiViewCoupled {
        driver: lfsr.clone(),
        view_0: v0,
        view_1: MultiViewTransform {
            delay: 0,
            mul_a: 5,
            add_b: 4,
        },
        target: tgt,
    };
    assert_eq!(
        dup_views.build(w2).unwrap_err(),
        GeneratorError::DuplicateViewTransform
    );

    // Non-causal lag (lag == view_1.delay and lag_b <= view_1.delay).
    let non_causal_equal = GeneratorConfig::T2_MultiViewCoupled {
        driver: lfsr.clone(),
        view_0: v0,
        view_1: MultiViewTransform {
            delay: 2,
            mul_a: 1,
            add_b: 1,
        },
        target: MultiViewTarget::Affine {
            lag: 2,
            mul_a: 1,
            add_b: 0,
        },
    };
    assert_eq!(
        non_causal_equal.build(w2).unwrap_err(),
        GeneratorError::NonCausalMultiViewLag {
            channel: 1,
            view_delay: 2,
            target_lag: 2,
        }
    );

    let non_causal_binary = GeneratorConfig::T2_MultiViewCoupled {
        driver: lfsr,
        view_0: v0,
        view_1: MultiViewTransform {
            delay: 2,
            mul_a: 1,
            add_b: 1,
        },
        target: MultiViewTarget::AddEqz { lag_a: 5, lag_b: 1 },
    };
    assert_eq!(
        non_causal_binary.build(w2).unwrap_err(),
        GeneratorError::NonCausalMultiViewLag {
            channel: 1,
            view_delay: 2,
            target_lag: 1,
        }
    );

    let empty_motif = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::PeriodicMotif { motif: vec![] },
        view_0: v0,
        view_1: v1,
        target: tgt,
    };
    assert_eq!(
        empty_motif.build(w1).unwrap_err(),
        GeneratorError::EmptyMotif
    );

    let bad_lfsr = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::Lfsr {
            stage: LfsrStage {
                taps: vec![1, 1],
                init: vec![1],
            },
        },
        view_0: v0,
        view_1: v1,
        target: tgt,
    };
    assert_eq!(
        bad_lfsr.build(w1).unwrap_err(),
        GeneratorError::InvalidLfsrLengths {
            taps_len: 2,
            init_len: 1,
        }
    );
}

#[test]
fn multiview_linear_and_nonlinear_targets_match_spec_and_single_view_across_widths() {
    let small_lfsr = MultiViewDriver::Lfsr {
        stage: LfsrStage {
            taps: vec![1, 0, 1],
            init: vec![1, 0, 1],
        },
    };
    let periodic = MultiViewDriver::PeriodicMotif {
        motif: vec![0, 1, 3, 2, 1],
    };
    let affine_lag1 = MultiViewDriver::AffineLag1 {
        mul_a: 1,
        add_b: 1,
        init: 0,
    };

    let targets = [
        MultiViewTarget::Affine {
            lag: 3,
            mul_a: 3,
            add_b: 1,
        },
        MultiViewTarget::Eqz { lag: 3, add_b: 2 },
        MultiViewTarget::AddEqz { lag_a: 3, lag_b: 4 },
        MultiViewTarget::MulEqz { lag_a: 4, lag_b: 3 },
        MultiViewTarget::MulEqzPair { lag_a: 3, lag_b: 4 },
    ];

    let view_0 = MultiViewTransform {
        delay: 0,
        mul_a: 1,
        add_b: 0,
    };
    let view_1 = MultiViewTransform {
        delay: 2,
        mul_a: 3,
        add_b: 1,
    };

    for k in [1u8, 2u8] {
        let width = Width::new(k).expect("valid width");
        for driver in [&small_lfsr, &periodic, &affine_lag1] {
            for &target in &targets {
                let cfg = GeneratorConfig::T2_MultiViewCoupled {
                    driver: driver.clone(),
                    view_0,
                    view_1,
                    target,
                };
                assert_spec_and_single_view_parity(&cfg, width, 40, true);
            }
        }
    }
}

#[test]
fn multiview_high_degree_lfsr_and_serde_and_spec_bound() {
    let w1 = Width::new(1).expect("w1");
    let w2 = Width::new(2).expect("w2");
    // Degree-11 primitive LFSR driver (matches G2B.2/G2B.5 high-degree driver scale).
    let mut taps11 = vec![0u64; 11];
    taps11[1] = 1;
    taps11[10] = 1;
    let mut init11 = vec![0u64; 11];
    init11[0] = 1;
    init11[5] = 1;
    let cfg11 = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::Lfsr {
            stage: LfsrStage {
                taps: taps11,
                init: init11,
            },
        },
        view_0: MultiViewTransform {
            delay: 0,
            mul_a: 1,
            add_b: 0,
        },
        view_1: MultiViewTransform {
            delay: 1,
            mul_a: 3,
            add_b: 2,
        },
        target: MultiViewTarget::AddEqz { lag_a: 5, lag_b: 6 },
    };

    // Serde roundtrip + label sanity.
    let json = serde_json::to_string(&cfg11).expect("serialize T2_MultiViewCoupled");
    let parsed: GeneratorConfig =
        serde_json::from_str(&json).expect("deserialize T2_MultiViewCoupled");
    assert_eq!(parsed, cfg11);
    assert!(
        cfg11
            .build(w2)
            .unwrap()
            .name()
            .starts_with("T2_MultiViewCoupled(")
    );

    // Verify single-view causal predictability on high-degree driver for k=1 and k=2.
    assert_spec_and_single_view_parity(&cfg11, w1, 64, true);
    assert_spec_and_single_view_parity(&cfg11, w2, 64, false);

    // Exceeding DEFAULT_MAX_EXPORT_STATES returns StateSpaceTooLarge cleanly:
    // x^17 + x^3 + 1 primitive LFSR over F_2 has period 2^17 - 1 = 131_071 > 65_536.
    let mut taps17 = vec![0u64; 17];
    taps17[2] = 1;
    taps17[16] = 1;
    let mut init17 = vec![0u64; 17];
    init17[0] = 1;
    let cfg17 = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::Lfsr {
            stage: LfsrStage {
                taps: taps17,
                init: init17,
            },
        },
        view_0: MultiViewTransform {
            delay: 0,
            mul_a: 1,
            add_b: 0,
        },
        view_1: MultiViewTransform {
            delay: 0,
            mul_a: 1,
            add_b: 1,
        },
        target: MultiViewTarget::Affine {
            lag: 2,
            mul_a: 1,
            add_b: 0,
        },
    };
    let gen17 = cfg17.build(w1).expect("valid deg-17 multiview");
    assert!(matches!(
        gen17.to_finite_state_spec(),
        Err(SpecExportError::StateSpaceTooLarge { .. })
    ));
}

#[test]
fn multiview_with_channel_fault_schedule_recovers_cleanly_from_surviving_view() {
    let width = Width::new(2).expect("w2");
    let cfg = GeneratorConfig::T2_MultiViewCoupled {
        driver: MultiViewDriver::PeriodicMotif {
            motif: vec![0, 3, 2, 1],
        },
        view_0: MultiViewTransform {
            delay: 0,
            mul_a: 1,
            add_b: 0,
        },
        view_1: MultiViewTransform {
            delay: 0,
            mul_a: 3,
            add_b: 1,
        },
        target: MultiViewTarget::Affine {
            lag: 3,
            mul_a: 1,
            add_b: 0,
        },
    };
    let view_1 = MultiViewTransform {
        delay: 0,
        mul_a: 3,
        add_b: 1,
    };
    let target = MultiViewTarget::Affine {
        lag: 3,
        mul_a: 1,
        add_b: 0,
    };

    let fault_tick = 100u64;
    let noise = NoiseModel::ChannelFaultSchedule {
        base_epsilon: 0.0,
        base_channels: vec![],
        fault_tick,
        fault_epsilon: 0.75,
        fault_channels: vec![0],
    };
    let mut env = NoisyEnvironment::new(
        cfg.build(width).expect("valid config"),
        noise,
        SeedBank::new(42),
    )
    .expect("valid fault schedule");

    let mut ch1_hist = Vec::new();
    let mut clean = [0u64; 3];
    let mut obs = [0u64; 3];
    let mut ch0_mismatches_post_fault = 0usize;

    for t in 0..300u64 {
        env.step_frame(&mut clean, &mut obs);
        if t < fault_tick {
            assert_eq!(obs, clean, "pre-fault frame must be clean at t={t}");
        } else {
            assert_eq!(obs[1], clean[1], "ch1 stays clean post-fault at t={t}");
            assert_eq!(obs[2], clean[2], "ch2 stays clean post-fault at t={t}");
            if obs[0] != clean[0] {
                ch0_mismatches_post_fault += 1;
            }
        }
        let pred = target.predict_from_view_history(width, view_1, &ch1_hist);
        assert_eq!(
            pred, clean[2],
            "ch1-only prediction must stay exact at t={t}"
        );
        ch1_hist.push(obs[1]);
    }
    assert!(ch0_mismatches_post_fault > 50);
}
