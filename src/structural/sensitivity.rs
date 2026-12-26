//! Counterfactual causal sensitivity and modular-identity input gating.

#[path = "sensitivity_ancestry.rs"]
mod sensitivity_ancestry;
pub use sensitivity_ancestry::{
    assemble_causal_ancestry, assemble_causal_ancestry_sleep_masked,
    assemble_causal_ancestry_with_comparators, ring_identity_input_weights,
};

use std::fmt;

#[path = "sensitivity_tree.rs"]
mod sensitivity_tree;

use crate::rng::{SeedBank, StreamDomain};
#[cfg(test)]
use crate::substrate::Primitive;
use crate::substrate::{Circuit, CompiledCircuit, NodeId, ScalarState, SignalSource, Width};
pub(crate) use sensitivity_tree::{SensitivityCache, counterfactual_sensitivity_cached};
use sensitivity_tree::{
    SensitivityScratch, SensitivityWiring, build_sensitivity_wiring, candidate_values,
    collect_node_cone, eval_algebraic_tree_cone, eval_comb_op, fill_exact_candidate_values,
    fill_exact_candidate_values_vec,
};

/// Maximum bit-width $k$ for which counterfactual sensitivity enumerates all $2^k - 1$
/// alternative symbols exhaustively instead of drawing `sample_count` random alternatives.
pub const EXACT_SENSITIVITY_MAX_BITS: u8 = 4;

/// Maximum bit-width $k$ for which reconvergent or chained non-bijective cones fall back to
/// exhaustive $2^k - 1$ counterfactual enumeration instead of deterministic sampling (`DR #66`, `UMQ-4`).
pub const EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS: u8 = 8;

/// Evaluation policy for counterfactual sensitivity when $k > \text{EXACT\_SENSITIVITY\_MAX\_BITS}$ (`DR #66`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SensitivityEvaluationMode {
    /// Production M5 exact mode: 1-pass algebraic tree fast-path for $k > 4$, plus exact
    /// $2^k - 1$ enumeration on reconvergent/chained cones up to `EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS` ($k = 8$).
    #[default]
    ExactAlgebraicAndReconvergentK8,
    /// Legacy sampled override (`sample_count` probes for all $k > 4$), exposed strictly for
    /// Phase 2's `exact` vs `sampled(8)` variance/runtime audit on `4_000..=4_099`.
    SampledAboveMaxBitsOverride,
}

/// Sensitivity of each circuit node to output ports and synchronous-register latches.
#[derive(Clone, Debug, PartialEq)]
pub struct SensitivitySnapshot {
    /// `output_by_node[node][port]` is the fraction of counterfactual node values changing that output.
    pub output_by_node: Vec<Vec<f64>>,
    /// `latch_by_node[node][register]` is the fraction changing that register's next input.
    pub latch_by_node: Vec<Vec<f64>>,
}

/// Target-specific causal ancestry shares for output ports and next-tick register state.
#[derive(Clone, Debug, PartialEq)]
pub struct CausalAncestry {
    /// Node shares for each output port.
    pub port_shares: Vec<Vec<f64>>,
    /// Node ancestry latched into each synchronous register.
    pub next_register_eligibility: Vec<Vec<f64>>,
}

/// Substrate nodes defining a registered comparator `EQZ(SUB(primary, alt))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComparatorTarget {
    /// Difference node `SUB(primary, alt)` (`in(0)` = primary, `in(1)` = alt).
    pub sub_node: NodeId,
    /// Equality detector `EQZ(sub_node)`.
    pub eqz_node: NodeId,
}

/// Sensitivity snapshot including counterfactual sensitivities to registered comparators.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparatorSensitivitySnapshot {
    /// Base boundary and latch sensitivities (`output_by_node`, `latch_by_node`).
    pub base: SensitivitySnapshot,
    /// `comparator_sub_by_node[node][m]` is the fraction of counterfactual node values changing
    /// comparator `m`'s `sub_node` output (`SUB(primary, alt)`).
    pub comparator_sub_by_node: Vec<Vec<f64>>,
    /// `comparator_eqz_by_node[node][m]` is the fraction of counterfactual node values changing
    /// comparator `m`'s `eqz_node` output (`EQZ(sub_node)`).
    pub comparator_eqz_by_node: Vec<Vec<f64>>,
}

