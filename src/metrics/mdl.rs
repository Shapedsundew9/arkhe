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
    let n = circuit.node_count();
    let m = circuit.edges().len();
    if n == 0 && m == 0 {
        return 0.0;
    }
    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);

    let palette_card = (Primitive::PALETTE_SIZE + extra_palette_entries) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(circuit.width().bits());

    let mut node_bits = 0.0;
    for &prim in circuit.nodes() {
        if !split_code_tax && prim == Primitive::Split {
            continue;
        }
        node_bits += base_node_bits;
        if let Primitive::Delay { init } = prim {
            node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
        }
    }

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

    let mut wiring_bits = 0.0;
    for edge in circuit.edges() {
        let is_split_port1 = !split_code_tax
            && matches!(edge.src, SignalSource::NodeOut { node, port: 1 } if circuit.nodes()[node.index()] == Primitive::Split);
        if !is_split_port1 {
            wiring_bits += bit_per_wire;
        }
    }

    header_bits + node_bits + wiring_bits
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

    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let palette_card = (Primitive::PALETTE_SIZE + extra_palette_entries) as f64;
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
        let mut unowned_bits = header_bits;
        for _ in circuit.edges() {
            unowned_bits += bit_per_wire;
        }
        return CircuitDescriptionAllocation {
            node_debts: Vec::new(),
            unowned_bits,
        };
    }

    let header_share = header_bits / (n as f64);
    let mut debts = Vec::with_capacity(n);
    for prim in circuit.nodes() {
        let mut node_debt = header_share;
        if split_code_tax || *prim != Primitive::Split {
            node_debt += base_node_bits;
        }
        if let Primitive::Delay { init } = *prim {
            node_debt += if init == 0 { 1.0 } else { 1.0 + k_bits };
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

/// Execution phase on one tick for epistemic MDL accounting (Charter DR #40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EpistemicTickPhase {
    /// Supervised wake phase: boundary outputs and comparators score against external ground truth.
    Wake,
    /// Unsupervised sleep/loopback phase: boundary rewards are zero; comparators score internal
    /// agreement against each target port's frozen wake null model.
    Sleep,
}

/// Per-comparator prediction traces used to evaluate [`epistemic_null_calibrated_mdl_delta`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpistemicComparatorTrace<'a> {
    /// Target boundary output port $p$ supplying the calibrated wake null model $P_{\text{null}}^{(p)}$.
    pub target_port: usize,
    /// Tick index when this comparator became active (`0` if present from tick 0).
    pub registered_at_tick: usize,
    /// Source-channel bitmask of the primary derivation (`sub_node.in(0)`).
    pub primary_channel_mask: u64,
    /// Source-channel bitmask of the alternative derivation (`sub_node.in(1)`).
    pub alt_channel_mask: u64,
    /// Primary derivation outputs (`sub_node.in(0)`) at each tick `0..T`.
    pub primary_predictions: &'a [u64],
    /// Alternative derivation outputs (`sub_node.in(1)`) at each tick `0..T`.
    pub alt_predictions: &'a [u64],
}

/// Source-channel independence weight $\iota(a, b) = \frac{1}{|C_a \cap C_b| + 1}$
/// applied to positive internal agreement in sleep (Charter §1.3 & §3.1.4, DR #40).
#[must_use]
pub fn channel_independence_weight(primary_channel_mask: u64, alt_channel_mask: u64) -> f64 {
    let shared_channels = (primary_channel_mask & alt_channel_mask).count_ones();
    1.0 / (f64::from(shared_channels) + 1.0)
}

fn frozen_sleep_scorer(width: Width, frozen_null: &NullModel) -> PointForecastScorer {
    let mut scorer = PointForecastScorer::new(width, frozen_null.kind());
    *scorer.null_model_mut() = frozen_null.clone();
    scorer
}

/// Scores one Sleep tick using a frozen wake null model without mutating `frozen_null`.
fn score_sleep_step_frozen(
    sleep_scorer: &mut PointForecastScorer,
    width: Width,
    alt_val: u64,
    primary_val: u64,
    iota: f64,
) -> f64 {
    let frozen_null = sleep_scorer.null_model().clone();
    let raw_reward = sleep_scorer.observe(alt_val, primary_val);
    *sleep_scorer.null_model_mut() = frozen_null;
    if width.normalize(alt_val) == width.normalize(primary_val) {
        raw_reward * iota
    } else {
        raw_reward
    }
}

