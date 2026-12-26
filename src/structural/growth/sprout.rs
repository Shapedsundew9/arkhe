use super::*;

/// Evaluates candidates from $\mathcal{K}(u_1, u_2)$ on `obs_window` and returns the best staged circuit if admissible (§4.3).
#[allow(clippy::too_many_arguments)]
pub fn propose_sprout(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
) -> Result<Option<Circuit>, GrowthError> {
    propose_sprout_with_telemetry(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        growth_config.max_reactive_lag,
        &mut SproutTelemetry::default(),
    )
}

fn for_each_u1_deeper_motif(
    u1: &SourceFeature,
    width: Width,
    mut f: impl FnMut(CandidateMotif) -> bool,
) -> bool {
    if f(CandidateMotif::Identity(u1.clone())) || f(CandidateMotif::Eqz(u1.clone())) {
        return true;
    }
    if width.bits() > 1 && f(CandidateMotif::AddSelf(u1.clone())) {
        return true;
    }
    let max_c = width.mask().min(SMALL_CONST_CANDIDATE_CAP);
    for k in 1..=max_c {
        if f(CandidateMotif::AddConst(u1.clone(), k)) {
            return true;
        }
        if width.bits() > 1
            && (f(CandidateMotif::EqzAddConst(u1.clone(), k))
                || f(CandidateMotif::NegAddConst(u1.clone(), k)))
        {
            return true;
        }
        if width.bits() > 1 && k > 1 && f(CandidateMotif::ScaleEqz(u1.clone(), k)) {
            return true;
        }
    }
    f(CandidateMotif::Neg(u1.clone()))
}

type ModalAffinePair = (Option<(u64, u64)>, Option<(u64, u64)>);

fn infer_pair_affines(
    width: Width,
    growth_config: &GrowthConfig,
    features: &[ResidualFeature],
    residuals: &[u64],
    u1_feat: &SourceFeature,
    u2_feat: Option<&SourceFeature>,
) -> ModalAffinePair {
    if width.bits() < 3 || growth_config.residual_feedback_mode != ResidualFeedbackMode::Graded {
        return (None, None);
    }
    let infer_for = |sf: &SourceFeature| -> Option<(u64, u64)> {
        let name = sf.name();
        let feat = features.iter().find(|f| f.name == name)?;
        super::diagnostics::infer_modal_ring_affine(width, &feat.values, residuals)
    };
    (infer_for(u1_feat), u2_feat.and_then(infer_for))
}

#[allow(clippy::too_many_arguments)]
fn has_admissible_deeper_lag(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    residuals: &[u64],
    max_tau: u8,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    is_epoch_1: bool,
    baseline: &BaselineReplayMetrics,
    audit: &mut GrowthEvalAudit,
) -> bool {
    if audit.budget_cap_hit {
        return false;
    }
    let probe_max = (growth_config.diagnostic_window / 2)
        .min(obs_window.len().saturating_sub(1))
        .min(usize::from(u8::MAX));
    let start_tau = usize::from(max_tau).saturating_add(1);
    if start_tau > probe_max || residuals.is_empty() {
        return false;
    }
    let width = editable.circuit().output_width(out_port);
    let allow_cross_width =
        growth_config.heterogeneous_width_enabled && editable.circuit().is_heterogeneous();
    let norm_residuals: Vec<u64> = residuals.iter().map(|&v| width.normalize(v)).collect();
    let res_ctx = ResidualContext::new_with_config(&norm_residuals, width, *growth_config);
    let mut val_buf = Vec::with_capacity(norm_residuals.len());
    let mut scratch = DiagnosticScratch::default();
    let len = norm_residuals.len();
    let start_in_window = obs_window.len().saturating_sub(len);
    let num_channels = editable.circuit().num_inputs();
    let cross_only = max_tau > growth_config.max_reactive_lag;
    let tau_count = probe_max.saturating_sub(start_tau) + 1;
    let chan_count = usize::from(num_channels)
        .saturating_sub(usize::from(cross_only && out_port < num_channels));
    let delta_l_index = pool_index_code_bits(tau_count * chan_count, 0).0;
    for tau in start_tau..=probe_max {
        if audit.budget_cap_hit {
            return false;
        }
        for c in 0..usize::from(num_channels) {
            if audit.budget_cap_hit {
                return false;
            }
            if cross_only && c == usize::from(out_port) {
                continue;
            }
            let src_w = editable.circuit().input_width(c as u16);
            if src_w != width && !allow_cross_width {
                continue;
            }
            fill_lagged_boundary_values(obs_window, start_in_window, len, c, tau, &mut val_buf);
            for slot in &mut val_buf {
                *slot = project_signal_to_width(*slot, src_w, width);
            }
            let score = score_singleton_with_context(
                &res_ctx,
                &norm_residuals,
                0,
                &val_buf,
                delta_l_index,
                &mut scratch,
            );
            if candidate_passes_diagnostic(&score, width, len, *growth_config) {
                let u1 = SourceFeature::LagIn {
                    channel: c as u16,
                    tau: tau as u8,
                };
                if for_each_u1_deeper_motif(&u1, width, |motif| {
                    if audit.budget_cap_hit {
                        return false;
                    }
                    matches!(
                        evaluate_sprout_motif(
                            editable,
                            obs_window,
                            growth_config,
                            economy_config,
                            out_port,
                            &motif,
                            is_epoch_1,
                            num_channels == 1,
                            baseline,
                            None,
                            None,
                            audit,
                        ),
                        SproutMotifOutcome::Accepted { .. }
                    )
                }) {
                    return true;
                }
                if audit.budget_cap_hit {
                    return false;
                }
            }
        }
    }
    false
}