/// Causal ancestry across output ports, next-tick registers, and registered comparators.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparatorCausalAncestry {
    /// Base boundary port shares and next-tick register eligibility.
    pub base: CausalAncestry,
    /// Per-comparator causal ancestry shares (`comparator_shares[m][node]`).
    pub comparator_shares: Vec<Vec<f64>>,
}

/// Per-node emission recency history used for ring-identity gating (M1a redesign D4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeActivity {
    /// Recency weight for emitting a non-zero value (additive non-identity), in `[0.0, 1.0]`.
    pub nonzero_weight: f64,
    /// Recency weight for emitting a non-one value (multiplicative non-identity), in `[0.0, 1.0]`.
    pub non_one_weight: f64,
}

impl Default for NodeActivity {
    fn default() -> Self {
        Self {
            nonzero_weight: 0.0,
            non_one_weight: 0.0,
        }
    }
}

impl NodeActivity {
    /// Node has ever emitted a non-zero value.
    #[must_use]
    pub fn ever_nonzero(&self) -> bool {
        self.nonzero_weight > 0.0
    }

    /// Node has ever emitted a non-one value.
    #[must_use]
    pub fn ever_non_one(&self) -> bool {
        self.non_one_weight > 0.0
    }
}

/// Failure while evaluating a counterfactual sensitivity snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SensitivityError {
    /// Circuit, compiled schedule, or state dimensions are inconsistent.
    DimensionMismatch,
    /// Sample count must be non-zero for widths where sampling is used.
    EmptySample,
}

impl fmt::Display for SensitivityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionMismatch => {
                write!(f, "sensitivity inputs do not match compiled circuit")
            }
            Self::EmptySample => write!(f, "sensitivity sample count must be non-zero"),
        }
    }
}

impl std::error::Error for SensitivityError {}

/// Computes whole-node counterfactual sensitivity over the current synchronous tick.
///
/// Widths through four bits enumerate every alternative value. Wider rings draw distinct
/// alternatives from the isolated `SensitivityProbe` stream for the current tick block.
/// Computes node-by-target counterfactual sensitivity across output ports and register latches.
pub fn counterfactual_sensitivity(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
) -> Result<SensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_audited(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        &mut 0,
    )
}

/// Computes whole-node counterfactual sensitivity while recording audited counterfactual node
/// evaluations into `node_evals` without altering RNG consumption or outputs.
pub fn counterfactual_sensitivity_audited(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    node_evals: &mut u64,
) -> Result<SensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_with_comparators_audited(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        &[],
        node_evals,
    )
    .map(|snapshot| snapshot.base)
}

/// Computes node-by-target counterfactual sensitivity across output ports, register latches, and
/// registered comparator targets (`sub_node`, `eqz_node`).
pub fn counterfactual_sensitivity_with_comparators(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_with_comparators_audited(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        comparators,
        &mut 0,
    )
}

/// Target mask controlling which outputs, register latches, and comparators are evaluated during
/// zero-flux sleep sensitivity checks (`R2`).
#[derive(Clone, Copy, Debug)]
pub struct SleepSensitivityMask<'a> {
    /// Per-output-port flags (`true` only when `R5(a)` needs primary ancestry on that port).
    pub include_outputs: &'a [bool],
    /// Per-register latch flags (`true` only for registers in active cones).
    pub include_latches: &'a [bool],
    /// Per-comparator flags (`true` only for active non-suspended comparators).
    pub include_comparators: &'a [bool],
}

/// Computes node-by-target counterfactual sensitivity while recording audited counterfactual node
/// evaluations into `node_evals` without altering RNG consumption or outputs.
#[allow(clippy::too_many_arguments)]
pub fn counterfactual_sensitivity_with_comparators_audited(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    node_evals: &mut u64,
) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_core(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        comparators,
        None,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        node_evals,
        &mut SensitivityCache::default(),
        None,
    )
}

