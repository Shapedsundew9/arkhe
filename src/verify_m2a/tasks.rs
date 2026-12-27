//! Milestone 2a task specifications and runners for `G2A.1`–`G2A.3`.

use super::eval::M2aTaskRecord;
use super::*;

pub(super) struct G2a1TaskSpec {
    pub(super) label: &'static str,
    pub(super) width: Width,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) fn g2a1_task_specs() -> Vec<G2a1TaskSpec> {
    let d0 = driver_small_0();
    let d1 = driver_small_1();
    vec![
        G2a1TaskSpec {
            label: "DelayedAffine(d=1,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 1,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a1TaskSpec {
            label: "DelayedAffine(d=1,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 1,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a1TaskSpec {
            label: "DelayedAffine(d=2,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a1TaskSpec {
            label: "DelayedAffine(d=2,3x+2,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 3,
                add_b: 2,
            },
        },
        G2a1TaskSpec {
            label: "DelayedAffine(d=4,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 4,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a1TaskSpec {
            label: "DelayedAffine(d=4,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 4,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a1TaskSpec {
            label: "CrossAdd(d=1,2,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
        G2a1TaskSpec {
            label: "CrossAdd(d=1,2,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        },
        G2a1TaskSpec {
            label: "CrossSub(d=1,2,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Sub,
            },
        },
        G2a1TaskSpec {
            label: "CrossMul(d=1,2,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::Mul,
            },
        },
        G2a1TaskSpec {
            label: "CrossMul(d=1,2,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::Mul,
            },
        },
        G2a1TaskSpec {
            label: "CrossMulEqz(d=1,2,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::MulEqz,
            },
        },
        G2a1TaskSpec {
            label: "CrossMulEqz(d=1,2,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::MulEqz,
            },
        },
        G2a1TaskSpec {
            label: "CrossAddEqz(d=1,2,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::AddEqz,
            },
        },
        G2a1TaskSpec {
            label: "CrossAddEqz(d=1,2,k=2)",
            width: Width::BITS_2,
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

pub(super) fn run_g2a1_task(
    spec: &G2a1TaskSpec,
    master_seed: u64,
    horizon: u64,
) -> (TaskOutcomePiece, usize) {
    let seeds_bank = SeedBank::new(master_seed);
    let mut cliff = CliffCountersSummary::default();
    let mut excluded_count = 0usize;

    let generator = spec.gen_cfg.build(spec.width).expect("valid T2 generator");
    let channels = generator.channels();
    let target = usize::from(channels) - 1;
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds_bank).unwrap();
    let coupled = run_learner_on_env(
        &mut env,
        spec.width,
        channels,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    cliff.accumulate(&coupled.cliff);
    if coupled.excluded {
        excluded_count += 1;
    }
    let target_sc = &coupled.scorecard.per_channel[target];
    let cross_wired =
        circuit_target_cone_uses_cross_channel(coupled.learner.editable().circuit(), target as u16);
    let coupled_ok = !coupled.excluded
        && target_sc.post_transient_clean_mismatches == 0
        && target_sc.excess_residual_bits_over_h_mu <= 0.005
        && cross_wired;

    // Marginal K=1 target-only control must fail to lock (clean_err >= 0.10).
    let marg_gen = MarginalTargetGenerator::new(
        spec.gen_cfg.build(spec.width).expect("valid T2 gen"),
        target,
    );
    let mut marg_env = NoisyEnvironment::new(marg_gen, NoiseModel::None, seeds_bank).unwrap();
    let marg = run_learner_on_env(
        &mut marg_env,
        spec.width,
        1,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    cliff.accumulate(&marg.cliff);
    if marg.excluded {
        excluded_count += 1;
    }
    let marg_err = (marg.scorecard.per_channel[0].post_transient_clean_mismatches as f64)
        / (marg.scorecard.evaluated_ticks.max(1) as f64);
    let marginal_ok = !marg.excluded && marg_err >= 0.10;

    let ok = coupled_ok && marginal_ok;
    let failure = (!ok).then(|| {
        format!(
            "G2A.1 {} seed={master_seed}: clean_mis={} excess={:.4} cross_wired={cross_wired} marg_err={marg_err:.4} excl={}/{}",
            spec.label,
            target_sc.post_transient_clean_mismatches,
            target_sc.excess_residual_bits_over_h_mu,
            coupled.excluded,
            marg.excluded
        )
    });
    (
        TaskOutcomePiece {
            ok,
            excluded: excluded_count > 0,
            cliff,
            events: vec![("coupled", coupled.events), ("marginal", marg.events)],
            failure,
            target_kt: target_sc.prequential_kt_residual_bits_per_symbol,
        },
        excluded_count,
    )
}

pub(super) struct G2a2DeepSpec {
    pub(super) width: Width,
    pub(super) lag: usize,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) struct G2a2TphSpec {
    pub(super) label: &'static str,
    pub(super) width: Width,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) fn g2a2_deep_specs() -> Vec<G2a2DeepSpec> {
    let d_hi = driver_hi_0();
    let mut out = Vec::with_capacity(6);
    for width in [Width::BITS_1, Width::BITS_2] {
        for lag in [5usize, 6, 8] {
            out.push(G2a2DeepSpec {
                width,
                lag,
                gen_cfg: GeneratorConfig::T2_DelayedAffine {
                    driver: d_hi.clone(),
                    lag,
                    mul_a: 1,
                    add_b: 1,
                },
            });
        }
    }
    out
}

pub(super) fn g2a2_tph_specs() -> Vec<G2a2TphSpec> {
    let d0 = driver_small_0();
    let d1 = driver_small_1();
    vec![
        G2a2TphSpec {
            label: "TphDelayedAffine(d=3,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 3,
                mul_a: 1,
                add_b: 1,
            },
        },
        G2a2TphSpec {
            label: "TphDelayedAffine(d=3,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 3,
                mul_a: 3,
                add_b: 1,
            },
        },
        G2a2TphSpec {
            label: "TphCrossSum(d=3,3,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 3,
                op: CrossLinearOp::Add,
            },
        },
        G2a2TphSpec {
            label: "TphCrossSum(d=3,5,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 5,
                op: CrossLinearOp::Add,
            },
        },
        G2a2TphSpec {
            label: "TphAddEqz(d=3,4,k=2)",
            width: Width::BITS_2,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 4,
                op: CrossNonlinearOp::AddEqz,
            },
        },
        G2a2TphSpec {
            label: "TphMulEqzPair(d=4,4,k=1)",
            width: Width::BITS_1,
            gen_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 4,
                lag_1: 4,
                op: CrossNonlinearOp::MulEqzPair,
            },
        },
    ]
}

