use super::*;

impl ArkheLearner {
    /// Executes a single scheduled sleep segment starting from live `DELAY` state and restoring
    /// remapped pre-sleep wake registers on exit (`R3`, `R4`, `R5`, `R6`, `R7`, `I3`, `I4`, `I5`, `I6`, `I7`).
    ///
    /// Wake null models and wake forecast scorers remain frozen throughout. Economy state
    /// (energies, deaths, excisions, comparators, flux/debt) persists on exit.
    pub fn run_sleep_segment(&mut self, sleep_ticks: u64) -> SleepSegmentReport {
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

        let mut is_replay_suspended: Vec<bool> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .map(|comp| comparator_is_suspended_for_replay(comp, &grounded_channels, schedule))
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
        // Never touches wake null models, wake scorers, or live wake registers (I3, I6).
        let init_comp_count = self.editable.economy().comparators().len();
        let init_comp_audit_ids = self.comp_audit_ids.clone();
        let mut buffer_net_bits_primary = vec![0.0f64; init_comp_count];
        let mut buffer_net_bits_alt = vec![0.0f64; init_comp_count];
        let mut pri_match_seq: Vec<Vec<u64>> =
            vec![Vec::with_capacity(replay_ticks as usize); init_comp_count];
        let mut alt_match_seq: Vec<Vec<u64>> =
            vec![Vec::with_capacity(replay_ticks as usize); init_comp_count];
        let mut replay_scored_frames = 0u64;
        let mut replayed_facts: Vec<Vec<u64>> =
            vec![Vec::with_capacity(replay_ticks as usize); k_channels];
        let mut recorded_replay_frames: Vec<RecordedReplayFrame> =
            if schedule == SleepSchedule::ConsistencyReplay {
                Vec::with_capacity(replay_ticks as usize)
            } else {
                Vec::new()
            };

        if replay_ticks > 0 {
            let mut replay_scorers: Vec<_> = self
                .editable
                .economy()
                .comparators()
                .iter()
                .enumerate()
                .map(|(m, comp)| {
                    if is_replay_suspended[m] {
                        None
                    } else {
                        let tp = usize::from(comp.target_port);
                        let frozen_null =
                            self.editable.economy().scorers()[tp].null_model().clone();
                        let port_w = frozen_null.width();
                        let mut pri_scorer = PointForecastScorer::new(port_w, frozen_null.kind());
                        *pri_scorer.null_model_mut() = frozen_null.clone();
                        let mut alt_scorer = PointForecastScorer::new(port_w, frozen_null.kind());
                        *alt_scorer.null_model_mut() = frozen_null.clone();
                        Some((frozen_null, pri_scorer, alt_scorer))
                    }
                })
                .collect();

            let compiled = self.editable.compiled();
            let step_nodes = self.editable.circuit().node_count() as u64;
            let mut replay_state = ScalarState::new(compiled);
            let mut replay_pred = vec![0u64; num_out];
            let fb_len = self.fact_buffer.len();
            let replay_start = fb_len - (replay_ticks as usize);
            let cur_epoch = self.editable.structure_epoch();
            let earliest_match = (replay_start..fb_len).find(|&idx| {
                self.fact_buffer
                    .state_snapshot_at(idx)
                    .is_some_and(|(snap_epoch, _)| snap_epoch == cur_epoch)
            });
            let score_from = earliest_match.unwrap_or(replay_start);
            let mut input_buf = vec![0u64; num_in];
            let reward_mode = self.economy_config.reward_mode;

            for frame_idx in replay_start..fb_len {
                if Some(frame_idx) == earliest_match
                    && let Some((_, snap_regs)) = self.fact_buffer.state_snapshot_at(frame_idx)
                {
                    let _ = replay_state.set_registers(compiled, snap_regs);
                }
                let raw_in = self
                    .fact_buffer
                    .input_for_frame(frame_idx)
                    .expect("replay frame index within FactBuffer bounds");
                input_buf.fill(0);
                let copy_len = num_in.min(raw_in.len());
                input_buf[..copy_len].copy_from_slice(&raw_in[..copy_len]);
                let pre_step_replay_regs =
                    if frame_idx >= score_from && schedule == SleepSchedule::ConsistencyReplay {
                        replay_state.registers().to_vec()
                    } else {
                        Vec::new()
                    };

                self.compute_ledger.sleep_replay_ticks =
                    self.compute_ledger.sleep_replay_ticks.saturating_add(1);
                self.compute_ledger.live_step_node_evals = self
                    .compute_ledger
                    .live_step_node_evals
                    .saturating_add(step_nodes);
                let _ = replay_state.step(compiled, &input_buf, &mut replay_pred);

                let truth = self
                    .fact_buffer
                    .frame_at(frame_idx)
                    .expect("replay truth frame within FactBuffer bounds");
                for (c, slot) in replayed_facts.iter_mut().enumerate() {
                    let sym = truth.get(c).copied().unwrap_or(0);
                    let ch_w = if c < num_out {
                        self.editable.circuit().output_width(c as u16)
                    } else {
                        self.editable.circuit().input_width(c as u16)
                    };
                    slot.push(ch_w.normalize(sym));
                }

                if frame_idx >= score_from {
                    replay_scored_frames += 1;
                    let wires = replay_state.wire_values();
                    let node_in_wires = compiled.node_input_wires();
                    let mut rec_pri = Vec::with_capacity(init_comp_count);
                    let mut rec_alt = Vec::with_capacity(init_comp_count);
                    let mut rec_eqz = Vec::with_capacity(init_comp_count);
                    for (m, comp) in self.editable.economy().comparators().iter().enumerate() {
                        let comp_w = self.editable.circuit().output_width(comp.target_port);
                        let sub_in = &node_in_wires[comp.sub_node.index()];
                        let pri_v = comp_w.normalize(wires[sub_in[0]]);
                        let alt_v = comp_w.normalize(wires[sub_in[1]]);
                        let eqz_v = u64::from(pri_v == alt_v);
                        rec_pri.push(pri_v);
                        rec_alt.push(alt_v);
                        rec_eqz.push(eqz_v);
                        if is_replay_suspended[m] {
                            continue;
                        }
                        let Some((frozen_null, pri_scorer, alt_scorer)) =
                            replay_scorers[m].as_mut()
                        else {
                            continue;
                        };
                        let tp = usize::from(comp.target_port);
                        let fact_v = comp_w.normalize(truth.get(tp).copied().unwrap_or(0));
                        pri_match_seq[m].push(u64::from(pri_v == fact_v));
                        alt_match_seq[m].push(u64::from(alt_v == fact_v));

                        buffer_net_bits_primary[m] +=
                            score_with_reward_mode(pri_scorer, reward_mode, comp_w, pri_v, fact_v);
                        *pri_scorer.null_model_mut() = frozen_null.clone();

                        buffer_net_bits_alt[m] +=
                            score_with_reward_mode(alt_scorer, reward_mode, comp_w, alt_v, fact_v);
                        *alt_scorer.null_model_mut() = frozen_null.clone();
                    }
                    if schedule == SleepSchedule::ConsistencyReplay {
                        let facts: Vec<u64> = (0..num_out)
                            .map(|q| {
                                self.editable
                                    .circuit()
                                    .output_width(q as u16)
                                    .normalize(truth.get(q).copied().unwrap_or(0))
                            })
                            .collect();
                        recorded_replay_frames.push(RecordedReplayFrame {
                            pre_regs: pre_step_replay_regs,
                            input_buf: input_buf.clone(),
                            facts,
                            pri_vals: rec_pri,
                            alt_vals: rec_alt,
                            eqz_vals: rec_eqz,
                        });
                    }
                }
            }
        }
        let _ = &mut is_replay_suspended;

        let mut r5a_primary_at_fault: Vec<bool> = (0..init_comp_count)
            .map(|m| {
                schedule == SleepSchedule::ConsistencyReplay
                    && replay_scored_frames > 0
                    && buffer_net_bits_primary[m] <= 0.0
                    && buffer_net_bits_alt[m] > 0.0
            })
            .collect();
        let r5a_alt_exonerated: Vec<bool> = (0..init_comp_count)
            .map(|m| {
                if schedule != SleepSchedule::ConsistencyReplay
                    || replay_scored_frames == 0
                    || buffer_net_bits_primary[m] <= 0.0
                {
                    return false;
                }
                let ones_pri: u64 = pri_match_seq[m].iter().sum();
                let ones_alt: u64 = alt_match_seq[m].iter().sum();
                ones_alt > ones_pri && buffer_net_bits_alt[m] > buffer_net_bits_primary[m]
            })
            .collect();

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
        let has_step3_candidates = schedule == SleepSchedule::ConsistencyReplay
            && !recorded_replay_frames.is_empty()
            && self
                .editable
                .economy()
                .comparators()
                .iter()
                .enumerate()
                .any(|(m, comp)| {
                    (!is_suspended[m] && segment_loopback_disagreements[m] > 0)
                        || (!comparator_is_suspended_for_sleep(
                            self.editable.circuit(),
                            comp,
                            &grounded_channels,
                            schedule,
                        ) && r5a_primary_at_fault[m])
                });
        if has_step3_candidates {
            let mut cached_reg_map_epoch: Option<u64> = None;
            let mut cached_reg_map: Vec<Option<usize>> = Vec::new();
            let mut step_in = vec![0u64; num_in];
            let mut step_pred = vec![0u64; num_out];
            let base_sens_tick_block = self.compute_ledger.total_substrate_ticks();

            for (r_idx, r_frame) in recorded_replay_frames.iter().enumerate() {
                let comps_snapshot = self.editable.economy().comparators().to_vec();
                let comp_count = comps_snapshot.len();
                if comp_count == 0 {
                    break;
                }
                let orig_idx_for_curr: Vec<Option<usize>> = (0..comp_count)
                    .map(|m| {
                        let cid = self.comp_audit_ids.get(m).copied()?;
                        init_comp_audit_ids.iter().position(|&id| id == cid)
                    })
                    .collect();

                let mut candidate_active = vec![false; comp_count];
                let mut any_eligible = false;
                let mut port_active_in_step3 = vec![false; num_out];
                for m in 0..comp_count {
                    let eligible = (!is_suspended[m] && segment_loopback_disagreements[m] > 0)
                        || (!comparator_is_suspended_for_sleep(
                            self.editable.circuit(),
                            &comps_snapshot[m],
                            &grounded_channels,
                            schedule,
                        ) && r5a_primary_at_fault[m]);
                    if !eligible {
                        continue;
                    }
                    any_eligible = true;
                    let Some(orig_m) = orig_idx_for_curr[m] else {
                        continue;
                    };
                    let tp = usize::from(comps_snapshot[m].target_port);
                    let Some(&pri_v) = r_frame.pri_vals.get(orig_m) else {
                        continue;
                    };
                    let Some(&alt_v) = r_frame.alt_vals.get(orig_m) else {
                        continue;
                    };
                    let fact_v = r_frame.facts.get(tp).copied().unwrap_or(0);
                    let fault_frame = if r5a_primary_at_fault[m] {
                        alt_v == fact_v && pri_v != fact_v
                    } else {
                        pri_v == fact_v && alt_v != fact_v
                    };
                    if fault_frame {
                        candidate_active[m] = true;
                        if tp < num_out {
                            port_active_in_step3[tp] = true;
                        }
                    }
                }
                if !any_eligible {
                    break;
                }
                if !candidate_active.iter().any(|&a| a) {
                    continue;
                }

                let step_nodes = self.editable.circuit().node_count() as u64;
                let targets = self.editable.comparator_targets();
                let est_sens = exact_wake_sensitivity_node_evals(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    self.sample_count,
                    &targets,
                );
                if !self.can_afford_extra_node_evals(step_nodes.saturating_add(est_sens)) {
                    break;
                }

                let regs_restored = if !sleep_edited {
                    self.editable
                        .restore_registers_preserving_epoch(&r_frame.pre_regs)
                        .is_ok()
                } else {
                    let cur_ep = self.editable.structure_epoch();
                    if cached_reg_map_epoch != Some(cur_ep) {
                        cached_reg_map = register_mapping(
                            &pre_sleep_circuit,
                            self.editable.circuit(),
                            &pre_sleep_compiled,
                            self.editable.compiled(),
                            &composed_old_to_new,
                        );
                        cached_reg_map_epoch = Some(cur_ep);
                    }
                    let mut mapped_regs = ScalarState::new(self.editable.compiled())
                        .registers()
                        .to_vec();
                    for (old_r, mapped) in cached_reg_map.iter().enumerate() {
                        if let Some(new_r) = mapped
                            && old_r < r_frame.pre_regs.len()
                            && *new_r < mapped_regs.len()
                        {
                            mapped_regs[*new_r] = r_frame.pre_regs[old_r];
                        }
                    }
                    self.editable
                        .restore_registers_preserving_epoch(&mapped_regs)
                        .is_ok()
                };
                if !regs_restored {
                    break;
                }

                step_in.fill(0);
                let copy_len = num_in.min(r_frame.input_buf.len());
                step_in[..copy_len].copy_from_slice(&r_frame.input_buf[..copy_len]);
                self.compute_ledger.candidate_replay_node_evals = self
                    .compute_ledger
                    .candidate_replay_node_evals
                    .saturating_add(step_nodes);
                let _ = self.editable.step(&step_in, &mut step_pred);

                let node_outs = node_output_values(self.editable.circuit(), self.editable.state());
                let _ = self.editable.economy_mut().record_activity(&node_outs);

                let n = self.editable.circuit().node_count();
                let mut include_outputs = vec![false; num_out];
                for (m, comp) in comps_snapshot.iter().enumerate() {
                    if candidate_active[m] && r5a_primary_at_fault[m] {
                        let tp = usize::from(comp.target_port);
                        if tp < num_out {
                            include_outputs[tp] = true;
                        }
                    }
                }
                let include_latches = compute_sleep_include_latches(
                    self.editable.circuit(),
                    self.editable.compiled(),
                    &comps_snapshot,
                    &candidate_active,
                    &include_outputs,
                );
                let sleep_mask = SleepSensitivityMask {
                    include_outputs: &include_outputs,
                    include_latches: &include_latches,
                    include_comparators: &candidate_active,
                };
                let mut sens_evals = 0u64;
                let sens_tick_block = base_sens_tick_block.wrapping_add(r_idx as u64);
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
                .expect("valid step-3 sleep comparator sensitivity snapshot");
                self.compute_ledger.sensitivity_node_evals = self
                    .compute_ledger
                    .sensitivity_node_evals
                    .saturating_add(sens_evals);
                let mut tick_ancestry = assemble_causal_ancestry_sleep_masked(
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
                .expect("valid step-3 sleep comparator ancestry");

                let mut step3_suspended = vec![true; comp_count];
                let mut pri_vals = vec![0u64; comp_count];
                let mut alt_vals = vec![0u64; comp_count];
                let mut eqz_vals = vec![1u64; comp_count];
                for m in 0..comp_count {
                    if !candidate_active[m] {
                        continue;
                    }
                    let Some(orig_m) = orig_idx_for_curr[m] else {
                        continue;
                    };
                    let has_share = apply_sleep_disagreement_reference_immunity(
                        self.editable.circuit(),
                        &comps_snapshot,
                        m,
                        r5a_primary_at_fault[m],
                        &tick_ancestry.base.port_shares,
                        &mut tick_ancestry.comparator_shares[m],
                    );
                    if has_share {
                        step3_suspended[m] = false;
                        pri_vals[m] = r_frame.pri_vals[orig_m];
                        alt_vals[m] = r_frame.alt_vals[orig_m];
                        eqz_vals[m] = r_frame.eqz_vals[orig_m];
                    } else {
                        tick_ancestry.comparator_shares[m].fill(0.0);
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
                        Some(&step3_suspended),
                    )
                    .expect("valid step-3 sleep comparator observation");
                let mut tick_comp_rewards = comp_obs.rewards;
                for (m, reward) in tick_comp_rewards.iter_mut().enumerate() {
                    if step3_suspended[m] || *reward > 0.0 {
                        *reward = 0.0;
                    }
                }
                if let Some(audit) = self.epistemic_audit.as_mut() {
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
                            suspended: step3_suspended[m],
                            escrow_id: None,
                        })
                        .collect();
                    audit.push(EpistemicAuditEvent::SleepTick {
                        comp_evals: audit_evals,
                    });
                }

                let zero_maint = vec![0.0; n];
                let econ_tick = self
                    .editable
                    .economy_mut()
                    .apply_causal_tick_with_comparators(
                        &zeros_port_rewards,
                        &tick_comp_rewards,
                        comp_obs.agreements,
                        comp_obs.disagreements,
                        &tick_ancestry,
                        &zero_maint,
                    )
                    .expect("valid step-3 sleep causal tick");
                self.cumulative_net_flux += econ_tick.net_flux;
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
                self.try_sleep_three_route_consensus_step(
                    &r_frame.pri_vals,
                    &r_frame.alt_vals,
                    Some(&port_active_in_step3),
                    Some(&orig_idx_for_curr),
                    &mut loop_state,
                );
                if !econ_tick.starved_nodes.is_empty() {
                    self.process_sleep_starvation_excisions(&mut loop_state);
                }
            }
        }

        // End of sleep loopback: R5(b) KT match test (S-B grounded ports) & R5(c) per-comparator escrow release/voiding (S-A & S-B).
        let mut match_failures = 0u64;
        let mut voided_ports = vec![false; num_out];
        let mut sb_kt_match_required_any = false;
        let mut sb_kt_match_passed_any: Option<bool> = None;
        if schedule == SleepSchedule::ConsistencyReplay {
            for p in 0..num_out {
                if !grounded_channels.get(p).copied().unwrap_or(false) {
                    continue;
                }
                sb_kt_match_required_any = true;
                let d_cone_port = port_cone_register_depth(self.editable.circuit(), p as u16);
                let s1 = &free_run_preds[p];
                let s2 = replayed_facts.get(p).map_or(&[][..], Vec::as_slice);
                let port_w = self.editable.circuit().output_width(p as u16);
                let kt_res = two_sample_kt_match_test(s1, s2, d_cone_port, port_w);
                sb_kt_match_passed_any =
                    Some(sb_kt_match_passed_any.unwrap_or(true) && kt_res.passed);
                if !kt_res.passed {
                    voided_ports[p] = true;
                    match_failures += 1;
                    self.sleep_telemetry.sleep_match_failures += 1;
                }
            }
        }
        if matches!(
            schedule,
            SleepSchedule::ConsistencyOnly | SleepSchedule::ConsistencyReplay
        ) {
            let mut total_payout_credits = vec![0.0; self.editable.circuit().node_count()];
            let post_comps = self.editable.economy().comparators();
            for (m, entries) in escrowed_by_comp.iter().enumerate() {
                if entries.is_empty() {
                    continue;
                }
                let tp = post_comps
                    .get(m)
                    .map_or(usize::MAX, |c| usize::from(c.target_port));
                let port_voided = voided_ports.get(tp).copied().unwrap_or(false);
                let comp_refuted = segment_loopback_disagreements[m] > 0;
                if !port_voided && !comp_refuted {
                    for entry in entries {
                        let sum: f64 = entry.node_shares.iter().sum();
                        if sum > 0.0 {
                            let inv = entry.reward / sum;
                            for (dst, &share) in
                                total_payout_credits.iter_mut().zip(&entry.node_shares)
                            {
                                *dst += share * inv;
                            }
                        } else {
                            dropped_escrow_ids.push(entry.id);
                        }
                    }
                } else {
                    for entry in entries {
                        voided_agreement_flux_bits += entry.reward;
                        dropped_escrow_ids.push(entry.id);
                    }
                }
            }
            if total_payout_credits.iter().any(|&c| c > 0.0) {
                let payout_tick = self
                    .editable
                    .economy_mut()
                    .apply_escrowed_comparator_flux(&total_payout_credits)
                    .expect("valid escrowed sleep payout");
                self.cumulative_net_flux += payout_tick.net_flux;
                self.reserve_clipped_count += payout_tick.clipped_nodes as u64;
                self.reserve_clipped_bits += payout_tick.clipped_bits;
            }
        }
        if let Some(audit) = self.epistemic_audit.as_mut() {
            audit.push(EpistemicAuditEvent::SleepSegmentEnd {
                voided_ports: voided_ports.clone(),
                dropped_escrow_ids,
            });
        }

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