/// Computes node-by-target counterfactual sensitivity under an explicit [`SensitivityEvaluationMode`]
/// (`DR #66`, `UMQ-4`), enabling Phase 2's `exact` vs `sampled(8)` audit without altering production defaults.
#[allow(clippy::too_many_arguments)]
pub fn counterfactual_sensitivity_with_mode_audited(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    mode: SensitivityEvaluationMode,
    node_evals: &mut u64,
) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_core(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        comparators,
        None,
        mode,
        node_evals,
        &mut SensitivityCache::default(),
        None,
    )
}

/// Computes masked sleep-segment counterfactual sensitivity (`R2`), skipping zero-flux boundary
/// output ports, suspended comparators (`I7`), unused `SUB` sensitivities, and unrelated latches.
#[allow(clippy::too_many_arguments)]
pub fn counterfactual_sensitivity_sleep_masked_audited(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    mask: SleepSensitivityMask<'_>,
    node_evals: &mut u64,
) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
    counterfactual_sensitivity_core(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        comparators,
        Some(mask),
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        node_evals,
        &mut SensitivityCache::default(),
        None,
    )
}

/// Returns the per-node counterfactual perturbation factor $C(k)$ used by wake sensitivity and
/// the `M4c` width-aware conservation floor (`DR #66d`).
#[must_use]
pub const fn sensitivity_cone_perturbation_factor_with_mode(
    width: Width,
    sample_count: usize,
    mode: SensitivityEvaluationMode,
) -> u64 {
    let bits = width.bits();
    let max_distinct = if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    if bits <= EXACT_SENSITIVITY_MAX_BITS {
        max_distinct
    } else {
        match mode {
            SensitivityEvaluationMode::SampledAboveMaxBitsOverride => {
                let sc = sample_count as u64;
                if sc < max_distinct { sc } else { max_distinct }
            }
            SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8 => 1,
        }
    }
}

/// Production-mode counterfactual perturbation factor $C(k)$ (`DR #66d`).
#[must_use]
pub const fn sensitivity_cone_perturbation_factor(width: Width, sample_count: usize) -> u64 {
    sensitivity_cone_perturbation_factor_with_mode(
        width,
        sample_count,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
    )
}

/// Computes the exact topological wake counterfactual sensitivity node evaluations per tick for
/// `circuit` without performing counterfactual substitutions (`R2` wake-envelope reservation).
#[must_use]
pub fn exact_wake_sensitivity_node_evals(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    sample_count: usize,
    comparators: &[ComparatorTarget],
) -> u64 {
    exact_wake_sensitivity_node_evals_with_mode(
        circuit,
        compiled,
        sample_count,
        comparators,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
    )
}

