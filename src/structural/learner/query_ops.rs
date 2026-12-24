//! Query tasks of M6 (DR #70.12): the Type 3 coverage query (plan §2.1(3)) and the query inputs,
//! channels without a prediction port.

use rand_core::Rng;

use super::*;
use crate::env::interactive::ActionFrame;
use crate::structural::action::ActionMode;

impl ArkheLearner {
    /// Plans one query tick: a query on every tick while port 0 holds the evidence lock, passive
    /// before it. No corroboration stop and no node evals.
    ///
    /// `I` sends the least-observed symbol, ties by the seeded RNG; `I-Rand` a uniform one, under
    /// the query count of `I` ([`Self::set_action_budget`]). Only issued queries are counted, which
    /// is the Level 1 reading of plan §2.1(3): counting passive zeros would send `q = 1` for
    /// hundreds of ticks at `k = 1`, which the query-blind law `s + 1` fits. Issued counts give
    /// random balanced blocks of `2^k`.
    pub fn plan_query(&mut self) -> ActionFrame {
        let Some(state) = self.actions.as_mut() else {
            return ActionFrame::Passive;
        };
        if state.ports[0].lock.t_lock().is_none()
            || state
                .action_budget
                .is_some_and(|b| state.actions_taken >= b)
        {
            return ActionFrame::Passive;
        }
        let width = self.editable.circuit().input_width(state.actionable[0]);
        state.query_counts.resize(1 << width.bits(), 0);
        let symbol = if state.mode == ActionMode::RandomExploratory {
            width.normalize(state.rng.next_u64())
        } else {
            let least = state.query_counts.iter().min().copied().unwrap_or(0);
            let found: Vec<u64> = (0..)
                .zip(&state.query_counts)
                .filter_map(|(symbol, &n)| (n == least).then_some(symbol))
                .collect();
            found[state.rng.next_u64() as usize % found.len()]
        };
        state.query_counts[symbol as usize] += 1;
        state.actions_taken += 1;
        ActionFrame::QuerySymbols(vec![symbol])
    }

    /// Queries issued per symbol.
    #[must_use]
    pub fn query_counts(&self) -> &[u64] {
        self.actions.as_ref().map_or(&[], |s| &s.query_counts)
    }

    /// `(port, tests that received an index)` over the ports that have one (DR #69.4).
    #[must_use]
    pub fn tests_started(&self) -> Vec<(u16, u32)> {
        let ports = self.actions.iter().flat_map(|s| &s.ports);
        (0u16..)
            .zip(ports.map(|law| law.tests_started()))
            .filter(|&(_, n)| n > 0)
            .collect()
    }

    /// Dreaming takes `q = 0`. A query input is a channel without a prediction port on a circuit
    /// that has action ports, so loop-back never overwrites it and it would keep its last wake
    /// value. Circuits without action ports are unchanged; `S-B` replay keeps the recorded value.
    pub(super) fn silence_query_inputs(&self, input: &mut [u64]) {
        let circuit = self.editable.circuit();
        if circuit.action_output_count() > 0 {
            let num_out = usize::from(circuit.num_outputs());
            input.iter_mut().skip(num_out).for_each(|v| *v = 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::substrate::{Circuit, SignalSource};

    const RECORDED: u64 = 2;

    fn width() -> Width {
        Width::new(2).unwrap()
    }

    /// Channel 1 drives a delay into port 0, so the register shows what channel 1 fed.
    fn learner(action_ports: u16) -> ArkheLearner {
        let mut circuit = Circuit::new(width(), 2, 1, WireDelayMode::Combinational)
            .with_action_outputs(action_ports);
        let delay = circuit.add_node(Primitive::Delay { init: 0 });
        let into = SignalSink::NodeIn {
            node: delay,
            port: 0,
        };
        circuit.connect(SignalSource::BoundaryIn(1), into);
        let out = SignalSource::NodeOut {
            node: delay,
            port: 0,
        };
        circuit.connect(out, SignalSink::BoundaryOut(0));
        let editable =
            EditableCircuit::new(circuit, EconomyConfig::default()).expect("editable circuit");
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0))
                .expect("learner");
        learner.set_prev_observed_frame(&[1, RECORDED]);
        learner
    }

    #[test]
    fn dreaming_takes_a_zero_query_and_keeps_other_inputs() {
        for (action_ports, fed) in [(1, 0), (0, RECORDED)] {
            let mut dream = learner(action_ports);
            dream.run_offline_loopback(4);
            assert_eq!(dream.editable().state().registers(), [fed]);

            let mut input = [3, RECORDED];
            dream.silence_query_inputs(&mut input);
            assert_eq!(input, [3, fed], "predicted channels are never touched");
        }
    }

    #[test]
    fn replay_keeps_the_recorded_query() {
        let mut learner = learner(1);
        let mut budget = TickBudget::new(u64::MAX);
        for _ in 0..4 {
            let _ = learner.predict_wake(&mut budget);
            let _ = learner.observe_wake(&[1, RECORDED], &mut budget);
        }
        learner
            .editable
            .economy_mut()
            .set_phase(ExecutionPhase::Sleep);
        let replay = learner.run_sleep_step1_fact_replay(
            SleepSchedule::ConsistencyReplay,
            2,
            2,
            1,
            2,
            &[true, false],
        );
        assert_eq!(replay.recorded_replay_frames.len(), 2);
        for frame in replay.recorded_replay_frames {
            assert_eq!(frame.input_buf[1], RECORDED);
        }
    }
}
