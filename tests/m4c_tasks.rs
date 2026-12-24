use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use arkhe::config::CliffCountersSummary;
use arkhe::env::tiers::{CaGateOp, SpatialCaRule};
use arkhe::env::{
    FiniteStateGenerator, GeneratorConfig, GeneratorError, NoiseModel, NoisyEnvironment,
    solve_epsilon_machine,
};
use arkhe::harness::oracle::PortLanguageOracle;
use arkhe::harness::study::{BindingCounters, BindingTraceRecord};
use arkhe::harness::t4_tasks::{
    T4ArmACensusOutcome, T4Family, T4Regime, T4SourceCensusOutcome, T4SubTaskSpec,
    run_t4_source_consolidation, run_t4_target_arm_a, t4_task_registry,
};
use arkhe::rng::SeedBank;
use arkhe::stats::{
    HOLDOUT_BANKS, M4C_EXPLORATORY_BLOCKED_BANKS, check_m4c_exploratory_seed_range,
    check_milestone_seed_range, percentile_sorted,
};
use arkhe::substrate::Width;
use serde::Serialize;

#[test]
fn t3a_spatial_ca_periodic_wrap_determinism_and_oracles() {
    // 1. Validation errors
    let bad_k = GeneratorConfig::T3a_SpatialCA {
        init: vec![1, 0],
        rule: SpatialCaRule::Elementary { rule: 90 },
        output_shift: 0,
    }
    .build(Width::BITS_1)
    .unwrap_err();
    assert_eq!(bad_k, GeneratorError::InvalidCaChannels { channels: 2 });

    let bad_width = GeneratorConfig::T3a_SpatialCA {
        init: vec![1, 0, 1, 0],
        rule: SpatialCaRule::Elementary { rule: 90 },
        output_shift: 0,
    }
    .build(Width::BITS_2)
    .unwrap_err();
    assert_eq!(
        bad_width,
        GeneratorError::InvalidCaRuleForWidth { width_bits: 2 }
    );

    // 2. K=4 and K=5 periodic wrap dynamics, determinism after reset, and clean oracle metrics
    let k1_cases = [
        (
            vec![1, 0, 0, 0],
            SpatialCaRule::Elementary { rule: 150 },
            0usize,
            2usize,
        ),
        (
            vec![1, 0, 0, 0, 0],
            SpatialCaRule::Elementary { rule: 90 },
            0usize,
            3usize,
        ),
        (
            vec![1, 0, 0, 0, 0],
            SpatialCaRule::Elementary { rule: 60 },
            1usize,
            15usize,
        ),
        (
            vec![1, 0, 1, 0, 0],
            SpatialCaRule::OuterTotalisticGated {
                w_left: 1,
                w_right: 0,
                gate: CaGateOp::AddEqzCenter,
                add_const: 0,
            },
            0usize,
            15usize,
        ),
    ];

    for (init, rule, shift, expected_p) in k1_cases {
        let channels = init.len();
        let cfg = GeneratorConfig::T3a_SpatialCA {
            init: init.clone(),
            rule,
            output_shift: shift,
        };
        let mut gen_a = cfg.build(Width::BITS_1).expect("valid k=1 T3a_SpatialCA");
        assert_eq!(usize::from(gen_a.channels()), channels);

        let mut trace_a = Vec::new();
        let mut frame = vec![0u64; channels];
        for _ in 0..32 {
            gen_a.next_clean_frame(&mut frame);
            trace_a.push(frame.clone());
        }
        assert_eq!(trace_a[0], init);

        // Verify exact periodic-wrap one-step update from t=0 -> t=1
        for i in 0..channels {
            let c_idx = (i + shift) % channels;
            let l = trace_a[0][(c_idx + channels - 1) % channels];
            let c = trace_a[0][c_idx];
            let r = trace_a[0][(c_idx + 1) % channels];
            assert_eq!(trace_a[1][i], rule.eval(Width::BITS_1, l, c, r));
        }

        // Reset restores exact deterministic trajectory
        gen_a.reset();
        for expected in &trace_a {
            gen_a.next_clean_frame(&mut frame);
            assert_eq!(&frame, expected);
        }

        // Clean & Noisy epsilon-machine and PortLanguageOracle checks
        let spec = gen_a.to_finite_state_spec().expect("finite state spec");
        let em_clean = solve_epsilon_machine(&spec, &NoiseModel::None);
        assert_eq!(em_clean.causal_state_count, expected_p);
        assert!(
            (em_clean.c_mu_bits - (expected_p as f64).log2()).abs() < 1e-12,
            "unexpected C_mu for {cfg:?}: {}",
            em_clean.c_mu_bits
        );
        assert_eq!(em_clean.h_mu_bits_per_symbol, 0.0);
        assert!(em_clean.exact_sync_order.is_some());

        let oracle = PortLanguageOracle::from_clean_spec(&spec);
        assert_eq!(oracle.channels(), channels as u16);
        assert_eq!(oracle.recurrent_period(), expected_p);

        let noisy_model = NoiseModel::IndependentSubstitution {
            epsilon: 0.05,
            channels: (0..channels as u16).collect(),
        };
        let em_noisy = solve_epsilon_machine(&spec, &noisy_model);
        assert!(em_noisy.h_mu_bits_per_symbol > 0.25);
        assert_eq!(em_noisy.exact_sync_order, None);

        let mut noisy_env = NoisyEnvironment::new(
            cfg.build(Width::BITS_1).unwrap(),
            noisy_model,
            SeedBank::new(42),
        )
        .expect("valid noisy T3a env");
        let mut clean_buf = vec![0u64; channels];
        let mut obs_buf = vec![0u64; channels];
        noisy_env.step_frame(&mut clean_buf, &mut obs_buf);
        assert_eq!(clean_buf, trace_a[0]);
    }

    // 3. k=2 Z_4 neighbourhood sum + nonlinear EQZ/MUL outer-totalistic gating (K=4 and K=5)
    let k2_cases = [
        (
            vec![1, 0, 2, 0],
            SpatialCaRule::NeighbourhoodAffine {
                w_left: 1,
                w_center: 1,
                w_right: 1,
                add_const: 0,
            },
            0usize,
            4usize,
        ),
        (
            vec![1, 0, 2, 3, 1],
            SpatialCaRule::OuterTotalisticGated {
                w_left: 1,
                w_right: 1,
                gate: CaGateOp::MulEqzCenter,
                add_const: 0,
            },
            1usize,
            20usize,
        ),
    ];

    for (init, rule, shift, expected_p) in k2_cases {
        let channels = init.len();
        let cfg = GeneratorConfig::T3a_SpatialCA {
            init: init.clone(),
            rule,
            output_shift: shift,
        };
        let mut ca_gen = cfg.build(Width::BITS_2).expect("valid k=2 T3a_SpatialCA");
        let mut f0 = vec![0u64; channels];
        let mut f1 = vec![0u64; channels];
        ca_gen.next_clean_frame(&mut f0);
        ca_gen.next_clean_frame(&mut f1);
        assert_eq!(f0, init);
        for (i, &actual) in f1.iter().enumerate().take(channels) {
            let c_idx = (i + shift) % channels;
            let l = f0[(c_idx + channels - 1) % channels];
            let c = f0[c_idx];
            let r = f0[(c_idx + 1) % channels];
            assert_eq!(actual, rule.eval(Width::BITS_2, l, c, r));
        }

        let spec = ca_gen.to_finite_state_spec().expect("finite state spec");
        let em_clean = solve_epsilon_machine(&spec, &NoiseModel::None);
        assert_eq!(em_clean.causal_state_count, expected_p);
        assert_eq!(em_clean.h_mu_bits_per_symbol, 0.0);
        assert!(em_clean.exact_sync_order.is_some());
        let oracle = PortLanguageOracle::from_clean_spec(&spec);
        assert_eq!(oracle.recurrent_period(), expected_p);

        let noisy_model = NoiseModel::IndependentSubstitution {
            epsilon: 0.05,
            channels: (0..channels as u16).collect(),
        };
        let em_noisy = solve_epsilon_machine(&spec, &noisy_model);
        assert!(em_noisy.h_mu_bits_per_symbol > 0.30);
    }
}

