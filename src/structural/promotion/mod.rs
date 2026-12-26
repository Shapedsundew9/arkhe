//! Charter §4.3 macro promotion gatekeeper, 4-term epistemic MDL ledger, and archive builder.
//!
//! Strictly pure structural + MDL logic (`R8`: zero oracle or verification-harness imports).
//! Enforces all 4 Charter §4.3 promotion gates atomically prior to any `EditableCircuit` surgery:
//! 1. Loopback unrefuted (`segment_loopback_disagreements == 0`; suspended comparator != agreeing).
//! 2. Wake-buffer / free-run fact stats recorded cleanly (and S-B KT check when grounded).
//! 3. Strict 4-term savings `B = L_before - L_after > 0` on identical `FactBuffer` frames and scorer
//!    state across `(L_palette, L_circuit|palette, L_facts|circuit, L_corroboration|circuit)`.
//! 4. Independent equivalence certificates (combinational `2^(k*m)` or reset+live finite
//!    product-state bisimulation) + disjointness + causal-support invariance + isolated private
//!    registers per call + zero comparator drop/duplication.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::metrics::mdl::{AxiomEntry, AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{
    MacroDef, MacroNode, PaletteCircuit, PointForecastScorer, SubgraphInstance,
    circuit_code_bits_with_tax, expand_macros_to_primitives, palette_circuit_code_bits_with_tax,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::economy::{ComparatorSite, RewardMode, score_with_reward_mode};
use crate::structural::egraph::{
    AXIOM_SET_VERSION, ConsolidationWorkRates, EGraphMacroProposal, ExplorerConfig,
    ExplorerDerivationKind, ExplorerTelemetry, HierarchicalMacroProposal, HostConeRole,
    explore_h7_macro_proposals_budgeted_with_gate1, explore_level2_hierarchical_proposals_budgeted,
};
use crate::structural::graph_edit::cone_channel_mask;
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec,
    ProofOutcome, certify_and_seal_equivalence_with_isomorphism, check_equivalence_certificate,
    extract_reset_registers, map_subcircuit_registers_to_host,
    search_compatible_live_state_for_lhs_metered_with_isomorphism,
    verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::sleep::FactBuffer;
use crate::structural::surgery::{EditableCircuit, port_is_cone_mature, register_mapping};
use crate::substrate::{Circuit, Edge, NodeId, ScalarState, SignalSink, SignalSource};

const LEDGER_TOL_BITS: f64 = 1e-9;

