use super::*;
use crate::harness::t4_tasks::T4SourceCensusOutcome;
use crate::harness::transfer_runner::CommonHorizonScore;
use crate::structural::learner::M4cTelemetry;
use crate::verify_m4c::controls::M4cControlCheck;

fn mock_controls_ok() -> M4cControlsSummary {
    let ok = |id: &str| M4cControlCheck {
        id: id.to_owned(),
        description: "ok".to_owned(),
        passed: true,
        detail: "ok".to_owned(),
    };
    M4cControlsSummary {
        all_passed: true,
        m4b_witness_control: ok("m4b"),
        level2_composition_control: ok("l2"),
        adversarial_rejections: (1..=6).map(|i| ok(&format!("adv_{i}"))).collect(),
        dr61_tamper_checks: (1..=5).map(|i| ok(&format!("tamper_{i}"))).collect(),
    }
}

fn mock_arm(
    horizon: u64,
    raw_evals: u64,
    t_lock: Option<u64>,
    kt_bits: f64,
    l_tot: f64,
) -> TransferArmOutcome {
    let h_score = CommonHorizonScore {
        horizon: 256,
        l_palette_bits: 16.0,
        l_circuit_given_palette_bits: l_tot - 16.0,
        l_facts_given_circuit_bits: 0.0,
        l_corroboration_given_circuit_bits: 0.0,
        l_total_bits: l_tot,
        target_kt_bits: kt_bits,
        target_clean_zero_error: true,
        atomic_vs_expanded_mismatches: 0,
    };
    TransferArmOutcome {
        ticks_total: horizon,
        raw_total_node_evals: raw_evals,
        consolidation_node_evals: 0,
        t_lock,
        locked_at_end: t_lock.is_some(),
        conservation_err: 1e-14,
        cliff: CliffCountersSummary::default(),
        guardrail_bound: false,
        consolidation_budget_exhausted: 0,
        m4c: M4cTelemetry::default(),
        promotions_committed: 0,
        cert_failures: 0,
        atomic_vs_expanded_mismatches: 0,
        dag_violations: 0,
        register_aliasing_violations: 0,
        unretired_stale_macros: 0,
        initial_palette_size: 1,
        final_palette_size: 1,
        active_distinct_source_families: 1,
        active_max_reuse_depth: 1,
        level2_min_net_savings_bits: None,
        unrelated_entries_retired: false,
        common_digest: "ok".to_owned(),
        common_horizons: [h_score; 3],
        common_stream_nonneg_mdl: true,
        target: None,
        events: Default::default(),
    }
}

