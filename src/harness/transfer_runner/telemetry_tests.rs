use super::*;

#[test]
fn wp1_exit_source_rejection_is_attempted_not_missing() {
    let consolidation = ConsolidationTelemetry {
        promotion_evaluations: 1,
        promotions_rejected_gate1_loopback: 1,
        promotions_rejected_observed_disagreement: 1,
        ..ConsolidationTelemetry::default()
    };
    let source =
        crate::harness::t4_tasks::SourcePromotionTelemetry::from_observations(&consolidation, &[]);
    assert_eq!(source.consolidation.promotion_evaluations, 1);
    assert_eq!(
        source
            .consolidation
            .promotions_rejected_observed_disagreement,
        1
    );
    assert_eq!(source.committed_net_mdl_gain_bits, Some(0.0));
}

#[test]
fn wp1_exit_no_target_macro_attempt_is_explicit() {
    let mut port = TargetPortTelemetry {
        port: 0,
        locked_at_end: Some(false),
        ..TargetPortTelemetry::default()
    };
    port.growth.candidate_rejections.total = 1;
    port.growth.candidate_rejections.prediction_error = 1;
    port.growth.candidate_rejections.after_observed_disagreement = 1;
    let target = TargetArmTelemetry::from_observations(
        M4cTelemetry::default(),
        None,
        17,
        false,
        None,
        vec![port],
    );
    assert_eq!(target.target_macro_sprout_attempts, 0);
    assert_eq!(target.target_macro_sprout_accepted, 0);
    assert_eq!(target.post_binding_lock_result, None);
    assert_eq!(target.ports[0].growth.candidate_rejections.total, 1);
    assert_eq!(
        target.ports[0].growth.candidate_rejections.prediction_error,
        1
    );
    assert_eq!(
        target.ports[0]
            .growth
            .candidate_rejections
            .after_observed_disagreement,
        1
    );
    assert_eq!(target.ports[0].episode_envelope_consumed_node_evals, None);
}

#[test]
fn wp1_exit_accepted_target_macro_with_failed_lock() {
    let m4c = M4cTelemetry {
        macro_sprout_attempts: 3,
        macro_sprout_accepted: 1,
        target_wake_macro_calls: 2,
        ..M4cTelemetry::default()
    };
    let mut port = TargetPortTelemetry {
        port: 0,
        locked_at_end: Some(false),
        ..TargetPortTelemetry::default()
    };
    port.growth.macro_sprout_accepted = 1;
    port.growth.target_wake_macro_calls = 2;
    let target = TargetArmTelemetry::from_observations(m4c, Some(100), 71, false, None, vec![port]);
    assert_eq!(target.post_binding_lock_result, Some(false));
    assert_eq!(target.post_binding_lock_time, None);
    assert_eq!(target.episode_envelope_consumed_node_evals, Some(71));
    assert_eq!(target.ports[0].episode_envelope_consumed_node_evals, None);
    assert_eq!(target.ports[0].post_binding_lock_result, Some(false));
}

#[test]
fn wp1_exit_accepted_target_macro_with_successful_lock() {
    let m4c = M4cTelemetry {
        macro_sprout_attempts: 1,
        macro_sprout_accepted: 1,
        target_wake_macro_calls: 1,
        ..M4cTelemetry::default()
    };
    let mut port = TargetPortTelemetry {
        port: 1,
        locked_at_end: Some(true),
        ..TargetPortTelemetry::default()
    };
    port.growth.macro_sprout_accepted = 1;
    port.growth.target_wake_macro_calls = 1;
    let target =
        TargetArmTelemetry::from_observations(m4c, Some(200), 99, true, Some(1_234), vec![port]);
    assert_eq!(target.target_wake_macro_calls, 1);
    assert_eq!(target.post_binding_lock_result, Some(true));
    assert_eq!(target.post_binding_lock_time, Some(1_234));
    assert_eq!(target.ports[0].post_binding_lock_result, Some(true));
    assert_eq!(target.ports[0].post_binding_lock_time, Some(1_234));
    assert_eq!(target.ports[0].growth.candidate_replay_node_evals, 0);
}
