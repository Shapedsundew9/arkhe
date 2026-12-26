use crate::structural::SiteCounters;
use serde::{Deserialize, Serialize};

use crate::structural::growth::{
    BudgetExhaustionSource, CandidateRejectionTelemetry, SproutTelemetry,
};

/// Observed remaining candidate/surgery eval caps and work at their actual call sites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedEvalCapTelemetry {
    pub observations: u64,
    pub bounded_observations: u64,
    pub unbounded_observations: u64,
    pub min_cap: Option<u64>,
    pub max_cap: Option<u64>,
    pub last_cap: Option<u64>,
    pub last_node_evals_consumed: u64,
    pub max_node_evals_consumed: u64,
}

impl DerivedEvalCapTelemetry {
    pub(super) fn observe(&mut self, cap: Option<u64>, node_evals_consumed: u64) {
        self.observations = self.observations.saturating_add(1);
        match cap {
            Some(cap) => {
                self.bounded_observations = self.bounded_observations.saturating_add(1);
                self.min_cap = Some(self.min_cap.map_or(cap, |old| old.min(cap)));
                self.max_cap = Some(self.max_cap.map_or(cap, |old| old.max(cap)));
                self.last_cap = Some(cap);
            }
            None => {
                self.unbounded_observations = self.unbounded_observations.saturating_add(1);
                self.last_cap = None;
            }
        }
        self.last_node_evals_consumed = node_evals_consumed;
        self.max_node_evals_consumed = self.max_node_evals_consumed.max(node_evals_consumed);
    }
}

/// Cumulative target-growth observations attributable to one output port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PortGrowthTelemetry {
    /// Event-driven search of this port (DR #74 D4); absent while the switch is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_search: Option<super::EventSearchTelemetry>,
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
    /// Wake ticks on which growth of this port was suspended by an override in `obs_window`.
    #[serde(default, skip_serializing_if = "crate::structural::sleep::is_zero")]
    pub masked_port_growth_suspended_ticks: u64,
    #[serde(default)]
    pub stage2_eval_caps: DerivedEvalCapTelemetry,
    #[serde(default)]
    pub stage3_eval_caps: DerivedEvalCapTelemetry,
    #[serde(default)]
    pub surgery_eval_caps: DerivedEvalCapTelemetry,
    /// Per-site lag split and masked `max_nodes` blocks.
    #[serde(flatten)]
    pub sites: SiteCounters,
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
        self.sites.add(&other.sites);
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