pub(super) fn run_g2a2_deep_task(
    spec: &G2a2DeepSpec,
    master_seed: u64,
    horizon: u64,
) -> TaskOutcomePiece {
    let seeds_bank = SeedBank::new(master_seed);
    let generator = spec
        .gen_cfg
        .build(spec.width)
        .expect("valid deep T2 generator");
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds_bank).unwrap();
    let res = run_learner_on_env(
        &mut env,
        spec.width,
        2,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    let target_sc = &res.scorecard.per_channel[1];
    let ok = !res.excluded
        && target_sc.post_transient_clean_mismatches == 0
        && res.cliff.lag_deepening_steps >= 1;
    let failure = (!ok).then(|| {
        format!(
            "G2A.2a DeepAffine(d={},k={}) seed={master_seed}: clean_mis={} deep_steps={} excl={}",
            spec.lag,
            spec.width.bits(),
            target_sc.post_transient_clean_mismatches,
            res.cliff.lag_deepening_steps,
            res.excluded
        )
    });
    TaskOutcomePiece {
        ok,
        excluded: res.excluded,
        cliff: res.cliff,
        events: vec![("learner", res.events)],
        failure,
        target_kt: target_sc.prequential_kt_residual_bits_per_symbol,
    }
}

pub(super) fn run_g2a2_m1_ring_task(master_seed: u64, horizon: u64) -> TaskOutcomePiece {
    let seeds_bank = SeedBank::new(master_seed);
    let gen_cfg = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 0, 0, 0, 1],
    };
    let generator = gen_cfg.build(Width::BITS_1).unwrap();
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds_bank).unwrap();
    let res = run_learner_on_env(
        &mut env,
        Width::BITS_1,
        1,
        WireDelayMode::Combinational,
        horizon,
        seeds_bank,
        None,
    );
    let ok = !res.excluded
        && res.scorecard.per_channel[0].post_transient_clean_mismatches == 0
        && res.learner.ring_closure_events() >= 1
        && res.cliff.lag_deepening_steps == 0;
    let failure = (!ok).then(|| {
        format!(
            "G2A.2a M1-RingInvariance seed={master_seed}: clean_mis={} rings={} deep_steps={}",
            res.scorecard.per_channel[0].post_transient_clean_mismatches,
            res.learner.ring_closure_events(),
            res.cliff.lag_deepening_steps
        )
    });
    TaskOutcomePiece {
        ok,
        excluded: res.excluded,
        cliff: res.cliff,
        events: vec![("learner", res.events)],
        failure,
        target_kt: res.scorecard.per_channel[0].prequential_kt_residual_bits_per_symbol,
    }
}