fn mock_case(task: &T4TaskPairSpec, seed: u64, l2_promote: bool) -> PairedTransferCaseOutcome {
    let mut arm_a = mock_arm(task.target.horizon, 10_000, Some(2_000), 10.0, 200.0);
    arm_a.initial_palette_size = 0;
    arm_a.final_palette_size = 0;
    let mut arm_b = mock_arm(task.target.horizon, 9_500, Some(2_000), 10.0, 200.0);
    arm_b.unrelated_entries_retired = task.family == T4Family::UnrelatedControl;
    let mut arm_c = mock_arm(task.target.horizon, 9_000, Some(1_000), 8.0, 150.0);
    arm_c.m4c.macro_sprout_accepted = 1;
    arm_c.m4c.target_wake_macro_calls = 4;
    arm_c.unrelated_entries_retired = task.family == T4Family::UnrelatedControl;
    if task.family == T4Family::Level2Composite {
        arm_c.active_distinct_source_families = 2;
        if l2_promote && task.width.bits() == 2 {
            arm_c.m4c.level2_promotions_committed = 1;
            arm_c.active_max_reuse_depth = 2;
            arm_c.level2_min_net_savings_bits = Some(12.5);
        }
    }
    PairedTransferCaseOutcome {
        task_id: task.id.clone(),
        family: task.family,
        width_bits: task.width.bits(),
        regime: task.regime,
        seed,
        horizon: task.target.horizon,
        source_a: T4SourceCensusOutcome {
            source_id: task.source_a.source_id.clone(),
            task_id: task.source_a.id.clone(),
            width_bits: task.width.bits(),
            regime: task.regime,
            seed,
            noise_identity: Some(task.source_a.noise_identity()),
            source_promotion: None,
            promotions_committed: 1,
            archive_arities: vec![(1, 1)],
            consolidation_budget_exhausted: 0,
            consolidation_node_evals: 100,
            wake_total_node_evals: 500,
            raw_total_node_evals: 500,
            sleep_segments_executed: 1,
            cliff: CliffCountersSummary::default(),
            juvenile_ticks_configured: 128,
            w_diag_configured: 64,
            cones_rejected_markov_blanket: 0,
            certificate_failures: 0,
            palette_entries_count: 1,
            conservation_err: Some(1e-14),
        },
        source_b: None,
        arm_b_sources: None,
        arm_b_consulted: None,
        arm_a,
        arm_b,
        arm_c,
        max_tick_diff: 0,
        raw_ratio_b: 0.95,
        raw_ratio_c: 0.90,
        transfer_excess_over_max_ab: 0,
        zero_subsidy_contained: true,
        hindsight_wake_parity_ok: true,
        cumulative_source_plus_target_evals: 9_500,
        breakeven_family_size: Some(0.5),
        common_stream_digest_identical: true,
        speedup_ac_ticks: Some(1_000),
        speedup_bc_ticks: Some(1_000),
        strict_beat_ab: task.family != T4Family::UnrelatedControl,
        target_kt_regret_ca: -2.0,
        delta_l_ac: 50.0,
        two_family_composed: task.family == T4Family::Level2Composite,
        level2_promoted: l2_promote
            && task.family == T4Family::Level2Composite
            && task.width.bits() == 2,
        arm_b_unrelated_retired: task.family == T4Family::UnrelatedControl,
        arm_c_unrelated_retired: task.family == T4Family::UnrelatedControl,
        arm_b_t_lock_regression: 0,
        arm_c_t_lock_regression: 0,
    }
}

