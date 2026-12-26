//! Counterfactual causal sensitivity and modular-identity input gating.

use std::fmt;

#[path = "sensitivity_tree.rs"]
mod sensitivity_tree;

use crate::rng::{SeedBank, StreamDomain};
use crate::substrate::eval::CombOp;
use crate::substrate::{
    Circuit, CompiledCircuit, NodeId, Primitive, ScalarState, SignalSource, Width,
};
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

/// Propagates counterfactual sensitivity backward through each current-tick causal cone.
pub fn assemble_causal_ancestry(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    sensitivity: &SensitivitySnapshot,
    activity: &[NodeActivity],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
) -> Result<CausalAncestry, SensitivityError> {
    let view = SensitivityView {
        output_by_node: &sensitivity.output_by_node,
        latch_by_node: &sensitivity.latch_by_node,
        comparator_sub_by_node: &[],
        comparator_eqz_by_node: &[],
    };
    assemble_causal_ancestry_core(
        circuit,
        compiled,
        state,
        view,
        activity,
        register_eligibility,
        trace_discount,
        &[],
        false,
        None,
    )
    .map(|ancestry| ancestry.base)
}

/// Propagates counterfactual sensitivity backward through output ports, next-tick registers, and
/// registered comparator cones under either Wake (alt-only isolation) or Sleep (symmetric) rules.
#[expect(
    clippy::too_many_arguments,
    reason = "Direct extension of assemble_causal_ancestry with comparator targets and phase flag"
)]
pub fn assemble_causal_ancestry_with_comparators(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    sensitivity: &ComparatorSensitivitySnapshot,
    activity: &[NodeActivity],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
    comparators: &[ComparatorTarget],
    is_sleep: bool,
) -> Result<ComparatorCausalAncestry, SensitivityError> {
    assemble_causal_ancestry_with_comparators_masked(
        circuit,
        compiled,
        state,
        sensitivity,
        activity,
        register_eligibility,
        trace_discount,
        comparators,
        is_sleep,
        None,
    )
}

