use super::*;
use crate::harness::t4_tasks::SourcePromotionTelemetry;
use crate::structural::promotion::tests::build_three_copy_4node_circuit;

fn source_fixture() -> ArkheLearner {
    let (circuit, facts) = build_three_copy_4node_circuit(false);
    let editable = EditableCircuit::new(
        circuit,
        EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        },
    )
    .unwrap();
    let mut learner = ArkheLearner::from_editable(
        editable,
        GrowthConfig {
            consolidation_enabled: true,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
        SeedBank::new(0),
    )
    .unwrap();
    learner.fact_buffer = facts;
    learner
}

fn evaluate_segment(learner: &mut ArkheLearner, disagreements: &[u64]) {
    let mut mapping: Vec<_> = (0..learner.editable.circuit().node_count())
        .map(|n| Some(NodeId(n as u32)))
        .collect();
    learner.run_sleep_consolidation(
        SleepSchedule::ConsistencyOnly,
        &std::collections::BTreeMap::new(),
        disagreements,
        &[false, false, false],
        false,
        None,
        &[],
        &mut mapping,
    );
}

pub(crate) fn wp1_source_rejection_fixture() -> SourcePromotionTelemetry {
    let mut source = source_fixture();
    evaluate_segment(&mut source, &[1]);
    source_observation(&source)
}

fn source_observation(learner: &ArkheLearner) -> SourcePromotionTelemetry {
    SourcePromotionTelemetry::from_observations(
        learner.consolidation_telemetry(),
        learner.promotion_archives(),
    )
}

fn ground_port(source: &mut ArkheLearner, port: usize) {
    for value in 0..3 {
        source
            .editable
            .economy_mut()
            .port_scorer_mut(port)
            .observe(value, value);
    }
    assert!(source.channel_is_grounded(port));
}

#[test]
fn source_promotion_telemetry_distinguishes_no_attempt_disagreement_and_other_gate1() {
    let source = source_fixture();
    let no_attempt = source_observation(&source);
    assert_eq!(no_attempt.consolidation.promotion_evaluations, 0);
    assert_eq!(
        no_attempt.consolidation.promotions_rejected_gate1_loopback,
        0
    );
    assert_eq!(no_attempt.committed_net_mdl_gain_bits, Some(0.0));

    let mut disagreement = source.clone();
    evaluate_segment(&mut disagreement, &[1]);
    let rejected = source_observation(&disagreement);
    assert_eq!(rejected.consolidation.promotion_evaluations, 1);
    assert_eq!(rejected.consolidation.promotion_candidates_checked, 0);
    assert_eq!(rejected.consolidation.promotions_rejected_gate1_loopback, 1);
    assert_eq!(
        rejected
            .consolidation
            .promotions_rejected_observed_disagreement,
        1
    );
    assert_eq!(rejected.consolidation.promotion_evaluations_accepted, 0);
    assert_eq!(rejected.consolidation.promotions_committed, 0);

    let mut ungrounded = source;
    evaluate_segment(&mut ungrounded, &[]);
    let rejected = source_observation(&ungrounded);
    assert_eq!(rejected.consolidation.promotion_evaluations, 1);
    assert_eq!(rejected.consolidation.promotions_rejected_gate1_loopback, 1);
    assert_eq!(
        rejected
            .consolidation
            .promotions_rejected_observed_disagreement,
        0
    );
    assert_eq!(rejected.consolidation.promotion_segment_no_agreement, 1);
    assert_eq!(rejected.committed_net_mdl_gain_bits, Some(0.0));
}

#[test]
fn source_promotion_candidate_guard_rejection_is_not_no_attempt() {
    let mut source = source_fixture();
    ground_port(&mut source, 0);
    ground_port(&mut source, 1);
    evaluate_segment(&mut source, &[]);
    let observation = source_observation(&source);
    assert_eq!(observation.consolidation.promotion_evaluations, 1);
    assert!(observation.consolidation.promotion_candidates_checked > 0);
    assert!(
        observation
            .consolidation
            .promotion_candidate_ungrounded_or_immature
            > 0
    );
    assert_eq!(observation.consolidation.promotion_evaluations_accepted, 0);
    assert_eq!(observation.consolidation.promotions_committed, 0);
}

#[test]
fn source_promotion_telemetry_records_actual_commit_and_mdl_gain() {
    let mut source = source_fixture();
    for port in 0..3 {
        ground_port(&mut source, port);
    }

    evaluate_segment(&mut source, &[]);
    let observation = source_observation(&source);
    assert_eq!(observation.consolidation.promotion_evaluations, 1);
    assert!(observation.consolidation.promotion_candidates_checked > 0);
    assert_eq!(observation.consolidation.promotion_evaluations_accepted, 1);
    assert_eq!(observation.consolidation.promotions_committed, 1);
    assert_eq!(source.promotion_archives().len(), 1);
    let gain = observation.committed_net_mdl_gain_bits.unwrap();
    assert!(gain.is_finite() && gain > 0.0);
    assert_eq!(
        gain,
        source.promotion_archives()[0]
            .gate3_mdl_ledger
            .savings_b_bits
    );
    assert_eq!(observation.consolidation.consolidation_budget_exhausted, 0);
    assert_eq!(source.telemetry().sprout_blocked_max_nodes, 0);

    let mut invalid_archives = source.promotion_archives().to_vec();
    invalid_archives[0].gate3_mdl_ledger.savings_b_bits = f64::NAN;
    let invalid = SourcePromotionTelemetry::from_observations(
        source.consolidation_telemetry(),
        &invalid_archives,
    );
    assert_eq!(invalid.committed_net_mdl_gain_bits, None);
}
