use super::*;

impl ArkheLearner {
    pub(super) fn predict_wake(&mut self, _budget: &mut TickBudget) -> Vec<u64> {
        let pre_epoch = self.editable.structure_epoch();
        let pre_registers = self.editable.state().registers().to_vec();
        let num_out = usize::from(self.editable.compiled().num_outputs());
        let mut predictions = vec![0u64; num_out];
        let expanded_evals = self.editable.active_expanded_node_count() as u64;
        self.compute_ledger.live_step_node_evals = self
            .compute_ledger
            .live_step_node_evals
            .saturating_add(expanded_evals);
        if self.editable.active_palette().is_some() {
            self.consolidation_telemetry.atomic_wake_steps_executed += 1;
            self.consolidation_telemetry
                .expanded_primitive_evals_in_wake += expanded_evals;
        }
        let _ = self
            .editable
            .step(&self.prev_observed_frame, &mut predictions);
        let node_outputs = node_output_values(self.editable.circuit(), self.editable.state());
        let _ = self.editable.economy_mut().record_activity(&node_outputs);
        let mut sens_evals = 0u64;
        let snap = if self.editable.economy().comparators().is_empty() {
            let snapshot = counterfactual_sensitivity_audited(
                self.editable.circuit(),
                self.editable.compiled(),
                self.editable.state(),
                self.seed_bank,
                self.tick,
                self.sample_count,
                &mut sens_evals,
            )
            .expect("valid sensitivity snapshot");
            let ancestry = assemble_causal_ancestry(
                self.editable.circuit(),
                self.editable.compiled(),
                self.editable.state(),
                &snapshot,
                &self.editable.economy().activity(),
                self.editable.economy().register_eligibility(),
                self.economy_config.trace_discount,
            )
            .expect("valid causal ancestry");
            PendingSnapshot::Base { ancestry, snapshot }
        } else {
            let targets = self.editable.comparator_targets();
            let snapshot = counterfactual_sensitivity_with_comparators_audited(
                self.editable.circuit(),
                self.editable.compiled(),
                self.editable.state(),
                self.seed_bank,
                self.tick,
                self.sample_count,
                &targets,
                &mut sens_evals,
            )
            .expect("valid comparator sensitivity snapshot");
            let ancestry = assemble_causal_ancestry_with_comparators(
                self.editable.circuit(),
                self.editable.compiled(),
                self.editable.state(),
                &snapshot,
                &self.editable.economy().activity(),
                self.editable.economy().register_eligibility(),
                self.economy_config.trace_discount,
                &targets,
                false,
            )
            .expect("valid comparator causal ancestry");
            PendingSnapshot::WithComparators { ancestry, snapshot }
        };
        self.last_wake_sens_evals = sens_evals;
        self.compute_ledger.sensitivity_node_evals = self
            .compute_ledger
            .sensitivity_node_evals
            .saturating_add(sens_evals);

        self.pending_prediction = Some((
            predictions.clone(),
            snap,
            pre_epoch,
            pre_registers,
            node_outputs,
        ));
        predictions
    }

