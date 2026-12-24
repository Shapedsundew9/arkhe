//! Unit evaluation of `verify-m6`: every arm of every `M6a` cell, and the dataset the gates read.

use crate::harness::action_runner::{SeedRecord, run_seed_and_active_unit};
use crate::harness::action_tasks::ActionTaskSpec;
use crate::harness::bank_exec::run_task_seed_banks;
use crate::harness::m6_active::{
    ActiveCellSummary, ActiveSeedRecord, PromotionSeedRecord, summarize_active,
};
use crate::harness::tasks::DEFAULT_M4A_PL_HORIZON;

use super::registry::cell_label;

/// The units of one cell, in seed order.
#[derive(Clone, Debug)]
pub struct M6Cell {
    /// The cell.
    pub spec: ActionTaskSpec,
    /// Passive and `X` arms.
    pub passive: Vec<SeedRecord>,
    /// `I` and `I-Rand`.
    pub active: Vec<ActiveSeedRecord>,
    /// Consolidating units (`C1` and `C2` only).
    pub promotion: Vec<PromotionSeedRecord>,
}

impl M6Cell {
    /// Report label.
    #[must_use]
    pub fn label(&self) -> String {
        cell_label(self.spec)
    }

    /// Whether the cell has consolidating units (DR #70.18).
    #[must_use]
    pub fn promotes(&self) -> bool {
        use crate::env::interactive_tasks::M6TaskKind;
        matches!(
            self.spec.kind,
            M6TaskKind::SpuriousFork | M6TaskKind::SpuriousComparatorPair
        )
    }

    /// The census table of the cell.
    #[must_use]
    pub fn summary(&self) -> ActiveCellSummary {
        summarize_active(self.spec, &self.passive, &self.active)
    }
}

/// Everything the gates read.
#[derive(Clone, Debug)]
pub struct M6Dataset {
    /// Substrate-tick horizon per arm.
    pub horizon: u64,
    /// Seeds per bank.
    pub seeds_per_bank: usize,
    /// Banks.
    pub banks: usize,
    /// Cells, in registry order.
    pub cells: Vec<M6Cell>,
}

impl M6Dataset {
    /// `banks * seeds_per_bank`.
    #[must_use]
    pub const fn total_seeds(&self) -> usize {
        self.banks * self.seeds_per_bank
    }
}

/// Runs every unit of `cells`. The caller has checked the seed range.
///
/// # Errors
///
/// Returns a message if a unit cannot be built.
pub(super) fn run_dataset(
    cells: &[ActionTaskSpec],
    seed_offset: u64,
    seeds_per_bank: usize,
    banks: usize,
    threads: Option<usize>,
) -> Result<(M6Dataset, usize), String> {
    let horizon = DEFAULT_M4A_PL_HORIZON;
    let exec = run_task_seed_banks(
        cells,
        cells,
        seed_offset,
        seeds_per_bank * banks,
        threads,
        |spec, _, seed| run_seed_and_active_unit(*spec, seed, horizon, true),
    );
    let threads_used = exec.threads_used;
    let mut out = Vec::with_capacity(cells.len());
    for (&spec, results) in cells.iter().zip(exec.results_by_task) {
        let mut cell = M6Cell {
            spec,
            passive: Vec::new(),
            active: Vec::new(),
            promotion: Vec::new(),
        };
        for result in results {
            let (record, unit, runs) = result?;
            if !runs.is_empty() {
                cell.promotion.push(PromotionSeedRecord {
                    task: record.task.clone(),
                    width_bits: record.width_bits,
                    regime: record.regime.clone(),
                    seed: record.seed,
                    runs,
                });
            }
            cell.active.push(ActiveSeedRecord::new(spec, &record, unit));
            cell.passive.push(record);
        }
        out.push(cell);
    }
    let dataset = M6Dataset {
        horizon,
        seeds_per_bank,
        banks,
        cells: out,
    };
    Ok((dataset, threads_used))
}
