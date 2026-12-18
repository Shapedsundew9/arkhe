//! Small deterministic equality-saturation explorer and H7 abstraction miner (`M4b` Phase 2).
//!
//! Strictly bounded and metered (`max_total_ports <= 4`, `max_nodes <= 12` by default):
//! 1. Publishes frozen Level-0 primitive axioms, canonicalisation rules, and elementary local
//!    algebraic rewrite rules (`R1..=R10`).
//! 2. Seeds a pure-deterministic `BTreeMap`/`Vec` e-graph from held learner cones (excluding
//!    comparator `sub_node`/`eqz_node` and forbidden cross-arm mixes), composes compatible cones,
//!    and applies elementary local rewrites.
//! 3. Proposes bounded exhaustive semantic-signature joins between distinct held cone classes and
//!    hands each candidate pair to [`crate::structural::proof_checker::verify_subcircuit_equivalence`]
//!    (never trusting e-classes or probe rollouts as proof).
//! 4. Enforces the H7 rubric: retains both held origins, derivation lineage, and optimal extracted
//!    replacement while strictly excluding Class (a) identical repeats, `TrivialIdentity`, and
//!    1-step read-backs of any single supplied rewrite rule.

use serde::{Deserialize, Serialize};

use crate::metrics::{MacroDef, WholeGraphReencodingCost};
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, PortBijectionSpec, ProofBudget,
};
use crate::substrate::{Circuit, NodeId, SignalSink, SignalSource};

mod cones;
mod explorer;
mod explorer_hierarchical;
mod extraction;
mod graph;
mod rubric;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_w2;

pub use cones::extract_seeded_host_cones;
pub(crate) use explorer::explore_h7_macro_proposals_budgeted_with_gate1;
pub use explorer::{explore_h7_macro_proposals, explore_h7_macro_proposals_budgeted};
pub(crate) use explorer_hierarchical::{
    HierarchicalMacroProposal, explore_level2_hierarchical_proposals_budgeted,
};
pub use graph::DeterministicEGraph;
pub use rubric::{canonicalize_body_up_to_ports, is_one_step_supplied_rewrite, is_trivial_h7};

/// Frozen version tag for the primitive axioms, canonicalisations, and elementary rewrites.
pub const AXIOM_SET_VERSION: &str = "arkhe_level0_v1";

/// Static specification entry for a frozen Level-0 axiom, canonicalisation, or elementary rewrite rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxiomRuleSpec {
    /// Stable identifier referenced in `DerivationRecord` logs and Phase 2 reports.
    pub id: &'static str,
    /// Rule category (`PrimitiveAxiom`, `Canonicalisation`, or `ElementaryRewrite`).
    pub kind: &'static str,
    /// Formal left-hand pattern.
    pub lhs: &'static str,
    /// Formal right-hand result.
    pub rhs: &'static str,
    /// Applicability side-condition (`unconditional`, `k == 1`, `same_width_and_wire_delay`, etc.).
    pub condition: &'static str,
}

/// Frozen foundational semantics of Level-0 primitives and structural invariants (§2.5).
pub static PRIMITIVE_AXIOMS: &[AxiomRuleSpec] = &[
    AxiomRuleSpec {
        id: "A_Add",
        kind: "PrimitiveAxiom",
        lhs: "Add(a, b)",
        rhs: "(a + b) mod 2^k",
        condition: "1 <= k <= 64",
    },
    AxiomRuleSpec {
        id: "A_Sub",
        kind: "PrimitiveAxiom",
        lhs: "Sub(a, b)",
        rhs: "(a - b) mod 2^k",
        condition: "1 <= k <= 64",
    },
    AxiomRuleSpec {
        id: "A_Mul",
        kind: "PrimitiveAxiom",
        lhs: "Mul(a, b)",
        rhs: "(a * b) mod 2^k",
        condition: "1 <= k <= 64",
    },
    AxiomRuleSpec {
        id: "A_Eqz",
        kind: "PrimitiveAxiom",
        lhs: "Eqz(x)",
        rhs: "1 if (x mod 2^k) == 0 else 0",
        condition: "1 <= k <= 64",
    },
    AxiomRuleSpec {
        id: "A_Delay",
        kind: "PrimitiveAxiom",
        lhs: "Delay{init}(x)[t]",
        rhs: "init at t=0; x[t-1] at t>0",
        condition: "registered boundary",
    },
    AxiomRuleSpec {
        id: "A_Split",
        kind: "PrimitiveAxiom",
        lhs: "Split(x)",
        rhs: "(x, x)",
        condition: "fan-out=1 wire invariant",
    },
    AxiomRuleSpec {
        id: "A_TicksPerHop",
        kind: "PrimitiveAxiom",
        lhs: "Edge{hops=h}(u -> v)",
        rhs: "h-stage FIFO shift register (0-initialized)",
        condition: "WireDelayMode::TicksPerHop, h >= 1",
    },
];