    pub(super) fn observe_wake(&mut self, truth: &[u64], budget: &mut TickBudget) -> Option<f64> {
        self.sync_comp_audit_ids();
        if self.total_budget_seen.is_none() {
            self.total_budget_seen = Some(budget.remaining().saturating_add(budget.consumed()));
        }
        let (predictions, pending_snap, pre_epoch, pre_registers, pre_step_node_outs) = self
            .pending_prediction
            .take()
            .expect("observe called with pending prediction");
        self.compute_ledger.wake_substrate_ticks =
            self.compute_ledger.wake_substrate_ticks.saturating_add(1);
        if self.growth_config.palette_transfer_enabled {
            let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
            self.editable.set_current_tick(now_tick);
        }
        self.last_wake_predictions = Some(predictions.clone());
        let (base_ancestry, comp_ancestry, output_by_node, latch_by_node, comp_eqz_by_node) =
            match &pending_snap {
                PendingSnapshot::Base { ancestry, snapshot } => (
                    ancestry,
                    None,
                    &snapshot.output_by_node,
                    &snapshot.latch_by_node,
                    None,
                ),
                PendingSnapshot::WithComparators { ancestry, snapshot } => (
                    &ancestry.base,
                    Some(ancestry),
                    &snapshot.base.output_by_node,
                    &snapshot.base.latch_by_node,
                    Some(&snapshot.comparator_eqz_by_node),
                ),
            };

        let mut input_frame_stack = [0u64; 16];
        let input_frame_heap;
        let input_frame_len = self.prev_observed_frame.len();
        let input_frame: &[u64] = if input_frame_len <= input_frame_stack.len() {
            input_frame_stack[..input_frame_len].copy_from_slice(&self.prev_observed_frame);
            &input_frame_stack[..input_frame_len]
        } else {
            input_frame_heap = self.prev_observed_frame.clone();
            &input_frame_heap
        };
        self.obs_window
            .push_frame_with_state(truth, pre_epoch, &pre_registers);
        let width_norm = self.editable.circuit().width();
        let mut consistent_channel_mask = 0u64;
        for (c, (&p_val, &o_val)) in predictions.iter().zip(truth.iter()).enumerate() {
            if c < 64 && width_norm.normalize(p_val) == width_norm.normalize(o_val) {
                consistent_channel_mask |= 1u64 << c;
            }
        }
        if self.fact_buffer.push_frame_with_state_and_consistency(
            truth,
            pre_epoch,
            &pre_registers,
            consistent_channel_mask,
        ) {
            self.sleep_telemetry.fact_buffer_evictions =
                self.sleep_telemetry.fact_buffer_evictions.saturating_add(1);
        }
        for (slot, &val) in self.prev_observed_frame.iter_mut().zip(truth) {
            *slot = self.editable.circuit().width().normalize(val);
        }

        let num_ports = self.editable.economy().scorers().len();
        let mut port_rewards_stack = [0.0f64; 8];
        let mut port_rewards_heap = Vec::new();
        let port_rewards: &mut [f64] = if num_ports <= port_rewards_stack.len() {
            &mut port_rewards_stack[..num_ports]
        } else {
            port_rewards_heap.resize(num_ports, 0.0);
            &mut port_rewards_heap
        };
        for (p, reward_slot) in port_rewards.iter_mut().enumerate() {
            let is_driven = self
                .editable
                .circuit()
                .edges()
                .iter()
                .any(|edge| edge.dst == SignalSink::BoundaryOut(p as u16));
            let has_causal_ancestry = base_ancestry
                .port_shares
                .get(p)
                .is_some_and(|shares| shares.iter().sum::<f64>() > 0.0);
            let scored = is_driven && has_causal_ancestry;
            self.port_states[p].scored_last_observe = scored;
            if scored {
                *reward_slot = self
                    .editable
                    .economy_mut()
                    .score_port_single(p, predictions[p], truth[p])
                    .expect("valid port scoring");
            } else {
                let _ = self
                    .editable
                    .economy_mut()
                    .observe_unconnected_port(p, truth[p]);
                *reward_slot = 0.0;
            }
        }

        let n = self.editable.circuit().node_count();
        if self.ledger.node_debts.len() != n {
            self.ledger
                .ensure_capacity(self.editable.circuit(), self.economy_config.split_code_tax);
            self.editable
                .economy_mut()
                .assign_sprout_debts(&self.ledger.node_debts);
        }
        let mut maintenance_stack = [0.0f64; 128];
        let mut maintenance_heap = Vec::new();
        let maintenance_costs: &mut [f64] = if n <= maintenance_stack.len() {
            let slice = &mut maintenance_stack[..n];
            slice.fill(0.0);
            slice
        } else {
            maintenance_heap.resize(n, 0.0);
            &mut maintenance_heap
        };
        for (i, cost) in maintenance_costs.iter_mut().enumerate().take(n) {
            let node = &self.editable.economy().nodes()[i];
            if node.juvenile_ticks == 0 && !self.ledger.debt_paid[i] {
                *cost = self.ledger.node_debts[i];
                self.ledger.debt_paid[i] = true;
                if let Some(n) = self.editable.economy_mut().node_mut(i) {
                    n.debt_paid = true;
                }
            }
        }

        let mut comp_pri_vals = Vec::new();
        let mut comp_alt_vals = Vec::new();
        let mut comp_eqz_vals = Vec::new();
        let mut comp_rewards = Vec::new();

        let econ_tick = if let Some(comp_anc) = comp_ancestry {
            let comps_count = self.editable.economy().comparators().len();
            comp_pri_vals.reserve(comps_count);
            comp_alt_vals.reserve(comps_count);
            comp_eqz_vals.reserve(comps_count);
            {
                let wires = self.editable.state().wire_values();
                let node_input_wires = self.editable.compiled().node_input_wires();
                for comp in self.editable.economy().comparators() {
                    let sub_in = &node_input_wires[comp.sub_node.index()];
                    comp_pri_vals.push(wires[sub_in[0]]);
                    comp_alt_vals.push(wires[sub_in[1]]);
                    comp_eqz_vals.push(pre_step_node_outs[comp.eqz_node.index()]);
                }
            }
            let fact_slice = truth.get(..num_ports).unwrap_or(truth);
            let comp_obs = self
                .editable
                .economy_mut()
                .observe_comparators(
                    &comp_pri_vals,
                    &comp_alt_vals,
                    &comp_eqz_vals,
                    Some(fact_slice),
                )
                .expect("valid comparator observation");
            comp_rewards = comp_obs.rewards;
            self.editable
                .economy_mut()
                .apply_causal_tick_with_comparators(
                    port_rewards,
                    &comp_rewards,
                    comp_obs.agreements,
                    comp_obs.disagreements,
                    comp_anc,
                    maintenance_costs,
                )
                .expect("valid comparator causal tick")
        } else {
            self.editable
                .economy_mut()
                .apply_causal_tick(port_rewards, base_ancestry, maintenance_costs)
                .expect("valid causal tick")
        };
        self.cumulative_net_flux += econ_tick.net_flux;
        self.cumulative_debt_paid += econ_tick.maintenance;
        self.reserve_clipped_count += econ_tick.clipped_nodes as u64;
        self.reserve_clipped_bits += econ_tick.clipped_bits;
        self.reserve_mismatch_floored += econ_tick.mismatch_floored_nodes as u64;
        self.record_juvenile_shielded(&econ_tick);

        if let Some(audit) = self.epistemic_audit.as_mut() {
            let port_scored = self
                .port_states
                .iter()
                .map(|ps| ps.scored_last_observe)
                .collect();
            let comp_evals = if comp_alt_vals.is_empty() {
                Vec::new()
            } else {
                self.editable
                    .economy()
                    .comparators()
                    .iter()
                    .enumerate()
                    .map(|(m, comp)| WakeCompAudit {
                        comp_id: self.comp_audit_ids[m],
                        target_port: comp.target_port,
                        alt_val: comp_alt_vals[m],
                    })
                    .collect()
            };
            audit.push(EpistemicAuditEvent::WakeTick {
                preds: predictions.clone(),
                facts: truth[..num_ports].to_vec(),
                port_scored,
                comp_evals,
            });
        }

        // Update mature comparator rolling diagnostic windows and check Wake handoff / refutation.
        if !comp_rewards.is_empty() {
            self.sync_comparator_windows();
            let width = self.editable.circuit().width();
            let comps: Vec<ComparatorSite> = self.editable.economy().comparators().to_vec();
            for (m, comp) in comps.iter().enumerate() {
                let mature = comparator_cone_is_mature(
                    self.editable.circuit(),
                    self.editable.economy(),
                    comp,
                );
                let primed = comp_ancestry
                    .and_then(|a| a.comparator_shares.get(m))
                    .is_some_and(|s| s.iter().sum::<f64>() > 0.0);
                if mature
                    && primed
                    && let Some(win) = self.comparator_windows.get_mut(m)
                {
                    let tp = usize::from(comp.target_port);
                    let truth_norm = width.normalize(truth[tp]);
                    let disagree = width.normalize(comp_eqz_vals[m]) == 0;
                    let e_pri = width.normalize(comp_pri_vals[m]) != truth_norm;
                    let e_alt = width.normalize(comp_alt_vals[m]) != truth_norm;
                    win.push(disagree, port_rewards[tp], comp_rewards[m], e_pri, e_alt);
                }
            }
            if self.process_wake_comparator_events() {
                self.advance_wake_tick_and_sync_axioms();
                return None;
            }
        }

        // Starvation pruning
        if !econ_tick.starved_nodes.is_empty() {
            let starved_set: BTreeSet<NodeId> = econ_tick
                .starved_nodes
                .iter()
                .map(|&idx| NodeId(idx as u32))
                .collect();
            if self.try_wake_comparator_bankruptcy_refutation(&starved_set) {
                self.advance_wake_tick_and_sync_axioms();
                return None;
            }
            let pre_prune_circuit = self.editable.circuit().clone();
            let pre_comps = self.editable.economy().comparators().to_vec();
            let pre_energies: Vec<f64> = self
                .editable
                .economy()
                .nodes()
                .iter()
                .map(|n| n.energy)
                .collect();
            let pre_sub_nodes: Vec<NodeId> = pre_comps.iter().map(|c| c.sub_node).collect();
            let juvenile_set: BTreeSet<NodeId> = self
                .editable
                .economy()
                .nodes()
                .iter()
                .enumerate()
                .filter_map(|(idx, econ)| (econ.juvenile_ticks > 0).then_some(NodeId(idx as u32)))
                .collect();
            let mut used_split_preserving = false;
            let mut excised_starved_passthrough = false;
            let wake_surgery_cap = self.remaining_candidate_node_eval_budget();
            let mut surgery_audit = SurgeryEvalAudit {
                max_additional_node_evals: wake_surgery_cap,
                ..SurgeryEvalAudit::default()
            };
            let worst_case_starv_evals = (self.editable.circuit().node_count() as u64)
                .saturating_mul(2)
                .saturating_add(self.current_wake_sensitivity_evals());
            let can_verified_starved = self.growth_config.excision_mode
                == ExcisionMode::VerifiedLocalExcision
                && wake_surgery_cap.is_none_or(|rem| rem >= worst_case_starv_evals);
            let prune_res = if let Some((pruned, old_to_new)) =
                prune_starved_preserving_healthy_split_branches(
                    self.editable.circuit(),
                    &starved_set,
                    &juvenile_set,
                ) {
                used_split_preserving = true;
                self.editable
                    .recompile_preserving_state(pruned, &old_to_new)
                    .map(|()| old_to_new)
            } else if can_verified_starved
                && let Ok(Some(old_to_new)) = self
                    .editable
                    .excise_verified_passthrough_for_starved_cone_audited(
                        &starved_set,
                        self.economy_config.split_code_tax,
                        &mut surgery_audit,
                    )
            {
                excised_starved_passthrough = true;
                Ok(old_to_new)
            } else {
                self.editable.prune_starved_nodes_with_mode_audited(
                    self.growth_config.excision_mode,
                    self.growth_config.diagnostic_window,
                    &mut surgery_audit,
                )
            };
            self.compute_ledger.candidate_replay_node_evals = self
                .compute_ledger
                .candidate_replay_node_evals
                .saturating_add(surgery_audit.replay_node_evals);
            self.compute_ledger.sensitivity_node_evals = self
                .compute_ledger
                .sensitivity_node_evals
                .saturating_add(surgery_audit.sensitivity_node_evals);
            if surgery_audit.budget_cap_hit {
                self.record_budget_exhausted(BudgetExhaustionSource::SurgeryCap);
            }
            if let Ok(old_to_new) = prune_res
                && old_to_new.iter().any(Option::is_none)
            {
                self.record_structure_energy_delta(&pre_energies, &old_to_new);
                self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
                self.ledger.on_prune(
                    self.editable.circuit(),
                    self.economy_config.split_code_tax,
                    &old_to_new,
                );
                let preserve_scorer = self.growth_config.excision_mode
                    == ExcisionMode::VerifiedLocalExcision
                    && (used_split_preserving
                        || excised_starved_passthrough
                        || (0..num_ports).all(|q| {
                            let sink = SignalSink::BoundaryOut(q as u16);
                            let pre_drv = pre_prune_circuit.edges().iter().find(|e| e.dst == sink);
                            let post_drv = self
                                .editable
                                .circuit()
                                .edges()
                                .iter()
                                .find(|e| e.dst == sink);
                            match (pre_drv, post_drv) {
                                (Some(pe), Some(_)) => match pe.src {
                                    SignalSource::NodeOut { node, .. } => {
                                        !starved_set.contains(&node)
                                    }
                                    SignalSource::BoundaryIn(_) => true,
                                },
                                (None, None) => true,
                                _ => false,
                            }
                        }));
                if preserve_scorer {
                    self.clear_changed_port_diagnostics_preserving_scorer(
                        &pre_prune_circuit,
                        &old_to_new,
                    );
                } else {
                    self.reset_changed_ports(&pre_prune_circuit, &old_to_new);
                }
                self.apply_node_remap_to_windows(&old_to_new);
                if excised_starved_passthrough {
                    self.idle_prune_events += 1;
                    self.local_excision_events += 1;
                } else {
                    self.starvation_prune_events += 1;
                    self.record_scoped_starvation_prune(
                        &pre_prune_circuit,
                        &pre_comps,
                        &starved_set,
                    );
                }
            }
        }

        // Post-juvenile diagnostic buffer
        let mut res_stack = [0u64; 8];
        let mut res_heap = Vec::new();
        let res: &mut [u64] = if num_ports <= res_stack.len() {
            &mut res_stack[..num_ports]
        } else {
            res_heap.resize(num_ports, 0);
            &mut res_heap
        };
        let width = self.editable.circuit().width();
        for (slot, (&tr, &pr)) in res.iter_mut().zip(truth.iter().zip(&predictions)) {
            *slot = width.sub(tr, pr);
        }
        let node_outs = pre_step_node_outs;
        let node_count = self.editable.circuit().node_count();
        let mut sensitive_stack = [false; 128];
        let mut sensitive_heap = Vec::new();
        let sensitive: &mut [bool] = if node_count <= sensitive_stack.len() {
            let slice = &mut sensitive_stack[..node_count];
            slice.fill(false);
            slice
        } else {
            sensitive_heap.resize(node_count, false);
            &mut sensitive_heap
        };
        match self.growth_config.excision_mode {
            ExcisionMode::BaselineD1b1 => {
                for (i, sens) in sensitive.iter_mut().enumerate().take(node_count) {
                    if i >= output_by_node.len() || i >= latch_by_node.len() {
                        continue;
                    }
                    *sens = output_by_node[i].iter().any(|&s| s > 0.0)
                        || latch_by_node[i].iter().any(|&s| s > 0.0)
                        || comp_eqz_by_node.is_some_and(|by_node| {
                            by_node
                                .get(i)
                                .is_some_and(|scores| scores.iter().any(|&s| s > 0.0))
                        });
                }
            }
            ExcisionMode::VerifiedLocalExcision => {
                let reg_reaches_target = compute_register_target_reachability(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    self.editable.economy(),
                );
                for (i, sens) in sensitive.iter_mut().enumerate().take(node_count) {
                    if i >= output_by_node.len() || i >= latch_by_node.len() {
                        continue;
                    }
                    let direct_port = output_by_node[i].iter().enumerate().any(|(p, &s)| {
                        s > 0.0
                            && base_ancestry
                                .port_shares
                                .get(p)
                                .and_then(|sh| sh.get(i))
                                .copied()
                                .unwrap_or(0.0)
                                > 0.0
                    });
                    let direct_comp = comp_eqz_by_node.is_some_and(|by_node| {
                        by_node.get(i).is_some_and(|scores| {
                            scores.iter().enumerate().any(|(m, &s)| {
                                s > 0.0
                                    && comp_ancestry
                                        .and_then(|ca| ca.comparator_shares.get(m))
                                        .and_then(|sh| sh.get(i))
                                        .copied()
                                        .unwrap_or(0.0)
                                        > 0.0
                            })
                        })
                    });
                    let anchored_latch = latch_by_node[i].iter().enumerate().any(|(r, &s)| {
                        s > 0.0 && reg_reaches_target.get(r).copied().unwrap_or(false)
                    });
                    *sens = direct_port || direct_comp || anchored_latch;
                }
            }
        }

        for p in 0..num_ports {
            let port_u16 = p as u16;
            let diag_mature =
                port_is_cone_mature(self.editable.circuit(), self.editable.economy(), port_u16)
                    || (self.growth_config.redundancy_sprouting
                        && port_primary_cone_is_mature(
                            self.editable.circuit(),
                            self.editable.economy(),
                            port_u16,
                        ));
            if pre_epoch == self.editable.structure_epoch()
                && diag_mature
                && port_is_primed(self.editable.circuit(), base_ancestry, port_u16)
            {
                self.port_states[p]
                    .diagnostic_buffer
                    .push_frame_with_snapshot(
                        input_frame,
                        truth,
                        &predictions,
                        res,
                        &node_outs,
                        sensitive,
                        pre_epoch,
                        &pre_registers,
                    );
                self.port_states[p].ticks_since_last_check += 1;
            }
        }

        // Pass 1 (Stage 1 + Stage 2 across all eligible ports) before Pass 2 (Stage 3).
        let start_port = (self.tick as usize) % num_ports;
        let mut sprouted_any = false;
        let mut pass1_timers: Vec<Option<u64>> = vec![None; num_ports];
        for offset in 0..num_ports {
            let p = (start_port + offset) % num_ports;
            let port_u16 = p as u16;

            let is_cone_mature =
                port_is_cone_mature(self.editable.circuit(), self.editable.economy(), port_u16);
            let is_primed = port_is_primed(self.editable.circuit(), base_ancestry, port_u16);
            let buf_ready =
                self.port_states[p].diagnostic_buffer.len() >= self.growth_config.diagnostic_window;
            let timer_ready =
                self.port_states[p].ticks_since_last_check >= self.growth_config.sprout_interval;

            if !(is_cone_mature && is_primed && buf_ready && timer_ready) {
                continue;
            }

            let prev_ticks_since_check = self.port_states[p].ticks_since_last_check;
            self.port_states[p].ticks_since_last_check = 0;
            pass1_timers[p] = Some(prev_ticks_since_check);

            // 1. Idle / ring-identity / pass-through excision (M3-E1 + M3-E2)
            let replay_initial_regs: Option<Vec<u64>> = self.port_states[p]
                .diagnostic_buffer
                .first_frame_snapshot()
                .and_then(|(epoch, regs)| {
                    (epoch == self.editable.structure_epoch()
                        && regs.len() == self.editable.compiled().total_registers())
                    .then(|| regs.to_vec())
                });
            let idle_nodes = match self.growth_config.excision_mode {
                ExcisionMode::BaselineD1b1 => self.port_states[p]
                    .diagnostic_buffer
                    .idle_mature_nodes(self.editable.economy()),
                ExcisionMode::VerifiedLocalExcision => self.port_states[p]
                    .diagnostic_buffer
                    .idle_mature_nodes_for_circuit(
                        self.editable.circuit(),
                        self.editable.economy(),
                    ),
            };
            let worst_case_diag_evals = ((self.port_states[p].diagnostic_buffer.len() as u64) + 2)
                .saturating_mul(self.editable.circuit().node_count() as u64)
                .saturating_add(self.current_wake_sensitivity_evals());
            if !idle_nodes.is_empty()
                && self
                    .remaining_candidate_node_eval_budget()
                    .is_none_or(|rem| rem >= worst_case_diag_evals)
            {
                let pre_prune_circuit = self.editable.circuit().clone();
                let pre_energies: Vec<f64> = self
                    .editable
                    .economy()
                    .nodes()
                    .iter()
                    .map(|n| n.energy)
                    .collect();
                let pre_sub_nodes: Vec<NodeId> = self
                    .editable
                    .economy()
                    .comparators()
                    .iter()
                    .map(|c| c.sub_node)
                    .collect();
                let diag_buf = std::mem::replace(
                    &mut self.port_states[p].diagnostic_buffer,
                    DiagnosticBuffer::new(0),
                );
                let mut surgery_audit = SurgeryEvalAudit {
                    max_additional_node_evals: self.remaining_candidate_node_eval_budget(),
                    ..SurgeryEvalAudit::default()
                };
                let prune_res = self
                    .editable
                    .prune_zero_sensitivity_mature_nodes_with_mode_audited(
                        &idle_nodes,
                        &diag_buf.inputs,
                        &diag_buf.predictions,
                        self.economy_config.split_code_tax,
                        self.growth_config.excision_mode,
                        self.growth_config.diagnostic_window,
                        Some(&diag_buf.node_outputs),
                        replay_initial_regs.as_deref(),
                        &mut surgery_audit,
                    );
                self.port_states[p].diagnostic_buffer = diag_buf;
                self.compute_ledger.candidate_replay_node_evals = self
                    .compute_ledger
                    .candidate_replay_node_evals
                    .saturating_add(surgery_audit.replay_node_evals);
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(surgery_audit.sensitivity_node_evals);
                if surgery_audit.budget_cap_hit {
                    self.record_budget_exhausted(BudgetExhaustionSource::SurgeryCap);
                }
                if let Ok(old_to_new) = prune_res {
                    let any_pruned = old_to_new.iter().any(Option::is_none);
                    if any_pruned {
                        self.record_structure_energy_delta(&pre_energies, &old_to_new);
                        self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
                        self.ledger.on_prune(
                            self.editable.circuit(),
                            self.economy_config.split_code_tax,
                            &old_to_new,
                        );
                        match self.growth_config.excision_mode {
                            ExcisionMode::BaselineD1b1 => {
                                self.reset_changed_ports(&pre_prune_circuit, &old_to_new);
                            }
                            ExcisionMode::VerifiedLocalExcision => {
                                self.clear_changed_port_diagnostics_preserving_scorer(
                                    &pre_prune_circuit,
                                    &old_to_new,
                                );
                            }
                        }
                        self.apply_node_remap_to_windows(&old_to_new);
                        self.idle_prune_events += 1;
                        self.advance_wake_tick_and_sync_axioms();
                        return None;
                    }
                }
            }
            if self.growth_config.excision_mode == ExcisionMode::VerifiedLocalExcision
                && self
                    .remaining_candidate_node_eval_budget()
                    .is_none_or(|rem| rem >= worst_case_diag_evals)
            {
                let pre_prune_circuit = self.editable.circuit().clone();
                let pre_energies: Vec<f64> = self
                    .editable
                    .economy()
                    .nodes()
                    .iter()
                    .map(|n| n.energy)
                    .collect();
                let pre_sub_nodes: Vec<NodeId> = self
                    .editable
                    .economy()
                    .comparators()
                    .iter()
                    .map(|c| c.sub_node)
                    .collect();
                let diag_buf = std::mem::replace(
                    &mut self.port_states[p].diagnostic_buffer,
                    DiagnosticBuffer::new(0),
                );
                let mut surgery_audit = SurgeryEvalAudit {
                    max_additional_node_evals: self.remaining_candidate_node_eval_budget(),
                    ..SurgeryEvalAudit::default()
                };
                let excise_res = self.editable.excise_verified_passthrough_subgraphs_audited(
                    port_u16,
                    &diag_buf.inputs,
                    &diag_buf.predictions,
                    &diag_buf.node_outputs,
                    replay_initial_regs.as_deref(),
                    self.economy_config.split_code_tax,
                    &mut surgery_audit,
                );
                self.port_states[p].diagnostic_buffer = diag_buf;
                self.compute_ledger.candidate_replay_node_evals = self
                    .compute_ledger
                    .candidate_replay_node_evals
                    .saturating_add(surgery_audit.replay_node_evals);
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(surgery_audit.sensitivity_node_evals);
                if surgery_audit.budget_cap_hit {
                    self.record_budget_exhausted(BudgetExhaustionSource::SurgeryCap);
                }
                if let Ok(Some(old_to_new)) = excise_res {
                    self.record_structure_energy_delta(&pre_energies, &old_to_new);
                    self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
                    self.ledger.on_prune(
                        self.editable.circuit(),
                        self.economy_config.split_code_tax,
                        &old_to_new,
                    );
                    self.clear_changed_port_diagnostics_preserving_scorer(
                        &pre_prune_circuit,
                        &old_to_new,
                    );
                    self.apply_node_remap_to_windows(&old_to_new);
                    self.idle_prune_events += 1;
                    self.local_excision_events += 1;
                    self.advance_wake_tick_and_sync_axioms();
                    return None;
                }
            }

            // Check if Snapshot 2 needs to be recorded after this port's Sprout 2 has settled
            if self.port_states[p].port_sprout_events == 2
                && self.port_states[p].epoch_snapshots.len() == 2
            {
                self.record_epoch_snapshot(p, 2, false);
            }

            let mut sprouted = false;
            let port_zero_error = self.is_port_zero_error(p);
            if !self.port_states[p].stage2_exhausted
                && self.tick >= self.port_states[p].stage2_mature_at_tick
            {
                let mut port_budget = if num_ports == 1 {
                    *budget
                } else {
                    TickBudget::new(self.port_budget_allowance(p, budget))
                };

                // 2a. Stage 0 candidate motif sprouting (up to GrowthConfig::max_reactive_lag)
                enum DeferredProposal {
                    Sprout(ScoredSproutProposal),
                    Ring(AutonomousRingProposal, f64),
                    ComparatorHandoff(usize, f64),
                }
                impl DeferredProposal {
                    fn j_score(&self) -> f64 {
                        match self {
                            Self::Sprout(prop) => prop.j_cand,
                            Self::Ring(_, j) | Self::ComparatorHandoff(_, j) => *j,
                        }
                    }
                }

                let obs_full = self.obs_window.len()
                    >= observation_horizon(&self.economy_config, &self.growth_config);
                let stage2_eval_cap = self.remaining_candidate_node_eval_budget();
                if stage2_eval_cap == Some(0) {
                    self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
                    if obs_full && !port_zero_error {
                        self.port_states[p].stage2_exhausted = true;
                    }
                    continue;
                }
                let palette_active = self.growth_config.palette_transfer_enabled
                    && !self.editable.axiom_library().is_empty();
                let cur_screen_sig = (
                    self.editable.structure_epoch(),
                    self.editable.axiom_library().len(),
                    obs_full,
                );
                let w_obs_u64 =
                    observation_horizon(&self.economy_config, &self.growth_config) as u64;
                let screen_interval = if obs_full {
                    w_obs_u64
                } else {
                    self.growth_config.diagnostic_window as u64
                };
                let allow_stage2_macro_screen = palette_active
                    && (self.port_states[p].last_stage2_macro_screen != Some(cur_screen_sig)
                        || self
                            .tick
                            .saturating_sub(self.port_states[p].last_stage2_macro_screen_tick)
                            >= screen_interval);
                let mut stage2_macro_cache = MacroScreenCache::default();
                let mut growth_audit = GrowthEvalAudit {
                    max_additional_node_evals: stage2_eval_cap,
                    ..GrowthEvalAudit::default()
                };
                let mut stage0_tel = SproutTelemetry::default();
                let can_potentially_deepen = num_ports > 1
                    && !port_zero_error
                    && self.growth_config.deepening_max_lag > self.growth_config.max_reactive_lag
                    && port_budget.remaining() > 0;
                let mut deferred_lag_bound_tau: Option<u8> = None;
                let (stage0_res, stage0_pending_bound) =
                    match propose_sprout_band_scored_internal_audited_with_macro_cache(
                        &self.editable,
                        &self.obs_window,
                        &self.port_states[p].diagnostic_buffer,
                        &self.growth_config,
                        &self.economy_config,
                        &mut port_budget,
                        port_u16,
                        1,
                        self.growth_config.max_reactive_lag,
                        &mut stage0_tel,
                        !can_potentially_deepen,
                        &mut growth_audit,
                        allow_stage2_macro_screen,
                        Some(&mut stage2_macro_cache),
                    ) {
                        Ok((prop, pending)) => (Ok(prop), pending),
                        Err(e) => (Err(e), false),
                    };
                if stage0_pending_bound {
                    deferred_lag_bound_tau = Some(self.growth_config.max_reactive_lag);
                }
                let can_deepen_eligible = num_ports > 1
                    && !port_zero_error
                    && self.growth_config.deepening_max_lag > self.growth_config.max_reactive_lag
                    && stage0_tel.sprout_blocked_max_nodes == 0
                    && stage0_tel.sprout_budget_exhausted == 0
                    && !growth_audit.budget_cap_hit
                    && port_budget.remaining() > 0;

                let mut deferred_best: Option<DeferredProposal> = match stage0_res {
                    Ok(Some(prop)) if prop.e_cand == 0 || !can_deepen_eligible => {
                        sprouted = self.try_commit_sprout_within_envelope(
                            p,
                            prop,
                            growth_audit.total_evals(),
                        );
                        None
                    }
                    Ok(Some(prop)) => Some(DeferredProposal::Sprout(prop)),
                    _ => None,
                };

                // 2b. Autonomous delay ring proposal under noise (checked BEFORE lag deepening per C2-a)
                let mut ring_tel = SproutTelemetry::default();
                if !sprouted && !growth_audit.budget_cap_hit {
                    if let Some((comp_idx, e_comp_diag, j_comp_diag)) =
                        evaluate_comparator_ring_promotion_audited(
                            &self.editable,
                            &self.obs_window,
                            &self.growth_config,
                            &self.economy_config,
                            &mut port_budget,
                            port_u16,
                            &mut ring_tel,
                            &mut growth_audit,
                        )
                    {
                        if deferred_best.is_none() || e_comp_diag == 0 {
                            sprouted = self.try_commit_handoff_within_envelope(
                                comp_idx,
                                growth_audit.total_evals(),
                            );
                        } else if deferred_best
                            .as_ref()
                            .is_none_or(|prev| j_comp_diag < prev.j_score())
                        {
                            deferred_best =
                                Some(DeferredProposal::ComparatorHandoff(comp_idx, j_comp_diag));
                        }
                    } else if let Some((ring_prop, e_ring_diag, j_ring_diag)) =
                        propose_autonomous_delay_ring_scored_audited(
                            &self.editable,
                            &self.obs_window,
                            &self.growth_config,
                            &self.economy_config,
                            &mut port_budget,
                            port_u16,
                            &mut ring_tel,
                            &mut growth_audit,
                        )
                    {
                        if deferred_best.is_none() || e_ring_diag == 0 {
                            sprouted = self.try_commit_ring_within_envelope(
                                ring_prop,
                                growth_audit.total_evals(),
                            );
                        } else if deferred_best
                            .as_ref()
                            .is_none_or(|prev| j_ring_diag < prev.j_score())
                        {
                            deferred_best = Some(DeferredProposal::Ring(ring_prop, j_ring_diag));
                        }
                    }
                }

                // 2c. Progressive lag-deepening incremental bands (3..=6], (6..=12] per C2-a
                let mut last_band_tel: Option<SproutTelemetry> = None;
                let mut band_blocked = 0u64;
                let mut band_exhausted = SproutTelemetry::default();
                if !sprouted && can_deepen_eligible && !growth_audit.budget_cap_hit {
                    let mut bands = Vec::new();
                    let mut prev_max = self.growth_config.max_reactive_lag;
                    for &cap in &[6u8, 12u8] {
                        let band_max = cap.min(self.growth_config.deepening_max_lag);
                        if band_max > prev_max {
                            bands.push((prev_max + 1, band_max));
                            prev_max = band_max;
                        }
                    }
                    if self.growth_config.deepening_max_lag > prev_max {
                        bands.push((prev_max + 1, self.growth_config.deepening_max_lag));
                    }

                    let num_bands = bands.len();
                    for (band_idx, &(min_tau, max_tau)) in bands.iter().enumerate() {
                        if port_budget.remaining() == 0 || growth_audit.budget_cap_hit {
                            break;
                        }
                        self.lag_deepening_steps += 1;
                        deferred_lag_bound_tau = None;
                        let mut band_tel = SproutTelemetry::default();
                        let is_last_band = band_idx + 1 == num_bands;
                        let (band_res, band_pending_bound) =
                            match propose_sprout_band_scored_internal_audited_with_macro_cache(
                                &self.editable,
                                &self.obs_window,
                                &self.port_states[p].diagnostic_buffer,
                                &self.growth_config,
                                &self.economy_config,
                                &mut port_budget,
                                port_u16,
                                min_tau,
                                max_tau,
                                &mut band_tel,
                                is_last_band,
                                &mut growth_audit,
                                allow_stage2_macro_screen,
                                Some(&mut stage2_macro_cache),
                            ) {
                                Ok((prop, pending)) => (Ok(prop), pending),
                                Err(e) => (Err(e), false),
                            };
                        if band_pending_bound {
                            deferred_lag_bound_tau = Some(max_tau);
                        }
                        band_blocked += band_tel.sprout_blocked_max_nodes;
                        band_exhausted.add_budget_exhausted(&band_tel);
                        self.m4c_telemetry.macro_sprout_attempts = self
                            .m4c_telemetry
                            .macro_sprout_attempts
                            .saturating_add(band_tel.macro_sprout_attempts);
                        self.m4c_telemetry.macro_candidate_evals = self
                            .m4c_telemetry
                            .macro_candidate_evals
                            .saturating_add(band_tel.macro_candidate_evals);
                        let band_stopped = band_tel.sprout_blocked_max_nodes > 0
                            || band_tel.sprout_budget_exhausted > 0
                            || growth_audit.budget_cap_hit;
                        last_band_tel = Some(band_tel);

                        if let Ok(Some(band_prop)) = band_res {
                            if band_prop.e_cand == 0 {
                                sprouted = self.try_commit_sprout_within_envelope(
                                    p,
                                    band_prop,
                                    growth_audit.total_evals(),
                                );
                                break;
                            }
                            if deferred_best
                                .as_ref()
                                .is_none_or(|prev| band_prop.j_cand < prev.j_score())
                            {
                                deferred_best = Some(DeferredProposal::Sprout(band_prop));
                            }
                        }
                        if band_stopped {
                            break;
                        }
                    }
                }

                if !sprouted && let Some(winner) = deferred_best {
                    sprouted = match winner {
                        DeferredProposal::Sprout(prop) => self.try_commit_sprout_within_envelope(
                            p,
                            prop,
                            growth_audit.total_evals(),
                        ),
                        DeferredProposal::Ring(ring_prop, _) => self
                            .try_commit_ring_within_envelope(ring_prop, growth_audit.total_evals()),
                        DeferredProposal::ComparatorHandoff(comp_idx, _) => self
                            .try_commit_handoff_within_envelope(
                                comp_idx,
                                growth_audit.total_evals(),
                            ),
                    };
                }

                if num_ports == 1 {
                    *budget = port_budget;
                } else {
                    let spent = port_budget.consumed();
                    let _ = budget.try_consume(spent);
                    self.port_states[p].replay_ticks_consumed += spent;
                }

                self.sprout_blocked_max_nodes += stage0_tel.sprout_blocked_max_nodes
                    + ring_tel.sprout_blocked_max_nodes
                    + if sprouted { 0 } else { band_blocked };
                let mut stage2_exhausted = SproutTelemetry::default();
                stage2_exhausted.add_budget_exhausted(&stage0_tel);
                stage2_exhausted.add_budget_exhausted(&ring_tel);
                if growth_audit.budget_cap_hit {
                    stage2_exhausted.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                }
                if !sprouted {
                    stage2_exhausted.add_budget_exhausted(&band_exhausted);
                }
                let stage2_budget_exhausted = stage2_exhausted.sprout_budget_exhausted;
                self.absorb_budget_exhausted(&stage2_exhausted);
                self.m4c_telemetry.macro_sprout_attempts = self
                    .m4c_telemetry
                    .macro_sprout_attempts
                    .saturating_add(stage0_tel.macro_sprout_attempts);
                self.m4c_telemetry.macro_candidate_evals = self
                    .m4c_telemetry
                    .macro_candidate_evals
                    .saturating_add(stage0_tel.macro_candidate_evals);
                self.ring_period_bound += ring_tel.ring_period_bound;

                let bound_tel = last_band_tel.as_ref().unwrap_or(&stage0_tel);
                self.candidate_undecidable +=
                    bound_tel.candidate_undecidable + ring_tel.candidate_undecidable;
                self.candidate_list_truncated +=
                    bound_tel.candidate_list_truncated + ring_tel.candidate_list_truncated;
                if !sprouted {
                    let mut bound = bound_tel.lag_horizon_bound + ring_tel.lag_horizon_bound;
                    if let Some(tau_max) = deferred_lag_bound_tau
                        && !growth_audit.budget_cap_hit
                        && stage2_budget_exhausted == 0
                        && check_deeper_lag_for_port_audited(
                            &self.editable,
                            &self.obs_window,
                            &self.port_states[p].diagnostic_buffer,
                            &self.growth_config,
                            &self.economy_config,
                            port_u16,
                            tau_max,
                            &mut growth_audit,
                        )
                    {
                        bound += 1;
                    }
                    self.lag_horizon_bound += bound;
                    if allow_stage2_macro_screen && !growth_audit.budget_cap_hit {
                        self.port_states[p].last_stage2_macro_screen = Some(cur_screen_sig);
                        self.port_states[p].last_stage2_macro_screen_tick = self.tick;
                    }
                    let stage2_cap_exhausted = growth_audit.budget_cap_hit
                        || stage2_exhausted.eval_cap_exhausted > 0
                        || stage2_exhausted.episode_envelope_exhausted > 0;
                    if obs_full
                        && ((!port_zero_error
                            && (stage2_budget_exhausted == 0 || stage2_cap_exhausted))
                            || (self.is_port_driven(port_u16)
                                && !self.port_q_hat_exceeds_null(p, predictions[p])))
                    {
                        self.port_states[p].stage2_exhausted = true;
                    }
                }
                self.compute_ledger.candidate_replay_node_evals = self
                    .compute_ledger
                    .candidate_replay_node_evals
                    .saturating_add(growth_audit.candidate_replay_node_evals);
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(growth_audit.sensitivity_node_evals);
            }
            self.port_states[p].stage2_checks_completed += 1;

            if sprouted {
                sprouted_any = true;
                break;
            }
        }

        // Pass 2: Causal-disjoint redundancy sprouting (Stage 3, M2B-D2) runs only if Pass 1 did not sprout.
        if !sprouted_any && self.growth_config.redundancy_sprouting {
            for offset in 0..num_ports {
                let p = (start_port + offset) % num_ports;
                let port_u16 = p as u16;

                let is_primary_mature = port_primary_cone_is_mature(
                    self.editable.circuit(),
                    self.editable.economy(),
                    port_u16,
                );
                let diag_zero_res = self.port_states[p]
                    .diagnostic_buffer
                    .residuals
                    .iter()
                    .all(|frame| frame[p] == 0);
                let ready_for_stage3_only = is_primary_mature && diag_zero_res;
                let ran_pass1 = pass1_timers[p].is_some();
                let is_primed = port_is_primed(self.editable.circuit(), base_ancestry, port_u16);
                let buf_ready = self.port_states[p].diagnostic_buffer.len()
                    >= self.growth_config.diagnostic_window;
                let timer_ready = ran_pass1
                    || self.port_states[p].ticks_since_last_check
                        >= self.growth_config.sprout_interval;

                if !((ran_pass1 || ready_for_stage3_only)
                    && is_primed
                    && buf_ready
                    && timer_ready
                    && self.tick >= self.port_states[p].stage2_mature_at_tick)
                {
                    continue;
                }

                let prev_ticks_since_check =
                    pass1_timers[p].unwrap_or(self.port_states[p].ticks_since_last_check);
                self.port_states[p].ticks_since_last_check = 0;

                let stage3_eligible = !self.port_states[p].stage3_exhausted
                    && self.is_port_driven(port_u16)
                    && port_comparators_mature(
                        self.editable.circuit(),
                        self.editable.economy(),
                        port_u16,
                    )
                    && self.port_comparators_primed(comp_ancestry, port_u16)
                    && self.port_q_hat_exceeds_null(p, predictions[p])
                    && self.port_redundancy_arity_eligible(port_u16);
                let sibling_waiting_stage2 = (0..num_ports)
                    .any(|q| q != p && self.port_states[q].stage2_checks_completed == 0);
                if stage3_eligible && (self.sibling_has_juvenile_nodes(p) || sibling_waiting_stage2)
                {
                    self.port_states[p].ticks_since_last_check = prev_ticks_since_check;
                } else if stage3_eligible {
                    let obs_full = self.obs_window.len()
                        >= observation_horizon(&self.economy_config, &self.growth_config);
                    let stage3_eval_cap = self.remaining_candidate_node_eval_budget();
                    if stage3_eval_cap == Some(0) {
                        self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
                        if obs_full && (self.is_port_zero_error(p) || !self.port_needs_stage2(p)) {
                            self.port_states[p].stage3_exhausted = true;
                        }
                        continue;
                    }
                    let has_comp_on_port = self
                        .editable
                        .economy()
                        .comparators()
                        .iter()
                        .any(|c| c.target_port == port_u16);
                    let allow_stage3_macro_screen =
                        !(self.is_port_zero_error(p) && !has_comp_on_port);
                    let any_sibling_needs_stage2 =
                        (0..num_ports).any(|q| q != p && self.port_needs_stage2(q));
                    let mut growth_audit = GrowthEvalAudit {
                        max_additional_node_evals: stage3_eval_cap,
                        ..GrowthEvalAudit::default()
                    };
                    let mut stage3_tel = SproutTelemetry::default();
                    let mut stage3_ok_none = false;
                    let mut sprouted = false;
                    if num_ports == 1 {
                        match propose_redundancy_sprout_audited_with_macro(
                            &self.editable,
                            &self.obs_window,
                            &self.port_states[p].diagnostic_buffer,
                            &self.growth_config,
                            &self.economy_config,
                            budget,
                            port_u16,
                            &mut stage3_tel,
                            &mut growth_audit,
                            allow_stage3_macro_screen,
                        ) {
                            Ok(Some(prop)) => {
                                sprouted = self.try_commit_redundancy_within_envelope(
                                    p,
                                    prop,
                                    growth_audit.total_evals(),
                                );
                            }
                            Ok(None) => stage3_ok_none = true,
                            Err(_) => {}
                        }
                    } else {
                        let total_budget = self.total_budget_seen.unwrap_or_else(|| {
                            budget.remaining().saturating_add(budget.consumed())
                        });
                        let base_share = total_budget / (num_ports as u64);
                        let cap = if any_sibling_needs_stage2 {
                            base_share
                                .saturating_sub(self.port_states[p].replay_ticks_consumed)
                                .min(budget.remaining())
                        } else {
                            self.port_budget_allowance(p, budget)
                        };
                        let mut stage3_budget = TickBudget::new(cap);
                        match propose_redundancy_sprout_audited_with_macro(
                            &self.editable,
                            &self.obs_window,
                            &self.port_states[p].diagnostic_buffer,
                            &self.growth_config,
                            &self.economy_config,
                            &mut stage3_budget,
                            port_u16,
                            &mut stage3_tel,
                            &mut growth_audit,
                            allow_stage3_macro_screen,
                        ) {
                            Ok(Some(prop)) => {
                                sprouted = self.try_commit_redundancy_within_envelope(
                                    p,
                                    prop,
                                    growth_audit.total_evals(),
                                );
                            }
                            Ok(None) => stage3_ok_none = true,
                            Err(_) => {}
                        }
                        let spent = stage3_budget.consumed();
                        let _ = budget.try_consume(spent);
                        self.port_states[p].replay_ticks_consumed += spent;
                    }
                    self.compute_ledger.candidate_replay_node_evals = self
                        .compute_ledger
                        .candidate_replay_node_evals
                        .saturating_add(growth_audit.candidate_replay_node_evals);
                    self.compute_ledger.sensitivity_node_evals = self
                        .compute_ledger
                        .sensitivity_node_evals
                        .saturating_add(growth_audit.sensitivity_node_evals);
                    if !sprouted {
                        if growth_audit.budget_cap_hit {
                            stage3_tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                        }
                        self.sprout_blocked_max_nodes += stage3_tel.sprout_blocked_max_nodes;
                        self.absorb_budget_exhausted(&stage3_tel);
                        let stage3_cap_exhausted = stage3_tel.eval_cap_exhausted > 0
                            || stage3_tel.episode_envelope_exhausted > 0;
                        if obs_full
                            && (stage3_ok_none || stage3_cap_exhausted)
                            && (stage3_tel.sprout_budget_exhausted == 0 || stage3_cap_exhausted)
                            && (self.is_port_zero_error(p) || !self.port_needs_stage2(p))
                        {
                            self.port_states[p].stage3_exhausted = true;
                        }
                    }
                    self.candidate_undecidable += stage3_tel.candidate_undecidable;
                    self.lag_horizon_bound += stage3_tel.lag_horizon_bound;
                    self.candidate_list_truncated += stage3_tel.candidate_list_truncated;
                    self.m4c_telemetry.macro_sprout_attempts = self
                        .m4c_telemetry
                        .macro_sprout_attempts
                        .saturating_add(stage3_tel.macro_sprout_attempts);
                    self.m4c_telemetry.macro_candidate_evals = self
                        .m4c_telemetry
                        .macro_candidate_evals
                        .saturating_add(stage3_tel.macro_candidate_evals);
                    if sprouted {
                        break;
                    }
                }
            }
        }

        self.advance_wake_tick_and_sync_axioms();
        None
    }

