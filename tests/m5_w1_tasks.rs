//! Milestone M5 Phase 2 unit & integration tests for W1 generators, coupled streams,
//! reconstructed-word lock, external MDL, `G5.3b` residual ablation, and $k = 8$ sensitivity audit.

use arkhe::env::{
    FiniteStateGenerator, GeneratorConfig, LfsrStage, W1NoiseSpec, build_coupled_w1_stream,
    compute_w1_noise_telemetry, compute_w1_yardstick, repack_word_frame, slice_word_frame,
};
use arkhe::harness::width_runner::{
    PairedOutcomeKind, audit_w1_arms, compare_paired_locks, run_before_after_case,
    run_g53b_ablation_case, run_k8_audit_case, run_w1_factorial_case,
};
use arkhe::harness::width_tasks::{
    WidthSweepMode, WidthTaskSpec, before_after_tasks, g53b_ablation_tasks, k8_audit_tasks,
    w1_factorial_tasks, width_task_registry,
};
use arkhe::rng::SeedBank;
use arkhe::stats::GateRegime;
use arkhe::substrate::Width;

#[test]
fn w1_generators_and_coupled_streams_preserve_digest_across_widths_and_noise() {
    let sb = SeedBank::new(42);
    for &bits in &[1u8, 2, 4, 8] {
        let width = Width::new(bits).unwrap();
        let gen_cfg = GeneratorConfig::T2_DelayedAffine {
            driver: LfsrStage {
                taps: vec![1, 1],
                init: vec![1, 0],
            },
            lag: 1,
            mul_a: 3,
            add_b: 1,
        };
        let generator = gen_cfg.build(width).expect("valid W1 generator");
        for noise in [
            W1NoiseSpec::Clean,
            W1NoiseSpec::CoupledWordSubstitution { q_per_bit: 0.01 },
            W1NoiseSpec::IndependentBitFlip { q_per_bit: 0.01 },
        ] {
            let stream =
                build_coupled_w1_stream(&generator, noise, 1, 128, sb).expect("coupled stream");
            assert!(
                stream.common_stream_digest_identical,
                "k={bits} noise={noise:?} digest mismatch"
            );
            assert_eq!(stream.clean_words.len(), 128);
            assert_eq!(stream.clean_bits.len(), 128);
            assert_eq!(stream.bit_channels, generator.channels() * u16::from(bits));
            for (cw, cb) in stream.clean_words.iter().zip(stream.clean_bits.iter()) {
                assert_eq!(slice_word_frame(width, cw), *cb);
                assert_eq!(repack_word_frame(width, stream.word_channels, cb), *cw);
            }
        }
    }
}

#[test]
fn w1_noise_telemetry_and_yardsticks_cover_clean_and_noisy_cells() {
    let w4 = Width::new(4).unwrap();
    let t_clean = compute_w1_noise_telemetry(w4, W1NoiseSpec::Clean, 1).unwrap();
    assert_eq!(t_clean.q_per_bit, 0.0);
    assert_eq!(t_clean.epsilon_sym, 0.0);
    assert_eq!(t_clean.h_ch_bits_per_symbol, 0.0);
    assert_eq!(t_clean.h_react_port_bits, 0.0);
    assert!((t_clean.matched_info_fraction - 1.0).abs() < 1e-12);

    let t_noisy = compute_w1_noise_telemetry(
        w4,
        W1NoiseSpec::CoupledWordSubstitution { q_per_bit: 0.01 },
        2,
    )
    .unwrap();
    assert!((t_noisy.epsilon_sym - 0.01 * 15.0 / 8.0).abs() < 1e-12);
    assert!(t_noisy.h_ch_bits_per_symbol > 0.0);
    assert!(t_noisy.h_react_port_bits > t_noisy.h_ch_bits_per_symbol);
    assert!(t_noisy.matched_info_fraction > 0.0 && t_noisy.matched_info_fraction < 1.0);

    let w8 = Width::new(8).unwrap();
    let lfsr = GeneratorConfig::T3c_Lfsr {
        taps: vec![1, 3],
        init: vec![1, 2],
    }
    .build(w8)
    .unwrap();
    let yard = compute_w1_yardstick(
        &lfsr,
        W1NoiseSpec::CoupledWordSubstitution { q_per_bit: 0.01 },
        2,
        256,
    )
    .unwrap();
    assert_eq!(yard.reeds_sloane_min_len, vec![2]);
    // 256^2 = 65536 <= DEFAULT_MAX_EXPORT_STATES, or if larger, gracefully None with error reason.
    assert!(yard.epsilon_machine.is_some() || yard.epsilon_machine_error.is_some());
}

