//! Query Types 1 and 2 and the random ablation (DR #69.4; plan §2.1(3)).

use crate::substrate::{CompiledCircuit, ScalarState};

use super::HypothesisArm;

/// Value of one arm of `port` after a step.
pub(crate) fn arm_value(
    compiled: &CompiledCircuit,
    state: &ScalarState,
    outputs: &[u64],
    port: u16,
    arm: HypothesisArm,
) -> u64 {
    let wire =
        |node: usize, input: usize| state.wire_values()[compiled.node_input_wires()[node][input]];
    match arm {
        HypothesisArm::Cone => outputs[usize::from(port)],
        HypothesisArm::Primary(sub) => wire(sub.index(), 0),
        HypothesisArm::Alt(sub) => wire(sub.index(), 1),
    }
}

/// Rolls a copy of `state` forward `steps` ticks, feeding `first` and then its own predictions, and
/// returns the values of `arms` on `port` after each step (`result[k]` is `k + 1` ticks ahead).
pub(crate) fn roll_forward(
    compiled: &CompiledCircuit,
    state: &ScalarState,
    first: Vec<u64>,
    steps: u32,
    port: u16,
    arms: &[HypothesisArm],
) -> Vec<Vec<u64>> {
    let mut state = state.clone();
    let mut input = first;
    let mut outputs = vec![0u64; usize::from(compiled.num_outputs())];
    (0..steps)
        .map(|_| {
            state
                .step(compiled, &input, &mut outputs)
                .expect("planner step");
            input.clone_from(&outputs);
            arms.iter()
                .map(|&arm| arm_value(compiled, &state, &outputs, port, arm))
                .collect()
        })
        .collect()
}
