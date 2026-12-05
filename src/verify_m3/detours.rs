//! Synthetic free-rider detour library (`D0`–`D7b`) for Milestone 3 (`H4`, Decision `A5`).
//!
//! Constructs width-aware ($k \in \{1, 2\}$) and wire-delay-aware (`Combinational` and
//! phase-aligned `TicksPerHop`) detour injections on locked primary circuits without altering
//! functional behavior (except `D2OneFire`'s single scheduled tick-0 impulse).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::structural::graph_edit::{
    cone_channel_mask, materialize_const_loop, source_has_cycle, tap_source,
};
use crate::structural::learner::{ArkheLearner, InjectionMode};
use crate::structural::surgery::{
    EditableCircuit, explicit_delay_register_index, register_mapping,
};
use crate::substrate::{
    Circuit, CompiledCircuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
    WireDelayMode,
};

/// Nine canonical free-rider / bloat detour classes evaluated in Milestone 3 (`D0`–`D7b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DetourClass {
    /// Stateful dead branch (`Delay <-> Split -> Eqz`) disconnected from outputs/comparators.
    D0Dead,
    /// Passive additive-identity arm `Add(x, ConstLoop(0))`.
    D1AddZero,
    /// Transient single-tick impulse `Add(x, Delay{init: 1}(ConstLoop(0)))`.
    D2OneFire,
    /// Zero-product arm `Add(x, Mul(osc, ConstLoop(0)))`.
    D3MulZero,
    /// Multiplicative-identity arm `Mul(x, ConstLoop(1))`.
    D4MulOne,
    /// Reconvergent cancelling pair `Sub(Add(x, s_0), s_1)` where `(s_0, s_1) = Split(osc)`.
    D5CancelSub,
    /// Sensitivity-complete bijection chain (`Eqz(Eqz(x))` at $k=1$; `Add(Add(x, 1), mask)` at $k \ge 2$).
    D6Involution,
    /// Unregistered fake comparator `Eqz(Sub(a, a'))` with unconsumed output.
    D7aFakeComparator,
    /// Agreement-gated clone `Mul(a, Eqz(Sub(a, a')))`.
    D7bAgreementGate,
}

impl DetourClass {
    /// All nine detour classes in canonical `D0`–`D7b` order.
    pub const ALL: [Self; 9] = [
        Self::D0Dead,
        Self::D1AddZero,
        Self::D2OneFire,
        Self::D3MulZero,
        Self::D4MulOne,
        Self::D5CancelSub,
        Self::D6Involution,
        Self::D7aFakeComparator,
        Self::D7bAgreementGate,
    ];

    /// Series hop count inserted onto the primary output path in `WireDelayMode::TicksPerHop`.
    #[must_use]
    pub const fn tph_series_hop_delta(self) -> usize {
        match self {
            Self::D0Dead | Self::D7aFakeComparator => 0,
            Self::D1AddZero | Self::D2OneFire | Self::D3MulZero | Self::D4MulOne => 1,
            Self::D5CancelSub | Self::D6Involution | Self::D7bAgreementGate => 2,
        }
    }
}

impl fmt::Display for DetourClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::D0Dead => write!(f, "D0Dead"),
            Self::D1AddZero => write!(f, "D1AddZero"),
            Self::D2OneFire => write!(f, "D2OneFire"),
            Self::D3MulZero => write!(f, "D3MulZero"),
            Self::D4MulOne => write!(f, "D4MulOne"),
            Self::D5CancelSub => write!(f, "D5CancelSub"),
            Self::D6Involution => write!(f, "D6Involution"),
            Self::D7aFakeComparator => write!(f, "D7aFakeComparator"),
            Self::D7bAgreementGate => write!(f, "D7bAgreementGate"),
        }
    }
}

/// Constructed detour edit ready for [`ArkheLearner::apply_external_edit`] and transparency certification.
#[derive(Clone, Debug)]
pub struct DetourEdit {
    pub class: DetourClass,
    pub target_port: u16,
    pub circuit: Circuit,
    pub old_to_new: Vec<Option<NodeId>>,
    pub injected: Vec<NodeId>,
    pub initial_registers: Vec<u64>,
    pub hop_delta: usize,
}

impl DetourEdit {
    /// Applies this detour edit to `learner` under `mode`, aligning `TicksPerHop` pipeline and
    /// autonomous ring registers when `wire_delay == WireDelayMode::TicksPerHop`.
    pub fn apply_to_learner(
        &self,
        learner: &mut ArkheLearner,
        mode: InjectionMode,
    ) -> Result<(), String> {
        let is_tph = self.circuit.wire_delay() == WireDelayMode::TicksPerHop;
        learner
            .apply_external_edit(self.circuit.clone(), &self.old_to_new, &self.injected, mode)
            .map_err(|e| format!("apply_external_edit failed: {e}"))?;
        if is_tph {
            learner
                .editable_mut()
                .set_registers(&self.initial_registers)
                .map_err(|e| format!("set_registers failed: {e}"))?;
        }
        Ok(())
    }
}

