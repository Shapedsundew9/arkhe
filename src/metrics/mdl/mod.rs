//! Total Description Length $L = L(\text{palette}) + L(\text{circuit} \mid \text{palette}) + L(\text{facts} \mid \text{circuit})$
//! (Charter §3.4 & §8).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

use crate::metrics::{NullModel, NullModelKind, PointForecastScorer};
use crate::substrate::{
    Circuit, Edge, InvariantError, NodeId, Primitive, SignalSink, SignalSource, Width,
    WireDelayMode,
};

/// Decomposed Minimum Description Length (MDL) accounting in bits (§3.4).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MdlBreakdown {
    /// $L(\text{palette})$: bits required to specify derived axioms (`0.0` at Level 0).
    pub palette_bits: f64,
    /// $L(\text{circuit} \mid \text{palette})$: bits required to encode primitives, registers, and wiring.
    pub circuit_bits: f64,
    /// $L(\text{facts} \mid \text{circuit})$: sequential residual bits required to encode observed facts.
    pub facts_bits: f64,
    /// Total description length $L = \text{palette\_bits} + \text{circuit\_bits} + \text{facts\_bits}$.
    pub total_bits: f64,
}

/// Invalid input to null-calibrated MDL accounting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NullCalibratedMdlError {
    /// Observed facts and predictions have different lengths.
    LengthMismatch { facts: usize, predictions: usize },
    /// Port trace count does not match `circuit.num_outputs()`.
    PortCountMismatch { expected: usize, actual: usize },
    /// Phase sequence length does not match observed trace length.
    PhaseLengthMismatch { phases: usize, ticks: usize },
    /// Comparator targets an output port outside `0..circuit.num_outputs()`.
    ComparatorTargetOutOfRange {
        target_port: usize,
        num_outputs: usize,
    },
    /// Comparator prediction slice length does not match trace length.
    ComparatorTraceLengthMismatch {
        comparator: usize,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for NullCalibratedMdlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LengthMismatch { facts, predictions } => write!(
                f,
                "facts and predictions length mismatch: {facts} != {predictions}"
            ),
            Self::PortCountMismatch { expected, actual } => write!(
                f,
                "output port count mismatch: expected {expected}, got {actual}"
            ),
            Self::PhaseLengthMismatch { phases, ticks } => {
                write!(f, "phase trace length mismatch: {phases} != {ticks}")
            }
            Self::ComparatorTargetOutOfRange {
                target_port,
                num_outputs,
            } => write!(
                f,
                "comparator target port {target_port} exceeds num_outputs {num_outputs}"
            ),
            Self::ComparatorTraceLengthMismatch {
                comparator,
                expected,
                actual,
            } => write!(
                f,
                "comparator {comparator} trace length mismatch: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for NullCalibratedMdlError {}

/// Elias-$\gamma$ universal code length $\ell_\gamma(n) = 2 \lfloor \log_2(n + 1) \rfloor + 1$ bits.
#[must_use]
pub fn elias_gamma_bits(n: usize) -> f64 {
    let val = (n as u128) + 1;
    let floor_log2 = 127 - val.leading_zeros();
    f64::from(2 * floor_log2 + 1)
}

/// Exact Krichevsky–Trofimov sequential binary code length (in bits) for `matches` (`0`s)
/// and `mismatches` (`1`s).
#[must_use]
pub fn kt_binary_sequence_bits(matches: u64, mismatches: u64) -> f64 {
    let total = matches + mismatches;
    if total == 0 {
        return 0.0;
    }
    // Exact summation for moderate horizons; Stirling asymptotic for very large horizons.
    if total <= 8192 {
        let mut log2_num = 0.0f64;
        for i in 0..matches {
            log2_num += ((i as f64) + 0.5).log2();
        }
        for j in 0..mismatches {
            log2_num += ((j as f64) + 0.5).log2();
        }
        let mut log2_den = 0.0f64;
        for t in 0..total {
            log2_den += ((t as f64) + 1.0).log2();
        }
        (log2_den - log2_num).max(0.0)
    } else {
        let t_f = total as f64;
        let p_err = ((mismatches as f64) + 0.5) / (t_f + 1.0);
        let h = -p_err * p_err.log2() - (1.0 - p_err) * (1.0 - p_err).log2();
        t_f * h + 0.5 * t_f.log2()
    }
}

/// Encodes $L(\text{facts} \mid \text{circuit})$ over `total_symbols` symbol predictions with `mismatches` errors.
///
/// Monotonised past the random-guessing error rate $1 - 2^{-k}$ so a predictor worse than chance
/// (e.g., 100% inverted at $k = 1$) never receives an implicit free inversion discount.
#[must_use]
pub fn facts_code_bits(width: Width, total_symbols: u64, mismatches: u64) -> f64 {
    if total_symbols == 0 {
        return 0.0;
    }
    let k = width.bits();
    let alt_bits_per_mismatch = if k == 1 {
        0.0
    } else if k == 64 {
        64.0
    } else {
        (((1u64 << k) - 1) as f64).log2()
    };

    let raw_cost = |m: u64| -> f64 {
        let matches = total_symbols.saturating_sub(m);
        kt_binary_sequence_bits(matches, m) + (m as f64) * alt_bits_per_mismatch
    };

    // Chance mismatch count floor(T * (1 - 2^{-k})).
    let chance_mismatches = if k >= 64 {
        total_symbols
    } else {
        let num = u128::from(total_symbols) * ((1u128 << k) - 1);
        (num >> k) as u64
    };

    if mismatches <= chance_mismatches {
        raw_cost(mismatches)
    } else {
        // Strictly penalise above-chance error rates without implicit bit inversion.
        raw_cost(chance_mismatches) + ((mismatches - chance_mismatches) as f64)
    }
}

/// Encodes $L(\text{circuit} \mid \text{palette})$ for a Level-0 [`Circuit`].
#[must_use]
pub fn circuit_code_bits(circuit: &Circuit, extra_palette_entries: usize) -> f64 {
    circuit_code_bits_with_tax(circuit, extra_palette_entries, true)
}

/// Encodes $L(\text{circuit} \mid \text{palette})$ for a Level-0 [`Circuit`] with an optional
/// fan-out tax toggle (`split_code_tax`).
#[must_use]
pub fn circuit_code_bits_with_tax(
    circuit: &Circuit,
    extra_palette_entries: usize,
    split_code_tax: bool,
) -> f64 {
    circuit_code_components_with_tax(circuit, extra_palette_entries, split_code_tax).0
}

/// Precomputed prefix statistics of a stripped base circuit for fast bit-exact ring MDL updates.
#[derive(Clone, Debug)]
pub(crate) struct StrippedRingCodeBase {
    k_bits: f64,
    base_n: usize,
    base_m: usize,
    base_node_bits: f64,
    palette_node_bits: f64,
    base_src_ports: usize,
    base_dst_ports: usize,
    base_counted_wires: usize,
    split_code_tax: bool,
}

impl StrippedRingCodeBase {
    #[must_use]
    pub(crate) fn new(stripped: &Circuit, split_code_tax: bool) -> Self {
        let base_n = stripped.node_count();
        let base_m = stripped.edges().len();
        let palette_card = Primitive::PALETTE_SIZE as f64;
        let palette_node_bits = palette_card.log2();
        let k_bits = f64::from(stripped.width().bits());

        let mut base_node_bits = 0.0;
        for &prim in stripped.nodes() {
            if !split_code_tax && prim == Primitive::Split {
                continue;
            }
            base_node_bits += palette_node_bits;
            if let Primitive::Delay { init } = prim {
                base_node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
            }
        }

        let base_src_ports = usize::from(stripped.num_inputs())
            + stripped
                .nodes()
                .iter()
                .map(|p| usize::from(p.output_arity()))
                .sum::<usize>();
        let base_dst_ports = usize::from(stripped.num_outputs())
            + stripped
                .nodes()
                .iter()
                .map(|p| usize::from(p.input_arity()))
                .sum::<usize>();

        let mut base_counted_wires = 0usize;
        for edge in stripped.edges() {
            let is_split_port1 = !split_code_tax
                && matches!(edge.src, SignalSource::NodeOut { node, port: 1 } if stripped.nodes()[node.index()] == Primitive::Split);
            if !is_split_port1 {
                base_counted_wires += 1;
            }
        }

        Self {
            k_bits,
            base_n,
            base_m,
            base_node_bits,
            palette_node_bits,
            base_src_ports,
            base_dst_ports,
            base_counted_wires,
            split_code_tax,
        }
    }

    #[must_use]
    pub(crate) fn code_bits_for_ring(&self, mu: &[u64]) -> f64 {
        let p = mu.len();
        let n = self.base_n + p + 1;
        let m = self.base_m + p + 2;
        let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);

        let mut node_bits = self.base_node_bits;
        for j in 0..p {
            let init = mu[(p - 1 - j) % p];
            node_bits += self.palette_node_bits;
            node_bits += if init == 0 { 1.0 } else { 1.0 + self.k_bits };
        }
        if self.split_code_tax {
            node_bits += self.palette_node_bits;
        }

        let src_ports = self.base_src_ports + p + 2;
        let dst_ports = self.base_dst_ports + p + 1;
        let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
        let bit_per_wire = pairs.log2();

        let total_wires = self.base_counted_wires + (p + 1) + usize::from(self.split_code_tax);
        let mut wiring_bits = 0.0;
        for _ in 0..total_wires {
            wiring_bits += bit_per_wire;
        }

        header_bits + node_bits + wiring_bits
    }
}

/// Decomposed allocation of circuit description length among nodes and unowned wires.
#[derive(Clone, Debug, PartialEq)]
pub struct CircuitDescriptionAllocation {
    /// Description debt assigned to each node index.
    pub node_debts: Vec<f64>,
    /// Bits attributable to wires or headers unowned by any node.
    pub unowned_bits: f64,
}

/// Allocates the circuit's description length among its nodes as description debt $\Delta L_i$
/// (M1a redesign D3, M1b extension D1b.7).
///
/// Returns per-node debts and unowned bits without panicking on $N = 0$ or direct boundary wires.
#[must_use]
pub fn allocate_circuit_description_bits(
    circuit: &Circuit,
    extra_palette_entries: usize,
    split_code_tax: bool,
) -> CircuitDescriptionAllocation {
    let n = circuit.node_count();
    let m = circuit.edges().len();
    if n == 0 && m == 0 {
        return CircuitDescriptionAllocation {
            node_debts: Vec::new(),
            unowned_bits: 0.0,
        };
    }

    let is_het = circuit.is_heterogeneous();
    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let port_width_tag_bits = if is_het {
        port_width_tags_bits(circuit)
    } else {
        0.0
    };
    let palette_size = if is_het {
        Primitive::HETERO_PALETTE_SIZE
    } else {
        Primitive::PALETTE_SIZE
    };
    let palette_card = (palette_size + extra_palette_entries) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(circuit.width().bits());

    let src_ports = usize::from(circuit.num_inputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.output_arity()))
            .sum::<usize>();
    let dst_ports = usize::from(circuit.num_outputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.input_arity()))
            .sum::<usize>();

    let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
    let bit_per_wire = pairs.log2();

    if n == 0 {
        let mut unowned_bits = header_bits + port_width_tag_bits;
        for _ in circuit.edges() {
            unowned_bits += bit_per_wire;
        }
        return CircuitDescriptionAllocation {
            node_debts: Vec::new(),
            unowned_bits,
        };
    }

    let header_share = (header_bits + port_width_tag_bits) / (n as f64);
    let mut debts = Vec::with_capacity(n);
    for (idx, prim) in circuit.nodes().iter().enumerate() {
        let mut node_debt = header_share;
        let counted = split_code_tax || *prim != Primitive::Split;
        if is_het {
            if counted {
                let node = NodeId(u32::try_from(idx).expect("node index fits in u32"));
                let node_w_bits = circuit.node_input_width(node).bits();
                node_debt += base_node_bits + elias_gamma_bits(usize::from(node_w_bits));
                match *prim {
                    Primitive::Delay { init } => {
                        node_debt += if init == 0 {
                            1.0
                        } else {
                            1.0 + f64::from(node_w_bits)
                        };
                    }
                    Primitive::Trunc { dst_width } | Primitive::Ext { dst_width } => {
                        node_debt += elias_gamma_bits(usize::from(dst_width.bits()));
                    }
                    _ => {}
                }
            }
        } else {
            if counted {
                node_debt += base_node_bits;
            }
            if let Primitive::Delay { init } = *prim {
                node_debt += if init == 0 { 1.0 } else { 1.0 + k_bits };
            }
        }
        debts.push(node_debt);
    }

    let mut unowned_bits = 0.0;
    for edge in circuit.edges() {
        let is_split_port1 = !split_code_tax
            && matches!(edge.src, SignalSource::NodeOut { node, port: 1 } if circuit.nodes()[node.index()] == Primitive::Split);
        let wire_cost = if is_split_port1 { 0.0 } else { bit_per_wire };

        match (edge.src, edge.dst) {
            (SignalSource::NodeOut { node, .. }, _) => {
                debts[node.index()] += wire_cost;
            }
            (SignalSource::BoundaryIn(_), SignalSink::NodeIn { node, .. }) => {
                debts[node.index()] += wire_cost;
            }
            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                unowned_bits += wire_cost;
            }
        }
    }

    let total_debt: f64 = debts.iter().sum::<f64>() + unowned_bits;
    let total_circuit_bits =
        circuit_code_bits_with_tax(circuit, extra_palette_entries, split_code_tax);
    let tol = 1e-12 * total_circuit_bits.abs().max(1.0);
    debug_assert!(
        (total_debt - total_circuit_bits).abs() <= tol,
        "sum of debts and unowned {total_debt} does not match circuit_code_bits_with_tax {total_circuit_bits}"
    );

    CircuitDescriptionAllocation {
        node_debts: debts,
        unowned_bits,
    }
}

