//! Finite-ring residual diagnostics for bounded corrector growth.

use std::collections::{BTreeMap, BTreeSet};

use crate::baselines::{ObservationWindow, TickBudget};
use crate::metrics::mdl::{AxiomLibrary, StrippedRingCodeBase};
use crate::metrics::{
    MacroNode, PaletteCircuit, PointForecastScorer, circuit_code_bits_with_tax,
    expand_macros_to_primitives, facts_code_bits,
};
use crate::rng::SeedBank;
use crate::structural::economy::{
    ComparatorSite, EconomyConfig, EconomyState, score_with_reward_mode,
};
use crate::structural::graph_edit::{
    SplicedComparator, build_autonomous_ring, build_autonomous_ring_source_with_width,
    cone_channel_mask, derivation_cone_info, is_pure_boundary_split,
    materialize_const_loop_with_width, source_has_cycle, source_register_depth,
    splice_comparator_onto_port, stack_output_binary_op, swap_comparator_driver, tap_source,
};
use crate::structural::live::node_output_values;
use crate::structural::proof_checker::verify_palette_circuit_disjoint_call_registers;
use crate::structural::sensitivity::{
    ComparatorTarget, SensitivityEvaluationMode, assemble_causal_ancestry,
    assemble_causal_ancestry_with_comparators, counterfactual_sensitivity_audited,
    counterfactual_sensitivity_with_comparators_audited, exact_wake_sensitivity_node_evals,
    sensitivity_cone_perturbation_factor_with_mode,
};
use crate::structural::sleep::{SleepSchedule, derived_wake_sleep_windows};
use crate::structural::surgery::{
    EditableCircuit, MarginalDebtLedger, explicit_delay_register_index, port_cone_changed,
    port_upstream_cone_and_edges, port_uses_boundary_in, register_mapping, tap_source_with_width,
};
use crate::substrate::{
    Circuit, CompiledCircuit, Edge, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
    Width, WireDelayMode,
};

mod diagnostics;
mod features;
mod motifs;
mod priming;
mod redundancy;
mod redundancy_eval;
mod replay;
mod ring;
mod sprout;
mod sprout_comb;
#[cfg(test)]
mod tests;

pub use diagnostics::diagnose_residual;
pub use motifs::{generate_candidate_motifs, materialize_candidate, motif_is_cross_channel};
pub use redundancy::propose_redundancy_sprout;
pub use ring::{
    propose_autonomous_delay_ring, propose_autonomous_delay_ring_scored_with_telemetry,
    propose_autonomous_delay_ring_with_telemetry,
};
pub use sprout::{
    propose_sprout, propose_sprout_band_scored_with_telemetry, propose_sprout_band_with_telemetry,
    propose_sprout_scored_with_telemetry, propose_sprout_with_telemetry,
};

pub(crate) use motifs::MacroScreenCache;
pub(crate) use redundancy::{
    evaluate_comparator_ring_promotion_audited, propose_redundancy_sprout_audited_with_macro,
};
pub(crate) use redundancy_eval::{assign_stage3_juvenile_ticks, port_primary_cone_is_mature};
pub(crate) use ring::propose_autonomous_delay_ring_scored_audited;
pub(crate) use sprout::{
    check_deeper_lag_for_port_audited, propose_sprout_band_scored_internal_audited,
    propose_sprout_band_scored_internal_audited_with_macro_cache,
};

use diagnostics::{
    DiagnosticScratch, ResidualContext, candidate_passes_diagnostic, diagnose_residual_with_band,
    feature_lag, frequencies, pool_index_code_bits, score_feature_pool,
    score_singleton_with_context,
};
use features::fill_lagged_boundary_values;
use motifs::{
    MacroScreenRequest, materialize_macro_alt_with_comparator, materialize_macro_candidate_palette,
    materialize_motif_with_stack, motif_has_band_cross_feature, screen_macro_candidates_cached,
    source_is_cross_channel,
};
#[cfg(test)]
use priming::{PrimingOutcome, prime_non_surviving_registers};
use priming::{
    PrimingPlanOutcome, map_snapshot_regs_into, plan_non_surviving_register_priming,
    prime_non_surviving_registers_with_plan,
};
use redundancy_eval::{
    EvaluatedStage3Pre, build_masked_stage3_pool, diagnose_stage3_values,
    evaluate_stage3_candidate_pre, feature_channel_mask, port_comparator_root_sinks,
    stage3_measure_z_alt_and_survive,
};
#[cfg(test)]
use replay::replay_current_baseline;
use replay::{
    BaselineReplayMetrics, compute_debt_amortization_juvenile_ticks, replay_causal_tick,
    replay_current_baseline_with_diag_len, verify_stage2_debt_amortization_and_survival,
};
use sprout::{is_better_mdl, sprout_rank_scale};
use sprout_comb::{SproutMotifOutcome, evaluate_sprout_motif};