/// Frozen syntactic normalisations applied before structural equality comparison.
pub static CANONICALISATION_RULES: &[AxiomRuleSpec] = &[
    AxiomRuleSpec {
        id: "C1_CommutativeOperandOrder",
        kind: "Canonicalisation",
        lhs: "Add(b, a) | Mul(b, a)",
        rhs: "Add(a, b) | Mul(a, b) with key(a) <= key(b)",
        condition: "commutative ops",
    },
    AxiomRuleSpec {
        id: "C2_SplitPortSymmetry",
        kind: "Canonicalisation",
        lhs: "Split(x).{0, 1}",
        rhs: "ordered consumer branches by canonical downstream key",
        condition: "both branches identical",
    },
    AxiomRuleSpec {
        id: "C3_TopologicalNodeOrder",
        kind: "Canonicalisation",
        lhs: "arbitrary NodeId ordering",
        rhs: "deterministic input-to-output topological indexing",
        condition: "acyclic combinational DAG",
    },
    AxiomRuleSpec {
        id: "C4_TypedPortBijectionNormalForm",
        kind: "Canonicalisation",
        lhs: "(in_0..m, out_0..p)",
        rhs: "lex-minimal structural hash over typed port bijections",
        condition: "m <= 4 && p <= 2",
    },
];

/// Frozen elementary single-step algebraic rules inside the e-graph (1-step read-backs excluded by H7).
pub static ELEMENTARY_REWRITE_RULES: &[AxiomRuleSpec] = &[
    AxiomRuleSpec {
        id: "R1_AddZeroIdentity",
        kind: "ElementaryRewrite",
        lhs: "Add(x, 0)",
        rhs: "x",
        condition: "0 represented via Delay{init:0} loop or Sub(y, y)",
    },
    AxiomRuleSpec {
        id: "R2_MulOneIdentity",
        kind: "ElementaryRewrite",
        lhs: "Mul(x, 1)",
        rhs: "x",
        condition: "1 represented via Delay{init:1} loop or Eqz(0)",
    },
    AxiomRuleSpec {
        id: "R3_SubSelfZero",
        kind: "ElementaryRewrite",
        lhs: "Sub(x, x)",
        rhs: "Const(0)",
        condition: "identical operand e-classes",
    },
    AxiomRuleSpec {
        id: "R4_AddComm",
        kind: "ElementaryRewrite",
        lhs: "Add(a, b)",
        rhs: "Add(b, a)",
        condition: "always",
    },
    AxiomRuleSpec {
        id: "R5_MulComm",
        kind: "ElementaryRewrite",
        lhs: "Mul(a, b)",
        rhs: "Mul(b, a)",
        condition: "always",
    },
    AxiomRuleSpec {
        id: "R6_AddAssoc",
        kind: "ElementaryRewrite",
        lhs: "Add(Add(a, b), c)",
        rhs: "Add(a, Add(b, c))",
        condition: "combinational or matched hop edges",
    },
    AxiomRuleSpec {
        id: "R7_MulAssoc",
        kind: "ElementaryRewrite",
        lhs: "Mul(Mul(a, b), c)",
        rhs: "Mul(a, Mul(b, c))",
        condition: "combinational or matched hop edges",
    },
    AxiomRuleSpec {
        id: "R8_Gf2AddSubAlias",
        kind: "ElementaryRewrite",
        lhs: "Sub(a, b)",
        rhs: "Add(a, b)",
        condition: "k == 1 only",
    },
    AxiomRuleSpec {
        id: "R9_EqzZeroOne",
        kind: "ElementaryRewrite",
        lhs: "Eqz(Const(0))",
        rhs: "Const(1)",
        condition: "always",
    },
    AxiomRuleSpec {
        id: "R10_DoubleSubCancel",
        kind: "ElementaryRewrite",
        lhs: "Sub(Add(a, b), b)",
        rhs: "a",
        condition: "identical b class",
    },
];

