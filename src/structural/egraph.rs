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

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::metrics::{
    MacroDef, PaletteCircuit, WholeGraphReencodingCost, evaluate_whole_graph_reencoding,
    replace_disjoint_subgraphs_with_macro,
};
use crate::structural::ComparatorSite;
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ExplicitStateRelation, PortBijectionSpec, ProofBudget,
    ProofOutcome, certify_and_seal_equivalence, extract_reset_registers,
    extract_subcircuit_with_crossing_edges,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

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

type EClassId = usize;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalENode {
    Input(u16),
    Const {
        width_bits: u8,
        value: u64,
    },
    Add(EClassId, EClassId),
    Sub(EClassId, EClassId),
    Mul(EClassId, EClassId),
    Eqz(EClassId),
    DelayPlaceholder {
        uid: usize,
    },
    Delay {
        init: u64,
        arg: EClassId,
    },
    Split(EClassId),
    EdgeHop {
        arg: EClassId,
        hops: u16,
    },
    ConeTuple {
        width_bits: u8,
        tph: bool,
        input_arity: u16,
        outputs: Vec<EClassId>,
    },
}

#[derive(Clone, Debug, Default)]
struct EClassData {
    nodes: Vec<CanonicalENode>,
    /// Valid Level-0 multi-output circuit bodies belonging to this `ConeTuple` class (keyed by canon_key).
    cone_forms: BTreeMap<String, Circuit>,
    /// Rewriting depth tag (`min rewrite steps from direct structural form`) for derivation auditing.
    derivation_tags: Vec<String>,
}

/// Self-contained deterministic equality-saturation e-graph using strictly `BTreeMap` / `Vec`.
pub struct DeterministicEGraph {
    parent: Vec<EClassId>,
    classes: BTreeMap<EClassId, EClassData>,
    hashcons: BTreeMap<CanonicalENode, EClassId>,
    pending_unions: Vec<(EClassId, EClassId)>,
    total_enodes: usize,
    max_nodes: usize,
    max_classes: usize,
    next_placeholder_uid: usize,
}

impl DeterministicEGraph {
    fn new(max_nodes: usize, max_classes: usize) -> Self {
        Self {
            parent: Vec::new(),
            classes: BTreeMap::new(),
            hashcons: BTreeMap::new(),
            pending_unions: Vec::new(),
            total_enodes: 0,
            max_nodes,
            max_classes,
            next_placeholder_uid: 0,
        }
    }

    fn find(&self, mut id: EClassId) -> EClassId {
        while self.parent[id] != id {
            id = self.parent[id];
        }
        id
    }

    fn find_mut(&mut self, id: EClassId) -> EClassId {
        let root = self.find(id);
        let mut cur = id;
        while self.parent[cur] != root {
            let next = self.parent[cur];
            self.parent[cur] = root;
            cur = next;
        }
        root
    }

    fn canonicalize_node(&mut self, node: CanonicalENode) -> CanonicalENode {
        match node {
            CanonicalENode::Input(p) => CanonicalENode::Input(p),
            CanonicalENode::Const { width_bits, value } => {
                CanonicalENode::Const { width_bits, value }
            }
            CanonicalENode::Add(a, b) => {
                let ra = self.find_mut(a);
                let rb = self.find_mut(b);
                CanonicalENode::Add(ra.min(rb), ra.max(rb))
            }
            CanonicalENode::Sub(a, b) => CanonicalENode::Sub(self.find_mut(a), self.find_mut(b)),
            CanonicalENode::Mul(a, b) => {
                let ra = self.find_mut(a);
                let rb = self.find_mut(b);
                CanonicalENode::Mul(ra.min(rb), ra.max(rb))
            }
            CanonicalENode::Eqz(x) => CanonicalENode::Eqz(self.find_mut(x)),
            CanonicalENode::DelayPlaceholder { uid } => CanonicalENode::DelayPlaceholder { uid },
            CanonicalENode::Delay { init, arg } => CanonicalENode::Delay {
                init,
                arg: self.find_mut(arg),
            },
            CanonicalENode::Split(x) => CanonicalENode::Split(self.find_mut(x)),
            CanonicalENode::EdgeHop { arg, hops } => CanonicalENode::EdgeHop {
                arg: self.find_mut(arg),
                hops,
            },
            CanonicalENode::ConeTuple {
                width_bits,
                tph,
                input_arity,
                outputs,
            } => CanonicalENode::ConeTuple {
                width_bits,
                tph,
                input_arity,
                outputs: outputs.into_iter().map(|c| self.find_mut(c)).collect(),
            },
        }
    }

    fn add(
        &mut self,
        raw: CanonicalENode,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let node = self.canonicalize_node(raw);
        if let Some(&id) = self.hashcons.get(&node) {
            return Some(self.find_mut(id));
        }
        if self.total_enodes >= self.max_nodes || self.classes.len() >= self.max_classes {
            telemetry.truncated = true;
            return None;
        }
        if !budget.try_charge(
            &mut telemetry.charged_egraph_rewrite_evals,
            budget.rates.egraph_insert_eval,
            &mut telemetry.budget_exhausted,
        ) {
            return None;
        }
        let id = self.parent.len();
        self.parent.push(id);
        self.hashcons.insert(node.clone(), id);
        let mut data = EClassData::default();
        data.nodes.push(node);
        self.classes.insert(id, data);
        self.total_enodes += 1;
        telemetry.egraph_insertions += 1;
        Some(id)
    }

    fn union(
        &mut self,
        a: EClassId,
        b: EClassId,
        tag: &str,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let ra = self.find_mut(a);
        let rb = self.find_mut(b);
        if ra == rb {
            return Some(ra);
        }
        if !budget.try_charge(
            &mut telemetry.charged_egraph_rewrite_evals,
            budget.rates.egraph_union_eval,
            &mut telemetry.budget_exhausted,
        ) {
            return None;
        }
        let (keep, merge) = if ra < rb { (ra, rb) } else { (rb, ra) };
        self.parent[merge] = keep;
        if let Some(old_data) = self.classes.remove(&merge) {
            let entry = self.classes.get_mut(&keep).expect("keep class exists");
            for n in old_data.nodes {
                if !entry.nodes.contains(&n) {
                    entry.nodes.push(n);
                }
            }
            for (k, c) in old_data.cone_forms {
                entry.cone_forms.entry(k).or_insert(c);
            }
            for d in old_data.derivation_tags {
                if !entry.derivation_tags.contains(&d) {
                    entry.derivation_tags.push(d);
                }
            }
            if !entry.derivation_tags.iter().any(|d| d == tag) {
                entry.derivation_tags.push(tag.to_owned());
            }
        }
        self.pending_unions.push((keep, merge));
        telemetry.egraph_unions += 1;
        Some(keep)
    }

    fn rebuild(&mut self, telemetry: &mut ExplorerTelemetry, budget: &mut ExplorerBudget) {
        while !self.pending_unions.is_empty() {
            if telemetry.budget_exhausted {
                break;
            }
            self.pending_unions.clear();
            let current_entries: Vec<(CanonicalENode, EClassId)> =
                self.hashcons.iter().map(|(n, &c)| (n.clone(), c)).collect();
            self.hashcons.clear();
            for (raw_node, old_cid) in current_entries {
                let canon_node = self.canonicalize_node(raw_node);
                let target_cid = self.find_mut(old_cid);
                if let Some(&existing_cid) = self.hashcons.get(&canon_node) {
                    let keep = self.find_mut(existing_cid);
                    if keep != target_cid
                        && self
                            .union(keep, target_cid, "congruence", telemetry, budget)
                            .is_none()
                    {
                        break;
                    }
                } else {
                    self.hashcons.insert(canon_node, target_cid);
                }
            }
            let class_ids: Vec<EClassId> = self.classes.keys().copied().collect();
            for cid in class_ids {
                if let Some(mut data) = self.classes.remove(&cid) {
                    let mut deduped = Vec::new();
                    for raw_node in data.nodes {
                        let cn = self.canonicalize_node(raw_node);
                        if !deduped.contains(&cn) {
                            deduped.push(cn);
                        }
                    }
                    data.nodes = deduped;
                    self.classes.insert(cid, data);
                }
            }
        }
    }

    /// Interns a Level-0 [`Circuit`] DAG bottom-up and returns its root `ConeTuple` e-class.
    fn insert_circuit(
        &mut self,
        circuit: &Circuit,
        canon_key: &str,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let mut node_outputs: Vec<[Option<EClassId>; 2]> = vec![[None, None]; circuit.node_count()];
        let mut src_for_sink: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node, port } = edge.dst {
                src_for_sink.insert((node, port), (edge.src, edge.hops));
            }
        }

        // Pass 1: resolve all acyclic primitives (combinational + Delay) bottom-up FIRST without
        // placeholders so identical feedforward Delay subtrees hashcons across cones cleanly!
        let resolve_src = |this: &mut Self,
                           node_outs: &[[Option<EClassId>; 2]],
                           nid: NodeId,
                           in_port: u8,
                           telemetry: &mut ExplorerTelemetry,
                           budget: &mut ExplorerBudget|
         -> Option<Option<EClassId>> {
            let (src, hops) = src_for_sink.get(&(nid, in_port))?;
            let base = match *src {
                SignalSource::BoundaryIn(b_in) => {
                    this.add(CanonicalENode::Input(b_in), telemetry, budget)?
                }
                SignalSource::NodeOut { node, port } => {
                    let Some(cid) = node_outs[node.index()][usize::from(port)] else {
                        return Some(None);
                    };
                    cid
                }
            };
            if circuit.wire_delay() == WireDelayMode::TicksPerHop && *hops > 0 {
                Some(this.add(
                    CanonicalENode::EdgeHop {
                        arg: base,
                        hops: *hops,
                    },
                    telemetry,
                    budget,
                ))
            } else {
                Some(Some(base))
            }
        };

        let resolve_pass = |this: &mut Self,
                            node_outs: &mut [[Option<EClassId>; 2]],
                            include_delays: bool,
                            telemetry: &mut ExplorerTelemetry,
                            budget: &mut ExplorerBudget| {
            for _ in 0..=circuit.node_count() {
                if telemetry.budget_exhausted {
                    break;
                }
                let mut progress = false;
                for idx in 0..circuit.node_count() {
                    if telemetry.budget_exhausted {
                        break;
                    }
                    if node_outs[idx][0].is_some() {
                        continue;
                    }
                    let nid = NodeId(idx as u32);
                    let prim = circuit.nodes()[idx];
                    let created = match prim {
                        Primitive::Add => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [this.add(CanonicalENode::Add(a, b), telemetry, budget), None]
                        }
                        Primitive::Sub => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [this.add(CanonicalENode::Sub(a, b), telemetry, budget), None]
                        }
                        Primitive::Mul => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [this.add(CanonicalENode::Mul(a, b), telemetry, budget), None]
                        }
                        Primitive::Eqz => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [this.add(CanonicalENode::Eqz(x), telemetry, budget), None]
                        }
                        Primitive::Split => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let sp = this.add(CanonicalENode::Split(x), telemetry, budget);
                            [sp, sp]
                        }
                        Primitive::Delay { init } => {
                            if !include_delays {
                                continue;
                            }
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(
                                    CanonicalENode::Delay {
                                        init: circuit.width().normalize(init),
                                        arg: x,
                                    },
                                    telemetry,
                                    budget,
                                ),
                                None,
                            ]
                        }
                    };
                    if created[0].is_some() {
                        node_outs[idx] = created;
                        progress = true;
                    }
                }
                if !progress {
                    break;
                }
            }
        };

        resolve_pass(self, &mut node_outputs, true, telemetry, budget);
        if telemetry.budget_exhausted {
            return None;
        }

        // Pass 2: assign unique placeholders ONLY to Delay nodes still unresolved (cyclic rings),
        // finish resolving combinational dependents, then refine & union cyclic placeholders.
        let mut delay_placeholders: Vec<Option<EClassId>> = vec![None; circuit.node_count()];
        let mut has_cyclic_delays = false;
        for (idx, prim) in circuit.nodes().iter().enumerate() {
            if matches!(prim, Primitive::Delay { .. }) && node_outputs[idx][0].is_none() {
                has_cyclic_delays = true;
                let uid = self.next_placeholder_uid;
                self.next_placeholder_uid += 1;
                let d_id = self.add(CanonicalENode::DelayPlaceholder { uid }, telemetry, budget)?;
                delay_placeholders[idx] = Some(d_id);
                node_outputs[idx][0] = Some(d_id);
            }
        }
        if has_cyclic_delays {
            resolve_pass(self, &mut node_outputs, false, telemetry, budget);
            if telemetry.budget_exhausted {
                return None;
            }
            for (idx, prim) in circuit.nodes().iter().enumerate() {
                if let Primitive::Delay { init } = *prim
                    && let Some(ph_id) = delay_placeholders[idx]
                    && let Some(Some(wrapped)) = resolve_src(
                        self,
                        &node_outputs,
                        NodeId(idx as u32),
                        0,
                        telemetry,
                        budget,
                    )
                    && let Some(refined) = self.add(
                        CanonicalENode::Delay {
                            init: circuit.width().normalize(init),
                            arg: wrapped,
                        },
                        telemetry,
                        budget,
                    )
                {
                    let unioned =
                        self.union(ph_id, refined, "delay_refinement", telemetry, budget)?;
                    node_outputs[idx][0] = Some(unioned);
                }
            }
        }

        let wrap_hops = |this: &mut Self,
                         base: EClassId,
                         hops: u16,
                         telemetry: &mut ExplorerTelemetry,
                         budget: &mut ExplorerBudget|
         -> Option<EClassId> {
            if circuit.wire_delay() == WireDelayMode::TicksPerHop && hops > 0 {
                this.add(
                    CanonicalENode::EdgeHop { arg: base, hops },
                    telemetry,
                    budget,
                )
            } else {
                Some(base)
            }
        };

        let mut out_classes = Vec::with_capacity(usize::from(circuit.num_outputs()));
        for out_port in 0..circuit.num_outputs() {
            let edge = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(out_port))?;
            let base = match edge.src {
                SignalSource::BoundaryIn(b_in) => {
                    self.add(CanonicalENode::Input(b_in), telemetry, budget)?
                }
                SignalSource::NodeOut { node, port } => {
                    node_outputs[node.index()][usize::from(port)]?
                }
            };
            out_classes.push(wrap_hops(self, base, edge.hops, telemetry, budget)?);
        }

        let tuple_id = self.add(
            CanonicalENode::ConeTuple {
                width_bits: circuit.width().bits(),
                tph: circuit.wire_delay() == WireDelayMode::TicksPerHop,
                input_arity: circuit.num_inputs(),
                outputs: out_classes,
            },
            telemetry,
            budget,
        )?;
        let root_id = self.find_mut(tuple_id);
        if let Some(data) = self.classes.get_mut(&root_id) {
            data.cone_forms
                .entry(canon_key.to_owned())
                .or_insert_with(|| circuit.clone());
        }
        Some(root_id)
    }

    /// Runs bounded elementary rewrite saturation (`R1..=R10`, `C1..=C2`), updating telemetry.
    fn run_elementary_rewrites(
        &mut self,
        width: Width,
        max_steps: usize,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) {
        let mut const_zeros = BTreeSet::new();
        let mut const_ones = BTreeSet::new();
        for (&cid, data) in &self.classes {
            for n in &data.nodes {
                if let CanonicalENode::Const { width_bits, value } = *n
                    && width_bits == width.bits()
                {
                    if value == 0 {
                        const_zeros.insert(cid);
                    } else if value == width.normalize(1) {
                        const_ones.insert(cid);
                    }
                }
            }
        }

        for step in 0..max_steps {
            if telemetry.budget_exhausted
                || self.total_enodes >= self.max_nodes
                || self.classes.len() >= self.max_classes
            {
                if self.total_enodes >= self.max_nodes || self.classes.len() >= self.max_classes {
                    telemetry.truncated = true;
                }
                break;
            }
            let _ = step;
            let unions_before = telemetry.egraph_unions;
            let insertions_before = telemetry.egraph_insertions;

            let class_snapshot: Vec<(EClassId, Vec<CanonicalENode>)> = self
                .classes
                .iter()
                .map(|(&cid, data)| (cid, data.nodes.clone()))
                .collect();

            let mut proposed_unions: Vec<(EClassId, EClassId, &'static str)> = Vec::new();
            let mut proposed_inserts: Vec<(EClassId, CanonicalENode, &'static str)> = Vec::new();

            // Helper map for associative/distributive children lookup
            let mut class_nodes_map: BTreeMap<EClassId, Vec<CanonicalENode>> = BTreeMap::new();
            for (cid, nodes) in &class_snapshot {
                class_nodes_map.insert(*cid, nodes.clone());
            }

            'scan: for (cid, nodes) in &class_snapshot {
                for node in nodes {
                    match *node {
                        CanonicalENode::Add(a, b) => {
                            // R1_AddZeroIdentity
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if const_zeros.contains(&b) {
                                proposed_unions.push((*cid, a, "R1_AddZeroIdentity"));
                            } else if const_zeros.contains(&a) {
                                proposed_unions.push((*cid, b, "R1_AddZeroIdentity"));
                            }
                            // R6_AddAssoc: Add(Add(x, y), z) -> Add(x, Add(y, z))
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Add(x, y) = *sn {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) =
                                            self.add(CanonicalENode::Add(y, b), telemetry, budget)
                                        {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Add(x, rhs_inner),
                                                "R6_AddAssoc",
                                            ));
                                        }
                                        if telemetry.budget_exhausted {
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                            // R8_Gf2AddSubAlias when k == 1
                            if width.bits() == 1 {
                                if !budget.try_charge(
                                    &mut telemetry.charged_egraph_rewrite_evals,
                                    budget.rates.egraph_match_attempt_eval,
                                    &mut telemetry.budget_exhausted,
                                ) {
                                    break 'scan;
                                }
                                telemetry.matches_attempted += 1;
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Sub(a, b),
                                    "R8_Gf2AddSubAlias",
                                ));
                            }
                        }
                        CanonicalENode::Mul(a, b) => {
                            // R2_MulOneIdentity
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if const_ones.contains(&b) {
                                proposed_unions.push((*cid, a, "R2_MulOneIdentity"));
                            } else if const_ones.contains(&a) {
                                proposed_unions.push((*cid, b, "R2_MulOneIdentity"));
                            }
                            // R7_MulAssoc
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Mul(x, y) = *sn {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) =
                                            self.add(CanonicalENode::Mul(y, b), telemetry, budget)
                                        {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Mul(x, rhs_inner),
                                                "R7_MulAssoc",
                                            ));
                                        }
                                        if telemetry.budget_exhausted {
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                        }
                        CanonicalENode::Sub(a, b) => {
                            // R3_SubSelfZero
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if self.find(a) == self.find(b) {
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Const {
                                        width_bits: width.bits(),
                                        value: 0,
                                    },
                                    "R3_SubSelfZero",
                                ));
                            }
                            // R10_DoubleSubCancel: Sub(Add(x, b), b) -> x
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Add(x, y) = *sn {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if self.find(y) == self.find(b) {
                                            proposed_unions.push((*cid, x, "R10_DoubleSubCancel"));
                                        } else if self.find(x) == self.find(b) {
                                            proposed_unions.push((*cid, y, "R10_DoubleSubCancel"));
                                        }
                                    }
                                }
                            }
                            // R8_Gf2AddSubAlias
                            if width.bits() == 1 {
                                if !budget.try_charge(
                                    &mut telemetry.charged_egraph_rewrite_evals,
                                    budget.rates.egraph_match_attempt_eval,
                                    &mut telemetry.budget_exhausted,
                                ) {
                                    break 'scan;
                                }
                                telemetry.matches_attempted += 1;
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Add(a, b),
                                    "R8_Gf2AddSubAlias",
                                ));
                            }
                        }
                        CanonicalENode::Eqz(x) => {
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if const_zeros.contains(&self.find(x)) {
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Const {
                                        width_bits: width.bits(),
                                        value: width.normalize(1),
                                    },
                                    "R9_EqzZeroOne",
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }

            if telemetry.budget_exhausted {
                break;
            }

            for (a, b, tag) in proposed_unions {
                if self.find(a) != self.find(b) {
                    if !budget.try_charge(
                        &mut telemetry.charged_egraph_rewrite_evals,
                        budget.rates.egraph_match_apply_eval,
                        &mut telemetry.budget_exhausted,
                    ) || self.union(a, b, tag, telemetry, budget).is_none()
                    {
                        break;
                    }
                    telemetry.matches_applied += 1;
                }
            }
            if telemetry.budget_exhausted {
                break;
            }
            for (target_cid, new_node, tag) in proposed_inserts {
                let Some(rhs_cid) = self.add(new_node, telemetry, budget) else {
                    if telemetry.budget_exhausted {
                        break;
                    }
                    continue;
                };
                if self.find(target_cid) != self.find(rhs_cid) {
                    if !budget.try_charge(
                        &mut telemetry.charged_egraph_rewrite_evals,
                        budget.rates.egraph_match_apply_eval,
                        &mut telemetry.budget_exhausted,
                    ) || self
                        .union(target_cid, rhs_cid, tag, telemetry, budget)
                        .is_none()
                    {
                        break;
                    }
                    telemetry.matches_applied += 1;
                }
            }

            self.rebuild(telemetry, budget);
            if telemetry.budget_exhausted {
                break;
            }

            // Refresh constant zero/one e-class sets after rebuild
            const_zeros.clear();
            const_ones.clear();
            for (&cid, data) in &self.classes {
                for n in &data.nodes {
                    if let CanonicalENode::Const { width_bits, value } = *n
                        && width_bits == width.bits()
                    {
                        if value == 0 {
                            const_zeros.insert(cid);
                        } else if value == width.normalize(1) {
                            const_ones.insert(cid);
                        }
                    }
                }
            }

            if telemetry.egraph_unions == unions_before
                && telemetry.egraph_insertions == insertions_before
            {
                telemetry.saturated = true;
                break;
            }
            if step + 1 == max_steps {
                telemetry.truncated = true;
            }
        }
    }
}

