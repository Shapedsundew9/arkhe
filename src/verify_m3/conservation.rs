//! Gate `G3.1`: Epistemic MDL conservation & detour functional transparency evaluation.

use super::*;

// ---------------------------------------------------------------------------
// G3.1: Epistemic MDL conservation & detour functional transparency
// ---------------------------------------------------------------------------

pub(super) fn build_conservation_base_editable(
    family: &str,
    width: Width,
    econ: EconomyConfig,
    growth: GrowthConfig,
    init_pri: u64,
    init_alt: u64,
) -> (EditableCircuit, u16) {
    let (mut ed, target_port) = match family {
        "T1" => {
            let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
            let motif = if width == Width::BITS_1 {
                vec![0, 0, 0, 0, 1]
            } else {
                vec![0, 1, 3, 2, 1]
            };
            build_autonomous_ring(&mut c, motif.len(), &motif, 0);
            (
                EditableCircuit::new_with_growth(c, econ, &growth).expect("T1 ring"),
                0,
            )
        }
        "T2" => {
            let mut c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
            let d = c.add_node(Primitive::Delay {
                init: width.normalize(init_pri),
            });
            c.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: d, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: d, port: 0 },
                SignalSink::BoundaryOut(1),
            );
            (
                EditableCircuit::new_with_growth(c, econ, &growth).expect("T2 circuit"),
                1,
            )
        }
        _ => {
            let mut c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
            let d_pri = c.add_node(Primitive::Delay {
                init: width.normalize(init_pri),
            });
            c.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn {
                    node: d_pri,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: d_pri,
                    port: 0,
                },
                SignalSink::BoundaryOut(2),
            );
            let d_alt = c.add_node(Primitive::Delay {
                init: width.normalize(init_alt),
            });
            c.connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn {
                    node: d_alt,
                    port: 0,
                },
            );
            let c1 = materialize_const_loop(&mut c, 1);
            let add_alt = c.add_node(Primitive::Add);
            c.connect(
                SignalSource::NodeOut {
                    node: d_alt,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: add_alt,
                    port: 0,
                },
            );
            c.connect(
                c1,
                SignalSink::NodeIn {
                    node: add_alt,
                    port: 1,
                },
            );
            let alt_src = SignalSource::NodeOut {
                node: add_alt,
                port: 0,
            };
            let comp = splice_comparator_onto_port(&mut c, 2, alt_src).expect("comp splice");
            let mut ed =
                EditableCircuit::new_with_growth(c, econ, &growth).expect("MV comp circuit");
            ed.register_comparator(comp.sub_node, comp.eqz_node, 2, 1 << 0, 1 << 1)
                .expect("register comp");
            (ed, 2)
        }
    };
    for node_econ in ed.economy_mut().nodes_mut() {
        node_econ.juvenile_ticks = 0;
        node_econ.debt_paid = true;
    }
    (ed, target_port)
}

pub(super) fn check_edit_window_transparency(
    editable: &EditableCircuit,
    edit: &DetourEdit,
    target_port: u16,
    input_frames: &[Vec<u64>],
) -> Result<(), String> {
    let width = editable.circuit().width();
    let orig_compiled = editable.compiled();
    let mut orig_state = ScalarState::new(orig_compiled);
    orig_state
        .set_registers(orig_compiled, editable.state().registers())
        .map_err(|e| format!("orig set_registers: {e}"))?;
    let edit_compiled = edit
        .circuit
        .compile()
        .map_err(|e| format!("edit compile: {e}"))?;
    let mut edit_state = ScalarState::new(&edit_compiled);
    edit_state
        .set_registers(&edit_compiled, &edit.initial_registers)
        .map_err(|e| format!("edit set_registers: {e}"))?;

    let mut o1 = vec![0u64; usize::from(orig_compiled.num_outputs())];
    let mut o2 = vec![0u64; usize::from(edit_compiled.num_outputs())];
    let tp = usize::from(target_port);

    for (t, inp) in input_frames.iter().enumerate() {
        orig_state
            .step(orig_compiled, inp, &mut o1)
            .map_err(|e| format!("orig step: {e}"))?;
        edit_state
            .step(&edit_compiled, inp, &mut o2)
            .map_err(|e| format!("edit step: {e}"))?;
        let expected = if edit.class == DetourClass::D2OneFire && t == 0 {
            width.add(o1[tp], 1)
        } else {
            o1[tp]
        };
        if o2[tp] != expected {
            return Err(format!(
                "transparency mismatch ({}, t={t}): got {}, expected {expected}",
                edit.class, o2[tp]
            ));
        }
    }
    Ok(())
}

pub(super) struct G31SeedResult {
    pub(super) tally: GateTally,
    pub(super) max_mdl_err: f64,
}