/// Propagates masked sleep counterfactual sensitivity backward across only active outputs, active
/// register latches, and non-suspended comparators (`R2`, `I7`).
#[expect(
    clippy::too_many_arguments,
    reason = "Masked sleep causal ancestry shares core validation and propagation with unmasked path"
)]
pub fn assemble_causal_ancestry_sleep_masked(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    sensitivity: &ComparatorSensitivitySnapshot,
    activity: &[NodeActivity],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
    comparators: &[ComparatorTarget],
    mask: SleepSensitivityMask<'_>,
) -> Result<ComparatorCausalAncestry, SensitivityError> {
    assemble_causal_ancestry_with_comparators_masked(
        circuit,
        compiled,
        state,
        sensitivity,
        activity,
        register_eligibility,
        trace_discount,
        comparators,
        true,
        Some(mask),
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble_causal_ancestry_with_comparators_masked(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    sensitivity: &ComparatorSensitivitySnapshot,
    activity: &[NodeActivity],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
    comparators: &[ComparatorTarget],
    is_sleep: bool,
    sleep_mask: Option<SleepSensitivityMask<'_>>,
) -> Result<ComparatorCausalAncestry, SensitivityError> {
    let node_count = circuit.node_count();
    if sensitivity.comparator_sub_by_node.len() != node_count
        || sensitivity.comparator_eqz_by_node.len() != node_count
        || sensitivity
            .comparator_sub_by_node
            .iter()
            .any(|row| row.len() != comparators.len())
        || sensitivity
            .comparator_eqz_by_node
            .iter()
            .any(|row| row.len() != comparators.len())
        || comparators
            .iter()
            .any(|comp| comp.sub_node.index() >= node_count || comp.eqz_node.index() >= node_count)
    {
        return Err(SensitivityError::DimensionMismatch);
    }
    let view = SensitivityView {
        output_by_node: &sensitivity.base.output_by_node,
        latch_by_node: &sensitivity.base.latch_by_node,
        comparator_sub_by_node: &sensitivity.comparator_sub_by_node,
        comparator_eqz_by_node: &sensitivity.comparator_eqz_by_node,
    };
    assemble_causal_ancestry_core(
        circuit,
        compiled,
        state,
        view,
        activity,
        register_eligibility,
        trace_discount,
        comparators,
        is_sleep,
        sleep_mask,
    )
}

#[derive(Clone, Copy)]
struct SensitivityView<'a> {
    output_by_node: &'a [Vec<f64>],
    latch_by_node: &'a [Vec<f64>],
    comparator_sub_by_node: &'a [Vec<f64>],
    comparator_eqz_by_node: &'a [Vec<f64>],
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shared core for base and comparator causal ancestry propagation"
)]
fn assemble_causal_ancestry_core(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    sensitivity: SensitivityView<'_>,
    activity: &[NodeActivity],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
    comparators: &[ComparatorTarget],
    is_sleep: bool,
    sleep_mask: Option<SleepSensitivityMask<'_>>,
) -> Result<ComparatorCausalAncestry, SensitivityError> {
    let _clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Ancestry);
    let node_count = circuit.node_count();
    let register_count = compiled.total_registers();
    if activity.len() != node_count
        || register_eligibility.len() != register_count
        || register_eligibility
            .iter()
            .any(|trace| trace.len() != node_count)
        || sensitivity.output_by_node.len() != node_count
        || sensitivity.latch_by_node.len() != node_count
        || !trace_discount.is_finite()
        || !(0.0..1.0).contains(&trace_discount)
    {
        return Err(SensitivityError::DimensionMismatch);
    }
    if let Some(mask) = sleep_mask
        && (mask.include_outputs.len() != compiled.output_drivers().len()
            || mask.include_latches.len() != register_count
            || mask.include_comparators.len() != comparators.len())
    {
        return Err(SensitivityError::DimensionMismatch);
    }

    let wire_count = state.wire_values().len();
    let mut node_out_base = Vec::with_capacity(node_count);
    let mut next_wire = usize::from(compiled.num_inputs());
    for primitive in circuit.nodes() {
        node_out_base.push(next_wire);
        next_wire += usize::from(primitive.output_arity());
    }
    if next_wire > wire_count
        || compiled.node_input_wires().len() != node_count
        || sensitivity
            .output_by_node
            .iter()
            .any(|values| values.len() != compiled.output_drivers().len())
        || sensitivity
            .latch_by_node
            .iter()
            .any(|values| values.len() != register_count)
    {
        return Err(SensitivityError::DimensionMismatch);
    }

    let mut delay_register_of_node = vec![None; node_count];
    let mut next_explicit_register = 0usize;
    for (node, primitive) in circuit.nodes().iter().enumerate() {
        if matches!(primitive, Primitive::Delay { .. }) {
            delay_register_of_node[node] = Some(next_explicit_register);
            next_explicit_register += 1;
        }
    }

    let num_outputs = compiled.output_drivers().len();
    let mut port_shares = vec![vec![0.0; node_count]; num_outputs];
    let mut next_register_eligibility = vec![vec![0.0; node_count]; register_count];
    let mut comparator_shares = vec![vec![0.0; node_count]; comparators.len()];
    if node_count == 0 {
        return Ok(ComparatorCausalAncestry {
            base: CausalAncestry {
                port_shares,
                next_register_eligibility,
            },
            comparator_shares,
        });
    }

    let mut out_wire_to_node = vec![usize::MAX; wire_count];
    let mut wire_source_nodes = vec![None; wire_count];
    for (idx, primitive) in circuit.nodes().iter().enumerate() {
        let base = node_out_base[idx];
        let node_id = NodeId(u32::try_from(idx).expect("node index fits in u32"));
        for port in 0..usize::from(primitive.output_arity()) {
            out_wire_to_node[base + port] = idx;
            wire_source_nodes[base + port] = Some(node_id);
        }
    }
    if circuit.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop {
        for (edge_idx, edge) in circuit.edges().iter().enumerate() {
            if let Some(slot) = wire_source_nodes.get_mut(next_wire + edge_idx)
                && let SignalSource::NodeOut { node, .. } = edge.src
            {
                *slot = Some(node);
            }
        }
    }

    let mut base_wire_ancestry = vec![0.0; wire_count * node_count];
    let mut base_nonzero = vec![false; wire_count];
    for &(register, wire) in compiled.delay_reads() {
        if let Some(trace) = register_eligibility.get(register) {
            let dst_slice = &mut base_wire_ancestry[wire * node_count..(wire + 1) * node_count];
            let mut any_nz = false;
            for (dst, &value) in dst_slice.iter_mut().zip(trace) {
                let v = trace_discount * value;
                *dst = v;
                if v != 0.0 {
                    any_nz = true;
                }
            }
            if any_nz {
                base_nonzero[wire] = true;
            }
        }
    }

    let mut delay_nodes = Vec::new();
    for (node, primitive) in circuit.nodes().iter().copied().enumerate() {
        if matches!(primitive, Primitive::Delay { .. }) {
            let Some(register) = delay_register_of_node[node] else {
                return Err(SensitivityError::DimensionMismatch);
            };
            delay_nodes.push((node, register, node_out_base[node]));
        }
    }

    let wire_values = state.wire_values();
    let comb_meta = build_comb_op_ancestry_meta(
        circuit,
        compiled,
        wire_values,
        activity,
        &out_wire_to_node,
        &wire_source_nodes,
    )?;

    let mut wire_ancestry = vec![0.0; wire_count * node_count];
    let mut wire_epoch = vec![0u32; wire_count];
    let mut wire_zero_epoch = vec![0u32; wire_count];
    let mut cur_epoch = 0u32;

    for (port, shares) in port_shares.iter_mut().enumerate() {
        if sleep_mask.is_some_and(|m| !m.include_outputs[port]) {
            continue;
        }
        let Some(driver) = compiled.output_drivers()[port] else {
            continue;
        };
        cur_epoch += 1;
        ancestry_for_target_fast(
            node_count,
            sensitivity,
            comparators,
            register_eligibility,
            trace_discount,
            &delay_nodes,
            &comb_meta,
            &base_wire_ancestry,
            &base_nonzero,
            Target::Output(port),
            cur_epoch,
            &mut wire_ancestry,
            &mut wire_epoch,
            &mut wire_zero_epoch,
        )?;
        copy_wire_ancestry_out(
            driver,
            node_count,
            cur_epoch,
            &wire_ancestry,
            &wire_epoch,
            &wire_zero_epoch,
            &base_wire_ancestry,
            &base_nonzero,
            shares,
        );
    }

    let mut register_input_wires = vec![None; register_count];
    for &(register, input_wire) in compiled.delay_latches() {
        register_input_wires[register] = Some(input_wire);
    }
    for chain in compiled.shift_chains() {
        register_input_wires[chain.base_reg] = Some(chain.src_wire);
        for stage in 1..chain.hops {
            let current = chain.base_reg + stage;
            if sleep_mask.is_some_and(|m| !m.include_latches[current]) {
                continue;
            }
            let previous = chain.base_reg + stage - 1;
            for node in 0..node_count {
                next_register_eligibility[current][node] =
                    trace_discount * register_eligibility[previous][node];
            }
        }
    }
    for (register, input_wire_opt) in register_input_wires.iter().enumerate() {
        if sleep_mask.is_some_and(|m| !m.include_latches[register]) {
            continue;
        }
        let Some(input_wire) = *input_wire_opt else {
            continue;
        };
        cur_epoch += 1;
        ancestry_for_target_fast(
            node_count,
            sensitivity,
            comparators,
            register_eligibility,
            trace_discount,
            &delay_nodes,
            &comb_meta,
            &base_wire_ancestry,
            &base_nonzero,
            Target::Register(register),
            cur_epoch,
            &mut wire_ancestry,
            &mut wire_epoch,
            &mut wire_zero_epoch,
        )?;
        copy_wire_ancestry_out(
            input_wire,
            node_count,
            cur_epoch,
            &wire_ancestry,
            &wire_epoch,
            &wire_zero_epoch,
            &base_wire_ancestry,
            &base_nonzero,
            &mut next_register_eligibility[register],
        );
    }

    for (m, comp) in comparators.iter().enumerate() {
        if sleep_mask.is_some_and(|mask| !mask.include_comparators[m]) {
            continue;
        }
        let target = if is_sleep {
            Target::ComparatorSleep(m)
        } else {
            Target::ComparatorWake(m)
        };
        cur_epoch += 1;
        ancestry_for_target_fast(
            node_count,
            sensitivity,
            comparators,
            register_eligibility,
            trace_discount,
            &delay_nodes,
            &comb_meta,
            &base_wire_ancestry,
            &base_nonzero,
            target,
            cur_epoch,
            &mut wire_ancestry,
            &mut wire_epoch,
            &mut wire_zero_epoch,
        )?;
        let eqz_wire = node_out_base[comp.eqz_node.index()];
        copy_wire_ancestry_out(
            eqz_wire,
            node_count,
            cur_epoch,
            &wire_ancestry,
            &wire_epoch,
            &wire_zero_epoch,
            &base_wire_ancestry,
            &base_nonzero,
            &mut comparator_shares[m],
        );
    }

    Ok(ComparatorCausalAncestry {
        base: CausalAncestry {
            port_shares,
            next_register_eligibility,
        },
        comparator_shares,
    })
}

