//! The exclusion rule on removal edits (DR #70.21): a removal may not leave a law that the rule
//! excludes. With no stored or pending entry on any port, none of this runs.

use super::*;
use crate::structural::action::{RemovalJudgement, raw_signature_of_law};
use crate::structural::interventions::RemovalSiteCounts;

/// Excluded laws a committed removal leaves behind, to be removed before its site returns.
#[derive(Default)]
pub(super) struct Remnants {
    site: &'static str,
    /// `(port, identity)`.
    cones: Vec<(u16, String)>,
    /// The learner before the edit, to restore if an actuator fails.
    backup: Option<Box<ArkheLearner>>,
}

/// One actuator edit of [`ArkheLearner::remove_remnants`].
pub(super) struct RemnantStep {
    /// Comparators before the edit.
    pub(super) pre_comps: Vec<ComparatorSite>,
    /// Its node map.
    pub(super) old_to_new: Vec<Option<NodeId>>,
    /// The port whose alternative arm was promoted to primary.
    pub(super) promoted_port: Option<u16>,
}

/// What to do with a removal the surgery has just applied.
pub(super) enum RemovalGate {
    /// Do the site's bookkeeping, then remove the remnants.
    Commit(Remnants),
    /// The pre-edit state is back: the edit did not happen.
    Defer,
}

fn subs_of(comparators: &[ComparatorSite], port: u16) -> Vec<NodeId> {
    let of_port = comparators.iter().filter(|c| c.target_port == port);
    of_port.map(|c| c.sub_node).collect()
}

impl ArkheLearner {
    /// The circuit before a removal, taken only if some port has a stored or pending entry.
    pub(super) fn removal_snapshot(&self) -> Option<Box<EditableCircuit>> {
        (0..self.editable.circuit().num_outputs())
            .any(|p| self.port_counterexamples(p).is_some())
            .then(|| Box::new(self.editable.clone()))
    }

    /// After a deferred removal on port `p`: the next tick tries again, and the port does not grow
    /// on this one.
    pub(super) fn defer_removal(
        &mut self,
        p: usize,
        ticks_since_check: u64,
        removal_deferred: &mut [bool],
    ) {
        self.port_states[p].ticks_since_last_check = ticks_since_check;
        removal_deferred[p] = true;
    }

    /// Judges the removal that turned `pre` into the live circuit, before any bookkeeping of it.
    /// `restorable` keeps the whole learner so that a failed actuator can undo the edit.
    pub(super) fn gate_removal(
        &mut self,
        pre: Option<Box<EditableCircuit>>,
        site: &'static str,
        restorable: bool,
    ) -> RemovalGate {
        let Some(pre) = pre else {
            return RemovalGate::Commit(Remnants::default());
        };
        let mut audit = GrowthEvalAudit {
            max_additional_node_evals: self.remaining_candidate_node_eval_budget(),
            ..GrowthEvalAudit::default()
        };
        let mut cones = Vec::new();
        let mut verdict = RemovalJudgement::default();
        for port in 0..self.editable.circuit().num_outputs() {
            let Some(mut gate) = self.exclusion_gate(port) else {
                continue;
            };
            let before = subs_of(pre.economy().comparators(), port);
            let judged = gate.judge_removal(
                (pre.circuit(), &before),
                self.editable.circuit(),
                &subs_of(self.editable.economy().comparators(), port),
                &mut |evals| audit.try_reserve_replay(evals),
            );
            verdict.new_law |= judged.new_law;
            verdict.pending |= judged.pending;
            verdict.unpaid |= judged.unpaid;
            cones.extend(judged.excluded.into_iter().map(|law| (port, law)));
        }
        self.compute_ledger.candidate_replay_node_evals = self
            .compute_ledger
            .candidate_replay_node_evals
            .saturating_add(audit.candidate_replay_node_evals);
        if !verdict.new_law {
            return RemovalGate::Commit(Remnants::default());
        }
        let defer = verdict.pending || verdict.unpaid;
        self.count_removal(site, |counts| {
            counts.judged += 1;
            counts.deferred_pending += u64::from(verdict.pending);
            counts.removal_gate_unpaid += u64::from(verdict.unpaid);
        });
        if defer {
            self.editable = *pre;
            return RemovalGate::Defer;
        }
        let backup = (restorable && !cones.is_empty()).then(|| {
            let mut backup = Box::new(self.clone());
            backup.editable = *pre;
            backup
        });
        RemovalGate::Commit(Remnants {
            site,
            cones,
            backup,
        })
    }

    /// Removes each excluded remnant with the refutation actuator: no new entry, no test index, no
    /// lock reset. `after` sees every edit. `false` when an actuator failed and the pre-edit state
    /// was restored.
    pub(super) fn remove_remnants(
        &mut self,
        remnants: Remnants,
        mut after: impl FnMut(&mut Self, &RemnantStep),
    ) -> bool {
        for (port, identity) in &remnants.cones {
            let comps = self.editable.economy().comparators().to_vec();
            let subs = subs_of(&comps, *port);
            // An earlier removal may have taken this cone, or re-signed it.
            let Some(signature) =
                raw_signature_of_law(self.editable.circuit(), &subs, *port, identity)
            else {
                continue;
            };
            let edit = self.actuate_refutation_with_map(*port, &signature);
            let left = subs_of(self.editable.economy().comparators(), *port);
            if edit.is_none()
                || raw_signature_of_law(self.editable.circuit(), &left, *port, identity).is_some()
            {
                let restored = remnants.backup.is_some();
                if let Some(backup) = remnants.backup {
                    *self = *backup;
                }
                if let Some(state) = self.actions.as_mut() {
                    state.actuation_failed += 1;
                }
                return !restored;
            }
            self.count_removal(remnants.site, |counts| counts.remnants_removed += 1);
            if let Some(Some((old_to_new, promoted_port))) = edit {
                let step = RemnantStep {
                    pre_comps: comps,
                    old_to_new,
                    promoted_port,
                };
                after(self, &step);
            }
        }
        true
    }

    fn count_removal(&mut self, site: &'static str, add: impl FnOnce(&mut RemovalSiteCounts)) {
        if let Some(state) = self.actions.as_mut() {
            let counts = state
                .removals
                .entry(site)
                .or_insert_with(|| RemovalSiteCounts {
                    site: site.to_owned(),
                    ..RemovalSiteCounts::default()
                });
            add(counts);
        }
    }

    /// Removal edits under the exclusion rule, per site (DR #70.21); empty while none was judged.
    #[must_use]
    pub fn removal_gate_counts(&self) -> Vec<RemovalSiteCounts> {
        self.actions
            .as_ref()
            .map_or_else(Vec::new, |s| s.removals.values().cloned().collect())
    }
}