pub(super) fn run_g2a2_tph_task(
    spec: &G2a2TphSpec,
    master_seed: u64,
    horizon: u64,
) -> TaskOutcomePiece {
    let seeds_bank = SeedBank::new(master_seed);
    let generator = spec.gen_cfg.build(spec.width).expect("valid Tph generator");
    let channels = generator.channels();
    let target = usize::from(channels) - 1;
    let mut env = NoisyEnvironment::new(generator, NoiseModel::None, seeds_bank).unwrap();
    let res = run_learner_on_env(
        &mut env,
        spec.width,
        channels,
        WireDelayMode::TicksPerHop,
        horizon,
        seeds_bank,
        None,
    );
    let edges_unit_hop = res
        .learner
        .editable()
        .circuit()
        .edges()
        .iter()
        .all(|e| e.hops == 1);
    let target_sc = &res.scorecard.per_channel[target];
    let ok = !res.excluded && target_sc.post_transient_clean_mismatches == 0 && edges_unit_hop;
    let failure = (!ok).then(|| {
        format!(
            "G2A.2b {} seed={master_seed}: clean_mis={} edges_unit_hop={edges_unit_hop} excl={}",
            spec.label, target_sc.post_transient_clean_mismatches, res.excluded
        )
    });
    TaskOutcomePiece {
        ok,
        excluded: res.excluded,
        cliff: res.cliff,
        events: vec![("learner", res.events)],
        failure,
        target_kt: target_sc.prequential_kt_residual_bits_per_symbol,
    }
}

pub(super) struct G2a3SoloSpec {
    pub(super) panel_label: &'static str,
    pub(super) width: Width,
    pub(super) wire_delay: WireDelayMode,
    pub(super) motif: Vec<u64>,
}

pub(super) struct G2a3MultiSpec {
    pub(super) panel_label: &'static str,
    pub(super) width: Width,
    pub(super) wire_delay: WireDelayMode,
    pub(super) motifs: Vec<Vec<u64>>,
    pub(super) solo_indices: Vec<usize>,
}

