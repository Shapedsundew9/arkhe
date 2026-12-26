use super::*;

impl ArkheLearner {
    /// Computes a deterministic fingerprint of the wake-fact buffer and active `MacroNode::Call`
    /// multiset so sleep consolidation memoization invalidates whenever buffered facts or call
    /// sites change even at saturated buffer capacity and constant `structure_epoch` (`UMQ-1`).
    fn sleep_consolidation_input_signature(&self) -> u64 {
        let mut sig = 14695981039346656037u64;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(1099511628211u64);
        };
        mix(&mut sig, self.fact_buffer.content_version());
        mix(&mut sig, self.fact_buffer.len() as u64);
        if let Some(rt) = self.editable.active_palette_runtime() {
            let counts = rt.active_call_counts();
            mix(&mut sig, counts.len() as u64);
            for (macro_id, count) in counts.into_iter().enumerate() {
                if count > 0 {
                    mix(&mut sig, (macro_id as u64).wrapping_add(1));
                    mix(&mut sig, count as u64);
                }
            }
        }
        // The promotion gate reads these; without an entry nothing is mixed in.
        for port in 0..self.editable.circuit().num_outputs() {
            if let Some((pending, stored, evicted)) = self.port_counterexamples(port) {
                mix(&mut sig, u64::from(port));
                mix(&mut sig, u64::from(pending));
                mix(&mut sig, stored);
                mix(&mut sig, evicted);
            }
        }
        sig
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_sleep_consolidation(
        &mut self,
        schedule: SleepSchedule,
        comp_audit_eval_counts: &std::collections::BTreeMap<u64, (u64, u64)>,
        segment_loopback_disagreements: &[u64],
        voided_ports: &[bool],
        sb_kt_match_required_any: bool,
        sb_kt_match_passed_any: Option<bool>,
        free_run_preds: &[Vec<u64>],
        composed_old_to_new: &mut [Option<NodeId>],
    ) {
        let _clock =
            crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Egraph);
        if self.growth_config.palette_transfer_enabled
            && matches!(
                schedule,
                SleepSchedule::ConsistencyOnly | SleepSchedule::ConsistencyReplay
            )
        {
            let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
            self.editable.set_current_tick(now_tick);
            self.editable.record_axiom_usage(now_tick);
            let w_obs = self.obs_horizon() as u64;
            let (retired, _) = self.retire_unused_axioms(w_obs);
            if retired > 0 {
                self.ledger.last_committed_code_bits = self
                    .editable
                    .active_code_bits_with_tax(self.economy_config.split_code_tax);
            }
            self.m4c_telemetry.max_reuse_depth = self
                .m4c_telemetry
                .max_reuse_depth
                .max(self.editable.axiom_library().max_reuse_depth());
        }

