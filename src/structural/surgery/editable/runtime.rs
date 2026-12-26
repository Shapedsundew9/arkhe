use super::*;

impl EditableCircuit {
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
    ///
    /// With an active macro palette the expanded step runs on every tick. The atomic step runs
    /// beside it for the first $W_{\text{diag}}(k)$ ticks of each structure epoch (DR #74 D7);
    /// afterwards the calls' private registers are filled from the expanded registers.
    pub fn step(&mut self, inputs: &[u64], outputs: &mut [u64]) -> Result<(), EvalError> {
        let atomic = self.palette_runtime.is_some() && self.atomic_step_due();
        if let Some(ref mut rt) = self.palette_runtime {
            if !atomic {
                self.state.step(&self.compiled, inputs, outputs)?;
                return rt.sync_from_flat_registers(self.state.registers());
            }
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
            .map_err(|_| SurgeryError::InvalidNodeMapping)?
            .with_action_outputs(self.circuit.action_output_count());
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
            .map_err(|_| SurgeryError::InvalidNodeMapping)?
            .with_action_outputs(self.circuit.action_output_count());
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
            .map_err(|_| SurgeryError::InvalidNodeMapping)?
            .with_action_outputs(self.circuit.action_output_count());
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
            self.structure_changed();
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
            self.structure_changed();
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
        ) && usize::from(target_port) < usize::from(self.circuit.num_outputs())
            && self.circuit.node_input_width(sub_node) == self.circuit.output_width(target_port)
            && self.circuit.node_input_width(eqz_node) == self.circuit.output_width(target_port);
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
}
