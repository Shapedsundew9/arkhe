use super::*;

#[derive(Clone, Copy)]
pub(super) struct EvalSlice<'a> {
    pub(super) tasks: &'a [M4aTaskSpec],
    pub(super) outcomes_by_task: &'a [Vec<PairedEpisodeOutcome>],
    pub(super) task_rows: &'a [TaskExploreSummary],
    pub(super) controls: &'a ControlsOutsideSpSummary,
    pub(super) banks: usize,
    pub(super) seeds_per_bank: usize,
    pub(super) seed_offset: u64,
    pub(super) enforce_pooled_cp: bool,
}

pub(super) fn evaluate_g4b1(ctx: EvalSlice<'_>) -> M4bGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4B.1".to_owned());
    let mut universal_construction_ok = true;
    let mut raw_overrun_counts = vec![0usize; ctx.tasks.len()];
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let max_cons =
                    ep.a.conservation_err
                        .max(ep.b.conservation_err)
                        .max(ep.c.conservation_err);
                let max_ab_raw = ep.a.raw_total_node_evals.max(ep.b.raw_total_node_evals);
                let consolidation_excess_over_max_ab =
                    ep.c.raw_total_node_evals.saturating_sub(max_ab_raw);
                let consolidation_contained = ep.c.raw_total_node_evals <= max_ab_raw;
                let b_raw_le_a = ep.b.raw_total_node_evals <= ep.a.raw_total_node_evals;
                let c_raw_le_a = ep.c.raw_total_node_evals <= ep.a.raw_total_node_evals;
                let construction_ok = ep.max_tick_diff == 0
                    && consolidation_contained
                    && ep.raw_ratio_b.is_finite()
                    && ep.raw_ratio_c.is_finite()
                    && ep.i2_ok
                    && ep.b.i6_ok
                    && ep.c.i6_ok
                    && ep.b.i7_ok
                    && ep.c.i7_ok
                    && max_cons.is_finite()
                    && max_cons <= G4B1_MAX_CONSERVATION_ERR
                    && cliff.reserve_mismatch_floored == 0
                    && !ep.a.guardrail_bound
                    && !ep.b.guardrail_bound
                    && !ep.c.guardrail_bound;
                if !construction_ok {
                    universal_construction_ok = false;
                }
                let wake_envelope_parity_ok = b_raw_le_a
                    && c_raw_le_a
                    && ep.raw_eval_diff_c <= 0
                    && ep.raw_ratio_b <= 1.0
                    && ep.raw_ratio_c <= 1.0;
                if !wake_envelope_parity_ok {
                    raw_overrun_counts[t_idx] += 1;
                }
                let functional_pass = construction_ok && wake_envelope_parity_ok;
                let detail = format!(
                    "dt={}, raw_b={:.6}, raw_c={:.6}, diff_c={}, consol_excess={}, i2={}, i6={}/{}, i7={}/{}, i4={:.3e}, floored={}",
                    ep.max_tick_diff,
                    ep.raw_ratio_b,
                    ep.raw_ratio_c,
                    ep.raw_eval_diff_c,
                    consolidation_excess_over_max_ab,
                    ep.i2_ok,
                    ep.b.i6_ok,
                    ep.c.i6_ok,
                    ep.b.i7_ok,
                    ep.c.i7_ok,
                    max_cons,
                    cliff.reserve_mismatch_floored,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g4b1_max_tick_diff", ep.max_tick_diff as f64);
                update_max_finite(
                    tmap,
                    "g4b1_consolidation_excess_over_max_ab_max",
                    consolidation_excess_over_max_ab as f64,
                );
                update_min_finite(tmap, "min_g4b1_raw_ratio_b", ep.raw_ratio_b);
                update_max_finite(tmap, "g4b1_raw_ratio_b_max", ep.raw_ratio_b);
                update_min_finite(tmap, "min_g4b1_raw_ratio_c", ep.raw_ratio_c);
                update_max_finite(tmap, "g4b1_raw_ratio_c_max", ep.raw_ratio_c);
                update_max_finite(tmap, "g4b1_hist_ratio_b_max", ep.hist_ratio_b);
                update_max_finite(tmap, "g4b1_hist_ratio_c_max", ep.hist_ratio_c);
                update_max_finite(tmap, "g4b1_raw_eval_diff_c_max", ep.raw_eval_diff_c as f64);
                update_max_finite(tmap, "g4b1_max_conservation_err", max_cons);
                update_max_finite(
                    tmap,
                    "g4b1_max_reserve_mismatch_floored",
                    cliff.reserve_mismatch_floored as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i2_violations",
                    f64::from(u8::from(!ep.i2_ok)),
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i6_violations",
                    f64::from(u8::from(!ep.b.i6_ok || !ep.c.i6_ok)),
                );
                update_max_finite(
                    tmap,
                    "g4b1_max_i7_violations",
                    f64::from(u8::from(!ep.b.i7_ok || !ep.c.i7_ok)),
                );
                update_max_finite(tmap, "g4b1_max_facts_forgone_c", ep.c.facts_forgone as f64);
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for (t_idx, row) in ctx.task_rows.iter().enumerate() {
        let g1 = &row.g4b1;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert("g4b1_raw_ratio_c_p95".to_owned(), g1.raw_ratio_c.p95);
        map.insert(
            "g4b1_raw_overrun_episodes".to_owned(),
            raw_overrun_counts[t_idx] as f64,
        );
        map.insert(
            "wake_total_node_evals_mean".to_owned(),
            g1.wake_total_node_evals_mean,
        );
        map.insert(
            "arm_c_raw_total_node_evals_mean".to_owned(),
            g1.arm_c_raw_total_node_evals_mean,
        );
        map.insert(
            "arm_c_live_step_evals_mean".to_owned(),
            g1.arm_c_live_step_evals_mean,
        );
        map.insert(
            "arm_c_replay_evals_mean".to_owned(),
            g1.arm_c_replay_evals_mean,
        );
        map.insert(
            "arm_c_sensitivity_evals_mean".to_owned(),
            g1.arm_c_sensitivity_evals_mean,
        );
        map.insert(
            "arm_c_consolidation_evals_mean".to_owned(),
            g1.arm_c_consolidation_evals_mean,
        );
        map.insert(
            "arm_c_consolidation_evals_p95".to_owned(),
            g1.arm_c_consolidation_evals_p95,
        );
        map.insert(
            "arm_c_consolidation_evals_max".to_owned(),
            g1.arm_c_consolidation_evals_max as f64,
        );
        map.insert(
            "consolidation_budget_exhausted_episodes".to_owned(),
            g1.consolidation_budget_exhausted_episodes as f64,
        );
        map.insert(
            "g4b1_p95_facts_forgone_b".to_owned(),
            g1.p95_facts_forgone_b,
        );
        map.insert(
            "g4b1_p95_facts_forgone_c".to_owned(),
            g1.p95_facts_forgone_c,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B1_CLEAN_TARGET_RATE,
        G4B1_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let universal_tail_ok = |t: &PerTaskGateResult| {
        tail_val(t, "g4b1_max_tick_diff").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_consolidation_excess_over_max_ab_max").is_some_and(|v| v <= 0.0)
            && tail_val(t, "g4b1_max_conservation_err")
                .is_some_and(|v| v <= G4B1_MAX_CONSERVATION_ERR)
            && tail_val(t, "g4b1_max_reserve_mismatch_floored").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i2_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i6_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_max_i7_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b1_p95_facts_forgone_c").is_some()
            && tail_val(t, "wake_total_node_evals_mean").is_some()
            && tail_val(t, "arm_c_raw_total_node_evals_mean").is_some()
            && tail_val(t, "g4b1_raw_ratio_b_max").is_some()
            && tail_val(t, "g4b1_raw_ratio_c_max").is_some()
            && tail_val(t, "g4b1_raw_eval_diff_c_max").is_some()
            && tail_val(t, "g4b1_raw_overrun_episodes").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.1:Clean",
        &mut col.failures,
        |t| {
            universal_tail_ok(t)
                && tail_val(t, "g4b1_raw_ratio_b_max").is_some_and(|v| v <= 1.0)
                && tail_val(t, "g4b1_raw_ratio_c_max").is_some_and(|v| v <= 1.0)
                && tail_val(t, "g4b1_raw_eval_diff_c_max").is_some_and(|v| v <= 0.0)
                && tail_val(t, "g4b1_raw_overrun_episodes").is_some_and(|v| v == 0.0)
        },
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.1:Noisy",
        &mut col.failures,
        |t| universal_tail_ok(t) && tail_val(t, "g4b1_raw_ratio_c_p95").is_some_and(|v| v <= 1.0),
    );
    let ct_ok = ctx.controls.ct_paired_controls.len() == 3
        && ctx.controls.ct_paired_controls.iter().all(|c| c.passed);
    if !ct_ok {
        col.failures
            .push("G4B.1: paired CT1..CT3 external controls failed".to_owned());
    }
    if !universal_construction_ok {
        col.failures.push(
            "G4B.1: universal exact construction or zero-subsidy consolidation containment invariant failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4B.1",
        "DR #55 Causal Online G4B.1: Universal Construction & Zero-Subsidy Consolidation Containment (1.0), Clean Exact Wake Parity (1.0), & Noisy Hindsight Wake Parity (>=0.98) (M=8 Clean, M=8 Noisy + 3/3 CT)",
        stratified,
        false,
        clean_ok && noisy_ok,
        ct_ok && universal_construction_ok,
    )
}

pub(super) fn evaluate_g4b2(ctx: EvalSlice<'_>) -> M4bGateReport {
    let mut col = BankGateCollector::new(ctx.banks, "G4B.2".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for (t_idx, task) in ctx.tasks.iter().enumerate() {
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let atomic_mis = ep.c.common_horizons[1]
                    .atomic_vs_expanded_mismatches
                    .max(ep.c.common_horizons[2].atomic_vs_expanded_mismatches);
                let all_archives_checked =
                    ep.c.archive_count == ep.c.consolidation.promotions_committed as usize;
                let functional_pass = all_archives_checked
                    && ep.c.archive_recheck_failed == 0
                    && ep.c.archive_max_replay_mismatches == 0
                    && atomic_mis == 0
                    && ep.c.sleep_lost_locks == 0
                    && ep.c.duplicated_support_violations == 0
                    && ep.c.state_map_violations == 0;
                let detail = format!(
                    "arch={}/{}, cert_fail={}, arch_replay_mis={}, atom_mis={}, sleep_lost_c={}, dup_sup={}, state_map={}",
                    ep.c.archive_count,
                    ep.c.consolidation.promotions_committed,
                    ep.c.archive_recheck_failed,
                    ep.c.archive_max_replay_mismatches,
                    atomic_mis,
                    ep.c.sleep_lost_locks,
                    ep.c.duplicated_support_violations,
                    ep.c.state_map_violations,
                );
                let tmap = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_cert_failures",
                    ep.c.archive_recheck_failed as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_archive_replay_mismatches",
                    ep.c.archive_max_replay_mismatches as f64,
                );
                update_max_finite(tmap, "g4b2_max_atomic_mismatches", atomic_mis as f64);
                update_max_finite(
                    tmap,
                    "g4b2_max_sleep_locks_lost_c",
                    ep.c.sleep_lost_locks as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_duplicated_support_violations",
                    ep.c.duplicated_support_violations as f64,
                );
                update_max_finite(
                    tmap,
                    "g4b2_max_state_map_violations",
                    ep.c.state_map_violations as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for row in ctx.task_rows {
        let g2 = &row.g4b2;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert(
            "g4b2_installed_macro_episodes".to_owned(),
            g2.installed_macro_episodes as f64,
        );
        map.insert(
            "g4b2_installed_macros_total".to_owned(),
            g2.installed_macros_total as f64,
        );
        map.insert(
            "g4b2_total_cert_failures".to_owned(),
            g2.total_certificate_failures as f64,
        );
        map.insert(
            "g4b2_lost_locks_sleep_b".to_owned(),
            g2.lost_locks_sleep_b as f64,
        );
        map.insert(
            "g4b2_lost_locks_sleep_c".to_owned(),
            g2.lost_locks_sleep_c as f64,
        );
        map.insert(
            "g4b2_rejected_proof_count".to_owned(),
            g2.rejected_proof_count as f64,
        );
        map.insert(
            "g4b2_unknown_proof_count".to_owned(),
            g2.unknown_proof_count as f64,
        );
        map.insert(
            "g4b2_rejected_gate1_loopback".to_owned(),
            g2.rejected_gate1_loopback as f64,
        );
        map.insert(
            "g4b2_rejected_gate2_fact_stats".to_owned(),
            g2.rejected_gate2_fact_stats as f64,
        );
        map.insert(
            "g4b2_rejected_gate3_nonpositive_b".to_owned(),
            g2.rejected_gate3_nonpositive_b as f64,
        );
        map.insert(
            "g4b2_rejected_gate3_data_invariant".to_owned(),
            g2.rejected_gate3_data_invariant as f64,
        );
        map.insert(
            "g4b2_rejected_gate4_causal_or_shared_state".to_owned(),
            g2.rejected_gate4_causal_or_shared_state as f64,
        );
        map.insert(
            "g4b2_rejected_unmappable_state".to_owned(),
            g2.rejected_unmappable_state as f64,
        );
        map.insert(
            "g4b2_excluded_class_a_repeats".to_owned(),
            g2.excluded_class_a_repeats as f64,
        );
        map.insert(
            "g4b2_excluded_trivial_identities".to_owned(),
            g2.excluded_trivial_identities as f64,
        );
        map.insert(
            "g4b2_excluded_one_step_rewrites".to_owned(),
            g2.excluded_one_step_rewrites as f64,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B2_TARGET_RATE,
        G4B2_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        tail_val(t, "g4b2_max_cert_failures").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_archive_replay_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_atomic_mismatches").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_sleep_locks_lost_c").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_duplicated_support_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_max_state_map_violations").is_some_and(|v| v == 0.0)
            && tail_val(t, "g4b2_rejected_proof_count").is_some()
            && tail_val(t, "g4b2_unknown_proof_count").is_some()
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.2:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.2:Noisy",
        &mut col.failures,
        tail_pred,
    );
    let ext_ok = ctx.controls.all_passed
        && ctx.controls.phase1_controls.all_passed
        && ctx.controls.phase1_controls.verdicts.len() == 10
        && ctx.controls.adversarial_rejections.len() == 6
        && ctx
            .controls
            .adversarial_rejections
            .iter()
            .all(|r| r.rejected && r.zero_learner_mutation)
        && ctx.controls.ct_paired_controls.len() == 3
        && ctx.controls.ct_paired_controls.iter().all(|c| c.passed);
    if !ext_ok {
        col.failures.push(
            "G4B.2: external controls (10/10 Phase 1, comb_distrib_k2, 6/6 adv_a..f, 3/3 CT) failed"
                .to_owned(),
        );
    }

    col.into_report(
        "G4B.2",
        "Sound Replacement, Archive Replay Parity & Zero-Mutation Adversarial Rejections (M=8 Clean, M=8 Noisy + Controls)",
        stratified,
        true,
        clean_ok && noisy_ok,
        ext_ok,
    )
}

pub(super) fn evaluate_g4b3(ctx: EvalSlice<'_>) -> (M4bGateReport, Vec<G4b3TaskPublicationRow>) {
    let gated_indices: Vec<usize> = ctx
        .tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            (G4B3_CLEAN_GATED_TASKS.contains(&t.id.as_str())
                || G4B3_NOISY_GATED_TASKS.contains(&t.id.as_str()))
            .then_some(i)
        })
        .collect();

    let mut col = BankGateCollector::new(ctx.banks, "G4B.3".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &gated_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let functional_pass = ep.c.qualifying_h7_discovery
                    && ep.c.total_wake_macro_calls >= 1
                    && ep.c.archive_count == ep.c.consolidation.promotions_committed as usize;
                let detail = format!(
                    "qual_h7={}, promo={}, wake_calls={}, min_b={:?}, arch_fail={}",
                    ep.c.qualifying_h7_discovery,
                    ep.c.consolidation.promotions_committed,
                    ep.c.total_wake_macro_calls,
                    ep.c.min_promoted_b_bits,
                    ep.c.archive_recheck_failed,
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut publication = Vec::with_capacity(ctx.tasks.len());
    let mut specificity_zero_ok = true;

    for (t_idx, row) in ctx.task_rows.iter().enumerate() {
        let task = &ctx.tasks[t_idx];
        let g3 = &row.g4b3;
        let g2 = &row.g4b2;
        let gated_in_clean = G4B3_CLEAN_GATED_TASKS.contains(&task.id.as_str());
        let gated_in_noisy = G4B3_NOISY_GATED_TASKS.contains(&task.id.as_str());
        let specificity_zero_required =
            G4B3_SPECIFICITY_ZERO_TASKS.contains(&task.id.as_str()) || row.is_fault_stress;

        if specificity_zero_required
            && (g2.installed_macros_total > 0 || g3.qualifying_h7_pass_episodes > 0)
        {
            specificity_zero_ok = false;
            col.failures.push(format!(
                "G4B.3 specificity violation on {}: installed_macros={}, qual_h7={}",
                task.id, g2.installed_macros_total, g3.qualifying_h7_pass_episodes
            ));
        }

        let onset_conditional_h7_pass_rate = (g3.onset_episodes > 0)
            .then_some((g3.qualifying_h7_pass_episodes as f64) / (g3.onset_episodes as f64));
        publication.push(G4b3TaskPublicationRow {
            task_id: task.id.clone(),
            stratum: row.stratum.clone(),
            width_bits: row.width_bits,
            regime: row.regime.clone(),
            is_fault_stress: row.is_fault_stress,
            gated_in_clean,
            gated_in_noisy,
            specificity_zero_required,
            seeds_total: g3.seeds_total,
            onset_episodes: g3.onset_episodes,
            no_onset_episodes: g3.no_onset_episodes,
            proposed_episodes: g3.proposed_episodes,
            proved_episodes: g3.proved_episodes,
            installed_episodes: g3.installed_episodes,
            wake_used_episodes: g3.wake_used_episodes,
            qualifying_h7_pass_episodes: g3.qualifying_h7_pass_episodes,
            unconditional_h7_pass_rate: g3.unconditional_h7_pass_rate,
            onset_conditional_h7_pass_rate,
            unconditional_net_bits_stats: g3.unconditional_net_bits_stats.clone(),
            conditional_promoted_b_stats: g3.conditional_promoted_b_stats.clone(),
        });

        if gated_in_clean || gated_in_noisy {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4b3_eligible_onset_episodes".to_owned(),
                g3.onset_episodes as f64,
            );
            map.insert(
                "g4b3_proposed_episodes".to_owned(),
                g3.proposed_episodes as f64,
            );
            map.insert("g4b3_proved_episodes".to_owned(), g3.proved_episodes as f64);
            map.insert(
                "g4b3_installed_episodes".to_owned(),
                g3.installed_episodes as f64,
            );
            map.insert(
                "g4b3_wake_used_episodes".to_owned(),
                g3.wake_used_episodes as f64,
            );
            map.insert(
                "g4b3_qualifying_h7_pass_episodes".to_owned(),
                g3.qualifying_h7_pass_episodes as f64,
            );
            map.insert(
                "g4b3_unconditional_h7_pass_rate".to_owned(),
                g3.unconditional_h7_pass_rate,
            );
            if let Some(cond_rate) = onset_conditional_h7_pass_rate {
                map.insert("g4b3_onset_conditional_h7_pass_rate".to_owned(), cond_rate);
            }
            map.insert(
                "g4b3_peak_egraph_nodes".to_owned(),
                g3.peak_egraph_nodes as f64,
            );
            map.insert(
                "g4b3_peak_egraph_classes".to_owned(),
                g3.peak_egraph_classes as f64,
            );
            map.insert("g4b3_p95_proof_work".to_owned(), g3.p95_proof_work_evals);
            record_stats_into_tail_map(
                map,
                "g4b3_uncond_net_bits",
                &g3.unconditional_net_bits_stats,
            );
            if let Some(ref cond_b) = g3.conditional_promoted_b_stats {
                map.insert("min_g4b3_promoted_b_bits".to_owned(), cond_b.min);
                map.insert("g4b3_promoted_b_bits_median".to_owned(), cond_b.median);
                map.insert("g4b3_promoted_b_bits_max".to_owned(), cond_b.max);
            }
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B3_CLEAN_TARGET_RATE,
        G4B3_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let tail_pred = |t: &PerTaskGateResult| {
        let installed = tail_val(t, "g4b3_installed_episodes").unwrap_or(0.0);
        let cond_ok = if installed > 0.0 {
            tail_val(t, "min_g4b3_promoted_b_bits").is_some_and(|v| v > 0.0)
        } else {
            true
        };
        tail_val(t, "g4b3_eligible_onset_episodes").is_some()
            && tail_val(t, "g4b3_proposed_episodes").is_some()
            && tail_val(t, "g4b3_proved_episodes").is_some()
            && tail_val(t, "g4b3_wake_used_episodes").is_some()
            && tail_val(t, "g4b3_peak_egraph_nodes").is_some()
            && tail_val(t, "g4b3_p95_proof_work").is_some()
            && tail_val(t, "g4b3_uncond_net_bits_mean").is_some()
            && cond_ok
    };
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.3:Clean",
        &mut col.failures,
        tail_pred,
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.3:Noisy",
        &mut col.failures,
        tail_pred,
    );

    let report = col.into_report(
        "G4B.3",
        "Spontaneous H7 Discovery (arkhe_level0_v1, B>0, wake-used; M=1 Clean >=0.90, M=1 Noisy >=0.010, 0 false positives)",
        stratified,
        false,
        clean_ok && noisy_ok,
        specificity_zero_ok,
    );
    (report, publication)
}

pub(super) fn evaluate_g4b4a(ctx: EvalSlice<'_>) -> (M4bGateReport, Vec<FaultStressIsolationRow>) {
    let mut non_fault_indices = Vec::new();
    let mut fault_indices = Vec::new();
    for (idx, task) in ctx.tasks.iter().enumerate() {
        let (_, is_fault) = task_stratum(task);
        if is_fault {
            fault_indices.push(idx);
        } else {
            non_fault_indices.push(idx);
        }
    }

    let mut col = BankGateCollector::new(ctx.banks, "G4B.4a".to_owned());
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &non_fault_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let ca = &ep.a.common_horizons[1];
                let cb = &ep.b.common_horizons[1];
                let cc = &ep.c.common_horizons[1];
                let d_ac = ca.l_total_bits - cc.l_total_bits;
                let d_bc = cb.l_total_bits - cc.l_total_bits;
                let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
                let reg_cb = cc.target_kt_bits - cb.target_kt_bits;

                let functional_pass = match task.regime {
                    M4aRegime::Clean => {
                        ep.common_stream_digest_identical
                            && d_ac.is_finite()
                            && d_bc.is_finite()
                            && reg_ca.is_finite()
                            && reg_cb.is_finite()
                            && d_ac >= -G4B4_MDL_NUMERICAL_GUARD
                            && d_bc >= -G4B4_MDL_NUMERICAL_GUARD
                            && reg_ca <= G4B4_MDL_NUMERICAL_GUARD
                            && reg_cb <= G4B4_MDL_NUMERICAL_GUARD
                    }
                    M4aRegime::Noisy => {
                        ep.common_stream_digest_identical
                            && d_bc.is_finite()
                            && reg_cb.is_finite()
                            && d_bc >= -G4B4_MDL_NUMERICAL_GUARD
                            && reg_cb <= G4B4_MDL_NUMERICAL_GUARD
                    }
                };
                let detail = format!(
                    "digest_ok={}, d_ac={d_ac:.6}, d_bc={d_bc:.6}, reg_ca={reg_ca:.6}, reg_cb={reg_cb:.6}",
                    ep.common_stream_digest_identical
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    for &t_idx in &non_fault_indices {
        let row = &ctx.task_rows[t_idx];
        let g4 = &row.g4b4;
        let map = pooled_overrides.entry(row.task_id.clone()).or_default();
        map.insert("min_g4b4_delta_ac".to_owned(), g4.delta_ac_total_bits.min);
        map.insert("g4b4_delta_ac_p05".to_owned(), g4.delta_ac_total_bits.p05);
        map.insert(
            "g4b4_delta_ac_median".to_owned(),
            g4.delta_ac_total_bits.median,
        );
        map.insert("g4b4_delta_ac_mean".to_owned(), g4.delta_ac_total_bits.mean);
        map.insert("g4b4_delta_ac_p95".to_owned(), g4.delta_ac_total_bits.p95);
        map.insert("g4b4_delta_ac_max".to_owned(), g4.delta_ac_total_bits.max);

        map.insert("min_g4b4_delta_bc".to_owned(), g4.delta_bc_total_bits.min);
        map.insert("g4b4_delta_bc_p05".to_owned(), g4.delta_bc_total_bits.p05);
        map.insert(
            "g4b4_delta_bc_median".to_owned(),
            g4.delta_bc_total_bits.median,
        );
        map.insert("g4b4_delta_bc_mean".to_owned(), g4.delta_bc_total_bits.mean);
        map.insert("g4b4_delta_bc_p95".to_owned(), g4.delta_bc_total_bits.p95);
        map.insert("g4b4_delta_bc_max".to_owned(), g4.delta_bc_total_bits.max);

        map.insert(
            "g4b4_regret_ca_p95".to_owned(),
            g4.target_kt_regret_ca_bits.p95,
        );
        map.insert(
            "g4b4_regret_ca_max".to_owned(),
            g4.target_kt_regret_ca_bits.max,
        );
        map.insert(
            "g4b4_regret_cb_p95".to_owned(),
            g4.target_kt_regret_cb_bits.p95,
        );
        map.insert(
            "g4b4_regret_cb_max".to_owned(),
            g4.target_kt_regret_cb_bits.max,
        );

        map.insert(
            "g4b4_delta_ac_pal_mean".to_owned(),
            g4.delta_ac_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_cir_mean".to_owned(),
            g4.delta_ac_circuit_given_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_fac_mean".to_owned(),
            g4.delta_ac_facts_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_ac_cor_mean".to_owned(),
            g4.delta_ac_corroboration_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_pal_mean".to_owned(),
            g4.delta_bc_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_cir_mean".to_owned(),
            g4.delta_bc_circuit_given_palette_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_fac_mean".to_owned(),
            g4.delta_bc_facts_given_circuit_bits_mean,
        );
        map.insert(
            "g4b4_delta_bc_cor_mean".to_owned(),
            g4.delta_bc_corroboration_given_circuit_bits_mean,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B4A_CLEAN_TARGET_RATE,
        G4B4A_NOISY_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.4a:Clean",
        &mut col.failures,
        |t| {
            tail_val(t, "min_g4b4_delta_ac").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "min_g4b4_delta_bc").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_delta_bc_p05").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_ca_max").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_cb_max").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
        },
    );
    let noisy_ok = check_tail_stratum(
        stratified.noisy.as_ref(),
        "G4B.4a:Noisy",
        &mut col.failures,
        |t| {
            tail_val(t, "g4b4_delta_bc_p05").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_regret_cb_p95").is_some()
                && tail_val(t, "g4b4_regret_cb_max").is_some()
        },
    );

    let mut fault_rows = Vec::with_capacity(fault_indices.len());
    let mut fault_ok = !fault_indices.is_empty();
    for t_idx in fault_indices {
        let task = &ctx.tasks[t_idx];
        let row = &ctx.task_rows[t_idx];
        let eps = &ctx.outcomes_by_task[t_idx];
        let mut max_abs_bc = 0.0f64;
        for ep in eps {
            let abs_bc =
                (ep.b.common_horizons[1].l_total_bits - ep.c.common_horizons[1].l_total_bits).abs();
            if abs_bc.is_finite() {
                max_abs_bc = max_abs_bc.max(abs_bc);
            } else {
                max_abs_bc = f64::INFINITY;
            }
        }
        let row_ok = row.g4b4.common_stream_digest_all_identical
            && max_abs_bc.is_finite()
            && max_abs_bc <= G4B4_MDL_NUMERICAL_GUARD
            && row.g4b2.installed_macros_total == 0
            && row.g4b1.guardrail_bound_cases == 0;
        if !row_ok {
            fault_ok = false;
            col.failures.push(format!(
                "G4B.4a fault_stress isolation failed on {}: digest_ok={}, max_abs_dBC={max_abs_bc:.3e}, promo={}",
                task.id, row.g4b4.common_stream_digest_all_identical, row.g4b2.installed_macros_total
            ));
        }
        fault_rows.push(FaultStressIsolationRow {
            task_id: task.id.clone(),
            regime: row.regime.clone(),
            seeds_total: row.seeds_total,
            common_stream_digest_all_identical: row.g4b4.common_stream_digest_all_identical,
            max_abs_delta_bc_bits: max_abs_bc,
            delta_ac_total_bits: row.g4b4.delta_ac_total_bits.clone(),
            delta_bc_total_bits: row.g4b4.delta_bc_total_bits.clone(),
            promotions_committed: row.g4b2.installed_macros_total,
            passed: row_ok,
        });
    }

    let report = col.into_report(
        "G4B.4a",
        "Common-Stream Non-Inferiority & Regret Attribution (M=6 Clean exact, M=6 Noisy >=0.90 + p05(B-C)>=-1e-9; fault_stress isolated)",
        stratified,
        false,
        clean_ok && noisy_ok,
        fault_ok,
    );
    (report, fault_rows)
}

pub(super) fn evaluate_g4b4b(ctx: EvalSlice<'_>) -> (M4bGateReport, CleanH5ScopeBoundary) {
    let gated_indices: Vec<usize> = ctx
        .tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| G4B4B_GATED_TASKS.contains(&t.id.as_str()).then_some(i))
        .collect();

    let mut col = BankGateCollector::new(ctx.banks, "G4B.4b".to_owned());
    let mut already_correct_counts: BTreeMap<String, usize> = BTreeMap::new();
    for b in 0..ctx.banks {
        let mut clean_succ = 0usize;
        for s_off in 0..ctx.seeds_per_bank {
            let seed_idx = b * ctx.seeds_per_bank + s_off;
            let seed = ctx.seed_offset.saturating_add(seed_idx as u64);
            let mut seed_clean_ok = true;
            for &t_idx in &gated_indices {
                let task = &ctx.tasks[t_idx];
                let ep = &ctx.outcomes_by_task[t_idx][seed_idx];
                let cliff = max_cliff_triplet(ep);
                let ca = &ep.a.common_horizons[1];
                let cc = &ep.c.common_horizons[1];
                let already_correct_a = ep.a.target_correct_at_end && ca.target_clean_zero_error;
                if already_correct_a {
                    *already_correct_counts.entry(task.id.clone()).or_insert(0) += 1;
                }
                let d_ac = ca.l_total_bits - cc.l_total_bits;
                let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
                let functional_pass = ep.common_stream_digest_identical
                    && already_correct_a
                    && d_ac.is_finite()
                    && reg_ca.is_finite()
                    && d_ac > 0.0
                    && reg_ca <= G4B4_MDL_NUMERICAL_GUARD;
                let detail = format!(
                    "already_ok_a={already_correct_a}, d_ac={d_ac:.6}, reg_ca={reg_ca:.6}, digest_ok={}",
                    ep.common_stream_digest_identical
                );
                let _ = col.record_case(
                    b,
                    task,
                    seed,
                    functional_pass,
                    &cliff,
                    &detail,
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, ctx.seeds_per_bank);
    }

    let mut pooled_overrides = BankTailMetricMap::new();
    let mut scope_cells = Vec::new();
    let mut active_clean_h5_cells = 0usize;
    let mut zero_delta_tie_cells = 0usize;
    let mut horizon_invariance_verified = true;

    for (t_idx, task) in ctx.tasks.iter().enumerate() {
        let (stratum, is_fault) = task_stratum(task);
        if stratum != "clean_sp" || is_fault {
            continue;
        }
        let row = &ctx.task_rows[t_idx];
        let g4 = &row.g4b4;
        let eps = &ctx.outcomes_by_task[t_idx];
        let mut already_ok_cnt = 0usize;
        let mut strict_pos_cnt = 0usize;
        let mut h_sums = [0.0f64; 3];
        let mut h_nc_sums = [0.0f64; 3];
        for ep in eps {
            let ca = &ep.a.common_horizons[1];
            let cc = &ep.c.common_horizons[1];
            let already_ok = ep.a.target_correct_at_end && ca.target_clean_zero_error;
            if already_ok {
                already_ok_cnt += 1;
            }
            let d_ac = ca.l_total_bits - cc.l_total_bits;
            let reg_ca = cc.target_kt_bits - ca.target_kt_bits;
            if already_ok && d_ac > 0.0 && reg_ca <= G4B4_MDL_NUMERICAL_GUARD {
                strict_pos_cnt += 1;
            }
            for (h_i, s) in h_sums.iter_mut().enumerate() {
                *s +=
                    ep.a.common_horizons[h_i].l_total_bits - ep.c.common_horizons[h_i].l_total_bits;
            }
            for (h_i, s_nc) in h_nc_sums.iter_mut().enumerate() {
                let (ha, hc) = (&ep.a.common_horizons[h_i], &ep.c.common_horizons[h_i]);
                *s_nc += (ha.l_total_bits - ha.l_corroboration_given_circuit_bits)
                    - (hc.l_total_bits - hc.l_corroboration_given_circuit_bits);
            }
        }
        let denom = eps.len().max(1) as f64;
        let h_means = [h_sums[0] / denom, h_sums[1] / denom, h_sums[2] / denom];
        let h_nc_means = [
            h_nc_sums[0] / denom,
            h_nc_sums[1] / denom,
            h_nc_sums[2] / denom,
        ];
        // Non-corroboration structural+fact savings are horizon-invariant; retiring a
        // zero-disagreement comparator adds non-decreasing L_KT(0; W) corroboration savings (DR #65).
        let non_corrob_inv = (h_nc_means[0] - h_nc_means[1]).abs() <= G4B4_MDL_NUMERICAL_GUARD
            && (h_nc_means[1] - h_nc_means[2]).abs() <= G4B4_MDL_NUMERICAL_GUARD;
        let total_monotone = h_means[0] <= h_means[1] + G4B4_MDL_NUMERICAL_GUARD
            && h_means[1] <= h_means[2] + G4B4_MDL_NUMERICAL_GUARD;
        if !non_corrob_inv || !total_monotone {
            horizon_invariance_verified = false;
        }

        let is_active = G4B4B_GATED_TASKS.contains(&task.id.as_str());
        let is_active_superior = is_active
            || (strict_pos_cnt == row.seeds_total
                && h_means[1] > G4B4_MDL_NUMERICAL_GUARD
                && g4.target_kt_regret_ca_bits.max <= G4B4_MDL_NUMERICAL_GUARD);
        let scope_classification = if is_active_superior {
            active_clean_h5_cells += 1;
            "active_clean_h5_superior".to_owned()
        } else {
            zero_delta_tie_cells += 1;
            "non_inferior_zero_delta_tie".to_owned()
        };

        scope_cells.push(CleanH5ScopeBoundaryCell {
            task_id: task.id.clone(),
            seeds_total: row.seeds_total,
            already_correct_a_episodes: already_ok_cnt,
            strict_positive_episodes: strict_pos_cnt,
            delta_ac_total_bits: g4.delta_ac_total_bits.clone(),
            max_target_kt_regret_ca_bits: g4.target_kt_regret_ca_bits.max,
            consolidation_budget_exhausted_episodes: row
                .g4b1
                .consolidation_budget_exhausted_episodes,
            horizon_128_mean_delta_ac: h_means[0],
            horizon_256_mean_delta_ac: h_means[1],
            horizon_512_mean_delta_ac: h_means[2],
            scope_classification,
        });

        if is_active {
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert(
                "g4b4b_already_correct_a_episodes".to_owned(),
                already_correct_counts
                    .get(&task.id)
                    .copied()
                    .unwrap_or(already_ok_cnt) as f64,
            );
            map.insert("min_g4b4_delta_ac".to_owned(), g4.delta_ac_total_bits.min);
            map.insert("g4b4_delta_ac_p05".to_owned(), g4.delta_ac_total_bits.p05);
            map.insert(
                "g4b4_delta_ac_median".to_owned(),
                g4.delta_ac_total_bits.median,
            );
            map.insert("g4b4_delta_ac_mean".to_owned(), g4.delta_ac_total_bits.mean);
            map.insert("g4b4_delta_ac_p95".to_owned(), g4.delta_ac_total_bits.p95);
            map.insert("g4b4_delta_ac_max".to_owned(), g4.delta_ac_total_bits.max);
            map.insert(
                "g4b4_regret_ca_p95".to_owned(),
                g4.target_kt_regret_ca_bits.p95,
            );
            map.insert(
                "g4b4_regret_ca_max".to_owned(),
                g4.target_kt_regret_ca_bits.max,
            );
            map.insert("g4b4_horizon_128_mean_delta_ac".to_owned(), h_means[0]);
            map.insert("g4b4_horizon_256_mean_delta_ac".to_owned(), h_means[1]);
            map.insert("g4b4_horizon_512_mean_delta_ac".to_owned(), h_means[2]);
            map.insert(
                "g4b4_delta_ac_pal_mean".to_owned(),
                g4.delta_ac_palette_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_cir_mean".to_owned(),
                g4.delta_ac_circuit_given_palette_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_fac_mean".to_owned(),
                g4.delta_ac_facts_given_circuit_bits_mean,
            );
            map.insert(
                "g4b4_delta_ac_cor_mean".to_owned(),
                g4.delta_ac_corroboration_given_circuit_bits_mean,
            );
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        G4B4B_CLEAN_TARGET_RATE,
        G4B4B_CLEAN_TARGET_RATE,
        ctx.enforce_pooled_cp,
    );
    let clean_ok = check_tail_stratum(
        stratified.clean.as_ref(),
        "G4B.4b:Clean",
        &mut col.failures,
        |t| {
            tail_val(t, "min_g4b4_delta_ac").is_some_and(|v| v >= -G4B4_MDL_NUMERICAL_GUARD)
                && tail_val(t, "g4b4_delta_ac_median").is_some_and(|v| v > 0.0)
                && tail_val(t, "g4b4_delta_ac_mean").is_some_and(|v| v > 0.0)
                && tail_val(t, "g4b4_regret_ca_p95").is_some_and(|v| v <= G4B4_MDL_NUMERICAL_GUARD)
        },
    );

    let scope_boundary = CleanH5ScopeBoundary {
        active_task_id: G4B4B_GATED_TASKS[0].to_owned(),
        active_clean_h5_cells,
        zero_delta_tie_cells,
        horizon_invariance_verified,
        summary_note: format!(
            "Under Option 1 strict raw wake-envelope parity (DR #53, DR #65), {active_clean_h5_cells}/6 clean_sp cells achieve active Clean H5 compression superiority (L_A - L_C > 0 with invariant non-corroboration savings and monotone non-decreasing total savings), while the remaining {zero_delta_tie_cells}/6 clean_sp cells tie at L_A - L_C = 0.00b inside G4B.4a without dropping zero-delta cells."
        ),
        cells: scope_cells,
    };

    let report = col.into_report(
        "G4B.4b",
        "Active Clean H5 Whole-System Superiority on SP:Period6_LagRedundancy:k1:clean (DR #53; explicit 5/6 0.00b Option 1 scope boundary)",
        stratified,
        false,
        clean_ok,
        horizon_invariance_verified,
    );
    (report, scope_boundary)
}
