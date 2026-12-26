use super::*;
use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::FiniteStateGenerator;
use crate::rng::SeedBank;
use crate::structural::{ArkheLearner, EconomyConfig, ExplorerConfig, GrowthConfig, SleepSchedule};
use crate::substrate::WireDelayMode;
use crate::verify_m4a::tasks::{M4aTaskSpec, m4a0_task_registry};

#[test]
fn consolidation_envelope_exhaustion_halts_cleanly_without_raw_overrun_or_mutation() {
    let task: M4aTaskSpec = m4a0_task_registry()
        .into_iter()
        .find(|t| t.id == "SP:Period6_LagRedundancy:k1:clean")
        .expect("Period6_LagRedundancy:k1:clean present");

    let mut env = task.build_environment(SeedBank::new(0)).unwrap();
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        task.width,
        channels,
        WireDelayMode::Combinational,
        EconomyConfig::default(),
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        },
        SeedBank::new(0),
    )
    .unwrap();

    let mut budget = TickBudget::new(1_000_000);
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut step = 0usize;
    while step < 4096 {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        step += 1;
        if step.is_multiple_of(256) && learner.has_scoreable_comparator_for_sleep() {
            break;
        }
    }
    assert!(learner.has_scoreable_comparator_for_sleep());

    let pre_circuit = learner.editable().circuit().clone();
    let pre_regs = learner.editable().state().registers().to_vec();

    // Measure exact loopback + sensitivity cost of one 256-tick S-A sleep segment with consolidation off.
    let mut control_b = learner.clone();
    let pre_end = control_b
        .compute_ledger()
        .total_substrate_ticks()
        .saturating_add(256);
    let _ = control_b.run_sleep_segment(256);
    let b_raw = control_b.raw_total_node_evals();

    learner.enable_consolidation_for_fork(ExplorerConfig::default());
    // Allow only 20 extra node-evals for consolidation (far below full explorer pass cost).
    let tight_cap = b_raw.saturating_add(20);
    learner.set_episode_node_eval_envelope(Some(tight_cap), Some(pre_end));

    let _seg = learner.run_sleep_segment(256);

    assert!(
        learner.raw_total_node_evals() <= tight_cap,
        "raw_total_node_evals={} exceeded tight_cap={tight_cap}",
        learner.raw_total_node_evals()
    );
    assert!(
        learner
            .consolidation_telemetry()
            .consolidation_budget_exhausted
            >= 1,
        "expected tight budget exhaustion counter >= 1, got {:?}",
        learner.consolidation_telemetry()
    );
    assert!(learner.consolidation_telemetry().explorer.budget_exhausted);
    assert_eq!(learner.consolidation_telemetry().promotions_committed, 0);
    assert_eq!(learner.editable().circuit(), &pre_circuit);
    assert_eq!(learner.editable().state().registers(), pre_regs.as_slice());
    assert!(learner.editable().active_palette().is_none());
}

