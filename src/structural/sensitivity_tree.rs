//! Combinational cone wiring, 1-pass algebraic tree fast-path, and exact counterfactual candidate
//! generation for [`super::sensitivity`].

use std::collections::BTreeSet;

use rand::Rng;

use super::{ComparatorTarget, EXACT_SENSITIVITY_MAX_BITS, SensitivityError};
use crate::substrate::eval::CombOp;
use crate::substrate::{Circuit, CompiledCircuit, Primitive, ScalarState, Width};

/// Graph-only tables of [`build_sensitivity_wiring`], plus the comparator targets they depend on.
#[derive(Debug)]
pub(crate) struct SensitivityWiring {
    pub(super) targets: Vec<ComparatorTarget>,
    pub(super) wire_op_offsets: Vec<usize>,
    pub(super) wire_op_list: Vec<usize>,
    pub(super) node_out_base: Vec<usize>,
    pub(super) comp_wires: Vec<(usize, usize)>,
    pub(super) latch_sources: Vec<Option<usize>>,
}

/// Working buffers of one sensitivity call. Every entry is overwritten before it is read.
#[derive(Debug, Default)]
pub(crate) struct SensitivityScratch {
    pub(super) wires: Vec<u64>,
    pub(super) visited_wire: Vec<u32>,
    pub(super) visited_op: Vec<u32>,
    pub(super) dirty_wires: Vec<usize>,
    pub(super) active_ops: Vec<usize>,
    pub(super) affected_ports: Vec<(usize, usize)>,
    pub(super) affected_latches: Vec<(usize, usize)>,
    pub(super) affected_comp_subs: Vec<(usize, usize)>,
    pub(super) affected_comp_eqzs: Vec<(usize, usize)>,
    pub(super) wire_sens: Vec<f64>,
    pub(super) wire_uniform: Vec<bool>,
}

/// Wiring and buffers of one circuit. The owner drops it whenever the circuit changes.
#[derive(Debug, Default)]
pub(crate) struct SensitivityCache {
    wiring: Option<SensitivityWiring>,
    scratch: SensitivityScratch,
}

impl SensitivityCache {
    /// Cached wiring for `comparators`, built on the first call, and the buffers.
    pub(super) fn prepare(
        &mut self,
        circuit: &Circuit,
        compiled: &CompiledCircuit,
        state: &ScalarState,
        comparators: &[ComparatorTarget],
    ) -> Result<(&SensitivityWiring, &mut SensitivityScratch), SensitivityError> {
        let hit = self.wiring.as_ref().is_some_and(|w| {
            w.targets == comparators && state.registers().len() == w.latch_sources.len()
        });
        if !hit {
            let (wire_op_offsets, wire_op_list, node_out_base, comp_wires, latch_sources) =
                build_sensitivity_wiring(circuit, compiled, state, comparators)?;
            self.wiring = Some(SensitivityWiring {
                targets: comparators.to_vec(),
                wire_op_offsets,
                wire_op_list,
                node_out_base,
                comp_wires,
                latch_sources,
            });
        }
        let wiring = self.wiring.as_ref().expect("wiring built above");
        Ok((wiring, &mut self.scratch))
    }
}

/// [`super::counterfactual_sensitivity_with_comparators_audited`] over the wiring and buffers that the
/// owner of the circuit keeps in `cache`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn counterfactual_sensitivity_cached(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    seed_bank: crate::rng::SeedBank,
    tick_block: u64,
    sample_count: usize,
    comparators: &[ComparatorTarget],
    node_evals: &mut u64,
    cache: &mut SensitivityCache,
    row_needed: Option<&[bool]>,
) -> Result<super::ComparatorSensitivitySnapshot, SensitivityError> {
    super::counterfactual_sensitivity_core(
        circuit,
        compiled,
        state,
        seed_bank,
        tick_block,
        sample_count,
        comparators,
        None,
        super::SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        node_evals,
        cache,
        row_needed,
    )
}

#[allow(clippy::type_complexity)]
pub(super) fn build_sensitivity_wiring(
    circuit: &Circuit,
    compiled: &CompiledCircuit,
    state: &ScalarState,
    comparators: &[ComparatorTarget],
) -> Result<
    (
        Vec<usize>,
        Vec<usize>,
        Vec<usize>,
        Vec<(usize, usize)>,
        Vec<Option<usize>>,
    ),
    SensitivityError,
