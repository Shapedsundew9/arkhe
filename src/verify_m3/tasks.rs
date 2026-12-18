//! Task panels, circuit/cone inspection helpers, and Bayes oracle for Milestone 3 (`verify-m3`).

use super::*;

#[derive(Clone)]
pub(super) struct TaskSpec {
    pub(super) label: &'static str,
    pub(super) tier: &'static str,
    pub(super) width: Width,
    pub(super) target_port: u16,
    pub(super) is_multiview: bool,
    pub(super) is_autonomous_t1: bool,
    pub(super) tph_ring_motif: Option<&'static [u64]>,
    pub(super) comb_cfg: GeneratorConfig,
    pub(super) tph_cfg: Option<GeneratorConfig>,
    pub(super) noise_channels: Vec<u16>,
    pub(super) split_tax_ablate_inj: bool,
}

pub(super) fn d0_lfsr() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 0, 0, 1],
        init: vec![1, 1, 0, 1, 0],
    }
}

pub(super) fn d1_lfsr() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 0, 0, 1],
        init: vec![1, 0, 1, 1],
    }
}

pub(super) fn d11_lfsr() -> LfsrStage {
    let mut taps = vec![0u64; 11];
    taps[8] = 1;
    taps[10] = 1;
    LfsrStage {
        taps,
        init: vec![1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1],
    }
}

