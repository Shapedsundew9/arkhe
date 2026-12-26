use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::circuit_code_bits_with_tax;
use crate::structural::graph_edit::{cone_channel_mask, source_has_cycle};
use crate::structural::growth::ExcisionMode;
use crate::structural::sensitivity::ComparatorTarget;
use crate::substrate::{NodeId, Primitive, ScalarState, SignalSource, WireDelayMode};

use super::certify::{
    align_tph_autonomous_after_prune, certify_bounded_joint_state_equivalence,
    certify_combinational_passthrough, detect_fixed_point_const_loops,
    verify_replay_and_comparators,
};
use super::cones::{
    collect_upstream_sources_bfs, comparator_exclusive_nodes, min_hop_distance,
    signal_source_frame_value,
};
use super::rewire::node_out_bases;
use super::{
    EditableCircuit, SurgeryError, SurgeryEvalAudit, primary_cone_nodes, register_mapping,
};

impl EditableCircuit {
    /// Excises mature depleted nodes, collapses single-use `Split` nodes, and bypasses inactive
    /// zero-valued correctors. Returns the old-to-new mapping for the pre-prune nodes.
    pub fn prune_starved_nodes(&mut self) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        self.prune_starved_nodes_with_mode(
            ExcisionMode::VerifiedLocalExcision,
            self.diagnostic_window,
        )
    }

    /// Excises mature depleted nodes using the selected [`ExcisionMode`] and diagnostic window.
    pub fn prune_starved_nodes_with_mode(
        &mut self,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        self.prune_starved_nodes_with_mode_audited(
            excision_mode,
            diagnostic_window,
            &mut SurgeryEvalAudit::default(),
        )
    }

    pub(crate) fn prune_starved_nodes_with_mode_audited(
        &mut self,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        let removed: BTreeSet<NodeId> = self
            .economy
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, node)| node.juvenile_ticks == 0 && node.energy <= 0.0)
            .map(|(index, _)| NodeId(u32::try_from(index).expect("node count fits in u32")))
            .collect();
        self.prune_starved_set_with_mode_audited(&removed, excision_mode, diagnostic_window, audit)
    }

    /// Excises an explicit set of starved mature nodes using the selected [`ExcisionMode`].
    pub(crate) fn prune_starved_set_with_mode_audited(
        &mut self,
        removed: &BTreeSet<NodeId>,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        if removed.is_empty() {
            return Ok((0..self.circuit.node_count())
                .map(|index| {
                    Some(NodeId(
                        u32::try_from(index).expect("node count fits in u32"),
                    ))
                })
                .collect());
        }
        let pre_circuit = self.circuit.clone();
        let pre_compiled = self.compiled.clone();
        let pre_regs = self.state.registers().to_vec();
        let (staged, old_to_new) =
            self.build_pruned_circuit_with_mode(removed, excision_mode, diagnostic_window, None)?;
        let staged_compiled = staged.compile()?;
        let shifted_live = (excision_mode == ExcisionMode::VerifiedLocalExcision
            && pre_circuit.wire_delay() == WireDelayMode::TicksPerHop)
            .then(|| {
                let reg_map = register_mapping(
                    &pre_circuit,
                    &staged,
                    &pre_compiled,
                    &staged_compiled,
                    &old_to_new,
                );
                let mut remapped = ScalarState::new(&staged_compiled).registers().to_vec();
                for (old_r, new_r) in reg_map.iter().enumerate() {
                    if let Some(nr) = new_r
                        && old_r < pre_regs.len()
                    {
                        remapped[*nr] = pre_regs[old_r];
                    }
                }
                align_tph_autonomous_after_prune(
                    &pre_circuit,
                    &pre_compiled,
                    &pre_regs,
                    &staged,
                    &staged_compiled,
                    &remapped,
                    audit,
                )
            })
            .flatten();
        if audit.budget_cap_hit {
            return Ok((0..self.circuit.node_count())
                .map(|index| {
                    Some(NodeId(
                        u32::try_from(index).expect("node count fits in u32"),
                    ))
                })
                .collect());
        }
        self.recompile_preserving_state(staged, &old_to_new)?;
        if let Some(regs) = shifted_live {
            self.set_registers(&regs)?;
        }
        Ok(old_to_new)
    }

    /// Excises causally idle mature nodes (zero counterfactual sensitivity over `W_diag` to both
    /// `BoundaryOut` and any registered `ComparatorSite::eqz_node`), validating that outputs and
    /// comparator `eqz_node` trajectories on `past_inputs` are preserved and code length does not increase (D1b.1).
    pub fn prune_zero_sensitivity_mature_nodes(
        &mut self,
        idle_nodes: &BTreeSet<NodeId>,
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        split_code_tax: bool,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        self.prune_zero_sensitivity_mature_nodes_with_mode(
            idle_nodes,
            past_inputs,
            past_predictions,
            split_code_tax,
            ExcisionMode::VerifiedLocalExcision,
            self.diagnostic_window,
            None,
            None,
        )
    }

    /// Excises causally idle / ring-identity mature nodes under the specified [`ExcisionMode`].
    #[allow(clippy::too_many_arguments)]
    pub fn prune_zero_sensitivity_mature_nodes_with_mode(
        &mut self,
        idle_nodes: &BTreeSet<NodeId>,
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        split_code_tax: bool,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
        past_node_outputs: Option<&[Vec<u64>]>,
        replay_initial_regs: Option<&[u64]>,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        self.prune_zero_sensitivity_mature_nodes_with_mode_audited(
            idle_nodes,
            past_inputs,
            past_predictions,
            split_code_tax,
            excision_mode,
            diagnostic_window,
            past_node_outputs,
            replay_initial_regs,
            &mut SurgeryEvalAudit::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prune_zero_sensitivity_mature_nodes_with_mode_audited(
        &mut self,
        idle_nodes: &BTreeSet<NodeId>,
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        split_code_tax: bool,
        excision_mode: ExcisionMode,
        diagnostic_window: usize,
        past_node_outputs: Option<&[Vec<u64>]>,
        replay_initial_regs: Option<&[u64]>,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Vec<Option<NodeId>>, SurgeryError> {
        let identity_map = || -> Vec<Option<NodeId>> {
            (0..self.circuit.node_count())
                .map(|index| {
                    Some(NodeId(
                        u32::try_from(index).expect("node count fits in u32"),
                    ))
                })
                .collect()
        };
        if idle_nodes.is_empty() {
            return Ok(identity_map());
        }

        let comp_targets = self.comparator_targets();
        let filtered_idle: std::borrow::Cow<'_, BTreeSet<NodeId>> = if comp_targets.is_empty() {
            std::borrow::Cow::Borrowed(idle_nodes)
        } else if excision_mode == ExcisionMode::VerifiedLocalExcision {
            let mut protected_comp: BTreeSet<NodeId> =
                comparator_exclusive_nodes(&self.circuit, &self.economy);
            for comp in self.economy.comparators() {
                protected_comp.insert(comp.sub_node);
                protected_comp.insert(comp.eqz_node);
            }
            let retained: BTreeSet<NodeId> = idle_nodes
                .iter()
                .copied()
                .filter(|node| !protected_comp.contains(node))
                .collect();
            if retained.is_empty() {
                return Ok(identity_map());
            }
            std::borrow::Cow::Owned(retained)
        } else {
            let active =
                self.comparator_and_boundary_active_nodes(past_inputs, &comp_targets, audit);
            if audit.budget_cap_hit {
                return Ok(identity_map());
            }
            let retained: BTreeSet<NodeId> = idle_nodes
                .iter()
                .copied()
                .filter(|node| !active.get(node.index()).copied().unwrap_or(false))
                .collect();
            if retained.is_empty() {
                return Ok(identity_map());
            }
            std::borrow::Cow::Owned(retained)
        };

        // A macro call is excised whole or not at all. The build removes more than it is given
        // (bypasses, lost inputs, dead cones), so its result is checked too. Each round spares a
        // call not spared before, so the loop ends.
        let mut idle = filtered_idle;
        if self.live_call_members().next().is_some() {
            self.retain_whole_calls(idle.to_mut());
        }
        let mut spared_calls: BTreeSet<usize> = BTreeSet::new();
        let (staged, old_to_new) = loop {
            if idle.is_empty() {
                return Ok(identity_map());
            }
            let Ok((staged, old_to_new)) = self.build_pruned_circuit_with_mode(
                idle.as_ref(),
                excision_mode,
                diagnostic_window,
                past_node_outputs,
            ) else {
                return Ok(identity_map());
            };
            let cut = self.partly_removed_calls(&old_to_new);
            if cut.is_empty() {
                break (staged, old_to_new);
            }
            if cut.iter().any(|call| !spared_calls.insert(*call)) {
                return Ok(identity_map());
            }
            for members in cut
                .iter()
                .filter_map(|&call| self.live_call_members().nth(call))
            {
                for &member in members {
                    idle.to_mut().remove(&member);
                    for source in collect_upstream_sources_bfs(&self.circuit, member) {
                        if let SignalSource::NodeOut { node, .. } = source {
                            idle.to_mut().remove(&node);
                        }
                    }
                }
            }
            self.retain_whole_calls(idle.to_mut());
        };

        let Ok(staged_compiled) = staged.compile() else {
            return Ok(identity_map());
        };

        let base_regs = replay_initial_regs.unwrap_or_else(|| self.state.registers());
        let reg_map = register_mapping(
            &self.circuit,
            &staged,
            &self.compiled,
            &staged_compiled,
            &old_to_new,
        );
        let mut staged_state = ScalarState::new(&staged_compiled);
        let mut staged_regs = staged_state.registers().to_vec();
        for (old_r, new_r) in reg_map.iter().enumerate() {
            if let Some(nr) = new_r
                && old_r < base_regs.len()
            {
                staged_regs[*nr] = base_regs[old_r];
            }
        }
        if excision_mode == ExcisionMode::VerifiedLocalExcision
            && self.circuit.wire_delay() == WireDelayMode::TicksPerHop
            && let Some(aligned) = align_tph_autonomous_after_prune(
                &self.circuit,
                &self.compiled,
                base_regs,
                &staged,
                &staged_compiled,
                &staged_regs,
                audit,
            )
        {
            staged_regs = aligned;
        }
        if audit.budget_cap_hit {
            return Ok(identity_map());
        }
        if staged_state
            .set_registers(&staged_compiled, &staged_regs)
            .is_err()
        {
            return Ok(identity_map());
        }

        let surviving_eqz_wires: Vec<(usize, usize)> = if comp_targets.is_empty() {
            Vec::new()
        } else {
            let orig_bases = node_out_bases(&self.circuit);
            let staged_bases = node_out_bases(&staged);
            comp_targets
                .iter()
                .filter_map(|target| {
                    let mapped_eqz = old_to_new.get(target.eqz_node.index()).copied().flatten()?;
                    Some((
                        orig_bases[target.eqz_node.index()],
                        staged_bases[mapped_eqz.index()],
                    ))
                })
                .collect()
        };
        if !comp_targets.is_empty()
            && (surviving_eqz_wires.len() != comp_targets.len()
                || comp_targets.iter().any(|t| {
                    old_to_new
                        .get(t.sub_node.index())
                        .copied()
                        .flatten()
                        .is_none()
                }))
        {
            return Ok(identity_map());
        }

        let mut orig_probe_state = if surviving_eqz_wires.is_empty() {
            None
        } else {
            let mut st = ScalarState::new(&self.compiled);
            if st.set_registers(&self.compiled, base_regs).is_err() {
                return Ok(identity_map());
            }
            Some(st)
        };
        let mut orig_pred_buf = vec![0u64; usize::from(self.circuit.num_outputs())];
        let mut staged_pred = vec![0u64; usize::from(staged.num_outputs())];
        let orig_nodes = self.circuit.node_count() as u64;
        let staged_nodes = staged.node_count() as u64;
        let eval_clock = crate::structural::phase_clock::enter_node_eval();
        for (frame_idx, input_frame) in past_inputs.iter().enumerate() {
            let step_evals = staged_nodes.saturating_add(if orig_probe_state.is_some() {
                orig_nodes
            } else {
                0
            });
            if !audit.try_reserve_replay(step_evals) {
                return Ok(identity_map());
            }
            if staged_state
                .step(&staged_compiled, input_frame, &mut staged_pred)
                .is_err()
            {
                return Ok(identity_map());
            }
            if frame_idx < past_predictions.len() && staged_pred != past_predictions[frame_idx] {
                return Ok(identity_map());
            }
            if let Some(ref mut orig_state) = orig_probe_state {
                if orig_state
                    .step(&self.compiled, input_frame, &mut orig_pred_buf)
                    .is_err()
                {
                    return Ok(identity_map());
                }
                for &(orig_wire, staged_wire) in &surviving_eqz_wires {
                    if staged_state.wire_values()[staged_wire]
                        != orig_state.wire_values()[orig_wire]
                    {
                        return Ok(identity_map());
                    }
                }
            }
        }
        drop(eval_clock);

        let l_old = circuit_code_bits_with_tax(&self.circuit, 0, split_code_tax);
        let l_new = circuit_code_bits_with_tax(&staged, 0, split_code_tax);
        if l_new > l_old {
            return Ok(identity_map());
        }

        let live_shifted = (excision_mode == ExcisionMode::VerifiedLocalExcision
            && self.circuit.wire_delay() == WireDelayMode::TicksPerHop)
            .then(|| {
                let live_regs = self.state.registers();
                let mut remapped = ScalarState::new(&staged_compiled).registers().to_vec();
                for (old_r, new_r) in reg_map.iter().enumerate() {
                    if let Some(nr) = new_r
                        && old_r < live_regs.len()
                    {
                        remapped[*nr] = live_regs[old_r];
                    }
                }
                align_tph_autonomous_after_prune(
                    &self.circuit,
                    &self.compiled,
                    live_regs,
                    &staged,
                    &staged_compiled,
                    &remapped,
                    audit,
                )
            })
            .flatten();
        if audit.budget_cap_hit {
            return Ok(identity_map());
        }

        self.recompile_preserving_state(staged, &old_to_new)?;
        if let Some(regs) = live_shifted {
            self.set_registers(&regs)?;
        }
        Ok(old_to_new)
    }

    /// Attempts `M3-E2` verified local pass-through excision on `port`'s mature primary cone.
    ///
    /// Finds a mature primary-cone node `v` and upstream source `x` (`x in UpstreamCone(v)`)
    /// empirically matching over `W_diag` frames, proves formal equivalence (`v === x`) over
    /// `S = ExcisedSubgraph(v, x)` via `ConstLoop(c)` fixed-point binding + exhaustive truth-table
    /// evaluation (or bounded joint-state certification + replay for stateful/`TicksPerHop` cones),
    /// verifies strict MDL reduction `L(C') < L(C)`, and commits atomically preserving state.
    pub fn excise_verified_passthrough_subgraphs(
        &mut self,
        port: u16,
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        past_node_outputs: &[Vec<u64>],
        replay_initial_regs: Option<&[u64]>,
        split_code_tax: bool,
    ) -> Result<Option<Vec<Option<NodeId>>>, SurgeryError> {
        self.excise_verified_passthrough_subgraphs_audited(
            port,
            past_inputs,
            past_predictions,
            past_node_outputs,
            replay_initial_regs,
            split_code_tax,
            &mut SurgeryEvalAudit::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn excise_verified_passthrough_subgraphs_audited(
        &mut self,
        port: u16,
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        past_node_outputs: &[Vec<u64>],
        replay_initial_regs: Option<&[u64]>,
        split_code_tax: bool,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Option<Vec<Option<NodeId>>>, SurgeryError> {
        let w_diag = past_node_outputs.len();
        if w_diag == 0 || past_inputs.len() != w_diag {
            return Ok(None);
        }
        let primary_nodes = primary_cone_nodes(&self.circuit, &self.economy, port);
        let comp_exclusive = comparator_exclusive_nodes(&self.circuit, &self.economy);
        let candidate_cone: BTreeSet<NodeId> =
            primary_nodes.union(&comp_exclusive).copied().collect();
        if candidate_cone.is_empty() {
            return Ok(None);
        }

        let protected: BTreeSet<NodeId> = self
            .economy
            .comparators()
            .iter()
            .flat_map(|c| [c.sub_node, c.eqz_node])
            .collect();
        let mut const_loops_cache = None;
        let mut l_old_cache: Option<f64> = None;
        let mut comp_targets_cache: Option<Vec<ComparatorTarget>> = None;

        // Order candidate `v` by topological output proximity (outermost primary/comp nodes first).
        let mut candidates_v: Vec<NodeId> = candidate_cone
            .iter()
            .copied()
            .filter(|&v| {
                !protected.contains(&v)
                    && self.circuit.nodes().get(v.index()) != Some(&Primitive::Split)
                    && self
                        .economy
                        .nodes()
                        .get(v.index())
                        .is_some_and(|n| n.juvenile_ticks == 0)
            })
            .collect();
        candidates_v.sort_by_key(|v| std::cmp::Reverse(v.index()));

        for v in candidates_v {
            let node_w = self.circuit.node_output_width(v);
            // Collect upstream sources `x` in reversed BFS order, run eligibility + cheap Step-1
            // empirical `W_diag` matching first, and only score/sort if `matched.len() > 1`.
            let mut upstream_sources = collect_upstream_sources_bfs(&self.circuit, v);
            upstream_sources.reverse();
            let mut matched: Vec<(usize, SignalSource, usize)> = Vec::new();
            for (rev_idx, x) in upstream_sources.into_iter().enumerate() {
                if self.circuit.source_width(x) != node_w {
                    continue;
                }
                if let SignalSource::NodeOut { node: u, .. } = x
                    && (u == v
                        || protected.contains(&u)
                        || (primary_nodes.contains(&v) != primary_nodes.contains(&u))
                        || (comp_exclusive.contains(&v) != comp_exclusive.contains(&u))
                        || self
                            .economy
                            .nodes()
                            .get(u.index())
                            .is_some_and(|n| n.juvenile_ticks > 0))
                {
                    continue;
                }

                // Step 1: Empirical W_diag screen.
                let delta_h = match self.circuit.wire_delay() {
                    WireDelayMode::Combinational => {
                        let matched_w = (0..w_diag).all(|t| {
                            let v_val = past_node_outputs[t]
                                .get(v.index())
                                .map(|&val| node_w.normalize(val));
                            let x_val = signal_source_frame_value(
                                x,
                                &past_inputs[t],
                                &past_node_outputs[t],
                                node_w,
                            );
                            v_val.is_some() && v_val == x_val
                        });
                        if !matched_w {
                            continue;
                        }
                        0usize
                    }
                    WireDelayMode::TicksPerHop => {
                        let direct_match = (0..w_diag).all(|t| {
                            let v_val = past_node_outputs[t]
                                .get(v.index())
                                .map(|&val| node_w.normalize(val));
                            let x_val = signal_source_frame_value(
                                x,
                                &past_inputs[t],
                                &past_node_outputs[t],
                                node_w,
                            );
                            v_val.is_some() && v_val == x_val
                        });
                        if direct_match {
                            0usize
                        } else if cone_channel_mask(&self.circuit, x) == 0
                            && source_has_cycle(&self.circuit, x)
                        {
                            let Some(h) = min_hop_distance(&self.circuit, x, v) else {
                                continue;
                            };
                            if h == 0 || h >= w_diag {
                                continue;
                            }
                            let shifted_match = (h..w_diag).all(|t| {
                                let v_val = past_node_outputs[t]
                                    .get(v.index())
                                    .map(|&val| node_w.normalize(val));
                                let x_val = signal_source_frame_value(
                                    x,
                                    &past_inputs[t - h],
                                    &past_node_outputs[t - h],
                                    node_w,
                                );
                                v_val.is_some() && v_val == x_val
                            });
                            if !shifted_match {
                                continue;
                            }
                            h
                        } else {
                            continue;
                        }
                    }
                };
                matched.push((rev_idx, x, delta_h));
            }

            if matched.is_empty() {
                continue;
            }
            let ordered_matches = if matched.len() == 1 {
                matched
                    .into_iter()
                    .map(|(_, x, delta_h)| (x, delta_h))
                    .collect()
            } else {
                self.prioritize_matched_passthrough_sources(v, matched, &protected, split_code_tax)
            };

            let const_loops = const_loops_cache.get_or_insert_with(|| {
                detect_fixed_point_const_loops(&self.circuit, &self.compiled, &self.state, audit)
            });
            if audit.budget_cap_hit {
                return Ok(None);
            }
            let l_old = *l_old_cache.get_or_insert_with(|| {
                circuit_code_bits_with_tax(&self.circuit, 0, split_code_tax)
            });
            let comp_targets = comp_targets_cache.get_or_insert_with(|| self.comparator_targets());

            // Steps 2 & 3: build candidate C', verify equivalence over S, verify strict MDL reduction, commit.
            for (x, delta_h) in ordered_matches {
                if let Some(old_to_new) = self.try_certify_and_commit_passthrough_bypass(
                    v,
                    x,
                    &protected,
                    const_loops,
                    comp_targets,
                    past_inputs,
                    past_predictions,
                    replay_initial_regs,
                    delta_h,
                    l_old,
                    split_code_tax,
                    false,
                    audit,
                )? {
                    return Ok(Some(old_to_new));
                }
                if audit.budget_cap_hit {
                    return Ok(None);
                }
            }
        }

        Ok(None)
    }

    fn prioritize_matched_passthrough_sources<T: Copy>(
        &self,
        v: NodeId,
        matched: Vec<(usize, SignalSource, T)>,
        protected: &BTreeSet<NodeId>,
        split_code_tax: bool,
    ) -> Vec<(SignalSource, T)> {
        let mut scored: Vec<(f64, usize, usize, SignalSource, T)> = matched
            .into_iter()
            .map(|(rev_idx, x, meta)| {
                let (l_new, exc_len) = self
                    .build_passthrough_bypass_candidate(v, x, protected)
                    .map_or((f64::INFINITY, 0), |(staged, _, exc)| {
                        (
                            circuit_code_bits_with_tax(&staged, 0, split_code_tax),
                            exc.len(),
                        )
                    });
                (l_new, exc_len, rev_idx, x, meta)
            })
            .collect();
        scored.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        scored
            .into_iter()
            .map(|(_, _, _, x, meta)| (x, meta))
            .collect()
    }

    fn prioritize_passthrough_sources(
        &self,
        v: NodeId,
        mut upstream_sources: Vec<SignalSource>,
        protected: &BTreeSet<NodeId>,
        split_code_tax: bool,
    ) -> Vec<SignalSource> {
        upstream_sources.reverse();
        let indexed: Vec<(usize, SignalSource, ())> = upstream_sources
            .into_iter()
            .enumerate()
            .map(|(rev_idx, x)| (rev_idx, x, ()))
            .collect();
        self.prioritize_matched_passthrough_sources(v, indexed, protected, split_code_tax)
            .into_iter()
            .map(|(x, ())| x)
            .collect()
    }

    /// Attempts M3-E2 local pass-through excision when `starved_set` threatens a node inside
    /// a primary cone under `ExcisionMode::VerifiedLocalExcision`, preventing destructive primary
    /// cone collapse when a side-arm or pass-through operator starves before `W_diag` completes.
    pub fn excise_verified_passthrough_for_starved_cone(
        &mut self,
        starved_set: &BTreeSet<NodeId>,
        split_code_tax: bool,
    ) -> Result<Option<Vec<Option<NodeId>>>, SurgeryError> {
        self.excise_verified_passthrough_for_starved_cone_audited(
            starved_set,
            split_code_tax,
            &mut SurgeryEvalAudit::default(),
        )
    }

    pub(crate) fn excise_verified_passthrough_for_starved_cone_audited(
        &mut self,
        starved_set: &BTreeSet<NodeId>,
        split_code_tax: bool,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Option<Vec<Option<NodeId>>>, SurgeryError> {
        if starved_set.is_empty() {
            return Ok(None);
        }
        let protected: BTreeSet<NodeId> = self
            .economy
            .comparators()
            .iter()
            .flat_map(|c| [c.sub_node, c.eqz_node])
            .collect();
        let comp_exclusive = comparator_exclusive_nodes(&self.circuit, &self.economy);
        let const_loops =
            detect_fixed_point_const_loops(&self.circuit, &self.compiled, &self.state, audit);
        if audit.budget_cap_hit {
            return Ok(None);
        }
        let l_old = circuit_code_bits_with_tax(&self.circuit, 0, split_code_tax);
        let comp_targets = self.comparator_targets();
        let num_outputs = self.circuit.num_outputs();

        for port in 0..num_outputs {
            let primary_nodes = primary_cone_nodes(&self.circuit, &self.economy, port);
            if primary_nodes.is_empty() || primary_nodes.is_disjoint(starved_set) {
                continue;
            }
            let mut candidates_v: Vec<NodeId> = primary_nodes
                .iter()
                .copied()
                .filter(|&v| {
                    !protected.contains(&v)
                        && self.circuit.nodes().get(v.index()) != Some(&Primitive::Split)
                        && self
                            .economy
                            .nodes()
                            .get(v.index())
                            .is_some_and(|n| n.juvenile_ticks == 0)
                })
                .collect();
            candidates_v.sort_by_key(|v| std::cmp::Reverse(v.index()));

            for v in candidates_v {
                let node_w = self.circuit.node_output_width(v);
                let upstream_sources: Vec<SignalSource> =
                    collect_upstream_sources_bfs(&self.circuit, v)
                        .into_iter()
                        .filter(|&x| self.circuit.source_width(x) == node_w)
                        .collect();
                // Only inspect `v` if `v` itself or its upstream cone contains a starved node.
                let touches_starved = starved_set.contains(&v)
                    || upstream_sources.iter().any(|src| {
                        matches!(src, SignalSource::NodeOut { node, .. } if starved_set.contains(node))
                    });
                if !touches_starved {
                    continue;
                }
                for x in self.prioritize_passthrough_sources(
                    v,
                    upstream_sources,
                    &protected,
                    split_code_tax,
                ) {
                    if let SignalSource::NodeOut { node: u, .. } = x {
                        if u == v
                            || starved_set.contains(&u)
                            || protected.contains(&u)
                            || comp_exclusive.contains(&u)
                            || self
                                .economy
                                .nodes()
                                .get(u.index())
                                .is_some_and(|n| n.juvenile_ticks > 0)
                        {
                            continue;
                        }
                        let x_anc = collect_upstream_sources_bfs(&self.circuit, u);
                        let candidate_excised = self
                            .build_passthrough_bypass_candidate(v, x, &protected)
                            .map(|(_, _, exc)| exc);
                        if x_anc.iter().any(|src| {
                            matches!(src, SignalSource::NodeOut { node, .. }
                                if starved_set.contains(node)
                                    && candidate_excised
                                        .as_ref()
                                        .is_none_or(|exc| !exc.contains(node)))
                        }) {
                            continue;
                        }
                    }
                    if let Some(old_to_new) = self.try_certify_and_commit_passthrough_bypass(
                        v,
                        x,
                        &protected,
                        &const_loops,
                        &comp_targets,
                        &[],
                        &[],
                        None,
                        0,
                        l_old,
                        split_code_tax,
                        true,
                        audit,
                    )? {
                        return Ok(Some(old_to_new));
                    }
                    if audit.budget_cap_hit {
                        return Ok(None);
                    }
                }
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn try_certify_and_commit_passthrough_bypass(
        &mut self,
        v: NodeId,
        x: SignalSource,
        protected: &BTreeSet<NodeId>,
        const_loops: &BTreeMap<NodeId, u64>,
        comp_targets: &[ComparatorTarget],
        past_inputs: &[Vec<u64>],
        past_predictions: &[Vec<u64>],
        replay_initial_regs: Option<&[u64]>,
        delta_h: usize,
        l_old: f64,
        split_code_tax: bool,
        allow_juvenile: bool,
        audit: &mut SurgeryEvalAudit,
    ) -> Result<Option<Vec<Option<NodeId>>>, SurgeryError> {
        // Build candidate bypassed circuit C' and S = ExcisedSubgraph(v, x).
        let Some((staged, old_to_new, excised_set)) =
            self.build_passthrough_bypass_candidate(v, x, protected)
        else {
            return Ok(None);
        };
        if !excised_set.contains(&v) {
            return Ok(None);
        }
        // Never excise juvenile nodes (unless explicitly enabled) or protected comparator nodes.
        if excised_set.iter().any(|n| {
            protected.contains(n)
                || (!allow_juvenile
                    && self
                        .economy
                        .nodes()
                        .get(n.index())
                        .is_some_and(|e| e.juvenile_ticks > 0))
        }) {
            return Ok(None);
        }
        let Ok(staged_compiled) = staged.compile() else {
            return Ok(None);
        };

        // Step 3 pre-filter: strict MDL reduction L(C') < L(C).
        let l_new = circuit_code_bits_with_tax(&staged, 0, split_code_tax);
        if l_new >= l_old {
            return Ok(None);
        }

        // Step 2: Exact functional equivalence certification over S = ExcisedSubgraph(v, x).
        let has_non_const_stateful = excised_set.iter().any(|n| {
            !const_loops.contains_key(n)
                && self
                    .circuit
                    .nodes()
                    .get(n.index())
                    .is_some_and(|p| p.is_stateful())
        });
        let comb_cert = if self.circuit.wire_delay() == WireDelayMode::Combinational {
            certify_combinational_passthrough(&self.circuit, v, x, &excised_set, const_loops)
        } else {
            None
        };

        if comb_cert == Some(false)
            && !has_non_const_stateful
            && cone_channel_mask(&self.circuit, x) != 0
        {
            return Ok(None);
        }

        let reg_map = register_mapping(
            &self.circuit,
            &staged,
            &self.compiled,
            &staged_compiled,
            &old_to_new,
        );
        let live_regs = self.state.registers();
        let mut staged_live_regs = ScalarState::new(&staged_compiled).registers().to_vec();
        for (old_r, new_r) in reg_map.iter().enumerate() {
            if let Some(nr) = new_r
                && old_r < live_regs.len()
            {
                staged_live_regs[*nr] = live_regs[old_r];
            }
        }
        if self.circuit.wire_delay() == WireDelayMode::TicksPerHop
            && let Some(aligned) = align_tph_autonomous_after_prune(
                &self.circuit,
                &self.compiled,
                live_regs,
                &staged,
                &staged_compiled,
                &staged_live_regs,
                audit,
            )
        {
            staged_live_regs = aligned;
        }
        if audit.budget_cap_hit {
            return Ok(None);
        }

        let replay_ok = if let Some(init_regs) = replay_initial_regs {
            let mut staged_start_regs = ScalarState::new(&staged_compiled).registers().to_vec();
            for (old_r, new_r) in reg_map.iter().enumerate() {
                if let Some(nr) = new_r
                    && old_r < init_regs.len()
                {
                    staged_start_regs[*nr] = init_regs[old_r];
                }
            }
            if self.circuit.wire_delay() == WireDelayMode::TicksPerHop
                && let Some(aligned) = align_tph_autonomous_after_prune(
                    &self.circuit,
                    &self.compiled,
                    init_regs,
                    &staged,
                    &staged_compiled,
                    &staged_start_regs,
                    audit,
                )
            {
                staged_start_regs = aligned;
            }
            if audit.budget_cap_hit {
                return Ok(None);
            }
            verify_replay_and_comparators(
                &self.circuit,
                &self.compiled,
                init_regs,
                &staged,
                &staged_compiled,
                &staged_start_regs,
                &old_to_new,
                comp_targets,
                past_inputs,
                past_predictions,
                audit,
            )
        } else {
            true
        };
        if !replay_ok || audit.budget_cap_hit {
            return Ok(None);
        }

        let certified = if comb_cert == Some(true) {
            true
        } else {
            let _ = delta_h;
            let joint_start_orig = replay_initial_regs.unwrap_or(live_regs);
            let joint_start_staged = if let Some(init_regs) = replay_initial_regs {
                let mut regs = ScalarState::new(&staged_compiled).registers().to_vec();
                for (old_r, new_r) in reg_map.iter().enumerate() {
                    if let Some(nr) = new_r
                        && old_r < init_regs.len()
                    {
                        regs[*nr] = init_regs[old_r];
                    }
                }
                if self.circuit.wire_delay() == WireDelayMode::TicksPerHop
                    && let Some(aligned) = align_tph_autonomous_after_prune(
                        &self.circuit,
                        &self.compiled,
                        init_regs,
                        &staged,
                        &staged_compiled,
                        &regs,
                        audit,
                    )
                {
                    regs = aligned;
                }
                if audit.budget_cap_hit {
                    return Ok(None);
                }
                regs
            } else {
                staged_live_regs.clone()
            };
            certify_bounded_joint_state_equivalence(
                &self.circuit,
                &self.compiled,
                joint_start_orig,
                &staged,
                &staged_compiled,
                &joint_start_staged,
                &old_to_new,
                comp_targets,
                audit,
            )
        };

        if !certified || audit.budget_cap_hit {
            return Ok(None);
        }

        // Step 3: Commit state-preserving bypass.
        self.recompile_preserving_state(staged, &old_to_new)?;
        if self.circuit.wire_delay() == WireDelayMode::TicksPerHop {
            self.set_registers(&staged_live_regs)?;
        }
        Ok(Some(old_to_new))
    }
}
