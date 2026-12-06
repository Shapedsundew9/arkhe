use super::*;

impl ArkheLearner {
    /// Records one budget refusal into `sprout_budget_exhausted` and its per-source counter.
    pub(super) fn record_budget_exhausted(&mut self, source: BudgetExhaustionSource) {
        let mut tel = SproutTelemetry::default();
        tel.record_budget_exhausted(source);
        self.absorb_budget_exhausted(&tel);
    }

    /// Adds a growth telemetry's budget-exhaustion total and per-source split.
    pub(super) fn absorb_budget_exhausted(&mut self, tel: &SproutTelemetry) {
        self.sprout_budget_exhausted += tel.sprout_budget_exhausted;
        self.replay_budget_exhausted += tel.replay_budget_exhausted;
        self.eval_cap_exhausted += tel.eval_cap_exhausted;
        self.episode_envelope_exhausted += tel.episode_envelope_exhausted;
        self.surgery_cap_exhausted += tel.surgery_cap_exhausted;
        debug_assert_eq!(
            self.sprout_budget_exhausted,
            self.replay_budget_exhausted
                + self.eval_cap_exhausted
                + self.episode_envelope_exhausted
                + self.surgery_cap_exhausted
        );
    }

    pub(super) fn max_remaining_r3_warmup_evals(
        &self,
        circuit: &Circuit,
        compiled: &crate::substrate::CompiledCircuit,
        rem_ticks: u64,
    ) -> u64 {
        if matches!(self.growth_config.sleep_schedule, SleepSchedule::None) || rem_ticks == 0 {
            return 0;
        }
        let (w_wake, w_sleep) = crate::structural::sleep::derived_wake_sleep_windows(
            &self.economy_config,
            &self.growth_config,
        );
        let period = w_wake.saturating_add(w_sleep).max(1);
        let max_segs = 1u64.saturating_add(rem_ticks / period);
        let max_steps = (compiled.total_registers() as u64).saturating_add(1);
        max_segs
            .saturating_mul(max_steps)
            .saturating_mul(circuit.node_count() as u64)
    }

    pub(super) fn current_wake_sensitivity_evals(&self) -> u64 {
        let targets = self.editable.comparator_targets();
        exact_wake_sensitivity_node_evals(
            self.editable.circuit(),
            self.editable.compiled(),
            self.sample_count,
            &targets,
        )
    }

    pub(super) fn can_afford_extra_node_evals(&self, extra_evals: u64) -> bool {
        let Some((cap, end_tick_opt)) = self.episode_node_eval_envelope else {
            return true;
        };
        let curr_nodes = self.editable.circuit().node_count() as u64;
        let sens_per_tick = self
            .current_wake_sensitivity_evals()
            .max(self.last_wake_sens_evals);
        let rem_ticks = end_tick_opt.map_or(0, |end| {
            end.saturating_sub(self.compute_ledger.total_substrate_ticks())
        });
        let reserved = rem_ticks
            .saturating_mul(curr_nodes.saturating_add(sens_per_tick))
            .saturating_add(self.max_remaining_r3_warmup_evals(
                self.editable.circuit(),
                self.editable.compiled(),
                rem_ticks,
            ));
        self.raw_total_node_evals()
            .saturating_add(extra_evals)
            .saturating_add(reserved)
            <= cap
    }

    pub(super) fn remaining_candidate_node_eval_budget(&self) -> Option<u64> {
        let (cap, end_tick_opt) = self.episode_node_eval_envelope?;
        let curr_nodes = self.editable.circuit().node_count() as u64;
        let sens_per_tick = self
            .current_wake_sensitivity_evals()
            .max(self.last_wake_sens_evals);
        let rem_ticks = end_tick_opt.map_or(0, |end| {
            end.saturating_sub(self.compute_ledger.total_substrate_ticks())
        });
        let reserved_live_and_sens = rem_ticks
            .saturating_mul(curr_nodes.saturating_add(sens_per_tick))
            .saturating_add(self.max_remaining_r3_warmup_evals(
                self.editable.circuit(),
                self.editable.compiled(),
                rem_ticks,
            ));
        let spent = self.raw_total_node_evals();
        Some(cap.saturating_sub(spent.saturating_add(reserved_live_and_sens)))
    }

    pub(super) fn can_afford_circuit_edit(
        &self,
        pending_evals: u64,
        post_circuit: &Circuit,
        post_targets: &[ComparatorTarget],
        extra_edit_evals: u64,
    ) -> bool {
        let Some((cap, end_tick_opt)) = self.episode_node_eval_envelope else {
            return true;
        };
        let Ok(post_compiled) = post_circuit.compile() else {
            return false;
        };
        let post_nodes = post_circuit.node_count() as u64;
        let post_sens = exact_wake_sensitivity_node_evals(
            post_circuit,
            &post_compiled,
            self.sample_count,
            post_targets,
        );
        let rem_ticks = end_tick_opt.map_or(0, |end| {
            end.saturating_sub(self.compute_ledger.total_substrate_ticks())
        });
        let reserved = rem_ticks
            .saturating_mul(post_nodes.saturating_add(post_sens))
            .saturating_add(self.max_remaining_r3_warmup_evals(
                post_circuit,
                &post_compiled,
                rem_ticks,
            ));
        let total = self
            .raw_total_node_evals()
            .saturating_add(pending_evals)
            .saturating_add(extra_edit_evals)
            .saturating_add(reserved);
        total <= cap
    }

    pub(super) fn try_commit_handoff_within_envelope(
        &mut self,
        comp_idx: usize,
        pending_evals: u64,
    ) -> bool {
        if self.episode_node_eval_envelope.is_some()
            && let Some(comp) = self.editable.economy().comparators().get(comp_idx).cloned()
        {
            let target_port = comp.target_port;
            let target_port_subs: Vec<NodeId> = self
                .editable
                .economy()
                .comparators()
                .iter()
                .filter(|c| c.target_port == target_port)
                .map(|c| c.sub_node)
                .collect();
            let mut swapped = self.editable.circuit().clone();
            if !swap_comparator_driver(&mut swapped, target_port, comp.sub_node, &target_port_subs)
            {
                return false;
            }
            let targets = self.editable.comparator_targets();
            if !self.can_afford_circuit_edit(pending_evals, &swapped, &targets, 0) {
                self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
                let port_idx = usize::from(comp.target_port);
                if let Some(state) = self.port_states.get_mut(port_idx) {
                    state
                        .growth_telemetry
                        .record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
                }
                return false;
            }
        }
        self.perform_comparator_handoff(comp_idx)
    }

    pub(super) fn try_commit_sprout_within_envelope(
        &mut self,
        port_idx: usize,
        prop: ScoredSproutProposal,
        pending_evals: u64,
    ) -> bool {
        let targets = self.editable.comparator_targets();
        if !self.can_afford_circuit_edit(pending_evals, &prop.circuit, &targets, 0) {
            self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            self.port_states[port_idx]
                .growth_telemetry
                .record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            return false;
        }
        self.commit_sprout(port_idx, prop)
    }

