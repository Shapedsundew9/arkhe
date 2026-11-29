//! Positive and negative controls for Phase 1 apparatus validation (`k = 1, 2`, §2 & Requirement 4).
//!
//! Strictly excluded from spontaneous verification numerators and denominators.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::metrics::{
    MacroDef, PaletteMdlError, SubgraphInstance, WholeGraphReencodingCost,
    circuit_code_bits_with_tax, elias_gamma_bits, evaluate_whole_graph_reencoding,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::egraph::{
    EGraphExplorationResult, ExplorerConfig, ExplorerTelemetry, SeededHostCone,
    explore_h7_macro_proposals, extract_seeded_host_cones,
};
use crate::structural::proof_checker::{
    ExplicitStateRelation, PortBijectionSpec, ProofBudget, ProofOutcome, ProofPhase,
    certify_and_seal_equivalence,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Result of one positive or negative apparatus control at width `k`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlVerdict {
    pub id: String,
    pub width_bits: u8,
    pub passed: bool,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l_before_bits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l_after_bits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_savings_bits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimistic_net_savings_bits: Option<f64>,
}

/// Complete positive/negative control suite across `k in {1, 2}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlsSuiteReport {
    pub all_passed: bool,
    pub verdicts: Vec<ControlVerdict>,
}

fn add_six_node_cone(
    c: &mut Circuit,
    in0: SignalSource,
    in1: SignalSource,
    out_port: u16,
) -> Vec<NodeId> {
    let sx = c.add_node(Primitive::Split);
    let sy = c.add_node(Primitive::Split);
    let add = c.add_node(Primitive::Add);
    let mul = c.add_node(Primitive::Mul);
    let sub = c.add_node(Primitive::Sub);
    let eqz = c.add_node(Primitive::Eqz);
    let e_in0 = (in0, SignalSink::NodeIn { node: sx, port: 0 });
    let e_in1 = (in1, SignalSink::NodeIn { node: sy, port: 0 });
    let e_out = (
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::BoundaryOut(out_port),
    );
    c.connect(e_in0.0, e_in0.1);
    c.connect(e_in1.0, e_in1.1);
    c.connect(
        SignalSource::NodeOut { node: sx, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sy, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sx, port: 1 },
        SignalSink::NodeIn { node: mul, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sy, port: 1 },
        SignalSink::NodeIn { node: mul, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    c.connect(e_out.0, e_out.1);
    vec![sx, sy, add, mul, sub, eqz]
}

fn add_factored_distributive_cone(c: &mut Circuit, in_base: u16, out_port: u16) -> Vec<NodeId> {
    // x * (y + z): 2 nodes (Add, Mul)
    let add = c.add_node(Primitive::Add);
    let mul = c.add_node(Primitive::Mul);
    c.connect(
        SignalSource::BoundaryIn(in_base + 1),
        SignalSink::NodeIn { node: add, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(in_base + 2),
        SignalSink::NodeIn { node: add, port: 1 },
    );
    c.connect(
        SignalSource::BoundaryIn(in_base),
        SignalSink::NodeIn { node: mul, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: mul, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::BoundaryOut(out_port),
    );
    vec![add, mul]
}

fn add_expanded_distributive_cone(c: &mut Circuit, in_base: u16, out_port: u16) -> Vec<NodeId> {
    // (x * y) + (x * z): 4 nodes (Split(x), Mul, Mul, Add)
    let sx = c.add_node(Primitive::Split);
    let m1 = c.add_node(Primitive::Mul);
    let m2 = c.add_node(Primitive::Mul);
    let add = c.add_node(Primitive::Add);
    c.connect(
        SignalSource::BoundaryIn(in_base),
        SignalSink::NodeIn { node: sx, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sx, port: 0 },
        SignalSink::NodeIn { node: m1, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(in_base + 1),
        SignalSink::NodeIn { node: m1, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: sx, port: 1 },
        SignalSink::NodeIn { node: m2, port: 0 },
    );
    c.connect(
        SignalSource::BoundaryIn(in_base + 2),
        SignalSink::NodeIn { node: m2, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: m1, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: m2, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    c.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(out_port),
    );
    vec![sx, m1, m2, add]
}

fn build_sub_circuit(width: Width, swap_inputs: bool) -> Circuit {
    let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let sub = c.add_node(Primitive::Sub);
    let (p0, p1) = if swap_inputs { (1, 0) } else { (0, 1) };
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sub,
            port: p0,
        },
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sub,
            port: p1,
        },
    );
    c.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

fn control_explorer_config() -> ExplorerConfig {
    let mut config = ExplorerConfig::default();
    config.max_total_ports = config.max_inputs + config.max_outputs;
    config.require_nontrivial_h7 = false;
    config
}

fn control_proposals(circuit: &Circuit) -> EGraphExplorationResult {
    explore_h7_macro_proposals(circuit, &[], true, &control_explorer_config())
}

fn optimistic_savings(
    circuit: &Circuit,
    origins: &[SeededHostCone],
    macro_def: &MacroDef,
    cost: &WholeGraphReencodingCost,
) -> f64 {
    let src_ports_before = usize::from(circuit.num_inputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.output_arity()))
            .sum::<usize>();
    let dst_ports_before = usize::from(circuit.num_outputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.input_arity()))
            .sum::<usize>();
    let wire_bits_before = ((src_ports_before.max(1) * dst_ports_before.max(1)) as f64).log2();
    let node_bits = (Primitive::PALETTE_SIZE as f64).log2();
    let mut removed_node_bits = 0.0;
    let mut removed_nodes = 0;
    let mut removed_edges = 0;
    let mut removed_src_ports = 0;
    let mut removed_dst_ports = 0;
    for cone in origins {
        removed_nodes += cone.host_nodes.len();
        for &node in &cone.host_nodes {
            let primitive = circuit.nodes()[node.index()];
            removed_src_ports += usize::from(primitive.output_arity());
            removed_dst_ports += usize::from(primitive.input_arity());
            let delay_bits = match primitive {
                Primitive::Delay { init: 0 } => 1.0,
                Primitive::Delay { .. } => 1.0 + f64::from(circuit.width().bits()),
                _ => 0.0,
            };
            removed_node_bits += node_bits + delay_bits;
        }
        removed_edges += circuit
            .edges()
            .iter()
            .filter(|edge| {
                matches!(
                    (edge.src, edge.dst),
                    (SignalSource::NodeOut { node: src, .. }, SignalSink::NodeIn { node: dst, .. })
                        if cone.host_nodes.contains(&src) && cone.host_nodes.contains(&dst)
                )
            })
            .count();
    }

    let calls = origins.len();
    let nodes_after = circuit.node_count() - removed_nodes + calls;
    let edges_after = circuit.edges().len() - removed_edges;
    let header_saving = (elias_gamma_bits(circuit.node_count())
        + elias_gamma_bits(circuit.edges().len())
        - elias_gamma_bits(nodes_after)
        - elias_gamma_bits(edges_after))
    .max(0.0);
    let src_ports_after =
        src_ports_before - removed_src_ports + calls * usize::from(macro_def.output_arity);
    let dst_ports_after =
        dst_ports_before - removed_dst_ports + calls * usize::from(macro_def.input_arity);
    let wire_bits_after = ((src_ports_after.max(1) * dst_ports_after.max(1)) as f64).log2();
    let wire_repricing = (edges_after as f64 * (wire_bits_before - wire_bits_after)).max(0.0);
    let call_bits = ((Primitive::PALETTE_SIZE + 1) as f64).log2();
    removed_node_bits + removed_edges as f64 * wire_bits_before + header_saving + wire_repricing
        - cost.palette_bits
        - calls as f64 * call_bits
}

fn repeated_cone_cost(
    circuit: &Circuit,
    copies: usize,
) -> Result<(WholeGraphReencodingCost, f64), String> {
    let mut telemetry = ExplorerTelemetry::default();
    let cones = extract_seeded_host_cones(circuit, &[], &control_explorer_config(), &mut telemetry);
    let mut by_form: BTreeMap<&str, Vec<&SeededHostCone>> = BTreeMap::new();
    for cone in cones.iter().filter(|cone| cone.host_nodes.len() == 6) {
        by_form.entry(&cone.canonical_key).or_default().push(cone);
    }
    let origins = by_form
        .values()
        .find(|origins| {
            let nodes: BTreeSet<_> = origins
                .iter()
                .flat_map(|cone| cone.host_nodes.iter().copied())
                .collect();
            origins.len() == copies && nodes.len() == copies * 6
        })
        .ok_or_else(|| {
            format!(
                "missing 4x6 repeated cone candidate ({} extracted, truncated={})",
                cones.len(),
                telemetry.truncated
            )
        })?;
    let macro_def = MacroDef {
        name: "repeated_control".to_owned(),
        input_arity: origins[0].canonical_body.num_inputs(),
        output_arity: origins[0].canonical_body.num_outputs(),
        wire_delay: circuit.wire_delay(),
        body: origins[0].canonical_body.clone(),
    };
    let mut instances = Vec::with_capacity(origins.len());
    for cone in origins {
        let interface = PortBijectionSpec {
            in_perm_rhs_to_lhs: cone.in_perm_rhs_to_canon.clone(),
            out_perm_rhs_to_lhs: cone.out_perm_rhs_to_canon.clone(),
        };
        let certificate = certify_and_seal_equivalence(
            circuit.width(),
            circuit.wire_delay(),
            macro_def.body.clone(),
            cone.body.clone(),
            interface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .map_err(|error| format!("repeated cone proof failed to compile: {error}"))?;
        if !matches!(
            certificate.outcome,
            ProofOutcome::ProvenCombinational { .. }
        ) {
            return Err(format!(
                "repeated cone proof was not established: {:?}",
                certificate.outcome
            ));
        }
        let reorder = |edges: &[(SignalSource, SignalSink)], permutation: &[usize]| {
            (0..edges.len())
                .map(|lhs_port| {
                    permutation
                        .iter()
                        .position(|&port| port == lhs_port)
                        .map(|rhs_port| edges[rhs_port])
                        .ok_or_else(|| "invalid canonical cone port bijection".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()
        };
        instances.push(SubgraphInstance {
            nodes: cone.host_nodes.iter().copied().collect(),
            input_edges: reorder(&cone.input_edges, &interface.in_perm_rhs_to_lhs)?,
            output_edges: reorder(&cone.output_edges, &interface.out_perm_rhs_to_lhs)?,
        });
    }
    let palette = replace_disjoint_subgraphs_with_macro(circuit, &macro_def, &instances)
        .map_err(|error| format!("repeated cone replacement failed: {error}"))?;
    let cost = evaluate_whole_graph_reencoding(circuit, &palette, true)
        .map_err(|error| format!("repeated cone MDL calculation failed: {error}"))?;
    let origins: Vec<_> = origins.iter().map(|cone| (*cone).clone()).collect();
    let bound = optimistic_savings(circuit, &origins, &macro_def, &cost);
    Ok((cost, bound))
}

/// Runs all Phase 1 positive and negative controls at `k = 1` and `k = 2`.
#[must_use]
pub fn run_phase1_controls() -> ControlsSuiteReport {
    let mut verdicts = Vec::new();

    for width in [Width::BITS_1, Width::BITS_2] {
        let k = width.bits();

        // Control (a1): Planted repeated cone (4 disjoint copies of 6-node cone => B > 0).
        {
            let copies = 4usize;
            let mut c = Circuit::new(
                width,
                (copies * 2) as u16,
                copies as u16,
                WireDelayMode::Combinational,
            );
            for i in 0..copies {
                let _ = add_six_node_cone(
                    &mut c,
                    SignalSource::BoundaryIn((i * 2) as u16),
                    SignalSource::BoundaryIn((i * 2 + 1) as u16),
                    i as u16,
                );
            }
            let candidate = repeated_cone_cost(&c, copies);
            let passed = candidate.as_ref().is_ok_and(|(cost, bound)| {
                cost.net_savings_bits > 0.0 && *bound >= cost.net_savings_bits - 1e-9
            });
            verdicts.push(ControlVerdict {
                id: format!("control_a1_planted_repeated_cone_k{k}"),
                width_bits: k,
                passed,
                detail: match &candidate {
                    Err(error) => error.clone(),
                    Ok((cost, bound)) => {
                        format!(
                            "mult={}, B={:.3} bits, B_opt={:.3} bits",
                            copies, cost.net_savings_bits, bound
                        )
                    }
                },
                l_before_bits: candidate.as_ref().ok().map(|(cost, _)| cost.l_before_bits),
                l_after_bits: candidate.as_ref().ok().map(|(cost, _)| cost.l_after_bits),
                net_savings_bits: candidate
                    .as_ref()
                    .ok()
                    .map(|(cost, _)| cost.net_savings_bits),
                optimistic_net_savings_bits: candidate.as_ref().ok().map(|(_, bound)| *bound),
            });
        }

        // Control (a2): Planted distinct equivalent cones (1x x*(y+z) + 3x (x*y)+(x*z) => B > 0).
        {
            let mut c = Circuit::new(width, 12, 4, WireDelayMode::Combinational);
            let _ = add_factored_distributive_cone(&mut c, 0, 0);
            let _ = add_expanded_distributive_cone(&mut c, 3, 1);
            let _ = add_expanded_distributive_cone(&mut c, 6, 2);
            let _ = add_expanded_distributive_cone(&mut c, 9, 3);

            let analysis = control_proposals(&c);
            let best_h7 = analysis.proposals.iter().find(|h| {
                h.target_origins.len() == 4
                    && h.target_origins
                        .iter()
                        .any(|origin| origin.host_nodes.len() == 2)
                    && h.target_origins
                        .iter()
                        .filter(|origin| origin.host_nodes.len() == 4)
                        .count()
                        == 3
                    && h.structural_cost.net_savings_bits > 0.0
                    && !h.reset_certificates.is_empty()
                    && h.reset_certificates.iter().all(|cert| {
                        matches!(cert.outcome, ProofOutcome::ProvenCombinational { .. })
                    })
            });
            let optimistic = best_h7.map(|h| {
                optimistic_savings(&c, &h.target_origins, &h.macro_def, &h.structural_cost)
            });
            let passed = best_h7.is_some();
            verdicts.push(ControlVerdict {
                id: format!("control_a2_planted_distinct_equivalent_k{k}"),
                width_bits: k,
                passed,
                detail: best_h7.map_or_else(
                    || {
                        format!(
                            "no profitable 4-instance H7 pair (found {} proposals, truncated={})",
                            analysis.proposals.len(),
                            analysis.telemetry.truncated
                        )
                    },
                    |h| {
                        format!(
                            "instances={}, canon_nodes={}, alt_nodes={}, B={:.3} bits, B_opt={:.3} bits",
                            h.target_origins.len(),
                            h.macro_def.body.node_count(),
                            h.target_origins.iter().map(|origin| origin.host_nodes.len()).max().expect("nonempty proposal"),
                            h.structural_cost.net_savings_bits,
                            optimistic.expect("bound computed for proposal")
                        )
                    },
                ),
                l_before_bits: best_h7.map(|h| h.structural_cost.l_before_bits),
                l_after_bits: best_h7.map(|h| h.structural_cost.l_after_bits),
                net_savings_bits: best_h7.map(|h| h.structural_cost.net_savings_bits),
                optimistic_net_savings_bits: optimistic,
            });
        }

        // Control (b): Already-minimal circuit (all candidates have B <= 0).
        {
            let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
            let sp = c.add_node(Primitive::Split);
            let dly = c.add_node(Primitive::Delay { init: 0 });
            let add = c.add_node(Primitive::Add);
            c.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: sp, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sp, port: 0 },
                SignalSink::NodeIn { node: dly, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: dly, port: 0 },
                SignalSink::NodeIn { node: add, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sp, port: 1 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            let analysis = control_proposals(&c);
            // Also verify explicit single-call re-encoding of the whole 3-node body has B < 0.
            let def = MacroDef {
                name: "single_minimal".to_owned(),
                input_arity: 1,
                output_arity: 1,
                wire_delay: WireDelayMode::Combinational,
                body: c.clone(),
            };
            let inst = SubgraphInstance {
                nodes: BTreeSet::from([sp, dly, add]),
                input_edges: vec![(
                    SignalSource::BoundaryIn(0),
                    SignalSink::NodeIn { node: sp, port: 0 },
                )],
                output_edges: vec![(
                    SignalSource::NodeOut { node: add, port: 0 },
                    SignalSink::BoundaryOut(0),
                )],
            };
            let pc = replace_disjoint_subgraphs_with_macro(&c, &def, &[inst]).unwrap();
            let single_cost = evaluate_whole_graph_reencoding(&c, &pc, true).unwrap();
            let best_b = analysis
                .proposals
                .first()
                .map(|p| p.structural_cost.net_savings_bits);
            let passed = best_b.is_none()
                && !analysis.telemetry.truncated
                && single_cost.net_savings_bits < 0.0;
            verdicts.push(ControlVerdict {
                id: format!("control_b_already_minimal_k{k}"),
                width_bits: k,
                passed,
                detail: format!(
                    "best_exact={best_b:?}, single_call_B={:.3} bits, truncated={}",
                    single_cost.net_savings_bits, analysis.telemetry.truncated
                ),
                l_before_bits: Some(single_cost.l_before_bits),
                l_after_bits: Some(single_cost.l_after_bits),
                net_savings_bits: Some(single_cost.net_savings_bits),
                optimistic_net_savings_bits: None,
            });
        }

        // Control (c): Wrong-width proposal and x - y vs y - x refutation at k = 2.
        {
            let lhs = build_sub_circuit(width, false);
            let rhs = build_sub_circuit(width, true);
            let prove = |rhs: &Circuit| {
                certify_and_seal_equivalence(
                    width,
                    WireDelayMode::Combinational,
                    lhs.clone(),
                    rhs.clone(),
                    PortBijectionSpec {
                        in_perm_rhs_to_lhs: vec![0, 1],
                        out_perm_rhs_to_lhs: vec![0],
                    },
                    ExplicitStateRelation {
                        lhs_reset_regs: vec![],
                        rhs_reset_regs: vec![],
                        live_pairs: vec![],
                    },
                    false,
                    ProofBudget::default(),
                )
                .expect("control circuits compile")
                .outcome
            };
            let verdict = prove(&rhs);
            let eq_check_ok = match k {
                1 => matches!(
                    verdict,
                    ProofOutcome::ProvenCombinational {
                        valuations_checked: 4
                    }
                ),
                2 => match &verdict {
                    ProofOutcome::Refuted {
                        phase: ProofPhase::Combinational,
                        tick: 0,
                        input_vec_rhs,
                        expected_lhs_in_rhs_order,
                        actual_rhs,
                        ..
                    } => {
                        input_vec_rhs.len() == 2 && {
                            let x = input_vec_rhs[0];
                            let y = input_vec_rhs[1];
                            expected_lhs_in_rhs_order == &[width.sub(x, y)]
                                && actual_rhs == &[width.sub(y, x)]
                                && expected_lhs_in_rhs_order != actual_rhs
                        }
                    }
                    _ => false,
                },
                _ => false,
            };
            // Explicit (1, 0) witness check at k = 2 (`1` vs `3`).
            let explicit_10_refuted = if k == 2 {
                let comp_l = lhs.compile().unwrap();
                let comp_r = rhs.compile().unwrap();
                let mut sl = ScalarState::new(&comp_l);
                let mut sr = ScalarState::new(&comp_r);
                let (mut ol, mut or_) = ([0u64; 1], [0u64; 1]);
                sl.step(&comp_l, &[1, 0], &mut ol).unwrap();
                sr.step(&comp_r, &[1, 0], &mut or_).unwrap();
                ol[0] == 1 && or_[0] == 3
            } else {
                true
            };

            let other_width = if k == 1 { Width::BITS_2 } else { Width::BITS_1 };
            let wrong_width_body = build_sub_circuit(other_width, false);
            let cross_verdict = prove(&wrong_width_body);
            let def_wrong = MacroDef {
                name: "wrong_width".to_owned(),
                input_arity: 2,
                output_arity: 1,
                wire_delay: WireDelayMode::Combinational,
                body: wrong_width_body,
            };
            let inst = SubgraphInstance {
                nodes: BTreeSet::from([NodeId(0)]),
                input_edges: vec![
                    (
                        SignalSource::BoundaryIn(0),
                        SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                    ),
                    (
                        SignalSource::BoundaryIn(1),
                        SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 1,
                        },
                    ),
                ],
                output_edges: vec![(
                    SignalSource::NodeOut {
                        node: NodeId(0),
                        port: 0,
                    },
                    SignalSink::BoundaryOut(0),
                )],
            };
            let macro_rejected = matches!(
                replace_disjoint_subgraphs_with_macro(&lhs, &def_wrong, &[inst]),
                Err(PaletteMdlError::MacroModeMismatch { .. })
            );
            let iface_rejected = matches!(cross_verdict, ProofOutcome::Incompatible { .. });
            let passed = eq_check_ok && explicit_10_refuted && macro_rejected && iface_rejected;
            verdicts.push(ControlVerdict {
                id: format!("control_c_wrong_width_and_sub_k{k}"),
                width_bits: k,
                passed,
                detail: format!(
                    "sub_verdict={verdict:?}, cross_width_rejected={macro_rejected}, iface_rejected={iface_rejected}"
                ),
                l_before_bits: None,
                l_after_bits: None,
                net_savings_bits: None,
                optimistic_net_savings_bits: None,
            });
        }

        // Control (d): Shared-interior & hidden-dependency rejection without double counting.
        {
            let mut c = Circuit::new(width, 3, 2, WireDelayMode::Combinational);
            let add = c.add_node(Primitive::Add);
            let sp = c.add_node(Primitive::Split);
            let eqz = c.add_node(Primitive::Eqz);
            let mul = c.add_node(Primitive::Mul);
            c.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: add, port: 0 },
            );
            c.connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: add, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::NodeIn { node: sp, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sp, port: 0 },
                SignalSink::NodeIn { node: eqz, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: sp, port: 1 },
                SignalSink::NodeIn { node: mul, port: 0 },
            );
            c.connect(
                SignalSource::BoundaryIn(2),
                SignalSink::NodeIn { node: mul, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: eqz, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            c.connect(
                SignalSource::NodeOut { node: mul, port: 0 },
                SignalSink::BoundaryOut(1),
            );

            // Body for 2-input 1-output dummy macro matching {add, sp, eqz} boundary shape.
            let mut body_2_1 = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
            let ba = body_2_1.add_node(Primitive::Add);
            let be = body_2_1.add_node(Primitive::Eqz);
            body_2_1.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: ba, port: 0 },
            );
            body_2_1.connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: ba, port: 1 },
            );
            body_2_1.connect(
                SignalSource::NodeOut { node: ba, port: 0 },
                SignalSink::NodeIn { node: be, port: 0 },
            );
            body_2_1.connect(
                SignalSource::NodeOut { node: be, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            let def_2_1 = MacroDef {
                name: "shared_attempt".to_owned(),
                input_arity: 2,
                output_arity: 1,
                wire_delay: WireDelayMode::Combinational,
                body: body_2_1,
            };

            // (1) Shared-interior overlap attempt: inst1={add, sp, eqz} and inst2={add, sp, mul}
            let inst_overlap_1 = SubgraphInstance {
                nodes: BTreeSet::from([add, sp, eqz]),
                input_edges: vec![
                    (
                        SignalSource::BoundaryIn(0),
                        SignalSink::NodeIn { node: add, port: 0 },
                    ),
                    (
                        SignalSource::BoundaryIn(1),
                        SignalSink::NodeIn { node: add, port: 1 },
                    ),
                ],
                output_edges: vec![(
                    SignalSource::NodeOut { node: eqz, port: 0 },
                    SignalSink::BoundaryOut(0),
                )],
            };
            let inst_overlap_2 = SubgraphInstance {
                nodes: BTreeSet::from([add, sp, mul]),
                input_edges: vec![
                    (
                        SignalSource::BoundaryIn(0),
                        SignalSink::NodeIn { node: add, port: 0 },
                    ),
                    (
                        SignalSource::BoundaryIn(2),
                        SignalSink::NodeIn { node: mul, port: 1 },
                    ),
                ],
                output_edges: vec![(
                    SignalSource::NodeOut { node: mul, port: 0 },
                    SignalSink::BoundaryOut(1),
                )],
            };
            let overlap_rejected = matches!(
                replace_disjoint_subgraphs_with_macro(
                    &c,
                    &def_2_1,
                    &[inst_overlap_1.clone(), inst_overlap_2]
                ),
                Err(PaletteMdlError::OverlappingInstances { .. })
            );

            // (2) Hidden external dependency: {add, sp, eqz} omits `sp.out(1) -> mul.in(0)`.
            let hidden_rejected = matches!(
                replace_disjoint_subgraphs_with_macro(&c, &def_2_1, &[inst_overlap_1]),
                Err(PaletteMdlError::HiddenExternalDependency { .. })
            );

            let analysis = control_proposals(&c);
            let best_b = analysis
                .proposals
                .first()
                .map(|p| p.structural_cost.net_savings_bits);
            let no_spurious_profit = best_b.is_none() && !analysis.telemetry.truncated;
            let passed = overlap_rejected && hidden_rejected && no_spurious_profit;
            verdicts.push(ControlVerdict {
                id: format!("control_d_shared_interior_hidden_dep_k{k}"),
                width_bits: k,
                passed,
                detail: format!(
                    "overlap_rejected={overlap_rejected}, hidden_dep_rejected={hidden_rejected}, no_spurious_profit={no_spurious_profit}, truncated={}",
                    analysis.telemetry.truncated
                ),
                l_before_bits: Some(circuit_code_bits_with_tax(&c, 0, true)),
                l_after_bits: None,
                net_savings_bits: best_b,
                optimistic_net_savings_bits: None,
            });
        }
    }

    let all_passed = verdicts.iter().all(|v| v.passed);
    ControlsSuiteReport {
        all_passed,
        verdicts,
    }
}