/// Allocates the circuit's description length $L(C)$ among its nodes as description debt $\Delta L_i$
/// (M1a redesign D3).
///
/// Each node owes:
/// - Its share of the header bits: $(\ell_\gamma(n) + \ell_\gamma(m)) / n$
/// - Its node bits: palette index $\log_2(\text{palette})$ and `Delay` init bits
/// - The bits for each wire it drives, or incoming from `BoundaryIn` for the node it feeds
///
/// Fails loudly (panics) if there are unowned bits (e.g. $n = 0$ or direct `BoundaryIn` -> `BoundaryOut` wire).
#[must_use]
pub fn circuit_node_description_debts(circuit: &Circuit, extra_palette_entries: usize) -> Vec<f64> {
    assert!(
        circuit.node_count() > 0,
        "circuit has no nodes to own description length (unallocated header/wire bits)"
    );
    let alloc = allocate_circuit_description_bits(circuit, extra_palette_entries, true);
    assert!(
        alloc.unowned_bits == 0.0,
        "circuit has direct BoundaryIn -> BoundaryOut wire with no node owner"
    );
    alloc.node_debts
}

/// Computes the full [`MdlBreakdown`] for a candidate circuit and its observed prediction counts.
#[must_use]
pub fn compute_mdl(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    total_symbols: u64,
    mismatches: u64,
) -> MdlBreakdown {
    compute_mdl_with_tax(
        circuit,
        palette_bits,
        extra_palette_entries,
        total_symbols,
        mismatches,
        true,
    )
}