/// Computes epistemic null-calibrated MDL delta $\Delta L_{\text{null}}^{\text{epistemic}}(T)$
/// with default `split_code_tax = true` (Charter §3.4, DR #40).
///
/// With `juvenile_ticks = 0` and `ReserveCap::Uncapped`, $-\Delta L_{\text{null}}^{\text{epistemic}}(T)$
/// equals total live metabolic reserve change $\Delta E(T) = F_{\text{boundary}}(T) + F_{\text{comparators}}(T) - L(C)$
/// across both Wake and Sleep segments. Reduces bit-identically to [`null_calibrated_mdl_delta`]
/// when `comparators` is empty, `num_outputs == 1`, and every tick is [`EpistemicTickPhase::Wake`].
#[expect(
    clippy::too_many_arguments,
    reason = "Matches epistemic MDL specification inputs directly"
)]
pub fn epistemic_null_calibrated_mdl_delta(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    port_facts: &[&[u64]],
    port_predictions: &[&[u64]],
    phases: &[EpistemicTickPhase],
    comparators: &[EpistemicComparatorTrace<'_>],
    null_model_kind: NullModelKind,
) -> Result<f64, NullCalibratedMdlError> {
    epistemic_null_calibrated_mdl_delta_with_tax(
        circuit,
        palette_bits,
        extra_palette_entries,
        port_facts,
        port_predictions,
        phases,
        comparators,
        null_model_kind,
        true,
    )
}

/// Variant of [`epistemic_null_calibrated_mdl_delta`] with configurable `split_code_tax`.
#[expect(
    clippy::too_many_arguments,
    reason = "Explicit specification of trace inputs preserves exact bit equivalence with null_calibrated_mdl_delta"
)]
pub fn epistemic_null_calibrated_mdl_delta_with_tax(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    port_facts: &[&[u64]],
    port_predictions: &[&[u64]],
    phases: &[EpistemicTickPhase],
    comparators: &[EpistemicComparatorTrace<'_>],
    null_model_kind: NullModelKind,
    split_code_tax: bool,
) -> Result<f64, NullCalibratedMdlError> {
    let num_outputs = usize::from(circuit.num_outputs());
    if port_facts.len() != num_outputs {
        return Err(NullCalibratedMdlError::PortCountMismatch {
            expected: num_outputs,
            actual: port_facts.len(),
        });
    }
    if port_predictions.len() != num_outputs {
        return Err(NullCalibratedMdlError::PortCountMismatch {
            expected: num_outputs,
            actual: port_predictions.len(),
        });
    }

    let total_ticks = phases.len();
    for (facts, predictions) in port_facts.iter().zip(port_predictions) {
        if facts.len() != predictions.len() {
            return Err(NullCalibratedMdlError::LengthMismatch {
                facts: facts.len(),
                predictions: predictions.len(),
            });
        }
        if facts.len() != total_ticks {
            return Err(NullCalibratedMdlError::PhaseLengthMismatch {
                phases: total_ticks,
                ticks: facts.len(),
            });
        }
    }
    for (idx, comp) in comparators.iter().enumerate() {
        if comp.target_port >= num_outputs {
            return Err(NullCalibratedMdlError::ComparatorTargetOutOfRange {
                target_port: comp.target_port,
                num_outputs,
            });
        }
        if comp.primary_predictions.len() != total_ticks {
            return Err(NullCalibratedMdlError::ComparatorTraceLengthMismatch {
                comparator: idx,
                expected: total_ticks,
                actual: comp.primary_predictions.len(),
            });
        }
        if comp.alt_predictions.len() != total_ticks {
            return Err(NullCalibratedMdlError::ComparatorTraceLengthMismatch {
                comparator: idx,
                expected: total_ticks,
                actual: comp.alt_predictions.len(),
            });
        }
    }

    let width = circuit.width();
    let mut port_scorers: Vec<PointForecastScorer> = (0..num_outputs)
        .map(|_| PointForecastScorer::new(width, null_model_kind))
        .collect();
    let mut comp_wake_scorers: Vec<Option<PointForecastScorer>> = vec![None; comparators.len()];
    let mut comp_sleep_scorers: Vec<Option<PointForecastScorer>> = vec![None; comparators.len()];

    let mut net_reward = 0.0;
    let mut prev_phase: Option<EpistemicTickPhase> = None;

    for (tick, &phase) in phases.iter().enumerate() {
        let entering_sleep =
            phase == EpistemicTickPhase::Sleep && prev_phase != Some(EpistemicTickPhase::Sleep);
        let entering_wake =
            phase == EpistemicTickPhase::Wake && prev_phase == Some(EpistemicTickPhase::Sleep);

        if entering_wake {
            comp_sleep_scorers.fill(None);
        }
        if entering_sleep {
            for ((comp, wake_slot), sleep_slot) in comparators
                .iter()
                .zip(comp_wake_scorers.iter())
                .zip(comp_sleep_scorers.iter_mut())
            {
                if wake_slot.is_some() {
                    let frozen_null = port_scorers[comp.target_port].null_model();
                    *sleep_slot = Some(frozen_sleep_scorer(width, frozen_null));
                }
            }
        }

        for ((comp, wake_slot), sleep_slot) in comparators
            .iter()
            .zip(comp_wake_scorers.iter_mut())
            .zip(comp_sleep_scorers.iter_mut())
        {
            if comp.registered_at_tick == tick && wake_slot.is_none() {
                let frozen_null = port_scorers[comp.target_port].null_model();
                *wake_slot = Some(frozen_sleep_scorer(width, frozen_null));
                if phase == EpistemicTickPhase::Sleep {
                    *sleep_slot = Some(frozen_sleep_scorer(width, frozen_null));
                }
            }
        }

        match phase {
            EpistemicTickPhase::Wake => {
                let mut tick_reward = 0.0;
                for (port, scorer) in port_scorers.iter_mut().enumerate() {
                    tick_reward +=
                        scorer.observe(port_predictions[port][tick], port_facts[port][tick]);
                }
                for (comp, wake_slot) in comparators.iter().zip(comp_wake_scorers.iter_mut()) {
                    if let Some(scorer) = wake_slot.as_mut() {
                        tick_reward += scorer.observe(
                            comp.alt_predictions[tick],
                            port_facts[comp.target_port][tick],
                        );
                    }
                }
                net_reward += tick_reward;
            }
            EpistemicTickPhase::Sleep => {
                let mut tick_reward = 0.0;
                for (comp, sleep_slot) in comparators.iter().zip(comp_sleep_scorers.iter_mut()) {
                    if let Some(sleep_scorer) = sleep_slot.as_mut() {
                        let iota = channel_independence_weight(
                            comp.primary_channel_mask,
                            comp.alt_channel_mask,
                        );
                        tick_reward += score_sleep_step_frozen(
                            sleep_scorer,
                            width,
                            comp.alt_predictions[tick],
                            comp.primary_predictions[tick],
                            iota,
                        );
                    }
                }
                net_reward += tick_reward;
            }
        }

        prev_phase = Some(phase);
    }

    Ok(
        palette_bits + circuit_code_bits_with_tax(circuit, extra_palette_entries, split_code_tax)
            - net_reward,
    )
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
    if def.body.width() != host_width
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

fn hierarchical_body_code_bits(
    hb: &HierarchicalMacroBody,
    lower_entries: &[PaletteEntry],
    width: Width,
    wire_delay: WireDelayMode,
    split_code_tax: bool,
) -> Result<f64, PaletteMdlError> {
    let n = hb.nodes.len();
    let m = hb.edges.len();
    if n == 0 && m == 0 {
        return Ok(0.0);
    }
    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let palette_card = (Primitive::PALETTE_SIZE + lower_entries.len()) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(width.bits());

    let mut node_bits = 0.0;
    let mut src_ports = 0usize;
    let mut dst_ports = 0usize;
    for edge in &hb.edges {
        if let SignalSource::BoundaryIn(p) = edge.src {
            src_ports = src_ports.max(usize::from(p) + 1);
        }
        if let SignalSink::BoundaryOut(p) = edge.dst {
            dst_ports = dst_ports.max(usize::from(p) + 1);
        }
    }

    for &mn in &hb.nodes {
        match mn {
            MacroNode::Primitive(prim) => {
                src_ports += usize::from(prim.output_arity());
                dst_ports += usize::from(prim.input_arity());
                if !split_code_tax && prim == Primitive::Split {
                    continue;
                }
                node_bits += base_node_bits;
                if let Primitive::Delay { init } = prim {
                    node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
                }
            }
            MacroNode::Call { macro_id } => {
                let callee =
                    lower_entries
                        .get(macro_id)
                        .ok_or(PaletteMdlError::InvalidMacroId {
                            node: NodeId(0),
                            macro_id,
                            palette_len: lower_entries.len(),
                        })?;
                src_ports += usize::from(callee.def.output_arity);
                dst_ports += usize::from(callee.def.input_arity);
                node_bits += base_node_bits;
            }
        }
    }

    let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
    let bit_per_wire = pairs.log2();
    let mut wiring_bits = 0.0;
    for edge in &hb.edges {
        let is_split_port1 = !split_code_tax
            && matches!(
                edge.src,
                SignalSource::NodeOut { node, port: 1 }
                    if hb.nodes.get(node.index()) == Some(&MacroNode::Primitive(Primitive::Split))
            );
        if !is_split_port1 {
            wiring_bits += bit_per_wire;
        }
    }
    wiring_bits += ticks_per_hop_extra_edge_bits(&hb.edges, wire_delay);
    Ok(header_bits + node_bits + wiring_bits)
}

#[allow(clippy::too_many_arguments)]
fn expand_hierarchical_body_to_level0(
    caller_id: usize,
    width: Width,
    input_arity: u16,
    output_arity: u16,
    wire_delay: WireDelayMode,
    hb: &HierarchicalMacroBody,
    expand_callee: &mut dyn FnMut(usize) -> Result<Circuit, PaletteMdlError>,
    callee_arities: &dyn Fn(usize) -> Result<(u16, u16), PaletteMdlError>,
) -> Result<Circuit, PaletteMdlError> {
    let mut expanded = Circuit::new(width, input_arity, output_arity, wire_delay);
    enum ExpandedSlot {
        Prim(NodeId),
        Call {
            in_sinks: Vec<(SignalSink, u16)>,
            out_srcs: Vec<(SignalSource, u16)>,
        },
    }

    let mut slot_map = Vec::with_capacity(hb.nodes.len());
    for &mn in &hb.nodes {
        match mn {
            MacroNode::Primitive(p) => {
                let id = expanded.add_node(p);
                slot_map.push(ExpandedSlot::Prim(id));
            }
            MacroNode::Call { macro_id: callee } => {
                let (c_in, c_out) = callee_arities(callee)?;
                let c_body = expand_callee(callee)?;
                let mut b_map = Vec::with_capacity(c_body.node_count());
                for &bp in c_body.nodes() {
                    b_map.push(expanded.add_node(bp));
                }
                let mut in_sinks: Vec<Option<(SignalSink, u16)>> = vec![None; usize::from(c_in)];
                let mut out_srcs: Vec<Option<(SignalSource, u16)>> = vec![None; usize::from(c_out)];
                for edge in c_body.edges() {
                    match (edge.src, edge.dst) {
                        (
                            SignalSource::NodeOut { node: s, port: sp },
                            SignalSink::NodeIn { node: d, port: dp },
                        ) => {
                            expanded.connect_hops(
                                SignalSource::NodeOut {
                                    node: b_map[s.index()],
                                    port: sp,
                                },
                                SignalSink::NodeIn {
                                    node: b_map[d.index()],
                                    port: dp,
                                },
                                edge.hops,
                            );
                        }
                        (
                            SignalSource::BoundaryIn(in_p),
                            SignalSink::NodeIn { node: d, port: dp },
                        ) => {
                            in_sinks[usize::from(in_p)] = Some((
                                SignalSink::NodeIn {
                                    node: b_map[d.index()],
                                    port: dp,
                                },
                                edge.hops,
                            ));
                        }
                        (
                            SignalSource::NodeOut { node: s, port: sp },
                            SignalSink::BoundaryOut(out_p),
                        ) => {
                            out_srcs[usize::from(out_p)] = Some((
                                SignalSource::NodeOut {
                                    node: b_map[s.index()],
                                    port: sp,
                                },
                                edge.hops,
                            ));
                        }
                        (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                            return Err(PaletteMdlError::InvalidMacroBoundary {
                                macro_id: callee,
                                reason: "passthrough forbidden".to_owned(),
                            });
                        }
                    }
                }
                let resolved_in = in_sinks
                    .into_iter()
                    .enumerate()
                    .map(|(p, opt)| {
                        opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                            macro_id: callee,
                            reason: format!("missing internal sink for input port {p}"),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let resolved_out = out_srcs
                    .into_iter()
                    .enumerate()
                    .map(|(p, opt)| {
                        opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                            macro_id: callee,
                            reason: format!("missing internal source for output port {p}"),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                slot_map.push(ExpandedSlot::Call {
                    in_sinks: resolved_in,
                    out_srcs: resolved_out,
                });
            }
        }
    }

    for edge in &hb.edges {
        if matches!(edge.src, SignalSource::BoundaryIn(_))
            && matches!(edge.dst, SignalSink::BoundaryOut(_))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: "direct BoundaryIn -> BoundaryOut passthrough forbidden in macro body"
                    .to_owned(),
            });
        }
        let (mapped_src, src_extra_hops) = match edge.src {
            SignalSource::BoundaryIn(c) => (SignalSource::BoundaryIn(c), 0u16),
            SignalSource::NodeOut { node, port } => {
                let Some(entry) = slot_map.get(node.index()) else {
                    return Err(PaletteMdlError::InvalidHierarchicalCall {
                        caller_id,
                        reason: format!("edge source node {} out of bounds", node.0),
                    });
                };
                match entry {
                    ExpandedSlot::Prim(nid) => (SignalSource::NodeOut { node: *nid, port }, 0u16),
                    ExpandedSlot::Call { out_srcs, .. } => {
                        let Some(&(s, h)) = out_srcs.get(usize::from(port)) else {
                            return Err(PaletteMdlError::InvalidHierarchicalCall {
                                caller_id,
                                reason: format!(
                                    "call node {} output port {port} out of bounds",
                                    node.0
                                ),
                            });
                        };
                        (s, h)
                    }
                }
            }
        };
        let (mapped_dst, dst_extra_hops) = match edge.dst {
            SignalSink::BoundaryOut(c) => (SignalSink::BoundaryOut(c), 0u16),
            SignalSink::NodeIn { node, port } => {
                let Some(entry) = slot_map.get(node.index()) else {
                    return Err(PaletteMdlError::InvalidHierarchicalCall {
                        caller_id,
                        reason: format!("edge sink node {} out of bounds", node.0),
                    });
                };
                match entry {
                    ExpandedSlot::Prim(nid) => (SignalSink::NodeIn { node: *nid, port }, 0u16),
                    ExpandedSlot::Call { in_sinks, .. } => {
                        let Some(&(d, h)) = in_sinks.get(usize::from(port)) else {
                            return Err(PaletteMdlError::InvalidHierarchicalCall {
                                caller_id,
                                reason: format!(
                                    "call node {} input port {port} out of bounds",
                                    node.0
                                ),
                            });
                        };
                        (d, h)
                    }
                }
            }
        };
        let total_hops = match wire_delay {
            WireDelayMode::Combinational => 0,
            WireDelayMode::TicksPerHop => edge
                .hops
                .saturating_add(src_extra_hops.saturating_sub(1))
                .saturating_add(dst_extra_hops.saturating_sub(1))
                .max(1),
        };
        expanded.connect_hops(mapped_src, mapped_dst, total_hops);
    }

    expanded
        .compile()
        .map_err(|error| PaletteMdlError::InvalidMacroBody {
            macro_id: caller_id,
            error,
        })?;
    for in_port in 0..input_arity {
        if !expanded
            .edges()
            .iter()
            .any(|e| e.src == SignalSource::BoundaryIn(in_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: format!("declared input port {in_port} is unused inside macro body"),
            });
        }
    }
    for out_port in 0..output_arity {
        if !expanded
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(out_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: format!("declared output port {out_port} is undriven inside macro body"),
            });
        }
    }
    Ok(expanded)
}