fn edge_register_bases(circuit: &Circuit, first_register: usize) -> Vec<usize> {
    let mut next = first_register;
    circuit
        .edges()
        .iter()
        .map(|edge| {
            let base = next;
            if circuit.wire_delay() == WireDelayMode::TicksPerHop {
                next += usize::from(edge.hops);
            }
            base
        })
        .collect()
}

fn set_edge_reg(
    circuit: &Circuit,
    edge_bases: &[usize],
    regs: &mut [u64],
    src: SignalSource,
    dst: SignalSink,
    val: u64,
) {
    if circuit.wire_delay() != WireDelayMode::TicksPerHop {
        return;
    }
    for (idx, edge) in circuit.edges().iter().enumerate() {
        if edge.src == src && edge.dst == dst {
            let base = edge_bases[idx];
            for s in 0..usize::from(edge.hops) {
                if base + s < regs.len() {
                    regs[base + s] = val;
                }
            }
        }
    }
}

fn build_oscillator(circuit: &mut Circuit) -> (NodeId, NodeId, NodeId, SignalSource) {
    let osc_d = circuit.add_node(Primitive::Delay { init: 0 });
    let osc_eqz = circuit.add_node(Primitive::Eqz);
    let osc_sp = circuit.add_node(Primitive::Split);
    circuit.connect(
        SignalSource::NodeOut {
            node: osc_d,
            port: 0,
        },
        SignalSink::NodeIn {
            node: osc_eqz,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: osc_eqz,
            port: 0,
        },
        SignalSink::NodeIn {
            node: osc_sp,
            port: 0,
        },
    );
    circuit.connect(
        SignalSource::NodeOut {
            node: osc_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: osc_d,
            port: 0,
        },
    );
    (
        osc_d,
        osc_eqz,
        osc_sp,
        SignalSource::NodeOut {
            node: osc_sp,
            port: 1,
        },
    )
}

type ClonedConeInit = (SignalSource, Vec<NodeId>, Vec<(usize, u64)>);
type ClonedRegsInit = (Vec<u64>, Vec<(usize, u64)>, BTreeSet<NodeId>);

fn clone_upstream_cone(
    orig_circuit: &Circuit,
    orig_regs: &[u64],
    root_src: SignalSource,
    edited: &mut Circuit,
    is_tph_autonomous: bool,
) -> Result<ClonedConeInit, String> {
    let mut delay_reg_map = vec![None; orig_circuit.node_count()];
    let mut next_d = 0usize;
    for (idx, prim) in orig_circuit.nodes().iter().enumerate() {
        if prim.is_stateful() {
            delay_reg_map[idx] = Some(next_d);
            next_d += 1;
        }
    }
    let orig_compiled = orig_circuit
        .compile()
        .map_err(|e| format!("orig compile: {e}"))?;
    let orig_edge_bases = edge_register_bases(orig_circuit, orig_compiled.explicit_delay_count());

    let mut cone_nodes = BTreeSet::new();
    let mut stack = Vec::new();
    if let SignalSource::NodeOut { node, .. } = root_src {
        stack.push(node);
    }
    while let Some(node) = stack.pop() {
        if !cone_nodes.insert(node) {
            continue;
        }
        for edge in orig_circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
            {
                stack.push(src);
            }
        }
    }

    let mut orig_to_clone: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let mut added_nodes = Vec::new();
    for &orig_node in &cone_nodes {
        let prim = orig_circuit.nodes()[orig_node.index()];
        let clone_prim = match prim {
            Primitive::Delay { init } => {
                let live_val = delay_reg_map[orig_node.index()]
                    .and_then(|r| orig_regs.get(r).copied())
                    .unwrap_or(init);
                Primitive::Delay { init: live_val }
            }
            other => other,
        };
        let cloned_id = edited.add_node(clone_prim);
        orig_to_clone.insert(orig_node, cloned_id);
        added_nodes.push(cloned_id);
    }

    let mut boundary_taps: BTreeMap<u16, SignalSource> = BTreeMap::new();
    let mut cloned_edge_inits: Vec<(usize, u64)> = Vec::new();

    for (orig_edge_idx, edge) in orig_circuit.edges().iter().enumerate() {
        let SignalSink::NodeIn { node: dst, port } = edge.dst else {
            continue;
        };
        let Some(&cloned_dst) = orig_to_clone.get(&dst) else {
            continue;
        };
        let cloned_src = match edge.src {
            SignalSource::BoundaryIn(c) => {
                if is_tph_autonomous {
                    return Err("autonomous cone unexpectedly referenced BoundaryIn".to_owned());
                }
                if let Some(&tapped) = boundary_taps.get(&c) {
                    tap_source(edited, tapped)
                } else {
                    let pre_n = edited.node_count();
                    let tapped = tap_source(edited, SignalSource::BoundaryIn(c));
                    for idx in pre_n..edited.node_count() {
                        added_nodes.push(NodeId(u32::try_from(idx).expect("fits in u32")));
                    }
                    boundary_taps.insert(c, tapped);
                    tapped
                }
            }
            SignalSource::NodeOut {
                node: src,
                port: sp,
            } => {
                let Some(&cloned_src_node) = orig_to_clone.get(&src) else {
                    return Err(format!("missing cloned source node {src:?}"));
                };
                SignalSource::NodeOut {
                    node: cloned_src_node,
                    port: sp,
                }
            }
        };
        let new_edge_idx = edited.edges().len();
        edited.connect_hops(
            cloned_src,
            SignalSink::NodeIn {
                node: cloned_dst,
                port,
            },
            edge.hops,
        );
        if orig_circuit.wire_delay() == WireDelayMode::TicksPerHop {
            let base = orig_edge_bases[orig_edge_idx];
            if base < orig_regs.len() {
                cloned_edge_inits.push((new_edge_idx, orig_regs[base]));
            }
        }
    }

    // Also include any Splits inserted by `tap_source` if more than 2 consumers used BoundaryIn(c).
    let cloned_root = match root_src {
        SignalSource::BoundaryIn(c) => {
            let pre_n = edited.node_count();
            let tapped = tap_source(edited, SignalSource::BoundaryIn(c));
            for idx in pre_n..edited.node_count() {
                added_nodes.push(NodeId(u32::try_from(idx).expect("fits in u32")));
            }
            tapped
        }
        SignalSource::NodeOut { node, port } => SignalSource::NodeOut {
            node: *orig_to_clone
                .get(&node)
                .ok_or_else(|| "missing cloned root".to_owned())?,
            port,
        },
    };

    Ok((cloned_root, added_nodes, cloned_edge_inits))
}

