use super::*;
use crate::structural::GrowthConfig;
use crate::structural::growth::SproutTelemetry;

fn fixed_spatial_seed0() -> (
    T4TaskPairSpec,
    FiniteStateSpec,
    PortLanguageOracle,
    CommonEvalStream,
    HoistedSourceEntry,
) {
    let task = t4_task_registry()
        .into_iter()
        .find(|task| {
            task.width.bits() == 1
                && task.regime == T4Regime::Clean
                && task.family == T4Family::SpatialCa
        })
        .unwrap();
    let spec = task.target.to_clean_finite_state_spec().unwrap();
    let oracle = PortLanguageOracle::from_clean_spec(&spec);
    let stream = build_common_eval_stream(&task.target, 0, COMMON_EVAL_WINDOW_TICKS);
    let source = run_hoisted_source(&task.source_a, 0);
    (task, spec, oracle, stream, source)
}

#[test]
fn wp1_exit_source_rejection_is_attempted_not_missing() {
    let (_task, _spec, _oracle, _stream, source) = fixed_spatial_seed0();
    let promotion = source
        .outcome
        .source_promotion
        .as_ref()
        .expect("runner emits source telemetry");
    assert!(promotion.consolidation.promotion_evaluations > 0);
    assert!(promotion.consolidation.promotion_candidates_checked > 0);
    assert!(promotion.consolidation.promotions_rejected_gate1_loopback > 0);
    assert_eq!(source.outcome.promotions_committed, 1);
    assert!(
        promotion
            .committed_net_mdl_gain_bits
            .is_some_and(|gain| gain > 0.0)
    );
    assert!(serde_json::to_value(&source.outcome).is_ok());
}

#[test]
fn wp1_exit_no_target_macro_attempt_is_explicit() {
    let (task, spec, oracle, stream, _source) = fixed_spatial_seed0();
    let outcome = run_arm_a_target(&task.target, &spec, &oracle, &stream, 0);
    let target = outcome
        .target
        .as_ref()
        .expect("runner emits target telemetry");

    assert!(!outcome.locked_at_end);
    assert_eq!(target.target_macro_sprout_attempts, 0);
    assert_eq!(target.target_macro_sprout_accepted, 0);
    assert_eq!(target.post_binding_lock_result, None);
    assert_eq!(target.post_binding_lock_time, None);
    assert_eq!(target.ports.len(), 1);
    let port = &target.ports[0];
    let growth = port
        .growth
        .as_ref()
        .expect("requested runner port observed");
    assert_eq!(growth.macro_sprout_attempts, 0);
    assert_eq!(growth.macro_sprout_accepted, 0);
    assert_eq!(port.episode_envelope_consumed_node_evals, None);
    assert_eq!(port.locked_at_end, Some(false));
    assert!(serde_json::to_value(&outcome).is_ok());
}

#[test]
fn wp1_exit_accepted_target_macro_with_failed_lock() {
    let (task, spec, oracle, _stream, source) = fixed_spatial_seed0();
    let mut target_spec = task.target.clone();
    target_spec.target_ports = vec![1, 2];
    let stream = build_common_eval_stream(&target_spec, 0, COMMON_EVAL_WINDOW_TICKS);
    let arm_a = run_arm_a_target(&target_spec, &spec, &oracle, &stream, 0);
    let cap = arm_a
        .raw_total_node_evals
        .max(derived_active_target_eval_floor(
            &target_spec,
            &GrowthConfig::default(),
        ));
    let detail = run_transferred_target_arm_detailed(
        &target_spec,
        &spec,
        &oracle,
        &stream,
        0,
        source.library,
        cap,
    );
    let target = detail
        .outcome
        .target
        .as_ref()
        .expect("runner emits target telemetry");

    assert!(target.target_macro_sprout_accepted > 0);
    assert!(!detail.outcome.locked_at_end);
    assert_eq!(target.post_binding_lock_result, Some(false));
    assert_eq!(target.post_binding_lock_time, None);
    assert_eq!(target.ports.len(), 2);
    assert_eq!(target.ports[0].port, 1);
    assert_eq!(target.ports[0].locked_at_end, Some(false));
    assert_eq!(target.ports[1].port, 2);
    assert_eq!(target.ports[1].locked_at_end, Some(true));
    assert_eq!(target.ports[1].post_binding_lock_result, Some(true));
    assert!(target.ports[1].post_binding_lock_time.is_some());
    assert!(
        target
            .ports
            .iter()
            .all(|port| port.episode_envelope_consumed_node_evals.is_none())
    );
    assert!(serde_json::to_value(&detail.outcome).is_ok());
}