/// Persistent verified axiom entry stored in [`AxiomLibrary`] across transient circuit sprouts/prunes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxiomEntry {
    #[serde(flatten)]
    pub def: MacroDef,
    #[serde(default)]
    pub hierarchical_body: Option<HierarchicalMacroBody>,
    #[serde(default = "default_reuse_depth")]
    pub reuse_depth: usize,
    #[serde(default)]
    pub expanded_node_count: usize,
    #[serde(default)]
    pub source_family: Option<String>,
    #[serde(default)]
    pub last_active_tick: u64,
    #[serde(default)]
    pub idle_since_tick: Option<u64>,
    #[serde(default)]
    pub active_call_count: usize,
}

impl AxiomEntry {
    /// Creates a new Level-1 verified [`AxiomEntry`] at `current_tick`.
    #[must_use]
    pub fn from_level1(def: MacroDef, source_family: Option<String>, current_tick: u64) -> Self {
        let expanded_node_count = def.body.node_count();
        Self {
            def,
            hierarchical_body: None,
            reuse_depth: 1,
            expanded_node_count,
            source_family,
            last_active_tick: current_tick,
            idle_since_tick: Some(current_tick),
            active_call_count: 0,
        }
    }
}

/// Persistent verified macro library decoupled from transient circuit edits (M4c §4.4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxiomLibrary {
    #[serde(default)]
    pub entries: Vec<AxiomEntry>,
    #[serde(default = "default_split_code_tax")]
    pub split_code_tax: bool,
}

impl AxiomLibrary {
    /// Creates an empty [`AxiomLibrary`] configured with `split_code_tax`.
    #[must_use]
    pub fn new(split_code_tax: bool) -> Self {
        Self {
            entries: Vec::new(),
            split_code_tax,
        }
    }

    /// Number of stored verified macros.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the library currently contains zero axioms.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Projects this library into an acyclic [`Palette`] for MDL pricing and Level-0 expansion.
    #[must_use]
    pub fn to_palette(&self) -> Palette {
        Palette {
            entries: self
                .entries
                .iter()
                .map(|e| PaletteEntry {
                    def: e.def.clone(),
                    hierarchical_body: e.hierarchical_body.clone(),
                    reuse_depth: e.reuse_depth,
                })
                .collect(),
        }
    }

    /// Flat Level-0 [`MacroDef`] slice corresponding 1:1 to `0..self.len()`.
    #[must_use]
    pub fn level0_palette_defs(&self) -> Vec<MacroDef> {
        self.entries.iter().map(|e| e.def.clone()).collect()
    }

    /// Maximum `reuse_depth` across stored entries (`0` when empty).
    #[must_use]
    pub fn max_reuse_depth(&self) -> usize {
        self.entries
            .iter()
            .map(|e| e.reuse_depth)
            .max()
            .unwrap_or(0)
    }

    /// Number of distinct non-empty `source_family` tags across stored entries.
    #[must_use]
    pub fn distinct_source_families(&self) -> usize {
        let families: BTreeSet<&str> = self
            .entries
            .iter()
            .filter_map(|e| e.source_family.as_deref())
            .collect();
        families.len()
    }

    /// Number of distinct `source_family` tags among currently active entries (`active_call_count > 0`).
    #[must_use]
    /// Returns a per-entry boolean mask marking entries used directly (`active_call_count > 0`)
    /// or transitively via active hierarchical callers.
    fn transitively_used_mask(&self) -> Vec<bool> {
        let n = self.entries.len();
        let mut transitively_used: Vec<bool> = self
            .entries
            .iter()
            .map(|e| e.active_call_count > 0)
            .collect();
        for caller_id in (0..n).rev() {
            if transitively_used[caller_id]
                && let Some(ref hb) = self.entries[caller_id].hierarchical_body
            {
                for &mn in &hb.nodes {
                    if let MacroNode::Call { macro_id: callee } = mn
                        && callee < caller_id
                    {
                        transitively_used[callee] = true;
                    }
                }
            }
        }
        transitively_used
    }

    /// Returns the count of distinct `source_family` tags across entries with active direct
    /// calls or active hierarchical callers.
    #[must_use]
    pub fn active_distinct_source_families(&self) -> usize {
        let used = self.transitively_used_mask();
        let families: BTreeSet<&str> = self
            .entries
            .iter()
            .zip(used)
            .filter(|(_, is_used)| *is_used)
            .filter_map(|(e, _)| e.source_family.as_deref())
            .collect();
        families.len()
    }