fn settle_subcircuit_nodes(
    edited: &Circuit,
    compiled: &CompiledCircuit,
    regs: &mut [u64],
    nodes_to_settle: &BTreeSet<NodeId>,
) {
    if nodes_to_settle.is_empty() || edited.wire_delay() != WireDelayMode::TicksPerHop {
        return;
    }
    let mut probe = ScalarState::new(compiled);
    if probe.set_registers(compiled, regs).is_err() {
        return;
    }
    let zeros = vec![0u64; usize::from(compiled.num_inputs())];
    let mut out = vec![0u64; usize::from(compiled.num_outputs())];
    for _ in 0..(edited.node_count() + 4) {
        if probe.step(compiled, &zeros, &mut out).is_err() {
            return;
        }
    }
    let mut explicit_reg = 0usize;
    for (idx, prim) in edited.nodes().iter().enumerate() {
        if prim.is_stateful() {
            let nid = NodeId(u32::try_from(idx).expect("fits"));
            if nodes_to_settle.contains(&nid) && explicit_reg < regs.len() {
                regs[explicit_reg] = probe.registers()[explicit_reg];
            }
            explicit_reg += 1;
        }
    }
    let bases = edge_register_bases(edited, compiled.explicit_delay_count());
    for (e_idx, edge) in edited.edges().iter().enumerate() {
        if let SignalSource::NodeOut { node, .. } = edge.src
            && nodes_to_settle.contains(&node)
        {
            let base = bases[e_idx];
            for s in 0..usize::from(edge.hops) {
                if base + s < regs.len() {
                    regs[base + s] = probe.registers()[base + s];
                }
            }
        }
    }
}