#[test]
fn wp1_exit_accepted_target_macro_with_successful_lock() {
    let (task, spec, oracle, stream, source) = fixed_spatial_seed0();
    let arm_a = run_arm_a_target(&task.target, &spec, &oracle, &stream, 0);
    let cap = arm_a
        .raw_total_node_evals
        .max(derived_active_target_eval_floor(
            &task.target,
            &GrowthConfig::default(),
        ));
    let detail = run_transferred_target_arm_detailed(
        &task.target,
        &spec,
        &oracle,
        &stream,
        0,
        source.library,
        cap,
    );
    let target = detail
        .outcome
        .target
        .as_ref()
        .expect("runner emits target telemetry");

    assert!(target.target_macro_sprout_attempts > 0);
    assert!(target.target_macro_sprout_accepted > 0);
    assert!(target.target_wake_macro_calls > 0);
    assert!(detail.outcome.locked_at_end);
    assert_eq!(target.post_binding_lock_result, Some(true));
    assert_eq!(target.post_binding_lock_time, Some(64));
    assert_eq!(target.ports.len(), 1);
    assert_eq!(target.ports[0].locked_at_end, Some(true));
    assert_eq!(target.ports[0].post_binding_lock_result, Some(true));
    assert_eq!(target.ports[0].post_binding_lock_time, Some(64));
    assert_eq!(target.ports[0].episode_envelope_consumed_node_evals, None);
    assert!(serde_json::to_value(&detail.outcome).is_ok());
}

#[test]
fn post_binding_time_ignores_a_pre_binding_lock() {
    let mut learner = crate::structural::learner::wp1_no_macro_attempt_fixture();
    let mut trace = PostBindingLockTrace::new(&[1]);
    telemetry::observe_post_binding_results(&mut trace, &learner, &[Some(true)]);
    assert_eq!(trace.result, None);
    assert_eq!(trace.time, None);

    learner.m4c_telemetry_mut().macro_sprout_accepted = 1;
    telemetry::observe_post_binding_results(&mut trace, &learner, &[Some(true)]);
    assert_eq!(trace.result, Some(true));
    assert_eq!(
        trace.time,
        Some(learner.compute_ledger().total_substrate_ticks())
    );

    telemetry::observe_post_binding_results(&mut trace, &learner, &[Some(false)]);
    assert_eq!(trace.result, Some(false));
    assert_eq!(trace.time, None);
}

#[test]
fn missing_requested_port_and_lock_observation_stay_unavailable() {
    let (task, spec, oracle, _stream, source) = fixed_spatial_seed0();
    let mut target_spec = task.target.clone();
    target_spec.target_ports = vec![9];
    let stream = build_common_eval_stream(&target_spec, 0, COMMON_EVAL_WINDOW_TICKS);
    let detail = run_transferred_target_arm_detailed(
        &target_spec,
        &spec,
        &oracle,
        &stream,
        0,
        source.library,
        u64::MAX,
    );
    let target = detail.outcome.target.as_ref().unwrap();
    assert_eq!(target.ports.len(), 1);
    assert_eq!(target.ports[0].port, 9);
    assert_eq!(target.ports[0].growth, None);
    assert_eq!(target.ports[0].replay_ticks_consumed, None);
    assert_eq!(target.ports[0].locked_at_end, None);
    assert_eq!(target.ports[0].post_binding_lock_result, None);
}

#[test]
fn historical_growth_telemetry_deserializes_candidate_rejections_as_unknown() {
    let complete = SproutTelemetry::default();
    let mut historical = serde_json::to_value(complete).unwrap();
    historical
        .as_object_mut()
        .unwrap()
        .remove("candidate_rejections");
    let telemetry: SproutTelemetry = serde_json::from_value(historical).unwrap();
    assert_eq!(telemetry.candidate_rejections, None);
    assert_eq!(
        complete.candidate_rejections,
        Some(crate::structural::growth::CandidateRejectionTelemetry::default())
    );
}

#[test]
fn historical_transfer_outcome_deserializes_missing_target_as_unknown() {
    let h = CommonHorizonScore {
        horizon: 1,
        l_palette_bits: 0.0,
        l_circuit_given_palette_bits: 0.0,
        l_facts_given_circuit_bits: 0.0,
        l_corroboration_given_circuit_bits: 0.0,
        l_total_bits: 0.0,
        target_kt_bits: 0.0,
        target_clean_zero_error: false,
        atomic_vs_expanded_mismatches: 0,
    };
    let outcome = TransferArmOutcome {
        ticks_total: 1,
        raw_total_node_evals: 1,
        consolidation_node_evals: 0,
        t_lock: None,
        locked_at_end: false,
        conservation_err: 0.0,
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
        initial_palette_size: 0,
        final_palette_size: 0,
        active_distinct_source_families: 0,
        active_max_reuse_depth: 0,
        level2_min_net_savings_bits: None,
        unrelated_entries_retired: false,
        common_digest: String::new(),
        common_horizons: [h; 3],
        common_stream_nonneg_mdl: true,
        target: Some(TargetArmTelemetry::default()),
        events: Default::default(),
    };
    let mut historical = serde_json::to_value(outcome).unwrap();
    historical.as_object_mut().unwrap().remove("target");
    let decoded: TransferArmOutcome = serde_json::from_value(historical).unwrap();
    assert_eq!(decoded.target, None);
}

#[test]
fn a_source_episode_that_promotes_reports_a_finite_conservation_error() {
    let task = t4_task_registry()
        .into_iter()
        .find(|task| {
            task.width.bits() == 1
                && task.regime == T4Regime::Clean
                && task.family == T4Family::SpatialCa
        })
        .unwrap();
    for seed in 0..=19 {
        let outcome = run_hoisted_source(&task.source_a, seed).outcome;
        assert!(outcome.promotions_committed > 0, "seed {seed}");
        let err = outcome.conservation_err.expect("audited source");
        assert!(err <= M4C_CONSERVATION_TOL, "seed {seed}: {err}");
    }
}