    fn advance_wake_tick_and_sync_axioms(&mut self) {
        self.tick += 1;
        if self.growth_config.palette_transfer_enabled {
            let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
            self.editable.set_current_tick(now_tick);
            self.editable.record_axiom_usage(now_tick);
        }
    }
}

#[cfg(test)]
mod macro_wake_tests {
    use super::*;
    use crate::metrics::mdl::AxiomLibrary;
    use crate::metrics::{MacroDef, MacroNode};
    use crate::structural::proof_checker::verify_palette_circuit_disjoint_call_registers;
    use crate::structural::sleep::verify_epistemic_mdl_conservation;

    fn next_prng(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *state >> 32
    }

    fn macro_three_tap_sum(width: Width) -> MacroDef {
        // y(t) = in(t) + in(t-1) + in(t-2) over BoundaryIn(0) (6 primitives)
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let s0 = body.add_node(Primitive::Split);
        let d1 = body.add_node(Primitive::Delay { init: 0 });
        let s1 = body.add_node(Primitive::Split);
        let d2 = body.add_node(Primitive::Delay { init: 0 });
        let add1 = body.add_node(Primitive::Add);
        let add2 = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: s0, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s0, port: 0 },
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s0, port: 1 },
            SignalSink::NodeIn {
                node: add1,
                port: 0,
            },
        );
        body.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: s1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s1, port: 1 },
            SignalSink::NodeIn {
                node: add1,
                port: 1,
            },
        );
        body.connect(
            SignalSource::NodeOut {
                node: add1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add2,
                port: 0,
            },
        );
        body.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn {
                node: add2,
                port: 1,
            },
        );
        body.connect(
            SignalSource::NodeOut {
                node: add2,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "three_tap_sum".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    fn macro_two_tap_delay_sum(width: Width) -> MacroDef {
        // y(t) = in(t-1) + in(t-2) (4 primitives)
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d1 = body.add_node(Primitive::Delay { init: 0 });
        let s = body.add_node(Primitive::Split);
        let d2 = body.add_node(Primitive::Delay { init: 0 });
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: s, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "two_tap_delay_sum".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    fn macro_two_tap_eqz_delay_sum(width: Width) -> MacroDef {
        // y(t) = in(t-1) + eqz(in(t-2)) (5 primitives)
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d1 = body.add_node(Primitive::Delay { init: 0 });
        let s = body.add_node(Primitive::Split);
        let d2 = body.add_node(Primitive::Delay { init: 0 });
        let eqz = body.add_node(Primitive::Eqz);
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: s, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: eqz, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "two_tap_eqz_delay_sum".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    #[test]
    fn phase2b_direct_atomic_macro_sprout_and_conservation() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig {
            juvenile_ticks: 32,
            ..EconomyConfig::default()
        };
        let growth = GrowthConfig {
            diagnostic_window: 32,
            sprout_interval: 8,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let m1 = macro_three_tap_sum(width);
        let expanded_node_count = m1.body.node_count() as u64;
        let mut lib = AxiomLibrary::new(econ.split_code_tax);
        lib.push_verified_level1(m1, Some("source_direct".to_owned()), 0)
            .unwrap();

        let mut target = ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            growth,
            SeedBank::new(42),
            lib,
        )
        .unwrap();
        target.enable_epistemic_audit();

        let mut budget = TickBudget::new(u64::MAX);
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        let mut d0_m1 = 0u64;
        let mut d0_m2 = 0u64;
        let mut d0_m3 = 0u64;
        let ticks = 160u64;
        for _ in 0..ticks {
            let _ = target.predict(&mut budget);
            let y = width.normalize(d0_m1 + d0_m2 + d0_m3);
            let d0 = width.normalize(next_prng(&mut rng));
            let _ = target.observe(&[d0, y], &mut budget);
            d0_m3 = d0_m2;
            d0_m2 = d0_m1;
            d0_m1 = d0;
        }

        let audit = target.take_epistemic_audit().unwrap();
        let report = verify_epistemic_mdl_conservation(&audit, &target, ticks);
        let tel = target.m4c_telemetry();
        assert!(tel.macro_sprout_attempts >= 1);
        assert!(tel.macro_sprout_accepted >= 1);
        assert!(tel.target_wake_macro_calls >= 1);
        assert!(tel.macro_candidate_evals >= expanded_node_count);
        assert!(
            target
                .editable()
                .active_palette()
                .is_some_and(|pc| pc.nodes.iter().any(|n| matches!(n, MacroNode::Call { .. })))
        );
        assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
        assert!(report.flux_mdl_err_bits_per_symbol <= 1e-11);
        assert!(report.energy_flux_err_bits_per_symbol <= 1e-11);
    }

    #[test]
    fn phase2b_parity_barrier_collapse_macro_plus_feature() {
        let width = Width::BITS_1;
        let econ = EconomyConfig {
            juvenile_ticks: 32,
            ..EconomyConfig::default()
        };
        let growth = GrowthConfig {
            diagnostic_window: 32,
            sprout_interval: 8,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let m1 = macro_two_tap_delay_sum(width);
        let mut lib = AxiomLibrary::new(econ.split_code_tax);
        lib.push_verified_level1(m1, Some("source_lfsr".to_owned()), 0)
            .unwrap();

        let mut target = ArkheLearner::new_with_transferred_palette(
            width,
            3,
            WireDelayMode::Combinational,
            econ,
            growth,
            SeedBank::new(77),
            lib,
        )
        .unwrap();

        let mut budget = TickBudget::new(u64::MAX);
        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        let mut d0_m1 = 0u64;
        let mut d0_m2 = 0u64;
        let mut d0_m3 = 0u64;
        let mut d1_m1 = 0u64;
        let mut d1_m2 = 0u64;
        let mut tail_errors = 0usize;
        for t in 0..160u64 {
            let pred = target.predict(&mut budget);
            let ch2 = width.normalize(d0_m2 ^ d0_m3 ^ d1_m2);
            if t >= 128 && pred[2] != ch2 {
                tail_errors += 1;
            }
            let d0 = width.normalize(next_prng(&mut rng));
            let d1 = width.normalize(next_prng(&mut rng));
            let _ = target.observe(&[d0, d1, ch2], &mut budget);
            d0_m3 = d0_m2;
            d0_m2 = d0_m1;
            d0_m1 = d0;
            d1_m2 = d1_m1;
            d1_m1 = d1;
        }

        let tel = target.m4c_telemetry();
        assert!(tel.macro_sprout_accepted >= 1);
        assert!(tel.target_wake_macro_calls >= 1);
        assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
        assert_eq!(tail_errors, 0);
    }

    #[test]
    fn phase2b_two_macro_wake_composition_and_disjoint_registers() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig {
            juvenile_ticks: 32,
            ..EconomyConfig::default()
        };
        let growth = GrowthConfig {
            diagnostic_window: 32,
            sprout_interval: 8,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let m1 = macro_two_tap_delay_sum(width);
        let m2 = macro_two_tap_eqz_delay_sum(width);
        let mut lib = AxiomLibrary::new(econ.split_code_tax);
        lib.push_verified_level1(m1, Some("source_a".to_owned()), 0)
            .unwrap();
        lib.push_verified_level1(m2, Some("source_b".to_owned()), 0)
            .unwrap();

        let mut target = ArkheLearner::new_with_transferred_palette(
            width,
            3,
            WireDelayMode::Combinational,
            econ,
            growth,
            SeedBank::new(91),
            lib,
        )
        .unwrap();

        let mut budget = TickBudget::new(u64::MAX);
        let mut rng = 0xCAFE_BABE_DEAD_BEEFu64;
        let mut d0_m1 = 0u64;
        let mut d0_m2 = 0u64;
        let mut d0_m3 = 0u64;
        let mut d1_m1 = 0u64;
        let mut d1_m2 = 0u64;
        let mut d1_m3 = 0u64;
        let mut tail_errors = 0usize;
        for t in 0..160u64 {
            let pred = target.predict(&mut budget);
            let m1_val = width.add(d0_m2, d0_m3);
            let m2_val = width.add(d1_m2, width.eqz(d1_m3));
            let ch2 = width.add(m1_val, m2_val);
            if t >= 128 && pred[2] != ch2 {
                tail_errors += 1;
            }
            let d0 = width.normalize(next_prng(&mut rng));
            let d1 = width.normalize(next_prng(&mut rng));
            let _ = target.observe(&[d0, d1, ch2], &mut budget);
            d0_m3 = d0_m2;
            d0_m2 = d0_m1;
            d0_m1 = d0;
            d1_m3 = d1_m2;
            d1_m2 = d1_m1;
            d1_m1 = d1;
        }

        let tel = target.m4c_telemetry();
        assert!(tel.macro_sprout_accepted >= 1);
        assert!(tel.target_wake_macro_calls >= 2);
        assert!(
            target
                .editable()
                .axiom_library()
                .active_distinct_source_families()
                >= 2
        );
        let active_pc = target.editable().active_palette().unwrap();
        assert!(verify_palette_circuit_disjoint_call_registers(active_pc).is_ok());
        assert_eq!(target.editable().atomic_vs_expanded_mismatches(), 0);
        assert_eq!(tail_errors, 0);
    }

    #[test]
    fn phase2b_disabled_palette_transfer_never_attempts_macro_sprouts() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let growth_disabled = GrowthConfig {
            diagnostic_window: 32,
            sprout_interval: 8,
            palette_transfer_enabled: false,
            ..GrowthConfig::default()
        };
        let m1 = macro_three_tap_sum(width);
        let mut lib = AxiomLibrary::new(econ.split_code_tax);
        lib.push_verified_level1(m1, Some("source_disabled".to_owned()), 0)
            .unwrap();

        let mut editable = EditableCircuit::new(
            Circuit::new(width, 2, 2, WireDelayMode::Combinational),
            econ,
        )
        .unwrap();
        editable.install_validated_axiom_library(lib).unwrap();
        editable.set_palette_transfer_enabled(false);
        let mut learner =
            ArkheLearner::from_editable(editable, growth_disabled, SeedBank::new(5)).unwrap();

        let mut budget = TickBudget::new(u64::MAX);
        let mut rng = 0x5555_AAAA_3333_CCCCu64;
        let mut d0_m1 = 0u64;
        let mut d0_m2 = 0u64;
        let mut d0_m3 = 0u64;
        for _ in 0..80u64 {
            let _ = learner.predict(&mut budget);
            let y = width.normalize(d0_m1 + d0_m2 + d0_m3);
            let d0 = width.normalize(next_prng(&mut rng));
            let _ = learner.observe(&[d0, y], &mut budget);
            d0_m3 = d0_m2;
            d0_m2 = d0_m1;
            d0_m1 = d0;
        }

        let tel = learner.m4c_telemetry();
        assert_eq!(tel.macro_sprout_attempts, 0);
        assert_eq!(tel.macro_sprout_accepted, 0);
        assert_eq!(tel.target_wake_macro_calls, 0);
        assert_eq!(tel.macro_candidate_evals, 0);
        assert!(learner.editable().active_palette().is_none());
    }
}
