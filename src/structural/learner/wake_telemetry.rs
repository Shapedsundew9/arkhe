use super::ArkheLearner;
use crate::structural::growth::GrowthEvalAudit;
use crate::structural::surgery::SurgeryEvalAudit;

impl ArkheLearner {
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
