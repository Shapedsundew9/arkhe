//! Arm-invariant comparable external MDL scoring and heterogeneous structural code accounting
//! (Charter §3.3, `milestone_5_plan.md` §3.3).

use serde::{Deserialize, Serialize};

use super::{
    NullCalibratedMdlError, PaletteCircuit, PaletteMdlError, elias_gamma_bits, facts_code_bits,
    palette_circuit_code_bits_with_tax,
};
use crate::substrate::{Circuit, NodeId, Primitive, SignalSource, Width};

/// Comparable external MDL decomposition reported across homogeneous, bit-sliced, and
/// heterogeneous (`W2`) candidate arms on an identical observed stream.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComparableExternalMdlBreakdown {
    /// Structural code length $L_{\text{struct}}$ (including palette, width tags, and `TRUNC`/`EXT`).
    pub l_struct_bits: f64,
    /// Explicit per-port/node width tags and `TRUNC`/`EXT` conversion overhead inside `l_struct_bits`.
    pub width_tag_and_conv_bits: f64,
    /// Arm-invariant external prequential residual data code length $L_{\text{data}}^{\text{ext}}$.
    pub l_data_ext_bits: f64,
    /// Combined comparable external MDL $L_{\text{total}}^{\text{ext}} = L_{\text{struct}} + L_{\text{data}}^{\text{ext}}$.
    pub l_total_ext_bits: f64,
    /// Count of explicit `Primitive::Trunc` and `Primitive::Ext` nodes in the circuit.
    pub trunc_ext_nodes: usize,
}

/// Computes `(circuit_bits, width_tag_and_conv_bits, trunc_ext_nodes)` for `circuit`.
///
/// When `!circuit.is_heterogeneous()`, `width_tag_and_conv_bits == 0.0`, `trunc_ext_nodes == 0`,
/// and `circuit_bits` is bit-identical to the pre-W2 uniform `circuit_code_bits_with_tax`.
#[must_use]
pub(crate) fn circuit_code_components_with_tax(
    circuit: &Circuit,
    extra_palette_entries: usize,
    split_code_tax: bool,
) -> (f64, f64, usize) {
    let n = circuit.node_count();
    let m = circuit.edges().len();
    if n == 0 && m == 0 {
        return (0.0, 0.0, 0);
    }
    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let is_het = circuit.is_heterogeneous();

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

    if !is_het {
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
        return (header_bits + node_bits + wiring_bits, 0.0, 0);
    }

    let port_width_tag_bits = port_width_tags_bits(circuit);
    let palette_card = (Primitive::HETERO_PALETTE_SIZE + extra_palette_entries) as f64;
    let base_node_bits = palette_card.log2();

    let mut node_bits = 0.0;
    let mut node_width_tag_bits = 0.0;
    let mut conv_node_bits = 0.0;
    let mut trunc_ext_nodes = 0usize;

    for (idx, &prim) in circuit.nodes().iter().enumerate() {
        if matches!(prim, Primitive::Trunc { .. } | Primitive::Ext { .. }) {
            trunc_ext_nodes += 1;
        }
        if !split_code_tax && prim == Primitive::Split {
            continue;
        }
        let node = NodeId(u32::try_from(idx).expect("node index fits in u32"));
        let node_w_bits = circuit.node_input_width(node).bits();
        let node_w_tag = elias_gamma_bits(usize::from(node_w_bits));

        node_bits += base_node_bits + node_w_tag;
        node_width_tag_bits += node_w_tag;

        match prim {
            Primitive::Delay { init } => {
                node_bits += if init == 0 {
                    1.0
                } else {
                    1.0 + f64::from(node_w_bits)
                };
            }
            Primitive::Trunc { dst_width } | Primitive::Ext { dst_width } => {
                let dst_tag = elias_gamma_bits(usize::from(dst_width.bits()));
                node_bits += dst_tag;
                conv_node_bits += base_node_bits + dst_tag;
            }
            _ => {}
        }
    }

    let total_circuit_bits = header_bits + port_width_tag_bits + node_bits + wiring_bits;
    let width_tag_and_conv_bits = port_width_tag_bits + node_width_tag_bits + conv_node_bits;
    (total_circuit_bits, width_tag_and_conv_bits, trunc_ext_nodes)
}

