//! M7a macro-atomic credit (plan 3.2): a live macro call is one node.
//!
//! A call of `n` expanded nodes keeps energy, debt, juvenile ticks and shares as `n` equal parts, so
//! the per-node vectors stay. Membership changes only with the structure epoch.

use std::collections::BTreeSet;

use super::{EditableCircuit, MarginalDebtLedger};
use crate::metrics::PaletteCircuit;
use crate::structural::sensitivity::EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS;
use crate::substrate::{NodeId, SignalSink, SignalSource};

impl EditableCircuit {
    /// Expanded nodes of every live macro call.
    pub(crate) fn live_call_members(&self) -> impl Iterator<Item = &[NodeId]> {
        self.palette_runtime
            .iter()
            .flat_map(|rt| rt.call_runtimes.iter())
            .map(|call| call.expanded_nodes.as_slice())
    }

    /// Drops from `nodes` the members of every call that is not wholly in it.
    pub(crate) fn retain_whole_calls(&self, nodes: &mut BTreeSet<NodeId>) {
        for members in self.live_call_members() {
            if !members.iter().all(|m| nodes.contains(m)) {
                members.iter().for_each(|m| {
                    nodes.remove(m);
                });
            }
        }
    }

    /// Indices, in [`Self::live_call_members`] order, of the calls that `old_to_new` removes only
    /// in part.
    pub(crate) fn partly_removed_calls(&self, old_to_new: &[Option<NodeId>]) -> Vec<usize> {
        self.live_call_members()
            .enumerate()
            .filter(|(_, members)| {
                members.iter().any(|m| old_to_new[m.index()].is_none())
                    && members.iter().any(|m| old_to_new[m.index()].is_some())
            })
            .map(|(call, _)| call)
            .collect()
    }

    /// Gives the members of each call equal shares of the call's summed debt.
    pub(crate) fn equalise_call_debts(&self, ledger: &mut MarginalDebtLedger) {
        for members in self.live_call_members() {
            let Some(first) = members.first() else {
                continue;
            };
            let first_bits = ledger.node_debts[first.index()].to_bits();
            if members
                .iter()
                .all(|m| ledger.node_debts[m.index()].to_bits() == first_bits)
            {
                continue;
            }
            let total: f64 = members.iter().map(|m| ledger.node_debts[m.index()]).sum();
            let paid = members.iter().all(|m| ledger.debt_paid[m.index()]);
            for member in members {
                ledger.node_debts[member.index()] = total / members.len() as f64;
                ledger.debt_paid[member.index()] = paid;
            }
        }
    }

    /// One juvenile clock per call: the longest grace of any member applies to the whole call.
    pub(crate) fn equalise_call_juvenile_ticks(&mut self) {
        let Some(rt) = &self.palette_runtime else {
            return;
        };
        let nodes = self.economy.nodes_mut();
        for call in &rt.call_runtimes {
            let members = &call.expanded_nodes;
            let longest = members
                .iter()
                .map(|m| nodes[m.index()].juvenile_ticks)
                .max()
                .unwrap_or(0);
            for member in members {
                nodes[member.index()].juvenile_ticks = longest;
            }
        }
    }

    /// One excision verdict per call: it is sensitive if any member is.
    pub(crate) fn share_call_verdicts(&self, sensitive: &mut [bool]) {
        for members in self.live_call_members() {
            if members.iter().any(|m| sensitive[m.index()]) {
                members.iter().for_each(|m| sensitive[m.index()] = true);
            }
        }
    }

    /// Nodes whose sensitivity row is computed (DR #74 D2): every node outside a call, and each
    /// member that drives a wire leaving its call, a register or a comparator target. `None` if no
    /// row can be skipped, which includes every circuit with a wire above 8 bits.
    pub(super) fn call_rows_needed(&self) -> Option<Vec<bool>> {
        self.live_call_members().next()?;
        if self
            .compiled
            .wire_widths()
            .iter()
            .any(|w| w.bits() > EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS)
        {
            return None;
        }
        let mut call_of_node = vec![None; self.circuit.node_count()];
        for (call, members) in self.live_call_members().enumerate() {
            members
                .iter()
                .for_each(|m| call_of_node[m.index()] = Some(call));
        }
        let mut needed: Vec<bool> = call_of_node.iter().map(Option::is_none).collect();
        for edge in self.circuit.edges() {
            let SignalSource::NodeOut { node, .. } = edge.src else {
                continue;
            };
            let inside = matches!(edge.dst, SignalSink::NodeIn { node: dst, .. }
                if call_of_node[dst.index()] == call_of_node[node.index()]);
            needed[node.index()] |= !inside;
        }
        let mut latched = vec![false; self.compiled.wire_widths().len()];
        for &(_, wire) in self.compiled.delay_latches() {
            latched[wire] = true;
        }
        for chain in self.compiled.shift_chains() {
            latched[chain.src_wire] = true;
        }
        let mut wire = usize::from(self.compiled.num_inputs());
        for (node, primitive) in self.circuit.nodes().iter().enumerate() {
            let next = wire + usize::from(primitive.output_arity());
            needed[node] |= latched[wire..next].contains(&true);
            wire = next;
        }
        for comparator in self.economy.comparators() {
            needed[comparator.sub_node.index()] = true;
            needed[comparator.eqz_node.index()] = true;
        }
        needed.contains(&false).then_some(needed)
    }

    /// The palette circuit whose code length [`Self::active_code_bits_with_tax`] charges.
    fn priced_palette_circuit(&self) -> Option<PaletteCircuit> {
        let rt = self.palette_runtime.as_ref()?;
        let pc = &rt.palette_circuit;
        if self.palette_transfer_enabled
            && !self.axiom_library.is_empty()
            && pc.palette.len() != self.axiom_library.len()
        {
            Some(self.palette_circuit_over_library(pc))
        } else {
            Some(pc.clone())
        }
    }

    /// Each live call's members with its exact share of `L(circuit | palette)` in bits.
    pub(crate) fn call_code_shares(&self, split_code_tax: bool) -> Vec<(Vec<NodeId>, f64)> {
        let Some(shares) = self
            .priced_palette_circuit()
            .and_then(|pc| pc.node_code_bit_shares(split_code_tax).ok())
        else {
            return Vec::new();
        };
        self.palette_runtime
            .iter()
            .flat_map(|rt| rt.call_runtimes.iter())
            .map(|call| (call.expanded_nodes.clone(), shares[call.palette_node_index]))
            .collect()
    }
}
