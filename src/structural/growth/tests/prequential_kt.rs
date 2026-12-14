#[test]
fn prequential_kt_ln1p_numerical_stability_across_widths_k1_to_k64() {
    let cfg = GrowthConfig::default();
    let ln2 = std::f64::consts::LN_2;

    for width in [
        Width::BITS_1,
        Width::BITS_2,
        Width::new(4).unwrap(),
        Width::new(8).unwrap(),
        Width::new(64).unwrap(),
    ] {
        let bits = width.bits();
        let n = 64usize;

        // 1. All-distinct (or cyclic full-width) trace: compare against exact sequential ln_1p sum.
        let distinct_res: Vec<u64> = (0..n)
            .map(|t| {
                if bits == 64 {
                    (t as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1
                } else {
                    width.normalize((t as u64).wrapping_add(1))
                }
            })
            .collect();
        let norm_distinct: Vec<u64> = distinct_res.iter().map(|&v| width.normalize(v)).collect();
        let ctx_distinct = ResidualContext::new_with_config(&norm_distinct, width, cfg);
        let (l_base_distinct, _) = ctx_distinct.kt_base_and_cond_1d(&norm_distinct);
        assert!(
            l_base_distinct.is_finite() && l_base_distinct > 0.0,
            "k={bits}: l_base must be finite and positive, got {l_base_distinct}"
        );

        if bits == 64 {
            // At k=64, M_R/2 = 2^63; naive lgamma(N + 2^63) - lgamma(2^63) suffers total f64
            // mantissa cancellation, whereas ln_1p computes exact per-step surprisal.
            let half_m = 2.0f64.powi(63);
            let mut expected_distinct = 0.0f64;
            for t in 0..n {
                expected_distinct += 63.0 + ((t as f64) / half_m).ln_1p() / ln2 - (0.5f64).log2();
            }
            assert!(
                (l_base_distinct - expected_distinct).abs() <= 1e-11,
                "k=64 distinct l_base drift: got {l_base_distinct}, expected {expected_distinct}"
            );
            assert!(
                (l_base_distinct - 64.0 * (n as f64)).abs() < 1e-10,
                "k=64 distinct stream should cost ~64 bits/sample without cancellation, got {l_base_distinct}"
            );
        }

        // 2. Constant non-zero trace: verify exact KT sequential cost and finite constant_offset.
        let const_res = vec![1u64; n];
        let ctx_const = ResidualContext::new_with_config(&const_res, width, cfg);
        let (l_base_const, _) = ctx_const.kt_base_and_cond_1d(&const_res);
        assert!(
            l_base_const.is_finite() && l_base_const > 0.0,
            "k={bits}: constant l_base must be finite and positive"
        );
        let half_m = 2.0f64.powi(i32::from(bits) - 1);
        let mut expected_const = 0.0f64;
        for t in 0..n {
            expected_const +=
                f64::from(bits - 1) + ((t as f64) / half_m).ln_1p() / ln2 - (t as f64 + 0.5).log2();
        }
        assert!(
            (l_base_const - expected_const).abs() <= 1e-11,
            "k={bits} constant l_base drift: got {l_base_const}, expected {expected_const}"
        );

        // 3. End-to-end diagnose_residual check at every width including k=64.
        let feat_vals: Vec<u64> = (0..n).map(|t| width.normalize((t % 4) as u64)).collect();
        let res_coupled: Vec<u64> = feat_vals.iter().map(|&f| width.add(f, 1)).collect();
        let diag = diagnose_residual(
            width,
            &res_coupled,
            &[ResidualFeature {
                name: "in(0)".to_owned(),
                values: feat_vals,
            }],
            cfg,
        )
        .expect("diagnose_residual succeeds at all widths");
        assert!(diag.residual_entropy_bits.is_finite());
        assert!(
            diag.growth_criterion_met,
            "k={bits}: coupled additive residual must pass PrequentialKt"
        );
    }
}

#[test]
fn prequential_kt_shattering_martingale_yields_zero_conditional_gain_at_k8() {
    let cfg = GrowthConfig::default();
    let width = Width::new(8).unwrap();
    let n = 64usize;

    // Every context x_t = t is visited once (N_x = 1): even when residuals mirror x_t or
    // take arbitrary values in Z_256, L_cond(r | x) == L_base identically (exact 0.0 gain).
    let unique_x: Vec<u64> = (0..n as u64).collect();
    let unique_y: Vec<u64> = (0..n as u64).map(|t| (t * 37 + 5) % 256).collect();
    let res_mirror = unique_x.clone();

    let ctx_mirror = ResidualContext::new_with_config(&res_mirror, width, cfg);
    let (l_base_m, l_cond_1d_m) = ctx_mirror.kt_base_and_cond_1d(&unique_x);
    assert!(
        (l_base_m - l_cond_1d_m).abs() <= 1e-12,
        "shattering martingale must give 0.0 1D conditional gain on unique contexts: base={l_base_m}, cond={l_cond_1d_m}"
    );
    let (_, l_cond_2d_m) = ctx_mirror.kt_base_and_cond_2d(&unique_x, &unique_y);
    assert!(
        (l_base_m - l_cond_2d_m).abs() <= 1e-12,
        "shattering martingale must give 0.0 2D conditional gain on unique contexts: base={l_base_m}, cond={l_cond_2d_m}"
    );

    // Unaligned unique-context stream: draw i.i.d. uniform residuals in Z_256 from SeedBank
    // paired with unique contexts unique_x and unique_y -> conditional KT yields 0.0 gain and
    // PrequentialKt rejects spurious overfitting via the universal pool-index code.
    use crate::rng::{SeedBank, StreamDomain};
    use rand::Rng;
    let mut rng = SeedBank::new(2026).stream(StreamDomain::ChannelNoise { channel: 0 });
    let rand_res: Vec<u64> = (0..n).map(|_| rng.next_u64() & 0xff).collect();
    let feat_y: Vec<u64> = (0..n as u64).map(|t| 64 + ((t * 3) % 192)).collect();
    let ctx_noise = ResidualContext::new_with_config(&rand_res, width, cfg);
    let (l_base_n, l_cond_1d_n) = ctx_noise.kt_base_and_cond_1d(&unique_x);
    assert!(
        (l_base_n - l_cond_1d_n).abs() <= 1e-12,
        "shattering martingale must give 0.0 1D conditional gain on i.i.d. noise"
    );
    let (_, l_cond_2d_n) = ctx_noise.kt_base_and_cond_2d(&unique_x, &feat_y);
    assert!(
        (l_base_n - l_cond_2d_n).abs() <= 1e-12,
        "shattering martingale must give 0.0 2D conditional gain on i.i.d. noise"
    );

    let diag = diagnose_residual(
        width,
        &rand_res,
        &[
            ResidualFeature {
                name: "in(0)".to_owned(),
                values: unique_x,
            },
            ResidualFeature {
                name: "lag(in(0), 1)".to_owned(),
                values: feat_y,
            },
        ],
        cfg,
    )
    .unwrap();
    assert!(
        !diag.growth_criterion_met,
        "PrequentialKt must not sprout on shattered unique-context k=8 noise, got best={:?}",
        diag.best_feature
    );
}

#[test]
fn prequential_kt_graded_vs_binary_match_mismatch_k1_identical_and_k_gt_1_distinct() {
    let graded_cfg = GrowthConfig {
        residual_feedback_mode: ResidualFeedbackMode::Graded,
        ..GrowthConfig::default()
    };
    let binary_cfg = GrowthConfig {
        residual_feedback_mode: ResidualFeedbackMode::BinaryMatchMismatch,
        ..GrowthConfig::default()
    };

    // 1. At k = 1, Graded and BinaryMatchMismatch must be 100% identical.
    let res_k1: Vec<u64> = (0..64).map(|t| u64::from(t % 3 != 0)).collect();
    let feat_a_k1: Vec<u64> = (0..64).map(|t| u64::from(t % 3 == 1)).collect();
    let feat_b_k1: Vec<u64> = (0..64).map(|t| u64::from(t % 2 == 0)).collect();
    let feats_k1 = vec![
        ResidualFeature {
            name: "in(0)".to_owned(),
            values: feat_a_k1,
        },
        ResidualFeature {
            name: "in(1)".to_owned(),
            values: feat_b_k1,
        },
    ];
    let d_graded_k1 = diagnose_residual(Width::BITS_1, &res_k1, &feats_k1, graded_cfg).unwrap();
    let d_binary_k1 = diagnose_residual(Width::BITS_1, &res_k1, &feats_k1, binary_cfg).unwrap();
    assert_eq!(d_graded_k1, d_binary_k1, "k=1 Graded and BinaryMatchMismatch must match identically");

    // 2. At k = 4 (> 1), all residuals are nonzero in {1, 2, 3} with r_t = (f_t + 1) mod 16:
    // Graded observes the directional values and detects constant/feature structure, whereas
    // BinaryMatchMismatch collapses every r_t != 0 to r_tilde = 1, hiding constant_offset
    // and reducing mutual information to 0.
    let f_k4: Vec<u64> = (0..64).map(|t| (t % 3) as u64).collect();
    let r_k4: Vec<u64> = f_k4.iter().map(|&f| (f + 1) % 16).collect();
    let feats_k4 = vec![ResidualFeature {
        name: "in(0)".to_owned(),
        values: f_k4,
    }];
    let bits4 = Width::new(4).unwrap();
    let d_graded_k4 = diagnose_residual(bits4, &r_k4, &feats_k4, graded_cfg).unwrap();
    let d_binary_k4 = diagnose_residual(bits4, &r_k4, &feats_k4, binary_cfg).unwrap();

    assert!(d_graded_k4.growth_criterion_met);
    assert_ne!(d_graded_k4.best_feature, d_binary_k4.best_feature);
    assert!(d_graded_k4.best_feature.unwrap().mutual_information_bits > 1.0);
    assert_eq!(d_binary_k4.constant_offset, None);
    assert!(!d_binary_k4.growth_criterion_met);
    assert!(
        d_binary_k4.best_feature.unwrap().mutual_information_bits.abs() <= 1e-12,
        "BinaryMatchMismatch must observe 0 information when r_t is always nonzero"
    );
}

#[test]
fn prequential_kt_width_horizon_scaling_law_matches_dr66() {
    let econ = EconomyConfig::default();
    let preq = GrowthConfig::default();
    let legacy = GrowthConfig {
        diagnostic_law: DiagnosticLaw::LegacyFixedScaffolding,
        ..GrowthConfig::default()
    };

    for (width, exp_diag, exp_obs, exp_buf) in [
        (Width::BITS_1, 64, 256, 64),
        (Width::BITS_2, 64, 256, 64),
        (Width::new(4).unwrap(), 128, 384, 128),
        (Width::new(8).unwrap(), 256, 640, 256),
    ] {
        assert_eq!(effective_diagnostic_window(width, &preq), exp_diag);
        assert_eq!(observation_horizon_for_width(width, &econ, &preq), exp_obs);
        assert_eq!(
            diagnostic_buffer_capacity_for_width(width, &econ, &preq),
            exp_buf
        );
        assert_eq!(effective_diagnostic_window(width, &legacy), 64);
        assert_eq!(observation_horizon_for_width(width, &econ, &legacy), 256);
        assert_eq!(
            diagnostic_buffer_capacity_for_width(width, &econ, &legacy),
            64
        );
    }
}

#[test]
fn derived_min_match_gain_matches_dr66b_scaling_law() {
    assert_eq!(derived_min_match_gain(Width::BITS_1, 64), 4);
    assert_eq!(derived_min_match_gain(Width::BITS_2, 64), 4);
    assert_eq!(derived_min_match_gain(Width::new(4).unwrap(), 128), 3);
    assert_eq!(derived_min_match_gain(Width::new(8).unwrap(), 256), 1);
    assert_eq!(derived_min_match_gain(Width::BITS_1, 0), 1);
    assert_eq!(derived_min_match_gain(Width::new(64).unwrap(), 256), 1);
}

#[test]
fn prequential_kt_shift_penalty_supermartingale_rejects_equidistributed_periodic_residuals() {
    let cfg = GrowthConfig::default();

    // k = 2, N = 64: equidistributed periodic residual r_t = t % 4 has l_base > N * k = 128.
    let res_k2: Vec<u64> = (0..64).map(|t| (t % 4) as u64).collect();
    let ctx_k2 = ResidualContext::new_with_config(&res_k2, Width::BITS_2, cfg);
    assert!(
        ctx_k2.kt_shift_penalty() > 0.0,
        "equidistributed periodic k=2 stream must carry positive shift_penalty"
    );
    let feat_k2: Vec<u64> = (0..64).map(|t| (((t * 3 + 1) % 5) & 3) as u64).collect();
    let diag_k2 = diagnose_residual(
        Width::BITS_2,
        &res_k2,
        &[ResidualFeature {
            name: "in(0)".to_owned(),
            values: feat_k2,
        }],
        cfg,
    )
    .unwrap();
    assert!(
        !diag_k2.growth_criterion_met,
        "shift_penalty must prevent false positives on equidistributed periodic k=2 residuals, got {:?}",
        diag_k2.best_feature
    );

    // k = 8, N = 256: equidistributed periodic cycle r_t = t % 256 has l_base > N * k = 2048.
    let w8 = Width::new(8).unwrap();
    let res_k8: Vec<u64> = {
        use crate::rng::{SeedBank, StreamDomain};
        use rand::Rng;
        let mut rng = SeedBank::new(777).stream(StreamDomain::ChannelNoise { channel: 0 });
        let mut perm: Vec<u64> = (0..256).collect();
        for i in (1..256).rev() {
            let j = (rng.next_u64() as usize) % (i + 1);
            perm.swap(i, j);
        }
        perm
    };
    let ctx_k8 = ResidualContext::new_with_config(&res_k8, w8, cfg);
    assert!(
        ctx_k8.kt_shift_penalty() > 100.0,
        "k=8 equidistributed 256-cycle must carry substantial shift_penalty, got {}",
        ctx_k8.kt_shift_penalty()
    );
    let uniform_shift: Vec<u64> = (0..256).map(|t| (t % 17) as u64).collect();
    let (l_base_k8, _) = ctx_k8.kt_base_and_cond_1d(&uniform_shift);
    let l_eff_base_k8 = l_base_k8 - ctx_k8.kt_shift_penalty();
    let (l_shift_k8, _) = ctx_k8.kt_stream_fast_vs_sorted(&res_k8);
    assert!(
        (l_eff_base_k8 - 2048.0).abs() <= 1e-12,
        "equidistributed k=8 effective baseline must equal N * k = 2048, got {l_eff_base_k8}"
    );
    assert!(
        l_shift_k8 >= l_eff_base_k8 - 1e-12,
        "equidistributed shifted stream must not undercut l_eff_base: l_shift={l_shift_k8}, l_eff_base={l_eff_base_k8}"
    );
    let diag_k8 = diagnose_residual(
        w8,
        &res_k8,
        &[ResidualFeature {
            name: "in(0)".to_owned(),
            values: uniform_shift,
        }],
        cfg,
    )
    .unwrap();
    assert!(
        !diag_k8.growth_criterion_met,
        "shift_penalty must prevent false positives on k=8 periodic residuals, got {:?}",
        diag_k8.best_feature
    );
}

#[test]
fn prequential_kt_detects_eqz_coupled_pairs_at_k2() {
    use crate::rng::{SeedBank, StreamDomain};
    use rand::Rng;

    let mut rng = SeedBank::new(1337).stream(StreamDomain::ChannelNoise { channel: 0 });
    let n = 64usize;
    let f0: Vec<u64> = (0..n).map(|_| rng.next_u64() & 3).collect();
    let f1: Vec<u64> = (0..n).map(|_| rng.next_u64() & 3).collect();

    let add_eqz: Vec<u64> = f0
        .iter()
        .zip(&f1)
        .map(|(&a, &b)| (a + u64::from(b == 0)) & 3)
        .collect();
    let mul_eqz: Vec<u64> = f0
        .iter()
        .zip(&f1)
        .map(|(&a, &b)| if b == 0 { a } else { 0 })
        .collect();
    let feats = vec![
        ResidualFeature {
            name: "in(0)".to_owned(),
            values: f0,
        },
        ResidualFeature {
            name: "in(1)".to_owned(),
            values: f1,
        },
    ];

    for mode in [
        ResidualFeedbackMode::Graded,
        ResidualFeedbackMode::BinaryMatchMismatch,
    ] {
        let cfg = GrowthConfig {
            residual_feedback_mode: mode,
            ..GrowthConfig::default()
        };
        for (label, res) in [("AddEqz", &add_eqz), ("MulEqz", &mul_eqz)] {
            let diag = diagnose_residual(Width::BITS_2, res, &feats, cfg).unwrap();
            assert!(
                diag.growth_criterion_met,
                "{label} in {mode:?} must trigger PrequentialKt pair detection"
            );
            let best = diag.best_feature.expect("best feature present");
            assert_eq!(
                best.feature_indices,
                vec![0, 1],
                "{label} in {mode:?} must rank pair [0, 1] best, got {:?}",
                best.feature_indices
            );
        }
    }
}

#[test]
fn prequential_kt_fast_paths_match_sorted_reference_across_widths() {
    use crate::rng::{SeedBank, StreamDomain};
    use rand::Rng;

    let mut rng = SeedBank::new(4242).stream(StreamDomain::ChannelNoise { channel: 0 });
    for (width, n) in [
        (Width::BITS_1, 64usize),
        (Width::BITS_2, 64),
        (Width::new(4).unwrap(), 128),
        (Width::new(8).unwrap(), 256),
    ] {
        let mask = (1u64 << width.bits()) - 1;
        let res: Vec<u64> = (0..n).map(|_| rng.next_u64() & mask).collect();
        let f0: Vec<u64> = (0..n).map(|_| rng.next_u64() & mask).collect();
        let f1: Vec<u64> = (0..n).map(|_| rng.next_u64() & mask).collect();
        let f_bin: Vec<u64> = f0.iter().zip(&f1).map(|(&a, &b)| u64::from(a == b)).collect();
        let f_const = vec![1u64 & mask; n];

        for mode in [
            ResidualFeedbackMode::Graded,
            ResidualFeedbackMode::BinaryMatchMismatch,
        ] {
            let cfg = GrowthConfig {
                residual_feedback_mode: mode,
                ..GrowthConfig::default()
            };
            let ctx = ResidualContext::new_with_config(&res, width, cfg);

            let stream_vals: Vec<u64> = if mode == ResidualFeedbackMode::BinaryMatchMismatch
                && width.bits() > 1
            {
                res.iter().map(|&r| u64::from(r != 0)).collect()
            } else {
                res.iter().zip(&f0).map(|(&r, &a)| width.sub(r, a)).collect()
            };
            let (s_fast, s_ref) = ctx.kt_stream_fast_vs_sorted(&stream_vals);
            assert!(
                (s_fast - s_ref).abs() <= 1e-12,
                "k={} {mode:?} l_kt_stream drift: fast={s_fast}, ref={s_ref}",
                width.bits()
            );

            for (x_label, x, x_bits) in [
                ("full", &f0, width.bits()),
                ("binary", &f_bin, 1u8),
                ("const", &f_const, width.bits()),
            ] {
                let (c_fast, c_ref) = ctx.kt_cond_1d_fast_vs_sorted(x, x_bits);
                assert!(
                    (c_fast - c_ref).abs() <= 1e-12,
                    "k={} {mode:?} l_cond_1d({x_label}) drift: fast={c_fast}, ref={c_ref}",
                    width.bits()
                );
            }

            let (p_fast, p_ref) = ctx.kt_pair_fast_vs_sorted(&f0, &f1);
            assert!(
                (p_fast - p_ref).abs() <= 1e-12,
                "k={} {mode:?} pair score drift: fast={p_fast}, ref={p_ref}",
                width.bits()
            );
            if mode == ResidualFeedbackMode::Graded && matches!(width.bits(), 2 | 4) {
                let ((s_fast_val, s_fast_mg), (s_gen_val, s_gen_mg)) =
                    ctx.kt_singleton_fast_vs_general(&f0);
                assert!(
                    (s_fast_val - s_gen_val).abs() <= 1e-12 && s_fast_mg == s_gen_mg,
                    "k={} singleton fast vs general drift: fast=({s_fast_val}, {s_fast_mg}), gen=({s_gen_val}, {s_gen_mg})",
                    width.bits()
                );
            }
        }
    }
}

#[test]
fn prequential_kt_1d_eqz_channel_symmetry_graded_and_binary_match_mismatch() {
    // 1. k = 2 and k = 4 Graded: r_t = (Eqz(f0_t) + 1) mod 2^k must trigger 1D detection.
    for (width, n) in [(Width::BITS_2, 64usize), (Width::new(4).unwrap(), 128)] {
        let f0: Vec<u64> = (0..n).map(|t| (t % 4) as u64).collect();
        let res: Vec<u64> = f0
            .iter()
            .map(|&v| width.add(u64::from(v == 0), 1))
            .collect();
        let cfg = GrowthConfig {
            residual_feedback_mode: ResidualFeedbackMode::Graded,
            ..GrowthConfig::default()
        };
        let diag = diagnose_residual(
            width,
            &res,
            &[ResidualFeature {
                name: "in(0)".to_owned(),
                values: f0,
            }],
            cfg,
        )
        .unwrap();
        assert!(
            diag.growth_criterion_met,
            "k={} Graded 1D Eqz(f0) + 1 must trigger PrequentialKt",
            width.bits()
        );
        let best = diag.best_feature.expect("best feature present");
        assert!(
            best.match_gain >= derived_min_match_gain(width, n),
            "k={} best match_gain {} must clear derived_min_match_gain {}",
            width.bits(),
            best.match_gain,
            derived_min_match_gain(width, n)
        );
    }

    // 2. k = 8 BinaryMatchMismatch: non-zero values of f0 are all distinct singletons (n_x = 1),
    // so l_cond(r_tilde | f0) == l_base, whereas 1D l_cond(r_tilde | Eqz(f0)) collapses all
    // f0 != 0 into one repeatable cell and detects Eqz(f0) cleanly.
    let w8 = Width::new(8).unwrap();
    let n8 = 256usize;
    let f0_k8: Vec<u64> = (0..n8)
        .map(|t| if t % 8 == 0 { 0 } else { (t as u64) | 1 })
        .collect();
    let res_k8: Vec<u64> = f0_k8
        .iter()
        .enumerate()
        .map(|(t, &v)| if v == 0 { 0 } else { ((t % 255) + 1) as u64 })
        .collect();
    let bin_cfg = GrowthConfig {
        residual_feedback_mode: ResidualFeedbackMode::BinaryMatchMismatch,
        ..GrowthConfig::default()
    };
    let diag_k8 = diagnose_residual(
        w8,
        &res_k8,
        &[ResidualFeature {
            name: "in(0)".to_owned(),
            values: f0_k8,
        }],
        bin_cfg,
    )
    .unwrap();
    assert!(
        diag_k8.growth_criterion_met,
        "k=8 BinaryMatchMismatch must detect unary Eqz(f0) via l_cond_eqz without cell shattering"
    );
}

#[test]
fn prequential_kt_shattering_proof_match_gain_and_repeat_free_conservation() {
    let cfg = GrowthConfig::default();
    let w8 = Width::new(8).unwrap();
    let n = 64usize;

    // 1. Singleton conditioning cells (n_x == 1) contribute 0 to cond_mg.
    let unique_x: Vec<u64> = (0..n as u64).collect();
    let distinct_res: Vec<u64> = (0..n as u64).map(|t| t + 1).collect();
    let ctx_single = ResidualContext::new_with_config(&distinct_res, w8, cfg);
    let (l_cond_single, mg_single) = ctx_single.kt_cond_1d_with_mg(&unique_x, 8);
    assert_eq!(mg_single, 0, "n_x == 1 cells must contribute 0 to cond_mg");
    assert!(
        (l_cond_single - ctx_single.kt_base_and_cond_1d(&unique_x).0).abs() <= 1e-12,
        "n_x == 1 cells must conserve l_cond == l_base"
    );

    // 2. Multi-visit repeat-free cells (n_x == 2, every symbol appears once inside each cell)
    // must conserve l_cond == l_base identically.
    let pair_cells_x: Vec<u64> = (0..n as u64).map(|t| t / 2).collect();
    let (l_cond_repfree, _) = ctx_single.kt_cond_1d_with_mg(&pair_cells_x, 8);
    let (l_base_repfree, _) = ctx_single.kt_base_and_cond_1d(&pair_cells_x);
    assert!(
        (l_cond_repfree - l_base_repfree).abs() <= 1e-12,
        "repeat-free multi-visit cells must conserve l_cond == l_base: cond={l_cond_repfree}, base={l_base_repfree}"
    );

    // 3. Point-forecast solvency gate rejects positive-CMI feature with match_gain < derived_min_match_gain.
    // f0 == 2 (6 occurrences) takes symbols {1, 2, 3} twice each (match_gain = 2 < 4),
    // while all other cells emit 0.
    let mut f0_low_mg = Vec::with_capacity(n);
    let mut r_low_mg = Vec::with_capacity(n);
    for t in 0..n {
        if t < 6 {
            f0_low_mg.push(2);
            r_low_mg.push((t % 3 + 1) as u64);
        } else {
            f0_low_mg.push((t % 3) as u64);
            if f0_low_mg[t] == 2 {
                // Keep all non-zero emissions strictly inside the first 6 ticks.
                *f0_low_mg.last_mut().unwrap() = (t % 2) as u64;
            }
            r_low_mg.push(0);
        }
    }
    let diag_low = diagnose_residual(
        Width::BITS_2,
        &r_low_mg,
        &[ResidualFeature {
            name: "in(0)".to_owned(),
            values: f0_low_mg,
        }],
        cfg,
    )
    .unwrap();
    let score = diag_low.best_feature.expect("feature scored");
    assert!(
        score.corrected_mutual_information_bits > 0.0,
        "test fixture must have positive CMI, got {}",
        score.corrected_mutual_information_bits
    );
    assert!(
        score.match_gain < derived_min_match_gain(Width::BITS_2, n),
        "expected match_gain < 4, got {}",
        score.match_gain
    );
    assert!(
        !diag_low.growth_criterion_met,
        "candidate_passes_diagnostic must reject positive-CMI feature below derived_min_match_gain"
    );
}

#[test]
fn dr66e_k8_modal_ring_slope_recovers_unit_zerodiv_coset_and_noisy_affine() {
    use crate::structural::growth::diagnostics::{infer_modal_ring_affine, infer_modal_ring_slope};

    let w8 = Width::new(8).unwrap();
    let cfg = GrowthConfig::default();

    // 1. k=8 unit slope (a=5, b=17), period-256 stream, W=256 (n_x == 1 everywhere).
    let mut x_unit = Vec::with_capacity(256);
    let mut curr = 1u64;
    for _ in 0..256 {
        x_unit.push(curr);
        curr = w8.add(w8.mul(5, curr), 3);
    }
    let r_unit: Vec<u64> = x_unit.iter().map(|&x| w8.add(w8.mul(5, x), 17)).collect();
    assert_eq!(infer_modal_ring_slope(w8, &x_unit, &r_unit), Some(5));
    assert_eq!(infer_modal_ring_affine(w8, &x_unit, &r_unit), Some((5, 17)));
    let diag_unit = diagnose_residual(
        w8,
        &r_unit,
        &[ResidualFeature {
            name: "in:0".to_owned(),
            values: x_unit.clone(),
        }],
        cfg,
    )
    .unwrap();
    assert!(diag_unit.growth_criterion_met);
    assert!(diag_unit.best_feature.unwrap().corrected_mutual_information_bits > 0.0);

    // 2. k=8 even zero-divisor slope (a=6, b=13) on stride-1 and stride-2 coset input f_t = 2t + 1.
    let r_zd: Vec<u64> = x_unit.iter().map(|&x| w8.add(w8.mul(6, x), 13)).collect();
    assert_eq!(infer_modal_ring_affine(w8, &x_unit, &r_zd), Some((6, 13)));
    let x_coset: Vec<u64> = (0..256u64).map(|t| w8.normalize(2 * t + 1)).collect();
    let r_coset: Vec<u64> = x_coset
        .iter()
        .map(|&x| w8.add(w8.mul(5, x), 17))
        .collect();
    let slope_coset = infer_modal_ring_slope(w8, &x_coset, &r_coset).expect("coset slope");
    assert_eq!(slope_coset, 5);
    let diag_coset = diagnose_residual(
        w8,
        &r_coset,
        &[ResidualFeature {
            name: "in:0".to_owned(),
            values: x_coset,
        }],
        cfg,
    )
    .unwrap();
    assert!(diag_coset.growth_criterion_met);

    // 3. k=8 noisy affine (q=0.02 -> eps_sym ~ 0.0398) robust slope recovery.
    let mut r_noisy = r_unit.clone();
    for (t, slot) in r_noisy.iter_mut().enumerate() {
        if t % 25 == 7 {
            *slot = w8.add(*slot, (t as u64) * 19 + 3);
        }
    }
    assert_eq!(infer_modal_ring_affine(w8, &x_unit, &r_noisy), Some((5, 17)));
    let diag_noisy = diagnose_residual(
        w8,
        &r_noisy,
        &[ResidualFeature {
            name: "in:0".to_owned(),
            values: x_unit,
        }],
        cfg,
    )
    .unwrap();
    assert!(diag_noisy.growth_criterion_met);
}

#[test]
fn dr66e_k8_uniform_random_noise_zero_false_positive_and_k1_k2_unchanged() {
    use crate::rng::{SeedBank, StreamDomain};
    use crate::structural::growth::diagnostics::infer_modal_ring_slope;
    use rand_core::Rng;

    let w8 = Width::new(8).unwrap();
    let cfg = GrowthConfig::default();
    let mut rng_f = SeedBank::new(77).stream(StreamDomain::ChannelNoise { channel: 0 });
    let mut rng_r = SeedBank::new(88).stream(StreamDomain::ChannelNoise { channel: 1 });
    let f_rand: Vec<u64> = (0..256).map(|_| rng_f.next_u64() & 0xff).collect();
    let r_rand: Vec<u64> = (0..256).map(|_| rng_r.next_u64() & 0xff).collect();
    let diag_rand = diagnose_residual(
        w8,
        &r_rand,
        &[ResidualFeature {
            name: "in:0".to_owned(),
            values: f_rand,
        }],
        cfg,
    )
    .unwrap();
    assert!(
        !diag_rand.growth_criterion_met,
        "pure uniform random k=8 stream must not trigger affine false positive"
    );

    // k=1 and k=2 remain strictly inactive in infer_modal_ring_slope.
    assert_eq!(infer_modal_ring_slope(Width::BITS_1, &[0, 1, 0, 1], &[1, 0, 1, 0]), None);
    assert_eq!(infer_modal_ring_slope(Width::BITS_2, &[0, 1, 2, 3], &[1, 3, 1, 3]), None);
}