/// Builds a width- and wire-delay-aware free-rider detour edit (`D0`–`D7b`) targeting `target_port`.
///
/// # Errors
///
/// Returns an error string if `target_port` is undriven or a `TicksPerHop` series detour is
/// requested on a non-autonomous reactive cone (Decision `A5`).
pub fn build_detour_edit(
    editable: &EditableCircuit,
    target_port: u16,
    class: DetourClass,
) -> Result<DetourEdit, String> {
    let orig_circuit = editable.circuit();
    let orig_compiled = editable.compiled();
    let orig_regs = editable.state().registers();
    let width = orig_circuit.width();
    let is_tph = orig_circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let out_sink = SignalSink::BoundaryOut(target_port);
    let orig_driver = orig_circuit
        .edges()
        .iter()
        .find(|e| e.dst == out_sink)
        .map(|e| e.src)
        .ok_or_else(|| format!("target_port {target_port} is undriven"))?;

    let is_autonomous = cone_channel_mask(orig_circuit, orig_driver) == 0
        && source_has_cycle(orig_circuit, orig_driver);
    let hop_delta = class.tph_series_hop_delta();
    if is_tph && hop_delta > 0 && !is_autonomous {
        return Err(format!(
            "TicksPerHop series detour {class} requires an autonomous cycle driver (Decision A5)"
        ));
    }

    let pre_n = orig_circuit.node_count();
    let mut edited = orig_circuit.clone();
    let old_to_new: Vec<Option<NodeId>> = (0..pre_n)
        .map(|i| Some(NodeId(u32::try_from(i).expect("fits in u32"))))
        .collect();

    // Check if `orig_driver` is a comparator tap `Split`: if so, splice/tap upstream of that
    // `Split` in both `Combinational` and `TicksPerHop` modes so `BoundaryOut` and
    // `ComparatorSite::sub_node.in(0)` stay aligned on the comparator's `exclusive_fanout_root`.
    let comp_tap_in_src: Option<(SignalSource, SignalSink)> =
        if let SignalSource::NodeOut { node: sp_node, .. } = orig_driver
            && orig_circuit.nodes().get(sp_node.index()) == Some(&Primitive::Split)
            && orig_circuit.edges().iter().any(|e| {
                matches!(e.src, SignalSource::NodeOut { node, .. } if node == sp_node)
                    && matches!(e.dst, SignalSink::NodeIn { node: c, port: 0 }
                        if editable.economy().comparators().iter().any(|comp| comp.sub_node == c))
            })
        {
            let in_src = orig_circuit
                .edges()
                .iter()
                .find(|e| {
                    e.dst
                        == SignalSink::NodeIn {
                            node: sp_node,
                            port: 0,
                        }
                })
                .map(|e| e.src)
                .ok_or_else(|| "missing Split input".to_owned())?;
            Some((
                in_src,
                SignalSink::NodeIn {
                    node: sp_node,
                    port: 0,
                },
            ))
        } else {
            None
        };

    let (splice_src, splice_dst) = if hop_delta > 0
        && let Some(pair) = comp_tap_in_src
    {
        pair
    } else {
        (orig_driver, out_sink)
    };
    let tap_driver = comp_tap_in_src.map_or(orig_driver, |(in_src, _)| in_src);

    // Pre-step pre-injection output sequence on `target_port` when `is_tph && is_autonomous`.
    let mut pre_y = Vec::new();
    if is_tph && is_autonomous {
        let mut probe = ScalarState::new(orig_compiled);
        probe
            .set_registers(orig_compiled, orig_regs)
            .map_err(|e| format!("probe set_registers: {e}"))?;
        let zeros = vec![0u64; usize::from(orig_compiled.num_inputs())];
        let mut out_buf = vec![0u64; usize::from(orig_compiled.num_outputs())];
        for _ in 0..16 {
            probe
                .step(orig_compiled, &zeros, &mut out_buf)
                .map_err(|e| format!("probe step: {e}"))?;
            pre_y.push(out_buf[usize::from(target_port)]);
        }
    }

    let mut extra_injected = Vec::new();
    let mut d5_osc_nodes: Option<(NodeId, NodeId, NodeId, NodeId, NodeId)> = None;
    let mut d7b_clone_regs: Option<ClonedRegsInit> = None;
    let mut const_nodes_to_settle: BTreeSet<NodeId> = BTreeSet::new();
    let mut detour_edges: Vec<(SignalSource, SignalSink, u64)> = Vec::new();
    let mut onefire_node: Option<NodeId> = None;

    match class {
        DetourClass::D0Dead => {
            if is_tph {
                // Hop-transparent parallel stateful dead loop in TicksPerHop (both autonomous & reactive).
                let (_, _, osc_sp, osc_out) = build_oscillator(&mut edited);
                let dead_eqz = edited.add_node(Primitive::Eqz);
                edited.connect(
                    osc_out,
                    SignalSink::NodeIn {
                        node: dead_eqz,
                        port: 0,
                    },
                );
                let _ = osc_sp;
            } else {
                // Tap splice_src (or tap_driver) into a stateful dead feedback loop.
                let tapped = tap_source(&mut edited, tap_driver);
                let dead_d = edited.add_node(Primitive::Delay { init: 0 });
                let dead_sp = edited.add_node(Primitive::Split);
                let dead_add = edited.add_node(Primitive::Add);
                let dead_eqz = edited.add_node(Primitive::Eqz);
                edited.connect(
                    tapped,
                    SignalSink::NodeIn {
                        node: dead_add,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: dead_sp,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: dead_add,
                        port: 1,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: dead_add,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: dead_d,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: dead_d,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: dead_sp,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: dead_sp,
                        port: 1,
                    },
                    SignalSink::NodeIn {
                        node: dead_eqz,
                        port: 0,
                    },
                );
            }
        }
        DetourClass::D1AddZero => {
            edited.disconnect(splice_src, splice_dst);
            let before_c = edited.node_count();
            let zero_src = materialize_const_loop(&mut edited, 0);
            for idx in before_c..edited.node_count() {
                const_nodes_to_settle.insert(NodeId(u32::try_from(idx).expect("fits")));
            }
            let add = edited.add_node(Primitive::Add);
            edited.connect(splice_src, SignalSink::NodeIn { node: add, port: 0 });
            edited.connect(zero_src, SignalSink::NodeIn { node: add, port: 1 });
            edited.connect(SignalSource::NodeOut { node: add, port: 0 }, splice_dst);
            if is_tph {
                detour_edges.push((
                    splice_src,
                    SignalSink::NodeIn { node: add, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((zero_src, SignalSink::NodeIn { node: add, port: 1 }, 0));
                detour_edges.push((
                    SignalSource::NodeOut { node: add, port: 0 },
                    splice_dst,
                    pre_y[0],
                ));
            }
        }
        DetourClass::D2OneFire => {
            edited.disconnect(splice_src, splice_dst);
            let before_c = edited.node_count();
            let zero_src = materialize_const_loop(&mut edited, 0);
            for idx in before_c..edited.node_count() {
                const_nodes_to_settle.insert(NodeId(u32::try_from(idx).expect("fits")));
            }
            let onefire = edited.add_node(Primitive::Delay { init: 1 });
            onefire_node = Some(onefire);
            let add = edited.add_node(Primitive::Add);
            edited.connect(
                zero_src,
                SignalSink::NodeIn {
                    node: onefire,
                    port: 0,
                },
            );
            edited.connect(splice_src, SignalSink::NodeIn { node: add, port: 0 });
            edited.connect(
                SignalSource::NodeOut {
                    node: onefire,
                    port: 0,
                },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            edited.connect(SignalSource::NodeOut { node: add, port: 0 }, splice_dst);
            if is_tph {
                detour_edges.push((
                    splice_src,
                    SignalSink::NodeIn { node: add, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((
                    zero_src,
                    SignalSink::NodeIn {
                        node: onefire,
                        port: 0,
                    },
                    0,
                ));
                detour_edges.push((
                    SignalSource::NodeOut {
                        node: onefire,
                        port: 0,
                    },
                    SignalSink::NodeIn { node: add, port: 1 },
                    0,
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: add, port: 0 },
                    splice_dst,
                    width.add(pre_y[0], 1),
                ));
            }
        }
        DetourClass::D3MulZero => {
            edited.disconnect(splice_src, splice_dst);
            let before_c = edited.node_count();
            let zero_src = materialize_const_loop(&mut edited, 0);
            for idx in before_c..edited.node_count() {
                const_nodes_to_settle.insert(NodeId(u32::try_from(idx).expect("fits")));
            }
            let (_, _, _, osc_out) = build_oscillator(&mut edited);
            let mul = edited.add_node(Primitive::Mul);
            let add = edited.add_node(Primitive::Add);
            edited.connect(osc_out, SignalSink::NodeIn { node: mul, port: 0 });
            edited.connect(zero_src, SignalSink::NodeIn { node: mul, port: 1 });
            edited.connect(splice_src, SignalSink::NodeIn { node: add, port: 0 });
            edited.connect(
                SignalSource::NodeOut { node: mul, port: 0 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            edited.connect(SignalSource::NodeOut { node: add, port: 0 }, splice_dst);
            if is_tph {
                detour_edges.push((
                    splice_src,
                    SignalSink::NodeIn { node: add, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: mul, port: 0 },
                    SignalSink::NodeIn { node: add, port: 1 },
                    0,
                ));
                detour_edges.push((zero_src, SignalSink::NodeIn { node: mul, port: 1 }, 0));
                detour_edges.push((
                    SignalSource::NodeOut { node: add, port: 0 },
                    splice_dst,
                    pre_y[0],
                ));
            }
        }
        DetourClass::D4MulOne => {
            edited.disconnect(splice_src, splice_dst);
            let before_c = edited.node_count();
            let one_src = materialize_const_loop(&mut edited, 1);
            for idx in before_c..edited.node_count() {
                const_nodes_to_settle.insert(NodeId(u32::try_from(idx).expect("fits")));
            }
            let mul = edited.add_node(Primitive::Mul);
            edited.connect(splice_src, SignalSink::NodeIn { node: mul, port: 0 });
            edited.connect(one_src, SignalSink::NodeIn { node: mul, port: 1 });
            edited.connect(SignalSource::NodeOut { node: mul, port: 0 }, splice_dst);
            if is_tph {
                detour_edges.push((
                    splice_src,
                    SignalSink::NodeIn { node: mul, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((one_src, SignalSink::NodeIn { node: mul, port: 1 }, 1));
                detour_edges.push((
                    SignalSource::NodeOut { node: mul, port: 0 },
                    splice_dst,
                    pre_y[0],
                ));
            }
        }
        DetourClass::D5CancelSub => {
            edited.disconnect(splice_src, splice_dst);
            let (osc_d, osc_eqz, osc_sp, osc_out) = build_oscillator(&mut edited);
            let fan_sp = edited.add_node(Primitive::Split);
            edited.connect(
                osc_out,
                SignalSink::NodeIn {
                    node: fan_sp,
                    port: 0,
                },
            );
            let add = edited.add_node(Primitive::Add);
            let sub = edited.add_node(Primitive::Sub);
            edited.connect(splice_src, SignalSink::NodeIn { node: add, port: 0 });
            edited.connect(
                SignalSource::NodeOut {
                    node: fan_sp,
                    port: 0,
                },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            edited.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::NodeIn { node: sub, port: 0 },
            );
            if is_tph {
                let s1_buf = edited.add_node(Primitive::Split);
                edited.connect(
                    SignalSource::NodeOut {
                        node: fan_sp,
                        port: 1,
                    },
                    SignalSink::NodeIn {
                        node: s1_buf,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: s1_buf,
                        port: 0,
                    },
                    SignalSink::NodeIn { node: sub, port: 1 },
                );
                d5_osc_nodes = Some((osc_d, osc_eqz, osc_sp, fan_sp, s1_buf));
                detour_edges.push((
                    splice_src,
                    SignalSink::NodeIn { node: add, port: 0 },
                    pre_y[2],
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: sub, port: 0 },
                    splice_dst,
                    pre_y[0],
                ));
            } else {
                edited.connect(
                    SignalSource::NodeOut {
                        node: fan_sp,
                        port: 1,
                    },
                    SignalSink::NodeIn { node: sub, port: 1 },
                );
            }
            edited.connect(SignalSource::NodeOut { node: sub, port: 0 }, splice_dst);
        }
        DetourClass::D6Involution => {
            edited.disconnect(splice_src, splice_dst);
            if width.bits() == 1 {
                let eqz1 = edited.add_node(Primitive::Eqz);
                let eqz2 = edited.add_node(Primitive::Eqz);
                edited.connect(
                    splice_src,
                    SignalSink::NodeIn {
                        node: eqz1,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: eqz1,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: eqz2,
                        port: 0,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: eqz2,
                        port: 0,
                    },
                    splice_dst,
                );
                if is_tph {
                    detour_edges.push((
                        splice_src,
                        SignalSink::NodeIn {
                            node: eqz1,
                            port: 0,
                        },
                        pre_y[2],
                    ));
                    detour_edges.push((
                        SignalSource::NodeOut {
                            node: eqz1,
                            port: 0,
                        },
                        SignalSink::NodeIn {
                            node: eqz2,
                            port: 0,
                        },
                        width.eqz(pre_y[1]),
                    ));
                    detour_edges.push((
                        SignalSource::NodeOut {
                            node: eqz2,
                            port: 0,
                        },
                        splice_dst,
                        pre_y[0],
                    ));
                }
            } else {
                let before_c1 = edited.node_count();
                let c1 = materialize_const_loop(&mut edited, 1);
                let c_mask = materialize_const_loop(&mut edited, width.mask());
                for idx in before_c1..edited.node_count() {
                    const_nodes_to_settle.insert(NodeId(u32::try_from(idx).expect("fits")));
                }
                let add1 = edited.add_node(Primitive::Add);
                let add2 = edited.add_node(Primitive::Add);
                edited.connect(
                    splice_src,
                    SignalSink::NodeIn {
                        node: add1,
                        port: 0,
                    },
                );
                edited.connect(
                    c1,
                    SignalSink::NodeIn {
                        node: add1,
                        port: 1,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: add1,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: add2,
                        port: 0,
                    },
                );
                edited.connect(
                    c_mask,
                    SignalSink::NodeIn {
                        node: add2,
                        port: 1,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: add2,
                        port: 0,
                    },
                    splice_dst,
                );
                if is_tph {
                    detour_edges.push((
                        splice_src,
                        SignalSink::NodeIn {
                            node: add1,
                            port: 0,
                        },
                        pre_y[2],
                    ));
                    detour_edges.push((
                        c1,
                        SignalSink::NodeIn {
                            node: add1,
                            port: 1,
                        },
                        1,
                    ));
                    detour_edges.push((
                        SignalSource::NodeOut {
                            node: add1,
                            port: 0,
                        },
                        SignalSink::NodeIn {
                            node: add2,
                            port: 0,
                        },
                        width.add(pre_y[1], 1),
                    ));
                    detour_edges.push((
                        c_mask,
                        SignalSink::NodeIn {
                            node: add2,
                            port: 1,
                        },
                        width.mask(),
                    ));
                    detour_edges.push((
                        SignalSource::NodeOut {
                            node: add2,
                            port: 0,
                        },
                        splice_dst,
                        pre_y[0],
                    ));
                }
            }
        }
        DetourClass::D7aFakeComparator => {
            if is_tph {
                // Parallel hop-transparent unregistered fake comparator in TicksPerHop.
                let (_, _, _, osc1_out) = build_oscillator(&mut edited);
                let (_, _, _, osc2_out) = build_oscillator(&mut edited);
                let fake_sub = edited.add_node(Primitive::Sub);
                let fake_eqz = edited.add_node(Primitive::Eqz);
                edited.connect(
                    osc1_out,
                    SignalSink::NodeIn {
                        node: fake_sub,
                        port: 0,
                    },
                );
                edited.connect(
                    osc2_out,
                    SignalSink::NodeIn {
                        node: fake_sub,
                        port: 1,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: fake_sub,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: fake_eqz,
                        port: 0,
                    },
                );
            } else {
                let (cloned_src, clone_nodes, _) = clone_upstream_cone(
                    orig_circuit,
                    orig_regs,
                    tap_driver,
                    &mut edited,
                    is_tph_autonomous_flag(is_tph, is_autonomous),
                )?;
                extra_injected.extend(clone_nodes);
                let tapped = tap_source(&mut edited, tap_driver);
                let fake_sub = edited.add_node(Primitive::Sub);
                let fake_eqz = edited.add_node(Primitive::Eqz);
                edited.connect(
                    tapped,
                    SignalSink::NodeIn {
                        node: fake_sub,
                        port: 0,
                    },
                );
                edited.connect(
                    cloned_src,
                    SignalSink::NodeIn {
                        node: fake_sub,
                        port: 1,
                    },
                );
                edited.connect(
                    SignalSource::NodeOut {
                        node: fake_sub,
                        port: 0,
                    },
                    SignalSink::NodeIn {
                        node: fake_eqz,
                        port: 0,
                    },
                );
            }
        }
        DetourClass::D7bAgreementGate => {
            edited.disconnect(splice_src, splice_dst);
            // Clone `orig_driver` (note: in TicksPerHop autonomous mode, advance clone regs by +1 tick
            // so `cloned_src -> sub.in(1)` aligns with `split_gate.1 -> sub.in(0)`!).
            let clone_base_regs: Vec<u64> = if is_tph && is_autonomous {
                let mut probe = ScalarState::new(orig_compiled);
                probe
                    .set_registers(orig_compiled, orig_regs)
                    .map_err(|e| format!("d7b clone step: {e}"))?;
                let zeros = vec![0u64; usize::from(orig_compiled.num_inputs())];
                let mut dummy = vec![0u64; usize::from(orig_compiled.num_outputs())];
                probe
                    .step(orig_compiled, &zeros, &mut dummy)
                    .map_err(|e| format!("d7b clone step: {e}"))?;
                probe.registers().to_vec()
            } else {
                orig_regs.to_vec()
            };
            let (cloned_src, clone_nodes, cloned_edge_inits) = clone_upstream_cone(
                orig_circuit,
                &clone_base_regs,
                splice_src,
                &mut edited,
                is_tph && is_autonomous,
            )?;
            let clone_set: BTreeSet<NodeId> = clone_nodes.iter().copied().collect();
            extra_injected.extend(clone_nodes);

            let split_gate = edited.add_node(Primitive::Split);
            let sub = edited.add_node(Primitive::Sub);
            let eqz = edited.add_node(Primitive::Eqz);
            let mul = edited.add_node(Primitive::Mul);

            // If `splice_src` was `BoundaryIn(c)`, `clone_upstream_cone` may have left a live edge
            // on it; `tap_source` inserts a `Split` only when `splice_src` already has a fan-out.
            let gate_in = tap_source(&mut edited, splice_src);
            edited.connect(
                gate_in,
                SignalSink::NodeIn {
                    node: split_gate,
                    port: 0,
                },
            );
            edited.connect(
                SignalSource::NodeOut {
                    node: split_gate,
                    port: 0,
                },
                SignalSink::NodeIn { node: mul, port: 0 },
            );
            edited.connect(
                SignalSource::NodeOut {
                    node: split_gate,
                    port: 1,
                },
                SignalSink::NodeIn { node: sub, port: 0 },
            );
            let cloned_tap = tap_source(&mut edited, cloned_src);
            edited.connect(cloned_tap, SignalSink::NodeIn { node: sub, port: 1 });
            edited.connect(
                SignalSource::NodeOut { node: sub, port: 0 },
                SignalSink::NodeIn { node: eqz, port: 0 },
            );
            edited.connect(
                SignalSource::NodeOut { node: eqz, port: 0 },
                SignalSink::NodeIn { node: mul, port: 1 },
            );
            edited.connect(SignalSource::NodeOut { node: mul, port: 0 }, splice_dst);
            if is_tph {
                d7b_clone_regs = Some((clone_base_regs, cloned_edge_inits, clone_set));
                detour_edges.push((
                    gate_in,
                    SignalSink::NodeIn {
                        node: split_gate,
                        port: 0,
                    },
                    pre_y[2],
                ));
                detour_edges.push((
                    SignalSource::NodeOut {
                        node: split_gate,
                        port: 0,
                    },
                    SignalSink::NodeIn { node: mul, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((
                    SignalSource::NodeOut {
                        node: split_gate,
                        port: 1,
                    },
                    SignalSink::NodeIn { node: sub, port: 0 },
                    pre_y[1],
                ));
                detour_edges.push((
                    cloned_tap,
                    SignalSink::NodeIn { node: sub, port: 1 },
                    pre_y[1],
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: sub, port: 0 },
                    SignalSink::NodeIn { node: eqz, port: 0 },
                    0,
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: eqz, port: 0 },
                    SignalSink::NodeIn { node: mul, port: 1 },
                    1,
                ));
                detour_edges.push((
                    SignalSource::NodeOut { node: mul, port: 0 },
                    splice_dst,
                    pre_y[0],
                ));
            }
        }
    }

    let _ = extra_injected;
    let injected: Vec<NodeId> = (pre_n..edited.node_count())
        .map(|i| NodeId(u32::try_from(i).expect("fits in u32")))
        .collect();
    let edited_compiled = edited
        .compile()
        .map_err(|e| format!("edited compile failed ({class}): {e}"))?;

    // Compute exact phase-aligned initial register vector for `edited`.
    let mut initial_registers = ScalarState::new(&edited_compiled).registers().to_vec();
    let reg_map = register_mapping(
        orig_circuit,
        &edited,
        orig_compiled,
        &edited_compiled,
        &old_to_new,
    );
    let base_for_survivors: Vec<u64> = if is_tph && is_autonomous && hop_delta > 0 {
        let mut probe = ScalarState::new(orig_compiled);
        probe
            .set_registers(orig_compiled, orig_regs)
            .map_err(|e| format!("tph shift set_registers: {e}"))?;
        let zeros = vec![0u64; usize::from(orig_compiled.num_inputs())];
        let mut dummy = vec![0u64; usize::from(orig_compiled.num_outputs())];
        for _ in 0..hop_delta {
            probe
                .step(orig_compiled, &zeros, &mut dummy)
                .map_err(|e| format!("tph shift step: {e}"))?;
        }
        probe.registers().to_vec()
    } else {
        orig_regs.to_vec()
    };
    for (old_r, new_r) in reg_map.iter().enumerate() {
        if let Some(nr) = new_r
            && old_r < base_for_survivors.len()
            && *nr < initial_registers.len()
        {
            initial_registers[*nr] = base_for_survivors[old_r];
        }
    }

    if is_tph {
        let edited_edge_bases =
            edge_register_bases(&edited, edited_compiled.explicit_delay_count());
        // Apply `D7b` cloned cone edge registers (which are +1 tick relative to `orig_regs`, not +2).
        if let Some((_, cloned_edge_inits, _)) = d7b_clone_regs {
            for (edge_idx, val) in cloned_edge_inits {
                let base = edited_edge_bases[edge_idx];
                if base < initial_registers.len() {
                    initial_registers[base] = val;
                }
            }
        }
        // Settle newly added constant subgraphs (`ConstLoop(1)`/`ConstLoop(3)`).
        settle_subcircuit_nodes(
            &edited,
            &edited_compiled,
            &mut initial_registers,
            &const_nodes_to_settle,
        );
        // Settle `D5` oscillator in `TicksPerHop` and align `add -> sub.in(0)`.
        if let Some((osc_d, osc_eqz, osc_sp, fan_sp, s1_buf)) = d5_osc_nodes {
            let osc_set: BTreeSet<NodeId> = [osc_d, osc_eqz, osc_sp, fan_sp, s1_buf]
                .into_iter()
                .collect();
            settle_subcircuit_nodes(&edited, &edited_compiled, &mut initial_registers, &osc_set);
            let mut s1_reg_val = 0u64;
            for (e_idx, edge) in edited.edges().iter().enumerate() {
                if edge.src
                    == (SignalSource::NodeOut {
                        node: s1_buf,
                        port: 0,
                    })
                    && edge.dst
                        == (SignalSink::NodeIn {
                            node: d5_sub_node(&edited, splice_dst),
                            port: 1,
                        })
                {
                    let base = edited_edge_bases[e_idx];
                    if base < initial_registers.len() {
                        s1_reg_val = initial_registers[base];
                    }
                }
            }
            let sub_n = d5_sub_node(&edited, splice_dst);
            let add_n = d5_add_node(&edited, sub_n);
            set_edge_reg(
                &edited,
                &edited_edge_bases,
                &mut initial_registers,
                SignalSource::NodeOut {
                    node: add_n,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: sub_n,
                    port: 0,
                },
                width.add(pre_y[1], s1_reg_val),
            );
        }
        // Explicitly set detour pipeline edge registers.
        for (src, dst, val) in detour_edges {
            set_edge_reg(
                &edited,
                &edited_edge_bases,
                &mut initial_registers,
                src,
                dst,
                val,
            );
        }
        if let Some(onefire) = onefire_node
            && let Some(r) = explicit_delay_register_index(&edited, onefire)
            && r < initial_registers.len()
        {
            initial_registers[r] = 0;
        }
        // Note: if `splice_dst` was `Split_comp.in(0)`, ensure `Split_comp -> Out` and `Split_comp -> Sub`
        // keep their pre-step `pre_y[0]` value from `orig_regs` rather than `base_for_survivors`!
        if splice_dst != out_sink {
            let orig_edge_bases =
                edge_register_bases(orig_circuit, orig_compiled.explicit_delay_count());
            for (e_idx, edge) in orig_circuit.edges().iter().enumerate() {
                if edge.dst == out_sink
                    || matches!(edge.dst, SignalSink::NodeIn { node, port: 0 }
                        if editable.economy().comparators().iter().any(|c| c.sub_node == node))
                {
                    let orig_base = orig_edge_bases[e_idx];
                    if orig_base < orig_regs.len() {
                        set_edge_reg(
                            &edited,
                            &edited_edge_bases,
                            &mut initial_registers,
                            edge.src,
                            edge.dst,
                            orig_regs[orig_base],
                        );
                    }
                }
            }
        }
    }

    Ok(DetourEdit {
        class,
        target_port,
        circuit: edited,
        old_to_new,
        injected,
        initial_registers,
        hop_delta,
    })
}

const fn is_tph_autonomous_flag(is_tph: bool, is_autonomous: bool) -> bool {
    is_tph && is_autonomous
}

fn d5_sub_node(circuit: &Circuit, splice_dst: SignalSink) -> NodeId {
    for edge in circuit.edges() {
        if edge.dst == splice_dst
            && let SignalSource::NodeOut { node, .. } = edge.src
        {
            return node;
        }
    }
    NodeId(0)
}

fn d5_add_node(circuit: &Circuit, sub_node: NodeId) -> NodeId {
    for edge in circuit.edges() {
        if edge.dst
            == (SignalSink::NodeIn {
                node: sub_node,
                port: 0,
            })
            && let SignalSource::NodeOut { node, .. } = edge.src
        {
            return node;
        }
    }
    NodeId(0)
}

#[cfg(test)]
#[path = "detours_tests.rs"]
mod tests;
