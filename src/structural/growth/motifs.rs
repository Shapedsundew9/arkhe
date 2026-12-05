use super::*;

pub(super) fn source_is_cross_channel(source: &SourceFeature, out_port: u16) -> bool {
    match source {
        SourceFeature::BoundaryIn(c) | SourceFeature::LagIn { channel: c, .. } => *c != out_port,
        SourceFeature::LagYhat { port, .. } | SourceFeature::LagRes { port, .. } => {
            *port != out_port
        }
        SourceFeature::NodeOut { .. } => false,
    }
}

fn source_feature_lag(source: &SourceFeature) -> u8 {
    match source {
        SourceFeature::LagIn { tau, .. }
        | SourceFeature::LagYhat { tau, .. }
        | SourceFeature::LagRes { tau, .. } => *tau,
        SourceFeature::BoundaryIn(_) | SourceFeature::NodeOut { .. } => 0,
    }
}

fn macro_spec_any_source(
    spec: &MacroCallSpec,
    pred: &mut impl FnMut(&SourceFeature) -> bool,
) -> bool {
    spec.input_bindings.iter().any(pred)
}

fn motif_any_source(motif: &CandidateMotif, mut pred: impl FnMut(&SourceFeature) -> bool) -> bool {
    match motif {
        CandidateMotif::ConstLoop(_) => false,
        CandidateMotif::Identity(u)
        | CandidateMotif::Eqz(u)
        | CandidateMotif::AddSelf(u)
        | CandidateMotif::AddConst(u, _)
        | CandidateMotif::EqzAddConst(u, _)
        | CandidateMotif::NegAddConst(u, _)
        | CandidateMotif::Neg(u)
        | CandidateMotif::ScaleEqz(u, _) => pred(u),
        CandidateMotif::AddPair(u1, u2)
        | CandidateMotif::SubPair(u1, u2)
        | CandidateMotif::MulPair(u1, u2)
        | CandidateMotif::AddEqz(u1, u2)
        | CandidateMotif::MulEqz(u1, u2)
        | CandidateMotif::MulEqzPair(u1, u2) => pred(u1) || pred(u2),
        CandidateMotif::MacroCall { input_bindings, .. } => input_bindings.iter().any(&mut pred),
        CandidateMotif::MacroEqz(spec) => macro_spec_any_source(spec, &mut pred),
        CandidateMotif::MacroBinOpFeature { call, feature, .. } => {
            macro_spec_any_source(call, &mut pred) || pred(feature)
        }
        CandidateMotif::MacroComposeSequential {
            inner,
            other_bindings,
            ..
        } => macro_spec_any_source(inner, &mut pred) || other_bindings.iter().any(&mut pred),
        CandidateMotif::MacroBinOpPair { lhs, rhs, .. } => {
            macro_spec_any_source(lhs, &mut pred) || macro_spec_any_source(rhs, &mut pred)
        }
    }
}

/// Returns `true` iff any [`SourceFeature`] referenced by `motif` belongs to a channel `c != out_port`.
#[must_use]
pub fn motif_is_cross_channel(motif: &CandidateMotif, out_port: u16) -> bool {
    motif_any_source(motif, |u| source_is_cross_channel(u, out_port))
}

pub(super) fn motif_has_band_cross_feature(
    motif: &CandidateMotif,
    out_port: u16,
    min_tau: u8,
    max_tau: u8,
) -> bool {
    motif_any_source(motif, |u| {
        let lag = source_feature_lag(u);
        source_is_cross_channel(u, out_port) && lag >= min_tau && lag <= max_tau
    })
}

#[must_use]
pub fn generate_candidate_motifs(
    u1: &SourceFeature,
    u2: Option<&SourceFeature>,
    width: Width,
    constant_offset: Option<(u64, usize)>,
    is_epoch_1: bool,
    num_channels: u16,
) -> Vec<CandidateMotif> {
    let mut candidates = Vec::new();

    // In Epoch 1, Charter §3.3 prioritizes single-operator reactive receptors on BoundaryIn
    if is_epoch_1 {
        for c in 0..num_channels {
            candidates.push(CandidateMotif::Identity(SourceFeature::BoundaryIn(c)));
            candidates.push(CandidateMotif::Eqz(SourceFeature::BoundaryIn(c)));
        }
    }

    // 1. Unary / Direct Receptors
    if !candidates.contains(&CandidateMotif::Identity(u1.clone())) {
        candidates.push(CandidateMotif::Identity(u1.clone()));
    }
    if !candidates.contains(&CandidateMotif::Eqz(u1.clone())) {
        candidates.push(CandidateMotif::Eqz(u1.clone()));
    }
    if let Some(u2_f) = u2
        && u2_f != u1
    {
        if !candidates.contains(&CandidateMotif::Identity(u2_f.clone())) {
            candidates.push(CandidateMotif::Identity(u2_f.clone()));
        }
        if !candidates.contains(&CandidateMotif::Eqz(u2_f.clone())) {
            candidates.push(CandidateMotif::Eqz(u2_f.clone()));
        }
    }

    // 2. Binary & Self-Interaction
    if width.bits() > 1 {
        candidates.push(CandidateMotif::AddSelf(u1.clone()));
    }
    if let Some(u2_f) = u2
        && u2_f != u1
    {
        candidates.push(CandidateMotif::AddPair(u1.clone(), u2_f.clone()));
        candidates.push(CandidateMotif::SubPair(u1.clone(), u2_f.clone()));
        candidates.push(CandidateMotif::SubPair(u2_f.clone(), u1.clone()));
        candidates.push(CandidateMotif::MulPair(u1.clone(), u2_f.clone()));
    }

    // 3. Constant-Loop & Shifted/Scaled Motifs
    let max_c = width.mask().min(SMALL_CONST_CANDIDATE_CAP);
    let mut constants = Vec::new();
    for c in 1..=max_c {
        constants.push(c);
    }
    if let Some((c_off, _)) = constant_offset {
        let norm_c = width.normalize(c_off);
        if norm_c != 0 && !constants.contains(&norm_c) {
            constants.push(norm_c);
        }
    }
    for &c in &constants {
        candidates.push(CandidateMotif::ConstLoop(c));
        candidates.push(CandidateMotif::AddConst(u1.clone(), c));
        if width.bits() > 1 {
            candidates.push(CandidateMotif::EqzAddConst(u1.clone(), c));
            candidates.push(CandidateMotif::NegAddConst(u1.clone(), c));
        }
        if width.bits() > 1 && c > 1 {
            candidates.push(CandidateMotif::ScaleEqz(u1.clone(), c));
        }
    }
    candidates.push(CandidateMotif::Neg(u1.clone()));

    // 4. Nonlinear Interaction Motifs
    if let Some(u2_f) = u2
        && u2_f != u1
    {
        candidates.push(CandidateMotif::AddEqz(u1.clone(), u2_f.clone()));
        candidates.push(CandidateMotif::AddEqz(u2_f.clone(), u1.clone()));
        candidates.push(CandidateMotif::MulEqz(u1.clone(), u2_f.clone()));
        candidates.push(CandidateMotif::MulEqz(u2_f.clone(), u1.clone()));
        candidates.push(CandidateMotif::MulEqzPair(u1.clone(), u2_f.clone()));
    }

    candidates
}

fn lag_in_delay_count(
    wire_delay: WireDelayMode,
    tau: u8,
    h_arm: usize,
    is_unconnected_identity: bool,
) -> usize {
    let tau_usize = usize::from(tau);
    match wire_delay {
        WireDelayMode::Combinational => tau_usize,
        WireDelayMode::TicksPerHop => {
            if is_unconnected_identity {
                if tau == 2 {
                    0
                } else if tau == 1 {
                    1
                } else {
                    tau_usize.saturating_sub(1) / 2
                }
            } else {
                tau_usize.saturating_sub(h_arm) / 2
            }
        }
    }
}