pub(super) fn injection_task_panel() -> Vec<TaskSpec> {
    let d0 = d0_lfsr();
    let d1 = d1_lfsr();
    let d11 = d11_lfsr();
    vec![
        TaskSpec {
            label: "T1_Alternating(k=1)",
            tier: "T1",
            width: Width::BITS_1,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 1]),
            comb_cfg: GeneratorConfig::T1_Alternating { a: 0, b: 1 },
            tph_cfg: Some(GeneratorConfig::T1_Alternating { a: 0, b: 1 }),
            noise_channels: vec![0],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T1_Alternating(k=2)",
            tier: "T1",
            width: Width::BITS_2,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 3]),
            comb_cfg: GeneratorConfig::T1_Alternating { a: 0, b: 3 },
            tph_cfg: Some(GeneratorConfig::T1_Alternating { a: 0, b: 3 }),
            noise_channels: vec![0],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T1_PeriodicMotif([0,1,1],k=1)",
            tier: "T1",
            width: Width::BITS_1,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 1, 1]),
            comb_cfg: GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 1],
            },
            tph_cfg: Some(GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 1],
            }),
            noise_channels: vec![0],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T1_PeriodicMotif([0,1,3],k=2)",
            tier: "T1",
            width: Width::BITS_2,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 1, 3]),
            comb_cfg: GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3],
            },
            tph_cfg: Some(GeneratorConfig::T1_PeriodicMotif {
                motif: vec![0, 1, 3],
            }),
            noise_channels: vec![0],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T3b_CounterModN(3,k=2)",
            tier: "T1",
            width: Width::BITS_2,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 1, 2]),
            comb_cfg: GeneratorConfig::T3b_CounterModN {
                modulus: 3,
                init: 0,
            },
            tph_cfg: Some(GeneratorConfig::T3b_CounterModN {
                modulus: 3,
                init: 0,
            }),
            noise_channels: vec![0],
            split_tax_ablate_inj: false,
        },
        TaskSpec {
            label: "T1_AffineLag1(1,1,0,k=2)",
            tier: "T1",
            width: Width::BITS_2,
            target_port: 0,
            is_multiview: false,
            is_autonomous_t1: true,
            tph_ring_motif: Some(&[0, 1, 2, 3]),
            comb_cfg: GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            },
            tph_cfg: Some(GeneratorConfig::T1_AffineLag1 {
                mul_a: 1,
                add_b: 1,
                init: 0,
            }),
            noise_channels: vec![0],
            split_tax_ablate_inj: false,
        },
        TaskSpec {
            label: "T2_CrossSum(k=1)",
            tier: "T2",
            width: Width::BITS_1,
            target_port: 2,
            is_multiview: false,
            is_autonomous_t1: false,
            tph_ring_motif: None,
            comb_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
            tph_cfg: Some(GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 3,
                op: CrossLinearOp::Add,
            }),
            noise_channels: vec![0, 1, 2],
            split_tax_ablate_inj: false,
        },
        TaskSpec {
            label: "T2_CrossSum(k=2)",
            tier: "T2",
            width: Width::BITS_2,
            target_port: 2,
            is_multiview: false,
            is_autonomous_t1: false,
            tph_ring_motif: None,
            comb_cfg: GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossLinearOp::Add,
            },
            tph_cfg: Some(GeneratorConfig::T2_CrossLinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 3,
                lag_1: 3,
                op: CrossLinearOp::Add,
            }),
            noise_channels: vec![0, 1, 2],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T2_CrossMulEqz(k=2)",
            tier: "T2",
            width: Width::BITS_2,
            target_port: 2,
            is_multiview: false,
            is_autonomous_t1: false,
            tph_ring_motif: None,
            comb_cfg: GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0.clone(),
                driver_1: d1.clone(),
                lag_0: 1,
                lag_1: 2,
                op: CrossNonlinearOp::MulEqz,
            },
            tph_cfg: Some(GeneratorConfig::T2_CrossNonlinear {
                driver_0: d0,
                driver_1: d1,
                lag_0: 3,
                lag_1: 4,
                op: CrossNonlinearOp::MulEqz,
            }),
            noise_channels: vec![2],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T2_MultiViewCoupled(k=1)",
            tier: "T2_MultiViewCoupled",
            width: Width::BITS_1,
            target_port: 2,
            is_multiview: true,
            is_autonomous_t1: false,
            tph_ring_motif: None,
            comb_cfg: GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 1,
                    add_b: 1,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 1,
                    add_b: 0,
                },
            },
            tph_cfg: Some(GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 1,
                },
                target: MultiViewTarget::Affine {
                    lag: 4,
                    mul_a: 1,
                    add_b: 0,
                },
            }),
            noise_channels: vec![0, 1, 2],
            split_tax_ablate_inj: true,
        },
        TaskSpec {
            label: "T2_MultiViewCoupled(k=2)",
            tier: "T2_MultiViewCoupled",
            width: Width::BITS_2,
            target_port: 2,
            is_multiview: true,
            is_autonomous_t1: false,
            tph_ring_motif: None,
            comb_cfg: GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11.clone() },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 0,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 2,
                    mul_a: 3,
                    add_b: 1,
                },
            },
            tph_cfg: Some(GeneratorConfig::T2_MultiViewCoupled {
                driver: MultiViewDriver::Lfsr { stage: d11 },
                view_0: MultiViewTransform {
                    delay: 1,
                    mul_a: 1,
                    add_b: 0,
                },
                view_1: MultiViewTransform {
                    delay: 1,
                    mul_a: 3,
                    add_b: 2,
                },
                target: MultiViewTarget::Affine {
                    lag: 4,
                    mul_a: 1,
                    add_b: 0,
                },
            }),
            noise_channels: vec![0, 1, 2],
            split_tax_ablate_inj: true,
        },
    ]
}

#[derive(Clone)]
pub(super) struct SpontaneousSpec {
    pub(super) label: &'static str,
    pub(super) tier: &'static str,
    pub(super) width: Width,
    pub(super) target_port: u16,
    pub(super) wire_delay: WireDelayMode,
    pub(super) epsilon: f64,
    pub(super) noise_channels: Vec<u16>,
    pub(super) gen_cfg: GeneratorConfig,
}