#[derive(Clone, Copy)]
enum Target {
    Output(usize),
    Register(usize),
    ComparatorWake(usize),
    ComparatorSleep(usize),
}

struct CombOpAncestryMeta {
    node: usize,
    out0: usize,
    out1: Option<usize>,
    arity: usize,
    in_wires: [usize; 2],
    extra_in_wires: Vec<usize>,
    default_weights: [f64; 2],
}

fn build_comb_op_ancestry_meta(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    wire_values: &[u64],
    activity: &[NodeActivity],
    out_wire_to_node: &[usize],
    wire_source_nodes: &[Option<NodeId>],
) -> Result<Vec<CombOpAncestryMeta>, SensitivityError> {
    let mut meta = Vec::with_capacity(compiled.comb_ops().len());
    let mut in_vals_heap = Vec::new();
    let mut in_act_heap = Vec::new();
    for operation in compiled.comb_ops() {
        let (first_out, out1) = match *operation {
            CombOp::Add { out, .. }
            | CombOp::Sub { out, .. }
            | CombOp::Mul { out, .. }
            | CombOp::Eqz { out, .. }
            | CombOp::Trunc { out, .. }
            | CombOp::Ext { out, .. } => (out, None),
            CombOp::Split { out0, out1, .. } => (out0, Some(out1)),
        };
        let node = *out_wire_to_node
            .get(first_out)
            .filter(|&&idx| idx != usize::MAX)
            .ok_or(SensitivityError::DimensionMismatch)?;
        let input_wires = &compiled.node_input_wires()[node];
        let arity = input_wires.len();
        let prim = circuit.nodes()[node];
        let is_mul_consumer = matches!(prim, Primitive::Mul);

        let mut in_vals_stack = [0u64; 2];
        let mut in_act_stack = [0.0f64; 2];
        let (in_vals, in_act): (&mut [u64], &mut [f64]) = if arity <= 2 {
            (&mut in_vals_stack[..arity], &mut in_act_stack[..arity])
        } else {
            in_vals_heap.resize(arity, 0);
            in_act_heap.resize(arity, 0.0);
            (&mut in_vals_heap, &mut in_act_heap)
        };
        for (i, &wire) in input_wires.iter().enumerate() {
            in_vals[i] = wire_values[wire];
            in_act[i] = wire_source_nodes[wire].map_or(0.0, |source| {
                let act = activity[source.index()];
                if is_mul_consumer {
                    act.non_one_weight
                } else {
                    act.nonzero_weight
                }
            });
        }
        let default_weights = if arity == 1 {
            [1.0, 0.0]
        } else {
            ring_identity_input_weights_pair(
                prim,
                [in_vals[0], in_vals[1]],
                [in_act[0], in_act[1]],
                circuit
                    .node_input_width(NodeId(u32::try_from(node).expect("node index fits in u32"))),
            )
        };
        let in_wires = [
            input_wires.first().copied().unwrap_or(0),
            input_wires.get(1).copied().unwrap_or(0),
        ];
        let extra_in_wires = if arity > 2 {
            input_wires[2..].to_vec()
        } else {
            Vec::new()
        };
        meta.push(CombOpAncestryMeta {
            node,
            out0: first_out,
            out1,
            arity,
            in_wires,
            extra_in_wires,
            default_weights,
        });
    }
    Ok(meta)
}