> {
    let nodes = circuit.nodes();
    let wires = state.wire_values();
    if circuit.width() != compiled.width()
        || circuit.is_heterogeneous() != compiled.is_heterogeneous()
        || state.registers().len() != compiled.total_registers()
        || compiled.num_outputs() as usize != compiled.output_drivers().len()
        || compiled.wire_widths().len() != wires.len()
    {
        return Err(SensitivityError::DimensionMismatch);
    }
    if wires.is_empty() && (!nodes.is_empty() || compiled.num_outputs() > 0) {
        return Err(SensitivityError::DimensionMismatch);
    }

    let mut node_out_base = Vec::with_capacity(nodes.len());
    let mut next_wire = usize::from(compiled.num_inputs());
    for primitive in nodes {
        node_out_base.push(next_wire);
        next_wire += usize::from(primitive.output_arity());
    }
    if next_wire > wires.len() {
        return Err(SensitivityError::DimensionMismatch);
    }

    let mut comp_wires = Vec::with_capacity(comparators.len());
    for comp in comparators {
        let sub_idx = comp.sub_node.index();
        let eqz_idx = comp.eqz_node.index();
        if sub_idx >= nodes.len()
            || eqz_idx >= nodes.len()
            || !matches!(nodes[sub_idx], Primitive::Sub)
            || !matches!(nodes[eqz_idx], Primitive::Eqz)
        {
            return Err(SensitivityError::DimensionMismatch);
        }
        comp_wires.push((node_out_base[sub_idx], node_out_base[eqz_idx]));
    }

    let latch_count = compiled.total_registers();
    let mut latch_sources = vec![None; latch_count];
    for &(register, input_wire) in compiled.delay_latches() {
        latch_sources[register] = Some(input_wire);
    }
    for chain in compiled.shift_chains() {
        latch_sources[chain.base_reg] = Some(chain.src_wire);
    }

    let wire_count = wires.len();
    let ops = compiled.comb_ops();
    let mut op_count_per_wire = vec![0usize; wire_count];
    for op in ops {
        match *op {
            CombOp::Add { lhs, rhs, .. }
            | CombOp::Sub { lhs, rhs, .. }
            | CombOp::Mul { lhs, rhs, .. } => {
                op_count_per_wire[lhs] += 1;
                if rhs != lhs {
                    op_count_per_wire[rhs] += 1;
                }
            }
            CombOp::Eqz { arg, .. }
            | CombOp::Split { arg, .. }
            | CombOp::Trunc { arg, .. }
            | CombOp::Ext { arg, .. } => {
                op_count_per_wire[arg] += 1;
            }
        }
    }
    let mut wire_op_offsets = Vec::with_capacity(wire_count + 1);
    let mut running = 0usize;
    for &cnt in &op_count_per_wire {
        wire_op_offsets.push(running);
        running += cnt;
    }
    wire_op_offsets.push(running);
    let mut wire_op_cursor = wire_op_offsets[..wire_count].to_vec();
    let mut wire_op_list = vec![0usize; running];
    for (op_idx, op) in ops.iter().enumerate() {
        let push_wire = |w: usize, cursor: &mut [usize], list: &mut [usize]| {
            let pos = cursor[w];
            list[pos] = op_idx;
            cursor[w] = pos + 1;
        };
        match *op {
            CombOp::Add { lhs, rhs, .. }
            | CombOp::Sub { lhs, rhs, .. }
            | CombOp::Mul { lhs, rhs, .. } => {
                push_wire(lhs, &mut wire_op_cursor, &mut wire_op_list);
                if rhs != lhs {
                    push_wire(rhs, &mut wire_op_cursor, &mut wire_op_list);
                }
            }
            CombOp::Eqz { arg, .. }
            | CombOp::Split { arg, .. }
            | CombOp::Trunc { arg, .. }
            | CombOp::Ext { arg, .. } => {
                push_wire(arg, &mut wire_op_cursor, &mut wire_op_list);
            }
        }
    }
    Ok((
        wire_op_offsets,
        wire_op_list,
        node_out_base,
        comp_wires,
        latch_sources,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_node_cone(
    out_base: usize,
    out_count: usize,
    ops: &[CombOp],
    wire_op_offsets: &[usize],
    wire_op_list: &[usize],
    visited_wire: &mut [u32],
    visited_op: &mut [u32],
    vis_epoch: u32,
    dirty_wires: &mut Vec<usize>,
    active_ops: &mut Vec<usize>,
) {
    dirty_wires.clear();
    active_ops.clear();
    for port in 0..out_count {
        let w = out_base + port;
        visited_wire[w] = vis_epoch;
        dirty_wires.push(w);
    }
    let mut qi = 0usize;
    while qi < dirty_wires.len() {
        let w = dirty_wires[qi];
        qi += 1;
        let start = wire_op_offsets[w];
        let end = wire_op_offsets[w + 1];
        for &op_idx in &wire_op_list[start..end] {
            if visited_op[op_idx] == vis_epoch {
                continue;
            }
            let op = ops[op_idx];
            if comb_op_output_base(op) == out_base {
                continue;
            }
            visited_op[op_idx] = vis_epoch;
            active_ops.push(op_idx);
            match op {
                CombOp::Add { out, .. }
                | CombOp::Sub { out, .. }
                | CombOp::Mul { out, .. }
                | CombOp::Eqz { out, .. }
                | CombOp::Trunc { out, .. }
                | CombOp::Ext { out, .. } => {
                    if visited_wire[out] != vis_epoch {
                        visited_wire[out] = vis_epoch;
                        dirty_wires.push(out);
                    }
                }
                CombOp::Split { out0, out1, .. } => {
                    if visited_wire[out0] != vis_epoch {
                        visited_wire[out0] = vis_epoch;
                        dirty_wires.push(out0);
                    }
                    if visited_wire[out1] != vis_epoch {
                        visited_wire[out1] = vis_epoch;
                        dirty_wires.push(out1);
                    }
                }
            }
        }
    }
    if active_ops.len() > 1 {
        active_ops.sort_unstable();
    }
}

/// Evaluates the 1-pass Exact Algebraic Tree Fast-Path for reconvergence-free cones
/// `{Add, Sub, Split}*[Mul | Eqz]?`. When `wires_opt` is `None`, checks topological
/// applicability only (used by `exact_wake_sensitivity_node_evals_with_mode`).
#[allow(clippy::too_many_arguments)]
pub(super) fn eval_algebraic_tree_cone(
    out_base: usize,
    out_count: usize,
    width: Width,
    ops: &[CombOp],
    active_ops: &[usize],
    visited_wire: &[u32],
    vis_epoch: u32,
    wires_opt: Option<&[u64]>,
    wire_sens: &mut [f64],
    wire_uniform: &mut [bool],
) -> bool {
    for port in 0..out_count {
        let w = out_base + port;
        wire_sens[w] = 1.0;
        wire_uniform[w] = true;
    }
    let card = 2.0f64.powi(i32::from(width.bits()));
    let denom = card - 1.0;
    for &op_idx in active_ops {
        match ops[op_idx] {
            CombOp::Add {
                lhs,
                rhs,
                out,
                width: op_w,
            }
            | CombOp::Sub {
                lhs,
                rhs,
                out,
                width: op_w,
            } => {
                if op_w != width {
                    return false;
                }
                let lhs_dirty = visited_wire[lhs] == vis_epoch;
                let rhs_dirty = visited_wire[rhs] == vis_epoch;
                if lhs_dirty == rhs_dirty {
                    return false;
                }
                let dirty_in = if lhs_dirty { lhs } else { rhs };
                if !wire_uniform[dirty_in] {
                    return false;
                }
                wire_sens[out] = 1.0;
                wire_uniform[out] = true;
            }
            CombOp::Split {
                arg,
                out0,
                out1,
                width: op_w,
            } => {
                if op_w != width || !wire_uniform[arg] {
                    return false;
                }
                wire_sens[out0] = 1.0;
                wire_uniform[out0] = true;
                wire_sens[out1] = 1.0;
                wire_uniform[out1] = true;
            }
            CombOp::Mul {
                lhs,
                rhs,
                out,
                width: op_w,
            } => {
                if op_w != width {
                    return false;
                }
                let lhs_dirty = visited_wire[lhs] == vis_epoch;
                let rhs_dirty = visited_wire[rhs] == vis_epoch;
                if lhs_dirty == rhs_dirty {
                    return false;
                }
                let (dirty_in, fixed_in) = if lhs_dirty { (lhs, rhs) } else { (rhs, lhs) };
                if !wire_uniform[dirty_in] {
                    return false;
                }
                if let Some(wires) = wires_opt {
                    let c = width.normalize(wires[fixed_in]);
                    let gcd_pow2 = if c == 0 {
                        card
                    } else {
                        2.0f64.powi(
                            i32::try_from(c.trailing_zeros().min(u32::from(width.bits())))
                                .expect("trailing-zero count fits i32"),
                        )
                    };
                    wire_sens[out] = (card - gcd_pow2) / denom;
                }
                wire_uniform[out] = false;
            }
            CombOp::Eqz {
                arg,
                out,
                width: op_w,
            } => {
                if op_w != width || !wire_uniform[arg] {
                    return false;
                }
                if let Some(wires) = wires_opt {
                    let x_base = width.normalize(wires[arg]);
                    wire_sens[out] = if x_base == 0 { 1.0 } else { 1.0 / denom };
                }
                wire_uniform[out] = false;
            }
            CombOp::Trunc { .. } | CombOp::Ext { .. } => {
                return false;
            }
        }
    }
    true
}

#[inline]
pub(super) fn fill_exact_candidate_values(width: Width, actual: u64, out: &mut [u64; 16]) -> usize {
    let actual = width.normalize(actual);
    let cardinality = 1u64 << width.bits();
    let mut len = 0usize;
    for value in 0..cardinality {
        if value != actual {
            out[len] = value;
            len += 1;
        }
    }
    len
}

#[inline]
pub(super) fn fill_exact_candidate_values_vec(width: Width, actual: u64, out: &mut Vec<u64>) {
    let actual = width.normalize(actual);
    let cardinality = 1u64 << width.bits();
    out.clear();
    let needed = (cardinality as usize).saturating_sub(1);
    out.reserve(needed.saturating_sub(out.capacity()));
    for value in 0..cardinality {
        if value != actual {
            out.push(value);
        }
    }
}

#[inline]
pub(super) const fn comb_op_output_base(op: CombOp) -> usize {
    match op {
        CombOp::Add { out, .. }
        | CombOp::Sub { out, .. }
        | CombOp::Mul { out, .. }
        | CombOp::Eqz { out, .. }
        | CombOp::Trunc { out, .. }
        | CombOp::Ext { out, .. } => out,
        CombOp::Split { out0, .. } => out0,
    }
}

#[inline]
pub(super) fn eval_comb_op(op: CombOp, wires: &mut [u64]) {
    match op {
        CombOp::Add {
            lhs,
            rhs,
            out,
            width,
        } => wires[out] = width.add(wires[lhs], wires[rhs]),
        CombOp::Sub {
            lhs,
            rhs,
            out,
            width,
        } => wires[out] = width.sub(wires[lhs], wires[rhs]),
        CombOp::Mul {
            lhs,
            rhs,
            out,
            width,
        } => wires[out] = width.mul(wires[lhs], wires[rhs]),
        CombOp::Eqz { arg, out, width } => wires[out] = width.eqz(wires[arg]),
        CombOp::Split {
            arg,
            out0,
            out1,
            width,
        } => {
            let v = width.normalize(wires[arg]);
            wires[out0] = v;
            wires[out1] = v;
        }
        CombOp::Trunc {
            arg,
            out,
            dst_width,
        }
        | CombOp::Ext {
            arg,
            out,
            dst_width,
        } => wires[out] = dst_width.normalize(wires[arg]),
    }
}

pub(super) fn candidate_values(
    width: Width,
    actual: u64,
    sample_count: usize,
    rng: &mut impl Rng,
) -> Result<Vec<u64>, SensitivityError> {
    let actual = width.normalize(actual);
    if width.bits() <= EXACT_SENSITIVITY_MAX_BITS {
        let cardinality = 1u64 << width.bits();
        return Ok((0..cardinality).filter(|&value| value != actual).collect());
    }
    if sample_count == 0 {
        return Err(SensitivityError::EmptySample);
    }

    let max_distinct = if width.bits() == 64 {
        usize::MAX
    } else {
        ((1u64 << width.bits()) - 1) as usize
    };
    let target = sample_count.min(max_distinct);
    let mut selected = BTreeSet::new();
    while selected.len() < target {
        let candidate = width.normalize(rng.next_u64());
        if candidate != actual {
            selected.insert(candidate);
        }
    }
    Ok(selected.into_iter().collect())
}