pub(crate) fn build_three_copy_4node_circuit(detach_copies: bool) -> (Circuit, FactBuffer) {
    use crate::substrate::{Primitive, Width};
    let width = Width::new(4).unwrap();
    let (num_in, num_out) = if detach_copies { (5, 2) } else { (3, 3) };
    let mut c = Circuit::new(width, num_in, num_out, WireDelayMode::Combinational);
    if detach_copies {
        for ch in 0..2u16 {
            c.connect(SignalSource::BoundaryIn(ch), SignalSink::BoundaryOut(ch));
        }
    }
    for copy_idx in 0..3u16 {
        let in_port = if detach_copies {
            2 + copy_idx
        } else {
            copy_idx
        };
        let sp1 = c.add_node(Primitive::Split);
        let add1 = c.add_node(Primitive::Add);
        let sp2 = c.add_node(Primitive::Split);
        let add2 = c.add_node(Primitive::Add);
        c.connect(
            SignalSource::BoundaryIn(in_port),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn {
                node: add1,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn {
                node: add1,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: add1,
                port: 0,
            },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn {
                node: add2,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn {
                node: add2,
                port: 1,
            },
        );
        if detach_copies {
            // Leave each 4-node cone ending at an unused Eqz (detached from all BoundaryOut ports).
            let dead_eqz = c.add_node(Primitive::Eqz);
            c.connect(
                SignalSource::NodeOut {
                    node: add2,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: dead_eqz,
                    port: 0,
                },
            );
        } else {
            c.connect(
                SignalSource::NodeOut {
                    node: add2,
                    port: 0,
                },
                SignalSink::BoundaryOut(copy_idx),
            );
        }
    }
    let mut fb = FactBuffer::new(num_in, 16);
    for t in 0..8u64 {
        if detach_copies {
            let inp = [
                t % 16,
                (t + 1) % 16,
                (t + 2) % 16,
                (t + 3) % 16,
                (t + 4) % 16,
            ];
            fb.push_frame_with_state(&inp, 0, &[]);
        } else {
            let inp = [t % 16, (t + 1) % 16, (t + 2) % 16];
            let fact = [(inp[0] * 4) % 16, (inp[1] * 4) % 16, (inp[2] * 4) % 16];
            fb.push_frame_with_state(&fact, 0, &[]);
        }
    }
    (c, fb)
}

#[test]
fn dr60_grounded_cone_guard_accepts_grounded_multi_copy_and_rejects_ungrounded_voided_or_detached()
{
    let (circuit, fb) = build_three_copy_4node_circuit(false);
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let editable = EditableCircuit::new(circuit, econ).unwrap();

    // 1. Control: palette_transfer_enabled = false keeps M4b Gate (i) rejection.
    let mut tel_m4b = ConsolidationTelemetry::default();
    let ctx_m4b = PromotionSegmentContext {
        provenance_label: "m4b-ctrl",
        promotion_tick: 10,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &fb,
        reward_mode: RewardMode::default(),
        split_code_tax: true,
        explorer_config: ExplorerConfig::default(),
        palette_transfer_enabled: false,
        grounded_ports: vec![true, true, true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    assert!(evaluate_charter_43_promotion(&editable, &ctx_m4b, &mut tel_m4b).is_none());
    assert_eq!(tel_m4b.promotions_rejected_gate1_loopback, 1);

    // 2. M4c comparator-free grounded multi-copy promotion passes cleanly.
    let mut tel_ok = ConsolidationTelemetry::default();
    let ctx_ok = PromotionSegmentContext {
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, true],
        ..ctx_m4b
    };
    let promo = evaluate_charter_43_promotion(&editable, &ctx_ok, &mut tel_ok);
    assert!(
        promo.is_some(),
        "expected grounded comparator-free ClassARepeat promotion, got telemetry={tel_ok:?}"
    );
    assert_eq!(tel_ok.promotions_committed, 1);

    // 3. Channel 2 ungrounded: §3.1.7 Grounded-Cone Guard blocks multi-copy promotion.
    let mut tel_ungrounded = ConsolidationTelemetry::default();
    let ctx_ungrounded = PromotionSegmentContext {
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, false],
        ..ctx_m4b
    };
    assert!(
        evaluate_charter_43_promotion(&editable, &ctx_ungrounded, &mut tel_ungrounded).is_none()
    );
    assert!(tel_ungrounded.promotions_rejected_gate1_loopback >= 1);

    // 4. Channel 2 voided: §3.1.7 Grounded-Cone Guard blocks promotion.
    let mut tel_voided = ConsolidationTelemetry::default();
    let ctx_voided = PromotionSegmentContext {
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, true],
        voided_ports: &[false, false, true],
        ..ctx_m4b
    };
    assert!(evaluate_charter_43_promotion(&editable, &ctx_voided, &mut tel_voided).is_none());
    assert!(tel_voided.promotions_rejected_gate1_loopback >= 1);

    // 5. Detached free-rider copies (reach 0 BoundaryOuts): §3.1.7 Grounded-Cone Guard rejects.
    let (detached_c, detached_fb) = build_three_copy_4node_circuit(true);
    let detached_ed = EditableCircuit::new(detached_c, econ).unwrap();
    let mut tel_det = ConsolidationTelemetry::default();
    let ctx_det = PromotionSegmentContext {
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true],
        voided_ports: &[false, false],
        fact_buffer: &detached_fb,
        ..ctx_m4b
    };
    assert!(evaluate_charter_43_promotion(&detached_ed, &ctx_det, &mut tel_det).is_none());
    assert_eq!(tel_det.promotions_committed, 0);
    if tel_det.proposals_generated > 0 {
        assert!(tel_det.promotions_rejected_gate1_loopback >= 1);
    }
}