#[test]
fn source_accounting_synthetic_dependencies_totals_missing_and_precedence() {
    use crate::harness::t4_tasks::SourcePromotionTelemetry;
    use crate::harness::transfer_runner::{
        AuditStatus, HoistedSourceEntry, audit_source_accounting,
    };
    use crate::metrics::mdl::AxiomLibrary;
    use crate::structural::ConsolidationTelemetry;

    let mut task = t4_task_registry()
        .iter()
        .find(|t| t.source_b.is_some())
        .unwrap()
        .clone();
    task.id = "fixture_a".into();
    let mut tasks = vec![task.clone()];
    for id in ["fixture_b", "fixture_c"] {
        let mut shared = task.clone();
        shared.id = id.into();
        tasks.push(shared);
    }
    let mut ep = mock_case(&task, 7, false);
    let mut source_b = ep.source_a.clone();
    source_b.source_id = task.source_b.as_ref().unwrap().source_id.clone();
    ep.source_b = Some(source_b.clone());
    let mut selected = ep.source_a.clone();
    selected.source_id = "selected".into();
    let mut skipped = selected.clone();
    skipped.source_id = "skipped_empty".into();
    let mut unused = selected.clone();
    unused.source_id = "unconsulted".into();
    let key = |s: &T4SourceCensusOutcome| {
        crate::harness::transfer_runner::SourceCacheKey::from_parts(
            s.source_id.clone(),
            s.width_bits,
            s.regime,
            s.noise_identity
                .clone()
                .expect("forward source fixture has noise identity"),
            s.seed,
        )
    };
    ep.arm_b_sources = Some(vec![selected.clone()]);
    ep.arm_b_consulted = Some(vec![
        crate::harness::transfer_runner::SourceConsultation {
            key: key(&skipped),
            present: true,
        },
        crate::harness::transfer_runner::SourceConsultation {
            key: key(&selected),
            present: true,
        },
    ]);
    let mut cache = BTreeMap::new();
    for mut source in [ep.source_a.clone(), source_b, selected, skipped, unused] {
        source.source_promotion = Some(SourcePromotionTelemetry {
            consolidation: ConsolidationTelemetry::default(),
            committed_net_mdl_gain_bits: Some(0.0),
        });
        cache.insert(
            key(&source),
            HoistedSourceEntry {
                outcome: source,
                library: AxiomLibrary::new(false),
                wake_cliff: Some(CliffCountersSummary::default()),
                events: Default::default(),
            },
        );
    }
    let mut second = ep.clone();
    second.task_id = "fixture_b".into();
    let mut unrelated_case = ep.clone();
    unrelated_case.task_id = "fixture_c".into();
    unrelated_case.arm_b_sources = Some(vec![]);
    unrelated_case.arm_b_consulted = Some(vec![]);
    let cases = [ep.clone(), second, unrelated_case];
    let audit = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(audit.status, AuditStatus::Clear);
    assert!(audit.require_complete_for_diagnostics().is_ok());
    assert_eq!(audit.cases[0].related.len(), 2);
    assert_eq!(audit.cases[0].arm_b_consulted.as_ref().unwrap().len(), 2);
    assert_eq!(audit.cases[0].arm_b_selected.as_ref().unwrap().len(), 1);
    assert_eq!(
        serde_json::to_string(&audit).unwrap(),
        serde_json::to_string(&audit_source_accounting(
            &tasks,
            &cache,
            &cases.iter().cloned().rev().collect::<Vec<_>>(),
        ))
        .unwrap()
    );
    assert!(!audit_source_accounting(&tasks, &cache, &cases[..2]).coverage_complete);
    let mut with_target = cases.clone();
    with_target[0].arm_c.cliff.surgery_cap_exhausted = 1;
    with_target[0].arm_c.cliff.sprout_budget_exhausted = 1;
    let target_totals = audit_source_accounting(&tasks, &cache, &with_target);
    assert_eq!(
        target_totals.target_totals.unwrap().surgery_cap_exhausted,
        1
    );
    assert_eq!(target_totals.cases[0].status, AuditStatus::Failed);
    assert_eq!(target_totals.cases[1].status, AuditStatus::Clear);

    let skipped_key = ep.arm_b_consulted.as_ref().unwrap()[0].key.clone();
    let selected_key = ep.arm_b_consulted.as_ref().unwrap()[1].key.clone();
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .eval_cap_exhausted = 2;
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .replay_budget_exhausted = 1;
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .episode_envelope_exhausted = 3;
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .surgery_cap_exhausted = 4;
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .sprout_budget_exhausted = 10;
    cache
        .get_mut(&selected_key)
        .unwrap()
        .outcome
        .consolidation_budget_exhausted = 3;
    let failed = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(failed.status, AuditStatus::Failed);
    assert!(failed.require_complete_for_diagnostics().is_ok());
    assert!(
        failed.cases[..2]
            .iter()
            .all(|c| c.status == AuditStatus::Failed)
    );
    assert_eq!(failed.cases[2].status, AuditStatus::Clear);
    assert_eq!(failed.source_totals.eval_cap_exhausted, 2);
    assert_eq!(failed.source_totals.sprout_budget_exhausted, 10);
    assert_eq!(
        failed.source_totals.replay_budget_exhausted
            + failed.source_totals.eval_cap_exhausted
            + failed.source_totals.episode_envelope_exhausted
            + failed.source_totals.surgery_cap_exhausted,
        10
    );
    assert_eq!(failed.source_consolidation_budget_exhausted, 3);

    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .sprout_blocked_max_nodes = 1;
    let excluded = audit_source_accounting(&tasks, &cache, &cases);
    assert!(excluded.stop);
    assert!(excluded.require_complete_for_diagnostics().is_err());
    assert!(
        excluded.cases[..2]
            .iter()
            .all(|c| c.status == AuditStatus::Excluded)
    );
    assert_eq!(excluded.cases[2].status, AuditStatus::Clear);

    cache.get_mut(&skipped_key).unwrap().outcome.cliff = CliffCountersSummary::default();
    cache
        .get_mut(&selected_key)
        .unwrap()
        .outcome
        .consolidation_budget_exhausted = 0;
    let unused_key = crate::harness::transfer_runner::SourceCacheKey::from_parts(
        "unconsulted".to_owned(),
        ep.width_bits,
        ep.regime,
        task.source_a.noise_identity(),
        ep.seed,
    );
    cache
        .get_mut(&unused_key)
        .unwrap()
        .outcome
        .cliff
        .sprout_blocked_max_nodes = 1;
    let unconsulted = audit_source_accounting(&tasks, &cache, &cases);
    assert!(unconsulted.stop);
    assert!(
        unconsulted
            .cases
            .iter()
            .all(|c| c.status == AuditStatus::Clear)
    );
    cache.get_mut(&unused_key).unwrap().outcome.cliff = CliffCountersSummary::default();
    cache
        .get_mut(&unused_key)
        .unwrap()
        .outcome
        .cliff
        .candidate_list_truncated = 1;
    let run_only_failure = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(run_only_failure.status, AuditStatus::Failed);
    assert!(
        run_only_failure
            .cases
            .iter()
            .all(|c| c.status == AuditStatus::Clear)
    );
    cache.get_mut(&unused_key).unwrap().outcome.cliff = CliffCountersSummary::default();
    cache.get_mut(&skipped_key).unwrap().wake_cliff = None;
    let incomplete = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(incomplete.cases[0].status, AuditStatus::Unknown);
    assert!(incomplete.wake_reference_totals.is_none());
    assert!(incomplete.require_complete_for_diagnostics().is_err());
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .candidate_list_truncated = 1;
    let failed_but_incomplete = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(failed_but_incomplete.status, AuditStatus::Failed);
    assert!(!failed_but_incomplete.telemetry_complete);
    assert!(
        failed_but_incomplete
            .require_complete_for_diagnostics()
            .is_err()
    );
    cache.get_mut(&skipped_key).unwrap().outcome.cliff = CliffCountersSummary::default();
    cache.get_mut(&skipped_key).unwrap().wake_cliff = Some(CliffCountersSummary::default());
    cache
        .get_mut(&skipped_key)
        .unwrap()
        .outcome
        .cliff
        .eval_cap_exhausted = 1;
    let invalid = audit_source_accounting(&tasks, &cache, &cases);
    assert!(
        !invalid
            .sources
            .iter()
            .find(|s| s.key == skipped_key)
            .unwrap()
            .budget_identity_valid
    );
    cache.get_mut(&skipped_key).unwrap().outcome.cliff = CliffCountersSummary::default();
    cache.remove(&selected_key);
    let missing = audit_source_accounting(&tasks, &cache, &cases);
    assert_eq!(missing.status, AuditStatus::Unknown);
    assert_eq!(missing.cases[0].missing_sources, vec![selected_key]);
    let mut unknown_ep = ep.clone();
    unknown_ep.arm_b_consulted = None;
    unknown_ep.arm_b_sources = None;
    let unknown = audit_source_accounting(&tasks, &cache, &[unknown_ep]);
    assert_eq!(unknown.cases[0].status, AuditStatus::Unknown);

    let mut target_bound = ep;
    target_bound.arm_c.cliff.replay_budget_exhausted = 1;
    target_bound.arm_c.cliff.sprout_budget_exhausted = 1;
    let target = audit_source_accounting(&tasks, &cache, &[target_bound.clone()]);
    assert_eq!(target.cases[0].status, AuditStatus::Failed);
    target_bound.arm_b.guardrail_bound = true;
    let target_excluded = audit_source_accounting(&tasks, &cache, &[target_bound]);
    assert_eq!(target_excluded.cases[0].status, AuditStatus::Excluded);
    assert!(target_excluded.stop);
}

