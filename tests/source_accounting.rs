use std::collections::BTreeMap;

use arkhe::config::CliffCountersSummary;
use arkhe::env::{FiniteStateGenerator, NoiseModel};
use arkhe::harness::t4_tasks::{T4Family, T4SourceCensusOutcome, t4_task_registry};
use arkhe::harness::transfer_runner::{
    AuditStatus, HoistedSourceEntry, SourceCacheKey, audit_source_accounting, run_t4_seed_batch,
    select_unrelated_library_with_sources,
};
use arkhe::metrics::MacroDef;
use arkhe::metrics::mdl::{AxiomEntry, AxiomLibrary};
use arkhe::substrate::{Circuit, WireDelayMode};

#[test]
fn synthetic_selection_records_skipped_empty_and_stops_before_unconsulted() {
    let task = t4_task_registry()
        .into_iter()
        .find(|t| t.family == T4Family::SharedTapLfsr)
        .unwrap();
    let mut cache = BTreeMap::new();
    for (id, nonempty) in [
        ("spatial_ca_kernel", false),
        ("modular_eqz_delay", true),
        ("rhythm_kernel", true),
    ] {
        let mut library = AxiomLibrary::new(false);
        if nonempty {
            let def = MacroDef {
                name: id.into(),
                input_arity: 1,
                output_arity: 1,
                wire_delay: WireDelayMode::Combinational,
                body: Circuit::new(task.width, 1, 1, WireDelayMode::Combinational),
            };
            // Selection only inspects emptiness; no learner or verification is run.
            library.entries.push(AxiomEntry::from_level1(def, None, 0));
        }
        let outcome = T4SourceCensusOutcome {
            source_id: id.into(),
            task_id: id.into(),
            width_bits: task.width.bits(),
            regime: task.regime,
            seed: 7,
            noise_identity: Some(task.source_a.noise_identity()),
            source_promotion: None,
            promotions_committed: 0,
            archive_arities: vec![],
            consolidation_budget_exhausted: 0,
            consolidation_node_evals: 0,
            wake_total_node_evals: 0,
            raw_total_node_evals: 0,
            sleep_segments_executed: 0,
            cliff: CliffCountersSummary::default(),
            juvenile_ticks_configured: 0,
            w_diag_configured: 0,
            cones_rejected_markov_blanket: 0,
            certificate_failures: 0,
            palette_entries_count: library.len(),
            conservation_err: Some(0.0),
        };
        cache.insert(
            SourceCacheKey::from_parts(
                id.to_owned(),
                task.width.bits(),
                task.regime,
                task.source_a.noise_identity(),
                7,
            ),
            HoistedSourceEntry {
                outcome,
                library,
                wake_cliff: Some(CliffCountersSummary::default()),
                events: Default::default(),
            },
        );
    }
    let (library, selected, consulted) = select_unrelated_library_with_sources(&task, &cache, 7);
    assert_eq!(library, cache[&consulted[1].key].library);
    assert_eq!(selected[0].source_id, "modular_eqz_delay");
    assert_eq!(
        consulted
            .iter()
            .map(|item| item.key.source_id.as_str())
            .collect::<Vec<_>>(),
        ["spatial_ca_kernel", "modular_eqz_delay"]
    );
    assert_eq!(
        library,
        arkhe::harness::transfer_runner::select_unrelated_library(&task, &cache, 7)
    );
    cache.remove(&consulted[0].key);
    let (_, _, with_absent) = select_unrelated_library_with_sources(&task, &cache, 7);
    assert!(!with_absent[0].present);
    assert!(with_absent[1].present);
}

#[test]
fn batch_cache_shares_exact_noise_identities_and_isolates_distinct_noise_points() {
    let spatial = t4_task_registry()
        .into_iter()
        .find(|task| task.id == "T4:SpatialCA:k1:clean")
        .unwrap();
    let level2 = t4_task_registry()
        .into_iter()
        .find(|task| task.id == "T4:Level2Composite:k1:clean")
        .unwrap();
    let mut distinct = spatial.clone();
    distinct.id = "T4:SpatialCA:k1:clean:noise_point_b".into();
    let channels = distinct
        .source_a
        .build_clean_generator()
        .unwrap()
        .channels();
    distinct.source_a.epsilon = 0.03125;
    distinct.source_a.noise = NoiseModel::IndependentSubstitution {
        epsilon: 0.03125,
        channels: (0..channels).collect(),
    };

    let tasks = [spatial.clone(), level2, distinct.clone()];
    let (cache, outcomes) = run_t4_seed_batch(&tasks, 0, 1, false);
    let baseline_key = SourceCacheKey::from_subtask(&spatial.source_a, 0);
    let distinct_key = SourceCacheKey::from_subtask(&distinct.source_a, 0);
    assert_ne!(baseline_key.noise, distinct_key.noise);
    assert_eq!(
        cache
            .keys()
            .filter(|key| key.source_id == "spatial_ca_kernel")
            .count(),
        2,
        "the baseline SpatialCA and Level2 source share one trajectory; the altered noise point has another"
    );
    assert!(cache.contains_key(&baseline_key));
    assert!(cache.contains_key(&distinct_key));

    let distinct_outcome = outcomes
        .iter()
        .find(|outcome| outcome.task_id == distinct.id)
        .unwrap();
    let distinct_source_key = distinct_outcome
        .source_a
        .noise_identity
        .as_ref()
        .map(|noise| {
            SourceCacheKey::from_parts(
                distinct_outcome.source_a.source_id.clone(),
                distinct_outcome.source_a.width_bits,
                distinct_outcome.source_a.regime,
                noise.clone(),
                distinct_outcome.source_a.seed,
            )
        })
        .unwrap();
    assert_eq!(distinct_source_key, distinct_key);
    let distinct_consulted = distinct_outcome.arm_b_consulted.as_ref().unwrap();
    assert!(distinct_consulted.iter().all(|item| !item.present));
    let baseline_outcome = outcomes
        .iter()
        .find(|outcome| outcome.task_id == spatial.id)
        .unwrap();
    let baseline_consulted = baseline_outcome.arm_b_consulted.as_ref().unwrap();
    for consultation in distinct_consulted {
        if let Some(baseline) = baseline_consulted
            .iter()
            .find(|item| item.key.source_id == consultation.key.source_id)
        {
            assert_ne!(consultation.key.noise, baseline.key.noise);
        }
    }

    let audit = audit_source_accounting(&tasks, &cache, &outcomes);
    assert!(audit.coverage_complete);
    assert!(audit.telemetry_complete);
    assert_ne!(audit.status, AuditStatus::Excluded);
    assert!(audit.require_complete_for_diagnostics().is_ok());
    let distinct_case = audit
        .cases
        .iter()
        .find(|case| case.task_id == distinct.id)
        .unwrap();
    assert_eq!(distinct_case.related, vec![distinct_key]);
    assert!(distinct_case.missing_sources.is_empty());
}