pub(super) fn evaluate_g31_seed(seed: u32) -> G31SeedResult {
    let mut tally = GateTally::default();
    let mut max_mdl_err = 0.0f64;
    let seed64 = u64::from(seed);
    let growth = GrowthConfig {
        redundancy_sprouting: false,
        ..GrowthConfig::default()
    };
    let d0 = d0_lfsr();
    let d11 = d11_lfsr();

    // 1. Epistemic MDL conservation probes (`ReserveCap::Uncapped`, Established `juv=0` & Juvenile).
    for family in ["T1", "T2", "T2_MultiViewCoupled"] {
        for width in [Width::BITS_1, Width::BITS_2] {
            for &eps in &[0.0f64, 0.05f64] {
                for &mode in &[InjectionMode::Established, InjectionMode::Juvenile] {
                    let juv_ticks = match mode {
                        InjectionMode::Established => 0,
                        InjectionMode::Juvenile => EconomyConfig::default().juvenile_ticks,
                    };
                    let econ = EconomyConfig {
                        juvenile_ticks: juv_ticks,
                        reserve_cap: ReserveCap::Uncapped,
                        ..EconomyConfig::default()
                    };
                    let gen_cfg = match family {
                        "T1" => GeneratorConfig::T1_PeriodicMotif {
                            motif: if width == Width::BITS_1 {
                                vec![0, 0, 0, 0, 1]
                            } else {
                                vec![0, 1, 3, 2, 1]
                            },
                        },
                        "T2" => GeneratorConfig::T2_DelayedAffine {
                            driver: d0.clone(),
                            lag: 2,
                            mul_a: 1,
                            add_b: 0,
                        },
                        _ => GeneratorConfig::T2_MultiViewCoupled {
                            driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                            view_0: MultiViewTransform {
                                delay: 0,
                                mul_a: 1,
                                add_b: 0,
                            },
                            view_1: MultiViewTransform {
                                delay: 0,
                                mul_a: 1,
                                add_b: width.mask(),
                            },
                            target: MultiViewTarget::Affine {
                                lag: 2,
                                mul_a: 1,
                                add_b: 0,
                            },
                        },
                    };
                    let target_port_hint: u16 = match family {
                        "T1" => 0,
                        "T2" => 1,
                        _ => 2,
                    };

                    for &class in &DetourClass::ALL {
                        let sb = SeedBank::new(seed64);
                        let generator = gen_cfg.build(width).expect("valid conservation gen");
                        let channels = usize::from(generator.channels());
                        let noise = if eps > 0.0 {
                            NoiseModel::IndependentSubstitution {
                                epsilon: eps,
                                channels: vec![target_port_hint],
                            }
                        } else {
                            NoiseModel::None
                        };
                        let mut env = NoisyEnvironment::new(generator, noise, sb).expect("env");
                        let mut warm0 = vec![0u64; channels];
                        let mut warm1 = vec![0u64; channels];
                        let mut obs = vec![0u64; channels];
                        if family != "T1" {
                            env.step_frame(&mut warm0, &mut obs);
                            env.step_frame(&mut warm1, &mut obs);
                        }
                        let (base_ed, target_port) = build_conservation_base_editable(
                            family,
                            width,
                            econ,
                            growth,
                            warm0[0],
                            *warm0.get(1).unwrap_or(&0),
                        );
                        let mut probe_growth = growth;
                        probe_growth.sprout_interval = 1_000_000;
                        let init_e_sum: f64 =
                            base_ed.economy().nodes().iter().map(|n| n.energy).sum();
                        let init_code_bits =
                            circuit_code_bits_with_tax(base_ed.circuit(), 0, econ.split_code_tax);
                        let mut learner =
                            ArkheLearner::from_editable(base_ed, probe_growth, sb).expect("lrn");
                        if family != "T1" {
                            learner.set_prev_observed_frame(&warm1);
                        }
                        let mut budget =
                            TickBudget::new(crate::harness::study::scaled_tick_total(100_000));
                        let mut clean = vec![0u64; channels];
                        let num_out = usize::from(learner.editable().circuit().num_outputs());

                        let pre_ticks = 24usize;
                        let post_ticks = 160usize;
                        let total_ticks = pre_ticks + post_ticks;
                        let mut facts = vec![Vec::with_capacity(total_ticks); num_out];
                        let mut preds = vec![Vec::with_capacity(total_ticks); num_out];
                        let mut phases = Vec::with_capacity(total_ticks);
                        let has_comp = !learner.editable().economy().comparators().is_empty();
                        let mut comp_pri = Vec::with_capacity(total_ticks);
                        let mut comp_alt = Vec::with_capacity(total_ticks);
                        let comp_masks =
                            learner.editable().economy().comparators().first().map(|c| {
                                (c.target_port, c.primary_channel_mask, c.alt_channel_mask)
                            });

                        let mut total_endowments = init_e_sum;
                        let mut exog_err = 0.0f64;
                        let mut pre_excision_de_err = 0.0f64;
                        let mut checked_pre_excision = false;
                        let mut transp_ok = true;
                        let mut transp_err: Option<String> = None;

                        for t in 0..total_ticks {
                            if t == pre_ticks {
                                let pre_n = learner.editable().circuit().node_count();
                                let pre_bits = circuit_code_bits_with_tax(
                                    learner.editable().circuit(),
                                    0,
                                    econ.split_code_tax,
                                );
                                let edit =
                                    build_detour_edit(learner.editable(), target_port, class)
                                        .expect("cons edit");
                                // Window equivalence check at T_inj (on clean frame sequence).
                                let probe_inputs: Vec<Vec<u64>> = (0..32u64)
                                    .map(|dt| {
                                        (0..channels)
                                            .map(|c| width.normalize((dt + c as u64 + seed64) * 3))
                                            .collect()
                                    })
                                    .collect();
                                if let Err(msg) = check_edit_window_transparency(
                                    learner.editable(),
                                    &edit,
                                    target_port,
                                    &probe_inputs,
                                ) {
                                    transp_ok = false;
                                    transp_err = Some(msg);
                                }
                                let post_n = edit.circuit.node_count();
                                let post_bits = circuit_code_bits_with_tax(
                                    &edit.circuit,
                                    0,
                                    econ.split_code_tax,
                                );
                                total_endowments += ((post_n - pre_n) as f64) * econ.initial_energy;
                                let expected_exog = match mode {
                                    InjectionMode::Established => post_bits - pre_bits,
                                    InjectionMode::Juvenile => 0.0,
                                };
                                edit.apply_to_learner(&mut learner, mode).expect("apply");
                                exog_err =
                                    (learner.exogenous_injection_bits() - expected_exog).abs();
                            }

                            env.step_frame(&mut clean, &mut obs);
                            let p = learner.predict(&mut budget);
                            let (pri_val, alt_val) = if has_comp
                                && let Some(comp) =
                                    learner.editable().economy().comparators().first()
                            {
                                let wires = learner.editable().state().wire_values();
                                let sub_in = &learner.editable().compiled().node_input_wires()
                                    [comp.sub_node.index()];
                                (
                                    width.normalize(wires[sub_in[0]]),
                                    width.normalize(wires[sub_in[1]]),
                                )
                            } else {
                                (0, 0)
                            };
                            learner.observe(&obs, &mut budget);
                            if learner.port_scored_last_observe(usize::from(target_port)) {
                                for ch in 0..num_out {
                                    if ch == usize::from(target_port) {
                                        preds[ch].push(p[ch]);
                                        facts[ch].push(obs[ch]);
                                    } else {
                                        preds[ch].push(0);
                                        facts[ch].push(0);
                                    }
                                }
                                phases.push(EpistemicTickPhase::Wake);
                                comp_pri.push(pri_val);
                                comp_alt.push(alt_val);
                            }

                            if t == pre_ticks + 16 {
                                let tel = learner.telemetry();
                                let juv_mismatch_exempt = mode == InjectionMode::Juvenile
                                    && (eps > 0.0 || class == DetourClass::D2OneFire);
                                if tel.idle_prune_events == 0
                                    && tel.starvation_prune_events == 0
                                    && !juv_mismatch_exempt
                                {
                                    checked_pre_excision = true;
                                    let delta_e = tel.final_total_energy - total_endowments;
                                    if mode == InjectionMode::Established {
                                        let post_inj_bits = circuit_code_bits_with_tax(
                                            learner.editable().circuit(),
                                            0,
                                            econ.split_code_tax,
                                        );
                                        let delta_l_null = post_inj_bits - tel.cumulative_net_flux;
                                        pre_excision_de_err = ((delta_e
                                            - tel.exogenous_injection_bits)
                                            + (delta_l_null - init_code_bits))
                                            .abs()
                                            / ((t + 1) as f64);
                                    } else {
                                        pre_excision_de_err = ((delta_e
                                            + tel.cumulative_maturity_debt_paid)
                                            - tel.cumulative_net_flux)
                                            .abs()
                                            / ((t + 1) as f64);
                                    }
                                }
                            }
                        }

                        let tel = learner.telemetry();
                        let fact_slices: Vec<&[u64]> = facts.iter().map(Vec::as_slice).collect();
                        let pred_slices: Vec<&[u64]> = preds.iter().map(Vec::as_slice).collect();
                        let comp_traces: Vec<EpistemicComparatorTrace<'_>> =
                            if let Some((tp, pm, am)) = comp_masks {
                                if learner.active_comparator_count() > 0 {
                                    vec![EpistemicComparatorTrace {
                                        target_port: usize::from(tp),
                                        registered_at_tick: 0,
                                        primary_channel_mask: pm,
                                        alt_channel_mask: am,
                                        primary_predictions: &comp_pri,
                                        alt_predictions: &comp_alt,
                                    }]
                                } else {
                                    Vec::new()
                                }
                            } else {
                                Vec::new()
                            };
                        let ref_mdl = epistemic_null_calibrated_mdl_delta_with_tax(
                            learner.editable().circuit(),
                            0.0,
                            0,
                            &fact_slices,
                            &pred_slices,
                            &phases,
                            &comp_traces,
                            econ.null_model,
                            econ.split_code_tax,
                        )
                        .expect("ref epistemic mdl");
                        let mdl_err = (tel.null_calibrated_mdl_delta_bits - ref_mdl).abs()
                            / (total_ticks as f64);
                        max_mdl_err = max_mdl_err.max(mdl_err);
                        let cliff = CliffCountersSummary::from(&tel);
                        let ok = transp_ok
                            && mdl_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL
                            && (!checked_pre_excision
                                || pre_excision_de_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL)
                            && exog_err <= G31_CONSERVATION_TOL_BITS_PER_SYMBOL;
                        let msg = (!ok).then(|| {
                            format!(
                                "mdl_err={mdl_err:.3e}, de_err={pre_excision_de_err:.3e}, exog_err={exog_err:.3e}, transp={transp_err:?}"
                            )
                        });
                        let g31_task = format!(
                            "G3.1:Cons({family},k={},eps={eps},{mode:?},{class})",
                            width.bits()
                        );
                        let g31_regime = if eps > 0.0 {
                            GateRegime::Noisy
                        } else {
                            GateRegime::Clean
                        };
                        let events = EventRun::of(&learner, || generator_periods(env.generator()));
                        let regime = format!("{g31_regime:?}");
                        tally
                            .events
                            .record("G3.1", "learner", &g31_task, &regime, &events);
                        tally.record_with_regime(
                            format!("{g31_task}:seed={seed}"),
                            g31_regime,
                            ok,
                            &cliff,
                            msg,
                        );
                        tally.record_tail_max(&g31_task, "max_epistemic_mdl_err", mdl_err);
                    }
                }
            }
        }
    }

    // 2. Formal `certify_circuit_against_spec` + `TicksPerHop` phase transparency on T1 periodic rings.
    for width in [Width::BITS_1, Width::BITS_2] {
        let motif = if width == Width::BITS_1 {
            vec![0, 0, 0, 0, 1]
        } else {
            vec![0, 1, 3, 2, 1]
        };
        let spec_gen = GeneratorConfig::T1_PeriodicMotif {
            motif: motif.clone(),
        }
        .build(width)
        .expect("valid spec gen");
        let spec = spec_gen.to_finite_state_spec().expect("finite state spec");

        for wire_delay in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
            let mut c = Circuit::new(width, 1, 1, wire_delay);
            build_autonomous_ring(&mut c, motif.len(), &motif, 0);
            let mut ed =
                EditableCircuit::new_with_growth(c, EconomyConfig::default(), &growth).expect("ed");
            for ne in ed.economy_mut().nodes_mut() {
                ne.juvenile_ticks = 0;
                ne.debt_paid = true;
            }
            if wire_delay == WireDelayMode::TicksPerHop {
                let mut out = [0u64];
                for _ in 0..24 {
                    ed.step(&[0], &mut out).expect("tph warm");
                }
            }
            for &class in &DetourClass::ALL {
                let edit = build_detour_edit(&ed, 0, class).expect("t1 transparency edit");
                let win_inputs = vec![vec![0u64]; 64];
                let win_res = check_edit_window_transparency(&ed, &edit, 0, &win_inputs);
                let spec_ok = if wire_delay == WireDelayMode::Combinational
                    && class != DetourClass::D2OneFire
                {
                    let comp = edit.circuit.compile().expect("compile transparency edit");
                    certify_circuit_against_spec(&comp, &spec, DEFAULT_MAX_CERTIFY_JOINT_STEPS)
                        .is_some()
                } else {
                    true
                };
                let ok = win_res.is_ok() && spec_ok;
                let msg = (!ok).then(|| format!("win={win_res:?}, spec_ok={spec_ok}"));
                let g31_spec_task =
                    format!("G3.1:SpecTransp(k={},{wire_delay:?},{class})", width.bits());
                tally.record(
                    format!("{g31_spec_task}:seed={seed}"),
                    ok,
                    &CliffCountersSummary::default(),
                    msg,
                );
                tally.record_tail_max(
                    &g31_spec_task,
                    "max_spec_transp_failed",
                    if ok { 0.0 } else { 1.0 },
                );
                tally.record_tail_max(
                    &g31_spec_task,
                    "max_post_edit_nodes",
                    edit.circuit.node_count() as f64,
                );
            }
        }
    }

    G31SeedResult { tally, max_mdl_err }
}
