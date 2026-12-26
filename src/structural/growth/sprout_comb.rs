use super::*;

pub(super) enum SproutMotifOutcome {
    Accepted {
        circuit: Circuit,
        e_cand: usize,
        j_cand: f64,
        delta_flux: f64,
        is_1_op: bool,
        effective_juvenile_ticks: u32,
        palette_circuit: Option<PaletteCircuit>,
        macro_calls_added: u64,
    },
    BlockedMaxNodes,
    Rejected(CandidateRejectionReason),
    OutOfBudget,
    /// Refused by the counterexample exclusion gate.
    Excluded,
}

impl SproutMotifOutcome {
    /// Passes an accepted candidate through the counterexample exclusion gate (DR #69.6).
    pub(super) fn gated(self, editable: &EditableCircuit, audit: &mut GrowthEvalAudit) -> Self {
        let Self::Accepted { ref circuit, .. } = self else {
            return self;
        };
        match audit.admit(editable, circuit, None, None) {
            Admission::Admit => self,
            Admission::Exclude => Self::Excluded,
            Admission::Unpaid => Self::OutOfBudget,
        }
    }
}

#[derive(Clone, Copy)]
enum CombSourceSpec {
    BoundaryIn(usize),
    LagIn { channel: usize, tau: usize },
    LagYhat { tau: usize },
    LagRes { port: usize, tau_m1: usize },
}

impl CombSourceSpec {
    fn from_feature(
        sf: &SourceFeature,
        num_inputs: usize,
        out_port: u16,
        is_epoch_1: bool,
    ) -> Option<Self> {
        match sf {
            SourceFeature::BoundaryIn(c) if usize::from(*c) < num_inputs => {
                Some(Self::BoundaryIn(usize::from(*c)))
            }
            SourceFeature::LagIn { channel, tau } if usize::from(*channel) < num_inputs => {
                Some(Self::LagIn {
                    channel: usize::from(*channel),
                    tau: usize::from(*tau),
                })
            }
            SourceFeature::LagYhat { port, tau } if *port == out_port && !is_epoch_1 => {
                Some(Self::LagYhat {
                    tau: usize::from(*tau),
                })
            }
            SourceFeature::LagRes { port, tau }
                if *port == out_port && !is_epoch_1 && *tau >= 1 =>
            {
                Some(Self::LagRes {
                    port: usize::from(*port),
                    tau_m1: usize::from(*tau - 1),
                })
            }
            _ => None,
        }
    }

    const fn max_added_nodes(self) -> usize {
        match self {
            Self::BoundaryIn(_) => 1,
            Self::LagIn { tau, .. } | Self::LagYhat { tau } => tau + 1,
            Self::LagRes { tau_m1, .. } => tau_m1 + 5,
        }
    }

    const fn register_depth(self) -> usize {
        match self {
            Self::BoundaryIn(_) => 0,
            Self::LagIn { tau, .. } | Self::LagYhat { tau } => tau,
            Self::LagRes { tau_m1, .. } => tau_m1 + 1,
        }
    }