/// Mode-parameterized counterpart of [`exact_wake_sensitivity_node_evals`] (`DR #66`, `UMQ-4`).
#[must_use]
pub fn exact_wake_sensitivity_node_evals_with_mode(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    mode: SensitivityEvaluationMode,
) -> u64 {
    let dummy_state = ScalarState::new(compiled);
    let mut node_evals = 0u64;
    let Ok((wire_op_offsets, wire_op_list, node_out_base, comp_wires, latch_sources)) =
        build_sensitivity_wiring(circuit, compiled, &dummy_state, comparators)
    else {
        return 0;
    };
    let nodes = circuit.nodes();
    let wires = dummy_state.wire_values();
    let wire_count = wires.len();
    let ops = compiled.comb_ops();
    let wire_widths = compiled.wire_widths();

    let mut visited_wire = vec![0u32; wire_count];
    let mut visited_op = vec![0u32; ops.len()];
    let mut vis_epoch = 0u32;
    let mut dirty_wires = Vec::with_capacity(wire_count);
    let mut active_ops = Vec::with_capacity(ops.len());
    let mut wire_sens = vec![0.0f64; wire_count];
    let mut wire_uniform = vec![false; wire_count];

    for (node_index, primitive) in nodes.iter().copied().enumerate() {
        let out_base = node_out_base[node_index];
        let out_count = usize::from(primitive.output_arity());
        let node_width = wire_widths[out_base];
        let max_distinct = if node_width.bits() == 64 {
            usize::MAX
        } else {
            ((1u64 << node_width.bits()) - 1) as usize
        };
        let cand_len_legacy =
            sensitivity_cone_perturbation_factor_with_mode(node_width, sample_count, mode) as usize;
        if node_width.bits() <= EXACT_SENSITIVITY_MAX_BITS && cand_len_legacy == 0 {
            return 0;
        }

        vis_epoch += 1;
        collect_node_cone(
            out_base,
            out_count,
            ops,
            &wire_op_offsets,
            &wire_op_list,
            &mut visited_wire,
            &mut visited_op,
            vis_epoch,
            &mut dirty_wires,
            &mut active_ops,
        );
        let reaches_target = compiled
            .output_drivers()
            .iter()
            .any(|driver| driver.is_some_and(|w| visited_wire[w] == vis_epoch))
            || latch_sources
                .iter()
                .any(|driver| driver.is_some_and(|w| visited_wire[w] == vis_epoch))
            || comp_wires
                .iter()
                .any(|&(sw, ew)| visited_wire[sw] == vis_epoch || visited_wire[ew] == vis_epoch);
        if !reaches_target {
            continue;
        }
        let active_ops_len = active_ops.len() as u64;
        if node_width.bits() <= EXACT_SENSITIVITY_MAX_BITS
            || mode == SensitivityEvaluationMode::SampledAboveMaxBitsOverride
        {
            if cand_len_legacy > 0 {
                node_evals = node_evals.saturating_add(
                    (cand_len_legacy as u64).saturating_mul(active_ops_len.saturating_add(1)),
                );
            }
            continue;
        }
        if eval_algebraic_tree_cone(
            out_base,
            out_count,
            node_width,
            ops,
            &active_ops,
            &visited_wire,
            vis_epoch,
            None,
            &mut wire_sens,
            &mut wire_uniform,
        ) {
            node_evals = node_evals.saturating_add(active_ops_len);
        } else {
            let fallback_cands = if node_width.bits() <= EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS {
                (1u64 << node_width.bits()) - 1
            } else {
                sample_count.min(max_distinct) as u64
            };
            if fallback_cands > 0 {
                node_evals = node_evals.saturating_add(
                    fallback_cands.saturating_mul(active_ops_len.saturating_add(1)),
                );
            }
        }
    }
    node_evals
}

