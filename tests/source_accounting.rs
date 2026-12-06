use std::collections::BTreeMap;

use arkhe::config::CliffCountersSummary;
use arkhe::harness::t4_tasks::{T4Family, T4SourceCensusOutcome, t4_task_registry};
use arkhe::harness::transfer_runner::{HoistedSourceEntry, select_unrelated_library_with_sources};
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
        };
        cache.insert(
            (id.to_owned(), task.width.bits(), task.regime, 7),
            HoistedSourceEntry {
                outcome,
                library,
                wake_cliff: Some(CliffCountersSummary::default()),
            },
        );
    }
    let (library, selected, consulted) = select_unrelated_library_with_sources(&task, &cache, 7);
    assert_eq!(library, cache[&consulted[1].key].library);
    assert_eq!(selected[0].source_id, "modular_eqz_delay");
    assert_eq!(
        consulted
            .iter()
            .map(|item| item.key.0.as_str())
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