#[test]
fn t4_registry_completeness_oracles_and_disjointness() {
    let tasks = t4_task_registry();
    assert_eq!(tasks.len(), 20, "5 families * 2 widths * 2 regimes = 20");

    let mut seen_ids = BTreeSet::new();
    let mut seen_cells = BTreeSet::new();

    for task in &tasks {
        assert!(seen_ids.insert(task.id.clone()), "duplicate id {}", task.id);
        assert!(
            seen_cells.insert((task.family, task.width.bits(), task.regime)),
            "duplicate cell {:?}",
            task.id
        );

        match task.regime {
            T4Regime::Clean => {
                assert_eq!(task.source_a.epsilon, 0.0);
                assert_eq!(task.target.epsilon, 0.0);
                assert_eq!(task.source_a.noise, NoiseModel::None);
                assert_eq!(task.target.noise, NoiseModel::None);
            }
            T4Regime::Noisy => {
                assert!((task.source_a.epsilon - 0.05).abs() < 1e-12);
                assert!((task.target.epsilon - 0.05).abs() < 1e-12);
                assert!(matches!(
                    task.source_a.noise,
                    NoiseModel::IndependentSubstitution { .. }
                ));
                assert!(matches!(
                    task.target.noise,
                    NoiseModel::IndependentSubstitution { .. }
                ));
            }
        }

        // Source and target must be structurally disjoint / distinct
        assert_ne!(task.source_a.id, task.target.id);
        assert_ne!(task.source_a.generator, task.target.generator);

        // Source A & Source B disjointness on T4_Level2Composite
        if task.family == T4Family::Level2Composite {
            let src_b = task
                .source_b
                .as_ref()
                .expect("Level2Composite must define disjoint source_b");
            assert_ne!(task.source_a.source_id, src_b.source_id);
            assert_ne!(task.source_a.id, src_b.id);
            assert_ne!(task.source_a.generator, src_b.generator);
            assert_ne!(src_b.generator, task.target.generator);
        } else {
            assert!(task.source_b.is_none());
        }

        // Verify exact FiniteStateSpec, epsilon-machine, and PortLanguageOracle on every sub-task
        let check_sub = |sub: &T4SubTaskSpec| {
            let spec = sub
                .to_clean_finite_state_spec()
                .unwrap_or_else(|e| panic!("{} spec export failed: {e}", sub.id));
            let em = solve_epsilon_machine(&spec, &sub.noise);
            assert!(
                em.causal_state_count > 1,
                "{} must be non-trivial (causal_state_count={})",
                sub.id,
                em.causal_state_count
            );
            let oracle = sub
                .make_oracle()
                .unwrap_or_else(|e| panic!("{} oracle failed: {e}", sub.id));
            assert_eq!(oracle.channels(), spec.channels);
            for &tp in &sub.target_ports {
                assert!(tp < spec.channels, "{} target port {tp} OOB", sub.id);
            }
        };

        check_sub(&task.source_a);
        if let Some(ref src_b) = task.source_b {
            check_sub(src_b);
        }
        check_sub(&task.target);
    }

    for family in T4Family::ALL {
        for k in [1u8, 2u8] {
            for regime in [T4Regime::Clean, T4Regime::Noisy] {
                assert!(seen_cells.contains(&(family, k, regime)));
            }
        }
    }
}