pub(super) fn g2a3_specs() -> (Vec<G2a3SoloSpec>, Vec<G2a3MultiSpec>) {
    let panels: [(&'static str, Width, Vec<Vec<u64>>); 6] = [
        ("K=2,k=1", Width::BITS_1, vec![vec![0, 1], vec![0, 1, 1]]),
        ("K=2,k=2", Width::BITS_2, vec![vec![0, 3], vec![0, 1, 3]]),
        (
            "K=3,k=1",
            Width::BITS_1,
            vec![vec![0, 1], vec![0, 1, 1], vec![0, 0, 1]],
        ),
        (
            "K=3,k=2",
            Width::BITS_2,
            vec![vec![0, 3], vec![0, 1, 3], vec![0, 0, 3]],
        ),
        (
            "K=4,k=1",
            Width::BITS_1,
            vec![vec![0, 1], vec![0, 1, 1], vec![0, 0, 1], vec![0, 0, 0, 1]],
        ),
        (
            "K=4,k=2",
            Width::BITS_2,
            vec![vec![0, 3], vec![0, 1, 3], vec![0, 0, 3], vec![1, 2, 3]],
        ),
    ];

    let mut solo_map: BTreeMap<(u8, u8, Vec<u64>), usize> = BTreeMap::new();
    let mut solos = Vec::new();
    let mut multis = Vec::with_capacity(panels.len() * 2);

    for wire_delay in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
        let wd_tag = match wire_delay {
            WireDelayMode::Combinational => 0u8,
            WireDelayMode::TicksPerHop => 1u8,
        };
        for (panel_label, width, motifs) in &panels {
            let mut solo_indices = Vec::with_capacity(motifs.len());
            for motif in motifs {
                let key = (width.bits(), wd_tag, motif.clone());
                let idx = if let Some(&existing) = solo_map.get(&key) {
                    existing
                } else {
                    let next_idx = solos.len();
                    solos.push(G2a3SoloSpec {
                        panel_label,
                        width: *width,
                        wire_delay,
                        motif: motif.clone(),
                    });
                    solo_map.insert(key, next_idx);
                    next_idx
                };
                solo_indices.push(idx);
            }
            multis.push(G2a3MultiSpec {
                panel_label,
                width: *width,
                wire_delay,
                motifs: motifs.clone(),
                solo_indices,
            });
        }
    }

    (solos, multis)
}

#[derive(Default)]
pub(super) struct G2a3SoloOutcome {
    pub(super) cliff: CliffCountersSummary,
    pub(super) excluded: bool,
    pub(super) t_lock: Option<u64>,
    pub(super) events: EventRun,
}

#[derive(Default)]
pub(super) struct G2a3MultiOutcome {
    pub(super) cliff: CliffCountersSummary,
    pub(super) excluded: bool,
    pub(super) horizon: u64,
    pub(super) channels: Vec<(Option<u64>, u64)>,
    pub(super) events: EventRun,
}

pub(super) fn run_g2a3_solo_task(
    spec: &G2a3SoloSpec,
    master_seed: u64,
    horizon: u64,
) -> G2a3SoloOutcome {
    let seeds_bank = SeedBank::new(master_seed);
    let s_gen = MultiChannelPeriodicGenerator::new(
        format!("G2A3Solo:{}", spec.panel_label),
        spec.width,
        vec![spec.motif.clone()],
    );
    let mut s_env = NoisyEnvironment::new(s_gen, NoiseModel::None, seeds_bank).unwrap();
    let s_res = run_learner_on_env(
        &mut s_env,
        spec.width,
        1,
        spec.wire_delay,
        horizon,
        seeds_bank,
        None,
    );
    let t_lock =
        if s_res.excluded || s_res.scorecard.per_channel[0].post_transient_clean_mismatches != 0 {
            None
        } else {
            s_res.scorecard.per_channel[0].ticks_to_clean_solution
        };
    G2a3SoloOutcome {
        cliff: s_res.cliff,
        excluded: s_res.excluded,
        t_lock,
        events: s_res.events,
    }
}

pub(super) fn run_g2a3_multi_task(
    spec: &G2a3MultiSpec,
    master_seed: u64,
    horizon: u64,
) -> G2a3MultiOutcome {
    let seeds_bank = SeedBank::new(master_seed);
    let m_gen = MultiChannelPeriodicGenerator::new(
        format!("G2A3Multi:{}", spec.panel_label),
        spec.width,
        spec.motifs.clone(),
    );
    let k_ports = m_gen.channels();
    let mut m_env = NoisyEnvironment::new(m_gen, NoiseModel::None, seeds_bank).unwrap();
    let m_res = run_learner_on_env(
        &mut m_env,
        spec.width,
        k_ports,
        spec.wire_delay,
        horizon,
        seeds_bank,
        None,
    );
    let channels = m_res
        .scorecard
        .per_channel
        .iter()
        .map(|sc| {
            (
                sc.ticks_to_clean_solution,
                sc.post_transient_clean_mismatches,
            )
        })
        .collect();
    G2a3MultiOutcome {
        cliff: m_res.cliff,
        excluded: m_res.excluded,
        horizon,
        channels,
        events: m_res.events,
    }
}