pub(super) fn sprout_rank_scale(
    num_channels: u16,
    w_diag: usize,
    economy_config: &EconomyConfig,
) -> f64 {
    if economy_config.juvenile_ticks > 0 && num_channels > 1 {
        (f64::from(economy_config.juvenile_ticks) / (w_diag as f64)).max(1.0)
    } else {
        1.0
    }
}

pub(super) fn is_better_mdl(j_cand: f64, delta_flux: f64, prev_j: f64, prev_flux: f64) -> bool {
    j_cand < prev_j || ((j_cand - prev_j).abs() < MDL_TIE_BREAK_EPS && delta_flux > prev_flux)
}

/// Evaluates candidates from $\mathcal{K}(u_1, u_2)$ on `obs_window` with telemetry collection.
#[allow(clippy::too_many_arguments)]
pub fn propose_sprout_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
) -> Result<Option<Circuit>, GrowthError> {
    propose_sprout_scored_with_telemetry(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        max_tau,
        telemetry,
    )
    .map(|opt| opt.map(|p| p.circuit))
}

/// Evaluates candidates up to `max_tau` and returns the winning proposal with `(e_cand, j_cand)`.
#[allow(clippy::too_many_arguments)]
pub fn propose_sprout_scored_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
) -> Result<Option<ScoredSproutProposal>, GrowthError> {
    propose_sprout_band_scored_with_telemetry(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        1,
        max_tau,
        telemetry,
    )
}

/// Evaluates candidates whose lag features lie in incremental band `min_tau..=max_tau` (C2-a).
///
/// When `min_tau <= 1`, evaluates all reactive features `1..=max_tau` identically to
/// [`propose_sprout_with_telemetry`]. When `min_tau > 1`, builds the signal pool up to `max_tau`
/// and scores only singletons inside `min_tau..=max_tau` and pairs with at least one member in `min_tau..=max_tau`.
#[allow(clippy::too_many_arguments)]
pub fn propose_sprout_band_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    min_tau: u8,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
) -> Result<Option<Circuit>, GrowthError> {
    propose_sprout_band_scored_with_telemetry(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        min_tau,
        max_tau,
        telemetry,
    )
    .map(|opt| opt.map(|p| p.circuit))
}

