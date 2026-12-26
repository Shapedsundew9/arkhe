use super::removal_gate::RemovalGate;
use super::*;

impl ArkheLearner {
    /// Runs unsupervised offline loopback (`M2B-D3`) by cutting external inputs
    /// ($A(t+1) \leftarrow \hat{A}(t+1)$) under [`ExecutionPhase::Sleep`] for `loopback_ticks`.
    ///
    /// Preserves frozen wake null models and executes 3-route majority pruning when two agreed
    /// routes conflict with one minority faulty route on a port.
    pub fn run_offline_loopback(&mut self, loopback_ticks: u64) -> OfflineLoopbackReport {
        self.pending_prediction = None;
        let num_in = usize::from(self.editable.compiled().num_inputs());
        let num_out = usize::from(self.editable.compiled().num_outputs());
        let mut curr_input = self.prev_observed_frame.clone();
        curr_input.resize(num_in, 0);
        self.silence_query_inputs(&mut curr_input);

        let start_agree = self.editable.economy().comparator_agreement_ticks();
        let start_disagree = self.editable.economy().comparator_disagreement_ticks();
        let start_flux = self.editable.economy().cumulative_comparator_flux();

        self.editable.economy_mut().set_phase(ExecutionPhase::Sleep);

        let mut max_circular_discrepancy = 0u64;
        let mut minority_routes_pruned = 0u64;
        let zeros_port_rewards = vec![0.0; num_out];
        let mut per_port_consensus: Vec<(u64, u64, u64)> = vec![(0, 0, 0); num_out];
        let consensus_thr = self
            .growth_config
            .min_match_gain
            .min(loopback_ticks.max(1) as usize) as u64;

        for _ in 0..loopback_ticks {
            let mut predictions = vec![0u64; num_out];
            let step_nodes = self.editable.circuit().node_count() as u64;
            self.compute_ledger.sleep_loopback_ticks =
                self.compute_ledger.sleep_loopback_ticks.saturating_add(1);
            self.compute_ledger.live_step_node_evals = self
                .compute_ledger
                .live_step_node_evals
                .saturating_add(step_nodes);
            let _ = self.editable.step(&curr_input, &mut predictions);
            for (c, (slot, &pred)) in curr_input.iter_mut().zip(&predictions).enumerate() {
                *slot = self
                    .editable
                    .circuit()
                    .input_width(c as u16)
                    .normalize(pred);
            }

            let node_outs = node_output_values(self.editable.circuit(), self.editable.state());
            let wires = self.editable.state().wire_values().to_vec();
            let _ = self.editable.economy_mut().record_activity(&node_outs);

            let n = self.editable.circuit().node_count();
            if self.ledger.node_debts.len() != n {
                self.ledger
                    .ensure_capacity(self.editable.circuit(), self.economy_config.split_code_tax);
                self.editable
                    .economy_mut()
                    .assign_sprout_debts(&self.ledger.node_debts);
            }
            let mut maintenance_costs = vec![0.0; n];
            for (i, cost) in maintenance_costs.iter_mut().enumerate().take(n) {
                let node = &self.editable.economy().nodes()[i];
                if node.juvenile_ticks == 0 && !self.ledger.debt_paid[i] {
                    *cost = self.ledger.node_debts[i];
                    self.ledger.debt_paid[i] = true;
                    if let Some(n_mut) = self.editable.economy_mut().node_mut(i) {
                        n_mut.debt_paid = true;
                    }
                }
            }

            let comp_count = self.editable.economy().comparators().len();
            if comp_count == 0 {
                let mut sens_evals = 0u64;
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
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(sens_evals);
                let ancestry = self
                    .editable
                    .causal_ancestry(
                        self.editable.state(),
                        &snapshot,
                        &self.editable.economy().activity(),
                        self.editable.economy().register_eligibility(),
                        self.economy_config.trace_discount,
                    )
                    .expect("valid causal ancestry");
                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick(&zeros_port_rewards, &ancestry, &maintenance_costs)
                    .expect("valid sleep tick");
                self.cumulative_debt_paid += econ_tick.maintenance;
                self.record_juvenile_shielded(&econ_tick);
            } else {
                let targets = self.editable.comparator_targets();
                let mut sens_evals = 0u64;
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
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(sens_evals);
                let ancestry = self
                    .editable
                    .causal_ancestry_with_comparators(
                        self.editable.state(),
                        &snapshot,
                        &self.editable.economy().activity(),
                        self.editable.economy().register_eligibility(),
                        self.economy_config.trace_discount,
                        &targets,
                        true,
                    )
                    .expect("valid sleep comparator ancestry");

                let mut pri_vals = Vec::with_capacity(comp_count);
                let mut alt_vals = Vec::with_capacity(comp_count);
                let mut eqz_vals = Vec::with_capacity(comp_count);
                for comp in self.editable.economy().comparators() {
                    let comp_w = self.editable.circuit().output_width(comp.target_port);
                    let sub_in =
                        &self.editable.compiled().node_input_wires()[comp.sub_node.index()];
                    let p_v = comp_w.normalize(wires[sub_in[0]]);
                    let a_v = comp_w.normalize(wires[sub_in[1]]);
                    max_circular_discrepancy =
                        max_circular_discrepancy.max(comp_w.circular_distance(p_v, a_v));
                    pri_vals.push(p_v);
                    alt_vals.push(a_v);
                    eqz_vals.push(comp_w.normalize(node_outs[comp.eqz_node.index()]));
                }
                let comp_obs = self
                    .editable
                    .economy_mut()
                    .observe_comparators(&pri_vals, &alt_vals, &eqz_vals, None)
                    .expect("valid sleep comparator observation");
                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick_with_comparators(
                        &zeros_port_rewards,
                        &comp_obs.rewards,
                        comp_obs.agreements,
                        comp_obs.disagreements,
                        &ancestry,
                        &maintenance_costs,
                    )
                    .expect("valid sleep causal tick");
                self.cumulative_net_flux += econ_tick.net_flux;
                self.cumulative_debt_paid += econ_tick.maintenance;
                self.record_juvenile_shielded(&econ_tick);

                // 3-route majority pruning: when a port has 2 mature comparators (3 routes) and 2
                // routes consistently agree while 1 minority route disagrees, prune only the minority.
                for (p, counts) in per_port_consensus.iter_mut().enumerate() {
                    let p_u16 = p as u16;
                    let comps_on_p: Vec<usize> = self
                        .editable
                        .economy()
                        .comparators()
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| (c.target_port == p_u16).then_some(i))
                        .collect();
                    if comps_on_p.len() != 2 {
                        *counts = (0, 0, 0);
                        continue;
                    }
                    let idx_a = comps_on_p[0];
                    let idx_b = comps_on_p[1];
                    let comps = self.editable.economy().comparators();
                    if !comparator_cone_is_mature(
                        self.editable.circuit(),
                        self.editable.economy(),
                        &comps[idx_a],
                    ) || !comparator_cone_is_mature(
                        self.editable.circuit(),
                        self.editable.economy(),
                        &comps[idx_b],
                    ) {
                        continue;
                    }
                    let pri = pri_vals[idx_a];
                    let alt_a = alt_vals[idx_a];
                    let alt_b = alt_vals[idx_b];
                    if pri != alt_a {
                        counts.0 += 1;
                    }
                    if pri != alt_b {
                        counts.1 += 1;
                    }
                    if alt_a != alt_b {
                        counts.2 += 1;
                    }
                    let (d_pa, d_pb, d_ab) = *counts;
                    let action = if d_pa == 0 && d_pb >= consensus_thr && d_ab >= consensus_thr {
                        Some((idx_b, false))
                    } else if d_pb == 0 && d_pa >= consensus_thr && d_ab >= consensus_thr {
                        Some((idx_a, false))
                    } else if d_ab == 0 && d_pa >= consensus_thr && d_pb >= consensus_thr {
                        Some((idx_a, true))
                    } else {
                        None
                    };
                    if let Some((prune_idx, prune_primary)) = action
                        && self.excise_port_comparator(prune_idx, prune_primary)
                    {
                        self.disagreement_prune_events += 1;
                        minority_routes_pruned += 1;
                        *counts = (0, 0, 0);
                        break;
                    }
                }
            }

            self.tick += 1;
        }