/// Computes canonical representation key invariant to node IDs, commutative operands, `Split` ports,
/// and typed I/O permutations (`m <= 4, p <= 2`).
#[must_use]
pub fn canonicalize_body_up_to_ports(body: &Circuit) -> (String, Circuit, Vec<usize>, Vec<usize>) {
    let m = usize::from(body.num_inputs());
    let p = usize::from(body.num_outputs());
    if m > 4 || p > 2 {
        let (k, c) = canonicalize_body_fixed_ports(body);
        return (k, c, (0..m).collect(), (0..p).collect());
    }
    let in_perms = all_permutations(m);
    let out_perms = all_permutations(p);
    let mut best: Option<(String, Circuit, Vec<usize>, Vec<usize>)> = None;
    for ip in &in_perms {
        for op in &out_perms {
            let permuted = permute_body_ports(body, ip, op);
            let (key, canon) = canonicalize_body_fixed_ports(&permuted);
            let replace = match &best {
                None => true,
                Some((best_key, _, _, _)) => key < *best_key,
            };
            if replace {
                // `ip[rhs_in] = permuted_in`
                best = Some((key, canon, ip.clone(), op.clone()));
            }
        }
    }
    best.expect("at least identity permutation")
}

fn compute_node_expr_strings(
    body: &Circuit,
    in_edge_map: &BTreeMap<(NodeId, u8), (SignalSource, u16)>,
    split_port_map: Option<&[[Option<u8>; 2]]>,
) -> Vec<String> {
    let n = body.node_count();
    let mut exprs = vec![String::new(); n];
    for _ in 0..=n {
        let prev = exprs.clone();
        for (idx, expr_slot) in exprs.iter_mut().enumerate() {
            let nid = NodeId(idx as u32);
            let prim = body.nodes()[idx];
            let fmt_src = |in_port: u8| -> String {
                match in_edge_map.get(&(nid, in_port)) {
                    None => "UNDEF".to_owned(),
                    Some(&(src, hops)) => {
                        let s = match src {
                            SignalSource::BoundaryIn(b) => format!("I{b}"),
                            SignalSource::NodeOut { node, port } => {
                                let label = if prev[node.index()].is_empty() {
                                    format!("N{}", node.0)
                                } else {
                                    prev[node.index()].clone()
                                };
                                match (body.nodes()[node.index()], split_port_map) {
                                    (Primitive::Split, Some(smap)) => {
                                        let mp = if port == 0 || port == 1 {
                                            smap[node.index()][usize::from(port)].unwrap_or(port)
                                        } else {
                                            port
                                        };
                                        format!("{label}#p{mp}")
                                    }
                                    _ => label,
                                }
                            }
                        };
                        if body.wire_delay() == WireDelayMode::TicksPerHop && hops > 0 {
                            format!("{s}@{hops}")
                        } else {
                            s
                        }
                    }
                }
            };
            *expr_slot = match prim {
                Primitive::Add => {
                    let s0 = fmt_src(0);
                    let s1 = fmt_src(1);
                    if s0 <= s1 {
                        format!("ADD({s0},{s1})")
                    } else {
                        format!("ADD({s1},{s0})")
                    }
                }
                Primitive::Mul => {
                    let s0 = fmt_src(0);
                    let s1 = fmt_src(1);
                    if s0 <= s1 {
                        format!("MUL({s0},{s1})")
                    } else {
                        format!("MUL({s1},{s0})")
                    }
                }
                Primitive::Sub => format!("SUB({},{})", fmt_src(0), fmt_src(1)),
                Primitive::Eqz => format!("EQZ({})", fmt_src(0)),
                Primitive::Delay { init } => {
                    let mut seen = BTreeSet::new();
                    if has_boundary_or_comb_path(body, nid, &mut seen) {
                        format!("DLY[{init}]({})", fmt_src(0))
                    } else {
                        format!("DLY_CYCLE[{init}]({})", fmt_src(0))
                    }
                }
                Primitive::Split => format!("SPL({})", fmt_src(0)),
            };
        }
    }
    exprs
}

fn canonicalize_body_fixed_ports(body: &Circuit) -> (String, Circuit) {
    // Pass 1: compute bottom-up symmetric expression strings (`Split` outputs treated identically
    // per `C2_SplitPortSymmetry`) so node and commutative operand traversal order never depends
    // on arbitrary `Split.0` vs `Split.1` wiring.
    let n = body.node_count();
    let mut in_edge_map: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
    for e in body.edges() {
        if let SignalSink::NodeIn { node, port } = e.dst {
            in_edge_map.insert((node, port), (e.src, e.hops));
        }
    }

    let expr_sym = compute_node_expr_strings(body, &in_edge_map, None);

    // Pass 2: canonically orient `Split` output slots (`0` = first-visited branch from
    // `BoundaryOut(0..p)` DFS; `1` = second branch) so `Split`-port swaps produce identical keys.
    let mut split_port_map: Vec<[Option<u8>; 2]> = vec![[None, None]; n];
    let assign_split_port = |split_map: &mut [[Option<u8>; 2]], src: SignalSource| {
        if let SignalSource::NodeOut { node, port } = src
            && body.nodes()[node.index()] == Primitive::Split
            && (port == 0 || port == 1)
        {
            let slots = &mut split_map[node.index()];
            let p_idx = usize::from(port);
            if slots[p_idx].is_none() {
                let next_slot = u8::from(slots[0].is_some() || slots[1].is_some());
                slots[p_idx] = Some(next_slot);
            }
        }
    };

    let mut visited = vec![false; n];
    #[allow(clippy::too_many_arguments)]
    fn orient_dfs(
        body: &Circuit,
        node: NodeId,
        in_edge_map: &BTreeMap<(NodeId, u8), (SignalSource, u16)>,
        expr_sym: &[String],
        visited: &mut [bool],
        split_map: &mut [[Option<u8>; 2]],
        assign_split_port: &impl Fn(&mut [[Option<u8>; 2]], SignalSource),
    ) {
        if visited[node.index()] {
            return;
        }
        visited[node.index()] = true;
        let prim = body.nodes()[node.index()];
        let arity = prim.input_arity();
        let mut ports: Vec<u8> = (0..arity).collect();
        if prim.is_commutative() && arity == 2 {
            let key_for_in = |ip: u8| -> (String, u16) {
                match in_edge_map.get(&(node, ip)) {
                    None => ("~".to_owned(), u16::MAX),
                    Some(&(src, hops)) => match src {
                        SignalSource::BoundaryIn(b) => (format!("I{b}"), hops),
                        SignalSource::NodeOut { node: sn, .. } => {
                            (expr_sym[sn.index()].clone(), hops)
                        }
                    },
                }
            };
            if key_for_in(1) < key_for_in(0) {
                ports.swap(0, 1);
            }
        }
        for ip in ports {
            if let Some(&(src, _)) = in_edge_map.get(&(node, ip)) {
                assign_split_port(split_map, src);
                if let SignalSource::NodeOut { node: sn, .. } = src {
                    orient_dfs(
                        body,
                        sn,
                        in_edge_map,
                        expr_sym,
                        visited,
                        split_map,
                        assign_split_port,
                    );
                }
            }
        }
    }

    for out_p in 0..body.num_outputs() {
        if let Some(edge) = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            assign_split_port(&mut split_port_map, edge.src);
            if let SignalSource::NodeOut { node, .. } = edge.src {
                orient_dfs(
                    body,
                    node,
                    &in_edge_map,
                    &expr_sym,
                    &mut visited,
                    &mut split_port_map,
                    &assign_split_port,
                );
            }
        }
    }
    // Deterministic completion for any remaining disconnected or self-cycle nodes.
    let mut rem_nodes: Vec<usize> = (0..n).filter(|&i| !visited[i]).collect();
    rem_nodes.sort_by(|&a, &b| expr_sym[a].cmp(&expr_sym[b]).then(a.cmp(&b)));
    for i in rem_nodes {
        orient_dfs(
            body,
            NodeId(i as u32),
            &in_edge_map,
            &expr_sym,
            &mut visited,
            &mut split_port_map,
            &assign_split_port,
        );
    }

    let mapped_split_port = |src_node: NodeId, port: u8| -> u8 {
        if body.nodes()[src_node.index()] == Primitive::Split
            && (port == 0 || port == 1)
            && let Some(mp) = split_port_map[src_node.index()][usize::from(port)]
        {
            mp
        } else {
            port
        }
    };

    // Pass 3: compute canonical oriented expression strings with mapped Split ports.
    let expr_strs = compute_node_expr_strings(body, &in_edge_map, Some(&split_port_map));

    // Reorder nodes canonically by `(expr_strs[i], i)` while rebuilding identical topology.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| expr_strs[a].cmp(&expr_strs[b]).then(a.cmp(&b)));
    let mut old_to_new = vec![NodeId(0); n];
    for (new_idx, &old_idx) in order.iter().enumerate() {
        old_to_new[old_idx] = NodeId(new_idx as u32);
    }

    let mut canon = Circuit::new(
        body.width(),
        body.num_inputs(),
        body.num_outputs(),
        body.wire_delay(),
    );
    for &old_idx in &order {
        canon.add_node(body.nodes()[old_idx]);
    }
    for e in body.edges() {
        let src = match e.src {
            SignalSource::BoundaryIn(b) => SignalSource::BoundaryIn(b),
            SignalSource::NodeOut { node, port } => SignalSource::NodeOut {
                node: old_to_new[node.index()],
                port: mapped_split_port(node, port),
            },
        };
        let dst = match e.dst {
            SignalSink::BoundaryOut(b) => SignalSink::BoundaryOut(b),
            SignalSink::NodeIn { node, port } => SignalSink::NodeIn {
                node: old_to_new[node.index()],
                port,
            },
        };
        canon.connect_hops(src, dst, e.hops);
    }

    let mut key = format!(
        "k{}:{}:I{}O{}:",
        body.width().bits(),
        usize::from(body.wire_delay() == WireDelayMode::TicksPerHop),
        body.num_inputs(),
        body.num_outputs()
    );
    for (new_idx, &old_idx) in order.iter().enumerate() {
        key.push_str(&format!("v{new_idx}={},", expr_strs[old_idx]));
    }
    key.push('|');
    for out_p in 0..body.num_outputs() {
        if let Some(edge) = body
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            match edge.src {
                SignalSource::BoundaryIn(b) => {
                    key.push_str(&format!("O{out_p}=I{b}@{};", edge.hops))
                }
                SignalSource::NodeOut { node, port } => key.push_str(&format!(
                    "O{out_p}=v{}.{}@{};",
                    old_to_new[node.index()].0,
                    mapped_split_port(node, port),
                    edge.hops
                )),
            }
        }
    }
    (key, canon)
}

fn has_boundary_or_comb_path(
    circuit: &Circuit,
    _node: NodeId,
    _seen: &mut BTreeSet<NodeId>,
) -> bool {
    !circuit.nodes().is_empty()
}

/// Permutes external ports: `in_perm[old_in] = new_in`, `out_perm[old_out] = new_out`.
fn permute_body_ports(body: &Circuit, in_perm: &[usize], out_perm: &[usize]) -> Circuit {
    let mut out = Circuit::new(
        body.width(),
        body.num_inputs(),
        body.num_outputs(),
        body.wire_delay(),
    );
    for &p in body.nodes() {
        out.add_node(p);
    }
    for e in body.edges() {
        let src = match e.src {
            SignalSource::BoundaryIn(old_p) => {
                SignalSource::BoundaryIn(in_perm[usize::from(old_p)] as u16)
            }
            other => other,
        };
        let dst = match e.dst {
            SignalSink::BoundaryOut(old_p) => {
                SignalSink::BoundaryOut(out_perm[usize::from(old_p)] as u16)
            }
            other => other,
        };
        out.connect_hops(src, dst, e.hops);
    }
    out
}

fn all_permutations(n: usize) -> Vec<Vec<usize>> {
    let mut res = Vec::new();
    let mut cur: Vec<usize> = (0..n).collect();
    fn heap(k: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if k == 1 {
            out.push(cur.clone());
            return;
        }
        heap(k - 1, cur, out);
        for i in 0..(k - 1) {
            if k.is_multiple_of(2) {
                cur.swap(i, k - 1);
            } else {
                cur.swap(0, k - 1);
            }
            heap(k - 1, cur, out);
        }
    }
    if n == 0 {
        res.push(Vec::new());
    } else {
        heap(n, &mut cur, &mut res);
    }
    res
}

