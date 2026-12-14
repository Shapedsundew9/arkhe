use super::*;
use crate::env::{FiniteStateGenerator, GeneratorConfig, NoiseModel, NoisyEnvironment};

include!("tests_development.rs");
include!("tests_comparators.rs");

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::metrics::mdl::{AxiomEntry, HierarchicalMacroBody};
    use crate::metrics::{MacroDef, MacroNode, PaletteCircuit};
    use crate::substrate::Edge;

    fn stateful_acc_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let add = body.add_node(Primitive::Add);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_acc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    #[test]
    fn export_verified_library_and_new_with_transferred_palette_zero_state_leak() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let growth = GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let mut source = ArkheLearner::new_with_config(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            growth,
            SeedBank::new(7),
        )
        .unwrap();

        let mut budget = TickBudget::new(u64::MAX);
        for t in 0..5u64 {
            let _ = source.predict(&mut budget);
            let _ = source.observe(&[t, t + 1], &mut budget);
        }
        assert_eq!(source.tick(), 5);

        let macro_def = stateful_acc_macro(width, WireDelayMode::Combinational);
        let pc = PaletteCircuit {
            width,
            num_inputs: 2,
            num_outputs: 2,
            wire_delay: WireDelayMode::Combinational,
            palette: vec![macro_def],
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
                Edge {
                    src: SignalSource::BoundaryIn(1),
                    dst: SignalSink::BoundaryOut(1),
                    hops: 0,
                },
            ],
        };
        let old_n = source.editable().circuit().node_count();
        let source_tick = source.tick();
        source
            .editable_mut()
            .install_active_palette(pc, &vec![None; old_n], &[9], source_tick)
            .unwrap();
        assert_eq!(source.editable().axiom_library().len(), 1);
        assert_eq!(
            source.editable().axiom_library().entries[0].last_active_tick,
            5
        );
        assert_eq!(
            source.editable().axiom_library().entries[0].active_call_count,
            1
        );

        let exported = source.export_verified_axiom_library(Some("family_alpha"));
        assert_eq!(exported.len(), 1);
        assert_eq!(
            exported.entries[0].source_family.as_deref(),
            Some("family_alpha")
        );
        assert_eq!(exported.entries[0].last_active_tick, 0);
        assert_eq!(exported.entries[0].idle_since_tick, Some(0));
        assert_eq!(exported.entries[0].active_call_count, 0);
        assert!(exported.validate_acyclic().is_ok());

        // Construct completely fresh zero-state-leak target learner.
        let mut target = ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig::default(),
            SeedBank::new(99),
            exported.clone(),
        )
        .unwrap();

        assert_eq!(target.tick(), 0);
        assert_eq!(target.editable().circuit().node_count(), 0);
        assert!(target.editable().circuit().edges().is_empty());
        assert!(target.editable().state().registers().is_empty());
        assert!(target.editable().economy().nodes().is_empty());
        assert!(target.editable().economy().comparators().is_empty());
        assert!(
            target
                .editable()
                .economy()
                .scorers()
                .iter()
                .all(|s| s.ticks() == 0)
        );
        assert!(target.fact_buffer().is_empty());
        assert_eq!(target.compute_ledger(), ComputeLedger::default());
        assert_eq!(target.cumulative_net_flux(), 0.0);
        assert_eq!(target.cumulative_debt_paid(), 0.0);
        assert!(target.promotion_archives().is_empty());
        assert_eq!(target.m4c_telemetry(), M4cTelemetry::default());
        assert!(target.editable().palette_transfer_enabled());
        assert!(target.editable().active_palette().is_none());

        let expected_pal_bits = exported
            .description_bits_with_tax(econ.split_code_tax)
            .unwrap();
        assert!(expected_pal_bits > 0.0);
        assert!((target.editable().palette_bits() - expected_pal_bits).abs() < 1e-11);
        assert!(
            (target
                .editable()
                .active_code_bits_with_tax(econ.split_code_tax)
                - expected_pal_bits)
                .abs()
                < 1e-11
        );

        // Advance target 255 ticks without calling the transferred axiom: survives at w_obs - 1, retires at w_obs.
        for t in 0..255u64 {
            let _ = target.predict(&mut budget);
            let _ = target.observe(&[t & 3, (t + 1) & 3], &mut budget);
        }
        assert_eq!(target.tick(), 255);
        assert_eq!(target.retire_unused_axioms(256), (0, 0.0));
        assert_eq!(target.editable().axiom_library().len(), 1);

        let _ = target.predict(&mut budget);
        let _ = target.observe(&[1, 2], &mut budget);
        assert_eq!(target.tick(), 256);
        let (retired, reclaimed) = target.retire_unused_axioms(256);
        assert_eq!(retired, 1);
        assert!((reclaimed - expected_pal_bits).abs() < 1e-11);
        assert_eq!(target.m4c_telemetry().palette_entries_retired, 1);
        assert!((target.m4c_telemetry().palette_bits_reclaimed - expected_pal_bits).abs() < 1e-11);
        assert!(target.editable().axiom_library().is_empty());
        assert_eq!(target.editable().palette_bits(), 0.0);
    }

    #[test]
    fn new_with_transferred_palette_rejects_cyclic_mismatched_and_invalid_libraries() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let growth = GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let valid_def = stateful_acc_macro(width, WireDelayMode::Combinational);

        // 1. Cyclic / self-referential DAG (`callee_id >= caller_id`).
        let mut cyclic_lib = AxiomLibrary::new(true);
        cyclic_lib.entries.push(AxiomEntry {
            def: valid_def.clone(),
            hierarchical_body: Some(HierarchicalMacroBody {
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
            }),
            reuse_depth: 2,
            expanded_node_count: valid_def.body.node_count(),
            source_family: Some("bad_cycle".to_owned()),
            last_active_tick: 0,
            idle_since_tick: Some(0),
            active_call_count: 0,
        });
        assert!(matches!(
            ArkheLearner::new_with_transferred_palette(
                width,
                1,
                WireDelayMode::Combinational,
                econ,
                growth,
                SeedBank::new(1),
                cyclic_lib,
            ),
            Err(GrowthError::InvalidAxiomLibrary(_))
        ));

        // 2. Width mismatch.
        let mut good_lib = AxiomLibrary::new(true);
        good_lib
            .push_verified_level1(valid_def.clone(), Some("src".to_owned()), 0)
            .unwrap();
        assert!(matches!(
            ArkheLearner::new_with_transferred_palette(
                Width::BITS_2,
                1,
                WireDelayMode::Combinational,
                econ,
                growth,
                SeedBank::new(1),
                good_lib.clone(),
            ),
            Err(GrowthError::InvalidAxiomLibrary(_))
        ));

        // 3. WireDelayMode mismatch.
        assert!(matches!(
            ArkheLearner::new_with_transferred_palette(
                width,
                1,
                WireDelayMode::TicksPerHop,
                econ,
                growth,
                SeedBank::new(1),
                good_lib.clone(),
            ),
            Err(GrowthError::InvalidAxiomLibrary(_))
        ));

        // 4. Tampered expanded_node_count / non-equivalent metadata.
        let mut tampered = good_lib.clone();
        tampered.entries[0].expanded_node_count = 999;
        assert!(matches!(
            ArkheLearner::new_with_transferred_palette(
                width,
                1,
                WireDelayMode::Combinational,
                econ,
                growth,
                SeedBank::new(1),
                tampered,
            ),
            Err(GrowthError::InvalidAxiomLibrary(_))
        ));

        // 5. Non-equivalent hierarchical body (def != expansion of hierarchical_body).
        let mut mismatch_lib = good_lib;
        let mut bad_body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d = bad_body.add_node(Primitive::delay_zero());
        bad_body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        bad_body.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let bad_def = MacroDef {
            name: "bad_l2".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: bad_body,
        };
        mismatch_lib.entries.push(AxiomEntry {
            def: bad_def,
            hierarchical_body: Some(HierarchicalMacroBody {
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
            }),
            reuse_depth: 2,
            expanded_node_count: 3,
            source_family: Some("bad_l2".to_owned()),
            last_active_tick: 0,
            idle_since_tick: Some(0),
            active_call_count: 0,
        });
        assert!(matches!(
            ArkheLearner::new_with_transferred_palette(
                width,
                1,
                WireDelayMode::Combinational,
                econ,
                growth,
                SeedBank::new(1),
                mismatch_lib,
            ),
            Err(GrowthError::InvalidAxiomLibrary(_))
        ));
    }

    #[test]
    fn can_afford_extra_node_evals_reserves_r3_warmup_in_parity_with_remaining_budget() {
        let mut learner = ArkheLearner::new_with_config(
            Width::BITS_1,
            1,
            WireDelayMode::Combinational,
            EconomyConfig::default(),
            GrowthConfig {
                sleep_schedule: SleepSchedule::ConsistencyReplay,
                palette_transfer_enabled: true,
                ..GrowthConfig::default()
            },
            SeedBank::new(3167),
        )
        .unwrap();
        let macro_def = stateful_acc_macro(Width::BITS_1, WireDelayMode::Combinational);
        let pc = PaletteCircuit {
            width: Width::BITS_1,
            num_inputs: 1,
            num_outputs: 1,
            wire_delay: WireDelayMode::Combinational,
            palette: vec![macro_def],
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
        let old_n = learner.editable().circuit().node_count();
        learner
            .editable_mut()
            .install_active_palette(pc, &vec![None; old_n], &[1], 0)
            .unwrap();
        // Set an envelope spanning remaining ticks so `max_remaining_r3_warmup_evals > 0`.
        let end_tick = 200u64;
        let rem_ticks = end_tick;
        let r3_reserve = learner.max_remaining_r3_warmup_evals(
            learner.editable.circuit(),
            learner.editable.compiled(),
            rem_ticks,
        );
        assert!(
            r3_reserve > 0,
            "expected positive R3 warmup reserve with ConsistencyReplay sleep schedule"
        );
        let curr_nodes = learner.editable.circuit().node_count() as u64;
        let sens = learner
            .current_wake_sensitivity_evals()
            .max(learner.last_wake_sens_evals);
        let slack = 10u64;
        let cap = learner
            .raw_total_node_evals()
            .saturating_add(rem_ticks.saturating_mul(curr_nodes.saturating_add(sens)))
            .saturating_add(r3_reserve)
            .saturating_add(slack);
        learner.set_episode_node_eval_envelope(Some(cap), Some(end_tick));

        let rem_budget = learner
            .remaining_candidate_node_eval_budget()
            .expect("envelope set");
        assert_eq!(rem_budget, slack);
        assert!(learner.can_afford_extra_node_evals(rem_budget));
        assert!(
            !learner.can_afford_extra_node_evals(rem_budget + 1),
            "can_afford_extra_node_evals must reserve max_remaining_r3_warmup_evals just like remaining_candidate_node_eval_budget"
        );
    }

    #[test]
    fn can_afford_circuit_edit_conserves_width_aware_r3_and_sensitivity_per_dr66d() {
        use crate::structural::growth::derived_r3_warmup_eval_reserve;
        use crate::structural::sensitivity::{
            exact_wake_sensitivity_node_evals, sensitivity_cone_perturbation_factor,
        };

        for width in [Width::BITS_1, Width::BITS_2] {
            let growth = GrowthConfig {
                sleep_schedule: SleepSchedule::ConsistencyOnly,
                ..GrowthConfig::default()
            };
            let econ = EconomyConfig::default();
            let mut learner = ArkheLearner::new_with_config(
                width,
                1,
                WireDelayMode::Combinational,
                econ,
                growth,
                SeedBank::new(1),
            )
            .unwrap();
            let mut post_circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
            let n0 = post_circuit.add_node(Primitive::Delay { init: 0 });
            let n1 = post_circuit.add_node(Primitive::Eqz);
            post_circuit.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: n0, port: 0 },
            );
            post_circuit.connect(
                SignalSource::NodeOut { node: n0, port: 0 },
                SignalSink::NodeIn { node: n1, port: 0 },
            );
            post_circuit.connect(
                SignalSource::NodeOut { node: n1, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            let post_compiled = post_circuit.compile().unwrap();
            let post_sens = exact_wake_sensitivity_node_evals(
                &post_circuit,
                &post_compiled,
                growth.sensitivity_sample_count,
                &[],
            );
            let c_k = sensitivity_cone_perturbation_factor(width, growth.sensitivity_sample_count);
            assert_eq!(post_sens, 3 * c_k);

            let horizon = 512u64;
            let r3 = derived_r3_warmup_eval_reserve(
                horizon,
                post_circuit.node_count() as u64,
                post_compiled.total_registers() as u64,
                &econ,
                &growth,
            );
            let exact_cap = horizon * (post_circuit.node_count() as u64 + post_sens) + r3;
            learner.set_episode_node_eval_envelope(Some(exact_cap), Some(horizon));
            assert!(learner.can_afford_circuit_edit(0, &post_circuit, &[], 0));
            assert!(!learner.can_afford_circuit_edit(0, &post_circuit, &[], 1));
        }
    }
}