/// Evaluates candidates in incremental band `min_tau..=max_tau` and returns `(circuit, e_cand, j_cand)`.
#[allow(clippy::too_many_arguments)]
pub fn propose_sprout_band_scored_with_telemetry(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    min_tau: u8,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
) -> Result<Option<ScoredSproutProposal>, GrowthError> {
    propose_sprout_band_scored_internal(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        min_tau,
        max_tau,
        telemetry,
        true,
    )
    .map(|(proposal, _)| proposal)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_sprout_band_scored_internal_audited(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    min_tau: u8,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
    compute_lag_bound: bool,
    audit: &mut GrowthEvalAudit,
) -> Result<(Option<ScoredSproutProposal>, Option<DeferredLagSite>), GrowthError> {
    propose_sprout_band_scored_internal_audited_with_macro_cache(
        editable,
        obs_window,
        diag,
        growth_config,
        economy_config,
        budget,
        out_port,
        min_tau,
        max_tau,
        telemetry,
        compute_lag_bound,
        audit,
        true,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_sprout_band_scored_internal_audited_with_macro_cache(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    budget: &mut TickBudget,
    out_port: u16,
    min_tau: u8,
    max_tau: u8,
    telemetry: &mut SproutTelemetry,
    compute_lag_bound: bool,
    audit: &mut GrowthEvalAudit,
    allow_macro_screen: bool,
    macro_cache: Option<&mut MacroScreenCache>,
) -> Result<(Option<ScoredSproutProposal>, Option<DeferredLagSite>), GrowthError> {
    let len = diag.len();
    if len < growth_config.diagnostic_window {
        return Ok((None, None));
    }
    let residuals: Vec<u64> = diag
        .residuals
        .iter()
        .map(|f| f[usize::from(out_port)])
        .collect();

    let out_w = editable.circuit().output_width(out_port);
    let allow_cross_width =
        growth_config.heterogeneous_width_enabled && editable.circuit().is_heterogeneous();
    let features = diag.build_signal_pool_with_width_mode(
        editable.circuit(),
        obs_window,
        out_port,
        max_tau,
        Some(editable.economy()),
        allow_cross_width,
    );

    let is_epoch_1 = !editable
        .circuit()
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));

    let diagnostics = diagnose_residual_with_band(
        out_w,
        &residuals,
        &features,
        *growth_config,
        min_tau,
        max_tau,
        out_port,
    )?;
    if diagnostics.candidate_list_truncated {
        telemetry.candidate_list_truncated += 1;
    }
    if diagnostics.zero_error {
        return Ok((None, None));
    }

    let baseline = replay_current_baseline_with_diag_len(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        is_epoch_1,
        Some(len),
        audit,
    );
    if audit.budget_cap_hit {
        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        return Ok((None, None));
    }

    let palette_active =
        growth_config.palette_transfer_enabled && !editable.axiom_library().is_empty();
    if !diagnostics.growth_criterion_met && !(palette_active && allow_macro_screen) {
        if !compute_lag_bound {
            return Ok((None, Some(DeferredLagSite::NoGrowth)));
        }
        if has_admissible_deeper_lag(
            editable,
            obs_window,
            &residuals,
            max_tau,
            growth_config,
            economy_config,
            out_port,
            is_epoch_1,
            &baseline,
            audit,
        ) {
            telemetry.lag_horizon_bound += 1;
            telemetry.sites.lag_bound_no_growth += 1;
        }
        return Ok((None, None));
    }

    let mut feature_pairs: Vec<(SourceFeature, Option<SourceFeature>)> = Vec::new();
    let num_channels = editable.circuit().num_inputs();
    let mut candidates = Vec::new();
    let mut allow_epoch1_1op_bypass = num_channels == 1;

    if diagnostics.growth_criterion_met {
        if let Some(first) = diagnostics.candidate_features.first() {
            let u1_name = &features[first.feature_indices[0]].name;
            if let Some(u1) = SourceFeature::parse(u1_name) {
                let u2 = if first.feature_indices.len() > 1 {
                    let u2_name = &features[first.feature_indices[1]].name;
                    SourceFeature::parse(u2_name)
                } else {
                    diagnostics.secondary_feature.as_ref().and_then(|sec| {
                        let u2_name = &features[sec.feature_indices[0]].name;
                        SourceFeature::parse(u2_name)
                    })
                };
                feature_pairs.push((u1, u2));
            }
        }

        for feat in &diagnostics.candidate_features {
            let u1_name = &features[feat.feature_indices[0]].name;
            if let Some(u1) = SourceFeature::parse(u1_name) {
                let u2 = if feat.feature_indices.len() > 1 {
                    let u2_name = &features[feat.feature_indices[1]].name;
                    SourceFeature::parse(u2_name)
                } else {
                    None
                };
                if !feature_pairs.contains(&(u1.clone(), u2.clone())) {
                    feature_pairs.push((u1, u2));
                }
            }
        }

        let boundary_in_diagnosed = feature_pairs.iter().any(|(u1, u2)| {
            *u1 == SourceFeature::BoundaryIn(out_port)
                || u2.as_ref() == Some(&SourceFeature::BoundaryIn(out_port))
        });
        allow_epoch1_1op_bypass = num_channels == 1 || boundary_in_diagnosed;
        if feature_pairs.is_empty() {
            if min_tau <= 1
                && let Some((c_off, _)) = diagnostics.constant_offset
            {
                let norm_c = out_w.normalize(c_off);
                if norm_c != 0 {
                    candidates.push(CandidateMotif::ConstLoop(norm_c));
                }
            }
        } else {
            for (u1_feat, u2_feat) in &feature_pairs {
                let (aff1, aff2) = infer_pair_affines(
                    out_w,
                    growth_config,
                    &features,
                    &residuals,
                    u1_feat,
                    u2_feat.as_ref(),
                );
                let cands = super::motifs::generate_candidate_motifs_with_affine(
                    u1_feat,
                    u2_feat.as_ref(),
                    out_w,
                    diagnostics.constant_offset,
                    is_epoch_1,
                    num_channels,
                    aff1,
                    aff2,
                );
                for c in cands {
                    if editable.circuit().is_heterogeneous()
                        && !allow_cross_width
                        && super::motifs::motif_any_source(&c, |sf| match sf {
                            SourceFeature::BoundaryIn(ch)
                            | SourceFeature::LagIn { channel: ch, .. } => {
                                editable.circuit().input_width(*ch) != out_w
                            }
                            SourceFeature::NodeOut { node, .. } => {
                                editable.circuit().node_output_width(*node) != out_w
                            }
                            SourceFeature::LagYhat { port, .. }
                            | SourceFeature::LagRes { port, .. } => {
                                editable.circuit().output_width(*port) != out_w
                            }
                        })
                    {
                        continue;
                    }
                    if min_tau > 1 && !motif_has_band_cross_feature(&c, out_port, min_tau, max_tau)
                    {
                        continue;
                    }
                    if !candidates.contains(&c) {
                        candidates.push(c);
                    }
                }
            }
        }

        if candidates.is_empty() && !(palette_active && allow_macro_screen) {
            if !feature_pairs.is_empty() {
                telemetry.lag_horizon_bound += 1;
                telemetry.sites.lag_bound_no_motif += 1;
            }
            return Ok((None, None));
        }
    }

    struct BestSproutCandidate {
        circuit: Circuit,
        e_cand: usize,
        j_cand: f64,
        delta_flux: f64,
        is_1_op: bool,
        effective_juvenile_ticks: u32,
        palette_circuit: Option<PaletteCircuit>,
        macro_calls_added: u64,
    }
    impl BestSproutCandidate {
        fn into_proposal(self) -> ScoredSproutProposal {
            ScoredSproutProposal {
                circuit: self.circuit,
                e_cand: self.e_cand,
                j_cand: self.j_cand,
                effective_juvenile_ticks: self.effective_juvenile_ticks,
                palette_circuit: self.palette_circuit,
                macro_calls_added: self.macro_calls_added,
            }
        }
    }

    let mut best_same: Option<BestSproutCandidate> = None;
    let mut best_cross: Option<BestSproutCandidate> = None;
    let mut best_other: Option<BestSproutCandidate> = None;
    let mut blocked_by_max_nodes = 0u64;
    let mut evaluated_motifs = Vec::<CandidateMotif>::new();
    let mut current_cap = growth_config.candidate_feature_cap;
    let mut current_truncated = diagnostics.candidate_list_truncated;
    let mut current_candidates = candidates;
    let iterative_deepening = crate::harness::study::candidate_iterative_deepening_active();

    #[allow(clippy::too_many_arguments)]
    fn record_sprout_outcome(
        best_same: &mut Option<BestSproutCandidate>,
        best_cross: &mut Option<BestSproutCandidate>,
        best_other: &mut Option<BestSproutCandidate>,
        blocked_by_max_nodes: &mut u64,
        out_port: u16,
        is_epoch_1: bool,
        motif: &CandidateMotif,
        outcome: SproutMotifOutcome,
        telemetry: &mut SproutTelemetry,
        observed_disagreement: bool,
    ) -> bool {
        match outcome {
            SproutMotifOutcome::Accepted {
                circuit: staged,
                e_cand,
                j_cand,
                delta_flux,
                is_1_op,
                effective_juvenile_ticks,
                palette_circuit,
                macro_calls_added,
            } => {
                let cand = BestSproutCandidate {
                    circuit: staged,
                    e_cand,
                    j_cand,
                    delta_flux,
                    is_1_op,
                    effective_juvenile_ticks,
                    palette_circuit,
                    macro_calls_added,
                };
                if is_epoch_1 {
                    if motif_is_cross_channel(motif, out_port) {
                        let is_better = best_cross.as_ref().is_none_or(|prev| {
                            is_better_mdl(
                                cand.j_cand,
                                cand.delta_flux,
                                prev.j_cand,
                                prev.delta_flux,
                            )
                        });
                        if is_better {
                            *best_cross = Some(cand);
                        }
                    } else {
                        let is_better = best_same.as_ref().is_none_or(|prev| {
                            if cand.macro_calls_added > 0 {
                                if prev.is_1_op && prev.e_cand > 0 && cand.e_cand == 0 {
                                    true
                                } else if prev.is_1_op && prev.e_cand == 0 {
                                    false
                                } else {
                                    is_better_mdl(
                                        cand.j_cand,
                                        cand.delta_flux,
                                        prev.j_cand,
                                        prev.delta_flux,
                                    )
                                }
                            } else if cand.is_1_op && !prev.is_1_op {
                                true
                            } else if !cand.is_1_op && prev.is_1_op {
                                false
                            } else {
                                is_better_mdl(
                                    cand.j_cand,
                                    cand.delta_flux,
                                    prev.j_cand,
                                    prev.delta_flux,
                                )
                            }
                        });
                        if is_better {
                            *best_same = Some(cand);
                        }
                    }
                } else {
                    let is_better = best_other.as_ref().is_none_or(|prev| {
                        is_better_mdl(cand.j_cand, cand.delta_flux, prev.j_cand, prev.delta_flux)
                    });
                    if is_better {
                        *best_other = Some(cand);
                    }
                }
                false
            }
            SproutMotifOutcome::BlockedMaxNodes => {
                *blocked_by_max_nodes += 1;
                false
            }
            SproutMotifOutcome::Rejected(reason) => {
                telemetry.record_candidate_rejection(reason, observed_disagreement);
                false
            }
            SproutMotifOutcome::OutOfBudget => true,
            SproutMotifOutcome::Excluded => false,
        }
    }

    if !current_candidates.is_empty() {
        loop {
            let mut hit_out_of_budget = false;
            for motif in &current_candidates {
                if evaluated_motifs.contains(motif) {
                    continue;
                }
                evaluated_motifs.push(motif.clone());
                let outcome = evaluate_sprout_motif(
                    editable,
                    obs_window,
                    growth_config,
                    economy_config,
                    out_port,
                    motif,
                    is_epoch_1,
                    allow_epoch1_1op_bypass,
                    &baseline,
                    Some(budget),
                    Some(telemetry),
                    audit,
                )
                .gated(editable, audit);
                if record_sprout_outcome(
                    &mut best_same,
                    &mut best_cross,
                    &mut best_other,
                    &mut blocked_by_max_nodes,
                    out_port,
                    is_epoch_1,
                    motif,
                    outcome,
                    telemetry,
                    residuals.iter().any(|&r| r != 0),
                ) {
                    hit_out_of_budget = true;
                    break;
                }
            }

            let found_any = best_same.is_some() || best_cross.is_some() || best_other.is_some();
            if !iterative_deepening
                || found_any
                || !current_truncated
                || hit_out_of_budget
                || audit.budget_cap_hit
                || blocked_by_max_nodes > 0
            {
                break;
            }
            let next_cap = current_cap.saturating_mul(2);
            if next_cap <= current_cap {
                break;
            }
            current_cap = next_cap;
            let mut deepened_cfg = *growth_config;
            deepened_cfg.candidate_feature_cap = current_cap;
            let Ok(next_diag) = diagnose_residual_with_band(
                out_w,
                &residuals,
                &features,
                deepened_cfg,
                min_tau,
                max_tau,
                out_port,
            ) else {
                break;
            };
            current_truncated = next_diag.candidate_list_truncated;
            let mut next_pairs = Vec::new();
            for feat in &next_diag.candidate_features {
                let u1_name = &features[feat.feature_indices[0]].name;
                if let Some(u1) = SourceFeature::parse(u1_name) {
                    let u2 = if feat.feature_indices.len() > 1 {
                        let u2_name = &features[feat.feature_indices[1]].name;
                        SourceFeature::parse(u2_name)
                    } else {
                        None
                    };
                    if !next_pairs.contains(&(u1.clone(), u2.clone())) {
                        next_pairs.push((u1, u2));
                    }
                }
            }
            let mut next_cands = Vec::new();
            for (u1_feat, u2_feat) in &next_pairs {
                let (aff1, aff2) = infer_pair_affines(
                    out_w,
                    growth_config,
                    &features,
                    &residuals,
                    u1_feat,
                    u2_feat.as_ref(),
                );
                for c in super::motifs::generate_candidate_motifs_with_affine(
                    u1_feat,
                    u2_feat.as_ref(),
                    out_w,
                    next_diag.constant_offset,
                    is_epoch_1,
                    num_channels,
                    aff1,
                    aff2,
                ) {
                    if editable.circuit().is_heterogeneous()
                        && !allow_cross_width
                        && super::motifs::motif_any_source(&c, |sf| match sf {
                            SourceFeature::BoundaryIn(ch)
                            | SourceFeature::LagIn { channel: ch, .. } => {
                                editable.circuit().input_width(*ch) != out_w
                            }
                            SourceFeature::NodeOut { node, .. } => {
                                editable.circuit().node_output_width(*node) != out_w
                            }
                            SourceFeature::LagYhat { port, .. }
                            | SourceFeature::LagRes { port, .. } => {
                                editable.circuit().output_width(*port) != out_w
                            }
                        })
                    {
                        continue;
                    }
                    if min_tau > 1 && !motif_has_band_cross_feature(&c, out_port, min_tau, max_tau)
                    {
                        continue;
                    }
                    if !next_cands.contains(&c) {
                        next_cands.push(c);
                    }
                }
            }
            if next_cands.len() <= evaluated_motifs.len() && !current_truncated {
                break;
            }
            current_candidates = next_cands;
        }
    }

    let base_nodes = editable.circuit().node_count();
    let has_1op_exact = [best_same.as_ref(), best_cross.as_ref(), best_other.as_ref()]
        .into_iter()
        .flatten()
        .any(|cand| cand.e_cand == 0 && cand.circuit.node_count().saturating_sub(base_nodes) <= 1);

    if palette_active
        && allow_macro_screen
        && !has_1op_exact
        && !audit.budget_cap_hit
        && budget.remaining() > 0
    {
        let w_diag = baseline.w_diag.max(1);
        let width = out_w;
        let off = residuals.len().saturating_sub(w_diag);
        let target_eval: Vec<u64> = residuals[off..]
            .iter()
            .map(|&v| width.normalize(v))
            .collect();
        let e_cand_upper = {
            let base = max_admissible_alt_errors(width, w_diag, baseline.e_curr, growth_config);
            if is_epoch_1 {
                let const_lim =
                    max_admissible_alt_errors(width, w_diag, baseline.e_const_mode, growth_config);
                base.min(const_lim)
            } else {
                base
            }
        };
        let _macro_clock = crate::structural::phase_clock::enter_search(
            crate::structural::phase_clock::SearchPart::Macro,
        );
        let macro_candidates = screen_macro_candidates_cached(
            &MacroScreenRequest {
                editable,
                obs_window,
                features: &features,
                diagnostics: &diagnostics,
                target_eval: &target_eval,
                e_cand_upper,
                growth_config,
                out_port,
                min_tau,
                max_tau,
                is_epoch_1,
                baseline: &baseline,
            },
            budget,
            telemetry,
            audit,
            macro_cache,
        );
        for motif in macro_candidates {
            if audit.budget_cap_hit || budget.remaining() == 0 {
                break;
            }
            if evaluated_motifs.contains(&motif) {
                continue;
            }
            evaluated_motifs.push(motif.clone());
            let outcome = evaluate_sprout_motif(
                editable,
                obs_window,
                growth_config,
                economy_config,
                out_port,
                &motif,
                is_epoch_1,
                allow_epoch1_1op_bypass,
                &baseline,
                Some(budget),
                Some(telemetry),
                audit,
            )
            .gated(editable, audit);
            if record_sprout_outcome(
                &mut best_same,
                &mut best_cross,
                &mut best_other,
                &mut blocked_by_max_nodes,
                out_port,
                is_epoch_1,
                &motif,
                outcome,
                telemetry,
                residuals.iter().any(|&r| r != 0),
            ) {
                break;
            }
        }
    }

    let best_proposal = if is_epoch_1 {
        match (best_same, best_cross) {
            (None, None) => None,
            (Some(same), None) => Some(same.into_proposal()),
            (None, Some(cross)) => Some(cross.into_proposal()),
            (Some(same), Some(cross)) => {
                if is_better_mdl(cross.j_cand, cross.delta_flux, same.j_cand, same.delta_flux) {
                    Some(cross.into_proposal())
                } else {
                    Some(same.into_proposal())
                }
            }
        }
    } else {
        best_other.map(BestSproutCandidate::into_proposal)
    };

    let mut pending_deeper_check = None;
    if best_proposal.is_none() {
        if blocked_by_max_nodes > 0 {
            telemetry.sprout_blocked_max_nodes += 1;
        } else if audit.budget_cap_hit {
            // Wake-envelope node eval cap already tripped during search; skip diagnostic deeper-lag probe.
        } else if !compute_lag_bound {
            pending_deeper_check = Some(DeferredLagSite::NoWinner);
        } else if has_admissible_deeper_lag(
            editable,
            obs_window,
            &residuals,
            max_tau,
            growth_config,
            economy_config,
            out_port,
            is_epoch_1,
            &baseline,
            audit,
        ) {
            telemetry.lag_horizon_bound += 1;
            telemetry.sites.lag_bound_no_winner += 1;
        }
    } else if blocked_by_max_nodes > 0 {
        telemetry.sites.max_nodes_block_masked += 1;
    }

    Ok((best_proposal, pending_deeper_check))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_deeper_lag_for_port_audited(
    editable: &EditableCircuit,
    obs_window: &ObservationWindow,
    diag: &DiagnosticBuffer,
    growth_config: &GrowthConfig,
    economy_config: &EconomyConfig,
    out_port: u16,
    max_tau: u8,
    audit: &mut GrowthEvalAudit,
) -> bool {
    let residuals: Vec<u64> = diag
        .residuals
        .iter()
        .map(|f| f[usize::from(out_port)])
        .collect();
    let is_epoch_1 = !editable
        .circuit()
        .edges()
        .iter()
        .any(|edge| edge.dst == SignalSink::BoundaryOut(out_port));
    let baseline = replay_current_baseline_with_diag_len(
        editable,
        obs_window,
        growth_config,
        economy_config,
        out_port,
        is_epoch_1,
        Some(residuals.len()),
        audit,
    );
    if audit.budget_cap_hit {
        return false;
    }
    has_admissible_deeper_lag(
        editable,
        obs_window,
        &residuals,
        max_tau,
        growth_config,
        economy_config,
        out_port,
        is_epoch_1,
        &baseline,
        audit,
    )
}