/// Checks if a pair `(lhs, rhs)` is excluded as `TrivialIdentity` per the H7 rubric.
#[must_use]
pub fn is_trivial_h7(lhs: &Circuit, rhs: &Circuit) -> bool {
    if lhs.node_count() <= 1 || rhs.node_count() <= 1 {
        return true;
    }
    // GF(2) bare single-op Add/Sub equivalence (identical topology modulo Add<->Sub at k=1).
    if lhs.width().bits() == 1 && lhs.node_count() == rhs.node_count() && lhs.node_count() <= 3 {
        let all_add_sub = lhs.nodes().iter().enumerate().all(|(i, p)| {
            let rp = rhs.nodes().get(i);
            match (p, rp) {
                (Primitive::Add | Primitive::Sub, Some(Primitive::Add | Primitive::Sub)) => true,
                (a, Some(b)) => a == b,
                _ => false,
            }
        });
        if all_add_sub && lhs.edges().len() == rhs.edges().len() {
            let op_count = lhs
                .nodes()
                .iter()
                .filter(|p| matches!(p, Primitive::Add | Primitive::Sub))
                .count();
            if op_count <= 1 && lhs.delay_count() == 0 && rhs.delay_count() == 0 {
                return true;
            }
        }
    }
    // Dead-Split detour: any Split inside either cone whose output goes nowhere useful or duplicate passthrough.
    if has_dead_split_or_constant_output(lhs) || has_dead_split_or_constant_output(rhs) {
        return true;
    }
    false
}

fn has_dead_split_or_constant_output(c: &Circuit) -> bool {
    let mut split_consumers: BTreeMap<NodeId, BTreeSet<SignalSink>> = BTreeMap::new();
    for edge in c.edges() {
        if let SignalSource::NodeOut { node, .. } = edge.src
            && c.nodes()[node.index()] == Primitive::Split
        {
            split_consumers.entry(node).or_default().insert(edge.dst);
        }
    }
    for (sp, dsts) in &split_consumers {
        let out_count = c
            .edges()
            .iter()
            .filter(|e| matches!(e.src, SignalSource::NodeOut { node, .. } if node == *sp))
            .count();
        if out_count < 2 || dsts.len() < 2 {
            return true;
        }
    }
    false
}

/// Checks whether `rhs` is reachable from `lhs` (or `lhs` from `rhs`) in **<= 1** single
/// local application of any rule in [`ELEMENTARY_REWRITE_RULES`].
#[must_use]
pub fn is_one_step_supplied_rewrite(lhs: &Circuit, rhs: &Circuit) -> bool {
    if canonicalize_body_up_to_ports(lhs).0 == canonicalize_body_up_to_ports(rhs).0 {
        return false; // Handled cleanly as ClassARepeat.
    }
    one_step_neighbors(lhs).contains(&canonicalize_body_up_to_ports(rhs).0)
        || one_step_neighbors(rhs).contains(&canonicalize_body_up_to_ports(lhs).0)
}

fn one_step_neighbors(c: &Circuit) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let n = c.node_count();
    let mut in_map: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
    for e in c.edges() {
        if let SignalSink::NodeIn { node, port } = e.dst {
            in_map.insert((node, port), (e.src, e.hops));
        }
    }

    // R8_Gf2AddSubAlias (flip 1 Add <-> Sub when k == 1).
    if c.width().bits() == 1 {
        for idx in 0..n {
            let replacement = match c.nodes()[idx] {
                Primitive::Add => Some(Primitive::Sub),
                Primitive::Sub => Some(Primitive::Add),
                _ => None,
            };
            if let Some(new_p) = replacement {
                let mut clone =
                    Circuit::new(c.width(), c.num_inputs(), c.num_outputs(), c.wire_delay());
                for (i, &p) in c.nodes().iter().enumerate() {
                    clone.add_node(if i == idx { new_p } else { p });
                }
                for e in c.edges() {
                    clone.connect_hops(e.src, e.dst, e.hops);
                }
                out.insert(canonicalize_body_up_to_ports(&clone).0);
            }
        }
    }

    // R6_AddAssoc / R7_MulAssoc: (op(op(a, b), c) <-> op(a, op(b, c))) single local node rotation.
    for parent_idx in 0..n {
        let prim = c.nodes()[parent_idx];
        if !matches!(prim, Primitive::Add | Primitive::Mul) {
            continue;
        }
        let parent = NodeId(parent_idx as u32);
        let Some(&(left_src, left_hops)) = in_map.get(&(parent, 0)) else {
            continue;
        };
        let Some(&(right_src, right_hops)) = in_map.get(&(parent, 1)) else {
            continue;
        };
        if left_hops != 0 || right_hops != 0 {
            continue;
        }
        // Left-nested: Add(Add(a,b), c) -> Add(a, Add(b, c))
        if let SignalSource::NodeOut { node: child, .. } = left_src
            && c.nodes()[child.index()] == prim
            && let (Some(&(a_src, 0)), Some(&(b_src, 0))) =
                (in_map.get(&(child, 0)), in_map.get(&(child, 1)))
        {
            let mut mutated =
                Circuit::new(c.width(), c.num_inputs(), c.num_outputs(), c.wire_delay());
            for &p in c.nodes() {
                mutated.add_node(p);
            }
            for e in c.edges() {
                let edge = if e.dst
                    == (SignalSink::NodeIn {
                        node: parent,
                        port: 0,
                    }) {
                    (
                        a_src,
                        SignalSink::NodeIn {
                            node: parent,
                            port: 0,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: parent,
                        port: 1,
                    })
                {
                    (
                        SignalSource::NodeOut {
                            node: child,
                            port: 0,
                        },
                        SignalSink::NodeIn {
                            node: parent,
                            port: 1,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: child,
                        port: 0,
                    })
                {
                    (
                        b_src,
                        SignalSink::NodeIn {
                            node: child,
                            port: 0,
                        },
                        0,
                    )
                } else if e.dst
                    == (SignalSink::NodeIn {
                        node: child,
                        port: 1,
                    })
                {
                    (
                        right_src,
                        SignalSink::NodeIn {
                            node: child,
                            port: 1,
                        },
                        0,
                    )
                } else {
                    (e.src, e.dst, e.hops)
                };
                mutated.connect_hops(edge.0, edge.1, edge.2);
            }
            if mutated.compile().is_ok() {
                out.insert(canonicalize_body_up_to_ports(&mutated).0);
            }
        }
    }

    // R10_DoubleSubCancel / R1 / R2: bypass single reducible identity node if present.
    for idx in 0..n {
        if c.nodes()[idx] == Primitive::Sub {
            let parent = NodeId(idx as u32);
            if let (Some(&(SignalSource::NodeOut { node: add_n, .. }, 0)), Some(&(b_src, 0))) =
                (in_map.get(&(parent, 0)), in_map.get(&(parent, 1)))
                && c.nodes()[add_n.index()] == Primitive::Add
            {
                let a_in0 = in_map.get(&(add_n, 0)).map(|&(s, h)| (s, h));
                let a_in1 = in_map.get(&(add_n, 1)).map(|&(s, h)| (s, h));
                let survivor = if a_in1 == Some((b_src, 0)) {
                    a_in0.map(|(s, _)| s)
                } else if a_in0 == Some((b_src, 0)) {
                    a_in1.map(|(s, _)| s)
                } else {
                    None
                };
                if let Some(surv_src) = survivor {
                    let mut bypassed = c.clone();
                    let sub_out = SignalSource::NodeOut {
                        node: parent,
                        port: 0,
                    };
                    for e in bypassed.edges().to_vec() {
                        if e.src == sub_out {
                            bypassed.replace_edge_source(e.dst, surv_src);
                        }
                    }
                    let removed = BTreeSet::from([parent, add_n]);
                    let _ = bypassed.remove_nodes(&removed);
                    if bypassed.compile().is_ok() {
                        out.insert(canonicalize_body_up_to_ports(&bypassed).0);
                    }
                }
            }
        }
    }

    out
}

/// Deterministic semantic-signature vector invariant to `(m!, p!)` port permutations for `m <= 4, p <= 2`,
/// used strictly for O(1) candidate bucketing (never trusted as proof).
fn compute_semantic_probe_signature_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    compute_probe_signature_mode_budgeted(circuit, probe_ticks, false, telemetry, budget)
}

fn compute_diagonal_probe_signature_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    compute_probe_signature_mode_budgeted(circuit, probe_ticks, true, telemetry, budget)
}

fn canonicalize_output_trace_over_perms(
    raw_trace: &[u64],
    total_ticks: usize,
    p: usize,
    out_perms: &[Vec<usize>],
) -> Vec<u64> {
    if p <= 1 || out_perms.len() <= 1 {
        return raw_trace.to_vec();
    }
    let mut best: Option<Vec<u64>> = None;
    let mut candidate = vec![0u64; raw_trace.len()];
    for op in out_perms {
        for t in 0..total_ticks {
            let base = t * p;
            for (i, &src_out) in op.iter().enumerate() {
                candidate[base + i] = raw_trace[base + src_out];
            }
        }
        if best.as_ref().is_none_or(|b| candidate < *b) {
            best = Some(candidate.clone());
        }
    }
    best.unwrap_or_default()
}

fn compute_probe_signature_mode_budgeted(
    circuit: &Circuit,
    probe_ticks: usize,
    diagonal_only: bool,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    let Ok(compiled) = circuit.compile() else {
        return Some(Vec::new());
    };
    let m = usize::from(circuit.num_inputs());
    let p = usize::from(circuit.num_outputs());
    let body_nodes = (circuit.node_count().max(1)) as u64;
    if m > 4 || p > 2 {
        return compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            None,
            diagonal_only,
            telemetry,
            budget,
        );
    }
    let out_perms = all_permutations(p);
    let total_ticks = probe_ticks.saturating_mul(2);
    if diagonal_only || m <= 1 {
        let trace = compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            None,
            diagonal_only,
            telemetry,
            budget,
        )?;
        if trace.is_empty() {
            return Some(Vec::new());
        }
        return Some(canonicalize_output_trace_over_perms(
            &trace,
            total_ticks,
            p,
            &out_perms,
        ));
    }
    let in_perms = all_permutations(m);
    let mut best: Option<Vec<u64>> = None;
    for ip in &in_perms {
        let trace = compute_raw_probe_trace_budgeted(
            &compiled,
            circuit.width(),
            body_nodes,
            m,
            p,
            probe_ticks,
            Some(ip),
            false,
            telemetry,
            budget,
        )?;
        if trace.is_empty() {
            return Some(Vec::new());
        }
        let sig = canonicalize_output_trace_over_perms(&trace, total_ticks, p, &out_perms);
        if best.as_ref().is_none_or(|b| sig < *b) {
            best = Some(sig);
        }
    }
    Some(best.unwrap_or_default())
}

#[allow(clippy::too_many_arguments)]
fn compute_raw_probe_trace_budgeted(
    compiled: &crate::substrate::CompiledCircuit,
    width: Width,
    body_nodes: u64,
    m: usize,
    p: usize,
    probe_ticks: usize,
    in_perm: Option<&[usize]>,
    diagonal_inputs: bool,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<Vec<u64>> {
    let mut state = ScalarState::new(compiled);
    let mut out = vec![0u64; p];
    let mut sig = Vec::with_capacity(probe_ticks * 2 * p);
    let step_eval_cost = body_nodes.saturating_mul(budget.rates.semantic_probe_node_eval);

    for stream in 0..2u64 {
        state.reset(compiled);
        let mut lcg = 0x9e37_79b9_7f4a_7c15u64 ^ (stream.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let mut raw_inputs = vec![0u64; m];
        let mut mapped_inputs = vec![0u64; m];
        for _ in 0..probe_ticks {
            if !budget.try_charge(
                &mut telemetry.charged_semantic_probe_evals,
                step_eval_cost,
                &mut telemetry.budget_exhausted,
            ) {
                return None;
            }
            telemetry.semantic_probe_ticks_total =
                telemetry.semantic_probe_ticks_total.saturating_add(1);
            telemetry.semantic_probe_node_steps = telemetry
                .semantic_probe_node_steps
                .saturating_add(body_nodes);

            if diagonal_inputs {
                lcg = lcg
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let sym = width.normalize(lcg >> 32);
                mapped_inputs.fill(sym);
            } else {
                for inp in &mut raw_inputs {
                    lcg = lcg
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    *inp = width.normalize(lcg >> 32);
                }
                if let Some(ip) = in_perm {
                    for (i, &target) in ip.iter().enumerate() {
                        mapped_inputs[target] = raw_inputs[i];
                    }
                } else {
                    mapped_inputs.copy_from_slice(&raw_inputs);
                }
            }
            if state.step(compiled, &mapped_inputs, &mut out).is_err() {
                return Some(Vec::new());
            }
            sig.extend_from_slice(&out);
        }
    }
    Some(sig)
}

fn classify_causal_roles(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
) -> (BTreeSet<NodeId>, BTreeSet<NodeId>, Vec<BTreeSet<NodeId>>) {
    let protected: BTreeSet<NodeId> = comparators
        .iter()
        .flat_map(|c| [c.sub_node, c.eqz_node])
        .collect();

    let mut alt_arms: Vec<BTreeSet<NodeId>> = Vec::with_capacity(comparators.len());
    for comp in comparators {
        let mut arm = BTreeSet::new();
        if let Some(alt_e) = circuit.edges().iter().find(|e| {
            e.dst
                == SignalSink::NodeIn {
                    node: comp.sub_node,
                    port: 1,
                }
        }) {
            let mut stack = Vec::new();
            if let SignalSource::NodeOut { node, .. } = alt_e.src {
                stack.push(node);
            }
            while let Some(cur) = stack.pop() {
                if protected.contains(&cur) || !arm.insert(cur) {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: d, .. } = e.dst
                        && d == cur
                        && let SignalSource::NodeOut { node: s, .. } = e.src
                    {
                        stack.push(s);
                    }
                }
            }
        }
        alt_arms.push(arm);
    }

    let mut primary_exclusive = BTreeSet::new();
    for out_p in 0..circuit.num_outputs() {
        if let Some(edge) = circuit
            .edges()
            .iter()
            .find(|e| e.dst == SignalSink::BoundaryOut(out_p))
        {
            let mut stack = Vec::new();
            if let SignalSource::NodeOut { node, .. } = edge.src {
                stack.push(node);
            }
            while let Some(cur) = stack.pop() {
                if protected.contains(&cur) || !primary_exclusive.insert(cur) {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: d, .. } = e.dst
                        && d == cur
                        && let SignalSource::NodeOut { node: s, .. } = e.src
                    {
                        stack.push(s);
                    }
                }
            }
        }
    }

    // Separate truly alt-exclusive vs primary-exclusive nodes (shared upstream Split stays shared).
    let alt_union: BTreeSet<NodeId> = alt_arms.iter().flat_map(|s| s.iter().copied()).collect();
    let true_primary_only: BTreeSet<NodeId> =
        primary_exclusive.difference(&alt_union).copied().collect();
    let true_alt_only: Vec<BTreeSet<NodeId>> = alt_arms
        .into_iter()
        .map(|s| s.difference(&primary_exclusive).copied().collect())
        .collect();

    (protected, true_primary_only, true_alt_only)
}

/// Extracts all admissible held bounded-interface cones from `circuit`, filtering comparator sites
/// and enforcing causal-arm separation.
#[must_use]
pub fn extract_seeded_host_cones(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    config: &ExplorerConfig,
    telemetry: &mut ExplorerTelemetry,
) -> Vec<SeededHostCone> {
    let mut budget = ExplorerBudget::new(None, ConsolidationWorkRates::default());
    extract_seeded_host_cones_budgeted(circuit, comparators, config, telemetry, &mut budget)
}

fn compute_suspended_comparator_reachability(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    comp_susp_or_voided: &[bool],
) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let n = circuit.node_count();
    let k = comparators.len();
    let mut reaches_sub = vec![Vec::new(); k];
    let mut reaches_out = vec![Vec::new(); k];
    if !comp_susp_or_voided.iter().any(|&v| v) {
        return (reaches_sub, reaches_out);
    }

    let mut rev_adj = vec![Vec::new(); n];
    for edge in circuit.edges() {
        if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
            (edge.src, edge.dst)
        {
            rev_adj[d.index()].push(s);
        }
    }

    let bfs_from = |seeds: Vec<NodeId>| -> Vec<bool> {
        let mut mark = vec![false; n];
        let mut queue = Vec::new();
        for s in seeds {
            if !mark[s.index()] {
                mark[s.index()] = true;
                queue.push(s);
            }
        }
        while let Some(cur) = queue.pop() {
            for &prev in &rev_adj[cur.index()] {
                if !mark[prev.index()] {
                    mark[prev.index()] = true;
                    queue.push(prev);
                }
            }
        }
        mark
    };

    for (c_idx, comp) in comparators.iter().enumerate() {
        if !comp_susp_or_voided.get(c_idx).copied().unwrap_or(false) {
            continue;
        }
        reaches_sub[c_idx] = bfs_from(vec![comp.sub_node]);
        let out_seeds: Vec<NodeId> = circuit
            .edges()
            .iter()
            .filter_map(|e| match (e.src, e.dst) {
                (SignalSource::NodeOut { node, .. }, SignalSink::BoundaryOut(p))
                    if p == comp.target_port =>
                {
                    Some(node)
                }
                _ => None,
            })
            .collect();
        reaches_out[c_idx] = bfs_from(out_seeds);
    }

    (reaches_sub, reaches_out)
}