#[test]
fn dr60_gate1_still_rejects_when_comparators_present_and_suspended_or_disagreeing() {
    use crate::substrate::{Primitive, Width};
    let width = Width::new(4).unwrap();
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let sp = c.add_node(Primitive::Split);
    let sp2 = c.add_node(Primitive::Split);
    let sub = c.add_node(Primitive::Sub);
    let eqz = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::NodeIn { node: sp2, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut { node: sp2, port: 1 },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );

    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(c, econ).unwrap();
    editable
        .economy_mut()
        .register_comparator(sub, eqz, 0, 1, 1)
        .unwrap();
    let mut fb = FactBuffer::new(1, 8);
    fb.push_frame_with_state(&[1], 0, &[]);

    // Suspended comparator -> Gate (i) must still reject even with palette_transfer_enabled = true.
    let mut tel_susp = ConsolidationTelemetry::default();
    let ctx_susp = PromotionSegmentContext {
        provenance_label: "comp-susp",
        promotion_tick: 1,
        segment_loopback_disagreements: &[0],
        comp_active_eval_ticks: &[0],
        comp_suspended_ticks: &[10],
        voided_ports: &[false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &fb,
        reward_mode: RewardMode::default(),
        split_code_tax: true,
        explorer_config: ExplorerConfig::default(),
        palette_transfer_enabled: true,
        grounded_ports: vec![true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    assert!(evaluate_charter_43_promotion(&editable, &ctx_susp, &mut tel_susp).is_none());
    assert_eq!(tel_susp.promotions_rejected_gate1_loopback, 1);

    // Disagreeing comparator -> Gate (i) must still reject.
    let mut tel_dis = ConsolidationTelemetry::default();
    let ctx_dis = PromotionSegmentContext {
        segment_loopback_disagreements: &[1],
        comp_active_eval_ticks: &[10],
        comp_suspended_ticks: &[0],
        ..ctx_susp
    };
    assert!(evaluate_charter_43_promotion(&editable, &ctx_dis, &mut tel_dis).is_none());
    assert_eq!(tel_dis.promotions_rejected_gate1_loopback, 1);
}

#[test]
fn no_stored_entry_leaves_both_downstream_reserves_unchanged() {
    for seed in 0..=19u64 {
        let graph = 17 + 101 * seed;
        let live = (400 + seed, 90 + seed);
        assert_eq!(
            evaluation::downstream_reserves(graph, live, (7 + seed, 90 + seed), (0, 0)),
            (graph + live.0, graph + live.1)
        );
        assert_eq!(
            evaluation::downstream_reserves(graph, live, (7, 9), (5 + seed, 3)),
            (
                graph + live.0 + 7 * (5 + seed) + 3,
                graph + live.1 + 9 * (5 + seed) + 3
            )
        );
    }
}

#[test]
fn a_level1_candidate_has_no_more_nodes_than_the_circuit_it_replaces() {
    use crate::substrate::{Primitive, Width};
    let mut promoted = 0;
    for seed in 0..=19u64 {
        // Three copies of one seeded chain of doublings, `Eqz` and `Delay`, one per port.
        let mut c = Circuit::new(Width::new(4).unwrap(), 3, 3, WireDelayMode::Combinational);
        for copy in 0..3u16 {
            let mut src = SignalSource::BoundaryIn(copy);
            let mut draw = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            for _ in 0..3 + seed % 3 {
                draw = draw.rotate_left(13).wrapping_add(seed + 1);
                let primitive = match draw % 3 {
                    0 => Primitive::Split,
                    1 => Primitive::Eqz,
                    _ => Primitive::Delay { init: 0 },
                };
                let node = c.add_node(primitive);
                c.connect(src, SignalSink::NodeIn { node, port: 0 });
                src = SignalSource::NodeOut { node, port: 0 };
                if primitive == Primitive::Split {
                    let add = c.add_node(Primitive::Add);
                    c.connect(src, SignalSink::NodeIn { node: add, port: 0 });
                    let other = SignalSource::NodeOut { node, port: 1 };
                    c.connect(other, SignalSink::NodeIn { node: add, port: 1 });
                    src = SignalSource::NodeOut { node: add, port: 0 };
                }
            }
            c.connect(src, SignalSink::BoundaryOut(copy));
        }
        let (_, fb) = build_three_copy_4node_circuit(false);
        let pre_nodes = c.node_count();
        let econ = EconomyConfig {
            juvenile_ticks: 0,
            ..EconomyConfig::default()
        };
        let editable = EditableCircuit::new(c, econ).unwrap();
        let ctx = PromotionSegmentContext {
            provenance_label: "level1-bound",
            promotion_tick: 10,
            segment_loopback_disagreements: &[],
            comp_active_eval_ticks: &[],
            comp_suspended_ticks: &[],
            voided_ports: &[false, false, false],
            sb_kt_match_required_any: false,
            sb_kt_match_passed_any: None,
            free_run_preds: &[],
            fact_buffer: &fb,
            reward_mode: RewardMode::default(),
            split_code_tax: true,
            explorer_config: ExplorerConfig::default(),
            palette_transfer_enabled: true,
            grounded_ports: vec![true, true, true],
            replay_cone_frames: 0,
            replay_law_node_frames: 0,
        };
        let mut telemetry = ConsolidationTelemetry::default();
        if let Some((archive, _, _)) =
            evaluate_charter_43_promotion(&editable, &ctx, &mut telemetry)
        {
            let after = archive.expanded_after_circuit.node_count();
            assert!(after <= pre_nodes, "seed {seed}: {after} > {pre_nodes}");
            promoted += 1;
        }
    }
    assert!(promoted >= 5, "{promoted}");
}

/// A unary chain of `nodes` over `palette`, whose bodies are chains of `Eqz`.
fn chain_host(body_lens: &[usize], nodes: Vec<MacroNode>) -> PaletteCircuit {
    use crate::substrate::{Edge, Primitive, Width};
    let width = Width::new(4).unwrap();
    let out = |node: usize| SignalSource::NodeOut {
        node: NodeId(node as u32),
        port: 0,
    };
    let pin = |node: usize| SignalSink::NodeIn {
        node: NodeId(node as u32),
        port: 0,
    };
    let palette = body_lens
        .iter()
        .map(|&len| {
            let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
            let mut src = SignalSource::BoundaryIn(0);
            for i in 0..len {
                body.add_node(Primitive::Eqz);
                body.connect(src, pin(i));
                src = out(i);
            }
            body.connect(src, SignalSink::BoundaryOut(0));
            MacroDef {
                name: format!("chain{len}"),
                input_arity: 1,
                output_arity: 1,
                wire_delay: WireDelayMode::Combinational,
                body,
            }
        })
        .collect();
    let mut src = SignalSource::BoundaryIn(0);
    let mut edges = Vec::new();
    for i in 0..nodes.len() {
        edges.push(Edge {
            src,
            dst: pin(i),
            hops: 0,
        });
        src = out(i);
    }
    edges.push(Edge {
        src,
        dst: SignalSink::BoundaryOut(0),
        hops: 0,
    });
    PaletteCircuit {
        width,
        num_inputs: 1,
        num_outputs: 1,
        wire_delay: WireDelayMode::Combinational,
        palette,
        nodes,
        edges,
    }
}

#[test]
fn a_level2_candidate_may_outgrow_its_host_but_not_the_node_bound() {
    use crate::substrate::Primitive;
    for seed in 0..=19usize {
        // Two instances of `{Call(short), x, x}` become `{Call(long), x}`, which has fewer
        // palette nodes. `Call(long)` is in the host once more.
        let (short, long, copies) = (2 + seed % 2, 6 + seed % 5, 2 + seed % 3);
        let x = MacroNode::Primitive(Primitive::Eqz);
        let call = |macro_id| MacroNode::Call { macro_id };
        let lens = [short, long];
        let mut host: Vec<_> = (0..copies).flat_map(|_| [call(0), x, x]).collect();
        let mut candidate: Vec<_> = (0..copies).flat_map(|_| [call(1), x]).collect();
        host.push(call(1));
        candidate.push(call(1));
        let host = chain_host(&lens, host);
        let expanded = |pc: &PaletteCircuit| expand_macros_to_primitives(pc).unwrap().node_count();
        let pre = expanded(&host);
        let after = expanded(&chain_host(&lens, candidate));
        let bound = evaluation::level2_candidate_node_bound(&host);
        assert!(after > pre, "seed {seed}: {after} <= {pre}");
        assert!(after as u64 <= bound, "seed {seed}: {after} > {bound}");
    }
}