    /// Validates strict DAG acyclicity (`callee_id < caller_id`) and Level-0 expandability.
    pub fn validate_acyclic(&self) -> Result<(), PaletteMdlError> {
        self.to_palette().validate_acyclic()
    }

    /// Computes exact `L(palette)` bits using `self.split_code_tax`.
    pub fn description_bits(&self) -> Result<f64, PaletteMdlError> {
        self.to_palette().description_bits(self.split_code_tax)
    }

    /// Computes exact `L(palette)` bits using an explicit `split_code_tax` flag.
    pub fn description_bits_with_tax(&self, split_code_tax: bool) -> Result<f64, PaletteMdlError> {
        self.to_palette().description_bits(split_code_tax)
    }

    /// Appends a verified Level-1 macro entry and returns its `macro_id`.
    pub fn push_verified_level1(
        &mut self,
        def: MacroDef,
        source_family: Option<String>,
        current_tick: u64,
    ) -> Result<usize, PaletteMdlError> {
        let id = self.entries.len();
        validate_macro_def(id, &def, def.body.width(), def.wire_delay)?;
        self.entries
            .push(AxiomEntry::from_level1(def, source_family, current_tick));
        Ok(id)
    }

    /// Appends a verified hierarchical macro referencing `callee_id < new_id` and returns its `macro_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_verified_hierarchical(
        &mut self,
        name: impl Into<String>,
        width: Width,
        input_arity: u16,
        output_arity: u16,
        wire_delay: WireDelayMode,
        nodes: Vec<MacroNode>,
        edges: Vec<Edge>,
        source_family: Option<String>,
        current_tick: u64,
    ) -> Result<usize, PaletteMdlError> {
        let mut pal = self.to_palette();
        let id = pal.push_hierarchical(
            name,
            width,
            input_arity,
            output_arity,
            wire_delay,
            nodes,
            edges,
        )?;
        let entry = pal.entries.pop().expect("pushed entry exists");
        let expanded_node_count = entry.def.body.node_count();
        self.entries.push(AxiomEntry {
            def: entry.def,
            hierarchical_body: entry.hierarchical_body,
            reuse_depth: entry.reuse_depth,
            expanded_node_count,
            source_family,
            last_active_tick: current_tick,
            idle_since_tick: Some(current_tick),
            active_call_count: 0,
        });
        Ok(id)
    }

    /// Synchronizes library entries and active call counts from a [`PaletteCircuit`] at `current_tick`.
    pub fn sync_from_palette_circuit(&mut self, pc: &PaletteCircuit, current_tick: u64) {
        for def in &pc.palette {
            let already = self.entries.iter().any(|e| {
                e.def.name == def.name
                    && e.def.input_arity == def.input_arity
                    && e.def.output_arity == def.output_arity
                    && e.def.wire_delay == def.wire_delay
                    && e.def.body == def.body
            });
            if !already {
                self.entries
                    .push(AxiomEntry::from_level1(def.clone(), None, current_tick));
            }
        }
        let mut counts = vec![0usize; self.entries.len()];
        for &mn in &pc.nodes {
            if let MacroNode::Call { macro_id } = mn
                && let Some(def) = pc.palette.get(macro_id)
                && let Some(lib_idx) = self.entries.iter().position(|e| {
                    e.def.name == def.name
                        && e.def.input_arity == def.input_arity
                        && e.def.output_arity == def.output_arity
                        && e.def.wire_delay == def.wire_delay
                        && e.def.body == def.body
                })
            {
                counts[lib_idx] += 1;
            }
        }
        self.record_call_usage(&counts, current_tick);
    }

    /// Updates `active_call_count`, `last_active_tick`, and `idle_since_tick` across all entries.
    pub fn record_call_usage(&mut self, active_call_counts: &[usize], current_tick: u64) {
        let n = self.entries.len();
        for (idx, count) in active_call_counts.iter().copied().enumerate().take(n) {
            self.entries[idx].active_call_count = count;
        }
        let transitively_used = self.transitively_used_mask();
        for (idx, entry) in self.entries.iter_mut().enumerate() {
            if transitively_used[idx] {
                entry.last_active_tick = current_tick;
                entry.idle_since_tick = None;
            } else {
                entry.idle_since_tick.get_or_insert(current_tick);
            }
        }
    }

    /// Returns a clean transfer clone with optional `source_family` stamped onto untagged entries
    /// and all tick/usage counters reset to `0` (`last_active_tick = 0`, `active_call_count = 0`).
    #[must_use]
    pub fn clone_for_transfer(&self, source_family: Option<&str>) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|e| {
                    let mut cloned = e.clone();
                    if let Some(fam) = source_family
                        && cloned.source_family.is_none()
                    {
                        cloned.source_family = Some(fam.to_owned());
                    }
                    cloned.last_active_tick = 0;
                    cloned.idle_since_tick = Some(0);
                    cloned.active_call_count = 0;
                    cloned
                })
                .collect(),
            split_code_tax: self.split_code_tax,
        }
    }

    /// Merges verified entries from `other` into `self` preserving DAG order (`callee_id < caller_id`)
    /// and returning `other_id -> self_id` mapping.
    pub fn merge_from(&mut self, other: &Self) -> Result<Vec<usize>, PaletteMdlError> {
        other.validate_acyclic()?;
        let mut mapping = Vec::with_capacity(other.entries.len());
        for entry in &other.entries {
            if let Some(existing) = self.entries.iter().position(|e| {
                e.def.name == entry.def.name
                    && e.def.input_arity == entry.def.input_arity
                    && e.def.output_arity == entry.def.output_arity
                    && e.def.wire_delay == entry.def.wire_delay
                    && e.def.body == entry.def.body
            }) {
                mapping.push(existing);
                continue;
            }
            let new_id = if let Some(ref hb) = entry.hierarchical_body {
                let remapped_nodes = hb
                    .nodes
                    .iter()
                    .map(|&mn| match mn {
                        MacroNode::Primitive(p) => MacroNode::Primitive(p),
                        MacroNode::Call { macro_id } => MacroNode::Call {
                            macro_id: mapping[macro_id],
                        },
                    })
                    .collect();
                self.push_verified_hierarchical(
                    entry.def.name.clone(),
                    entry.def.body.width(),
                    entry.def.input_arity,
                    entry.def.output_arity,
                    entry.def.wire_delay,
                    remapped_nodes,
                    hb.edges.clone(),
                    entry.source_family.clone(),
                    entry.last_active_tick,
                )?
            } else {
                self.push_verified_level1(
                    entry.def.clone(),
                    entry.source_family.clone(),
                    entry.last_active_tick,
                )?
            };
            mapping.push(new_id);
        }
        Ok(mapping)
    }

    /// Retires any entry with `active_call_count == 0`, zero surviving Level-2 dependents, and
    /// `current_tick.saturating_sub(last_active_tick) >= w_obs`, reclaiming exact `L(palette)` bits.
    ///
    /// Returns `(retired_count, reclaimed_bits)`.
    pub fn retire_unused_axioms(&mut self, current_tick: u64, w_obs: u64) -> (usize, f64) {
        let (retired, reclaimed, _) =
            self.retire_unused_axioms_with_remapping(current_tick, w_obs, self.split_code_tax);
        (retired, reclaimed)
    }

    /// Retires unused axioms and returns `(retired_count, reclaimed_bits, old_to_new_macro_ids)`.
    pub fn retire_unused_axioms_with_remapping(
        &mut self,
        current_tick: u64,
        w_obs: u64,
        split_code_tax: bool,
    ) -> (usize, f64, Vec<Option<usize>>) {
        let n = self.entries.len();
        if n == 0 {
            return (0, 0.0, Vec::new());
        }
        let l_before = self
            .description_bits_with_tax(split_code_tax)
            .unwrap_or(0.0);
        let mut surviving = vec![true; n];

        // Reverse topological pass (`callee_id < caller_id`) guarantees every Level-2 caller is
        // evaluated before its callees, preventing dangling dependencies while retiring chained unused entries.
        for idx in (0..n).rev() {
            if self.entries[idx].active_call_count > 0 {
                continue;
            }
            if current_tick.saturating_sub(self.entries[idx].last_active_tick) < w_obs {
                continue;
            }
            let has_surviving_dependent = ((idx + 1)..n).any(|caller_id| {
                surviving[caller_id]
                    && self.entries[caller_id]
                        .hierarchical_body
                        .as_ref()
                        .is_some_and(|hb| {
                            hb.nodes.iter().any(
                                |mn| matches!(mn, MacroNode::Call { macro_id } if *macro_id == idx),
                            )
                        })
            });
            if !has_surviving_dependent {
                surviving[idx] = false;
            }
        }

        let mut old_to_new = vec![None; n];
        let mut next_entries = Vec::with_capacity(n);
        for (old_idx, &keep) in surviving.iter().enumerate() {
            if keep {
                let new_idx = next_entries.len();
                old_to_new[old_idx] = Some(new_idx);
                let mut entry = self.entries[old_idx].clone();
                if let Some(ref mut hb) = entry.hierarchical_body {
                    for mn in &mut hb.nodes {
                        if let MacroNode::Call { macro_id } = mn {
                            *macro_id = old_to_new[*macro_id]
                                .expect("surviving callee remapped before caller");
                        }
                    }
                }
                next_entries.push(entry);
            }
        }
        let retired_count = n - next_entries.len();
        if retired_count == 0 {
            return (0, 0.0, old_to_new);
        }
        self.entries = next_entries;
        let l_after = self
            .description_bits_with_tax(split_code_tax)
            .unwrap_or(0.0);
        let reclaimed_bits = (l_before - l_after).max(0.0);
        (retired_count, reclaimed_bits, old_to_new)
    }
}

