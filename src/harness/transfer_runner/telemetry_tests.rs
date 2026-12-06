use super::*;
use crate::structural::growth::SproutTelemetry;

#[test]
fn wp1_exit_source_rejection_is_attempted_not_missing() {
    let source =
        crate::structural::learner::tests_promotion_telemetry::wp1_source_rejection_fixture();
    assert_eq!(source.consolidation.promotion_evaluations, 1);
    assert_eq!(source.consolidation.promotion_candidates_checked, 0);
    assert_eq!(
        source
            .consolidation
            .promotions_rejected_observed_disagreement,
        1
    );
    assert_eq!(source.committed_net_mdl_gain_bits, Some(0.0));
    assert!(serde_json::to_value(source).is_ok());
}

#[test]
fn wp1_exit_no_target_macro_attempt_is_explicit() {
    let learner = crate::structural::learner::wp1_no_macro_attempt_fixture();
    let trace = PostBindingLockTrace::new(&[1]);
    let target = TargetArmTelemetry::capture_observed(&learner, &[1], &[Some(false)], &trace);

    assert_eq!(target.target_macro_sprout_attempts, 0);
    assert_eq!(target.target_macro_sprout_accepted, 0);
    assert_eq!(target.post_binding_lock_result, None);
    assert_eq!(target.post_binding_lock_time, None);
    assert_eq!(target.ports.len(), 1);
    let growth = target.ports[0].growth.as_ref().expect("observed port");
    assert_eq!(growth.macro_sprout_attempts, 0);
    assert_eq!(growth.macro_sprout_accepted, 0);
    assert_eq!(target.ports[0].episode_envelope_consumed_node_evals, None);
    assert!(serde_json::to_value(target).is_ok());
}

#[test]
fn wp1_exit_accepted_target_macro_with_failed_lock() {
    let learner = crate::structural::learner::wp1_accepted_macro_fixture();
    assert!(learner.m4c_telemetry().macro_sprout_accepted > 0);
    let mut trace = PostBindingLockTrace::new(&[1]);
    telemetry::observe_post_binding_results(&mut trace, &learner, &[Some(false)]);
    let target = TargetArmTelemetry::capture_observed(&learner, &[1], &[Some(false)], &trace);

    assert_eq!(target.post_binding_lock_result, Some(false));
    assert_eq!(target.post_binding_lock_time, None);
    assert_eq!(target.ports[0].post_binding_lock_result, Some(false));
    assert_eq!(target.ports[0].post_binding_lock_time, None);
    assert_eq!(target.ports[0].episode_envelope_consumed_node_evals, None);
    assert!(serde_json::to_value(target).is_ok());
}

#[test]
fn wp1_exit_accepted_target_macro_with_successful_lock() {
    let learner = crate::structural::learner::wp1_accepted_macro_fixture();
    assert!(learner.m4c_telemetry().macro_sprout_accepted > 0);
    let mut trace = PostBindingLockTrace::new(&[1]);
    telemetry::observe_post_binding_results(&mut trace, &learner, &[Some(true)]);
    let target = TargetArmTelemetry::capture_observed(&learner, &[1], &[Some(true)], &trace);

    assert_eq!(
        target.target_wake_macro_calls,
        learner.m4c_telemetry().target_wake_macro_calls
    );
    assert_eq!(target.post_binding_lock_result, Some(true));
    assert_eq!(
        target.post_binding_lock_time,
        Some(learner.compute_ledger().total_substrate_ticks())
    );
    assert_eq!(target.ports[0].post_binding_lock_result, Some(true));
    assert_eq!(
        target.ports[0].post_binding_lock_time,
        Some(learner.compute_ledger().total_substrate_ticks())
    );
    assert!(serde_json::to_value(target).is_ok());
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
    let learner = crate::structural::learner::wp1_no_macro_attempt_fixture();
    let trace = PostBindingLockTrace::new(&[9]);
    let target = TargetArmTelemetry::capture_observed(&learner, &[9], &[None], &trace);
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
    };
    let mut historical = serde_json::to_value(outcome).unwrap();
    historical.as_object_mut().unwrap().remove("target");
    let decoded: TransferArmOutcome = serde_json::from_value(historical).unwrap();
    assert_eq!(decoded.target, None);
}
