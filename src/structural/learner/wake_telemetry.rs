use super::ArkheLearner;
use crate::structural::growth::{BudgetExhaustionSource, GrowthEvalAudit, SproutTelemetry};
use crate::structural::surgery::SurgeryEvalAudit;

impl ArkheLearner {
    /// Adds one port's Stage-2 observations, over every band, to its telemetry.
    pub(super) fn absorb_stage2_observations(
        &mut self,
        port: usize,
        parts: [&SproutTelemetry; 3],
        cap_hit: bool,
    ) {
        let mut observed = SproutTelemetry::default();
        for part in parts {
            observed.add_observations(part);
        }
        if cap_hit {
            observed.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        }
        self.port_states[port]
            .growth_telemetry
            .absorb_sprout(&observed);
    }

    /// Adds the lag bounds of `parts` to the learner's total and its per-site split.
    pub(super) fn record_lag_bounds<const N: usize>(&mut self, parts: [&SproutTelemetry; N]) {
        for part in parts {
            self.lag_horizon_bound += part.lag_horizon_bound;
            self.sites.add_lag(&part.sites);
        }
    }

    /// Counts `max_nodes` blocks that `sprout_blocked_max_nodes` never receives.
    pub(super) fn record_masked_blocks<const N: usize>(
        &mut self,
        dropped: u64,
        parts: [&SproutTelemetry; N],
    ) {
        self.sites.max_nodes_block_masked += dropped
            + parts
                .map(|p| p.sites.max_nodes_block_masked)
                .iter()
                .sum::<u64>();
    }

    pub(super) fn record_port_stage2_eval_consumption(
        &mut self,
        port: usize,
        audit: &GrowthEvalAudit,
    ) {
        self.absorb_gate_rejections(audit);
        let telemetry = &mut self.port_states[port].growth_telemetry;
        telemetry.candidate_replay_node_evals += audit.candidate_replay_node_evals;
        telemetry.sensitivity_node_evals += audit.sensitivity_node_evals;
        telemetry
            .stage2_eval_caps
            .observe(audit.max_additional_node_evals, audit.total_evals());
        self.m4c_telemetry
            .stage2_eval_caps
            .observe(audit.max_additional_node_evals, audit.total_evals());
    }

    pub(super) fn record_port_stage3_eval_consumption(
        &mut self,
        port: usize,
        audit: &GrowthEvalAudit,
    ) {
        self.absorb_gate_rejections(audit);
        let telemetry = &mut self.port_states[port].growth_telemetry;
        telemetry.candidate_replay_node_evals += audit.candidate_replay_node_evals;
        telemetry.sensitivity_node_evals += audit.sensitivity_node_evals;
        telemetry
            .stage3_eval_caps
            .observe(audit.max_additional_node_evals, audit.total_evals());
        self.m4c_telemetry
            .stage3_eval_caps
            .observe(audit.max_additional_node_evals, audit.total_evals());
    }

    pub(super) fn record_port_surgery_eval_consumption(
        &mut self,
        port: usize,
        audit: &SurgeryEvalAudit,
    ) {
        let telemetry = &mut self.port_states[port].growth_telemetry;
        telemetry.candidate_replay_node_evals += audit.replay_node_evals;
        telemetry.sensitivity_node_evals += audit.sensitivity_node_evals;
        telemetry.surgery_eval_caps.observe(
            audit.max_additional_node_evals,
            audit
                .replay_node_evals
                .saturating_add(audit.sensitivity_node_evals),
        );
        self.m4c_telemetry.surgery_eval_caps.observe(
            audit.max_additional_node_evals,
            audit
                .replay_node_evals
                .saturating_add(audit.sensitivity_node_evals),
        );
    }

    pub(super) fn record_surgery_eval_consumption(&mut self, audit: &SurgeryEvalAudit) {
        self.m4c_telemetry.surgery_eval_caps.observe(
            audit.max_additional_node_evals,
            audit
                .replay_node_evals
                .saturating_add(audit.sensitivity_node_evals),
        );
    }
}
