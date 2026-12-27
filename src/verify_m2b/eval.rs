//! Milestone 2b single-bank and multi-bank verification orchestration.

use super::gates_core::*;
use super::gates_robustness::*;
use super::*;

// ---------------------------------------------------------------------------
// Single-bank & multi-bank verification orchestration
// ---------------------------------------------------------------------------

struct SeedAllGatesResult {
    g1: GateTally,
    g1_max_mdl_err: f64,
    g2: GateTally,
    g3: GateTally,
    g4: G2b4SeedResult,
    g5: G2b5SeedResult,
}

fn evaluate_all_gates_for_seed(seed: u32, horizon: u64, warmup: u64) -> SeedAllGatesResult {
    let (g1, g1_max_mdl_err) = evaluate_g2b1_seed(seed, horizon, warmup);
    let g2 = evaluate_g2b2_seed(seed, horizon, warmup);
    let g3 = evaluate_g2b3_seed(seed, horizon, warmup);
    let g4 = evaluate_g2b4_seed(seed, horizon, warmup);
    let g5 = evaluate_g2b5_seed(seed, horizon, warmup);
    SeedAllGatesResult {
        g1,
        g1_max_mdl_err,
        g2,
        g3,
        g4,
        g5,
    }
}

struct RawBankAggregate {
    seed_offset: u32,
    seeds_tested: u32,
    g1: GateTally,
    g1_max_mdl_err: f64,
    g2: GateTally,
    g3: GateTally,
    g4: GateTally,
    g4_kt_sum: f64,
    g4_h_bayes_class_sum: f64,
    g4_samples: usize,
    g5: GateTally,
    g5_adv_sum: f64,
    g5_pairs: usize,
}

fn run_single_bank_internal(seed_offset: u32, seeds: u32, horizon: u64) -> RawBankAggregate {
    let seeds_tested = seeds.max(1);
    let warmup = DEFAULT_M2B_WARMUP.min(horizon / 2).max(1);
    let n = seeds_tested as usize;
    let num_threads = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(1)
        .min(n)
        .max(1);

    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<SeedAllGatesResult>>> =
        (0..n).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..num_threads {
            let next_ref = &next_idx;
            let slots_ref = &slots;
            s.spawn(move || {
                loop {
                    let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if idx >= n {
                        break;
                    }
                    let seed = seed_offset.saturating_add(idx as u32);
                    let res = evaluate_all_gates_for_seed(seed, horizon, warmup);
                    *slots_ref[idx].lock().expect("slot lock") = Some(res);
                }
            });
        }
    });

    let mut g1 = GateTally::default();
    let mut g1_max_mdl_err = 0.0f64;
    let mut g2 = GateTally::default();
    let mut g3 = GateTally::default();
    let mut g4 = GateTally::default();
    let mut g4_kt_sum = 0.0f64;
    let mut g4_h_bayes_class_sum = 0.0f64;
    let mut g4_samples = 0usize;
    let mut g5 = GateTally::default();
    let mut g5_adv_sum = 0.0f64;
    let mut g5_pairs = 0usize;

    for slot in slots {
        let res = slot
            .into_inner()
            .expect("slot lock")
            .expect("seed result computed");
        g1.merge_seed(res.g1);
        g1_max_mdl_err = g1_max_mdl_err.max(res.g1_max_mdl_err);
        g2.merge_seed(res.g2);
        g3.merge_seed(res.g3);
        g4.merge_seed(res.g4.tally);
        g4_kt_sum += res.g4.kt_sum;
        g4_h_bayes_class_sum += res.g4.h_bayes_class_sum;
        g4_samples += res.g4.sample_count;
        g5.merge_seed(res.g5.tally);
        g5_adv_sum += res.g5.advantage_sum;
        g5_pairs += res.g5.pair_count;
    }

    RawBankAggregate {
        seed_offset,
        seeds_tested,
        g1,
        g1_max_mdl_err,
        g2,
        g3,
        g4,
        g4_kt_sum,
        g4_h_bayes_class_sum,
        g4_samples,
        g5,
        g5_adv_sum,
        g5_pairs,
    }
}