/// Bounded search and verification configuration for the deterministic e-graph explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplorerConfig {
    /// Maximum external formal inputs per extracted cone (`<= 4`).
    pub max_inputs: usize,
    /// Maximum external formal outputs per extracted cone (`<= 2`).
    pub max_outputs: usize,
    /// Maximum combined `(inputs + outputs)` port budget (Phase 1 default `4` captures `99.7%` of H7).
    pub max_total_ports: usize,
    /// Maximum Level-0 primitive nodes per extracted cone (`12`).
    pub max_subgraph_nodes: usize,
    /// Maximum frontier cone subsets collected per root node.
    pub max_cones_per_root: usize,
    /// Hard cap on unique e-nodes allocated in the e-graph.
    pub max_egraph_nodes: usize,
    /// Hard cap on union-find equivalence classes.
    pub max_egraph_classes: usize,
    /// Maximum elementary rewrite iterations over the e-graph.
    pub max_rewrite_steps: usize,
    /// Maximum adjacent cone composition attempts.
    pub max_compositions: usize,
    /// Maximum bounded semantic-signature join proof checks attempted per exploration pass.
    pub max_semantic_joins: usize,
    /// Deterministic rollout horizon for semantic-signature bucketing (candidate clustering only).
    pub semantic_probe_ticks: usize,
    /// Exact verification budget handed to the independent proof checker.
    pub proof_budget: ProofBudget,
    /// Require genuine non-trivial H7 discovery (reject Class (a) repeats, trivial identities, and 1-step read-backs).
    pub require_nontrivial_h7: bool,
    /// Enable M4c transferable Markov-blanket cones and verified `ClassARepeat` multi-copy factoring.
    #[serde(default)]
    pub palette_transfer_enabled: bool,
}

impl ExplorerConfig {
    /// Returns whether the single-episode H7 non-triviality filter (`ClassARepeat` exclusion) is active.
    #[must_use]
    pub const fn effective_require_nontrivial_h7(&self) -> bool {
        self.require_nontrivial_h7 && !self.palette_transfer_enabled
    }
}

impl Default for ExplorerConfig {
    fn default() -> Self {
        Self {
            max_inputs: 4,
            max_outputs: 2,
            max_total_ports: 4,
            max_subgraph_nodes: 12,
            max_cones_per_root: 48,
            max_egraph_nodes: 512,
            max_egraph_classes: 256,
            max_rewrite_steps: 32,
            max_compositions: 32,
            max_semantic_joins: 64,
            semantic_probe_ticks: 24,
            proof_budget: ProofBudget::default(),
            require_nontrivial_h7: true,
            palette_transfer_enabled: false,
        }
    }
}

/// Deterministic conservative conversion weights from consolidation operations into
/// node-evaluation equivalents (`1` = 1 primitive evaluation step in `ScalarState::step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsolidationWorkRates {
    /// Node-evals per candidate host cone subset visited/filtered during extraction.
    pub cone_subset_visit_eval: u64,
    /// Node-evals per primitive node inside each extracted/composed cone canonicalized.
    pub cone_extracted_node_eval: u64,
    /// Node-evals per adjacent cone composition interface check.
    pub composition_attempt_eval: u64,
    /// Node-evals per new e-node hashcons insertion.
    pub egraph_insert_eval: u64,
    /// Node-evals per e-class union-find merge.
    pub egraph_union_eval: u64,
    /// Node-evals per local rewrite pattern match probe.
    pub egraph_match_attempt_eval: u64,
    /// Node-evals per applied local rewrite union/insert.
    pub egraph_match_apply_eval: u64,
    /// Node-evals per simulated primitive step in deterministic semantic probes (`1:1`).
    pub semantic_probe_node_eval: u64,
    /// Node-evals per `(lhs + rhs)` primitive node per independent proof-checker transition (`1:1`).
    pub proof_checker_transition_node_eval: u64,
    /// Node-evals per simulated primitive step during live-state bisimulation search (`1:1`).
    pub live_state_search_node_eval: u64,
    /// Node-evals per host node/edge traversed in whole-graph macro extraction/re-encoding (`1:1`).
    pub extraction_reencoding_graph_op_eval: u64,
    /// Node-evals per simulated primitive step in 4-term before/after replay MDL checks (`1:1`).
    pub mdl_replay_node_eval: u64,
}

