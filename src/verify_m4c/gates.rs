use super::*;

#[derive(Clone, Copy)]
pub(super) struct EvalSlice<'a> {
    pub(super) tasks: &'a [T4TaskPairSpec],
    pub(super) outcomes_by_task: &'a [Vec<&'a PairedTransferCaseOutcome>],
    pub(super) controls: &'a M4cControlsSummary,
    pub(super) banks: usize,
    pub(super) seeds_per_bank: usize,
    pub(super) enforce_pooled_cp: bool,
}

fn sorted_percentile(vals: &[f64], q: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut copy = vals.to_vec();
    copy.sort_by(f64::total_cmp);
    percentile_sorted(&copy, q)
}

fn evaluate_single_clean_task_rate<F>(
    task: &T4TaskPairSpec,
    episodes: &[&PairedTransferCaseOutcome],
    banks: usize,
    seeds_per_bank: usize,
    target_rate: f64,
    enforce_pooled_cp: bool,
    predicate: F,
) -> (bool, usize, usize, f64)
where
    F: Fn(&PairedTransferCaseOutcome) -> bool,
{
    let mut bank_counts = vec![BankTaskCountMap::new(); banks];
    let mut bank_tails = vec![BankTailMetricMap::new(); banks];
    let mut clean_conj = Vec::with_capacity(banks);
    let mut total_succ = 0usize;
    let mut total_trials = 0usize;

    for b in 0..banks {
        let mut bank_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let idx = b * seeds_per_bank + s_off;
            let ep = episodes[idx];
            let cliff = max_cliff_episode(ep);
            let ok = cliff.sprout_blocked_max_nodes == 0 && predicate(ep);
            let entry = bank_counts[b]
                .entry((task.id.clone(), GateRegime::Clean))
                .or_insert((0, 0));
            entry.1 += 1;
            total_trials += 1;
            if ok {
                entry.0 += 1;
                bank_succ += 1;
                total_succ += 1;
            }
            let tmap = bank_tails[b].entry(task.id.clone()).or_default();
            update_max_finite(
                tmap,
                "sprout_blocked_max_nodes",
                cliff.sprout_blocked_max_nodes as f64,
            );
        }
        clean_conj.push(BankSample::new(bank_succ, seeds_per_bank));
    }

    let count_refs: Vec<&BankTaskCountMap> = bank_counts.iter().collect();
    let tail_refs: Vec<&BankTailMetricMap> = bank_tails.iter().collect();
    let audit = evaluate_stratified_from_bank_maps(
        &count_refs,
        &tail_refs,
        None,
        Some(&clean_conj),
        target_rate,
        0.0,
        enforce_pooled_cp,
    );
    let cp_or_rate = audit.clean.as_ref().map_or(0.0, |c| {
        if enforce_pooled_cp {
            c.pooled_multi_bank.pooled.lower_bound_99
        } else {
            c.pooled_multi_bank.pooled.pooled_rate
        }
    });
    (audit.passed, total_succ, total_trials, cp_or_rate)
}