#[test]
fn source_accounting_does_not_change_retained_gate_outputs() {
    let tasks = t4_task_registry();
    let controls = mock_controls_ok();
    let owned: Vec<Vec<_>> = tasks.iter().map(|t| vec![mock_case(t, 7, true)]).collect();
    let evaluate = |cases: &Vec<Vec<PairedTransferCaseOutcome>>| {
        let refs: Vec<Vec<_>> = cases.iter().map(|row| row.iter().collect()).collect();
        let ctx = EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &refs,
            controls: &controls,
            banks: 1,
            seeds_per_bank: 1,
            enforce_pooled_cp: false,
        };
        serde_json::to_value((
            evaluate_g4c1(ctx),
            evaluate_g4c2(ctx),
            evaluate_g4c3(ctx),
            evaluate_g4c4(ctx),
            evaluate_g4c5(ctx),
        ))
        .unwrap()
    };
    let baseline = evaluate(&owned);
    let mut with_observation = owned.clone();
    for case in with_observation.iter_mut().flatten() {
        let mut selected = case.source_a.clone();
        selected.cliff.eval_cap_exhausted = 1;
        selected.cliff.sprout_budget_exhausted = 1;
        selected.consolidation_budget_exhausted = 1;
        case.arm_b_consulted = Some(vec![crate::harness::transfer_runner::SourceConsultation {
            key: crate::harness::transfer_runner::SourceCacheKey::from_parts(
                selected.source_id.clone(),
                selected.width_bits,
                selected.regime,
                selected
                    .noise_identity
                    .clone()
                    .expect("forward source fixture has noise identity"),
                selected.seed,
            ),
            present: true,
        }]);
        case.arm_b_sources = Some(vec![selected]);
    }
    assert_eq!(baseline, evaluate(&with_observation));
}