/// Cumulative metered telemetry across consolidation attempts on an [`crate::structural::ArkheLearner`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsolidationTelemetry {
    /// Cumulative deterministic explorer / e-graph counters across sleep segments.
    pub explorer: ExplorerTelemetry,
    /// Calls to the promotion evaluator, including segment-level rejections before exploration.
    pub promotion_evaluations: u64,
    /// Evaluations returning a gate-passing winner, before any attempt to apply the edit.
    pub promotion_evaluations_accepted: u64,
    /// Proposals actually checked by the candidate gates (not generated or skipped proposals).
    pub promotion_candidates_checked: u64,
    /// Gate (i) segment rejections caused by an observed loopback disagreement.
    /// This is a subset of `promotions_rejected_gate1_loopback`.
    pub promotions_rejected_observed_disagreement: u64,
    /// Segment gate (i) rejected for lack of an active agreeing or grounded route.
    pub promotion_segment_no_agreement: u64,
    /// Candidate gate (i) rejections, by observed condition; these can overlap.
    pub promotion_candidate_ungrounded_or_immature: u64,
    pub promotion_candidate_suspended_or_voided: u64,
    pub promotion_candidate_no_route_agreement: u64,
    /// Segment gate (ii) rejections, by condition.
    pub promotion_empty_fact_buffer: u64,
    pub promotion_sb_kt_mismatch_or_missing: u64,
    /// Evaluations whose exploration completed without a proposal.
    pub promotion_no_proposals: u64,
    /// Generated proposals skipped without gate evaluation.
    pub promotion_candidates_skipped_existing_call: u64,
    pub promotion_candidates_skipped_prior_winner: u64,
    /// Candidate MDL encoding errors, included in the legacy gate (iii) nonpositive counter.
    pub promotions_rejected_mdl_encoding: u64,
    /// Non-finite candidate savings, also included in the legacy nonpositive counter.
    pub promotions_rejected_nonfinite_mdl: u64,
    /// Candidate could not compile its original host circuit.
    pub promotions_rejected_host_compile: u64,
    /// Evaluation stopped because a recorded replay input was unavailable.
    pub promotion_missing_replay_input: u64,
    /// Evaluation stopped because a recorded replay fact was unavailable.
    pub promotion_missing_replay_fact: u64,
    /// Evaluation stopped because the pre-promotion MDL could not be encoded.
    pub promotion_before_mdl_encoding_failed: u64,
    /// Gate-passing winner could not be applied within the remaining episode budget.
    pub promotion_apply_budget_rejected: u64,
    /// Gate-passing winner failed the atomic edit.
    pub promotion_apply_failed: u64,
    /// Total H7 macro candidates generated by the explorer.
    pub proposals_generated: u64,
    /// Winners returned by the evaluator, corrected on failure by the learner when applying them.
    pub promotions_committed: u64,
    /// Rejected at §4.3 Gate (i): loopback disagreement or suspended comparator on promoted route.
    pub promotions_rejected_gate1_loopback: u64,
    /// Rejected at §4.3 Gate (ii): missing wake buffer stats or failed S-B KT match.
    pub promotions_rejected_gate2_fact_stats: u64,
    /// Rejected at §4.3 Gate (iii): `B = L_before - L_after <= 0` (e.g. single-call debt).
    pub promotions_rejected_gate3_nonpositive_b: u64,
    /// Rejected at §4.3 Gate (iii): substitution altered `L(facts|circuit)` or `L(corroboration|circuit)`.
    pub promotions_rejected_gate3_data_invariant: u64,
    /// Rejected at §4.3 Gate (iv): comparator/causal mismatch, channel support drift, or shared-state/dup-corr violation.
    pub promotions_rejected_gate4_causal_or_shared_state: u64,
    /// Rejected because host live registers had no bisimilar canonical macro state.
    pub promotions_rejected_unmappable_state: u64,
    /// Rejected because independent proof checker returned `Refuted`, `Unknown`, or `Incompatible`.
    pub promotions_rejected_proof: u64,
    /// Rejected specifically because proof checker exhausted budget (`ProofOutcome::Unknown`).
    pub promotions_rejected_proof_unknown: u64,
    /// Wake synchronous steps executed atomically over a promoted [`PaletteCircuit`].
    pub atomic_wake_steps_executed: u64,
    /// Expanded primitive node evaluations charged during promoted atomic wake execution.
    pub expanded_primitive_evals_in_wake: u64,
    /// Count of sleep consolidation attempts halted cleanly due to wake node-eval budget exhaustion (`G4B.1`).
    #[serde(default)]
    pub consolidation_budget_exhausted: u64,
    /// Total consolidation work debited against Arm C wake node-eval allowance (`G4B.1`).
    #[serde(default)]
    pub consolidation_node_evals: u64,
    /// Raw simulated node transitions during live-state bisimulation search.
    #[serde(default)]
    pub live_state_search_node_steps: u64,
    /// Raw simulated node transitions during 4-term MDL before/after replay checks.
    #[serde(default)]
    pub mdl_replay_node_steps: u64,
    /// Raw host graph ops evaluated during §4.3 Gate(i)/(iv) route/channel walks.
    #[serde(default)]
    pub gate_check_graph_ops: u64,
    /// Frozen conservative conversion rates from consolidation operations into node-evals (`G4B.1`).
    #[serde(default)]
    pub work_rates: ConsolidationWorkRates,
    /// Cones rejected by the §4.4 Markov-blanket admission filter across consolidation attempts (`M4c`).
    #[serde(default)]
    pub cones_rejected_markov_blanket: u64,
    /// Calls of the learner's promotion exclusion gate (DR #70.18). Like the four counters
    /// below, never serialized: retained reports are unchanged.
    #[serde(skip)]
    pub promotion_gate_calls: u64,
    /// Gate calls made while some port had a stored or a pending counterexample entry.
    #[serde(skip)]
    pub promotion_gate_calls_with_entry: u64,
    /// Gate calls rejected because a candidate cone is an excluded law.
    #[serde(skip)]
    pub promotion_gate_rejected_excluded: u64,
    /// Gate calls rejected because a port's entry still waits for its tail.
    #[serde(skip)]
    pub promotion_gate_rejected_pending: u64,
    /// Gate calls rejected because a replay did not fit under the node-eval envelope.
    #[serde(skip)]
    pub promotion_gate_rejected_unpaid: u64,
}

