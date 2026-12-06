use serde::{Deserialize, Serialize};

use crate::structural::growth::{
    BudgetExhaustionSource, CandidateRejectionTelemetry, SproutTelemetry,
};

/// Cumulative target-growth observations attributable to one output port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PortGrowthTelemetry {
    pub macro_sprout_attempts: u64,
    pub macro_sprout_accepted: u64,
    /// Number of `MacroNode::Call` sites added, not observed runtime invocations.
    pub target_wake_macro_calls: u64,
    pub macro_candidate_evals: u64,
    pub replay_budget_ticks_consumed: u64,
    pub candidate_replay_node_evals: u64,
    pub sensitivity_node_evals: u64,
    pub sprout_blocked_max_nodes: u64,
    pub candidate_undecidable: u64,
    pub candidate_list_truncated: u64,
    pub lag_horizon_bound: u64,
    pub ring_period_bound: u64,
    pub lag_deepening_steps: u64,
    pub sprout_budget_exhausted: u64,
    pub replay_budget_exhausted: u64,
    pub eval_cap_exhausted: u64,
    pub episode_envelope_exhausted: u64,
    pub surgery_cap_exhausted: u64,
    pub candidate_rejections: CandidateRejectionTelemetry,
}

impl PortGrowthTelemetry {
    pub(super) fn absorb_sprout(&mut self, other: &SproutTelemetry) {
        self.macro_sprout_attempts += other.macro_sprout_attempts;
        self.macro_candidate_evals += other.macro_candidate_evals;
        self.sprout_blocked_max_nodes += other.sprout_blocked_max_nodes;
        self.candidate_undecidable += other.candidate_undecidable;
        self.candidate_list_truncated += other.candidate_list_truncated;
        self.lag_horizon_bound += other.lag_horizon_bound;
        self.ring_period_bound += other.ring_period_bound;
        self.lag_deepening_steps += other.lag_deepening_steps;
        self.sprout_budget_exhausted += other.sprout_budget_exhausted;
        self.replay_budget_exhausted += other.replay_budget_exhausted;
        self.eval_cap_exhausted += other.eval_cap_exhausted;
        self.episode_envelope_exhausted += other.episode_envelope_exhausted;
        self.surgery_cap_exhausted += other.surgery_cap_exhausted;
        if let Some(rejections) = other.candidate_rejections {
            self.candidate_rejections.add(&rejections);
        }
    }

    pub(super) fn record_budget_exhausted(&mut self, source: BudgetExhaustionSource) {
        self.sprout_budget_exhausted += 1;
        match source {
            BudgetExhaustionSource::ReplayBudget => self.replay_budget_exhausted += 1,
            BudgetExhaustionSource::EvalCap => self.eval_cap_exhausted += 1,
            BudgetExhaustionSource::EpisodeEnvelope => self.episode_envelope_exhausted += 1,
            BudgetExhaustionSource::SurgeryCap => self.surgery_cap_exhausted += 1,
        }
    }
}