/// Computes the full [`MdlBreakdown`] for a candidate circuit and its observed prediction counts
/// with an explicit `split_code_tax` setting.
#[must_use]
pub fn compute_mdl_with_tax(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    total_symbols: u64,
    mismatches: u64,
    split_code_tax: bool,
) -> MdlBreakdown {
    let circuit_bits = circuit_code_bits_with_tax(circuit, extra_palette_entries, split_code_tax);
    let facts_bits = facts_code_bits(circuit.width(), total_symbols, mismatches);
    let total_bits = palette_bits + circuit_bits + facts_bits;
    MdlBreakdown {
        palette_bits,
        circuit_bits,
        facts_bits,
        total_bits,
    }
}

/// Computes circuit description length relative to a prequential null model.
///
/// The centered exact-match reward is the reduction in prequential residual code length relative
/// to the null stream; the circuit description is then added once, as required by the MDL balance.
pub fn null_calibrated_mdl_delta(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    facts: &[u64],
    predictions: &[u64],
    null_model_kind: NullModelKind,
) -> Result<f64, NullCalibratedMdlError> {
    if facts.len() != predictions.len() {
        return Err(NullCalibratedMdlError::LengthMismatch {
            facts: facts.len(),
            predictions: predictions.len(),
        });
    }
    let width = circuit.width();
    let mut scorer = PointForecastScorer::new(width, null_model_kind);
    let mut net_reward = 0.0;
    for (&fact, &prediction) in facts.iter().zip(predictions) {
        net_reward += scorer.observe(prediction, fact);
    }
    Ok(palette_bits + circuit_code_bits(circuit, extra_palette_entries) - net_reward)
}

