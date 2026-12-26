//! M7a lowering: what [`EditableCircuit`] keeps for one structure epoch (DR #75.1, 2a).
//!
//! Nothing here depends on register or wire values, except the reused snapshot, which is compared
//! with them in full. The cache lives inside the circuit, every change of the graph drops it and a
//! clone starts without it, so a rollback to an older clone cannot meet a newer cache.

use std::sync::{Mutex, MutexGuard, PoisonError};

use super::EditableCircuit;
use crate::rng::SeedBank;
use crate::structural::growth::scale_diagnostic_window;
use crate::structural::phase_clock;
use crate::structural::sensitivity::{
    ComparatorSensitivitySnapshot, ComparatorTarget, EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS,
    SensitivityCache, SensitivityError, counterfactual_sensitivity_cached,
    exact_wake_sensitivity_node_evals,
};
use crate::substrate::ScalarState;

/// The last wake snapshot and everything it was computed from.
#[derive(Debug)]
struct Reusable {
    epoch: u64,
    sample_count: usize,
    wires: Vec<u64>,
    targets: Vec<ComparatorTarget>,
    snapshot: ComparatorSensitivitySnapshot,
    node_evals: u64,
}

#[derive(Debug, Default)]
struct Lowered {
    sensitivity: SensitivityCache,
    /// `(comparator targets, sample count, node evaluations per tick)`.
    wake_evals: Option<(Vec<ComparatorTarget>, usize, u64)>,
    reusable: Option<Box<Reusable>>,
    /// [`EditableCircuit::call_rows_needed`], which depends on the graph alone.
    rows_needed: Option<Option<Vec<bool>>>,
}

/// [`Lowered`] behind a lock, because circuits are shared between suite threads.
#[derive(Debug, Default)]
pub(super) struct LoweredCell(Mutex<Lowered>);

impl Clone for LoweredCell {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// One wake snapshot.
pub(crate) struct WakeSensitivity {
    pub(crate) snapshot: ComparatorSensitivitySnapshot,
    /// Node evaluations to charge: the full count, also for a reused snapshot (DR #74 D2).
    pub(crate) node_evals: u64,
    pub(crate) reused: bool,
    /// Charged evaluations of skipped call members on this tick; zero when reused.
    pub(crate) skipped_node_evals: u64,
}

impl EditableCircuit {
    /// The cache holds no state that a panic could leave half-written for a later result.
    fn lowered(&self) -> MutexGuard<'_, Lowered> {
        self.lowered
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a change of the graph: a new structure epoch and an empty cache.
    pub(super) fn structure_changed(&mut self) {
        self.structure_epoch = self.structure_epoch.wrapping_add(1);
        self.lowered = LoweredCell::default();
    }

    /// [`counterfactual_sensitivity_cached`] on this circuit's graph and `state`. Call members
    /// that need no row are skipped, but `node_evals` is charged the expanded price.
    pub(crate) fn sensitivity_at(
        &self,
        state: &ScalarState,
        seed_bank: SeedBank,
        tick_block: u64,
        sample_count: usize,
        comparators: &[ComparatorTarget],
        node_evals: &mut u64,
    ) -> Result<ComparatorSensitivitySnapshot, SensitivityError> {
        self.sensitivity_skipping(
            state,
            seed_bank,
            tick_block,
            sample_count,
            comparators,
            node_evals,
        )
        .map(|(snapshot, _)| snapshot)
    }