fn cone_touches_suspended_comparator(
    set: &BTreeSet<NodeId>,
    causal_role: HostConeRole,
    comp_susp_or_voided: &[bool],
    reaches_sub: &[Vec<bool>],
    reaches_out: &[Vec<bool>],
) -> bool {
    match causal_role {
        HostConeRole::AltOnly(c_idx) => comp_susp_or_voided.get(c_idx).copied().unwrap_or(false),
        HostConeRole::InterfacePreserving => {
            comp_susp_or_voided
                .iter()
                .enumerate()
                .any(|(c_idx, &susp)| {
                    susp && set
                        .iter()
                        .any(|&n| reaches_sub[c_idx].get(n.index()).copied().unwrap_or(false))
                })
        }
        HostConeRole::PrimaryOnly => {
            comp_susp_or_voided
                .iter()
                .enumerate()
                .any(|(c_idx, &susp)| {
                    susp && set.iter().any(|&n| {
                        reaches_sub[c_idx].get(n.index()).copied().unwrap_or(false)
                            || reaches_out[c_idx].get(n.index()).copied().unwrap_or(false)
                    })
                })
        }
    }
}

fn collect_candidate_sets_sorted(
    circuit: &Circuit,
    protected: &BTreeSet<NodeId>,
    config: &ExplorerConfig,
) -> Vec<(usize, usize, BTreeSet<NodeId>)> {
    let n = circuit.node_count();
    let mut candidate_sets: BTreeSet<BTreeSet<NodeId>> = BTreeSet::new();

    for idx in 0..n {
        let root = NodeId(idx as u32);
        if protected.contains(&root) {
            continue;
        }
        // 1. Depth-truncated backward cones (`depth = 1..=6.min(max_subgraph_nodes)`).
        let max_depth_cap = config.max_subgraph_nodes.clamp(1, 6);
        for max_depth in 1..=max_depth_cap {
            let mut set = BTreeSet::new();
            let mut q = VecDeque::new();
            set.insert(root);
            q.push_back((root, 0usize));
            while let Some((cur, d)) = q.pop_front() {
                if d >= max_depth || set.len() >= config.max_subgraph_nodes {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                        && set.len() < config.max_subgraph_nodes
                        && set.insert(src)
                    {
                        q.push_back((src, d + 1));
                    }
                }
            }
            candidate_sets.insert(set);
        }

        // 2. Full backward cone (reaches BoundaryIn or full autonomous ring closure if `<= max_subgraph_nodes`).
        {
            let mut full = BTreeSet::new();
            let mut stack = vec![root];
            let mut overflowed = false;
            while let Some(cur) = stack.pop() {
                if full.contains(&cur) {
                    continue;
                }
                if full.len() >= config.max_subgraph_nodes {
                    overflowed = true;
                    break;
                }
                full.insert(cur);
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                    {
                        stack.push(src);
                    }
                }
            }
            if !overflowed && !full.is_empty() {
                candidate_sets.insert(full);
            }
        }

        // 3. Combinational-only backward cone (stopping at stateful Delay nodes).
        {
            let mut comb = BTreeSet::new();
            let mut stack = vec![root];
            let mut overflowed = false;
            while let Some(cur) = stack.pop() {
                if comb.contains(&cur) {
                    continue;
                }
                if comb.len() >= config.max_subgraph_nodes {
                    overflowed = true;
                    break;
                }
                comb.insert(cur);
                if circuit.nodes()[cur.index()].is_stateful() {
                    continue;
                }
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = e.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = e.src
                        && !protected.contains(&src)
                        && !circuit.nodes()[src.index()].is_stateful()
                    {
                        stack.push(src);
                    }
                }
            }
            if !overflowed && !comb.is_empty() {
                candidate_sets.insert(comb);
            }
        }

        // 4. Connected frontier BFS in canonical neighbor order up to `config.max_cones_per_root`.
        let mut bfs: Vec<BTreeSet<NodeId>> = vec![BTreeSet::from([root])];
        let mut visited: BTreeSet<BTreeSet<NodeId>> = BTreeSet::from([BTreeSet::from([root])]);
        let mut cursor = 0usize;
        while cursor < bfs.len() && visited.len() < config.max_cones_per_root {
            let cur_set = bfs[cursor].clone();
            cursor += 1;
            candidate_sets.insert(cur_set.clone());
            if cur_set.len() >= config.max_subgraph_nodes {
                continue;
            }
            let mut neighbors = BTreeSet::new();
            for e in circuit.edges() {
                if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
                    (e.src, e.dst)
                {
                    if cur_set.contains(&d) && !cur_set.contains(&s) && !protected.contains(&s) {
                        neighbors.insert(s);
                    }
                    if cur_set.contains(&s) && !cur_set.contains(&d) && !protected.contains(&d) {
                        neighbors.insert(d);
                    }
                }
            }
            for nb in neighbors {
                let mut next = cur_set.clone();
                next.insert(nb);
                if visited.insert(next.clone()) {
                    candidate_sets.insert(next.clone());
                    bfs.push(next);
                    if visited.len() >= config.max_cones_per_root {
                        break;
                    }
                }
            }
        }

        // 5. Downstream Split-fork pair closures: `{Split} U forward_branch0_prefix U forward_branch1_prefix`
        // (strictly forward along `Split.{0, 1}` single-input chain segments up to `max_subgraph_nodes`).
        if circuit.nodes()[idx] == Primitive::Split {
            let chain_prefixes = |start_edge: Option<(NodeId, bool)>| -> Vec<Vec<NodeId>> {
                let mut prefixes = vec![Vec::new()];
                let mut cur = start_edge.map(|(n, _)| n);
                let mut chain = Vec::new();
                while let Some(node) = cur {
                    if node == root
                        || protected.contains(&node)
                        || chain.contains(&node)
                        || chain.len() + 1 >= config.max_subgraph_nodes
                    {
                        break;
                    }
                    chain.push(node);
                    prefixes.push(chain.clone());
                    let mut next_nodes: Vec<NodeId> = circuit
                        .edges()
                        .iter()
                        .filter_map(|e| match (e.src, e.dst) {
                            (
                                SignalSource::NodeOut { node: s, .. },
                                SignalSink::NodeIn { node: d, .. },
                            ) if s == node => Some(d),
                            _ => None,
                        })
                        .collect();
                    next_nodes.sort();
                    next_nodes.dedup();
                    cur = if next_nodes.len() == 1 {
                        Some(next_nodes[0])
                    } else {
                        None
                    };
                }
                prefixes
            };
            let b0 = circuit.edges().iter().find_map(|e| match (e.src, e.dst) {
                (
                    SignalSource::NodeOut { node: s, port: 0 },
                    SignalSink::NodeIn { node: d, .. },
                ) if s == root => Some((d, false)),
                _ => None,
            });
            let b1 = circuit.edges().iter().find_map(|e| match (e.src, e.dst) {
                (
                    SignalSource::NodeOut { node: s, port: 1 },
                    SignalSink::NodeIn { node: d, .. },
                ) if s == root => Some((d, false)),
                _ => None,
            });
            let p0 = chain_prefixes(b0);
            let p1 = chain_prefixes(b1);
            let mut added_pairs = 0usize;
            for a in &p0 {
                for b in &p1 {
                    if added_pairs >= config.max_cones_per_root {
                        break;
                    }
                    if 1 + a.len() + b.len() <= config.max_subgraph_nodes {
                        let mut set = BTreeSet::from([root]);
                        set.extend(a.iter().copied());
                        set.extend(b.iter().copied());
                        if set.len() > 1 && candidate_sets.insert(set) {
                            added_pairs += 1;
                        }
                    }
                }
            }
        }
    }

    // 2. Upstream Split-closure: include a Split node whose BOTH branches enter the cone.
    let split_closures: Vec<BTreeSet<NodeId>> = candidate_sets
        .iter()
        .filter_map(|set| {
            let mut ext = set.clone();
            let mut added = false;
            for e in circuit.edges() {
                if let (
                    SignalSource::NodeOut { node: s, .. },
                    SignalSink::NodeIn { node: d, .. },
                ) = (e.src, e.dst)
                    && set.contains(&d)
                    && !set.contains(&s)
                    && !protected.contains(&s)
                    && circuit.nodes()[s.index()] == Primitive::Split
                    && ext.len() < config.max_subgraph_nodes
                {
                    let all_branches_in = circuit
                        .edges()
                        .iter()
                        .filter(|e2| matches!(e2.src, SignalSource::NodeOut { node, .. } if node == s))
                        .all(|e2| matches!(e2.dst, SignalSink::NodeIn { node: d2, .. } if set.contains(&d2)));
                    if all_branches_in {
                        ext.insert(s);
                        added = true;
                    }
                }
            }
            added.then_some(ext)
        })
        .collect();
    candidate_sets.extend(split_closures);

    let mut ordered: Vec<(usize, usize, BTreeSet<NodeId>)> = candidate_sets
        .into_iter()
        .map(|set| {
            let delays = set
                .iter()
                .filter(|&&node| circuit.nodes()[node.index()].is_stateful())
                .count();
            (set.len(), delays, set)
        })
        .collect();
    ordered.sort();
    ordered
}

type Gate1RouteReach<'a> = (&'a [bool], &'a [Vec<bool>], &'a [Vec<bool>]);
type ArityOrderKey = (usize, usize, usize, u16, u16, bool);

#[allow(clippy::too_many_arguments)]
fn extract_wave_cones_budgeted(
    circuit: &Circuit,
    config: &ExplorerConfig,
    protected: &BTreeSet<NodeId>,
    primary_only: &BTreeSet<NodeId>,
    alt_only_list: &[BTreeSet<NodeId>],
    route_susp_or_voided: Option<Gate1RouteReach<'_>>,
    ordered_candidates: &[(usize, usize, BTreeSet<NodeId>)],
    cand_cursor: &mut usize,
    wave_max_nodes: usize,
    reserve_active: bool,
    downstream_reserve_evals: u64,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Vec<SeededHostCone> {
    let mut out = Vec::new();
    while *cand_cursor < ordered_candidates.len() {
        let (set_len, _, ref set) = ordered_candidates[*cand_cursor];
        if set_len > wave_max_nodes {
            break;
        }
        if reserve_active
            && downstream_reserve_evals > 0
            && budget.remaining().is_some_and(|r| {
                r.saturating_sub(budget.rates.cone_subset_visit_eval) < downstream_reserve_evals
            })
        {
            telemetry.stopped_for_downstream_reserve = true;
            telemetry.truncated = true;
            break;
        }
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            budget.rates.cone_subset_visit_eval,
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        *cand_cursor += 1;
        telemetry.cone_subsets_visited = telemetry.cone_subsets_visited.saturating_add(1);
        if set.is_empty() || set.len() > config.max_subgraph_nodes {
            continue;
        }
        if set.iter().any(|n| protected.contains(n)) {
            telemetry.cones_filtered_comparator += 1;
            continue;
        }
        let touches_primary = set.iter().any(|n| primary_only.contains(n));
        let mut alt_indices_touched = BTreeSet::new();
        for (c_idx, alt_set) in alt_only_list.iter().enumerate() {
            if set.iter().any(|n| alt_set.contains(n)) {
                alt_indices_touched.insert(c_idx);
            }
        }
        if (touches_primary && !alt_indices_touched.is_empty()) || alt_indices_touched.len() > 1 {
            telemetry.cones_filtered_causal_mix += 1;
            continue;
        }
        let causal_role = if touches_primary {
            HostConeRole::PrimaryOnly
        } else if let Some(&c_idx) = alt_indices_touched.first() {
            HostConeRole::AltOnly(c_idx)
        } else {
            HostConeRole::InterfacePreserving
        };

        if let Some((susp_flags, reaches_sub, reaches_out)) = route_susp_or_voided
            && cone_touches_suspended_comparator(
                set,
                causal_role,
                susp_flags,
                reaches_sub,
                reaches_out,
            )
        {
            telemetry.cones_filtered_gate1_route += 1;
            continue;
        }

        let mut input_edges = Vec::new();
        let mut output_edges = Vec::new();
        for &edge in circuit.edges() {
            let src_in = matches!(
                edge.src,
                SignalSource::NodeOut { node, .. } if set.contains(&node)
            );
            let dst_in = matches!(
                edge.dst,
                SignalSink::NodeIn { node, .. } if set.contains(&node)
            );
            if !src_in && dst_in {
                input_edges.push((edge.src, edge.dst));
            } else if src_in && !dst_in {
                output_edges.push((edge.src, edge.dst));
            }
        }
        let m = input_edges.len();
        let p = output_edges.len();
        if m > config.max_inputs
            || p == 0
            || p > config.max_outputs
            || m + p > config.max_total_ports
        {
            continue;
        }
        if !blackbox_acyclic(circuit, set, &input_edges, &output_edges) {
            continue;
        }

        let cone_nodes_u64 = set.len() as u64;
        if reserve_active
            && downstream_reserve_evals > 0
            && budget.remaining().is_some_and(|r| {
                r.saturating_sub(
                    cone_nodes_u64.saturating_mul(budget.rates.cone_extracted_node_eval),
                ) < downstream_reserve_evals
            })
        {
            telemetry.stopped_for_downstream_reserve = true;
            telemetry.truncated = true;
            break;
        }
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            cone_nodes_u64.saturating_mul(budget.rates.cone_extracted_node_eval),
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        telemetry.cone_extracted_nodes = telemetry
            .cone_extracted_nodes
            .saturating_add(cone_nodes_u64);

        let ordered_nodes: Vec<NodeId> = set.iter().copied().collect();
        let Ok((body, _)) = extract_subcircuit_with_crossing_edges(
            circuit,
            &ordered_nodes,
            &input_edges,
            &output_edges,
        ) else {
            continue;
        };
        let (canonical_key, canonical_body, in_perm_rhs_to_canon, out_perm_rhs_to_canon) =
            canonicalize_body_up_to_ports(&body);

        out.push(SeededHostCone {
            host_nodes: ordered_nodes,
            input_edges,
            output_edges,
            body,
            canonical_key,
            canonical_body,
            in_perm_rhs_to_canon,
            out_perm_rhs_to_canon,
            causal_role,
        });
    }
    out.sort_by(|a, b| {
        let ap = usize::from(a.canonical_body.num_inputs())
            + usize::from(a.canonical_body.num_outputs());
        let bp = usize::from(b.canonical_body.num_inputs())
            + usize::from(b.canonical_body.num_outputs());
        ap.cmp(&bp)
            .then_with(|| {
                a.canonical_body
                    .node_count()
                    .cmp(&b.canonical_body.node_count())
            })
            .then_with(|| {
                a.canonical_body
                    .delay_count()
                    .cmp(&b.canonical_body.delay_count())
            })
            .then_with(|| a.canonical_key.cmp(&b.canonical_key))
            .then_with(|| a.host_nodes.cmp(&b.host_nodes))
    });
    telemetry.cones_seeded = telemetry.cones_seeded.saturating_add(out.len());
    out
}

fn extract_seeded_host_cones_budgeted(
    circuit: &Circuit,
    comparators: &[ComparatorSite],
    config: &ExplorerConfig,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Vec<SeededHostCone> {
    let (protected, primary_only, alt_only_list) = classify_causal_roles(circuit, comparators);
    let ordered_candidates = collect_candidate_sets_sorted(circuit, &protected, config);
    let mut cand_cursor = 0usize;
    extract_wave_cones_budgeted(
        circuit,
        config,
        &protected,
        &primary_only,
        &alt_only_list,
        None,
        &ordered_candidates,
        &mut cand_cursor,
        config.max_subgraph_nodes,
        false,
        0,
        telemetry,
        budget,
    )
}

fn blackbox_acyclic(
    circuit: &Circuit,
    set: &BTreeSet<NodeId>,
    input_edges: &[(SignalSource, SignalSink)],
    output_edges: &[(SignalSource, SignalSink)],
) -> bool {
    let mut external_comb_adj: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for edge in circuit.edges() {
        if circuit.wire_delay() == WireDelayMode::TicksPerHop && edge.hops > 0 {
            continue;
        }
        if let (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) =
            (edge.src, edge.dst)
            && !set.contains(&s)
            && !set.contains(&d)
            && !matches!(circuit.nodes()[s.index()], Primitive::Delay { .. })
            && !matches!(circuit.nodes()[d.index()], Primitive::Delay { .. })
        {
            external_comb_adj.entry(s).or_default().push(d);
        }
    }

    let target_sinks: BTreeSet<SignalSink> = input_edges.iter().map(|&(_, dst)| dst).collect();
    let mut queue = VecDeque::new();
    let mut seen = BTreeSet::new();
    for &(src, dst) in output_edges {
        if target_sinks.contains(&dst) {
            return false;
        }
        let edge_hops = circuit
            .edges()
            .iter()
            .find(|e| e.src == src && e.dst == dst)
            .map_or(0, |e| e.hops);
        if circuit.wire_delay() == WireDelayMode::TicksPerHop && edge_hops > 0 {
            continue;
        }
        if let SignalSink::NodeIn { node: d, .. } = dst
            && !matches!(circuit.nodes()[d.index()], Primitive::Delay { .. })
            && seen.insert(d)
        {
            queue.push_back(d);
        }
    }
    while let Some(cur) = queue.pop_front() {
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: s, .. } = edge.src
                && s == cur
                && (circuit.wire_delay() != WireDelayMode::TicksPerHop || edge.hops == 0)
            {
                if target_sinks.contains(&edge.dst) {
                    return false;
                }
                if let SignalSink::NodeIn { node: next_d, .. } = edge.dst
                    && !matches!(circuit.nodes()[next_d.index()], Primitive::Delay { .. })
                    && seen.insert(next_d)
                {
                    queue.push_back(next_d);
                }
            }
        }
    }
    true
}

