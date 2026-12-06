use super::ArkheLearner;
use crate::structural::growth::GrowthEvalAudit;
use crate::structural::surgery::SurgeryEvalAudit;

impl ArkheLearner {
    pub(super) fn record_port_growth_eval_consumption(
        &mut self,
        port: usize,
        audit: &GrowthEvalAudit,
    ) {
        let telemetry = &mut self.port_states[port].growth_telemetry;
        telemetry.candidate_replay_node_evals += audit.candidate_replay_node_evals;
        telemetry.sensitivity_node_evals += audit.sensitivity_node_evals;
    }

    pub(super) fn record_port_surgery_eval_consumption(
        &mut self,
        port: usize,
        audit: &SurgeryEvalAudit,
    ) {
        let telemetry = &mut self.port_states[port].growth_telemetry;
        telemetry.candidate_replay_node_evals += audit.replay_node_evals;
        telemetry.sensitivity_node_evals += audit.sensitivity_node_evals;
    }
}