    #[inline(always)]
    fn eval_at(self, i: usize, width: Width, baseline: &BaselineReplayMetrics) -> u64 {
        let num_inputs = baseline.num_inputs;
        match self {
            Self::BoundaryIn(c) => baseline.norm_inputs[i * num_inputs + c],
            Self::LagIn { channel, tau } => {
                if i < tau {
                    0
                } else {
                    baseline.norm_inputs[(i - tau) * num_inputs + channel]
                }
            }
            Self::LagYhat { tau } => {
                if i < tau {
                    0
                } else {
                    baseline.out_pred_trace[i - tau]
                }
            }
            Self::LagRes { port, tau_m1 } => {
                if i < tau_m1 {
                    0
                } else {
                    let j = i - tau_m1;
                    let y_lag1 = if j == 0 {
                        0
                    } else {
                        baseline.out_pred_trace[j - 1]
                    };
                    width.sub(baseline.norm_inputs[j * num_inputs + port], y_lag1)
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum FastCombKind {
    ConstLoop(u64),
    Identity(CombSourceSpec),
    Eqz(CombSourceSpec),
    AddSelf(CombSourceSpec),
    AddConst(CombSourceSpec, u64),
    Affine(CombSourceSpec, u64, u64),
    EqzAddConst(CombSourceSpec, u64),
    NegAddConst(CombSourceSpec, u64),
    Neg(CombSourceSpec),
    ScaleEqz(CombSourceSpec, u64),
    AddPair(CombSourceSpec, CombSourceSpec),
    SubPair(CombSourceSpec, CombSourceSpec),
    MulPair(CombSourceSpec, CombSourceSpec),
    AddEqz(CombSourceSpec, CombSourceSpec),
    MulEqz(CombSourceSpec, CombSourceSpec),
    MulEqzPair(CombSourceSpec, CombSourceSpec),
}

impl FastCombKind {
    const fn register_depth(self) -> usize {
        match self {
            Self::ConstLoop(_) => 0,
            Self::Identity(s)
            | Self::Eqz(s)
            | Self::AddSelf(s)
            | Self::AddConst(s, _)
            | Self::Affine(s, _, _)
            | Self::EqzAddConst(s, _)
            | Self::NegAddConst(s, _)
            | Self::Neg(s)
            | Self::ScaleEqz(s, _) => s.register_depth(),
            Self::AddPair(s1, s2)
            | Self::SubPair(s1, s2)
            | Self::MulPair(s1, s2)
            | Self::AddEqz(s1, s2)
            | Self::MulEqz(s1, s2)
            | Self::MulEqzPair(s1, s2) => {
                let d1 = s1.register_depth();
                let d2 = s2.register_depth();
                if d1 > d2 { d1 } else { d2 }
            }
        }
    }
}

struct FastCombPlan {
    kind: FastCombKind,
    is_epoch_1: bool,
    min_added_nodes: usize,
}

enum FastCombPrep {
    BlockedMaxNodes,
    Plan(FastCombPlan),
    Fallback,
}

const fn comb_source_min_nodes(sf: &SourceFeature) -> usize {
    match sf {
        SourceFeature::BoundaryIn(_) | SourceFeature::NodeOut { .. } => 0,
        SourceFeature::LagIn { tau, .. } | SourceFeature::LagYhat { tau, .. } => *tau as usize,
        SourceFeature::LagRes { tau, .. } => (*tau as usize).saturating_add(1),
    }
}

fn macro_spec_min_nodes(spec: &MacroCallSpec, library: &AxiomLibrary) -> usize {
    let body_nodes = library
        .entries
        .get(spec.macro_id)
        .map_or(1, |e| e.expanded_node_count.max(e.def.body.node_count()));
    let binding_nodes: usize = spec.input_bindings.iter().map(comb_source_min_nodes).sum();
    body_nodes.saturating_add(binding_nodes)
}

fn comb_motif_min_added_nodes(
    width: Width,
    motif: &CandidateMotif,
    is_epoch_1: bool,
    library: &AxiomLibrary,
) -> usize {
    let stack = usize::from(!is_epoch_1);
    match motif {
        CandidateMotif::ConstLoop(_) => 2 + stack,
        CandidateMotif::Identity(u) => comb_source_min_nodes(u) + stack,
        CandidateMotif::Eqz(u) => comb_source_min_nodes(u) + 1 + stack,
        CandidateMotif::AddSelf(u) => comb_source_min_nodes(u) + 2 + stack,
        CandidateMotif::AddConst(u, _) | CandidateMotif::NegAddConst(u, _) => {
            comb_source_min_nodes(u) + 3 + stack
        }
        CandidateMotif::Affine(u, _, b) => {
            comb_source_min_nodes(u) + (if *b == 0 { 3 } else { 6 }) + stack
        }
        CandidateMotif::EqzAddConst(u, _) => comb_source_min_nodes(u) + 4 + stack,
        CandidateMotif::Neg(u) => comb_source_min_nodes(u) + if !is_epoch_1 { 1 } else { 3 },
        CandidateMotif::ScaleEqz(u, c) => {
            if !is_epoch_1 && *c == width.mask() {
                comb_source_min_nodes(u) + 2
            } else {
                comb_source_min_nodes(u) + 4 + stack
            }
        }
        CandidateMotif::AddPair(u1, u2)
        | CandidateMotif::SubPair(u1, u2)
        | CandidateMotif::MulPair(u1, u2) => {
            comb_source_min_nodes(u1) + comb_source_min_nodes(u2) + 1 + stack
        }
        CandidateMotif::AddEqz(u1, u2) | CandidateMotif::MulEqz(u1, u2) => {
            comb_source_min_nodes(u1) + comb_source_min_nodes(u2) + 2 + stack
        }
        CandidateMotif::MulEqzPair(u1, u2) => {
            comb_source_min_nodes(u1) + comb_source_min_nodes(u2) + 3 + stack
        }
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
            macro_spec_min_nodes(&spec, library) + stack
        }
        CandidateMotif::MacroEqz(spec) => macro_spec_min_nodes(spec, library) + 1 + stack,
        CandidateMotif::MacroBinOpFeature {
            call,
            feature,
            eqz_call,
            ..
        } => {
            macro_spec_min_nodes(call, library)
                + usize::from(*eqz_call)
                + comb_source_min_nodes(feature)
                + 1
                + stack
        }
        CandidateMotif::MacroComposeSequential {
            outer_macro_id,
            inner,
            other_bindings,
            ..
        } => {
            let outer_nodes = library
                .entries
                .get(*outer_macro_id)
                .map_or(1, |e| e.expanded_node_count.max(e.def.body.node_count()));
            let other_nodes: usize = other_bindings.iter().map(comb_source_min_nodes).sum();
            outer_nodes + macro_spec_min_nodes(inner, library) + other_nodes + stack
        }
        CandidateMotif::MacroBinOpPair { lhs, rhs, .. } => {
            macro_spec_min_nodes(lhs, library) + macro_spec_min_nodes(rhs, library) + 1 + stack
        }
    }
}

impl FastCombPlan {
    fn prepare(
        circuit: &Circuit,
        motif: &CandidateMotif,
        baseline: &BaselineReplayMetrics,
        out_port: u16,
        is_epoch_1: bool,
        max_nodes: usize,
        library: &AxiomLibrary,
    ) -> FastCombPrep {
        let width = circuit.output_width(out_port);
        let base_nodes = circuit.nodes().len();
        let min_added = comb_motif_min_added_nodes(width, motif, is_epoch_1, library);
        if base_nodes.saturating_add(min_added) > max_nodes {
            return FastCombPrep::BlockedMaxNodes;
        }
        if !baseline.can_fast_comb || motif.is_macro_motif() || circuit.is_heterogeneous() {
            return FastCombPrep::Fallback;
        }
        let n_in = baseline.num_inputs;
        let src = |sf: &SourceFeature| CombSourceSpec::from_feature(sf, n_in, out_port, is_epoch_1);
        let stack_max = if is_epoch_1 { 2 } else { 3 };
        let Some((kind, max_added)) = (match motif {
            CandidateMotif::ConstLoop(c) => {
                Some((FastCombKind::ConstLoop(width.normalize(*c)), 2 + stack_max))
            }
            CandidateMotif::Identity(u) => src(u).map(|s| {
                let extra = if is_epoch_1 { 2 } else { 3 };
                (FastCombKind::Identity(s), s.max_added_nodes() + extra)
            }),
            CandidateMotif::Eqz(u) => {
                src(u).map(|s| (FastCombKind::Eqz(s), s.max_added_nodes() + 2 + stack_max))
            }
            CandidateMotif::AddSelf(u) => src(u).map(|s| {
                (
                    FastCombKind::AddSelf(s),
                    s.max_added_nodes() + 3 + stack_max,
                )
            }),
            CandidateMotif::AddConst(u, c) => src(u).map(|s| {
                (
                    FastCombKind::AddConst(s, width.normalize(*c)),
                    s.max_added_nodes() + 4 + stack_max,
                )
            }),
            CandidateMotif::Affine(u, a, b) => src(u).map(|s| {
                let norm_b = width.normalize(*b);
                let extra = if norm_b == 0 { 4 } else { 7 };
                (
                    FastCombKind::Affine(s, width.normalize(*a), norm_b),
                    s.max_added_nodes() + extra + stack_max,
                )
            }),
            CandidateMotif::EqzAddConst(u, c) => src(u).map(|s| {
                (
                    FastCombKind::EqzAddConst(s, width.normalize(*c)),
                    s.max_added_nodes() + 5 + stack_max,
                )
            }),
            CandidateMotif::NegAddConst(u, c) => src(u).map(|s| {
                (
                    FastCombKind::NegAddConst(s, width.normalize(*c)),
                    s.max_added_nodes() + 4 + stack_max,
                )
            }),
            CandidateMotif::Neg(u) => {
                src(u).map(|s| (FastCombKind::Neg(s), s.max_added_nodes() + 4 + stack_max))
            }
            CandidateMotif::ScaleEqz(u, c) => src(u).map(|s| {
                (
                    FastCombKind::ScaleEqz(s, width.normalize(*c)),
                    s.max_added_nodes() + 5 + stack_max,
                )
            }),
            CandidateMotif::AddPair(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::AddPair(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 3 + stack_max,
                )
            }),
            CandidateMotif::SubPair(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::SubPair(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 3 + stack_max,
                )
            }),
            CandidateMotif::MulPair(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::MulPair(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 3 + stack_max,
                )
            }),
            CandidateMotif::AddEqz(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::AddEqz(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 4 + stack_max,
                )
            }),
            CandidateMotif::MulEqz(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::MulEqz(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 4 + stack_max,
                )
            }),
            CandidateMotif::MulEqzPair(u1, u2) => src(u1).zip(src(u2)).map(|(s1, s2)| {
                (
                    FastCombKind::MulEqzPair(s1, s2),
                    s1.max_added_nodes() + s2.max_added_nodes() + 5 + stack_max,
                )
            }),
            CandidateMotif::MacroCall { .. }
            | CandidateMotif::MacroEqz(_)
            | CandidateMotif::MacroBinOpFeature { .. }
            | CandidateMotif::MacroComposeSequential { .. }
            | CandidateMotif::MacroBinOpPair { .. } => None,
        }) else {
            return FastCombPrep::Fallback;
        };
        let _ = min_added;
        if base_nodes.saturating_add(max_added) > max_nodes {
            return FastCombPrep::Fallback;
        }
        if baseline.start_idx > 0 && kind.register_depth() > baseline.eval_offset {
            return FastCombPrep::Fallback;
        }
        FastCombPrep::Plan(Self {
            kind,
            is_epoch_1,
            min_added_nodes: min_added,
        })
    }

    fn exceeds_error_upper_audited(
        &self,
        baseline: &BaselineReplayMetrics,
        width: Width,
        e_cand_upper: isize,
        audit: &mut GrowthEvalAudit,
    ) -> Result<bool, ()> {
        let mut e_cand = 0usize;
        let per_step_evals = self.min_added_nodes.max(1) as u64;
        for i in baseline.eval_offset..baseline.w_replay {
            if !audit.try_reserve_replay(per_step_evals) {
                return Err(());
            }
            let p_cand = match self.kind {
                FastCombKind::ConstLoop(c) => {
                    if self.is_epoch_1 {
                        c
                    } else {
                        width.add(baseline.out_pred_trace[i], c)
                    }
                }
                FastCombKind::Identity(u) => {
                    let v = u.eval_at(i, width, baseline);
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::Eqz(u) => {
                    let v = width.eqz(u.eval_at(i, width, baseline));
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::AddSelf(u) => {
                    let uv = u.eval_at(i, width, baseline);
                    let v = width.add(uv, uv);
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::AddConst(u, c) => {
                    let v = width.add(u.eval_at(i, width, baseline), c);
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::Affine(u, a, b) => {
                    let v = width.add(width.mul(a, u.eval_at(i, width, baseline)), b);
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::EqzAddConst(u, c) => {
                    let v = width.eqz(width.add(u.eval_at(i, width, baseline), c));
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::NegAddConst(u, c) => {
                    let v = width.sub(c, u.eval_at(i, width, baseline));
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::Neg(u) => {
                    let uv = u.eval_at(i, width, baseline);
                    if self.is_epoch_1 {
                        width.sub(0, uv)
                    } else {
                        width.sub(baseline.out_pred_trace[i], uv)
                    }
                }
                FastCombKind::ScaleEqz(u, c) => {
                    let eq = width.eqz(u.eval_at(i, width, baseline));
                    if self.is_epoch_1 {
                        width.mul(eq, c)
                    } else {
                        width.add(baseline.out_pred_trace[i], width.mul(eq, c))
                    }
                }
                FastCombKind::AddPair(u1, u2) => {
                    let v = width.add(
                        u1.eval_at(i, width, baseline),
                        u2.eval_at(i, width, baseline),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::SubPair(u1, u2) => {
                    let v = width.sub(
                        u1.eval_at(i, width, baseline),
                        u2.eval_at(i, width, baseline),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::MulPair(u1, u2) => {
                    let v = width.mul(
                        u1.eval_at(i, width, baseline),
                        u2.eval_at(i, width, baseline),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::AddEqz(u1, u2) => {
                    let v = width.add(
                        u1.eval_at(i, width, baseline),
                        width.eqz(u2.eval_at(i, width, baseline)),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::MulEqz(u1, u2) => {
                    let v = width.mul(
                        u1.eval_at(i, width, baseline),
                        width.eqz(u2.eval_at(i, width, baseline)),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
                FastCombKind::MulEqzPair(u1, u2) => {
                    let v = width.mul(
                        width.eqz(u1.eval_at(i, width, baseline)),
                        width.eqz(u2.eval_at(i, width, baseline)),
                    );
                    if self.is_epoch_1 {
                        v
                    } else {
                        width.add(baseline.out_pred_trace[i], v)
                    }
                }
            };
            if p_cand != baseline.out_truth_trace[i] {
                e_cand += 1;
                if (e_cand as isize) > e_cand_upper {
                    return Ok(true);
                }
            }
        }
        Ok((e_cand as isize) > e_cand_upper)
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_stage2_debt_amortization_and_survival_with_palette(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    staged_pc: Option<&PaletteCircuit>,
    l_curr: f64,
    l_cand: f64,
    baseline: &BaselineReplayMetrics,
    out_port: u16,
    d_cone: usize,
    base_eff_juv: u32,
    telemetry: Option<&mut SproutTelemetry>,
    audit: &mut GrowthEvalAudit,
) -> Option<u32> {
    let old_n = editable.circuit().node_count();
    let old_to_new: Vec<Option<NodeId>> = (0..old_n).map(|i| Some(NodeId(i as u32))).collect();
    let mut sim_template = editable.clone();
    if let Some(pc) = staged_pc {
        sim_template
            .splice_macro_call_motif(pc.clone(), &old_to_new, None, editable.current_tick())
            .ok()?;
    } else {
        sim_template
            .recompile_preserving_state(staged.clone(), &old_to_new)
            .ok()?;
    }
    let mut sim_ledger = MarginalDebtLedger {
        last_committed_code_bits: l_curr,
        ..MarginalDebtLedger::default()
    };
    sim_ledger.on_sprout_with_code_bits(
        sim_template.circuit(),
        economy_config.split_code_tax,
        &old_to_new,
        l_curr,
        l_cand,
    );
    sim_template.equalise_call_debts(&mut sim_ledger);
    sim_template
        .economy_mut()
        .assign_sprout_debts(&sim_ledger.node_debts);

    let num_outputs = usize::from(staged_compiled.num_outputs());
    for q in 0..num_outputs {
        if port_cone_changed(
            editable.circuit(),
            sim_template.circuit(),
            &old_to_new,
            q as u16,
        ) {
            sim_template
                .economy_mut()
                .port_scorer_mut(q)
                .reset_predictor_counts();
        }
    }

    let node_count = sim_template.circuit().node_count();
    let is_survivor: Vec<bool> = (0..node_count).map(|idx| idx < old_n).collect();
    let targets = sim_template.comparator_targets();
    let zeros_maint = vec![0.0; node_count];
    let mut predictions = vec![0u64; num_outputs];
    let seed_bank = SeedBank::new(0);
    let sample_count = growth_config.sensitivity_sample_count;
    let w_obs = obs_window.len();
    let replay_start = baseline.start_idx;
    let eval_start = baseline.eval_start_idx;

    let seed_stage2_regs = |sim_mut: &mut EditableCircuit, align_idx: usize| {
        let fresh = ScalarState::new(staged_compiled);
        let mut staged_regs = fresh.registers().to_vec();
        if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(align_idx)
            && snap_epoch == editable.structure_epoch()
        {
            let reg_map = register_mapping(
                editable.circuit(),
                staged,
                editable.compiled(),
                staged_compiled,
                &old_to_new,
            );
            for (old_r, new_r) in reg_map.iter().enumerate() {
                if let Some(nr) = new_r
                    && old_r < snap_regs.len()
                    && *nr < staged_regs.len()
                {
                    staged_regs[*nr] = snap_regs[old_r];
                }
            }
        }
        let _ = sim_mut.set_registers(&staged_regs);
    };

    let mut r_sim = sim_template.clone();
    for (idx, &surv) in is_survivor.iter().enumerate() {
        if !surv && let Some(node_econ) = r_sim.economy_mut().node_mut(idx) {
            node_econ.juvenile_ticks = (w_obs as u32).saturating_add(1);
        }
    }
    seed_stage2_regs(&mut r_sim, replay_start);
    let mut pos_credit_sums = vec![0.0; node_count];
    let mut z_tot_sum = 0.0f64;
    let mut eval_ticks = 0usize;
    for idx in replay_start..w_obs {
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        let truth = &obs_window.frames()[idx];
        let score_tick = idx >= eval_start;
        let compute_ancestry = d_cone > 0 || score_tick;
        let (node_credit, _, z_sink) = replay_causal_tick(
            &mut r_sim,
            input,
            truth,
            &mut predictions,
            &zeros_maint,
            &targets,
            sample_count,
            economy_config,
            seed_bank,
            idx as u64,
            score_tick,
            compute_ancestry,
            None,
            Some(usize::from(out_port)),
            audit,
        )?;
        if score_tick {
            for (v, &c) in node_credit.iter().enumerate() {
                pos_credit_sums[v] += c.max(0.0);
            }
            z_tot_sum += z_sink.unwrap_or(0.0);
            eval_ticks += 1;
        }
    }
    let z_tot = if eval_ticks > 0 {
        (z_tot_sum / eval_ticks as f64).max(1.0)
    } else {
        1.0
    };

    let t_juv = compute_debt_amortization_juvenile_ticks(
        &is_survivor,
        &sim_ledger.node_debts,
        &pos_credit_sums,
        eval_ticks,
        d_cone,
        base_eff_juv,
        z_tot,
        staged.output_width(out_port),
        economy_config,
        growth_config,
        telemetry,
    )?;

    let mut grad_sim = sim_template;
    let sim_circuit = grad_sim.circuit().clone();
    assign_stage3_juvenile_ticks(
        &sim_circuit,
        grad_sim.economy_mut(),
        &is_survivor,
        t_juv,
        economy_config,
        growth_config,
    );
    seed_stage2_regs(&mut grad_sim, replay_start);

    let j_ticks = t_juv as usize;
    let w_span = w_obs.saturating_sub(replay_start).max(1);
    let reactive_warmup = d_cone.min(w_span / 2);
    let settled_chunk = w_span.saturating_sub(reactive_warmup).max(1);
    let sim_node_count = sim_circuit.node_count() as u64;
    for step_idx in 0..j_ticks {
        let frame_idx = if step_idx < w_span {
            replay_start + step_idx
        } else {
            let offset = (step_idx - w_span) % settled_chunk;
            if offset == 0 {
                seed_stage2_regs(&mut grad_sim, replay_start);
                let _eval_clock = crate::structural::phase_clock::enter_node_eval();
                for w in 0..reactive_warmup {
                    let w_idx = replay_start + w;
                    let w_in = if w_idx == 0 {
                        obs_window.prior_frame()
                    } else {
                        &obs_window.frames()[w_idx - 1]
                    };
                    if !audit.try_reserve_replay(sim_node_count) {
                        return None;
                    }
                    grad_sim.step(w_in, &mut predictions).ok()?;
                }
            }
            replay_start + reactive_warmup + offset
        };
        let input = if frame_idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[frame_idx - 1]
        };
        let truth = &obs_window.frames()[frame_idx];
        replay_causal_tick(
            &mut grad_sim,
            input,
            truth,
            &mut predictions,
            &zeros_maint,
            &targets,
            sample_count,
            economy_config,
            seed_bank,
            step_idx as u64,
            true,
            true,
            None,
            None,
            audit,
        )?;
    }

    let survived = is_survivor
        .iter()
        .enumerate()
        .filter(|&(_, &surv)| !surv)
        .all(|(idx, _)| grad_sim.economy().nodes()[idx].energy > sim_ledger.node_debts[idx]);
    survived.then_some(t_juv)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_sprout_motif(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    motif: &CandidateMotif,
    is_epoch_1: bool,
    allow_epoch1_1op_bypass: bool,
    baseline: &BaselineReplayMetrics,
    budget: Option<&mut TickBudget>,
    mut telemetry: Option<&mut SproutTelemetry>,
    audit: &mut GrowthEvalAudit,
) -> SproutMotifOutcome {
    let is_macro = motif.is_macro_motif();
    if is_macro && (!growth_config.palette_transfer_enabled || editable.axiom_library().is_empty())
    {
        return SproutMotifOutcome::Rejected(CandidateRejectionReason::TransferUnavailable);
    }
    if is_macro && let Some(tel) = telemetry.as_deref_mut() {
        tel.macro_sprout_attempts = tel.macro_sprout_attempts.saturating_add(1);
    }
    let evals_before = audit.candidate_replay_node_evals;
    let outcome = evaluate_sprout_motif_inner(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        motif,
        is_epoch_1,
        allow_epoch1_1op_bypass,
        baseline,
        budget,
        telemetry.as_deref_mut(),
        audit,
    );
    if is_macro && let Some(tel) = telemetry {
        let delta_evals = audit
            .candidate_replay_node_evals
            .saturating_sub(evals_before);
        tel.macro_candidate_evals = tel.macro_candidate_evals.saturating_add(delta_evals);
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn evaluate_sprout_motif_inner(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    motif: &CandidateMotif,
    is_epoch_1: bool,
    allow_epoch1_1op_bypass: bool,
    baseline: &BaselineReplayMetrics,
    mut budget: Option<&mut TickBudget>,
    mut telemetry: Option<&mut SproutTelemetry>,
    audit: &mut GrowthEvalAudit,
) -> SproutMotifOutcome {
    let w_diag = baseline.w_diag.max(1);
    let width = editable.circuit().output_width(out_port);
    let max_nodes = effective_max_nodes(editable.circuit().num_inputs(), growth_config);
    let is_epoch1_non_const = is_epoch_1 && !matches!(motif, CandidateMotif::ConstLoop(_));
    let is_binary_eqz_scaffold = is_epoch1_non_const
        && width == Width::BITS_1
        && matches!(motif, CandidateMotif::Eqz(SourceFeature::BoundaryIn(c)) if *c == out_port);
    let e_cand_upper: isize = {
        let base = max_admissible_alt_errors(width, w_diag, baseline.e_curr, growth_config);
        if is_epoch1_non_const {
            let const_lim = if is_binary_eqz_scaffold {
                baseline.e_const_mode.saturating_add(1) as isize
            } else {
                max_admissible_alt_errors(width, w_diag, baseline.e_const_mode, growth_config)
            };
            base.min(const_lim)
        } else {
            base
        }
    };

    let mut budget_consumed = false;
    match FastCombPlan::prepare(
        editable.circuit(),
        motif,
        baseline,
        out_port,
        is_epoch_1,
        max_nodes,
        editable.axiom_library(),
    ) {
        FastCombPrep::BlockedMaxNodes => return SproutMotifOutcome::BlockedMaxNodes,
        FastCombPrep::Plan(plan) => {
            if let Some(b) = budget.as_deref_mut()
                && !b.try_consume(baseline.w_replay as u64)
            {
                if let Some(tel) = telemetry {
                    tel.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
                }
                return SproutMotifOutcome::OutOfBudget;
            }
            budget_consumed = true;
            match plan.exceeds_error_upper_audited(baseline, width, e_cand_upper, audit) {
                Ok(true) => {
                    return SproutMotifOutcome::Rejected(CandidateRejectionReason::PredictionError);
                }
                Ok(false) => {}
                Err(()) => {
                    if let Some(tel) = telemetry {
                        tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                    }
                    return SproutMotifOutcome::OutOfBudget;
                }
            }
        }
        FastCombPrep::Fallback => {}
    }

    let (staged_pc, staged, macro_calls_added) = if motif.is_macro_motif() {
        let Some((pc, expanded, _, calls_added)) =
            materialize_macro_candidate_palette(editable, motif, out_port)
        else {
            return SproutMotifOutcome::Rejected(CandidateRejectionReason::MacroBindingUnavailable);
        };
        (Some(pc), expanded, calls_added)
    } else {
        let mut s = editable.circuit().clone();
        materialize_candidate(&mut s, motif, out_port);
        (None, s, 0)
    };
    if staged.nodes().len() > max_nodes {
        return SproutMotifOutcome::BlockedMaxNodes;
    }
    if !baseline.comp_cone_edges.is_empty()
        && baseline
            .comp_cone_edges
            .iter()
            .any(|edge| !staged.edges().contains(edge))
    {
        return SproutMotifOutcome::Rejected(CandidateRejectionReason::ConeInvariant);
    }
    let start_snap = obs_window
        .state_snapshot_at(baseline.start_idx)
        .filter(|&(snap_epoch, _)| snap_epoch == editable.structure_epoch());
    let priming_plan = if start_snap.is_some() {
        match plan_non_surviving_register_priming(
            &staged,
            &baseline.survivor_map,
            None,
            obs_window,
            editable.structure_epoch(),
            baseline.start_idx,
            baseline.eval_start_idx,
        ) {
            PrimingPlanOutcome::NotNeeded => None,
            PrimingPlanOutcome::Ready(plan) => Some(plan),
            PrimingPlanOutcome::Unavailable => {
                if let Some(tel) = telemetry {
                    tel.candidate_undecidable += 1;
                }
                return SproutMotifOutcome::Rejected(CandidateRejectionReason::PrimingUnavailable);
            }
        }
    } else {
        None
    };
    let prime_steps = priming_plan.as_ref().map_or(0, |p| p.prime_steps);
    let prime_eval_cost = (prime_steps as u64).saturating_mul(staged.node_count() as u64);
    if !audit.can_afford(prime_eval_cost) {
        audit.budget_cap_hit = true;
        if let Some(tel) = telemetry {
            tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        }
        return SproutMotifOutcome::OutOfBudget;
    }
    let replay_ticks = if budget_consumed {
        0
    } else {
        baseline.w_replay
    };
    let needed_ticks = (replay_ticks + prime_steps) as u64;
    if needed_ticks > 0
        && let Some(b) = budget
        && !b.try_consume(needed_ticks)
    {
        if let Some(tel) = telemetry {
            tel.record_budget_exhausted(BudgetExhaustionSource::ReplayBudget);
        }
        return SproutMotifOutcome::OutOfBudget;
    }
    let Ok(staged_compiled) = staged.compile() else {
        return SproutMotifOutcome::Rejected(CandidateRejectionReason::CandidateCompilation);
    };

    let mut state = ScalarState::new(&staged_compiled);
    if let Some((_, snap_regs)) = start_snap {
        let reg_map = register_mapping(
            editable.circuit(),
            &staged,
            editable.compiled(),
            &staged_compiled,
            &baseline.survivor_map,
        );
        let mut staged_regs = state.registers().to_vec();
        map_snapshot_regs_into(&reg_map, snap_regs, &mut staged_regs);
        if let Some(ref plan) = priming_plan {
            let structure_epoch = editable.structure_epoch();
            if !prime_non_surviving_registers_with_plan(
                plan,
                &staged,
                &staged_compiled,
                &reg_map,
                None,
                obs_window,
                baseline.start_idx,
                &mut staged_regs,
                audit,
                |prime_idx, shadow| {
                    if let Some((prime_epoch, prime_snap_regs)) =
                        obs_window.state_snapshot_at(prime_idx)
                        && prime_epoch == structure_epoch
                    {
                        let mut shadow_regs = shadow.registers().to_vec();
                        map_snapshot_regs_into(&reg_map, prime_snap_regs, &mut shadow_regs);
                        let _ = shadow.set_registers(&staged_compiled, &shadow_regs);
                    }
                    true
                },
            ) {
                if audit.budget_cap_hit
                    && let Some(tel) = telemetry
                {
                    tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                }
                return if audit.budget_cap_hit {
                    SproutMotifOutcome::OutOfBudget
                } else {
                    SproutMotifOutcome::Rejected(CandidateRejectionReason::PrimingUnavailable)
                };
            }
        }
        let _ = state.set_registers(&staged_compiled, &staged_regs);
    }
    let num_outputs = usize::from(staged_compiled.num_outputs());
    let mut pred_stack = [0u64; 16];
    let mut pred_heap = Vec::new();
    let pred: &mut [u64] = if num_outputs <= pred_stack.len() {
        &mut pred_stack[..num_outputs]
    } else {
        pred_heap.resize(num_outputs, 0);
        &mut pred_heap
    };

    let mut e_port_stack = [0usize; 16];
    let mut e_port_heap = Vec::new();
    let e_cand_by_port: &mut [usize] = if num_outputs <= e_port_stack.len() {
        &mut e_port_stack[..num_outputs]
    } else {
        e_port_heap.resize(num_outputs, 0);
        &mut e_port_heap
    };

    let mut trace_stack = [0u64; 256];
    let mut trace_heap = Vec::new();
    let p_cand_trace: &mut [u64] = if baseline.w_replay <= trace_stack.len() {
        &mut trace_stack[..baseline.w_replay]
    } else {
        trace_heap.resize(baseline.w_replay, 0);
        &mut trace_heap
    };

    let out_idx = usize::from(out_port);
    let mut e_cand = 0usize;
    let comparators = editable.economy().comparators();
    let mut e_comp_cand = if comparators.is_empty() {
        Vec::new()
    } else {
        vec![0usize; comparators.len()]
    };

    let staged_nodes = staged.node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for (i, trace_slot) in p_cand_trace.iter_mut().enumerate() {
        let idx = baseline.start_idx + i;
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        let truth = &obs_window.frames()[idx];
        if !audit.try_reserve_replay(staged_nodes) {
            if let Some(tel) = telemetry {
                tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
            }
            return SproutMotifOutcome::OutOfBudget;
        }
        if state.step(&staged_compiled, input, pred).is_err() {
            return SproutMotifOutcome::Rejected(CandidateRejectionReason::CandidateExecution);
        }
        let p_cand = pred[out_idx];
        *trace_slot = p_cand;
        if idx >= baseline.eval_start_idx {
            for (q, e_port) in e_cand_by_port.iter_mut().enumerate() {
                let port_w = staged.output_width(q as u16);
                if q < truth.len() && port_w.normalize(pred[q]) != port_w.normalize(truth[q]) {
                    *e_port += 1;
                    if q != out_idx
                        && baseline.driven_ports.get(q).copied().unwrap_or(false)
                        && *e_port > baseline.e_curr_by_port[q]
                    {
                        return SproutMotifOutcome::Rejected(
                            CandidateRejectionReason::OtherPortRegression,
                        );
                    }
                }
            }
            if !comparators.is_empty() {
                let wires = state.wire_values();
                for (m, comp) in comparators.iter().enumerate() {
                    let sub_in = &staged_compiled.node_input_wires()[comp.sub_node.index()];
                    let comp_w = staged.output_width(comp.target_port);
                    if sub_in.len() >= 2
                        && comp_w.normalize(wires[sub_in[0]]) != comp_w.normalize(wires[sub_in[1]])
                    {
                        e_comp_cand[m] += 1;
                        if e_comp_cand[m] > baseline.e_comp_curr[m] {
                            return SproutMotifOutcome::Rejected(
                                CandidateRejectionReason::ComparatorRegression,
                            );
                        }
                    }
                }
            }
            if width.normalize(p_cand) != width.normalize(truth[out_idx]) {
                e_cand += 1;
            }
            if (e_cand as isize) > e_cand_upper {
                return SproutMotifOutcome::Rejected(CandidateRejectionReason::PredictionError);
            }
        }
    }
    drop(replay_clock);

    let out_w = staged.output_width(out_port);
    let mut scorer = PointForecastScorer::new(out_w, economy_config.null_model);
    let mut flux_cand = 0.0;
    let mut pos_flux_cand = 0.0;
    for (i, &p_cand) in p_cand_trace.iter().enumerate() {
        let idx = baseline.start_idx + i;
        let p_truth = obs_window.frames()[idx][out_idx];
        let reward = score_with_reward_mode(
            &mut scorer,
            economy_config.reward_mode,
            out_w,
            p_cand,
            p_truth,
        );
        if idx >= baseline.eval_start_idx {
            flux_cand += reward;
            pos_flux_cand += reward.max(0.0);
        }
    }

    let delta_flux = flux_cand - baseline.flux_curr;
    let palette_active =
        growth_config.palette_transfer_enabled && !editable.axiom_library().is_empty();
    let l_curr = if palette_active {
        editable.active_code_bits_with_tax(economy_config.split_code_tax)
    } else {
        baseline.l_curr
    };
    let l_cand = if palette_active {
        staged_code_bits_over_palette(
            editable,
            &staged,
            staged_pc.as_ref(),
            &baseline.survivor_map,
            economy_config.split_code_tax,
        )
    } else {
        circuit_code_bits_with_tax(&staged, 0, economy_config.split_code_tax)
    };
    let delta_l_sprout = (l_cand - l_curr).max(0.0);
    let is_1_op = is_epoch_1
        && matches!(
            motif,
            CandidateMotif::Identity(SourceFeature::BoundaryIn(c))
                | CandidateMotif::Eqz(SourceFeature::BoundaryIn(c))
                if *c == out_port
        );

    let d_cone = port_cone_register_depth(&staged, out_port);
    let eff_juv_base = effective_juvenile_ticks(d_cone, economy_config, growth_config);
    let old_n = editable.circuit().node_count();
    let new_nodes = staged.node_count().saturating_sub(old_n);

    if economy_config.juvenile_ticks > 0 && delta_l_sprout > 0.0 {
        let endowment = (new_nodes.max(1) as f64) * economy_config.initial_energy;
        let scaled_flux = (f64::from(eff_juv_base) / w_diag as f64) * pos_flux_cand;
        let projected_survival = endowment + scaled_flux;
        let horizon_limit = obs_window
            .capacity()
            .max(observation_horizon_for_width(
                out_w,
                economy_config,
                growth_config,
            ))
            .max((eff_juv_base as usize).saturating_add(2 * w_diag));
        if projected_survival <= delta_l_sprout {
            let delta_i_hat = pos_flux_cand / (w_diag as f64);
            if delta_i_hat > 0.0 {
                let w_star = delta_l_sprout / delta_i_hat;
                if w_star > (horizon_limit as f64)
                    && let Some(tel) = telemetry.as_deref_mut()
                {
                    tel.candidate_undecidable += 1;
                }
            }
            return SproutMotifOutcome::Rejected(CandidateRejectionReason::DebtAmortization);
        }
    }

    let allow_eqz_scaffold_zero_flux = is_1_op
        && allow_epoch1_1op_bypass
        && out_w == Width::BITS_1
        && matches!(motif, CandidateMotif::Eqz(SourceFeature::BoundaryIn(c)) if *c == out_port)
        && pos_flux_cand > delta_l_sprout;
    if delta_flux <= 0.0 && !allow_eqz_scaffold_zero_flux {
        return SproutMotifOutcome::Rejected(CandidateRejectionReason::NonPositiveFlux);
    }

    let num_channels = editable.circuit().num_inputs();
    let facts_cand = facts_code_bits(out_w, w_diag as u64, e_cand as u64);
    let rank_scale = sprout_rank_scale(num_channels, w_diag, economy_config);
    let j_cand = l_cand + rank_scale * facts_cand;

    let epoch1_scaffold_bypass = is_epoch_1
        && !motif_is_cross_channel(motif, out_port)
        && (num_channels == 1 || (is_1_op && allow_epoch1_1op_bypass));
    if !epoch1_scaffold_bypass && e_cand > 0 {
        let amort_scale = if economy_config.juvenile_ticks > 0
            && (num_channels > 1 || d_cone > usize::from(growth_config.max_reactive_lag))
        {
            (f64::from(economy_config.juvenile_ticks) / (w_diag as f64)).max(1.0)
        } else {
            1.0
        };
        let j_mat_cand = l_cand + amort_scale * facts_cand;
        let j_mat_curr = l_curr + amort_scale * baseline.facts_curr;
        if j_mat_cand >= j_mat_curr {
            return SproutMotifOutcome::Rejected(CandidateRejectionReason::MdlNotImproved);
        }
    }

    let effective_juvenile_ticks = if economy_config.juvenile_ticks > 0 && new_nodes > 0 {
        let amortized = if palette_active {
            verify_stage2_debt_amortization_and_survival_with_palette(
                editable,
                obs_window,
                growth_config,
                economy_config,
                &staged,
                &staged_compiled,
                staged_pc.as_ref(),
                l_curr,
                l_cand,
                baseline,
                out_port,
                d_cone,
                eff_juv_base,
                telemetry.as_deref_mut(),
                audit,
            )
        } else {
            verify_stage2_debt_amortization_and_survival(
                editable,
                obs_window,
                growth_config,
                economy_config,
                &staged,
                &staged_compiled,
                baseline,
                out_port,
                d_cone,
                eff_juv_base,
                telemetry.as_deref_mut(),
                audit,
            )
        };
        let Some(t_juv) = amortized else {
            if audit.budget_cap_hit {
                if let Some(tel) = telemetry {
                    tel.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                }
                return SproutMotifOutcome::OutOfBudget;
            }
            return SproutMotifOutcome::Rejected(CandidateRejectionReason::Survival);
        };
        t_juv
    } else {
        eff_juv_base
    };

    SproutMotifOutcome::Accepted {
        circuit: staged,
        e_cand,
        j_cand,
        delta_flux,
        is_1_op,
        effective_juvenile_ticks,
        palette_circuit: staged_pc,
        macro_calls_added,
    }
}