pub(super) fn spontaneous_panel() -> Vec<SpontaneousSpec> {
    let d0 = d0_lfsr();
    let mut specs = Vec::new();

    for width in [Width::BITS_1, Width::BITS_2] {
        specs.push(SpontaneousSpec {
            label: if width == Width::BITS_1 {
                "T1_Constant(0,k=1)"
            } else {
                "T1_Constant(0,k=2)"
            },
            tier: "T1",
            width,
            target_port: 0,
            wire_delay: WireDelayMode::Combinational,
            epsilon: 0.0,
            noise_channels: Vec::new(),
            gen_cfg: GeneratorConfig::T1_Constant { value: 0 },
        });
        specs.push(SpontaneousSpec {
            label: if width == Width::BITS_1 {
                "T1_NoisyConstant(0,k=1)"
            } else {
                "T1_NoisyConstant(0,k=2)"
            },
            tier: "T1",
            width,
            target_port: 0,
            wire_delay: WireDelayMode::Combinational,
            epsilon: 0.05,
            noise_channels: vec![0],
            gen_cfg: GeneratorConfig::T1_Constant { value: 0 },
        });
        specs.push(SpontaneousSpec {
            label: if width == Width::BITS_1 {
                "T1_NoisyConstant(max,k=1)"
            } else {
                "T1_NoisyConstant(max,k=2)"
            },
            tier: "T1",
            width,
            target_port: 0,
            wire_delay: WireDelayMode::Combinational,
            epsilon: 0.05,
            noise_channels: vec![0],
            gen_cfg: GeneratorConfig::T1_Constant {
                value: width.mask(),
            },
        });
    }

    for task in injection_task_panel() {
        for &wire_delay in &[WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
            let cfg = match wire_delay {
                WireDelayMode::Combinational => task.comb_cfg.clone(),
                WireDelayMode::TicksPerHop => {
                    let Some(c) = task.tph_cfg.clone() else {
                        continue;
                    };
                    c
                }
            };
            specs.push(SpontaneousSpec {
                label: task.label,
                tier: task.tier,
                width: task.width,
                target_port: task.target_port,
                wire_delay,
                epsilon: 0.0,
                noise_channels: Vec::new(),
                gen_cfg: cfg,
            });
        }
        if !task.is_autonomous_t1 || task.label.starts_with("T1_Alternating") {
            specs.push(SpontaneousSpec {
                label: task.label,
                tier: task.tier,
                width: task.width,
                target_port: task.target_port,
                wire_delay: WireDelayMode::Combinational,
                epsilon: 0.05,
                noise_channels: task.noise_channels.clone(),
                gen_cfg: task.comb_cfg.clone(),
            });
        }
    }

    specs.push(SpontaneousSpec {
        label: "T2_DelayedAffine(d=2,k=2)",
        tier: "T2",
        width: Width::BITS_2,
        target_port: 1,
        wire_delay: WireDelayMode::Combinational,
        epsilon: 0.0,
        noise_channels: Vec::new(),
        gen_cfg: GeneratorConfig::T2_DelayedAffine {
            driver: d0.clone(),
            lag: 2,
            mul_a: 3,
            add_b: 1,
        },
    });
    specs.push(SpontaneousSpec {
        label: "T2_DelayedAffine(d=3,k=2)",
        tier: "T2",
        width: Width::BITS_2,
        target_port: 1,
        wire_delay: WireDelayMode::TicksPerHop,
        epsilon: 0.0,
        noise_channels: Vec::new(),
        gen_cfg: GeneratorConfig::T2_DelayedAffine {
            driver: d0,
            lag: 3,
            mul_a: 3,
            add_b: 1,
        },
    });
    specs
}

pub(super) fn build_noise(epsilon: f64, channels: &[u16]) -> NoiseModel {
    if epsilon <= 0.0 || channels.is_empty() {
        NoiseModel::None
    } else {
        NoiseModel::IndependentSubstitution {
            epsilon,
            channels: channels.to_vec(),
        }
    }
}

pub(super) fn build_causal_split_tph_editable(
    width: Width,
    econ: EconomyConfig,
    growth: &GrowthConfig,
) -> EditableCircuit {
    let mut c = Circuit::new(width, 3, 3, WireDelayMode::TicksPerHop);
    let split = c.add_node(Primitive::Split);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: split,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: split,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    let mut editable =
        EditableCircuit::new_with_growth(c, econ, growth).expect("valid split-primary editable");
    if let Some(ne) = editable.economy_mut().node_mut(split.index()) {
        ne.juvenile_ticks = econ.juvenile_ticks;
    }
    editable
}

