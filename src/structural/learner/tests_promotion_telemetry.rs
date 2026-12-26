use super::*;
use crate::harness::t4_tasks::SourcePromotionTelemetry;
use crate::structural::ActionMode;
use crate::structural::promotion::ConsolidationTelemetry;
use crate::structural::promotion::tests::build_three_copy_4node_circuit;
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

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

#[test]
fn umq1_sleep_consolidation_reconsiders_after_full_saturated_buffer_replacement() {
    let mut source = saturated_fixture();
    let cap = source.fact_buffer.len();
    let epoch_before = source.editable.structure_epoch();

    // 1. Run consolidation to completion with no promotion committed -> latch set.
    evaluate_segment(&mut source, &[]);
    assert_eq!(source.consolidation_telemetry().promotion_evaluations, 1);
    assert_eq!(source.consolidation_telemetry().promotions_committed, 0);
    assert!(source.last_completed_consolidation_key.is_some());

    // 2. Re-invoke with genuinely unchanged inputs -> memoization suppresses re-evaluation.
    evaluate_segment(&mut source, &[]);
    assert_eq!(source.consolidation_telemetry().promotion_evaluations, 1);

    // 3. Push enough wake frames to replace the full saturated buffer at unchanged
    //    structure_epoch and fact_buffer.len().
    let version_before = source.fact_buffer.content_version();
    for offset in 0..cap as u64 {
        assert!(
            source
                .fact_buffer
                .push_frame_with_state(&[(offset + 3) % 16], 0, &[])
        );
    }
    assert_eq!(source.editable.structure_epoch(), epoch_before);
    assert_eq!(source.fact_buffer.len(), cap);
    assert_eq!(source.fact_buffer.evictions(), cap as u64);
    assert_eq!(
        source.fact_buffer.content_version(),
        version_before + (cap as u64)
    );

    // 4. Re-invoke consolidation -> latch invalidated by content_version change; reconsidered.
    evaluate_segment(&mut source, &[]);
    assert_eq!(source.consolidation_telemetry().promotion_evaluations, 2);
}

/// A grounded learner with nothing to promote and a full fact buffer.
fn saturated_fixture() -> ArkheLearner {
    // Single-channel grounded circuit with no repeated cones so consolidation completes with
    // 0 promotions committed and arms `last_completed_consolidation_key`.
    let width = Width::new(4).unwrap();
    let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let sp = circuit.add_node(Primitive::Split);
    let add = circuit.add_node(Primitive::Add);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let cap = 16usize;
    let mut fb = FactBuffer::new(1, cap);
    for t in 0..cap as u64 {
        assert!(!fb.push_frame_with_state(&[t % 16], 0, &[]));
    }
    let editable = EditableCircuit::new(
        circuit,
        EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        },
    )
    .unwrap();
    let mut source = ArkheLearner::from_editable(
        editable,
        GrowthConfig {
            consolidation_enabled: true,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
        SeedBank::new(0),
    )
    .unwrap();
    source.fact_buffer = fb;
    ground_port(&mut source, 0);
    assert_eq!(source.fact_buffer.len(), cap);
    assert_eq!(source.fact_buffer.evictions(), 0);
    source
}

/// The promotion fixture, grounded on every port, with interventional state and no entry.
fn interventional_fixture() -> ArkheLearner {
    let mut learner = source_fixture();
    for port in 0..3 {
        ground_port(&mut learner, port);
    }
    learner.set_action_mode(ActionMode::EpistemicGuided, &[], 2_000);
    learner
}

/// `Eqz(in_p)` on every port: laws the promotion candidate does not compute.
fn eqz_laws() -> Circuit {
    let mut c = Circuit::new(Width::new(4).unwrap(), 3, 3, WireDelayMode::Combinational);
    for channel in 0..3 {
        let node = c.add_node(Primitive::Eqz);
        c.connect(
            SignalSource::BoundaryIn(channel),
            SignalSink::NodeIn { node, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node, port: 0 },
            SignalSink::BoundaryOut(channel),
        );
    }
    c
}

/// One observed tick of the tests of the laws of `hypotheses`. After 64 passive ticks every other
/// sample of channel 0 is an override of 1, and port 0 then observes 4, as `4 * in0` says. The
/// tested laws predict 0, so only port 0's is refuted.
fn probe_tick(learner: &mut ArkheLearner, hypotheses: &Circuit) {
    let mut state = learner.actions.take().expect("state");
    let u = state.ticks();
    assert!(u < 200, "no refutation or no tail");
    let masked = u64::from(u >= 64 && u.is_multiple_of(2));
    let x0 = match u {
        0..64 => 0,
        _ if masked == 1 => 1,
        _ => 4,
    };
    let pending = state.begin_tick(hypotheses, &[], true, masked, |_, _| 0);
    let observed = [x0, 0, 0];
    let ports = usize::from(hypotheses.num_outputs());
    state.finish_tick(&pending, &observed[..ports], |_| Width::new(4).unwrap());
    state.store_complete_entries();
    learner.actions = Some(state);
}

/// Ticks until port 0 has a pending entry.
fn refute_port_0(learner: &mut ArkheLearner, hypotheses: &Circuit) {
    while !learner.port_growth_pending(0) {
        probe_tick(learner, hypotheses);
    }
}

/// Ticks until the pending entry of port 0 is stored.
fn resolve_port_0(learner: &mut ArkheLearner, hypotheses: &Circuit) {
    while learner.port_growth_pending(0) {
        probe_tick(learner, hypotheses);
    }
    assert_eq!(learner.counterexamples(0).len(), 1);
}

