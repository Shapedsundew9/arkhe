//! Milestone 2b `G2B.1` (epistemic MDL conservation & starvation) and `G2B.2` (comparator formation).

use super::*;

// ---------------------------------------------------------------------------
// G2B.1: Epistemic MDL conservation, starvation, T2 panel, & M1 compatibility
// ---------------------------------------------------------------------------

pub(super) type ComparatorSpecList = Vec<(NodeId, NodeId, u16, u64, u64)>;

pub(super) fn build_epistemic_conservation_circuit(
    width: Width,
    num_comps: usize,
) -> (Circuit, ComparatorSpecList) {
    let mut c = Circuit::new(width, 3, 1, WireDelayMode::Combinational);
    let d0 = c.add_node(Primitive::Delay { init: 0 });
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let mut comp_defs = Vec::with_capacity(num_comps);
    for m in 0..num_comps {
        let alt_ch = if m == 0 { 1u16 } else { 2u16 };
        let pri_src = tap_source(&mut c, SignalSource::NodeOut { node: d0, port: 0 });
        let d_alt = c.add_node(Primitive::Delay { init: 0 });
        let sub = c.add_node(Primitive::Sub);
        let eqz = c.add_node(Primitive::Eqz);
        c.connect(
            SignalSource::BoundaryIn(alt_ch),
            SignalSink::NodeIn {
                node: d_alt,
                port: 0,
            },
        );
        c.connect(pri_src, SignalSink::NodeIn { node: sub, port: 0 });
        c.connect(
            SignalSource::NodeOut {
                node: d_alt,
                port: 0,
            },
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        comp_defs.push((sub, eqz, 0, 1u64 << 0, 1u64 << alt_ch));
    }
    (c, comp_defs)
}

pub(super) fn check_epistemic_mdl_for_seed(seed: u64, max_err_out: &mut f64) -> Result<(), String> {
    let mut max_err_b_per_sym = 0.0f64;
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0x51a7_c0de);

    for width in [Width::BITS_1, Width::BITS_2] {
        let card = if width == Width::BITS_1 { 2u64 } else { 4u64 };
        for m in [0usize, 1, 2] {
            for noisy in [false, true] {
                let (circuit, comp_defs) = build_epistemic_conservation_circuit(width, m);
                let debts = well_mixed_description_debts(&circuit);
                let config = EconomyConfig {
                    juvenile_ticks: 0,
                    reserve_cap: ReserveCap::Uncapped,
                    ..EconomyConfig::default()
                };
                let initial_sum: f64 = (circuit.node_count() as f64) * config.initial_energy;
                let mut live =
                    LiveCircuit::new(circuit.clone(), &debts, config, SeedBank::new(seed), 8)
                        .map_err(|e| format!("LiveCircuit init failed: {e:?}"))?;
                for &(sub, eqz, tp, pm, am) in &comp_defs {
                    live.register_comparator(sub, eqz, tp, pm, am)
                        .map_err(|e| format!("register_comparator failed: {e:?}"))?;
                }

                let t_total = 180usize;
                let mut facts = Vec::with_capacity(t_total);
                let mut preds = Vec::with_capacity(t_total);
                let mut phases = Vec::with_capacity(t_total);
                let mut comp_pri_traces = vec![Vec::with_capacity(t_total); m];
                let mut comp_alt_traces = vec![Vec::with_capacity(t_total); m];

                let mut prev_driver = 0u64;
                for tick in 0..t_total {
                    let phase = if (60..120).contains(&tick) {
                        EpistemicTickPhase::Sleep
                    } else {
                        EpistemicTickPhase::Wake
                    };
                    let exec_phase = match phase {
                        EpistemicTickPhase::Wake => ExecutionPhase::Wake,
                        EpistemicTickPhase::Sleep => ExecutionPhase::Sleep,
                    };
                    live.set_phase(exec_phase)
                        .map_err(|e| format!("set_phase failed: {e:?}"))?;
                    phases.push(phase);

                    let clean_next = (prev_driver + 1) % card;
                    let ch0 = if noisy && (rng.next_u64() % 20 == 0) {
                        (prev_driver + 1) % card
                    } else {
                        prev_driver
                    };
                    let ch1 = if noisy && (rng.next_u64() % 20 == 0) {
                        (ch0 + 1) % card
                    } else {
                        ch0
                    };
                    let ch2 = ch0;

                    let pred = live
                        .predict(&[ch0, ch1, ch2])
                        .map_err(|e| format!("predict failed: {e:?}"))?;
                    preds.push(pred[0]);
                    let node_outs = node_output_values(live.circuit(), live.state());
                    let compiled = live.circuit().compile().expect("compiled");
                    let wires = live.state().wire_values();
                    for (ci, &(sub, ..)) in comp_defs.iter().enumerate() {
                        let sub_in = &compiled.node_input_wires()[sub.index()];
                        comp_pri_traces[ci].push(width.normalize(wires[sub_in[0]]));
                        comp_alt_traces[ci].push(width.normalize(wires[sub_in[1]]));
                    }
                    let _ = node_outs;

                    match phase {
                        EpistemicTickPhase::Wake => {
                            let fact_sym = if noisy && (rng.next_u64() % 20 == 0) {
                                (clean_next + 1) % card
                            } else {
                                clean_next
                            };
                            facts.push(fact_sym);
                            live.settle(&[fact_sym])
                                .map_err(|e| format!("settle failed: {e:?}"))?;
                        }
                        EpistemicTickPhase::Sleep => {
                            facts.push(0);
                            live.settle_sleep()
                                .map_err(|e| format!("settle_sleep failed: {e:?}"))?;
                        }
                    }
                    prev_driver = clean_next;
                }

                let final_sum: f64 = live.economy().nodes().iter().map(|n| n.energy).sum();
                let live_delta_e = final_sum - initial_sum;
                let comp_traces: Vec<EpistemicComparatorTrace<'_>> = comp_defs
                    .iter()
                    .enumerate()
                    .map(|(ci, &(_, _, tp, pm, am))| EpistemicComparatorTrace {
                        target_port: usize::from(tp),
                        registered_at_tick: 0,
                        primary_channel_mask: pm,
                        alt_channel_mask: am,
                        primary_predictions: &comp_pri_traces[ci],
                        alt_predictions: &comp_alt_traces[ci],
                    })
                    .collect();

                let mdl_delta = epistemic_null_calibrated_mdl_delta_with_tax(
                    &circuit,
                    0.0,
                    0,
                    &[&facts],
                    &[&preds],
                    &phases,
                    &comp_traces,
                    config.null_model,
                    config.split_code_tax,
                )
                .map_err(|e| format!("epistemic mdl eval error: {e:?}"))?;

                let err_b_per_sym = (live_delta_e - (-mdl_delta)).abs() / (t_total as f64);
                max_err_b_per_sym = max_err_b_per_sym.max(err_b_per_sym);
                *max_err_out = max_err_b_per_sym;
                if err_b_per_sym > G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL {
                    return Err(format!(
                        "width={width:?} M={m} noisy={noisy}: err={err_b_per_sym:.3e} > {:.3e}",
                        G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn build_wake_comparator_starve_live(
    config: EconomyConfig,
    seed: u64,
) -> Result<
    (
        LiveCircuit,
        crate::substrate::NodeId,
        crate::substrate::NodeId,
    ),
    String,
> {
    let mut circuit = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let pri_d = circuit.add_node(Primitive::Delay { init: 0 });
    let split = circuit.add_node(Primitive::Split);
    let alt_d = circuit.add_node(Primitive::Delay { init: 0 });
    let sub = circuit.add_node(Primitive::Sub);
    let eqz = circuit.add_node(Primitive::Eqz);
    circuit.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: pri_d,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: pri_d,
            port: 0,
        },
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: split,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    circuit.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: alt_d,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: alt_d,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    circuit.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    let debts = well_mixed_description_debts(&circuit);
    let mut live = LiveCircuit::new(circuit, &debts, config, SeedBank::new(seed), 8)
        .map_err(|e| format!("LiveCircuit err: {e:?}"))?;
    live.register_comparator(sub, eqz, 0, 0b01, 0b10)
        .map_err(|e| format!("register err: {e:?}"))?;
    Ok((live, sub, eqz))
}

pub(super) fn check_comparator_starvation_for_seed(
    seed: u64,
    max_starved_energy_out: &mut f64,
) -> Result<(), String> {
    let width = Width::BITS_1;
    let config = EconomyConfig::default();

    // 1. Silent comparator (0==0) in Wake on alternating truth starves.
    {
        let (mut live, sub, eqz) = build_wake_comparator_starve_live(config, seed)?;
        for t in 0..256u64 {
            let x = t % 2;
            let next_x = (t + 1) % 2;
            live.predict(&[x, 0]).expect("predict");
            live.settle(&[next_x]).expect("settle");
        }
        let e_eqz = live.economy().nodes()[eqz.index()].energy;
        let e_sub = live.economy().nodes()[sub.index()].energy;
        *max_starved_energy_out = (*max_starved_energy_out).max(e_eqz.max(e_sub));
        if e_eqz > 0.0 && e_sub > 0.0 {
            return Err("silent comparator failed to starve in Wake".to_owned());
        }
    }

    // 2. Constant comparator on T1_Constant(0) across Wake+Sleep gains 0.0 flux and starves.
    {
        let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let alt_d = circuit.add_node(Primitive::Delay { init: 0 });
        let sub = circuit.add_node(Primitive::Sub);
        let eqz = circuit.add_node(Primitive::Eqz);
        circuit.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: alt_d,
                port: 0,
            },
        );
        circuit.connect(
            SignalSource::NodeOut {
                node: alt_d,
                port: 0,
            },
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        circuit.connect(
            SignalSource::NodeOut {
                node: alt_d,
                port: 0,
            },
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        circuit.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        let debts = well_mixed_description_debts(&circuit);
        let mut econ =
            EconomyState::new(config, width, circuit.node_count(), 1, 1, 192).expect("econ init");
        econ.assign_sprout_debts(&debts);
        econ.register_comparator(sub, eqz, 0, 0b01, 0b01)
            .expect("register comp");
        let ancestry = crate::structural::ComparatorCausalAncestry {
            base: crate::structural::CausalAncestry {
                port_shares: vec![vec![0.0; circuit.node_count()]],
                next_register_eligibility: vec![vec![0.0; circuit.node_count()]],
            },
            comparator_shares: vec![vec![0.0, 0.5, 0.5]],
        };
        let mut flux_sleep = 0.0f64;
        for t in 0..256 {
            econ.set_phase(ExecutionPhase::Wake);
            let _ = econ.score_port_single(0, 0, 0);
            let obs = econ
                .observe_comparators(&[0], &[0], &[1], Some(&[0]))
                .expect("observe");
            let maint = if t == usize::try_from(config.juvenile_ticks).unwrap_or(128) {
                debts.clone()
            } else {
                vec![0.0; circuit.node_count()]
            };
            econ.apply_causal_tick_with_comparators(
                &[0.0],
                &obs.rewards,
                obs.agreements,
                obs.disagreements,
                &ancestry,
                &maint,
            )
            .expect("tick");
        }
        for _ in 0..192 {
            econ.set_phase(ExecutionPhase::Sleep);
            let obs = econ
                .observe_comparators(&[0], &[0], &[1], None)
                .expect("observe");
            flux_sleep += obs.rewards[0];
            let maint = vec![0.0; circuit.node_count()];
            econ.apply_causal_tick_with_comparators(
                &[0.0],
                &obs.rewards,
                obs.agreements,
                obs.disagreements,
                &ancestry,
                &maint,
            )
            .expect("tick");
        }
        let e_eqz = econ.nodes()[eqz.index()].energy;
        *max_starved_energy_out = (*max_starved_energy_out).max(e_eqz);
        if flux_sleep.abs() > 1e-12 || e_eqz > 0.0 {
            return Err(format!(
                "constant Sleep comparator did not starve with 0 flux (flux={flux_sleep:.3e}, e_eqz={e_eqz:.3})",
            ));
        }
    }

    // 3. Agreeing-wrong comparator in Wake (pri == alt, wrong vs truth after prefix) drains negative flux & starves.
    {
        let (mut live, sub, eqz) = build_wake_comparator_starve_live(config, seed)?;
        for t in 0..256u64 {
            let truth_now = t % 2;
            let truth_next = (t + 1) % 2;
            let input_sym = if t < 12 { truth_next } else { 1 - truth_next };
            live.predict(&[input_sym, input_sym]).expect("predict");
            live.settle(&[truth_now]).expect("settle");
        }
        let comp_flux = live.economy().cumulative_comparator_flux();
        let e_eqz = live.economy().nodes()[eqz.index()].energy;
        let e_sub = live.economy().nodes()[sub.index()].energy;
        *max_starved_energy_out = (*max_starved_energy_out).max(e_eqz.max(e_sub));
        if comp_flux >= 0.0
            || live.economy().comparator_disagreement_ticks() != 0
            || (e_eqz > 0.0 && e_sub > 0.0)
        {
            return Err(format!(
                "agreeing-wrong comparator failed to starve (flux={comp_flux:.3}, disagree={}, e_eqz={e_eqz:.3}, e_sub={e_sub:.3})",
                live.economy().comparator_disagreement_ticks()
            ));
        }
    }

    Ok(())
}

pub(super) fn evaluate_g2b1_seed(seed: u32, horizon: u64, warmup: u64) -> (GateTally, f64) {
    let mut tally = GateTally::default();
    let seed64 = u64::from(seed);
    let mut max_mdl_err = 0.0f64;

    // (a) Deterministic epistemic MDL + starvation
    let (mdl_ok, mdl_msg) = match check_epistemic_mdl_for_seed(seed64, &mut max_mdl_err) {
        Ok(()) => (true, None),
        Err(msg) => (false, Some(msg)),
    };
    tally.record_tail_max("G2B.1a:epistemic_mdl", "max_epistemic_mdl_err", max_mdl_err);
    tally.record(
        format!("G2B.1a:epistemic_mdl:seed={seed}"),
        mdl_ok,
        &CliffCountersSummary::default(),
        mdl_msg,
    );

    let mut max_starved_energy = 0.0f64;
    let (starv_ok, starv_msg) =
        match check_comparator_starvation_for_seed(seed64, &mut max_starved_energy) {
            Ok(()) => (true, None),
            Err(msg) => (false, Some(msg)),
        };
    tally.record_tail_max(
        "G2B.1a:starvation",
        "max_starved_energy",
        max_starved_energy,
    );
    tally.record(
        format!("G2B.1a:starvation:seed={seed}"),
        starv_ok,
        &CliffCountersSummary::default(),
        starv_msg,
    );

    // (b) T2 coupling panel + M1 core compatibility with default redundancy_sprouting = true
    let d0 = lfsr_deg5();
    let d1 = lfsr_deg4();
    let t2_panel = [
        (
            "T2_DelayedAffine(Comb)",
            Width::BITS_2,
            WireDelayMode::Combinational,
            1usize,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 2,
                mul_a: 3,
                add_b: 1,
            },
        ),
        (
            "T2_DelayedAffine(TPH)",
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            1usize,
            GeneratorConfig::T2_DelayedAffine {
                driver: d0.clone(),
                lag: 3,
                mul_a: 3,
                add_b: 1,
            },
        ),
        (
            "T2_CrossLinear(Add,Comb)",
            Width::BITS_2,
            WireDelayMode::Combinational,
            2usize,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
        ),
        (
            "T2_CrossLinear(Sub,TPH)",
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            2usize,
            GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 3,
                op: CrossLinearOp::Sub,
            },
        ),
        (
            "T2_CrossNonlinear(AddEqz,Comb)",
            Width::BITS_2,
            WireDelayMode::Combinational,
            2usize,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::AddEqz,
            },
        ),
        (
            "T2_CrossNonlinear(MulEqz,TPH)",
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            2usize,
            GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1,
                lag_0: 3,
                lag_1: 4,
                op: CrossNonlinearOp::MulEqz,
            },
        ),
    ];

    for (label, width, wire_delay, target_ch, cfg) in t2_panel {
        let trace = run_online_case(
            width,
            wire_delay,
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
        let clean_mis = trace.post_warmup_clean_mismatches[target_ch];
        let kt = trace.post_warmup_kt[target_ch];
        let ok = clean_mis == 0 && kt <= G2B1_EXCESS_BITS_MAX;
        let msg = (!ok).then(|| format!("clean_mis={clean_mis}, excess={kt:.5}"));
        let g2b1_task = format!("G2B.1b:{label}");
        tally.record(format!("{g2b1_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b1_task, GateRegime::Clean, &trace.events);
        tally.record_tail_max(&g2b1_task, "max_target_kt_bits", kt);
    }

    let m1_compat = [
        (
            "M1_Const(0)",
            Width::BITS_2,
            WireDelayMode::Combinational,
            GeneratorConfig::T1_Constant { value: 0 },
            true,
        ),
        (
            "M1_Alternating(Comb)",
            Width::BITS_1,
            WireDelayMode::Combinational,
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            false,
        ),
        (
            "M1_Alternating(TPH)",
            Width::BITS_1,
            WireDelayMode::TicksPerHop,
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            false,
        ),
        (
            "M1_PeriodicMotif",
            Width::BITS_2,
            WireDelayMode::Combinational,
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3, 2],
            },
            false,
        ),
        (
            "M1_CounterMod3",
            Width::BITS_2,
            WireDelayMode::Combinational,
            GeneratorConfig::T3b_CounterModN {
                modulus: 3,
                init: 0,
            },
            false,
        ),
        (
            "M1_AffineLag1",
            Width::BITS_2,
            WireDelayMode::Combinational,
            GeneratorConfig::T1_AffineLag1 {
                mul_a: 3,
                add_b: 1,
                init: 0,
            },
            false,
        ),
        (
            "M1_CounterPow2",
            Width::BITS_2,
            WireDelayMode::Combinational,
            GeneratorConfig::T3b_CounterPow2 {
                log2_modulus: 2,
                init: 0,
            },
            false,
        ),
    ];

    for (label, width, wire_delay, cfg, expect_zero_nodes) in m1_compat {
        let trace = run_online_case(
            width,
            wire_delay,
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
        let clean_mis = trace.post_warmup_clean_mismatches[0];
        let kt = trace.post_warmup_kt[0];
        let zero_node_ok = !expect_zero_nodes || trace.telemetry.final_node_count == 0;
        let ok = clean_mis == 0 && kt <= G2B1_EXCESS_BITS_MAX && zero_node_ok;
        let msg = (!ok).then(|| {
            format!(
                "clean_mis={clean_mis}, excess={kt:.5}, nodes={}",
                trace.telemetry.final_node_count
            )
        });
        let g2b1_task = format!("G2B.1b:{label}");
        tally.record(format!("{g2b1_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b1_task, GateRegime::Clean, &trace.events);
        tally.record_tail_max(&g2b1_task, "max_target_kt_bits", kt);
    }

    (tally, max_mdl_err)
}

// ---------------------------------------------------------------------------
// G2B.2: Spontaneous redundancy sprouting, causal disjointness & anti-bloat
// ---------------------------------------------------------------------------

pub(super) fn build_causal_split_tph_editable(width: Width) -> EditableCircuit {
    let mut c = Circuit::new(width, 3, 3, WireDelayMode::TicksPerHop);
    let split = c.add_node(Primitive::Split);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    let econ = EconomyConfig::default();
    let mut editable = EditableCircuit::new(c, econ).expect("valid split-primary editable");
    if let Some(ne) = editable.economy_mut().node_mut(split.index()) {
        ne.juvenile_ticks = econ.juvenile_ticks;
    }
    editable
}

pub(super) fn check_comparator_disjointness(
    learner: &ArkheLearner,
    target_port: u16,
    is_multiview: bool,
) -> Result<usize, String> {
    let circuit = learner.editable().circuit();
    let comps = learner.editable().economy().comparators();
    let mut target_port_comps = 0usize;
    let mut counts_by_port = vec![0usize; usize::from(circuit.num_outputs())];

    for comp in comps {
        let port_idx = usize::from(comp.target_port);
        counts_by_port[port_idx] += 1;
        if comp.target_port == target_port {
            target_port_comps += 1;
        }
        let pri_info = derivation_cone_info(
            circuit,
            &[SignalSink::NodeIn {
                node: comp.sub_node,
                port: 0,
            }],
        );
        let alt_info = derivation_cone_info(
            circuit,
            &[SignalSink::NodeIn {
                node: comp.sub_node,
                port: 1,
            }],
        );
        if !pri_info.excl_nodes.is_disjoint(&alt_info.excl_nodes) {
            return Err(format!(
                "port {} comparator shares interior nodes",
                comp.target_port
            ));
        }
        if !pri_info
            .excl_reactive_leaves
            .is_disjoint(&alt_info.excl_reactive_leaves)
        {
            return Err(format!(
                "port {} comparator shares reactive leaves",
                comp.target_port
            ));
        }
        if (!is_multiview || comp.target_port == target_port)
            && (comp.primary_channel_mask & comp.alt_channel_mask) != 0
        {
            return Err(format!(
                "port {} comparator masks overlap ({:#x} & {:#x})",
                comp.target_port, comp.primary_channel_mask, comp.alt_channel_mask
            ));
        }
        if is_multiview
            && comp.target_port == target_port
            && (comp.primary_channel_mask == 0 || comp.alt_channel_mask == 0)
        {
            return Err(format!(
                "multiview port {target_port} comparator missing disjoint nonzero channels"
            ));
        }
    }

    for (p, &cnt) in counts_by_port.iter().enumerate() {
        if cnt > 1 {
            return Err(format!(
                "anti-bloat violation: port {p} has {cnt} comparators"
            ));
        }
    }
    Ok(target_port_comps)
}

pub(super) fn evaluate_g2b2_seed(seed: u32, horizon: u64, warmup: u64) -> GateTally {
    let mut tally = GateTally::default();
    let seed64 = u64::from(seed);
    let d11 = lfsr_deg11();

    let mv_tasks = [
        (
            "MV_Affine_k1_Comb",
            Width::BITS_1,
            WireDelayMode::Combinational,
            false,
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
            "MV_Affine_k2_Comb",
            Width::BITS_2,
            WireDelayMode::Combinational,
            false,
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
        ),
        (
            "MV_Eqz_k2_Comb",
            Width::BITS_2,
            WireDelayMode::Combinational,
            false,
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
                    add_b: 1,
                },
                target: MultiViewTarget::Eqz { lag: 3, add_b: 2 },
            },
        ),
        (
            "MV_AddEqz_k2_Comb",
            Width::BITS_2,
            WireDelayMode::Combinational,
            false,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 3,
                    mul_a: 1,
                    add_b: 0,
                },
                target: MultiViewTarget::AddEqz { lag_a: 5, lag_b: 6 },
            },
        ),
        (
            "MV_MulEqz_k2_Comb",
            Width::BITS_2,
            WireDelayMode::Combinational,
            false,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 3,
                    mul_a: 1,
                    add_b: 0,
                },
                target: MultiViewTarget::MulEqz { lag_a: 5, lag_b: 6 },
            },
        ),
        (
            "MV_Affine_k2_TphSplit",
            Width::BITS_2,
            WireDelayMode::TicksPerHop,
            true,
            GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11 },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 1,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 4,
                    mul_a: 1,
                    add_b: 0,
                },
            },
        ),
    ];

    for (label, width, wire_delay, split_tph, cfg) in mv_tasks {
        let init_ed = split_tph.then(|| build_causal_split_tph_editable(width));
        let trace = run_online_case(
            width,
            wire_delay,
            init_ed,
            &cfg,
            &NoiseModel::None,
            GrowthConfig::default(),
            seed64,
            horizon,
            warmup,
            u64::MAX,
            DEFAULT_M2B_BUDGET,
        );
        let disjoint_res = check_comparator_disjointness(&trace.learner, 2, true);
        let (ok, msg) = match disjoint_res {
            Err(e) => (false, Some(e)),
            Ok(target_comps) => {
                let target_starv = trace.learner.port_starvation_prune_events()[2];
                let comp_starv = trace.learner.comparator_starvation_prune_events();
                let good = target_comps == 1
                    && target_starv == 0
                    && comp_starv == 0
                    && trace.post_warmup_clean_mismatches[2] == 0
                    && trace.settled_comparator_ticks > 0
                    && trace.settled_comparator_disagreements == 0
                    && trace.settled_max_circular_distance == 0;
                let err_msg = (!good).then(|| {
                    format!(
                        "target_comps={target_comps}, target_starv={target_starv}, comp_starv={comp_starv}, clean_mis={}, settled=({}/{}, circ={})",
                        trace.post_warmup_clean_mismatches[2],
                        trace.settled_comparator_disagreements,
                        trace.settled_comparator_ticks,
                        trace.settled_max_circular_distance
                    )
                });
                (good, err_msg)
            }
        };
        let g2b2_task = format!("G2B.2:{label}");
        let target_comps_count = trace
            .learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == 2)
            .count();
        tally.record(format!("{g2b2_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b2_task, GateRegime::Clean, &trace.events);
        tally.record_tail_min(&g2b2_task, "min_target_comps", target_comps_count as f64);
        tally.record_tail_min(
            &g2b2_task,
            "min_settled_comp_ticks",
            trace.settled_comparator_ticks as f64,
        );
    }

    let t1_tasks = [
        (
            "T1_Alternating_k1",
            Width::BITS_1,
            GeneratorConfig::T1_Alternating { a: 0, b: 1 },
        ),
        (
            "T1_PeriodicMotif_k2",
            Width::BITS_2,
            GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3, 2],
            },
        ),
    ];
    for (label, width, cfg) in t1_tasks {
        let trace = run_online_case(
            width,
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
        let (ok, msg) = match check_comparator_disjointness(&trace.learner, 0, false) {
            Err(e) => (false, Some(e)),
            Ok(target_comps) => {
                let target_starv = trace.learner.port_starvation_prune_events()[0];
                let comp_starv = trace.learner.comparator_starvation_prune_events();
                let good = target_comps == 1
                    && target_starv == 0
                    && comp_starv == 0
                    && trace.post_warmup_clean_mismatches[0] == 0
                    && trace.settled_comparator_ticks > 0
                    && trace.settled_comparator_disagreements == 0
                    && trace.settled_max_circular_distance == 0;
                let err_msg = (!good).then(|| {
                    format!(
                        "target_comps={target_comps}, target_starv={target_starv}, comp_starv={comp_starv}, clean_mis={}, settled=({}/{}, circ={})",
                        trace.post_warmup_clean_mismatches[0],
                        trace.settled_comparator_disagreements,
                        trace.settled_comparator_ticks,
                        trace.settled_max_circular_distance
                    )
                });
                (good, err_msg)
            }
        };
        let g2b2_task = format!("G2B.2:{label}");
        let target_comps_count = trace
            .learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == 0)
            .count();
        tally.record(format!("{g2b2_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b2_task, GateRegime::Clean, &trace.events);
        tally.record_tail_min(&g2b2_task, "min_target_comps", target_comps_count as f64);
        tally.record_tail_min(
            &g2b2_task,
            "min_settled_comp_ticks",
            trace.settled_comparator_ticks as f64,
        );
    }

    let d11 = lfsr_deg11();
    let d9 = lfsr_deg9();
    for (label, wire_delay) in [
        (
            "T2_NonRedundant_deg11xdeg9_Comb",
            WireDelayMode::Combinational,
        ),
        ("T2_NonRedundant_deg11xdeg9_TPH", WireDelayMode::TicksPerHop),
    ] {
        let cfg = GeneratorConfig::T2_CrossNonlinear {
            driver_0: d11.clone(),
            driver_1: d9.clone(),
            lag_0: 4,
            lag_1: 4,
            op: CrossNonlinearOp::MulEqzPair,
        };
        let trace = run_online_case(
            Width::BITS_1,
            wire_delay,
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
        let ok = trace.telemetry.active_comparator_count == 0
            && trace.telemetry.redundancy_sprout_events == 0;
        let msg = (!ok).then(|| {
            format!(
                "active_comps={}, red_sprouts={}",
                trace.telemetry.active_comparator_count, trace.telemetry.redundancy_sprout_events
            )
        });
        let g2b2_task = format!("G2B.2:{label}");
        let target_comps_count = trace
            .learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == 2)
            .count();
        tally.record(format!("{g2b2_task}:seed={seed}"), ok, &trace.cliff, msg);
        tally.note_events("learner", &g2b2_task, GateRegime::Clean, &trace.events);
        tally.record_tail_min(&g2b2_task, "min_target_comps", target_comps_count as f64);
        tally.record_tail_min(
            &g2b2_task,
            "min_settled_comp_ticks",
            trace.settled_comparator_ticks as f64,
        );
    }

    tally
}
