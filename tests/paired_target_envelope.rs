use std::sync::OnceLock;

use arkhe::env::FiniteStateSpec;
use arkhe::harness::oracle::PortLanguageOracle;
use arkhe::harness::t4_tasks::{T4TaskPairSpec, t4_task_registry};
use arkhe::harness::transfer_runner::{
    HoistedSourceEntry, PairedTransferCaseOutcome, SourceCacheKey, TargetEnvelopeFactor,
    run_paired_target_envelope_intervention, run_t4_seed_batch, summarize_and_trace,
};
use std::collections::BTreeMap;

struct Fixture {
    task: T4TaskPairSpec,
    spec: FiniteStateSpec,
    oracle: PortLanguageOracle,
    cache: BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    canonical: PairedTransferCaseOutcome,
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let task = t4_task_registry()
            .into_iter()
            .find(|task| task.id == "T4:SpatialCA:k1:clean")
            .expect("fixed SpatialCA k=1 clean fixture");
        let spec = task
            .target
            .to_clean_finite_state_spec()
            .expect("fixed clean target spec");
        let oracle = PortLanguageOracle::from_clean_spec(&spec);
        let tasks = vec![task.clone()];
        let (cache, outcomes) = run_t4_seed_batch(&tasks, 0, 1, false);
        let canonical = outcomes
            .into_iter()
            .next()
            .expect("canonical fixed-seed outcome");
        Fixture {
            task,
            spec,
            oracle,
            cache,
            canonical,
        }
    })
}

#[test]
fn factor_one_is_exact_canonical_runner_identity_including_predicates_and_counters() {
    let f = fixture();
    let paired = run_paired_target_envelope_intervention(
        &f.task,
        &f.spec,
        &f.oracle,
        0,
        &f.cache,
        TargetEnvelopeFactor::Identity,
    )
    .expect("canonical references are usable");

    assert_eq!(
        serde_json::to_value(&paired.baseline).unwrap(),
        serde_json::to_value(&f.canonical).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&paired.intervention).unwrap(),
        serde_json::to_value(&f.canonical).unwrap()
    );
    assert_eq!(
        serde_json::to_value(paired.baseline.arm_a.cliff).unwrap(),
        serde_json::to_value(f.canonical.arm_a.cliff).unwrap()
    );
    assert_eq!(
        paired.intervention.hindsight_wake_parity_ok,
        f.canonical.hindsight_wake_parity_ok
    );
    assert_eq!(
        paired.intervention.zero_subsidy_contained,
        f.canonical.zero_subsidy_contained
    );
    assert_eq!(
        paired.intervention.strict_beat_ab,
        f.canonical.strict_beat_ab
    );

    let (canonical_summary, canonical_trace) =
        summarize_and_trace("identity_canonical", std::slice::from_ref(&f.canonical));
    let (paired_summary, paired_trace) = summarize_and_trace(
        "identity_canonical",
        std::slice::from_ref(&paired.intervention),
    );
    assert_eq!(
        serde_json::to_value(canonical_summary).unwrap(),
        serde_json::to_value(paired_summary).unwrap()
    );
    assert_eq!(
        serde_json::to_value(canonical_trace).unwrap(),
        serde_json::to_value(paired_trace).unwrap()
    );
}

#[test]
fn factor_two_preserves_pairing_and_reports_frozen_actual_caps_and_work() {
    let f = fixture();
    let paired = run_paired_target_envelope_intervention(
        &f.task,
        &f.spec,
        &f.oracle,
        0,
        &f.cache,
        TargetEnvelopeFactor::Double,
    )
    .expect("factor-two caps are usable");

    let a = f.canonical.arm_a.raw_total_node_evals;
    let b = f.canonical.arm_b.raw_total_node_evals;
    let max_ab = a.max(b);
    let caps = paired.intervention_observation.caps;
    assert_eq!(caps.raw_a1, a);
    assert_eq!(caps.raw_b1, b);
    assert_eq!(caps.arm_b_cap, 2 * a);
    assert_eq!(caps.arm_c_cap, 2 * max_ab);

    assert_eq!(
        serde_json::to_value(&paired.intervention.arm_a).unwrap(),
        serde_json::to_value(&f.canonical.arm_a).unwrap(),
        "Arm A must be reused exactly"
    );
    assert_eq!(paired.intervention.task_id, paired.baseline.task_id);
    assert_eq!(paired.intervention.seed, paired.baseline.seed);
    assert_eq!(paired.intervention.horizon, paired.baseline.horizon);
    assert!(paired.intervention.common_stream_digest_identical);
    assert_eq!(
        paired.intervention.arm_a.common_digest,
        paired.baseline.arm_a.common_digest
    );
    assert_eq!(
        serde_json::to_value(&paired.intervention.source_a).unwrap(),
        serde_json::to_value(&paired.baseline.source_a).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&paired.intervention.source_b).unwrap(),
        serde_json::to_value(&paired.baseline.source_b).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&paired.intervention.arm_b_sources).unwrap(),
        serde_json::to_value(&paired.baseline.arm_b_sources).unwrap()
    );

    let obs_b = paired.intervention_observation.arm_b;
    let obs_c = paired.intervention_observation.arm_c;
    assert_eq!(obs_b.requested_cap, 2 * a);
    assert_eq!(obs_b.actual_cap, Some(2 * a));
    assert_eq!(obs_c.requested_cap, 2 * max_ab);
    assert_eq!(obs_c.actual_cap, Some(2 * max_ab));
    assert_eq!(
        obs_b.actual_work,
        paired.intervention.arm_b.raw_total_node_evals
    );
    assert_eq!(
        obs_c.actual_work,
        paired.intervention.arm_c.raw_total_node_evals
    );
    assert_eq!(obs_b.requested_cap_excess_over_equal_compute, a);
    assert_eq!(obs_b.actual_cap_excess_over_equal_compute, Some(a));
    assert_eq!(obs_c.requested_cap_excess_over_equal_compute, max_ab);
    assert_eq!(obs_c.actual_cap_excess_over_equal_compute, Some(max_ab));
    assert_eq!(
        obs_b.cap_overrun,
        Some(obs_b.actual_work.saturating_sub(2 * a))
    );
    assert_eq!(
        obs_c.cap_overrun,
        Some(obs_c.actual_work.saturating_sub(2 * max_ab))
    );
    assert_eq!(
        paired.intervention.hindsight_wake_parity_ok,
        paired.intervention.arm_b.raw_total_node_evals <= a
            && paired.intervention.arm_c.raw_total_node_evals <= a
    );

    for target in [
        paired.intervention.arm_b.target.as_ref(),
        paired.intervention.arm_c.target.as_ref(),
    ] {
        let target = target.expect("canonical target telemetry");
        let growth = target
            .ports
            .iter()
            .filter_map(|port| port.growth.as_ref())
            .collect::<Vec<_>>();
        assert!(
            growth.iter().any(|port| {
                port.stage2_eval_caps.bounded_observations > 0
                    || port.stage3_eval_caps.bounded_observations > 0
                    || port.surgery_eval_caps.bounded_observations > 0
            }),
            "at least one actual derived stage cap must be observed"
        );
        for port in growth {
            for derived in [
                port.stage2_eval_caps,
                port.stage3_eval_caps,
                port.surgery_eval_caps,
            ] {
                assert_eq!(
                    derived.observations,
                    derived
                        .bounded_observations
                        .saturating_add(derived.unbounded_observations)
                );
                if let Some(cap) = derived.max_cap {
                    assert!(cap <= target.episode_envelope_cap.unwrap());
                }
            }
        }
    }
}