    /// [`Self::sensitivity_at`] with the evaluations that were charged and not performed.
    fn sensitivity_skipping(
        &self,
        state: &ScalarState,
        seed_bank: SeedBank,
        tick_block: u64,
        sample_count: usize,
        comparators: &[ComparatorTarget],
        node_evals: &mut u64,
    ) -> Result<(ComparatorSensitivitySnapshot, u64), SensitivityError> {
        let mut performed = 0;
        let (result, skips) = {
            let mut lowered = self.lowered();
            let Lowered {
                sensitivity,
                rows_needed,
                ..
            } = &mut *lowered;
            let rows = rows_needed
                .get_or_insert_with(|| self.call_rows_needed())
                .as_deref();
            let result = counterfactual_sensitivity_cached(
                &self.circuit,
                &self.compiled,
                state,
                seed_bank,
                tick_block,
                sample_count,
                comparators,
                &mut performed,
                sensitivity,
                rows,
            );
            (result, rows.is_some())
        };
        let charged = if skips && result.is_ok() {
            self.wake_sensitivity_node_evals(sample_count, comparators)
        } else {
            performed
        };
        *node_evals = node_evals.saturating_add(charged);
        let skipped = charged.saturating_sub(performed);
        phase_clock::count_skipped(skipped);
        result.map(|snapshot| (snapshot, skipped))
    }

    /// Snapshot of the live state. The last one is reused only when every wire has at most 8 bits
    /// and the structure epoch, all wire values and all comparator targets are equal (DR #74 D3).
    pub(crate) fn wake_sensitivity(
        &self,
        seed_bank: SeedBank,
        tick_block: u64,
        sample_count: usize,
        comparators: &[ComparatorTarget],
    ) -> Result<WakeSensitivity, SensitivityError> {
        let exact = self
            .compiled
            .wire_widths()
            .iter()
            .all(|w| w.bits() <= EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS);
        let wires = self.state.wire_values();
        if exact
            && let Some(last) = &self.lowered().reusable
            && last.epoch == self.structure_epoch
            && last.sample_count == sample_count
            && last.wires == wires
            && last.targets == comparators
        {
            return Ok(WakeSensitivity {
                snapshot: last.snapshot.clone(),
                node_evals: last.node_evals,
                reused: true,
                skipped_node_evals: 0,
            });
        }
        let mut node_evals = 0;
        let (snapshot, skipped_node_evals) = self.sensitivity_skipping(
            &self.state,
            seed_bank,
            tick_block,
            sample_count,
            comparators,
            &mut node_evals,
        )?;
        if exact {
            self.lowered().reusable = Some(Box::new(Reusable {
                epoch: self.structure_epoch,
                sample_count,
                wires: wires.to_vec(),
                targets: comparators.to_vec(),
                snapshot: snapshot.clone(),
                node_evals,
            }));
        }
        Ok(WakeSensitivity {
            snapshot,
            node_evals,
            reused: false,
            skipped_node_evals,
        })
    }

    /// [`exact_wake_sensitivity_node_evals`] of this circuit, counted once per structure epoch.
    pub(crate) fn wake_sensitivity_node_evals(
        &self,
        sample_count: usize,
        comparators: &[ComparatorTarget],
    ) -> u64 {
        if let Some((targets, samples, evals)) = &self.lowered().wake_evals
            && *samples == sample_count
            && targets == comparators
        {
            return *evals;
        }
        let evals = exact_wake_sensitivity_node_evals(
            &self.circuit,
            &self.compiled,
            sample_count,
            comparators,
        );
        self.lowered().wake_evals = Some((comparators.to_vec(), sample_count, evals));
        evals
    }

    /// Counts this tick in the structure epoch and says whether the atomic step runs on it.
    pub(super) fn atomic_step_due(&mut self) -> bool {
        if self.atomic_window.0 != self.structure_epoch {
            self.atomic_window = (self.structure_epoch, 0);
        }
        let window = scale_diagnostic_window(self.circuit.width(), self.diagnostic_window);
        let due = self.atomic_window.1 < window;
        if due {
            self.atomic_window.1 += 1;
        }
        due || self.atomic_shadow_always
    }

    /// Lets a debug-build test drop the atomic step as a release build does.
    #[cfg(test)]
    pub(crate) fn set_atomic_shadow_always(&mut self, on: bool) {
        self.atomic_shadow_always = on;
    }
}
