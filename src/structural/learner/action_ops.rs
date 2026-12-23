//! Interventional state on the Wake path (DR #69.2, #69.4).

use super::*;
use crate::structural::action::{
    ActionMode, HypothesisArm, HypothesisStatus, InterventionalState, PortLaw, Refutation,
};

impl ArkheLearner {
    /// Gives the learner interventional state (or removes it with [`ActionMode::Disabled`]).
    ///
    /// # Panics
    ///
    /// Panics if a circuit edge drives an action port: circuits learn no action policy.
    pub fn set_action_mode(&mut self, mode: ActionMode) {
        let circuit = self.editable.circuit();
        let num_outputs = circuit.num_outputs();
        assert!(
            circuit
                .edges()
                .iter()
                .all(|e| !matches!(e.dst, SignalSink::BoundaryOut(p) if p >= num_outputs)),
            "no edge may drive an action port"
        );
        let window = self.effective_diag_window();
        self.actions = (mode != ActionMode::Disabled).then(|| {
            let ports = (0..num_outputs)
                .map(|p| PortLaw::new(circuit.output_width(p), window))
                .collect();
            Box::new(InterventionalState::new(mode, ports))
        });
    }

    /// Mode of the interventional state.
    #[must_use]
    pub fn action_mode(&self) -> ActionMode {
        self.actions
            .as_ref()
            .map_or(ActionMode::Disabled, |s| s.mode)
    }

    /// Hypotheses currently under test.
    #[must_use]
    pub fn hypothesis_status(&self) -> Vec<HypothesisStatus> {
        self.actions.as_ref().map_or_else(Vec::new, |s| s.status())
    }

    /// Every refuting test of the episode.
    #[must_use]
    pub fn refutations(&self) -> &[Refutation] {
        self.actions.as_ref().map_or(&[], |s| &s.refutations)
    }

    /// Lock tick (1-based observed tick) of `port` under the evidence law.
    #[must_use]
    pub fn port_lock_tick(&self, port: u16) -> Option<u64> {
        let state = self.actions.as_ref()?;
        state.ports.get(usize::from(port))?.lock.t_lock()
    }

    /// `(refutation_span_unbounded, cones lost before a verdict)` summed over ports.
    #[must_use]
    pub fn refutation_counters(&self) -> (u64, u64) {
        let ports = self.actions.iter().flat_map(|s| &s.ports);
        ports.fold((0, 0), |(u, l), law| {
            (u + law.span_unbounded(), l + law.lost)
        })
    }

    /// Whether a tested cone of `port` reads an overridden sample on the current tick.
    pub(super) fn port_on_do_tick(&self, port: u16) -> bool {
        self.actions
            .as_ref()
            .is_some_and(|s| port < 64 && (s.do_ports >> port) & 1 == 1)
    }

    /// [`Self::observe_wake`] followed by the lock law and the refutation tests.
    pub(super) fn observe_with_actions(
        &mut self,
        truth: &[u64],
        budget: &mut TickBudget,
    ) -> Option<f64> {
        let Some(mut state) = self.actions.take() else {
            return self.observe_wake(truth, budget);
        };
        let predictions = self
            .pending_prediction
            .as_ref()
            .expect("observe called with pending prediction")
            .0
            .clone();
        let editable = &self.editable;
        let wires = editable.state().wire_values();
        let inputs = editable.compiled().node_input_wires();
        let pending = state.begin_tick(
            editable.circuit(),
            editable.economy().comparators(),
            self.economy_config.split_code_tax,
            editable.economy().masked_ports(),
            |port, arm| match arm {
                HypothesisArm::Cone => predictions[usize::from(port)],
                HypothesisArm::Primary(sub) => wires[inputs[sub.index()][0]],
                HypothesisArm::Alt(sub) => wires[inputs[sub.index()][1]],
            },
        );
        // `observe_wake` reads `do_ports` while it updates the comparator windows.
        let do_ports = state.do_ports;
        self.actions = Some(state);
        let flux = self.observe_wake(truth, budget);
        let mut state = self.actions.take().expect("interventional state");
        debug_assert_eq!(state.do_ports, do_ports);
        let circuit = self.editable.circuit();
        state.finish_tick(&pending, truth, |port| circuit.output_width(port));
        for (p, law) in state.ports.iter_mut().enumerate() {
            if p < 64 && (pending.masked >> p) & 1 == 1 {
                continue;
            }
            let port = p as u16;
            let tick = self.tick;
            law.lock.observe(tick, predictions[p], truth[p], || {
                self.lock_growth_guard(port)
            });
        }
        self.actions = Some(state);
        flux
    }
}