#[test]
fn verify_m4c_holdout_guard_enforces_exact_single_shot_and_closes_prior_ranges() {
    assert!(check_verify_m4c_seed_range(0, 20, 1, false).is_ok());
    assert!(check_verify_m4c_seed_range(3_200, 20, 10, false).is_ok());
    // DR #63: consumed confirmation and single-shot holdout banks are permanently closed.
    assert!(check_verify_m4c_seed_range(20_600, 20, 5, false).is_err());
    assert!(check_verify_m4c_seed_range(60_200, 20, 5, false).is_err());
    assert!(check_verify_m4c_seed_range(60_200, 20, 5, true).is_err());
    // Partial / shifted / mismatched --holdout calls must be rejected.
    assert!(check_verify_m4c_seed_range(60_200, 20, 1, true).is_err());
    assert!(check_verify_m4c_seed_range(60_200, 10, 5, true).is_err());
    assert!(check_verify_m4c_seed_range(60_201, 20, 5, true).is_err());
    assert!(check_verify_m4c_seed_range(0, 20, 5, true).is_err());
    // Closed M1-M4b ranges unconditionally rejected even with --holdout.
    for closed in [
        10_000, 20_300, 20_400, 20_500, 20_600, 30_000, 40_000, 50_000, 50_100, 60_000, 60_100,
        60_200,
    ] {
        assert!(check_verify_m4c_seed_range(closed, 20, 1, false).is_err());
        assert!(check_verify_m4c_seed_range(closed, 20, 1, true).is_err());
    }
}

#[test]
fn verify_m4c_gates_pass_on_clean_mock_and_reject_zero_l2_savings_or_g4c1_violation() {
    let tasks = t4_task_registry();
    let controls = mock_controls_ok();
    let owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
        .iter()
        .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
        .collect();
    let refs: Vec<Vec<&PairedTransferCaseOutcome>> =
        owned.iter().map(|row| row.iter().collect()).collect();
    let ctx = EvalSlice {
        tasks: &tasks,
        outcomes_by_task: &refs,
        controls: &controls,
        banks: 5,
        seeds_per_bank: 20,
        enforce_pooled_cp: true,
    };

    let g1 = evaluate_g4c1(ctx);
    let g2 = evaluate_g4c2(ctx);
    let (g3, pub3) = evaluate_g4c3(ctx);
    let (g4, pub4) = evaluate_g4c4(ctx);
    let g5 = evaluate_g4c5(ctx);
    assert!(g1.passed, "{:?}", g1.failures);
    assert!(g2.passed, "{:?}", g2.failures);
    assert!(g3.passed, "{:?}", g3.failures);
    assert!(g4.passed, "{:?}", g4.failures);
    assert!(g5.passed, "{:?}", g5.failures);
    assert_eq!(pub3.len(), 16);
    assert_eq!(pub4.len(), 4);

    // Violation on universal common_stream_nonneg_mdl must fail G4C.5 even if rate >= 0.93.
    let mut bad_owned = owned.clone();
    bad_owned[0][0].arm_c.common_stream_nonneg_mdl = false;
    let bad_refs: Vec<Vec<&PairedTransferCaseOutcome>> =
        bad_owned.iter().map(|row| row.iter().collect()).collect();
    let bad_ctx = EvalSlice {
        tasks: &tasks,
        outcomes_by_task: &bad_refs,
        controls: &controls,
        banks: 5,
        seeds_per_bank: 20,
        enforce_pooled_cp: true,
    };
    let bad_g5 = evaluate_g4c5(bad_ctx);
    assert!(!bad_g5.passed);
}