#[allow(clippy::too_many_arguments)]
fn counterfactual_sensitivity_core(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    sleep_mask: Option<SleepSensitivityMask<'_>>,
    mode: SensitivityEvaluationMode,
    node_evals: &mut u64,
    cache: &mut SensitivityCache,
    row_needed: Option<&[bool]>,
) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
    let _clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Sensitivity);
    let (wiring, buffers) = cache.prepare(circuit, compiled, state, comparators)?;
    let SensitivityWiring {
        wire_op_offsets,
        wire_op_list,
        node_out_base,
        comp_wires,
        latch_sources,
        ..
    } = wiring;
    let SensitivityScratch {
        wires: scratch,
        visited_wire,
        visited_op,
        dirty_wires,
        active_ops,
        affected_ports,
        affected_latches,
        affected_comp_subs,
        affected_comp_eqzs,
        wire_sens,
        wire_uniform,
    } = buffers;
    let nodes = circuit.nodes();
    let wires = state.wire_values();
    let sampling_threshold = match mode {
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8 => {
            EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS
        }
        SensitivityEvaluationMode::SampledAboveMaxBitsOverride => EXACT_SENSITIVITY_MAX_BITS,
    };
    let wire_widths = compiled.wire_widths();
    if wire_widths.iter().any(|w| w.bits() > sampling_threshold) && sample_count == 0 {
        return Err(SensitivityError::EmptySample);
    }

    let output_baseline: Vec<u64> = compiled
        .output_drivers()
        .iter()
        .map(|wire| wire.map_or(0, |index| wires[index]))
        .collect();
    let latch_count = compiled.total_registers();
    if let Some(mask) = sleep_mask
        && (mask.include_outputs.len() != output_baseline.len()
            || mask.include_latches.len() != latch_count
            || mask.include_comparators.len() != comparators.len())
    {
        return Err(SensitivityError::DimensionMismatch);
    }

    let wire_count = wires.len();
    let ops = compiled.comb_ops();

    let mut output_by_node = vec![vec![0.0; output_baseline.len()]; nodes.len()];
    let mut latch_by_node = vec![vec![0.0; latch_count]; nodes.len()];
    let mut comparator_sub_by_node = vec![vec![0.0; comparators.len()]; nodes.len()];
    let mut comparator_eqz_by_node = vec![vec![0.0; comparators.len()]; nodes.len()];
    let mut rng = seed_bank.stream(StreamDomain::SensitivityProbe { tick_block });
    scratch.clear();
    scratch.extend_from_slice(wires);
    for (visited, len) in [
        (&mut *visited_wire, wire_count),
        (&mut *visited_op, ops.len()),
    ] {
        visited.clear();
        visited.resize(len, 0);
    }
    let mut vis_epoch = 0u32;
    dirty_wires.clear();
    active_ops.clear();
    wire_sens.clear();
    wire_sens.resize(wire_count, 0.0);
    wire_uniform.clear();
    wire_uniform.resize(wire_count, false);
    let mut stack_cands = [0u64; 16];
    let mut heap_cands = Vec::new();

    for (node_index, primitive) in nodes.iter().copied().enumerate() {
        // A skipped row stays zero. Only nodes inside a macro call are skipped (DR #74 D2).
        if row_needed.is_some_and(|needed| !needed[node_index]) {
            continue;
        }
        let out_base = node_out_base[node_index];
        let out_count = usize::from(primitive.output_arity());
        let actual = wires[out_base];
        let node_width = wire_widths[out_base];
        let use_legacy_branch = node_width.bits() <= EXACT_SENSITIVITY_MAX_BITS
            || mode == SensitivityEvaluationMode::SampledAboveMaxBitsOverride;
        let legacy_cand_len = if node_width.bits() <= EXACT_SENSITIVITY_MAX_BITS {
            fill_exact_candidate_values(node_width, actual, &mut stack_cands)
        } else if mode == SensitivityEvaluationMode::SampledAboveMaxBitsOverride {
            heap_cands = candidate_values(node_width, actual, sample_count, &mut rng)?;
            heap_cands.len()
        } else {
            0
        };

        vis_epoch += 1;
        collect_node_cone(
            out_base,
            out_count,
            ops,
            wire_op_offsets,
            wire_op_list,
            visited_wire,
            visited_op,
            vis_epoch,
            dirty_wires,
            active_ops,
        );

        affected_ports.clear();
        for (port, driver) in compiled.output_drivers().iter().enumerate() {
            if sleep_mask.is_some_and(|m| !m.include_outputs[port]) {
                continue;
            }
            if let Some(wire) = *driver
                && visited_wire[wire] == vis_epoch
            {
                affected_ports.push((port, wire));
            }
        }
        affected_latches.clear();
        for (register, input_wire) in latch_sources.iter().enumerate() {
            if sleep_mask.is_some_and(|m| !m.include_latches[register]) {
                continue;
            }
            if let Some(wire) = *input_wire
                && visited_wire[wire] == vis_epoch
            {
                affected_latches.push((register, wire));
            }
        }
        affected_comp_subs.clear();
        affected_comp_eqzs.clear();
        for (m, &(sub_wire, eqz_wire)) in comp_wires.iter().enumerate() {
            if let Some(mask) = sleep_mask {
                if mask.include_comparators[m] && visited_wire[eqz_wire] == vis_epoch {
                    affected_comp_eqzs.push((m, eqz_wire));
                }
            } else {
                if visited_wire[sub_wire] == vis_epoch {
                    affected_comp_subs.push((m, sub_wire));
                }
                if visited_wire[eqz_wire] == vis_epoch {
                    affected_comp_eqzs.push((m, eqz_wire));
                }
            }
        }

        if affected_ports.is_empty()
            && affected_latches.is_empty()
            && affected_comp_subs.is_empty()
            && affected_comp_eqzs.is_empty()
        {
            continue;
        }

        if !use_legacy_branch {
            if eval_algebraic_tree_cone(
                out_base,
                out_count,
                node_width,
                ops,
                active_ops,
                visited_wire,
                vis_epoch,
                Some(wires),
                wire_sens,
                wire_uniform,
            ) {
                *node_evals = node_evals.saturating_add(active_ops.len() as u64);
                for &(port, wire) in &*affected_ports {
                    output_by_node[node_index][port] = wire_sens[wire];
                }
                for &(register, wire) in &*affected_latches {
                    latch_by_node[node_index][register] = wire_sens[wire];
                }
                for &(m, sub_wire) in &*affected_comp_subs {
                    comparator_sub_by_node[node_index][m] = wire_sens[sub_wire];
                }
                for &(m, eqz_wire) in &*affected_comp_eqzs {
                    comparator_eqz_by_node[node_index][m] = wire_sens[eqz_wire];
                }
                continue;
            }
            if node_width.bits() <= EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS {
                fill_exact_candidate_values_vec(node_width, actual, &mut heap_cands);
            } else {
                heap_cands = candidate_values(node_width, actual, sample_count, &mut rng)?;
            }
        }

        let candidates: &[u64] = if node_width.bits() <= EXACT_SENSITIVITY_MAX_BITS {
            &stack_cands[..legacy_cand_len]
        } else {
            &heap_cands
        };

        *node_evals = node_evals.saturating_add(
            (candidates.len() as u64).saturating_mul((active_ops.len() as u64).saturating_add(1)),
        );

        for &candidate in candidates {
            for port in 0..out_count {
                scratch[out_base + port] = candidate;
            }
            for &op_idx in &*active_ops {
                eval_comb_op(ops[op_idx], scratch);
            }
            for &(port, wire) in &*affected_ports {
                if scratch[wire] != output_baseline[port] {
                    output_by_node[node_index][port] += 1.0;
                }
            }
            for &(register, wire) in &*affected_latches {
                if scratch[wire] != wires[wire] {
                    latch_by_node[node_index][register] += 1.0;
                }
            }
            for &(m, sub_wire) in &*affected_comp_subs {
                if scratch[sub_wire] != wires[sub_wire] {
                    comparator_sub_by_node[node_index][m] += 1.0;
                }
            }
            for &(m, eqz_wire) in &*affected_comp_eqzs {
                if scratch[eqz_wire] != wires[eqz_wire] {
                    comparator_eqz_by_node[node_index][m] += 1.0;
                }
            }
            for &w in &*dirty_wires {
                scratch[w] = wires[w];
            }
        }
        let denominator = candidates.len() as f64;
        if denominator > 0.0 {
            for &(port, _) in &*affected_ports {
                output_by_node[node_index][port] /= denominator;
            }
            for &(register, _) in &*affected_latches {
                latch_by_node[node_index][register] /= denominator;
            }
            for &(m, _) in &*affected_comp_subs {
                comparator_sub_by_node[node_index][m] /= denominator;
            }
            for &(m, _) in &*affected_comp_eqzs {
                comparator_eqz_by_node[node_index][m] /= denominator;
            }
        }
    }

    Ok(ComparatorSensitivitySnapshot {
        base: SensitivitySnapshot {
            output_by_node,
            latch_by_node,
        },
        comparator_sub_by_node,
        comparator_eqz_by_node,
    })
}

