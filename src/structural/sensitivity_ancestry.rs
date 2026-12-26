//! Causal ancestry: how counterfactual sensitivity is assembled into shares and eligibility.

use super::{
    CausalAncestry, ComparatorCausalAncestry, ComparatorSensitivitySnapshot, ComparatorTarget,
    NodeActivity, SensitivityError, SensitivitySnapshot, SleepSensitivityMask,
};
use crate::structural::surgery::EditableCircuit;
use crate::substrate::eval::CombOp;
use crate::substrate::{
    Circuit, CompiledCircuit, NodeId, Primitive, ScalarState, SignalSource, Width,
};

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
        None,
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
    calls: Option<&CallLayout>,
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
        calls,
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
    calls: Option<&CallLayout>,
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

    // Column in: a call's inherited credit is the sum over its members.
    let folded = calls.map(|layout| {
        let mut rows = register_eligibility.to_vec();
        rows.iter_mut().for_each(|row| layout.fold(row));
        rows
    });
    let register_eligibility = folded.as_deref().unwrap_or(register_eligibility);
    let mut call_pass = calls.map(|layout| CallPass {
        layout,
        internal: vec![0.0; wire_count * node_count],
        out_wire_to_node: &out_wire_to_node,
    });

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
            call_pass.as_mut(),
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
            call_pass.as_mut(),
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
            call_pass.as_mut(),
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

    if let Some(layout) = calls {
        port_shares
            .iter_mut()
            .chain(&mut next_register_eligibility)
            .chain(&mut comparator_shares)
            .for_each(|row| layout.expand(row));
    }

    Ok(ComparatorCausalAncestry {
        base: CausalAncestry {
            port_shares,
            next_register_eligibility,
        },
        comparator_shares,
    })
}

/// Which expanded nodes form which live macro call (plan 3.2). A call has one ancestry column, held
/// at its first member during propagation and split into equal parts on the way out.
pub(crate) struct CallLayout {
    call_of_node: Vec<Option<usize>>,
    members: Vec<Vec<usize>>,
}

impl CallLayout {
    /// `None` without live calls, which leaves every path as for primitives.
    fn of(circuit: &EditableCircuit) -> Option<Self> {
        let members: Vec<Vec<usize>> = circuit
            .live_call_members()
            .filter(|call| !call.is_empty())
            .map(|call| call.iter().map(|node| node.index()).collect())
            .collect();
        if members.is_empty() {
            return None;
        }
        let mut call_of_node = vec![None; circuit.circuit().node_count()];
        for (call, nodes) in members.iter().enumerate() {
            for &node in nodes {
                call_of_node[node] = Some(call);
            }
        }
        Some(Self {
            call_of_node,
            members,
        })
    }

    fn column(&self, node: usize) -> Option<usize> {
        self.call_of_node[node].map(|call| self.members[call][0])
    }

    /// Sums each call's entries into its column.
    fn fold(&self, row: &mut [f64]) {
        for members in &self.members {
            let total: f64 = members.iter().map(|&m| row[m]).sum();
            members.iter().for_each(|&m| row[m] = 0.0);
            row[members[0]] = total;
        }
    }

    /// Splits each call's column into equal parts on its members.
    fn expand(&self, row: &mut [f64]) {
        for members in &self.members {
            let part = row[members[0]] / members.len() as f64;
            members.iter().for_each(|&m| row[m] = part);
        }
    }
}

/// Per-assembly call state. `internal` holds what a member's wire shows to members of its own call:
/// inherited ancestry only. The ordinary wire buffer holds what leaves the call or drives a target.
struct CallPass<'a> {
    layout: &'a CallLayout,
    internal: Vec<f64>,
    out_wire_to_node: &'a [usize],
}

impl CallPass<'_> {
    #[allow(clippy::too_many_arguments)]
    fn member_op(
        &mut self,
        op: &CombOpAncestryMeta,
        column: usize,
        coefficient: f64,
        node_count: usize,
        cur_epoch: u32,
        base_wire_ancestry: &[f64],
        base_nonzero: &[bool],
        wire_ancestry: &mut [f64],
        wire_epoch: &mut [u32],
        wire_zero_epoch: &mut [u32],
    ) {
        let call = self.layout.call_of_node[op.node];
        let mut inherited = vec![0.0; node_count];
        if op.arity > 0 && op.extra_in_wires.is_empty() {
            for (&wire, &weight) in op.in_wires.iter().zip(&op.default_weights).take(op.arity) {
                let inside = self
                    .out_wire_to_node
                    .get(wire)
                    .is_some_and(|&n| n != usize::MAX && self.layout.call_of_node[n] == call);
                let buffer = if inside {
                    &self.internal[..]
                } else {
                    match classify_wire(wire, cur_epoch, wire_epoch, wire_zero_epoch, base_nonzero)
                    {
                        WireSliceKind::Zero => continue,
                        WireSliceKind::Curr(_) => &*wire_ancestry,
                        WireSliceKind::Base(_) => base_wire_ancestry,
                    }
                };
                let source = &buffer[wire * node_count..(wire + 1) * node_count];
                for (sum, &value) in inherited.iter_mut().zip(source) {
                    *sum += weight * value;
                }
            }
        }
        for wire in std::iter::once(op.out0).chain(op.out1) {
            let start = wire * node_count;
            self.internal[start..start + node_count].copy_from_slice(&inherited);
            if coefficient == 0.0 {
                wire_zero_epoch[wire] = cur_epoch;
                continue;
            }
            wire_epoch[wire] = cur_epoch;
            let outside = &mut wire_ancestry[start..start + node_count];
            for (ancestor, (dst, &value)) in outside.iter_mut().zip(&inherited).enumerate() {
                let raw = (if ancestor == column { 1.0 } else { 0.0 }) + value;
                *dst = coefficient * raw.min(1.0);
            }
        }
    }
}

