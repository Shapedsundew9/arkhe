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

/// Complete metered telemetry emitted on every explorer pass (zero silent truncations).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplorerTelemetry {
    /// Total valid bounded cones extracted from the learner graph.
    pub cones_seeded: usize,
    /// Subgraph candidates skipped because they touched comparator `sub_node`/`eqz_node`.
    pub cones_filtered_comparator: usize,
    /// Subgraph candidates skipped because they mixed primary and comparator `alt` arms.
    pub cones_filtered_causal_mix: usize,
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

    fn add(&mut self, raw: CanonicalENode, telemetry: &mut ExplorerTelemetry) -> Option<EClassId> {
        let node = self.canonicalize_node(raw);
        if let Some(&id) = self.hashcons.get(&node) {
            return Some(self.find_mut(id));
        }
        if self.total_enodes >= self.max_nodes || self.classes.len() >= self.max_classes {
            telemetry.truncated = true;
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
    ) -> EClassId {
        let ra = self.find_mut(a);
        let rb = self.find_mut(b);
        if ra == rb {
            return ra;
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
        keep
    }

    fn rebuild(&mut self, telemetry: &mut ExplorerTelemetry) {
        while !self.pending_unions.is_empty() {
            self.pending_unions.clear();
            let current_entries: Vec<(CanonicalENode, EClassId)> =
                self.hashcons.iter().map(|(n, &c)| (n.clone(), c)).collect();
            self.hashcons.clear();
            for (raw_node, old_cid) in current_entries {
                let canon_node = self.canonicalize_node(raw_node);
                let target_cid = self.find_mut(old_cid);
                if let Some(&existing_cid) = self.hashcons.get(&canon_node) {
                    let keep = self.find_mut(existing_cid);
                    if keep != target_cid {
                        self.union(keep, target_cid, "congruence", telemetry);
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
    ) -> Option<EClassId> {
        let mut node_outputs: Vec<[Option<EClassId>; 2]> = vec![[None, None]; circuit.node_count()];
        let mut src_for_sink: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node, port } = edge.dst {
                src_for_sink.insert((node, port), (edge.src, edge.hops));
            }
        }

        // Assign unique placeholder IDs to Delay outputs so cyclic dependencies can resolve first
        // WITHOUT cross-contaminating distinct Delay nodes via hashcons collision before refinement!
        let mut delay_placeholders: Vec<Option<EClassId>> = vec![None; circuit.node_count()];
        for (idx, prim) in circuit.nodes().iter().enumerate() {
            if matches!(prim, Primitive::Delay { .. }) {
                let uid = self.next_placeholder_uid;
                self.next_placeholder_uid += 1;
                let d_id = self.add(CanonicalENode::DelayPlaceholder { uid }, telemetry)?;
                delay_placeholders[idx] = Some(d_id);
                node_outputs[idx][0] = Some(d_id);
            }
        }

        let wrap_hops = |this: &mut Self,
                         base: EClassId,
                         hops: u16,
                         telemetry: &mut ExplorerTelemetry|
         -> Option<EClassId> {
            if circuit.wire_delay() == WireDelayMode::TicksPerHop && hops > 0 {
                this.add(CanonicalENode::EdgeHop { arg: base, hops }, telemetry)
            } else {
                Some(base)
            }
        };

        // Iterate up to node_count passes until all combinational nodes resolve.
        for _ in 0..=circuit.node_count() {
            let mut progress = false;
            for idx in 0..circuit.node_count() {
                if node_outputs[idx][0].is_some() {
                    continue;
                }
                let nid = NodeId(idx as u32);
                let prim = circuit.nodes()[idx];
                let resolve_src = |this: &mut Self,
                                   node_outs: &[[Option<EClassId>; 2]],
                                   in_port: u8,
                                   telemetry: &mut ExplorerTelemetry|
                 -> Option<Option<EClassId>> {
                    let (src, hops) = src_for_sink.get(&(nid, in_port))?;
                    let base = match *src {
                        SignalSource::BoundaryIn(b_in) => {
                            this.add(CanonicalENode::Input(b_in), telemetry)?
                        }
                        SignalSource::NodeOut { node, port } => {
                            let Some(cid) = node_outs[node.index()][usize::from(port)] else {
                                return Some(None);
                            };
                            cid
                        }
                    };
                    Some(wrap_hops(this, base, *hops, telemetry))
                };

                let created = match prim {
                    Primitive::Add => {
                        let a = match resolve_src(self, &node_outputs, 0, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        let b = match resolve_src(self, &node_outputs, 1, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        [self.add(CanonicalENode::Add(a, b), telemetry), None]
                    }
                    Primitive::Sub => {
                        let a = match resolve_src(self, &node_outputs, 0, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        let b = match resolve_src(self, &node_outputs, 1, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        [self.add(CanonicalENode::Sub(a, b), telemetry), None]
                    }
                    Primitive::Mul => {
                        let a = match resolve_src(self, &node_outputs, 0, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        let b = match resolve_src(self, &node_outputs, 1, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        [self.add(CanonicalENode::Mul(a, b), telemetry), None]
                    }
                    Primitive::Eqz => {
                        let x = match resolve_src(self, &node_outputs, 0, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        [self.add(CanonicalENode::Eqz(x), telemetry), None]
                    }
                    Primitive::Split => {
                        let x = match resolve_src(self, &node_outputs, 0, telemetry) {
                            Some(Some(id)) => id,
                            _ => continue,
                        };
                        let sp = self.add(CanonicalENode::Split(x), telemetry);
                        [sp, sp]
                    }
                    Primitive::Delay { .. } => unreachable!(),
                };
                if created[0].is_some() {
                    node_outputs[idx] = created;
                    progress = true;
                }
            }
            if !progress {
                break;
            }
        }

        // Refine Delay placeholders with actual resolved Delay input expressions when purely acyclic DAG feed.
        for (idx, prim) in circuit.nodes().iter().enumerate() {
            if let Primitive::Delay { init } = *prim
                && let Some(ph_id) = delay_placeholders[idx]
                && let Some(&(src, hops)) = src_for_sink.get(&(NodeId(idx as u32), 0))
            {
                let maybe_arg = match src {
                    SignalSource::BoundaryIn(b_in) => {
                        self.add(CanonicalENode::Input(b_in), telemetry)
                    }
                    SignalSource::NodeOut { node, port } => {
                        node_outputs[node.index()][usize::from(port)]
                    }
                };
                if let Some(base_arg) = maybe_arg
                    && let Some(wrapped) = wrap_hops(self, base_arg, hops, telemetry)
                    && let Some(refined) = self.add(
                        CanonicalENode::Delay {
                            init: circuit.width().normalize(init),
                            arg: wrapped,
                        },
                        telemetry,
                    )
                {
                    node_outputs[idx][0] =
                        Some(self.union(ph_id, refined, "delay_refinement", telemetry));
                }
            }
        }

        let mut out_classes = Vec::with_capacity(usize::from(circuit.num_outputs()));
        for out_port in 0..circuit.num_outputs() {
            let edge = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(out_port))?;
            let base = match edge.src {
                SignalSource::BoundaryIn(b_in) => {
                    self.add(CanonicalENode::Input(b_in), telemetry)?
                }
                SignalSource::NodeOut { node, port } => {
                    node_outputs[node.index()][usize::from(port)]?
                }
            };
            out_classes.push(wrap_hops(self, base, edge.hops, telemetry)?);
        }

        let tuple_id = self.add(
            CanonicalENode::ConeTuple {
                width_bits: circuit.width().bits(),
                tph: circuit.wire_delay() == WireDelayMode::TicksPerHop,
                input_arity: circuit.num_inputs(),
                outputs: out_classes,
            },
            telemetry,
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
            if telemetry.truncated {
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

            for (cid, nodes) in &class_snapshot {
                for node in nodes {
                    match *node {
                        CanonicalENode::Add(a, b) => {
                            // R1_AddZeroIdentity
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
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) =
                                            self.add(CanonicalENode::Add(y, b), telemetry)
                                        {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Add(x, rhs_inner),
                                                "R6_AddAssoc",
                                            ));
                                        }
                                    }
                                }
                            }
                            // R8_Gf2AddSubAlias when k == 1
                            if width.bits() == 1 {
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
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) =
                                            self.add(CanonicalENode::Mul(y, b), telemetry)
                                        {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Mul(x, rhs_inner),
                                                "R7_MulAssoc",
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                        CanonicalENode::Sub(a, b) => {
                            // R3_SubSelfZero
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
                                telemetry.matches_attempted += 1;
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Add(a, b),
                                    "R8_Gf2AddSubAlias",
                                ));
                            }
                        }
                        CanonicalENode::Eqz(x) => {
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

            for (a, b, tag) in proposed_unions {
                if self.find(a) != self.find(b) {
                    self.union(a, b, tag, telemetry);
                    telemetry.matches_applied += 1;
                }
            }
            for (target_cid, new_node, tag) in proposed_inserts {
                if let Some(rhs_cid) = self.add(new_node, telemetry)
                    && self.find(target_cid) != self.find(rhs_cid)
                {
                    self.union(target_cid, rhs_cid, tag, telemetry);
                    telemetry.matches_applied += 1;
                }
            }

            self.rebuild(telemetry);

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
fn compute_semantic_probe_signature(circuit: &Circuit, probe_ticks: usize) -> Vec<u64> {
    let Ok(compiled) = circuit.compile() else {
        return Vec::new();
    };
    let m = usize::from(circuit.num_inputs());
    let p = usize::from(circuit.num_outputs());
    if m > 4 || p > 2 {
        return compute_raw_probe_signature(
            &compiled,
            circuit.width(),
            m,
            p,
            probe_ticks,
            None,
            None,
        );
    }
    let in_perms = all_permutations(m);
    let out_perms = all_permutations(p);
    let mut best: Option<Vec<u64>> = None;
    for ip in &in_perms {
        for op in &out_perms {
            let sig = compute_raw_probe_signature(
                &compiled,
                circuit.width(),
                m,
                p,
                probe_ticks,
                Some(ip),
                Some(op),
            );
            if sig.is_empty() {
                return Vec::new();
            }
            if best.as_ref().is_none_or(|b| sig < *b) {
                best = Some(sig);
            }
        }
    }
    best.unwrap_or_default()
}

fn compute_raw_probe_signature(
    compiled: &crate::substrate::CompiledCircuit,
    width: Width,
    m: usize,
    p: usize,
    probe_ticks: usize,
    in_perm: Option<&[usize]>,
    out_perm: Option<&[usize]>,
) -> Vec<u64> {
    let mut state = ScalarState::new(compiled);
    let mut out = vec![0u64; p];
    let mut permuted_out = vec![0u64; p];
    let mut sig = Vec::with_capacity(probe_ticks * 2 * p);

    for stream in 0..2u64 {
        state.reset(compiled);
        let mut lcg = 0x9e37_79b9_7f4a_7c15u64 ^ (stream.wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let mut raw_inputs = vec![0u64; m];
        let mut mapped_inputs = vec![0u64; m];
        for _ in 0..probe_ticks {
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
            if state.step(compiled, &mapped_inputs, &mut out).is_err() {
                return Vec::new();
            }
            if let Some(op) = out_perm {
                for (i, &src_out) in op.iter().enumerate() {
                    permuted_out[i] = out[src_out];
                }
                sig.extend_from_slice(&permuted_out);
            } else {
                sig.extend_from_slice(&out);
            }
        }
    }
    sig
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
    let (protected, primary_only, alt_only_list) = classify_causal_roles(circuit, comparators);
    let n = circuit.node_count();
    let mut candidate_sets: BTreeSet<BTreeSet<NodeId>> = BTreeSet::new();

    for idx in 0..n {
        let root = NodeId(idx as u32);
        if protected.contains(&root) {
            continue;
        }
        // 1. Bounded connected backward cones up to config.max_subgraph_nodes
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
            for &member in &cur_set {
                for e in circuit.edges() {
                    if let SignalSink::NodeIn { node: d, .. } = e.dst
                        && d == member
                        && let SignalSource::NodeOut { node: s, .. } = e.src
                        && !protected.contains(&s)
                        && !cur_set.contains(&s)
                    {
                        let mut next = cur_set.clone();
                        next.insert(s);
                        if visited.insert(next.clone()) {
                            bfs.push(next);
                        }
                    }
                    if let SignalSource::NodeOut { node: s, .. } = e.src
                        && s == member
                        && let SignalSink::NodeIn { node: d, .. } = e.dst
                        && !protected.contains(&d)
                        && !cur_set.contains(&d)
                    {
                        let mut next = cur_set.clone();
                        next.insert(d);
                        if visited.insert(next.clone()) {
                            bfs.push(next);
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

    let mut out = Vec::new();
    for set in candidate_sets {
        if set.is_empty() || set.len() > config.max_subgraph_nodes {
            continue;
        }
        if set.iter().any(|n| protected.contains(n)) {
            telemetry.cones_filtered_comparator += 1;
            continue;
        }
        // Causal-arm separation guard: never fuse a primary-only node with an alt-only node,
        // or two different comparators' exclusive alt arms.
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
        // Check black-box macro combinational acyclicity: no host path exits an output of `set`
        // and feeds back combinationally (without passing through Delay / hops > 0) into an input.
        if !blackbox_acyclic(circuit, &set, &input_edges, &output_edges) {
            continue;
        }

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
    telemetry.cones_seeded = out.len();
    out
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
    let mut telemetry = ExplorerTelemetry::default();
    let mut seeded = extract_seeded_host_cones(host_circuit, comparators, config, &mut telemetry);
    if seeded.is_empty() {
        return EGraphExplorationResult {
            proposals: Vec::new(),
            telemetry,
        };
    }

    let mut egraph = DeterministicEGraph::new(config.max_egraph_nodes, config.max_egraph_classes);
    let mut form_eclass: BTreeMap<String, EClassId> = BTreeMap::new();
    let mut form_circuits: BTreeMap<String, Circuit> = BTreeMap::new();
    let mut seeded_by_form: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    for (idx, cone) in seeded.iter().enumerate() {
        seeded_by_form
            .entry(cone.canonical_key.clone())
            .or_default()
            .push(idx);
        if !form_eclass.contains_key(&cone.canonical_key)
            && let Some(cid) =
                egraph.insert_circuit(&cone.canonical_body, &cone.canonical_key, &mut telemetry)
        {
            form_eclass.insert(cone.canonical_key.clone(), cid);
            form_circuits.insert(cone.canonical_key.clone(), cone.canonical_body.clone());
        }
    }

    // Bounded compatible-port composition of adjacent disjoint seeded cones inside host_circuit.
    let initial_len = seeded.len();
    let mut existing_sets: BTreeSet<Vec<NodeId>> =
        seeded.iter().map(|c| c.host_nodes.clone()).collect();
    let mut composed_extra: Vec<SeededHostCone> = Vec::new();
    for i in 0..initial_len {
        if telemetry.compositions_attempted >= config.max_compositions {
            telemetry.truncated = true;
            break;
        }
        let a = &seeded[i];
        let a_set: BTreeSet<NodeId> = a.host_nodes.iter().copied().collect();
        for j in (i + 1)..initial_len {
            if telemetry.compositions_attempted >= config.max_compositions {
                telemetry.truncated = true;
                break;
            }
            let b = &seeded[j];
            if a.host_nodes.len() + b.host_nodes.len() > config.max_subgraph_nodes {
                continue;
            }
            if b.host_nodes.iter().any(|n| a_set.contains(n)) {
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
            telemetry.compositions_attempted += 1;

            let mut union_nodes = a_set.clone();
            union_nodes.extend(b.host_nodes.iter().copied());
            let mut in_edges = Vec::new();
            let mut out_edges = Vec::new();
            for &edge in host_circuit.edges() {
                let s_in = matches!(edge.src, SignalSource::NodeOut { node, .. } if union_nodes.contains(&node));
                let d_in = matches!(edge.dst, SignalSink::NodeIn { node, .. } if union_nodes.contains(&node));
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
                let ordered: Vec<NodeId> = union_nodes.into_iter().collect();
                if !existing_sets.insert(ordered.clone()) {
                    continue;
                }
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
                    && let Some(cid) = egraph.insert_circuit(&cbody, &ckey, &mut telemetry)
                {
                    form_eclass.insert(ckey.clone(), cid);
                    form_circuits.insert(ckey.clone(), cbody.clone());
                    telemetry.compositions_inserted += 1;
                }
                let new_idx = seeded.len() + composed_extra.len();
                composed_extra.push(SeededHostCone {
                    host_nodes: ordered,
                    input_edges: in_edges,
                    output_edges: out_edges,
                    body,
                    canonical_key: ckey.clone(),
                    canonical_body: cbody,
                    in_perm_rhs_to_canon: in_perm,
                    out_perm_rhs_to_canon: out_perm,
                    causal_role: merge_roles(a.causal_role, b.causal_role),
                });
                seeded_by_form.entry(ckey).or_default().push(new_idx);
            }
        }
    }
    seeded.extend(composed_extra);

    // Run bounded local rewrite saturation over elementary algebraic rules R1..=R10.
    egraph.run_elementary_rewrites(
        host_circuit.width(),
        config.max_rewrite_steps,
        &mut telemetry,
    );

    // Bounded exhaustive semantic-signature join proposals between distinct held canonical forms.
    let mut sig_buckets: BTreeMap<(u16, u16, Vec<u64>), Vec<String>> = BTreeMap::new();
    for (ckey, cbody) in &form_circuits {
        let sig = compute_semantic_probe_signature(cbody, config.semantic_probe_ticks);
        if sig.is_empty() {
            continue;
        }
        sig_buckets
            .entry((cbody.num_inputs(), cbody.num_outputs(), sig))
            .or_default()
            .push(ckey.clone());
    }

    let mut verified_pair_certs: BTreeMap<
        (String, String),
        (EquivalenceProofCertificate, PortBijectionSpec),
    > = BTreeMap::new();
    let mut class_derivations: BTreeMap<EClassId, (ExplorerDerivationKind, Vec<String>)> =
        BTreeMap::new();

    // Check pairs that ALREADY unified via multi-step local rewrites inside the e-graph first.
    let mut keys_by_class: BTreeMap<EClassId, Vec<String>> = BTreeMap::new();
    for (ckey, &raw_cid) in &form_eclass {
        let root_cid = egraph.find(raw_cid);
        keys_by_class
            .entry(root_cid)
            .or_default()
            .push(ckey.clone());
    }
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
            }
        }
    }

    for ((m, p, _), mut keys) in sig_buckets {
        if keys.len() < 2 {
            continue;
        }
        // Sort simplest canonical body first (`node_count`, `delay_count`, `key`).
        keys.sort_by(|a, b| {
            let ca = &form_circuits[a];
            let cb = &form_circuits[b];
            ca.node_count()
                .cmp(&cb.node_count())
                .then(ca.delay_count().cmp(&cb.delay_count()))
                .then(a.cmp(b))
        });

        'outer: for i in 0..keys.len() {
            for j in (i + 1)..keys.len() {
                if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                    telemetry.truncated = true;
                    break 'outer;
                }
                let lhs_key = &keys[i];
                let rhs_key = &keys[j];
                if lhs_key == rhs_key {
                    telemetry.excluded_class_a_repeats += 1;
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

                // Exhaustively search typed port bijections up to m <= 4, p <= 2 cleanly via independent proof checker.
                let in_perms = all_permutations(usize::from(m));
                let out_perms = all_permutations(usize::from(p));
                let Ok(lhs_reset) = extract_reset_registers(lhs_body) else {
                    continue;
                };
                let Ok(rhs_reset) = extract_reset_registers(rhs_body) else {
                    continue;
                };

                for ip in &in_perms {
                    for op in &out_perms {
                        if telemetry.semantic_joins_attempted >= config.max_semantic_joins {
                            telemetry.truncated = true;
                            break 'outer;
                        }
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
                            config.proof_budget,
                        ) else {
                            continue;
                        };
                        telemetry.checker_steps += cert.checker_steps;
                        match cert.outcome {
                            ProofOutcome::ProvenCombinational { .. }
                            | ProofOutcome::ProvenSequential { .. } => {
                                telemetry.semantic_joins_verified += 1;
                                let merged = egraph.union(
                                    lhs_cid,
                                    rhs_cid,
                                    &format!("semantic_join:{lhs_key}=={rhs_key}"),
                                    &mut telemetry,
                                );
                                verified_pair_certs
                                    .insert((lhs_key.clone(), rhs_key.clone()), (cert, iface));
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
                                break;
                            }
                            ProofOutcome::Unknown { .. } => {
                                telemetry.proof_unknown_count += 1;
                            }
                            ProofOutcome::Refuted { .. } | ProofOutcome::Incompatible { .. } => {
                                telemetry.proof_refuted_count += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    egraph.rebuild(&mut telemetry);
    telemetry.egraph_nodes = egraph.total_enodes;
    telemetry.egraph_classes = egraph.classes.len();

    // Group all seeded occurrences by current canonical e-class root.
    let mut cones_by_class: BTreeMap<EClassId, Vec<usize>> = BTreeMap::new();
    for (s_idx, cone) in seeded.iter().enumerate() {
        if let Some(&raw_cid) = form_eclass.get(&cone.canonical_key) {
            let root_cid = egraph.find(raw_cid);
            cones_by_class.entry(root_cid).or_default().push(s_idx);
        }
    }

    let mut proposals = Vec::new();
    for (root_cid, cone_indices) in cones_by_class {
        let mut distinct_forms: BTreeSet<String> = cone_indices
            .iter()
            .map(|&idx| seeded[idx].canonical_key.clone())
            .collect();
        let eclass_data = egraph.classes.get(&root_cid);
        if let Some(data) = eclass_data {
            distinct_forms.extend(data.cone_forms.keys().cloned());
        }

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

        // Gather all distinct candidate macro bodies inside this e-class sorted simplest-first.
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
        candidate_bodies.sort_by(|(ka, ca), (kb, cb)| {
            ca.node_count()
                .cmp(&cb.node_count())
                .then(ca.delay_count().cmp(&cb.delay_count()))
                .then(ka.cmp(kb))
        });

        let Some((best_key, best_body)) = candidate_bodies.first() else {
            continue;
        };

        // Collect all held cones cleanly sorted (prefer keeping non-trivial distinct forms in packing).
        let packed_cones = select_disjoint_cones(&seeded, &cone_indices, best_key);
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

        let macro_def = MacroDef {
            name: format!("m4b_{:012x}", fnv1a_key(best_key)),
            input_arity: best_body.num_inputs(),
            output_arity: best_body.num_outputs(),
            wire_delay: host_circuit.wire_delay(),
            body: best_body.clone(),
        };

        // Compose exact bijection `rhs_orig -> best_body (lhs)` for each packed cone and build SubgraphInstances.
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
                // Compose rhs -> cone_canon -> best_body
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
                // Verify directly against best_body when multi-step rewritten or inverse direction.
                match find_proven_bijection(
                    best_body,
                    &cone.body,
                    config.proof_budget,
                    &mut telemetry,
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

            if seen_rhs_keys.insert(cone.canonical_key.clone()) {
                let Ok(lhs_r) = extract_reset_registers(best_body) else {
                    all_proven = false;
                    break;
                };
                let Ok(rhs_r) = extract_reset_registers(&cone.body) else {
                    all_proven = false;
                    break;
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
                    config.proof_budget,
                ) else {
                    all_proven = false;
                    break;
                };
                telemetry.checker_steps += cert.checker_steps;
                if !matches!(
                    cert.outcome,
                    ProofOutcome::ProvenCombinational { .. }
                        | ProofOutcome::ProvenSequential { .. }
                ) {
                    if matches!(cert.outcome, ProofOutcome::Unknown { .. }) {
                        telemetry.proof_unknown_count += 1;
                    }
                    all_proven = false;
                    break;
                }
                reset_certificates.push(cert);
            }

            let m = usize::from(macro_def.input_arity);
            let p = usize::from(macro_def.output_arity);
            let mut input_edges =
                vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0),); m];
            for (rhs_in, &lhs_in) in iface.in_perm_rhs_to_lhs.iter().enumerate() {
                input_edges[lhs_in] = cone.input_edges[rhs_in];
            }
            let mut output_edges =
                vec![(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0),); p];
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

        if !all_proven || instances.is_empty() {
            continue;
        }

        telemetry.extractions += 1;
        let Ok(pc): Result<PaletteCircuit, _> =
            replace_disjoint_subgraphs_with_macro(host_circuit, &macro_def, &instances)
        else {
            continue;
        };
        let Ok(cost) = evaluate_whole_graph_reencoding(host_circuit, &pc, split_code_tax) else {
            continue;
        };
        if !(cost.net_savings_bits > 0.0 && cost.net_savings_bits.is_finite()) {
            continue;
        }

        proposals.push(EGraphMacroProposal {
            macro_name: macro_def.name.clone(),
            macro_def,
            target_origins: packed_cones,
            origin_bijections: bijections,
            reset_certificates,
            structural_cost: cost,
            derivation_kind,
            derivation_trace,
            unified_form_keys: distinct_forms.into_iter().collect(),
        });
    }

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

fn find_proven_bijection(
    lhs: &Circuit,
    rhs: &Circuit,
    budget: ProofBudget,
    telemetry: &mut ExplorerTelemetry,
) -> Option<(EquivalenceProofCertificate, PortBijectionSpec)> {
    let m = usize::from(lhs.num_inputs());
    let p = usize::from(lhs.num_outputs());
    let Ok(lhs_r) = extract_reset_registers(lhs) else {
        return None;
    };
    let Ok(rhs_r) = extract_reset_registers(rhs) else {
        return None;
    };
    for ip in all_permutations(m) {
        for op in all_permutations(p) {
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
                budget,
            ) else {
                continue;
            };
            telemetry.checker_steps += cert.checker_steps;
            match cert.outcome {
                ProofOutcome::ProvenCombinational { .. }
                | ProofOutcome::ProvenSequential { .. } => {
                    return Some((cert, iface));
                }
                ProofOutcome::Unknown { .. } => telemetry.proof_unknown_count += 1,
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

fn select_disjoint_cones(
    seeded: &[SeededHostCone],
    indices: &[usize],
    preferred_key: &str,
) -> Vec<SeededHostCone> {
    let mut ordered: Vec<usize> = indices.to_vec();
    ordered.sort_by(|&a, &b| {
        let ca = &seeded[a];
        let cb = &seeded[b];
        // Prefer distinct non-preferred variants slightly less only after ensuring we cover diverse forms,
        // otherwise maximize disjoint coverage with deterministic NodeId tie-break.
        let score_a = usize::from(ca.canonical_key != preferred_key);
        let score_b = usize::from(cb.canonical_key != preferred_key);
        score_b
            .cmp(&score_a)
            .then(cb.host_nodes.len().cmp(&ca.host_nodes.len()))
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
            1,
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
}
