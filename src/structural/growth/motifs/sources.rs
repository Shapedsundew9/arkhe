use super::*;

pub(in crate::structural::growth) fn source_is_cross_channel(
    source: &SourceFeature,
    out_port: u16,
) -> bool {
    match source {
        SourceFeature::BoundaryIn(c) | SourceFeature::LagIn { channel: c, .. } => *c != out_port,
        SourceFeature::LagYhat { port, .. } | SourceFeature::LagRes { port, .. } => {
            *port != out_port
        }
        SourceFeature::NodeOut { .. } => false,
    }
}

pub(super) fn source_feature_lag(source: &SourceFeature) -> u8 {
    match source {
        SourceFeature::LagIn { tau, .. }
        | SourceFeature::LagYhat { tau, .. }
        | SourceFeature::LagRes { tau, .. } => *tau,
        SourceFeature::BoundaryIn(_) | SourceFeature::NodeOut { .. } => 0,
    }
}

pub(super) fn macro_spec_any_source(
    spec: &MacroCallSpec,
    pred: &mut impl FnMut(&SourceFeature) -> bool,
) -> bool {
    spec.input_bindings.iter().any(pred)
}

pub(in crate::structural::growth) fn motif_any_source(
    motif: &CandidateMotif,
    mut pred: impl FnMut(&SourceFeature) -> bool,
) -> bool {
    match motif {
        CandidateMotif::ConstLoop(_) => false,
        CandidateMotif::Identity(u)
        | CandidateMotif::Eqz(u)
        | CandidateMotif::AddSelf(u)
        | CandidateMotif::AddConst(u, _)
        | CandidateMotif::Affine(u, _, _)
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

pub(in crate::structural::growth) fn motif_has_band_cross_feature(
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
    generate_candidate_motifs_with_affine(
        u1,
        u2,
        width,
        constant_offset,
        is_epoch_1,
        num_channels,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub(in crate::structural::growth) fn generate_candidate_motifs_with_affine(
    u1: &SourceFeature,
    u2: Option<&SourceFeature>,
    width: Width,
    constant_offset: Option<(u64, usize)>,
    is_epoch_1: bool,
    num_channels: u16,
    affine_u1: Option<(u64, u64)>,
    affine_u2: Option<(u64, u64)>,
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
    if width.bits() >= 3 {
        if let Some((a1, b1)) = affine_u1 {
            let norm_a = width.normalize(a1);
            let norm_b = width.normalize(b1);
            if norm_a != 0 {
                let cand = CandidateMotif::Affine(u1.clone(), norm_a, norm_b);
                if !candidates.contains(&cand) {
                    candidates.push(cand);
                }
            }
        }
        if let (Some(u2_f), Some((a2, b2))) = (u2, affine_u2)
            && u2_f != u1
        {
            let norm_a = width.normalize(a2);
            let norm_b = width.normalize(b2);
            if norm_a != 0 {
                let cand = CandidateMotif::Affine(u2_f.clone(), norm_a, norm_b);
                if !candidates.contains(&cand) {
                    candidates.push(cand);
                }
            }
        }
    }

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

pub(super) fn lag_in_delay_count(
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

pub(super) fn materialize_source_aligned(
    circuit: &mut Circuit,
    source: &SourceFeature,
    out_port: u16,
    h_arm: usize,
    is_unconnected_identity: bool,
) -> SignalSource {
    let out_w = circuit.output_width(out_port);
    match source {
        SourceFeature::BoundaryIn(c) => SignalSource::BoundaryIn(*c),
        SourceFeature::NodeOut { node, port } => SignalSource::NodeOut {
            node: *node,
            port: *port,
        },
        SourceFeature::LagIn { channel, tau } => {
            let n_delay =
                lag_in_delay_count(circuit.wire_delay(), *tau, h_arm, is_unconnected_identity);
            let in_w = circuit.input_width(*channel);
            let (delay_w, mut curr) = if circuit.wire_delay() == WireDelayMode::Combinational
                && in_w.bits() > out_w.bits()
            {
                (
                    out_w,
                    tap_source_with_width(circuit, SignalSource::BoundaryIn(*channel), out_w),
                )
            } else {
                (
                    in_w,
                    tap_source(circuit, SignalSource::BoundaryIn(*channel)),
                )
            };
            for _ in 0..n_delay {
                let delay = circuit.add_node_with_width(Primitive::Delay { init: 0 }, delay_w);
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
            let delay_w = circuit.source_width(driver);
            let mut curr = tap_source(circuit, driver);
            for _ in 0..*tau {
                let delay = circuit.add_node_with_width(Primitive::Delay { init: 0 }, delay_w);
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
            let port_w = circuit.output_width(*port);
            let s_tap = tap_source_with_width(circuit, SignalSource::BoundaryIn(*port), port_w);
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
            let y_tap = tap_source_with_width(circuit, driver, port_w);
            let d_node = circuit.add_node_with_width(Primitive::Delay { init: 0 }, port_w);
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

            let sub_node = circuit.add_node_with_width(Primitive::Sub, port_w);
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
                let delay = circuit.add_node_with_width(Primitive::Delay { init: 0 }, port_w);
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

pub(super) fn materialize_eqz_tap(
    circuit: &mut Circuit,
    source: &SourceFeature,
    out_port: u16,
    h_arm: usize,
) -> SignalSource {
    let out_w = circuit.output_width(out_port);
    let eqz = circuit.add_node_with_width(Primitive::Eqz, out_w);
    let src = materialize_source_aligned(circuit, source, out_port, h_arm, false);
    let tapped = tap_source_with_width(circuit, src, out_w);
    circuit.connect(tapped, SignalSink::NodeIn { node: eqz, port: 0 });
    SignalSource::NodeOut { node: eqz, port: 0 }
}

pub(super) fn materialize_add_const_with_hops(
    circuit: &mut Circuit,
    source: &SourceFeature,
    c: u64,
    out_port: u16,
    h_arm: usize,
) -> SignalSource {
    let out_w = circuit.output_width(out_port);
    let add = circuit.add_node_with_width(Primitive::Add, out_w);
    let u_src = materialize_source_aligned(circuit, source, out_port, h_arm, false);
    let u_tap = tap_source_with_width(circuit, u_src, out_w);
    circuit.connect(u_tap, SignalSink::NodeIn { node: add, port: 0 });
    let c_src = materialize_const_loop_with_width(circuit, c, out_w);
    circuit.connect(c_src, SignalSink::NodeIn { node: add, port: 1 });
    SignalSource::NodeOut { node: add, port: 0 }
}

pub(in crate::structural::growth) fn materialize_motif_with_stack(
    circuit: &mut Circuit,
    motif: &CandidateMotif,
    out_port: u16,
    is_driven: bool,
) -> SignalSource {
    let out_w = circuit.output_width(out_port);
    let stack_offset = usize::from(is_driven);
    let arm_hops = |motif_hops: usize| -> usize { motif_hops + 1 + stack_offset };
    match motif {
        CandidateMotif::Identity(u) => {
            let src = if !is_driven {
                materialize_source_aligned(circuit, u, out_port, 0, true)
            } else {
                materialize_source_aligned(circuit, u, out_port, arm_hops(0), false)
            };
            tap_source_with_width(circuit, src, out_w)
        }
        CandidateMotif::Eqz(u) => materialize_eqz_tap(circuit, u, out_port, arm_hops(1)),
        CandidateMotif::AddSelf(u) => {
            let add = circuit.add_node_with_width(Primitive::Add, out_w);
            let src = materialize_source_aligned(circuit, u, out_port, arm_hops(2), false);
            let tapped = tap_source_with_width(circuit, src, out_w);
            let split = circuit.add_node_with_width(Primitive::Split, circuit.source_width(tapped));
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
            let op = circuit.add_node_with_width(prim, out_w);
            let h = arm_hops(1);
            let s1 = materialize_source_aligned(circuit, u1, out_port, h, false);
            let t1 = tap_source_with_width(circuit, s1, out_w);
            circuit.connect(t1, SignalSink::NodeIn { node: op, port: 0 });
            let s2 = materialize_source_aligned(circuit, u2, out_port, h, false);
            let t2 = tap_source_with_width(circuit, s2, out_w);
            circuit.connect(t2, SignalSink::NodeIn { node: op, port: 1 });
            SignalSource::NodeOut { node: op, port: 0 }
        }
        CandidateMotif::ConstLoop(c) => materialize_const_loop_with_width(circuit, *c, out_w),
        CandidateMotif::AddConst(u, c) => {
            materialize_add_const_with_hops(circuit, u, *c, out_port, arm_hops(1))
        }
        CandidateMotif::Affine(u, a, b) => {
            let mul = circuit.add_node_with_width(Primitive::Mul, out_w);
            let h = arm_hops(if *b == 0 { 1 } else { 2 });
            let u_src = materialize_source_aligned(circuit, u, out_port, h, false);
            let u_tap = tap_source_with_width(circuit, u_src, out_w);
            circuit.connect(u_tap, SignalSink::NodeIn { node: mul, port: 0 });
            let a_src = materialize_const_loop_with_width(circuit, *a, out_w);
            circuit.connect(a_src, SignalSink::NodeIn { node: mul, port: 1 });
            let mul_out = SignalSource::NodeOut { node: mul, port: 0 };
            if *b == 0 {
                mul_out
            } else {
                let add = circuit.add_node_with_width(Primitive::Add, out_w);
                circuit.connect(mul_out, SignalSink::NodeIn { node: add, port: 0 });
                let b_src = materialize_const_loop_with_width(circuit, *b, out_w);
                circuit.connect(b_src, SignalSink::NodeIn { node: add, port: 1 });
                SignalSource::NodeOut { node: add, port: 0 }
            }
        }
        CandidateMotif::EqzAddConst(u, c) => {
            let eqz = circuit.add_node_with_width(Primitive::Eqz, out_w);
            let add_src = materialize_add_const_with_hops(circuit, u, *c, out_port, arm_hops(2));
            circuit.connect(add_src, SignalSink::NodeIn { node: eqz, port: 0 });
            SignalSource::NodeOut { node: eqz, port: 0 }
        }
        CandidateMotif::NegAddConst(u, c) => {
            let sub = circuit.add_node_with_width(Primitive::Sub, out_w);
            let c_src = materialize_const_loop_with_width(circuit, *c, out_w);
            circuit.connect(c_src, SignalSink::NodeIn { node: sub, port: 0 });
            let u_src = materialize_source_aligned(circuit, u, out_port, arm_hops(1), false);
            let u_tap = tap_source_with_width(circuit, u_src, out_w);
            circuit.connect(u_tap, SignalSink::NodeIn { node: sub, port: 1 });
            SignalSource::NodeOut { node: sub, port: 0 }
        }
        CandidateMotif::Neg(u) => {
            let h = arm_hops(1);
            if out_w.bits() > 1 {
                let mult = out_w.mask();
                let mul = circuit.add_node_with_width(Primitive::Mul, out_w);
                let u_src = materialize_source_aligned(circuit, u, out_port, h, false);
                let u_tap = tap_source_with_width(circuit, u_src, out_w);
                circuit.connect(u_tap, SignalSink::NodeIn { node: mul, port: 0 });
                let c_src = materialize_const_loop_with_width(circuit, mult, out_w);
                circuit.connect(c_src, SignalSink::NodeIn { node: mul, port: 1 });
                SignalSource::NodeOut { node: mul, port: 0 }
            } else {
                let sub = circuit.add_node_with_width(Primitive::Sub, out_w);
                let u_src = materialize_source_aligned(circuit, u, out_port, h, false);
                let u_tap = tap_source_with_width(circuit, u_src, out_w);
                circuit.connect(u_tap, SignalSink::NodeIn { node: sub, port: 1 });
                let zero_src = materialize_const_loop_with_width(circuit, 0, out_w);
                circuit.connect(zero_src, SignalSink::NodeIn { node: sub, port: 0 });
                SignalSource::NodeOut { node: sub, port: 0 }
            }
        }
        CandidateMotif::ScaleEqz(u, c) => {
            let mul = circuit.add_node_with_width(Primitive::Mul, out_w);
            let eqz_src = materialize_eqz_tap(circuit, u, out_port, arm_hops(2));
            circuit.connect(eqz_src, SignalSink::NodeIn { node: mul, port: 0 });
            let c_src = materialize_const_loop_with_width(circuit, *c, out_w);
            circuit.connect(c_src, SignalSink::NodeIn { node: mul, port: 1 });
            SignalSource::NodeOut { node: mul, port: 0 }
        }
        CandidateMotif::AddEqz(u1, u2) | CandidateMotif::MulEqz(u1, u2) => {
            let prim = match motif {
                CandidateMotif::AddEqz(_, _) => Primitive::Add,
                CandidateMotif::MulEqz(_, _) => Primitive::Mul,
                _ => unreachable!(),
            };
            let op = circuit.add_node_with_width(prim, out_w);
            let s1 = materialize_source_aligned(circuit, u1, out_port, arm_hops(1), false);
            let t1 = tap_source_with_width(circuit, s1, out_w);
            circuit.connect(t1, SignalSink::NodeIn { node: op, port: 0 });
            let eqz_src = materialize_eqz_tap(circuit, u2, out_port, arm_hops(2));
            circuit.connect(eqz_src, SignalSink::NodeIn { node: op, port: 1 });
            SignalSource::NodeOut { node: op, port: 0 }
        }
        CandidateMotif::MulEqzPair(u1, u2) => {
            let mul = circuit.add_node_with_width(Primitive::Mul, out_w);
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
    let out_w = circuit.output_width(out_port);
    let is_driven = circuit
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    match motif {
        CandidateMotif::Neg(u) if is_driven => {
            let raw_src = materialize_source_aligned(circuit, u, out_port, 2, false);
            let u_src = tap_source_with_width(circuit, raw_src, out_w);
            stack_output_binary_op(circuit, Primitive::Sub, out_port, u_src)
        }
        CandidateMotif::ScaleEqz(u, c) if is_driven && *c == out_w.mask() => {
            let eqz_src = materialize_eqz_tap(circuit, u, out_port, 3);
            stack_output_binary_op(circuit, Primitive::Sub, out_port, eqz_src)
        }
        _ => {
            let motif_src = materialize_motif_with_stack(circuit, motif, out_port, is_driven);
            stack_output_binary_op(circuit, Primitive::Add, out_port, motif_src)
        }
    }
}