impl Default for ConsolidationWorkRates {
    fn default() -> Self {
        Self::canonical_v1()
    }
}

impl ConsolidationWorkRates {
    /// Returns the frozen deterministic conservative 1:1 logical-work conversion table.
    #[must_use]
    pub const fn canonical_v1() -> Self {
        Self {
            cone_subset_visit_eval: 1,
            cone_extracted_node_eval: 1,
            composition_attempt_eval: 1,
            egraph_insert_eval: 1,
            egraph_union_eval: 1,
            egraph_match_attempt_eval: 1,
            egraph_match_apply_eval: 1,
            semantic_probe_node_eval: 1,
            proof_checker_transition_node_eval: 1,
            live_state_search_node_eval: 1,
            extraction_reencoding_graph_op_eval: 1,
            mdl_replay_node_eval: 1,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ExplorerBudget {
    cap: Option<u64>,
    spent: u64,
    rates: ConsolidationWorkRates,
}

impl ExplorerBudget {
    const fn new(cap: Option<u64>, rates: ConsolidationWorkRates) -> Self {
        Self {
            cap,
            spent: 0,
            rates,
        }
    }

    const fn remaining(&self) -> Option<u64> {
        match self.cap {
            Some(c) => Some(c.saturating_sub(self.spent)),
            None => None,
        }
    }

    const fn can_afford(&self, delta: u64) -> bool {
        match self.cap {
            Some(c) => self.spent.saturating_add(delta) <= c,
            None => true,
        }
    }

    fn try_charge(&mut self, slot: &mut u64, delta: u64, exhausted: &mut bool) -> bool {
        if !self.can_afford(delta) {
            *exhausted = true;
            return false;
        }
        self.spent = self.spent.saturating_add(delta);
        *slot = slot.saturating_add(delta);
        true
    }

    fn charge_actual(&mut self, slot: &mut u64, delta: u64) {
        self.spent = self.spent.saturating_add(delta);
        *slot = slot.saturating_add(delta);
    }
}

/// Complete metered telemetry emitted on every explorer pass (zero silent truncations).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplorerTelemetry {
    /// Total valid bounded cones extracted from the learner graph.
    pub cones_seeded: usize,
    /// Subgraph candidates skipped because they touched comparator `sub_node`/`eqz_node`.
    pub cones_filtered_comparator: usize,
    /// Subgraph candidates skipped because they mixed primary and comparator `alt` arms.
    pub cones_filtered_causal_mix: usize,
    /// Subgraph candidates skipped because a comparator on their causal route was suspended or voided (Gate (i)).
    #[serde(default)]
    pub cones_filtered_gate1_route: usize,
    /// Cones rejected by the §4.4 Markov-blanket admission filter (`m + p <= max_total_ports`, `m + p < node_count`, port-determined `Delay` state).
    #[serde(default)]
    pub cones_rejected_markov_blanket: u64,
    /// True iff optional larger-tier exploration halted early to preserve Gate (iii)/(iv) downstream reserve.
    #[serde(default)]
    pub stopped_for_downstream_reserve: bool,
    /// Adjacent compatible cone pairs considered for composition.
    pub compositions_attempted: usize,
    /// Valid composed cones inserted into the e-graph.
    pub compositions_inserted: usize,
    /// Rewrite pattern match probes attempted.
    pub matches_attempted: usize,
    /// Successful elementary rewrite unions/insertions applied.
    pub matches_applied: usize,
    /// Total e-node hashcons insertions.
    pub egraph_insertions: usize,
    /// Total equivalence-class unions performed.
    pub egraph_unions: usize,
    /// Final e-node count in the e-graph.
    pub egraph_nodes: usize,
    /// Final canonical e-class count in the e-graph.
    pub egraph_classes: usize,
    /// Extracted whole-graph re-encoding evaluations performed.
    pub extractions: usize,
    /// Candidate semantic-signature join pairs submitted to the independent proof checker.
    pub semantic_joins_attempted: usize,
    /// Candidate semantic-signature join pairs certified (`ProvenCombinational` or `ProvenSequential`).
    pub semantic_joins_verified: usize,
    /// Total transition / valuation steps charged by the independent proof checker.
    pub checker_steps: usize,
    /// Count of independent proof checks halted on `ProofOutcome::Unknown` (aborted promotion).
    pub proof_unknown_count: usize,
    /// Count of independent proof checks producing concrete counterexamples (`ProofOutcome::Refuted`).
    pub proof_refuted_count: usize,
    /// Candidates rejected as Class (a) identical repeats.
    pub excluded_class_a_repeats: usize,
    /// Candidates rejected as `TrivialIdentity` (single-node, bare `k=1` Add/Sub, dead `Split`, constant, unused input).
    pub excluded_trivial_identities: usize,
    /// Candidates rejected as 1-step read-backs of a single supplied rewrite rule.
    pub excluded_one_step_rewrites: usize,
    /// Candidates skipped under `palette_transfer_enabled` because they contain only pure routing/delay primitives (`Delay`/`Split`/`Const`) with no computational operator (`Add`/`Sub`/`Mul`/`Eqz` or `MacroNode::Call`).
    #[serde(default)]
    pub excluded_pure_shift_cones: u64,
    /// True iff elementary rewriting reached fixed-point saturation without hitting node/step caps.
    pub saturated: bool,
    /// True iff any e-graph, composition, rewrite, or join cap was reached (`>= max_*`).
    pub truncated: bool,
    /// Raw count of unique candidate node subsets visited during cone extraction.
    #[serde(default)]
    pub cone_subsets_visited: u64,
    /// Raw primitive node count across all extracted and composed cones canonicalized.
    #[serde(default)]
    pub cone_extracted_nodes: u64,
    /// Raw simulation ticks executed inside semantic signature probing.
    #[serde(default)]
    pub semantic_probe_ticks_total: u64,
    /// Raw simulated primitive node steps executed inside semantic signature probing.
    #[serde(default)]
    pub semantic_probe_node_steps: u64,
    /// Raw `(lhs + rhs)` primitive-weighted transition steps inside the independent proof checker.
    #[serde(default)]
    pub proof_checker_node_steps: u64,
    /// Raw host graph node+edge ops evaluated during whole-graph macro extraction/re-encoding.
    #[serde(default)]
    pub extraction_graph_ops: u64,
    /// Charged node-evals for cone seeding, composition, and canonicalization.
    #[serde(default)]
    pub charged_cone_seeding_evals: u64,
    /// Charged node-evals for e-graph insertions, unions, and elementary rewrites.
    #[serde(default)]
    pub charged_egraph_rewrite_evals: u64,
    /// Charged node-evals for semantic probe rollouts.
    #[serde(default)]
    pub charged_semantic_probe_evals: u64,
    /// Charged node-evals for independent proof-checker checks.
    #[serde(default)]
    pub charged_proof_checker_evals: u64,
    /// Charged node-evals for whole-graph extraction & structural MDL re-encoding.
    #[serde(default)]
    pub charged_extraction_mdl_evals: u64,
    /// True iff exploration halted cleanly because remaining wake budget could not cover next step.
    #[serde(default)]
    pub budget_exhausted: bool,
}

impl ExplorerTelemetry {
    /// Sum of all charged node-eval equivalents consumed inside the explorer pass.
    #[must_use]
    pub const fn charged_explorer_evals(&self) -> u64 {
        self.charged_cone_seeding_evals
            .saturating_add(self.charged_egraph_rewrite_evals)
            .saturating_add(self.charged_semantic_probe_evals)
            .saturating_add(self.charged_proof_checker_evals)
            .saturating_add(self.charged_extraction_mdl_evals)
    }
}

/// Derivation class justifying equivalence between held cone forms and extracted canonical body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExplorerDerivationKind {
    /// Composed sequence of `>= 2` supplied elementary rewrite rules (`is_one_step == false`).
    MultiStepRewrite,
    /// Cross-representation semantic-signature join certified independently by [`verify_subcircuit_equivalence`].
    SemanticSignatureJoin,
    /// Same canonical structure without discovery (excluded when `require_nontrivial_h7 == true`).
    ClassARepeat,
}

/// Reason a candidate pair was rejected by the H7 non-triviality rubric.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum H7ExclusionReason {
    /// Canonical normal forms match structurally (`Class (a)` repeated call / renaming).
    ClassARepeat,
    /// Single primitive, bare GF(2) `Add`/`Sub` alias, dead-`Split` detour, unused input, or constant output.
    TrivialIdentity,
    /// Right-hand form equals left-hand form in `<= 1` application of a supplied rule in [`ELEMENTARY_REWRITE_RULES`].
    OneStepSuppliedRewrite,
}

