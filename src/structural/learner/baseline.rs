use super::*;

impl PredictorBaseline for ArkheLearner {
    fn name(&self) -> &str {
        "ArkheM1"
    }

    fn predict(&mut self, _budget: &mut TickBudget) -> Vec<u64> {
        let _clock = phase_clock::enter(Phase::OtherWake);
        self.predict_wake(_budget)
    }

    fn observe(&mut self, truth: &[u64], budget: &mut TickBudget) -> Option<f64> {
        let _clock = phase_clock::enter(Phase::OtherWake);
        self.observe_with_actions(truth, budget)
    }

    fn best_circuit(&self) -> Option<&Circuit> {
        Some(self.editable.circuit())
    }

    fn split_code_tax(&self) -> bool {
        self.economy_config.split_code_tax
    }

    fn m1_telemetry(&self) -> Option<ArkheM1Telemetry> {
        Some(telemetry_ref(self))
    }
}

fn telemetry_ref(learner: &ArkheLearner) -> ArkheM1Telemetry {
    learner.telemetry()
}

impl ArkheLearner {
    #[inline]
    pub(super) fn effective_diag_window(&self) -> usize {
        effective_diagnostic_window(self.editable.circuit().width(), &self.growth_config)
    }

    #[inline]
    pub(super) fn obs_horizon(&self) -> usize {
        observation_horizon_for_width(
            self.editable.circuit().width(),
            &self.economy_config,
            &self.growth_config,
        )
    }
}
