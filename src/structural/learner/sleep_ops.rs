use super::sleep_ops_phases::{SleepEscrowSettlement, SleepStep1Output, SleepStep3Context};
use super::*;

impl ArkheLearner {
    /// Executes a single scheduled sleep segment starting from live `DELAY` state and restoring
    /// remapped pre-sleep wake registers on exit (`R3`, `R4`, `R5`, `R6`, `R7`, `I3`, `I4`, `I5`, `I6`, `I7`).
    ///
    /// Wake null models and wake forecast scorers remain frozen throughout. Economy state
    /// (energies, deaths, excisions, comparators, flux/debt) persists on exit.
    pub fn run_sleep_segment(&mut self, sleep_ticks: u64) -> SleepSegmentReport {
        let _clock =
            crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Sleep);
        self.pending_prediction = None;
        if sleep_ticks == 0 {
            return SleepSegmentReport::default();
        }
        self.sync_comp_audit_ids();

        let schedule = self.growth_config.sleep_schedule;
        let pre_sleep_circuit = self.editable.circuit().clone();
        let pre_sleep_compiled = self.editable.compiled().clone();
        let pre_sleep_regs = self.editable.state().registers().to_vec();
        let pre_sleep_prev_frame = self.prev_observed_frame.clone();
        let mut composed_old_to_new: Vec<Option<NodeId>> = (0..pre_sleep_circuit.node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        let mut sleep_edited = false;

        let num_in = usize::from(self.editable.compiled().num_inputs());
        let num_out = usize::from(self.editable.compiled().num_outputs());
        let k_channels = num_in.max(num_out);
        let grounded_channels: Vec<bool> = (0..k_channels)
            .map(|c| self.channel_is_grounded(c))
            .collect();

        let (replay_ticks, loopback_ticks) = match schedule {
            SleepSchedule::ConsistencyReplay => {
                let r = (sleep_ticks / 2).min(self.fact_buffer.len() as u64);
                (r, sleep_ticks - r)
            }
            SleepSchedule::ConsistencyOnly | SleepSchedule::None => (0, sleep_ticks),
        };

        let start_agree = self.editable.economy().comparator_agreement_ticks();
        let start_disagree = self.editable.economy().comparator_disagreement_ticks();
        let start_flux = self.editable.economy().cumulative_comparator_flux();

        self.editable.economy_mut().set_phase(ExecutionPhase::Sleep);
        self.editable
            .economy_mut()
            .set_pause_juvenile_countdown(true);
        if let Some(audit) = self.epistemic_audit.as_mut() {
            audit.push(EpistemicAuditEvent::SleepSegmentStart { schedule });
        }

        // Step 1 — S-B teacher-forced fact-buffer replay (R5(a) solvency guard, I5, I6).
        let SleepStep1Output {
            init_comp_count,
            init_comp_audit_ids,
            replayed_facts,
            recorded_replay_frames,
            mut r5a_primary_at_fault,
            r5a_alt_exonerated,
        } = self.run_sleep_step1_fact_replay(
            schedule,
            replay_ticks,
            num_in,
            num_out,
            k_channels,
            &grounded_channels,
        );

        // Step 2 — Loopback (R3 prediction-consistent entry state, R4 loopback suspension, I3).
        let mut is_suspended: Vec<bool> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .map(|(m, comp)| {
                comparator_is_suspended_for_sleep(
                    self.editable.circuit(),
                    comp,
                    &grounded_channels,
                    schedule,
                ) || r5a_alt_exonerated[m]
            })
            .collect();

        let grounded_mask: u64 = (0..k_channels.min(64)).fold(0u64, |acc, c| {
            if grounded_channels[c] {
                acc | (1u64 << c)
            } else {
                acc
            }
        });
        let cur_epoch = self.editable.structure_epoch();
        let mut curr_input = pre_sleep_prev_frame.clone();
        curr_input.resize(num_in, 0);
        self.silence_query_inputs(&mut curr_input);

        let comp_req_masks: Vec<u64> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .map(|(m, c)| {
                let raw = if r5a_primary_at_fault[m] {
                    c.alt_channel_mask & !(1u64 << c.target_port)
                } else {
                    let tp_bit = if schedule == SleepSchedule::ConsistencyOnly
                        && usize::from(c.target_port) < 64
                    {
                        1u64 << c.target_port
                    } else {
                        0
                    };
                    c.primary_channel_mask | c.alt_channel_mask | tp_bit
                };
                closed_loop_channel_closure(self.editable.circuit(), raw, num_out) & grounded_mask
            })
            .collect();

        // R4 (DR #50 Addendum 2b): Cross-Port Grounding Homogeneity Guard via two-sample KT test.
        if loopback_ticks > 0 && !self.fact_buffer.is_empty() {
            let cur_epoch_indices: Vec<usize> = (0..self.fact_buffer.len())
                .filter(|&idx| {
                    self.fact_buffer
                        .state_snapshot_at(idx)
                        .is_some_and(|(ep, _)| ep == cur_epoch)
                })
                .collect();
            if !cur_epoch_indices.is_empty() {
                for (m, comp) in self.editable.economy().comparators().iter().enumerate() {
                    if is_suspended[m] {
                        continue;
                    }
                    let tp = usize::from(comp.target_port);
                    if tp >= 64 {
                        continue;
                    }
                    let ext_mask = comp_req_masks[m] & !(1u64 << tp);
                    if ext_mask == 0 {
                        continue;
                    }
                    let seq_p: Vec<u64> = cur_epoch_indices
                        .iter()
                        .map(|&idx| {
                            u64::from(
                                self.fact_buffer
                                    .consistent_mask_at(idx)
                                    .is_some_and(|mask| (mask & (1u64 << tp)) != 0),
                            )
                        })
                        .collect();
                    let ones_p: u64 = seq_p.iter().sum();
                    for c in 0..k_channels.min(64) {
                        if (ext_mask & (1u64 << c)) == 0 {
                            continue;
                        }
                        let seq_c: Vec<u64> = cur_epoch_indices
                            .iter()
                            .map(|&idx| {
                                u64::from(
                                    self.fact_buffer
                                        .consistent_mask_at(idx)
                                        .is_some_and(|mask| (mask & (1u64 << c)) != 0),
                                )
                            })
                            .collect();
                        let ones_c: u64 = seq_c.iter().sum();
                        if !r5a_primary_at_fault[m]
                            && ones_c != ones_p
                            && !two_sample_kt_match_test(&seq_p, &seq_c, 0, Width::BITS_1).passed
                        {
                            is_suspended[m] = true;
                            break;
                        }
                    }
                }
            }
        }

        let d_cone: usize = {
            let circuit = self.editable.circuit();
            let comparators = self.editable.economy().comparators();
            let active_subs: Vec<NodeId> = comparators
                .iter()
                .enumerate()
                .filter_map(|(m, c)| (!is_suspended[m]).then_some(c.sub_node))
                .collect();
            grounded_reactive_register_depth(circuit, &grounded_channels, &active_subs).max(1)
        };
        let active_comps_on_port: Vec<usize> = {
            let mut counts = vec![0usize; num_out];
            for (j, comp) in self.editable.economy().comparators().iter().enumerate() {
                let tp = usize::from(comp.target_port);
                if !is_suspended[j] && tp < num_out {
                    counts[tp] += 1;
                }
            }
            counts
        };
        let consistent_len_for_comp: Vec<usize> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .map(|(m, comp)| {
                let tp = usize::from(comp.target_port);
                let ext_mask = if tp < 64 {
                    comp_req_masks[m] & !(1u64 << tp)
                } else {
                    comp_req_masks[m]
                };
                let comps_on_tp = active_comps_on_port.get(tp).copied().unwrap_or(0);
                if !r5a_primary_at_fault[m] && (ext_mask != 0 || comps_on_tp == 1) {
                    closed_loop_delay_count(
                        self.editable.circuit(),
                        comp.sub_node,
                        comp_req_masks[m],
                        num_out,
                    )
                    .max(1)
                    .saturating_add(1)
                } else {
                    d_cone.saturating_add(1)
                }
            })
            .collect();

        let all_active_tail_ok = (0..init_comp_count)
            .filter(|&m| !is_suspended[m] && comp_req_masks[m] != 0)
            .all(|m| {
                self.fact_buffer
                    .has_consistent_tail(comp_req_masks[m], consistent_len_for_comp[m])
            });

        if loopback_ticks > 0 && !self.fact_buffer.is_empty() && !all_active_tail_ok {
            let fb_len = self.fact_buffer.len();
            let find_joint_window = |susp: &[bool]| -> Option<(usize, usize)> {
                let max_len = (0..init_comp_count)
                    .filter(|&m| !susp[m] && comp_req_masks[m] != 0)
                    .map(|m| consistent_len_for_comp[m])
                    .max()
                    .unwrap_or(0);
                if max_len == 0 || fb_len < max_len {
                    return None;
                }
                for end_idx in (max_len..=fb_len).rev() {
                    let start_idx = end_idx - max_len;
                    if self
                        .fact_buffer
                        .state_snapshot_at(start_idx)
                        .is_none_or(|(ep, _)| ep != cur_epoch)
                    {
                        continue;
                    }
                    let all_ok = (0..init_comp_count).all(|m| {
                        if susp[m] || comp_req_masks[m] == 0 {
                            return true;
                        }
                        let len_m = consistent_len_for_comp[m];
                        let rm = comp_req_masks[m];
                        ((end_idx - len_m)..end_idx).all(|idx| {
                            self.fact_buffer
                                .consistent_mask_at(idx)
                                .is_some_and(|mask| (mask & rm) == rm)
                        })
                    });
                    if all_ok {
                        return Some((start_idx, max_len));
                    }
                }
                None
            };

            let mut chosen_window = find_joint_window(&is_suspended);
            if chosen_window.is_none() {
                for (m, &req_mask) in comp_req_masks.iter().enumerate() {
                    if !is_suspended[m]
                        && req_mask != 0
                        && self
                            .fact_buffer
                            .find_latest_consistent_window_start(
                                cur_epoch,
                                req_mask,
                                consistent_len_for_comp[m],
                            )
                            .is_none()
                    {
                        is_suspended[m] = true;
                    }
                }
                chosen_window = find_joint_window(&is_suspended);
                if chosen_window.is_none()
                    && let Some((best_end, _)) = (0..init_comp_count)
                        .filter(|&m| !is_suspended[m] && comp_req_masks[m] != 0)
                        .filter_map(|m| {
                            self.fact_buffer
                                .find_latest_consistent_window_start(
                                    cur_epoch,
                                    comp_req_masks[m],
                                    consistent_len_for_comp[m],
                                )
                                .map(|s| (s + consistent_len_for_comp[m], m))
                        })
                        .max_by_key(|&(end_idx, _)| end_idx)
                {
                    for (m, &rm) in comp_req_masks.iter().enumerate() {
                        if !is_suspended[m] && rm != 0 {
                            let len_m = consistent_len_for_comp[m];
                            let ok = best_end >= len_m
                                && ((best_end - len_m)..best_end).all(|idx| {
                                    self.fact_buffer
                                        .consistent_mask_at(idx)
                                        .is_some_and(|mask| (mask & rm) == rm)
                                });
                            if !ok {
                                is_suspended[m] = true;
                            }
                        }
                    }
                    let rem_max_len = (0..init_comp_count)
                        .filter(|&m| !is_suspended[m] && comp_req_masks[m] != 0)
                        .map(|m| consistent_len_for_comp[m])
                        .max()
                        .unwrap_or(0);
                    if rem_max_len > 0 && best_end >= rem_max_len {
                        let start_idx = best_end - rem_max_len;
                        if self
                            .fact_buffer
                            .state_snapshot_at(start_idx)
                            .is_some_and(|(ep, _)| ep == cur_epoch)
                        {
                            chosen_window = Some((start_idx, rem_max_len));
                        } else {
                            for (m, &rm) in comp_req_masks.iter().enumerate() {
                                if !is_suspended[m] && rm != 0 {
                                    is_suspended[m] = true;
                                }
                            }
                        }
                    }
                }
            }

            let step_nodes = self.editable.circuit().node_count() as u64;
            if let Some((start_idx, warmup_steps)) = chosen_window {
                let warmup_evals = (warmup_steps as u64).saturating_mul(step_nodes);
                if self.can_afford_extra_node_evals(warmup_evals)
                    && let Some((snap_epoch, snap_regs)) =
                        self.fact_buffer.state_snapshot_at(start_idx)
                    && snap_epoch == cur_epoch
                    && self
                        .editable
                        .restore_registers_preserving_epoch(snap_regs)
                        .is_ok()
                {
                    let mut warmup_pred = vec![0u64; num_out];
                    for offset in 0..warmup_steps {
                        let frame_idx = start_idx + offset;
                        let raw_in = self
                            .fact_buffer
                            .input_for_frame(frame_idx)
                            .expect("R3 warmup frame index within FactBuffer bounds");
                        curr_input.fill(0);
                        let copy_len = num_in.min(raw_in.len());
                        curr_input[..copy_len].copy_from_slice(&raw_in[..copy_len]);
                        self.compute_ledger.live_step_node_evals = self
                            .compute_ledger
                            .live_step_node_evals
                            .saturating_add(step_nodes);
                        let _ = self.editable.step(&curr_input, &mut warmup_pred);
                    }
                    let last_frame = self
                        .fact_buffer
                        .frame_at(start_idx + warmup_steps - 1)
                        .expect("R3 warmup end frame within FactBuffer bounds");
                    curr_input.fill(0);
                    let copy_len = num_in.min(last_frame.len());
                    for (c, (slot, &val)) in curr_input[..copy_len]
                        .iter_mut()
                        .zip(&last_frame[..copy_len])
                        .enumerate()
                    {
                        *slot = self.editable.circuit().input_width(c as u16).normalize(val);
                    }
                } else {
                    for (m, &rm) in comp_req_masks.iter().enumerate() {
                        if !is_suspended[m] && rm != 0 {
                            is_suspended[m] = true;
                        }
                    }
                }
            }
        }

        let mut max_circular_discrepancy = 0u64;
        let mut minority_routes_pruned = 0u64;
        let mut starvation_excisions = 0u64;
        let mut suspended_comparator_ticks = 0u64;
        let mut first_loopback_predictions: Option<Vec<u64>> = None;
        let zeros_port_rewards = vec![0.0; num_out];
        if self.sleep_port_consensus.len() != num_out {
            self.sleep_port_consensus.resize(num_out, (0, 0, 0));
        }
        let consensus_thr = self
            .growth_config
            .min_match_gain
            .min(sleep_ticks.max(1) as usize) as u64;

        let mut free_run_preds: Vec<Vec<u64>> = vec![Vec::new(); num_out];
        let mut escrowed_by_comp: Vec<Vec<EscrowedSleepAgreement>> =
            vec![Vec::new(); init_comp_count];
        let mut segment_loopback_disagreements = vec![0u64; init_comp_count];
        let mut comp_audit_eval_counts: std::collections::BTreeMap<u64, (u64, u64)> =
            std::collections::BTreeMap::new();
        let mut next_escrow_id = 0u64;
        let mut dropped_escrow_ids: Vec<u64> = Vec::new();
        let mut voided_agreement_flux_bits = 0.0f64;

        for lb_idx in 0..(loopback_ticks as usize) {
            if schedule == SleepSchedule::ConsistencyReplay {
                for (c, slot) in curr_input.iter_mut().enumerate().take(num_in) {
                    if !grounded_channels.get(c).copied().unwrap_or(false)
                        && let Some(facts_c) = replayed_facts.get(c)
                        && !facts_c.is_empty()
                    {
                        *slot = facts_c[lb_idx % facts_c.len()];
                    }
                }
            }

            let mut predictions = vec![0u64; num_out];
            let step_nodes = self.editable.circuit().node_count() as u64;
            self.compute_ledger.sleep_loopback_ticks =
                self.compute_ledger.sleep_loopback_ticks.saturating_add(1);
            self.compute_ledger.live_step_node_evals = self
                .compute_ledger
                .live_step_node_evals
                .saturating_add(step_nodes);
            let _ = self.editable.step(&curr_input, &mut predictions);
            if first_loopback_predictions.is_none() {
                first_loopback_predictions = Some(predictions.clone());
            }
            for (p, &pred) in predictions.iter().enumerate().take(num_out) {
                if grounded_channels.get(p).copied().unwrap_or(false) {
                    free_run_preds[p].push(
                        self.editable
                            .circuit()
                            .output_width(p as u16)
                            .normalize(pred),
                    );
                }
            }
            // Grounded channels feed back predictions; ungrounded channels replay facts in S-B (`R4`).
            for (c, (slot, &pred)) in curr_input.iter_mut().zip(&predictions).enumerate() {
                if grounded_channels.get(c).copied().unwrap_or(false) {
                    *slot = self
                        .editable
                        .circuit()
                        .input_width(c as u16)
                        .normalize(pred);
                }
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

            let sens_tick_block = self.compute_ledger.total_substrate_ticks();
            let comp_count = self.editable.economy().comparators().len();
            let any_active_comp = is_suspended.iter().any(|&s| !s);
            let econ_tick = if comp_count == 0 {
                // R2 zero-flux sleep sensitivity skip: 0 sensitivity evals when no comparator exists.
                let ancestry = CausalAncestry {
                    port_shares: vec![vec![0.0; n]; num_out],
                    next_register_eligibility: self
                        .editable
                        .economy()
                        .register_eligibility()
                        .to_vec(),
                };
                if let Some(audit) = self.epistemic_audit.as_mut() {
                    audit.push(EpistemicAuditEvent::SleepTick {
                        comp_evals: Vec::new(),
                    });
                }
                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick(&zeros_port_rewards, &ancestry, &maintenance_costs)
                    .expect("valid sleep tick");
                self.cumulative_net_flux += econ_tick.net_flux;
                self.cumulative_debt_paid += econ_tick.maintenance;
                self.reserve_clipped_count += econ_tick.clipped_nodes as u64;
                self.reserve_clipped_bits += econ_tick.clipped_bits;
                self.reserve_mismatch_floored += econ_tick.mismatch_floored_nodes as u64;
                self.record_juvenile_shielded(&econ_tick);
                econ_tick
            } else if !any_active_comp {
                // R2 zero-flux sleep sensitivity skip: 0 sensitivity evals when all comparators suspended (`I7`).
                let mut pri_vals = Vec::with_capacity(comp_count);
                let mut alt_vals = Vec::with_capacity(comp_count);
                let mut eqz_vals = Vec::with_capacity(comp_count);
                for (m, comp) in self.editable.economy().comparators().iter().enumerate() {
                    let comp_w = self.editable.circuit().output_width(comp.target_port);
                    let sub_in =
                        &self.editable.compiled().node_input_wires()[comp.sub_node.index()];
                    pri_vals.push(comp_w.normalize(wires[sub_in[0]]));
                    alt_vals.push(comp_w.normalize(wires[sub_in[1]]));
                    eqz_vals.push(comp_w.normalize(node_outs[comp.eqz_node.index()]));
                    self.sleep_telemetry.sleep_comparator_suspended_ungrounded += 1;
                    suspended_comparator_ticks += 1;
                    if let Some(&cid) = self.comp_audit_ids.get(m) {
                        comp_audit_eval_counts.entry(cid).or_default().1 += 1;
                    }
                }
                let comp_obs = self
                    .editable
                    .economy_mut()
                    .observe_comparators_with_suspension(
                        &pri_vals,
                        &alt_vals,
                        &eqz_vals,
                        None,
                        Some(&is_suspended),
                    )
                    .expect("valid suspended sleep comparator observation");
                if let Some(audit) = self.epistemic_audit.as_mut() {
                    let comps_snapshot = self.editable.economy().comparators();
                    let audit_evals: Vec<SleepCompAudit> = comps_snapshot
                        .iter()
                        .enumerate()
                        .map(|(m, comp)| SleepCompAudit {
                            comp_id: self.comp_audit_ids[m],
                            target_port: comp.target_port,
                            primary_channel_mask: comp.primary_channel_mask,
                            alt_channel_mask: comp.alt_channel_mask,
                            pri_val: pri_vals[m],
                            alt_val: alt_vals[m],
                            suspended: true,
                            escrow_id: None,
                        })
                        .collect();
                    audit.push(EpistemicAuditEvent::SleepTick {
                        comp_evals: audit_evals,
                    });
                }
                let zero_ancestry = ComparatorCausalAncestry {
                    base: CausalAncestry {
                        port_shares: vec![vec![0.0; n]; num_out],
                        next_register_eligibility: self
                            .editable
                            .economy()
                            .register_eligibility()
                            .to_vec(),
                    },
                    comparator_shares: vec![vec![0.0; n]; comp_count],
                };
                let zero_comp_rewards = vec![0.0; comp_count];
                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick_with_comparators(
                        &zeros_port_rewards,
                        &zero_comp_rewards,
                        comp_obs.agreements,
                        comp_obs.disagreements,
                        &zero_ancestry,
                        &maintenance_costs,
                    )
                    .expect("valid suspended sleep causal tick");
                self.cumulative_net_flux += econ_tick.net_flux;
                self.cumulative_debt_paid += econ_tick.maintenance;
                self.reserve_clipped_count += econ_tick.clipped_nodes as u64;
                self.reserve_clipped_bits += econ_tick.clipped_bits;
                self.reserve_mismatch_floored += econ_tick.mismatch_floored_nodes as u64;
                self.record_juvenile_shielded(&econ_tick);
                econ_tick
            } else {
                let mut pri_vals = Vec::with_capacity(comp_count);
                let mut alt_vals = Vec::with_capacity(comp_count);
                let mut eqz_vals = Vec::with_capacity(comp_count);
                for (m, comp) in self.editable.economy().comparators().iter().enumerate() {
                    let comp_w = self.editable.circuit().output_width(comp.target_port);
                    let sub_in =
                        &self.editable.compiled().node_input_wires()[comp.sub_node.index()];
                    let p_v = comp_w.normalize(wires[sub_in[0]]);
                    let a_v = comp_w.normalize(wires[sub_in[1]]);
                    if is_suspended[m] {
                        self.sleep_telemetry.sleep_comparator_suspended_ungrounded += 1;
                        suspended_comparator_ticks += 1;
                    } else {
                        max_circular_discrepancy =
                            max_circular_discrepancy.max(comp_w.circular_distance(p_v, a_v));
                        if p_v != a_v {
                            segment_loopback_disagreements[m] += 1;
                        }
                    }
                    pri_vals.push(p_v);
                    alt_vals.push(a_v);
                    eqz_vals.push(comp_w.normalize(node_outs[comp.eqz_node.index()]));
                }
                let comps_snapshot = self.editable.economy().comparators().to_vec();
                let mut include_outputs = vec![false; num_out];
                if schedule == SleepSchedule::ConsistencyReplay {
                    for (m, comp) in comps_snapshot.iter().enumerate() {
                        if !is_suspended[m] && pri_vals[m] != alt_vals[m] && r5a_primary_at_fault[m]
                        {
                            let tp = usize::from(comp.target_port);
                            if tp < num_out {
                                include_outputs[tp] = true;
                            }
                        }
                    }
                }
                let include_comparators: Vec<bool> = is_suspended.iter().map(|&s| !s).collect();
                let include_latches = compute_sleep_include_latches(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    &comps_snapshot,
                    &include_comparators,
                    &include_outputs,
                );
                let sleep_mask = SleepSensitivityMask {
                    include_outputs: &include_outputs,
                    include_latches: &include_latches,
                    include_comparators: &include_comparators,
                };

                let targets = self.editable.comparator_targets();
                let mut sens_evals = 0u64;
                let snapshot = counterfactual_sensitivity_sleep_masked_audited(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    self.editable.state(),
                    self.seed_bank,
                    sens_tick_block,
                    self.sample_count,
                    &targets,
                    sleep_mask,
                    &mut sens_evals,
                )
                .expect("valid sleep comparator sensitivity snapshot");
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(sens_evals);
                let ancestry = assemble_causal_ancestry_sleep_masked(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    self.editable.state(),
                    &snapshot,
                    &self.editable.economy().activity(),
                    self.editable.economy().register_eligibility(),
                    self.economy_config.trace_discount,
                    &targets,
                    sleep_mask,
                )
                .expect("valid sleep comparator ancestry");

                let mut tick_ancestry = ancestry.clone();
                let mut step2_tick_suspended = is_suspended.clone();
                for m in 0..comp_count {
                    if is_suspended[m] {
                        tick_ancestry.comparator_shares[m].fill(0.0);
                    } else if pri_vals[m] != alt_vals[m] {
                        let r5a_fault =
                            schedule == SleepSchedule::ConsistencyReplay && r5a_primary_at_fault[m];
                        let has_share = apply_sleep_disagreement_reference_immunity(
                            self.editable.circuit(),
                            &comps_snapshot,
                            m,
                            r5a_fault,
                            &tick_ancestry.base.port_shares,
                            &mut tick_ancestry.comparator_shares[m],
                        );
                        if !has_share {
                            step2_tick_suspended[m] = true;
                        }
                    }
                }

                let comp_obs = self
                    .editable
                    .economy_mut()
                    .observe_comparators_with_suspension(
                        &pri_vals,
                        &alt_vals,
                        &eqz_vals,
                        None,
                        Some(&step2_tick_suspended),
                    )
                    .expect("valid sleep comparator observation");
                let mut tick_comp_rewards = comp_obs.rewards.clone();
                let has_audit = self.epistemic_audit.is_some();
                let mut audit_evals = if has_audit {
                    Vec::with_capacity(comp_count)
                } else {
                    Vec::new()
                };

                for (m, comp) in comps_snapshot.iter().enumerate() {
                    let mut escrow_id = None;
                    if step2_tick_suspended[m] {
                        tick_comp_rewards[m] = 0.0;
                        tick_ancestry.comparator_shares[m].fill(0.0);
                        if let Some(&cid) = self.comp_audit_ids.get(m) {
                            comp_audit_eval_counts.entry(cid).or_default().1 += 1;
                        }
                    } else if tick_comp_rewards[m] > 0.0
                        && matches!(
                            schedule,
                            SleepSchedule::ConsistencyOnly | SleepSchedule::ConsistencyReplay
                        )
                    {
                        // R5(c): escrow positive agreement flux per comparator in both S-A and S-B.
                        let share_sum: f64 = tick_ancestry.comparator_shares[m].iter().sum();
                        if share_sum > 0.0 {
                            let eid = next_escrow_id;
                            next_escrow_id += 1;
                            let inv = 1.0 / share_sum;
                            let norm_shares: Vec<f64> = tick_ancestry.comparator_shares[m]
                                .iter()
                                .map(|&s| s * inv)
                                .collect();
                            escrowed_by_comp[m].push(EscrowedSleepAgreement {
                                id: eid,
                                reward: tick_comp_rewards[m],
                                node_shares: norm_shares,
                            });
                            escrow_id = Some(eid);
                        }
                        tick_comp_rewards[m] = 0.0;
                    } else if tick_comp_rewards[m] < 0.0 {
                        let r5a_fault =
                            schedule == SleepSchedule::ConsistencyReplay && r5a_primary_at_fault[m];
                        if !apply_sleep_disagreement_reference_immunity(
                            self.editable.circuit(),
                            &comps_snapshot,
                            m,
                            r5a_fault,
                            &tick_ancestry.base.port_shares,
                            &mut tick_ancestry.comparator_shares[m],
                        ) {
                            tick_comp_rewards[m] = 0.0;
                        }
                    }
                    if !step2_tick_suspended[m]
                        && let Some(&cid) = self.comp_audit_ids.get(m)
                    {
                        comp_audit_eval_counts.entry(cid).or_default().0 += 1;
                    }

                    if has_audit {
                        audit_evals.push(SleepCompAudit {
                            comp_id: self.comp_audit_ids[m],
                            target_port: comp.target_port,
                            primary_channel_mask: comp.primary_channel_mask,
                            alt_channel_mask: comp.alt_channel_mask,
                            pri_val: pri_vals[m],
                            alt_val: alt_vals[m],
                            suspended: step2_tick_suspended[m],
                            escrow_id,
                        });
                    }
                }
                if let Some(audit) = self.epistemic_audit.as_mut() {
                    audit.push(EpistemicAuditEvent::SleepTick {
                        comp_evals: audit_evals,
                    });
                }

                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick_with_comparators(
                        &zeros_port_rewards,
                        &tick_comp_rewards,
                        comp_obs.agreements,
                        comp_obs.disagreements,
                        &tick_ancestry,
                        &maintenance_costs,
                    )
                    .expect("valid sleep causal tick");
                self.cumulative_net_flux += econ_tick.net_flux;
                self.cumulative_debt_paid += econ_tick.maintenance;
                self.reserve_clipped_count += econ_tick.clipped_nodes as u64;
                self.reserve_clipped_bits += econ_tick.clipped_bits;
                self.reserve_mismatch_floored += econ_tick.mismatch_floored_nodes as u64;
                self.record_juvenile_shielded(&econ_tick);

                let mut loop_state = SleepLoopState {
                    grounded_channels: &grounded_channels,
                    schedule,
                    consensus_thr,
                    composed_old_to_new: &mut composed_old_to_new,
                    sleep_edited: &mut sleep_edited,
                    minority_routes_pruned: &mut minority_routes_pruned,
                    starvation_excisions: &mut starvation_excisions,
                    is_suspended: &mut is_suspended,
                    r5a_primary_at_fault: &mut r5a_primary_at_fault,
                    segment_loopback_disagreements: &mut segment_loopback_disagreements,
                    escrowed_by_comp: &mut escrowed_by_comp,
                    dropped_escrow_ids: &mut dropped_escrow_ids,
                    voided_agreement_flux_bits: &mut voided_agreement_flux_bits,
                };
                // 3-route majority pruning during sleep (excluding suspended comparators, I7).
                self.try_sleep_three_route_consensus_step(
                    &pri_vals,
                    &alt_vals,
                    None,
                    None,
                    &mut loop_state,
                );
                econ_tick
            };

            // Depleted-node / starved comparator-branch excision during sleep (excluding suspended, I7).
            if !econ_tick.starved_nodes.is_empty() {
                let mut loop_state = SleepLoopState {
                    grounded_channels: &grounded_channels,
                    schedule,
                    consensus_thr,
                    composed_old_to_new: &mut composed_old_to_new,
                    sleep_edited: &mut sleep_edited,
                    minority_routes_pruned: &mut minority_routes_pruned,
                    starvation_excisions: &mut starvation_excisions,
                    is_suspended: &mut is_suspended,
                    r5a_primary_at_fault: &mut r5a_primary_at_fault,
                    segment_loopback_disagreements: &mut segment_loopback_disagreements,
                    escrowed_by_comp: &mut escrowed_by_comp,
                    dropped_escrow_ids: &mut dropped_escrow_ids,
                    voided_agreement_flux_bits: &mut voided_agreement_flux_bits,
                };
                self.process_sleep_starvation_excisions(&mut loop_state);
            }
        }

        // Step 3 — DR #50 Addendum (1c): Retroactive Replay Disagreement Debit on Loopback-Refuted Comparators.
        {
            let step3_ctx = SleepStep3Context {
                pre_sleep_circuit: &pre_sleep_circuit,
                pre_sleep_compiled: &pre_sleep_compiled,
                num_in,
                num_out,
                init_comp_audit_ids: &init_comp_audit_ids,
                recorded_replay_frames: &recorded_replay_frames,
                zeros_port_rewards: &zeros_port_rewards,
            };
            let mut loop_state = SleepLoopState {
                grounded_channels: &grounded_channels,
                schedule,
                consensus_thr,
                composed_old_to_new: &mut composed_old_to_new,
                sleep_edited: &mut sleep_edited,
                minority_routes_pruned: &mut minority_routes_pruned,
                starvation_excisions: &mut starvation_excisions,
                is_suspended: &mut is_suspended,
                r5a_primary_at_fault: &mut r5a_primary_at_fault,
                segment_loopback_disagreements: &mut segment_loopback_disagreements,
                escrowed_by_comp: &mut escrowed_by_comp,
                dropped_escrow_ids: &mut dropped_escrow_ids,
                voided_agreement_flux_bits: &mut voided_agreement_flux_bits,
            };
            self.run_sleep_step3_retroactive_debit(&step3_ctx, &mut loop_state);
        }

        // End of sleep loopback: R5(b) KT match test (S-B grounded ports) & R5(c) per-comparator escrow release/voiding (S-A & S-B).
        let SleepEscrowSettlement {
            match_failures,
            voided_ports,
            sb_kt_match_required_any,
            sb_kt_match_passed_any,
        } = self.settle_sleep_kt_match_and_escrow(
            schedule,
            num_out,
            &grounded_channels,
            &free_run_preds,
            &replayed_facts,
            &escrowed_by_comp,
            &segment_loopback_disagreements,
            dropped_escrow_ids,
            &mut voided_agreement_flux_bits,
        );

        // Sleep exit register restoration (R3, I3, I6): apply pre-sleep / remapped wake registers
        // BEFORE optional §4.3 macro consolidation so live state bisimulation verifies wake phase 1:1.
        self.prev_observed_frame = pre_sleep_prev_frame;
        if !sleep_edited {
            self.editable
                .restore_registers_preserving_epoch(&pre_sleep_regs)
                .expect("pre-sleep register snapshot matches unedited circuit");
        } else {
            let reg_map = register_mapping(
                &pre_sleep_circuit,
                self.editable.circuit(),
                &pre_sleep_compiled,
                self.editable.compiled(),
                &composed_old_to_new,
            );
            let mut restored_regs = ScalarState::new(self.editable.compiled())
                .registers()
                .to_vec();
            for (old_r, mapped) in reg_map.iter().enumerate() {
                if let Some(new_r) = mapped
                    && old_r < pre_sleep_regs.len()
                    && *new_r < restored_regs.len()
                {
                    restored_regs[*new_r] = pre_sleep_regs[old_r];
                }
            }
            self.editable
                .restore_registers_preserving_epoch(&restored_regs)
                .expect("remapped wake register snapshot matches post-sleep circuit");
        }

        self.run_sleep_consolidation(
            schedule,
            &comp_audit_eval_counts,
            &segment_loopback_disagreements,
            &voided_ports,
            sb_kt_match_required_any,
            sb_kt_match_passed_any,
            &free_run_preds,
            &mut composed_old_to_new,
        );

        // Complete transition back to Wake phase (R3, I6).
        self.editable
            .economy_mut()
            .set_pause_juvenile_countdown(false);
        self.editable.economy_mut().set_phase(ExecutionPhase::Wake);

        let comparator_agreement_ticks =
            self.editable.economy().comparator_agreement_ticks() - start_agree;
        let comparator_disagreement_ticks =
            self.editable.economy().comparator_disagreement_ticks() - start_disagree;
        let sleep_comparator_flux =
            self.editable.economy().cumulative_comparator_flux() - start_flux;
        let sleep_excisions = minority_routes_pruned + starvation_excisions;

        if self.sleep_telemetry.first_onset_wake_tick.is_none() {
            self.sleep_telemetry.first_onset_wake_tick = Some(self.tick);
        }
        self.sleep_telemetry.sleep_segments_executed += 1;
        self.sleep_telemetry.sleep_excisions += sleep_excisions;
        self.sleep_telemetry.sleep_minority_routes_pruned += minority_routes_pruned;
        self.sleep_telemetry.sleep_starvation_excisions += starvation_excisions;
        self.sleep_telemetry.facts_forgone += sleep_ticks;

        SleepSegmentReport {
            ticks: sleep_ticks,
            replay_ticks,
            loopback_ticks,
            comparator_agreement_ticks,
            comparator_disagreement_ticks,
            sleep_comparator_flux,
            max_circular_discrepancy,
            minority_routes_pruned,
            starvation_excisions,
            sleep_excisions,
            suspended_comparator_ticks,
            match_failures,
            voided_agreement_flux_bits,
            contradiction_detected: comparator_disagreement_ticks > 0,
            entry_registers: pre_sleep_regs,
            first_loopback_predictions,
            composed_old_to_new,
        }
    }
}