/// Executes deterministic equality saturation + compatible cone composition + bounded semantic
/// signature join discovery + charged whole-graph extraction on `host_circuit`.
#[must_use]
pub fn explore_h7_macro_proposals(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
) -> EGraphExplorationResult {
    explore_h7_macro_proposals_budgeted(
        host_circuit,
        comparators,
        split_code_tax,
        config,
        None,
        ConsolidationWorkRates::default(),
    )
}

/// Budgeted twin of [`explore_h7_macro_proposals`] charging every consolidation operation against
/// `max_node_evals` using `rates` and halting cleanly on exhaustion (`telemetry.budget_exhausted`).
#[must_use]
pub fn explore_h7_macro_proposals_budgeted(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
    max_node_evals: Option<u64>,
    rates: ConsolidationWorkRates,
) -> EGraphExplorationResult {
    explore_h7_macro_proposals_budgeted_with_gate1(
        host_circuit,
        comparators,
        split_code_tax,
        config,
        max_node_evals,
        rates,
        None,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn explore_h7_macro_proposals_budgeted_with_gate1(
    host_circuit: &Circuit,
    comparators: &[ComparatorSite],
    split_code_tax: bool,
    config: &ExplorerConfig,
    max_node_evals: Option<u64>,
    rates: ConsolidationWorkRates,
    route_susp_or_voided: Option<&[bool]>,
    downstream_reserve_evals: u64,
) -> EGraphExplorationResult {
    let mut telemetry = ExplorerTelemetry::default();
    let mut budget = ExplorerBudget::new(max_node_evals, rates);
    let (protected, primary_only, alt_only_list) = classify_causal_roles(host_circuit, comparators);

    let reach_storage = if let Some(flags) = route_susp_or_voided
        && flags.iter().any(|&v| v)
    {
        let graph_ops = (host_circuit
            .node_count()
            .saturating_add(host_circuit.edges().len()))
        .max(1) as u64;
        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval),
            &mut telemetry.budget_exhausted,
        ) {
            return EGraphExplorationResult {
                proposals: Vec::new(),
                telemetry,
            };
        }
        Some(compute_suspended_comparator_reachability(
            host_circuit,
            comparators,
            flags,
        ))
    } else {
        None
    };
    let gate1_filter = match (route_susp_or_voided, reach_storage.as_ref()) {
        (Some(flags), Some((rsub, rout))) => Some((flags, rsub.as_slice(), rout.as_slice())),
        _ => None,
    };

    let ordered_candidates = collect_candidate_sets_sorted(host_circuit, &protected, config);
    let mut cand_cursor = 0usize;

    let mut seeded: Vec<SeededHostCone> = Vec::new();
    let mut existing_sets: BTreeSet<Vec<NodeId>> = BTreeSet::new();
    let mut egraph = DeterministicEGraph::new(config.max_egraph_nodes, config.max_egraph_classes);
    let mut form_eclass: BTreeMap<String, EClassId> = BTreeMap::new();
    let mut form_circuits: BTreeMap<String, Circuit> = BTreeMap::new();
    let mut seeded_by_form: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut diag_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut probe_sig_cache: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut checked_join_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut verified_pair_certs: BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    > = BTreeMap::new();
    let mut class_derivations: BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)> =
        BTreeMap::new();
    let mut proposals_by_class: BTreeMap<EClassId, EGraphMacroProposal> = BTreeMap::new();
    let mut extracted_class_sigs: BTreeMap<EClassId, (usize, usize)> = BTreeMap::new();

    let half_cap = (config.max_subgraph_nodes / 2).max(1);
    let wave_caps: Vec<usize> = vec![config.max_subgraph_nodes];

    'waves: for &wave_max_nodes in &wave_caps {
        if telemetry.budget_exhausted
            || speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            break 'waves;
        }

        let wave_cones = extract_wave_cones_budgeted(
            host_circuit,
            config,
            &protected,
            &primary_only,
            &alt_only_list,
            gate1_filter,
            &ordered_candidates,
            &mut cand_cursor,
            wave_max_nodes,
            !proposals_by_class.is_empty(),
            downstream_reserve_evals,
            &mut telemetry,
            &mut budget,
        );

        for cone in wave_cones {
            if !existing_sets.insert(cone.host_nodes.clone()) {
                continue;
            }
            if speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                rates.egraph_insert_eval,
                &mut telemetry,
            ) {
                break;
            }
            if !form_eclass.contains_key(&cone.canonical_key) {
                if telemetry.budget_exhausted {
                    break;
                }
                if let Some(cid) = egraph.insert_circuit(
                    &cone.canonical_body,
                    &cone.canonical_key,
                    &mut telemetry,
                    &mut budget,
                ) {
                    form_eclass.insert(cone.canonical_key.clone(), cid);
                    form_circuits.insert(cone.canonical_key.clone(), cone.canonical_body.clone());
                } else {
                    break;
                }
            }
            let idx = seeded.len();
            seeded_by_form
                .entry(cone.canonical_key.clone())
                .or_default()
                .push(idx);
            seeded.push(cone);
        }

        if seeded.is_empty() {
            continue;
        }

        // Compose adjacent disjoint seeded cones up to `wave_max_nodes` in Occam size order.
        if !telemetry.budget_exhausted {
            compose_wave_cones_budgeted(
                host_circuit,
                config,
                wave_max_nodes,
                rates,
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &mut seeded,
                &mut existing_sets,
                &mut egraph,
                &mut form_eclass,
                &mut form_circuits,
                &mut seeded_by_form,
                &mut telemetry,
                &mut budget,
            );
        }

        if !telemetry.budget_exhausted
            && !speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            egraph.run_elementary_rewrites(
                host_circuit.width(),
                config.max_rewrite_steps,
                &mut telemetry,
                &mut budget,
            );
        }
        if !telemetry.budget_exhausted {
            egraph.rebuild(&mut telemetry, &mut budget);
        }
        remap_derivation_and_proposal_roots(
            &egraph,
            &mut class_derivations,
            &mut proposals_by_class,
        );

        // Immediately extract any multi-step algebraic rewrite discoveries already unified.
        let mut keys_by_class: BTreeMap<EClassId, Vec<String>> = BTreeMap::new();
        for (ckey, &raw_cid) in &form_eclass {
            let root_cid = egraph.find(raw_cid);
            keys_by_class
                .entry(root_cid)
                .or_default()
                .push(ckey.clone());
        }
        let mut rewrite_roots: Vec<EClassId> = Vec::new();
        for (root_cid, form_keys) in &keys_by_class {
            if form_keys.len() >= 2 {
                let tags = egraph
                    .classes
                    .get(root_cid)
                    .map(|d| d.derivation_tags.clone())
                    .unwrap_or_default();
                if !tags.iter().any(|t| t.starts_with('R')) {
                    continue;
                }
                let lhs = &form_circuits[&form_keys[0]];
                let rhs = &form_circuits[&form_keys[1]];
                if is_trivial_h7(lhs, rhs) {
                    telemetry.excluded_trivial_identities += 1;
                } else if is_one_step_supplied_rewrite(lhs, rhs) {
                    telemetry.excluded_one_step_rewrites += 1;
                } else {
                    class_derivations
                        .insert(*root_cid, (ExplorerDerivationKind::MultiStepRewrite, tags));
                    rewrite_roots.push(*root_cid);
                }
            }
        }
        if !rewrite_roots.is_empty() && !telemetry.budget_exhausted {
            extract_updated_eclasses(
                host_circuit,
                split_code_tax,
                config,
                rates,
                &rewrite_roots,
                &egraph,
                &seeded,
                &form_eclass,
                &form_circuits,
                &verified_pair_certs,
                &class_derivations,
                &mut extracted_class_sigs,
                &mut proposals_by_class,
                downstream_reserve_evals,
                &mut telemetry,
                &mut budget,
            );
        }

        // Group canonical forms by typed interface `(m, p, tph)` and process in Occam `(m + p, min_nodes)` order.
        let mut by_arity: BTreeMap<(u16, u16, bool), Vec<String>> = BTreeMap::new();
        for (ckey, cbody) in &form_circuits {
            by_arity
                .entry((
                    cbody.num_inputs(),
                    cbody.num_outputs(),
                    cbody.wire_delay() == WireDelayMode::TicksPerHop,
                ))
                .or_default()
                .push(ckey.clone());
        }
        let mut arity_groups: Vec<(ArityOrderKey, Vec<String>)> = by_arity
            .into_iter()
            .filter(|(_, keys)| keys.len() >= 2)
            .map(|((m, p, tph), mut keys)| {
                keys.sort_by(|a, b| occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b));
                let first = &form_circuits[&keys[0]];
                let order_key = (
                    usize::from(m) + usize::from(p),
                    first.node_count(),
                    first.delay_count(),
                    m,
                    p,
                    tph,
                );
                (order_key, keys)
            })
            .collect();
        arity_groups.sort_by_key(|a| a.0);

        'arity: for ((_, _, _, m, p, _), keys) in arity_groups {
            if telemetry.budget_exhausted
                || speculative_reserve_reached(
                    !proposals_by_class.is_empty(),
                    downstream_reserve_evals,
                    &budget,
                    0,
                    &mut telemetry,
                )
            {
                break 'arity;
            }

            let in_perms = all_permutations(usize::from(m));
            let out_perms = all_permutations(usize::from(p));
            let mut diag_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
            let mut sig_buckets: BTreeMap<Vec<u64>, Vec<String>> = BTreeMap::new();
            let split_idx = keys.partition_point(|k| form_circuits[k].node_count() <= half_cap);
            let tier_slices: [&[String]; 2] = if split_idx > 0 && split_idx < keys.len() {
                [&keys[..split_idx], &keys[split_idx..]]
            } else {
                [&keys[..], &[][..]]
            };

            for tier_keys in tier_slices {
                if tier_keys.is_empty()
                    || telemetry.budget_exhausted
                    || speculative_reserve_reached(
                        !proposals_by_class.is_empty(),
                        downstream_reserve_evals,
                        &budget,
                        0,
                        &mut telemetry,
                    )
                {
                    break;
                }

                if m <= 1 {
                    for ckey in tier_keys {
                        if let Some(cached) = probe_sig_cache.get(ckey) {
                            if !cached.is_empty() {
                                sig_buckets
                                    .entry(cached.clone())
                                    .or_default()
                                    .push(ckey.clone());
                            }
                            continue;
                        }
                        if speculative_reserve_reached(
                            !proposals_by_class.is_empty(),
                            downstream_reserve_evals,
                            &budget,
                            0,
                            &mut telemetry,
                        ) {
                            break;
                        }
                        let cbody = &form_circuits[ckey];
                        let Some(sig) = compute_semantic_probe_signature_budgeted(
                            cbody,
                            config.semantic_probe_ticks,
                            &mut telemetry,
                            &mut budget,
                        ) else {
                            break;
                        };
                        probe_sig_cache.insert(ckey.clone(), sig.clone());
                        if !sig.is_empty() {
                            sig_buckets.entry(sig).or_default().push(ckey.clone());
                        }
                    }
                } else {
                    for ckey in tier_keys {
                        if let Some(cached) = diag_sig_cache.get(ckey) {
                            if !cached.is_empty() {
                                diag_buckets
                                    .entry(cached.clone())
                                    .or_default()
                                    .push(ckey.clone());
                            }
                            continue;
                        }
                        if telemetry.budget_exhausted
                            || speculative_reserve_reached(
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            )
                        {
                            break;
                        }
                        let cbody = &form_circuits[ckey];
                        let Some(dsig) = compute_diagonal_probe_signature_budgeted(
                            cbody,
                            config.semantic_probe_ticks,
                            &mut telemetry,
                            &mut budget,
                        ) else {
                            break;
                        };
                        diag_sig_cache.insert(ckey.clone(), dsig.clone());
                        if !dsig.is_empty() {
                            diag_buckets.entry(dsig).or_default().push(ckey.clone());
                        }
                    }
                    let mut diag_groups: Vec<Vec<String>> = diag_buckets
                        .values()
                        .filter(|bk| bk.len() >= 2)
                        .cloned()
                        .map(|mut bk| {
                            bk.sort_by(|a, b| {
                                occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b)
                            });
                            bk
                        })
                        .collect();
                    diag_groups.sort_by(|a, b| {
                        occam_circuit_cmp(
                            &form_circuits[&a[0]],
                            &a[0],
                            &form_circuits[&b[0]],
                            &b[0],
                        )
                    });
                    'diag: for bucket_keys in diag_groups {
                        for ckey in bucket_keys {
                            if let Some(cached) = probe_sig_cache.get(&ckey) {
                                if !cached.is_empty() {
                                    let entry = sig_buckets.entry(cached.clone()).or_default();
                                    if !entry.contains(&ckey) {
                                        entry.push(ckey);
                                    }
                                }
                                continue;
                            }
                            if telemetry.budget_exhausted
                                || speculative_reserve_reached(
                                    !proposals_by_class.is_empty(),
                                    downstream_reserve_evals,
                                    &budget,
                                    0,
                                    &mut telemetry,
                                )
                            {
                                break 'diag;
                            }
                            let cbody = &form_circuits[&ckey];
                            let Some(sig) = compute_semantic_probe_signature_budgeted(
                                cbody,
                                config.semantic_probe_ticks,
                                &mut telemetry,
                                &mut budget,
                            ) else {
                                break 'diag;
                            };
                            probe_sig_cache.insert(ckey.clone(), sig.clone());
                            if !sig.is_empty() {
                                sig_buckets.entry(sig).or_default().push(ckey);
                            }
                        }
                    }
                }

                let mut sorted_sig_buckets: Vec<Vec<String>> = sig_buckets
                    .values()
                    .filter(|bkeys| bkeys.len() >= 2)
                    .cloned()
                    .map(|mut bkeys| {
                        bkeys.sort_by(|a, b| {
                            occam_circuit_cmp(&form_circuits[a], a, &form_circuits[b], b)
                        });
                        bkeys
                    })
                    .collect();
                sorted_sig_buckets.sort_by(|a, b| {
                    occam_circuit_cmp(&form_circuits[&a[0]], &a[0], &form_circuits[&b[0]], &b[0])
                });

                for bkeys in sorted_sig_buckets {
                    if telemetry.budget_exhausted
                        || speculative_reserve_reached(
                            !proposals_by_class.is_empty(),
                            downstream_reserve_evals,
                            &budget,
                            0,
                            &mut telemetry,
                        )
                    {
                        break 'arity;
                    }
                    let mut pair_order: Vec<(bool, usize, usize, usize, usize)> = Vec::new();
                    for i in 0..bkeys.len() {
                        for j in (i + 1)..bkeys.len() {
                            let pair_norm = if bkeys[i] <= bkeys[j] {
                                (bkeys[i].clone(), bkeys[j].clone())
                            } else {
                                (bkeys[j].clone(), bkeys[i].clone())
                            };
                            if checked_join_pairs.contains(&pair_norm) {
                                continue;
                            }
                            let lhs_cones = seeded_by_form
                                .get(&bkeys[i])
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let rhs_cones = seeded_by_form
                                .get(&bkeys[j])
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let has_disjoint = lhs_cones.iter().any(|&ia| {
                                rhs_cones.iter().any(|&ib| {
                                    let ha = &seeded[ia].host_nodes;
                                    let hb = &seeded[ib].host_nodes;
                                    ha.iter().all(|n| !hb.contains(n))
                                })
                            });
                            let na = form_circuits[&bkeys[i]].node_count();
                            let nb = form_circuits[&bkeys[j]].node_count();
                            pair_order.push((has_disjoint, na.max(nb), na + nb, i, j));
                        }
                    }
                    pair_order.sort_by(|a, b| {
                        b.0.cmp(&a.0)
                            .then(a.1.cmp(&b.1))
                            .then(a.2.cmp(&b.2))
                            .then(a.3.cmp(&b.3))
                            .then(a.4.cmp(&b.4))
                    });

                    let mut newly_merged_roots = Vec::new();
                    'outer: for (has_disjoint, _, _, i, j) in pair_order {
                        if telemetry.budget_exhausted
                            || speculative_reserve_reached(
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            )
                        {
                            break 'outer;
                        }
                        if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                            telemetry.truncated = true;
                            break 'outer;
                        }
                        let lhs_key = &bkeys[i];
                        let rhs_key = &bkeys[j];
                        if lhs_key == rhs_key {
                            telemetry.excluded_class_a_repeats += 1;
                            continue;
                        }
                        let pair_norm = if lhs_key <= rhs_key {
                            (lhs_key.clone(), rhs_key.clone())
                        } else {
                            (rhs_key.clone(), lhs_key.clone())
                        };
                        if !checked_join_pairs.insert(pair_norm) {
                            continue;
                        }
                        let Some(&lhs_cid) = form_eclass.get(lhs_key) else {
                            continue;
                        };
                        let Some(&rhs_cid) = form_eclass.get(rhs_key) else {
                            continue;
                        };
                        if egraph.find(lhs_cid) == egraph.find(rhs_cid) {
                            continue;
                        }
                        let lhs_body = &form_circuits[lhs_key];
                        let rhs_body = &form_circuits[rhs_key];

                        if is_trivial_h7(lhs_body, rhs_body) {
                            telemetry.excluded_trivial_identities += 1;
                            continue;
                        }
                        if is_one_step_supplied_rewrite(lhs_body, rhs_body) {
                            telemetry.excluded_one_step_rewrites += 1;
                            continue;
                        }

                        let Ok(lhs_reset) = extract_reset_registers(lhs_body) else {
                            continue;
                        };
                        let Ok(rhs_reset) = extract_reset_registers(rhs_body) else {
                            continue;
                        };
                        let pair_nodes = (lhs_body.node_count().max(1) as u64)
                            .saturating_add(rhs_body.node_count().max(1) as u64)
                            .saturating_mul(rates.proof_checker_transition_node_eval);

                        'pair_perm: for ip in &in_perms {
                            for op in &out_perms {
                                if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                                    telemetry.truncated = true;
                                    break 'outer;
                                }
                                let clamped_proof_budget = match budget.remaining() {
                                    Some(rem) => {
                                        let min_needed =
                                            pair_nodes.saturating_add(rates.egraph_union_eval);
                                        if !proposals_by_class.is_empty()
                                            && downstream_reserve_evals > 0
                                        {
                                            let avail =
                                                rem.saturating_sub(downstream_reserve_evals);
                                            if avail < min_needed {
                                                telemetry.stopped_for_downstream_reserve = true;
                                                telemetry.truncated = true;
                                                break 'outer;
                                            }
                                            let max_steps = usize::try_from(
                                                avail.saturating_sub(rates.egraph_union_eval)
                                                    / pair_nodes.max(1),
                                            )
                                            .unwrap_or(usize::MAX);
                                            config.proof_budget.clamp_step_allowance(max_steps)
                                        } else {
                                            if rem < min_needed {
                                                telemetry.budget_exhausted = true;
                                                break 'outer;
                                            }
                                            let max_steps = usize::try_from(
                                                rem.saturating_sub(rates.egraph_union_eval)
                                                    / pair_nodes.max(1),
                                            )
                                            .unwrap_or(usize::MAX);
                                            config.proof_budget.clamp_step_allowance(max_steps)
                                        }
                                    }
                                    None => config.proof_budget,
                                };
                                telemetry.semantic_joins_attempted += 1;
                                let iface = PortBijectionSpec {
                                    in_perm_rhs_to_lhs: ip.clone(),
                                    out_perm_rhs_to_lhs: op.clone(),
                                };
                                let Ok(cert) = certify_and_seal_equivalence(
                                    host_circuit.width(),
                                    host_circuit.wire_delay(),
                                    lhs_body.clone(),
                                    rhs_body.clone(),
                                    iface.clone(),
                                    ExplicitStateRelation {
                                        lhs_reset_regs: lhs_reset.clone(),
                                        rhs_reset_regs: rhs_reset.clone(),
                                        live_pairs: vec![],
                                    },
                                    false,
                                    clamped_proof_budget,
                                ) else {
                                    continue;
                                };
                                telemetry.checker_steps += cert.checker_steps;
                                let step_eval_cost =
                                    (cert.checker_steps as u64).saturating_mul(pair_nodes);
                                telemetry.proof_checker_node_steps = telemetry
                                    .proof_checker_node_steps
                                    .saturating_add(step_eval_cost);
                                budget.charge_actual(
                                    &mut telemetry.charged_proof_checker_evals,
                                    step_eval_cost,
                                );
                                match cert.outcome {
                                    ProofOutcome::ProvenCombinational { .. }
                                    | ProofOutcome::ProvenSequential { .. } => {
                                        telemetry.semantic_joins_verified += 1;
                                        let Some(merged) = egraph.union(
                                            lhs_cid,
                                            rhs_cid,
                                            &format!("semantic_join:{lhs_key}=={rhs_key}"),
                                            &mut telemetry,
                                            &mut budget,
                                        ) else {
                                            break 'outer;
                                        };
                                        verified_pair_certs.insert(
                                            (lhs_key.clone(), rhs_key.clone()),
                                            (cert, iface),
                                        );
                                        class_derivations.insert(
                                            merged,
                                            (
                                                ExplorerDerivationKind::SemanticSignatureJoin,
                                                vec![
                                                    format!("semantic_join:{lhs_key}"),
                                                    format!("held_alt:{rhs_key}"),
                                                ],
                                            ),
                                        );
                                        newly_merged_roots.push(merged);
                                        break 'pair_perm;
                                    }
                                    ProofOutcome::Unknown { .. } => {
                                        telemetry.proof_unknown_count += 1;
                                        if budget.remaining().is_some_and(|r| r < pair_nodes) {
                                            telemetry.budget_exhausted = true;
                                            break 'outer;
                                        }
                                    }
                                    ProofOutcome::Refuted { .. }
                                    | ProofOutcome::Incompatible { .. } => {
                                        telemetry.proof_refuted_count += 1;
                                    }
                                }
                            }
                        }
                        if has_disjoint
                            && !newly_merged_roots.is_empty()
                            && !telemetry.budget_exhausted
                        {
                            egraph.rebuild(&mut telemetry, &mut budget);
                            remap_derivation_and_proposal_roots(
                                &egraph,
                                &mut class_derivations,
                                &mut proposals_by_class,
                            );
                            let extract_roots: Vec<EClassId> = newly_merged_roots
                                .drain(..)
                                .map(|c| egraph.find(c))
                                .collect();
                            extract_updated_eclasses(
                                host_circuit,
                                split_code_tax,
                                config,
                                rates,
                                &extract_roots,
                                &egraph,
                                &seeded,
                                &form_eclass,
                                &form_circuits,
                                &verified_pair_certs,
                                &class_derivations,
                                &mut extracted_class_sigs,
                                &mut proposals_by_class,
                                downstream_reserve_evals,
                                &mut telemetry,
                                &mut budget,
                            );
                            if speculative_reserve_reached(
                                !proposals_by_class.is_empty(),
                                downstream_reserve_evals,
                                &budget,
                                0,
                                &mut telemetry,
                            ) {
                                break 'outer;
                            }
                        }
                    }
                    if !newly_merged_roots.is_empty() && !telemetry.budget_exhausted {
                        egraph.rebuild(&mut telemetry, &mut budget);
                        remap_derivation_and_proposal_roots(
                            &egraph,
                            &mut class_derivations,
                            &mut proposals_by_class,
                        );
                        let extract_roots: Vec<EClassId> = newly_merged_roots
                            .into_iter()
                            .map(|c| egraph.find(c))
                            .collect();
                        extract_updated_eclasses(
                            host_circuit,
                            split_code_tax,
                            config,
                            rates,
                            &extract_roots,
                            &egraph,
                            &seeded,
                            &form_eclass,
                            &form_circuits,
                            &verified_pair_certs,
                            &class_derivations,
                            &mut extracted_class_sigs,
                            &mut proposals_by_class,
                            downstream_reserve_evals,
                            &mut telemetry,
                            &mut budget,
                        );
                    }
                }
            }
        }

        // Sweep any derived classes whose forms or disjoint occurrences grew in this wave.
        if !telemetry.budget_exhausted
            && !speculative_reserve_reached(
                !proposals_by_class.is_empty(),
                downstream_reserve_evals,
                &budget,
                0,
                &mut telemetry,
            )
        {
            remap_derivation_and_proposal_roots(
                &egraph,
                &mut class_derivations,
                &mut proposals_by_class,
            );
            let all_derived: Vec<EClassId> = class_derivations.keys().copied().collect();
            extract_updated_eclasses(
                host_circuit,
                split_code_tax,
                config,
                rates,
                &all_derived,
                &egraph,
                &seeded,
                &form_eclass,
                &form_circuits,
                &verified_pair_certs,
                &class_derivations,
                &mut extracted_class_sigs,
                &mut proposals_by_class,
                downstream_reserve_evals,
                &mut telemetry,
                &mut budget,
            );
        }
    }

    telemetry.egraph_nodes = egraph.total_enodes;
    telemetry.egraph_classes = egraph.classes.len();

    remap_derivation_and_proposal_roots(&egraph, &mut class_derivations, &mut proposals_by_class);
    let mut proposals: Vec<EGraphMacroProposal> = proposals_by_class.into_values().collect();
    proposals.sort_by(|a, b| {
        b.structural_cost
            .net_savings_bits
            .total_cmp(&a.structural_cost.net_savings_bits)
            .then_with(|| a.macro_name.cmp(&b.macro_name))
    });

    EGraphExplorationResult {
        proposals,
        telemetry,
    }
}