pub(super) fn evaluate_g4c1(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.1".to_owned());
    let mut universal_invariants_ok = true;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let max_cons = ep.with_source_conservation_err(
                    ep.arm_a
                        .conservation_err
                        .max(ep.arm_b.conservation_err)
                        .max(ep.arm_c.conservation_err),
                );
                let common_seed_disjoint = derive_common_eval_seed(&ep.task_id, ep.seed) != ep.seed;
                let universal_ok = cliff.sprout_blocked_max_nodes == 0
                    && cliff.reserve_mismatch_floored == 0
                    && !ep.arm_a.guardrail_bound
                    && !ep.arm_b.guardrail_bound
                    && !ep.arm_c.guardrail_bound
                    && ep.max_tick_diff == 0
                    && ep.zero_subsidy_contained
                    && ep.transfer_excess_over_max_ab == 0
                    && max_cons.is_finite()
                    && max_cons <= M4C_CONSERVATION_TOL
                    && ep.common_stream_digest_identical
                    && common_seed_disjoint;
                if !universal_ok {
                    universal_invariants_ok = false;
                }
                let functional_pass = universal_ok && ep.hindsight_wake_parity_ok;
                let detail = format!(
                    "dt={}, excess={}, parity={}, cons={:.3e}, digest_ok={}, maxN={}",
                    ep.max_tick_diff,
                    ep.transfer_excess_over_max_ab,
                    ep.hindsight_wake_parity_ok,
                    max_cons,
                    ep.common_stream_digest_identical,
                    cliff.sprout_blocked_max_nodes,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c1_max_tick_diff", ep.max_tick_diff as f64);
                update_max_finite(tmap, "g4c1_max_conservation_err", max_cons);
                update_max_finite(tmap, "g4c1_raw_ratio_c_max", ep.raw_ratio_c);
                update_max_finite(
                    tmap,
                    "g4c1_transfer_excess_over_max_ab_max",
                    ep.transfer_excess_over_max_ab as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let eps = &ctx.outcomes_by_task[t_idx];
        let raw_ratios_c: Vec<f64> = eps.iter().map(|e| e.raw_ratio_c).collect();
        let cum_evals: Vec<f64> = eps
            .iter()
            .map(|e| e.cumulative_source_plus_target_evals as f64)
            .collect();
        let breakevens: Vec<f64> = eps.iter().filter_map(|e| e.breakeven_family_size).collect();
        let finite_cases = breakevens.len();
        let breakeven_median = if finite_cases == 0 {
            -1.0
        } else {
            sorted_percentile(&breakevens, 0.50)
        };
        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert(
            "g4c1_raw_ratio_c_p95".to_owned(),
            sorted_percentile(&raw_ratios_c, 0.95),
        );
        let cum_mean = if cum_evals.is_empty() {
            0.0
        } else {
            cum_evals.iter().sum::<f64>() / (cum_evals.len() as f64)
        };
        map.insert(
            "g4c1_cumulative_source_plus_target_evals_mean".to_owned(),
            cum_mean,
        );
        map.insert(
            "g4c1_breakeven_finite_cases".to_owned(),
            finite_cases as f64,
        );
        map.insert(
            "g4c1_breakeven_family_size_median".to_owned(),
            breakeven_median,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C1_CLEAN_TARGET_RATE,
        G4C1_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let universal_tail_ok = |t: &PerTaskGateResult| {
        let finite_cases = tail_val(t, "g4c1_breakeven_finite_cases");
        let med = tail_val(t, "g4c1_breakeven_family_size_median");
        let sentinel_ok = match (finite_cases, med) {
            (Some(fc), Some(m)) => {
                if fc == 0.0 {
                    m == -1.0
                } else {
                    m > 0.0
                }
            }
            _ => false,
        };
        tail_val(t, "g4c1_max_tick_diff").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c1_max_conservation_err").is_some_and(|v| v <= M4C_CONSERVATION_TOL)
            && tail_val(t, "g4c1_transfer_excess_over_max_ab_max").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c1_raw_ratio_c_max").is_some()
            && tail_val(t, "g4c1_raw_ratio_c_p95").is_some()
            && tail_val(t, "g4c1_cumulative_source_plus_target_evals_mean").is_some()
            && sentinel_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.1:Clean",
        &mut col.failures,
        |t| universal_tail_ok(t) && tail_val(t, "g4c1_raw_ratio_c_max").is_some_and(|v| v <= 1.0),
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.1:Noisy",
        &mut col.failures,
        universal_tail_ok,
    );
    if !universal_invariants_ok {
        col.failures.push(
            "G4C.1: universal equal-compute, isolation, digest, or conservation invariant failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4C.1",
        "DR #62 G4C.1: Equal Compute, Isolation & Conservation (universal 1.0 invariants; Clean=1.0, Noisy>=0.98 hindsight wake parity across 20 T4 tasks)",
        stratified,
        false,
        clean_ok && noisy_ok,
        universal_invariants_ok,
    )
}

pub(super) fn evaluate_g4c2(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.2".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let max_cert_fail = ep
                    .source_a
                    .certificate_failures
                    .max(ep.source_b.as_ref().map_or(0, |sb| sb.certificate_failures))
                    .max(ep.arm_b.cert_failures)
                    .max(ep.arm_c.cert_failures);
                let max_atomic_mis = ep
                    .arm_a
                    .atomic_vs_expanded_mismatches
                    .max(ep.arm_b.atomic_vs_expanded_mismatches)
                    .max(ep.arm_c.atomic_vs_expanded_mismatches);
                let max_dag_viol = ep.arm_b.dag_violations.max(ep.arm_c.dag_violations);
                let max_alias_viol = ep
                    .arm_b
                    .register_aliasing_violations
                    .max(ep.arm_c.register_aliasing_violations);
                let max_stale = ep
                    .arm_b
                    .unretired_stale_macros
                    .max(ep.arm_c.unretired_stale_macros);
                let functional_pass = max_cert_fail == 0
                    && max_atomic_mis == 0
                    && max_dag_viol == 0
                    && max_alias_viol == 0
                    && max_stale == 0;
                let detail = format!(
                    "cert_fail={max_cert_fail}, atom_mis={max_atomic_mis}, dag={max_dag_viol}, alias={max_alias_viol}, stale={max_stale}"
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c2_max_cert_failures", max_cert_fail as f64);
                update_max_finite(tmap, "g4c2_max_atomic_mismatches", max_atomic_mis as f64);
                update_max_finite(tmap, "g4c2_max_dag_violations", max_dag_viol as f64);
                update_max_finite(
                    tmap,
                    "g4c2_max_register_aliasing_violations",
                    max_alias_viol as f64,
                );
                update_max_finite(tmap, "g4c2_max_unretired_stale_macros", max_stale as f64);
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let stratified = col.evaluate_stratified(
        None,
        G4C2_TARGET_RATE,
        G4C2_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4c2_max_cert_failures").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_atomic_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_dag_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_register_aliasing_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4c2_max_unretired_stale_macros").is_some_and(|v| v == 0.0)
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.2:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.2:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let controls_ok = ctx.controls.all_passed;
    if !controls_ok {
        col.failures.push(
            "G4C.2: embedded pilot controls (M4b witness, L2 control, adv_1..6, or DR #61 tamper_1..5) failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4C.2",
        "DR #62 G4C.2: Proof Soundness, Atomic Parity, DAG & Stale-Macro Discipline (1.0/1.0 across 20 T4 tasks + embedded controls)",
        stratified,
        true,
        clean_ok && noisy_ok,
        controls_ok,
    )
}

fn is_g4c3_gated_task(task: &T4TaskPairSpec) -> bool {
    if task.family == T4Family::UnrelatedControl {
        return false;
    }
    match task.regime {
        T4Regime::Clean => !(task.family == T4Family::Level2Composite && task.width.bits() == 1),
        T4Regime::Noisy => task.width.bits() == 2,
    }
}

fn g4c3_scope_classification(task: &T4TaskPairSpec) -> (&'static str, &'static str) {
    if task.family == T4Family::Level2Composite
        && task.width.bits() == 1
        && task.regime == T4Regime::Clean
    {
        (
            "clean_k1_l2_scoped",
            "Option 1 equal-compute envelope boundary at k=1 (4.41M Arm A cap): verified via two_family_composed >= 0.90, target_kt_regret_ca < 0, delta_l_ac > 0",
        )
    } else if task.regime == T4Regime::Noisy && task.width.bits() == 1 {
        (
            "noisy_k1_capacity_floor",
            "k=1 eps=0.05 binary-channel capacity floor H_2(0.05)=0.2864 bits/tick (28.6% capacity; 59.1% across 3-input motifs) precludes positive source B>0 at k=1",
        )
    } else if task.regime == T4Regime::Clean {
        (
            "clean_gated",
            "Gated in G4C.3 Clean stratum (P_target=0.90)",
        )
    } else {
        (
            "noisy_gated",
            "Gated in G4C.3 Noisy k=2 stratum (per-task P_target=0.06, pooled CP99>=0.25)",
        )
    }
}

pub(super) fn evaluate_g4c3(ctx: EvalSlice<'_>) -> (M4cGateReport, Vec<G4c3TaskPublicationRow>) {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.3".to_owned());
    let mut publication = Vec::new();
    let mut k1_clean_l2_idx: Option<usize> = None;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                if task.family == T4Family::Level2Composite
                    && task.width.bits() == 1
                    && task.regime == T4Regime::Clean
                {
                    k1_clean_l2_idx = Some(t_idx);
                }
                if !is_g4c3_gated_task(task) {
                    continue;
                }
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let functional_pass = ep.arm_c.initial_palette_size >= 1
                    && ep.arm_c.m4c.target_wake_macro_calls >= 1
                    && ep.arm_c.locked_at_end
                    && ep.strict_beat_ab;
                let detail = format!(
                    "init_pal={}, calls={}, locked_c={}, beat_ab={}, t_lock=(A:{:?},B:{:?},C:{:?})",
                    ep.arm_c.initial_palette_size,
                    ep.arm_c.m4c.target_wake_macro_calls,
                    ep.arm_c.locked_at_end,
                    ep.strict_beat_ab,
                    ep.arm_a.t_lock,
                    ep.arm_b.t_lock,
                    ep.arm_c.t_lock,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4c3_max_t_lock_c",
                    ep.arm_c.t_lock.unwrap_or(ep.horizon) as f64,
                );
                update_max_finite(
                    tmap,
                    "g4c3_max_t_lock_a",
                    ep.arm_a.t_lock.unwrap_or(ep.horizon) as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        if task.family == T4Family::UnrelatedControl {
            continue;
        }
        let eps = &ctx.outcomes_by_task[t_idx];
        let n = eps.len();
        let src_prom = eps
            .iter()
            .filter(|e| {
                e.source_a.promotions_committed >= 1
                    && e.source_b
                        .as_ref()
                        .is_none_or(|b| b.promotions_committed >= 1)
            })
            .count();
        let sprouted = eps
            .iter()
            .filter(|e| e.arm_c.m4c.macro_sprout_accepted >= 1)
            .count();
        let wake_calls = eps
            .iter()
            .filter(|e| e.arm_c.m4c.target_wake_macro_calls >= 1)
            .count();
        let a_lock = eps.iter().filter(|e| e.arm_a.locked_at_end).count();
        let b_lock = eps.iter().filter(|e| e.arm_b.locked_at_end).count();
        let c_lock = eps.iter().filter(|e| e.arm_c.locked_at_end).count();
        let beat_ab = eps.iter().filter(|e| e.strict_beat_ab).count();
        let two_fam = eps.iter().filter(|e| e.two_family_composed).count();
        let l2_prom = eps.iter().filter(|e| e.level2_promoted).count();

        let sp_ac: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_ac_ticks.map(|v| v as f64))
            .collect();
        let sp_bc: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_bc_ticks.map(|v| v as f64))
            .collect();
        let sp_ac_med = sorted_percentile(&sp_ac, 0.50);
        let sp_ac_p05 = sorted_percentile(&sp_ac, 0.05);
        let sp_bc_med = sorted_percentile(&sp_bc, 0.50);
        let sp_bc_p05 = sorted_percentile(&sp_bc, 0.05);
        let kt_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.target_kt_regret_ca).sum::<f64>() / (n as f64)
        };
        let dl_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.delta_l_ac).sum::<f64>() / (n as f64)
        };

        let (gated_stratum, scope_note) = g4c3_scope_classification(task);
        publication.push(G4c3TaskPublicationRow {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            regime: format!("{:?}", task.regime),
            gated_stratum: gated_stratum.to_owned(),
            scope_note: scope_note.to_owned(),
            seeds_total: n,
            source_promoted_episodes: src_prom,
            target_macro_sprouted_episodes: sprouted,
            target_wake_macro_calls_episodes: wake_calls,
            arm_a_locked_count: a_lock,
            arm_b_locked_count: b_lock,
            arm_c_locked_count: c_lock,
            strict_beat_ab_count: beat_ab,
            strict_beat_ab_rate: if n == 0 {
                0.0
            } else {
                beat_ab as f64 / n as f64
            },
            two_family_composed_episodes: two_fam,
            level2_promoted_episodes: l2_prom,
            speedup_ac_median_ticks: sp_ac_med,
            speedup_bc_median_ticks: sp_bc_med,
            target_kt_regret_ca_mean: kt_mean,
            delta_l_ac_mean: dl_mean,
        });

        if is_g4c3_gated_task(task) {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert("g4c3_source_promoted_episodes".to_owned(), src_prom as f64);
            map.insert(
                "g4c3_target_macro_sprouted_episodes".to_owned(),
                sprouted as f64,
            );
            map.insert("g4c3_beat_ab_episodes".to_owned(), beat_ab as f64);
            map.insert("g4c3_speedup_ac_median_ticks".to_owned(), sp_ac_med);
            map.insert("g4c3_speedup_ac_p05_ticks".to_owned(), sp_ac_p05);
            map.insert("g4c3_speedup_bc_median_ticks".to_owned(), sp_bc_med);
            map.insert("g4c3_speedup_bc_p05_ticks".to_owned(), sp_bc_p05);
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C3_CLEAN_TARGET_RATE,
        G4C3_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4c3_source_promoted_episodes").is_some()
            && tail_val(t, "g4c3_target_macro_sprouted_episodes").is_some()
            && tail_val(t, "g4c3_beat_ab_episodes").is_some()
            && tail_val(t, "g4c3_speedup_ac_median_ticks").is_some()
            && tail_val(t, "g4c3_speedup_ac_p05_ticks").is_some()
            && tail_val(t, "g4c3_speedup_bc_median_ticks").is_some()
            && tail_val(t, "g4c3_speedup_bc_p05_ticks").is_some()
            && tail_val(t, "g4c3_max_t_lock_c").is_some()
            && tail_val(t, "g4c3_max_t_lock_a").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.3:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.3:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let noisy_pooled_metric = stratified.noisy.as_ref().map_or(0.0, |st| {
        if ctx.enforce_pooled_cp {
            st.pooled_multi_bank.pooled.lower_bound_99
        } else {
            st.pooled_multi_bank.pooled.pooled_rate
        }
    });
    let noisy_pooled_ok = noisy_pooled_metric >= G4C3_NOISY_POOLED_CP99_MIN;
    if !noisy_pooled_ok {
        col.failures.push(format!(
            "G4C.3: Noisy k=2 pooled metric {:.4} < {:.4}",
            noisy_pooled_metric, G4C3_NOISY_POOLED_CP99_MIN
        ));
    }

    let k1_clean_ok = if let Some(idx) = k1_clean_l2_idx {
        let (ok, succ, tot, metric) = evaluate_single_clean_task_rate(
            &ctx.tasks[idx],
            &ctx.outcomes_by_task[idx],
            ctx.banks,
            ctx.seeds_per_bank,
            G4C3_K1_CLEAN_L2_TARGET_RATE,
            ctx.enforce_pooled_cp,
            |ep| ep.two_family_composed && ep.target_kt_regret_ca < 0.0 && ep.delta_l_ac > 0.0,
        );
        if !ok {
            col.failures.push(format!(
                "G4C.3: scoped T4:Level2Composite:k1:clean partial-lock/MDL check failed ({succ}/{tot}, metric={metric:.4} < {G4C3_K1_CLEAN_L2_TARGET_RATE})"
            ));
        }
        ok
    } else {
        col.failures
            .push("G4C.3: missing T4:Level2Composite:k1:clean".to_owned());
        false
    };

    let report = col.into_report(
        "G4C.3",
        "DR #62 G4C.3: Spontaneous Cross-Task Transfer Speedup (H8) (Clean M=7>=0.90 + k1:clean L2>=0.90; Noisy k=2 M=4>=0.06 + pooled CP99>=0.25; all 16 related cells published)",
        stratified,
        false,
        clean_ok && noisy_ok,
        noisy_pooled_ok && k1_clean_ok,
    );
    (report, publication)
}

pub(super) fn evaluate_g4c4(ctx: EvalSlice<'_>) -> (M4cGateReport, Vec<G4c4ScopeRow>) {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.4".to_owned());
    let mut scope_ledger = Vec::new();
    let mut k1_clean_l2_idx: Option<usize> = None;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                if task.family != T4Family::Level2Composite {
                    continue;
                }
                if task.width.bits() == 1 && task.regime == T4Regime::Clean {
                    k1_clean_l2_idx = Some(t_idx);
                }
                if task.width.bits() != 2 {
                    continue;
                }
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let functional_pass =
                    ep.two_family_composed && ep.strict_beat_ab && ep.level2_promoted;
                let detail = format!(
                    "fams={}, beat_ab={}, l2_prom={}, depth={}, b_min={:?}",
                    ep.arm_c.active_distinct_source_families,
                    ep.strict_beat_ab,
                    ep.level2_promoted,
                    ep.arm_c.active_max_reuse_depth,
                    ep.arm_c.level2_min_net_savings_bits,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4c4_max_reuse_depth",
                    ep.arm_c.active_max_reuse_depth as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        if task.family != T4Family::Level2Composite {
            continue;
        }
        let eps = &ctx.outcomes_by_task[t_idx];
        let n = eps.len();
        let two_fam = eps.iter().filter(|e| e.two_family_composed).count();
        let l2_prom = eps.iter().filter(|e| e.level2_promoted).count();
        let beat_ab = eps.iter().filter(|e| e.strict_beat_ab).count();
        let max_depth = eps
            .iter()
            .map(|e| e.arm_c.active_max_reuse_depth)
            .max()
            .unwrap_or(0);
        let l2_min_savings = if l2_prom == 0 {
            0.0
        } else {
            eps.iter()
                .filter(|e| e.level2_promoted)
                .filter_map(|e| e.arm_c.level2_min_net_savings_bits)
                .fold(f64::INFINITY, f64::min)
        };
        let sp_ac: Vec<f64> = eps
            .iter()
            .filter_map(|e| e.speedup_ac_ticks.map(|v| v as f64))
            .collect();
        let sp_ac_med = sorted_percentile(&sp_ac, 0.50);
        let kt_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.target_kt_regret_ca).sum::<f64>() / (n as f64)
        };
        let dl_mean = if n == 0 {
            0.0
        } else {
            eps.iter().map(|e| e.delta_l_ac).sum::<f64>() / (n as f64)
        };

        let gated = task.width.bits() == 2;
        let scope_note = match (task.width.bits(), task.regime) {
            (2, T4Regime::Clean) => "Gated Clean Level-2 composition cell (P_target=0.90)",
            (2, T4Regime::Noisy) => "Gated Noisy Level-2 composition cell (P_target=0.10)",
            (1, T4Regime::Clean) => {
                "Scoped k=1 Clean L2 cell: two_family_composed>=0.90 verified; 3rd-port L2 sleep bounded by 4.41M Arm A envelope"
            }
            _ => "Scoped k=1 Noisy L2 cell: H_2(0.05)=0.2864 binary capacity floor",
        };
        scope_ledger.push(G4c4ScopeRow {
            task_id: task.id.clone(),
            width_bits: task.width.bits(),
            regime: format!("{:?}", task.regime),
            gated,
            scope_note: scope_note.to_owned(),
            seeds_total: n,
            two_family_composed_episodes: two_fam,
            level2_promoted_episodes: l2_prom,
            strict_beat_ab_count: beat_ab,
            max_reuse_depth: max_depth,
            level2_min_net_savings_bits: if l2_min_savings.is_finite() {
                l2_min_savings
            } else {
                0.0
            },
            speedup_ac_median_ticks: sp_ac_med,
            target_kt_regret_ca_mean: kt_mean,
            delta_l_ac_mean: dl_mean,
        });

        if gated {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4c4_two_family_composed_episodes".to_owned(),
                two_fam as f64,
            );
            map.insert("g4c4_level2_promoted_episodes".to_owned(), l2_prom as f64);
            map.insert(
                "g4c4_level2_min_net_savings_bits".to_owned(),
                if l2_min_savings.is_finite() {
                    l2_min_savings
                } else {
                    0.0
                },
            );
            map.insert("g4c4_speedup_ac_median_ticks".to_owned(), sp_ac_med);
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C4_CLEAN_TARGET_RATE,
        G4C4_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let tail_pred = |t: &PerTaskGateResult| {
        let l2_prom = tail_val(t, "g4c4_level2_promoted_episodes");
        let l2_b = tail_val(t, "g4c4_level2_min_net_savings_bits");
        let b_ok = match (l2_prom, l2_b) {
            (Some(p), Some(b)) if p > 0.0 => b > 0.0,
            (Some(_), Some(b)) => b == 0.0,
            _ => false,
        };
        tail_val(t, "g4c4_two_family_composed_episodes").is_some()
            && tail_val(t, "g4c4_max_reuse_depth").is_some()
            && tail_val(t, "g4c4_speedup_ac_median_ticks").is_some()
            && b_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.4:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.4:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let k1_clean_ok = if let Some(idx) = k1_clean_l2_idx {
        let (ok, succ, tot, metric) = evaluate_single_clean_task_rate(
            &ctx.tasks[idx],
            &ctx.outcomes_by_task[idx],
            ctx.banks,
            ctx.seeds_per_bank,
            G4C3_K1_CLEAN_L2_TARGET_RATE,
            ctx.enforce_pooled_cp,
            |ep| ep.two_family_composed,
        );
        if !ok {
            col.failures.push(format!(
                "G4C.4: scoped T4:Level2Composite:k1:clean two_family_composed failed ({succ}/{tot}, metric={metric:.4} < {G4C3_K1_CLEAN_L2_TARGET_RATE})"
            ));
        }
        ok
    } else {
        col.failures
            .push("G4C.4: missing T4:Level2Composite:k1:clean".to_owned());
        false
    };

    let report = col.into_report(
        "G4C.4",
        "DR #62 G4C.4: Level-2 Cross-Family Composition (H8, §3.2) (k2 Clean>=0.90, k2 Noisy>=0.10, k1:clean two_family_composed>=0.90; all 4 L2 cells published)",
        stratified,
        false,
        clean_ok && noisy_ok,
        k1_clean_ok,
    );
    (report, scope_ledger)
}

fn retired_if_populated(arm: &TransferArmOutcome) -> bool {
    arm.initial_palette_size == 0 || arm.unrelated_entries_retired
}

pub(super) fn evaluate_g4c5(ctx: EvalSlice<'_>) -> M4cGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4C.5".to_owned());
    let mut universal_nonneg_mdl_ok = true;
    let mut unrelated_k2_noisy_arm_b_retired = 0usize;
    let mut unrelated_k2_noisy_total = 0usize;

    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_episode(ep);
                let nonneg_mdl = ep.arm_a.common_stream_nonneg_mdl
                    && ep.arm_b.common_stream_nonneg_mdl
                    && ep.arm_c.common_stream_nonneg_mdl;
                if !nonneg_mdl {
                    universal_nonneg_mdl_ok = false;
                }
                let is_unrel = task.family == T4Family::UnrelatedControl;
                if is_unrel && task.width.bits() == 2 && task.regime == T4Regime::Noisy {
                    unrelated_k2_noisy_total += 1;
                    if ep.arm_b_unrelated_retired {
                        unrelated_k2_noisy_arm_b_retired += 1;
                    }
                }
                let functional_pass = match task.regime {
                    T4Regime::Clean => {
                        nonneg_mdl
                            && ep.target_kt_regret_ca <= M4C_MDL_ZERO_GUARD
                            && ep.arm_c_t_lock_regression == 0
                            && (!is_unrel
                                || (retired_if_populated(&ep.arm_b)
                                    && retired_if_populated(&ep.arm_c)
                                    && ep.arm_b.initial_palette_size >= 1
                                    && ep.arm_c.initial_palette_size >= 1))
                    }
                    T4Regime::Noisy => {
                        nonneg_mdl
                            && ep.target_kt_regret_ca <= G4C5_NOISY_KT_REGRET_TOL
                            && ep.arm_c_t_lock_regression <= G4C5_NOISY_MAX_LOCK_REGRESSION_TICKS
                            && (!is_unrel
                                || (retired_if_populated(&ep.arm_b)
                                    && retired_if_populated(&ep.arm_c)))
                    }
                };
                let detail = format!(
                    "nonneg={nonneg_mdl}, reg_ca={:.5}, t_reg_c={}, ret_b={}, ret_c={}",
                    ep.target_kt_regret_ca,
                    ep.arm_c_t_lock_regression,
                    ep.arm_b_unrelated_retired,
                    ep.arm_c_unrelated_retired,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    ep,
                    functional_pass,
                    &cliff,
                    total_consol_exhausted(ep),
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4c5_regret_ca_max", ep.target_kt_regret_ca);
                update_max_finite(
                    tmap,
                    "g4c5_unrelated_max_t_lock_regression",
                    ep.arm_b_t_lock_regression.max(ep.arm_c_t_lock_regression) as f64,
                );
                update_max_finite(
                    tmap,
                    "g4c5_final_palette_size_max",
                    ep.arm_b.final_palette_size.max(ep.arm_c.final_palette_size) as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut noisy_regrets = Vec::new();
    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let eps = &ctx.outcomes_by_task[t_idx];
        let regrets: Vec<f64> = eps.iter().map(|e| e.target_kt_regret_ca).collect();
        if task.regime == T4Regime::Noisy {
            noisy_regrets.extend_from_slice(&regrets);
        }
        let deltas: Vec<f64> = eps.iter().map(|e| e.delta_l_ac).collect();
        let b_ret = eps.iter().filter(|e| e.arm_b_unrelated_retired).count();
        let c_ret = eps.iter().filter(|e| e.arm_c_unrelated_retired).count();
        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert(
            "g4c5_regret_ca_p95".to_owned(),
            sorted_percentile(&regrets, 0.95),
        );
        map.insert(
            "g4c5_delta_l_ac_p05".to_owned(),
            sorted_percentile(&deltas, 0.05),
        );
        map.insert("g4c5_arm_b_retired_episodes".to_owned(), b_ret as f64);
        map.insert("g4c5_arm_c_retired_episodes".to_owned(), c_ret as f64);
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4C5_CLEAN_TARGET_RATE,
        G4C5_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );

    let common_tail = |t: &PerTaskGateResult| {
        tail_val(t, "g4c5_regret_ca_max").is_some()
            && tail_val(t, "g4c5_regret_ca_p95").is_some()
            && tail_val(t, "g4c5_delta_l_ac_p05").is_some()
            && tail_val(t, "g4c5_arm_b_retired_episodes").is_some()
            && tail_val(t, "g4c5_arm_c_retired_episodes").is_some()
            && tail_val(t, "g4c5_unrelated_max_t_lock_regression").is_some()
            && tail_val(t, "g4c5_final_palette_size_max").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4C.5:Clean",
        &mut col.failures,
        common_tail,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4C.5:Noisy",
        &mut col.failures,
        common_tail,
    );
    let noisy_stratum_p95 = sorted_percentile(&noisy_regrets, 0.95);
    let noisy_stratum_p95_ok =
        noisy_regrets.is_empty() || noisy_stratum_p95 <= G4C5_NOISY_KT_REGRET_TOL;
    if !noisy_stratum_p95_ok {
        col.failures.push(format!(
            "G4C.5: Noisy stratum g4c5_regret_ca_p95 {noisy_stratum_p95:.5} > {G4C5_NOISY_KT_REGRET_TOL}"
        ));
    }

    let unrel_rate = if unrelated_k2_noisy_total == 0 {
        0.0
    } else {
        unrelated_k2_noisy_arm_b_retired as f64 / unrelated_k2_noisy_total as f64
    };
    let unrel_ok =
        unrelated_k2_noisy_total > 0 && unrel_rate >= G4C5_UNRELATED_K2_NOISY_ARM_B_RETIRE_MIN;
    if !unrel_ok {
        col.failures.push(format!(
            "G4C.5: UnrelatedControl:k2:noisy unconditional Arm B retirement rate {unrelated_k2_noisy_arm_b_retired}/{unrelated_k2_noisy_total} ({unrel_rate:.4}) < {G4C5_UNRELATED_K2_NOISY_ARM_B_RETIRE_MIN}"
        ));
    }
    if !universal_nonneg_mdl_ok {
        col.failures
            .push("G4C.5: universal common_stream_nonneg_mdl invariant failed".to_owned());
    }

    col.into_report(
        "G4C.5",
        "DR #62 G4C.5: Common-Stream Non-Inferiority & Palette Retirement (§4.4) (universal nonneg_mdl=1.0; Clean>=0.93, Noisy>=0.90, Noisy stratum regret_ca_p95<=0.05, UnrelatedControl:k2:noisy Arm B ret>=0.90)",
        stratified,
        false,
        clean_ok && noisy_ok,
        universal_nonneg_mdl_ok && unrel_ok && noisy_stratum_p95_ok,
    )
}