#[must_use]
pub(crate) fn port_width_tags_bits(circuit: &Circuit) -> f64 {
    let in_tags: f64 = (0..circuit.num_inputs())
        .map(|p| elias_gamma_bits(usize::from(circuit.input_width(p).bits())))
        .sum();
    let out_tags: f64 = (0..circuit.num_outputs())
        .map(|p| elias_gamma_bits(usize::from(circuit.output_width(p).bits())))
        .sum();
    in_tags + out_tags
}

/// Arm-invariant prequential external stream MDL scorer (`§3.3`).
///
/// Maps any arm's reconstructed per-channel predictions onto the generator's canonical
/// observed channel widths $\mathbb{Z}_{2^{k_c}}$ and charges per-channel `facts_code_bits`
/// summed across canonical channels, independent of internal arm width or bit-slicing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalStreamMdlScorer {
    canonical_channel_widths: Vec<Width>,
    total_ticks: u64,
    channel_mismatches: Vec<u64>,
}

impl ExternalStreamMdlScorer {
    /// Creates a new external scorer over the canonical generator output channel widths.
    #[must_use]
    pub fn new(canonical_channel_widths: Vec<Width>) -> Self {
        let len = canonical_channel_widths.len();
        Self {
            canonical_channel_widths,
            total_ticks: 0,
            channel_mismatches: vec![0u64; len],
        }
    }

    /// Resets tick and per-channel mismatch counts.
    pub fn reset(&mut self) {
        self.total_ticks = 0;
        self.channel_mismatches.fill(0);
    }

    /// Canonical generator channel widths.
    #[must_use]
    pub fn canonical_channel_widths(&self) -> &[Width] {
        &self.canonical_channel_widths
    }

    /// Number of observed ticks recorded.
    #[must_use]
    pub const fn total_ticks(&self) -> u64 {
        self.total_ticks
    }

    /// Accumulated mismatch count per canonical channel.
    #[must_use]
    pub fn channel_mismatches(&self) -> &[u64] {
        &self.channel_mismatches
    }

    /// Records one tick of reconstructed per-channel predictions against canonical observed facts.
    ///
    /// # Errors
    ///
    /// Returns [`NullCalibratedMdlError::PortCountMismatch`] if slice lengths mismatch
    /// `canonical_channel_widths.len()`.
    pub fn observe_tick(
        &mut self,
        reconstructed_predictions: &[u64],
        observed_facts: &[u64],
    ) -> Result<(), NullCalibratedMdlError> {
        let expected = self.canonical_channel_widths.len();
        if reconstructed_predictions.len() != expected {
            return Err(NullCalibratedMdlError::PortCountMismatch {
                expected,
                actual: reconstructed_predictions.len(),
            });
        }
        if observed_facts.len() != expected {
            return Err(NullCalibratedMdlError::PortCountMismatch {
                expected,
                actual: observed_facts.len(),
            });
        }
        self.total_ticks += 1;
        for (ch, &w) in self.canonical_channel_widths.iter().enumerate() {
            if w.normalize(reconstructed_predictions[ch]) != w.normalize(observed_facts[ch]) {
                self.channel_mismatches[ch] += 1;
            }
        }
        Ok(())
    }