/// Frozen Level-1+ derived axiom / macro definition over a bounded typed interface (Charter §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDef {
    /// Human-readable diagnostic label (not encoded in MDL bitstreams).
    pub name: String,
    /// Number of formal typed input ports `0..input_arity`.
    pub input_arity: u16,
    /// Number of formal typed output ports `0..output_arity` (must be `>= 1`).
    pub output_arity: u16,
    /// Wire propagation mode of the macro body.
    pub wire_delay: WireDelayMode,
    /// Self-contained valid Level-0 body [`Circuit`] with `num_inputs == input_arity` and
    /// `num_outputs == output_arity`.
    pub body: Circuit,
}

/// Node in a [`PaletteCircuit`]: either a foundational Level-0 primitive or a macro call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MacroNode {
    /// Foundational Level-0 primitive (`ADD`, `SUB`, `MUL`, `EQZ`, `DELAY`, `SPLIT`).
    Primitive(Primitive),
    /// Atomic invocation of frozen palette entry `palette[macro_id]`.
    Call { macro_id: usize },
}

/// Circuit encoded over `Primitive` plus a frozen macro palette (`L(palette) + L(circuit | palette)`).
///
/// Reduces bit-identically (`0.0` bit diff) to [`circuit_code_bits_with_tax`] whenever `palette` is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteCircuit {
    pub width: Width,
    pub num_inputs: u16,
    pub num_outputs: u16,
    pub wire_delay: WireDelayMode,
    pub palette: Vec<MacroDef>,
    pub nodes: Vec<MacroNode>,
    pub edges: Vec<Edge>,
}

/// Error returned when validating, expanding, or re-encoding a [`PaletteCircuit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteMdlError {
    /// Macro definition had zero outputs or zero internal nodes.
    EmptyMacroDefinition { macro_id: usize },
    /// Macro definition width or wire-delay mode mismatched the host circuit.
    MacroModeMismatch { macro_id: usize },
    /// Macro definition port arities mismatched `body.num_inputs()` / `body.num_outputs()`.
    MacroArityMismatch {
        macro_id: usize,
        expected_in: u16,
        expected_out: u16,
        actual_in: u16,
        actual_out: u16,
    },
    /// Macro body violated a Charter §2.5 structural invariant.
    InvalidMacroBody {
        macro_id: usize,
        error: InvariantError,
    },
    /// Macro body contained a direct `BoundaryIn -> BoundaryOut` passthrough or unused boundary port.
    InvalidMacroBoundary { macro_id: usize, reason: String },
    /// Circuit referenced an out-of-range `macro_id`.
    InvalidMacroId {
        node: NodeId,
        macro_id: usize,
        palette_len: usize,
    },
    /// Expanded Level-0 circuit violated a Charter §2.5 structural invariant.
    ExpandedInvariant(InvariantError),
    /// Subgraph instance nodes were empty or out of bounds.
    InvalidSubgraphInstance { instance: usize, reason: String },
    /// Two proposed subgraph instances shared at least one interior node.
    OverlappingInstances {
        first: usize,
        second: usize,
        shared_node: NodeId,
    },
    /// Subgraph boundary had a hidden external input/output edge or arity mismatch.
    HiddenExternalDependency { instance: usize, reason: String },
    /// Host circuit edges violated §2.5 wiring bounds against `PaletteCircuit` nodes.
    InvalidHostEdge { reason: String },
    /// Hierarchical macro definition violated strict DAG ordering (`callee_id < caller_id`) or cycled.
    CyclicMacroDependency { caller_id: usize, callee_id: usize },
    /// Hierarchical macro definition failed structural validation.
    InvalidHierarchicalCall { caller_id: usize, reason: String },
}