pub(super) fn staged_code_bits_over_palette(
    editable: &EditableCircuit,
    staged: &Circuit,
    staged_pc: Option<&PaletteCircuit>,
    survivor_map: &[Option<NodeId>],
    split_code_tax: bool,
) -> f64 {
    if let Some(pc) = staged_pc {
        return editable
            .palette_code_bits_for(pc, split_code_tax)
            .unwrap_or_else(|_| circuit_code_bits_with_tax(staged, 0, split_code_tax));
    }
    if editable.active_palette().is_none() {
        let mut lvl0_pc = PaletteCircuit::from_level0(staged);
        lvl0_pc.palette = editable.axiom_library().level0_palette_defs();
        return editable
            .palette_code_bits_for(&lvl0_pc, split_code_tax)
            .unwrap_or_else(|_| circuit_code_bits_with_tax(staged, 0, split_code_tax));
    }
    let mut probe_ed = editable.clone();
    if probe_ed
        .recompile_preserving_state(staged.clone(), survivor_map)
        .is_ok()
    {
        probe_ed.active_code_bits_with_tax(split_code_tax)
    } else {
        circuit_code_bits_with_tax(staged, 0, split_code_tax)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn propose_sprout_band_scored_internal(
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
) -> Result<(Option<ScoredSproutProposal>, bool), GrowthError> {
    propose_sprout_band_scored_internal_audited(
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
        &mut GrowthEvalAudit::default(),
    )
}

/// Derived minimum match gain $\Delta m_{\min}(W, k)$ replacing `min_site_opcode_bits` (`DR #66b`).
///
/// Balances 1-primitive comparator/ring opcode cost $\lceil \log_2(|\mathcal{P}|) / k \rceil$
/// against null binomial dispersion $\lceil \sqrt{W \cdot 2^{-k}(1 - 2^{-k})} \rceil$.
#[must_use]
pub fn derived_min_match_gain(width: Width, window_len: usize) -> usize {
    if window_len == 0 {
        return 1;
    }
    let k = width.bits();
    let opcode_matches =
        ((crate::substrate::Primitive::PALETTE_SIZE as f64).log2() / f64::from(k)).ceil() as usize;
    let p0 = 2.0f64.powi(-i32::from(k));
    let sigma0_matches = ((window_len as f64) * p0 * (1.0 - p0)).sqrt().ceil() as usize;
    opcode_matches.max(sigma0_matches).max(1)
}

/// Returns `true` if `e_alt` beats `e_ref` by [`derived_min_match_gain`] under
/// [`DiagnosticLaw::PrequentialKt`], or by `growth.min_match_gain` under
/// [`DiagnosticLaw::LegacyFixedScaffolding`].
#[inline]
pub(super) fn alt_errors_beat_ref(
    width: Width,
    window_len: usize,
    e_alt: usize,
    e_ref: usize,
    growth: &GrowthConfig,
) -> bool {
    match growth.diagnostic_law {
        DiagnosticLaw::LegacyFixedScaffolding => {
            e_alt.saturating_add(growth.min_match_gain) <= e_ref
        }
        DiagnosticLaw::PrequentialKt => {
            e_alt.saturating_add(derived_min_match_gain(width, window_len)) <= e_ref
        }
    }
}

/// Returns the largest integer `e_alt` (or `-1` if none exists) satisfying [`alt_errors_beat_ref`].
pub(super) fn max_admissible_alt_errors(
    width: Width,
    window_len: usize,
    e_ref: usize,
    growth: &GrowthConfig,
) -> isize {
    match growth.diagnostic_law {
        DiagnosticLaw::LegacyFixedScaffolding => {
            (e_ref as isize) - (growth.min_match_gain as isize)
        }
        DiagnosticLaw::PrequentialKt => {
            (e_ref as isize) - (derived_min_match_gain(width, window_len) as isize)
        }
    }
}

/// Numerical tolerance for deterministic candidate $\Delta J$ tie-breaking.
pub const MDL_TIE_BREAK_EPS: f64 = 1e-9;

/// Bounded sensitivity sample count during autonomous delay-ring juvenile simulation.
pub const RING_SIM_SENSITIVITY_SAMPLES: usize = 4;

/// Maximum small nonzero constant literal enumerated unconditionally in motif generation
/// (supplemented dynamically by any detected dominant `constant_offset`).
pub const SMALL_CONST_CANDIDATE_CAP: u64 = 3;

/// Derived unified observation horizon $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ (ticks).
#[must_use]
pub const fn observation_horizon(economy: &EconomyConfig, growth: &GrowthConfig) -> usize {
    (economy.juvenile_ticks as usize).saturating_add(growth.diagnostic_window.saturating_mul(2))
}

/// Projects value `v` from `src_w` to `out_w` (`Trunc` when `src_w > out_w`, zero-extend `Ext` when `src_w < out_w`).
#[inline]
pub(crate) const fn project_signal_to_width(v: u64, src_w: Width, out_w: Width) -> u64 {
    if src_w.bits() > out_w.bits() {
        out_w.normalize(v)
    } else {
        src_w.normalize(v)
    }
}

/// Width-scaled diagnostic horizon $W_{\text{diag}}(k)$ (`DR #66`, `UMQ-2`).
///
/// Relative to the $k_0 = 2$ graded ring baseline ($W_{\text{diag},0} = \text{diagnostic\_window}$),
/// scales proportionally to $\max(1, \lceil k / 2 \rceil)$ under [`DiagnosticLaw::PrequentialKt`]
/// and reduces identically to `growth.diagnostic_window` at $k \in \{1, 2\}$ or under
/// [`DiagnosticLaw::LegacyFixedScaffolding`].
#[must_use]
pub const fn effective_diagnostic_window(width: Width, growth: &GrowthConfig) -> usize {
    match growth.diagnostic_law {
        DiagnosticLaw::LegacyFixedScaffolding => growth.diagnostic_window,
        DiagnosticLaw::PrequentialKt => {
            let scale = (width.bits() as usize).div_ceil(2);
            let scale = if scale == 0 { 1 } else { scale };
            growth.diagnostic_window.saturating_mul(scale)
        }
    }
}

/// Width-scaled unified observation horizon $W_{\text{obs}}(k) = t_{\text{juv}} + 2 W_{\text{diag}}(k)$ (`DR #66`).
#[must_use]
pub const fn observation_horizon_for_width(
    width: Width,
    economy: &EconomyConfig,
    growth: &GrowthConfig,
) -> usize {
    (economy.juvenile_ticks as usize)
        .saturating_add(effective_diagnostic_window(width, growth).saturating_mul(2))
}

/// Derives progressive lag-deepening bands beyond `growth.max_reactive_lag` up to
/// `growth.deepening_max_lag` (`C2-a`).
#[must_use]
pub(crate) fn progressive_lag_bands(growth: &GrowthConfig) -> Vec<(u8, u8)> {
    let mut bands = Vec::new();
    let mut prev_max = growth.max_reactive_lag;
    for &cap in &[6u8, 12u8] {
        let band_max = cap.min(growth.deepening_max_lag);
        if band_max > prev_max {
            bands.push((prev_max + 1, band_max));
            prev_max = band_max;
        }
    }
    if growth.deepening_max_lag > prev_max {
        bands.push((prev_max + 1, growth.deepening_max_lag));
    }
    bands
}

/// Counts Stage-0 plus progressive lag-deepening stages per port (`DR #66d`).
#[must_use]
pub const fn derived_port_lag_stage_count(growth: &GrowthConfig) -> u64 {
    let mut stages = 1u64;
    let mut prev_max = growth.max_reactive_lag;
    if growth.deepening_max_lag > prev_max {
        let b1 = if 6 < growth.deepening_max_lag {
            6
        } else {
            growth.deepening_max_lag
        };
        if b1 > prev_max {
            stages += 1;
            prev_max = b1;
        }
        let b2 = if 12 < growth.deepening_max_lag {
            12
        } else {
            growth.deepening_max_lag
        };
        if b2 > prev_max {
            stages += 1;
            prev_max = b2;
        }
        if growth.deepening_max_lag > prev_max {
            stages += 1;
        }
    }
    stages
}

/// Derived `R3` warmup reservation across remaining substrate ticks (`DR #66d`, shared with
/// `ArkheLearner::max_remaining_r3_warmup_evals` and `derived_active_target_eval_floor`).
#[must_use]
pub fn derived_r3_warmup_eval_reserve(
    rem_ticks: u64,
    node_count: u64,
    total_registers: u64,
    economy: &EconomyConfig,
    growth: &GrowthConfig,
) -> u64 {
    if matches!(growth.sleep_schedule, SleepSchedule::None) || rem_ticks == 0 {
        return 0;
    }
    let (w_wake, w_sleep) = derived_wake_sleep_windows(economy, growth);
    let period = w_wake.saturating_add(w_sleep).max(1);
    let max_segs = 1u64.saturating_add(rem_ticks / period);
    let max_steps = total_registers.saturating_add(1);
    max_segs
        .saturating_mul(max_steps)
        .saturating_mul(node_count)
}

/// Derived per-port developmental search evaluation allowance from `GrowthConfig` bounds (`DR #66d`).
#[must_use]
pub const fn derived_port_search_eval_allowance_with_mode(
    growth: &GrowthConfig,
    width: Width,
    mode: SensitivityEvaluationMode,
) -> u64 {
    let w_diag = effective_diagnostic_window(width, growth) as u64;
    let w_replay = w_diag.saturating_mul(2);
    let max_lag_nodes = (growth.deepening_max_lag as usize).saturating_add(2);
    let port_nodes = if growth.max_nodes < max_lag_nodes {
        growth.max_nodes
    } else {
        max_lag_nodes
    } as u64;
    let stages = derived_port_lag_stage_count(growth);
    let feature_groups = growth.candidate_feature_cap as u64;
    let ring_periods = growth
        .max_ring_period
        .saturating_sub(growth.min_ring_period)
        .saturating_add(1) as u64;
    let c_k = sensitivity_cone_perturbation_factor_with_mode(
        width,
        growth.sensitivity_sample_count,
        mode,
    );
    let rate = 1u64.saturating_add(2u64.saturating_mul(c_k));
    let per_stage_factor = feature_groups
        .saturating_add(ring_periods)
        .saturating_add(2u64.saturating_mul(rate));
    stages
        .saturating_mul(w_replay)
        .saturating_mul(port_nodes)
        .saturating_mul(per_stage_factor)
}

/// Production-mode per-port developmental search evaluation allowance (`DR #66d`).
#[must_use]
pub const fn derived_port_search_eval_allowance(growth: &GrowthConfig, width: Width) -> u64 {
    derived_port_search_eval_allowance_with_mode(
        growth,
        width,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
    )
}

/// Stage-2 candidate deferred until Stage-0 reactive vs Stage-3 autonomous-ring joint MDL
/// selection completes (`DR #66d`).
pub(crate) enum DeferredStage2Proposal {
    Sprout(ScoredSproutProposal),
    Ring(AutonomousRingProposal, usize, f64),
    ComparatorHandoff(usize, usize, f64),
}

impl DeferredStage2Proposal {
    pub(crate) fn j_score(&self) -> f64 {
        match self {
            Self::Sprout(p) => p.j_cand,
            Self::Ring(_, _, j) | Self::ComparatorHandoff(_, _, j) => *j,
        }
    }

    pub(crate) fn err_and_is_ring(&self) -> (usize, bool) {
        match self {
            Self::Sprout(p) => (p.e_cand, false),
            Self::Ring(_, e, _) | Self::ComparatorHandoff(_, e, _) => (*e, true),
        }
    }
}

/// Joint MDL selection between an autonomous ring / handoff (`C_ring`) and a reactive primary
/// (`C_react`) over the same diagnostic observation window (`DR #66d`).
///
/// Selects `C_ring` iff `(e_ring == 0 && e_react == 0 && j_ring <= j_react + MDL_TIE_BREAK_EPS)`
/// (ties break in favor of the zero-input autonomous ring) OR `j_ring < j_react` (strictly lower
/// total epistemic MDL).
#[must_use]
pub(crate) fn ring_beats_reactive_mdl(
    e_ring: usize,
    j_ring: f64,
    e_react: usize,
    j_react: f64,
) -> bool {
    (e_ring == 0 && e_react == 0 && j_ring <= j_react + MDL_TIE_BREAK_EPS) || j_ring < j_react
}

/// Exact `1 × W_diag(k)` [`DiagnosticBuffer`] capacity for `width` (`DR #66b`).
///
/// Under [`DiagnosticLaw::PrequentialKt`], returns `effective_diagnostic_window(width, growth)`
/// (`64` at $k \in \{1, 2\}$, `128` at $k = 4$, `256` at $k = 8$), preserving
/// `growth.diagnostic_window` under [`DiagnosticLaw::LegacyFixedScaffolding`].
#[must_use]
pub const fn diagnostic_buffer_capacity_for_width(
    width: Width,
    _economy: &EconomyConfig,
    growth: &GrowthConfig,
) -> usize {
    match growth.diagnostic_law {
        DiagnosticLaw::LegacyFixedScaffolding => growth.diagnostic_window,
        DiagnosticLaw::PrequentialKt => effective_diagnostic_window(width, growth),
    }
}

/// Derived causal-depth-scaled statistical maturation floor (`d2-A`, §4.3; `M2B-B1`).
///
/// Reduces identically to `economy_config.juvenile_ticks` ($t_{\text{juv,min}}$; `0` in
/// conservation tests) when `juvenile_ticks == 0` or `d_cone <= max_reactive_lag`. For deeper
/// register chains, compensates for `d_cone` ticks of pipeline fill, retrograde discount
/// $\gamma^{-(d_{\text{cone}} - \tau_{\max})}$, and chain-sum normalization
/// $\frac{1 - \gamma^{d_{\text{cone}}}}{1 - \gamma^{\tau_{\max}}}$. Stage-2 and Stage-3 sprouts
/// extend above this floor whenever per-node debt amortization $\lceil \Delta L_v / \hat{r}_v^+ \rceil$
/// requires additional ticks within $2 W_{\text{obs}}$ (`M2B-B1`).
#[must_use]
pub fn effective_juvenile_ticks(
    d_cone: usize,
    economy_config: &EconomyConfig,
    growth_config: &GrowthConfig,
) -> u32 {
    let tau_max = usize::from(growth_config.max_reactive_lag);
    if economy_config.juvenile_ticks == 0 || d_cone <= tau_max {
        return economy_config.juvenile_ticks;
    }
    let gamma = economy_config.trace_discount;
    let discount_factor = gamma.powi(-((d_cone - tau_max) as i32));
    let chain_sum_ratio = (1.0 - gamma.powi(d_cone as i32)) / (1.0 - gamma.powi(tau_max as i32));
    let scaled = (d_cone as f64)
        + (f64::from(economy_config.juvenile_ticks) * discount_factor * chain_sum_ratio).ceil();
    scaled.min(f64::from(u32::MAX)) as u32
}

/// Number of unit-sensitivity combinational primitives (`Sub`, `Eqz`) in a comparator site.
pub const COMPARATOR_PRIMITIVE_COUNT: usize = 2;

/// Zero-free-parameter comparator maturation scaling law parameterized by comparator primitive count.
///
/// Reduces identically to [`effective_juvenile_ticks`] when `comp_primitive_count == 0` or `z_alt <= 0.0`.
#[must_use]
pub fn effective_comparator_juvenile_ticks_with_primitives(
    d_alt: usize,
    z_alt: f64,
    comp_primitive_count: usize,
    economy_config: &EconomyConfig,
    growth_config: &GrowthConfig,
) -> u32 {
    let base = effective_juvenile_ticks(d_alt, economy_config, growth_config);
    if base == 0 || comp_primitive_count == 0 || z_alt <= 0.0 || !z_alt.is_finite() {
        return base;
    }
    let scaled = (f64::from(base) * ((z_alt + comp_primitive_count as f64) / z_alt)).ceil();
    scaled.min(f64::from(u32::MAX)) as u32
}

/// Zero-free-parameter comparator maturation grace scaling law (Charter DR #40, `M2B-D1`).
///
/// Scales [`effective_juvenile_ticks`] by $\lceil \cdot (Z_{\text{alt}} + 2) / Z_{\text{alt}} \rceil$
/// to compensate exact share dilution caused by `Sub` and `Eqz` (`COMPARATOR_PRIMITIVE_COUNT = 2`).
#[must_use]
pub fn effective_comparator_juvenile_ticks(
    d_alt: usize,
    z_alt: f64,
    economy_config: &EconomyConfig,
    growth_config: &GrowthConfig,
) -> u32 {
    effective_comparator_juvenile_ticks_with_primitives(
        d_alt,
        z_alt,
        COMPARATOR_PRIMITIVE_COUNT,
        economy_config,
        growth_config,
    )
}

/// Derives the coordinate-free per-circuit node guardrail scaled linearly by channel count.
///
/// Reduces identically to `growth_config.max_nodes` when `num_channels <= 1`. For multi-channel
/// circuits (`num_channels > 1`), guarantees `(2 * deepening_max_lag + 8)` nodes per channel for
/// Stage-2 lag-deepened binary pairings, plus `(deepening_max_lag + COMPARATOR_PRIMITIVE_COUNT + 2)`
/// nodes per channel when `redundancy_sprouting` is enabled so Stage 3 can evaluate and maintain a
/// causal-disjoint backup derivation and comparator (`Sub`, `Eqz`, fan-out `Split`s) without
/// starving siblings.
#[must_use]
pub const fn effective_max_nodes(num_channels: u16, growth_config: &GrowthConfig) -> usize {
    if num_channels <= 1 {
        return growth_config.max_nodes;
    }
    let tau_deep = growth_config.deepening_max_lag as usize;
    let stage3_allowance = if growth_config.redundancy_sprouting {
        tau_deep + COMPARATOR_PRIMITIVE_COUNT + 2
    } else {
        0
    };
    let floor = (2 * tau_deep + 8) + stage3_allowance;
    let per_channel = if growth_config.max_nodes > floor {
        growth_config.max_nodes
    } else {
        floor
    };
    (num_channels as usize).saturating_mul(per_channel)
}

fn port_cone_register_depth_rec(circuit: &Circuit, node: NodeId, on_path: &mut [bool]) -> usize {
    if on_path[node.index()] {
        return 0;
    }
    on_path[node.index()] = true;
    let self_reg = usize::from(matches!(
        circuit.nodes()[node.index()],
        Primitive::Delay { .. }
    ));
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let mut max_upstream = 0usize;
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node: dst_node, .. } = edge.dst
            && dst_node == node
        {
            let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
            let upstream = match edge.src {
                SignalSource::BoundaryIn(_) => hop_regs,
                SignalSource::NodeOut { node: src_node, .. } => {
                    if on_path[src_node.index()] {
                        0
                    } else {
                        hop_regs + port_cone_register_depth_rec(circuit, src_node, on_path)
                    }
                }
            };
            max_upstream = max_upstream.max(upstream);
        }
    }
    on_path[node.index()] = false;
    self_reg + max_upstream
}

