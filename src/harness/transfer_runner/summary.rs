use super::*;

/// Finite per-(task, k, regime) summary covering all Plan §4.1–§4.2 metrics and Option D tails.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T4TaskCharSummary {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seeds: usize,
    pub excluded_cases: usize,
    pub g4c1_pass_count: usize,
    pub hindsight_wake_parity_count: usize,
    pub g4c2_pass_count: usize,
    pub source_promoted_episodes: usize,
    pub target_macro_sprouted_episodes: usize,
    pub target_wake_macro_calls_episodes: usize,
    pub arm_a_locked_count: usize,
    pub arm_b_locked_count: usize,
    pub arm_c_locked_count: usize,
    pub strict_beat_ab_count: usize,
    pub two_family_composed_episodes: usize,
    pub level2_promoted_episodes: usize,
    pub arm_b_unrelated_retired_count: usize,
    pub arm_c_unrelated_retired_count: usize,
    pub tail_metrics: BTreeMap<String, f64>,
    pub dr58_totals: CliffCountersSummary,
    pub total_consolidation_budget_exhausted: u64,
}

fn finish_dist_stats(vals: &mut [f64]) -> (f64, f64, f64, f64, f64) {
    if vals.is_empty() {
        return (0.0, 0.0, 0.0, 0.0, 0.0);
    }
    vals.sort_by(f64::total_cmp);
    let mean = vals.iter().sum::<f64>() / vals.len() as f64;
    let p05 = percentile_sorted(vals, 0.05);
    let med = percentile_sorted(vals, 0.50);
    let p95 = percentile_sorted(vals, 0.95);
    let max = *vals.last().unwrap_or(&0.0);
    (mean, p05, med, p95, max)
}