#[allow(clippy::too_many_arguments)]
fn copy_wire_ancestry_out(
    wire: usize,
    node_count: usize,
    cur_epoch: u32,
    wire_ancestry: &[f64],
    wire_epoch: &[u32],
    wire_zero_epoch: &[u32],
    base_wire_ancestry: &[f64],
    base_nonzero: &[bool],
    dst: &mut [f64],
) {
    if wire_zero_epoch[wire] == cur_epoch {
        dst.fill(0.0);
    } else if wire_epoch[wire] == cur_epoch {
        dst.copy_from_slice(&wire_ancestry[wire * node_count..(wire + 1) * node_count]);
    } else if base_nonzero[wire] {
        dst.copy_from_slice(&base_wire_ancestry[wire * node_count..(wire + 1) * node_count]);
    } else {
        dst.fill(0.0);
    }
}

#[derive(Clone, Copy)]
enum WireSliceKind {
    Zero,
    Curr(usize),
    Base(usize),
}

#[inline]
fn classify_wire(
    wire: usize,
    cur_epoch: u32,
    wire_epoch: &[u32],
    wire_zero_epoch: &[u32],
    base_nonzero: &[bool],
) -> WireSliceKind {
    if wire_zero_epoch[wire] == cur_epoch {
        WireSliceKind::Zero
    } else if wire_epoch[wire] == cur_epoch {
        WireSliceKind::Curr(wire)
    } else if base_nonzero[wire] {
        WireSliceKind::Base(wire)
    } else {
        WireSliceKind::Zero
    }
}