/// Computes the maximum number of synchronous registers (`Primitive::Delay`, plus `edge.hops` in
/// `WireDelayMode::TicksPerHop`) along any simple path in `out_port`'s upstream cone.
#[must_use]
pub fn port_cone_register_depth(circuit: &Circuit, out_port: u16) -> usize {
    let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
    let mut on_path = vec![false; circuit.node_count()];
    let mut max_depth = 0usize;
    for edge in circuit.edges() {
        if edge.dst == SignalSink::BoundaryOut(out_port) {
            let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
            let depth = match edge.src {
                SignalSource::BoundaryIn(_) => hop_regs,
                SignalSource::NodeOut { node, .. } => {
                    hop_regs + port_cone_register_depth_rec(circuit, node, &mut on_path)
                }
            };
            max_depth = max_depth.max(depth);
        }
    }
    max_depth
}

/// Wake structural excision mode (`M3-E1` + `M3-E2` vs. unamended `M2b` baseline ablation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExcisionMode {
    /// Unified zero-free-parameter wake excision (`M3-E1` target-anchored reachability &
    /// `W_diag` ring-identity bypass + `M3-E2` verified local pass-through excision).
    #[default]
    VerifiedLocalExcision,
    /// Unamended `M2b` D1b.1 single-node zero-sensitivity and `Delay{init:0}` `!ever_nonzero`
    /// bypass (retained solely for `G3.5(a)` paired comparative ablation).
    BaselineD1b1,
}