/// Exact 4-term Charter §3.4 & §4.3 epistemic MDL comparison on identical wake data and scorers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FourTermMdlLedger {
    /// Whether `SPLIT` two-output wire tax was applied in code length calculation.
    pub split_code_tax: bool,
    /// `L(palette)` before promotion (`0.0` when promoting from Level-0).
    pub l_palette_before_bits: f64,
    /// `L(circuit | palette)` before promotion.
    pub l_circuit_given_palette_before_bits: f64,
    /// Prequential residual code length `L(facts | circuit)` before promotion.
    pub l_facts_given_circuit_before_bits: f64,
    /// Comparator corroboration code length `L(corroboration | circuit)` before promotion.
    pub l_corroboration_given_circuit_before_bits: f64,
    /// Sum of the 4 before-terms in bits.
    pub l_total_before_bits: f64,
    /// `L(palette)` after promotion.
    pub l_palette_after_bits: f64,
    /// `L(circuit | palette)` after promotion.
    pub l_circuit_given_palette_after_bits: f64,
    /// Prequential residual code length `L(facts | circuit)` after promotion.
    pub l_facts_given_circuit_after_bits: f64,
    /// Comparator corroboration code length `L(corroboration | circuit)` after promotion.
    pub l_corroboration_given_circuit_after_bits: f64,
    /// Sum of the 4 after-terms in bits.
    pub l_total_after_bits: f64,
    /// Exact net savings `B = L_before - L_after` (must be strictly `> 0.0` to promote).
    pub savings_b_bits: f64,
    /// True iff both `L(facts | circuit)` and `L(corroboration | circuit)` are invariant (`<= 1e-9`).
    pub data_terms_invariant: bool,
}

impl FourTermMdlLedger {
    /// Constructs and validates consistency of all 4 before/after MDL terms.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn from_components(
        split_code_tax: bool,
        l_palette_before_bits: f64,
        l_circuit_given_palette_before_bits: f64,
        l_facts_given_circuit_before_bits: f64,
        l_corroboration_given_circuit_before_bits: f64,
        l_palette_after_bits: f64,
        l_circuit_given_palette_after_bits: f64,
        l_facts_given_circuit_after_bits: f64,
        l_corroboration_given_circuit_after_bits: f64,
    ) -> Self {
        let l_total_before_bits = l_palette_before_bits
            + l_circuit_given_palette_before_bits
            + l_facts_given_circuit_before_bits
            + l_corroboration_given_circuit_before_bits;
        let l_total_after_bits = l_palette_after_bits
            + l_circuit_given_palette_after_bits
            + l_facts_given_circuit_after_bits
            + l_corroboration_given_circuit_after_bits;
        let data_terms_invariant =
            (l_facts_given_circuit_after_bits - l_facts_given_circuit_before_bits).abs()
                <= LEDGER_TOL_BITS
                && (l_corroboration_given_circuit_after_bits
                    - l_corroboration_given_circuit_before_bits)
                    .abs()
                    <= LEDGER_TOL_BITS;
        Self {
            split_code_tax,
            l_palette_before_bits,
            l_circuit_given_palette_before_bits,
            l_facts_given_circuit_before_bits,
            l_corroboration_given_circuit_before_bits,
            l_total_before_bits,
            l_palette_after_bits,
            l_circuit_given_palette_after_bits,
            l_facts_given_circuit_after_bits,
            l_corroboration_given_circuit_after_bits,
            l_total_after_bits,
            savings_b_bits: l_total_before_bits - l_total_after_bits,
            data_terms_invariant,
        }
    }
}

/// Charter §4.3 Gate (i): unrefuted loopback comparator evidence in the sleep segment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopbackGateEvidence {
    /// Total loopback disagreements observed across the sleep segment (must be `0`).
    pub segment_loopback_disagreements: u64,
    /// Number of non-suspended comparators touching promoted routes that agreed (`>= 1`).
    pub active_agreeing_comparators: usize,
    /// Number of suspended comparators on promoted routes (must be `0`; suspended != agreeing).
    pub suspended_comparators_on_routes: usize,
    /// Number of sleep loopback evaluation ticks backing agreement.
    pub loopback_eval_ticks: u64,
}