impl fmt::Display for PaletteMdlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMacroDefinition { macro_id } => {
                write!(f, "macro {macro_id} must have >= 1 node and >= 1 output")
            }
            Self::MacroModeMismatch { macro_id } => {
                write!(
                    f,
                    "macro {macro_id} width or wire_delay mismatches host circuit"
                )
            }
            Self::MacroArityMismatch {
                macro_id,
                expected_in,
                expected_out,
                actual_in,
                actual_out,
            } => write!(
                f,
                "macro {macro_id} arity ({expected_in}->{expected_out}) mismatches body ({actual_in}->{actual_out})"
            ),
            Self::InvalidMacroBody { macro_id, error } => {
                write!(f, "macro {macro_id} body failed §2.5 compilation: {error}")
            }
            Self::InvalidMacroBoundary { macro_id, reason } => {
                write!(f, "macro {macro_id} invalid boundary: {reason}")
            }
            Self::InvalidMacroId {
                node,
                macro_id,
                palette_len,
            } => write!(
                f,
                "node {} references macro_id {macro_id} >= palette_len {palette_len}",
                node.0
            ),
            Self::ExpandedInvariant(e) => write!(f, "expanded circuit invalid: {e}"),
            Self::InvalidSubgraphInstance { instance, reason } => {
                write!(f, "invalid subgraph instance {instance}: {reason}")
            }
            Self::OverlappingInstances {
                first,
                second,
                shared_node,
            } => write!(
                f,
                "subgraph instances {first} and {second} share interior node {}",
                shared_node.0
            ),
            Self::HiddenExternalDependency { instance, reason } => {
                write!(
                    f,
                    "subgraph instance {instance} has hidden dependency: {reason}"
                )
            }
            Self::InvalidHostEdge { reason } => write!(f, "invalid host edge: {reason}"),
            Self::CyclicMacroDependency {
                caller_id,
                callee_id,
            } => write!(
                f,
                "macro {caller_id} references callee_id {callee_id} >= caller_id (cyclic or forward dependency)"
            ),
            Self::InvalidHierarchicalCall { caller_id, reason } => {
                write!(f, "macro {caller_id} invalid hierarchical call: {reason}")
            }
        }
    }
}

impl std::error::Error for PaletteMdlError {}

/// Concrete subgraph instance inside a [`Circuit`] proposed for replacement by a [`MacroDef`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubgraphInstance {
    /// Interior nodes belonging strictly to this occurrence (pairwise disjoint across instances).
    pub nodes: BTreeSet<NodeId>,
    /// Ordered external edges entering `nodes`, one per macro formal input port `0..input_arity`.
    /// Each entry specifies the original edge `(src, dst)` in the host circuit.
    pub input_edges: Vec<(SignalSource, SignalSink)>,
    /// Ordered external edges leaving `nodes`, one per macro formal output port `0..output_arity`.
    /// Each entry specifies the original edge `(src, dst)` in the host circuit.
    pub output_edges: Vec<(SignalSource, SignalSink)>,
}

/// Complete whole-graph bit accounting comparing original Level-0 [`Circuit`] against a [`PaletteCircuit`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WholeGraphReencodingCost {
    /// Original Level-0 `L(C)` in bits.
    pub l_before_bits: f64,
    /// Frozen palette definition cost `L(palette)` in bits (`0.0` when empty).
    pub palette_bits: f64,
    /// Re-encoded host graph cost `L(circuit | palette)` in bits.
    pub circuit_given_palette_bits: f64,
    /// Total compressed cost `L_after = palette_bits + circuit_given_palette_bits`.
    pub l_after_bits: f64,
    /// Exact net whole-graph savings `B = L_before - L_after` (positive => strictly shorter).
    pub net_savings_bits: f64,
}

fn ticks_per_hop_extra_edge_bits(edges: &[Edge], wire_delay: WireDelayMode) -> f64 {
    if wire_delay != WireDelayMode::TicksPerHop {
        return 0.0;
    }
    edges
        .iter()
        .map(|e| {
            if e.hops > 1 {
                elias_gamma_bits(usize::from(e.hops - 1))
            } else {
                0.0
            }
        })
        .sum()
}