/// Builds per-task Plan §4.1–§4.2 summaries and `scripts/binding_attribution.py` trace records.
#[must_use]
pub fn summarize_and_trace(
    suite: &'static str,
    outcomes: &[PairedTransferCaseOutcome],
) -> (Vec<T4TaskCharSummary>, Vec<BindingTraceRecord>) {
    let tasks = t4_task_registry();
    let mut by_task: BTreeMap<&str, Vec<&PairedTransferCaseOutcome>> = BTreeMap::new();
    for o in outcomes {
        by_task.entry(o.task_id.as_str()).or_default().push(o);
    }

    let mut summaries = Vec::with_capacity(tasks.len());
    let mut traces = Vec::with_capacity(outcomes.len() * 3);

    for task in &tasks {
        let Some(cases) = by_task.get(task.id.as_str()) else {
            continue;
        };
        let n = cases.len();
        let mut tail = BTreeMap::new();
        let mut dr58 = CliffCountersSummary::default();
        let mut excluded_cases = 0usize;
        let mut g4c1_pass_count = 0usize;
        let mut hindsight_wake_parity_count = 0usize;
        let mut g4c2_pass_count = 0usize;
        let mut source_promoted_episodes = 0usize;
        let mut target_macro_sprouted_episodes = 0usize;
        let mut target_wake_macro_calls_episodes = 0usize;
        let mut arm_a_locked_count = 0usize;
        let mut arm_b_locked_count = 0usize;
        let mut arm_c_locked_count = 0usize;
        let mut strict_beat_ab_count = 0usize;
        let mut two_family_composed_episodes = 0usize;
        let mut level2_promoted_episodes = 0usize;
        let mut arm_b_unrelated_retired_count = 0usize;
        let mut arm_c_unrelated_retired_count = 0usize;
        let mut total_consol_exhausted = 0u64;

        let mut raw_ratios_c = Vec::new();
        let mut cum_evals = Vec::new();
        let mut breakevens = Vec::new();
        let mut speedups_ac = Vec::new();
        let mut speedups_bc = Vec::new();
        let mut regrets_ca = Vec::new();
        let mut deltas_l_ac = Vec::new();

        for ep in cases {
            let max_sprout_blocked = ep
                .arm_a
                .cliff
                .sprout_blocked_max_nodes
                .max(ep.arm_b.cliff.sprout_blocked_max_nodes)
                .max(ep.arm_c.cliff.sprout_blocked_max_nodes);
            let max_floored = ep
                .arm_a
                .cliff
                .reserve_mismatch_floored
                .max(ep.arm_b.cliff.reserve_mismatch_floored)
                .max(ep.arm_c.cliff.reserve_mismatch_floored);
            let max_cons_err = ep.with_source_conservation_err(
                ep.arm_a
                    .conservation_err
                    .max(ep.arm_b.conservation_err)
                    .max(ep.arm_c.conservation_err),
            );
            let excluded = max_sprout_blocked > 0 || max_floored > 0;
            if excluded {
                excluded_cases += 1;
            }

            let g4c1_ok = !excluded
                && ep.max_tick_diff == 0
                && ep.zero_subsidy_contained
                && max_cons_err.is_finite()
                && max_cons_err <= M4C_CONSERVATION_TOL
                && ep.common_stream_digest_identical
                && (ep.regime != T4Regime::Clean || ep.hindsight_wake_parity_ok);
            if g4c1_ok {
                g4c1_pass_count += 1;
            }
            if ep.hindsight_wake_parity_ok {
                hindsight_wake_parity_count += 1;
            }

            let max_cert_fail = ep
                .source_a
                .certificate_failures
                .max(ep.source_b.as_ref().map_or(0, |b| b.certificate_failures))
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
            let g4c2_ok = max_cert_fail == 0
                && max_atomic_mis == 0
                && max_dag_viol == 0
                && max_alias_viol == 0
                && max_stale == 0;
            if g4c2_ok {
                g4c2_pass_count += 1;
            }

            let src_ok = ep.source_a.promotions_committed >= 1
                && ep
                    .source_b
                    .as_ref()
                    .is_none_or(|b| b.promotions_committed >= 1);
            if src_ok {
                source_promoted_episodes += 1;
            }
            if ep.arm_c.m4c.macro_sprout_accepted >= 1 {
                target_macro_sprouted_episodes += 1;
            }
            if ep.arm_c.m4c.target_wake_macro_calls >= 1 {
                target_wake_macro_calls_episodes += 1;
            }
            if ep.arm_a.locked_at_end {
                arm_a_locked_count += 1;
            }
            if ep.arm_b.locked_at_end {
                arm_b_locked_count += 1;
            }
            if ep.arm_c.locked_at_end {
                arm_c_locked_count += 1;
            }
            if ep.strict_beat_ab {
                strict_beat_ab_count += 1;
            }
            if ep.two_family_composed {
                two_family_composed_episodes += 1;
            }
            if ep.level2_promoted {
                level2_promoted_episodes += 1;
            }
            if ep.arm_b_unrelated_retired {
                arm_b_unrelated_retired_count += 1;
            }
            if ep.arm_c_unrelated_retired {
                arm_c_unrelated_retired_count += 1;
            }

            dr58.accumulate(&ep.arm_a.cliff);
            dr58.accumulate(&ep.arm_b.cliff);
            dr58.accumulate(&ep.arm_c.cliff);
            total_consol_exhausted = total_consol_exhausted
                .saturating_add(ep.source_a.consolidation_budget_exhausted)
                .saturating_add(
                    ep.source_b
                        .as_ref()
                        .map_or(0, |b| b.consolidation_budget_exhausted),
                )
                .saturating_add(ep.arm_b.consolidation_budget_exhausted)
                .saturating_add(ep.arm_c.consolidation_budget_exhausted);

            raw_ratios_c.push(ep.raw_ratio_c);
            cum_evals.push(ep.cumulative_source_plus_target_evals as f64);
            if let Some(m_star) = ep.breakeven_family_size {
                breakevens.push(m_star);
            }
            if let Some(sp) = ep.speedup_ac_ticks {
                speedups_ac.push(sp as f64);
            }
            if let Some(sp) = ep.speedup_bc_ticks {
                speedups_bc.push(sp as f64);
            }
            regrets_ca.push(ep.target_kt_regret_ca);
            deltas_l_ac.push(ep.delta_l_ac);

            update_max_finite(
                &mut tail,
                "sprout_blocked_max_nodes",
                max_sprout_blocked as f64,
            );
            update_max_finite(&mut tail, "g4c1_max_tick_diff", ep.max_tick_diff as f64);
            update_max_finite(&mut tail, "g4c1_max_conservation_err", max_cons_err);
            update_max_finite(
                &mut tail,
                "g4c1_transfer_excess_over_max_ab_max",
                ep.transfer_excess_over_max_ab as f64,
            );
            update_max_finite(&mut tail, "g4c2_max_cert_failures", max_cert_fail as f64);
            update_max_finite(
                &mut tail,
                "g4c2_max_atomic_mismatches",
                max_atomic_mis as f64,
            );
            update_max_finite(&mut tail, "g4c2_max_dag_violations", max_dag_viol as f64);
            update_max_finite(
                &mut tail,
                "g4c2_max_register_aliasing_violations",
                max_alias_viol as f64,
            );
            update_max_finite(
                &mut tail,
                "g4c2_max_unretired_stale_macros",
                max_stale as f64,
            );
            if let Some(ta) = ep.arm_a.t_lock {
                update_max_finite(&mut tail, "g4c3_max_t_lock_a", ta as f64);
            }
            if let Some(tc) = ep.arm_c.t_lock {
                update_max_finite(&mut tail, "g4c3_max_t_lock_c", tc as f64);
            }
            update_max_finite(
                &mut tail,
                "g4c4_max_reuse_depth",
                ep.arm_c.active_max_reuse_depth as f64,
            );
            if let Some(b_min) = ep.arm_c.level2_min_net_savings_bits {
                update_min_finite(&mut tail, "g4c4_level2_min_net_savings_bits", b_min);
            }
            let max_reg = ep.arm_b_t_lock_regression.max(ep.arm_c_t_lock_regression);
            update_max_finite(
                &mut tail,
                "g4c5_unrelated_max_t_lock_regression",
                max_reg as f64,
            );
            let max_pal = ep.arm_b.final_palette_size.max(ep.arm_c.final_palette_size);
            update_max_finite(&mut tail, "g4c5_final_palette_size_max", max_pal as f64);

            // Emit per-arm binding trace records for `scripts/binding_attribution.py`.
            for (arm_name, arm, solved) in [
                ("arm_a", &ep.arm_a, ep.arm_a.locked_at_end),
                ("arm_b", &ep.arm_b, ep.arm_b.locked_at_end),
                ("arm_c", &ep.arm_c, ep.arm_c.locked_at_end),
            ] {
                let outcome = if arm.cliff.sprout_blocked_max_nodes > 0 {
                    "excluded"
                } else if solved {
                    "pass"
                } else {
                    "fail"
                };
                traces.push(BindingTraceRecord {
                    suite,
                    gate: arm_name.to_owned(),
                    task: ep.task_id.clone(),
                    regime: Some(ep.regime.to_gate_regime()),
                    seed: Some(ep.seed),
                    arm: Some(arm_name.to_owned()),
                    outcome,
                    solved,
                    counters: BindingCounters::from_cliff(
                        &arm.cliff,
                        Some(arm.consolidation_budget_exhausted),
                    ),
                    arms: Vec::new(),
                });
            }
        }

        let (_, _, _, rc_p95, rc_max) = finish_dist_stats(&mut raw_ratios_c);
        let (cum_mean, _, _, _, _) = finish_dist_stats(&mut cum_evals);
        let (_, _, be_med, _, _) = finish_dist_stats(&mut breakevens);
        let (_, ac_p05, ac_med, _, _) = finish_dist_stats(&mut speedups_ac);
        let (_, bc_p05, bc_med, _, _) = finish_dist_stats(&mut speedups_bc);
        let (_, _, _, reg_p95, reg_max) = finish_dist_stats(&mut regrets_ca);
        let (_, dl_p05, _, _, _) = finish_dist_stats(&mut deltas_l_ac);

        tail.insert("g4c1_raw_ratio_c_max".to_owned(), rc_max);
        tail.insert("g4c1_raw_ratio_c_p95".to_owned(), rc_p95);
        tail.insert(
            "g4c1_cumulative_source_plus_target_evals_mean".to_owned(),
            cum_mean,
        );
        tail.insert("g4c1_breakeven_family_size_median".to_owned(), be_med);
        tail.insert(
            "g4c3_source_promoted_episodes".to_owned(),
            source_promoted_episodes as f64,
        );
        tail.insert(
            "g4c3_target_macro_sprouted_episodes".to_owned(),
            target_macro_sprouted_episodes as f64,
        );
        tail.insert("g4c3_speedup_ac_median_ticks".to_owned(), ac_med);
        tail.insert("g4c3_speedup_ac_p05_ticks".to_owned(), ac_p05);
        tail.insert("g4c3_speedup_bc_median_ticks".to_owned(), bc_med);
        tail.insert("g4c3_speedup_bc_p05_ticks".to_owned(), bc_p05);
        tail.entry("g4c3_max_t_lock_a".to_owned()).or_insert(0.0);
        tail.entry("g4c3_max_t_lock_c".to_owned()).or_insert(0.0);
        tail.insert(
            "g4c4_two_family_composed_episodes".to_owned(),
            two_family_composed_episodes as f64,
        );
        tail.insert(
            "g4c4_level2_promoted_episodes".to_owned(),
            level2_promoted_episodes as f64,
        );
        tail.entry("g4c4_level2_min_net_savings_bits".to_owned())
            .or_insert(0.0);
        tail.insert("g4c5_regret_ca_max".to_owned(), reg_max);
        tail.insert("g4c5_regret_ca_p95".to_owned(), reg_p95);
        tail.insert("g4c5_delta_l_ac_p05".to_owned(), dl_p05);
        let unrel_retire_rate = if task.family == T4Family::UnrelatedControl {
            arm_c_unrelated_retired_count as f64 / n.max(1) as f64
        } else {
            arm_b_unrelated_retired_count as f64 / n.max(1) as f64
        };
        tail.insert(
            "g4c5_unrelated_retirement_rate".to_owned(),
            unrel_retire_rate,
        );

        debug_assert!(tail.values().all(|v| v.is_finite()));

        summaries.push(T4TaskCharSummary {
            task_id: task.id.clone(),
            family: task.family.as_str().to_owned(),
            width_bits: task.width.bits(),
            regime: task.regime,
            seeds: n,
            excluded_cases,
            g4c1_pass_count,
            hindsight_wake_parity_count,
            g4c2_pass_count,
            source_promoted_episodes,
            target_macro_sprouted_episodes,
            target_wake_macro_calls_episodes,
            arm_a_locked_count,
            arm_b_locked_count,
            arm_c_locked_count,
            strict_beat_ab_count,
            two_family_composed_episodes,
            level2_promoted_episodes,
            arm_b_unrelated_retired_count,
            arm_c_unrelated_retired_count,
            tail_metrics: tail,
            dr58_totals: dr58,
            total_consolidation_budget_exhausted: total_consol_exhausted,
        });
    }

    let _ = GateRegime::Clean;
    (summaries, traces)
}