/// Causal role of a candidate host cone relative to boundary outputs and registered comparators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HostConeRole {
    PrimaryOnly,
    AltOnly(usize),
    InterfacePreserving,
}

/// Seeded occurrence of a bounded subcircuit inside the learner's active host graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeededHostCone {
    /// Interior host `NodeId` vector in canonical extraction order.
    pub host_nodes: Vec<NodeId>,
    /// Crossing input edges `(src, dst)` into `host_nodes`.
    pub input_edges: Vec<(SignalSource, SignalSink)>,
    /// Crossing output edges `(src, dst)` leaving `host_nodes`.
    pub output_edges: Vec<(SignalSource, SignalSink)>,
    /// Extracted Level-0 primitive subcircuit (`orig_body`).
    pub body: Circuit,
    /// Canonical form key under `C1..C4` (invariant to node IDs, Split ports, and typed port bijection).
    pub canonical_key: String,
    /// Canonical normalized [`Circuit`] matching `canonical_key`.
    pub canonical_body: Circuit,
    /// Port bijection `in_perm_canonical[rhs_in] = canon_in`.
    pub in_perm_rhs_to_canon: Vec<usize>,
    /// Port bijection `out_perm_canonical[rhs_out] = canon_out`.
    pub out_perm_rhs_to_canon: Vec<usize>,
    /// Host causal route classification.
    pub causal_role: HostConeRole,
}