    /// Scores full per-channel prediction and observation traces, returning $L_{\text{data}}^{\text{ext}}$.
    ///
    /// # Errors
    ///
    /// Returns [`NullCalibratedMdlError`] on channel count or trace length mismatches.
    pub fn observe_traces(
        &mut self,
        reconstructed_channel_predictions: &[&[u64]],
        observed_channel_facts: &[&[u64]],
    ) -> Result<f64, NullCalibratedMdlError> {
        let expected = self.canonical_channel_widths.len();
        if reconstructed_channel_predictions.len() != expected {
            return Err(NullCalibratedMdlError::PortCountMismatch {
                expected,
                actual: reconstructed_channel_predictions.len(),
            });
        }
        if observed_channel_facts.len() != expected {
            return Err(NullCalibratedMdlError::PortCountMismatch {
                expected,
                actual: observed_channel_facts.len(),
            });
        }
        let mut expected_ticks: Option<usize> = None;
        for (preds, facts) in reconstructed_channel_predictions
            .iter()
            .zip(observed_channel_facts)
        {
            if facts.len() != preds.len() {
                return Err(NullCalibratedMdlError::LengthMismatch {
                    facts: facts.len(),
                    predictions: preds.len(),
                });
            }
            match expected_ticks {
                None => expected_ticks = Some(facts.len()),
                Some(t) if t != facts.len() => {
                    return Err(NullCalibratedMdlError::PhaseLengthMismatch {
                        phases: t,
                        ticks: facts.len(),
                    });
                }
                _ => {}
            }
        }
        let ticks = expected_ticks.unwrap_or(0);
        self.total_ticks = self.total_ticks.saturating_add(ticks as u64);
        for (ch, &w) in self.canonical_channel_widths.iter().enumerate() {
            let preds = reconstructed_channel_predictions[ch];
            let facts = observed_channel_facts[ch];
            let mut mis = 0u64;
            for (&p, &f) in preds.iter().zip(facts) {
                if w.normalize(p) != w.normalize(f) {
                    mis += 1;
                }
            }
            self.channel_mismatches[ch] = self.channel_mismatches[ch].saturating_add(mis);
        }
        Ok(self.data_ext_bits())
    }

    /// Arm-invariant external prequential data code length $L_{\text{data}}^{\text{ext}}$ in bits.
    #[must_use]
    pub fn data_ext_bits(&self) -> f64 {
        self.canonical_channel_widths
            .iter()
            .zip(&self.channel_mismatches)
            .map(|(&w, &mis)| facts_code_bits(w, self.total_ticks, mis))
            .sum()
    }

    /// Combines accumulated $L_{\text{data}}^{\text{ext}}$ with `circuit`'s explicit structural code
    /// length (including heterogeneous width tags and `TRUNC`/`EXT` costs).
    #[must_use]
    pub fn breakdown(
        &self,
        circuit: &Circuit,
        palette_bits: f64,
        extra_palette_entries: usize,
        split_code_tax: bool,
    ) -> ComparableExternalMdlBreakdown {
        let (circuit_bits, width_tag_and_conv_bits, trunc_ext_nodes) =
            circuit_code_components_with_tax(circuit, extra_palette_entries, split_code_tax);
        let l_struct_bits = palette_bits + circuit_bits;
        let l_data_ext_bits = self.data_ext_bits();
        ComparableExternalMdlBreakdown {
            l_struct_bits,
            width_tag_and_conv_bits,
            l_data_ext_bits,
            l_total_ext_bits: l_struct_bits + l_data_ext_bits,
            trunc_ext_nodes,
        }
    }

    /// Combines accumulated $L_{\text{data}}^{\text{ext}}$ with a uniform [`PaletteCircuit`]'s
    /// structural code length.
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if `pc` fails palette validation or expansion.
    pub fn breakdown_palette(
        &self,
        pc: &PaletteCircuit,
        split_code_tax: bool,
    ) -> Result<ComparableExternalMdlBreakdown, PaletteMdlError> {
        let (palette_bits, circuit_bits) = palette_circuit_code_bits_with_tax(pc, split_code_tax)?;
        let l_struct_bits = palette_bits + circuit_bits;
        let l_data_ext_bits = self.data_ext_bits();
        Ok(ComparableExternalMdlBreakdown {
            l_struct_bits,
            width_tag_and_conv_bits: 0.0,
            l_data_ext_bits,
            l_total_ext_bits: l_struct_bits + l_data_ext_bits,
            trunc_ext_nodes: 0,
        })
    }
}
