use super::sources::*;
use super::*;

pub(super) fn pal_add_node(pc: &mut PaletteCircuit, mnode: MacroNode) -> NodeId {
    let id = NodeId(u32::try_from(pc.nodes.len()).expect("node count fits in u32"));
    let normalized = match mnode {
        MacroNode::Primitive(p) => MacroNode::Primitive(p.normalized(pc.width)),
        MacroNode::Call { macro_id } => MacroNode::Call { macro_id },
    };
    pc.nodes.push(normalized);
    id
}

pub(super) fn pal_connect(pc: &mut PaletteCircuit, src: SignalSource, dst: SignalSink) {
    let hops = match pc.wire_delay {
        WireDelayMode::Combinational => 0,
        WireDelayMode::TicksPerHop => 1,
    };
    pc.edges.push(Edge { src, dst, hops });
}

pub(super) fn pal_disconnect(pc: &mut PaletteCircuit, src: SignalSource, dst: SignalSink) {
    pc.edges.retain(|e| !(e.src == src && e.dst == dst));
}

pub(super) fn pal_tap_source(pc: &mut PaletteCircuit, source: SignalSource) -> SignalSource {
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

pub(super) fn pal_stack_output_binary_op(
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

pub(super) fn pal_node_to_exp_id(pc: &PaletteCircuit, pal_node: NodeId) -> Option<NodeId> {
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

pub(super) fn pal_splice_comparator_onto_port(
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

pub(super) fn pal_unwrap_driver_split(
    pc: &PaletteCircuit,
    mut driver: SignalSource,
) -> SignalSource {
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

pub(super) fn pal_materialize_source_aligned(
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

pub(super) fn pal_emit_macro_call(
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

pub(super) fn materialize_macro_motif_source(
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
pub(in crate::structural::growth) fn materialize_macro_candidate_palette(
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
pub(in crate::structural::growth) fn materialize_macro_alt_with_comparator(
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
