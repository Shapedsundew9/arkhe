//! Milestone 2b `G2B.3` (offline loopback), `G2B.4` (stationary noise), and `G2B.5` (fault survival).

use super::*;

// ---------------------------------------------------------------------------
// G2B.3: Offline loopback verification & majority pruning (T_loop = 128)
// ---------------------------------------------------------------------------

pub(super) fn build_lag2_alternating_base_editable(
    width: Width,
    num_channels: u16,
) -> EditableCircuit {
    let mut c = Circuit::new(
        width,
        num_channels,
        num_channels,
        WireDelayMode::Combinational,
    );
    // ArkheLearner feeds prev_observed_frame = obs(t - 1) onto BoundaryIn, so one
    // Delay node yields lag 2 (obs(t - 2) = obs(t) for period-2 alternation).
    let d1 = c.add_node(Primitive::Delay { init: 0 });
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    EditableCircuit::new(c, EconomyConfig::default()).expect("valid lag2 editable")
}

pub(super) fn evaluate_g2b3_seed(seed: u32, horizon: u64, warmup: u64) -> GateTally {
    let mut tally = GateTally::default();
    let seed64 = u64::from(seed);
    let t_loop = DEFAULT_M2B_LOOPBACK_TICKS;

    // (a.1) T1 Alternating consistent loopback -> 0 disagreements, positive flux
    {
        let mut trace = run_online_case(
            Width::BITS_1,
            WireDelayMode::Combinational,
            None,
            &GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            &NoiseModel::None,
            GrowthConfig::default(),
            seed64,
            horizon,
            warmup,
            u64::MAX,
            DEFAULT_M2B_BUDGET,
        );
        let rep = trace.learner.run_offline_loopback(t_loop);
        let ok = trace.learner.active_comparator_count() >= 1
            && rep.ticks == t_loop
            && rep.comparator_disagreement_ticks == 0
            && rep.max_circular_discrepancy == 0
            && !rep.contradiction_detected
            && rep.sleep_comparator_flux > 0.0
            && rep.minority_routes_pruned == 0;
        let msg = (!ok).then(|| format!("loopback_rep={rep:?}"));
        let g2b3_task = "G2B.3a:T1_Alternating";
        tally.record(format!("{g2b3_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", g2b3_task, GateRegime::Clean, &trace.events);
        tally.record_tail_max(
            g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    // (a.2) T2_MultiViewCoupled (entrained PeriodicMotif) consistent loopback
    {
        let cfg = GeneratorConfig::T2_MultiViewCoupled {
            driver: MultiViewDriver::PeriodicMotif {
                motif: vec![0, 1, 3, 2],
            },
            view_0: MultiViewTransform {
                delay: 1,
                mul_a: 1,
                add_b: 0,
            },
            view_1: MultiViewTransform {
                delay: 0,
                mul_a: 3,
                add_b: 1,
            },
            target: MultiViewTarget::Affine {
                lag: 2,
                mul_a: 3,
                add_b: 1,
            },
        };
        let mut trace = run_online_case(
            Width::BITS_2,
            WireDelayMode::Combinational,
            None,
            &cfg,
            &NoiseModel::None,
            GrowthConfig::default(),
            seed64,
            horizon,
            warmup,
            u64::MAX,
            DEFAULT_M2B_BUDGET,
        );
        let pre_comps = trace.learner.active_comparator_count();
        let rep = trace.learner.run_offline_loopback(t_loop);
        let ok = pre_comps >= 1
            && rep.ticks == t_loop
            && rep.comparator_disagreement_ticks == 0
            && rep.max_circular_discrepancy == 0
            && !rep.contradiction_detected
            && rep.sleep_comparator_flux > 0.0;
        let msg = (!ok).then(|| format!("pre_comps={pre_comps}, loopback_rep={rep:?}"));
        let g2b3_task = "G2B.3a:T2_MultiViewEntrained";
        tally.record(format!("{g2b3_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", g2b3_task, GateRegime::Clean, &trace.events);
        tally.record_tail_max(
            g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    // (a.3) Constant(0) loopback yields exact 0.0 flux
    {
        let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let pri = c.add_node(Primitive::Delay { init: 0 });
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: pri, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: pri, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let mut ed = EditableCircuit::new(c, EconomyConfig::default()).expect("editable");
        let mut next_c = ed.circuit().clone();
        let (_, _, alt_src) = build_autonomous_ring_source(&mut next_c, 2, &[0, 0]);
        let spliced = splice_comparator_onto_port(&mut next_c, 0, alt_src).expect("splice");
        let old_to_new: Vec<Option<crate::substrate::NodeId>> = (0..ed.circuit().node_count())
            .map(|i| Some(crate::substrate::NodeId(i as u32)))
            .collect();
        ed.recompile_preserving_state(next_c, &old_to_new)
            .expect("recompile");
        ed.register_comparator(spliced.sub_node, spliced.eqz_node, 0, 0b1, 0)
            .expect("register");
        let mut learner =
            ArkheLearner::from_editable(ed, GrowthConfig::default(), SeedBank::new(seed64))
                .expect("learner");
        let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(20_000));
        for _ in 0..256 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[0], &mut budget);
        }
        let rep = learner.run_offline_loopback(t_loop);
        let ok = rep.sleep_comparator_flux == 0.0 && rep.comparator_disagreement_ticks == 0;
        let msg = (!ok).then(|| format!("const0 loopback_rep={rep:?}"));
        let g2b3_task = "G2B.3a:Constant0";
        tally.record(
            format!("{g2b3_task}:seed={seed}"),
            ok,
            &CliffCountersSummary::default(),
            msg,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    // (b.1) Deceptive lag-2 vs period-6 [0,1,0,1,0,0] (Charter §1.3)
    {
        let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let d1 = c.add_node(Primitive::Delay { init: 0 });
        let d2 = c.add_node(Primitive::Delay { init: 1 });
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let motif = [0u64, 1, 0, 1, 0, 0];
        let (_, _, ring_src) = build_autonomous_ring_source(&mut c, 6, &motif);
        let spliced = splice_comparator_onto_port(&mut c, 0, ring_src).expect("splice");
        let mut ed = EditableCircuit::new(c, EconomyConfig::default()).expect("editable");
        ed.register_comparator(spliced.sub_node, spliced.eqz_node, 0, 0b1, 0)
            .expect("register");
        let mut learner =
            ArkheLearner::from_editable(ed, GrowthConfig::default(), SeedBank::new(seed64))
                .expect("learner");
        let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(20_000));
        for t in 0..24 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[motif[t % 6]], &mut budget);
        }
        let rep = learner.run_offline_loopback(t_loop);
        let ok = rep.contradiction_detected
            && rep.comparator_disagreement_ticks >= 1
            && rep.max_circular_discrepancy >= 1
            && rep.sleep_comparator_flux < 0.0;
        let msg = (!ok).then(|| format!("deceptive_p6 loopback_rep={rep:?}"));
        let g2b3_task = "G2B.3b:DeceptivePeriod6";
        tally.record(
            format!("{g2b3_task}:seed={seed}"),
            ok,
            &CliffCountersSummary::default(),
            msg,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    // (b.2) Spurious cross-channel lag falsification in loopback (prefix-aliased across channels)
    {
        let mut c = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
        // Both channels agree on Wake ticks 0..8 and the first 4 Sleep ticks 8..12,
        // then diverge on the remaining 52 ticks of the 64-tick cycle (12/64 = 18.75% < 25%).
        let mut motif_0 = [0u64; 64];
        let mut motif_1 = [0u64; 64];
        for i in 0..64 {
            let v = (i % 4) as u64;
            motif_0[i] = v;
            motif_1[i] = if i < 12 { v } else { (v + 1) % 4 };
        }
        let (_, _, r0) = build_autonomous_ring_source(&mut c, 64, &motif_0);
        let (_, _, r1) = build_autonomous_ring_source(&mut c, 64, &motif_1);
        c.connect(r0, SignalSink::BoundaryOut(0));
        c.connect(r1, SignalSink::BoundaryOut(1));
        let alt_src = tap_source(&mut c, r1);
        let spliced = splice_comparator_onto_port(&mut c, 0, alt_src).expect("splice");
        let mut ed = EditableCircuit::new(c, EconomyConfig::default()).expect("editable");
        ed.register_comparator(spliced.sub_node, spliced.eqz_node, 0, 0b01, 0b10)
            .expect("register");
        let mut learner =
            ArkheLearner::from_editable(ed, GrowthConfig::default(), SeedBank::new(seed64))
                .expect("learner");
        let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(20_000));
        for t in 0..8 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[motif_0[t], motif_1[t]], &mut budget);
        }
        let rep = learner.run_offline_loopback(t_loop);
        let ok = rep.contradiction_detected
            && rep.comparator_disagreement_ticks >= 1
            && rep.max_circular_discrepancy >= 1
            && rep.sleep_comparator_flux < 0.0;
        let msg = (!ok).then(|| format!("spurious_cross loopback_rep={rep:?}"));
        let g2b3_task = "G2B.3b:SpuriousCrossLag";
        tally.record(
            format!("{g2b3_task}:seed={seed}"),
            ok,
            &CliffCountersSummary::default(),
            msg,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    // (c) 3-route loopback majority consensus pruning (faulty alt vs faulty primary)
    for primary_is_minority in [false, true] {
        let mut ed = build_lag2_alternating_base_editable(Width::BITS_1, 1);
        let (p1, alt1_motif, p2, alt2_motif): (usize, &[u64], usize, &[u64]) =
            if primary_is_minority {
                (6, &[0, 1, 0, 1, 0, 0], 6, &[0, 1, 0, 1, 0, 0])
            } else {
                (2, &[0, 1], 6, &[0, 1, 0, 1, 0, 0])
            };
        let mut next_c = ed.circuit().clone();
        let (_, _, r1) = build_autonomous_ring_source(&mut next_c, p1, alt1_motif);
        let s1 = splice_comparator_onto_port(&mut next_c, 0, r1).expect("splice 1");
        let (_, _, r2) = build_autonomous_ring_source(&mut next_c, p2, alt2_motif);
        let s2 = splice_comparator_onto_port(&mut next_c, 0, r2).expect("splice 2");
        let otn: Vec<Option<crate::substrate::NodeId>> = (0..ed.circuit().node_count())
            .map(|i| Some(crate::substrate::NodeId(i as u32)))
            .collect();
        ed.recompile_preserving_state(next_c, &otn).expect("recomp");
        ed.register_comparator(s1.sub_node, s1.eqz_node, 0, 0b1, 0)
            .expect("reg1");
        ed.register_comparator(s2.sub_node, s2.eqz_node, 0, 0b1, 0)
            .expect("reg2");

        let mut learner =
            ArkheLearner::from_editable(ed, GrowthConfig::default(), SeedBank::new(seed64))
                .expect("learner");
        let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(20_000));
        // 60 Wake ticks leaves 68 juvenile ticks so maturity + 4-tick consensus trigger within T_loop = 128.
        for t in 0..60 {
            let _ = learner.predict(&mut budget);
            learner.observe(&[(t % 2) as u64], &mut budget);
        }
        let rep = learner.run_offline_loopback(t_loop);
        let follow = learner.run_offline_loopback(64);
        let ok = rep.minority_routes_pruned == 1
            && learner.active_comparator_count() == 1
            && !follow.contradiction_detected
            && follow.comparator_disagreement_ticks == 0
            && follow.max_circular_discrepancy == 0;
        let msg = (!ok).then(|| {
            format!(
                "primary_minority={primary_is_minority}: rep={rep:?}, rem={}, follow={follow:?}",
                learner.active_comparator_count()
            )
        });
        let g2b3_task = format!("G2B.3c:Majority3(pri_min={primary_is_minority})");
        tally.record(
            format!("{g2b3_task}:seed={seed}"),
            ok,
            &CliffCountersSummary::default(),
            msg,
        );
        tally.record_tail_max(
            &g2b3_task,
            "max_loopback_disagreement_ticks",
            rep.comparator_disagreement_ticks as f64,
        );
        tally.record_tail_max(
            &g2b3_task,
            "max_circular_discrepancy",
            rep.max_circular_discrepancy as f64,
        );
    }

    tally
}

// ---------------------------------------------------------------------------
// G2B.4: Stationary 5% noise robustness & NoisyConstant halting
// ---------------------------------------------------------------------------

pub(super) struct G2b4SeedResult {
    pub(super) tally: GateTally,
    pub(super) kt_sum: f64,
    pub(super) h_bayes_class_sum: f64,
    pub(super) sample_count: usize,
}

pub(super) fn theoretical_channel_flip_disagreement(eps_a: f64, eps_b: f64, k_bits: u8) -> f64 {
    if k_bits == 0 {
        return 0.0;
    }
    let collide = if k_bits == 1 {
        1.0
    } else {
        1.0 / ((1u64 << k_bits) as f64 - 1.0)
    };
    let p_agree = (1.0 - eps_a) * (1.0 - eps_b) + eps_a * eps_b * collide;
    (1.0 - p_agree).clamp(0.0, 1.0)
}

pub(super) fn evaluate_g2b4_seed(seed: u32, horizon: u64, warmup: u64) -> G2b4SeedResult {
    let mut tally = GateTally::default();
    let seed64 = u64::from(seed);
    let mut kt_sum = 0.0f64;
    let mut h_bayes_class_sum = 0.0f64;
    let mut sample_count = 0usize;

    let d11 = lfsr_deg11();

    // Positive stationary 5% noise tasks:
    // (label, width, cfg, noisy_channels, oracle_noisy_inputs, is_periodic_class)
    let pos_tasks = [
        (
            "MV_TargetNoise_k1",
            Width::BITS_1,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 1,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 1,
                    add_b: 0,
                },
            },
            vec![2u16],
            0usize,
            false,
        ),
        (
            "MV_TargetNoise_k2",
            Width::BITS_2,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 3,
                    add_b: 1,
                },
            },
            vec![2u16],
            0usize,
            false,
        ),
        (
            "MV_AllChNoise_k1",
            Width::BITS_1,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 1,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 1,
                    add_b: 0,
                },
            },
            vec![0u16, 1u16, 2u16],
            1usize,
            false,
        ),
        (
            "MV_AllChNoise_k2",
            Width::BITS_2,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11 },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 3,
                    add_b: 1,
                },
            },
            vec![0u16, 1u16, 2u16],
            1usize,
            false,
        ),
        (
            "NoisyAlternating_k1",
            Width::BITS_1,
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            vec![0u16],
            0usize,
            true,
        ),
    ];

    for (label, width, cfg, noisy_chs, num_noisy_inputs, is_periodic_class) in pos_tasks {
        let mut noisy_mask = 0u64;
        for &ch in &noisy_chs {
            if ch < 64 {
                noisy_mask |= 1u64 << ch;
            }
        }
        let noise = NoiseModel::IndependentSubstitution {
            epsilon: G2B4_NOISE_EPSILON,
            channels: noisy_chs,
        };
        let trace = run_online_case(
            width,
            WireDelayMode::Combinational,
            None,
            &cfg,
            &noise,
            GrowthConfig::default(),
            seed64,
            horizon,
            warmup,
            u64::MAX,
            DEFAULT_M2B_BUDGET,
        );
        let (oracle_kt, h_bayes_class) = if is_periodic_class {
            (
                run_clean_phase_oracle_target_kt(width, &cfg, &noise, seed64, horizon, warmup),
                channel_substitution_entropy_bits(G2B4_NOISE_EPSILON, width.bits()),
            )
        } else {
            (
                run_causal_oracle_target_kt(width, &cfg, &noise, seed64, horizon, warmup),
                compound_reactive_entropy_bits(G2B4_NOISE_EPSILON, num_noisy_inputs, width.bits()),
            )
        };
        let target_ch = trace.post_warmup_kt.len() - 1;
        let learner_kt = trace.post_warmup_kt[target_ch];
        let paired_diff = (learner_kt - oracle_kt).abs();

        kt_sum += learner_kt;
        h_bayes_class_sum += h_bayes_class;
        sample_count += 1;

        // Disagreement rate and theoretical flip rate from formed target comparator's leaf masks
        let target_comp = trace
            .learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .find(|(_, c)| usize::from(c.target_port) == target_ch);
        let (target_comp_dis_rate, theory_dis_rate, m_pri, m_alt) = match target_comp {
            Some((idx, comp)) => {
                let m_pri = (comp.primary_channel_mask & noisy_mask).count_ones() as usize;
                let m_alt = (comp.alt_channel_mask & noisy_mask).count_ones() as usize;
                let eps_pri = cone_substitution_error_rate(G2B4_NOISE_EPSILON, m_pri, width.bits());
                let eps_alt = cone_substitution_error_rate(G2B4_NOISE_EPSILON, m_alt, width.bits());
                let theory = theoretical_channel_flip_disagreement(eps_pri, eps_alt, width.bits());
                let (ticks, dis) = trace
                    .active_comparator_ticks_by_comp
                    .get(idx)
                    .copied()
                    .unwrap_or((0, 0));
                let rate = (ticks > 0).then_some((dis as f64) / (ticks as f64));
                (rate, theory, m_pri, m_alt)
            }
            None => (None, 0.0, 0, 0),
        };

        let dis_rate_ok = target_comp_dis_rate
            .is_some_and(|r| (r - theory_dis_rate).abs() <= G2B4_DISAGREEMENT_TOL);
        let ok = paired_diff <= G2B4_KT_DIFF_MAX
            && trace.telemetry.disagreement_prune_events == 0
            && trace.telemetry.active_comparator_count >= 1
            && dis_rate_ok;
        let msg = (!ok).then(|| {
            format!(
                "kt={learner_kt:.4}, oracle_kt={oracle_kt:.4}, h_bayes_class={h_bayes_class:.4}, paired_diff={paired_diff:.4}, dis_prunes={}, active_comps={}, dis_rate={target_comp_dis_rate:?} (theory={theory_dis_rate:.4}, m_pri={m_pri}, m_alt={m_alt})",
                trace.telemetry.disagreement_prune_events,
                trace.telemetry.active_comparator_count
            )
        });
        let g2b4_task = format!("G2B.4:{label}");
        tally.record_noisy(format!("{g2b4_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b4_task, GateRegime::Noisy, &trace.events);
        tally.record_tail_max(&g2b4_task, "max_abs_kt_diff", paired_diff);
        if let Some(r) = target_comp_dis_rate {
            tally.record_tail_max(
                &g2b4_task,
                "max_disagreement_dev",
                (r - theory_dis_rate).abs(),
            );
        }
    }

    // NoisyConstant(0) and NoisyConstant(2^k - 1) halting at 0 nodes and 0 redundancy sprouts
    for width in [Width::BITS_1, Width::BITS_2] {
        let mask = width.mask();
        for (tag, val) in [("Const0", 0u64), ("ConstMax", mask)] {
            let cfg = GeneratorConfig::T1_Constant { value: val };
            let noise = NoiseModel::IndependentSubstitution {
                epsilon: G2B4_NOISE_EPSILON,
                channels: vec![0],
            };
            let trace = run_online_case(
                width,
                WireDelayMode::Combinational,
                None,
                &cfg,
                &noise,
                GrowthConfig::default(),
                seed64,
                horizon,
                warmup,
                u64::MAX,
                DEFAULT_M2B_BUDGET,
            );
            let ok = trace.telemetry.final_node_count == 0
                && trace.telemetry.redundancy_sprout_events == 0
                && trace.telemetry.active_comparator_count == 0;
            let msg = (!ok).then(|| {
                format!(
                    "nodes={}, red_sprouts={}, comps={}",
                    trace.telemetry.final_node_count,
                    trace.telemetry.redundancy_sprout_events,
                    trace.telemetry.active_comparator_count
                )
            });
            let g2b4_const_task = format!("G2B.4:Noisy{tag}(k={})", width.bits());
            tally.record_noisy(
                format!("{g2b4_const_task}:seed={seed}"),
                ok,
                &trace.cliff,
                msg,
            );
            tally.note_events(
                "learner",
                &g2b4_const_task,
                GateRegime::Noisy,
                &trace.events,
            );
            let h_const = channel_substitution_entropy_bits(G2B4_NOISE_EPSILON, width.bits());
            tally.record_tail_max(
                &g2b4_const_task,
                "max_abs_kt_diff",
                (trace.post_warmup_kt[0] - h_const).abs(),
            );
        }
    }

    G2b4SeedResult {
        tally,
        kt_sum,
        h_bayes_class_sum,
        sample_count,
    }
}

// ---------------------------------------------------------------------------
// G2B.5: Mid-run channel fault survival & recovery
// ---------------------------------------------------------------------------

pub(super) struct G2b5SeedResult {
    pub(super) tally: GateTally,
    pub(super) advantage_sum: f64,
    pub(super) pair_count: usize,
}

pub(super) fn evaluate_g2b5_seed(seed: u32, horizon: u64, warmup: u64) -> G2b5SeedResult {
    let mut tally = GateTally::default();
    let seed64 = u64::from(seed);
    let mut advantage_sum = 0.0f64;
    let mut pair_count = 0usize;

    let d11 = lfsr_deg11();
    let fault_tick = G2B5_FAULT_TICK.min(horizon / 2);

    let configs = [
        (
            "MV_Fault_k1",
            Width::BITS_1,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 1,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 1,
                    add_b: 0,
                },
            },
        ),
        (
            "MV_Fault_k2",
            Width::BITS_2,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11 },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 3,
                    add_b: 1,
                },
            },
        ),
    ];

    for (label, width, cfg) in configs {
        let fault_eps = 1.0 - 1.0 / 2.0f64.powi(i32::from(width.bits()));
        let noise = NoiseModel::ChannelFaultSchedule {
            base_epsilon: 0.0,
            base_channels: Vec::new(),
            fault_tick,
            fault_epsilon: fault_eps,
            fault_channels: vec![0],
        };
        let pair = run_g2b5_fault_pair(width, &cfg, &noise, seed64, horizon, warmup, fault_tick);

        let mut combined_cliff = pair.cliff_true;
        combined_cliff.accumulate(&pair.cliff_false);

        let kt_adv = pair.kt_false_post_fault - pair.kt_true_post_fault;
        advantage_sum += kt_adv;
        pair_count += 1;

        let tel = &pair.tel_true;
        let ok = tel.redundancy_sprout_events >= 1
            && tel.comparator_disagreement_ticks >= 1
            && tel.driver_handoff_events >= 1
            && tel.disagreement_prune_events >= 1
            && pair.post_recovery_clean_mismatches == 0
            && kt_adv > 0.0;
        let msg = (!ok).then(|| {
            format!(
                "red={}, dis={}, handoff={}, dis_prune={}, post_rec_clean_mis={}, kt_adv={kt_adv:.4} (true={:.4}, false={:.4})",
                tel.redundancy_sprout_events,
                tel.comparator_disagreement_ticks,
                tel.driver_handoff_events,
                tel.disagreement_prune_events,
                pair.post_recovery_clean_mismatches,
                pair.kt_true_post_fault,
                pair.kt_false_post_fault
            )
        });
        let task_name = format!("G2B.5:{label}");
        tally.record(format!("{task_name}:seed={seed}"), ok, &combined_cliff, msg);
        for (arm, run) in [
            ("redundancy", &pair.events_true),
            ("no_redundancy", &pair.events_false),
        ] {
            tally.note_events(arm, &task_name, GateRegime::Clean, run);
        }
        tally.record_tail_min(&task_name, "min_post_fault_kt_advantage", kt_adv);
    }

    G2b5SeedResult {
        tally,
        advantage_sum,
        pair_count,
    }
}