#[test]
fn m4c_exploratory_seed_guard_blocks_reserved_and_holdout_banks() {
    // Allowed exploratory banks
    assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", 0, 20).is_ok());
    assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", 3_000, 200).is_ok());
    assert!(check_milestone_seed_range("m4c_phase1_census", 3_000, 200, false).is_ok());
    assert!(check_milestone_seed_range("explore-m4c", 0, 20, false).is_ok());

    // Blocked M4c reserved banks
    for &(start, end_incl) in &[(3_200u64, 3_399u64), (20_600, 20_699), (60_200, 60_299)] {
        assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", start, 1).is_err());
        assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", end_incl, 1).is_err());
        assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", start - 1, 2).is_err());
        assert!(check_milestone_seed_range("m4c_phase1_census", start, 20, true).is_err());
        assert!(check_milestone_seed_range("explore-m4c", start, 100, true).is_err());
    }

    assert_eq!(M4C_EXPLORATORY_BLOCKED_BANKS.len(), 3);

    // Every HOLDOUT_BANKS range is closed to M4c; all but `M6_Holdout` (DR #71) are sealed.
    for spec in HOLDOUT_BANKS {
        assert!(
            spec.label == "M6_Holdout" || !spec.allow_with_flag,
            "{} must be sealed",
            spec.label
        );
        assert!(check_m4c_exploratory_seed_range("m4c_phase1_census", spec.start, 1).is_err());
        assert!(
            check_m4c_exploratory_seed_range("m4c_phase1_census", spec.end_inclusive, 1).is_err()
        );
        assert!(
            check_milestone_seed_range("m4c_phase1_census", spec.start, 1, true).is_err(),
            "holdout {} must stay closed",
            spec.label
        );
    }
}