/// Charter §4.3 Gate (ii): S-A wake-buffer vs sleep loopback fact statistics (and S-B KT check when grounded).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactStatsRecord {
    /// Number of wake frames buffered prior to promotion.
    pub wake_buffer_frames: usize,
    /// Per-port sample mean in the wake fact buffer.
    pub wake_buffer_fact_means: Vec<f64>,
    /// Number of loopback frames evaluated during sleep.
    pub sleep_loopback_frames: usize,
    /// Per-port sample mean observed during sleep loopback.
    pub sleep_loopback_fact_means: Vec<f64>,
    /// Whether any route port required grounded free-run vs wake-buffer S-B KT homogeneity test.
    pub sb_kt_match_required: bool,
    /// Outcome of S-B KT homogeneity test when `sb_kt_match_required == true`.
    pub sb_kt_match_passed: Option<bool>,
}

/// Role of a substituted host subgraph relative to comparator causal routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OriginCausalRole {
    /// Exclusively on a boundary primary cone.
    PrimaryOnly,
    /// Exclusively on one comparator's alt cone.
    AltOnly { comparator_index: usize },
    /// Pure shared or auxiliary feed preserving disjoint I/O channels without mixing comparator arms.
    InterfacePreserving,
}

impl From<HostConeRole> for OriginCausalRole {
    fn from(role: HostConeRole) -> Self {
        match role {
            HostConeRole::PrimaryOnly => Self::PrimaryOnly,
            HostConeRole::AltOnly(comparator_index) => Self::AltOnly { comparator_index },
            HostConeRole::InterfacePreserving => Self::InterfacePreserving,
        }
    }
}

/// Archived witness for one substituted subgraph instance inside `original_circuit`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldOriginArchive {
    /// Index of this instance in topological replacement order.
    pub instance_index: usize,
    /// Host `NodeId` list (`sub_to_host_nodes`, exact node order used to build `orig_body`).
    pub host_nodes: Vec<NodeId>,
    /// Ordered external crossing input edges `(src, dst)` in `rhs` port order `0..m`.
    pub input_edges: Vec<(SignalSource, SignalSink)>,
    /// Ordered external crossing output edges `(src, dst)` in `rhs` port order `0..p`.
    pub output_edges: Vec<(SignalSource, SignalSink)>,
    /// Bijection mapping this instance's ports (`rhs`) onto canonical `macro_def` (`lhs`).
    pub port_bijection: PortBijectionSpec,
    /// Expanded Level-0 subcircuit of this held origin instance prior to promotion.
    pub orig_body: Circuit,
    /// Causal route role proving no `sub_node`/`eqz_node` overlap and no comparator arm merging.
    pub causal_role: OriginCausalRole,
}

/// Derivation lineage linking held origins to the canonical macro definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivationArchiveRecord {
    /// Discovery mechanism (`MultiStepRewrite` vs `SemanticSignatureJoin`).
    pub kind: String,
    /// Frozen axiom/rule set identifier string.
    pub axiom_set_version: String,
    /// Rule sequence or signature join identifier (never a 1-step supplied rewrite).
    pub derivation_trace: Vec<String>,
    /// Canonical macro body key.
    pub canonical_key: String,
}

/// Paired `(wake_inputs_per_tick, wake_facts_per_tick)` replay trace stored in a promotion archive.
pub type ReplayTracePair = (Vec<Vec<u64>>, Vec<Vec<u64>>);

