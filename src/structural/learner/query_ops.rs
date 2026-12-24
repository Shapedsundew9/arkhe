//! Query inputs of M6 (DR #70.12): channels without a prediction port.

use super::*;

impl ArkheLearner {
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