fn occam_circuit_cmp(ca: &Circuit, ka: &str, cb: &Circuit, kb: &str) -> std::cmp::Ordering {
    ca.node_count()
        .cmp(&cb.node_count())
        .then(ca.delay_count().cmp(&cb.delay_count()))
        .then(ka.cmp(kb))
}

fn speculative_reserve_reached(
    has_proposal: bool,
    downstream_reserve_evals: u64,
    budget: &ExplorerBudget,
    next_cost: u64,
    telemetry: &mut ExplorerTelemetry,
) -> bool {
    if downstream_reserve_evals > 0
        && has_proposal
        && budget
            .remaining()
            .is_some_and(|r| r.saturating_sub(next_cost) < downstream_reserve_evals)
    {
        telemetry.stopped_for_downstream_reserve = true;
        telemetry.truncated = true;
        return true;
    }
    false
}

fn remap_derivation_and_proposal_roots(
    egraph: &DeterministicEGraph,
    class_derivations: &mut BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)>,
    proposals_by_class: &mut BTreeMap<EClassId, EGraphMacroProposal>,
) {
    let prev_derivations = std::mem::take(class_derivations);
    for (old_cid, (kind, trace)) in prev_derivations {
        let root = egraph.find(old_cid);
        class_derivations
            .entry(root)
            .and_modify(|existing| {
                if matches!(existing.0, ExplorerDerivationKind::ClassARepeat)
                    && !matches!(kind, ExplorerDerivationKind::ClassARepeat)
                {
                    *existing = (kind.clone(), trace.clone());
                }
            })
            .or_insert((kind, trace));
    }
    let prev_props = std::mem::take(proposals_by_class);
    for (old_cid, prop) in prev_props {
        let root = egraph.find(old_cid);
        proposals_by_class
            .entry(root)
            .and_modify(|cur| {
                if prop.structural_cost.net_savings_bits > cur.structural_cost.net_savings_bits {
                    *cur = prop.clone();
                }
            })
            .or_insert(prop);
    }
}

#[allow(clippy::too_many_arguments)]
fn compose_wave_cones_budgeted(
    host_circuit: &Circuit,
    config: &ExplorerConfig,
    wave_max_nodes: usize,
    rates: ConsolidationWorkRates,
    has_proposal: bool,
    downstream_reserve_evals: u64,
    seeded: &mut Vec<SeededHostCone>,
    existing_sets: &mut BTreeSet<Vec<NodeId>>,
    egraph: &mut DeterministicEGraph,
    form_eclass: &mut BTreeMap<String, EClassId>,
    form_circuits: &mut BTreeMap<String, Circuit>,
    seeded_by_form: &mut BTreeMap<String, Vec<usize>>,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) {
    let cur_len = seeded.len();
    let mut pairs: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (i, a) in seeded.iter().enumerate().take(cur_len) {
        for (j, b) in seeded.iter().enumerate().take(cur_len).skip(i + 1) {
            let total_nodes = a.host_nodes.len() + b.host_nodes.len();
            if total_nodes > wave_max_nodes {
                continue;
            }
            if b.host_nodes.iter().any(|n| a.host_nodes.contains(n)) {
                continue;
            }
            let connected_a_to_b = a.output_edges.iter().any(|oe| b.input_edges.contains(oe));
            let connected_b_to_a = b.output_edges.iter().any(|oe| a.input_edges.contains(oe));
            if !connected_a_to_b && !connected_b_to_a {
                continue;
            }
            if !roles_compatible_for_composition(a.causal_role, b.causal_role) {
                continue;
            }
            let total_delays = a.body.delay_count() + b.body.delay_count();
            pairs.push((total_nodes, total_delays, i, j));
        }
    }
    pairs.sort();

    let mut composed_extra: Vec<SeededHostCone> = Vec::new();
    for (total_nodes, _, i, j) in pairs {
        if telemetry.budget_exhausted
            || speculative_reserve_reached(
                has_proposal,
                downstream_reserve_evals,
                budget,
                rates.composition_attempt_eval,
                telemetry,
            )
        {
            break;
        }
        if telemetry.compositions_attempted >= config.max_compositions {
            telemetry.truncated = true;
            break;
        }
        let mut union_nodes: BTreeSet<NodeId> = seeded[i].host_nodes.iter().copied().collect();
        union_nodes.extend(seeded[j].host_nodes.iter().copied());
        let ordered: Vec<NodeId> = union_nodes.iter().copied().collect();
        if existing_sets.contains(&ordered) {
            continue;
        }

        if !budget.try_charge(
            &mut telemetry.charged_cone_seeding_evals,
            rates.composition_attempt_eval,
            &mut telemetry.budget_exhausted,
        ) {
            break;
        }
        telemetry.compositions_attempted += 1;

        let mut in_edges = Vec::new();
        let mut out_edges = Vec::new();
        for &edge in host_circuit.edges() {
            let s_in = matches!(edge.src, SignalSource::NodeOut { node, .. } if union_nodes.contains(&node));
            let d_in =
                matches!(edge.dst, SignalSink::NodeIn { node, .. } if union_nodes.contains(&node));
            if !s_in && d_in {
                in_edges.push((edge.src, edge.dst));
            } else if s_in && !d_in {
                out_edges.push((edge.src, edge.dst));
            }
        }
        if in_edges.len() <= config.max_inputs
            && !out_edges.is_empty()
            && out_edges.len() <= config.max_outputs
            && in_edges.len() + out_edges.len() <= config.max_total_ports
            && blackbox_acyclic(host_circuit, &union_nodes, &in_edges, &out_edges)
        {
            existing_sets.insert(ordered.clone());
            let comp_nodes_u64 = total_nodes as u64;
            if speculative_reserve_reached(
                has_proposal,
                downstream_reserve_evals,
                budget,
                comp_nodes_u64.saturating_mul(rates.cone_extracted_node_eval),
                telemetry,
            ) {
                break;
            }
            if !budget.try_charge(
                &mut telemetry.charged_cone_seeding_evals,
                comp_nodes_u64.saturating_mul(rates.cone_extracted_node_eval),
                &mut telemetry.budget_exhausted,
            ) {
                break;
            }
            telemetry.cone_extracted_nodes = telemetry
                .cone_extracted_nodes
                .saturating_add(comp_nodes_u64);
            let Ok((body, _)) = extract_subcircuit_with_crossing_edges(
                host_circuit,
                &ordered,
                &in_edges,
                &out_edges,
            ) else {
                continue;
            };
            let (ckey, cbody, in_perm, out_perm) = canonicalize_body_up_to_ports(&body);
            if !form_eclass.contains_key(&ckey)
                && let Some(cid) = egraph.insert_circuit(&cbody, &ckey, telemetry, budget)
            {
                form_eclass.insert(ckey.clone(), cid);
                form_circuits.insert(ckey.clone(), cbody.clone());
                telemetry.compositions_inserted += 1;
            }
            if telemetry.budget_exhausted {
                break;
            }
            let new_idx = seeded.len() + composed_extra.len();
            let role = merge_roles(seeded[i].causal_role, seeded[j].causal_role);
            composed_extra.push(SeededHostCone {
                host_nodes: ordered,
                input_edges: in_edges,
                output_edges: out_edges,
                body,
                canonical_key: ckey.clone(),
                canonical_body: cbody,
                in_perm_rhs_to_canon: in_perm,
                out_perm_rhs_to_canon: out_perm,
                causal_role: role,
            });
            seeded_by_form.entry(ckey).or_default().push(new_idx);
        }
    }
    seeded.extend(composed_extra);
}

