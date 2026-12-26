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
        crate::structural::growth::derived_r3_warmup_eval_reserve(
            rem_ticks,
            circuit.node_count() as u64,
            compiled.total_registers() as u64,
            &self.economy_config,
            &self.growth_config,
        )
    }

    pub(super) fn current_wake_sensitivity_evals(&self) -> u64 {
        let targets = self.editable.comparator_targets();
        self.editable
            .wake_sensitivity_node_evals(self.sample_count, &targets)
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
        let _clock = phase_clock::enter_search(SearchPart::Commit);
        // A handoff promotes the alternative: it waits like any other promotion.
        let comparators = self.editable.economy().comparators();
        if comparators
            .get(comp_idx)
            .is_some_and(|c| self.port_growth_pending(c.target_port))
        {
            return false;
        }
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
        let _clock = phase_clock::enter_search(SearchPart::Commit);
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
        let _clock = phase_clock::enter_search(SearchPart::Commit);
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
        self.commit_ring_proposal(port_idx, ring_prop)
    }

    pub(super) fn try_commit_redundancy_within_envelope(
        &mut self,
        port_idx: usize,
        proposal: RedundancySproutProposal,
        pending_evals: u64,
    ) -> bool {
        let _clock = phase_clock::enter_search(SearchPart::Commit);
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
        let priming_steps = self.obs_window.len().min(2 * self.effective_diag_window()) as u64;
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
                let max_juv =
                    u32::try_from(self.obs_horizon().saturating_mul(2)).unwrap_or(u32::MAX);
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

    pub(super) fn is_port_zero_error(&self, port_idx: usize) -> bool {
        let buf = &self.port_states[port_idx].diagnostic_buffer;
        let width = self.editable.circuit().output_width(port_idx as u16);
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

    fn record_pre_sprout_epoch_snapshot(&mut self, port_idx: usize) {
        let port_sprouts = self.port_states[port_idx].port_sprout_events;
        if port_sprouts == 0 || port_sprouts == 1 {
            self.record_epoch_snapshot(port_idx, port_sprouts as usize, true);
        }
    }

    pub(super) fn commit_sprout(&mut self, port_idx: usize, prop: ScoredSproutProposal) -> bool {
        self.record_pre_sprout_epoch_snapshot(port_idx);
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
            self.editable.equalise_call_debts(&mut self.ledger);
            self.editable
                .economy_mut()
                .assign_sprout_debts(&self.ledger.node_debts);
            self.reset_changed_ports(&pre_sprout_circuit, &old_to_new);
            self.rescale_diluted_cross_port_juveniles(port_idx, &pre_sprout_circuit, &surviving);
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

    pub(super) fn commit_ring_proposal(
        &mut self,
        port_idx: usize,
        ring_prop: AutonomousRingProposal,
    ) -> bool {
        self.record_pre_sprout_epoch_snapshot(port_idx);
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
            self.editable.equalise_call_debts(&mut self.ledger);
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
            self.port_states[port_idx].stage2_mature_at_tick = self
                .tick
                .saturating_add(u64::from(self.economy_config.juvenile_ticks));
            self.port_states[port_idx].stage2_exhausted = false;
            self.port_states[port_idx].stage3_exhausted = false;
            self.port_states[port_idx].port_sprout_events += 1;
            self.ring_closure_events += 1;
            true
        } else {
            false
        }
    }
}
