use super::palette::*;
use super::sources::*;
use super::*;

pub(in crate::structural::growth) struct MacroScreenRequest<'a> {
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

pub(super) fn feature_is_safe_for_macro_binding(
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

pub(super) fn eval_feature_at_obs(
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

pub(super) fn count_trace_mismatches_bounded(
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
pub(super) fn step_macro_def_metered(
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

pub(super) fn push_unique_binding(
    list: &mut Vec<Vec<SourceFeature>>,
    binding: Vec<SourceFeature>,
    cap: usize,
) {
    if list.len() < cap && !list.contains(&binding) {
        list.push(binding);
    }
}

type MacroTraceKey = (usize, usize, usize, usize, Vec<SourceFeature>);
type MacroTraceOuts = Vec<(Vec<u64>, Vec<u64>)>;
type SeqScreenKey = (
    usize,
    usize,
    usize,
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
    port_prepop_cap: Option<u64>,
    port_prepop_spent: u64,
}

impl MacroScreenCache {
    pub(crate) fn reset_port_prepop_budget(&mut self, cap: Option<u64>) {
        self.port_prepop_cap = cap;
        self.port_prepop_spent = 0;
    }
}

pub(in crate::structural::growth) fn screen_macro_candidates_cached(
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
    if circuit.is_heterogeneous() {
        return Vec::new();
    }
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
    let (binding_features, truncated) = rank_macro_binding_features(
        req.features,
        req.diagnostics,
        &feature_lookup,
        num_channels,
        req.out_port,
        &exp_to_pal,
        req.is_epoch_1,
        cap,
    );
    if truncated {
        telemetry.candidate_list_truncated = telemetry.candidate_list_truncated.saturating_add(1);
    }

    struct CachedTrace {
        macro_id: usize,
        output_idx: u16,
        input_bindings: Vec<SourceFeature>,
        full_trace: Vec<u64>,
        eval_trace: Vec<u64>,
    }
    let mut cached_traces: Vec<CachedTrace> = Vec::new();
    let mut hit_global_prepop_limit = false;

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
            let trace_key = (
                req.baseline.start_idx,
                req.baseline.w_replay,
                w_diag,
                macro_id,
                binding.clone(),
            );
            let outs = if let Some(cached) = cache.as_deref().and_then(|c| c.traces.get(&trace_key))
            {
                cached.clone()
            } else {
                let macro_nodes = entry
                    .expanded_node_count
                    .max(entry.def.body.node_count())
                    .max(1) as u64;
                let needed_evals = macro_nodes.saturating_mul(req.baseline.w_replay as u64);
                let prepop_exhausted = cache.as_deref().is_some_and(|c| {
                    c.port_prepop_cap
                        .is_some_and(|cap| c.port_prepop_spent.saturating_add(needed_evals) > cap)
                });
                if prepop_exhausted {
                    if cache.is_some() {
                        continue;
                    }
                    break;
                }
                if let Some(cap) = audit.max_additional_node_evals {
                    let rem = cap.saturating_sub(audit.total_evals());
                    if rem < host_reserve {
                        audit.budget_cap_hit = true;
                        telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                        break;
                    }
                    if rem < needed_evals.saturating_add(host_reserve) {
                        hit_global_prepop_limit = true;
                        if cache.is_some() {
                            continue;
                        }
                        if cached_traces.is_empty() {
                            audit.budget_cap_hit = true;
                            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
                        }
                        break;
                    }
                }
                let evals_before = audit.total_evals();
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
                let spent_now = audit.total_evals().saturating_sub(evals_before);
                if let Some(c) = cache.as_deref_mut() {
                    c.port_prepop_spent = c.port_prepop_spent.saturating_add(spent_now);
                    c.traces.insert(trace_key, computed.clone());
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
        if hit_global_prepop_limit && !audit.budget_cap_hit {
            audit.budget_cap_hit = true;
            telemetry.record_budget_exhausted(BudgetExhaustionSource::EvalCap);
        }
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
            match req.growth_config.diagnostic_law {
                DiagnosticLaw::PrequentialKt => return -1,
                DiagnosticLaw::LegacyFixedScaffolding => (req.e_cand_upper as u64)
                    .saturating_add(req.growth_config.min_match_gain as u64),
            }
        };
        let facts_ref = crate::metrics::facts_code_bits(width, w_diag as u64, e_ref);
        let juv_ticks = f64::from(req.editable.economy().config().juvenile_ticks);
        let amort_scale = (juv_ticks / w_diag as f64).max(1.0);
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
                                req.baseline.start_idx,
                                req.baseline.w_replay,
                                w_diag,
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
                                let prepop_exhausted = cache.as_deref().is_some_and(|c| {
                                    c.port_prepop_cap.is_some_and(|cap| {
                                        c.port_prepop_spent.saturating_add(needed_evals) > cap
                                    })
                                });
                                if prepop_exhausted {
                                    break 'outer_seq;
                                }
                                if let Some(cap) = audit.max_additional_node_evals {
                                    let rem = cap.saturating_sub(audit.total_evals());
                                    if rem < host_reserve {
                                        audit.budget_cap_hit = true;
                                        telemetry.record_budget_exhausted(
                                            BudgetExhaustionSource::EvalCap,
                                        );
                                        break 'outer_seq;
                                    }
                                    if rem < needed_evals.saturating_add(host_reserve) {
                                        break 'outer_seq;
                                    }
                                }
                                let evals_before = audit.total_evals();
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
                                let spent_now = audit.total_evals().saturating_sub(evals_before);
                                let collected: Vec<Vec<u64>> =
                                    outs.into_iter().map(|(_, eval_tr)| eval_tr).collect();
                                if let Some(c) = cache.as_deref_mut() {
                                    c.port_prepop_spent =
                                        c.port_prepop_spent.saturating_add(spent_now);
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

#[allow(clippy::too_many_arguments)]
fn rank_macro_binding_features(
    features: &[ResidualFeature],
    diagnostics: &ResidualDiagnostics,
    feature_lookup: &[(SourceFeature, Vec<u64>, Vec<u64>)],
    num_channels: u16,
    out_port: u16,
    exp_to_pal: &[Option<SignalSource>],
    is_epoch_1: bool,
    cap: usize,
) -> (Vec<SourceFeature>, bool) {
    let mut ranked_all: Vec<SourceFeature> = Vec::new();
    let mut push_ranked = |sf: SourceFeature| {
        if !ranked_all.contains(&sf) {
            ranked_all.push(sf);
        }
    };
    let lookup_has = |target: &SourceFeature| feature_lookup.iter().any(|(s, _, _)| s == target);
    for fs in &diagnostics.candidate_features {
        for &idx in &fs.feature_indices {
            if let Some(feat) = features.get(idx)
                && let Some(sf) = SourceFeature::parse(&feat.name)
                && feature_is_safe_for_macro_binding(&sf, num_channels, exp_to_pal, is_epoch_1)
            {
                push_ranked(sf.clone());
                let lag_root = match sf {
                    SourceFeature::LagIn { channel, .. }
                        if channel != out_port || num_channels == 1 =>
                    {
                        Some(SourceFeature::BoundaryIn(channel))
                    }
                    _ => None,
                };
                if let Some(root) = lag_root
                    && feature_is_safe_for_macro_binding(
                        &root,
                        num_channels,
                        exp_to_pal,
                        is_epoch_1,
                    )
                    && lookup_has(&root)
                {
                    push_ranked(root);
                }
            }
        }
    }
    for (sf, _, _) in feature_lookup {
        if matches!(sf, SourceFeature::BoundaryIn(c) if *c != out_port) {
            push_ranked(sf.clone());
        }
    }
    let mut lag_cross: Vec<(u8, SourceFeature)> = feature_lookup
        .iter()
        .filter_map(|(sf, _, _)| match sf {
            SourceFeature::LagIn { channel, tau } if *channel != out_port => {
                Some((*tau, sf.clone()))
            }
            _ => None,
        })
        .collect();
    lag_cross.sort_by_key(|(tau, _)| *tau);
    for (_, sf) in lag_cross {
        push_ranked(sf);
    }
    for (sf, _, _) in feature_lookup {
        if matches!(sf, SourceFeature::NodeOut { .. }) {
            push_ranked(sf.clone());
        }
    }
    if num_channels == 1 {
        for (sf, _, _) in feature_lookup {
            if matches!(sf, SourceFeature::BoundaryIn(c) if *c == out_port) {
                push_ranked(sf.clone());
            }
        }
    }
    for (sf, _, _) in feature_lookup {
        push_ranked(sf.clone());
    }
    let truncated = ranked_all.len() > cap;
    (ranked_all.into_iter().take(cap).collect(), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural::growth::FeatureScore;

    #[test]
    fn rank_macro_binding_features_prevents_lag_root_and_nodeout_starvation() {
        let names = [
            "in:0",
            "in:1",
            "in:2",
            "node:0:0",
            "node:1:0",
            "node:2:0",
            "node:3:0",
            "lag_in:0:1",
            "lag_in:1:1",
            "lag_in:1:3",
            "lag_in:1:4",
            "lag_in:1:6",
            "lag_in:2:1",
        ];
        let features: Vec<ResidualFeature> = names
            .iter()
            .map(|&name| ResidualFeature {
                name: name.to_string(),
                values: vec![0; 4],
            })
            .collect();
        let lookup: Vec<(SourceFeature, Vec<u64>, Vec<u64>)> = names
            .iter()
            .map(|&name| (SourceFeature::parse(name).unwrap(), vec![0; 4], vec![0; 4]))
            .collect();
        let idx = |n: &str| names.iter().position(|&s| s == n).unwrap();
        let exp_to_pal = vec![None; 4];

        // Case 1: diagnostic candidates match RhythmRecombination:k2:clean band(4..=6) at t=64.
        // Passing `lag_in:0:1` must precede synthetic `in:0` so it fits within `cap = 6`.
        let diag_cands = ResidualDiagnostics {
            sample_count: 64,
            residual_entropy_bits: 1.0,
            constant_offset: None,
            zero_error: false,
            lagged_mutual_information_bits: vec![],
            best_feature: None,
            secondary_feature: None,
            candidate_features: [
                vec!["lag_in:1:4"],
                vec!["lag_in:1:1", "lag_in:1:6"],
                vec!["lag_in:1:3", "lag_in:1:4"],
                vec!["lag_in:0:1", "lag_in:1:4"],
            ]
            .into_iter()
            .map(|grp| FeatureScore {
                feature_indices: grp.into_iter().map(idx).collect(),
                mutual_information_bits: 0.5,
                corrected_mutual_information_bits: 0.4,
                match_gain: 20,
                direct_matches: 20,
            })
            .collect(),
            candidate_list_truncated: false,
            growth_criterion_met: true,
        };
        let (ranked_1, trunc_1) = rank_macro_binding_features(
            &features,
            &diag_cands,
            &lookup,
            3,
            2,
            &exp_to_pal,
            false,
            6,
        );
        assert!(trunc_1);
        assert_eq!(ranked_1.len(), 6);
        assert!(ranked_1.contains(&SourceFeature::LagIn { channel: 0, tau: 1 }));

        // Case 1b: `lag_in:2:1` (on `out_port = 2`) must not pull `in:2` into multi-port bindings.
        let diag_self_lag = ResidualDiagnostics {
            candidate_features: [vec!["lag_in:2:1"], vec!["lag_in:0:1"]]
                .into_iter()
                .map(|grp| FeatureScore {
                    feature_indices: grp.into_iter().map(idx).collect(),
                    mutual_information_bits: 0.5,
                    corrected_mutual_information_bits: 0.4,
                    match_gain: 20,
                    direct_matches: 20,
                })
                .collect(),
            ..diag_cands
        };
        let (ranked_1b, _) = rank_macro_binding_features(
            &features,
            &diag_self_lag,
            &lookup,
            3,
            2,
            &exp_to_pal,
            true,
            3,
        );
        assert!(!ranked_1b.contains(&SourceFeature::BoundaryIn(2)));
        assert_eq!(
            ranked_1b,
            vec![
                SourceFeature::LagIn { channel: 2, tau: 1 },
                SourceFeature::LagIn { channel: 0, tau: 1 },
                SourceFeature::BoundaryIn(0),
            ]
        );

        // Case 2: driven port with empty candidate_features must prioritize cross-port
        // low-tau lags (`lag_in:0:1`, `lag_in:1:1`) ahead of `NodeOut` nodes.
        let empty_diag = ResidualDiagnostics {
            sample_count: 64,
            residual_entropy_bits: 1.0,
            constant_offset: None,
            zero_error: false,
            lagged_mutual_information_bits: vec![],
            best_feature: None,
            secondary_feature: None,
            candidate_features: vec![],
            candidate_list_truncated: false,
            growth_criterion_met: false,
        };
        let (ranked_2, trunc_2) = rank_macro_binding_features(
            &features,
            &empty_diag,
            &lookup,
            3,
            2,
            &exp_to_pal,
            false,
            6,
        );
        assert!(trunc_2);
        assert_eq!(
            ranked_2[..4],
            [
                SourceFeature::BoundaryIn(0),
                SourceFeature::BoundaryIn(1),
                SourceFeature::LagIn { channel: 0, tau: 1 },
                SourceFeature::LagIn { channel: 1, tau: 1 },
            ]
        );
    }
}