#[test]
fn right_censored_lock_comparison_enforces_conservative_ties() {
    assert_eq!(
        compare_paired_locks(Some(100), Some(150)),
        PairedOutcomeKind::AWins
    );
    assert_eq!(
        compare_paired_locks(Some(150), Some(100)),
        PairedOutcomeKind::BWins
    );
    assert_eq!(
        compare_paired_locks(Some(120), Some(120)),
        PairedOutcomeKind::Tie
    );
    assert_eq!(
        compare_paired_locks(Some(500), None),
        PairedOutcomeKind::AWins
    );
    assert_eq!(
        compare_paired_locks(None, Some(500)),
        PairedOutcomeKind::BWins
    );
    assert_eq!(
        compare_paired_locks(None, None),
        PairedOutcomeKind::ConservativeBothNeverLocked
    );
}

#[test]
fn task_registries_and_short_paired_episodes_satisfy_invariants() {
    assert_eq!(before_after_tasks().len(), 60);
    assert_eq!(w1_factorial_tasks().len(), 63);
    assert_eq!(g53b_ablation_tasks().len(), 20);
    assert_eq!(k8_audit_tasks().len(), 4);
    assert_eq!(width_task_registry(WidthSweepMode::All).len(), 147);

    // Compact short-horizon check for all four runner paths on k=4.
    let w4 = Width::new(4).unwrap();
    let ba_task = WidthTaskSpec {
        id: "TEST:BA:k4".to_owned(),
        sweep_mode: WidthSweepMode::BeforeAfter,
        family: arkhe::harness::width_tasks::WidthTaskFamily::M4cStatefulCounter,
        is_stateful: true,
        width: w4,
        generator: GeneratorConfig::T3b_CounterPow2 {
            log2_modulus: 4,
            init: 0,
        },
        target_ports: vec![0],
        reactive_noisy_inputs: 1,
        noise: W1NoiseSpec::Clean,
        horizon: 400,
        regime: GateRegime::Clean,
        include_baselines: false,
    };
    let ba = run_before_after_case(&ba_task, 1).expect("before/after case");
    assert!(ba.common_stream_digest_identical);
    assert_eq!(ba.legacy.tick_diff, 0);
    assert_eq!(ba.prequential.tick_diff, 0);
    assert!(ba.legacy.max_abs_conservation_err <= 1e-11);
    assert!(ba.prequential.max_abs_conservation_err <= 1e-11);
    assert_eq!(ba.legacy.cliff.sprout_blocked_max_nodes, 0);
    assert_eq!(ba.prequential.cliff.sprout_blocked_max_nodes, 0);

    let mut w1_task = ba_task.clone();
    w1_task.id = "TEST:W1:k4".to_owned();
    w1_task.sweep_mode = WidthSweepMode::W1Factorial;
    w1_task.include_baselines = true;
    let w1 = run_w1_factorial_case(&w1_task, 1).expect("w1 factorial case");
    assert!(w1.common_stream_digest_identical);
    assert_eq!(w1.baselines.len(), 5);
    assert_eq!(w1.native.bit_ops, 4 * u128::from(w1.native.raw_node_evals));
    assert_eq!(
        w1.bitsliced.bit_ops,
        u128::from(w1.bitsliced.raw_node_evals)
    );
    assert!(w1.native.l_total_ext_bits.is_finite());
    assert!(w1.bitsliced.l_total_ext_bits.is_finite());

    let mut g53b_task = ba_task;
    g53b_task.id = "TEST:G53b:k4".to_owned();
    g53b_task.sweep_mode = WidthSweepMode::G53bAblation;
    let g53b = run_g53b_ablation_case(&g53b_task, 1).expect("g53b ablation case");
    assert!(g53b.common_stream_digest_identical);
    assert!(g53b.graded.max_abs_conservation_err <= 1e-11);
    assert!(g53b.binary_match_mismatch.max_abs_conservation_err <= 1e-11);

    let audit = audit_w1_arms(
        &[
            &ba.legacy,
            &ba.prequential,
            &w1.native,
            &w1.bitsliced,
            &g53b.graded,
            &g53b.binary_match_mismatch,
        ],
        true,
    );
    assert!(!audit.stop);
    assert_eq!(audit.cases_excluded, 0);
    assert_eq!(audit.cases_conservation_ok, 6);
    assert_eq!(audit.cases_tick_parity_ok, 6);
}

#[test]
fn k8_sensitivity_audit_is_deterministic_and_exact_on_probe() {
    let mut task = k8_audit_tasks().into_iter().next().unwrap();
    task.horizon = 300;
    let res = run_k8_audit_case(&task, 3).expect("k8 audit case");
    assert!(res.exact_deterministic);
    assert!(res.sampled_deterministic);
    assert_eq!(res.learner_tick_diff, 0);
    assert!(res.learner_conservation_err <= 1e-11);
    assert!(res.probe_exact_eqz_diff_from_algebraic <= 1e-14);
    assert!(res.probe_sampled_eqz_diff_from_algebraic > 1e-3);
}