/// Runs Milestone 2b verification gates `G2B.1`–`G2B.5` on a single bank `[seed_offset, seed_offset + seeds)`.
///
/// # Errors
///
/// Returns an error if the seed range overlaps a forbidden holdout range or M2b holdout without `--holdout`.
pub fn run_m2b_verification_suite(
    seed_offset: u32,
    seeds: u32,
    horizon: u64,
    allow_holdout: bool,
) -> Result<M2bVerificationSummary, String> {
    check_milestone_seed_range(
        "verify-m2b",
        u64::from(seed_offset),
        u64::from(seeds.max(1)),
        allow_holdout,
    )?;
    let agg = run_single_bank_internal(seed_offset, seeds, horizon);

    let g4_pooled_abs_diff = if agg.g4_samples == 0 {
        f64::INFINITY
    } else {
        ((agg.g4_kt_sum - agg.g4_h_bayes_class_sum) / (agg.g4_samples as f64)).abs()
    };
    let g4_extra_ok = g4_pooled_abs_diff <= G2B4_KT_DIFF_MAX;

    let g5_pooled_adv = if agg.g5_pairs == 0 {
        f64::NEG_INFINITY
    } else {
        agg.g5_adv_sum / (agg.g5_pairs as f64)
    };
    let g5_extra_ok = g5_pooled_adv >= G2B5_POST_FAULT_KT_ADVANTAGE_MIN;

    let mut events = EventTable::default();
    for tally in [&agg.g1, &agg.g2, &agg.g3, &agg.g4, &agg.g5] {
        events.merge(&tally.events);
    }

    let gates = vec![
        agg.g1.into_report(
            "G2B.1",
            G2B1_TARGET_RATE,
            agg.g1_max_mdl_err <= G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL,
            Some(format!(
                "max_epistemic_mdl_err={:.3e} b/sym",
                agg.g1_max_mdl_err
            )),
        ),
        agg.g2.into_report("G2B.2", G2B2_TARGET_RATE, true, None),
        agg.g3.into_report("G2B.3", G2B3_TARGET_RATE, true, None),
        agg.g4.into_report(
            "G2B.4",
            G2B4_TARGET_RATE,
            g4_extra_ok,
            Some(format!(
                "pooled_|E[KT]-H_bayes_class|={g4_pooled_abs_diff:.5} b/sym"
            )),
        ),
        agg.g5.into_report(
            "G2B.5",
            G2B5_TARGET_RATE,
            g5_extra_ok,
            Some(format!(
                "pooled_post_fault_kt_advantage={g5_pooled_adv:.5} b/sym"
            )),
        ),
    ];

    let mut total_cliff = CliffCountersSummary::default();
    let mut excluded_cases = 0usize;
    for g in &gates {
        total_cliff.accumulate(&g.cliff_counters);
        excluded_cases += g.excluded_cases;
    }
    let all_passed = gates.iter().all(|g| g.passed) && excluded_cases == 0;

    Ok(M2bVerificationSummary {
        provenance: BuildProvenance::current(),
        seed_offset: agg.seed_offset,
        seeds_tested: agg.seeds_tested,
        horizon,
        gates,
        all_passed,
        excluded_cases,
        cliff_counters: total_cliff,
        event_search_table: events,
        g2b1_max_epistemic_mdl_err: agg.g1_max_mdl_err,
        g2b4_pooled_abs_kt_minus_h_bayes_class: g4_pooled_abs_diff,
        g2b5_pooled_post_fault_kt_advantage: g5_pooled_adv,
    })
}