#[derive(Serialize)]
struct CensusRowSummary {
    task_id: String,
    family: String,
    width_bits: u8,
    regime: String,
    seeds: usize,
    source_a_id: String,
    source_a_yield_rate: f64,
    source_a_yield_count: usize,
    source_a_arities: Vec<(u16, u16)>,
    source_a_consol_budget_exhausted: u64,
    source_b_id: Option<String>,
    source_b_yield_rate: Option<f64>,
    source_b_yield_count: Option<usize>,
    source_b_arities: Vec<(u16, u16)>,
    source_b_consol_budget_exhausted: Option<u64>,
    arm_a_solve_rate: f64,
    arm_a_solved_count: usize,
    arm_a_t_lock_p05: Option<f64>,
    arm_a_t_lock_median: Option<f64>,
    arm_a_t_lock_p95: Option<f64>,
    arm_a_single_epoch_locks: usize,
    dr58_totals: CliffCountersSummary,
    juvenile_ticks_configured: u32,
    w_diag_configured: usize,
}

#[derive(Serialize)]
struct CensusReport {
    seed_offset: u64,
    seeds: usize,
    wall_clock_seconds: f64,
    projected_200_seed_seconds: f64,
    total_sprout_blocked_max_nodes: u64,
    total_certificate_failures: u64,
    source_zero_yield_tasks: Vec<String>,
    rows: Vec<CensusRowSummary>,
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(default)
}

fn ensure_tmp_path(key: &str, default: &str) -> PathBuf {
    let raw = std::env::var(key).unwrap_or_else(|_| default.to_owned());
    assert!(
        raw.starts_with("/tmp/"),
        "{key} must reside under /tmp/, got {raw}"
    );
    PathBuf::from(raw)
}

