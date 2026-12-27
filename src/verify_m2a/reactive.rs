//! Milestone 2a causal reactive oracle, `G2A.4` noise tasks, and `G2A.5` baseline panel.

use super::*;

pub(super) enum ReactiveTargetRule {
    DelayedAffine {
        lag: usize,
        mul_a: u64,
        add_b: u64,
    },
    CrossLinear {
        lag_0: usize,
        lag_1: usize,
        op: CrossLinearOp,
    },
}

/// Strictly causal reactive oracle reading ONLY realized observable boundary inputs (`obs[0..t-1]`,
/// zero latent-state leakage) for paired `G2A.4b` regret evaluation under all-channel noise.
pub(super) struct CausalReactiveOracle {
    width: Width,
    channels: u16,
    rule: ReactiveTargetRule,
    observed_history: Vec<Vec<u64>>,
}

impl CausalReactiveOracle {
    pub(super) fn from_config(width: Width, channels: u16, cfg: &GeneratorConfig) -> Self {
        let rule = match cfg {
            GeneratorConfig::T2_DelayedAffine {
                lag, mul_a, add_b, ..
            } => ReactiveTargetRule::DelayedAffine {
                lag: *lag,
                mul_a: width.normalize(*mul_a),
                add_b: width.normalize(*add_b),
            },
            GeneratorConfig::T2_CrossLinear {
                lag_0, lag_1, op, ..
            } => ReactiveTargetRule::CrossLinear {
                lag_0: *lag_0,
                lag_1: *lag_1,
                op: *op,
            },
            other => panic!("unsupported G2A.4b config for CausalReactiveOracle: {other:?}"),
        };
        Self {
            width,
            channels,
            rule,
            observed_history: Vec::new(),
        }
    }
}

impl PredictorBaseline for CausalReactiveOracle {
    fn name(&self) -> &str {
        "CausalReactiveOracle"
    }

    fn budget_accounting_mode(&self) -> BudgetAccountingMode {
        BudgetAccountingMode::AnalyticalUnmetered
    }

    fn predict(&mut self, _budget: &mut TickBudget) -> Vec<u64> {
        let mut out = vec![0u64; usize::from(self.channels)];
        let t = self.observed_history.len();
        let target_idx = usize::from(self.channels).saturating_sub(1);
        let pred_target = match self.rule {
            ReactiveTargetRule::DelayedAffine { lag, mul_a, add_b } => {
                let x = if t >= lag {
                    self.observed_history[t - lag][0]
                } else {
                    0
                };
                self.width
                    .normalize(mul_a.wrapping_mul(x).wrapping_add(add_b))
            }
            ReactiveTargetRule::CrossLinear { lag_0, lag_1, op } => {
                let x0 = if t >= lag_0 {
                    self.observed_history[t - lag_0][0]
                } else {
                    0
                };
                let x1 = if t >= lag_1 {
                    self.observed_history[t - lag_1][1]
                } else {
                    0
                };
                match op {
                    CrossLinearOp::Add => self.width.normalize(x0.wrapping_add(x1)),
                    CrossLinearOp::Sub => self.width.normalize(x0.wrapping_sub(x1)),
                }
            }
        };
        if target_idx < out.len() {
            out[target_idx] = pred_target;
        }
        out
    }

    fn observe(&mut self, observed: &[u64], _budget: &mut TickBudget) -> Option<f64> {
        let frame: Vec<u64> = observed.iter().map(|&v| self.width.normalize(v)).collect();
        self.observed_history.push(frame);
        None
    }

    fn best_circuit(&self) -> Option<&Circuit> {
        None
    }
}

pub(super) fn max_g2a4b_mean_h_reactive_dev(samples: &[[(f64, f64); 4]]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let n = samples.len() as f64;
    let mut max_dev = 0.0f64;
    for task_idx in 0..4 {
        let mean_kt = samples.iter().map(|s| s[task_idx].0).sum::<f64>() / n;
        let h_react = samples[0][task_idx].1;
        max_dev = max_dev.max((mean_kt - h_react).abs());
    }
    max_dev
}

pub(super) const G2A4_EPSILON: f64 = 0.05;