/// Causal ancestry of a circuit that may hold macro calls. Live and simulated ticks use these.
impl EditableCircuit {
    /// [`assemble_causal_ancestry`] with each live call as one node.
    pub(crate) fn causal_ancestry(
        &self,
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
            self.circuit(),
            self.compiled(),
            state,
            view,
            activity,
            register_eligibility,
            trace_discount,
            &[],
            false,
            None,
            CallLayout::of(self).as_ref(),
        )
        .map(|ancestry| ancestry.base)
    }

    /// [`assemble_causal_ancestry_with_comparators`] with each live call as one node.
    #[expect(
        clippy::too_many_arguments,
        reason = "Mirrors the free function without circuit and compiled graph"
    )]
    pub(crate) fn causal_ancestry_with_comparators(
        &self,
        state: &ScalarState,
        sensitivity: &ComparatorSensitivitySnapshot,
        activity: &[NodeActivity],
        register_eligibility: &[Vec<f64>],
        trace_discount: f64,
        comparators: &[ComparatorTarget],
        is_sleep: bool,
    ) -> Result<ComparatorCausalAncestry, SensitivityError> {
        assemble_causal_ancestry_with_comparators_masked(
            self.circuit(),
            self.compiled(),
            state,
            sensitivity,
            activity,
            register_eligibility,
            trace_discount,
            comparators,
            is_sleep,
            None,
            CallLayout::of(self).as_ref(),
        )
    }

    /// [`assemble_causal_ancestry_sleep_masked`] with each live call as one node.
    #[expect(
        clippy::too_many_arguments,
        reason = "Mirrors the free function without circuit and compiled graph"
    )]
    pub(crate) fn causal_ancestry_sleep_masked(
        &self,
        state: &ScalarState,
        sensitivity: &ComparatorSensitivitySnapshot,
        activity: &[NodeActivity],
        register_eligibility: &[Vec<f64>],
        trace_discount: f64,
        comparators: &[ComparatorTarget],
        mask: SleepSensitivityMask<'_>,
    ) -> Result<ComparatorCausalAncestry, SensitivityError> {
        assemble_causal_ancestry_with_comparators_masked(
            self.circuit(),
            self.compiled(),
            state,
            sensitivity,
            activity,
            register_eligibility,
            trace_discount,
            comparators,
            true,
            Some(mask),
            CallLayout::of(self).as_ref(),
        )
    }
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
    mut call_pass: Option<&mut CallPass<'_>>,
) -> Result<(), SensitivityError> {
    for &(node, register, wire) in delay_nodes {
        let coefficient = target_sensitivity(sensitivity, comparators, node, target)?;
        let mut self_column = node;
        if let Some(pass) = call_pass.as_deref_mut()
            && let Some(column) = pass.layout.column(node)
        {
            self_column = column;
            // Inside the call: the trace alone, without sensitivity or self-credit.
            let inside = &mut pass.internal[wire * node_count..(wire + 1) * node_count];
            for (dst, &elig) in inside.iter_mut().zip(&register_eligibility[register]) {
                *dst = trace_discount * elig;
            }
        }
        if coefficient == 0.0 {
            wire_zero_epoch[wire] = cur_epoch;
            continue;
        }
        wire_epoch[wire] = cur_epoch;
        let dst_slice = &mut wire_ancestry[wire * node_count..(wire + 1) * node_count];
        let reg_elig = &register_eligibility[register];
        for (ancestor, (dst, &elig)) in dst_slice.iter_mut().zip(reg_elig).enumerate() {
            let inherited = trace_discount * elig;
            let raw = (if ancestor == self_column { 1.0 } else { 0.0 }) + inherited;
            *dst = coefficient * raw.min(1.0);
        }
    }

    for op in comb_meta {
        let node = op.node;
        let coefficient = target_sensitivity(sensitivity, comparators, node, target)?;
        if let Some(pass) = call_pass.as_deref_mut()
            && let Some(column) = pass.layout.column(node)
        {
            pass.member_op(
                op,
                column,
                coefficient,
                node_count,
                cur_epoch,
                base_wire_ancestry,
                base_nonzero,
                wire_ancestry,
                wire_epoch,
                wire_zero_epoch,
            );
            continue;
        }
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
