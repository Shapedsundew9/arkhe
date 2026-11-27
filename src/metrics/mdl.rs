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
mod tests {
    use super::*;
    use crate::metrics::NullModelKind;
    use crate::substrate::{SignalSink, SignalSource, WireDelayMode};

    #[test]
    fn null_calibrated_mdl_rewards_an_exact_predictor_over_the_null_model() {
        let mut circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        circuit.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        let facts: Vec<u64> = (0..64).map(|tick| tick % 2).collect();
        let delta = null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &facts,
            &facts,
            NullModelKind::LaplaceFrequency,
        )
        .unwrap();
        assert!(delta < 0.0, "exact predictor should beat null, got {delta}");
    }

    #[test]
    fn null_calibrated_mdl_rejects_mismatched_traces() {
        let circuit = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
        let error = null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &[0, 1],
            &[0],
            NullModelKind::LaplaceFrequency,
        )
        .unwrap_err();
        assert_eq!(
            error,
            NullCalibratedMdlError::LengthMismatch {
                facts: 2,
                predictions: 1
            }
        );
    }

    #[test]
    fn description_debts_sum_to_circuit_code_bits() {
        let mut c1 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
        let d = c1.add_node(Primitive::Delay { init: 1 });
        let s = c1.add_node(Primitive::Split);
        c1.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        c1.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::NodeIn { node: s, port: 0 },
        );
        c1.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c1.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::NodeIn { node: d, port: 0 },
        );

        let debts1 = circuit_node_description_debts(&c1, 0);
        let sum1: f64 = debts1.iter().sum();
        let expected1 = circuit_code_bits(&c1, 0);
        assert!((sum1 - expected1).abs() < 1e-12);
    }

    #[test]
    #[should_panic(expected = "circuit has no nodes to own description length")]
    fn description_debts_fails_on_empty_circuit() {
        let c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let _ = circuit_node_description_debts(&c, 0);
    }

    #[test]
    #[should_panic(
        expected = "circuit has direct BoundaryIn -> BoundaryOut wire with no node owner"
    )]
    fn description_debts_fails_on_unowned_boundary_wire() {
        let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let _d = c.add_node(Primitive::Delay { init: 0 });
        c.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        let _ = circuit_node_description_debts(&c, 0);
    }

    #[test]
    fn split_owes_more_description_debt_than_single_output_node() {
        let mut ca = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let d = ca.add_node(Primitive::Delay { init: 0 });
        ca.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        ca.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let mut cb = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let s = cb.add_node(Primitive::Split);
        cb.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: s, port: 0 },
        );
        cb.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        cb.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::BoundaryOut(1),
        );

        let debts_a = circuit_node_description_debts(&ca, 0);
        let debts_b = circuit_node_description_debts(&cb, 0);

        assert!(
            debts_b[s.index()] > debts_a[d.index()],
            "Split debt {} should exceed single-output node debt {}",
            debts_b[s.index()],
            debts_a[d.index()]
        );
    }

    #[test]
    fn allocate_circuit_description_bits_empty_and_unowned_boundary() {
        // 1. Empty circuit
        let empty = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let alloc_empty = allocate_circuit_description_bits(&empty, 0, true);
        assert_eq!(alloc_empty.node_debts.len(), 0);
        assert_eq!(alloc_empty.unowned_bits, 0.0);
        assert_eq!(circuit_code_bits_with_tax(&empty, 0, true), 0.0);

        // 2. Direct BoundaryIn -> BoundaryOut with no nodes
        let mut direct = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        direct.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        let alloc_direct = allocate_circuit_description_bits(&direct, 0, true);
        assert_eq!(alloc_direct.node_debts.len(), 0);
        let expected_direct = circuit_code_bits_with_tax(&direct, 0, true);
        assert!((alloc_direct.unowned_bits - expected_direct).abs() < 1e-12);

        // 3. Node-containing circuit with direct unowned wire alongside a node
        let mut hybrid = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
        let d = hybrid.add_node(Primitive::Delay { init: 0 });
        hybrid.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        hybrid.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        hybrid.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
        let alloc_hybrid = allocate_circuit_description_bits(&hybrid, 0, true);
        let sum_hybrid = alloc_hybrid.node_debts.iter().sum::<f64>() + alloc_hybrid.unowned_bits;
        let expected_hybrid = circuit_code_bits_with_tax(&hybrid, 0, true);
        assert!((sum_hybrid - expected_hybrid).abs() < 1e-12);
        assert!(alloc_hybrid.unowned_bits > 0.0);

        // 4. split_code_tax toggle test
        let mut split_circ = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
        let s = split_circ.add_node(Primitive::Split);
        split_circ.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: s, port: 0 },
        );
        split_circ.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        split_circ.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::BoundaryOut(1),
        );

        let alloc_taxed = allocate_circuit_description_bits(&split_circ, 0, true);
        let alloc_untaxed = allocate_circuit_description_bits(&split_circ, 0, false);
        assert!(alloc_taxed.node_debts[0] > alloc_untaxed.node_debts[0]);

        let cost_taxed = circuit_code_bits_with_tax(&split_circ, 0, true);
        let cost_untaxed = circuit_code_bits_with_tax(&split_circ, 0, false);
        assert!(cost_taxed > cost_untaxed);
        let sum_untaxed = alloc_untaxed.node_debts.iter().sum::<f64>() + alloc_untaxed.unowned_bits;
        assert!((sum_untaxed - cost_untaxed).abs() < 1e-12);
    }

    #[test]
    fn channel_independence_weight_matches_overlap_law() {
        assert!((channel_independence_weight(0b01, 0b10) - 1.0).abs() < 1e-15);
        assert!((channel_independence_weight(0b00, 0b01) - 1.0).abs() < 1e-15);
        assert!((channel_independence_weight(0b01, 0b01) - 0.5).abs() < 1e-15);
        assert!((channel_independence_weight(0b11, 0b11) - (1.0 / 3.0)).abs() < 1e-15);
    }

    #[test]
    fn epistemic_mdl_reduces_bit_identically_when_comparators_empty() {
        let mut circuit = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
        let d = circuit.add_node(Primitive::Delay { init: 0 });
        circuit.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        circuit.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );

        let facts: Vec<u64> = (0..80).map(|t| (t * 3 + 1) % 4).collect();
        let preds: Vec<u64> = (0..80)
            .map(|t| if t % 7 == 0 { 0 } else { (t * 3 + 1) % 4 })
            .collect();
        let phases = vec![EpistemicTickPhase::Wake; facts.len()];

        for kind in [NullModelKind::LaplaceFrequency, NullModelKind::RepeatLast] {
            let legacy = null_calibrated_mdl_delta(&circuit, 1.5, 2, &facts, &preds, kind).unwrap();
            let epistemic = epistemic_null_calibrated_mdl_delta(
                &circuit,
                1.5,
                2,
                &[facts.as_slice()],
                &[preds.as_slice()],
                &phases,
                &[],
                kind,
            )
            .unwrap();
            assert_eq!(
                epistemic.to_bits(),
                legacy.to_bits(),
                "epistemic MDL must be bit-identical when comparators are empty ({kind:?})"
            );
        }
    }

    #[test]
    fn epistemic_mdl_sleep_uses_iota_only_on_agreement_and_freezes_null() {
        let circuit = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let wake_len = 64usize;
        let sleep_len = 32usize;
        let total = wake_len + sleep_len;
        let facts: Vec<u64> = (0..total).map(|t| (t % 2) as u64).collect();
        let boundary_preds = facts.clone();
        let pri_preds = facts.clone();
        let alt_preds = facts.clone();
        let mut phases = vec![EpistemicTickPhase::Wake; wake_len];
        phases.extend(std::iter::repeat_n(EpistemicTickPhase::Sleep, sleep_len));

        let wake_only_delta = epistemic_null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &[&facts[..wake_len]],
            &[&boundary_preds[..wake_len]],
            &phases[..wake_len],
            &[],
            NullModelKind::LaplaceFrequency,
        )
        .unwrap();

        let comp_disjoint = EpistemicComparatorTrace {
            target_port: 0,
            registered_at_tick: 0,
            primary_channel_mask: 0b01,
            alt_channel_mask: 0b10,
            primary_predictions: &pri_preds,
            alt_predictions: &alt_preds,
        };
        let comp_shared = EpistemicComparatorTrace {
            primary_channel_mask: 0b01,
            alt_channel_mask: 0b01,
            ..comp_disjoint
        };

        let delta_no_comp_wake_sleep = epistemic_null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &[facts.as_slice()],
            &[boundary_preds.as_slice()],
            &phases,
            &[],
            NullModelKind::LaplaceFrequency,
        )
        .unwrap();
        // Boundary rewards are disabled during Sleep, so M=0 MDL matches Wake-only.
        assert_eq!(
            delta_no_comp_wake_sleep.to_bits(),
            wake_only_delta.to_bits()
        );

        let delta_disjoint = epistemic_null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &[facts.as_slice()],
            &[boundary_preds.as_slice()],
            &phases,
            &[comp_disjoint],
            NullModelKind::LaplaceFrequency,
        )
        .unwrap();
        let delta_shared = epistemic_null_calibrated_mdl_delta(
            &circuit,
            0.0,
            0,
            &[facts.as_slice()],
            &[boundary_preds.as_slice()],
            &phases,
            &[comp_shared],
            NullModelKind::LaplaceFrequency,
        )
        .unwrap();

        // Both gain extra Wake and Sleep comparator reward, and disjoint Sleep agreement pays 2x shared.
        assert!(delta_disjoint < delta_shared);
        assert!(delta_shared < delta_no_comp_wake_sleep);
    }

    fn build_two_input_macro_body(width: Width) -> Circuit {
        // f(x, y) = EQZ(SUB(ADD(x, y), MUL(x, y))) using splits for x and y (6 nodes).
        let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let sx = c.add_node(Primitive::Split);
        let sy = c.add_node(Primitive::Split);
        let add = c.add_node(Primitive::Add);
        let mul = c.add_node(Primitive::Mul);
        let sub = c.add_node(Primitive::Sub);
        let eqz = c.add_node(Primitive::Eqz);
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sx, port: 0 },
        );
        c.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: sy, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sx, port: 0 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sy, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: sx, port: 1 },
            SignalSink::NodeIn { node: mul, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sy, port: 1 },
            SignalSink::NodeIn { node: mul, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sub, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: mul, port: 0 },
            SignalSink::NodeIn { node: sub, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: sub, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: eqz, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        c
    }

    #[test]
    fn empty_palette_reduces_bit_identically_to_circuit_code_bits() {
        for split_tax in [true, false] {
            for width in [Width::BITS_1, Width::BITS_2] {
                let c = build_two_input_macro_body(width);
                let pc = PaletteCircuit::from_level0(&c);
                let (pal_bits, circ_bits) =
                    palette_circuit_code_bits_with_tax(&pc, split_tax).unwrap();
                let expected = circuit_code_bits_with_tax(&c, 0, split_tax);
                assert_eq!(pal_bits, 0.0);
                assert_eq!(circ_bits.to_bits(), expected.to_bits());
                assert_eq!((pal_bits + circ_bits) - expected, 0.0);
            }
        }
    }

    #[test]
    fn palette_retains_definition_debt_on_single_call_and_compresses_multiple_calls() {
        let width = Width::BITS_2;
        let body = build_two_input_macro_body(width);
        let def = MacroDef {
            name: "test_macro".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: body.clone(),
        };

        // Single instance: L_after > L_before (definition debt retained).
        let inst_single = SubgraphInstance {
            nodes: (0..body.node_count() as u32).map(NodeId).collect(),
            input_edges: vec![
                (
                    SignalSource::BoundaryIn(0),
                    SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 0,
                    },
                ),
                (
                    SignalSource::BoundaryIn(1),
                    SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                ),
            ],
            output_edges: vec![(
                SignalSource::NodeOut {
                    node: NodeId(5),
                    port: 0,
                },
                SignalSink::BoundaryOut(0),
            )],
        };
        let pc_single = replace_disjoint_subgraphs_with_macro(&body, &def, &[inst_single]).unwrap();
        let cost_single = evaluate_whole_graph_reencoding(&body, &pc_single, true).unwrap();
        assert!(
            cost_single.net_savings_bits < 0.0,
            "single call must retain definition debt (B < 0), got {}",
            cost_single.net_savings_bits
        );

        // 4 independent instances: achieves B > 0 and expands cleanly to identical semantics.
        let copies = 4usize;
        let mut host = Circuit::new(
            width,
            (copies * 2) as u16,
            copies as u16,
            WireDelayMode::Combinational,
        );
        let mut instances = Vec::new();
        for i in 0..copies {
            let base = host.node_count() as u32;
            let sx = host.add_node(Primitive::Split);
            let sy = host.add_node(Primitive::Split);
            let add = host.add_node(Primitive::Add);
            let mul = host.add_node(Primitive::Mul);
            let sub = host.add_node(Primitive::Sub);
            let eqz = host.add_node(Primitive::Eqz);
            let in0 = SignalSource::BoundaryIn((i * 2) as u16);
            let in1 = SignalSource::BoundaryIn((i * 2 + 1) as u16);
            let dst0 = SignalSink::NodeIn { node: sx, port: 0 };
            let dst1 = SignalSink::NodeIn { node: sy, port: 0 };
            let out_src = SignalSource::NodeOut { node: eqz, port: 0 };
            let out_dst = SignalSink::BoundaryOut(i as u16);
            host.connect(in0, dst0);
            host.connect(in1, dst1);
            host.connect(
                SignalSource::NodeOut { node: sx, port: 0 },
                SignalSink::NodeIn { node: add, port: 0 },
            );
            host.connect(
                SignalSource::NodeOut { node: sy, port: 0 },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            host.connect(
                SignalSource::NodeOut { node: sx, port: 1 },
                SignalSink::NodeIn { node: mul, port: 0 },
            );
            host.connect(
                SignalSource::NodeOut { node: sy, port: 1 },
                SignalSink::NodeIn { node: mul, port: 1 },
            );
            host.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::NodeIn { node: sub, port: 0 },
            );
            host.connect(
                SignalSource::NodeOut { node: mul, port: 0 },
                SignalSink::NodeIn { node: sub, port: 1 },
            );
            host.connect(
                SignalSource::NodeOut { node: sub, port: 0 },
                SignalSink::NodeIn { node: eqz, port: 0 },
            );
            host.connect(out_src, out_dst);
            instances.push(SubgraphInstance {
                nodes: (base..base + 6).map(NodeId).collect(),
                input_edges: vec![(in0, dst0), (in1, dst1)],
                output_edges: vec![(out_src, out_dst)],
            });
        }
        let pc_multi = replace_disjoint_subgraphs_with_macro(&host, &def, &instances).unwrap();
        let cost_multi = evaluate_whole_graph_reencoding(&host, &pc_multi, true).unwrap();
        assert!(
            cost_multi.net_savings_bits > 0.0,
            "4 non-overlapping 6-node calls must yield B > 0, got {}",
            cost_multi.net_savings_bits
        );
        let expanded = pc_multi.expand_to_circuit().unwrap();
        let comp_orig = host.compile().unwrap();
        let comp_exp = expanded.compile().unwrap();
        let mut st_o = crate::substrate::ScalarState::new(&comp_orig);
        let mut st_e = crate::substrate::ScalarState::new(&comp_exp);
        let mut out_o = vec![0u64; copies];
        let mut out_e = vec![0u64; copies];
        let inputs = [0u64, 1, 2, 3, 1, 2, 3, 0];
        st_o.step(&comp_orig, &inputs, &mut out_o).unwrap();
        st_e.step(&comp_exp, &inputs, &mut out_e).unwrap();
        assert_eq!(out_o, out_e);
    }

    #[test]
    fn palette_rejects_overlap_and_hidden_external_dependencies() {
        let width = Width::BITS_1;
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let e1 = body.add_node(Primitive::Eqz);
        let e2 = body.add_node(Primitive::Eqz);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: e1, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: e1, port: 0 },
            SignalSink::NodeIn { node: e2, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: e2, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let def = MacroDef {
            name: "double_eqz".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: body.clone(),
        };

        // Shared node 1 across two instances must be rejected.
        let inst_a = SubgraphInstance {
            nodes: BTreeSet::from([NodeId(0), NodeId(1)]),
            input_edges: vec![(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
            )],
            output_edges: vec![(
                SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                SignalSink::BoundaryOut(0),
            )],
        };
        let inst_b = SubgraphInstance {
            nodes: BTreeSet::from([NodeId(1)]),
            input_edges: vec![(
                SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
            )],
            output_edges: vec![(
                SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                SignalSink::BoundaryOut(0),
            )],
        };
        assert!(matches!(
            replace_disjoint_subgraphs_with_macro(&body, &def, &[inst_a, inst_b]),
            Err(PaletteMdlError::OverlappingInstances {
                shared_node: NodeId(1),
                ..
            })
        ));

        // Hidden external dependency: claim only node 1 while omitting incoming edge from node 0.
        let mut hidden_circ = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let h0 = hidden_circ.add_node(Primitive::Eqz);
        let h1 = hidden_circ.add_node(Primitive::Add);
        hidden_circ.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: h0, port: 0 },
        );
        hidden_circ.connect(
            SignalSource::NodeOut { node: h0, port: 0 },
            SignalSink::NodeIn { node: h1, port: 0 },
        );
        hidden_circ.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: h1, port: 1 },
        );
        hidden_circ.connect(
            SignalSource::NodeOut { node: h1, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let inst_hidden = SubgraphInstance {
            nodes: BTreeSet::from([h1]),
            input_edges: vec![(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn { node: h1, port: 1 },
            )],
            output_edges: vec![(
                SignalSource::NodeOut { node: h1, port: 0 },
                SignalSink::BoundaryOut(0),
            )],
        };
        assert!(matches!(
            replace_disjoint_subgraphs_with_macro(&hidden_circ, &def, &[inst_hidden]),
            Err(PaletteMdlError::HiddenExternalDependency { .. })
        ));
    }

    #[test]
    fn adjacent_and_stateful_macro_calls_expand_with_independent_registers() {
        // Stateful macro: y(t) = Delay(init=1)(x(t-1)) + x(t) (2 nodes: Split, Delay{1}, Add -> 3 nodes).
        let width = Width::BITS_2;
        let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::Delay { init: 1 });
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
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        let def = MacroDef {
            name: "stateful_step".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        };

        // Adjacent calls: Call0(BoundaryIn(0)) -> Call1 -> BoundaryOut(0)
        let pc = PaletteCircuit {
            width,
            num_inputs: 1,
            num_outputs: 1,
            wire_delay: WireDelayMode::Combinational,
            palette: vec![def],
            nodes: vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Call { macro_id: 0 },
            ],
            edges: vec![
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
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        };
        let expanded = pc.expand_to_circuit().unwrap();
        assert_eq!(expanded.delay_count(), 2);
        let compiled = expanded.compile().unwrap();
        let mut st = crate::substrate::ScalarState::new(&compiled);
        let mut out = [0u64; 1];
        // t=0: in=2 -> c0 = 1 + 2 = 3 -> c1 = 1 + 3 = 0 (mod 4)
        st.step(&compiled, &[2], &mut out).unwrap();
        assert_eq!(out[0], 0);
        // t=1: in=0 -> c0 = 2 + 0 = 2 -> c1 = 3 + 2 = 1 (mod 4)
        st.step(&compiled, &[0], &mut out).unwrap();
        assert_eq!(out[0], 1);
    }
}
