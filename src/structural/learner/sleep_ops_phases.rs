use super::*;

pub(super) struct SleepStep1Output {
    pub(super) init_comp_count: usize,
    pub(super) init_comp_audit_ids: Vec<u64>,
    pub(super) replayed_facts: Vec<Vec<u64>>,
    pub(super) recorded_replay_frames: Vec<RecordedReplayFrame>,
    pub(super) r5a_primary_at_fault: Vec<bool>,
    pub(super) r5a_alt_exonerated: Vec<bool>,
}

pub(super) struct SleepStep3Context<'a> {
    pub(super) pre_sleep_circuit: &'a Circuit,
    pub(super) pre_sleep_compiled: &'a crate::substrate::CompiledCircuit,
    pub(super) num_in: usize,
    pub(super) num_out: usize,
    pub(super) init_comp_audit_ids: &'a [u64],
    pub(super) recorded_replay_frames: &'a [RecordedReplayFrame],
    pub(super) zeros_port_rewards: &'a [f64],
}

pub(super) struct SleepEscrowSettlement {
    pub(super) match_failures: u64,
    pub(super) voided_ports: Vec<bool>,
    pub(super) sb_kt_match_required_any: bool,
    pub(super) sb_kt_match_passed_any: Option<bool>,
}

impl ArkheLearner {
    /// Step 1 — S-B teacher-forced fact-buffer replay (`R5(a)` solvency guard, `I5`, `I6`).
    /// Never touches wake null models, wake scorers, or live wake registers (`I3`, `I6`).
    pub(super) fn run_sleep_step1_fact_replay(
        &mut self,
        schedule: SleepSchedule,
        replay_ticks: u64,
        num_in: usize,
        num_out: usize,
        k_channels: usize,
        grounded_channels: &[bool],
    ) -> SleepStep1Output {
        let mut is_replay_suspended: Vec<bool> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .map(|comp| comparator_is_suspended_for_replay(comp, grounded_channels, schedule))
            .collect();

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

        let r5a_primary_at_fault: Vec<bool> = (0..init_comp_count)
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

        SleepStep1Output {
            init_comp_count,
            init_comp_audit_ids,
            replayed_facts,
            recorded_replay_frames,
            r5a_primary_at_fault,
            r5a_alt_exonerated,
        }
    }

