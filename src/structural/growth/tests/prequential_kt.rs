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
        (Width::BITS_1, 64, 256, 128),
        (Width::BITS_2, 64, 256, 128),
        (Width::new(4).unwrap(), 128, 384, 256),
        (Width::new(8).unwrap(), 256, 640, 512),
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
