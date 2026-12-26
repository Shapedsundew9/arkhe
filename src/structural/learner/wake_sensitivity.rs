//! The sensitivity snapshot and ancestry of one wake tick.

use super::*;

impl ArkheLearner {
    /// Snapshot and causal ancestry of the live state. The snapshot may be reused (DR #74 D3);
    /// ancestry and eligibility are recomputed on every tick.
    pub(super) fn wake_snapshot(&mut self) -> PendingSnapshot {
        let targets = self.editable.comparator_targets();
        let wake = self
            .editable
            .wake_sensitivity(self.seed_bank, self.tick, self.sample_count, &targets)
            .expect("valid sensitivity snapshot");
        self.last_wake_sens_evals = wake.node_evals;
        self.compute_ledger.sensitivity_node_evals = self
            .compute_ledger
            .sensitivity_node_evals
            .saturating_add(wake.node_evals);
        self.sens_call_skipped_node_evals = self
            .sens_call_skipped_node_evals
            .saturating_add(wake.skipped_node_evals);
        if wake.reused {
            self.sens_reuse_saved_node_evals = self
                .sens_reuse_saved_node_evals
                .saturating_add(wake.node_evals);
            phase_clock::count_saved(wake.node_evals);
        }
        if self.editable.economy().comparators().is_empty() {
            let snapshot = wake.snapshot.base;
            let ancestry = self
                .editable
                .causal_ancestry(
                    self.editable.state(),
                    &snapshot,
                    &self.editable.economy().activity(),
                    self.editable.economy().register_eligibility(),
                    self.economy_config.trace_discount,
                )
                .expect("valid causal ancestry");
            PendingSnapshot::Base { ancestry, snapshot }
        } else {
            let snapshot = wake.snapshot;
            let ancestry = self
                .editable
                .causal_ancestry_with_comparators(
                    self.editable.state(),
                    &snapshot,
                    &self.editable.economy().activity(),
                    self.editable.economy().register_eligibility(),
                    self.economy_config.trace_discount,
                    &targets,
                    false,
                )
                .expect("valid comparator causal ancestry");
            PendingSnapshot::WithComparators { ancestry, snapshot }
        }
    }

    /// Node evaluations that exact sensitivity reuse did not perform. Telemetry only: the ledger
    /// is charged in full.
    #[must_use]
    pub const fn sensitivity_reuse_saved_node_evals(&self) -> u64 {
        self.sens_reuse_saved_node_evals
    }

    /// Node evaluations of macro call members that live ticks charged and did not perform
    /// (DR #74 D2). Telemetry only; disjoint from [`Self::sensitivity_reuse_saved_node_evals`].
    #[must_use]
    pub const fn sensitivity_call_skipped_node_evals(&self) -> u64 {
        self.sens_call_skipped_node_evals
    }
}