    pub(super) fn try_commit_ring_within_envelope(
        &mut self,
        port_idx: usize,
        ring_prop: AutonomousRingProposal,
        pending_evals: u64,
    ) -> bool {
        let post_targets: Vec<ComparatorTarget> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .filter_map(|comp| {
                let sub_node = ring_prop
                    .old_to_new
                    .get(comp.sub_node.index())
                    .copied()
                    .flatten()?;
                let eqz_node = ring_prop
                    .old_to_new
                    .get(comp.eqz_node.index())
                    .copied()
                    .flatten()?;
                Some(ComparatorTarget { sub_node, eqz_node })
            })
            .collect();
        if !self.can_afford_circuit_edit(
            pending_evals,
            &ring_prop.candidate_circuit,
            &post_targets,
            0,
        ) {
            self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            self.port_states[port_idx]
                .growth_telemetry
                .record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            return false;
        }
        self.commit_ring_proposal(ring_prop)
    }

    pub(super) fn try_commit_redundancy_within_envelope(
        &mut self,
        port_idx: usize,
        proposal: RedundancySproutProposal,
        pending_evals: u64,
    ) -> bool {
        let mut post_targets: Vec<ComparatorTarget> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .filter_map(|comp| {
                let sub_node = proposal
                    .old_to_new
                    .get(comp.sub_node.index())
                    .copied()
                    .flatten()?;
                let eqz_node = proposal
                    .old_to_new
                    .get(comp.eqz_node.index())
                    .copied()
                    .flatten()?;
                Some(ComparatorTarget { sub_node, eqz_node })
            })
            .collect();
        post_targets.push(ComparatorTarget {
            sub_node: proposal.sub_node,
            eqz_node: proposal.eqz_node,
        });
        let priming_steps = self
            .obs_window
            .len()
            .min(2 * self.growth_config.diagnostic_window) as u64;
        let est_priming_evals = priming_steps.saturating_mul(proposal.circuit.node_count() as u64);
        if !self.can_afford_circuit_edit(
            pending_evals,
            &proposal.circuit,
            &post_targets,
            est_priming_evals,
        ) {
            self.record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            self.port_states[port_idx]
                .growth_telemetry
                .record_budget_exhausted(BudgetExhaustionSource::EpisodeEnvelope);
            return false;
        }
        self.commit_redundancy_sprout(port_idx, proposal)
    }

    /// Applies an external structural edit (`M3-E3`) preserving surviving register states and node
    /// economies via `old_to_new`, billing injected nodes according to `mode`.
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if `old_to_new` or `injected` are malformed or
    /// `edited` fails substrate invariant compilation.
    pub fn apply_external_edit(
        &mut self,
        edited: Circuit,
        old_to_new: &[Option<NodeId>],
        injected: &[NodeId],
        mode: InjectionMode,
    ) -> Result<(), GrowthError> {
        let n_post = edited.node_count();
        let mut is_surviving = vec![false; n_post];
        for mapped in old_to_new.iter().flatten() {
            let idx = mapped.index();
            if idx >= n_post || is_surviving[idx] {
                return Err(GrowthError::InvalidConfig);
            }
            is_surviving[idx] = true;
        }
        for &inj in injected {
            let idx = inj.index();
            if idx >= n_post || is_surviving[idx] {
                return Err(GrowthError::InvalidConfig);
            }
        }

        let split_tax = self.economy_config.split_code_tax;
        let pre_circuit = self.editable.circuit().clone();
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
        let l_pre = circuit_code_bits_with_tax(&pre_circuit, 0, split_tax);
        let prev_debts = self.ledger.node_debts.clone();
        let prev_paid = self.ledger.debt_paid.clone();

        self.editable
            .recompile_preserving_state(edited, old_to_new)
            .map_err(|_| GrowthError::InvalidConfig)?;

        let l_post = circuit_code_bits_with_tax(self.editable.circuit(), 0, split_tax);
        let post_circuit = self.editable.circuit().clone();

        match mode {
            InjectionMode::Established => {
                let mut next_debts = vec![0.0; n_post];
                let mut next_paid = vec![true; n_post];
                for (old_idx, new_opt) in old_to_new.iter().enumerate() {
                    if let Some(new_id) = new_opt {
                        let idx = new_id.index();
                        if old_idx < prev_debts.len() {
                            next_debts[idx] = prev_debts[old_idx];
                            next_paid[idx] = prev_paid[old_idx];
                        }
                    }
                }
                self.ledger.node_debts = next_debts;
                self.ledger.debt_paid = next_paid;
                self.ledger.last_committed_code_bits = l_post;

                let initial_energy = self.economy_config.initial_energy;
                let econ_nodes = self.editable.economy_mut().nodes_mut();
                for (idx, node_econ) in econ_nodes.iter_mut().enumerate() {
                    if !is_surviving[idx] {
                        node_econ.juvenile_ticks = 0;
                        node_econ.debt_paid = true;
                        node_econ.description_debt = 0.0;
                        node_econ.energy = initial_energy;
                    }
                }
                for &inj in injected {
                    let idx = inj.index();
                    self.ledger.debt_paid[idx] = true;
                    if let Some(node_econ) = econ_nodes.get_mut(idx) {
                        node_econ.juvenile_ticks = 0;
                        node_econ.debt_paid = true;
                        node_econ.energy = initial_energy;
                    }
                }
                self.exogenous_injection_bits += l_post - l_pre;
            }
            InjectionMode::Juvenile => {
                self.ledger.last_committed_code_bits = l_pre;
                self.ledger.on_sprout(&post_circuit, split_tax, old_to_new);

                let max_depth = (0..n_post)
                    .filter(|&i| !is_surviving[i])
                    .map(|i| {
                        injected_subgraph_register_depth(
                            &post_circuit,
                            &is_surviving,
                            NodeId(u32::try_from(i).expect("fits in u32")),
                        )
                    })
                    .max()
                    .unwrap_or(0);
                let max_juv = u32::try_from(
                    observation_horizon(&self.economy_config, &self.growth_config)
                        .saturating_mul(2),
                )
                .unwrap_or(u32::MAX);
                let eff_juv =
                    effective_juvenile_ticks(max_depth, &self.economy_config, &self.growth_config)
                        .min(max_juv);
                let initial_energy = self.economy_config.initial_energy;
                let econ_nodes = self.editable.economy_mut().nodes_mut();
                for (idx, node_econ) in econ_nodes.iter_mut().enumerate() {
                    if idx < self.ledger.node_debts.len() {
                        node_econ.description_debt = self.ledger.node_debts[idx];
                        node_econ.debt_paid = self.ledger.debt_paid[idx];
                    }
                    if !is_surviving[idx] {
                        node_econ.juvenile_ticks = eff_juv;
                        node_econ.debt_paid = false;
                        node_econ.energy = initial_energy;
                        if idx < self.ledger.debt_paid.len() {
                            self.ledger.debt_paid[idx] = false;
                        }
                    }
                }
            }
        }
        self.record_structure_energy_delta(&pre_energies, old_to_new);
        self.remap_comp_audit_ids(&pre_sub_nodes, old_to_new);

        // In TicksPerHop, pre-settle newly injected Delay-free constant subgraphs (e.g. ConstLoop(1/3)).
        if post_circuit.wire_delay() == WireDelayMode::TicksPerHop {
            let mut probe_evals = 0u64;
            settle_injected_tph_constant_subgraphs(
                &mut self.editable,
                &is_surviving,
                &mut probe_evals,
            );
            self.compute_ledger.candidate_replay_node_evals = self
                .compute_ledger
                .candidate_replay_node_evals
                .saturating_add(probe_evals);
        }

        for q in 0..self.port_states.len() {
            if self.is_port_driven(q as u16) {
                self.port_states[q].stage2_exhausted = true;
                self.port_states[q].stage3_exhausted = true;
            }
            self.port_states[q].diagnostic_buffer.clear();
            self.port_states[q].ticks_since_last_check = 0;
        }
        self.apply_node_remap_to_windows(old_to_new);
        self.injected_detour_nodes.extend(injected.iter().copied());
        for win in &mut self.comparator_windows {
            win.clear();
        }
        Ok(())
    }