        // Opt-in M4b Phase 2 Charter §4.3 macro exploration & verified transactional promotion.
        if self.growth_config.consolidation_enabled
            && matches!(
                schedule,
                SleepSchedule::ConsistencyOnly | SleepSchedule::ConsistencyReplay
            )
        {
            self.sync_comp_audit_ids();
            let comp_count = self.editable.economy().comparators().len();
            let comp_active_ticks: Vec<u64> = (0..comp_count)
                .map(|m| {
                    self.comp_audit_ids
                        .get(m)
                        .and_then(|cid| comp_audit_eval_counts.get(cid))
                        .map_or(0, |&(act, _)| act)
                })
                .collect();
            let comp_susp_ticks: Vec<u64> = (0..comp_count)
                .map(|m| {
                    self.comp_audit_ids
                        .get(m)
                        .and_then(|cid| comp_audit_eval_counts.get(cid))
                        .map_or(1, |&(_, susp)| susp)
                })
                .collect();
            let mut comp_elig_sig = 14695981039346656037u64;
            for (m, comp) in self.editable.economy().comparators().iter().enumerate() {
                let tp = usize::from(comp.target_port);
                let voided = voided_ports.get(tp).copied().unwrap_or(false);
                let susp_flag = comp_susp_ticks.get(m).copied().unwrap_or(1) > 0;
                let act_flag = comp_active_ticks.get(m).copied().unwrap_or(0) > 0;
                let dis_flag = segment_loopback_disagreements.get(m).copied().unwrap_or(0) > 0;
                let bits = (u64::from(voided))
                    | (u64::from(susp_flag) << 1)
                    | (u64::from(act_flag) << 2)
                    | (u64::from(dis_flag) << 3);
                comp_elig_sig ^= (m as u64).wrapping_mul(17) ^ bits;
                comp_elig_sig = comp_elig_sig.wrapping_mul(1099511628211u64);
            }
            let grounded_ports: Vec<bool> = if self.growth_config.palette_transfer_enabled {
                let num_out = usize::from(self.editable.circuit().num_outputs());
                (0..num_out)
                    .map(|p| {
                        self.channel_is_grounded(p)
                            && !voided_ports.get(p).copied().unwrap_or(false)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            if self.growth_config.palette_transfer_enabled {
                for (p, &g) in grounded_ports.iter().enumerate() {
                    let v = voided_ports.get(p).copied().unwrap_or(false);
                    let bits = u64::from(g) | (u64::from(v) << 1);
                    comp_elig_sig ^= ((p as u64) + 1).wrapping_mul(31) ^ bits;
                    comp_elig_sig = comp_elig_sig.wrapping_mul(1099511628211u64);
                }
                comp_elig_sig ^= self.editable.axiom_library().len() as u64;
                comp_elig_sig = comp_elig_sig.wrapping_mul(1099511628211u64);
            }
            comp_elig_sig ^= self.sleep_consolidation_input_signature();
            let consolidation_key = (
                self.editable.structure_epoch(),
                comp_count,
                self.editable
                    .active_palette()
                    .map_or(0, |p| p.palette.len()),
                self.consolidation_telemetry.promotions_committed,
                comp_elig_sig,
            );
            if self.last_completed_consolidation_key != Some(consolidation_key) {
                let promotion_tick = if self.growth_config.palette_transfer_enabled {
                    self.compute_ledger.total_substrate_ticks().max(self.tick)
                } else {
                    self.tick
                };
                let label = format!("tick={promotion_tick}");
                let (replay_cone_frames, replay_law_node_frames) =
                    self.actions.as_ref().map_or((0, 0), |s| {
                        s.replay_reserve(self.editable.economy().comparators())
                    });
                let ctx = PromotionSegmentContext {
                    provenance_label: &label,
                    promotion_tick,
                    segment_loopback_disagreements,
                    comp_active_eval_ticks: &comp_active_ticks,
                    comp_suspended_ticks: &comp_susp_ticks,
                    voided_ports,
                    sb_kt_match_required_any,
                    sb_kt_match_passed_any,
                    free_run_preds,
                    fact_buffer: &self.fact_buffer,
                    reward_mode: self.economy_config.reward_mode,
                    split_code_tax: self.economy_config.split_code_tax,
                    explorer_config: self.growth_config.explorer_config,
                    palette_transfer_enabled: self.growth_config.palette_transfer_enabled,
                    grounded_ports,
                    replay_cone_frames,
                    replay_law_node_frames,
                };
                let pre_g1 = self
                    .consolidation_telemetry
                    .promotions_rejected_gate1_loopback;
                let pre_g2 = self
                    .consolidation_telemetry
                    .promotions_rejected_gate2_fact_stats;
                let pre_unk = self
                    .consolidation_telemetry
                    .promotions_rejected_proof_unknown;
                let pre_exp_unk = self.consolidation_telemetry.explorer.proof_unknown_count;
                let pre_cb_ex = self.consolidation_telemetry.consolidation_budget_exhausted;
                let pre_promo = self.consolidation_telemetry.promotions_committed;
                let remaining_consolidation_budget = self.remaining_candidate_node_eval_budget();
                let min_gate3_replay_cost = (self.fact_buffer.len() as u64)
                    .saturating_mul(self.editable.circuit().node_count().max(1) as u64)
                    .saturating_mul(2);
                let rem_ticks_for_backoff = self
                    .episode_node_eval_envelope
                    .and_then(|(_, end_o)| end_o)
                    .map_or(u64::MAX, |end| {
                        end.saturating_sub(self.compute_ledger.total_substrate_ticks())
                    });
                let deferred_on_backoff = matches!(
                    (remaining_consolidation_budget, self.last_exhausted_consolidation_budget),
                    (Some(rem), Some(b))
                        if b.key == consolidation_key
                            && rem
                                < b.min_fixed
                                    .saturating_add(
                                        rem_ticks_for_backoff.saturating_mul(b.per_tick_delta),
                                    )
                                    .saturating_add(b.extra_r3)
                );
                if !deferred_on_backoff {
                    self.consolidation_telemetry.explorer.budget_exhausted = false;
                    let mut post_edit_shortfall: Option<(u64, u64, u64)> = None;
                    let (mut promo_opt, consol_evals_used) =
                        crate::structural::promotion::evaluate_charter_43_promotion_with_hierarchy_budgeted(
                            &self.editable,
                            &ctx,
                            &mut self.consolidation_telemetry,
                            remaining_consolidation_budget,
                        );
                    if !self.growth_config.palette_transfer_enabled
                        && let Some(promo) = &mut promo_opt
                    {
                        promo.hierarchical_body = None;
                    }
                    if let Some(eval_promo) = promo_opt {
                        let crate::structural::promotion::EvaluatedPromotion {
                            archive,
                            old_to_new_nodes: promo_old_to_new,
                            post_promo_regs,
                            hierarchical_body,
                            new_calls,
                        } = eval_promo;
                        let post_targets: Vec<ComparatorTarget> = archive
                            .comparator_sites_after
                            .iter()
                            .map(|&(sub_node, eqz_node, _)| ComparatorTarget { sub_node, eqz_node })
                            .collect();
                        if !self
                            .admits_promotion(&archive.expanded_after_circuit, &promo_old_to_new)
                        {
                            self.consolidation_telemetry.promotions_committed = self
                                .consolidation_telemetry
                                .promotions_committed
                                .saturating_sub(1);
                        } else if !self.can_afford_circuit_edit(
                            0,
                            &archive.expanded_after_circuit,
                            &post_targets,
                            0,
                        ) {
                            self.consolidation_telemetry.promotion_apply_budget_rejected += 1;
                            let post_c_res = archive.expanded_after_circuit.compile();
                            let (per_tick_delta, extra_r3) = if let Ok(post_c) = post_c_res {
                                let pre_rate = (self.editable.circuit().node_count() as u64)
                                    .saturating_add(
                                        self.current_wake_sensitivity_evals()
                                            .max(self.last_wake_sens_evals),
                                    );
                                let post_rate = (archive.expanded_after_circuit.node_count()
                                    as u64)
                                    .saturating_add(exact_wake_sensitivity_node_evals(
                                        &archive.expanded_after_circuit,
                                        &post_c,
                                        self.sample_count,
                                        &post_targets,
                                    ));
                                let pre_r3 = self.max_remaining_r3_warmup_evals(
                                    self.editable.circuit(),
                                    self.editable.compiled(),
                                    rem_ticks_for_backoff,
                                );
                                let post_r3 = self.max_remaining_r3_warmup_evals(
                                    &archive.expanded_after_circuit,
                                    &post_c,
                                    rem_ticks_for_backoff,
                                );
                                (
                                    post_rate.saturating_sub(pre_rate),
                                    post_r3.saturating_sub(pre_r3),
                                )
                            } else {
                                (0, u64::MAX / 2)
                            };
                            post_edit_shortfall =
                                Some((consol_evals_used, per_tick_delta, extra_r3));
                            self.consolidation_telemetry.promotions_committed = self
                                .consolidation_telemetry
                                .promotions_committed
                                .saturating_sub(1);
                            self.consolidation_telemetry.consolidation_budget_exhausted = self
                                .consolidation_telemetry
                                .consolidation_budget_exhausted
                                .saturating_add(1);
                        } else {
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
                            let pre_node_debts = self.ledger.node_debts.clone();
                            let pre_debt_paid = self.ledger.debt_paid.clone();
                            let committed_ok = if let Some(ref hb) = hierarchical_body {
                                self.editable
                                    .apply_hierarchical_macro_promotion(
                                        archive.promoted_palette_circuit.clone(),
                                        &archive.macro_def,
                                        hb,
                                        &promo_old_to_new,
                                        &post_promo_regs,
                                    )
                                    .is_ok()
                            } else {
                                self.editable
                                    .apply_macro_promotion(
                                        archive.promoted_palette_circuit.clone(),
                                        &promo_old_to_new,
                                        &post_promo_regs,
                                    )
                                    .is_ok()
                            };
                            if committed_ok {
                                if hierarchical_body.is_some() {
                                    self.m4c_telemetry.level2_promotions_committed = self
                                        .m4c_telemetry
                                        .level2_promotions_committed
                                        .saturating_add(1);
                                }
                                // A promoted call holds the energy of the nodes it replaces, in
                                // equal parts; set before the delta, so pruned and endowed cancel.
                                for call in &new_calls {
                                    let energy: f64 =
                                        call.replaced.iter().map(|n| pre_energies[n.index()]).sum();
                                    let share = energy / call.members.len() as f64;
                                    let nodes = self.editable.economy_mut().nodes_mut();
                                    for member in &call.members {
                                        nodes[member.index()].energy = share;
                                    }
                                }
                                self.record_structure_energy_delta(
                                    &pre_energies,
                                    &promo_old_to_new,
                                );
                                self.remap_comp_audit_ids(&pre_sub_nodes, &promo_old_to_new);
                                for win in &mut self.comparator_windows {
                                    if let Some(Some(new_sub)) =
                                        promo_old_to_new.get(win.sub_node.index()).copied()
                                    {
                                        win.sub_node = new_sub;
                                    }
                                }
                                let post_n = self.editable.circuit().node_count();
                                let mut next_debts = vec![0.0; post_n];
                                let mut next_paid = vec![true; post_n];
                                for (old_i, mapped) in promo_old_to_new.iter().enumerate() {
                                    if let Some(new_id) = mapped {
                                        if let Some(&d) = pre_node_debts.get(old_i) {
                                            next_debts[new_id.index()] = d;
                                        }
                                        if let Some(&p) = pre_debt_paid.get(old_i) {
                                            next_paid[new_id.index()] = p;
                                        }
                                    }
                                }
                                // A promoted call owes its exact share of `L(circuit | palette)`,
                                // recorded as paid: a promotion shortens the code.
                                let code_shares = self
                                    .editable
                                    .call_code_shares(self.economy_config.split_code_tax);
                                for (members, bits) in code_shares {
                                    if !new_calls.iter().any(|call| call.members == members) {
                                        continue;
                                    }
                                    for member in &members {
                                        let debt = bits / members.len() as f64;
                                        next_debts[member.index()] = debt;
                                        if let Some(node) =
                                            self.editable.economy_mut().node_mut(member.index())
                                        {
                                            node.description_debt = debt;
                                            node.debt_paid = true;
                                        }
                                    }
                                }
                                self.ledger.node_debts = next_debts;
                                self.ledger.debt_paid = next_paid;
                                self.ledger.last_committed_code_bits = self
                                    .editable
                                    .active_code_bits_with_tax(self.economy_config.split_code_tax);
                                compose_old_to_new(composed_old_to_new, &promo_old_to_new);
                                self.promotion_archives.push(archive);
                                self.last_completed_consolidation_key = None;
                                self.last_exhausted_consolidation_budget = None;
                            } else {
                                self.consolidation_telemetry.promotion_apply_failed += 1;
                                self.consolidation_telemetry.promotions_committed = self
                                    .consolidation_telemetry
                                    .promotions_committed
                                    .saturating_sub(1);
                            }
                        }
                    }
                    if self.growth_config.palette_transfer_enabled {
                        self.m4c_telemetry.cones_rejected_markov_blanket = self
                            .consolidation_telemetry
                            .cones_rejected_markov_blanket
                            .max(
                                self.consolidation_telemetry
                                    .explorer
                                    .cones_rejected_markov_blanket,
                            );
                        self.m4c_telemetry.max_reuse_depth = self
                            .m4c_telemetry
                            .max_reuse_depth
                            .max(self.editable.axiom_library().max_reuse_depth());
                    }
                    let post = &self.consolidation_telemetry;
                    if post.promotions_committed == pre_promo {
                        if let Some((used_evals, per_tick_delta, extra_r3)) = post_edit_shortfall {
                            self.last_exhausted_consolidation_budget =
                                Some(ExhaustedConsolidationBackoff {
                                    key: consolidation_key,
                                    min_fixed: used_evals,
                                    per_tick_delta,
                                    extra_r3,
                                });
                        } else if let Some(cap_tried) = remaining_consolidation_budget
                            && (post.consolidation_budget_exhausted > pre_cb_ex
                                || post.explorer.budget_exhausted
                                || post.explorer.stopped_for_downstream_reserve)
                        {
                            self.last_exhausted_consolidation_budget =
                                Some(ExhaustedConsolidationBackoff {
                                    key: consolidation_key,
                                    min_fixed: cap_tried
                                        .saturating_mul(2)
                                        .max(min_gate3_replay_cost),
                                    per_tick_delta: 0,
                                    extra_r3: 0,
                                });
                        } else if !post.explorer.budget_exhausted
                            && !post.explorer.stopped_for_downstream_reserve
                            && post.consolidation_budget_exhausted == pre_cb_ex
                            && post.promotions_rejected_gate1_loopback == pre_g1
                            && post.promotions_rejected_gate2_fact_stats == pre_g2
                            && post.promotions_rejected_proof_unknown == pre_unk
                            && post.explorer.proof_unknown_count == pre_exp_unk
                        {
                            self.last_completed_consolidation_key = Some(consolidation_key);
                        }
                    }
                }
            }
        }
    }
}