/// Validates a single [`MacroDef`] against `host_width` and `host_wire_delay`.
pub fn validate_macro_def(
    macro_id: usize,
    def: &MacroDef,
    host_width: Width,
    host_wire_delay: WireDelayMode,
) -> Result<(), PaletteMdlError> {
    if def.output_arity == 0 || def.body.node_count() == 0 {
        return Err(PaletteMdlError::EmptyMacroDefinition { macro_id });
    }
    if def.body.is_heterogeneous()
        || def.body.width() != host_width
        || def.wire_delay != host_wire_delay
        || def.body.wire_delay() != def.wire_delay
    {
        return Err(PaletteMdlError::MacroModeMismatch { macro_id });
    }
    if def.body.num_inputs() != def.input_arity || def.body.num_outputs() != def.output_arity {
        return Err(PaletteMdlError::MacroArityMismatch {
            macro_id,
            expected_in: def.input_arity,
            expected_out: def.output_arity,
            actual_in: def.body.num_inputs(),
            actual_out: def.body.num_outputs(),
        });
    }
    def.body
        .compile()
        .map_err(|error| PaletteMdlError::InvalidMacroBody { macro_id, error })?;

    for edge in def.body.edges() {
        if matches!(edge.src, SignalSource::BoundaryIn(_))
            && matches!(edge.dst, SignalSink::BoundaryOut(_))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id,
                reason: "direct BoundaryIn -> BoundaryOut passthrough forbidden in macro body"
                    .to_owned(),
            });
        }
    }
    for in_port in 0..def.input_arity {
        if !def
            .body
            .edges()
            .iter()
            .any(|e| e.src == SignalSource::BoundaryIn(in_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id,
                reason: format!("declared input port {in_port} is unused inside macro body"),
            });
        }
    }
    for out_port in 0..def.output_arity {
        if !def
            .body
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(out_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id,
                reason: format!("declared output port {out_port} is undriven inside macro body"),
            });
        }
    }
    Ok(())
}

/// Computes the uniquely-decodable description length `L(palette)` in bits (`0.0` when `palette` is empty).
#[must_use]
pub fn palette_description_bits(palette: &[MacroDef], split_code_tax: bool) -> f64 {
    if palette.is_empty() {
        return 0.0;
    }
    let mut bits = elias_gamma_bits(palette.len());
    for def in palette {
        // Typed interface header: input_arity, output_arity, 1-bit WireDelayMode tag.
        bits += elias_gamma_bits(usize::from(def.input_arity));
        bits += elias_gamma_bits(usize::from(def.output_arity));
        bits += 1.0;
        bits += circuit_code_bits_with_tax(&def.body, 0, split_code_tax);
        bits += ticks_per_hop_extra_edge_bits(def.body.edges(), def.wire_delay);
    }
    bits
}

const fn default_reuse_depth() -> usize {
    1
}

const fn default_split_code_tax() -> bool {
    true
}

/// Hierarchical body of a Level-2+ macro referencing primitives and lower-level macros (`callee_id < caller_id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HierarchicalMacroBody {
    pub nodes: Vec<MacroNode>,
    pub edges: Vec<Edge>,
}

/// Palette entry combining a flat Level-0 canonical [`MacroDef`] with optional hierarchical definition.
///
/// Deserializes transparently (`#[serde(default)]`) from existing Level-1 JSON receipts containing
/// plain [`MacroDef`] fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteEntry {
    #[serde(flatten)]
    pub def: MacroDef,
    #[serde(default)]
    pub hierarchical_body: Option<HierarchicalMacroBody>,
    #[serde(default = "default_reuse_depth")]
    pub reuse_depth: usize,
}

impl PaletteEntry {
    /// Wraps a flat Level-1 [`MacroDef`] (`reuse_depth = 1`).
    #[must_use]
    pub fn level1(def: MacroDef) -> Self {
        Self {
            def,
            hierarchical_body: None,
            reuse_depth: 1,
        }
    }
}

/// Ordered acyclic hierarchical macro palette (`callee_id < caller_id`, Charter §4.4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    #[serde(default)]
    pub entries: Vec<PaletteEntry>,
}

impl From<Vec<MacroDef>> for Palette {
    fn from(defs: Vec<MacroDef>) -> Self {
        Self::from_level1_defs(&defs)
    }
}

impl From<&[MacroDef]> for Palette {
    fn from(defs: &[MacroDef]) -> Self {
        Self::from_level1_defs(defs)
    }
}

impl Palette {
    /// Creates an empty hierarchical palette.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a flat Level-1 [`Palette`] from a slice of [`MacroDef`] entries.
    #[must_use]
    pub fn from_level1_defs(defs: &[MacroDef]) -> Self {
        Self {
            entries: defs.iter().cloned().map(PaletteEntry::level1).collect(),
        }
    }

    /// Number of macro definitions in this palette.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether this palette contains no macro definitions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Extracts flat Level-0 [`MacroDef`] views of every entry.
    #[must_use]
    pub fn level0_defs(&self) -> Vec<MacroDef> {
        self.entries.iter().map(|e| e.def.clone()).collect()
    }

    /// Appends a validated flat Level-1 macro definition and returns its assigned `macro_id`.
    pub fn push_level1(&mut self, def: MacroDef) -> Result<usize, PaletteMdlError> {
        let id = self.entries.len();
        validate_macro_def(id, &def, def.body.width(), def.wire_delay)?;
        self.entries.push(PaletteEntry::level1(def));
        Ok(id)
    }