    /// Applies an external structural edit (`M3-E3`) via [`Self::apply_external_edit`], optionally
    /// installs explicit `post_registers`, and registers an injected comparator
    /// `(sub_node, eqz_node)` targeting `target_port` along with its wake disagreement window and
    /// epistemic audit registration.
    ///
    /// # Errors
    ///
    /// Returns [`GrowthError::InvalidConfig`] if `sub_node`/`eqz_node`/`target_port` are invalid,
    /// collide with surviving comparators, `post_registers` mismatches, or `apply_external_edit`
    /// fails.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_external_comparator_edit(
        &mut self,
        edited: Circuit,
        old_to_new: &[Option<NodeId>],
        injected: &[NodeId],
        mode: InjectionMode,
        sub_node: NodeId,
        eqz_node: NodeId,
        target_port: u16,
        primary_channel_mask: u64,
        alt_channel_mask: u64,
        post_registers: Option<&[u64]>,
    ) -> Result<usize, GrowthError> {
        if sub_node == eqz_node
            || !matches!(edited.nodes().get(sub_node.index()), Some(Primitive::Sub))
            || !matches!(edited.nodes().get(eqz_node.index()), Some(Primitive::Eqz))
            || usize::from(target_port) >= self.editable.economy().scorers().len()
        {
            return Err(GrowthError::InvalidConfig);
        }
        for comp in self.editable.economy().comparators() {
            let mapped_sub = old_to_new.get(comp.sub_node.index()).copied().flatten();
            let mapped_eqz = old_to_new.get(comp.eqz_node.index()).copied().flatten();
            if mapped_sub == Some(sub_node)
                || mapped_eqz == Some(eqz_node)
                || mapped_sub == Some(eqz_node)
                || mapped_eqz == Some(sub_node)
            {
                return Err(GrowthError::InvalidConfig);
            }
        }
        if let Some(regs) = post_registers {
            let preview = edited.compile().map_err(|_| GrowthError::InvalidConfig)?;
            if regs.len() != preview.total_registers() {
                return Err(GrowthError::InvalidConfig);
            }
        }

        self.apply_external_edit(edited, old_to_new, injected, mode)?;
        if let Some(regs) = post_registers {
            self.editable
                .set_registers(regs)
                .map_err(|_| GrowthError::InvalidConfig)?;
        }
        let comp_idx = self
            .editable
            .register_comparator(
                sub_node,
                eqz_node,
                target_port,
                primary_channel_mask,
                alt_channel_mask,
            )
            .map_err(|_| GrowthError::InvalidConfig)?;
        self.sync_comp_audit_ids();
        self.sync_comparator_windows();
        if let Some(slot) = self.sleep_port_consensus.get_mut(usize::from(target_port)) {
            *slot = (0, 0, 0);
        }
        Ok(comp_idx)
    }

    pub(super) fn reset_changed_ports(
        &mut self,
        pre_circuit: &Circuit,
        old_to_new: &[Option<NodeId>],
    ) {
        self.clear_changed_ports_internal(pre_circuit, old_to_new, true);
    }

    pub(super) fn clear_changed_port_diagnostics_preserving_scorer(
        &mut self,
        pre_circuit: &Circuit,
        old_to_new: &[Option<NodeId>],
    ) {
        self.clear_changed_ports_internal(pre_circuit, old_to_new, false);
    }

    pub(super) fn clear_changed_ports_internal(
        &mut self,
        pre_circuit: &Circuit,
        old_to_new: &[Option<NodeId>],
        reset_scorer_counts: bool,
    ) {
        let num_ports = self.port_states.len();
        let changed_ports: Vec<usize> = (0..num_ports)
            .filter(|&q| {
                port_cone_changed(pre_circuit, self.editable.circuit(), old_to_new, q as u16)
            })
            .collect();
        for q in changed_ports {
            if let Some(slot) = self.sleep_port_consensus.get_mut(q) {
                *slot = (0, 0, 0);
            }
            if reset_scorer_counts {
                self.editable
                    .economy_mut()
                    .port_scorer_mut(q)
                    .reset_predictor_counts();
                if let Some(audit) = self.epistemic_audit.as_mut() {
                    audit.push(EpistemicAuditEvent::ResetPortPredictor { port: q });
                }
            }
            let preserve_settlement_flags = !reset_scorer_counts && self.is_port_driven(q as u16);
            self.port_states[q].diagnostic_buffer.clear();
            self.port_states[q].ticks_since_last_check = 0;
            if !preserve_settlement_flags {
                self.port_states[q].stage2_mature_at_tick = 0;
                self.port_states[q].stage2_exhausted = false;
                self.port_states[q].stage3_exhausted = false;
                self.port_states[q].last_stage2_macro_screen = None;
                self.port_states[q].last_stage2_macro_screen_tick = 0;
            }
        }
    }

    pub(super) fn is_port_zero_error(&self, port_idx: usize) -> bool {
        let buf = &self.port_states[port_idx].diagnostic_buffer;
        let width = self.editable.circuit().width();
        buf.len() >= self.growth_config.diagnostic_window
            && buf
                .residuals
                .iter()
                .all(|frame| width.normalize(frame[port_idx]) == 0)
    }

    pub(super) fn port_needs_stage2(&self, port_idx: usize) -> bool {
        !self.is_port_zero_error(port_idx) && !self.port_states[port_idx].stage2_exhausted
    }

    pub(super) fn port_needs_stage3(&self, port_idx: usize) -> bool {
        self.growth_config.redundancy_sprouting
            && !self.port_needs_stage2(port_idx)
            && self.is_port_driven(port_idx as u16)
            && self.port_redundancy_arity_eligible(port_idx as u16)
            && !self.port_states[port_idx].stage3_exhausted
    }

    pub(super) fn port_budget_allowance(&self, port_idx: usize, global_budget: &TickBudget) -> u64 {
        let num_ports = self.port_states.len();
        if num_ports <= 1 {
            return global_budget.remaining();
        }
        let total_budget = self.total_budget_seen.unwrap_or_else(|| {
            global_budget
                .remaining()
                .saturating_add(global_budget.consumed())
        });
        let base_share = total_budget / (num_ports as u64);
        let mut idle_pool = 0u64;
        let mut stage2_active_ports = 0usize;
        let mut stage3_active_ports = 0usize;
        for q in 0..num_ports {
            if self.port_needs_stage2(q) {
                stage2_active_ports += 1;
            } else if self.port_needs_stage3(q) {
                stage3_active_ports += 1;
            } else {
                idle_pool += base_share.saturating_sub(self.port_states[q].replay_ticks_consumed);
            }
        }
        let extra = if stage2_active_ports > 0 {
            if self.port_needs_stage2(port_idx) {
                idle_pool / (stage2_active_ports as u64)
            } else {
                0
            }
        } else if stage3_active_ports > 0 && self.port_needs_stage3(port_idx) {
            idle_pool / (stage3_active_ports as u64)
        } else {
            0
        };
        let cap = base_share.saturating_add(extra);
        cap.saturating_sub(self.port_states[port_idx].replay_ticks_consumed)
            .min(global_budget.remaining())
    }

    pub(super) fn commit_sprout(&mut self, port_idx: usize, prop: ScoredSproutProposal) -> bool {
        let port_sprouts = self.port_states[port_idx].port_sprout_events;
        if port_sprouts == 0 || port_sprouts == 1 {
            self.record_epoch_snapshot(port_idx, port_sprouts as usize, true);
        }
        let pre_sprout_circuit = self.editable.circuit().clone();
        let pre_energies: Vec<f64> = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .collect();
        let old_to_new: Vec<Option<NodeId>> = (0..self.editable.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        let l_pre = self
            .editable
            .active_code_bits_with_tax(self.economy_config.split_code_tax);
        let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
        let effective_juvenile_ticks = prop.effective_juvenile_ticks;
        let macro_calls_added = prop.macro_calls_added;
        let has_macro = prop.palette_circuit.is_some();
        let edit_ok = if let Some(pc) = prop.palette_circuit {
            self.editable
                .splice_macro_call_motif(pc, &old_to_new, None, now_tick)
                .is_ok()
        } else {
            self.editable
                .recompile_preserving_state(prop.circuit, &old_to_new)
                .is_ok()
        };
        if edit_ok {
            if has_macro {
                self.port_states[port_idx]
                    .growth_telemetry
                    .macro_sprout_accepted += 1;
                self.port_states[port_idx]
                    .growth_telemetry
                    .target_wake_macro_calls += macro_calls_added;
                self.m4c_telemetry.macro_sprout_accepted =
                    self.m4c_telemetry.macro_sprout_accepted.saturating_add(1);
                self.m4c_telemetry.target_wake_macro_calls = self
                    .m4c_telemetry
                    .target_wake_macro_calls
                    .saturating_add(macro_calls_added);
                self.m4c_telemetry.max_reuse_depth = self
                    .m4c_telemetry
                    .max_reuse_depth
                    .max(self.editable.axiom_library().max_reuse_depth());
            }
            let mut surviving = vec![false; self.editable.circuit().node_count()];
            for new_id in old_to_new.iter().flatten() {
                if let Some(slot) = surviving.get_mut(new_id.index()) {
                    *slot = true;
                }
            }
            for (idx, node) in self
                .editable
                .economy_mut()
                .nodes_mut()
                .iter_mut()
                .enumerate()
            {
                if !surviving[idx] {
                    node.juvenile_ticks = effective_juvenile_ticks;
                }
            }
            self.record_structure_energy_delta(&pre_energies, &old_to_new);
            if self.growth_config.palette_transfer_enabled {
                let l_post = self
                    .editable
                    .active_code_bits_with_tax(self.economy_config.split_code_tax);
                self.ledger.on_sprout_with_code_bits(
                    self.editable.circuit(),
                    self.economy_config.split_code_tax,
                    &old_to_new,
                    l_pre,
                    l_post,
                );
            } else {
                self.ledger.on_sprout(
                    self.editable.circuit(),
                    self.economy_config.split_code_tax,
                    &old_to_new,
                );
            }
            self.editable
                .economy_mut()
                .assign_sprout_debts(&self.ledger.node_debts);
            self.reset_changed_ports(&pre_sprout_circuit, &old_to_new);
            self.port_states[port_idx].stage2_mature_at_tick = self
                .tick
                .saturating_add(u64::from(effective_juvenile_ticks));
            self.port_states[port_idx].stage2_exhausted = false;
            self.port_states[port_idx].stage3_exhausted = false;
            self.port_states[port_idx].port_sprout_events += 1;
            self.sprout_events += 1;
            true
        } else {
            false
        }
    }

    pub(super) fn commit_ring_proposal(&mut self, ring_prop: AutonomousRingProposal) -> bool {
        let pre_ring_circuit = self.editable.circuit().clone();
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
        let old_to_new = ring_prop.old_to_new;
        let ring_delay_nodes = ring_prop.ring_delay_nodes;
        let period = ring_prop.period;
        let template = ring_prop.template;
        let l_pre = self
            .editable
            .active_code_bits_with_tax(self.economy_config.split_code_tax);
        if self
            .editable
            .recompile_preserving_state(ring_prop.candidate_circuit, &old_to_new)
            .is_ok()
        {
            self.record_structure_energy_delta(&pre_energies, &old_to_new);
            self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
            if self.growth_config.palette_transfer_enabled {
                let l_post = self
                    .editable
                    .active_code_bits_with_tax(self.economy_config.split_code_tax);
                self.ledger.on_sprout_with_code_bits(
                    self.editable.circuit(),
                    self.economy_config.split_code_tax,
                    &old_to_new,
                    l_pre,
                    l_post,
                );
            } else {
                self.ledger.on_sprout(
                    self.editable.circuit(),
                    self.economy_config.split_code_tax,
                    &old_to_new,
                );
            }
            self.editable
                .economy_mut()
                .assign_sprout_debts(&self.ledger.node_debts);
            let mut regs = self.editable.state().registers().to_vec();
            let mut ok_regs = true;
            for (j, &delay_node) in ring_delay_nodes.iter().enumerate() {
                if let Some(reg_idx) =
                    explicit_delay_register_index(self.editable.circuit(), delay_node)
                {
                    regs[reg_idx] =
                        template[(((self.tick + 1) as usize) + (period - 1 - j)) % period];
                } else {
                    ok_regs = false;
                    break;
                }
            }
            if ok_regs {
                let _ = self.editable.set_registers(&regs);
            }
            self.reset_changed_ports(&pre_ring_circuit, &old_to_new);
            self.ring_closure_events += 1;
            true
        } else {
            false
        }
    }

    pub(super) fn sync_comparator_windows(&mut self) {
        let diag_cap = observation_horizon(&self.economy_config, &self.growth_config)
            .max(self.growth_config.diagnostic_window);
        let comps = self.editable.economy().comparators();
        let existing = std::mem::take(&mut self.comparator_windows);
        let mut synced = Vec::with_capacity(comps.len());
        for comp in comps {
            if let Some(win) = existing.iter().find(|w| w.sub_node == comp.sub_node) {
                synced.push(win.clone());
            } else {
                synced.push(ComparatorWakeWindow::new(comp.sub_node, diag_cap));
            }
        }
        self.comparator_windows = synced;
    }

    pub(super) fn apply_node_remap_to_windows(&mut self, old_to_new: &[Option<NodeId>]) {
        self.injected_detour_nodes = self
            .injected_detour_nodes
            .iter()
            .filter_map(|id| old_to_new.get(id.index()).copied().flatten())
            .collect();
        let new_node_count = self.editable.circuit().node_count();
        for state in &mut self.port_states {
            state
                .diagnostic_buffer
                .remap_nodes(old_to_new, new_node_count);
        }
        for win in &mut self.comparator_windows {
            if let Some(Some(mapped)) = old_to_new.get(win.sub_node.index()) {
                win.sub_node = *mapped;
            } else {
                win.sub_node = NodeId(u32::MAX);
            }
        }
        self.sync_comparator_windows();
    }

    pub(super) fn is_port_driven(&self, target_port: u16) -> bool {
        self.editable
            .circuit()
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(target_port))
    }

    pub(super) fn port_comparators_primed(
        &self,
        comp_ancestry: Option<&ComparatorCausalAncestry>,
        target_port: u16,
    ) -> bool {
        let comps = self.editable.economy().comparators();
        let mut any_on_port = false;
        let mut all_primed = true;
        for (m, comp) in comps.iter().enumerate() {
            if comp.target_port == target_port {
                any_on_port = true;
                let primed = comp_ancestry
                    .and_then(|a| a.comparator_shares.get(m))
                    .is_some_and(|shares| shares.iter().sum::<f64>() > 0.0);
                if !primed {
                    all_primed = false;
                    break;
                }
            }
        }
        !any_on_port || all_primed
    }

    pub(super) fn port_q_hat_exceeds_null(&self, port_idx: usize, prediction: u64) -> bool {
        let scorer = &self.editable.economy().scorers()[port_idx];
        let pred_norm = self.editable.circuit().width().normalize(prediction);
        let p_null = scorer.null_model().probability(pred_norm);
        scorer.q_hat() > p_null
    }

    pub(super) fn port_redundancy_arity_eligible(&self, target_port: u16) -> bool {
        let comps = self.editable.economy().comparators();
        let port_comp_indices: Vec<usize> = comps
            .iter()
            .enumerate()
            .filter_map(|(m, c)| (c.target_port == target_port).then_some(m))
            .collect();
        match port_comp_indices.len() {
            0 => true,
            1 => {
                let m = port_comp_indices[0];
                let min_gain = self.growth_config.min_match_gain;
                self.comparator_windows.get(m).is_some_and(|w| {
                    w.is_full()
                        && w.disagreement_count() >= min_gain
                        && w.disagreement_count().saturating_mul(2) >= w.disagree.len()
                })
            }
            _ => false,
        }
    }

    pub(super) fn sibling_has_juvenile_nodes(&self, port_idx: usize) -> bool {
        let num_ports = self.port_states.len();
        let circuit = self.editable.circuit();
        let economy = self.editable.economy();
        for q in 0..num_ports {
            if q == port_idx {
                continue;
            }
            if !port_primary_cone_is_mature(circuit, economy, q as u16)
                && (self.port_states[q].port_sprout_events == 0
                    || self.tick < self.port_states[q].stage2_mature_at_tick)
            {
                return true;
            }
        }
        false
    }

    pub(super) fn swap_port_and_comparator_scorer(&mut self, port_idx: usize, comp_idx: usize) {
        let width = self.editable.circuit().width();
        let null_kind = self.economy_config.null_model;
        let econ = self.editable.economy_mut();
        let port_scorer = std::mem::replace(
            econ.port_scorer_mut(port_idx),
            crate::metrics::PointForecastScorer::new(width, null_kind),
        );
        let comp_scorer =
            std::mem::replace(&mut econ.comparators_mut()[comp_idx].scorer, port_scorer);
        *econ.port_scorer_mut(port_idx) = comp_scorer;
        if let Some(&comp_id) = self.comp_audit_ids.get(comp_idx)
            && let Some(audit) = self.epistemic_audit.as_mut()
        {
            audit.push(EpistemicAuditEvent::SwapPortAndComparator {
                port: port_idx,
                comp_id,
            });
        }
    }

    pub(super) fn commit_redundancy_sprout(
        &mut self,
        port_idx: usize,
        proposal: RedundancySproutProposal,
    ) -> bool {
        let pre_epoch = self.editable.structure_epoch();
        let pre_circuit = self.editable.circuit().clone();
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
        let Ok(pre_compiled) = pre_circuit.compile() else {
            return false;
        };
        let pre_regs = self.editable.state().registers().to_vec();
        let old_to_new = proposal.old_to_new;
        let sub_node = proposal.sub_node;
        let eqz_node = proposal.eqz_node;
        let eff_juv = proposal.effective_juvenile_ticks;
        let primary_mask = proposal.primary_channel_mask;
        let alt_mask = proposal.alt_channel_mask;
        let autonomous_ring = proposal.autonomous_ring;
        let primary_tph_split = proposal.primary_tph_split;
        let palette_circuit = proposal.palette_circuit;
        let macro_calls_added = proposal.macro_calls_added;
        let l_pre = self
            .editable
            .active_code_bits_with_tax(self.economy_config.split_code_tax);
        let now_tick = self.compute_ledger.total_substrate_ticks().max(self.tick);
        let has_macro = palette_circuit.is_some();

        let edit_ok = if let Some(pc) = palette_circuit {
            self.editable
                .splice_macro_call_motif(pc, &old_to_new, None, now_tick)
                .is_ok()
        } else {
            self.editable
                .recompile_preserving_state(proposal.circuit, &old_to_new)
                .is_ok()
        };
        if !edit_ok {
            return false;
        }
        if has_macro {
            self.port_states[port_idx]
                .growth_telemetry
                .macro_sprout_accepted += 1;
            self.port_states[port_idx]
                .growth_telemetry
                .target_wake_macro_calls += macro_calls_added;
            self.m4c_telemetry.macro_sprout_accepted =
                self.m4c_telemetry.macro_sprout_accepted.saturating_add(1);
            self.m4c_telemetry.target_wake_macro_calls = self
                .m4c_telemetry
                .target_wake_macro_calls
                .saturating_add(macro_calls_added);
            self.m4c_telemetry.max_reuse_depth = self
                .m4c_telemetry
                .max_reuse_depth
                .max(self.editable.axiom_library().max_reuse_depth());
        }
        self.record_structure_energy_delta(&pre_energies, &old_to_new);
        self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
        if self.growth_config.palette_transfer_enabled {
            let l_post = self
                .editable
                .active_code_bits_with_tax(self.economy_config.split_code_tax);
            self.ledger.on_sprout_with_code_bits(
                self.editable.circuit(),
                self.economy_config.split_code_tax,
                &old_to_new,
                l_pre,
                l_post,
            );
        } else {
            self.ledger.on_sprout(
                self.editable.circuit(),
                self.economy_config.split_code_tax,
                &old_to_new,
            );
        }
        self.editable
            .economy_mut()
            .assign_sprout_debts(&self.ledger.node_debts);

        let mut surviving = vec![false; self.editable.circuit().node_count()];
        for new_id in old_to_new.iter().flatten() {
            if let Some(slot) = surviving.get_mut(new_id.index()) {
                *slot = true;
            }
        }
        {
            let circuit = self.editable.circuit().clone();
            assign_stage3_juvenile_ticks(
                &circuit,
                self.editable.economy_mut(),
                &surviving,
                eff_juv,
                &self.economy_config,
                &self.growth_config,
            );
        }

        if let Some(split_node) = primary_tph_split
            && let Some(adj_regs) = advance_tph_autonomous_ring_phase(
                &pre_circuit,
                &pre_compiled,
                &pre_regs,
                self.editable.circuit(),
                self.editable.compiled(),
                &old_to_new,
                port_idx as u16,
                split_node,
                sub_node,
            )
        {
            let _ = self.editable.set_registers(&adj_regs);
        }

        // Prime newly added non-autonomous registers across recent obs_window frames so reactive
        // Stage 3 derivations begin flush-aligned without spurious init=0 startup disagreements.
        if !self.obs_window.is_empty() {
            let reg_map = crate::structural::surgery::register_mapping(
                &pre_circuit,
                self.editable.circuit(),
                &pre_compiled,
                self.editable.compiled(),
                &old_to_new,
            );
            let total_new_regs = self.editable.compiled().total_registers();
            let mut is_surviving_reg = vec![false; total_new_regs];
            for nr in reg_map.iter().flatten().copied() {
                if nr < is_surviving_reg.len() {
                    is_surviving_reg[nr] = true;
                }
            }
            if is_surviving_reg.iter().any(|&s| !s) {
                let compiled = self.editable.compiled();
                let mut shadow = crate::substrate::ScalarState::new(compiled);
                let w_replay = self
                    .obs_window
                    .len()
                    .min(2 * self.growth_config.diagnostic_window);
                let start_idx = self.obs_window.len() - w_replay;
                if let Some((snap_epoch, snap_regs)) = self.obs_window.state_snapshot_at(start_idx)
                    && snap_epoch == pre_epoch
                {
                    let mut shadow_regs = shadow.registers().to_vec();
                    for (old_r, new_r) in reg_map.iter().enumerate() {
                        if let Some(nr) = new_r
                            && old_r < snap_regs.len()
                            && *nr < shadow_regs.len()
                        {
                            shadow_regs[*nr] = snap_regs[old_r];
                        }
                    }
                    let _ = shadow.set_registers(compiled, &shadow_regs);
                }
                let mut dummy_pred = vec![0u64; usize::from(compiled.num_outputs())];
                let replay_nodes = self.editable.circuit().node_count() as u64;
                for idx in start_idx..self.obs_window.len() {
                    let input = if idx == 0 {
                        self.obs_window.prior_frame()
                    } else {
                        &self.obs_window.frames()[idx - 1]
                    };
                    self.compute_ledger.candidate_replay_node_evals = self
                        .compute_ledger
                        .candidate_replay_node_evals
                        .saturating_add(replay_nodes);
                    let _ = shadow.step(compiled, input, &mut dummy_pred);
                }
                let mut live_regs = self.editable.state().registers().to_vec();
                let shadow_regs = shadow.registers();
                for (r, surviving_reg) in is_surviving_reg.iter().enumerate() {
                    if !*surviving_reg && r < live_regs.len() && r < shadow_regs.len() {
                        live_regs[r] = shadow_regs[r];
                    }
                }
                let _ = self.editable.set_registers(&live_regs);
            }
        }

        if let Some((period, ref template, ref delay_nodes)) = autonomous_ring {
            let mut regs = self.editable.state().registers().to_vec();
            let mut ok_regs = true;
            for (j, &delay_node) in delay_nodes.iter().enumerate() {
                if let Some(reg_idx) =
                    explicit_delay_register_index(self.editable.circuit(), delay_node)
                {
                    regs[reg_idx] =
                        template[(((self.tick + 1) as usize) + (period - 1 - j)) % period];
                } else {
                    ok_regs = false;
                    break;
                }
            }
            if ok_regs {
                let _ = self.editable.set_registers(&regs);
            }
        }

        if self
            .editable
            .register_comparator(sub_node, eqz_node, port_idx as u16, primary_mask, alt_mask)
            .is_err()
        {
            return false;
        }
        self.sync_comp_audit_ids();
        self.sync_comparator_windows();
        self.port_states[port_idx].diagnostic_buffer.clear();
        self.port_states[port_idx].ticks_since_last_check = 0;
        if let Some(slot) = self.sleep_port_consensus.get_mut(port_idx) {
            *slot = (0, 0, 0);
        }
        // Keep Pass 1 active when an autonomous ring comparator is committed so
        // `evaluate_comparator_ring_promotion` can promote it; non-ring Stage-3
        // comparators leave Stage 2 exhausted (`#15.1`).
        self.port_states[port_idx].stage2_exhausted = autonomous_ring.is_none();
        self.port_states[port_idx].stage3_exhausted = false;
        self.redundancy_sprout_events += 1;
        true
    }

    pub(super) fn excise_port_comparator(&mut self, comp_idx: usize, prune_primary: bool) -> bool {
        self.excise_port_comparator_with_map(comp_idx, prune_primary)
            .is_some()
    }

    pub(super) fn excise_port_comparator_with_map(
        &mut self,
        comp_idx: usize,
        prune_primary: bool,
    ) -> Option<Vec<Option<NodeId>>> {
        let comps = self.editable.economy().comparators();
        if comp_idx >= comps.len() {
            return None;
        }
        let comp = comps[comp_idx].clone();
        let target_port = comp.target_port;
        let target_idx = usize::from(target_port);
        let new_primary_mask = if prune_primary {
            comp.alt_channel_mask
        } else {
            comp.primary_channel_mask
        };
        let target_port_subs: Vec<NodeId> = comps
            .iter()
            .filter(|c| c.target_port == target_port)
            .map(|c| c.sub_node)
            .collect();
        let surviving_comp_nodes: Vec<(NodeId, NodeId)> = comps
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (i != comp_idx).then_some((c.sub_node, c.eqz_node)))
            .collect();

        let pre_energies: Vec<f64> = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .collect();
        let pre_sub_nodes: Vec<NodeId> = comps.iter().map(|c| c.sub_node).collect();
        let (pruned, old_to_new) = excise_comparator_branch(
            self.editable.circuit(),
            comp.sub_node,
            comp.eqz_node,
            target_port,
            prune_primary,
            &target_port_subs,
            &surviving_comp_nodes,
        )?;

        if prune_primary {
            self.swap_port_and_comparator_scorer(target_idx, comp_idx);
            for (idx, other) in self
                .editable
                .economy_mut()
                .comparators_mut()
                .iter_mut()
                .enumerate()
            {
                if idx != comp_idx && other.target_port == target_port {
                    other.primary_channel_mask = new_primary_mask;
                }
            }
        }

        if self
            .editable
            .recompile_preserving_state(pruned, &old_to_new)
            .is_err()
        {
            return None;
        }
        self.record_structure_energy_delta(&pre_energies, &old_to_new);
        self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
        self.ledger.on_prune(
            self.editable.circuit(),
            self.economy_config.split_code_tax,
            &old_to_new,
        );
        self.apply_node_remap_to_windows(&old_to_new);
        if prune_primary {
            let remaining = self.editable.economy().comparators().to_vec();
            for (i, other) in remaining.iter().enumerate() {
                if other.target_port == target_port
                    && let Some(win) = self.comparator_windows.get_mut(i)
                {
                    win.clear();
                }
            }
        }
        self.refresh_stage_gates_after_comparator_transition(target_port, true);
        Some(old_to_new)
    }

    /// Return whether `target_port` remains driven and its primary scorer still
    /// beats the trailing diagnostic null model before diagnostic buffers reset.
    pub(super) fn surviving_driver_beats_null(&self, target_port: u16) -> bool {
        let target_idx = usize::from(target_port);
        if !self.is_port_driven(target_port) {
            return false;
        }
        let width = self.editable.circuit().width();
        let scorer = &self.editable.economy().scorers()[target_idx];
        let p_null = self.port_states[target_idx]
            .diagnostic_buffer
            .predictions
            .last()
            .and_then(|frame| frame.get(target_idx).copied())
            .map_or_else(
                || 1.0 / (2.0f64.powi(i32::from(width.bits()))),
                |pred| scorer.null_model().probability(width.normalize(pred)),
            );
        scorer.q_hat() > p_null
    }

    /// Reset post-comparator stage gates for `target_port`, reopening Stage 2
    /// only when the surviving primary driver is absent or no longer beats null.
    pub(super) fn refresh_stage_gates_after_comparator_transition(
        &mut self,
        target_port: u16,
        clear_all_diag_buffers: bool,
    ) {
        let beats_null = self.surviving_driver_beats_null(target_port);
        if clear_all_diag_buffers {
            for state in &mut self.port_states {
                state.diagnostic_buffer.clear();
            }
        } else {
            self.port_states[usize::from(target_port)]
                .diagnostic_buffer
                .clear();
        }
        let state = &mut self.port_states[usize::from(target_port)];
        state.ticks_since_last_check = 0;
        if !beats_null {
            state.stage2_exhausted = false;
        }
        state.stage3_exhausted = false;
        if let Some(slot) = self.sleep_port_consensus.get_mut(usize::from(target_port)) {
            *slot = (0, 0, 0);
        }
    }

    pub(super) fn perform_comparator_handoff(&mut self, comp_idx: usize) -> bool {
        let Some(comp) = self.editable.economy().comparators().get(comp_idx).cloned() else {
            return false;
        };
        let split_tax = self.economy_config.split_code_tax;
        let target_port = comp.target_port;
        let target_idx = usize::from(target_port);
        let target_port_subs: Vec<NodeId> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == target_port)
            .map(|c| c.sub_node)
            .collect();
        let mut swapped = self.editable.circuit().clone();
        if !swap_comparator_driver(&mut swapped, target_port, comp.sub_node, &target_port_subs) {
            return false;
        }
        let pre_n = self.editable.circuit().node_count();
        let pre_energies: Vec<f64> = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .collect();
        let old_to_new: Vec<Option<NodeId>> = (0..pre_n).map(|i| Some(NodeId(i as u32))).collect();
        if self
            .editable
            .recompile_preserving_state(swapped, &old_to_new)
            .is_err()
        {
            return false;
        }
        let post_n = self.editable.circuit().node_count();
        if post_n > pre_n {
            self.ledger.node_debts.resize(post_n, 0.0);
            self.ledger.debt_paid.resize(post_n, true);
            for idx in pre_n..post_n {
                if let Some(ne) = self.editable.economy_mut().node_mut(idx) {
                    ne.juvenile_ticks = 0;
                    ne.debt_paid = true;
                    ne.description_debt = 0.0;
                }
            }
        }
        self.record_structure_energy_delta(&pre_energies, &old_to_new);
        self.ledger.last_committed_code_bits =
            circuit_code_bits_with_tax(self.editable.circuit(), 0, split_tax);
        self.swap_port_and_comparator_scorer(target_idx, comp_idx);
        let new_primary_mask = comp.alt_channel_mask;
        {
            let comps_mut = self.editable.economy_mut().comparators_mut();
            comps_mut[comp_idx].primary_channel_mask = comp.alt_channel_mask;
            comps_mut[comp_idx].alt_channel_mask = comp.primary_channel_mask;
            for (i, other) in comps_mut.iter_mut().enumerate() {
                if i != comp_idx && other.target_port == target_port {
                    other.primary_channel_mask = new_primary_mask;
                }
            }
        }
        if let Some(w) = self.comparator_windows.get_mut(comp_idx) {
            w.swap_primary_alt();
        }
        let sibling_subs: Vec<NodeId> = self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                (i != comp_idx && c.target_port == target_port).then_some(c.sub_node)
            })
            .collect();
        for w in &mut self.comparator_windows {
            if sibling_subs.contains(&w.sub_node) {
                w.clear();
            }
        }
        self.refresh_stage_gates_after_comparator_transition(target_port, false);
        self.driver_handoff_events += 1;
        true
    }

    pub(super) fn try_wake_comparator_bankruptcy_refutation(
        &mut self,
        starved_set: &BTreeSet<NodeId>,
    ) -> bool {
        let min_gain = self.growth_config.min_match_gain;
        let w_diag = self.growth_config.diagnostic_window;
        let comps = self.editable.economy().comparators().to_vec();
        for (comp_idx, comp) in comps.iter().enumerate() {
            if !comparator_cone_is_mature(self.editable.circuit(), self.editable.economy(), comp) {
                continue;
            }
            let Some(win) = self.comparator_windows.get(comp_idx) else {
                continue;
            };
            if win.disagree.len() < w_diag || win.disagreement_count_tail(w_diag) < min_gain {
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
            let Some(pri_excl) = comparator_exclusive_arm_nodes(
                circuit,
                comp.sub_node,
                comp.eqz_node,
                comp.target_port,
                true,
                &target_port_subs,
                &surviving_comp_nodes,
            ) else {
                continue;
            };
            let Some(alt_excl) = comparator_exclusive_arm_nodes(
                circuit,
                comp.sub_node,
                comp.eqz_node,
                comp.target_port,
                false,
                &target_port_subs,
                &surviving_comp_nodes,
            ) else {
                continue;
            };
            let comp_node_starved =
                starved_set.contains(&comp.sub_node) || starved_set.contains(&comp.eqz_node);
            let pri_starved = pri_excl.iter().any(|n| starved_set.contains(n));
            let alt_starved = alt_excl.iter().any(|n| starved_set.contains(n));
            if !(comp_node_starved || pri_starved || alt_starved) {
                continue;
            }
            if pri_starved && alt_starved {
                continue;
            }
            let prune_decision = if !pri_starved && !alt_starved {
                if win.flux_alt() <= 0.0 && win.flux_primary_tail(w_diag) > 0.0 {
                    Some(false)
                } else if win.flux_primary() <= 0.0 && win.flux_alt_tail(w_diag) > 0.0 {
                    Some(true)
                } else {
                    None
                }
            } else if alt_starved {
                (win.flux_alt() <= 0.0 && win.flux_primary_tail(w_diag) > 0.0).then_some(false)
            } else {
                (win.flux_primary() <= 0.0 && win.flux_alt_tail(w_diag) > 0.0).then_some(true)
            };
            if let Some(prune_primary) = prune_decision
                && self.excise_port_comparator(comp_idx, prune_primary)
            {
                self.disagreement_prune_events += 1;
                return true;
            }
        }
        false
    }

    pub(super) fn record_scoped_starvation_prune(
        &mut self,
        pre_prune_circuit: &Circuit,
        pre_comps: &[ComparatorSite],
        starved_set: &BTreeSet<NodeId>,
    ) {
        let num_ports = self.port_starvation_prune_events.len();
        let mut port_hit = vec![false; num_ports];
        for (p, hit) in port_hit.iter_mut().enumerate() {
            let (cone, _) = port_upstream_cone_and_edges(pre_prune_circuit, p as u16);
            if cone.iter().any(|n| starved_set.contains(n)) {
                *hit = true;
            }
        }
        let mut comp_hit = false;
        for comp in pre_comps {
            let mut visited = BTreeSet::new();
            let mut stack = vec![comp.sub_node, comp.eqz_node];
            let mut hit_this = false;
            while let Some(node) = stack.pop() {
                if !visited.insert(node) {
                    continue;
                }
                if starved_set.contains(&node) {
                    hit_this = true;
                    break;
                }
                for edge in pre_prune_circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                        && dst == node
                        && let SignalSource::NodeOut { node: src, .. } = edge.src
                    {
                        stack.push(src);
                    }
                }
            }
            if hit_this {
                comp_hit = true;
                let tp = usize::from(comp.target_port);
                if tp < port_hit.len() {
                    port_hit[tp] = true;
                }
            }
        }
        for (p, &hit) in port_hit.iter().enumerate() {
            if hit {
                self.port_starvation_prune_events[p] += 1;
            }
        }
        if comp_hit {
            self.comparator_starvation_prune_events += 1;
        }
    }

    pub(super) fn process_wake_comparator_events(&mut self) -> bool {
        let min_gain = self.growth_config.min_match_gain;
        let w_diag = self.growth_config.diagnostic_window;
        let split_tax = self.economy_config.split_code_tax;
        let count = self.editable.economy().comparators().len();

        for comp_idx in 0..count {
            let comp = self.editable.economy().comparators()[comp_idx].clone();
            if !comparator_cone_is_mature(self.editable.circuit(), self.editable.economy(), &comp) {
                continue;
            }
            let Some(win) = self.comparator_windows.get(comp_idx) else {
                continue;
            };
            if win.disagree.len() < w_diag {
                continue;
            }

            let e_primary = win.e_primary_count_tail(w_diag);
            let e_alt = win.e_alt_count_tail(w_diag);
            let flux_primary = win.flux_primary_tail(w_diag);
            let flux_alt = win.flux_alt_tail(w_diag);
            let delta_l_comp =
                comparator_marginal_code_bits(self.editable.circuit(), &comp, split_tax);

            // Step A: Reversible Wake Driver Handoff over trailing W_diag ticks.
            if e_alt < e_primary && (flux_alt - flux_primary) > delta_l_comp {
                let _ = self.try_commit_handoff_within_envelope(comp_idx, 0);
            }

            // Step B: Irreversible Two-Clause Refutation Pruning over full W_obs horizon.
            let Some(win_after) = self.comparator_windows.get(comp_idx) else {
                continue;
            };
            if win_after.is_full() {
                let disagreements = win_after.disagreement_count();
                if disagreements >= min_gain {
                    let f_pri = win_after.flux_primary();
                    let f_alt = win_after.flux_alt();
                    let prune_decision = if f_alt <= 0.0 && f_pri > 0.0 {
                        Some(false)
                    } else if f_pri <= 0.0 && f_alt > 0.0 {
                        Some(true)
                    } else if disagreements.saturating_mul(2) >= win_after.disagree.len() {
                        let full_len = win_after.disagree.len();
                        let e_pri_obs = win_after.e_primary_count_tail(full_len);
                        let e_alt_obs = win_after.e_alt_count_tail(full_len);
                        if e_alt_obs > e_pri_obs && (f_pri - f_alt) > delta_l_comp {
                            Some(false)
                        } else if e_pri_obs > e_alt_obs && (f_alt - f_pri) > delta_l_comp {
                            Some(true)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(prune_primary) = prune_decision
                        && self.excise_port_comparator(comp_idx, prune_primary)
                    {
                        self.disagreement_prune_events += 1;
                        return true;
                    }
                }
            }
        }

        false
    }
}