/// `[calls, with entry, excluded, pending, unpaid]` of the promotion gate.
fn gate_counters(learner: &ArkheLearner) -> [u64; 5] {
    let t = learner.consolidation_telemetry();
    [
        t.promotion_gate_calls,
        t.promotion_gate_calls_with_entry,
        t.promotion_gate_rejected_excluded,
        t.promotion_gate_rejected_pending,
        t.promotion_gate_rejected_unpaid,
    ]
}

fn assert_promotions(learner: &ArkheLearner, committed: u64) {
    let t = learner.consolidation_telemetry();
    assert_eq!(t.promotion_evaluations_accepted, 1, "no winner to judge");
    assert_eq!(t.promotions_committed, committed);
    assert_eq!(learner.promotion_archives().len() as u64, committed);
}

#[test]
fn promotion_gate_paired_no_entry_stored_and_pending() {
    let base = interventional_fixture();
    let live = base.editable.circuit().clone();

    let mut free = base.clone();
    evaluate_segment(&mut free, &[]);
    assert_promotions(&free, 1);
    assert_eq!(gate_counters(&free), [1, 0, 0, 0, 0]);

    let mut pending = base.clone();
    refute_port_0(&mut pending, &live);
    let mut stored = pending.clone();
    evaluate_segment(&mut pending, &[]);
    assert_promotions(&pending, 0);
    assert_eq!(gate_counters(&pending), [1, 1, 0, 1, 0]);

    resolve_port_0(&mut stored, &live);
    evaluate_segment(&mut stored, &[]);
    assert_promotions(&stored, 0);
    assert_eq!(gate_counters(&stored), [1, 1, 1, 0, 0]);
}

#[test]
fn promotion_gate_counts_an_unpaid_replay() {
    let mut learner = interventional_fixture();
    refute_port_0(&mut learner, &eqz_laws());
    resolve_port_0(&mut learner, &eqz_laws());
    let circuit = learner.editable.circuit().clone();
    let map: Vec<_> = (0..circuit.node_count())
        .map(|n| Some(NodeId(n as u32)))
        .collect();
    learner.episode_node_eval_envelope = Some((0, Some(0)));
    assert!(!learner.admits_promotion(&circuit, &map));
    assert_eq!(gate_counters(&learner), [1, 1, 0, 0, 1]);
    assert_eq!(
        learner
            .consolidation_telemetry()
            .consolidation_budget_exhausted,
        1
    );
}

#[test]
fn promotion_refused_while_pending_is_retried_once_the_entry_resolves() {
    let mut learner = interventional_fixture();
    refute_port_0(&mut learner, &eqz_laws());
    evaluate_segment(&mut learner, &[]);
    assert_promotions(&learner, 0);
    assert_eq!(gate_counters(&learner), [1, 1, 0, 1, 0]);
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 1);

    resolve_port_0(&mut learner, &eqz_laws());
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 2);
    assert_eq!(learner.consolidation_telemetry().promotions_committed, 1);
    assert_eq!(learner.promotion_archives().len(), 1);
    assert_eq!(gate_counters(&learner), [2, 2, 0, 1, 0]);
}

#[test]
fn consolidation_key_changes_only_with_a_counterexample_entry() {
    let mut learner = saturated_fixture();
    let live = learner.editable.circuit().clone();
    evaluate_segment(&mut learner, &[]);
    let key = learner.last_completed_consolidation_key.expect("latched");

    learner.set_action_mode(ActionMode::EpistemicGuided, &[], 2_000);
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 1);
    learner.last_completed_consolidation_key = None;
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.last_completed_consolidation_key, Some(key));
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 2);

    refute_port_0(&mut learner, &live);
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 3);
    let pending_key = learner.last_completed_consolidation_key.expect("latched");
    assert_ne!(pending_key, key);

    resolve_port_0(&mut learner, &live);
    evaluate_segment(&mut learner, &[]);
    assert_eq!(learner.consolidation_telemetry().promotion_evaluations, 4);
    let stored_key = learner.last_completed_consolidation_key.expect("latched");
    assert!(stored_key != key && stored_key != pending_key);
}

#[test]
fn promotion_gate_counters_are_not_serialized() {
    let counted = ConsolidationTelemetry {
        promotion_gate_calls: 1,
        promotion_gate_calls_with_entry: 1,
        promotion_gate_rejected_excluded: 1,
        promotion_gate_rejected_pending: 1,
        promotion_gate_rejected_unpaid: 1,
        ..ConsolidationTelemetry::default()
    };
    assert_eq!(
        serde_json::to_value(&counted).unwrap(),
        serde_json::to_value(ConsolidationTelemetry::default()).unwrap()
    );
}

#[test]
fn promotion_replay_is_within_its_reserve() {
    let mut learner = interventional_fixture();
    let comparators = |l: &ArkheLearner| l.editable.economy().comparators().to_vec();
    let empty = learner.actions.as_ref().expect("state");
    assert_eq!(empty.replay_reserve(&comparators(&learner)), (0, 0));
    refute_port_0(&mut learner, &eqz_laws());
    resolve_port_0(&mut learner, &eqz_laws());
    let circuit = learner.editable.circuit().clone();
    let map: Vec<_> = (0..circuit.node_count())
        .map(|n| Some(NodeId(n as u32)))
        .collect();
    let state = learner.actions.as_ref().expect("state");
    let (frames, law_frames) = state.replay_reserve(&comparators(&learner));
    let before = learner.compute_ledger.candidate_replay_node_evals;
    let _ = learner.admits_promotion(&circuit, &map);
    let charged = learner.compute_ledger.candidate_replay_node_evals - before;
    assert!(charged > 0);
    assert!(charged <= circuit.node_count() as u64 * frames + law_frames);
}