impl PaletteCircuit {
    /// Wraps a Level-0 [`Circuit`] with an empty palette.
    #[must_use]
    pub fn from_level0(circuit: &Circuit) -> Self {
        Self {
            width: circuit.width(),
            num_inputs: circuit.num_inputs(),
            num_outputs: circuit.num_outputs(),
            wire_delay: circuit.wire_delay(),
            palette: Vec::new(),
            nodes: circuit
                .nodes()
                .iter()
                .copied()
                .map(MacroNode::Primitive)
                .collect(),
            edges: circuit.edges().to_vec(),
        }
    }

    fn node_arities(&self, node: MacroNode) -> Result<(u16, u16), PaletteMdlError> {
        match node {
            MacroNode::Primitive(p) => {
                Ok((u16::from(p.input_arity()), u16::from(p.output_arity())))
            }
            MacroNode::Call { macro_id } => self
                .palette
                .get(macro_id)
                .map(|d| (d.input_arity, d.output_arity))
                .ok_or(PaletteMdlError::InvalidMacroId {
                    node: NodeId(0),
                    macro_id,
                    palette_len: self.palette.len(),
                }),
        }
    }

    /// Validates all macro definitions, node macro indices, and expands into a §2.5-valid Level-0 [`Circuit`].
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if any palette entry, macro call, or expanded graph violates §2.5 invariants.
    pub fn expand_to_circuit(&self) -> Result<Circuit, PaletteMdlError> {
        for (macro_id, def) in self.palette.iter().enumerate() {
            validate_macro_def(macro_id, def, self.width, self.wire_delay)?;
        }

        let mut expanded = Circuit::new(
            self.width,
            self.num_inputs,
            self.num_outputs,
            self.wire_delay,
        );

        // Per host node: either direct 1-to-1 NodeId (for Primitive) or macro boundary maps (for Call).
        enum ExpandedNode {
            Prim(NodeId),
            Call {
                in_sinks: Vec<(SignalSink, u16)>,
                out_srcs: Vec<(SignalSource, u16)>,
            },
        }

        let mut host_map = Vec::with_capacity(self.nodes.len());
        for (idx, &mnode) in self.nodes.iter().enumerate() {
            match mnode {
                MacroNode::Primitive(p) => {
                    let id = expanded.add_node(p);
                    host_map.push(ExpandedNode::Prim(id));
                }
                MacroNode::Call { macro_id } => {
                    let Some(def) = self.palette.get(macro_id) else {
                        return Err(PaletteMdlError::InvalidMacroId {
                            node: NodeId(idx as u32),
                            macro_id,
                            palette_len: self.palette.len(),
                        });
                    };
                    let body = &def.body;
                    let mut body_node_map = Vec::with_capacity(body.node_count());
                    for &bp in body.nodes() {
                        body_node_map.push(expanded.add_node(bp));
                    }
                    let mut in_sinks: Vec<Option<(SignalSink, u16)>> =
                        vec![None; usize::from(def.input_arity)];
                    let mut out_srcs: Vec<Option<(SignalSource, u16)>> =
                        vec![None; usize::from(def.output_arity)];

                    for edge in body.edges() {
                        match (edge.src, edge.dst) {
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                expanded.connect_hops(
                                    SignalSource::NodeOut {
                                        node: body_node_map[s.index()],
                                        port: sp,
                                    },
                                    SignalSink::NodeIn {
                                        node: body_node_map[d.index()],
                                        port: dp,
                                    },
                                    edge.hops,
                                );
                            }
                            (
                                SignalSource::BoundaryIn(in_p),
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                in_sinks[usize::from(in_p)] = Some((
                                    SignalSink::NodeIn {
                                        node: body_node_map[d.index()],
                                        port: dp,
                                    },
                                    edge.hops,
                                ));
                            }
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::BoundaryOut(out_p),
                            ) => {
                                out_srcs[usize::from(out_p)] = Some((
                                    SignalSource::NodeOut {
                                        node: body_node_map[s.index()],
                                        port: sp,
                                    },
                                    edge.hops,
                                ));
                            }
                            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                                return Err(PaletteMdlError::InvalidMacroBoundary {
                                    macro_id,
                                    reason: "passthrough forbidden".to_owned(),
                                });
                            }
                        }
                    }

                    let resolved_in = in_sinks
                        .into_iter()
                        .enumerate()
                        .map(|(p, opt)| {
                            opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                                macro_id,
                                reason: format!("missing internal sink for input port {p}"),
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let resolved_out = out_srcs
                        .into_iter()
                        .enumerate()
                        .map(|(p, opt)| {
                            opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                                macro_id,
                                reason: format!("missing internal source for output port {p}"),
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;

                    host_map.push(ExpandedNode::Call {
                        in_sinks: resolved_in,
                        out_srcs: resolved_out,
                    });
                }
            }
        }

        for edge in &self.edges {
            let (mapped_src, src_extra_hops) = match edge.src {
                SignalSource::BoundaryIn(c) => (SignalSource::BoundaryIn(c), 0u16),
                SignalSource::NodeOut { node, port } => {
                    let Some(entry) = host_map.get(node.index()) else {
                        return Err(PaletteMdlError::InvalidHostEdge {
                            reason: format!("edge source node {} out of bounds", node.0),
                        });
                    };
                    match entry {
                        ExpandedNode::Prim(nid) => {
                            (SignalSource::NodeOut { node: *nid, port }, 0u16)
                        }
                        ExpandedNode::Call { out_srcs, .. } => {
                            let Some(&(s, h)) = out_srcs.get(usize::from(port)) else {
                                return Err(PaletteMdlError::InvalidHostEdge {
                                    reason: format!(
                                        "call node {} output port {port} out of bounds",
                                        node.0
                                    ),
                                });
                            };
                            (s, h)
                        }
                    }
                }
            };

            let (mapped_dst, dst_extra_hops) = match edge.dst {
                SignalSink::BoundaryOut(c) => (SignalSink::BoundaryOut(c), 0u16),
                SignalSink::NodeIn { node, port } => {
                    let Some(entry) = host_map.get(node.index()) else {
                        return Err(PaletteMdlError::InvalidHostEdge {
                            reason: format!("edge sink node {} out of bounds", node.0),
                        });
                    };
                    match entry {
                        ExpandedNode::Prim(nid) => (SignalSink::NodeIn { node: *nid, port }, 0u16),
                        ExpandedNode::Call { in_sinks, .. } => {
                            let Some(&(d, h)) = in_sinks.get(usize::from(port)) else {
                                return Err(PaletteMdlError::InvalidHostEdge {
                                    reason: format!(
                                        "call node {} input port {port} out of bounds",
                                        node.0
                                    ),
                                });
                            };
                            (d, h)
                        }
                    }
                }
            };

            let total_hops = match self.wire_delay {
                WireDelayMode::Combinational => 0,
                WireDelayMode::TicksPerHop => edge
                    .hops
                    .saturating_add(src_extra_hops.saturating_sub(1))
                    .saturating_add(dst_extra_hops.saturating_sub(1))
                    .max(1),
            };
            expanded.connect_hops(mapped_src, mapped_dst, total_hops);
        }

        expanded
            .compile()
            .map_err(PaletteMdlError::ExpandedInvariant)?;
        Ok(expanded)
    }
}

/// Computes `(L(palette), L(circuit | palette))` in bits for a [`PaletteCircuit`].
///
/// When `pc.palette.is_empty()` and there are no `Call` nodes, `L(palette) == 0.0` and
/// `L(circuit | palette)` reduces bit-identically (`0.0` diff) to [`circuit_code_bits_with_tax`].
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if any macro definition or call reference is invalid or if expansion
/// violates Charter §2.5 invariants.
pub fn palette_circuit_code_bits_with_tax(
    pc: &PaletteCircuit,
    split_code_tax: bool,
) -> Result<(f64, f64), PaletteMdlError> {
    let _expanded = pc.expand_to_circuit()?;

    if pc.palette.is_empty() {
        // Exact backward reduction to Level-0 `circuit_code_bits_with_tax` (`0.0` bit diff).
        let mut lvl0 = Circuit::new(pc.width, pc.num_inputs, pc.num_outputs, pc.wire_delay);
        for &mn in &pc.nodes {
            let MacroNode::Primitive(p) = mn else {
                unreachable!("empty palette verified free of Call nodes");
            };
            lvl0.add_node(p);
        }
        for &e in &pc.edges {
            lvl0.connect_hops(e.src, e.dst, e.hops);
        }
        return Ok((0.0, circuit_code_bits_with_tax(&lvl0, 0, split_code_tax)));
    }

    let palette_bits = palette_description_bits(&pc.palette, split_code_tax);
    let n = pc.nodes.len();
    let m = pc.edges.len();
    if n == 0 && m == 0 {
        return Ok((palette_bits, 0.0));
    }

    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let palette_card = (Primitive::PALETTE_SIZE + pc.palette.len()) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(pc.width.bits());

    let mut node_bits = 0.0;
    let mut src_ports = usize::from(pc.num_inputs);
    let mut dst_ports = usize::from(pc.num_outputs);

    for &mn in &pc.nodes {
        let (in_a, out_a) = pc.node_arities(mn)?;
        src_ports += usize::from(out_a);
        dst_ports += usize::from(in_a);
        match mn {
            MacroNode::Primitive(prim) => {
                if !split_code_tax && prim == Primitive::Split {
                    continue;
                }
                node_bits += base_node_bits;
                if let Primitive::Delay { init } = prim {
                    node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
                }
            }
            MacroNode::Call { .. } => {
                node_bits += base_node_bits;
            }
        }
    }

    let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
    let bit_per_wire = pairs.log2();

    let mut wiring_bits = 0.0;
    for edge in &pc.edges {
        let is_split_port1 = !split_code_tax
            && matches!(edge.src, SignalSource::NodeOut { node, port: 1 } if pc.nodes[node.index()] == MacroNode::Primitive(Primitive::Split));
        if !is_split_port1 {
            wiring_bits += bit_per_wire;
        }
    }
    wiring_bits += ticks_per_hop_extra_edge_bits(&pc.edges, pc.wire_delay);

    Ok((palette_bits, header_bits + node_bits + wiring_bits))
}

/// Replaces `instances` (strictly pairwise node-disjoint, boundary-complete subgraphs) inside
/// `circuit` with atomic `Call` nodes to `macro_def`, returning the compressed [`PaletteCircuit`].
///
/// Rejects overlapping occurrences (preventing interior-node double counting) and hidden external
/// dependencies (unmapped edges crossing into or out of any instance).
///
/// # Errors
///
/// Returns [`PaletteMdlError`] on invalid `macro_def`, overlap, hidden boundary dependency, or
/// if the resulting expanded graph fails §2.5 invariants.
pub fn replace_disjoint_subgraphs_with_macro(
    circuit: &Circuit,
    macro_def: &MacroDef,
    instances: &[SubgraphInstance],
) -> Result<PaletteCircuit, PaletteMdlError> {
    validate_macro_def(0, macro_def, circuit.width(), circuit.wire_delay())?;
    let node_count = circuit.node_count();

    let mut owner_of_node: Vec<Option<usize>> = vec![None; node_count];
    for (inst_idx, inst) in instances.iter().enumerate() {
        if inst.nodes.is_empty() {
            return Err(PaletteMdlError::InvalidSubgraphInstance {
                instance: inst_idx,
                reason: "subgraph node set is empty".to_owned(),
            });
        }
        if inst.input_edges.len() != usize::from(macro_def.input_arity) {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "input edge count {} != macro input_arity {}",
                    inst.input_edges.len(),
                    macro_def.input_arity
                ),
            });
        }
        if inst.output_edges.len() != usize::from(macro_def.output_arity) {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "output edge count {} != macro output_arity {}",
                    inst.output_edges.len(),
                    macro_def.output_arity
                ),
            });
        }
        for &nid in &inst.nodes {
            if nid.index() >= node_count {
                return Err(PaletteMdlError::InvalidSubgraphInstance {
                    instance: inst_idx,
                    reason: format!("node {} out of bounds 0..{node_count}", nid.0),
                });
            }
            if let Some(prev_inst) = owner_of_node[nid.index()] {
                return Err(PaletteMdlError::OverlappingInstances {
                    first: prev_inst,
                    second: inst_idx,
                    shared_node: nid,
                });
            }
            owner_of_node[nid.index()] = Some(inst_idx);
        }
    }

    // Verify exact boundary completeness: every edge crossing into or out of each `inst` must be
    // mapped in `input_edges` / `output_edges` with no hidden external dependencies.
    let mut in_port_lookup: std::collections::BTreeMap<(SignalSource, SignalSink), (usize, u16)> =
        std::collections::BTreeMap::new();
    let mut out_port_lookup: std::collections::BTreeMap<(SignalSource, SignalSink), (usize, u16)> =
        std::collections::BTreeMap::new();

    for (inst_idx, inst) in instances.iter().enumerate() {
        let mut expected_in = BTreeSet::new();
        let mut expected_out = BTreeSet::new();
        for edge in circuit.edges() {
            let src_in = matches!(edge.src, SignalSource::NodeOut { node, .. } if owner_of_node[node.index()] == Some(inst_idx));
            let dst_in = matches!(edge.dst, SignalSink::NodeIn { node, .. } if owner_of_node[node.index()] == Some(inst_idx));
            if !src_in && dst_in {
                expected_in.insert((edge.src, edge.dst));
            } else if src_in && !dst_in {
                expected_out.insert((edge.src, edge.dst));
            }
        }

        let mut seen_in = BTreeSet::new();
        for (port_idx, &(src, dst)) in inst.input_edges.iter().enumerate() {
            if !expected_in.contains(&(src, dst)) || !seen_in.insert((src, dst)) {
                return Err(PaletteMdlError::HiddenExternalDependency {
                    instance: inst_idx,
                    reason: format!(
                        "input_edges[{port_idx}] ({src:?} -> {dst:?}) is not a valid unique crossing edge"
                    ),
                });
            }
            in_port_lookup.insert((src, dst), (inst_idx, port_idx as u16));
        }
        if seen_in.len() != expected_in.len() {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "unmapped incoming edges into subgraph ({} mapped vs {} crossing)",
                    seen_in.len(),
                    expected_in.len()
                ),
            });
        }

        let mut seen_out = BTreeSet::new();
        for (port_idx, &(src, dst)) in inst.output_edges.iter().enumerate() {
            if !expected_out.contains(&(src, dst)) || !seen_out.insert((src, dst)) {
                return Err(PaletteMdlError::HiddenExternalDependency {
                    instance: inst_idx,
                    reason: format!(
                        "output_edges[{port_idx}] ({src:?} -> {dst:?}) is not a valid unique crossing edge"
                    ),
                });
            }
            out_port_lookup.insert((src, dst), (inst_idx, port_idx as u16));
        }
        if seen_out.len() != expected_out.len() {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "unmapped outgoing edges leaving subgraph ({} mapped vs {} crossing)",
                    seen_out.len(),
                    expected_out.len()
                ),
            });
        }
    }

    let mut nodes = Vec::new();
    let mut kept_node_map: Vec<Option<NodeId>> = vec![None; node_count];
    for (idx, &prim) in circuit.nodes().iter().enumerate() {
        if owner_of_node[idx].is_none() {
            let new_id = NodeId(nodes.len() as u32);
            kept_node_map[idx] = Some(new_id);
            nodes.push(MacroNode::Primitive(prim));
        }
    }
    let mut call_nodes: Vec<NodeId> = Vec::with_capacity(instances.len());
    for _ in instances {
        let new_id = NodeId(nodes.len() as u32);
        call_nodes.push(new_id);
        nodes.push(MacroNode::Call { macro_id: 0 });
    }

    let mut edges = Vec::new();
    for edge in circuit.edges() {
        let src_owner = match edge.src {
            SignalSource::BoundaryIn(_) => None,
            SignalSource::NodeOut { node, .. } => owner_of_node[node.index()],
        };
        let dst_owner = match edge.dst {
            SignalSink::BoundaryOut(_) => None,
            SignalSink::NodeIn { node, .. } => owner_of_node[node.index()],
        };
        if let (Some(so), Some(do_)) = (src_owner, dst_owner)
            && so == do_
        {
            // Strictly internal edge removed into macro body.
            continue;
        }

        let new_src = match edge.src {
            SignalSource::BoundaryIn(c) => SignalSource::BoundaryIn(c),
            SignalSource::NodeOut { node, port } => {
                if owner_of_node[node.index()].is_some() {
                    let &(inst_idx, out_port) = out_port_lookup
                        .get(&(edge.src, edge.dst))
                        .expect("verified crossing output edge");
                    SignalSource::NodeOut {
                        node: call_nodes[inst_idx],
                        port: u8::try_from(out_port).expect("macro output port fits in u8"),
                    }
                } else {
                    SignalSource::NodeOut {
                        node: kept_node_map[node.index()].expect("kept node mapped"),
                        port,
                    }
                }
            }
        };

        let new_dst = match edge.dst {
            SignalSink::BoundaryOut(c) => SignalSink::BoundaryOut(c),
            SignalSink::NodeIn { node, port } => {
                if owner_of_node[node.index()].is_some() {
                    let &(inst_idx, in_port) = in_port_lookup
                        .get(&(edge.src, edge.dst))
                        .expect("verified crossing input edge");
                    SignalSink::NodeIn {
                        node: call_nodes[inst_idx],
                        port: u8::try_from(in_port).expect("macro input port fits in u8"),
                    }
                } else {
                    SignalSink::NodeIn {
                        node: kept_node_map[node.index()].expect("kept node mapped"),
                        port,
                    }
                }
            }
        };

        edges.push(Edge {
            src: new_src,
            dst: new_dst,
            hops: edge.hops,
        });
    }

    let pc = PaletteCircuit {
        width: circuit.width(),
        num_inputs: circuit.num_inputs(),
        num_outputs: circuit.num_outputs(),
        wire_delay: circuit.wire_delay(),
        palette: vec![macro_def.clone()],
        nodes,
        edges,
    };
    let _ = pc.expand_to_circuit()?;
    Ok(pc)
}