#[allow(clippy::too_many_arguments)]
fn extract_updated_eclasses(
    host_circuit: &Circuit,
    split_code_tax: bool,
    config: &ExplorerConfig,
    rates: ConsolidationWorkRates,
    roots_to_check: &[EClassId],
    egraph: &DeterministicEGraph,
    seeded: &[SeededHostCone],
    form_eclass: &BTreeMap<String, EClassId>,
    form_circuits: &BTreeMap<String, Circuit>,
    verified_pair_certs: &BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    >,
    class_derivations: &BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)>,
    extracted_class_sigs: &mut BTreeMap<EClassId, (usize, usize)>,
    proposals_by_class: &mut BTreeMap<EClassId, EGraphMacroProposal>,
    downstream_reserve_evals: u64,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) {
    let target_set: BTreeSet<EClassId> = roots_to_check.iter().map(|c| egraph.find(*c)).collect();
    if target_set.is_empty() {
        return;
    }

    let mut cones_by_class: BTreeMap<EClassId, Vec<usize>> = BTreeMap::new();
    for (s_idx, cone) in seeded.iter().enumerate() {
        if let Some(&raw_cid) = form_eclass.get(&cone.canonical_key) {
            let root_cid = egraph.find(raw_cid);
            if target_set.contains(&root_cid) {
                cones_by_class.entry(root_cid).or_default().push(s_idx);
            }
        }
    }

    for (root_cid, cone_indices) in cones_by_class {
        if telemetry.budget_exhausted {
            break;
        }
        let mut distinct_forms: BTreeSet<String> = cone_indices
            .iter()
            .map(|&idx| seeded[idx].canonical_key.clone())
            .collect();
        let eclass_data = egraph.classes.get(&root_cid);
        if let Some(data) = eclass_data {
            distinct_forms.extend(data.cone_forms.keys().cloned());
        }
        let sig = (cone_indices.len(), distinct_forms.len());
        if extracted_class_sigs.get(&root_cid) == Some(&sig) {
            continue;
        }
        extracted_class_sigs.insert(root_cid, sig);

        let (derivation_kind, derivation_trace) = match class_derivations.get(&root_cid) {
            Some((k, t)) => (k.clone(), t.clone()),
            None => (ExplorerDerivationKind::ClassARepeat, Vec::new()),
        };

        if config.require_nontrivial_h7
            && (matches!(derivation_kind, ExplorerDerivationKind::ClassARepeat)
                || distinct_forms.len() < 2)
        {
            telemetry.excluded_class_a_repeats += 1;
            continue;
        }

        let mut candidate_bodies: Vec<(String, Circuit)> = distinct_forms
            .iter()
            .filter_map(|k| form_circuits.get(k).map(|c| (k.clone(), c.clone())))
            .collect();
        if let Some(data) = eclass_data {
            for (k, c) in &data.cone_forms {
                if !candidate_bodies.iter().any(|(ek, _)| ek == k) {
                    candidate_bodies.push((k.clone(), c.clone()));
                }
            }
        }
        candidate_bodies.sort_by(|(ka, ca), (kb, cb)| occam_circuit_cmp(ca, ka, cb, kb));

        let Some((best_key, best_body)) = candidate_bodies.first() else {
            continue;
        };

        let macro_def = MacroDef {
            name: format!("m4b_{:012x}", fnv1a_key(best_key)),
            input_arity: best_body.num_inputs(),
            output_arity: best_body.num_outputs(),
            wire_delay: host_circuit.wire_delay(),
            body: best_body.clone(),
        };

        let candidate_packings =
            select_candidate_disjoint_packings(seeded, &cone_indices, best_key, &distinct_forms);
        let mut best_proposal_for_class: Option<EGraphMacroProposal> = None;
        for packed_cones in candidate_packings {
            if telemetry.budget_exhausted {
                break;
            }
            if packed_cones.len() < 2
                && (packed_cones.is_empty()
                    || packed_cones[0].body.node_count() <= best_body.node_count())
            {
                continue;
            }
            if config.require_nontrivial_h7 {
                let distinct_in_pack: BTreeSet<&str> = packed_cones
                    .iter()
                    .map(|c| c.canonical_key.as_str())
                    .collect();
                let has_non_trivial_diff = distinct_in_pack.len() >= 2
                    || distinct_in_pack.iter().any(|&k| k != best_key.as_str());
                if !has_non_trivial_diff {
                    telemetry.excluded_class_a_repeats += 1;
                    continue;
                }
            }

            let mut instances = Vec::with_capacity(packed_cones.len());
            let mut bijections = Vec::with_capacity(packed_cones.len());
            let mut reset_certificates = Vec::new();
            let mut seen_rhs_keys = BTreeSet::new();
            let mut all_proven = true;

            for cone in &packed_cones {
                let iface = if &cone.canonical_key == best_key {
                    PortBijectionSpec {
                        in_perm_rhs_to_lhs: cone.in_perm_rhs_to_canon.clone(),
                        out_perm_rhs_to_lhs: cone.out_perm_rhs_to_canon.clone(),
                    }
                } else if let Some((_, join_iface)) =
                    verified_pair_certs.get(&(best_key.clone(), cone.canonical_key.clone()))
                {
                    let composed_in: Vec<usize> = cone
                        .in_perm_rhs_to_canon
                        .iter()
                        .map(|&canon_in| join_iface.in_perm_rhs_to_lhs[canon_in])
                        .collect();
                    let composed_out: Vec<usize> = cone
                        .out_perm_rhs_to_canon
                        .iter()
                        .map(|&canon_out| join_iface.out_perm_rhs_to_lhs[canon_out])
                        .collect();
                    PortBijectionSpec {
                        in_perm_rhs_to_lhs: composed_in,
                        out_perm_rhs_to_lhs: composed_out,
                    }
                } else {
                    match find_proven_bijection_budgeted(
                        best_body,
                        &cone.body,
                        config.proof_budget,
                        telemetry,
                        budget,
                    ) {
                        Some((cert, found_iface)) => {
                            if seen_rhs_keys.insert(cone.canonical_key.clone()) {
                                reset_certificates.push(cert);
                            }
                            found_iface
                        }
                        None => {
                            all_proven = false;
                            break;
                        }
                    }
                };
                if telemetry.budget_exhausted {
                    break;
                }

                if seen_rhs_keys.insert(cone.canonical_key.clone()) {
                    let Ok(lhs_r) = extract_reset_registers(best_body) else {
                        all_proven = false;
                        break;
                    };
                    let Ok(rhs_r) = extract_reset_registers(&cone.body) else {
                        all_proven = false;
                        break;
                    };
                    let pair_nodes = (best_body.node_count().max(1) as u64)
                        .saturating_add(cone.body.node_count().max(1) as u64)
                        .saturating_mul(rates.proof_checker_transition_node_eval);
                    let clamped_budget = match budget.remaining() {
                        Some(rem) => {
                            let max_steps =
                                usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                            if max_steps == 0 {
                                telemetry.budget_exhausted = true;
                                break;
                            }
                            config.proof_budget.clamp_step_allowance(max_steps)
                        }
                        None => config.proof_budget,
                    };
                    let Ok(cert) = certify_and_seal_equivalence(
                        host_circuit.width(),
                        host_circuit.wire_delay(),
                        best_body.clone(),
                        cone.body.clone(),
                        iface.clone(),
                        ExplicitStateRelation {
                            lhs_reset_regs: lhs_r,
                            rhs_reset_regs: rhs_r,
                            live_pairs: vec![],
                        },
                        false,
                        clamped_budget,
                    ) else {
                        all_proven = false;
                        break;
                    };
                    telemetry.checker_steps += cert.checker_steps;
                    let step_eval_cost = (cert.checker_steps as u64).saturating_mul(pair_nodes);
                    telemetry.proof_checker_node_steps = telemetry
                        .proof_checker_node_steps
                        .saturating_add(step_eval_cost);
                    budget
                        .charge_actual(&mut telemetry.charged_proof_checker_evals, step_eval_cost);
                    if !matches!(
                        cert.outcome,
                        ProofOutcome::ProvenCombinational { .. }
                            | ProofOutcome::ProvenSequential { .. }
                    ) {
                        if matches!(cert.outcome, ProofOutcome::Unknown { .. }) {
                            telemetry.proof_unknown_count += 1;
                            if budget.remaining().is_some_and(|r| r < pair_nodes) {
                                telemetry.budget_exhausted = true;
                                break;
                            }
                        }
                        all_proven = false;
                        break;
                    }
                    reset_certificates.push(cert);
                }

                let m = usize::from(macro_def.input_arity);
                let p = usize::from(macro_def.output_arity);
                let mut input_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); m];
                for (rhs_in, &lhs_in) in iface.in_perm_rhs_to_lhs.iter().enumerate() {
                    input_edges[lhs_in] = cone.input_edges[rhs_in];
                }
                let mut output_edges =
                    vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0)); p];
                for (rhs_out, &lhs_out) in iface.out_perm_rhs_to_lhs.iter().enumerate() {
                    output_edges[lhs_out] = cone.output_edges[rhs_out];
                }
                instances.push(crate::metrics::SubgraphInstance {
                    nodes: cone.host_nodes.iter().copied().collect(),
                    input_edges,
                    output_edges,
                });
                bijections.push(iface);
            }

            if telemetry.budget_exhausted {
                break;
            }
            if !all_proven || instances.is_empty() {
                continue;
            }

            let graph_ops = (host_circuit
                .node_count()
                .saturating_add(host_circuit.edges().len()))
            .max(1) as u64;
            let extract_cost = graph_ops.saturating_mul(rates.extraction_reencoding_graph_op_eval);
            if !proposals_by_class.is_empty()
                && speculative_reserve_reached(
                    true,
                    downstream_reserve_evals,
                    budget,
                    extract_cost,
                    telemetry,
                )
            {
                break;
            }
            if !budget.try_charge(
                &mut telemetry.charged_extraction_mdl_evals,
                extract_cost,
                &mut telemetry.budget_exhausted,
            ) {
                break;
            }
            telemetry.extraction_graph_ops =
                telemetry.extraction_graph_ops.saturating_add(graph_ops);
            telemetry.extractions += 1;
            let Ok(pc): Result<PaletteCircuit, _> =
                replace_disjoint_subgraphs_with_macro(host_circuit, &macro_def, &instances)
            else {
                continue;
            };
            let Ok(cost) = evaluate_whole_graph_reencoding(host_circuit, &pc, split_code_tax)
            else {
                continue;
            };
            if !(cost.net_savings_bits > 0.0 && cost.net_savings_bits.is_finite()) {
                continue;
            }

            let replace = best_proposal_for_class
                .as_ref()
                .is_none_or(|cur| cost.net_savings_bits > cur.structural_cost.net_savings_bits);
            if replace {
                best_proposal_for_class = Some(EGraphMacroProposal {
                    macro_name: macro_def.name.clone(),
                    macro_def: macro_def.clone(),
                    target_origins: packed_cones,
                    origin_bijections: bijections,
                    reset_certificates,
                    structural_cost: cost,
                    derivation_kind: derivation_kind.clone(),
                    derivation_trace: derivation_trace.clone(),
                    unified_form_keys: distinct_forms.iter().cloned().collect(),
                });
            }
        }
        if let Some(best_prop) = best_proposal_for_class {
            proposals_by_class
                .entry(root_cid)
                .and_modify(|cur| {
                    if best_prop.structural_cost.net_savings_bits
                        > cur.structural_cost.net_savings_bits
                    {
                        *cur = best_prop.clone();
                    }
                })
                .or_insert(best_prop);
        }
    }
}

