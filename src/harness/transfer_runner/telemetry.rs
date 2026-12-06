use serde::{Deserialize, Serialize};

use super::{
    ArkheLearner, EpistemicConservationReport, FiniteStateSpec, M4cTelemetry, PortLanguageOracle,
    label_learner_oracle, verify_epistemic_mdl_conservation,
};
use crate::structural::learner::PortGrowthTelemetry;

/// Per-port target diagnostic observations. Episode-envelope cost remains `None` because the
/// envelope is shared by the complete arm rather than attributable to an individual port.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TargetPortTelemetry {
    pub port: u16,
    #[serde(flatten)]
    pub growth: PortGrowthTelemetry,
    pub replay_ticks_consumed: u64,
    pub episode_envelope_consumed_node_evals: Option<u64>,
    pub locked_at_end: Option<bool>,
    pub post_binding_lock_result: Option<bool>,
    pub post_binding_lock_time: Option<u64>,
}

/// Stage-attributed target observations emitted for each transfer arm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TargetArmTelemetry {
    pub target_macro_sprout_attempts: u64,
    pub target_macro_sprout_accepted: u64,
    pub target_wake_macro_calls: u64,
    pub post_binding_lock_result: Option<bool>,
    pub post_binding_lock_time: Option<u64>,
    pub episode_envelope_cap: Option<u64>,
    /// Whole-arm shared-envelope node evaluations; never summed from per-port observations.
    pub episode_envelope_consumed_node_evals: Option<u64>,
    pub ports: Vec<TargetPortTelemetry>,
}

impl TargetArmTelemetry {
    pub(super) fn from_observations(
        m4c: M4cTelemetry,
        episode_envelope_cap: Option<u64>,
        raw_total_node_evals: u64,
        locked_at_end: bool,
        t_lock: Option<u64>,
        mut ports: Vec<TargetPortTelemetry>,
    ) -> Self {
        let bound = m4c.macro_sprout_accepted > 0;
        let single_port = ports.len() == 1;
        for port in &mut ports {
            let port_bound = port.growth.macro_sprout_accepted > 0;
            port.post_binding_lock_result =
                port_bound.then_some(port.locked_at_end.unwrap_or(false));
            port.post_binding_lock_time =
                if single_port && port_bound && port.locked_at_end == Some(true) {
                    t_lock
                } else {
                    None
                };
            port.episode_envelope_consumed_node_evals = None;
        }
        Self {
            target_macro_sprout_attempts: m4c.macro_sprout_attempts,
            target_macro_sprout_accepted: m4c.macro_sprout_accepted,
            target_wake_macro_calls: m4c.target_wake_macro_calls,
            post_binding_lock_result: bound.then_some(locked_at_end),
            post_binding_lock_time: if bound && locked_at_end { t_lock } else { None },
            episode_envelope_cap,
            episode_envelope_consumed_node_evals: episode_envelope_cap
                .map(|_| raw_total_node_evals),
            ports,
        }
    }

    pub(super) fn capture(
        learner: &ArkheLearner,
        spec: &FiniteStateSpec,
        oracle: &PortLanguageOracle,
        target_ports: &[u16],
        lock: (bool, Option<u64>),
    ) -> Self {
        Self::from_observations(
            learner.m4c_telemetry(),
            learner.max_episode_node_evals(),
            learner.raw_total_node_evals(),
            lock.0,
            lock.1,
            collect_target_port_telemetry(learner, spec, oracle, target_ports),
        )
    }
}

pub(super) fn collect_target_port_telemetry(
    learner: &ArkheLearner,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    target_ports: &[u16],
) -> Vec<TargetPortTelemetry> {
    let labels = label_learner_oracle(learner, spec, oracle);
    target_ports
        .iter()
        .filter_map(|&port| {
            let state = learner.port_states().get(usize::from(port))?;
            Some(TargetPortTelemetry {
                port,
                growth: state.growth_telemetry,
                replay_ticks_consumed: state.growth_telemetry.replay_budget_ticks_consumed,
                episode_envelope_consumed_node_evals: None,
                locked_at_end: labels.oracle_correct_ports.get(usize::from(port)).copied(),
                post_binding_lock_result: None,
                post_binding_lock_time: None,
            })
        })
        .collect()
}

pub(super) fn check_ports_locked(
    learner: &ArkheLearner,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    target_ports: &[u16],
) -> bool {
    let labels = label_learner_oracle(learner, spec, oracle);
    target_ports.iter().all(|&port| {
        labels
            .oracle_correct_ports
            .get(usize::from(port))
            .copied()
            .unwrap_or(false)
    })
}

pub(super) fn check_conservation_err(learner: &mut ArkheLearner, total_ticks: u64) -> f64 {
    let Some(audit) = learner.take_epistemic_audit() else {
        return 0.0;
    };
    let report: EpistemicConservationReport =
        verify_epistemic_mdl_conservation(&audit, learner, total_ticks);
    report
        .flux_mdl_err_bits_per_symbol
        .max(report.energy_flux_err_bits_per_symbol)
}