        self.editable.economy_mut().set_phase(ExecutionPhase::Wake);
        let comparator_agreement_ticks =
            self.editable.economy().comparator_agreement_ticks() - start_agree;
        let comparator_disagreement_ticks =
            self.editable.economy().comparator_disagreement_ticks() - start_disagree;
        let sleep_comparator_flux =
            self.editable.economy().cumulative_comparator_flux() - start_flux;

        OfflineLoopbackReport {
            ticks: loopback_ticks,
            comparator_agreement_ticks,
            comparator_disagreement_ticks,
            sleep_comparator_flux,
            max_circular_discrepancy,
            minority_routes_pruned,
            contradiction_detected: comparator_disagreement_ticks > 0,
        }
    }

    pub(super) fn try_sleep_three_route_consensus_step(
        &mut self,
        pri_vals: &[u64],
        alt_vals: &[u64],
        port_mask_opt: Option<&[bool]>,
        comp_index_map: Option<&[Option<usize>]>,
        loop_state: &mut SleepLoopState<'_>,
    ) {
        let num_out = usize::from(self.editable.compiled().num_outputs());
        if self.sleep_port_consensus.len() < num_out {
            self.sleep_port_consensus.resize(num_out, (0, 0, 0));
        }
        for p in 0..num_out {
            if port_mask_opt.is_some_and(|mask| !mask.get(p).copied().unwrap_or(false)) {
                continue;
            }
            let p_u16 = p as u16;
            let comps_on_p: Vec<usize> = self
                .editable
                .economy()
                .comparators()
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    (c.target_port == p_u16 && !loop_state.is_suspended[i]).then_some(i)
                })
                .collect();
            if comps_on_p.len() != 2 {
                // R5(c) / DR #50 (1b): preserve sleep_port_consensus across non-edit boundaries.
                continue;
            }
            let idx_a = comps_on_p[0];
            let idx_b = comps_on_p[1];
            let Some(val_idx_a) =
                comp_index_map.map_or(Some(idx_a), |m| m.get(idx_a).copied().flatten())
            else {
                continue;
            };
            let Some(val_idx_b) =
                comp_index_map.map_or(Some(idx_b), |m| m.get(idx_b).copied().flatten())
            else {
                continue;
            };
            let comps = self.editable.economy().comparators();
            if !comparator_cone_is_mature(
                self.editable.circuit(),
                self.editable.economy(),
                &comps[idx_a],
            ) || !comparator_cone_is_mature(
                self.editable.circuit(),
                self.editable.economy(),
                &comps[idx_b],
            ) {
                continue;
            }
            let Some(&pri) = pri_vals.get(val_idx_a) else {
                continue;
            };
            let Some(&alt_a) = alt_vals.get(val_idx_a) else {
                continue;
            };
            let Some(&alt_b) = alt_vals.get(val_idx_b) else {
                continue;
            };
            let counts = &mut self.sleep_port_consensus[p];
            if pri != alt_a {
                counts.0 += 1;
            }
            if pri != alt_b {
                counts.1 += 1;
            }
            if alt_a != alt_b {
                counts.2 += 1;
            }
            let (d_pa, d_pb, d_ab) = *counts;
            let thr = loop_state.consensus_thr;
            let action = if d_pa == 0 && d_pb >= thr && d_ab >= thr {
                Some((idx_b, false))
            } else if d_pb == 0 && d_pa >= thr && d_ab >= thr {
                Some((idx_a, false))
            } else if d_ab == 0 && d_pa >= thr && d_pb >= thr {
                Some((idx_a, true))
            } else {
                None
            };
            if let Some((prune_idx, prune_primary)) = action {
                let pre_comps = self.editable.economy().comparators().to_vec();
                let promoted_port = prune_primary.then_some(p_u16);
                if let Some(step_map) =
                    self.excise_port_comparator_with_map(prune_idx, prune_primary)
                {
                    compose_old_to_new(loop_state.composed_old_to_new, &step_map);
                    *loop_state.sleep_edited = true;
                    self.disagreement_prune_events += 1;
                    *loop_state.minority_routes_pruned += 1;
                    if let Some(c) = self.sleep_port_consensus.get_mut(p) {
                        *c = (0, 0, 0);
                    }
                    remap_sleep_loop_state_after_edit(
                        self.editable.economy().comparators(),
                        self.editable.circuit(),
                        &pre_comps,
                        &step_map,
                        loop_state.grounded_channels,
                        loop_state.schedule,
                        promoted_port,
                        loop_state.is_suspended,
                        loop_state.r5a_primary_at_fault,
                        loop_state.segment_loopback_disagreements,
                        loop_state.escrowed_by_comp,
                        loop_state.dropped_escrow_ids,
                        loop_state.voided_agreement_flux_bits,
                    );
                    break;
                }
            }
        }
    }

    pub(super) fn process_sleep_starvation_excisions(
        &mut self,
        loop_state: &mut SleepLoopState<'_>,
    ) {
        if !self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .any(|(i, c)| {
                sleep_comp_is_active(
                    self.editable.circuit(),
                    c,
                    i,
                    loop_state.is_suspended,
                    loop_state.r5a_primary_at_fault,
                    loop_state.grounded_channels,
                    loop_state.schedule,
                )
            })
        {
            return;
        }
        loop {
            let starved_set: BTreeSet<NodeId> = self
                .editable
                .economy()
                .nodes()
                .iter()
                .enumerate()
                .filter_map(|(idx, econ)| {
                    (econ.juvenile_ticks == 0 && econ.energy <= 0.0).then_some(NodeId(idx as u32))
                })
                .collect();
            if starved_set.is_empty() {
                break;
            }
            let comps = self.editable.economy().comparators().to_vec();
            let mut excised_comp: Option<(usize, u16, bool)> = None;
            for (comp_idx, comp) in comps.iter().enumerate() {
                if !sleep_comp_is_active(
                    self.editable.circuit(),
                    comp,
                    comp_idx,
                    loop_state.is_suspended,
                    loop_state.r5a_primary_at_fault,
                    loop_state.grounded_channels,
                    loop_state.schedule,
                ) {
                    continue;
                }
                let target_port_subs: Vec<NodeId> = comps
                    .iter()
                    .filter(|c| c.target_port == comp.target_port)
                    .map(|c| c.sub_node)
                    .collect();
                let surviving_comp_nodes: Vec<(NodeId, NodeId)> = comps
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| (i != comp_idx).then_some((c.sub_node, c.eqz_node)))
                    .collect();
                let circuit = self.editable.circuit();
                let pri_starved = comparator_exclusive_arm_nodes(
                    circuit,
                    comp.sub_node,
                    comp.eqz_node,
                    comp.target_port,
                    true,
                    &target_port_subs,
                    &surviving_comp_nodes,
                )
                .is_some_and(|excl| excl.iter().any(|n| starved_set.contains(n)));
                let alt_starved = comparator_exclusive_arm_nodes(
                    circuit,
                    comp.sub_node,
                    comp.eqz_node,
                    comp.target_port,
                    false,
                    &target_port_subs,
                    &surviving_comp_nodes,
                )
                .is_some_and(|excl| excl.iter().any(|n| starved_set.contains(n)));
                let comp_node_starved =
                    starved_set.contains(&comp.sub_node) || starved_set.contains(&comp.eqz_node);
                if (comp_node_starved || alt_starved)
                    && (!loop_state.r5a_primary_at_fault[comp_idx] || !pri_starved)
                {
                    excised_comp = Some((comp_idx, comp.target_port, false));
                    break;
                }
                if loop_state.schedule == SleepSchedule::ConsistencyReplay
                    && pri_starved
                    && !alt_starved
                    && !comp_node_starved
                    && loop_state.r5a_primary_at_fault[comp_idx]
                    && alt_cone_is_mature(circuit, self.editable.economy(), comp)
                {
                    excised_comp = Some((comp_idx, comp.target_port, true));
                    break;
                }
            }
            if let Some((comp_idx, tp, prune_primary)) = excised_comp {
                let promoted_port = prune_primary.then_some(tp);
                if let Some(step_map) =
                    self.excise_port_comparator_with_map(comp_idx, prune_primary)
                {
                    compose_old_to_new(loop_state.composed_old_to_new, &step_map);
                    *loop_state.sleep_edited = true;
                    self.disagreement_prune_events += 1;
                    *loop_state.starvation_excisions += 1;
                    if let Some(c) = self.sleep_port_consensus.get_mut(usize::from(tp)) {
                        *c = (0, 0, 0);
                    }
                    remap_sleep_loop_state_after_edit(
                        self.editable.economy().comparators(),
                        self.editable.circuit(),
                        &comps,
                        &step_map,
                        loop_state.grounded_channels,
                        loop_state.schedule,
                        promoted_port,
                        loop_state.is_suspended,
                        loop_state.r5a_primary_at_fault,
                        loop_state.segment_loopback_disagreements,
                        loop_state.escrowed_by_comp,
                        loop_state.dropped_escrow_ids,
                        loop_state.voided_agreement_flux_bits,
                    );
                    continue;
                }
            }
            break;
        }

        let suspended_protected = collect_suspended_protected_nodes(
            self.editable.circuit(),
            self.editable.economy().comparators(),
            loop_state.is_suspended,
            loop_state.grounded_channels,
        );
        let comps = self.editable.economy().comparators();
        let circuit = self.editable.circuit();
        let mut protected_primary_nodes = BTreeSet::new();
        for p in 0..circuit.num_outputs() {
            let has_active_r5a_fault = comps.iter().enumerate().any(|(i, c)| {
                c.target_port == p
                    && !loop_state.is_suspended.get(i).copied().unwrap_or(true)
                    && loop_state
                        .r5a_primary_at_fault
                        .get(i)
                        .copied()
                        .unwrap_or(false)
            });
            if !has_active_r5a_fault {
                let (pri_cone, _) = port_upstream_cone_and_edges(circuit, p);
                protected_primary_nodes.extend(pri_cone);
            }
        }
        let mut remaining_starved: BTreeSet<NodeId> = self
            .editable
            .economy()
            .nodes()
            .iter()
            .enumerate()
            .filter_map(|(idx, econ)| {
                let id = NodeId(idx as u32);
                (econ.juvenile_ticks == 0
                    && econ.energy <= 0.0
                    && !suspended_protected.contains(&id)
                    && !protected_primary_nodes.contains(&id))
                .then_some(id)
            })
            .collect();
        // A macro call starves as a whole: a protected member keeps the others.
        self.editable.retain_whole_calls(&mut remaining_starved);
        if !remaining_starved.is_empty() {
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
            let sleep_surgery_cap = self.remaining_candidate_node_eval_budget();
            let mut surgery_audit = SurgeryEvalAudit {
                max_additional_node_evals: sleep_surgery_cap,
                ..SurgeryEvalAudit::default()
            };
            let mut excised_starved_passthrough = false;
            let worst_case_starv_evals = (self.editable.circuit().node_count() as u64)
                .saturating_mul(2)
                .saturating_add(self.current_wake_sensitivity_evals());
            let can_verified_starved = self.growth_config.excision_mode
                == ExcisionMode::VerifiedLocalExcision
                && sleep_surgery_cap.is_none_or(|rem| rem >= worst_case_starv_evals)
                && self.can_afford_extra_node_evals(worst_case_starv_evals);
            let snapshot = self.removal_snapshot();
            let mut split_preserving = false;
            let prune_res = if let Some((pruned, old_to_new)) =
                prune_starved_preserving_healthy_split_branches(
                    self.editable.circuit(),
                    &remaining_starved,
                    &juvenile_set,
                ) {
                split_preserving = true;
                self.editable
                    .recompile_preserving_state(pruned, &old_to_new)
                    .map(|()| old_to_new)
            } else if can_verified_starved
                && let Ok(Some(old_to_new)) = self
                    .editable
                    .excise_verified_passthrough_for_starved_cone_audited(
                        &remaining_starved,
                        self.economy_config.split_code_tax,
                        &mut surgery_audit,
                    )
            {
                excised_starved_passthrough = true;
                Ok(old_to_new)
            } else {
                self.editable.prune_starved_set_with_mode_audited(
                    &remaining_starved,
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
            self.record_surgery_eval_consumption(&surgery_audit);
            if surgery_audit.budget_cap_hit {
                self.record_budget_exhausted(BudgetExhaustionSource::SurgeryCap);
            }
            let site = if split_preserving {
                "sleep_starved_split"
            } else if excised_starved_passthrough {
                "sleep_starved_passthrough"
            } else {
                "sleep_starved_prune"
            };
            // A deferral is one attempt per pass: the loop state is left as it was.
            if let Ok(old_to_new) = prune_res
                && old_to_new.iter().any(Option::is_none)
                && let RemovalGate::Commit(remnants) = self.gate_removal(snapshot, site, false)
            {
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
                compose_old_to_new(loop_state.composed_old_to_new, &old_to_new);
                *loop_state.sleep_edited = true;
                *loop_state.starvation_excisions += 1;
                if excised_starved_passthrough {
                    self.idle_prune_events += 1;
                    self.local_excision_events += 1;
                } else {
                    self.starvation_prune_events += 1;
                    self.record_scoped_starvation_prune(
                        &pre_prune_circuit,
                        &pre_comps,
                        &remaining_starved,
                    );
                }
                remap_sleep_loop_state_after_edit(
                    self.editable.economy().comparators(),
                    self.editable.circuit(),
                    &pre_comps,
                    &old_to_new,
                    loop_state.grounded_channels,
                    loop_state.schedule,
                    None,
                    loop_state.is_suspended,
                    loop_state.r5a_primary_at_fault,
                    loop_state.segment_loopback_disagreements,
                    loop_state.escrowed_by_comp,
                    loop_state.dropped_escrow_ids,
                    loop_state.voided_agreement_flux_bits,
                );
                self.remove_remnants(remnants, |learner, step| {
                    compose_old_to_new(loop_state.composed_old_to_new, &step.old_to_new);
                    remap_sleep_loop_state_after_edit(
                        learner.editable.economy().comparators(),
                        learner.editable.circuit(),
                        &step.pre_comps,
                        &step.old_to_new,
                        loop_state.grounded_channels,
                        loop_state.schedule,
                        step.promoted_port,
                        loop_state.is_suspended,
                        loop_state.r5a_primary_at_fault,
                        loop_state.segment_loopback_disagreements,
                        loop_state.escrowed_by_comp,
                        loop_state.dropped_escrow_ids,
                        loop_state.voided_agreement_flux_bits,
                    );
                });
            }
        }
    }
}