#[test]
fn verify_g4c5_enforces_pooled_noisy_stratum_p95_without_false_per_task_cliff() {
    let tasks = t4_task_registry();
    let controls = mock_controls_ok();
    let noisy_indices: Vec<usize> = tasks
        .iter()
        .enumerate()
        .filter_map(|(idx, t)| (t.regime == T4Regime::Noisy).then_some(idx))
        .collect();
    assert_eq!(noisy_indices.len(), 10);

    // Single Noisy task with 7/100 (7%) regret_ca = 0.06 (> 0.05) passes per-task FWER
    // (93/100 >= 0.90) and keeps pooled Noisy-stratum p95 <= 0.05 (7/1000 = 0.7%).
    let mut single_task_cliff_owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
        .iter()
        .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
        .collect();
    let first_noisy = noisy_indices[0];
    // Spread 7 failures across all 5 banks (2, 2, 1, 1, 1) so bank homogeneity passes.
    for seed_idx in [0, 1, 20, 21, 40, 60, 80] {
        single_task_cliff_owned[first_noisy][seed_idx].target_kt_regret_ca = 0.06;
    }
    let single_refs: Vec<Vec<&PairedTransferCaseOutcome>> = single_task_cliff_owned
        .iter()
        .map(|row| row.iter().collect())
        .collect();
    let single_ctx = EvalSlice {
        tasks: &tasks,
        outcomes_by_task: &single_refs,
        controls: &controls,
        banks: 5,
        seeds_per_bank: 20,
        enforce_pooled_cp: true,
    };
    let single_g5 = evaluate_g4c5(single_ctx);
    assert!(single_g5.passed, "{:?}", single_g5.failures);

    // 6/100 episodes per Noisy task at regret_ca = 0.06 (60/1000 = 6% pooled) still passes
    // per-task FWER (94/100 >= 0.90) but breaches pooled Noisy-stratum p95 <= 0.05.
    let mut pooled_breach_owned: Vec<Vec<PairedTransferCaseOutcome>> = tasks
        .iter()
        .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
        .collect();
    for &idx in &noisy_indices {
        for seed_idx in [0, 20, 21, 40, 60, 80] {
            pooled_breach_owned[idx][seed_idx].target_kt_regret_ca = 0.06;
        }
    }
    let pooled_refs: Vec<Vec<&PairedTransferCaseOutcome>> = pooled_breach_owned
        .iter()
        .map(|row| row.iter().collect())
        .collect();
    let pooled_ctx = EvalSlice {
        tasks: &tasks,
        outcomes_by_task: &pooled_refs,
        controls: &controls,
        banks: 5,
        seeds_per_bank: 20,
        enforce_pooled_cp: true,
    };
    let pooled_g5 = evaluate_g4c5(pooled_ctx);
    assert!(!pooled_g5.passed);
    assert!(
        pooled_g5
            .failures
            .iter()
            .any(|f| f.contains("Noisy stratum g4c5_regret_ca_p95")),
        "{:?}",
        pooled_g5.failures
    );
}

#[test]
fn g4c1_takes_the_source_conservation_errors_into_its_maximum() {
    let tasks = t4_task_registry();
    let controls = mock_controls_ok();
    let clean: Vec<Vec<PairedTransferCaseOutcome>> = tasks
        .iter()
        .map(|t| (0..100u64).map(|s| mock_case(t, s, true)).collect())
        .collect();
    let gate = |owned: &[Vec<PairedTransferCaseOutcome>]| {
        let refs: Vec<Vec<&PairedTransferCaseOutcome>> =
            owned.iter().map(|row| row.iter().collect()).collect();
        evaluate_g4c1(EvalSlice {
            tasks: &tasks,
            outcomes_by_task: &refs,
            controls: &controls,
            banks: 5,
            seeds_per_bank: 20,
            enforce_pooled_cp: true,
        })
    };
    assert!(gate(&clean).passed);
    for planted in [Some(1e-9), Some(f64::NAN), None] {
        let mut bad = clean.clone();
        bad[0][0].source_a.conservation_err = planted;
        assert!(!gate(&bad).passed, "source_a {planted:?}");
        let mut bad = clean.clone();
        let mut source_b = bad[0][0].source_a.clone();
        source_b.conservation_err = planted;
        bad[0][0].source_b = Some(source_b);
        assert!(!gate(&bad).passed, "source_b {planted:?}");
    }
}