pub(super) struct FaultPairStats {
    pub(super) tel_true: crate::config::ArkheM1Telemetry,
    pub(super) cliff_true: CliffCountersSummary,
    pub(super) cliff_false: CliffCountersSummary,
    pub(super) events_true: EventRun,
    pub(super) events_false: EventRun,
    pub(super) post_recovery_clean_mismatches: u64,
    pub(super) kt_true_post_fault: f64,
    pub(super) kt_false_post_fault: f64,
}

pub(super) fn run_g2b5_fault_pair(
    width: Width,
    cfg: &GeneratorConfig,
    noise: &NoiseModel,
    seed: u64,
    horizon: u64,
    warmup: u64,
    fault_tick: u64,
) -> FaultPairStats {
    let trace_true = run_online_case(
        width,
        WireDelayMode::Combinational,
        None,
        cfg,
        noise,
        GrowthConfig::default(),
        seed,
        horizon,
        warmup,
        fault_tick,
        DEFAULT_M2B_BUDGET,
    );
    let trace_false = run_online_case(
        width,
        WireDelayMode::Combinational,
        None,
        cfg,
        noise,
        GrowthConfig {
            redundancy_sprouting: false,
            ..GrowthConfig::default()
        },
        seed,
        horizon,
        warmup,
        fault_tick,
        DEFAULT_M2B_BUDGET,
    );
    let eval_ticks = horizon.saturating_sub(fault_tick).max(1);
    FaultPairStats {
        tel_true: trace_true.telemetry,
        cliff_true: trace_true.cliff,
        cliff_false: trace_false.cliff,
        events_true: trace_true.events,
        events_false: trace_false.events,
        post_recovery_clean_mismatches: trace_true.post_recovery_clean_mismatches[2],
        kt_true_post_fault: facts_code_bits(
            width,
            eval_ticks,
            trace_true.post_fault_obs_mismatches[2],
        ) / (eval_ticks as f64),
        kt_false_post_fault: facts_code_bits(
            width,
            eval_ticks,
            trace_false.post_fault_obs_mismatches[2],
        ) / (eval_ticks as f64),
    }
}