/// Residual diagnostic statistical law (`DR #66`, `UMQ-2`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DiagnosticLaw {
    /// Width- & noise-consistent prequential KT / Dirichlet mixture test ($\Delta L_{\text{preq}} > 0$).
    #[default]
    PrequentialKt,
    /// Temporary M1 fixed-threshold scaffolding retained solely for Phase 2 before/after comparison.
    LegacyFixedScaffolding,
}

/// Residual representation exposed to the diagnostic coder (`G5.3b`, `DR #66`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ResidualFeedbackMode {
    /// Full $\mathbb{Z}_{2^k}$ ring residual $r_t = (y_t - \hat{y}_t) \bmod 2^k$.
    #[default]
    Graded,
    /// Coarsened binary match/mismatch indicator $\mathbf{1}[r_t \ne 0]$ (`G5.3b` ablation).
    BinaryMatchMismatch,
}

/// Growth thresholds and resource bounds used by an online M1 learner.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GrowthConfig {
    /// Number of post-juvenile symbols used for residual diagnostics.
    pub diagnostic_window: usize,
    /// Minimum number of ticks between structural growth attempts.
    pub sprout_interval: u64,
    /// Bias-corrected mutual-information threshold in bits (superseded under [`DiagnosticLaw::PrequentialKt`]).
    pub mi_threshold_bits: f64,
    /// Minimum discrete exact-match gain over predicting residual zero (superseded under [`DiagnosticLaw::PrequentialKt`]).
    pub min_match_gain: usize,
    /// Residual diagnostic statistical law (`PrequentialKt` default).
    #[serde(default)]
    pub diagnostic_law: DiagnosticLaw,
    /// Residual representation exposed to diagnostics (`Graded` default; `BinaryMatchMismatch` for `G5.3b`).
    #[serde(default)]
    pub residual_feedback_mode: ResidualFeedbackMode,
    /// Maximum number of live substrate nodes (compute guardrail).
    pub max_nodes: usize,
    /// Pre-registered upper bound on reactive causal input/output lags $\tau_{\max}$.
    pub max_reactive_lag: u8,
    /// Pre-registered upper bound on progressive deepening lag search (default `12`).
    pub deepening_max_lag: u8,
    /// Pre-registered cap on ranked passing candidate feature groups evaluated per sprout.
    pub candidate_feature_cap: usize,
    /// Pre-registered minimum autonomous delay-ring period.
    pub min_ring_period: usize,
    /// Pre-registered maximum autonomous delay-ring period.
    pub max_ring_period: usize,
    /// Counterfactual sensitivity sample budget per tick when $k > 4$ (exact below).
    pub sensitivity_sample_count: usize,
    /// Enable Stage 3 causal-disjoint redundancy sprouting and comparator formation (`M2b`).
    #[serde(default = "default_redundancy_sprouting")]
    pub redundancy_sprouting: bool,
    /// Wake structural excision policy (`M3-E1` + `M3-E2` vs. `BaselineD1b1` ablation).
    #[serde(default)]
    pub excision_mode: ExcisionMode,
    /// Wake–sleep schedule (`SleepSchedule::None` by default for backward-identical `I1` runs).
    #[serde(default)]
    pub sleep_schedule: SleepSchedule,
    /// Optional M4a-0 descriptive sensitivity override for $W_{\text{sleep}}$ (`None` uses $W_{\text{obs}}$).
    #[serde(default)]
    pub sleep_window_override: Option<u64>,
    /// Opt-in M4b macro consolidation during sleep (`false` by default for 100% pre-M4b parity).
    #[serde(default)]
    pub consolidation_enabled: bool,
    /// Deterministic explorer/e-graph search and proof budget used when `consolidation_enabled` is `true`.
    #[serde(default)]
    pub explorer_config: crate::structural::egraph::ExplorerConfig,
    /// Opt-in M4c persistent [`crate::metrics::mdl::AxiomLibrary`] survival, wake macro-sprouting, and $W_{\text{obs}}$ retirement (`false` by default for M4b parity).
    #[serde(default)]
    pub palette_transfer_enabled: bool,
    /// Opt-in M5 W2 heterogeneous per-port/per-node widths and `TRUNC`/`EXT` sprouting (`false` by default for pre-W2 bit-identical parity).
    #[serde(default)]
    pub heterogeneous_width_enabled: bool,
}