pub(super) fn reduce_g2a3_seed(
    master_seed: u64,
    solos: &[G2a3SoloOutcome],
    multis: &[G2a3MultiOutcome],
    multi_specs: &[G2a3MultiSpec],
) -> (SeedOutcome, Vec<M2aTaskRecord>) {
    let w_diag = GrowthConfig::default().diagnostic_window as f64;
    let mut seed_cliff = CliffCountersSummary::default();
    let mut excluded_cases = 0usize;
    let mut failures = Vec::new();
    let mut all_ok = true;
    let mut task_records = Vec::with_capacity(multi_specs.len());

    let mut solo_seen = vec![false; solos.len()];
    for (m_out, m_spec) in multis.iter().zip(multi_specs) {
        let mut solo_excl = false;
        for &solo_idx in &m_spec.solo_indices {
            let s = &solos[solo_idx];
            if s.excluded {
                solo_excl = true;
            }
            if !solo_seen[solo_idx] {
                solo_seen[solo_idx] = true;
                seed_cliff.accumulate(&s.cliff);
                if s.excluded {
                    excluded_cases += 1;
                    all_ok = false;
                }
            }
        }
        seed_cliff.accumulate(&m_out.cliff);
        let mut task_cliff = m_out.cliff;
        for &solo_idx in &m_spec.solo_indices {
            task_cliff.accumulate(&solos[solo_idx].cliff);
        }
        let task_excluded = m_out.excluded || solo_excl;
        if m_out.excluded {
            excluded_cases += 1;
            all_ok = false;
        }
        let mut task_ok = !m_out.excluded && !solo_excl;
        let mut max_multi_lock_tick = 0.0f64;
        let mut max_lock_time_ratio: Option<f64> = None;
        for (ch, &solo_idx) in m_spec.solo_indices.iter().enumerate() {
            let solo_t = solos[solo_idx].t_lock;
            let (tm_opt, clean_mis) = m_out.channels[ch];
            let multi_tick = tm_opt.unwrap_or(m_out.horizon) as f64;
            max_multi_lock_tick = max_multi_lock_tick.max(multi_tick);
            if let (Some(ts), Some(tm)) = (solo_t, tm_opt) {
                let ratio = (tm as f64) / (ts as f64).max(w_diag);
                if ratio.is_finite() {
                    max_lock_time_ratio = Some(max_lock_time_ratio.map_or(ratio, |m| m.max(ratio)));
                }
            }
            let ch_ok = match (solo_t, tm_opt) {
                (Some(ts), Some(tm)) if !m_out.excluded => {
                    clean_mis == 0 && (tm as f64) <= 1.50 * (ts as f64).max(w_diag)
                }
                _ => false,
            };
            if !ch_ok {
                all_ok = false;
                task_ok = false;
                failures.push(format!(
                    "G2A.3 {} {:?} ch={ch} seed={master_seed}: \
                     solo={solo_t:?} multi={tm_opt:?} clean_mis={clean_mis}",
                    m_spec.panel_label, m_spec.wire_delay
                ));
            }
        }
        let mut tail_metrics = vec![("max_multi_lock_tick", max_multi_lock_tick)];
        if let Some(ratio) = max_lock_time_ratio {
            tail_metrics.push(("max_lock_time_ratio", ratio));
        }
        task_records.push(M2aTaskRecord {
            gate_idx: 2,
            task_label: format!("G2A.3:{}({:?})", m_spec.panel_label, m_spec.wire_delay),
            regime: GateRegime::Clean,
            passed: task_ok,
            tail_metrics,
            solved: task_ok,
            excluded: task_excluded,
            cliff: task_cliff,
        });
    }

    (
        SeedOutcome {
            passed: all_ok && excluded_cases == 0,
            cliff: seed_cliff,
            excluded_cases,
            failures,
        },
        task_records,
    )
}