pub(super) fn build_autonomous_ring_tph_editable(
    width: Width,
    motif: &[u64],
    econ: EconomyConfig,
    growth: &GrowthConfig,
) -> EditableCircuit {
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::TicksPerHop);
    build_autonomous_ring(&mut c, motif.len(), motif, 0);
    let mut ed = EditableCircuit::new_with_growth(c, econ, growth).expect("valid autonomous ring");
    for node_econ in ed.economy_mut().nodes_mut() {
        node_econ.juvenile_ticks = 0;
        node_econ.debt_paid = true;
    }
    let mut out = vec![0u64; 1];
    for _ in 0..24 {
        ed.step(&[0], &mut out).expect("tph warmup");
    }
    ed
}

pub(super) fn target_active_comparator_count(economy: &EconomyState, target_port: u16) -> usize {
    economy
        .comparators()
        .iter()
        .filter(|c| c.target_port == target_port)
        .count()
}

pub(super) fn max_comparators_on_any_port(circuit: &Circuit, economy: &EconomyState) -> usize {
    let mut counts = vec![0usize; usize::from(circuit.num_outputs())];
    for comp in economy.comparators() {
        let idx = usize::from(comp.target_port);
        if idx < counts.len() {
            counts[idx] += 1;
        }
    }
    counts.into_iter().max().unwrap_or(0)
}

pub(super) fn comparator_cone_set(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: Option<u16>,
) -> BTreeSet<NodeId> {
    let comps = economy.comparators();
    if comps.is_empty() {
        return BTreeSet::new();
    }
    let mut boundary_live = BTreeSet::new();
    let mut stack = Vec::new();
    for edge in circuit.edges() {
        if let SignalSink::BoundaryOut(_) = edge.dst
            && let SignalSource::NodeOut { node, .. } = edge.src
            && boundary_live.insert(node)
        {
            stack.push(node);
        }
    }
    while let Some(node) = stack.pop() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && boundary_live.insert(src)
            {
                stack.push(src);
            }
        }
    }
    let mut comp_nodes = BTreeSet::new();
    let mut c_stack: Vec<NodeId> = comps
        .iter()
        .filter(|c| target_port.is_none_or(|tp| c.target_port == tp))
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();
    for &n in &c_stack {
        comp_nodes.insert(n);
    }
    while let Some(node) = c_stack.pop() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && !boundary_live.contains(&src)
                && comp_nodes.insert(src)
            {
                c_stack.push(src);
            }
        }
    }
    comp_nodes
}

pub(super) fn target_cone_signature(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
) -> (Vec<(NodeId, Primitive)>, usize) {
    target_cone_signature_inner(circuit, economy, target_port, false)
}

pub(super) fn target_cone_signature_without_comparator_taps(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
) -> (Vec<(NodeId, Primitive)>, usize) {
    target_cone_signature_inner(circuit, economy, target_port, true)
}

pub(super) fn target_cone_signature_inner(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
    exclude_comparator_taps: bool,
) -> (Vec<(NodeId, Primitive)>, usize) {
    let pri = if exclude_comparator_taps {
        primary_cone_nodes_without_comparator_taps(circuit, economy, target_port)
    } else {
        primary_cone_nodes(circuit, economy, target_port)
    };
    let comp = comparator_cone_set(circuit, economy, Some(target_port));
    let mut nodes: Vec<(NodeId, Primitive)> = pri
        .union(&comp)
        .filter_map(|&id| circuit.nodes().get(id.index()).map(|&p| (id, p)))
        .collect();
    nodes.sort_by_key(|(id, _)| id.index());
    (nodes, target_active_comparator_count(economy, target_port))
}

pub(super) fn target_cone_all_mature(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
) -> bool {
    let pri = primary_cone_nodes(circuit, economy, target_port);
    let comp = comparator_cone_set(circuit, economy, Some(target_port));
    let econ_nodes = economy.nodes();
    pri.union(&comp).all(|id| {
        econ_nodes
            .get(id.index())
            .is_none_or(|n| n.juvenile_ticks == 0)
    })
}

pub(super) fn port_is_driven(circuit: &Circuit, port: u16) -> bool {
    circuit
        .edges()
        .iter()
        .any(|e| e.dst == SignalSink::BoundaryOut(port))
}