/// One ranked macro consolidation proposal extracted from the e-graph for Charter §4.3 gating.
#[derive(Clone, Debug, PartialEq)]
pub struct EGraphMacroProposal {
    /// Proposed canonical macro name (`m4b_<hash>`).
    pub macro_name: String,
    /// Canonical macro definition (`body` has optimal whole-graph MDL length in its equivalence class).
    pub macro_def: MacroDef,
    /// Disjoint host cone occurrences to be replaced atomically by `MacroNode::Call`.
    pub target_origins: Vec<SeededHostCone>,
    /// Per-origin port mapping onto `macro_def.body` (`perm[rhs_port] = lhs_port`).
    pub origin_bijections: Vec<PortBijectionSpec>,
    /// Independent proof certificate per distinct `(lhs_body, rhs_body, interface)` reset check.
    pub reset_certificates: Vec<EquivalenceProofCertificate>,
    /// Structural whole-graph compression breakdown `B_circuit = L_before - L_after` (before live data check).
    pub structural_cost: WholeGraphReencodingCost,
    /// Exact derivation class and rule trace.
    pub derivation_kind: ExplorerDerivationKind,
    /// Ordered derivation log steps for archival inspection.
    pub derivation_trace: Vec<String>,
    /// Snapshot of all distinct held canonical forms unified in this e-class (`>= 2` for cross-form discovery).
    pub unified_form_keys: Vec<String>,
}

/// Complete return bundle from running the small deterministic e-graph explorer on a host graph.
#[derive(Clone, Debug, PartialEq)]
pub struct EGraphExplorationResult {
    /// Proposals ordered by descending structural compression savings `net_savings_bits`.
    pub proposals: Vec<EGraphMacroProposal>,
    /// Full metered counters and saturation / truncation status.
    pub telemetry: ExplorerTelemetry,
}