    /// Step 3 — DR #50 Addendum (1c): Retroactive Replay Disagreement Debit on Loopback-Refuted Comparators.
    pub(super) fn run_sleep_step3_retroactive_debit(
        &mut self,
        ctx: &SleepStep3Context<'_>,
        loop_state: &mut SleepLoopState<'_>,
    ) {
        let schedule = loop_state.schedule;
        let has_step3_candidates = schedule == SleepSchedule::ConsistencyReplay
            && !ctx.recorded_replay_frames.is_empty()
            && self
                .editable
                .economy()
                .comparators()
                .iter()
                .enumerate()
                .any(|(m, comp)| {
                    (!loop_state.is_suspended[m]
                        && loop_state.segment_loopback_disagreements[m] > 0)
                        || (!comparator_is_suspended_for_sleep(
                            self.editable.circuit(),
                            comp,
                            loop_state.grounded_channels,
                            schedule,
                        ) && loop_state.r5a_primary_at_fault[m])
                });
        if !has_step3_candidates {
            return;
        }

        let mut cached_reg_map_epoch: Option<u64> = None;
        let mut cached_reg_map: Vec<Option<usize>> = Vec::new();
        let mut step_in = vec![0u64; ctx.num_in];
        let mut step_pred = vec![0u64; ctx.num_out];
        let base_sens_tick_block = self.compute_ledger.total_substrate_ticks();

        for (r_idx, r_frame) in ctx.recorded_replay_frames.iter().enumerate() {
            let comps_snapshot = self.editable.economy().comparators().to_vec();
            let comp_count = comps_snapshot.len();
            if comp_count == 0 {
                break;
            }
            let orig_idx_for_curr: Vec<Option<usize>> = (0..comp_count)
                .map(|m| {
                    let cid = self.comp_audit_ids.get(m).copied()?;
                    ctx.init_comp_audit_ids.iter().position(|&id| id == cid)
                })
                .collect();

            let mut candidate_active = vec![false; comp_count];
            let mut any_eligible = false;
            let mut port_active_in_step3 = vec![false; ctx.num_out];
            for m in 0..comp_count {
                let eligible = (!loop_state.is_suspended[m]
                    && loop_state.segment_loopback_disagreements[m] > 0)
                    || (!comparator_is_suspended_for_sleep(
                        self.editable.circuit(),
                        &comps_snapshot[m],
                        loop_state.grounded_channels,
                        schedule,
                    ) && loop_state.r5a_primary_at_fault[m]);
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
                let fault_frame = if loop_state.r5a_primary_at_fault[m] {
                    alt_v == fact_v && pri_v != fact_v
                } else {
                    pri_v == fact_v && alt_v != fact_v
                };
                if fault_frame {
                    candidate_active[m] = true;
                    if tp < ctx.num_out {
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

            let regs_restored = if !*loop_state.sleep_edited {
                self.editable
                    .restore_registers_preserving_epoch(&r_frame.pre_regs)
                    .is_ok()
            } else {
                let cur_ep = self.editable.structure_epoch();
                if cached_reg_map_epoch != Some(cur_ep) {
                    cached_reg_map = register_mapping(
                        ctx.pre_sleep_circuit,
                        self.editable.circuit(),
                        ctx.pre_sleep_compiled,
                        self.editable.compiled(),
                        loop_state.composed_old_to_new,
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
            let copy_len = ctx.num_in.min(r_frame.input_buf.len());
            step_in[..copy_len].copy_from_slice(&r_frame.input_buf[..copy_len]);
            self.compute_ledger.candidate_replay_node_evals = self
                .compute_ledger
                .candidate_replay_node_evals
                .saturating_add(step_nodes);
            let _ = self.editable.step(&step_in, &mut step_pred);

            let node_outs = node_output_values(self.editable.circuit(), self.editable.state());
            let _ = self.editable.economy_mut().record_activity(&node_outs);

            let n = self.editable.circuit().node_count();
            let mut include_outputs = vec![false; ctx.num_out];
            for (m, comp) in comps_snapshot.iter().enumerate() {
                if candidate_active[m] && loop_state.r5a_primary_at_fault[m] {
                    let tp = usize::from(comp.target_port);
                    if tp < ctx.num_out {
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
                    loop_state.r5a_primary_at_fault[m],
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
                    ctx.zeros_port_rewards,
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

            self.try_sleep_three_route_consensus_step(
                &r_frame.pri_vals,
                &r_frame.alt_vals,
                Some(&port_active_in_step3),
                Some(&orig_idx_for_curr),
                loop_state,
            );
            if !econ_tick.starved_nodes.is_empty() {
                self.process_sleep_starvation_excisions(loop_state);
            }
        }
    }

    /// End of sleep loopback: `R5(b)` KT match test (S-B grounded ports) & `R5(c)` per-comparator
    /// escrow release/voiding (S-A & S-B).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn settle_sleep_kt_match_and_escrow(
        &mut self,
        schedule: SleepSchedule,
        num_out: usize,
        grounded_channels: &[bool],
        free_run_preds: &[Vec<u64>],
        replayed_facts: &[Vec<u64>],
        escrowed_by_comp: &[Vec<EscrowedSleepAgreement>],
        segment_loopback_disagreements: &[u64],
        mut dropped_escrow_ids: Vec<u64>,
        voided_agreement_flux_bits: &mut f64,
    ) -> SleepEscrowSettlement {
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
                        *voided_agreement_flux_bits += entry.reward;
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

        SleepEscrowSettlement {
            match_failures,
            voided_ports,
            sb_kt_match_required_any,
            sb_kt_match_passed_any,
        }
    }
}