pub(super) struct G2a4aTaskSpec {
    pub(super) label: &'static str,
    pub(super) width: Width,
    pub(super) gen_cfg: GeneratorConfig,
    pub(super) epsilon_machine: Option<EpsilonMachineSummary>,
}

pub(super) struct G2a4bTaskSpec {
    pub(super) label: &'static str,
    pub(super) width: Width,
    pub(super) m_inputs: usize,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) fn g2a4_base_specs() -> (
    Vec<(&'static str, Width, GeneratorConfig)>,
    Vec<G2a4bTaskSpec>,
) {
    let d0 = driver_small_0();
    let d1 = driver_small_1();
    let a = vec![
        (
            "TargetNoise:DelayedAffine(d=2,k=1)",
            Width::BITS_1,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        ),
        (
            "TargetNoise:DelayedAffine(d=2,k=2)",
            Width::BITS_2,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        ),
        (
            "TargetNoise:CrossAdd(d=1,2,k=1)",
            Width::BITS_1,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        ),
        (
            "TargetNoise:CrossAdd(d=1,2,k=2)",
            Width::BITS_2,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        ),
        (
            "TargetNoise:CrossMulEqz(d=1,2,k=2)",
            Width::BITS_2,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::MulEqz,
            },
        ),
    ];
    let b = vec![
        G2a4bTaskSpec {
            label: "AllNoise:DelayedAffine(d=2,k=1)",
            width: Width::BITS_1,
            m_inputs: 1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a4bTaskSpec {
            label: "AllNoise:DelayedAffine(d=2,k=2)",
            width: Width::BITS_2,
            m_inputs: 1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a4bTaskSpec {
            label: "AllNoise:CrossAdd(d=1,2,k=1)",
            width: Width::BITS_1,
            m_inputs: 2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
        G2a4bTaskSpec {
            label: "AllNoise:CrossAdd(d=1,2,k=2)",
            width: Width::BITS_2,
            m_inputs: 2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
    ];
    (a, b)
}

pub(super) fn build_g2a4a_machine(
    width: Width,
    gen_cfg: &GeneratorConfig,
) -> Option<EpsilonMachineSummary> {
    let generator = gen_cfg.build(width).unwrap();
    let target = usize::from(generator.channels()) - 1;
    let noise = NoiseModel::IndependentSubstitution {
        epsilon: G2A4_EPSILON,
        channels: vec![target as u16],
    };
    compute_ground_truth_yardstick(
        gen_cfg,
        width,
        WireDelayMode::Combinational,
        &noise,
        512,
        None,
    )
    .expect("ground truth yardstick succeeds on small coprime LFSRs")
    .epsilon_machine
}

pub(super) fn run_g2a4a_task(
    spec: &G2a4aTaskSpec,
    master_seed: u64,
    horizon: u64,
) -> (TaskOutcomePiece, Option<f64>) {
    let seeds_bank = SeedBank::new(master_seed);
    let generator = spec.gen_cfg.build(spec.width).unwrap();
    let channels = generator.channels();
    let target = usize::from(channels) - 1;
    let noise = NoiseModel::IndependentSubstitution {
        epsilon: G2A4_EPSILON,
        channels: vec![target as u16],
    };
    let mut env = NoisyEnvironment::new(generator, noise, seeds_bank).unwrap();
    let res = run_learner_on_env(
        &mut env,
        spec.width,
        channels,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        spec.epsilon_machine.as_ref(),
    );
    let target_sc = &res.scorecard.per_channel[target];
    let regret = target_sc.paired_residual_regret_bits_per_symbol;
    let ok = !res.excluded && regret.is_some_and(|r| r <= 0.030);
    let failure = (!ok).then(|| {
        format!(
            "G2A.4a {} seed={master_seed}: paired_regret={regret:?} kt={:.4} excl={}",
            spec.label, target_sc.prequential_kt_residual_bits_per_symbol, res.excluded
        )
    });
    (
        TaskOutcomePiece {
            ok,
            excluded: res.excluded,
            cliff: res.cliff,
            events: vec![("learner", res.events)],
            failure,
            target_kt: target_sc.prequential_kt_residual_bits_per_symbol,
        },
        regret,
    )
}

pub(super) fn run_g2a4b_task(
    spec: &G2a4bTaskSpec,
    master_seed: u64,
    horizon: u64,
) -> (TaskOutcomePiece, (f64, f64), f64) {
    let seeds_bank = SeedBank::new(master_seed);
    let generator = spec.gen_cfg.build(spec.width).unwrap();
    let channels = generator.channels();
    let target = usize::from(channels) - 1;
    let noise = NoiseModel::IndependentSubstitution {
        epsilon: G2A4_EPSILON,
        channels: (0..channels).collect(),
    };
    let mut oracle_env = NoisyEnvironment::new(
        spec.gen_cfg.build(spec.width).unwrap(),
        noise.clone(),
        seeds_bank,
    )
    .unwrap();
    let mut oracle = CausalReactiveOracle::from_config(spec.width, channels, &spec.gen_cfg);
    let oracle_sc = run_prequential_harness(
        &mut oracle_env,
        &mut oracle,
        horizon,
        DEFAULT_M2A_WARMUP,
        crate::harness::study::scaled_tick_total(DEFAULT_M2A_BUDGET),
        None,
        None,
    );
    let oracle_kt = oracle_sc.per_channel[target].prequential_kt_residual_bits_per_symbol;

    let mut env = NoisyEnvironment::new(generator, noise, seeds_bank).unwrap();
    let res = run_learner_on_env(
        &mut env,
        spec.width,
        channels,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    let target_sc = &res.scorecard.per_channel[target];
    let kt = target_sc.prequential_kt_residual_bits_per_symbol;
    let h_react = compound_reactive_entropy_bits(G2A4_EPSILON, spec.m_inputs, spec.width.bits());
    let paired_diff = (kt - oracle_kt).abs();
    let ok = !res.excluded && paired_diff <= 0.040;
    let failure = (!ok).then(|| {
        format!(
            "G2A.4b {} seed={master_seed}: kt={kt:.4} oracle_kt={oracle_kt:.4} |paired_diff|={paired_diff:.4} H_reactive={h_react:.4} excl={}",
            spec.label, res.excluded
        )
    });
    (
        TaskOutcomePiece {
            ok,
            excluded: res.excluded,
            cliff: res.cliff,
            events: vec![("learner", res.events)],
            failure,
            target_kt: kt,
        },
        (kt, h_react),
        paired_diff,
    )
}

#[derive(Clone, Debug)]
pub(super) struct G2a5TaskSpec {
    pub(super) label: &'static str,
    pub(super) width: Width,
    pub(super) nonlinear: bool,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) fn g2a5_panel_specs() -> Vec<G2a5TaskSpec> {
    let d0 = driver_hi_0();
    let d1 = driver_hi_1();
    vec![
        G2a5TaskSpec {
            label: "CrossSum(d=1,2,k=1)",
            width: Width::BITS_1,
            nonlinear: false,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
        G2a5TaskSpec {
            label: "CrossSum(d=1,2,k=2)",
            width: Width::BITS_2,
            nonlinear: false,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
        G2a5TaskSpec {
            label: "CrossMulEqz(d=1,2,k=2)",
            width: Width::BITS_2,
            nonlinear: true,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::MulEqz,
            },
        },
        G2a5TaskSpec {
            label: "CrossAddEqz(d=1,2,k=2)",
            width: Width::BITS_2,
            nonlinear: true,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::AddEqz,
            },
        },
    ]
}

#[derive(Clone, Debug)]
pub(super) struct G2a5RunMetrics {
    pub(super) target_kt: f64,
    pub(super) native_prob_log_loss: Option<f64>,
    pub(super) target_clean_match_rate: f64,
    pub(super) compute_ticks_consumed: u64,
    pub(super) mode: BudgetAccountingMode,
}

impl G2a5RunMetrics {
    fn from_scorecard(sc: &Scorecard, target: usize) -> Self {
        let ch = &sc.per_channel[target];
        Self {
            target_kt: ch.prequential_kt_residual_bits_per_symbol,
            native_prob_log_loss: sc.native_prob_log_loss_bits_per_symbol,
            target_clean_match_rate: ch.post_transient_clean_match_rate,
            compute_ticks_consumed: sc.candidate_replay_ticks_consumed,
            mode: sc.budget_accounting_mode,
        }
    }
}

pub(super) fn run_baseline_on_g2a5(
    spec: &G2a5TaskSpec,
    mut baseline: Box<dyn PredictorBaseline>,
    horizon: u64,
    noise_seed: SeedBank,
) -> G2a5RunMetrics {
    let generator = spec.gen_cfg.build(spec.width).unwrap();
    let target = usize::from(generator.channels()) - 1;
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, noise_seed).unwrap();
    let sc = run_prequential_harness(
        &mut env,
        baseline.as_mut(),
        horizon,
        DEFAULT_M2A_WARMUP,
        crate::harness::study::scaled_tick_total(DEFAULT_M2A_BUDGET),
        None,
        None,
    );
    G2a5RunMetrics::from_scorecard(&sc, target)
}

#[derive(Clone, Debug)]
pub(super) struct DeterministicG2a5Cache {
    pub(super) ctw: Vec<G2a5RunMetrics>,
    pub(super) reeds_sloane: Vec<G2a5RunMetrics>,
    pub(super) cross_ctw: Vec<G2a5RunMetrics>,
}

/// Per-seed G2A.5 pass condition against online search baselines (`RandomSearch`, `CGP`):
/// either Arkhe achieves >= 0.25 b/sym KT residual advantage, or both predictors attain
/// exact `100%` post-transient clean match rate within floating-point parity (`<= 1e-6` b/sym).
pub(super) fn g2a5_search_baseline_seed_ok(
    arkhe_m: &G2a5RunMetrics,
    baseline_m: &G2a5RunMetrics,
) -> bool {
    (baseline_m.target_kt - arkhe_m.target_kt) >= 0.25
        || (arkhe_m.target_clean_match_rate >= 1.0 - 1e-12
            && baseline_m.target_clean_match_rate >= 1.0 - 1e-12
            && (arkhe_m.target_kt - baseline_m.target_kt).abs() <= 1e-6)
}

pub(super) fn run_g2a5_task(
    spec: &G2a5TaskSpec,
    det_idx: usize,
    det_cache: &DeterministicG2a5Cache,
    master_seed: u64,
    horizon: u64,
) -> (TaskOutcomePiece, [G2a5RunMetrics; 7]) {
    let seeds_bank = SeedBank::new(master_seed);
    let mut cliff = CliffCountersSummary::default();

    let generator = spec.gen_cfg.build(spec.width).unwrap();
    let channels = generator.channels();
    let target = usize::from(channels) - 1;
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds_bank).unwrap();
    let arkhe = run_learner_on_env(
        &mut env,
        spec.width,
        channels,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    cliff.accumulate(&arkhe.cliff);
    let arkhe_m = G2a5RunMetrics::from_scorecard(&arkhe.scorecard, target);
    let rs_m = run_baseline_on_g2a5(
        spec,
        Box::new(RandomSearchBaseline::new(
            spec.width,
            channels,
            WireDelayMode::Combinational,
            5,
            128,
            32,
            seeds_bank,
        )),
        horizon,
        seeds_bank,
    );
    let cgp_m = run_baseline_on_g2a5(
        spec,
        Box::new(CgpBaseline::new(
            spec.width,
            channels,
            WireDelayMode::Combinational,
            4,
            8,
            128,
            seeds_bank,
        )),
        horizon,
        seeds_bank,
    );
    let ctw_m = det_cache.ctw[det_idx].clone();
    let bm_m = det_cache.reeds_sloane[det_idx].clone();
    let cross_ctw_m = det_cache.cross_ctw[det_idx].clone();
    let rnn_m = run_baseline_on_g2a5(
        spec,
        Box::new(RnnBaseline::with_defaults(spec.width, channels, seeds_bank).unwrap()),
        horizon,
        seeds_bank,
    );

    let rs_ok = g2a5_search_baseline_seed_ok(&arkhe_m, &rs_m);
    let cgp_ok = g2a5_search_baseline_seed_ok(&arkhe_m, &cgp_m);
    let mut task_ok = !arkhe.excluded && rs_ok && cgp_ok;
    if spec.nonlinear {
        let margin_ctw = ctw_m.target_kt - arkhe_m.target_kt;
        let margin_bm = bm_m.target_kt - arkhe_m.target_kt;
        task_ok = task_ok && margin_ctw >= 0.25 && margin_bm >= 0.25;
    }
    let failure = (!task_ok).then(|| {
        format!(
            "G2A.5 {} seed={master_seed}: arkhe={:.4} rs={:.4} cgp={:.4} ctw={:.4} bm={:.4}",
            spec.label,
            arkhe_m.target_kt,
            rs_m.target_kt,
            cgp_m.target_kt,
            ctw_m.target_kt,
            bm_m.target_kt
        )
    });

    (
        TaskOutcomePiece {
            ok: task_ok,
            excluded: arkhe.excluded,
            cliff,
            events: vec![("learner", arkhe.events)],
            failure,
            target_kt: arkhe_m.target_kt,
        },
        [arkhe_m, rs_m, cgp_m, ctw_m, bm_m, cross_ctw_m, rnn_m],
    )
}

pub(super) const G2A5_BASELINE_NAMES: [&str; 7] = [
    "ArkheM1",
    "RandomSearch",
    "CGP",
    "CTW",
    "ReedsSloane",
    "CrossChannelCTW",
    "RnnBptt",
];

pub(super) fn aggregate_g2a5_benchmarks(
    panel: &[G2a5TaskSpec],
    seed_results: &[Vec<[G2a5RunMetrics; 7]>],
) -> (Vec<G2a5TaskBenchmarkReport>, f64) {
    let mut reports = Vec::with_capacity(panel.len());
    let mut min_required_margin = f64::INFINITY;
    let total_runs = seed_results.len();

    for (task_idx, spec) in panel.iter().enumerate() {
        let mut baselines = Vec::with_capacity(7);
        let arkhe_mean_kt = if total_runs == 0 {
            0.0
        } else {
            seed_results
                .iter()
                .map(|r| r[task_idx][0].target_kt)
                .sum::<f64>()
                / (total_runs as f64)
        };

        for (b_idx, &b_name) in G2A5_BASELINE_NAMES.iter().enumerate() {
            if total_runs == 0 {
                continue;
            }
            let sum_kt: f64 = seed_results
                .iter()
                .map(|r| r[task_idx][b_idx].target_kt)
                .sum();
            let sum_match: f64 = seed_results
                .iter()
                .map(|r| r[task_idx][b_idx].target_clean_match_rate)
                .sum();
            let sum_ticks: f64 = seed_results
                .iter()
                .map(|r| r[task_idx][b_idx].compute_ticks_consumed as f64)
                .sum();
            let prob_vals: Vec<f64> = seed_results
                .iter()
                .filter_map(|r| r[task_idx][b_idx].native_prob_log_loss)
                .collect();
            let mean_prob = if prob_vals.len() == total_runs {
                Some(prob_vals.iter().sum::<f64>() / (total_runs as f64))
            } else {
                None
            };
            let mean_kt = sum_kt / (total_runs as f64);
            let mean_adv = mean_kt - arkhe_mean_kt;
            if matches!(b_idx, 1 | 2) || (spec.nonlinear && matches!(b_idx, 3 | 4)) {
                min_required_margin = min_required_margin.min(mean_adv);
            }
            baselines.push(G2a5BaselineAggregate {
                baseline: b_name.to_owned(),
                budget_accounting_mode: seed_results[0][task_idx][b_idx].mode,
                mean_target_kt_bits_per_symbol: mean_kt,
                mean_native_prob_log_loss_bits_per_symbol: mean_prob,
                mean_target_clean_match_rate: sum_match / (total_runs as f64),
                mean_compute_ticks_consumed: sum_ticks / (total_runs as f64),
                mean_arkhe_kt_advantage_bits: mean_adv,
                runs: total_runs,
            });
        }

        reports.push(G2a5TaskBenchmarkReport {
            task: spec.label.to_owned(),
            k_bits: spec.width.bits(),
            nonlinear: spec.nonlinear,
            baselines,
        });
    }

    if !min_required_margin.is_finite() {
        min_required_margin = 0.0;
    }
    (reports, min_required_margin)
}