/// Returns the source node for a compiled wire, where applicable.
#[must_use]
pub fn source_node_for_wire(circuit: &Circuit, wire: usize) -> Option<NodeId> {
    let mut next_wire = usize::from(circuit.num_inputs());
    for (index, primitive) in circuit.nodes().iter().enumerate() {
        let end = next_wire + usize::from(primitive.output_arity());
        if (next_wire..end).contains(&wire) {
            return Some(NodeId(
                u32::try_from(index).expect("node index fits in u32"),
            ));
        }
        next_wire = end;
    }
    if circuit.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop {
        let edge_idx = wire - next_wire;
        if let Some(edge) = circuit.edges().get(edge_idx)
            && let SignalSource::NodeOut { node, .. } = edge.src
        {
            return Some(node);
        }
    }
    None
}

/// Checks whether a compiled node output is driven by an environmental input.
#[must_use]
pub fn node_has_boundary_input(circuit: &Circuit, node: NodeId) -> bool {
    circuit.edges().iter().any(|edge| {
        edge.dst == crate::substrate::SignalSink::NodeIn { node, port: 0 }
            && matches!(edge.src, SignalSource::BoundaryIn(_))
    })
}

#[cfg(test)]
#[path = "sensitivity_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "sensitivity_w2_tests.rs"]
mod w2_tests;