fn materialize_source_aligned(
    circuit: &mut Circuit,
    source: &SourceFeature,
    _out_port: u16,
    h_arm: usize,
    is_unconnected_identity: bool,
) -> SignalSource {
    match source {
        SourceFeature::BoundaryIn(c) => SignalSource::BoundaryIn(*c),
        SourceFeature::NodeOut { node, port } => SignalSource::NodeOut {
            node: *node,
            port: *port,
        },
        SourceFeature::LagIn { channel, tau } => {
            let n_delay =
                lag_in_delay_count(circuit.wire_delay(), *tau, h_arm, is_unconnected_identity);
            let mut curr = tap_source(circuit, SignalSource::BoundaryIn(*channel));
            for _ in 0..n_delay {
                let delay = circuit.add_node(Primitive::Delay { init: 0 });
                circuit.connect(
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            curr
        }
        SourceFeature::LagYhat { port, tau } => {
            let old_edge = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(*port))
                .expect("driven output port exists");
            let mut driver = old_edge.src;
            if let SignalSource::NodeOut { node, .. } = driver
                && circuit.nodes().get(node.index()) == Some(&Primitive::Split)
            {
                let consumers = circuit
                    .edges()
                    .iter()
                    .filter(|e| matches!(e.src, SignalSource::NodeOut { node: n, .. } if n == node))
                    .count();
                if consumers == 1
                    && let Some(in_edge) = circuit
                        .edges()
                        .iter()
                        .find(|e| e.dst == SignalSink::NodeIn { node, port: 0 })
                {
                    driver = in_edge.src;
                }
            }
            let mut curr = tap_source(circuit, driver);
            for _ in 0..*tau {
                let delay = circuit.add_node(Primitive::Delay { init: 0 });
                circuit.connect(
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            curr
        }
        SourceFeature::LagRes { port, tau } => {
            let s_tap = tap_source(circuit, SignalSource::BoundaryIn(*port));
            let old_edge = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(*port))
                .expect("driven output port exists");
            let mut driver = old_edge.src;
            if let SignalSource::NodeOut { node, .. } = driver
                && circuit.nodes().get(node.index()) == Some(&Primitive::Split)
            {
                let consumers = circuit
                    .edges()
                    .iter()
                    .filter(|e| matches!(e.src, SignalSource::NodeOut { node: n, .. } if n == node))
                    .count();
                if consumers == 1
                    && let Some(in_edge) = circuit
                        .edges()
                        .iter()
                        .find(|e| e.dst == SignalSink::NodeIn { node, port: 0 })
                {
                    driver = in_edge.src;
                }
            }
            let y_tap = tap_source(circuit, driver);
            let d_node = circuit.add_node(Primitive::Delay { init: 0 });
            circuit.connect(
                y_tap,
                SignalSink::NodeIn {
                    node: d_node,
                    port: 0,
                },
            );
            let y_lag1 = SignalSource::NodeOut {
                node: d_node,
                port: 0,
            };

            let sub_node = circuit.add_node(Primitive::Sub);
            let s_tap2 = tap_source(circuit, s_tap);
            circuit.connect(
                s_tap2,
                SignalSink::NodeIn {
                    node: sub_node,
                    port: 0,
                },
            );
            circuit.connect(
                y_lag1,
                SignalSink::NodeIn {
                    node: sub_node,
                    port: 1,
                },
            );
            let mut curr = SignalSource::NodeOut {
                node: sub_node,
                port: 0,
            };

            for _ in 1..*tau {
                let delay = circuit.add_node(Primitive::Delay { init: 0 });
                circuit.connect(
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            curr
        }
    }
}

fn materialize_eqz_tap(
    circuit: &mut Circuit,
    source: &SourceFeature,
    out_port: u16,
    h_arm: usize,
) -> SignalSource {
    let eqz = circuit.add_node(Primitive::Eqz);
    let src = materialize_source_aligned(circuit, source, out_port, h_arm, false);
    let tapped = tap_source(circuit, src);
    circuit.connect(tapped, SignalSink::NodeIn { node: eqz, port: 0 });
    SignalSource::NodeOut { node: eqz, port: 0 }
}

fn materialize_add_const_with_hops(
    circuit: &mut Circuit,
    source: &SourceFeature,
    c: u64,
    out_port: u16,
    h_arm: usize,
) -> SignalSource {
    let add = circuit.add_node(Primitive::Add);
    let u_src = materialize_source_aligned(circuit, source, out_port, h_arm, false);
    let u_tap = tap_source(circuit, u_src);
    circuit.connect(u_tap, SignalSink::NodeIn { node: add, port: 0 });
    let c_src = materialize_const_loop(circuit, c);
    circuit.connect(c_src, SignalSink::NodeIn { node: add, port: 1 });
    SignalSource::NodeOut { node: add, port: 0 }
}

pub(super) fn materialize_motif_with_stack(
    circuit: &mut Circuit,
    motif: &CandidateMotif,
    out_port: u16,
    is_driven: bool,
) -> SignalSource {
    let stack_offset = usize::from(is_driven);
    let arm_hops = |motif_hops: usize| -> usize { motif_hops + 1 + stack_offset };
    match motif {
        CandidateMotif::Identity(u) => {
            let src = if !is_driven {
                materialize_source_aligned(circuit, u, out_port, 0, true)
            } else {
                materialize_source_aligned(circuit, u, out_port, arm_hops(0), false)
            };
            tap_source(circuit, src)
        }
        CandidateMotif::Eqz(u) => materialize_eqz_tap(circuit, u, out_port, arm_hops(1)),
        CandidateMotif::AddSelf(u) => {
            let add = circuit.add_node(Primitive::Add);
            let split = circuit.add_node(Primitive::Split);
            let src = materialize_source_aligned(circuit, u, out_port, arm_hops(2), false);
            let tapped = tap_source(circuit, src);
            circuit.connect(
                tapped,
                SignalSink::NodeIn {
                    node: split,
                    port: 0,
                },
            );
            circuit.connect(
                SignalSource::NodeOut {
                    node: split,
                    port: 0,
                },
                SignalSink::NodeIn { node: add, port: 0 },
            );
            circuit.connect(
                SignalSource::NodeOut {
                    node: split,
                    port: 1,
                },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            SignalSource::NodeOut { node: add, port: 0 }
        }
        CandidateMotif::AddPair(u1, u2)
        | CandidateMotif::SubPair(u1, u2)
        | CandidateMotif::MulPair(u1, u2) => {
            let prim = match motif {
                CandidateMotif::AddPair(_, _) => Primitive::Add,
                CandidateMotif::SubPair(_, _) => Primitive::Sub,
                CandidateMotif::MulPair(_, _) => Primitive::Mul,
                _ => unreachable!(),
            };
            let op = circuit.add_node(prim);
            let h = arm_hops(1);
            let s1 = materialize_source_aligned(circuit, u1, out_port, h, false);
            let t1 = tap_source(circuit, s1);
            circuit.connect(t1, SignalSink::NodeIn { node: op, port: 0 });
            let s2 = materialize_source_aligned(circuit, u2, out_port, h, false);
            let t2 = tap_source(circuit, s2);
            circuit.connect(t2, SignalSink::NodeIn { node: op, port: 1 });
            SignalSource::NodeOut { node: op, port: 0 }
        }
        CandidateMotif::ConstLoop(c) => materialize_const_loop(circuit, *c),
        CandidateMotif::AddConst(u, c) => {
            materialize_add_const_with_hops(circuit, u, *c, out_port, arm_hops(1))
        }
        CandidateMotif::EqzAddConst(u, c) => {
            let eqz = circuit.add_node(Primitive::Eqz);
            let add_src = materialize_add_const_with_hops(circuit, u, *c, out_port, arm_hops(2));
            circuit.connect(add_src, SignalSink::NodeIn { node: eqz, port: 0 });
            SignalSource::NodeOut { node: eqz, port: 0 }
        }
        CandidateMotif::NegAddConst(u, c) => {
            let sub = circuit.add_node(Primitive::Sub);
            let c_src = materialize_const_loop(circuit, *c);
            circuit.connect(c_src, SignalSink::NodeIn { node: sub, port: 0 });
            let u_src = materialize_source_aligned(circuit, u, out_port, arm_hops(1), false);
            let u_tap = tap_source(circuit, u_src);
            circuit.connect(u_tap, SignalSink::NodeIn { node: sub, port: 1 });
            SignalSource::NodeOut { node: sub, port: 0 }
        }
        CandidateMotif::Neg(u) => {
            let h = arm_hops(1);
            if circuit.width().bits() > 1 {
                let mult = (1u64 << circuit.width().bits()) - 1;
                let mul = circuit.add_node(Primitive::Mul);
                let u_src = materialize_source_aligned(circuit, u, out_port, h, false);
                let u_tap = tap_source(circuit, u_src);
                circuit.connect(u_tap, SignalSink::NodeIn { node: mul, port: 0 });
                let c_src = materialize_const_loop(circuit, mult);
                circuit.connect(c_src, SignalSink::NodeIn { node: mul, port: 1 });
                SignalSource::NodeOut { node: mul, port: 0 }
            } else {
                let sub = circuit.add_node(Primitive::Sub);
                let u_src = materialize_source_aligned(circuit, u, out_port, h, false);
                let u_tap = tap_source(circuit, u_src);
                circuit.connect(u_tap, SignalSink::NodeIn { node: sub, port: 1 });
                let zero_src = materialize_const_loop(circuit, 0);
                circuit.connect(zero_src, SignalSink::NodeIn { node: sub, port: 0 });
                SignalSource::NodeOut { node: sub, port: 0 }
            }
        }
        CandidateMotif::ScaleEqz(u, c) => {
            let mul = circuit.add_node(Primitive::Mul);
            let eqz_src = materialize_eqz_tap(circuit, u, out_port, arm_hops(2));
            circuit.connect(eqz_src, SignalSink::NodeIn { node: mul, port: 0 });
            let c_src = materialize_const_loop(circuit, *c);
            circuit.connect(c_src, SignalSink::NodeIn { node: mul, port: 1 });
            SignalSource::NodeOut { node: mul, port: 0 }
        }
        CandidateMotif::AddEqz(u1, u2) | CandidateMotif::MulEqz(u1, u2) => {
            let prim = match motif {
                CandidateMotif::AddEqz(_, _) => Primitive::Add,
                CandidateMotif::MulEqz(_, _) => Primitive::Mul,
                _ => unreachable!(),
            };
            let op = circuit.add_node(prim);
            let s1 = materialize_source_aligned(circuit, u1, out_port, arm_hops(1), false);
            let t1 = tap_source(circuit, s1);
            circuit.connect(t1, SignalSink::NodeIn { node: op, port: 0 });
            let eqz_src = materialize_eqz_tap(circuit, u2, out_port, arm_hops(2));
            circuit.connect(eqz_src, SignalSink::NodeIn { node: op, port: 1 });
            SignalSource::NodeOut { node: op, port: 0 }
        }
        CandidateMotif::MulEqzPair(u1, u2) => {
            let mul = circuit.add_node(Primitive::Mul);
            let h = arm_hops(2);
            let eqz1_src = materialize_eqz_tap(circuit, u1, out_port, h);
            circuit.connect(eqz1_src, SignalSink::NodeIn { node: mul, port: 0 });
            let eqz2_src = materialize_eqz_tap(circuit, u2, out_port, h);
            circuit.connect(eqz2_src, SignalSink::NodeIn { node: mul, port: 1 });
            SignalSource::NodeOut { node: mul, port: 0 }
        }
        CandidateMotif::MacroCall { .. }
        | CandidateMotif::MacroEqz(_)
        | CandidateMotif::MacroBinOpFeature { .. }
        | CandidateMotif::MacroComposeSequential { .. }
        | CandidateMotif::MacroBinOpPair { .. } => {
            unreachable!("macro motifs materialize via materialize_macro_candidate_palette")
        }
    }
}

/// Materializes a candidate motif onto a staged circuit and stacks it onto `out_port`.
pub fn materialize_candidate(
    circuit: &mut Circuit,
    motif: &CandidateMotif,
    out_port: u16,
) -> NodeId {
    let is_driven = circuit
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    match motif {
        CandidateMotif::Neg(u) if is_driven => {
            let u_src = materialize_source_aligned(circuit, u, out_port, 2, false);
            stack_output_binary_op(circuit, Primitive::Sub, out_port, u_src)
        }
        CandidateMotif::ScaleEqz(u, c) if is_driven && *c == circuit.width().mask() => {
            let eqz_src = materialize_eqz_tap(circuit, u, out_port, 3);
            stack_output_binary_op(circuit, Primitive::Sub, out_port, eqz_src)
        }
        _ => {
            let motif_src = materialize_motif_with_stack(circuit, motif, out_port, is_driven);
            stack_output_binary_op(circuit, Primitive::Add, out_port, motif_src)
        }
    }
}

fn pal_add_node(pc: &mut PaletteCircuit, mnode: MacroNode) -> NodeId {
    let id = NodeId(u32::try_from(pc.nodes.len()).expect("node count fits in u32"));
    let normalized = match mnode {
        MacroNode::Primitive(p) => MacroNode::Primitive(p.normalized(pc.width)),
        MacroNode::Call { macro_id } => MacroNode::Call { macro_id },
    };
    pc.nodes.push(normalized);
    id
}

fn pal_connect(pc: &mut PaletteCircuit, src: SignalSource, dst: SignalSink) {
    let hops = match pc.wire_delay {
        WireDelayMode::Combinational => 0,
        WireDelayMode::TicksPerHop => 1,
    };
    pc.edges.push(Edge { src, dst, hops });
}

fn pal_disconnect(pc: &mut PaletteCircuit, src: SignalSource, dst: SignalSink) {
    pc.edges.retain(|e| !(e.src == src && e.dst == dst));
}

fn pal_tap_source(pc: &mut PaletteCircuit, source: SignalSource) -> SignalSource {
    let existing_sinks: Vec<SignalSink> = pc
        .edges
        .iter()
        .filter_map(|e| (e.src == source).then_some(e.dst))
        .collect();
    if existing_sinks.is_empty() {
        return source;
    }

    if let SignalSource::NodeOut { node, .. } = source
        && pc.nodes.get(node.index()) == Some(&MacroNode::Primitive(Primitive::Split))
    {
        let port0_used = pc
            .edges
            .iter()
            .any(|e| e.src == SignalSource::NodeOut { node, port: 0 });
        let port1_used = pc
            .edges
            .iter()
            .any(|e| e.src == SignalSource::NodeOut { node, port: 1 });
        if !port0_used {
            return SignalSource::NodeOut { node, port: 0 };
        }
        if !port1_used {
            return SignalSource::NodeOut { node, port: 1 };
        }
    }

    for &sink in &existing_sinks {
        if let SignalSink::NodeIn {
            node: sink_node,
            port: 0,
        } = sink
            && pc.nodes.get(sink_node.index()) == Some(&MacroNode::Primitive(Primitive::Split))
        {
            let port1_used = pc.edges.iter().any(|e| {
                e.src
                    == SignalSource::NodeOut {
                        node: sink_node,
                        port: 1,
                    }
            });
            if !port1_used {
                return SignalSource::NodeOut {
                    node: sink_node,
                    port: 1,
                };
            }
        }
    }

    let split_node = pal_add_node(pc, MacroNode::Primitive(Primitive::Split));
    for &sink in &existing_sinks {
        pal_disconnect(pc, source, sink);
        pal_connect(
            pc,
            SignalSource::NodeOut {
                node: split_node,
                port: 0,
            },
            sink,
        );
    }
    pal_connect(
        pc,
        source,
        SignalSink::NodeIn {
            node: split_node,
            port: 0,
        },
    );
    SignalSource::NodeOut {
        node: split_node,
        port: 1,
    }
}

fn pal_stack_output_binary_op(
    pc: &mut PaletteCircuit,
    op: Primitive,
    out_port: u16,
    corrector_src: SignalSource,
) -> NodeId {
    let out_sink = SignalSink::BoundaryOut(out_port);
    let existing_driver = pc
        .edges
        .iter()
        .find_map(|e| (e.dst == out_sink).then_some(e.src));

    match existing_driver {
        None => match corrector_src {
            SignalSource::BoundaryIn(_) => {
                let tapped = pal_tap_source(pc, corrector_src);
                let split = pal_add_node(pc, MacroNode::Primitive(Primitive::Split));
                pal_connect(
                    pc,
                    tapped,
                    SignalSink::NodeIn {
                        node: split,
                        port: 0,
                    },
                );
                pal_connect(
                    pc,
                    SignalSource::NodeOut {
                        node: split,
                        port: 0,
                    },
                    out_sink,
                );
                split
            }
            SignalSource::NodeOut { node, .. } => {
                pal_connect(pc, corrector_src, out_sink);
                node
            }
        },
        Some(driver) => {
            pal_disconnect(pc, driver, out_sink);
            let y_tap = pal_tap_source(pc, driver);
            let op_node = pal_add_node(pc, MacroNode::Primitive(op));
            pal_connect(
                pc,
                y_tap,
                SignalSink::NodeIn {
                    node: op_node,
                    port: 0,
                },
            );
            let r_tap = pal_tap_source(pc, corrector_src);
            pal_connect(
                pc,
                r_tap,
                SignalSink::NodeIn {
                    node: op_node,
                    port: 1,
                },
            );
            pal_connect(
                pc,
                SignalSource::NodeOut {
                    node: op_node,
                    port: 0,
                },
                out_sink,
            );
            op_node
        }
    }
}

fn pal_node_to_exp_id(pc: &PaletteCircuit, pal_node: NodeId) -> Option<NodeId> {
    let mut exp_cursor = 0usize;
    for (idx, &mn) in pc.nodes.iter().enumerate() {
        if idx == pal_node.index() {
            return matches!(mn, MacroNode::Primitive(_))
                .then(|| NodeId(u32::try_from(exp_cursor).expect("fits in u32")));
        }
        exp_cursor += match mn {
            MacroNode::Primitive(_) => 1,
            MacroNode::Call { macro_id } => pc.palette.get(macro_id)?.body.node_count(),
        };
    }
    None
}

fn pal_splice_comparator_onto_port(
    pc: &mut PaletteCircuit,
    expanded_pre: &Circuit,
    target_port: u16,
    alt_src: SignalSource,
) -> Option<SplicedComparator> {
    let old_out_pal = pc
        .edges
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(target_port))?
        .src;
    let old_out_exp = expanded_pre
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(target_port))?
        .src;
    let is_autonomous = cone_channel_mask(expanded_pre, old_out_exp) == 0
        && source_has_cycle(expanded_pre, old_out_exp);

    let pre_node_count = pc.nodes.len();
    let tapped_primary = pal_tap_source(pc, old_out_pal);
    let inserted_split_pal = (pc.nodes.len() > pre_node_count)
        .then(|| NodeId(u32::try_from(pre_node_count).expect("fits in u32")));
    let primary_autonomous_shifted = pc.wire_delay == WireDelayMode::TicksPerHop
        && inserted_split_pal.is_some()
        && is_autonomous;

    let sub_pal = pal_add_node(pc, MacroNode::Primitive(Primitive::Sub));
    let eqz_pal = pal_add_node(pc, MacroNode::Primitive(Primitive::Eqz));
    pal_connect(
        pc,
        tapped_primary,
        SignalSink::NodeIn {
            node: sub_pal,
            port: 0,
        },
    );
    pal_connect(
        pc,
        alt_src,
        SignalSink::NodeIn {
            node: sub_pal,
            port: 1,
        },
    );
    pal_connect(
        pc,
        SignalSource::NodeOut {
            node: sub_pal,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_pal,
            port: 0,
        },
    );

    Some(SplicedComparator {
        sub_node: pal_node_to_exp_id(pc, sub_pal)?,
        eqz_node: pal_node_to_exp_id(pc, eqz_pal)?,
        inserted_split: inserted_split_pal.and_then(|s| pal_node_to_exp_id(pc, s)),
        primary_autonomous_shifted,
    })
}

/// Maps expanded live `NodeId`s back to host [`PaletteCircuit`] [`SignalSource`]s, excluding
/// interior non-output nodes of existing `MacroNode::Call` invocations (`M4c §4.4`).
pub(super) fn exp_node_to_pal_map(editable: &EditableCircuit) -> Vec<Option<SignalSource>> {
    let exp_count = editable.circuit().node_count();
    let Some(rt) = editable.active_palette_runtime() else {
        return (0..exp_count)
            .map(|i| {
                Some(SignalSource::NodeOut {
                    node: NodeId(u32::try_from(i).expect("fits in u32")),
                    port: 0,
                })
            })
            .collect();
    };

    let mut map = vec![None; exp_count];
    let pc = rt.palette_circuit();
    let mut exp_cursor = 0usize;
    for (p_idx, &mn) in pc.nodes.iter().enumerate() {
        let pal_node = NodeId(u32::try_from(p_idx).expect("fits in u32"));
        match mn {
            MacroNode::Primitive(_) => {
                if exp_cursor < exp_count {
                    map[exp_cursor] = Some(SignalSource::NodeOut {
                        node: pal_node,
                        port: 0,
                    });
                }
                exp_cursor += 1;
            }
            MacroNode::Call { macro_id } => {
                if let Some(def) = pc.palette.get(macro_id) {
                    for edge in def.body.edges() {
                        if let SignalSink::BoundaryOut(out_p) = edge.dst
                            && edge.hops <= 1
                            && let SignalSource::NodeOut { node: s, port: 0 } = edge.src
                            && let Ok(out_p_u8) = u8::try_from(out_p)
                        {
                            let idx = exp_cursor + s.index();
                            if idx < exp_count {
                                map[idx] = Some(SignalSource::NodeOut {
                                    node: pal_node,
                                    port: out_p_u8,
                                });
                            }
                        }
                    }
                    exp_cursor += def.body.node_count();
                }
            }
        }
    }
    map
}

fn pal_unwrap_driver_split(pc: &PaletteCircuit, mut driver: SignalSource) -> SignalSource {
    if let SignalSource::NodeOut { node, .. } = driver
        && pc.nodes.get(node.index()) == Some(&MacroNode::Primitive(Primitive::Split))
    {
        let consumers = pc
            .edges
            .iter()
            .filter(|e| matches!(e.src, SignalSource::NodeOut { node: n, .. } if n == node))
            .count();
        if consumers == 1
            && let Some(in_edge) = pc
                .edges
                .iter()
                .find(|e| e.dst == SignalSink::NodeIn { node, port: 0 })
        {
            driver = in_edge.src;
        }
    }
    driver
}

fn pal_materialize_source_aligned(
    pc: &mut PaletteCircuit,
    exp_to_pal: &[Option<SignalSource>],
    source: &SourceFeature,
    _out_port: u16,
    h_arm: usize,
    is_unconnected_identity: bool,
) -> Option<SignalSource> {
    match source {
        SourceFeature::BoundaryIn(c) => Some(SignalSource::BoundaryIn(*c)),
        SourceFeature::NodeOut { node, port } => {
            let mapped = exp_to_pal.get(node.index()).copied().flatten()?;
            let SignalSource::NodeOut {
                node: pal_node,
                port: pal_port,
            } = mapped
            else {
                return None;
            };
            match pc.nodes.get(pal_node.index()) {
                Some(MacroNode::Primitive(_)) => Some(SignalSource::NodeOut {
                    node: pal_node,
                    port: *port,
                }),
                Some(MacroNode::Call { .. }) if *port == 0 => Some(SignalSource::NodeOut {
                    node: pal_node,
                    port: pal_port,
                }),
                _ => None,
            }
        }
        SourceFeature::LagIn { channel, tau } => {
            let n_delay = lag_in_delay_count(pc.wire_delay, *tau, h_arm, is_unconnected_identity);
            let mut curr = pal_tap_source(pc, SignalSource::BoundaryIn(*channel));
            for _ in 0..n_delay {
                let delay = pal_add_node(pc, MacroNode::Primitive(Primitive::Delay { init: 0 }));
                pal_connect(
                    pc,
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            Some(curr)
        }
        SourceFeature::LagYhat { port, tau } => {
            let old_edge = pc
                .edges
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(*port))?;
            let driver = pal_unwrap_driver_split(pc, old_edge.src);
            let mut curr = pal_tap_source(pc, driver);
            for _ in 0..*tau {
                let delay = pal_add_node(pc, MacroNode::Primitive(Primitive::Delay { init: 0 }));
                pal_connect(
                    pc,
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            Some(curr)
        }
        SourceFeature::LagRes { port, tau } => {
            let s_tap = pal_tap_source(pc, SignalSource::BoundaryIn(*port));
            let old_edge = pc
                .edges
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(*port))?;
            let driver = pal_unwrap_driver_split(pc, old_edge.src);
            let y_tap = pal_tap_source(pc, driver);
            let d_node = pal_add_node(pc, MacroNode::Primitive(Primitive::Delay { init: 0 }));
            pal_connect(
                pc,
                y_tap,
                SignalSink::NodeIn {
                    node: d_node,
                    port: 0,
                },
            );
            let y_lag1 = SignalSource::NodeOut {
                node: d_node,
                port: 0,
            };

            let sub_node = pal_add_node(pc, MacroNode::Primitive(Primitive::Sub));
            let s_tap2 = pal_tap_source(pc, s_tap);
            pal_connect(
                pc,
                s_tap2,
                SignalSink::NodeIn {
                    node: sub_node,
                    port: 0,
                },
            );
            pal_connect(
                pc,
                y_lag1,
                SignalSink::NodeIn {
                    node: sub_node,
                    port: 1,
                },
            );
            let mut curr = SignalSource::NodeOut {
                node: sub_node,
                port: 0,
            };
            for _ in 1..*tau {
                let delay = pal_add_node(pc, MacroNode::Primitive(Primitive::Delay { init: 0 }));
                pal_connect(
                    pc,
                    curr,
                    SignalSink::NodeIn {
                        node: delay,
                        port: 0,
                    },
                );
                curr = SignalSource::NodeOut {
                    node: delay,
                    port: 0,
                };
            }
            Some(curr)
        }
    }
}

fn pal_emit_macro_call(
    pc: &mut PaletteCircuit,
    exp_to_pal: &[Option<SignalSource>],
    spec: &MacroCallSpec,
    out_port: u16,
) -> Option<SignalSource> {
    let def = pc.palette.get(spec.macro_id)?;
    if spec.input_bindings.len() != usize::from(def.input_arity)
        || spec.output_idx >= def.output_arity
    {
        return None;
    }
    let call_node = pal_add_node(
        pc,
        MacroNode::Call {
            macro_id: spec.macro_id,
        },
    );
    for (port_idx, feat) in spec.input_bindings.iter().enumerate() {
        let src = pal_materialize_source_aligned(pc, exp_to_pal, feat, out_port, 0, false)?;
        let tapped = pal_tap_source(pc, src);
        pal_connect(
            pc,
            tapped,
            SignalSink::NodeIn {
                node: call_node,
                port: u8::try_from(port_idx).ok()?,
            },
        );
    }
    Some(SignalSource::NodeOut {
        node: call_node,
        port: u8::try_from(spec.output_idx).ok()?,
    })
}

const fn macro_combine_primitive(op: MacroCombineOp) -> Primitive {
    match op {
        MacroCombineOp::Add => Primitive::Add,
        MacroCombineOp::Sub => Primitive::Sub,
        MacroCombineOp::Mul => Primitive::Mul,
    }
}

fn materialize_macro_motif_source(
    pc: &mut PaletteCircuit,
    exp_to_pal: &[Option<SignalSource>],
    motif: &CandidateMotif,
    out_port: u16,
) -> Option<(SignalSource, u64)> {
    match motif {
        CandidateMotif::MacroCall {
            macro_id,
            output_idx,
            input_bindings,
        } => {
            let spec = MacroCallSpec {
                macro_id: *macro_id,
                output_idx: *output_idx,
                input_bindings: input_bindings.clone(),
            };
            let src = pal_emit_macro_call(pc, exp_to_pal, &spec, out_port)?;
            Some((src, 1))
        }
        CandidateMotif::MacroEqz(spec) => {
            let call_src = pal_emit_macro_call(pc, exp_to_pal, spec, out_port)?;
            let eqz = pal_add_node(pc, MacroNode::Primitive(Primitive::Eqz));
            let tapped = pal_tap_source(pc, call_src);
            pal_connect(pc, tapped, SignalSink::NodeIn { node: eqz, port: 0 });
            Some((SignalSource::NodeOut { node: eqz, port: 0 }, 1))
        }
        CandidateMotif::MacroBinOpFeature {
            op,
            call,
            feature,
            eqz_call,
            call_on_rhs,
        } => {
            let op_node = pal_add_node(pc, MacroNode::Primitive(macro_combine_primitive(*op)));
            let call_raw = pal_emit_macro_call(pc, exp_to_pal, call, out_port)?;
            let call_val = if *eqz_call {
                let eqz = pal_add_node(pc, MacroNode::Primitive(Primitive::Eqz));
                let tapped = pal_tap_source(pc, call_raw);
                pal_connect(pc, tapped, SignalSink::NodeIn { node: eqz, port: 0 });
                SignalSource::NodeOut { node: eqz, port: 0 }
            } else {
                call_raw
            };
            let call_port = u8::from(*call_on_rhs);
            let feat_port = 1 - call_port;
            let call_tapped = pal_tap_source(pc, call_val);
            pal_connect(
                pc,
                call_tapped,
                SignalSink::NodeIn {
                    node: op_node,
                    port: call_port,
                },
            );
            let feat_raw =
                pal_materialize_source_aligned(pc, exp_to_pal, feature, out_port, 0, false)?;
            let feat_tapped = pal_tap_source(pc, feat_raw);
            pal_connect(
                pc,
                feat_tapped,
                SignalSink::NodeIn {
                    node: op_node,
                    port: feat_port,
                },
            );
            Some((
                SignalSource::NodeOut {
                    node: op_node,
                    port: 0,
                },
                1,
            ))
        }
        CandidateMotif::MacroComposeSequential {
            outer_macro_id,
            outer_output_idx,
            inner,
            inner_target_input,
            other_bindings,
        } => {
            let outer_def = pc.palette.get(*outer_macro_id)?;
            let outer_arity = usize::from(outer_def.input_arity);
            let outer_out_arity = outer_def.output_arity;
            if usize::from(*inner_target_input) >= outer_arity
                || *outer_output_idx >= outer_out_arity
                || other_bindings.len().saturating_add(1) != outer_arity
            {
                return None;
            }
            let inner_src = pal_emit_macro_call(pc, exp_to_pal, inner, out_port)?;
            let outer_node = pal_add_node(
                pc,
                MacroNode::Call {
                    macro_id: *outer_macro_id,
                },
            );
            let mut other_iter = other_bindings.iter();
            for port_idx in 0..outer_arity {
                let port_u16 = u16::try_from(port_idx).ok()?;
                let port_u8 = u8::try_from(port_idx).ok()?;
                let wired_src = if port_u16 == *inner_target_input {
                    pal_tap_source(pc, inner_src)
                } else {
                    let feat = other_iter.next()?;
                    let raw =
                        pal_materialize_source_aligned(pc, exp_to_pal, feat, out_port, 0, false)?;
                    pal_tap_source(pc, raw)
                };
                pal_connect(
                    pc,
                    wired_src,
                    SignalSink::NodeIn {
                        node: outer_node,
                        port: port_u8,
                    },
                );
            }
            Some((
                SignalSource::NodeOut {
                    node: outer_node,
                    port: u8::try_from(*outer_output_idx).ok()?,
                },
                2,
            ))
        }
        CandidateMotif::MacroBinOpPair { op, lhs, rhs } => {
            let op_node = pal_add_node(pc, MacroNode::Primitive(macro_combine_primitive(*op)));
            let lhs_src = pal_emit_macro_call(pc, exp_to_pal, lhs, out_port)?;
            let lhs_tap = pal_tap_source(pc, lhs_src);
            pal_connect(
                pc,
                lhs_tap,
                SignalSink::NodeIn {
                    node: op_node,
                    port: 0,
                },
            );
            let rhs_src = pal_emit_macro_call(pc, exp_to_pal, rhs, out_port)?;
            let rhs_tap = pal_tap_source(pc, rhs_src);
            pal_connect(
                pc,
                rhs_tap,
                SignalSink::NodeIn {
                    node: op_node,
                    port: 1,
                },
            );
            Some((
                SignalSource::NodeOut {
                    node: op_node,
                    port: 0,
                },
                2,
            ))
        }
        _ => None,
    }
}

/// Materializes a macro-extended wake motif onto `editable.current_palette_circuit_over_library()`,
/// preserving `0..old_n` 1:1 and expanding to a validated Level-0 [`Circuit`].
pub(super) fn materialize_macro_candidate_palette(
    editable: &EditableCircuit,
    motif: &CandidateMotif,
    out_port: u16,
) -> Option<(PaletteCircuit, Circuit, Vec<Option<NodeId>>, u64)> {
    let mut pc = editable.current_palette_circuit_over_library();
    let exp_to_pal = exp_node_to_pal_map(editable);
    let (motif_src, macro_calls_added) =
        materialize_macro_motif_source(&mut pc, &exp_to_pal, motif, out_port)?;
    pal_stack_output_binary_op(&mut pc, Primitive::Add, out_port, motif_src);
    verify_palette_circuit_disjoint_call_registers(&pc).ok()?;
    let expanded = expand_macros_to_primitives(&pc).ok()?;
    let old_n = editable.circuit().node_count();
    if expanded.node_count() < old_n {
        return None;
    }
    let old_to_new: Vec<Option<NodeId>> = (0..old_n)
        .map(|i| Some(NodeId(u32::try_from(i).expect("fits in u32"))))
        .collect();
    Some((pc, expanded, old_to_new, macro_calls_added))
}

/// Materializes a macro-extended Stage 3 `alt` branch and splices a comparator onto `out_port`.
pub(super) fn materialize_macro_alt_with_comparator(
    editable: &EditableCircuit,
    motif: &CandidateMotif,
    out_port: u16,
) -> Option<(
    PaletteCircuit,
    Circuit,
    SplicedComparator,
    SignalSource,
    u64,
)> {
    let mut pc = editable.current_palette_circuit_over_library();
    let exp_to_pal = exp_node_to_pal_map(editable);
    let (alt_src_pal, macro_calls_added) =
        materialize_macro_motif_source(&mut pc, &exp_to_pal, motif, out_port)?;
    let spliced =
        pal_splice_comparator_onto_port(&mut pc, editable.circuit(), out_port, alt_src_pal)?;
    verify_palette_circuit_disjoint_call_registers(&pc).ok()?;
    let expanded = expand_macros_to_primitives(&pc).ok()?;
    let alt_src_exp = expanded
        .edges()
        .iter()
        .find(|e| {
            e.dst
                == SignalSink::NodeIn {
                    node: spliced.sub_node,
                    port: 1,
                }
        })?
        .src;
    Some((pc, expanded, spliced, alt_src_exp, macro_calls_added))
}

pub(super) struct MacroScreenRequest<'a> {
    pub editable: &'a EditableCircuit,
    pub obs_window: &'a ObservationWindow,
    pub features: &'a [ResidualFeature],
    pub diagnostics: &'a ResidualDiagnostics,
    pub target_eval: &'a [u64],
    pub e_cand_upper: isize,
    pub growth_config: &'a GrowthConfig,
    pub out_port: u16,
    pub min_tau: u8,
    pub max_tau: u8,
    pub is_epoch_1: bool,
    pub baseline: &'a BaselineReplayMetrics,
}

fn feature_is_safe_for_macro_binding(
    sf: &SourceFeature,
    num_channels: u16,
    exp_to_pal: &[Option<SignalSource>],
    is_epoch_1: bool,
) -> bool {
    match sf {
        SourceFeature::BoundaryIn(c) | SourceFeature::LagIn { channel: c, .. } => *c < num_channels,
        SourceFeature::NodeOut { node, port } => {
            *port == 0 && exp_to_pal.get(node.index()).copied().flatten().is_some()
        }
        SourceFeature::LagYhat { .. } | SourceFeature::LagRes { .. } => !is_epoch_1,
    }
}

fn eval_feature_at_obs(
    obs_window: &ObservationWindow,
    idx: usize,
    sf: &SourceFeature,
    feat_values: Option<&[u64]>,
    width: Width,
) -> u64 {
    match sf {
        SourceFeature::BoundaryIn(c) => {
            let frame = if idx == 0 {
                obs_window.prior_frame()
            } else {
                &obs_window.frames()[idx - 1]
            };
            width.normalize(frame.get(usize::from(*c)).copied().unwrap_or(0))
        }
        SourceFeature::LagIn { channel, tau } => {
            let lag_t = (idx as isize) - 1 - isize::from(*tau);
            let raw = if lag_t >= 0 {
                obs_window
                    .frames()
                    .get(lag_t as usize)
                    .and_then(|f| f.get(usize::from(*channel)).copied())
                    .unwrap_or(0)
            } else if lag_t == -1 {
                obs_window
                    .prior_frame()
                    .get(usize::from(*channel))
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            width.normalize(raw)
        }
        SourceFeature::NodeOut { .. }
        | SourceFeature::LagYhat { .. }
        | SourceFeature::LagRes { .. } => {
            let Some(vals) = feat_values else {
                return 0;
            };
            let from_end = obs_window.len().saturating_sub(idx);
            if from_end >= 1 && from_end <= vals.len() {
                width.normalize(vals[vals.len() - from_end])
            } else {
                0
            }
        }
    }
}

fn count_trace_mismatches_bounded(
    trace: &[u64],
    target_eval: &[u64],
    e_cand_upper: isize,
) -> Option<usize> {
    let mut err = 0usize;
    for (&pred, &tgt) in trace.iter().zip(target_eval.iter()) {
        if pred != tgt {
            err += 1;
            if (err as isize) > e_cand_upper {
                return None;
            }
        }
    }
    Some(err)
}

#[allow(clippy::too_many_arguments)]
fn step_macro_def_metered(
    def: &crate::metrics::MacroDef,
    expanded_nodes: u64,
    obs_window: &ObservationWindow,
    baseline: &BaselineReplayMetrics,
    width: Width,
    w_diag: usize,
    input_traces: &[Vec<u64>],
    budget: &mut TickBudget,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
) -> Option<Vec<(Vec<u64>, Vec<u64>)>> {
    if !budget.try_consume(1) {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        return None;
    }
    telemetry.macro_sprout_attempts = telemetry.macro_sprout_attempts.saturating_add(1);

    let Ok(compiled_body) = def.body.compile() else {
        return None;
    };
    let mut state = ScalarState::new(&compiled_body);
    let out_arity = usize::from(def.output_arity);
    let in_arity = usize::from(def.input_arity);
    let mut outputs = vec![0u64; out_arity];
    let mut inputs = vec![0u64; in_arity];
    let mut full_traces = vec![Vec::with_capacity(baseline.w_replay); out_arity];
    let mut eval_traces = vec![Vec::with_capacity(w_diag); out_arity];
    let macro_nodes = expanded_nodes.max(def.body.node_count() as u64).max(1);

    for step_i in 0..baseline.w_replay {
        if !audit.try_reserve_replay(macro_nodes) {
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            return None;
        }
        telemetry.macro_candidate_evals =
            telemetry.macro_candidate_evals.saturating_add(macro_nodes);

        for (in_p, slot) in inputs.iter_mut().enumerate().take(in_arity) {
            *slot = input_traces
                .get(in_p)
                .and_then(|tr| tr.get(step_i).copied())
                .unwrap_or(0);
        }
        if state.step(&compiled_body, &inputs, &mut outputs).is_err() {
            return None;
        }
        let idx = baseline.start_idx + step_i;
        for out_p in 0..out_arity {
            let val = width.normalize(outputs[out_p]);
            full_traces[out_p].push(val);
            if idx >= baseline.eval_start_idx {
                eval_traces[out_p].push(val);
            }
        }
    }
    let _ = obs_window;
    Some(full_traces.into_iter().zip(eval_traces).collect())
}

fn push_unique_binding(
    list: &mut Vec<Vec<SourceFeature>>,
    binding: Vec<SourceFeature>,
    cap: usize,
) {
    if list.len() < cap && !list.contains(&binding) {
        list.push(binding);
    }
}

type MacroTraceKey = (usize, Vec<SourceFeature>);
type MacroTraceOuts = Vec<(Vec<u64>, Vec<u64>)>;
type SeqScreenKey = (
    usize,
    usize,
    u16,
    Vec<SourceFeature>,
    usize,
    Vec<SourceFeature>,
);

#[derive(Default)]
pub(crate) struct MacroScreenCache {
    traces: BTreeMap<MacroTraceKey, MacroTraceOuts>,
    seq_traces: BTreeMap<SeqScreenKey, Vec<Vec<u64>>>,
}

pub(super) fn screen_macro_candidates_cached(
    req: &MacroScreenRequest<'_>,
    budget: &mut TickBudget,
    telemetry: &mut SproutTelemetry,
    audit: &mut GrowthEvalAudit,
    mut cache: Option<&mut MacroScreenCache>,
) -> Vec<CandidateMotif> {
    let library = req.editable.axiom_library();
    let w_diag = req.target_eval.len();
    if !req.growth_config.palette_transfer_enabled
        || library.is_empty()
        || w_diag == 0
        || req.baseline.w_replay == 0
        || budget.remaining() == 0
        || audit.budget_cap_hit
    {
        return Vec::new();
    }

    let circuit = req.editable.circuit();
    let width = circuit.width();
    let num_channels = circuit.num_inputs();
    let exp_to_pal = exp_node_to_pal_map(req.editable);
    let cap = req.growth_config.candidate_feature_cap.max(1);

    let mut feature_lookup: Vec<(SourceFeature, Vec<u64>, Vec<u64>)> =
        Vec::with_capacity(req.features.len());
    for feat in req.features {
        let Some(sf) = SourceFeature::parse(&feat.name) else {
            continue;
        };
        if !feature_is_safe_for_macro_binding(&sf, num_channels, &exp_to_pal, req.is_epoch_1) {
            continue;
        }
        let mut full_trace = Vec::with_capacity(req.baseline.w_replay);
        for step_i in 0..req.baseline.w_replay {
            let idx = req.baseline.start_idx + step_i;
            full_trace.push(eval_feature_at_obs(
                req.obs_window,
                idx,
                &sf,
                Some(&feat.values),
                width,
            ));
        }
        let eval_start_off = feat.values.len().saturating_sub(w_diag);
        let eval_trace: Vec<u64> = feat.values[eval_start_off..]
            .iter()
            .map(|&v| width.normalize(v))
            .collect();
        if eval_trace.len() == w_diag {
            feature_lookup.push((sf, full_trace, eval_trace));
        }
    }

    let find_feat_traces = |sf: &SourceFeature| -> Option<&(SourceFeature, Vec<u64>, Vec<u64>)> {
        feature_lookup.iter().find(|(s, _, _)| s == sf)
    };

    if req.min_tau > 1
        && !feature_lookup.iter().any(|(sf, _, _)| {
            let lag = source_feature_lag(sf);
            source_is_cross_channel(sf, req.out_port) && lag >= req.min_tau && lag <= req.max_tau
        })
    {
        return Vec::new();
    }

    let host_reserve = if audit.max_additional_node_evals.is_some() {
        (circuit.node_count().max(1) as u64).saturating_mul(req.baseline.w_replay as u64)
    } else {
        0
    };

    // Rank candidate binding features up to `candidate_feature_cap` (`6`).
    let mut ranked_all: Vec<SourceFeature> = Vec::new();
    let mut push_ranked = |sf: SourceFeature| {
        if !ranked_all.contains(&sf) {
            ranked_all.push(sf);
        }
    };
    for fs in &req.diagnostics.candidate_features {
        for &idx in &fs.feature_indices {
            if let Some(feat) = req.features.get(idx)
                && let Some(sf) = SourceFeature::parse(&feat.name)
                && feature_is_safe_for_macro_binding(&sf, num_channels, &exp_to_pal, req.is_epoch_1)
            {
                let lag_root = match sf {
                    SourceFeature::LagIn { channel, .. } => {
                        Some(SourceFeature::BoundaryIn(channel))
                    }
                    _ => None,
                };
                if let Some(root) = lag_root
                    && feature_is_safe_for_macro_binding(
                        &root,
                        num_channels,
                        &exp_to_pal,
                        req.is_epoch_1,
                    )
                    && find_feat_traces(&root).is_some()
                {
                    push_ranked(root);
                }
                push_ranked(sf);
            }
        }
    }
    for (sf, _, _) in &feature_lookup {
        if matches!(sf, SourceFeature::BoundaryIn(c) if *c != req.out_port) {
            push_ranked(sf.clone());
        }
    }
    for (sf, _, _) in &feature_lookup {
        if matches!(sf, SourceFeature::NodeOut { .. }) {
            push_ranked(sf.clone());
        }
    }
    if num_channels == 1 {
        for (sf, _, _) in &feature_lookup {
            if matches!(sf, SourceFeature::BoundaryIn(c) if *c == req.out_port) {
                push_ranked(sf.clone());
            }
        }
    }
    let mut lag_cross: Vec<(u8, SourceFeature)> = feature_lookup
        .iter()
        .filter_map(|(sf, _, _)| match sf {
            SourceFeature::LagIn { channel, tau } if *channel != req.out_port => {
                Some((*tau, sf.clone()))
            }
            _ => None,
        })
        .collect();
    lag_cross.sort_by_key(|(tau, _)| *tau);
    for (_, sf) in lag_cross {
        push_ranked(sf);
    }
    for (sf, _, _) in &feature_lookup {
        push_ranked(sf.clone());
    }

    if ranked_all.len() > cap {
        telemetry.candidate_list_truncated = telemetry.candidate_list_truncated.saturating_add(1);
    }
    let binding_features: Vec<SourceFeature> = ranked_all.into_iter().take(cap).collect();

    struct CachedTrace {
        macro_id: usize,
        output_idx: u16,
        input_bindings: Vec<SourceFeature>,
        full_trace: Vec<u64>,
        eval_trace: Vec<u64>,
    }
    let mut cached_traces: Vec<CachedTrace> = Vec::new();

    for (macro_id, entry) in library.entries.iter().enumerate() {
        if entry.def.body.width() != width || entry.def.wire_delay != circuit.wire_delay() {
            continue;
        }
        let arity = usize::from(entry.def.input_arity);
        let mut bindings_list: Vec<Vec<SourceFeature>> = Vec::new();
        if arity == 0 {
            bindings_list.push(Vec::new());
        } else if binding_features.is_empty() {
            continue;
        } else if arity == 1 {
            for f in binding_features.iter().take(cap) {
                push_unique_binding(&mut bindings_list, vec![f.clone()], cap);
            }
        } else if arity == 2 {
            let max_pair_bindings = 12usize;
            let body_has_delay = entry
                .def
                .body
                .nodes()
                .iter()
                .any(|n| matches!(n, Primitive::Delay { .. }));
            if body_has_delay {
                let boundary_ins: Vec<&SourceFeature> = binding_features
                    .iter()
                    .filter(|sf| matches!(sf, SourceFeature::BoundaryIn(_)))
                    .collect();
                for (i, &bi) in boundary_ins.iter().enumerate() {
                    for (j, &bj) in boundary_ins.iter().enumerate() {
                        if i != j {
                            push_unique_binding(
                                &mut bindings_list,
                                vec![bi.clone(), bj.clone()],
                                max_pair_bindings,
                            );
                        }
                    }
                }
            }
            for fs in &req.diagnostics.candidate_features {
                if fs.feature_indices.len() >= 2
                    && let (Some(f0), Some(f1)) = (
                        req.features.get(fs.feature_indices[0]),
                        req.features.get(fs.feature_indices[1]),
                    )
                    && let (Some(s0), Some(s1)) = (
                        SourceFeature::parse(&f0.name),
                        SourceFeature::parse(&f1.name),
                    )
                    && feature_is_safe_for_macro_binding(
                        &s0,
                        num_channels,
                        &exp_to_pal,
                        req.is_epoch_1,
                    )
                    && feature_is_safe_for_macro_binding(
                        &s1,
                        num_channels,
                        &exp_to_pal,
                        req.is_epoch_1,
                    )
                {
                    push_unique_binding(
                        &mut bindings_list,
                        vec![s0.clone(), s1.clone()],
                        max_pair_bindings,
                    );
                    push_unique_binding(&mut bindings_list, vec![s1, s0], max_pair_bindings);
                }
            }
            let top_n = cap.min(4).min(binding_features.len());
            for i in 0..top_n {
                for j in 0..top_n {
                    if i != j {
                        push_unique_binding(
                            &mut bindings_list,
                            vec![binding_features[i].clone(), binding_features[j].clone()],
                            max_pair_bindings,
                        );
                    }
                }
            }
            if bindings_list.is_empty() {
                push_unique_binding(
                    &mut bindings_list,
                    vec![binding_features[0].clone(), binding_features[0].clone()],
                    max_pair_bindings,
                );
            }
        } else {
            let max_n_bindings = cap.min(arity + 1);
            let n_bf = binding_features.len();
            for shift in 0..max_n_bindings {
                let mut vec_b = Vec::with_capacity(arity);
                for j in 0..arity {
                    vec_b.push(binding_features[(shift + j) % n_bf].clone());
                }
                push_unique_binding(&mut bindings_list, vec_b, max_n_bindings);
            }
        }

        for binding in bindings_list {
            if budget.remaining() == 0 || audit.budget_cap_hit {
                break;
            }
            let mut input_traces = Vec::with_capacity(arity);
            let mut ok_inputs = true;
            for sf in &binding {
                if let Some((_, full_tr, _)) = find_feat_traces(sf) {
                    input_traces.push(full_tr.clone());
                } else {
                    ok_inputs = false;
                    break;
                }
            }
            if !ok_inputs {
                continue;
            }
            let outs = if let Some(cached) = cache
                .as_deref()
                .and_then(|c| c.traces.get(&(macro_id, binding.clone())))
            {
                cached.clone()
            } else {
                let macro_nodes = entry
                    .expanded_node_count
                    .max(entry.def.body.node_count())
                    .max(1) as u64;
                let needed_evals = macro_nodes.saturating_mul(req.baseline.w_replay as u64);
                if let Some(cap) = audit.max_additional_node_evals {
                    let rem = cap.saturating_sub(audit.total_evals());
                    if rem < needed_evals.saturating_add(host_reserve) {
                        audit.budget_cap_hit = true;
                        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                        break;
                    }
                }
                let Some(computed) = step_macro_def_metered(
                    &entry.def,
                    entry.expanded_node_count as u64,
                    req.obs_window,
                    req.baseline,
                    width,
                    w_diag,
                    &input_traces,
                    budget,
                    telemetry,
                    audit,
                ) else {
                    break;
                };
                if let Some(c) = cache.as_deref_mut() {
                    c.traces
                        .insert((macro_id, binding.clone()), computed.clone());
                }
                computed
            };
            for (out_idx, (full_tr, eval_tr)) in outs.into_iter().enumerate() {
                if eval_tr.len() == w_diag {
                    cached_traces.push(CachedTrace {
                        macro_id,
                        output_idx: u16::try_from(out_idx).expect("output arity fits in u16"),
                        input_bindings: binding.clone(),
                        full_trace: full_tr,
                        eval_trace: eval_tr,
                    });
                }
            }
        }
        if budget.remaining() == 0 || audit.budget_cap_hit {
            break;
        }
    }

    if cached_traces.is_empty() {
        return Vec::new();
    }

    let band_ok = |motif: &CandidateMotif| -> bool {
        req.min_tau <= 1
            || motif_has_band_cross_feature(motif, req.out_port, req.min_tau, req.max_tau)
    };
    let port_is_driven = circuit
        .edges()
        .iter()
        .any(|e| e.dst == SignalSink::BoundaryOut(req.out_port));
    let multi_node_e_upper = |added_nodes: usize, added_edges: usize| -> isize {
        if port_is_driven || req.e_cand_upper <= 0 {
            return req.e_cand_upper;
        }
        let e_ref = if req.baseline.e_curr > 0 {
            req.baseline.e_curr as u64
        } else {
            (req.e_cand_upper as u64).saturating_add(req.growth_config.min_match_gain as u64)
        };
        let facts_ref = crate::metrics::facts_code_bits(width, w_diag as u64, e_ref);
        let juv_ticks = req.obs_window.capacity().saturating_sub(2 * w_diag);
        let amort_scale = (juv_ticks as f64 / w_diag as f64).max(1.0);
        let node_bits = ((Primitive::PALETTE_SIZE + library.len()) as f64).log2();
        let edge_bits = ((usize::from(num_channels) + circuit.node_count()).max(2) as f64).log2();
        let min_delta_l = (added_nodes as f64) * node_bits + (added_edges as f64) * edge_bits;
        let max_facts_cand = facts_ref - (min_delta_l / amort_scale);
        if max_facts_cand < 0.0 {
            return -1;
        }
        let mut lo = 0u64;
        let mut hi = (req.e_cand_upper as u64).min(w_diag as u64);
        if crate::metrics::facts_code_bits(width, w_diag as u64, hi) < max_facts_cand {
            return hi as isize;
        }
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if crate::metrics::facts_code_bits(width, w_diag as u64, mid) < max_facts_cand {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo as isize
    };
    let e_upper_binop_feat = multi_node_e_upper(2, 1);
    let e_upper_two_macro = multi_node_e_upper(3, 2);

    // (a) Direct MacroCall
    let mut passing_direct: Vec<(usize, CandidateMotif)> = Vec::new();
    for ct in &cached_traces {
        let motif = CandidateMotif::MacroCall {
            macro_id: ct.macro_id,
            output_idx: ct.output_idx,
            input_bindings: ct.input_bindings.clone(),
        };
        if !band_ok(&motif) {
            continue;
        }
        if let Some(err) =
            count_trace_mismatches_bounded(&ct.eval_trace, req.target_eval, req.e_cand_upper)
        {
            passing_direct.push((err, motif));
        }
    }
    passing_direct.sort_by_key(|(err, _)| *err);
    passing_direct.truncate(cap);
    let has_exact_direct = passing_direct.iter().any(|(err, _)| *err == 0);

    // (b) MacroEqz (prune calls strictly Pareto-dominated by Level-0 Eqz(input_j))
    let mut passing_eqz: Vec<(usize, CandidateMotif)> = Vec::new();
    if !has_exact_direct {
        let mut eqz_buf = vec![0u64; w_diag];
        for ct in &cached_traces {
            let spec = MacroCallSpec {
                macro_id: ct.macro_id,
                output_idx: ct.output_idx,
                input_bindings: ct.input_bindings.clone(),
            };
            let motif = CandidateMotif::MacroEqz(spec);
            if !band_ok(&motif) {
                continue;
            }
            for (dst, &v) in eqz_buf.iter_mut().zip(&ct.eval_trace) {
                *dst = width.eqz(v);
            }
            if let Some(err) =
                count_trace_mismatches_bounded(&eqz_buf, req.target_eval, req.e_cand_upper)
            {
                let dominated_by_input_eqz = ct.input_bindings.iter().any(|arg_sf| {
                    find_feat_traces(arg_sf).is_some_and(|(_, _, arg_eval)| {
                        let arg_err = arg_eval
                            .iter()
                            .zip(req.target_eval.iter())
                            .filter(|&(&av, &tv)| width.eqz(av) != tv)
                            .count();
                        err >= arg_err
                    })
                });
                if !dominated_by_input_eqz {
                    passing_eqz.push((err, motif));
                }
            }
        }
        passing_eqz.sort_by_key(|(err, _)| *err);
        passing_eqz.truncate(cap);
    }
    let has_exact_simple = has_exact_direct || passing_eqz.iter().any(|(err, _)| *err == 0);

    // (c) MacroBinOpFeature across all valid features in (min_tau..=max_tau)
    let mut passing_binop_feat: Vec<(usize, usize, CandidateMotif)> = Vec::new();
    let mut has_exact_binop_feat = false;
    if !has_exact_simple {
        let ops: &[MacroCombineOp] = if width.bits() > 1 {
            &[
                MacroCombineOp::Add,
                MacroCombineOp::Mul,
                MacroCombineOp::Sub,
            ]
        } else {
            &[MacroCombineOp::Add, MacroCombineOp::Mul]
        };
        for ct in &cached_traces {
            let call_spec = MacroCallSpec {
                macro_id: ct.macro_id,
                output_idx: ct.output_idx,
                input_bindings: ct.input_bindings.clone(),
            };
            let call_in_band = req.min_tau <= 1
                || macro_spec_any_source(&call_spec, &mut |u| {
                    let lag = source_feature_lag(u);
                    source_is_cross_channel(u, req.out_port)
                        && lag >= req.min_tau
                        && lag <= req.max_tau
                });
            for (sf, _, feat_eval) in &feature_lookup {
                if !call_in_band {
                    let lag = source_feature_lag(sf);
                    if !(source_is_cross_channel(sf, req.out_port)
                        && lag >= req.min_tau
                        && lag <= req.max_tau)
                    {
                        continue;
                    }
                }
                for &eqz_call in &[false, true] {
                    for &op in ops {
                        if eqz_call && op == MacroCombineOp::Sub {
                            continue;
                        }
                        let rhs_variants: &[bool] = if op == MacroCombineOp::Sub {
                            &[false, true]
                        } else {
                            &[false]
                        };
                        for &call_on_rhs in rhs_variants {
                            let mut err = 0usize;
                            let mut exceeded = false;
                            for ((&cv, &fv), &tv) in ct
                                .eval_trace
                                .iter()
                                .zip(feat_eval.iter())
                                .zip(req.target_eval.iter())
                            {
                                let c_eff = if eqz_call { width.eqz(cv) } else { cv };
                                let out = match (op, call_on_rhs) {
                                    (MacroCombineOp::Add, _) => width.add(c_eff, fv),
                                    (MacroCombineOp::Mul, _) => width.mul(c_eff, fv),
                                    (MacroCombineOp::Sub, false) => width.sub(c_eff, fv),
                                    (MacroCombineOp::Sub, true) => width.sub(fv, c_eff),
                                };
                                if out != tv {
                                    err += 1;
                                    if (err as isize) > e_upper_binop_feat {
                                        exceeded = true;
                                        break;
                                    }
                                }
                            }
                            if !exceeded {
                                if eqz_call {
                                    let dominated_by_input_eqz =
                                        ct.input_bindings.iter().any(|arg_sf| {
                                            find_feat_traces(arg_sf).is_some_and(
                                                |(_, _, arg_eval)| {
                                                    let arg_err = arg_eval
                                                        .iter()
                                                        .zip(feat_eval.iter())
                                                        .zip(req.target_eval.iter())
                                                        .filter(|&((&av, &fv), &tv)| {
                                                            let eq_a = width.eqz(av);
                                                            let out = match op {
                                                                MacroCombineOp::Add => {
                                                                    width.add(eq_a, fv)
                                                                }
                                                                MacroCombineOp::Mul => {
                                                                    width.mul(eq_a, fv)
                                                                }
                                                                MacroCombineOp::Sub => {
                                                                    unreachable!()
                                                                }
                                                            };
                                                            out != tv
                                                        })
                                                        .count();
                                                    err >= arg_err
                                                },
                                            )
                                        });
                                    if dominated_by_input_eqz {
                                        continue;
                                    }
                                }
                                if err == 0 {
                                    has_exact_binop_feat = true;
                                }
                                passing_binop_feat.push((
                                    err,
                                    usize::from(eqz_call),
                                    CandidateMotif::MacroBinOpFeature {
                                        op,
                                        call: call_spec.clone(),
                                        feature: sf.clone(),
                                        eqz_call,
                                        call_on_rhs,
                                    },
                                ));
                            }
                        }
                    }
                }
            }
        }
        passing_binop_feat.sort_by_key(|(err, eqz_rank, _)| (*err, *eqz_rank));
        passing_binop_feat.truncate(cap);
    }

    // (d) Two-macro composition: MacroBinOpPair & MacroComposeSequential
    let mut passing_two_macro: Vec<(usize, usize, CandidateMotif)> = Vec::new();
    let mut has_exact_binop_pair = false;
    if !has_exact_simple && !has_exact_binop_feat && e_upper_two_macro >= 0 {
        let ops: &[MacroCombineOp] = if width.bits() > 1 {
            &[
                MacroCombineOp::Add,
                MacroCombineOp::Mul,
                MacroCombineOp::Sub,
            ]
        } else {
            &[MacroCombineOp::Add, MacroCombineOp::Mul]
        };
        for i in 0..cached_traces.len() {
            for j in i..cached_traces.len() {
                let lhs = &cached_traces[i];
                let rhs = &cached_traces[j];
                let lhs_spec = MacroCallSpec {
                    macro_id: lhs.macro_id,
                    output_idx: lhs.output_idx,
                    input_bindings: lhs.input_bindings.clone(),
                };
                let rhs_spec = MacroCallSpec {
                    macro_id: rhs.macro_id,
                    output_idx: rhs.output_idx,
                    input_bindings: rhs.input_bindings.clone(),
                };
                let distinct_penalty = usize::from(lhs.macro_id == rhs.macro_id);
                for &op in ops {
                    let swaps: &[bool] = if op == MacroCombineOp::Sub && i != j {
                        &[false, true]
                    } else {
                        &[false]
                    };
                    for &swap in swaps {
                        let (a, b, a_spec, b_spec) = if swap {
                            (rhs, lhs, &rhs_spec, &lhs_spec)
                        } else {
                            (lhs, rhs, &lhs_spec, &rhs_spec)
                        };
                        let motif = CandidateMotif::MacroBinOpPair {
                            op,
                            lhs: a_spec.clone(),
                            rhs: b_spec.clone(),
                        };
                        if !band_ok(&motif) {
                            continue;
                        }
                        let mut err = 0usize;
                        let mut exceeded = false;
                        for ((&av, &bv), &tv) in a
                            .eval_trace
                            .iter()
                            .zip(b.eval_trace.iter())
                            .zip(req.target_eval.iter())
                        {
                            let out = match op {
                                MacroCombineOp::Add => width.add(av, bv),
                                MacroCombineOp::Mul => width.mul(av, bv),
                                MacroCombineOp::Sub => width.sub(av, bv),
                            };
                            if out != tv {
                                err += 1;
                                if (err as isize) > e_upper_two_macro {
                                    exceeded = true;
                                    break;
                                }
                            }
                        }
                        if !exceeded {
                            if err == 0 {
                                has_exact_binop_pair = true;
                            }
                            passing_two_macro.push((err, distinct_penalty, motif));
                        }
                    }
                }
            }
        }

        // Sequential two-macro composition: `outer(inner(...), other_bindings...)`
        if !has_exact_binop_pair {
            for (outer_macro_id, outer_entry) in library.entries.iter().enumerate() {
                if budget.remaining() == 0 || audit.budget_cap_hit {
                    break;
                }
                if outer_entry.def.body.width() != width
                    || outer_entry.def.wire_delay != circuit.wire_delay()
                {
                    continue;
                }
                let outer_arity = usize::from(outer_entry.def.input_arity);
                if outer_arity == 0 {
                    continue;
                }
                let mut inner_indices: Vec<usize> = (0..cached_traces.len()).collect();
                inner_indices.sort_by_key(|&idx| {
                    let ct = &cached_traces[idx];
                    (
                        usize::from(ct.macro_id == outer_macro_id),
                        ct.input_bindings.iter().map(source_feature_lag).sum::<u8>(),
                    )
                });
                let boundary_pair_count = inner_indices
                    .iter()
                    .filter(|&&idx| {
                        let ct = &cached_traces[idx];
                        ct.macro_id != outer_macro_id
                            && ct.input_bindings.len() == 2
                            && ct
                                .input_bindings
                                .iter()
                                .all(|sf| matches!(sf, SourceFeature::BoundaryIn(_)))
                    })
                    .count();
                let inner_limit = if outer_arity == 1 {
                    cap.max(boundary_pair_count)
                } else {
                    cap.min(3)
                };
                inner_indices.truncate(inner_limit);

                let mut seq_budget_per_outer = inner_limit;
                'outer_seq: for inner_idx in inner_indices {
                    let inner_ct = &cached_traces[inner_idx];
                    let inner_spec = MacroCallSpec {
                        macro_id: inner_ct.macro_id,
                        output_idx: inner_ct.output_idx,
                        input_bindings: inner_ct.input_bindings.clone(),
                    };
                    let distinct_penalty = usize::from(outer_macro_id == inner_ct.macro_id);
                    let other_arity = outer_arity - 1;
                    let mut other_lists: Vec<Vec<SourceFeature>> = Vec::new();
                    if other_arity == 0 {
                        other_lists.push(Vec::new());
                    } else if binding_features.is_empty() {
                        continue;
                    } else {
                        for shift in 0..cap.min(3) {
                            let mut ob = Vec::with_capacity(other_arity);
                            for k in 0..other_arity {
                                ob.push(
                                    binding_features[(shift + k) % binding_features.len()].clone(),
                                );
                            }
                            if !other_lists.contains(&ob) {
                                other_lists.push(ob);
                            }
                        }
                    }

                    for inner_target_input in 0..outer_arity {
                        for other_bindings in &other_lists {
                            if seq_budget_per_outer == 0
                                || budget.remaining() == 0
                                || audit.budget_cap_hit
                            {
                                break 'outer_seq;
                            }
                            let mut input_traces = Vec::with_capacity(outer_arity);
                            let mut other_iter = other_bindings.iter();
                            let mut ok_in = true;
                            for port_idx in 0..outer_arity {
                                if port_idx == inner_target_input {
                                    input_traces.push(inner_ct.full_trace.clone());
                                } else if let Some(sf) = other_iter.next()
                                    && let Some((_, full_tr, _)) = find_feat_traces(sf)
                                {
                                    input_traces.push(full_tr.clone());
                                } else {
                                    ok_in = false;
                                    break;
                                }
                            }
                            if !ok_in {
                                continue;
                            }
                            seq_budget_per_outer -= 1;
                            let seq_key = (
                                outer_macro_id,
                                inner_spec.macro_id,
                                inner_spec.output_idx,
                                inner_spec.input_bindings.clone(),
                                inner_target_input,
                                other_bindings.clone(),
                            );
                            let eval_outs: Vec<Vec<u64>> = if let Some(cached) =
                                cache.as_deref().and_then(|c| c.seq_traces.get(&seq_key))
                            {
                                cached.clone()
                            } else {
                                let macro_nodes = outer_entry
                                    .expanded_node_count
                                    .max(outer_entry.def.body.node_count())
                                    .max(1)
                                    as u64;
                                let needed_evals =
                                    macro_nodes.saturating_mul(req.baseline.w_replay as u64);
                                if let Some(cap) = audit.max_additional_node_evals {
                                    let rem = cap.saturating_sub(audit.total_evals());
                                    if rem < needed_evals.saturating_add(host_reserve) {
                                        audit.budget_cap_hit = true;
                                        telemetry.record_budget_exhausted(
                                            BudgetExhaustionSource::EvalCap,
                                        );
                                        break 'outer_seq;
                                    }
                                }
                                let Some(outs) = step_macro_def_metered(
                                    &outer_entry.def,
                                    outer_entry.expanded_node_count as u64,
                                    req.obs_window,
                                    req.baseline,
                                    width,
                                    w_diag,
                                    &input_traces,
                                    budget,
                                    telemetry,
                                    audit,
                                ) else {
                                    break 'outer_seq;
                                };
                                let collected: Vec<Vec<u64>> =
                                    outs.into_iter().map(|(_, eval_tr)| eval_tr).collect();
                                if let Some(c) = cache.as_deref_mut() {
                                    c.seq_traces.insert(seq_key, collected.clone());
                                }
                                collected
                            };
                            for (out_idx, eval_tr) in eval_outs.into_iter().enumerate() {
                                if eval_tr.len() != w_diag {
                                    continue;
                                }
                                let motif = CandidateMotif::MacroComposeSequential {
                                    outer_macro_id,
                                    outer_output_idx: u16::try_from(out_idx)
                                        .expect("output arity fits in u16"),
                                    inner: inner_spec.clone(),
                                    inner_target_input: u16::try_from(inner_target_input)
                                        .expect("input arity fits in u16"),
                                    other_bindings: other_bindings.clone(),
                                };
                                if !band_ok(&motif) {
                                    continue;
                                }
                                if let Some(err) = count_trace_mismatches_bounded(
                                    &eval_tr,
                                    req.target_eval,
                                    e_upper_two_macro,
                                ) {
                                    passing_two_macro.push((err, distinct_penalty, motif));
                                }
                            }
                        }
                    }
                }
            }
        }
        passing_two_macro.sort_by_key(|(err, distinct_penalty, _)| (*err, *distinct_penalty));
        passing_two_macro.truncate(cap);
    }

    let mut combined: Vec<(usize, usize, CandidateMotif)> = Vec::new();
    for (err, m) in passing_direct {
        combined.push((err, 0, m));
    }
    for (err, m) in passing_eqz {
        combined.push((err, 1, m));
    }
    for (err, eqz_rank, m) in passing_binop_feat {
        combined.push((err, 2 + eqz_rank, m));
    }
    for (err, distinct_pen, m) in passing_two_macro {
        combined.push((err, 4 + distinct_pen, m));
    }
    combined.sort_by_key(|(err, tier_rank, _)| (*err, *tier_rank));
    if combined.first().is_some_and(|(err, _, _)| *err == 0) {
        combined.retain(|(err, _, _)| *err == 0);
    }

    let mut out = Vec::with_capacity(combined.len().min(cap));
    for (_, _, motif) in combined {
        if !out.contains(&motif) {
            out.push(motif);
            if out.len() >= cap {
                break;
            }
        }
    }
    out
}
