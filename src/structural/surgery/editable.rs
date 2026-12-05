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
        let economy = EconomyState::new(
            economy_config,
            circuit.width(),
            circuit.node_count(),
            usize::from(circuit.num_outputs()),
            compiled.total_registers(),
            obs_horizon,
        )?;
        Ok(Self {
            circuit,
            compiled,
            state,
            economy,
            structure_epoch: 0,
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

    /// Diagnostic window $W_{\text{diag}}$ tied to this editable circuit.
    #[must_use]
    pub const fn diagnostic_window(&self) -> usize {
        self.diagnostic_window
    }

    /// Monotonic structural edit / explicit register-overwrite epoch counter.
    #[must_use]
    pub const fn structure_epoch(&self) -> u64 {
        self.structure_epoch
    }

    /// Substrate circuit.
    #[must_use]
    pub const fn circuit(&self) -> &Circuit {
        &self.circuit
    }

    /// Compiled execution plan for the current graph.
    #[must_use]
    pub const fn compiled(&self) -> &CompiledCircuit {
        &self.compiled
    }

    /// Live synchronous state.
    #[must_use]
    pub const fn state(&self) -> &ScalarState {
        &self.state
    }

    /// Mutable live synchronous state.
    pub fn state_mut(&mut self) -> &mut ScalarState {
        &mut self.state
    }

    /// Evaluates one synchronous step on the active circuit (atomically stepping per-call private
    /// macro runtimes when a promoted [`PaletteCircuit`] is active).
    ///
    /// # Errors
    ///
    /// Returns [`EvalError`] if input or output buffer dimensions mismatch.
    pub fn step(&mut self, inputs: &[u64], outputs: &mut [u64]) -> Result<(), EvalError> {
        if let Some(ref mut rt) = self.palette_runtime {
            rt.step_atomic(inputs, outputs)?;
            let mut shadow_out = vec![0u64; outputs.len()];
            self.state.step(&self.compiled, inputs, &mut shadow_out)?;
            if outputs != shadow_out.as_slice() {
                self.atomic_vs_expanded_mismatches =
                    self.atomic_vs_expanded_mismatches.saturating_add(1);
            }
            debug_assert_eq!(outputs, shadow_out.as_slice());
            let flat_regs = rt.collect_flat_registers(self.compiled.total_registers());
            self.state.set_registers(&self.compiled, &flat_regs)?;
            Ok(())
        } else {
            self.state.step(&self.compiled, inputs, outputs)
        }
    }

    /// Overwrites live registers with `regs` (and updates active per-call macro runtimes).
    ///
    /// # Errors
    ///
    /// Returns [`EvalError`] if register slice length mismatches.
    pub fn set_registers(&mut self, regs: &[u64]) -> Result<(), EvalError> {
        self.state.set_registers(&self.compiled, regs)?;
        if let Some(ref mut rt) = self.palette_runtime {
            rt.sync_from_flat_registers(regs)?;
        }
        self.structure_epoch = self.structure_epoch.wrapping_add(1);
        Ok(())
    }

    /// Overwrites live registers with `regs` without advancing `structure_epoch`.
    pub(crate) fn restore_registers_preserving_epoch(
        &mut self,
        regs: &[u64],
    ) -> Result<(), EvalError> {
        self.state.set_registers(&self.compiled, regs)?;
        if let Some(ref mut rt) = self.palette_runtime {
            rt.sync_from_flat_registers(regs)?;
        }
        Ok(())
    }

    /// Returns a [`PaletteCircuit`] representation of the current live circuit aligned over
    /// [`Self::axiom_library`], wrapping Level-0 primitives directly if no palette runtime is active.
    #[must_use]
    pub fn current_palette_circuit_over_library(&self) -> PaletteCircuit {
        if let Some(ref rt) = self.palette_runtime {
            self.palette_circuit_over_library(&rt.palette_circuit)
        } else {
            let mut pc = PaletteCircuit::from_level0(&self.circuit);
            pc.palette = self.axiom_library.level0_palette_defs();
            pc
        }
    }

    /// Computes exact `L(palette) + L(circuit | palette)` in bits for `pc` conditioned on
    /// [`Self::axiom_library`] when `palette_transfer_enabled` is active (or raw palette/circuit
    /// bits otherwise).
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if `pc` or the active library fails validation.
    pub fn palette_code_bits_for(
        &self,
        pc: &PaletteCircuit,
        split_code_tax: bool,
    ) -> Result<f64, PaletteMdlError> {
        if self.palette_transfer_enabled && !self.axiom_library.is_empty() {
            let pal_bits = self
                .axiom_library
                .description_bits_with_tax(split_code_tax)?;
            let mapped = self.palette_circuit_over_library(pc);
            let (_, circ_bits) = palette_circuit_code_bits_with_tax(&mapped, split_code_tax)?;
            Ok(pal_bits + circ_bits)
        } else {
            let (pal_bits, circ_bits) = palette_circuit_code_bits_with_tax(pc, split_code_tax)?;
            Ok(pal_bits + circ_bits)
        }
    }

    /// Atomically splices a wake-discovered [`PaletteCircuit`] (preserving surviving nodes mapped
    /// by `old_to_new_nodes` and adding newly sprouted `MacroNode::Call` / wrapper primitives)
    /// into the live expanded `Circuit` and [`ActivePaletteRuntime`].
    ///
    /// Enforces disjoint per-call registers, preserves surviving live registers, optionally applies
    /// `primed_full_regs` for newly introduced registers, verifies bit-exact atomic-vs-expanded
    /// step parity before committing, aligns calls to [`AxiomLibrary`], and updates `active_call_count`
    /// and `last_active_tick` at `current_tick`.
    ///
    /// # Errors
    ///
    /// Returns [`SurgeryError`] if `old_to_new_nodes`, `next_palette_circuit`, `primed_full_regs`,
    /// disjoint-register verification, or atomic-vs-expanded parity checks fail.
    pub fn splice_macro_call_motif(
        &mut self,
        next_palette_circuit: PaletteCircuit,
        old_to_new_nodes: &[Option<NodeId>],
        primed_full_regs: Option<&[u64]>,
        current_tick: u64,
    ) -> Result<(), SurgeryError> {
        if old_to_new_nodes.len() != self.circuit.node_count() {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        verify_palette_circuit_disjoint_call_registers(&next_palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let expanded = expand_macros_to_primitives(&next_palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let compiled = expanded.compile()?;

        let mut next_flat_regs = match primed_full_regs {
            Some(primed) if primed.len() == compiled.total_registers() => primed.to_vec(),
            Some(_) => return Err(SurgeryError::InvalidNodeMapping),
            None => ScalarState::new(&compiled).registers().to_vec(),
        };
        let reg_map = register_mapping(
            &self.circuit,
            &expanded,
            &self.compiled,
            &compiled,
            old_to_new_nodes,
        );
        for (old_r, mapped_r) in reg_map.iter().enumerate() {
            if let Some(new_r) = mapped_r
                && old_r < self.state.registers().len()
                && *new_r < next_flat_regs.len()
            {
                next_flat_regs[*new_r] = self.state.registers()[old_r];
            }
        }

        // Verify atomic-vs-expanded step parity on a non-mutating probe before committing.
        let split_tax = self.economy.config().split_code_tax;
        let mut probe_rt = ActivePaletteRuntime::build_with_tax(
            next_palette_circuit.clone(),
            &next_flat_regs,
            split_tax,
        )?;
        let mut probe_state = ScalarState::new(&compiled);
        probe_state.set_registers(&compiled, &next_flat_regs)?;
        let num_in = usize::from(expanded.num_inputs());
        let num_out = usize::from(expanded.num_outputs());
        let mut atomic_out = vec![0u64; num_out];
        let mut expanded_out = vec![0u64; num_out];
        let probe_inputs = [
            vec![0u64; num_in],
            vec![expanded.width().normalize(1); num_in],
        ];
        for inp in &probe_inputs {
            probe_rt
                .step_atomic(inp, &mut atomic_out)
                .map_err(|_| SurgeryError::InvalidNodeMapping)?;
            probe_state
                .step(&compiled, inp, &mut expanded_out)
                .map_err(|_| SurgeryError::InvalidNodeMapping)?;
            if atomic_out != expanded_out {
                return Err(SurgeryError::InvalidNodeMapping);
            }
        }

        self.install_active_palette(
            next_palette_circuit,
            old_to_new_nodes,
            &next_flat_regs,
            current_tick,
        )
    }

    /// Atomically applies a Charter §4.3 macro promotion onto this [`EditableCircuit`].
    ///
    /// Preserves surviving node economies/reserves/juvenile timers via `old_to_new_nodes`, sets
    /// `next_flat_regs` (containing surviving registers AND independently verified per-call live
    /// state registers), builds isolated `MacroCallRuntime`s, and increments `structure_epoch`.
    pub fn apply_macro_promotion(
        &mut self,
        next_palette_circuit: PaletteCircuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_flat_regs: &[u64],
    ) -> Result<(), SurgeryError> {
        self.install_active_palette(
            next_palette_circuit,
            old_to_new_nodes,
            next_flat_regs,
            self.current_tick,
        )
    }

    /// Transactionally appends a verified Level-2+ hierarchical macro (`reuse_depth >= 2`) to
    /// [`AxiomLibrary`] and installs `next_palette_circuit` onto this [`EditableCircuit`].
    ///
    /// Strictly preserves `0..caller_id` callee indices, validates the resulting library via
    /// [`verify_axiom_library`], verifies disjoint per-call registers via
    /// [`verify_palette_circuit_disjoint_call_registers`], checks non-mutating atomic-vs-expanded
    /// shadow parity (`0` mismatches), and commits atomically via
    /// [`Self::install_active_palette`]. Any error leaves `self` completely unmutated.
    pub fn apply_hierarchical_macro_promotion(
        &mut self,
        next_palette_circuit: PaletteCircuit,
        new_macro_def: &MacroDef,
        hierarchical_body: &HierarchicalMacroBody,
        old_to_new_nodes: &[Option<NodeId>],
        next_flat_regs: &[u64],
    ) -> Result<usize, SurgeryError> {
        if !self.palette_transfer_enabled {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        if old_to_new_nodes.len() != self.circuit.node_count() {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        if new_macro_def.body.width() != self.circuit.width()
            || new_macro_def.wire_delay != self.circuit.wire_delay()
        {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        verify_palette_circuit_disjoint_call_registers(&next_palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let expanded = expand_macros_to_primitives(&next_palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let compiled = expanded.compile()?;
        if next_flat_regs.len() != compiled.total_registers() {
            return Err(SurgeryError::InvalidNodeMapping);
        }

        let split_tax = self.economy.config().split_code_tax;
        let mut next_lib = self.axiom_library.clone();
        next_lib.split_code_tax = split_tax;
        next_lib
            .validate_acyclic()
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;

        let expected_caller_id = next_lib.len();
        let caller_id = next_lib
            .push_verified_hierarchical(
                new_macro_def.name.clone(),
                new_macro_def.body.width(),
                new_macro_def.input_arity,
                new_macro_def.output_arity,
                new_macro_def.wire_delay,
                hierarchical_body.nodes.clone(),
                hierarchical_body.edges.clone(),
                None,
                self.current_tick,
            )
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        if caller_id != expected_caller_id {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        let pushed_entry = next_lib
            .entries
            .get(caller_id)
            .ok_or(SurgeryError::InvalidNodeMapping)?;
        if pushed_entry.reuse_depth < 2 || pushed_entry.def != *new_macro_def {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        verify_axiom_library(&next_lib, ProofBudget::default())
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;

        // Align next_palette_circuit onto `next_lib` without creating unverified Level-1 entries.
        let mut pc_to_lib = Vec::with_capacity(next_palette_circuit.palette.len());
        for (pc_idx, def) in next_palette_circuit.palette.iter().enumerate() {
            if next_lib.entries.get(pc_idx).is_some_and(|e| &e.def == def) {
                pc_to_lib.push(pc_idx);
            } else if let Some(lib_idx) = next_lib.entries.iter().position(|e| &e.def == def) {
                pc_to_lib.push(lib_idx);
            } else {
                return Err(SurgeryError::InvalidNodeMapping);
            }
        }
        let mut probe_pc = next_palette_circuit.clone();
        for mn in &mut probe_pc.nodes {
            if let MacroNode::Call { macro_id } = mn {
                *macro_id = *pc_to_lib
                    .get(*macro_id)
                    .ok_or(SurgeryError::InvalidNodeMapping)?;
            }
        }
        probe_pc.palette = next_lib.level0_palette_defs();

        // Non-mutating atomic-vs-expanded shadow parity probe before touching `self`.
        let mut probe_rt =
            ActivePaletteRuntime::build_with_tax(probe_pc, next_flat_regs, split_tax)?;
        let mut probe_state = ScalarState::new(&compiled);
        probe_state.set_registers(&compiled, next_flat_regs)?;
        let num_in = usize::from(expanded.num_inputs());
        let num_out = usize::from(expanded.num_outputs());
        let mut atomic_out = vec![0u64; num_out];
        let mut expanded_out = vec![0u64; num_out];
        let probe_inputs = [
            vec![0u64; num_in],
            vec![expanded.width().normalize(1); num_in],
        ];
        for inp in &probe_inputs {
            probe_rt
                .step_atomic(inp, &mut atomic_out)
                .map_err(|_| SurgeryError::InvalidNodeMapping)?;
            probe_state
                .step(&compiled, inp, &mut expanded_out)
                .map_err(|_| SurgeryError::InvalidNodeMapping)?;
            if atomic_out != expanded_out {
                return Err(SurgeryError::InvalidNodeMapping);
            }
        }

        self.install_active_palette_with_library(
            next_palette_circuit,
            old_to_new_nodes,
            next_flat_regs,
            self.current_tick,
            Some(next_lib),
        )?;
        Ok(caller_id)
    }

    /// Installs an active promoted [`PaletteCircuit`] and synchronizes the persistent
    /// [`AxiomLibrary`] at `current_tick` when `palette_transfer_enabled` is `true`.
    pub fn install_active_palette(
        &mut self,
        next_palette_circuit: PaletteCircuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_flat_regs: &[u64],
        current_tick: u64,
    ) -> Result<(), SurgeryError> {
        self.install_active_palette_with_library(
            next_palette_circuit,
            old_to_new_nodes,
            next_flat_regs,
            current_tick,
            None,
        )
    }

    fn install_active_palette_with_library(
        &mut self,
        next_palette_circuit: PaletteCircuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_flat_regs: &[u64],
        current_tick: u64,
        prebuilt_lib: Option<AxiomLibrary>,
    ) -> Result<(), SurgeryError> {
        if old_to_new_nodes.len() != self.circuit.node_count() {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        let expanded = expand_macros_to_primitives(&next_palette_circuit)
            .map_err(|_| SurgeryError::InvalidNodeMapping)?;
        let compiled = expanded.compile()?;
        if next_flat_regs.len() != compiled.total_registers() {
            return Err(SurgeryError::InvalidNodeMapping);
        }

        let mut seen = vec![false; expanded.node_count()];
        for &mapped in old_to_new_nodes.iter().flatten() {
            let Some(slot) = seen.get_mut(mapped.index()) else {
                return Err(SurgeryError::InvalidNodeMapping);
            };
            if *slot {
                return Err(SurgeryError::InvalidNodeMapping);
            }
            *slot = true;
        }

        let reg_map = register_mapping(
            &self.circuit,
            &expanded,
            &self.compiled,
            &compiled,
            old_to_new_nodes,
        );
        let node_mapping: Vec<Option<usize>> = old_to_new_nodes
            .iter()
            .map(|mapped| mapped.map(NodeId::index))
            .collect();
        let economy = self.economy.remap_structure(
            &node_mapping,
            expanded.node_count(),
            &reg_map,
            compiled.total_registers(),
        )?;

        let mut state = ScalarState::new(&compiled);
        state.set_registers(&compiled, next_flat_regs)?;
        let split_tax = self.economy.config().split_code_tax;

        if self.palette_transfer_enabled {
            let effective_tick = self.current_tick.max(current_tick);
            let strict_prebuilt = prebuilt_lib.is_some();
            let mut next_lib = prebuilt_lib.unwrap_or_else(|| self.axiom_library.clone());
            next_lib.split_code_tax = split_tax;
            let mut pc_to_lib = Vec::with_capacity(next_palette_circuit.palette.len());
            for (pc_idx, def) in next_palette_circuit.palette.iter().enumerate() {
                if next_lib.entries.get(pc_idx).is_some_and(|e| &e.def == def) {
                    pc_to_lib.push(pc_idx);
                } else if let Some(lib_idx) = next_lib.entries.iter().position(|e| &e.def == def) {
                    pc_to_lib.push(lib_idx);
                } else if strict_prebuilt {
                    return Err(SurgeryError::InvalidNodeMapping);
                } else {
                    let lib_idx = next_lib.entries.len();
                    next_lib.entries.push(AxiomEntry::from_level1(
                        def.clone(),
                        None,
                        effective_tick,
                    ));
                    pc_to_lib.push(lib_idx);
                }
            }
            let mut aligned_pc = next_palette_circuit;
            for mn in &mut aligned_pc.nodes {
                if let MacroNode::Call { macro_id } = mn {
                    *macro_id = *pc_to_lib
                        .get(*macro_id)
                        .ok_or(SurgeryError::InvalidNodeMapping)?;
                }
            }
            aligned_pc.palette = next_lib.level0_palette_defs();
            let mut next_rt =
                ActivePaletteRuntime::build_with_tax(aligned_pc, next_flat_regs, split_tax)?;
            let pal_bits = next_lib
                .description_bits_with_tax(split_tax)
                .unwrap_or_else(|_| next_rt.palette_bits());
            next_rt.set_palette_bits(pal_bits);

            self.current_tick = effective_tick;
            self.axiom_library = next_lib;
            self.circuit = expanded;
            self.compiled = compiled;
            self.state = state;
            self.economy = economy;
            self.palette_runtime = Some(next_rt);
            self.sync_library_usage_from_runtime(effective_tick, true);
            self.structure_epoch = self.structure_epoch.wrapping_add(1);
            Ok(())
        } else {
            let next_rt = ActivePaletteRuntime::build_with_tax(
                next_palette_circuit,
                next_flat_regs,
                split_tax,
            )?;

            self.circuit = expanded;
            self.compiled = compiled;
            self.state = state;
            self.economy = economy;
            self.palette_runtime = Some(next_rt);
            self.structure_epoch = self.structure_epoch.wrapping_add(1);
            Ok(())
        }
    }

    /// Validates a transferred [`AxiomLibrary`] for DAG acyclicity, Level-0 expansion
    /// equivalence, disjoint call registers, and `(width, wire_delay)` mode compatibility.
    pub fn validate_transferred_axiom_library(
        width: crate::substrate::Width,
        wire_delay: WireDelayMode,
        library: &AxiomLibrary,
    ) -> Result<(), GrowthError> {
        library
            .validate_acyclic()
            .map_err(|e| GrowthError::InvalidAxiomLibrary(e.to_string()))?;
        for (idx, entry) in library.entries.iter().enumerate() {
            if entry.def.body.width() != width || entry.def.wire_delay != wire_delay {
                return Err(GrowthError::InvalidAxiomLibrary(format!(
                    "axiom {idx} ({:?}, {:?}) mismatches target ({width:?}, {wire_delay:?})",
                    entry.def.body.width(),
                    entry.def.wire_delay,
                )));
            }
        }
        verify_axiom_library(library, ProofBudget::default())
            .map_err(GrowthError::InvalidAxiomLibrary)?;
        Ok(())
    }

    /// Validates and installs an immutable transferred [`AxiomLibrary`] onto a fresh circuit
    /// (`clone_for_transfer` with `last_active_tick = 0`), enabling `palette_transfer_enabled`
    /// and pricing exact `L(palette)` bits from tick `0`.
    pub fn install_transferred_axiom_library(
        &mut self,
        lib: AxiomLibrary,
    ) -> Result<(), GrowthError> {
        Self::validate_transferred_axiom_library(
            self.circuit.width(),
            self.circuit.wire_delay(),
            &lib,
        )?;
        self.install_validated_axiom_library(lib)
    }

    pub(crate) fn install_validated_axiom_library(
        &mut self,
        lib: AxiomLibrary,
    ) -> Result<(), GrowthError> {
        if self.palette_runtime.is_some() {
            return Err(GrowthError::InvalidAxiomLibrary(
                "cannot install transferred axiom library over an active palette runtime"
                    .to_owned(),
            ));
        }
        let mut transferred = lib.clone_for_transfer(None);
        transferred.split_code_tax = self.economy.config().split_code_tax;
        self.palette_transfer_enabled = true;
        self.axiom_library = transferred;
        self.current_tick = 0;
        Ok(())
    }

    /// Retires unused axioms idle for at least `w_obs` ticks (`active_call_count == 0` and zero
    /// surviving Level-2 dependents), remaps surviving `MacroNode::Call` IDs in
    /// [`ActivePaletteRuntime`], and returns `(retired_count, reclaimed_bits)`.
    pub fn retire_unused_axioms(&mut self, current_tick: u64, w_obs: u64) -> (usize, f64) {
        self.current_tick = self.current_tick.max(current_tick);
        if !self.palette_transfer_enabled || self.axiom_library.is_empty() {
            return (0, 0.0);
        }
        let split_tax = self.economy.config().split_code_tax;
        // Refresh active_call_count from the live palette runtime before retirement checks, without
        // bumping last_active_tick on idle entries.
        self.sync_library_usage_from_runtime(current_tick, true);

        let rt_to_lib_old: Vec<usize> = self
            .palette_runtime
            .as_ref()
            .map(|rt| {
                rt.palette_circuit
                    .palette
                    .iter()
                    .map(|def| {
                        self.axiom_library
                            .entries
                            .iter()
                            .position(|e| &e.def == def)
                            .unwrap_or(usize::MAX)
                    })
                    .collect()
            })
            .unwrap_or_default();

        let (retired_count, reclaimed_bits, old_to_new) = self
            .axiom_library
            .retire_unused_axioms_with_remapping(current_tick, w_obs, split_tax);
        if retired_count == 0 {
            return (0, 0.0);
        }

        if let Some(ref rt) = self.palette_runtime {
            let mut next_pc = rt.palette_circuit.clone();
            let mut has_calls = false;
            for mn in &mut next_pc.nodes {
                if let MacroNode::Call { macro_id } = mn {
                    let old_lib_id = rt_to_lib_old.get(*macro_id).copied().unwrap_or(*macro_id);
                    let new_lib_id = old_to_new
                        .get(old_lib_id)
                        .and_then(|opt| *opt)
                        .expect("active call entry cannot be retired");
                    *macro_id = new_lib_id;
                    has_calls = true;
                }
            }
            if has_calls {
                next_pc.palette = self.axiom_library.level0_palette_defs();
                if let Ok(mut next_rt) =
                    ActivePaletteRuntime::build_with_tax(next_pc, self.state.registers(), split_tax)
                {
                    let pal_bits = self
                        .axiom_library
                        .description_bits_with_tax(split_tax)
                        .unwrap_or_else(|_| next_rt.palette_bits());
                    next_rt.set_palette_bits(pal_bits);
                    self.palette_runtime = Some(next_rt);
                }
            } else {
                self.palette_runtime = None;
            }
        }

        (retired_count, reclaimed_bits)
    }

    /// Current node reserves, null models, and register ancestry.
    #[must_use]
    pub const fn economy(&self) -> &EconomyState {
        &self.economy
    }

    /// Mutable node economy for online tick accounting.
    pub fn economy_mut(&mut self) -> &mut EconomyState {
        &mut self.economy
    }

    /// Registers an internal comparator `EQZ(SUB(primary, alt))` on this circuit and initializes
    /// its wake scorer from `target_port`'s current wake null model.
    pub fn register_comparator(
        &mut self,
        sub_node: NodeId,
        eqz_node: NodeId,
        target_port: u16,
        primary_channel_mask: u64,
        alt_channel_mask: u64,
    ) -> Result<usize, SurgeryError> {
        let valid_prims = matches!(
            self.circuit.nodes().get(sub_node.index()),
            Some(Primitive::Sub)
        ) && matches!(
            self.circuit.nodes().get(eqz_node.index()),
            Some(Primitive::Eqz)
        );
        if !valid_prims {
            return Err(SurgeryError::Economy(EconomyError::DimensionMismatch));
        }
        Ok(self.economy.register_comparator(
            sub_node,
            eqz_node,
            target_port,
            primary_channel_mask,
            alt_channel_mask,
        )?)
    }

    /// Returns the substrate `(sub_node, eqz_node)` pairs for all registered comparators.
    #[must_use]
    pub fn comparator_targets(&self) -> Vec<ComparatorTarget> {
        self.economy
            .comparators()
            .iter()
            .map(crate::structural::economy::ComparatorSite::target)
            .collect()
    }

    /// Applies a graph edit and installs the supplied exact old-to-new node mapping.
    ///
    /// The edit is transactional: any compilation or remapping failure leaves this
    /// `EditableCircuit` unchanged. Nodes omitted from the map are treated as new.
    pub fn edit<F>(&mut self, edit: F) -> Result<Vec<Option<NodeId>>, SurgeryError>
    where
        F: FnOnce(&mut Circuit) -> Result<Vec<Option<NodeId>>, SurgeryError>,
    {
        let mut staged = self.circuit.clone();
        let old_to_new = edit(&mut staged)?;
        self.recompile_preserving_state(staged, &old_to_new)?;
        Ok(old_to_new)
    }

    /// Recompiles `circuit`, preserving state for each explicitly mapped surviving node and edge.
    pub fn recompile_preserving_state(
        &mut self,
        circuit: Circuit,
        old_to_new_nodes: &[Option<NodeId>],
    ) -> Result<(), SurgeryError> {
        if old_to_new_nodes.len() != self.circuit.node_count() {
            return Err(SurgeryError::InvalidNodeMapping);
        }
        let mut seen = vec![false; circuit.node_count()];
        for &mapped in old_to_new_nodes.iter().flatten() {
            let Some(slot) = seen.get_mut(mapped.index()) else {
                return Err(SurgeryError::InvalidNodeMapping);
            };
            if *slot {
                return Err(SurgeryError::InvalidNodeMapping);
            }
            *slot = true;
        }
        let compiled = circuit.compile()?;
        let register_mapping = register_mapping(
            &self.circuit,
            &circuit,
            &self.compiled,
            &compiled,
            old_to_new_nodes,
        );
        let mut registers = ScalarState::new(&compiled).registers().to_vec();
        for (old, mapped) in register_mapping.iter().enumerate() {
            if let Some(new) = mapped {
                registers[*new] = self.state.registers()[old];
            }
        }
        let mut state = ScalarState::new(&compiled);
        state.set_registers(&compiled, &registers)?;
        let node_mapping: Vec<Option<usize>> = old_to_new_nodes
            .iter()
            .map(|mapped| mapped.map(NodeId::index))
            .collect();
        let economy = self.economy.remap_structure(
            &node_mapping,
            circuit.node_count(),
            &register_mapping,
            compiled.total_registers(),
        )?;

        if self.palette_transfer_enabled {
            let (next_palette, canonical_circuit) =
                self.remap_palette_preserving_transfer(&circuit, old_to_new_nodes, &registers);
            if let Some(canon_circ) = canonical_circuit {
                let canon_compiled = canon_circ.compile()?;
                let canon_reg_map = self::register_mapping(
                    &self.circuit,
                    &canon_circ,
                    &self.compiled,
                    &canon_compiled,
                    old_to_new_nodes,
                );
                let mut canon_regs = ScalarState::new(&canon_compiled).registers().to_vec();
                for (old, mapped) in canon_reg_map.iter().enumerate() {
                    if let Some(new) = mapped {
                        canon_regs[*new] = self.state.registers()[old];
                    }
                }
                let mut canon_state = ScalarState::new(&canon_compiled);
                canon_state.set_registers(&canon_compiled, &canon_regs)?;
                let canon_econ = self.economy.remap_structure(
                    &node_mapping,
                    canon_circ.node_count(),
                    &canon_reg_map,
                    canon_compiled.total_registers(),
                )?;
                let split_tax = canon_econ.config().split_code_tax;
                let rebuilt_rt = next_palette.and_then(|rt| {
                    let mut built = ActivePaletteRuntime::build_with_tax(
                        rt.palette_circuit,
                        &canon_regs,
                        split_tax,
                    )
                    .ok()?;
                    if !self.axiom_library.is_empty() {
                        let pal_bits = self
                            .axiom_library
                            .description_bits_with_tax(split_tax)
                            .unwrap_or_else(|_| built.palette_bits());
                        built.set_palette_bits(pal_bits);
                    }
                    Some(built)
                });
                self.circuit = canon_circ;
                self.compiled = canon_compiled;
                self.state = canon_state;
                self.economy = canon_econ;
                self.palette_runtime = rebuilt_rt;
            } else {
                self.circuit = circuit;
                self.compiled = compiled;
                self.state = state;
                self.economy = economy;
                self.palette_runtime = next_palette;
            }
            self.sync_library_usage_from_runtime(self.current_tick, true);
        } else {
            let next_palette = self.remap_or_retire_palette(&circuit, old_to_new_nodes, &registers);
            self.circuit = circuit;
            self.compiled = compiled;
            self.state = state;
            self.economy = economy;
            self.palette_runtime = next_palette;
        }
        self.structure_epoch = self.structure_epoch.wrapping_add(1);
        Ok(())
    }

    fn palette_circuit_over_library(&self, pc: &PaletteCircuit) -> PaletteCircuit {
        let mut mapped = pc.clone();
        for mn in &mut mapped.nodes {
            if let MacroNode::Call { macro_id } = mn
                && let Some(def) = pc.palette.get(*macro_id)
                && let Some(lib_idx) = self
                    .axiom_library
                    .entries
                    .iter()
                    .position(|e| &e.def == def)
            {
                *macro_id = lib_idx;
            }
        }
        mapped.palette = self.axiom_library.level0_palette_defs();
        mapped
    }

    fn sync_library_usage_from_runtime(&mut self, effective_tick: u64, bump_active_tick: bool) {
        if !self.palette_transfer_enabled || self.axiom_library.is_empty() {
            return;
        }
        let n = self.axiom_library.entries.len();
        let mut counts = vec![0usize; n];
        if let Some(ref rt) = self.palette_runtime {
            for &mn in &rt.palette_circuit.nodes {
                if let MacroNode::Call { macro_id } = mn
                    && let Some(def) = rt.palette_circuit.palette.get(macro_id)
                {
                    let lib_idx = if self
                        .axiom_library
                        .entries
                        .get(macro_id)
                        .is_some_and(|e| &e.def == def)
                    {
                        Some(macro_id)
                    } else {
                        self.axiom_library
                            .entries
                            .iter()
                            .position(|e| &e.def == def)
                    };
                    if let Some(idx) = lib_idx {
                        counts[idx] += 1;
                    }
                }
            }
        }
        let mut transitively_used = vec![false; n];
        for (idx, count) in counts.iter().copied().enumerate() {
            self.axiom_library.entries[idx].active_call_count = count;
            if count > 0 {
                transitively_used[idx] = true;
            }
        }
        for caller_id in (0..n).rev() {
            if transitively_used[caller_id]
                && let Some(ref hb) = self.axiom_library.entries[caller_id].hierarchical_body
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
        for (idx, entry) in self.axiom_library.entries.iter_mut().enumerate() {
            if transitively_used[idx] {
                if bump_active_tick {
                    entry.last_active_tick = entry.last_active_tick.max(effective_tick);
                }
                entry.idle_since_tick = None;
            } else {
                entry.idle_since_tick.get_or_insert(effective_tick);
            }
        }
    }

    fn remap_palette_preserving_transfer(
        &self,
        next_circuit: &Circuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_regs: &[u64],
    ) -> (Option<ActivePaletteRuntime>, Option<Circuit>) {
        struct IntactCall {
            base: usize,
            body_len: usize,
            macro_id: usize,
            in_sinks: Vec<(NodeId, u8, u16)>,
            out_srcs: Vec<(NodeId, u8, u16)>,
            expected_internal: Vec<Edge>,
        }

        enum ExpToPnode {
            Prim(NodeId),
            Call { pnode: NodeId, call_idx: usize },
        }

        let Some(ref rt) = self.palette_runtime else {
            return (None, None);
        };
        let old_pc = &rt.palette_circuit;
        let use_lib_palette = !self.axiom_library.is_empty();
        let mut intact_calls: Vec<IntactCall> = Vec::new();
        let mut exp_cursor = 0usize;

        for &mnode in &old_pc.nodes {
            match mnode {
                MacroNode::Primitive(_) => {
                    exp_cursor += 1;
                }
                MacroNode::Call { macro_id } => {
                    let Some(def) = old_pc.palette.get(macro_id) else {
                        return (None, None);
                    };
                    let body = &def.body;
                    let body_len = body.node_count();
                    let old_start = exp_cursor;
                    exp_cursor += body_len;

                    let mut new_exp_nodes = Vec::with_capacity(body_len);
                    let mut all_survived = true;
                    for k in 0..body_len {
                        let Some(new_id) = old_to_new_nodes.get(old_start + k).copied().flatten()
                        else {
                            all_survived = false;
                            break;
                        };
                        new_exp_nodes.push(new_id);
                    }
                    if !all_survived || new_exp_nodes.is_empty() {
                        continue;
                    }
                    let base = new_exp_nodes[0].index();
                    if !new_exp_nodes
                        .iter()
                        .enumerate()
                        .all(|(k, nid)| nid.index() == base + k)
                    {
                        continue;
                    }
                    if !(0..body_len)
                        .all(|k| next_circuit.nodes().get(base + k) == Some(&body.nodes()[k]))
                    {
                        continue;
                    }

                    let mut in_sinks: Vec<Option<(NodeId, u8, u16)>> =
                        vec![None; usize::from(def.input_arity)];
                    let mut out_srcs: Vec<Option<(NodeId, u8, u16)>> =
                        vec![None; usize::from(def.output_arity)];
                    let mut expected_internal = Vec::new();
                    let mut passthrough = false;
                    for edge in body.edges() {
                        match (edge.src, edge.dst) {
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                expected_internal.push(Edge {
                                    src: SignalSource::NodeOut {
                                        node: NodeId((base + s.index()) as u32),
                                        port: sp,
                                    },
                                    dst: SignalSink::NodeIn {
                                        node: NodeId((base + d.index()) as u32),
                                        port: dp,
                                    },
                                    hops: edge.hops,
                                });
                            }
                            (
                                SignalSource::BoundaryIn(in_p),
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                in_sinks[usize::from(in_p)] =
                                    Some((NodeId((base + d.index()) as u32), dp, edge.hops));
                            }
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::BoundaryOut(out_p),
                            ) => {
                                out_srcs[usize::from(out_p)] =
                                    Some((NodeId((base + s.index()) as u32), sp, edge.hops));
                            }
                            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                                passthrough = true;
                                break;
                            }
                        }
                    }
                    if passthrough
                        || in_sinks.iter().any(Option::is_none)
                        || out_srcs.iter().any(Option::is_none)
                    {
                        continue;
                    }
                    let in_sinks: Vec<(NodeId, u8, u16)> =
                        in_sinks.into_iter().map(Option::unwrap).collect();
                    let out_srcs: Vec<(NodeId, u8, u16)> =
                        out_srcs.into_iter().map(Option::unwrap).collect();

                    // Verify every internal body edge is untouched and no external edge taps or
                    // injects into non-interface pins of `[base..base + body_len)`.
                    let call_range = base..(base + body_len);
                    let all_internal_present = expected_internal
                        .iter()
                        .all(|exp_e| next_circuit.edges().contains(exp_e));
                    if !all_internal_present {
                        continue;
                    }
                    let mut boundary_intact = true;
                    for edge in next_circuit.edges() {
                        let src_in = matches!(
                            edge.src,
                            SignalSource::NodeOut { node, .. } if call_range.contains(&node.index())
                        );
                        let dst_in = matches!(
                            edge.dst,
                            SignalSink::NodeIn { node, .. } if call_range.contains(&node.index())
                        );
                        if src_in && dst_in {
                            if !expected_internal.contains(edge) {
                                boundary_intact = false;
                                break;
                            }
                        } else if dst_in {
                            let SignalSink::NodeIn { node, port } = edge.dst else {
                                unreachable!();
                            };
                            let matched = in_sinks.iter().any(|&(in_n, in_p, in_hops)| {
                                in_n == node
                                    && in_p == port
                                    && (next_circuit.wire_delay() != WireDelayMode::TicksPerHop
                                        || edge.hops > in_hops.saturating_sub(1))
                            });
                            if !matched {
                                boundary_intact = false;
                                break;
                            }
                        } else if src_in {
                            let SignalSource::NodeOut { node, port } = edge.src else {
                                unreachable!();
                            };
                            let matched = out_srcs.iter().any(|&(out_n, out_p, out_hops)| {
                                out_n == node
                                    && out_p == port
                                    && (next_circuit.wire_delay() != WireDelayMode::TicksPerHop
                                        || edge.hops > out_hops.saturating_sub(1))
                            });
                            if !matched {
                                boundary_intact = false;
                                break;
                            }
                        }
                    }
                    if !boundary_intact {
                        continue;
                    }

                    let resolved_macro_id = if use_lib_palette {
                        if self
                            .axiom_library
                            .entries
                            .get(macro_id)
                            .is_some_and(|e| &e.def == def)
                        {
                            macro_id
                        } else if let Some(idx) = self
                            .axiom_library
                            .entries
                            .iter()
                            .position(|e| &e.def == def)
                        {
                            idx
                        } else {
                            continue;
                        }
                    } else {
                        macro_id
                    };

                    intact_calls.push(IntactCall {
                        base,
                        body_len,
                        macro_id: resolved_macro_id,
                        in_sinks,
                        out_srcs,
                        expected_internal,
                    });
                }
            }
        }

        if intact_calls.is_empty() {
            return (None, None);
        }
        intact_calls.sort_unstable_by_key(|c| c.base);

        let n_next = next_circuit.node_count();
        let mut exp_to_pnode: Vec<Option<ExpToPnode>> = Vec::with_capacity(n_next);
        exp_to_pnode.resize_with(n_next, || None);
        let mut cand_nodes = Vec::new();
        let mut call_cursor = 0usize;
        let mut nid = 0usize;

        while nid < n_next {
            if let Some(call_idx) = (call_cursor < intact_calls.len()
                && intact_calls[call_cursor].base == nid)
                .then_some(call_cursor)
            {
                let call = &intact_calls[call_idx];
                let pnode = NodeId(cand_nodes.len() as u32);
                cand_nodes.push(MacroNode::Call {
                    macro_id: call.macro_id,
                });
                for k in 0..call.body_len {
                    exp_to_pnode[nid + k] = Some(ExpToPnode::Call { pnode, call_idx });
                }
                nid += call.body_len;
                call_cursor += 1;
            } else {
                let pnode = NodeId(cand_nodes.len() as u32);
                cand_nodes.push(MacroNode::Primitive(next_circuit.nodes()[nid]));
                exp_to_pnode[nid] = Some(ExpToPnode::Prim(pnode));
                nid += 1;
            }
        }

        let mut cand_edges = Vec::new();
        for edge in next_circuit.edges() {
            let is_call_internal = match (edge.src, edge.dst) {
                (SignalSource::NodeOut { node: sn, .. }, SignalSink::NodeIn { node: dn, .. }) => {
                    matches!(
                        (exp_to_pnode.get(sn.index()), exp_to_pnode.get(dn.index())),
                        (
                            Some(Some(ExpToPnode::Call { call_idx: c1, .. })),
                            Some(Some(ExpToPnode::Call { call_idx: c2, .. }))
                        ) if c1 == c2
                    ) && intact_calls
                        .iter()
                        .any(|c| c.expected_internal.contains(edge))
                }
                _ => false,
            };
            if is_call_internal {
                continue;
            }

            let (new_src, src_extra_hops) = match edge.src {
                SignalSource::BoundaryIn(p) => (SignalSource::BoundaryIn(p), 0u16),
                SignalSource::NodeOut { node, port } => {
                    let Some(Some(mapped)) = exp_to_pnode.get(node.index()) else {
                        return (None, None);
                    };
                    match mapped {
                        ExpToPnode::Prim(pnode) => {
                            (SignalSource::NodeOut { node: *pnode, port }, 0u16)
                        }
                        ExpToPnode::Call { pnode, call_idx } => {
                            let Some((out_p, &(_, _, out_hops))) = intact_calls[*call_idx]
                                .out_srcs
                                .iter()
                                .enumerate()
                                .find(|&(_, &(on, op, _))| on == node && op == port)
                            else {
                                return (None, None);
                            };
                            (
                                SignalSource::NodeOut {
                                    node: *pnode,
                                    port: out_p as u8,
                                },
                                out_hops,
                            )
                        }
                    }
                }
            };

            let (new_dst, dst_extra_hops) = match edge.dst {
                SignalSink::BoundaryOut(p) => (SignalSink::BoundaryOut(p), 0u16),
                SignalSink::NodeIn { node, port } => {
                    let Some(Some(mapped)) = exp_to_pnode.get(node.index()) else {
                        return (None, None);
                    };
                    match mapped {
                        ExpToPnode::Prim(pnode) => {
                            (SignalSink::NodeIn { node: *pnode, port }, 0u16)
                        }
                        ExpToPnode::Call { pnode, call_idx } => {
                            let Some((in_p, &(_, _, in_hops))) = intact_calls[*call_idx]
                                .in_sinks
                                .iter()
                                .enumerate()
                                .find(|&(_, &(in_n, in_p, _))| in_n == node && in_p == port)
                            else {
                                return (None, None);
                            };
                            (
                                SignalSink::NodeIn {
                                    node: *pnode,
                                    port: in_p as u8,
                                },
                                in_hops,
                            )
                        }
                    }
                }
            };

            let host_hops = match next_circuit.wire_delay() {
                WireDelayMode::Combinational => 0,
                WireDelayMode::TicksPerHop => edge
                    .hops
                    .saturating_sub(src_extra_hops.saturating_sub(1))
                    .saturating_sub(dst_extra_hops.saturating_sub(1))
                    .max(1),
            };
            cand_edges.push(Edge {
                src: new_src,
                dst: new_dst,
                hops: host_hops,
            });
        }

        let palette_defs = if use_lib_palette {
            self.axiom_library.level0_palette_defs()
        } else {
            old_pc.palette.clone()
        };
        let cand_pc = PaletteCircuit {
            width: next_circuit.width(),
            num_inputs: next_circuit.num_inputs(),
            num_outputs: next_circuit.num_outputs(),
            wire_delay: next_circuit.wire_delay(),
            palette: palette_defs,
            nodes: cand_nodes,
            edges: cand_edges,
        };
        let Ok(expanded) = expand_macros_to_primitives(&cand_pc) else {
            return (None, None);
        };
        let split_tax = self.economy.config().split_code_tax;
        if &expanded == next_circuit {
            let Ok(mut built) = ActivePaletteRuntime::build_with_tax(cand_pc, next_regs, split_tax)
            else {
                return (None, None);
            };
            if use_lib_palette {
                let pal_bits = self
                    .axiom_library
                    .description_bits_with_tax(split_tax)
                    .unwrap_or_else(|_| built.palette_bits());
                built.set_palette_bits(pal_bits);
            }
            return (Some(built), None);
        }
        if circuits_differ_only_in_edge_order(&expanded, next_circuit) {
            let dummy_regs = vec![0u64; expanded.compile().map_or(0, |c| c.total_registers())];
            let Ok(built) = ActivePaletteRuntime::build_with_tax(cand_pc, &dummy_regs, split_tax)
            else {
                return (None, None);
            };
            return (Some(built), Some(expanded));
        }
        (None, None)
    }

    fn remap_or_retire_palette(
        &self,
        next_circuit: &Circuit,
        old_to_new_nodes: &[Option<NodeId>],
        next_regs: &[u64],
    ) -> Option<ActivePaletteRuntime> {
        let rt = self.palette_runtime.as_ref()?;
        let old_pc = &rt.palette_circuit;
        let mut next_nodes = Vec::with_capacity(old_pc.nodes.len());
        let mut kept_old_to_new_pnode: Vec<Option<usize>> = vec![None; old_pc.nodes.len()];
        let mut exp_cursor = 0usize;
        for (p_idx, &mnode) in old_pc.nodes.iter().enumerate() {
            match mnode {
                MacroNode::Primitive(_) => {
                    let old_exp = NodeId(exp_cursor as u32);
                    exp_cursor += 1;
                    if let Some(new_exp) = old_to_new_nodes[old_exp.index()] {
                        kept_old_to_new_pnode[p_idx] = Some(next_nodes.len());
                        next_nodes
                            .push(MacroNode::Primitive(next_circuit.nodes()[new_exp.index()]));
                    }
                }
                MacroNode::Call { macro_id } => {
                    let body = &old_pc.palette[macro_id].body;
                    let body_len = body.node_count();
                    let old_exp_nodes: Vec<NodeId> = (exp_cursor..(exp_cursor + body_len))
                        .map(|i| NodeId(i as u32))
                        .collect();
                    exp_cursor += body_len;

                    // Verify every node in the call survived in identical order with untouched internals.
                    let all_survived = old_exp_nodes
                        .iter()
                        .all(|&n| old_to_new_nodes[n.index()].is_some());
                    if !all_survived {
                        return None;
                    }
                    let new_exp_nodes: Vec<NodeId> = old_exp_nodes
                        .iter()
                        .map(|n| old_to_new_nodes[n.index()].expect("checked"))
                        .collect();
                    let expected_base = new_exp_nodes[0].index();
                    let contiguous = new_exp_nodes
                        .iter()
                        .enumerate()
                        .all(|(k, nid)| nid.index() == expected_base + k);
                    if !contiguous {
                        return None;
                    }
                    let same_prims = old_exp_nodes.iter().zip(&new_exp_nodes).all(|(o, n)| {
                        self.circuit.nodes()[o.index()] == next_circuit.nodes()[n.index()]
                    });
                    if !same_prims {
                        return None;
                    }
                    kept_old_to_new_pnode[p_idx] = Some(next_nodes.len());
                    next_nodes.push(MacroNode::Call { macro_id });
                }
            }
        }
        // If new nodes were appended (sprouted) outside calls, retire cleanly onto flat primitives so
        // `next_circuit` edges stay authoritative; if only excisions occurred outside calls, preserve.
        if next_circuit.node_count() != exp_cursor
            && next_nodes
                .iter()
                .all(|n| !matches!(n, MacroNode::Call { .. }))
        {
            return None;
        }
        let any_calls = next_nodes
            .iter()
            .any(|n| matches!(n, MacroNode::Call { .. }));
        if !any_calls {
            return None;
        }
        let mut next_edges = Vec::new();
        for edge in &old_pc.edges {
            let new_src = match edge.src {
                SignalSource::BoundaryIn(p) => SignalSource::BoundaryIn(p),
                SignalSource::NodeOut { node, port } => {
                    let new_p = kept_old_to_new_pnode.get(node.index()).copied().flatten()?;
                    SignalSource::NodeOut {
                        node: NodeId(new_p as u32),
                        port,
                    }
                }
            };
            let new_dst = match edge.dst {
                SignalSink::BoundaryOut(p) => SignalSink::BoundaryOut(p),
                SignalSink::NodeIn { node, port } => {
                    let new_p = kept_old_to_new_pnode.get(node.index()).copied().flatten()?;
                    SignalSink::NodeIn {
                        node: NodeId(new_p as u32),
                        port,
                    }
                }
            };
            next_edges.push(crate::substrate::Edge {
                src: new_src,
                dst: new_dst,
                hops: edge.hops,
            });
        }
        let cand_pc = PaletteCircuit {
            width: next_circuit.width(),
            num_inputs: next_circuit.num_inputs(),
            num_outputs: next_circuit.num_outputs(),
            wire_delay: next_circuit.wire_delay(),
            palette: old_pc.palette.clone(),
            nodes: next_nodes,
            edges: next_edges,
        };
        if expand_macros_to_primitives(&cand_pc).ok().as_ref() != Some(next_circuit) {
            return None;
        }
        let any_calls = cand_pc
            .nodes
            .iter()
            .any(|n| matches!(n, MacroNode::Call { .. }));
        if !any_calls {
            return None;
        }
        ActivePaletteRuntime::build(cand_pc, next_regs).ok()
    }
}

fn edge_sort_key(e: &Edge) -> (u8, u32, u8, u8, u32, u8, u16) {
    let (sk, sn, sp) = match e.src {
        SignalSource::BoundaryIn(p) => (0, u32::from(p), 0),
        SignalSource::NodeOut { node, port } => (1, node.0, port),
    };
    let (dk, dn, dp) = match e.dst {
        SignalSink::BoundaryOut(p) => (0, u32::from(p), 0),
        SignalSink::NodeIn { node, port } => (1, node.0, port),
    };
    (sk, sn, sp, dk, dn, dp, e.hops)
}

fn circuits_differ_only_in_edge_order(a: &Circuit, b: &Circuit) -> bool {
    if a.width() != b.width()
        || a.num_inputs() != b.num_inputs()
        || a.num_outputs() != b.num_outputs()
        || a.wire_delay() != b.wire_delay()
        || a.nodes() != b.nodes()
        || a.edges().len() != b.edges().len()
    {
        return false;
    }
    let mut ea = a.edges().to_vec();
    let mut eb = b.edges().to_vec();
    ea.sort_unstable_by_key(edge_sort_key);
    eb.sort_unstable_by_key(edge_sort_key);
    ea == eb
}

/// Tracks marginal description debt allocated to newly sprouted nodes across structural edits (D1b.3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarginalDebtLedger {
    /// Owed maturity debt in bits for each node index.
    pub node_debts: Vec<f64>,
    /// Whether each node index has already paid its lump-sum maturity debt.
    pub debt_paid: Vec<bool>,
    /// Last committed total circuit code length $L_{\text{eff}}(C)$.
    pub last_committed_code_bits: f64,
}

impl MarginalDebtLedger {
    /// Creates a fresh [`MarginalDebtLedger`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a sprout transaction $C_{\text{old}} \to C_{\text{new}}$ and assigns marginal debt to new nodes.
    pub fn on_sprout(
        &mut self,
        new_circuit: &Circuit,
        split_code_tax: bool,
        old_to_new: &[Option<NodeId>],
    ) {
        let l_old = self.last_committed_code_bits;
        let l_new = circuit_code_bits_with_tax(new_circuit, 0, split_code_tax);
        self.on_sprout_with_code_bits(new_circuit, split_code_tax, old_to_new, l_old, l_new);
    }

    /// Records a sprout transaction using explicit pre/post structural code lengths (`l_old`, `l_new`)
    /// so palette-conditioned wake sprouts charge only call-site marginal debt (`M4c §4.4`).
    pub fn on_sprout_with_code_bits(
        &mut self,
        new_circuit: &Circuit,
        split_code_tax: bool,
        old_to_new: &[Option<NodeId>],
        l_old: f64,
        l_new: f64,
    ) {
        let delta_l_sprout = (l_new - l_old).max(0.0);
        let n_new = new_circuit.node_count();

        let mut next_debts = vec![0.0; n_new];
        let mut next_paid = vec![false; n_new];

        let mut mapped_survivors = vec![false; n_new];
        for (old_idx, &new_node) in old_to_new.iter().enumerate() {
            if let Some(new_id) = new_node {
                let idx = new_id.index();
                if idx < n_new {
                    mapped_survivors[idx] = true;
                    if old_idx < self.node_debts.len() {
                        next_debts[idx] = self.node_debts[old_idx];
                        next_paid[idx] = self.debt_paid[old_idx];
                    }
                }
            }
        }

        let mut new_node_indices = Vec::new();
        for (idx, &is_survivor) in mapped_survivors.iter().enumerate().take(n_new) {
            if !is_survivor {
                new_node_indices.push(idx);
            }
        }

        if !new_node_indices.is_empty() {
            let alloc = allocate_circuit_description_bits(new_circuit, 0, split_code_tax);
            let d_new: f64 = new_node_indices
                .iter()
                .map(|&i| alloc.node_debts.get(i).copied().unwrap_or(0.0))
                .sum();
            for &idx in &new_node_indices {
                let raw_d = alloc.node_debts.get(idx).copied().unwrap_or(0.0);
                let debt = if d_new > 0.0 {
                    delta_l_sprout * (raw_d / d_new)
                } else {
                    delta_l_sprout / (new_node_indices.len() as f64)
                };
                next_debts[idx] = debt;
                next_paid[idx] = false;
            }
        }

        self.node_debts = next_debts;
        self.debt_paid = next_paid;
        self.last_committed_code_bits = l_new;
    }

    /// Remaps survivor debts and paid status across a pruning transaction.
    pub fn on_prune(
        &mut self,
        new_circuit: &Circuit,
        split_code_tax: bool,
        old_to_new: &[Option<NodeId>],
    ) {
        let n_new = new_circuit.node_count();
        let mut next_debts = vec![0.0; n_new];
        let mut next_paid = vec![false; n_new];

        for (old_idx, &new_node) in old_to_new.iter().enumerate() {
            if let Some(new_id) = new_node {
                let idx = new_id.index();
                if idx < n_new && old_idx < self.node_debts.len() {
                    next_debts[idx] = self.node_debts[old_idx];
                    next_paid[idx] = self.debt_paid[old_idx];
                }
            }
        }

        self.node_debts = next_debts;
        self.debt_paid = next_paid;
        self.last_committed_code_bits = circuit_code_bits_with_tax(new_circuit, 0, split_code_tax);
    }

    /// Ensures ledger vectors match circuit node count, allocating debts for new nodes.
    pub fn ensure_capacity(&mut self, circuit: &Circuit, split_code_tax: bool) {
        let n = circuit.node_count();
        if self.node_debts.len() < n {
            let alloc = allocate_circuit_description_bits(circuit, 0, split_code_tax);
            while self.node_debts.len() < n {
                let idx = self.node_debts.len();
                let debt = alloc.node_debts.get(idx).copied().unwrap_or(0.0);
                self.node_debts.push(debt);
                self.debt_paid.push(false);
            }
            self.last_committed_code_bits = circuit_code_bits_with_tax(circuit, 0, split_code_tax);
        } else if self.node_debts.len() > n {
            self.node_debts.truncate(n);
            self.debt_paid.truncate(n);
        }
    }
}

pub(crate) fn register_mapping(
    old: &Circuit,
    new: &Circuit,
    old_compiled: &CompiledCircuit,
    new_compiled: &CompiledCircuit,
    old_to_new_nodes: &[Option<NodeId>],
) -> Vec<Option<usize>> {
    let mut mapping = vec![None; old_compiled.total_registers()];
    let mut old_delay_register = 0usize;
    let mut new_delay_registers = vec![None; new.node_count()];
    let mut next_new_delay_register = 0usize;
    for (index, primitive) in new.nodes().iter().enumerate() {
        if primitive.is_stateful() {
            new_delay_registers[index] = Some(next_new_delay_register);
            next_new_delay_register += 1;
        }
    }
    for (old_index, primitive) in old.nodes().iter().enumerate() {
        if !primitive.is_stateful() {
            continue;
        }
        if let Some(new_node) = old_to_new_nodes[old_index]
            && new
                .nodes()
                .get(new_node.index())
                .is_some_and(|primitive| primitive.is_stateful())
        {
            mapping[old_delay_register] = new_delay_registers[new_node.index()];
        }
        old_delay_register += 1;
    }

    if old.wire_delay() != crate::substrate::WireDelayMode::TicksPerHop {
        return mapping;
    }
    let old_bases = edge_register_bases(old, old_compiled.explicit_delay_count());
    let new_bases = edge_register_bases(new, new_compiled.explicit_delay_count());
    for (old_index, edge) in old.edges().iter().enumerate() {
        let Some(source) = remap_source(edge.src, old_to_new_nodes) else {
            continue;
        };
        let Some(sink) = remap_sink(edge.dst, old_to_new_nodes) else {
            continue;
        };
        let Some(new_index) = new.edges().iter().position(|candidate| {
            candidate.src == source && candidate.dst == sink && candidate.hops == edge.hops
        }) else {
            continue;
        };
        let old_base = old_bases[old_index];
        let new_base = new_bases[new_index];
        for stage in 0..usize::from(edge.hops) {
            mapping[old_base + stage] = Some(new_base + stage);
        }
    }
    mapping
}

pub(super) fn edge_register_bases(circuit: &Circuit, first_register: usize) -> Vec<usize> {
    let mut next = first_register;
    circuit
        .edges()
        .iter()
        .map(|edge| {
            let base = next;
            if circuit.wire_delay() == crate::substrate::WireDelayMode::TicksPerHop {
                next += usize::from(edge.hops);
            }
            base
        })
        .collect()
}

#[cfg(test)]
mod phase2a_tests {
    use super::*;
    use crate::metrics::MacroDef;
    use crate::structural::growth::GrowthConfig;
    use crate::substrate::Width;

    fn stateful_acc_macro(width: Width, wire_delay: WireDelayMode) -> MacroDef {
        // y[t] = x[t] + Delay(y[t-1])
        let mut body = Circuit::new(width, 1, 1, wire_delay);
        let add = body.add_node(Primitive::Add);
        let sp = body.add_node(Primitive::Split);
        let dly = body.add_node(Primitive::delay_zero());
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: dly, port: 0 },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: sp, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 0 },
            SignalSink::NodeIn { node: dly, port: 0 },
        );
        body.connect(
            SignalSource::NodeOut { node: sp, port: 1 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: "stateful_acc".to_owned(),
            input_arity: 1,
            output_arity: 1,
            wire_delay,
            body,
        }
    }

    fn binary_prim_macro(name: &str, prim: Primitive, width: Width) -> MacroDef {
        let mut body = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
        let op = body.add_node(prim);
        body.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: op, port: 0 },
        );
        body.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: op, port: 1 },
        );
        body.connect(
            SignalSource::NodeOut { node: op, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        MacroDef {
            name: name.to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body,
        }
    }

    #[test]
    fn persistent_axiom_library_and_calls_survive_sprout_and_prune_when_enabled() {
        let width = Width::new(4).unwrap();
        let acc = stateful_acc_macro(width, WireDelayMode::Combinational);
        let pc = PaletteCircuit {
            width,
            num_inputs: 5,
            num_outputs: 3,
            wire_delay: WireDelayMode::Combinational,
            palette: vec![acc],
            nodes: vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Call { macro_id: 0 },
                MacroNode::Primitive(Primitive::Add),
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
                    src: SignalSource::BoundaryIn(1),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(2),
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(3),
                    dst: SignalSink::NodeIn {
                        node: NodeId(2),
                        port: 1,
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
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(1),
                    hops: 0,
                },
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(2),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(2),
                    hops: 0,
                },
            ],
        };

        // Control: palette_transfer_enabled == false keeps exact M4b retirement on sprout.
        let mut ed_m4b = EditableCircuit::new_with_growth(
            Circuit::new(width, 5, 3, WireDelayMode::Combinational),
            EconomyConfig::default(),
            &GrowthConfig::default(),
        )
        .unwrap();
        ed_m4b
            .apply_macro_promotion(pc.clone(), &[], &[0, 0])
            .unwrap();
        assert!(ed_m4b.active_palette().is_some());
        ed_m4b
            .edit(|circ| {
                let n_old = circ.node_count();
                let extra = circ.add_node(Primitive::Delay { init: 0 });
                circ.connect(
                    SignalSource::BoundaryIn(4),
                    SignalSink::NodeIn {
                        node: extra,
                        port: 0,
                    },
                );
                Ok((0..n_old).map(|i| Some(NodeId(i as u32))).collect())
            })
            .unwrap();
        assert!(ed_m4b.active_palette().is_none());
        assert!(ed_m4b.axiom_library().is_empty());

        // M4c mode: palette_transfer_enabled == true preserves AxiomLibrary + MacroNode::Calls.
        let growth_m4c = GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let mut ed = EditableCircuit::new_with_growth(
            Circuit::new(width, 5, 3, WireDelayMode::Combinational),
            EconomyConfig::default(),
            &growth_m4c,
        )
        .unwrap();
        ed.install_active_palette(pc, &[], &[0, 0], 10).unwrap();
        assert_eq!(ed.axiom_library().len(), 1);
        assert_eq!(ed.axiom_library().entries[0].active_call_count, 2);
        assert_eq!(ed.axiom_library().entries[0].last_active_tick, 10);

        let mut out = [0u64; 3];
        ed.step(&[2, 3, 1, 2, 0], &mut out).unwrap();
        assert_eq!(out, [2, 3, 3]);
        ed.step(&[1, 4, 2, 2, 0], &mut out).unwrap();
        assert_eq!(out, [3, 7, 4]);
        assert_eq!(
            ed.per_call_private_registers(),
            vec![(0, vec![3]), (1, vec![7])]
        );

        // Wake sprout appending a new Add wired downstream of Call 1 (nodes 3..6, out node 4 port 1).
        ed.set_current_tick(25);
        ed.edit(|circ| {
            let n_old = circ.node_count();
            let mut next = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
            for &prim in circ.nodes() {
                next.add_node(prim);
            }
            for &edge in circ.edges() {
                if edge.dst != SignalSink::BoundaryOut(1) {
                    next.connect_hops(edge.src, edge.dst, edge.hops);
                }
            }
            let sprouted_add = next.add_node(Primitive::Add);
            next.connect(
                SignalSource::NodeOut {
                    node: NodeId(4),
                    port: 1,
                },
                SignalSink::NodeIn {
                    node: sprouted_add,
                    port: 0,
                },
            );
            next.connect(
                SignalSource::BoundaryIn(4),
                SignalSink::NodeIn {
                    node: sprouted_add,
                    port: 1,
                },
            );
            next.connect(
                SignalSource::NodeOut {
                    node: sprouted_add,
                    port: 0,
                },
                SignalSink::BoundaryOut(1),
            );
            *circ = next;
            Ok((0..n_old).map(|i| Some(NodeId(i as u32))).collect())
        })
        .unwrap();

        let post_sprout_pc = ed.active_palette().expect("calls survive wake sprout");
        assert_eq!(
            post_sprout_pc.nodes,
            vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Call { macro_id: 0 },
                MacroNode::Primitive(Primitive::Add),
                MacroNode::Primitive(Primitive::Add),
            ]
        );
        assert_eq!(ed.axiom_library().len(), 1);
        assert_eq!(ed.axiom_library().entries[0].active_call_count, 2);
        assert_eq!(ed.axiom_library().entries[0].last_active_tick, 25);
        assert_eq!(
            ed.per_call_private_registers(),
            vec![(0, vec![3]), (1, vec![7])]
        );
        ed.step(&[1, 1, 2, 3, 4], &mut out).unwrap();
        // Call0 -> (3+1)=4, Call1 -> (7+1)=8, sprouted_add -> (8+4)=12, PrimAdd -> 2+3=5.
        assert_eq!(out, [4, 12, 5]);

        // Partial prune: excise Call0 (nodes 0..3) and unused Add (node 6), keeping Call1 (3..6) and node 7.
        ed.set_current_tick(40);
        ed.edit(|circ| {
            let mut next = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
            // Map old 3..6 -> 0..3, old 7 -> 3.
            let mut map = vec![None; circ.node_count()];
            for (slot, &prim) in map[3..6].iter_mut().zip(&circ.nodes()[3..6]) {
                let new_id = next.add_node(prim);
                *slot = Some(new_id);
            }
            let new_sprout = next.add_node(circ.nodes()[7]);
            map[7] = Some(new_sprout);

            for &edge in circ.edges() {
                if edge.dst == SignalSink::BoundaryOut(0) || edge.dst == SignalSink::BoundaryOut(2)
                {
                    continue;
                }
                let src = match edge.src {
                    SignalSource::BoundaryIn(p) => Some(SignalSource::BoundaryIn(p)),
                    SignalSource::NodeOut { node, port } => {
                        map[node.index()].map(|new_n| SignalSource::NodeOut { node: new_n, port })
                    }
                };
                let dst = match edge.dst {
                    SignalSink::BoundaryOut(p) => Some(SignalSink::BoundaryOut(p)),
                    SignalSink::NodeIn { node, port } => {
                        map[node.index()].map(|new_n| SignalSink::NodeIn { node: new_n, port })
                    }
                };
                if let (Some(s), Some(d)) = (src, dst) {
                    next.connect_hops(s, d, edge.hops);
                }
            }
            next.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
            *circ = next;
            Ok(map)
        })
        .unwrap();

        let post_prune_pc = ed
            .active_palette()
            .expect("surviving Call1 remains active after partial prune");
        assert_eq!(
            post_prune_pc.nodes,
            vec![
                MacroNode::Call { macro_id: 0 },
                MacroNode::Primitive(Primitive::Add),
            ]
        );
        assert_eq!(ed.axiom_library().len(), 1);
        assert_eq!(ed.axiom_library().entries[0].active_call_count, 1);
        assert_eq!(ed.axiom_library().entries[0].last_active_tick, 40);
        assert_eq!(ed.per_call_private_registers(), vec![(0, vec![8])]);
        ed.step(&[2, 3, 0, 0, 5], &mut out).unwrap();
        // BoundaryOut(0)=2, Call1 -> (8+3)=11, sprouted_add -> (11+5)=16 (mod 16 = 0).
        assert_eq!(out, [2, 0, 0]);

        // Full call prune: excise remaining Call1 -> active_palette becomes None, yet AxiomLibrary persists!
        ed.set_current_tick(50);
        ed.edit(|circ| {
            let map = vec![None; circ.node_count()];
            *circ = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
            Ok(map)
        })
        .unwrap();
        assert!(ed.active_palette().is_none());
        assert_eq!(ed.axiom_library().len(), 1);
        assert_eq!(ed.axiom_library().entries[0].active_call_count, 0);
        assert_eq!(ed.axiom_library().entries[0].last_active_tick, 40);
        assert!(ed.palette_bits() > 0.0);
    }

    #[test]
    fn retire_unused_axioms_boundary_remapping_and_level2_protection() {
        let width = Width::new(4).unwrap();
        let mut lib = AxiomLibrary::new(true);
        let m0 = binary_prim_macro("add", Primitive::Add, width);
        let m1 = binary_prim_macro("sub_unused", Primitive::Sub, width);
        let m3 = binary_prim_macro("mul_active", Primitive::Mul, width);

        let id0 = lib
            .push_verified_level1(m0, Some("fam_a".to_owned()), 0)
            .unwrap();
        let id1 = lib
            .push_verified_level1(m1, Some("fam_b".to_owned()), 0)
            .unwrap();
        let id2 = lib
            .push_verified_hierarchical(
                "l2_add_add",
                width,
                3,
                1,
                WireDelayMode::Combinational,
                vec![
                    MacroNode::Call { macro_id: id0 },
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
                            node: NodeId(0),
                            port: 1,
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
                        src: SignalSource::BoundaryIn(2),
                        dst: SignalSink::NodeIn {
                            node: NodeId(1),
                            port: 1,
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
                Some("fam_l2".to_owned()),
                0,
            )
            .unwrap();
        let id3 = lib
            .push_verified_level1(m3, Some("fam_c".to_owned()), 0)
            .unwrap();
        assert_eq!((id0, id1, id2, id3), (0, 1, 2, 3));

        let mut ed = EditableCircuit::new_with_growth(
            Circuit::new(width, 5, 2, WireDelayMode::Combinational),
            EconomyConfig::default(),
            &GrowthConfig {
                palette_transfer_enabled: true,
                ..GrowthConfig::default()
            },
        )
        .unwrap();
        ed.install_transferred_axiom_library(lib.clone()).unwrap();
        let initial_pal_bits = ed.palette_bits();
        assert!((initial_pal_bits - lib.description_bits_with_tax(true).unwrap()).abs() < 1e-11);
        assert!(
            (ed.active_code_bits_with_tax(true) - initial_pal_bits).abs() < 1e-11,
            "fresh transferred circuit pays exact L(palette) bits from tick 0"
        );
        assert_eq!(ed.expanded_node_count(id2), Some(2));
        assert_eq!(ed.expanded_node_count(id3), Some(1));

        // Activate Calls to m2 (Level-2, depends on m0) and m3; m1 stays completely unreferenced.
        let active_pc = PaletteCircuit {
            width,
            num_inputs: 5,
            num_outputs: 2,
            wire_delay: WireDelayMode::Combinational,
            palette: lib.level0_palette_defs(),
            nodes: vec![
                MacroNode::Call { macro_id: id2 },
                MacroNode::Call { macro_id: id3 },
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
                    src: SignalSource::BoundaryIn(1),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 1,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(2),
                    dst: SignalSink::NodeIn {
                        node: NodeId(0),
                        port: 2,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(3),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 0,
                    },
                    hops: 0,
                },
                Edge {
                    src: SignalSource::BoundaryIn(4),
                    dst: SignalSink::NodeIn {
                        node: NodeId(1),
                        port: 1,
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
                Edge {
                    src: SignalSource::NodeOut {
                        node: NodeId(1),
                        port: 0,
                    },
                    dst: SignalSink::BoundaryOut(1),
                    hops: 0,
                },
            ],
        };
        ed.install_active_palette(active_pc, &[], &[], 0).unwrap();

        let w_obs = 256;
        assert_eq!(ed.retire_unused_axioms(w_obs - 1, w_obs), (0, 0.0));
        assert_eq!(ed.axiom_library().len(), 4);

        let bits_before = ed.palette_bits();
        let (retired, reclaimed) = ed.retire_unused_axioms(w_obs, w_obs);
        assert_eq!(retired, 1);
        assert!(reclaimed > 0.0);
        let bits_after = ed.palette_bits();
        assert!((bits_before - bits_after - reclaimed).abs() < 1e-11);
        assert_eq!(ed.axiom_library().len(), 3);
        assert!(ed.axiom_library().validate_acyclic().is_ok());
        // m0 (0), m2 (1), m3 (2) survived; active calls in PaletteCircuit remapped 2 -> 1, 3 -> 2.
        let rt_pc = ed.active_palette().expect("active calls remain");
        assert_eq!(
            rt_pc.nodes,
            vec![
                MacroNode::Call { macro_id: 1 },
                MacroNode::Call { macro_id: 2 },
            ]
        );
        assert_eq!(ed.expanded_node_count(1), Some(2));
        assert_eq!(ed.expanded_node_count(2), Some(1));

        let mut out = [0u64; 2];
        ed.step(&[2, 3, 4, 5, 6], &mut out).unwrap();
        // (2+3)+4 = 9, 5*6 = 30 mod 16 = 14.
        assert_eq!(out, [9, 14]);

        // Prune all active calls at tick 256; all remaining entries stay until 256 + 255 and retire at 256 + 256.
        ed.edit(|circ| {
            let n = circ.node_count();
            *circ = Circuit::new(width, 5, 2, WireDelayMode::Combinational);
            Ok(vec![None; n])
        })
        .unwrap();
        assert!(ed.active_palette().is_none());
        assert_eq!(ed.retire_unused_axioms(256 + w_obs - 1, w_obs), (0, 0.0));
        let (retired2, reclaimed2) = ed.retire_unused_axioms(256 + w_obs, w_obs);
        assert_eq!(retired2, 3);
        assert!((bits_after - reclaimed2).abs() < 1e-11);
        assert!(ed.axiom_library().is_empty());
        assert_eq!(ed.palette_bits(), 0.0);
    }

    #[test]
    fn splice_macro_call_motif_registers_calls_preserves_state_and_verifies_parity() {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let growth = GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        };
        let acc_a = stateful_acc_macro(width, WireDelayMode::Combinational);
        let mut acc_b = stateful_acc_macro(width, WireDelayMode::Combinational);
        acc_b.name = "stateful_acc_b".to_owned();
        let add_c = binary_prim_macro("add_pair", Primitive::Add, width);

        let mut lib = AxiomLibrary::new(econ.split_code_tax);
        let id_a = lib
            .push_verified_level1(acc_a, Some("family_a".to_owned()), 0)
            .unwrap();
        let id_b = lib
            .push_verified_level1(acc_b, Some("family_b".to_owned()), 0)
            .unwrap();
        let id_c = lib
            .push_verified_level1(add_c, Some("family_b".to_owned()), 0)
            .unwrap();

        let base = Circuit::new(width, 4, 2, WireDelayMode::Combinational);
        let mut ed = EditableCircuit::new_with_growth(base, econ, &growth).unwrap();
        ed.install_transferred_axiom_library(lib.clone()).unwrap();
        let l0 = ed.active_code_bits_with_tax(econ.split_code_tax);
        assert!((l0 - lib.description_bits_with_tax(econ.split_code_tax).unwrap()).abs() < 1e-11);

        // Reject malformed mappings without mutating state.
        let bad_pc = PaletteCircuit {
            width,
            num_inputs: 4,
            num_outputs: 2,
            wire_delay: WireDelayMode::Combinational,
            palette: lib.level0_palette_defs(),
            nodes: vec![MacroNode::Call { macro_id: id_a }],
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
                    dst: SignalSink::BoundaryOut(0),
                    hops: 0,
                },
            ],
        };
        assert!(matches!(
            ed.splice_macro_call_motif(bad_pc.clone(), &[Some(NodeId(0))], None, 64),
            Err(SurgeryError::InvalidNodeMapping)
        ));
        assert!(matches!(
            ed.splice_macro_call_motif(bad_pc.clone(), &[], Some(&[1, 2, 3]), 64),
            Err(SurgeryError::InvalidNodeMapping)
        ));
        assert!(ed.active_palette().is_none());

        // Splice first stateful macro call onto port 0 at tick 64.
        ed.splice_macro_call_motif(bad_pc.clone(), &[], None, 64)
            .unwrap();
        assert_eq!(ed.active_expanded_node_count(), 3);
        assert_eq!(ed.axiom_library().entries[id_a].active_call_count, 1);
        assert_eq!(ed.axiom_library().entries[id_a].last_active_tick, 64);
        assert_eq!(ed.axiom_library().entries[id_a].idle_since_tick, None);
        assert_eq!(ed.axiom_library().entries[id_b].active_call_count, 0);
        assert_eq!(ed.axiom_library().active_distinct_source_families(), 1);
        let pc1 = ed.active_palette().expect("active palette registered");
        assert_eq!(pc1.nodes, vec![MacroNode::Call { macro_id: id_a }]);
        assert!(verify_palette_circuit_disjoint_call_registers(pc1).is_ok());

        let l1 = ed.active_code_bits_with_tax(econ.split_code_tax);
        assert!((ed.palette_code_bits_for(pc1, econ.split_code_tax).unwrap() - l1).abs() < 1e-11);
        let mut ledger = MarginalDebtLedger::new();
        ledger.on_sprout_with_code_bits(ed.circuit(), econ.split_code_tax, &[], l0, l1);
        let sum_debts: f64 = ledger.node_debts.iter().sum();
        assert!((sum_debts - (l1 - l0)).abs() < 1e-11);

        // Accumulate live register state on Call A: 0 -> 2 -> 5 -> 6 (mod 16).
        let mut out = [0u64; 2];
        ed.step(&[2, 0, 0, 0], &mut out).unwrap();
        assert_eq!(out[0], 2);
        ed.step(&[3, 0, 0, 0], &mut out).unwrap();
        assert_eq!(out[0], 5);
        ed.step(&[1, 0, 0, 0], &mut out).unwrap();
        assert_eq!(out[0], 6);
        assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);

        // Second splice: keep Call A alive and compose Call B + Call C onto port 1 at tick 96.
        let mut pc2 = ed.current_palette_circuit_over_library();
        let b_idx = NodeId(pc2.nodes.len() as u32);
        pc2.nodes.push(MacroNode::Call { macro_id: id_b });
        let c_idx = NodeId(pc2.nodes.len() as u32);
        pc2.nodes.push(MacroNode::Call { macro_id: id_c });
        pc2.edges.push(Edge {
            src: SignalSource::BoundaryIn(1),
            dst: SignalSink::NodeIn {
                node: b_idx,
                port: 0,
            },
            hops: 0,
        });
        pc2.edges.push(Edge {
            src: SignalSource::NodeOut {
                node: b_idx,
                port: 0,
            },
            dst: SignalSink::NodeIn {
                node: c_idx,
                port: 0,
            },
            hops: 0,
        });
        pc2.edges.push(Edge {
            src: SignalSource::BoundaryIn(2),
            dst: SignalSink::NodeIn {
                node: c_idx,
                port: 1,
            },
            hops: 0,
        });
        pc2.edges.push(Edge {
            src: SignalSource::NodeOut {
                node: c_idx,
                port: 0,
            },
            dst: SignalSink::BoundaryOut(1),
            hops: 0,
        });
        let old_to_new: Vec<Option<NodeId>> = (0..ed.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        ed.splice_macro_call_motif(pc2, &old_to_new, None, 96)
            .unwrap();
        assert_eq!(ed.active_expanded_node_count(), 7);
        assert_eq!(ed.axiom_library().active_distinct_source_families(), 2);
        assert_eq!(ed.axiom_library().entries[id_a].active_call_count, 1);
        assert_eq!(ed.axiom_library().entries[id_b].active_call_count, 1);
        assert_eq!(ed.axiom_library().entries[id_c].active_call_count, 1);
        assert_eq!(ed.axiom_library().entries[id_b].last_active_tick, 96);

        let rt_pc2 = ed.active_palette().expect("multi-call palette active");
        assert!(verify_palette_circuit_disjoint_call_registers(rt_pc2).is_ok());
        // Call A preserved register=6; Call B starts at 0.
        ed.step(&[4, 2, 5, 0], &mut out).unwrap();
        assert_eq!(out, [10, 7]);
        ed.step(&[1, 3, 2, 0], &mut out).unwrap();
        assert_eq!(out, [11, 7]);
        assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);

        // Subsequent Level-0 primitive edit preserves all three MacroNode::Calls via remap_palette_preserving_transfer.
        let mut post_out = [0u64; 2];
        ed.edit(|circ| {
            let n = circ.node_count();
            let tap = circ.add_node(Primitive::Eqz);
            circ.connect(
                SignalSource::BoundaryIn(3),
                SignalSink::NodeIn { node: tap, port: 0 },
            );
            let mut map: Vec<Option<NodeId>> = (0..n).map(|i| Some(NodeId(i as u32))).collect();
            let _ = tap;
            let _ = &mut map;
            Ok(map)
        })
        .unwrap();
        assert_eq!(ed.axiom_library().active_distinct_source_families(), 2);
        assert_eq!(ed.active_palette().unwrap().nodes.len(), 4);
        ed.step(&[2, 1, 1, 0], &mut post_out).unwrap();
        assert_eq!(post_out, [13, 7]);
        assert_eq!(ed.atomic_vs_expanded_mismatches(), 0);
    }
}