pub(super) fn dead_or_unregistered_nodes(
    circuit: &Circuit,
    economy: &EconomyState,
) -> BTreeSet<NodeId> {
    let comp_set = comparator_cone_set(circuit, economy, None);
    let mut live_boundary = BTreeSet::new();
    let mut stack = Vec::new();
    for edge in circuit.edges() {
        if let SignalSink::BoundaryOut(_) = edge.dst
            && let SignalSource::NodeOut { node, .. } = edge.src
            && live_boundary.insert(node)
        {
            stack.push(node);
        }
    }
    while let Some(node) = stack.pop() {
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && live_boundary.insert(src)
            {
                stack.push(src);
            }
        }
    }
    (0..circuit.node_count())
        .map(|i| NodeId(u32::try_from(i).expect("fits")))
        .filter(|n| !live_boundary.contains(n) && !comp_set.contains(n))
        .collect()
}

pub(super) fn target_primary_and_dead_counts(
    circuit: &Circuit,
    economy: &EconomyState,
    target_port: u16,
    split_code_tax: bool,
) -> (usize, usize, f64) {
    let pri = primary_cone_nodes(circuit, economy, target_port);
    let dead = dead_or_unregistered_nodes(circuit, economy);
    let keep: BTreeSet<NodeId> = pri.union(&dead).copied().collect();
    let to_remove: BTreeSet<NodeId> = (0..circuit.node_count())
        .map(|i| NodeId(u32::try_from(i).expect("fits")))
        .filter(|n| !keep.contains(n))
        .collect();
    let bits = if to_remove.is_empty() {
        circuit_code_bits_with_tax(circuit, 0, split_code_tax)
    } else {
        let mut stripped = circuit.clone();
        stripped.remove_nodes(&to_remove);
        circuit_code_bits_with_tax(&stripped, 0, split_code_tax)
    };
    (pri.len(), dead.len(), bits)
}

/// Paired structural-class Bayes oracle for `G3.2` noisy evaluation across `T1`, `T2`, and
/// `T2_MultiViewCoupled`.
#[derive(Clone)]
pub(super) struct M3BayesOracle {
    pub(super) width: Width,
    pub(super) channels: usize,
    pub(super) target_ch: usize,
    pub(super) mode: M3OracleMode,
    pub(super) history: Vec<VecDeque<u64>>,
}

#[derive(Clone, Copy)]
pub(super) enum M3OracleMode {
    AutonomousCleanTarget,
    CrossLinear {
        lag_0: usize,
        lag_1: usize,
        op: CrossLinearOp,
    },
    CrossNonlinear {
        lag_0: usize,
        lag_1: usize,
        op: CrossNonlinearOp,
    },
    MultiView {
        view_0: MultiViewTransform,
        view_1: MultiViewTransform,
        target: MultiViewTarget,
        tick: u64,
    },
}

impl M3BayesOracle {
    pub(super) fn from_task(task: &TaskSpec, gen_cfg: &GeneratorConfig, channels: usize) -> Self {
        let mode = if task.is_autonomous_t1 {
            M3OracleMode::AutonomousCleanTarget
        } else {
            match gen_cfg {
                GeneratorConfig::T2_CrossLinear {
                    lag_0, lag_1, op, ..
                } => M3OracleMode::CrossLinear {
                    lag_0: *lag_0,
                    lag_1: *lag_1,
                    op: *op,
                },
                GeneratorConfig::T2_CrossNonlinear {
                    lag_0, lag_1, op, ..
                } => M3OracleMode::CrossNonlinear {
                    lag_0: *lag_0,
                    lag_1: *lag_1,
                    op: *op,
                },
                GeneratorConfig::T2_MultiViewCoupled {
                    view_0,
                    view_1,
                    target,
                    ..
                } => M3OracleMode::MultiView {
                    view_0: view_0.normalized(task.width),
                    view_1: view_1.normalized(task.width),
                    target: *target,
                    tick: 0,
                },
                _ => M3OracleMode::AutonomousCleanTarget,
            }
        };
        Self {
            width: task.width,
            channels,
            target_ch: usize::from(task.target_port),
            mode,
            history: vec![VecDeque::with_capacity(64); channels],
        }
    }