/// Independent self-contained archive produced on every promoted macro transaction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromotionArchive {
    /// Archive format tag (`1`).
    pub schema_version: u32,
    /// Human/task label for provenance.
    pub provenance_label: String,
    /// Sleep onset tick when promotion occurred.
    pub promotion_tick: u64,
    /// Expanded Level-0 host circuit immediately BEFORE this promotion.
    pub original_circuit: Circuit,
    /// Comparator sites active immediately BEFORE promotion (for independent disjointness audit).
    pub comparator_sites_before: Vec<(NodeId, NodeId, u16)>,
    /// Comparator sites active immediately AFTER promotion (mapped cleanly, never duplicated).
    pub comparator_sites_after: Vec<(NodeId, NodeId, u16)>,
    /// Promoted canonical `MacroDef`.
    pub macro_def: MacroDef,
    /// Promoted macro palette slot (`palette_macro_id`).
    pub palette_macro_id: usize,
    /// All held origin subgraphs replaced by calls to `macro_def`.
    pub held_origins: Vec<HeldOriginArchive>,
    /// Explorer derivation lineage (retained for audit; NEVER trusted by checker).
    pub derivation: DerivationArchiveRecord,
    /// Promoted [`PaletteCircuit`] containing `MacroNode::Call { macro_id }`.
    pub promoted_palette_circuit: PaletteCircuit,
    /// Expanded flat Level-0 [`Circuit`] after promotion (`expand_macros_to_primitives`).
    pub expanded_after_circuit: Circuit,
    /// Independent equivalence proof certificates covering reset + every live instance.
    pub certificates: Vec<EquivalenceProofCertificate>,
    /// Full host register snapshot immediately before promotion (`original_circuit`).
    pub host_pre_promotion_regs: Vec<u64>,
    /// Full expanded post-promotion host registers (`expanded_after_circuit`).
    pub host_post_promotion_regs: Vec<u64>,
    /// Per-call private register vector `(palette_node_idx, private_regs)` — must be distinct per call!
    pub per_call_private_regs: Vec<(usize, Vec<u64>)>,
    /// Gate (i) unrefuted loopback evidence.
    pub gate1_loopback: LoopbackGateEvidence,
    /// Gate (ii) recorded wake-buffer / sleep loopback / S-B KT fact stats.
    pub gate2_fact_stats: FactStatsRecord,
    /// Gate (iii) 4-term MDL ledger verifying `B > 0` and invariant data/corroboration terms.
    pub gate3_mdl_ledger: FourTermMdlLedger,
    /// Replay frames `(inputs_per_tick, facts_per_tick)` used for exact wake output & 4-term replay.
    pub replay_inputs_and_facts: Option<ReplayTracePair>,
}

/// Computes exact `(L(facts | circuit), L(corroboration | circuit))` over a fixed `(inputs, facts)`
/// buffer using cloned initial `port_scorers` and comparator `comp_scorers`.
///
/// Any interface-preserving replacement produces bit-identical predictions -> identical residual
/// code lengths (`delta == 0.0`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn evaluate_replay_data_and_corroboration_bits(
    circuit: &Circuit,
    initial_regs: &[u64],
    comparators: &[ComparatorSite],
    initial_port_scorers: &[PointForecastScorer],
    initial_comp_scorers: &[PointForecastScorer],
    reward_mode: RewardMode,
    replay_inputs: &[Vec<u64>],
    replay_facts: &[Vec<u64>],
) -> (f64, f64) {
    let Ok(compiled) = circuit.compile() else {
        return (f64::NAN, f64::NAN);
    };
    let mut state = ScalarState::new(&compiled);
    if state.set_registers(&compiled, initial_regs).is_err() {
        return (f64::NAN, f64::NAN);
    }

    let num_outputs = usize::from(circuit.num_outputs());
    let mut port_scorers = initial_port_scorers.to_vec();
    let mut port_nulls: Vec<_> = port_scorers
        .iter()
        .map(|s| s.null_model().clone())
        .collect();
    let mut comp_scorers = initial_comp_scorers.to_vec();
    let mut comp_nulls: Vec<_> = comp_scorers
        .iter()
        .map(|s| s.null_model().clone())
        .collect();

    let mut l_facts_bits = 0.0f64;
    let mut l_corr_bits = 0.0f64;
    let mut out_buf = vec![0u64; num_outputs];

    for (inputs, facts) in replay_inputs.iter().zip(replay_facts.iter()) {
        if state.step(&compiled, inputs, &mut out_buf).is_err() {
            return (f64::NAN, f64::NAN);
        }
        for (p, (&pred, &fact)) in out_buf.iter().zip(facts.iter()).enumerate() {
            if let (Some(scorer), Some(null_model)) =
                (port_scorers.get_mut(p), port_nulls.get_mut(p))
            {
                let null_bits = null_model.observe_and_surprisal(fact);
                let saved_bits =
                    score_with_reward_mode(scorer, reward_mode, circuit.width(), pred, fact);
                l_facts_bits += null_bits - saved_bits;
            }
        }
        let wire_vals = state.wire_values();
        for (idx, comp) in comparators.iter().enumerate() {
            if let (Some(scorer), Some(null_model)) =
                (comp_scorers.get_mut(idx), comp_nulls.get_mut(idx))
            {
                let Some(alt_wire) = compiled
                    .node_input_wires()
                    .get(comp.sub_node.index())
                    .and_then(|wires| wires.get(1).copied())
                else {
                    continue;
                };
                let alt_pred = wire_vals[alt_wire];
                let fact = facts[usize::from(comp.target_port)];
                let null_bits = null_model.observe_and_surprisal(fact);
                let saved_bits =
                    score_with_reward_mode(scorer, reward_mode, circuit.width(), alt_pred, fact);
                l_corr_bits += null_bits - saved_bits;
            }
        }
    }
    (l_facts_bits, l_corr_bits)
}