#[test]
#[ignore = "Phase 1 exploratory census executed explicitly in release mode"]
fn m4c_phase1_census() {
    let t0 = Instant::now();
    let seed_offset = env_u64("M4C_CENSUS_SEED_OFFSET", 0);
    let seeds_u64 = env_u64("M4C_CENSUS_SEEDS", 20);
    let seeds = usize::try_from(seeds_u64).expect("seeds fits usize");
    assert!(seeds >= 1, "M4C_CENSUS_SEEDS must be >= 1");

    check_m4c_exploratory_seed_range("m4c_phase1_census", seed_offset, seeds_u64)
        .expect("seed range violates M4C_EXPLORATORY_BLOCKED_BANKS or HOLDOUT_BANKS");

    let out_path = ensure_tmp_path("M4C_CENSUS_OUT", "/tmp/m4c_p1_census.json");
    let trace_path = ensure_tmp_path("M4C_CENSUS_TRACE_OUT", "/tmp/m4c_p1_trace.jsonl");

    let tasks = t4_task_registry();

    // 1. Collect unique (source_id, width_bits, regime) source jobs (trajectory hoisting per §8.2)
    type SourceKey = (String, u8, T4Regime);
    let mut unique_sources: BTreeMap<SourceKey, T4SubTaskSpec> = BTreeMap::new();
    for task in &tasks {
        let key_a = (
            task.source_a.source_id.clone(),
            task.width.bits(),
            task.regime,
        );
        unique_sources
            .entry(key_a)
            .or_insert_with(|| task.source_a.clone());
        if let Some(ref sb) = task.source_b {
            let key_b = (sb.source_id.clone(), task.width.bits(), task.regime);
            unique_sources.entry(key_b).or_insert_with(|| sb.clone());
        }
    }

    let source_jobs: Vec<(SourceKey, T4SubTaskSpec, u64)> = unique_sources
        .into_iter()
        .flat_map(|(k, spec)| {
            (0..seeds_u64).map(move |i| (k.clone(), spec.clone(), seed_offset + i))
        })
        .collect();

    let target_specs_oracles: Vec<_> = tasks
        .iter()
        .map(|t| {
            let spec = t.target.to_clean_finite_state_spec().expect("target spec");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            (spec, oracle)
        })
        .collect();

    let target_jobs: Vec<(usize, u64)> = (0..tasks.len())
        .flat_map(|ti| (0..seeds_u64).map(move |i| (ti, seed_offset + i)))
        .collect();

    let n_threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(8)
        .min(16);

    let source_results: Mutex<BTreeMap<(SourceKey, u64), T4SourceCensusOutcome>> =
        Mutex::new(BTreeMap::new());
    let target_results: Mutex<BTreeMap<(usize, u64), T4ArmACensusOutcome>> =
        Mutex::new(BTreeMap::new());

    let src_cursor = Mutex::new(0usize);
    let tgt_cursor = Mutex::new(0usize);

    std::thread::scope(|scope| {
        for _ in 0..n_threads {
            scope.spawn(|| {
                loop {
                    let job = {
                        let mut c = src_cursor.lock().unwrap();
                        if *c >= source_jobs.len() {
                            None
                        } else {
                            let idx = *c;
                            *c += 1;
                            Some(&source_jobs[idx])
                        }
                    };
                    let Some((key, sub, seed)) = job else {
                        break;
                    };
                    let res = run_t4_source_consolidation(sub, *seed);
                    source_results
                        .lock()
                        .unwrap()
                        .insert((key.clone(), *seed), res);
                }

                loop {
                    let job = {
                        let mut c = tgt_cursor.lock().unwrap();
                        if *c >= target_jobs.len() {
                            None
                        } else {
                            let idx = *c;
                            *c += 1;
                            Some(target_jobs[idx])
                        }
                    };
                    let Some((ti, seed)) = job else {
                        break;
                    };
                    let (ref spec, ref oracle) = target_specs_oracles[ti];
                    let res = run_t4_target_arm_a(&tasks[ti].target, spec, oracle, seed);
                    target_results.lock().unwrap().insert((ti, seed), res);
                }
            });
        }
    });

    let source_map = source_results.into_inner().unwrap();
    let target_map = target_results.into_inner().unwrap();

    let mut trace_records: Vec<BindingTraceRecord> = Vec::new();
    let mut rows: Vec<CensusRowSummary> = Vec::with_capacity(tasks.len());
    let mut total_sprout_blocked_max_nodes = 0u64;
    let mut total_certificate_failures = 0u64;
    let mut source_zero_yield_tasks = Vec::new();

    // Emit source trace records once per hoisted (source_id, width, regime, seed)
    for ((key, seed), s_out) in &source_map {
        total_sprout_blocked_max_nodes += s_out.cliff.sprout_blocked_max_nodes;
        total_certificate_failures += s_out.certificate_failures;
        let outcome = if s_out.cliff.sprout_blocked_max_nodes > 0 {
            "excluded"
        } else if s_out.promotions_committed >= 1 {
            "pass"
        } else {
            "fail"
        };
        trace_records.push(BindingTraceRecord {
            suite: "m4c_p1",
            gate: "source".to_owned(),
            task: format!("{}:k{}:{}", key.0, key.1, key.2.as_str()),
            regime: Some(key.2.to_gate_regime()),
            seed: Some(*seed),
            arm: Some("source".to_owned()),
            outcome,
            solved: s_out.promotions_committed >= 1,
            counters: BindingCounters::from_cliff(
                &s_out.cliff,
                Some(s_out.consolidation_budget_exhausted),
            ),
            arms: Vec::new(),
        });
    }

    println!(
        "\n=== M4c Phase 1 Exploratory Census (seeds {seed_offset}..{}, n={seeds}) ===",
        seed_offset + seeds_u64
    );
    println!(
        "{:<34} | {:>9} | {:>10} | {:>6} | {:>9} | {:>20} | {:>14}",
        "Task",
        "SrcA Yld",
        "Arities",
        "ConsEx",
        "ArmA Lock",
        "t_lock_A p05/med/p95",
        "DR58 maxN/cand"
    );
    println!("{}", "-".repeat(120));

    for (ti, task) in tasks.iter().enumerate() {
        let key_a = (
            task.source_a.source_id.clone(),
            task.width.bits(),
            task.regime,
        );
        let mut a_yield_cnt = 0usize;
        let mut a_arities_set: BTreeSet<(u16, u16)> = BTreeSet::new();
        let mut a_cons_exh = 0u64;
        let mut dr58 = CliffCountersSummary::default();
        let mut juv = 0u32;
        let mut w_diag = 0usize;

        for i in 0..seeds_u64 {
            let s_out = &source_map[&(key_a.clone(), seed_offset + i)];
            if s_out.promotions_committed >= 1 {
                a_yield_cnt += 1;
            }
            for &ar in &s_out.archive_arities {
                a_arities_set.insert(ar);
            }
            a_cons_exh += s_out.consolidation_budget_exhausted;
            dr58.accumulate(&s_out.cliff);
            juv = s_out.juvenile_ticks_configured;
            w_diag = s_out.w_diag_configured;
        }

        let (b_id, b_rate, b_cnt, b_arities, b_cons_exh) = if let Some(ref sb) = task.source_b {
            let key_b = (sb.source_id.clone(), task.width.bits(), task.regime);
            let mut cnt = 0usize;
            let mut ar_set: BTreeSet<(u16, u16)> = BTreeSet::new();
            let mut exh = 0u64;
            for i in 0..seeds_u64 {
                let s_out = &source_map[&(key_b.clone(), seed_offset + i)];
                if s_out.promotions_committed >= 1 {
                    cnt += 1;
                }
                for &ar in &s_out.archive_arities {
                    ar_set.insert(ar);
                }
                exh += s_out.consolidation_budget_exhausted;
                dr58.accumulate(&s_out.cliff);
            }
            (
                Some(sb.source_id.clone()),
                Some(cnt as f64 / seeds as f64),
                Some(cnt),
                ar_set.into_iter().collect(),
                Some(exh),
            )
        } else {
            (None, None, None, Vec::new(), None)
        };

        let mut solved_cnt = 0usize;
        let mut t_locks: Vec<f64> = Vec::new();
        let mut single_epoch_locks = 0usize;

        for i in 0..seeds_u64 {
            let seed = seed_offset + i;
            let t_out = &target_map[&(ti, seed)];
            total_sprout_blocked_max_nodes += t_out.cliff.sprout_blocked_max_nodes;
            dr58.accumulate(&t_out.cliff);
            if t_out.locked_at_end {
                solved_cnt += 1;
                if let Some(tl) = t_out.t_lock_a {
                    t_locks.push(tl as f64);
                }
                if t_out.sprout_events_total <= 1 {
                    single_epoch_locks += 1;
                }
            }
            let outcome = if t_out.cliff.sprout_blocked_max_nodes > 0 {
                "excluded"
            } else if t_out.locked_at_end {
                "pass"
            } else {
                "fail"
            };
            trace_records.push(BindingTraceRecord {
                suite: "m4c_p1",
                gate: "arm_a".to_owned(),
                task: task.id.clone(),
                regime: Some(task.regime.to_gate_regime()),
                seed: Some(seed),
                arm: Some("A".to_owned()),
                outcome,
                solved: t_out.locked_at_end,
                counters: BindingCounters::from_cliff(&t_out.cliff, None),
                arms: Vec::new(),
            });
        }

        t_locks.sort_by(f64::total_cmp);
        let (p05, med, p95) = if t_locks.is_empty() {
            (None, None, None)
        } else {
            (
                Some(percentile_sorted(&t_locks, 0.05)),
                Some(percentile_sorted(&t_locks, 0.50)),
                Some(percentile_sorted(&t_locks, 0.95)),
            )
        };

        let a_rate = a_yield_cnt as f64 / seeds as f64;
        if a_yield_cnt == 0 {
            source_zero_yield_tasks.push(format!("{}:src_a", task.id));
        }
        if b_cnt == Some(0) {
            source_zero_yield_tasks.push(format!("{}:src_b", task.id));
        }

        let a_arities: Vec<(u16, u16)> = a_arities_set.into_iter().collect();
        let ar_str = if a_arities.is_empty() {
            "-".to_owned()
        } else {
            a_arities
                .iter()
                .map(|(m, p)| format!("({m},{p})"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let tl_str = match (p05, med, p95) {
            (Some(a), Some(b), Some(c)) => format!("{a:.0}/{b:.0}/{c:.0}"),
            _ => "-/-/-".to_owned(),
        };

        println!(
            "{:<34} | {:>4}/{:<4} | {:>10} | {:>6} | {:>4}/{:<4} | {:>20} | {:>5}/{:<8}",
            task.id,
            a_yield_cnt,
            seeds,
            ar_str,
            a_cons_exh,
            solved_cnt,
            seeds,
            tl_str,
            dr58.sprout_blocked_max_nodes,
            dr58.candidate_list_truncated,
        );

        rows.push(CensusRowSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            regime: task.regime.as_str().to_owned(),
            seeds,
            source_a_id: task.source_a.source_id.clone(),
            source_a_yield_rate: a_rate,
            source_a_yield_count: a_yield_cnt,
            source_a_arities: a_arities,
            source_a_consol_budget_exhausted: a_cons_exh,
            source_b_id: b_id,
            source_b_yield_rate: b_rate,
            source_b_yield_count: b_cnt,
            source_b_arities: b_arities,
            source_b_consol_budget_exhausted: b_cons_exh,
            arm_a_solve_rate: solved_cnt as f64 / seeds as f64,
            arm_a_solved_count: solved_cnt,
            arm_a_t_lock_p05: p05,
            arm_a_t_lock_median: med,
            arm_a_t_lock_p95: p95,
            arm_a_single_epoch_locks: single_epoch_locks,
            dr58_totals: dr58,
            juvenile_ticks_configured: juv,
            w_diag_configured: w_diag,
        });
    }

    let elapsed = t0.elapsed().as_secs_f64();
    let projected_200 = elapsed * (200.0 / seeds as f64);

    let report = CensusReport {
        seed_offset,
        seeds,
        wall_clock_seconds: elapsed,
        projected_200_seed_seconds: projected_200,
        total_sprout_blocked_max_nodes,
        total_certificate_failures,
        source_zero_yield_tasks: source_zero_yield_tasks.clone(),
        rows,
    };

    let out_file = File::create(&out_path).expect("create census JSON");
    serde_json::to_writer_pretty(out_file, &report).expect("write census JSON");

    let trace_file = File::create(&trace_path).expect("create binding trace JSONL");
    let mut writer = BufWriter::new(trace_file);
    for rec in &trace_records {
        serde_json::to_writer(&mut writer, rec).expect("serialize trace record");
        writeln!(writer).expect("newline");
    }
    writer.flush().expect("flush trace");

    println!(
        "\nWall-clock: {elapsed:.2}s (projected 200-seed: {projected_200:.2}s = {:.2}m); SproutBlockedMaxNodes={total_sprout_blocked_max_nodes}; CertificateFailures={total_certificate_failures}; ZeroYieldSources={source_zero_yield_tasks:?}",
        projected_200 / 60.0
    );
    println!("Wrote {} and {}", out_path.display(), trace_path.display());
}

#[test]
fn m4c_comparator_free_grounded_sleep_and_w_obs_retirement() {
    use arkhe::baselines::{PredictorBaseline, TickBudget};
    use arkhe::env::GeneratorConfig;
    use arkhe::structural::{
        ArkheLearner, EconomyConfig, EditableCircuit, ExplorerConfig, GrowthConfig, SleepSchedule,
        run_wake_sleep_episode,
    };
    use arkhe::substrate::{Circuit, Primitive, SignalSink, SignalSource, WireDelayMode};

    let width = Width::new(4).unwrap();
    // Build a 3-channel circuit with 3 identical 4-node (1,1) cones computing y_c(t) = 3 * x_c(t-1) mod 16.
    let mut circ = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    for ch in 0..3u16 {
        let sp1 = circ.add_node(Primitive::Split);
        let sp2 = circ.add_node(Primitive::Split);
        let add1 = circ.add_node(Primitive::Add);
        let add2 = circ.add_node(Primitive::Add);
        circ.connect(
            SignalSource::BoundaryIn(ch),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        circ.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        circ.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn {
                node: add1,
                port: 0,
            },
        );
        circ.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn {
                node: add1,
                port: 1,
            },
        );
        circ.connect(
            SignalSource::NodeOut {
                node: add1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add2,
                port: 0,
            },
        );
        circ.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn {
                node: add2,
                port: 1,
            },
        );
        circ.connect(
            SignalSource::NodeOut {
                node: add2,
                port: 0,
            },
            SignalSink::BoundaryOut(ch),
        );
    }

    let econ_cfg = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        consolidation_enabled: true,
        palette_transfer_enabled: true,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        ..GrowthConfig::default()
    };
    let editable = EditableCircuit::new(circ, econ_cfg).unwrap();
    let mut learner = ArkheLearner::from_editable(editable, growth_cfg, SeedBank::new(1)).unwrap();
    learner.set_prev_observed_frame(&[1, 3, 9]);

    let mut budget = TickBudget::new(u64::MAX);
    let mut state = [1u64, 3, 9];
    for _ in 0..32u64 {
        let _ = learner.predict(&mut budget);
        state = [
            (state[0] * 3) % 16,
            (state[1] * 3) % 16,
            (state[2] * 3) % 16,
        ];
        let _ = learner.observe(&state, &mut budget);
    }

    assert!(learner.editable().economy().comparators().is_empty());
    assert!(!learner.has_scoreable_comparator_for_sleep());
    assert!(learner.has_eligible_consolidation_trigger_for_sleep());

    let _seg = learner.run_sleep_segment(64);
    assert!(
        learner.consolidation_telemetry().promotions_committed >= 1,
        "expected comparator-free grounded sleep promotion, got {:?}",
        learner.consolidation_telemetry()
    );

    let exported = learner.export_verified_axiom_library(Some("test_src"));
    assert_eq!(exported.len(), 1);
    let expected_bits = exported
        .description_bits_with_tax(EconomyConfig::default().split_code_tax)
        .unwrap();
    assert!(expected_bits > 0.0);

    // Transfer onto an unrelated 2-channel periodic task with zero macro calls and verify W_obs
    // retirement fires cleanly inside scheduled sleep consolidation.
    let g0 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![1, 2, 1, 3],
    }
    .build(width)
    .unwrap();
    let g1 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![0, 1, 2, 3],
    }
    .build(width)
    .unwrap();
    let mut env = NoisyEnvironment::new(
        arkhe::env::MultiChannelProductGenerator::new(vec![g0, g1]).unwrap(),
        NoiseModel::None,
        SeedBank::new(9),
    )
    .unwrap();

    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        2,
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
        SeedBank::new(10),
        exported,
    )
    .unwrap();

    let report = run_wake_sleep_episode(&mut target, &mut env, 1_024, 0, u64::MAX);
    assert!(
        report.sleep_telemetry.sleep_segments_executed >= 1,
        "expected grounded comparator-free sleep segment to execute, got {:?}",
        report.sleep_telemetry
    );
    assert_eq!(target.m4c_telemetry().palette_entries_retired, 1);
    assert!((target.m4c_telemetry().palette_bits_reclaimed - expected_bits).abs() < 1e-11);
    assert!(target.editable().axiom_library().is_empty());
}

#[test]
fn t4_source_macro_exports_clean_arities() {
    use arkhe::harness::transfer_runner::run_hoisted_source;
    let tasks = t4_task_registry();
    let mut checked = BTreeSet::new();
    for task in &tasks {
        if task.regime != T4Regime::Clean {
            continue;
        }
        for sub in std::iter::once(&task.source_a).chain(task.source_b.iter()) {
            let key = (sub.source_id.clone(), sub.width.bits());
            if !checked.insert(key.clone()) {
                continue;
            }
            let hoisted = run_hoisted_source(sub, 0);
            println!(
                "SRC {} k={}: promos={}, entries={}",
                sub.source_id,
                sub.width.bits(),
                hoisted.outcome.promotions_committed,
                hoisted.library.entries.len()
            );
            for e in &hoisted.library.entries {
                println!(
                    "  entry {} in={} out={} nodes={:?}",
                    e.def.name,
                    e.def.input_arity,
                    e.def.output_arity,
                    e.def.body.nodes()
                );
            }
            assert!(
                !hoisted.library.is_empty(),
                "source {} k={} exported empty library",
                sub.source_id,
                sub.width.bits()
            );
        }
    }
}