    pub(super) fn recover_z_at_lag(
        &self,
        ch: usize,
        view: MultiViewTransform,
        z_lag: usize,
        tick: u64,
    ) -> u64 {
        let len = self.history[ch].len();
        let obs_lag = z_lag.saturating_sub(view.delay);
        if (tick as usize) < z_lag || obs_lag == 0 || obs_lag > len {
            return 0;
        }
        view.invert_z(self.width, self.history[ch][len - obs_lag])
    }

    pub(super) fn eval_multiview_target(
        &self,
        ch: usize,
        view: MultiViewTransform,
        target: MultiViewTarget,
        tick: u64,
    ) -> u64 {
        let pred = match target {
            MultiViewTarget::Affine { lag, mul_a, add_b } => {
                let z = self.recover_z_at_lag(ch, view, lag, tick);
                self.width.add(self.width.mul(mul_a, z), add_b)
            }
            MultiViewTarget::Eqz { lag, add_b } => {
                let z = self.recover_z_at_lag(ch, view, lag, tick);
                self.width.eqz(self.width.add(z, add_b))
            }
            MultiViewTarget::AddEqz { lag_a, lag_b }
            | MultiViewTarget::MulEqz { lag_a, lag_b }
            | MultiViewTarget::MulEqzPair { lag_a, lag_b } => {
                let za = self.recover_z_at_lag(ch, view, lag_a, tick);
                let zb = self.recover_z_at_lag(ch, view, lag_b, tick);
                match target {
                    MultiViewTarget::AddEqz { .. } => self.width.add(za, self.width.eqz(zb)),
                    MultiViewTarget::MulEqz { .. } => self.width.mul(za, self.width.eqz(zb)),
                    MultiViewTarget::MulEqzPair { .. } => {
                        self.width.mul(self.width.eqz(za), self.width.eqz(zb))
                    }
                    _ => unreachable!(),
                }
            }
        };
        self.width.normalize(pred)
    }

    pub(super) fn predict_target_views(&self, clean_frame: &[u64]) -> (u64, Option<u64>) {
        let hist_at = |ch: usize, lag: usize| -> u64 {
            let len = self.history[ch].len();
            if lag == 0 || lag > len {
                0
            } else {
                self.history[ch][len - lag]
            }
        };
        match &self.mode {
            M3OracleMode::AutonomousCleanTarget => (clean_frame[self.target_ch], None),
            M3OracleMode::CrossLinear { lag_0, lag_1, op } => {
                let x0 = hist_at(0, *lag_0);
                let x1 = hist_at(1, *lag_1);
                let pred = match op {
                    CrossLinearOp::Add => self.width.add(x0, x1),
                    CrossLinearOp::Sub => self.width.sub(x0, x1),
                };
                (pred, None)
            }
            M3OracleMode::CrossNonlinear { lag_0, lag_1, op } => {
                let x0 = hist_at(0, *lag_0);
                let x1 = hist_at(1, *lag_1);
                let pred = match op {
                    CrossNonlinearOp::Mul => self.width.mul(x0, x1),
                    CrossNonlinearOp::MulEqz => self.width.mul(x0, self.width.eqz(x1)),
                    CrossNonlinearOp::AddEqz => self.width.add(x0, self.width.eqz(x1)),
                    CrossNonlinearOp::MulEqzPair => {
                        self.width.mul(self.width.eqz(x0), self.width.eqz(x1))
                    }
                };
                (pred, None)
            }
            M3OracleMode::MultiView {
                view_0,
                view_1,
                target,
                tick,
            } => (
                self.eval_multiview_target(0, *view_0, *target, *tick),
                Some(self.eval_multiview_target(1, *view_1, *target, *tick)),
            ),
        }
    }

    pub(super) fn observe(&mut self, obs_frame: &[u64]) {
        for (ch, slot) in self.history.iter_mut().enumerate().take(self.channels) {
            slot.push_back(self.width.normalize(obs_frame[ch]));
            if slot.len() > 64 {
                slot.pop_front();
            }
        }
        if let M3OracleMode::MultiView { tick, .. } = &mut self.mode {
            *tick += 1;
        }
    }
}