const fn default_redundancy_sprouting() -> bool {
    true
}

impl Default for GrowthConfig {
    fn default() -> Self {
        Self {
            diagnostic_window: 64,
            sprout_interval: 32,
            mi_threshold_bits: 0.05,
            min_match_gain: 4,
            diagnostic_law: DiagnosticLaw::PrequentialKt,
            residual_feedback_mode: ResidualFeedbackMode::Graded,
            max_nodes: 32,
            max_reactive_lag: 3,
            deepening_max_lag: 12,
            candidate_feature_cap: 6,
            min_ring_period: 2,
            max_ring_period: 6,
            sensitivity_sample_count: 8,
            redundancy_sprouting: true,
            excision_mode: ExcisionMode::VerifiedLocalExcision,
            sleep_schedule: SleepSchedule::None,
            sleep_window_override: None,
            consolidation_enabled: false,
            explorer_config: crate::structural::egraph::ExplorerConfig::default(),
            palette_transfer_enabled: false,
            heterogeneous_width_enabled: false,
        }
    }
}

impl GrowthConfig {
    /// Returns whether all growth limits and search bounds are usable.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let legacy_thresholds_ok = self.diagnostic_law == DiagnosticLaw::PrequentialKt
            || (self.mi_threshold_bits.is_finite()
                && self.mi_threshold_bits >= 0.0
                && self.min_match_gain > 0);
        self.diagnostic_window >= 2
            && self.sprout_interval > 0
            && legacy_thresholds_ok
            && self.max_nodes > 0
            && self.max_reactive_lag >= 1
            && self.deepening_max_lag >= self.max_reactive_lag
            && usize::from(self.deepening_max_lag) <= self.diagnostic_window / 2
            && self.candidate_feature_cap >= 1
            && self.min_ring_period >= 2
            && self.max_ring_period >= self.min_ring_period
            && self.sensitivity_sample_count >= 1
            && self.sleep_window_override.is_none_or(|w| w > 0)
    }
}

/// A time-aligned causal feature considered for predicting the residual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidualFeature {
    /// Stable source label, used for deterministic tie-breaking and reports.
    pub name: String,
    /// Symbol trace aligned with `residuals`.
    pub values: Vec<u64>,
}

/// Mutual information and discrete correction gain for one feature or feature pair.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureScore {
    /// Indices into the supplied feature list.
    pub feature_indices: Vec<usize>,
    /// Uncorrected plug-in mutual information.
    pub mutual_information_bits: f64,
    /// Miller–Madow corrected mutual information.
    pub corrected_mutual_information_bits: f64,
    /// Match-count gain over predicting residual zero independently per feature value.
    pub match_gain: usize,
    /// Number of ticks on which this feature directly matches the residual.
    pub direct_matches: usize,
}

/// Summary of residual bias, entropy, autocorrelation, and predictive features.
#[derive(Clone, Debug, PartialEq)]
pub struct ResidualDiagnostics {
    /// Number of symbols in the analyzed window.
    pub sample_count: usize,
    /// Empirical residual entropy in bits.
    pub residual_entropy_bits: f64,
    /// Most frequent non-zero residual and its excess count over zero, when significant.
    pub constant_offset: Option<(u64, usize)>,
    /// Whether all residuals are zero.
    pub zero_error: bool,
    /// Mutual information between the residual and its lags `1..=config.max_reactive_lag`.
    pub lagged_mutual_information_bits: Vec<f64>,
    /// Best singleton or pair candidate, selected deterministically.
    pub best_feature: Option<FeatureScore>,
    /// Secondary candidate (second index of pair, or highest-scoring distinct singleton).
    pub secondary_feature: Option<FeatureScore>,
    /// Top candidate feature groups clearing the growth guards.
    pub candidate_features: Vec<FeatureScore>,
    /// Whether candidate features were truncated by the candidate cap.
    pub candidate_list_truncated: bool,
    /// Whether a non-zero constant offset or feature clears the growth guards.
    pub growth_criterion_met: bool,
}