/// Expands every `MacroNode::Call` in a [`PaletteCircuit`] back to flat Level-0 primitives.
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if any macro definition or host wiring is invalid.
pub fn expand_macros_to_primitives(pc: &PaletteCircuit) -> Result<Circuit, PaletteMdlError> {
    pc.expand_to_circuit()
}

/// Evaluates exact whole-graph MDL re-encoding cost `L_before` vs `L(palette) + L(circuit | palette)`.
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if `pc` fails validation or §2.5 expansion.
pub fn evaluate_whole_graph_reencoding(
    original: &Circuit,
    pc: &PaletteCircuit,
    split_code_tax: bool,
) -> Result<WholeGraphReencodingCost, PaletteMdlError> {
    let l_before_bits = circuit_code_bits_with_tax(original, 0, split_code_tax);
    let (palette_bits, circuit_given_palette_bits) =
        palette_circuit_code_bits_with_tax(pc, split_code_tax)?;
    let l_after_bits = palette_bits + circuit_given_palette_bits;
    Ok(WholeGraphReencodingCost {
        l_before_bits,
        palette_bits,
        circuit_given_palette_bits,
        l_after_bits,
        net_savings_bits: l_before_bits - l_after_bits,
    })
}

#[cfg(test)]
#[path = "mdl_tests.rs"]
mod tests;

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

    fn stateful_increment_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        // y[t] = Delay(x[t-1]) + x[t] (1 private Delay register per call site).
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_inc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    fn comb_add1_macro(width: Width) -> MacroDef {
        let mut body = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let add = body.add_node(Primitive::Add);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "comb_add".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    #[test]
    fn palette_description_bits_zero_diff_on_empty_and_level1_and_witness_serde() {
        let empty = Palette::new();
        assert_eq!(
            empty.description_bits(true).unwrap().to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(
            empty.description_bits(false).unwrap().to_bits(),
            0.0f64.to_bits()
        );

        let m0 = stateful_increment_macro(Width::BITS_2, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(Width::BITS_2);
        let defs = vec![m0.clone(), m1.clone()];
        let pal = Palette::from_level1_defs(&defs);
        assert_eq!(pal.max_reuse_depth().unwrap(), 1);
        for split_tax in [false, true] {
            let expected = palette_description_bits(&defs, split_tax);
            let actual = pal.description_bits(split_tax).unwrap();
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "Level-1 palette must have exact 0.0-bit diff"
            );
        }

        // Serde compatibility with M4b witness JSON (`m4b_f0f7c250777c612d`).
        let witness_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/evidence/m4b/reusable_axiom_m4b_witness.json"
        );
        let raw = std::fs::read_to_string(witness_path).expect("read M4b witness JSON");
        let val: serde_json::Value = serde_json::from_str(&raw).expect("parse witness JSON");
        let pc_val = val
            .get("promoted_palette_circuit")
            .expect("witness promoted_palette_circuit field");
        let pc_from_witness: PaletteCircuit =
            serde_json::from_value(pc_val.clone()).expect("deserialize PaletteCircuit");
        let pal_val = pc_val
            .get("palette")
            .expect("witness palette field")
            .clone();
        let defs_from_witness: Vec<MacroDef> =
            serde_json::from_value(pal_val.clone()).expect("deserialize MacroDef array");
        assert_eq!(pc_from_witness.palette, defs_from_witness);
        let entries_from_witness: Vec<PaletteEntry> =
            serde_json::from_value(pal_val).expect("deserialize PaletteEntry array");
        assert_eq!(defs_from_witness.len(), 1);
        assert_eq!(defs_from_witness[0].name, "m4b_f0f7c250777c612d");
        assert_eq!(entries_from_witness.len(), 1);
        assert!(entries_from_witness[0].hierarchical_body.is_none());
        assert_eq!(entries_from_witness[0].reuse_depth, 1);

        let witness_pal = Palette {
            entries: entries_from_witness,
        };
        witness_pal.validate_acyclic().unwrap();
        assert_eq!(
            witness_pal.description_bits(true).unwrap().to_bits(),
            palette_description_bits(&defs_from_witness, true).to_bits()
        );
        let round_trip_json = serde_json::to_string(&witness_pal).unwrap();
        let decoded_pal: Palette = serde_json::from_str(&round_trip_json).unwrap();
        assert_eq!(decoded_pal, witness_pal);
    }

    #[test]
    fn level2_hierarchical_macro_expansion_reuse_depth_and_cycle_rejection() {
        let w = Width::BITS_2;
        let m0 = stateful_increment_macro(w, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(w);
        let mut pal = Palette::new();
        let id0 = pal.push_level1(m0).unwrap();
        let id1 = pal.push_level1(m1).unwrap();
        assert_eq!(id0, 0);
        assert_eq!(id1, 1);

        // Level-2 macro calling `m0` twice in parallel and combining outputs via `m1`.
        let nodes = vec![
            MacroNode::Call { macro_id: id0 },
            MacroNode::Call { macro_id: id0 },
            MacroNode::Call { macro_id: id1 },
        ];
        let edges = vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(1),
                dst: SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                dst: SignalSink::NodeIn {
                    node: NodeId(2),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                dst: SignalSink::NodeIn {
                    node: NodeId(2),
                    port: 1,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(2),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ];
        let id2 = pal
            .push_hierarchical(
                "level2_pair_sum",
                w,
                2,
                1,
                WireDelayMode::Combinational,
                nodes,
                edges,
            )
            .unwrap();
        assert_eq!(id2, 2);
        assert_eq!(pal.reuse_depth(id0).unwrap(), 1);
        assert_eq!(pal.reuse_depth(id2).unwrap(), 2);
        assert_eq!(pal.max_reuse_depth().unwrap(), 2);
        pal.validate_acyclic().unwrap();

        let expanded = pal.expand_macro_to_level0(id2).unwrap();
        assert_eq!(expanded.delay_count(), 2);
        assert_eq!(expanded.node_count(), 3 + 3 + 1);
        assert!(pal.description_bits(true).unwrap().is_finite());

        // Verify disjoint private internal registers across both calls to `m0`.
        let compiled_l2 = expanded.compile().unwrap();
        assert_eq!(compiled_l2.total_registers(), 2);
        let mut state_l2 = crate::substrate::ScalarState::new(&compiled_l2);
        let mut out_l2 = [0u64; 1];
        state_l2.step(&compiled_l2, &[1, 3], &mut out_l2).unwrap();
        assert_eq!(out_l2, [0]); // (0+1) + (0+3) = 4 mod 4 = 0
        assert_eq!(state_l2.registers(), &[1, 3]);
        state_l2.step(&compiled_l2, &[2, 0], &mut out_l2).unwrap();
        assert_eq!(out_l2, [2]); // (1+2) + (3+0) = 6 mod 4 = 2
        assert_eq!(state_l2.registers(), &[2, 0]);

        // Forward reference `callee_id >= caller_id` must be rejected.
        let bad_res = pal.push_hierarchical(
            "bad_forward",
            w,
            1,
            1,
            WireDelayMode::Combinational,
            vec![MacroNode::Call { macro_id: 3 }],
            vec![
                Edge {
                    src: SignalSource::BoundaryIn(0),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(0),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        );
        assert!(matches!(
            bad_res,
            Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: 3,
                callee_id: 3
            })
        ));

        // Direct cycle mutated into existing palette entry must be rejected by validate_acyclic and expand.
        let mut cyclic_pal = pal.clone();
        cyclic_pal.entries[0].hierarchical_body = Some(HierarchicalMacroBody {
            nodes: vec![MacroNode::Call { macro_id: 2 }],
            edges: vec![],
        });
        assert!(matches!(
            cyclic_pal.validate_acyclic(),
            Err(PaletteMdlError::CyclicMacroDependency {
                caller_id: 0,
                callee_id: 2
            })
        ));
        assert!(matches!(
            cyclic_pal.expand_macro_to_level0(2),
            Err(PaletteMdlError::CyclicMacroDependency { .. })
        ));
    }

    #[test]
    fn axiom_library_w_obs_retirement_boundary_and_level2_blocker() {
        let w = Width::BITS_2;
        let m0 = stateful_increment_macro(w, WireDelayMode::Combinational);
        let m1 = comb_add1_macro(w);
        let w_obs = 256u64;

        let mut lib = AxiomLibrary::new(true);
        let id0 = lib
            .push_verified_level1(m0, Some("fam_a".to_owned()), 0)
            .unwrap();
        let id1 = lib
            .push_verified_level1(m1, Some("fam_b".to_owned()), 0)
            .unwrap();
        let _id2 = lib
            .push_verified_hierarchical(
                "l2_call",
                w,
                1,
                1,
                WireDelayMode::Combinational,
                vec![MacroNode::Call { macro_id: id0 }],
                vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
                Some("fam_ab".to_owned()),
                0,
            )
            .unwrap();
        assert_eq!(lib.len(), 3);
        assert_eq!(lib.distinct_source_families(), 3);

        // Keep `id2` active while `id0` and `id1` have active_call_count == 0.
        lib.record_call_usage(&[0, 0, 1], 10);
        // At w_obs - 1 = 255: `id1` (last_active_tick=0) must survive (`255 - 0 < 256`).
        let (ret_255, bits_255) = lib.retire_unused_axioms(w_obs - 1, w_obs);
        assert_eq!(ret_255, 0);
        assert_eq!(bits_255, 0.0);
        assert_eq!(lib.len(), 3);

        // At w_obs = 256: `id1` retires, while `id0` stays alive because `id2` (active) depends on `id0`!
        let l_before = lib.description_bits().unwrap();
        let (ret_256, bits_256, remap) =
            lib.retire_unused_axioms_with_remapping(w_obs, w_obs, true);
        let l_after = lib.description_bits().unwrap();
        assert_eq!(ret_256, 1);
        assert!((bits_256 - (l_before - l_after)).abs() <= 1e-12);
        assert_eq!(remap, vec![Some(0), None, Some(1)]);
        assert_eq!(lib.len(), 2);
        assert_eq!(lib.entries[1].def.name, "l2_call");
        assert_eq!(
            lib.entries[1].hierarchical_body.as_ref().unwrap().nodes[0],
            MacroNode::Call { macro_id: 0 }
        );
        lib.validate_acyclic().unwrap();
        assert_eq!(id1, 1);

        // Now mark `id2` inactive at tick 256 (last_active_tick was 10 for both id0 and id2).
        lib.record_call_usage(&[0, 0], 256);
        // At tick 10 + w_obs - 1 = 265: both survive.
        let (ret_265, _) = lib.retire_unused_axioms(10 + w_obs - 1, w_obs);
        assert_eq!(ret_265, 0);
        // At tick 10 + w_obs = 266: `id2` retires first, unblocking `id0` which retires too -> exact full L(palette) reclaimed!
        let l_before_all = lib.description_bits().unwrap();
        let (ret_266, bits_266) = lib.retire_unused_axioms(10 + w_obs, w_obs);
        assert_eq!(ret_266, 2);
        assert!((bits_266 - l_before_all).abs() <= 1e-12);
        assert!(lib.is_empty());
        assert_eq!(lib.description_bits().unwrap(), 0.0);
    }

    #[test]
    fn active_distinct_source_families_counts_transitive_hierarchical_callees() {
        let width = Width::BITS_2;
        let mut lib = AxiomLibrary::new(true);
        let mut unary = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let d = unary.add_node(Primitive::delay_zero());
        unary.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        unary.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let id_a = lib
            .push_verified_level1(
                MacroDef {
                    name: "src_a_fn".to_owned(),
                    input_arity: 1,
                    output_arity: 1,
                    wire_delay: WireDelayMode::Combinational,
                    body: unary.clone(),
                },
                Some("family_a".to_owned()),
                0,
            )
            .unwrap();
        let id_b = lib
            .push_verified_level1(
                MacroDef {
                    name: "src_b_fn".to_owned(),
                    input_arity: 1,
                    output_arity: 1,
                    wire_delay: WireDelayMode::Combinational,
                    body: unary,
                },
                Some("family_b".to_owned()),
                0,
            )
            .unwrap();
        let id_l2 = lib
            .push_verified_hierarchical(
                "l2_composed",
                width,
                2,
                1,
                WireDelayMode::Combinational,
                vec![
                    MacroNode::Call { macro_id: id_a },
                    MacroNode::Call { macro_id: id_b },
                    MacroNode::Primitive(Primitive::Add),
                ],
                vec![
                    Edge {
                        src: SignalSource::BoundaryIn(0),
                        dst: SignalSink::NodeIn {
                            node: NodeId(0),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::BoundaryIn(1),
                        dst: SignalSink::NodeIn {
                            node: NodeId(1),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(0),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 0,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(1),
                            port: 0,
                        },
                        dst: SignalSink::NodeIn {
                            node: NodeId(2),
                            port: 1,
                        },
                        hops: 0,
                    },
                    Edge {
                        src: SignalSource::NodeOut {
                            node: NodeId(2),
                            port: 0,
                        },
                        dst: SignalSink::BoundaryOut(0),
                        hops: 0,
                    },
                ],
                None,
                0,
            )
            .unwrap();
        assert_eq!(id_l2, 2);
        assert_eq!(lib.active_distinct_source_families(), 0);
        lib.record_call_usage(&[0, 0, 2], 10);
        assert_eq!(lib.active_distinct_source_families(), 2);
        lib.record_call_usage(&[0, 0, 0], 20);
        assert_eq!(lib.active_distinct_source_families(), 0);
    }
}