/// Loopback & fact-stats context collected during sleep segment execution for §4.3 gating.
pub struct PromotionSegmentContext<'a> {
    pub provenance_label: &'a str,
    pub promotion_tick: u64,
    pub segment_loopback_disagreements: &'a [u64],
    pub comp_active_eval_ticks: &'a [u64],
    pub comp_suspended_ticks: &'a [u64],
    pub voided_ports: &'a [bool],
    pub sb_kt_match_required_any: bool,
    pub sb_kt_match_passed_any: Option<bool>,
    pub free_run_preds: &'a [Vec<u64>],
    pub fact_buffer: &'a FactBuffer,
    pub reward_mode: RewardMode,
    pub split_code_tax: bool,
    pub explorer_config: ExplorerConfig,
    /// Enable M4c comparator-free grounded sleep & §3.1.7 Grounded-Cone Guard (`DR #60`).
    pub palette_transfer_enabled: bool,
    /// Per-channel grounding mask (`channel_is_grounded(p) && !voided_ports[p]`).
    pub grounded_ports: Vec<bool>,
    /// `sum cones_p * F_e` over stored counterexample entries, for the replay reserve of the
    /// exclusion gate; 0 without entries.
    pub replay_cone_frames: u64,
    /// `sum cones_p * F_e * n_e` over the same entries, `n_e` the refuted law's nodes.
    pub replay_law_node_frames: u64,
}

/// Executes Charter §4.3 exploration, independent certification, 4-term MDL gate, and causal checks.
///
/// Completely non-mutating: returns `Some((archive, old_to_new_nodes, post_promo_regs))` ONLY when
/// every gate passes cleanly; otherwise returns `None` so caller leaves learner state untouched.
pub fn evaluate_charter_43_promotion(
    editable: &EditableCircuit,
    ctx: &PromotionSegmentContext<'_>,
    telemetry: &mut ConsolidationTelemetry,
) -> Option<(PromotionArchive, Vec<Option<NodeId>>, Vec<u64>)> {
    evaluate_charter_43_promotion_budgeted(editable, ctx, telemetry, None).0
}

/// Tuple returned when a promotion candidate clears all Charter §4.3 gates under a budget.
pub type BudgetedPromotionCandidate = (PromotionArchive, Vec<Option<NodeId>>, Vec<u64>);

/// Internal promotion outcome carrying optional Level-2+ hierarchical body metadata.
pub(crate) struct EvaluatedPromotion {
    pub archive: PromotionArchive,
    pub old_to_new_nodes: Vec<Option<NodeId>>,
    pub post_promo_regs: Vec<u64>,
    pub hierarchical_body: Option<HierarchicalMacroBody>,
    pub new_calls: Vec<PromotedCall>,
}

/// One call a promotion adds, paired with the nodes it replaces.
pub(crate) struct PromotedCall {
    /// Expanded node ids of the call after promotion.
    pub members: Vec<NodeId>,
    /// Node ids it replaces before promotion, members of swallowed calls included.
    pub replaced: Vec<NodeId>,
}

/// Budgeted twin of [`evaluate_charter_43_promotion`] enforcing conservative logical-work parity
/// against `max_consolidation_evals` (`G4B.1`, `DR #52`) and halting cleanly if budget cannot cover the next step.
pub fn evaluate_charter_43_promotion_budgeted(
    editable: &EditableCircuit,
    ctx: &PromotionSegmentContext<'_>,
    telemetry: &mut ConsolidationTelemetry,
    max_consolidation_evals: Option<u64>,
) -> (Option<BudgetedPromotionCandidate>, u64) {
    let (opt, spent) = evaluate_charter_43_promotion_with_hierarchy_budgeted(
        editable,
        ctx,
        telemetry,
        max_consolidation_evals,
    );
    (
        opt.map(|ep| (ep.archive, ep.old_to_new_nodes, ep.post_promo_regs)),
        spent,
    )
}

mod evaluation;
mod mapping;

pub(crate) use evaluation::evaluate_charter_43_promotion_with_hierarchy_budgeted;
pub use mapping::accumulate_explorer_telemetry;

#[cfg(test)]
pub(crate) mod tests;