/// Audited node-evaluation counters recorded during candidate growth replay and survival checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GrowthEvalAudit {
    pub candidate_replay_node_evals: u64,
    pub sensitivity_node_evals: u64,
    pub max_additional_node_evals: Option<u64>,
    pub budget_cap_hit: bool,
}

impl GrowthEvalAudit {
    #[must_use]
    pub fn total_evals(&self) -> u64 {
        self.candidate_replay_node_evals
            .saturating_add(self.sensitivity_node_evals)
    }

    #[must_use]
    pub fn can_afford(&self, additional: u64) -> bool {
        self.max_additional_node_evals
            .is_none_or(|cap| self.total_evals().saturating_add(additional) <= cap)
    }

    pub fn try_reserve_replay(&mut self, additional: u64) -> bool {
        if !self.can_afford(additional) {
            self.budget_cap_hit = true;
            return false;
        }
        self.candidate_replay_node_evals =
            self.candidate_replay_node_evals.saturating_add(additional);
        true
    }
}

/// Deterministic coarse reason recorded when a candidate motif is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CandidateRejectionReason {
    TransferUnavailable,
    PredictionError,
    MacroBindingUnavailable,
    ConeInvariant,
    PrimingUnavailable,
    CandidateCompilation,
    OtherPortRegression,
    ComparatorRegression,
    CandidateExecution,
    DebtAmortization,
    NonPositiveFlux,
    MdlNotImproved,
    Survival,
}

/// Per-port candidate-rejection and pruning attribution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CandidateRejectionTelemetry {
    pub total: u64,
    pub after_observed_disagreement: u64,
    pub transfer_unavailable: u64,
    pub prediction_error: u64,
    pub macro_binding_unavailable: u64,
    pub cone_invariant: u64,
    pub priming_unavailable: u64,
    pub candidate_compilation: u64,
    pub other_port_regression: u64,
    pub comparator_regression: u64,
    pub candidate_execution: u64,
    pub debt_amortization: u64,
    pub non_positive_flux: u64,
    pub mdl_not_improved: u64,
    pub survival: u64,
    /// Stage-3/pruning rejection where a more specific reason is unavailable.
    pub no_admissible_candidate: u64,
}

impl CandidateRejectionTelemetry {
    fn record(&mut self, reason: CandidateRejectionReason, observed_disagreement: bool) {
        self.total += 1;
        if observed_disagreement {
            self.after_observed_disagreement += 1;
        }
        match reason {
            CandidateRejectionReason::TransferUnavailable => self.transfer_unavailable += 1,
            CandidateRejectionReason::PredictionError => self.prediction_error += 1,
            CandidateRejectionReason::MacroBindingUnavailable => {
                self.macro_binding_unavailable += 1;
            }
            CandidateRejectionReason::ConeInvariant => self.cone_invariant += 1,
            CandidateRejectionReason::PrimingUnavailable => self.priming_unavailable += 1,
            CandidateRejectionReason::CandidateCompilation => self.candidate_compilation += 1,
            CandidateRejectionReason::OtherPortRegression => self.other_port_regression += 1,
            CandidateRejectionReason::ComparatorRegression => self.comparator_regression += 1,
            CandidateRejectionReason::CandidateExecution => self.candidate_execution += 1,
            CandidateRejectionReason::DebtAmortization => self.debt_amortization += 1,
            CandidateRejectionReason::NonPositiveFlux => self.non_positive_flux += 1,
            CandidateRejectionReason::MdlNotImproved => self.mdl_not_improved += 1,
            CandidateRejectionReason::Survival => self.survival += 1,
        }
    }

    pub(crate) fn add(&mut self, other: &Self) {
        self.total += other.total;
        self.after_observed_disagreement += other.after_observed_disagreement;
        self.transfer_unavailable += other.transfer_unavailable;
        self.prediction_error += other.prediction_error;
        self.macro_binding_unavailable += other.macro_binding_unavailable;
        self.cone_invariant += other.cone_invariant;
        self.priming_unavailable += other.priming_unavailable;
        self.candidate_compilation += other.candidate_compilation;
        self.other_port_regression += other.other_port_regression;
        self.comparator_regression += other.comparator_regression;
        self.candidate_execution += other.candidate_execution;
        self.debt_amortization += other.debt_amortization;
        self.non_positive_flux += other.non_positive_flux;
        self.mdl_not_improved += other.mdl_not_improved;
        self.survival += other.survival;
        self.no_admissible_candidate += other.no_admissible_candidate;
    }
}

/// Telemetry counters for structural growth guardrails and search horizons.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SproutTelemetry {
    /// Count of sprout or ring proposals blocked by `max_nodes`.
    pub sprout_blocked_max_nodes: u64,
    /// Count of rejected candidates whose required observation window exceeded `obs_window`.
    pub candidate_undecidable: u64,
    /// Count of candidate feature lists truncated by `candidate_feature_cap`.
    pub candidate_list_truncated: u64,
    /// Count of diagnostic checks where `max_reactive_lag` excluded a predictive longer lag or yielded no motif.
    pub lag_horizon_bound: u64,
    /// Count of autonomous ring checks where `max_ring_period` excluded an MDL-improving longer ring.
    pub ring_period_bound: u64,
    /// Count of progressive lag-deepening band evaluations entered.
    pub lag_deepening_steps: u64,
    /// Count of replay evaluation proposals stopped by any compute budget or cap.
    ///
    /// Always equals the sum of the four per-source counters below (F10 attribution).
    pub sprout_budget_exhausted: u64,
    /// Share of `sprout_budget_exhausted` refused by the replay `TickBudget` / per-port slice.
    #[serde(default)]
    pub replay_budget_exhausted: u64,
    /// Share of `sprout_budget_exhausted` refused by a stage-2/stage-3 `GrowthEvalAudit` cap.
    #[serde(default)]
    pub eval_cap_exhausted: u64,
    /// Share of `sprout_budget_exhausted` refused by the learner's equal-compute episode envelope.
    #[serde(default)]
    pub episode_envelope_exhausted: u64,
    /// Share of `sprout_budget_exhausted` refused by a wake/sleep structural-edit affordability cap.
    #[serde(default)]
    pub surgery_cap_exhausted: u64,
    /// Count of macro candidate evaluations attempted across Stage 2 and Stage 3.
    #[serde(default)]
    pub macro_sprout_attempts: u64,
    /// Total `1:1` expanded-primitive evaluations charged during macro candidate screening/replay.
    #[serde(default)]
    pub macro_candidate_evals: u64,
    /// Candidate rejection/pruning reasons and observed-disagreement attribution.
    #[serde(default)]
    pub candidate_rejections: Option<CandidateRejectionTelemetry>,
}

