use crate::metrics::{
    MacroNode, PaletteCircuit, PaletteMdlError, allocate_circuit_description_bits,
    circuit_code_bits_with_tax, expand_macros_to_primitives, palette_circuit_code_bits_with_tax,
};
use crate::structural::economy::{EconomyConfig, EconomyError, EconomyState};
use crate::structural::sensitivity::ComparatorTarget;
use crate::substrate::{
    Circuit, CompiledCircuit, EvalError, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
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
        })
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
        let next_rt = ActivePaletteRuntime::build(next_palette_circuit, next_flat_regs)?;

        self.circuit = expanded;
        self.compiled = compiled;
        self.state = state;
        self.economy = economy;
        self.palette_runtime = Some(next_rt);
        self.structure_epoch = self.structure_epoch.wrapping_add(1);
        Ok(())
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

        let next_palette = self.remap_or_retire_palette(&circuit, old_to_new_nodes, &registers);
        self.circuit = circuit;
        self.compiled = compiled;
        self.state = state;
        self.economy = economy;
        self.palette_runtime = next_palette;
        self.structure_epoch = self.structure_epoch.wrapping_add(1);
        Ok(())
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
