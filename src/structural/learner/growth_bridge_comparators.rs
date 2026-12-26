use super::*;

impl ArkheLearner {
    pub(super) fn sync_comparator_windows(&mut self) {
        let comps = self.editable.economy().comparators();
        let existing = std::mem::take(&mut self.comparator_windows);
        let mut synced = Vec::with_capacity(comps.len());
        for comp in comps {
            if let Some(win) = existing.iter().find(|w| w.sub_node == comp.sub_node) {
                synced.push(win.clone());
            } else {
                let comp_w = self.editable.circuit().output_width(comp.target_port);
                let diag_cap = self
                    .obs_horizon()
                    .max(effective_diagnostic_window(comp_w, &self.growth_config));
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
        let pred_norm = self
            .editable
            .circuit()
            .output_width(port_idx as u16)
            .normalize(prediction);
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
        let width = self.editable.circuit().output_width(port_idx as u16);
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
        self.editable.equalise_call_debts(&mut self.ledger);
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
        self.rescale_diluted_cross_port_juveniles(port_idx, &pre_circuit, &surviving);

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
                let w_replay = self.obs_window.len().min(2 * self.effective_diag_window());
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
                let eval_clock = crate::structural::phase_clock::enter_node_eval();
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
                drop(eval_clock);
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
        let width = self.editable.circuit().output_width(target_port);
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