impl Default for SproutTelemetry {
    fn default() -> Self {
        Self {
            sprout_blocked_max_nodes: 0,
            candidate_undecidable: 0,
            candidate_list_truncated: 0,
            lag_horizon_bound: 0,
            ring_period_bound: 0,
            lag_deepening_steps: 0,
            sprout_budget_exhausted: 0,
            replay_budget_exhausted: 0,
            eval_cap_exhausted: 0,
            episode_envelope_exhausted: 0,
            surgery_cap_exhausted: 0,
            macro_sprout_attempts: 0,
            macro_candidate_evals: 0,
            candidate_rejections: Some(CandidateRejectionTelemetry::default()),
        }
    }
}

/// Limit that refused a replay evaluation and incremented `sprout_budget_exhausted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetExhaustionSource {
    /// `TickBudget::try_consume` refusal, including the per-port replay budget slice.
    ReplayBudget,
    /// `GrowthEvalAudit` stage-2/stage-3 node-eval cap refusal.
    EvalCap,
    /// Learner equal-compute `episode_node_eval_envelope` refusal, including comparator-handoff
    /// and circuit-edit affordability checks (`can_afford_circuit_edit`).
    EpisodeEnvelope,
    /// Wake/sleep `surgery_audit` structural-edit cap refusal.
    SurgeryCap,
}

impl SproutTelemetry {
    pub(crate) fn record_candidate_rejection(
        &mut self,
        reason: CandidateRejectionReason,
        observed_disagreement: bool,
    ) {
        self.candidate_rejections
            .get_or_insert_with(CandidateRejectionTelemetry::default)
            .record(reason, observed_disagreement);
    }

    pub fn add_observations(&mut self, other: &Self) {
        self.sprout_blocked_max_nodes += other.sprout_blocked_max_nodes;
        self.candidate_undecidable += other.candidate_undecidable;
        self.candidate_list_truncated += other.candidate_list_truncated;
        self.lag_horizon_bound += other.lag_horizon_bound;
        self.ring_period_bound += other.ring_period_bound;
        self.lag_deepening_steps += other.lag_deepening_steps;
        self.add_budget_exhausted(other);
        self.macro_sprout_attempts += other.macro_sprout_attempts;
        self.macro_candidate_evals += other.macro_candidate_evals;
        if let Some(other_rejections) = other.candidate_rejections {
            self.candidate_rejections
                .get_or_insert_with(CandidateRejectionTelemetry::default)
                .add(&other_rejections);
        }
    }

    /// Records one budget refusal, attributing it to `source`.
    pub fn record_budget_exhausted(&mut self, source: BudgetExhaustionSource) {
        self.sprout_budget_exhausted += 1;
        match source {
            BudgetExhaustionSource::ReplayBudget => self.replay_budget_exhausted += 1,
            BudgetExhaustionSource::EvalCap => self.eval_cap_exhausted += 1,
            BudgetExhaustionSource::EpisodeEnvelope => self.episode_envelope_exhausted += 1,
            BudgetExhaustionSource::SurgeryCap => self.surgery_cap_exhausted += 1,
        }
        debug_assert!(self.budget_exhausted_split_consistent());
    }

    /// Adds `other`'s budget-exhaustion total and per-source split into `self`.
    pub fn add_budget_exhausted(&mut self, other: &Self) {
        self.sprout_budget_exhausted += other.sprout_budget_exhausted;
        self.replay_budget_exhausted += other.replay_budget_exhausted;
        self.eval_cap_exhausted += other.eval_cap_exhausted;
        self.episode_envelope_exhausted += other.episode_envelope_exhausted;
        self.surgery_cap_exhausted += other.surgery_cap_exhausted;
        debug_assert!(self.budget_exhausted_split_consistent());
    }

    /// Returns whether `sprout_budget_exhausted` equals the sum of its per-source counters.
    #[must_use]
    pub const fn budget_exhausted_split_consistent(&self) -> bool {
        self.sprout_budget_exhausted
            == self.replay_budget_exhausted
                + self.eval_cap_exhausted
                + self.episode_envelope_exhausted
                + self.surgery_cap_exhausted
    }
}

/// Invalid or dimensionally inconsistent residual diagnostics input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrowthError {
    /// Residual or feature traces are empty.
    EmptyTrace,
    /// At least one feature trace does not align with the residual trace.
    TraceLengthMismatch,
    /// Growth thresholds or node limits are invalid.
    InvalidConfig,
    /// Transferred axiom library failed validation or mode compatibility.
    InvalidAxiomLibrary(String),
}

impl std::fmt::Display for GrowthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyTrace => write!(f, "residual diagnostic traces must not be empty"),
            Self::TraceLengthMismatch => {
                write!(f, "residual and feature traces must have equal lengths")
            }
            Self::InvalidConfig => write!(f, "residual growth configuration is invalid"),
            Self::InvalidAxiomLibrary(reason) => {
                write!(f, "transferred axiom library is invalid: {reason}")
            }
        }
    }
}

impl std::error::Error for GrowthError {}

/// A causal signal source considered for residual prediction.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceFeature {
    /// Direct boundary input `in:c`.
    BoundaryIn(u16),
    /// Live internal node output `node:{id}:{port}`.
    NodeOut { node: NodeId, port: u8 },
    /// Virtual causal delay of boundary input `lag_in:{c}:{tau}`.
    LagIn { channel: u16, tau: u8 },
    /// Virtual causal delay of current prediction `lag_yhat:{p}:{tau}`.
    LagYhat { port: u16, tau: u8 },
    /// Virtual causal delay of residual `lag_res:{p}:{tau}`.
    LagRes { port: u16, tau: u8 },
}

/// Specification for an atomic [`MacroNode::Call`] candidate with bound input signals (`M4c §4.4`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroCallSpec {
    pub macro_id: usize,
    pub output_idx: u16,
    pub input_bindings: Vec<SourceFeature>,
}

/// Binary combiner operation used by macro-extended wake candidates (`M4c §4.4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroCombineOp {
    Add,
    Sub,
    Mul,
}