/// Evaluates `banks` consecutive seed banks on Milestone 2b gates `G2B.1`–`G2B.5` using
/// `evaluate_multi_bank_gate` (99% Clopper-Pearson lower bound + Pearson homogeneity).
///
/// # Errors
///
/// Returns an error if `banks == 0` or if the seed range overlaps a forbidden holdout range without permission.
pub fn run_m2b_bank_evaluation(
    seed_offset: u32,
    seeds_per_bank: u32,
    banks: u32,
    horizon: u64,
    allow_holdout: bool,
) -> Result<M2bBankReport, String> {
    if banks == 0 {
        return Err("banks count must be >= 1".to_owned());
    }
    let seeds_per_bank = seeds_per_bank.max(1);
    let total_seeds = seeds_per_bank.saturating_mul(banks);
    check_milestone_seed_range(
        "verify-m2b",
        u64::from(seed_offset),
        u64::from(total_seeds.max(1)),
        allow_holdout,
    )?;

    let mut bank_aggs = Vec::with_capacity(banks as usize);
    for b in 0..banks {
        let bank_offset = seed_offset.saturating_add(b.saturating_mul(seeds_per_bank));
        bank_aggs.push(run_single_bank_internal(
            bank_offset,
            seeds_per_bank,
            horizon,
        ));
    }

    let mut g1_samples = Vec::with_capacity(banks as usize);
    let mut g2_samples = Vec::with_capacity(banks as usize);
    let mut g3_samples = Vec::with_capacity(banks as usize);
    let mut g4_samples = Vec::with_capacity(banks as usize);
    let mut g5_samples = Vec::with_capacity(banks as usize);

    let mut g_excl = [0usize; 5];
    let mut g_failures: [Vec<String>; 5] = Default::default();
    let mut g_bank_counts: [Vec<BankTaskCountMap>; 5] = Default::default();
    let mut g_bank_tails: [Vec<BankTailMetricMap>; 5] = Default::default();
    let mut g_clean_conj_banks: [Vec<BankSample>; 5] = Default::default();
    let mut total_cliff = CliffCountersSummary::default();
    let mut events = EventTable::default();

    let mut max_mdl_err = 0.0f64;
    let mut g4_kt_sum = 0.0f64;
    let mut g4_h_sum = 0.0f64;
    let mut g4_count = 0usize;
    let mut g5_adv_sum = 0.0f64;
    let mut g5_pairs = 0usize;

    for (b_idx, agg) in bank_aggs.into_iter().enumerate() {
        max_mdl_err = max_mdl_err.max(agg.g1_max_mdl_err);
        g4_kt_sum += agg.g4_kt_sum;
        g4_h_sum += agg.g4_h_bayes_class_sum;
        g4_count += agg.g4_samples;
        g5_adv_sum += agg.g5_adv_sum;
        g5_pairs += agg.g5_pairs;

        g1_samples.push(agg.g1.bank_sample());
        g2_samples.push(agg.g2.bank_sample());
        g3_samples.push(agg.g3.bank_sample());
        g4_samples.push(agg.g4.bank_sample());
        g5_samples.push(agg.g5.bank_sample());

        let seed_offset = agg.seed_offset;
        let tallies = [agg.g1, agg.g2, agg.g3, agg.g4, agg.g5];
        for (gi, tally) in tallies.into_iter().enumerate() {
            g_excl[gi] += tally.excluded_cases;
            total_cliff.accumulate(&tally.cliff_counters);
            events.merge(&tally.events);
            if let Some(cb) = tally.clean_seed_bank() {
                g_clean_conj_banks[gi].extend(cb);
            }
            g_bank_counts[gi].push(tally.task_counts);
            g_bank_tails[gi].push(tally.task_tails);
            for f in tally.failures {
                if g_failures[gi].len() < 32 {
                    g_failures[gi].push(format!("bank {b_idx} (offset {seed_offset}): {f}"));
                }
            }
        }
    }

    let g4_pooled_abs_diff = if g4_count == 0 {
        f64::INFINITY
    } else {
        ((g4_kt_sum - g4_h_sum) / (g4_count as f64)).abs()
    };
    let g5_pooled_adv = if g5_pairs == 0 {
        f64::NEG_INFINITY
    } else {
        g5_adv_sum / (g5_pairs as f64)
    };

    let mb1 = evaluate_multi_bank_gate(&g1_samples, G2B1_TARGET_RATE);
    let mb2 = evaluate_multi_bank_gate(&g2_samples, G2B2_TARGET_RATE);
    let mb3 = evaluate_multi_bank_gate(&g3_samples, G2B3_TARGET_RATE);
    let mb4 = evaluate_multi_bank_gate(&g4_samples, G2B4_TARGET_RATE);
    let mb5 = evaluate_multi_bank_gate(&g5_samples, G2B5_TARGET_RATE);

    let targets = [
        G2B1_TARGET_RATE,
        G2B2_TARGET_RATE,
        G2B3_TARGET_RATE,
        G2B4_TARGET_RATE,
        G2B5_TARGET_RATE,
    ];
    let mut strat: [Option<StratifiedGateAudit>; 5] = Default::default();
    for gi in 0..5 {
        let count_refs: Vec<&_> = g_bank_counts[gi].iter().collect();
        let tail_refs: Vec<&_> = g_bank_tails[gi].iter().collect();
        let conj_opt =
            (!g_clean_conj_banks[gi].is_empty()).then_some(g_clean_conj_banks[gi].as_slice());
        strat[gi] = Some(evaluate_stratified_from_bank_maps(
            &count_refs,
            &tail_refs,
            None,
            conj_opt,
            targets[gi],
            targets[gi],
            true,
        ));
    }
    let s1 = strat[0].take().expect("strat 1");
    let s2 = strat[1].take().expect("strat 2");
    let s3 = strat[2].take().expect("strat 3");
    let s4 = strat[3].take().expect("strat 4");
    let s5 = strat[4].take().expect("strat 5");

    let g1_extra_ok = max_mdl_err <= G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL;
    let g4_extra_ok = g4_pooled_abs_diff <= G2B4_KT_DIFF_MAX;
    let g5_extra_ok = g5_pooled_adv >= G2B5_POST_FAULT_KT_ADVANTAGE_MIN;

    let gates = vec![
        M2bBankGateReport {
            gate: "G2B.1".to_owned(),
            passed: mb1.passed && s1.passed && g_excl[0] == 0 && g1_extra_ok,
            excluded_cases: g_excl[0],
            multi_bank: mb1,
            pooled_metric_name: Some("max_epistemic_mdl_err_b_per_sym".to_owned()),
            pooled_metric_value: Some(max_mdl_err),
            pooled_metric_passed: g1_extra_ok,
            failures: std::mem::take(&mut g_failures[0]),
            stratified: s1,
        },
        M2bBankGateReport {
            gate: "G2B.2".to_owned(),
            passed: mb2.passed && s2.passed && g_excl[1] == 0,
            excluded_cases: g_excl[1],
            multi_bank: mb2,
            pooled_metric_name: None,
            pooled_metric_value: None,
            pooled_metric_passed: true,
            failures: std::mem::take(&mut g_failures[1]),
            stratified: s2,
        },
        M2bBankGateReport {
            gate: "G2B.3".to_owned(),
            passed: mb3.passed && s3.passed && g_excl[2] == 0,
            excluded_cases: g_excl[2],
            multi_bank: mb3,
            pooled_metric_name: None,
            pooled_metric_value: None,
            pooled_metric_passed: true,
            failures: std::mem::take(&mut g_failures[2]),
            stratified: s3,
        },
        M2bBankGateReport {
            gate: "G2B.4".to_owned(),
            passed: mb4.passed && s4.passed && g_excl[3] == 0 && g4_extra_ok,
            excluded_cases: g_excl[3],
            multi_bank: mb4,
            pooled_metric_name: Some("pooled_abs_kt_minus_h_bayes_class_b_per_sym".to_owned()),
            pooled_metric_value: Some(g4_pooled_abs_diff),
            pooled_metric_passed: g4_extra_ok,
            failures: std::mem::take(&mut g_failures[3]),
            stratified: s4,
        },
        M2bBankGateReport {
            gate: "G2B.5".to_owned(),
            passed: mb5.passed && s5.passed && g_excl[4] == 0 && g5_extra_ok,
            excluded_cases: g_excl[4],
            multi_bank: mb5,
            pooled_metric_name: Some("pooled_post_fault_kt_advantage_b_per_sym".to_owned()),
            pooled_metric_value: Some(g5_pooled_adv),
            pooled_metric_passed: g5_extra_ok,
            failures: std::mem::take(&mut g_failures[4]),
            stratified: s5,
        },
    ];

    let excluded_cases: usize = g_excl.into_iter().sum();
    let all_passed = gates.iter().all(|g| g.passed) && excluded_cases == 0;

    Ok(M2bBankReport {
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_per_bank,
        banks,
        horizon,
        gates,
        all_passed,
        excluded_cases,
        cliff_counters: total_cliff,
        event_search_table: events,
        g2b1_max_epistemic_mdl_err: max_mdl_err,
        g2b4_pooled_abs_kt_minus_h_bayes_class: g4_pooled_abs_diff,
        g2b5_pooled_post_fault_kt_advantage: g5_pooled_adv,
    })
}
