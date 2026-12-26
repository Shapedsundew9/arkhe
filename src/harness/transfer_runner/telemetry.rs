use serde::{Deserialize, Serialize};

use super::{
    ArkheLearner, EpistemicConservationReport, FiniteStateSpec, M4cTelemetry, PortLanguageOracle,
    label_learner_oracle, verify_epistemic_mdl_conservation,
};
use crate::harness::t4_tasks::worst_conservation_err;
use crate::harness::transfer_runner::PairedTransferCaseOutcome;
use crate::structural::learner::PortGrowthTelemetry;

/// Per-port target diagnostic observations. Episode-envelope cost remains `None` because the
/// envelope is shared by the complete arm rather than attributable to an individual port.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TargetPortTelemetry {
    pub port: u16,
    #[serde(flatten)]
    pub growth: Option<PortGrowthTelemetry>,
    pub replay_ticks_consumed: Option<u64>,
    pub episode_envelope_consumed_node_evals: Option<u64>,
    pub locked_at_end: Option<bool>,
    pub post_binding_lock_result: Option<bool>,
    pub post_binding_lock_time: Option<u64>,
}

/// Stage-attributed target observations emitted for each transfer arm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TargetArmTelemetry {
    /// Number of target macro candidate attempts.
    pub target_macro_sprout_attempts: u64,
    /// Number of target macro candidates committed as structural edits.
    pub target_macro_sprout_accepted: u64,
    /// Number of call nodes added to the target circuit, not observed runtime invocations.
    pub target_wake_macro_calls: u64,
    pub post_binding_lock_result: Option<bool>,
    pub post_binding_lock_time: Option<u64>,
    pub episode_envelope_cap: Option<u64>,
    /// Whole-arm shared-envelope node evaluations; never summed from per-port observations.
    pub episode_envelope_consumed_node_evals: Option<u64>,
    pub ports: Vec<TargetPortTelemetry>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct PostBindingPortLock {
    pub port: u16,
    pub result: Option<bool>,
    pub time: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct PostBindingLockTrace {
    pub result: Option<bool>,
    pub time: Option<u64>,
    pub ports: Vec<PostBindingPortLock>,
    last_observed_epoch: Option<u64>,
}

pub(super) type ConsistencyLockOutcome = (Option<u64>, bool, Option<u64>, PostBindingLockTrace);

impl PostBindingLockTrace {
    pub(super) fn new(target_ports: &[u16]) -> Self {
        Self {
            result: None,
            time: None,
            ports: target_ports
                .iter()
                .copied()
                .map(|port| PostBindingPortLock {
                    port,
                    result: None,
                    time: None,
                })
                .collect(),
            last_observed_epoch: None,
        }
    }

    pub(super) fn observe_if_structure_changed(
        &mut self,
        learner: &ArkheLearner,
        spec: &FiniteStateSpec,
        oracle: &PortLanguageOracle,
    ) {
        let epoch = learner.editable().structure_epoch();
        if learner.m4c_telemetry().macro_sprout_accepted > 0
            && self.last_observed_epoch != Some(epoch)
        {
            self.observe(learner, spec, oracle);
            self.last_observed_epoch = Some(epoch);
        }
    }

    pub(super) fn observe(
        &mut self,
        learner: &ArkheLearner,
        spec: &FiniteStateSpec,
        oracle: &PortLanguageOracle,
    ) {
        let labels = label_learner_oracle(learner, spec, oracle);
        let results: Vec<_> = self
            .ports
            .iter()
            .map(|port| {
                labels
                    .oracle_correct_ports
                    .get(usize::from(port.port))
                    .copied()
            })
            .collect();
        self.observe_results(learner, &results);
        self.last_observed_epoch = Some(learner.editable().structure_epoch());
    }

    fn observe_results(&mut self, learner: &ArkheLearner, results: &[Option<bool>]) {
        let now = learner.compute_ledger().total_substrate_ticks();
        if learner.m4c_telemetry().macro_sprout_accepted > 0 {
            let arm_result = results
                .iter()
                .try_fold(true, |all, result| result.map(|locked| all && locked));
            self.result = arm_result;
            match arm_result {
                Some(true) if self.time.is_none() => self.time = Some(now),
                Some(false) => self.time = None,
                _ => {}
            }
        }

        for (port_idx, port) in self.ports.iter_mut().enumerate() {
            let bound = learner
                .port_states()
                .get(usize::from(port.port))
                .is_some_and(|state| state.growth_telemetry.macro_sprout_accepted > 0);
            if !bound {
                port.result = None;
                port.time = None;
                continue;
            }
            port.result = results.get(port_idx).copied().flatten();
            match port.result {
                Some(true) if port.time.is_none() => port.time = Some(now),
                Some(false) => port.time = None,
                _ => {}
            }
        }
    }
}

impl TargetArmTelemetry {
    pub(super) fn from_observations(
        m4c: M4cTelemetry,
        episode_envelope_cap: Option<u64>,
        raw_total_node_evals: u64,
        post_binding: &PostBindingLockTrace,
        mut ports: Vec<TargetPortTelemetry>,
    ) -> Self {
        let bound = m4c.macro_sprout_accepted > 0;
        for port in &mut ports {
            let port_bound = port
                .growth
                .as_ref()
                .is_some_and(|growth| growth.macro_sprout_accepted > 0);
            let trace = post_binding
                .ports
                .iter()
                .find(|trace| trace.port == port.port);
            port.post_binding_lock_result = if port_bound {
                trace.and_then(|trace| trace.result)
            } else {
                None
            };
            port.post_binding_lock_time = if port_bound {
                trace.and_then(|trace| trace.time)
            } else {
                None
            };
            port.episode_envelope_consumed_node_evals = None;
        }
        Self {
            target_macro_sprout_attempts: m4c.macro_sprout_attempts,
            target_macro_sprout_accepted: m4c.macro_sprout_accepted,
            target_wake_macro_calls: m4c.target_wake_macro_calls,
            post_binding_lock_result: if bound { post_binding.result } else { None },
            post_binding_lock_time: if bound { post_binding.time } else { None },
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
        post_binding: &PostBindingLockTrace,
    ) -> Self {
        let labels = label_learner_oracle(learner, spec, oracle);
        let results: Vec<_> = target_ports
            .iter()
            .map(|&port| labels.oracle_correct_ports.get(usize::from(port)).copied())
            .collect();
        Self::capture_observed(learner, target_ports, &results, post_binding)
    }

    pub(super) fn capture_observed(
        learner: &ArkheLearner,
        target_ports: &[u16],
        port_results: &[Option<bool>],
        post_binding: &PostBindingLockTrace,
    ) -> Self {
        Self::from_observations(
            learner.m4c_telemetry(),
            learner.max_episode_node_evals(),
            learner.raw_total_node_evals(),
            post_binding,
            collect_target_port_telemetry_observed(learner, target_ports, port_results),
        )
    }
}

fn collect_target_port_telemetry_observed(
    learner: &ArkheLearner,
    target_ports: &[u16],
    port_results: &[Option<bool>],
) -> Vec<TargetPortTelemetry> {
    target_ports
        .iter()
        .enumerate()
        .map(|(index, &port)| {
            let state = learner.port_states().get(usize::from(port));
            TargetPortTelemetry {
                port,
                growth: state.map(|state| state.growth_telemetry),
                replay_ticks_consumed: state
                    .map(|state| state.growth_telemetry.replay_budget_ticks_consumed),
                episode_envelope_consumed_node_evals: None,
                locked_at_end: port_results.get(index).copied().flatten(),
                post_binding_lock_result: None,
                post_binding_lock_time: None,
            }
        })
        .collect()
}

#[cfg(test)]
pub(super) fn observe_post_binding_results(
    trace: &mut PostBindingLockTrace,
    learner: &ArkheLearner,
    results: &[Option<bool>],
) {
    trace.observe_results(learner, results);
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

impl PairedTransferCaseOutcome {
    /// `arms` raised to the conservation error of the source episodes `source_a` and `source_b`;
    /// NaN if any is missing.
    pub(crate) fn with_source_conservation_err(&self, arms: f64) -> f64 {
        worst_conservation_err(
            arms,
            std::iter::once(&self.source_a)
                .chain(&self.source_b)
                .map(|source| source.conservation_err),
        )
    }
}