/// A candidate micro-motif in Level-0 bank $\mathcal{K}(u_1, u_2)$ (Charter §3.3 & M1b §4.3)
/// or transferred atomic macro bank (`M4c §4.4`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateMotif {
    // 1. Unary / Direct Receptors
    Identity(SourceFeature),
    Eqz(SourceFeature),
    // 2. Binary & Self-Interaction
    AddSelf(SourceFeature),
    AddPair(SourceFeature, SourceFeature),
    SubPair(SourceFeature, SourceFeature),
    MulPair(SourceFeature, SourceFeature),
    // 3. Constant-Loop & Shifted/Scaled Motifs
    ConstLoop(u64),
    AddConst(SourceFeature, u64),
    Affine(SourceFeature, u64, u64),
    EqzAddConst(SourceFeature, u64),
    NegAddConst(SourceFeature, u64),
    Neg(SourceFeature),
    ScaleEqz(SourceFeature, u64),
    // 4. Nonlinear Interaction Motifs
    AddEqz(SourceFeature, SourceFeature),
    MulEqz(SourceFeature, SourceFeature),
    MulEqzPair(SourceFeature, SourceFeature),
    // 5. Palette-Transferred Atomic Macro Motifs (M4c §4.4)
    MacroCall {
        macro_id: usize,
        output_idx: u16,
        input_bindings: Vec<SourceFeature>,
    },
    MacroEqz(MacroCallSpec),
    MacroBinOpFeature {
        op: MacroCombineOp,
        call: MacroCallSpec,
        feature: SourceFeature,
        eqz_call: bool,
        call_on_rhs: bool,
    },
    MacroComposeSequential {
        outer_macro_id: usize,
        outer_output_idx: u16,
        inner: MacroCallSpec,
        inner_target_input: u16,
        other_bindings: Vec<SourceFeature>,
    },
    MacroBinOpPair {
        op: MacroCombineOp,
        lhs: MacroCallSpec,
        rhs: MacroCallSpec,
    },
}

impl CandidateMotif {
    /// Returns `true` iff this motif invokes at least one palette macro call.
    #[must_use]
    pub const fn is_macro_motif(&self) -> bool {
        matches!(
            self,
            Self::MacroCall { .. }
                | Self::MacroEqz(_)
                | Self::MacroBinOpFeature { .. }
                | Self::MacroComposeSequential { .. }
                | Self::MacroBinOpPair { .. }
        )
    }
}

/// Rolling buffer of post-juvenile frames for residual diagnosis and feature extraction.
#[derive(Clone, Debug)]
pub struct DiagnosticBuffer {
    pub capacity: usize,
    pub inputs: Vec<Vec<u64>>,
    pub truth: Vec<Vec<u64>>,
    pub predictions: Vec<Vec<u64>>,
    pub residuals: Vec<Vec<u64>>,
    pub node_outputs: Vec<Vec<u64>>,
    pub counterfactual_sensitivity: Vec<Vec<bool>>,
    pub pre_step_snapshots: Vec<Option<(u64, Vec<u64>)>>,
}

/// Accepted candidate circuit paired with its diagnostic-window mismatch count and ranking score.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoredSproutProposal {
    /// Staged circuit containing the proposed motif.
    pub circuit: Circuit,
    /// Replay mismatch count on `out_port` over the diagnostic window.
    pub e_cand: usize,
    /// Uniform horizon-adjusted MDL ranking score (`l_cand + rank_scale * facts_cand`).
    pub j_cand: f64,
    /// Unified per-node debt-amortization juvenile maturation horizon (`M2B-B1`).
    pub effective_juvenile_ticks: u32,
    /// Optional [`PaletteCircuit`] carrying newly sprouted `MacroNode::Call` sites.
    pub palette_circuit: Option<PaletteCircuit>,
    /// Number of newly sprouted `MacroNode::Call` nodes added by this proposal.
    pub macro_calls_added: u64,
}

/// Autonomous delay ring proposal under channel noise (§4.5).
#[derive(Clone, Debug, PartialEq)]
pub struct AutonomousRingProposal {
    /// Staged circuit containing the autonomous delay ring.
    pub candidate_circuit: Circuit,
    /// Node survival map from pre-edit circuit nodes (`None` for replaced `out_port` cone nodes).
    pub old_to_new: Vec<Option<NodeId>>,
    /// Explicit `Delay` node IDs in `candidate_circuit` forming the period-`p` ring (`0..period`).
    pub ring_delay_nodes: Vec<NodeId>,
    /// Period of the delay ring.
    pub period: usize,
    /// Learned clean symbol template for the cycle.
    pub template: Vec<u64>,
}

/// Admissible Stage 3 causal-disjoint redundancy proposal (`M2B-D2`).
#[derive(Clone, Debug)]
pub struct RedundancySproutProposal {
    /// Complete staged circuit containing `alt`, `SUB`, `EQZ`, and comparator fan-out `Split`.
    pub circuit: Circuit,
    /// Node identity mapping from pre-sprout circuit (`0..old_node_count`) to `circuit`.
    pub old_to_new: Vec<Option<NodeId>>,
    /// Newly added `Primitive::Sub` node (`in(0) = primary`, `in(1) = alt`).
    pub sub_node: NodeId,
    /// Newly added `Primitive::Eqz` node (`in(0) = sub_node`).
    pub eqz_node: NodeId,
    /// Non-comparator nodes newly added for `alt` (plus any inserted `Split`).
    pub new_nodes: Vec<NodeId>,
    /// Register depth $d_{\text{alt}}$ of the `alt` cone feeding `sub_node.in(1)`.
    pub d_alt: usize,
    /// Mean Wake causal share sum $Z_{\text{alt}}$ over settled diagnostic ticks.
    pub z_alt: f64,
    /// Derived comparator juvenile maturation ticks from [`effective_comparator_juvenile_ticks`].
    pub effective_juvenile_ticks: u32,
    /// Channel bitmask of the primary derivation feeding `BoundaryOut(target_port)`.
    pub primary_channel_mask: u64,
    /// Channel bitmask of the newly proposed `alt` derivation (`0` if autonomous).
    pub alt_channel_mask: u64,
    /// Non-comparator diagnostic mismatches of `alt` over `W_diag`.
    pub e_alt_diag: usize,
    /// Objective MDL score $J_{\text{cand}}$ of `alt` over the replay window.
    pub j_cand: f64,
    /// Tier (`1` = channel-disjoint $C_{\text{alt}} \cap C_{\text{primary}} = \emptyset$, `2` = disjoint lag/state).
    pub tier: u8,
    /// Populated when `alt` is an autonomous delay-ring backup: `(period, template, delay_nodes)`.
    pub autonomous_ring: Option<(usize, Vec<u64>, Vec<NodeId>)>,
    /// Populated when splicing a comparator in `TicksPerHop` inserted a `Split` on an autonomous primary cycle.
    pub primary_tph_split: Option<NodeId>,
    /// Optional [`PaletteCircuit`] carrying newly sprouted `MacroNode::Call` sites for `alt`.
    pub palette_circuit: Option<PaletteCircuit>,
    /// Number of newly sprouted `MacroNode::Call` nodes added by `alt`.
    pub macro_calls_added: u64,
}

#[cfg(test)]
mod phase2a_tests {
    use super::*;

    #[test]
    fn growth_config_palette_transfer_defaults_false_and_serde_backward_compatible() {
        let def = GrowthConfig::default();
        assert!(!def.palette_transfer_enabled);
        let legacy: GrowthConfig = serde_json::from_str("{}").expect("empty JSON deserializes");
        assert!(!legacy.palette_transfer_enabled);
    }
}
