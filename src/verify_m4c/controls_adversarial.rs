use super::*;

fn build_three_copy_4node_comb_circuit(width: Width) -> Circuit {
    let mut c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    for ch in 0..3u16 {
        let sp1 = c.add_node(Primitive::Split);
        let sp2 = c.add_node(Primitive::Split);
        let a1 = c.add_node(Primitive::Add);
        let a2 = c.add_node(Primitive::Add);
        c.connect(
            SignalSource::BoundaryIn(ch),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn { node: a1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn { node: a1, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: a1, port: 0 },
            SignalSink::NodeIn { node: a2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn { node: a2, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: a2, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    c
}

/// Runs adversarial zero-mutation rejection controls `adv_1..adv_6`.
#[must_use]
pub fn run_adversarial_adv1_through_adv6() -> Vec<M4cControlCheck> {
    let width = Width::new(4).expect("width=4");
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };

    let m1 = macro_two_tap_delay_sum(width);
    let mut base_lib = AxiomLibrary::new(econ.split_code_tax);
    base_lib
        .push_verified_level1(m1.clone(), Some("src_a".to_owned()), 0)
        .expect("base level1");

    let mut base_host_pc = PaletteCircuit {
        width,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: base_lib.level0_palette_defs(),
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
        ],
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(1),
                dst: SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(1),
                hops: 0,
            },
        ],
    };
    let base_expanded = expand_macros_to_primitives(&base_host_pc).expect("expand base");
    let mut ed = EditableCircuit::new_with_growth(
        base_expanded.clone(),
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .expect("base editable");
    ed.install_transferred_axiom_library(base_lib.clone())
        .expect("install base lib");
    let init_regs = vec![0u64; base_expanded.compile().expect("compile").total_registers()];
    let identity_map: Vec<Option<NodeId>> = (0..base_expanded.node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    ed.apply_macro_promotion(base_host_pc.clone(), &identity_map, &init_regs)
        .expect("apply base macro promotion");

    // adv_1: Cyclic DAG (`callee_id >= caller_id` / mutual cycle) rejected with zero mutation.
    let ed_before_adv1 = ed.clone();
    let cyclic_hb = HierarchicalMacroBody {
        nodes: vec![MacroNode::Call { macro_id: 1 }],
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ],
    };
    let adv1_self = ed
        .apply_hierarchical_macro_promotion(
            base_host_pc.clone(),
            &m1,
            &cyclic_hb,
            &identity_map,
            &init_regs,
        )
        .is_err();
    let adv1_unmut = editable_matches(&ed_before_adv1, &ed);

    let mut mutual_cycle_lib = AxiomLibrary::new(econ.split_code_tax);
    mutual_cycle_lib
        .push_verified_level1(m1.clone(), None, 0)
        .expect("push level1");
    mutual_cycle_lib
        .push_verified_hierarchical(
            "m_cycle_1",
            width,
            1,
            1,
            WireDelayMode::Combinational,
            vec![MacroNode::Call { macro_id: 0 }],
            cyclic_hb.edges.clone(),
            None,
            0,
        )
        .expect("push hier");
    mutual_cycle_lib.entries[0].hierarchical_body = Some(cyclic_hb);
    let adv1_mutual = verify_axiom_library(&mutual_cycle_lib, ProofBudget::default()).is_err()
        && ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig::default(),
            SeedBank::new(1),
            mutual_cycle_lib,
        )
        .is_err();
    let adv1 = M4cControlCheck {
        id: "adv_1".to_owned(),
        description: "Cyclic DAG (self and mutual) rejected with zero mutation".to_owned(),
        passed: adv1_self && adv1_unmut && adv1_mutual,
        detail: format!("self={adv1_self}, unmut={adv1_unmut}, mutual={adv1_mutual}"),
    };

    // adv_2: Corrupted / non-equivalent Level-0 expansion certificate rejected with zero mutation.
    let ed_before_adv2 = ed.clone();
    let valid_hb = HierarchicalMacroBody {
        nodes: vec![MacroNode::Call { macro_id: 0 }],
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ],
    };
    let wrong_def = macro_two_tap_eqz_delay_sum(width);
    base_host_pc.palette.push(wrong_def.clone());
    let adv2_promo = ed
        .apply_hierarchical_macro_promotion(
            base_host_pc.clone(),
            &wrong_def,
            &valid_hb,
            &identity_map,
            &init_regs,
        )
        .is_err();
    let adv2_unmut = editable_matches(&ed_before_adv2, &ed);

    let mut bad_cert_lib = base_lib.clone();
    bad_cert_lib
        .push_verified_hierarchical(
            "m_l2_valid",
            width,
            1,
            1,
            WireDelayMode::Combinational,
            valid_hb.nodes.clone(),
            valid_hb.edges.clone(),
            None,
            0,
        )
        .expect("push valid hier");
    bad_cert_lib.entries[1].def.body = wrong_def.body;
    let adv2_lib = verify_axiom_library(&bad_cert_lib, ProofBudget::default()).is_err()
        && ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig::default(),
            SeedBank::new(2),
            bad_cert_lib,
        )
        .is_err();
    let adv2 = M4cControlCheck {
        id: "adv_2".to_owned(),
        description: "Corrupted Level-0 expansion certificate rejected with zero mutation"
            .to_owned(),
        passed: adv2_promo && adv2_unmut && adv2_lib,
        detail: format!("promo={adv2_promo}, unmut={adv2_unmut}, lib={adv2_lib}"),
    };

    // adv_3: Cross-call private register aliasing / invalid register mapping rejected with zero mutation.
    let ed_before_adv3 = ed.clone();
    let mut aliased_map = identity_map.clone();
    aliased_map[1] = aliased_map[0];
    let mut l2_with_add_pc = PaletteCircuit {
        width,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![m1],
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
        ],
        edges: base_host_pc.edges,
    };
    l2_with_add_pc.palette.push({
        let mut l2_lib = base_lib;
        l2_lib
            .push_verified_hierarchical(
                "m_l2_copy",
                width,
                1,
                1,
                WireDelayMode::Combinational,
                valid_hb.nodes.clone(),
                valid_hb.edges.clone(),
                None,
                0,
            )
            .expect("l2_copy");
        l2_lib.entries[1].def.clone()
    });
    l2_with_add_pc.nodes = vec![
        MacroNode::Call { macro_id: 1 },
        MacroNode::Call { macro_id: 1 },
    ];
    let l2_def = l2_with_add_pc.palette[1].clone();
    let adv3_alias = ed
        .apply_hierarchical_macro_promotion(
            l2_with_add_pc.clone(),
            &l2_def,
            &valid_hb,
            &aliased_map,
            &init_regs,
        )
        .is_err();
    let adv3_unmut1 = editable_matches(&ed_before_adv3, &ed);

    let mut bad_regs = init_regs;
    bad_regs.pop();
    let adv3_trunc = ed
        .apply_hierarchical_macro_promotion(
            l2_with_add_pc,
            &l2_def,
            &valid_hb,
            &identity_map,
            &bad_regs,
        )
        .is_err();
    let adv3_unmut2 = editable_matches(&ed_before_adv3, &ed);
    let adv3 = M4cControlCheck {
        id: "adv_3".to_owned(),
        description:
            "Cross-call register aliasing and truncated reg vector rejected with zero mutation"
                .to_owned(),
        passed: adv3_alias && adv3_unmut1 && adv3_trunc && adv3_unmut2,
        detail: format!(
            "alias={adv3_alias}, unmut1={adv3_unmut1}, trunc={adv3_trunc}, unmut2={adv3_unmut2}"
        ),
    };

    // adv_4: Markov-blanket violation (`m + p >= node_count`) rejected with zero mutation.
    let mut mb_circ = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let in0_sp = mb_circ.add_node(Primitive::Split);
    let in1_sp = mb_circ.add_node(Primitive::Split);
    mb_circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: in0_sp,
            port: 0,
        },
    );
    mb_circ.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: in1_sp,
            port: 0,
        },
    );
    for ch in 0..2u16 {
        let add = mb_circ.add_node(Primitive::Add);
        let eqz = mb_circ.add_node(Primitive::Eqz);
        mb_circ.connect(
            SignalSource::NodeOut {
                node: in0_sp,
                port: ch as u8,
            },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        mb_circ.connect(
            SignalSource::NodeOut {
                node: in1_sp,
                port: ch as u8,
            },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        mb_circ.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        mb_circ.connect(
            SignalSource::NodeOut { node: eqz, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    let mb_ed = EditableCircuit::new_with_growth(
        mb_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            consolidation_enabled: true,
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        },
    )
    .expect("mb_ed");
    let mb_learner = ArkheLearner::from_editable(
        mb_ed,
        GrowthConfig {
            palette_transfer_enabled: true,
            consolidation_enabled: true,
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            explorer_config: ExplorerConfig {
                palette_transfer_enabled: true,
                ..ExplorerConfig::default()
            },
            ..GrowthConfig::default()
        },
        SeedBank::new(40),
    )
    .expect("mb_learner");
    let mut mb_fb = FactBuffer::new(2, 16);
    for step in 0..8u64 {
        mb_fb.push_frame_with_state_and_consistency(
            &[step % 16, (step + 1) % 16],
            mb_learner.editable().structure_epoch(),
            mb_learner.editable().state().registers(),
            0b11,
        );
    }
    let mb_before = mb_learner.clone();
    let mut mb_tel = ConsolidationTelemetry::default();
    let mb_ctx = PromotionSegmentContext {
        provenance_label: "adv_4",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &mb_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    let mb_promo = evaluate_charter_43_promotion(mb_learner.editable(), &mb_ctx, &mut mb_tel);
    let adv4 = M4cControlCheck {
        id: "adv_4".to_owned(),
        description: "Markov-blanket violation (m+p >= node_count) rejected with zero mutation"
            .to_owned(),
        passed: mb_promo.is_none()
            && mb_tel.cones_rejected_markov_blanket >= 1
            && learner_matches(&mb_before, &mb_learner),
        detail: format!(
            "rejected={}, mb_rej={}, unmut={}",
            mb_promo.is_none(),
            mb_tel.cones_rejected_markov_blanket,
            learner_matches(&mb_before, &mb_learner)
        ),
    };

    // adv_5: Ungrounded / voided-port / detached cone rejected with zero mutation.
    let grounded_3node = build_three_copy_4node_comb_circuit(width);
    let g_ed = EditableCircuit::new_with_growth(
        grounded_3node,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .expect("g_ed");
    let mut g_fb = FactBuffer::new(3, 16);
    for step in 1..=8u64 {
        let v = width.normalize(step * 4);
        g_fb.push_frame_with_state_and_consistency(
            &[v, v, v],
            g_ed.structure_epoch(),
            g_ed.state().registers(),
            0b111,
        );
    }
    let g_before = g_ed.clone();
    let mut tel_ungrounded = ConsolidationTelemetry::default();
    let ctx_ungrounded = PromotionSegmentContext {
        provenance_label: "adv_5_ungrounded",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &g_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, false],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    let adv5a = evaluate_charter_43_promotion(&g_ed, &ctx_ungrounded, &mut tel_ungrounded)
        .is_none()
        && tel_ungrounded.promotions_rejected_gate1_loopback >= 1
        && editable_matches(&g_before, &g_ed);

    let mut tel_voided = ConsolidationTelemetry::default();
    let ctx_voided = PromotionSegmentContext {
        voided_ports: &[false, false, true],
        grounded_ports: vec![true, true, true],
        provenance_label: "adv_5_voided",
        ..ctx_ungrounded
    };
    let adv5b = evaluate_charter_43_promotion(&g_ed, &ctx_voided, &mut tel_voided).is_none()
        && tel_voided.promotions_rejected_gate1_loopback >= 1
        && editable_matches(&g_before, &g_ed);

    let mut det_circ = Circuit::new(width, 5, 2, WireDelayMode::Combinational);
    for ch in 0..2u16 {
        det_circ.connect(SignalSource::BoundaryIn(ch), SignalSink::BoundaryOut(ch));
    }
    for copy_idx in 0..3u16 {
        let d_sp1 = det_circ.add_node(Primitive::Split);
        let d_a1 = det_circ.add_node(Primitive::Add);
        let d_sp2 = det_circ.add_node(Primitive::Split);
        let d_a2 = det_circ.add_node(Primitive::Add);
        let dead_eqz = det_circ.add_node(Primitive::Eqz);
        det_circ.connect(
            SignalSource::BoundaryIn(2 + copy_idx),
            SignalSink::NodeIn {
                node: d_sp1,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_a1,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp1,
                port: 1,
            },
            SignalSink::NodeIn {
                node: d_a1,
                port: 1,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_a1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_sp2,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_a2,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp2,
                port: 1,
            },
            SignalSink::NodeIn {
                node: d_a2,
                port: 1,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_a2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: dead_eqz,
                port: 0,
            },
        );
    }
    let det_ed = EditableCircuit::new_with_growth(
        det_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .expect("det_ed");
    let det_before = det_ed.clone();
    let mut det_fb = FactBuffer::new(5, 16);
    for step in 1..=6u64 {
        let inp = [
            step % 16,
            (step + 1) % 16,
            (step + 2) % 16,
            (step + 3) % 16,
            (step + 4) % 16,
        ];
        det_fb.push_frame_with_state_and_consistency(
            &inp,
            det_ed.structure_epoch(),
            det_ed.state().registers(),
            0b11,
        );
    }
    let mut det_tel = ConsolidationTelemetry::default();
    let det_ctx = PromotionSegmentContext {
        provenance_label: "adv_5_detached",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &det_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    let adv5c = evaluate_charter_43_promotion(&det_ed, &det_ctx, &mut det_tel).is_none()
        && editable_matches(&det_before, &det_ed);
    let adv5 = M4cControlCheck {
        id: "adv_5".to_owned(),
        description: "Ungrounded, voided-port, and detached cones rejected with zero mutation"
            .to_owned(),
        passed: adv5a && adv5b && adv5c,
        detail: format!("ungrounded={adv5a}, voided={adv5b}, detached={adv5c}"),
    };

    // adv_6: Negative-savings (`B <= 0`) and suspended-comparator promotion rejected with zero mutation.
    let mut single_copy = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let s1 = single_copy.add_node(Primitive::Split);
    let s2 = single_copy.add_node(Primitive::Split);
    let a1 = single_copy.add_node(Primitive::Add);
    let a2 = single_copy.add_node(Primitive::Add);
    single_copy.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: s2, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s2, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s2, port: 1 },
        SignalSink::NodeIn { node: a1, port: 1 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let sc_ed = EditableCircuit::new_with_growth(
        single_copy,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .expect("sc_ed");
    let sc_before = sc_ed.clone();
    let mut sc_fb = FactBuffer::new(2, 8);
    for step in 1..=6u64 {
        sc_fb.push_frame_with_state_and_consistency(
            &[step % 16, 0],
            sc_ed.structure_epoch(),
            sc_ed.state().registers(),
            1,
        );
    }
    let mut sc_tel = ConsolidationTelemetry::default();
    let sc_ctx = PromotionSegmentContext {
        provenance_label: "adv_6_neg_b",
        promotion_tick: 12,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &sc_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    let adv6a = evaluate_charter_43_promotion(&sc_ed, &sc_ctx, &mut sc_tel).is_none()
        && editable_matches(&sc_before, &sc_ed);

    let mut susp_circ = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
    for ch in 0..3u16 {
        let sp1 = susp_circ.add_node(Primitive::Split);
        let sp2 = susp_circ.add_node(Primitive::Split);
        let a1 = susp_circ.add_node(Primitive::Add);
        let a2 = susp_circ.add_node(Primitive::Add);
        susp_circ.connect(
            SignalSource::BoundaryIn(ch),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn { node: a1, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn { node: a1, port: 1 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: a1, port: 0 },
            SignalSink::NodeIn { node: a2, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn { node: a2, port: 1 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: a2, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    let cmp_sub = susp_circ.add_node(Primitive::Sub);
    let cmp_eqz = susp_circ.add_node(Primitive::Eqz);
    susp_circ.connect(
        SignalSource::BoundaryIn(3),
        SignalSink::NodeIn {
            node: cmp_sub,
            port: 0,
        },
    );
    susp_circ.connect(
        SignalSource::BoundaryIn(4),
        SignalSink::NodeIn {
            node: cmp_sub,
            port: 1,
        },
    );
    susp_circ.connect(
        SignalSource::NodeOut {
            node: cmp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: cmp_eqz,
            port: 0,
        },
    );
    let mut susp_ed = EditableCircuit::new_with_growth(
        susp_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .expect("susp_ed");
    susp_ed
        .register_comparator(cmp_sub, cmp_eqz, 0, 0b1000, 0b10000)
        .expect("reg comparator");
    let susp_before = susp_ed.clone();
    let mut susp_fb = FactBuffer::new(5, 16);
    for step in 1..=8u64 {
        let v = width.normalize(step * 4);
        susp_fb.push_frame_with_state_and_consistency(
            &[v, v, v, v, v],
            susp_ed.structure_epoch(),
            susp_ed.state().registers(),
            0b111,
        );
    }
    let mut susp_tel = ConsolidationTelemetry::default();
    let susp_ctx = PromotionSegmentContext {
        provenance_label: "adv_6_suspended_comp",
        promotion_tick: 16,
        segment_loopback_disagreements: &[0],
        comp_active_eval_ticks: &[0],
        comp_suspended_ticks: &[16],
        voided_ports: &[false, false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &susp_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, true],
        replay_cone_frames: 0,
        replay_law_node_frames: 0,
    };
    let adv6b = evaluate_charter_43_promotion(&susp_ed, &susp_ctx, &mut susp_tel).is_none()
        && susp_tel.promotions_rejected_gate1_loopback >= 1
        && editable_matches(&susp_before, &susp_ed);
    let adv6 = M4cControlCheck {
        id: "adv_6".to_owned(),
        description: "Negative savings (B<=0) and suspended comparator rejected with zero mutation"
            .to_owned(),
        passed: adv6a && adv6b,
        detail: format!("neg_b={adv6a}, susp_comp={adv6b}"),
    };

    vec![adv1, adv2, adv3, adv4, adv5, adv6]
}
