use super::*;

impl ArkheLearner {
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

    /// Rescales remaining `juvenile_ticks` on surviving unpaid-debt juvenile nodes in other
    /// ports `q != port_idx` when a sprout expands port `q`'s causal ancestry cone (e.g. splicing
    /// upstream `Split` nodes on a shared `BoundaryIn`), preserving their debt-amortization budget.
    pub(super) fn rescale_diluted_cross_port_juveniles(
        &mut self,
        port_idx: usize,
        pre_sprout_circuit: &Circuit,
        surviving: &[bool],
    ) {
        let width = self.editable.circuit().width();
        let initial_energy = self.economy_config.initial_energy;
        let max_juv_ceiling =
            observation_horizon_for_width(width, &self.economy_config, &self.growth_config)
                .saturating_mul(2) as u64;
        let num_ports = self.port_states.len();
        for q in 0..num_ports {
            if q == port_idx {
                continue;
            }
            let target = SignalSink::BoundaryOut(q as u16);
            let pre_driven = pre_sprout_circuit.edges().iter().any(|e| e.dst == target);
            let post_driven = self
                .editable
                .circuit()
                .edges()
                .iter()
                .any(|e| e.dst == target);
            if !pre_driven || !post_driven {
                continue;
            }
            let (pre_cone, _) = port_upstream_cone_and_edges(pre_sprout_circuit, q as u16);
            let (post_cone, _) = port_upstream_cone_and_edges(self.editable.circuit(), q as u16);
            if pre_cone.len() <= 1 || post_cone.len() <= pre_cone.len() {
                continue;
            }
            let only_splits_added = post_cone.iter().all(|new_id| {
                let idx = new_id.index();
                surviving.get(idx).copied().unwrap_or(false)
                    || matches!(
                        self.editable.circuit().nodes().get(idx),
                        Some(Primitive::Split)
                    )
            });
            if !only_splits_added {
                continue;
            }
            let pre_len = pre_cone.len() as u64;
            let post_len = post_cone.len() as u64;
            let mut max_port_juv = 0u32;
            for new_id in post_cone {
                let idx = new_id.index();
                if !surviving.get(idx).copied().unwrap_or(false) {
                    continue;
                }
                if self.ledger.debt_paid.get(idx).copied().unwrap_or(false) {
                    continue;
                }
                let Some(node) = self.editable.economy_mut().node_mut(idx) else {
                    continue;
                };
                if node.juvenile_ticks > 0
                    && !node.debt_paid
                    && node.energy > initial_energy
                    && node.description_debt > node.energy
                {
                    let old_j = u64::from(node.juvenile_ticks);
                    let scaled_j = (old_j * post_len).div_ceil(pre_len).min(max_juv_ceiling) as u32;
                    node.juvenile_ticks = node.juvenile_ticks.max(scaled_j);
                    max_port_juv = max_port_juv.max(scaled_j);
                }
            }
            if max_port_juv > 0 {
                self.port_states[q].stage2_mature_at_tick = self.port_states[q]
                    .stage2_mature_at_tick
                    .max(self.tick.saturating_add(u64::from(max_port_juv)));
            }
        }
        self.editable.equalise_call_juvenile_ticks();
    }
}