    /// Appends a hierarchical macro body referencing only `callee_id < new_macro_id`, computes
    /// its `reuse_depth = 1 + max(callee.reuse_depth)` (or `1` if primitive-only), expands it
    /// to a §2.5-valid Level-0 [`Circuit`], and returns its assigned `macro_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_hierarchical(
        &mut self,
        name: impl Into<String>,
        width: Width,
        input_arity: u16,
        output_arity: u16,
        wire_delay: WireDelayMode,
        nodes: Vec<MacroNode>,
        edges: Vec<Edge>,
    ) -> Result<usize, PaletteMdlError> {
        let caller_id = self.entries.len();
        let hb = HierarchicalMacroBody { nodes, edges };
        let has_call = hb
            .nodes
            .iter()
            .any(|mn| matches!(mn, MacroNode::Call { .. }));
        let mut max_callee_depth = 0usize;
        for &mn in &hb.nodes {
            if let MacroNode::Call { macro_id: callee } = mn {
                if callee >= caller_id {
                    return Err(PaletteMdlError::CyclicMacroDependency {
                        caller_id,
                        callee_id: callee,
                    });
                }
                let callee_entry = &self.entries[callee];
                if callee_entry.def.body.width() != width
                    || callee_entry.def.wire_delay != wire_delay
                {
                    return Err(PaletteMdlError::MacroModeMismatch { macro_id: callee });
                }
                let callee_depth = self.reuse_depth(callee)?;
                max_callee_depth = max_callee_depth.max(callee_depth);
            }
        }
        let reuse_depth = if has_call { 1 + max_callee_depth } else { 1 };
        let mut visiting = vec![false; caller_id + 1];
        let expanded_body = expand_hierarchical_body_to_level0(
            caller_id,
            width,
            input_arity,
            output_arity,
            wire_delay,
            &hb,
            &mut |callee_id| self.expand_macro_to_level0_inner(callee_id, &mut visiting),
            &|callee_id| {
                self.entries
                    .get(callee_id)
                    .map(|e| (e.def.input_arity, e.def.output_arity))
                    .ok_or(PaletteMdlError::InvalidMacroId {
                        node: NodeId(0),
                        macro_id: callee_id,
                        palette_len: self.entries.len(),
                    })
            },
        )?;
        let def = MacroDef {
            name: name.into(),
            input_arity,
            output_arity,
            wire_delay,
            body: expanded_body,
        };
        validate_macro_def(caller_id, &def, width, wire_delay)?;
        self.entries.push(PaletteEntry {
            def,
            hierarchical_body: has_call.then_some(hb),
            reuse_depth,
        });
        Ok(caller_id)
    }

    /// Computes `reuse_depth` for `macro_id`: `1` for flat Level-0 macros, `1 + max(callee.reuse_depth)`
    /// for hierarchical macros (rejecting any cycle or `callee_id >= caller_id`).
    pub fn reuse_depth(&self, macro_id: usize) -> Result<usize, PaletteMdlError> {
        let mut visiting = vec![false; self.entries.len()];
        self.reuse_depth_inner(macro_id, &mut visiting)
    }

    fn reuse_depth_inner(
        &self,
        macro_id: usize,
        visiting: &mut [bool],
    ) -> Result<usize, PaletteMdlError> {
        let Some(entry) = self.entries.get(macro_id) else {
            return Err(PaletteMdlError::InvalidMacroId {
                node: NodeId(0),
                macro_id,
                palette_len: self.entries.len(),
            });
        };
        let Some(ref hb) = entry.hierarchical_body else {
            return Ok(1);
        };
        if visiting[macro_id] {
            return Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: macro_id,
                callee_id: macro_id,
            });
        }
        visiting[macro_id] = true;
        let mut max_sub = 0usize;
        let mut has_call = false;
        for &mn in &hb.nodes {
            if let MacroNode::Call { macro_id: callee } = mn {
                has_call = true;
                if callee >= macro_id {
                    visiting[macro_id] = false;
                    return Err(PaletteMdlError::CyclicMacroDependency {
                        caller_id: macro_id,
                        callee_id: callee,
                    });
                }
                let d = self.reuse_depth_inner(callee, visiting)?;
                max_sub = max_sub.max(d);
            }
        }
        visiting[macro_id] = false;
        Ok(if has_call { 1 + max_sub } else { 1 })
    }

    /// Maximum `reuse_depth` across all palette entries (`0` if empty).
    pub fn max_reuse_depth(&self) -> Result<usize, PaletteMdlError> {
        let mut max_d = 0usize;
        for id in 0..self.entries.len() {
            max_d = max_d.max(self.reuse_depth(id)?);
        }
        Ok(max_d)
    }

    /// Validates strict DAG acyclicity (`callee_id < caller_id`), mode/arity compatibility, and
    /// §2.5 Level-0 expandability for every entry in this palette.
    pub fn validate_acyclic(&self) -> Result<(), PaletteMdlError> {
        for caller_id in 0..self.entries.len() {
            let _ = self.reuse_depth(caller_id)?;
            let expanded = self.expand_macro_to_level0(caller_id)?;
            let def = &self.entries[caller_id].def;
            if expanded.width() != def.body.width()
                || expanded.wire_delay() != def.wire_delay
                || expanded.num_inputs() != def.input_arity
                || expanded.num_outputs() != def.output_arity
            {
                return Err(PaletteMdlError::InvalidHierarchicalCall {
                    caller_id,
                    reason: "expanded Level-0 body arity or mode disagrees with macro header"
                        .to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Recursively expands `macro_id` into a flat §2.5-valid Level-0 [`Circuit`] with completely
    /// disjoint private internal nodes/registers per call site (rejecting any cycle or `callee_id >= caller_id`).
    pub fn expand_macro_to_level0(&self, macro_id: usize) -> Result<Circuit, PaletteMdlError> {
        let mut visiting = vec![false; self.entries.len()];
        self.expand_macro_to_level0_inner(macro_id, &mut visiting)
    }

    fn expand_macro_to_level0_inner(
        &self,
        macro_id: usize,
        visiting: &mut [bool],
    ) -> Result<Circuit, PaletteMdlError> {
        let Some(entry) = self.entries.get(macro_id) else {
            return Err(PaletteMdlError::InvalidMacroId {
                node: NodeId(0),
                macro_id,
                palette_len: self.entries.len(),
            });
        };
        if visiting[macro_id] {
            return Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: macro_id,
                callee_id: macro_id,
            });
        }
        let def = &entry.def;
        let Some(ref hb) = entry.hierarchical_body else {
            validate_macro_def(macro_id, def, def.body.width(), def.wire_delay)?;
            return Ok(def.body.clone());
        };
        if def.output_arity == 0 || hb.nodes.is_empty() {
            return Err(PaletteMdlError::EmptyMacroDefinition { macro_id });
        }
        if def.wire_delay != def.body.wire_delay()
            || def.input_arity != def.body.num_inputs()
            || def.output_arity != def.body.num_outputs()
        {
            return Err(PaletteMdlError::MacroModeMismatch { macro_id });
        }

        visiting[macro_id] = true;
        let res = expand_hierarchical_body_to_level0(
            macro_id,
            def.body.width(),
            def.input_arity,
            def.output_arity,
            def.wire_delay,
            hb,
            &mut |callee| {
                if callee >= macro_id {
                    return Err(PaletteMdlError::CyclicMacroDependency {
                        caller_id: macro_id,
                        callee_id: callee,
                    });
                }
                let callee_entry =
                    self.entries
                        .get(callee)
                        .ok_or(PaletteMdlError::InvalidMacroId {
                            node: NodeId(0),
                            macro_id: callee,
                            palette_len: self.entries.len(),
                        })?;
                if callee_entry.def.body.width() != def.body.width()
                    || callee_entry.def.wire_delay != def.wire_delay
                {
                    return Err(PaletteMdlError::MacroModeMismatch { macro_id: callee });
                }
                self.expand_macro_to_level0_inner(callee, visiting)
            },
            &|callee| {
                self.entries
                    .get(callee)
                    .map(|e| (e.def.input_arity, e.def.output_arity))
                    .ok_or(PaletteMdlError::InvalidMacroId {
                        node: NodeId(0),
                        macro_id: callee,
                        palette_len: self.entries.len(),
                    })
            },
        );
        visiting[macro_id] = false;
        res
    }

    /// Computes uniquely-decodable hierarchical `L(palette)` bits, guaranteeing **exact `0.0`-bit
    /// difference** against [`palette_description_bits`] on empty and Level-1 palettes.
    pub fn description_bits(&self, split_code_tax: bool) -> Result<f64, PaletteMdlError> {
        if self.entries.is_empty() {
            return Ok(0.0);
        }
        let has_hierarchical = self.entries.iter().any(|e| {
            e.hierarchical_body.as_ref().is_some_and(|hb| {
                hb.nodes
                    .iter()
                    .any(|mn| matches!(mn, MacroNode::Call { .. }))
            })
        });
        if !has_hierarchical {
            for (idx, entry) in self.entries.iter().enumerate() {
                validate_macro_def(
                    idx,
                    &entry.def,
                    entry.def.body.width(),
                    entry.def.wire_delay,
                )?;
            }
            let defs = self.level0_defs();
            return Ok(palette_description_bits(&defs, split_code_tax));
        }

        self.validate_acyclic()?;
        let mut bits = elias_gamma_bits(self.entries.len());
        for (caller_id, entry) in self.entries.iter().enumerate() {
            bits += elias_gamma_bits(usize::from(entry.def.input_arity));
            bits += elias_gamma_bits(usize::from(entry.def.output_arity));
            bits += 1.0;
            if caller_id > 0 {
                // 1-bit prefix distinguishing flat Level-0 definition vs hierarchical MacroNode DAG.
                bits += 1.0;
            }
            match &entry.hierarchical_body {
                Some(hb)
                    if hb
                        .nodes
                        .iter()
                        .any(|mn| matches!(mn, MacroNode::Call { .. })) =>
                {
                    bits += hierarchical_body_code_bits(
                        hb,
                        &self.entries[..caller_id],
                        entry.def.body.width(),
                        entry.def.wire_delay,
                        split_code_tax,
                    )?;
                }
                _ => {
                    bits += circuit_code_bits_with_tax(&entry.def.body, 0, split_code_tax);
                    bits +=
                        ticks_per_hop_extra_edge_bits(entry.def.body.edges(), entry.def.wire_delay);
                }
            }
        }
        Ok(bits)
    }
}

mod epistemic;
mod external;
mod palette;
pub mod trunc_lift;

pub use epistemic::*;
pub use external::{ComparableExternalMdlBreakdown, ExternalStreamMdlScorer};
use external::{circuit_code_components_with_tax, port_width_tags_bits};
pub use palette::*;
use palette::{expand_hierarchical_body_to_level0, hierarchical_body_code_bits};
pub use trunc_lift::*;

#[cfg(test)]
#[path = "../mdl_tests.rs"]
mod mdl_existing_tests;
#[cfg(test)]
mod tests;