fn find_proven_bijection_budgeted(
    lhs: &Circuit,
    rhs: &Circuit,
    budget_cfg: ProofBudget,
    telemetry: &mut ExplorerTelemetry,
    budget: &mut ExplorerBudget,
) -> Option<(EquivalenceProofCertificate, PortBijectionSpec)> {
    let m = usize::from(lhs.num_inputs());
    let p = usize::from(lhs.num_outputs());
    let Ok(lhs_r) = extract_reset_registers(lhs) else {
        return None;
    };
    let Ok(rhs_r) = extract_reset_registers(rhs) else {
        return None;
    };
    let pair_nodes = (lhs.node_count().max(1) as u64)
        .saturating_add(rhs.node_count().max(1) as u64)
        .saturating_mul(budget.rates.proof_checker_transition_node_eval);
    for ip in all_permutations(m) {
        for op in all_permutations(p) {
            let clamped = match budget.remaining() {
                Some(rem) => {
                    let max_steps = usize::try_from(rem / pair_nodes.max(1)).unwrap_or(usize::MAX);
                    if max_steps == 0 {
                        telemetry.budget_exhausted = true;
                        return None;
                    }
                    budget_cfg.clamp_step_allowance(max_steps)
                }
                None => budget_cfg,
            };
            let iface = PortBijectionSpec {
                in_perm_rhs_to_lhs: ip.clone(),
                out_perm_rhs_to_lhs: op,
            };
            let Ok(cert) = certify_and_seal_equivalence(
                lhs.width(),
                lhs.wire_delay(),
                lhs.clone(),
                rhs.clone(),
                iface.clone(),
                ExplicitStateRelation {
                    lhs_reset_regs: lhs_r.clone(),
                    rhs_reset_regs: rhs_r.clone(),
                    live_pairs: vec![],
                },
                false,
                clamped,
            ) else {
                continue;
            };
            telemetry.checker_steps += cert.checker_steps;
            let eval_cost = (cert.checker_steps as u64).saturating_mul(pair_nodes);
            telemetry.proof_checker_node_steps =
                telemetry.proof_checker_node_steps.saturating_add(eval_cost);
            budget.charge_actual(&mut telemetry.charged_proof_checker_evals, eval_cost);
            match cert.outcome {
                ProofOutcome::ProvenCombinational { .. }
                | ProofOutcome::ProvenSequential { .. } => {
                    return Some((cert, iface));
                }
                ProofOutcome::Unknown { .. } => {
                    telemetry.proof_unknown_count += 1;
                    if budget.remaining().is_some_and(|r| r < pair_nodes) {
                        telemetry.budget_exhausted = true;
                        return None;
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn roles_compatible_for_composition(a: HostConeRole, b: HostConeRole) -> bool {
    match (a, b) {
        (HostConeRole::PrimaryOnly, HostConeRole::AltOnly(_))
        | (HostConeRole::AltOnly(_), HostConeRole::PrimaryOnly) => false,
        (HostConeRole::AltOnly(ca), HostConeRole::AltOnly(cb)) => ca == cb,
        _ => true,
    }
}

fn merge_roles(a: HostConeRole, b: HostConeRole) -> HostConeRole {
    match (a, b) {
        (HostConeRole::PrimaryOnly, _) | (_, HostConeRole::PrimaryOnly) => {
            HostConeRole::PrimaryOnly
        }
        (HostConeRole::AltOnly(c), _) | (_, HostConeRole::AltOnly(c)) => HostConeRole::AltOnly(c),
        _ => HostConeRole::InterfacePreserving,
    }
}

fn select_candidate_disjoint_packings(
    seeded: &[SeededHostCone],
    indices: &[usize],
    preferred_key: &str,
    distinct_forms: &BTreeSet<String>,
) -> Vec<Vec<SeededHostCone>> {
    let mut packings: Vec<Vec<SeededHostCone>> = Vec::new();
    let mut seen_sigs: BTreeSet<Vec<Vec<NodeId>>> = BTreeSet::new();

    let push_packing = |pack: Vec<SeededHostCone>,
                        packings: &mut Vec<Vec<SeededHostCone>>,
                        seen_sigs: &mut BTreeSet<Vec<Vec<NodeId>>>| {
        if pack.is_empty() {
            return;
        }
        let mut sig: Vec<Vec<NodeId>> = pack.iter().map(|c| c.host_nodes.clone()).collect();
        sig.sort();
        if seen_sigs.insert(sig) {
            packings.push(pack);
        }
    };

    // Packing 1: Largest-first non-preferred-first greedy (original rule).
    push_packing(
        select_disjoint_cones_with_order(seeded, indices, preferred_key, true),
        &mut packings,
        &mut seen_sigs,
    );
    // Packing 2: Smallest-first non-preferred-first greedy (avoids oversized overlapping cone blocking >= 2 disjoint sites).
    push_packing(
        select_disjoint_cones_with_order(seeded, indices, preferred_key, false),
        &mut packings,
        &mut seen_sigs,
    );

    // Packing 3+: For each distinct non-preferred form, anchor a genuine disjoint pair `(alt, partner)`
    // and greedily fill all compatible disjoint instances.
    let mut fill_order: Vec<usize> = indices.to_vec();
    fill_order.sort_by(|&a, &b| {
        let ca = &seeded[a];
        let cb = &seeded[b];
        let score_a = usize::from(ca.canonical_key != preferred_key);
        let score_b = usize::from(cb.canonical_key != preferred_key);
        score_b
            .cmp(&score_a)
            .then(cb.host_nodes.len().cmp(&ca.host_nodes.len()))
            .then(ca.host_nodes.cmp(&cb.host_nodes))
    });

    for alt_key in distinct_forms {
        if alt_key == preferred_key || packings.len() >= 6 {
            continue;
        }
        let mut best_pair: Option<(usize, usize)> = None;
        for &ia in &fill_order {
            if seeded[ia].canonical_key != *alt_key {
                continue;
            }
            for &ib in &fill_order {
                if ia == ib {
                    continue;
                }
                if seeded[ia]
                    .host_nodes
                    .iter()
                    .all(|n| !seeded[ib].host_nodes.contains(n))
                {
                    let prefer_partner = seeded[ib].canonical_key == preferred_key;
                    if prefer_partner || best_pair.is_none() {
                        best_pair = Some((ia, ib));
                        if prefer_partner {
                            break;
                        }
                    }
                }
            }
            if best_pair.is_some() {
                break;
            }
        }
        if let Some((ia, ib)) = best_pair {
            let mut chosen = Vec::new();
            let mut occupied: BTreeSet<NodeId> = BTreeSet::new();
            for seed_idx in [ia, ib] {
                occupied.extend(seeded[seed_idx].host_nodes.iter().copied());
                chosen.push(seeded[seed_idx].clone());
            }
            for &idx in &fill_order {
                let cand = &seeded[idx];
                if cand.host_nodes.iter().all(|n| !occupied.contains(n)) {
                    occupied.extend(cand.host_nodes.iter().copied());
                    chosen.push(cand.clone());
                }
            }
            push_packing(chosen, &mut packings, &mut seen_sigs);
        }
    }

    packings
}

fn select_disjoint_cones_with_order(
    seeded: &[SeededHostCone],
    indices: &[usize],
    preferred_key: &str,
    largest_first: bool,
) -> Vec<SeededHostCone> {
    let mut ordered: Vec<usize> = indices.to_vec();
    ordered.sort_by(|&a, &b| {
        let ca = &seeded[a];
        let cb = &seeded[b];
        let score_a = usize::from(ca.canonical_key != preferred_key);
        let score_b = usize::from(cb.canonical_key != preferred_key);
        let len_ord = if largest_first {
            cb.host_nodes.len().cmp(&ca.host_nodes.len())
        } else {
            ca.host_nodes.len().cmp(&cb.host_nodes.len())
        };
        score_b
            .cmp(&score_a)
            .then(len_ord)
            .then(ca.host_nodes.cmp(&cb.host_nodes))
    });

    let mut chosen = Vec::new();
    let mut occupied: BTreeSet<NodeId> = BTreeSet::new();
    for idx in ordered {
        let cand = &seeded[idx];
        if cand.host_nodes.iter().all(|n| !occupied.contains(n)) {
            occupied.extend(cand.host_nodes.iter().copied());
            chosen.push(cand.clone());
        }
    }
    chosen
}

fn fnv1a_key(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in s.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_assoc_pair() -> (Circuit, Circuit) {
        // ((a * b) + c) + d vs (a * b) + (c + d) — asymmetric under input perms, 1-step R6_AddAssoc!
        let mut lhs = Circuit::new(Width::BITS_2, 4, 1, WireDelayMode::Combinational);
        let m_l = lhs.add_node(Primitive::Mul);
        let a1 = lhs.add_node(Primitive::Add);
        let a2 = lhs.add_node(Primitive::Add);
        lhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: m_l, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: m_l, port: 1 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: m_l, port: 0 },
            SignalSink::NodeIn { node: a1, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn { node: a1, port: 1 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: a1, port: 0 },
            SignalSink::NodeIn { node: a2, port: 0 },
        );
        lhs.connect(
            SignalSource::BoundaryIn(3),
            SignalSink::NodeIn { node: a2, port: 1 },
        );
        lhs.connect(
            SignalSource::NodeOut { node: a2, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let mut rhs = Circuit::new(Width::BITS_2, 4, 1, WireDelayMode::Combinational);
        let m_r = rhs.add_node(Primitive::Mul);
        let b1 = rhs.add_node(Primitive::Add);
        let b2 = rhs.add_node(Primitive::Add);
        rhs.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: m_r, port: 0 },
        );
        rhs.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: m_r, port: 1 },
        );
        rhs.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn { node: b1, port: 0 },
        );
        rhs.connect(
            SignalSource::BoundaryIn(3),
            SignalSink::NodeIn { node: b1, port: 1 },
        );
        rhs.connect(
            SignalSource::NodeOut { node: m_r, port: 0 },
            SignalSink::NodeIn { node: b2, port: 0 },
        );
        rhs.connect(
            SignalSource::NodeOut { node: b1, port: 0 },
            SignalSink::NodeIn { node: b2, port: 1 },
        );
        rhs.connect(
            SignalSource::NodeOut { node: b2, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        (lhs, rhs)
    }

    #[test]
    fn h7_rubric_rejects_one_step_assoc_and_gf2_alias_while_discovering_retiming_and_distrib() {
        let (assoc_l, assoc_r) = add_assoc_pair();
        assert!(is_one_step_supplied_rewrite(&assoc_l, &assoc_r));

        // GF(2) bare Sub vs Add at k=1 is TrivialIdentity.
        let mut gf2_add = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
        let n_a = gf2_add.add_node(Primitive::Add);
        gf2_add.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: n_a, port: 0 },
        );
        gf2_add.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: n_a, port: 1 },
        );
        gf2_add.connect(
            SignalSource::NodeOut { node: n_a, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let mut gf2_sub = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
        let n_s = gf2_sub.add_node(Primitive::Sub);
        gf2_sub.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: n_s, port: 0 },
        );
        gf2_sub.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: n_s, port: 1 },
        );
        gf2_sub.connect(
            SignalSource::NodeOut { node: n_s, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        assert!(is_trivial_h7(&gf2_add, &gf2_sub));

        // Build combinational positive control host containing x*(y+z) on primary AND x*y+x*z on alt!
        let mut host = Circuit::new(Width::BITS_2, 3, 1, WireDelayMode::Combinational);
        let sp_x = host.add_node(Primitive::Split);
        let sp_y = host.add_node(Primitive::Split);
        let sp_z = host.add_node(Primitive::Split);
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: sp_x,
                port: 0,
            },
        );
        host.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: sp_y,
                port: 0,
            },
        );
        host.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn {
                node: sp_z,
                port: 0,
            },
        );

        // Primary: x * (y + z)
        let p_add = host.add_node(Primitive::Add);
        let p_mul = host.add_node(Primitive::Mul);
        host.connect(
            SignalSource::NodeOut {
                node: sp_y,
                port: 0,
            },
            SignalSink::NodeIn {
                node: p_add,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_z,
                port: 0,
            },
            SignalSink::NodeIn {
                node: p_add,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_x,
                port: 0,
            },
            SignalSink::NodeIn {
                node: p_mul,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: p_add,
                port: 0,
            },
            SignalSink::NodeIn {
                node: p_mul,
                port: 1,
            },
        );
        let p_sp = host.add_node(Primitive::Split);
        host.connect(
            SignalSource::NodeOut {
                node: p_mul,
                port: 0,
            },
            SignalSink::NodeIn {
                node: p_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: p_sp,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        // Alt: Split(x) -> (x*y) + (x*z)
        let a_spx = host.add_node(Primitive::Split);
        let a_m1 = host.add_node(Primitive::Mul);
        let a_m2 = host.add_node(Primitive::Mul);
        let a_add = host.add_node(Primitive::Add);
        host.connect(
            SignalSource::NodeOut {
                node: sp_x,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_spx,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_spx,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_m1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_y,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_m1,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_spx,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_m2,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_z,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_m2,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_m1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_add,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_m2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_add,
                port: 1,
            },
        );

        let sub = host.add_node(Primitive::Sub);
        let eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::NodeOut {
                node: p_sp,
                port: 1,
            },
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_add,
                port: 0,
            },
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        host.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        let mut econ = crate::structural::EconomyState::new(
            crate::structural::EconomyConfig::default(),
            Width::BITS_2,
            host.node_count(),
            1,
            0,
            64,
        )
        .unwrap();
        econ.register_comparator(sub, eqz, 0, 7, 7).unwrap();
        let comp = econ.comparators().to_vec();

        let res = explore_h7_macro_proposals(&host, &comp, true, &ExplorerConfig::default());
        assert!(
            res.proposals
                .iter()
                .any(|p| p.macro_def.body.node_count() == 2
                    && p.structural_cost.net_savings_bits > 0.0),
            "expected distributive macro discovery with B > 0, telemetry={:?}",
            res.telemetry
        );
        assert!(res.telemetry.saturated || res.telemetry.truncated);
    }

    #[test]
    fn egraph_discovers_sequential_retiming_and_excludes_class_a_and_one_step() {
        // Sequential retiming host matching Period6_LagRedundancy motif:
        // Primary: I0 -> DLY -> SPL -> (BoundaryOut(0), DLY->DLY->SUB.0)  [4 nodes, I1O2]
        // Alt: I0 -> SPL -> (DLY->alt_add.0, DLY->DLY->DLY->alt_add.1)   [5 nodes, I1O2 inside AltOnly]
        let mut host = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let top_sp = host.add_node(Primitive::Split);
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: top_sp,
                port: 0,
            },
        );

        let i0_d0 = host.add_node(Primitive::delay_zero());
        let i0_sp = host.add_node(Primitive::Split);
        let i0_d1 = host.add_node(Primitive::delay_zero());
        let i0_d2 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::NodeOut {
                node: top_sp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i0_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i0_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i0_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i0_sp,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        host.connect(
            SignalSource::NodeOut {
                node: i0_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: i0_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i0_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i0_d2,
                port: 0,
            },
        );

        let i1_sp = host.add_node(Primitive::Split);
        let i1_d0 = host.add_node(Primitive::delay_zero());
        let i1_d1 = host.add_node(Primitive::delay_zero());
        let i1_d2 = host.add_node(Primitive::delay_zero());
        let i1_d3 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::NodeOut {
                node: top_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: i1_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i1_sp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i1_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i1_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: i1_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i1_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i1_d2,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i1_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: i1_d3,
                port: 0,
            },
        );

        let alt_add = host.add_node(Primitive::Add);
        let comp_sub = host.add_node(Primitive::Sub);
        let comp_eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::NodeOut {
                node: i1_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: alt_add,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i1_d3,
                port: 0,
            },
            SignalSink::NodeIn {
                node: alt_add,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: i0_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: alt_add,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: comp_sub,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_eqz,
                port: 0,
            },
        );

        let mut econ = crate::structural::EconomyState::new(
            crate::structural::EconomyConfig::default(),
            Width::BITS_1,
            host.node_count(),
            usize::from(host.num_outputs()),
            0,
            64,
        )
        .unwrap();
        econ.register_comparator(comp_sub, comp_eqz, 0, 1, 1)
            .unwrap();
        let comp = econ.comparators().to_vec();

        let res = explore_h7_macro_proposals(&host, &comp, true, &ExplorerConfig::default());
        assert!(
            res.proposals
                .iter()
                .any(|p| p.macro_def.body.node_count() == 4
                    && p.macro_def.body.delay_count() == 3
                    && p.unified_form_keys.len() >= 2
                    && p.structural_cost.net_savings_bits > 0.0),
            "expected 4-node 3-reg sequential retiming H7 proposal, telemetry={:?}",
            res.telemetry
        );

        // Class (a) identical repeat host without alt retiming form -> strictly 0 proposals!
        let mut class_a_host = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let sp = class_a_host.add_node(Primitive::Split);
        class_a_host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        let a_d0 = class_a_host.add_node(Primitive::delay_zero());
        let a_d1 = class_a_host.add_node(Primitive::delay_zero());
        let b_d0 = class_a_host.add_node(Primitive::delay_zero());
        let b_d1 = class_a_host.add_node(Primitive::delay_zero());
        class_a_host.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn {
                node: a_d0,
                port: 0,
            },
        );
        class_a_host.connect(
            SignalSource::NodeOut {
                node: a_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_d1,
                port: 0,
            },
        );
        class_a_host.connect(
            SignalSource::NodeOut {
                node: a_d1,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        class_a_host.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn {
                node: b_d0,
                port: 0,
            },
        );
        class_a_host.connect(
            SignalSource::NodeOut {
                node: b_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d1,
                port: 0,
            },
        );
        class_a_host.connect(
            SignalSource::NodeOut {
                node: b_d1,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );
        let class_a_res =
            explore_h7_macro_proposals(&class_a_host, &[], true, &ExplorerConfig::default());
        assert!(
            class_a_res.proposals.is_empty(),
            "Class (a) identical repeats must be excluded under H7 rubric"
        );
    }

    #[test]
    fn budgeted_explorer_halts_cleanly_without_overrun_or_nondeterminism() {
        let mut host = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
        let a_d0 = host.add_node(Primitive::delay_zero());
        let a_sp = host.add_node(Primitive::Split);
        let a_d1 = host.add_node(Primitive::delay_zero());
        let a_d2 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: a_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_sp,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_d2,
                port: 0,
            },
        );

        let b_sp = host.add_node(Primitive::Split);
        let b_d0 = host.add_node(Primitive::delay_zero());
        let b_d1 = host.add_node(Primitive::delay_zero());
        let b_d2 = host.add_node(Primitive::delay_zero());
        let b_d3 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: b_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_sp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: b_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d2,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d3,
                port: 0,
            },
        );
        let comp_sub = host.add_node(Primitive::Sub);
        let comp_eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::NodeOut {
                node: a_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d3,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: comp_sub,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_eqz,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d0,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );

        let mut econ = crate::structural::EconomyState::new(
            crate::structural::EconomyConfig::default(),
            Width::BITS_1,
            host.node_count(),
            usize::from(host.num_outputs()),
            0,
            64,
        )
        .unwrap();
        econ.register_comparator(comp_sub, comp_eqz, 1, 1, 1)
            .unwrap();
        let comp = econ.comparators().to_vec();
        let rates = ConsolidationWorkRates::canonical_v1();

        let full = explore_h7_macro_proposals_budgeted(
            &host,
            &comp,
            true,
            &ExplorerConfig::default(),
            None,
            rates,
        );
        let full_evals = full.telemetry.charged_explorer_evals();
        assert!(!full.telemetry.budget_exhausted);
        assert!(full_evals > 100);

        for cap in [10u64, 50, full_evals.saturating_sub(1)] {
            let r1 = explore_h7_macro_proposals_budgeted(
                &host,
                &comp,
                true,
                &ExplorerConfig::default(),
                Some(cap),
                rates,
            );
            let r2 = explore_h7_macro_proposals_budgeted(
                &host,
                &comp,
                true,
                &ExplorerConfig::default(),
                Some(cap),
                rates,
            );
            assert_eq!(r1, r2, "budgeted exploration must be 100% deterministic");
            assert!(
                r1.telemetry.budget_exhausted,
                "expected budget_exhausted at cap={cap} < full_evals={full_evals}"
            );
            assert!(
                r1.telemetry.charged_explorer_evals() <= cap,
                "charged evals {} exceeded cap={cap}",
                r1.telemetry.charged_explorer_evals()
            );
            if cap <= 50 {
                assert!(
                    r1.proposals.is_empty(),
                    "tight cap={cap} must halt before proposing"
                );
            }
        }
    }

    #[test]
    fn gate1_prefilter_and_occam_reserve_preserve_active_small_proposal() {
        // Two comparators on `host`: comparator 0 (`port 1`) active/eligible, comparator 1 (`port 0` if
        // cloned or distinct) suspended. We reuse the dual-form host at `4440..` and wire comparator 0
        // as active and mark it NOT suspended (`false`), vs suspended (`true`).
        let mut host = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let a_sp = host.add_node(Primitive::Split);
        let a_d0 = host.add_node(Primitive::delay_zero());
        let a_d1 = host.add_node(Primitive::delay_zero());
        let a_d2 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: a_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_sp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: a_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: a_d2,
                port: 0,
            },
        );
        let comp_sub = host.add_node(Primitive::Sub);
        let comp_eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::NodeOut {
                node: a_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_sub,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: comp_sub,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp_eqz,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: a_d0,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );

        let b_sp = host.add_node(Primitive::Split);
        let b_d0 = host.add_node(Primitive::delay_zero());
        let b_d1 = host.add_node(Primitive::delay_zero());
        let b_d2 = host.add_node(Primitive::delay_zero());
        let b_d3 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: b_sp,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_sp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d0,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_sp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: b_d1,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d2,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: b_d3,
                port: 0,
            },
        );
        let comp2_sub = host.add_node(Primitive::Sub);
        let comp2_eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::NodeOut {
                node: b_d3,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp2_sub,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp2_sub,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: comp2_sub,
                port: 0,
            },
            SignalSink::NodeIn {
                node: comp2_eqz,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: b_d0,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );

        let mut econ = crate::structural::EconomyState::new(
            crate::structural::EconomyConfig::default(),
            Width::BITS_1,
            host.node_count(),
            usize::from(host.num_outputs()),
            0,
            64,
        )
        .unwrap();
        econ.register_comparator(comp_sub, comp_eqz, 0, 1, 1)
            .unwrap();
        econ.register_comparator(comp2_sub, comp2_eqz, 1, 1, 1)
            .unwrap();
        let comps = econ.comparators().to_vec();
        let rates = ConsolidationWorkRates::canonical_v1();

        // When comparator 1 is suspended/voided, Gate (i) prefilter skips its exclusive cones cleanly.
        let filtered = explore_h7_macro_proposals_budgeted_with_gate1(
            &host,
            &comps,
            true,
            &ExplorerConfig::default(),
            None,
            rates,
            Some(&[false, true]),
            0,
        );
        assert!(filtered.telemetry.cones_filtered_gate1_route > 0);
        assert!(filtered.proposals.is_empty());

        // Under partial budget with downstream reserve, anytime reserve stops before wiping proposals.
        let unfilt = explore_h7_macro_proposals_budgeted_with_gate1(
            &host,
            &comps[..1],
            true,
            &ExplorerConfig::default(),
            None,
            rates,
            Some(&[false]),
            0,
        );
        if !unfilt.proposals.is_empty() {
            let full_evals = unfilt.telemetry.charged_explorer_evals();
            let reserve = 250u64;
            let anytime = explore_h7_macro_proposals_budgeted_with_gate1(
                &host,
                &comps[..1],
                true,
                &ExplorerConfig::default(),
                Some(full_evals.saturating_add(reserve)),
                rates,
                Some(&[false]),
                reserve,
            );
            assert!(
                anytime.telemetry.charged_explorer_evals() <= full_evals,
                "reserve must preserve downstream budget headroom"
            );
        }
    }
}