#[allow(clippy::too_many_arguments)]
fn ancestry_for_target_fast(
    node_count: usize,
    sensitivity: SensitivityView<'_>,
    comparators: &[ComparatorTarget],
    register_eligibility: &[Vec<f64>],
    trace_discount: f64,
    delay_nodes: &[(usize, usize, usize)],
    comb_meta: &[CombOpAncestryMeta],
    base_wire_ancestry: &[f64],
    base_nonzero: &[bool],
    target: Target,
    cur_epoch: u32,
    wire_ancestry: &mut [f64],
    wire_epoch: &mut [u32],
    wire_zero_epoch: &mut [u32],
) -> Result<(), SensitivityError> {
    for &(node, register, wire) in delay_nodes {
        let coefficient = target_sensitivity(sensitivity, comparators, node, target)?;
        if coefficient == 0.0 {
            wire_zero_epoch[wire] = cur_epoch;
            continue;
        }
        wire_epoch[wire] = cur_epoch;
        let dst_slice = &mut wire_ancestry[wire * node_count..(wire + 1) * node_count];
        let reg_elig = &register_eligibility[register];
        for (ancestor, (dst, &elig)) in dst_slice.iter_mut().zip(reg_elig).enumerate() {
            let inherited = trace_discount * elig;
            let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
            *dst = coefficient * raw.min(1.0);
        }
    }

    for op in comb_meta {
        let node = op.node;
        let coefficient = target_sensitivity(sensitivity, comparators, node, target)?;
        if coefficient == 0.0 {
            wire_zero_epoch[op.out0] = cur_epoch;
            if let Some(out1) = op.out1 {
                wire_zero_epoch[out1] = cur_epoch;
            }
            continue;
        }

        let weights = match target {
            Target::ComparatorWake(m) if node == comparators[m].sub_node.index() => [0.0, 1.0],
            Target::ComparatorSleep(m) if node == comparators[m].sub_node.index() => [0.5, 0.5],
            _ => op.default_weights,
        };

        let out_start = op.out0 * node_count;
        let out_end = out_start + node_count;
        wire_epoch[op.out0] = cur_epoch;

        if op.arity == 0 || !op.extra_in_wires.is_empty() {
            let dst = &mut wire_ancestry[out_start..out_end];
            dst.fill(0.0);
            dst[node] = coefficient;
        } else if op.arity == 1 {
            let k0 = classify_wire(
                op.in_wires[0],
                cur_epoch,
                wire_epoch,
                wire_zero_epoch,
                base_nonzero,
            );
            let w0 = weights[0];
            match k0 {
                WireSliceKind::Zero => {
                    let dst = &mut wire_ancestry[out_start..out_end];
                    dst.fill(0.0);
                    dst[node] = coefficient;
                }
                WireSliceKind::Curr(src_w) => {
                    let src_start = src_w * node_count;
                    let (dst, src) =
                        borrow_two_wire_slices_mut(wire_ancestry, out_start, src_start, node_count);
                    for (ancestor, (d, &s)) in dst.iter_mut().zip(src).enumerate() {
                        let inherited = w0 * s;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
                WireSliceKind::Base(src_w) => {
                    let src = &base_wire_ancestry[src_w * node_count..(src_w + 1) * node_count];
                    let dst = &mut wire_ancestry[out_start..out_end];
                    for (ancestor, (d, &s)) in dst.iter_mut().zip(src).enumerate() {
                        let inherited = w0 * s;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
            }
        } else {
            let k0 = classify_wire(
                op.in_wires[0],
                cur_epoch,
                wire_epoch,
                wire_zero_epoch,
                base_nonzero,
            );
            let k1 = classify_wire(
                op.in_wires[1],
                cur_epoch,
                wire_epoch,
                wire_zero_epoch,
                base_nonzero,
            );
            let w0 = weights[0];
            let w1 = weights[1];
            match (k0, k1) {
                (WireSliceKind::Zero, WireSliceKind::Zero) => {
                    let dst = &mut wire_ancestry[out_start..out_end];
                    dst.fill(0.0);
                    dst[node] = coefficient;
                }
                (WireSliceKind::Curr(s0), WireSliceKind::Zero) => {
                    let (dst, src0) = borrow_two_wire_slices_mut(
                        wire_ancestry,
                        out_start,
                        s0 * node_count,
                        node_count,
                    );
                    for (ancestor, (d, &v0)) in dst.iter_mut().zip(src0).enumerate() {
                        let inherited = w0 * v0;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
                (WireSliceKind::Base(s0), WireSliceKind::Zero) => {
                    let src0 = &base_wire_ancestry[s0 * node_count..(s0 + 1) * node_count];
                    let dst = &mut wire_ancestry[out_start..out_end];
                    for (ancestor, (d, &v0)) in dst.iter_mut().zip(src0).enumerate() {
                        let inherited = w0 * v0;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
                (WireSliceKind::Zero, WireSliceKind::Curr(s1)) => {
                    let (dst, src1) = borrow_two_wire_slices_mut(
                        wire_ancestry,
                        out_start,
                        s1 * node_count,
                        node_count,
                    );
                    for (ancestor, (d, &v1)) in dst.iter_mut().zip(src1).enumerate() {
                        let inherited = w1 * v1;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
                (WireSliceKind::Zero, WireSliceKind::Base(s1)) => {
                    let src1 = &base_wire_ancestry[s1 * node_count..(s1 + 1) * node_count];
                    let dst = &mut wire_ancestry[out_start..out_end];
                    for (ancestor, (d, &v1)) in dst.iter_mut().zip(src1).enumerate() {
                        let inherited = w1 * v1;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        *d = coefficient * raw.min(1.0);
                    }
                }
                (k0, k1) => {
                    for ancestor in 0..node_count {
                        let mut inherited = 0.0;
                        let v0 = match k0 {
                            WireSliceKind::Zero => 0.0,
                            WireSliceKind::Curr(s0) => wire_ancestry[s0 * node_count + ancestor],
                            WireSliceKind::Base(s0) => {
                                base_wire_ancestry[s0 * node_count + ancestor]
                            }
                        };
                        let v1 = match k1 {
                            WireSliceKind::Zero => 0.0,
                            WireSliceKind::Curr(s1) => wire_ancestry[s1 * node_count + ancestor],
                            WireSliceKind::Base(s1) => {
                                base_wire_ancestry[s1 * node_count + ancestor]
                            }
                        };
                        inherited += w0 * v0;
                        inherited += w1 * v1;
                        let raw = (if ancestor == node { 1.0 } else { 0.0 }) + inherited;
                        wire_ancestry[out_start + ancestor] = coefficient * raw.min(1.0);
                    }
                }
            }
        }

        if let Some(out1) = op.out1 {
            wire_epoch[out1] = cur_epoch;
            let o1_start = out1 * node_count;
            let (dst1, src0) =
                borrow_two_wire_slices_mut(wire_ancestry, o1_start, out_start, node_count);
            dst1.copy_from_slice(src0);
        }
    }
    Ok(())
}

#[inline]
fn borrow_two_wire_slices_mut(
    buf: &mut [f64],
    dst_start: usize,
    src_start: usize,
    len: usize,
) -> (&mut [f64], &[f64]) {
    if dst_start < src_start {
        let (left, right) = buf.split_at_mut(src_start);
        (&mut left[dst_start..dst_start + len], &right[..len])
    } else {
        let (left, right) = buf.split_at_mut(dst_start);
        (&mut right[..len], &left[src_start..src_start + len])
    }
}

fn target_sensitivity(
    sensitivity: SensitivityView<'_>,
    comparators: &[ComparatorTarget],
    node: usize,
    target: Target,
) -> Result<f64, SensitivityError> {
    match target {
        Target::Output(port) => sensitivity
            .output_by_node
            .get(node)
            .and_then(|values| values.get(port))
            .copied(),
        Target::Register(register) => sensitivity
            .latch_by_node
            .get(node)
            .and_then(|values| values.get(register))
            .copied(),
        Target::ComparatorWake(m) => {
            let comp = comparators
                .get(m)
                .ok_or(SensitivityError::DimensionMismatch)?;
            if node == comp.eqz_node.index() {
                Some(1.0)
            } else {
                sensitivity
                    .comparator_sub_by_node
                    .get(node)
                    .and_then(|values| values.get(m))
                    .copied()
            }
        }
        Target::ComparatorSleep(m) => sensitivity
            .comparator_eqz_by_node
            .get(node)
            .and_then(|values| values.get(m))
            .copied(),
    }
    .ok_or(SensitivityError::DimensionMismatch)
}

fn ring_identity_input_weights_pair(
    primitive: Primitive,
    inputs: [u64; 2],
    input_active: [f64; 2],
    width: Width,
) -> [f64; 2] {
    let values = [width.normalize(inputs[0]), width.normalize(inputs[1])];
    let mut raw = [1.0, 1.0];
    match primitive {
        Primitive::Add => {
            for j in 0..2 {
                if values[j] == 0 {
                    raw[j] = input_active[j];
                }
            }
        }
        Primitive::Sub => {
            if values[1] == 0 {
                raw[1] = input_active[1];
                if values[0] == 0 {
                    raw[0] = input_active[0];
                }
            }
        }
        Primitive::Mul => {
            let cardinality = 2.0f64.powi(i32::from(width.bits()));
            for input in 0..2 {
                let other = 1 - input;
                let factor = values[other];
                let divisor = if factor == 0 {
                    cardinality
                } else {
                    2.0f64.powi(
                        i32::try_from(factor.trailing_zeros().min(u32::from(width.bits())))
                            .expect("trailing-zero count fits i32"),
                    )
                };
                let base_weight = cardinality - divisor;
                if values[input] == 1 {
                    raw[input] = base_weight * input_active[input];
                } else {
                    raw[input] = base_weight;
                }
            }
        }
        _ => {}
    }
    let total = raw[0] + raw[1];
    if total == 0.0 {
        [0.0, 0.0]
    } else {
        [raw[0] / total, raw[1] / total]
    }
}

/// Returns normalised ring-identity-aware input weights for one primitive.
///
/// `input_active[j]` is the recency weight in `[0.0, 1.0]` for the source of input `j` (M1a redesign D4).
#[must_use]
pub fn ring_identity_input_weights(
    primitive: Primitive,
    inputs: &[u64],
    input_active: &[f64],
    width: Width,
) -> Vec<f64> {
    let arity = usize::from(primitive.input_arity());
    if inputs.len() != arity || input_active.len() != arity {
        return vec![0.0; arity];
    }
    if arity == 1 {
        return vec![1.0];
    }
    ring_identity_input_weights_pair(
        primitive,
        [inputs[0], inputs[1]],
        [input_active[0], input_active[1]],
        width,
    )
    .to_vec()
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
