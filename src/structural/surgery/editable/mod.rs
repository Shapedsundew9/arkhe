use crate::metrics::mdl::{AxiomEntry, AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{
    MacroDef, MacroNode, PaletteCircuit, PaletteMdlError, allocate_circuit_description_bits,
    circuit_code_bits_with_tax, expand_macros_to_primitives, palette_circuit_code_bits_with_tax,
};
use crate::structural::economy::{EconomyConfig, EconomyError, EconomyState};
use crate::structural::growth::GrowthError;
use crate::structural::proof_checker::{
    ProofBudget, verify_axiom_library, verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::sensitivity::ComparatorTarget;
use crate::substrate::{
    Circuit, CompiledCircuit, Edge, EvalError, NodeId, Primitive, ScalarState, SignalSink,
    SignalSource, WireDelayMode,
};

use super::rewire::{remap_sink, remap_source};
use super::{ActivePaletteRuntime, SurgeryError};

/// A live circuit together with the compiled execution plan, synchronous phase, and metabolic state.
#[derive(Clone, Debug)]
pub struct EditableCircuit {
    pub(super) circuit: Circuit,
    pub(super) compiled: CompiledCircuit,
    pub(super) state: ScalarState,
    pub(super) economy: EconomyState,
    structure_epoch: u64,
    pub(super) diagnostic_window: usize,
    palette_runtime: Option<ActivePaletteRuntime>,
    palette_transfer_enabled: bool,
    axiom_library: AxiomLibrary,
    current_tick: u64,
    atomic_vs_expanded_mismatches: u64,
    lowered: LoweredCell,
    /// `(structure epoch, ticks stepped in it)`, for the atomic macro step (DR #74 D7).
    atomic_window: (u64, usize),
    /// Runs the atomic step on every tick. Set in debug builds, so that tests always run both.
    atomic_shadow_always: bool,
}

impl EditableCircuit {
    /// Builds an editable circuit with default growth configuration for observation horizon sizing.
    pub fn new(circuit: Circuit, economy_config: EconomyConfig) -> Result<Self, SurgeryError> {
        Self::new_with_growth(
            circuit,
            economy_config,
            &crate::structural::growth::GrowthConfig::default(),
        )
    }

    /// Builds an editable circuit with fresh scalar and metabolic state tied to `growth_config`.
    pub fn new_with_growth(
        circuit: Circuit,
        economy_config: EconomyConfig,
        growth_config: &crate::structural::growth::GrowthConfig,
    ) -> Result<Self, SurgeryError> {
        let compiled = circuit.compile()?;
        let state = ScalarState::new(&compiled);
        let obs_horizon =
            crate::structural::growth::observation_horizon(&economy_config, growth_config);
        let split_code_tax = economy_config.split_code_tax;
        let output_widths = circuit.output_widths();
        let economy = EconomyState::new_with_port_widths(
            economy_config,
            circuit.width(),
            &output_widths,
            circuit.node_count(),
            compiled.total_registers(),
            obs_horizon,
        )?;
        Ok(Self {
            circuit,
            compiled,
            state,
            economy,
            structure_epoch: 0,
            lowered: LoweredCell::default(),
            atomic_window: (0, 0),
            atomic_shadow_always: cfg!(debug_assertions),
            diagnostic_window: growth_config.diagnostic_window,
            palette_runtime: None,
            palette_transfer_enabled: growth_config.palette_transfer_enabled,
            axiom_library: AxiomLibrary::new(split_code_tax),
            current_tick: 0,
            atomic_vs_expanded_mismatches: 0,
        })
    }

    /// Whether persistent [`AxiomLibrary`] survival and cross-task transfer mode are enabled.
    #[must_use]
    pub const fn palette_transfer_enabled(&self) -> bool {
        self.palette_transfer_enabled
    }

    /// Enables or disables persistent [`AxiomLibrary`] survival and usage retirement.
    pub fn set_palette_transfer_enabled(&mut self, enabled: bool) {
        self.palette_transfer_enabled = enabled;
        if enabled
            && self.axiom_library.is_empty()
            && let Some(ref rt) = self.palette_runtime
        {
            self.axiom_library
                .sync_from_palette_circuit(&rt.palette_circuit, self.current_tick);
        }
    }

    /// Count of live step mismatches observed between atomic `ActivePaletteRuntime` and flat expanded `Circuit`.
    #[must_use]
    pub const fn atomic_vs_expanded_mismatches(&self) -> u64 {
        self.atomic_vs_expanded_mismatches
    }

    /// Persistent verified [`AxiomLibrary`] decoupled from transient wake/prune edits.
    #[must_use]
    pub const fn axiom_library(&self) -> &AxiomLibrary {
        &self.axiom_library
    }

    /// Mutable access to the persistent [`AxiomLibrary`].
    pub fn axiom_library_mut(&mut self) -> &mut AxiomLibrary {
        &mut self.axiom_library
    }

    /// Last wake/sleep tick recorded on this editable circuit for retirement accounting.
    #[must_use]
    pub const fn current_tick(&self) -> u64 {
        self.current_tick
    }

    /// Updates the monotonic tick counter on this editable circuit.
    pub fn set_current_tick(&mut self, tick: u64) {
        self.current_tick = self.current_tick.max(tick);
    }

    /// Records active `MacroNode::Call` usage counts into [`AxiomLibrary`] at `current_tick`.
    pub fn record_axiom_usage(&mut self, current_tick: u64) {
        self.current_tick = self.current_tick.max(current_tick);
        self.sync_library_usage_from_runtime(self.current_tick, true);
    }

    /// Exact `L(palette)` description length in bits (including persistent library entries when
    /// `palette_transfer_enabled == true` even with zero active call sites).
    #[must_use]
    pub fn palette_bits(&self) -> f64 {
        let split_tax = self.economy.config().split_code_tax;
        if self.palette_transfer_enabled && !self.axiom_library.is_empty() {
            return self
                .axiom_library
                .description_bits_with_tax(split_tax)
                .unwrap_or(0.0);
        }
        self.palette_runtime
            .as_ref()
            .map_or(0.0, ActivePaletteRuntime::palette_bits)
    }

    /// Expanded Level-0 primitive node count for `macro_id` (`1:1` Option 1 compute metering).
    #[must_use]
    pub fn expanded_node_count(&self, macro_id: usize) -> Option<usize> {
        if self.palette_transfer_enabled && !self.axiom_library.is_empty() {
            return self
                .axiom_library
                .entries
                .get(macro_id)
                .map(|e| e.expanded_node_count);
        }
        self.palette_runtime
            .as_ref()
            .and_then(|rt| rt.expanded_node_count(macro_id))
    }

    /// Per-macro expanded Level-0 primitive counts aligned with the active palette/library.
    #[must_use]
    pub fn macro_expanded_node_counts(&self) -> Vec<usize> {
        if self.palette_transfer_enabled && !self.axiom_library.is_empty() {
            return self
                .axiom_library
                .entries
                .iter()
                .map(|e| e.expanded_node_count)
                .collect();
        }
        self.palette_runtime
            .as_ref()
            .map_or_else(Vec::new, |rt| rt.macro_expanded_node_counts().to_vec())
    }

    /// Active promoted [`PaletteCircuit`] if macro consolidation has committed on this learner.
    #[must_use]
    pub fn active_palette(&self) -> Option<&PaletteCircuit> {
        self.palette_runtime.as_ref().map(|rt| &rt.palette_circuit)
    }

    /// Active per-call atomic macro runtime if promoted.
    #[must_use]
    pub const fn active_palette_runtime(&self) -> Option<&ActivePaletteRuntime> {
        self.palette_runtime.as_ref()
    }

    /// Expands any active promoted macros back into flat Level-0 primitives (`expand_macros_to_primitives`).
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if active palette expansion fails validation.
    pub fn expand_macros_to_primitives(&self) -> Result<Circuit, PaletteMdlError> {
        match &self.palette_runtime {
            Some(rt) => expand_macros_to_primitives(&rt.palette_circuit),
            None => Ok(self.circuit.clone()),
        }
    }

    /// Total expanded Level-0 primitives evaluated on every synchronous wake/sleep step.
    ///
    /// Never charges 1 cheap evaluation per `MacroNode::Call`.
    #[must_use]
    pub fn active_expanded_node_count(&self) -> usize {
        self.palette_runtime.as_ref().map_or_else(
            || self.circuit.node_count(),
            |rt| rt.expanded_primitive_count,
        )
    }

    /// Current structural description cost `L(palette) + L(circuit | palette)` in bits.
    #[must_use]
    pub fn active_code_bits_with_tax(&self, split_code_tax: bool) -> f64 {
        if self.palette_transfer_enabled && !self.axiom_library.is_empty() {
            let pal_bits = self
                .axiom_library
                .description_bits_with_tax(split_code_tax)
                .unwrap_or(0.0);
            if let Some(ref rt) = self.palette_runtime {
                if rt.palette_circuit.palette.len() == self.axiom_library.len()
                    && let Ok((_, circ_bits)) =
                        palette_circuit_code_bits_with_tax(&rt.palette_circuit, split_code_tax)
                {
                    return pal_bits + circ_bits;
                }
                let mapped_pc = self.palette_circuit_over_library(&rt.palette_circuit);
                if let Ok((_, circ_bits)) =
                    palette_circuit_code_bits_with_tax(&mapped_pc, split_code_tax)
                {
                    return pal_bits + circ_bits;
                }
            } else {
                if self.circuit.node_count() == 0 && self.circuit.edges().is_empty() {
                    return pal_bits;
                }
                let level0_pc = PaletteCircuit {
                    width: self.circuit.width(),
                    num_inputs: self.circuit.num_inputs(),
                    num_outputs: self.circuit.num_outputs(),
                    wire_delay: self.circuit.wire_delay(),
                    palette: self.axiom_library.level0_palette_defs(),
                    nodes: self
                        .circuit
                        .nodes()
                        .iter()
                        .copied()
                        .map(MacroNode::Primitive)
                        .collect(),
                    edges: self.circuit.edges().to_vec(),
                };
                if let Ok((_, circ_bits)) =
                    palette_circuit_code_bits_with_tax(&level0_pc, split_code_tax)
                {
                    return pal_bits + circ_bits;
                }
            }
        }
        if let Some(ref rt) = self.palette_runtime
            && let Ok((pal_bits, circ_bits)) =
                palette_circuit_code_bits_with_tax(&rt.palette_circuit, split_code_tax)
        {
            return pal_bits + circ_bits;
        }
        circuit_code_bits_with_tax(&self.circuit, 0, split_code_tax)
    }

    /// Returns `(palette_node_index, private_regs)` for each isolated active `MacroNode::Call`.
    #[must_use]
    pub fn per_call_private_registers(&self) -> Vec<(usize, Vec<u64>)> {
        match &self.palette_runtime {
            Some(rt) => rt
                .call_runtimes
                .iter()
                .map(|c| (c.palette_node_index, c.private_state.registers().to_vec()))
                .collect(),
            None => Vec::new(),
        }
    }
}

mod calls;
#[cfg(test)]
mod calls_tests;
mod ledger;
mod lowered;
#[cfg(test)]
mod lowered_tests;
use lowered::LoweredCell;
mod runtime;
mod surgery;

pub use ledger::MarginalDebtLedger;
pub(super) use ledger::edge_register_bases;
pub(crate) use ledger::register_mapping;

#[cfg(test)]
mod tests;
