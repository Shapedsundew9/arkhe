use super::*;
use crate::metrics::MacroNode;
use crate::stats::check_milestone_seed_range;
use crate::structural::AXIOM_SET_VERSION;
use crate::substrate::{Circuit, SignalSink};

#[test]
fn explore_m4b_seed_guard_blocks_closed_and_reserved_banks() {
    for blocked in [
        10_000u64, 2_220, 2_419, 2_420, 2_619, 20_300, 20_399, 20_400, 20_499, 30_000, 40_000,
        50_000, 50_100, 60_000, 60_100, 60_199,
    ] {
        assert!(check_milestone_seed_range("explore-m4b", blocked, 1, false).is_err());
        assert!(check_milestone_seed_range("explore-m4b", blocked, 0, false).is_err());
    }
    assert!(check_milestone_seed_range("explore-m4b", 0, 20, false).is_ok());
    assert!(check_milestone_seed_range("explore-m4b", 20, 200, false).is_ok());
}

#[test]
fn explore_m4b_paired_abc_and_common_stream_invariants_hold_on_period6_k1() {
    let task: M4aTaskSpec = m4a0_task_registry()
        .into_iter()
        .find(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
        .expect("Period6_LagRedundancy:k1:clean");
    let spec = task.to_clean_finite_state_spec().unwrap();
    let oracle = PortLanguageOracle::from_clean_spec(&spec);

    let ep1 = run_paired_episode(&task, &spec, &oracle, 0);
    let ep2 = run_paired_episode(&task, &spec, &oracle, 0);

    assert_eq!(ep1.max_tick_diff, 0);
    assert_eq!(ep1.a.ticks_total, task.horizon);
    assert_eq!(ep1.b.ticks_total, task.horizon);
    assert_eq!(ep1.c.ticks_total, task.horizon);
    assert!(
        ep1.raw_eval_diff_c <= 0,
        "C must maintain raw compute parity"
    );
    assert!(ep1.raw_ratio_b <= 1.0 && ep1.raw_ratio_c <= 1.0);
    assert!(ep1.i2_ok && ep1.b.i6_ok && ep1.c.i6_ok && ep1.b.i7_ok && ep1.c.i7_ok);
    assert!(ep1.common_stream_digest_identical);
    assert!(ep1.c.qualifying_h7_discovery);
    assert!(ep1.c.total_wake_macro_calls > 0);
    assert!(ep1.c.first_promotion_wake_tick.is_some());
    assert!(ep1.c.first_wake_call_wake_tick.is_some());
    assert_eq!(ep1.c.archive_recheck_failed, 0);
    assert!(ep1.c.consolidation.promotions_committed >= 1);
    assert_eq!(ep1.c.common_horizons[1].atomic_vs_expanded_mismatches, 0);

    // Identical common stream B-vs-C data & corroboration invariance; structural delta matches promotion B.
    let bc_total = ep1.b.common_horizons[1].l_total_bits - ep1.c.common_horizons[1].l_total_bits;
    let bc_data_diff = (ep1.b.common_horizons[1].l_facts_given_circuit_bits
        - ep1.c.common_horizons[1].l_facts_given_circuit_bits)
        .abs();
    let bc_corr_diff = (ep1.b.common_horizons[1].l_corroboration_given_circuit_bits
        - ep1.c.common_horizons[1].l_corroboration_given_circuit_bits)
        .abs();
    assert!(bc_data_diff < 1e-9);
    assert!(bc_corr_diff < 1e-9);
    assert!(bc_total > 0.0);

    // 100% deterministic across runs & JSON contains no null/NaN/Infinity.
    assert_eq!(
        ep1.c.common_horizons[1].l_total_bits,
        ep2.c.common_horizons[1].l_total_bits
    );
    let row = summarize_task_outcomes(&task, &[ep1]);
    let json = serde_json::to_string(&row).unwrap();
    assert!(!json.contains("null") && !json.contains("NaN") && !json.contains("Infinity"));
}

#[test]
fn archive_state_map_counts_ok_accepts_multi_macro_promotions_and_rejects_mismatches() {
    use crate::structural::{
        DerivationArchiveRecord, FactStatsRecord, FourTermMdlLedger, HeldOriginArchive,
        LoopbackGateEvidence, OriginCausalRole, PromotionArchive,
    };
    use crate::substrate::{NodeId, Primitive, Width, WireDelayMode};
    use crate::verify_m4b::{EquivalenceProofCertificate, PortBijectionSpec};

    let mut base = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let d0 = base.add_node(Primitive::Delay { init: 0 });
    base.connect(
        crate::substrate::SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    base.connect(
        crate::substrate::SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let macro_def = crate::metrics::MacroDef {
        name: "m".to_owned(),
        body: base.clone(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
    };
    let pc = crate::metrics::PaletteCircuit {
        width: Width::BITS_1,
        num_inputs: 1,
        num_outputs: 1,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![macro_def.clone(), macro_def.clone()],
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 1 },
        ],
        edges: vec![],
    };
    let dummy_origin = HeldOriginArchive {
        instance_index: 0,
        host_nodes: vec![NodeId(0)],
        input_edges: vec![],
        output_edges: vec![],
        port_bijection: PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        orig_body: base.clone(),
        causal_role: OriginCausalRole::PrimaryOnly,
    };
    let arch = PromotionArchive {
        schema_version: 1,
        provenance_label: "test".to_owned(),
        promotion_tick: 100,
        original_circuit: base.clone(),
        comparator_sites_before: vec![],
        comparator_sites_after: vec![],
        macro_def,
        palette_macro_id: 1,
        held_origins: vec![dummy_origin.clone()],
        derivation: DerivationArchiveRecord {
            kind: "SemanticSignatureJoin".to_owned(),
            axiom_set_version: AXIOM_SET_VERSION.to_owned(),
            derivation_trace: vec![],
            canonical_key: "k".to_owned(),
        },
        promoted_palette_circuit: pc,
        expanded_after_circuit: base,
        certificates: Vec::<EquivalenceProofCertificate>::new(),
        host_pre_promotion_regs: vec![],
        host_post_promotion_regs: vec![],
        per_call_private_regs: vec![(0, vec![0]), (1, vec![0])],
        gate1_loopback: LoopbackGateEvidence {
            segment_loopback_disagreements: 0,
            active_agreeing_comparators: 0,
            suspended_comparators_on_routes: 0,
            loopback_eval_ticks: 0,
        },
        gate2_fact_stats: FactStatsRecord {
            wake_buffer_frames: 0,
            wake_buffer_fact_means: vec![],
            sleep_loopback_frames: 0,
            sleep_loopback_fact_means: vec![],
            sb_kt_match_required: false,
            sb_kt_match_passed: None,
        },
        gate3_mdl_ledger: FourTermMdlLedger::from_components(
            true, 0.0, 20.0, 10.0, 0.0, 5.0, 10.0, 10.0, 0.0,
        ),
        replay_inputs_and_facts: None,
    };
    // 2-macro promotion: total Call count == 2 == per_call_private_regs.len(),
    // and Call count for palette_macro_id == 1 == held_origins.len().
    assert!(archive_state_map_counts_ok(&arch));

    // Missing private register entry must still fail.
    let mut missing_priv = arch.clone();
    missing_priv.per_call_private_regs.pop();
    assert!(!archive_state_map_counts_ok(&missing_priv));

    // Mismatch between new_macro_calls (1) and held_origins.len() (2) must fail.
    let mut wrong_origins = arch;
    wrong_origins.held_origins.push(dummy_origin);
    assert!(!archive_state_map_counts_ok(&wrong_origins));
}
