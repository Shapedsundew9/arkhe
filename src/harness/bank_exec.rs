//! Deterministic task-by-seed execution shared by retained verification suites.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Extrapolated 200-seed runtime gate ceiling in seconds (30 minutes).
pub const PHASE3_RUNTIME_GATE_200_SEEDS_MAX_SECONDS: f64 = 1_800.0;

/// Extrapolated 200-seed runtime gate summary (`<= 30 min`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExploreRuntimeProjection {
    pub measured_seeds: usize,
    pub wall_clock_seconds: f64,
    pub seconds_per_seed: f64,
    pub projected_200_seeds_seconds: f64,
    pub within_30_min_gate: bool,
}

pub(crate) fn build_runtime_projection(
    total_seeds: usize,
    wall_clock_seconds: f64,
) -> ExploreRuntimeProjection {
    let seconds_per_seed = wall_clock_seconds / (total_seeds.max(1) as f64);
    let projected_200_seeds_seconds = seconds_per_seed * 200.0;
    ExploreRuntimeProjection {
        measured_seeds: total_seeds,
        wall_clock_seconds,
        seconds_per_seed,
        projected_200_seeds_seconds,
        within_30_min_gate: projected_200_seeds_seconds
            <= PHASE3_RUNTIME_GATE_200_SEEDS_MAX_SECONDS,
    }
}

pub(crate) struct BankExecution<T> {
    pub(crate) results_by_task: Vec<Vec<T>>,
    pub(crate) threads_used: usize,
    pub(crate) wall_clock_seconds: f64,
}

pub(crate) fn run_task_seed_banks<Task, Metadata, Outcome, Run>(
    tasks: &[Task],
    task_metadata: &[Metadata],
    seed_offset: u64,
    total_seeds: usize,
    threads: Option<usize>,
    run: Run,
) -> BankExecution<Outcome>
where
    Task: Sync,
    Metadata: Sync,
    Outcome: Send,
    Run: Fn(&Task, &Metadata, u64) -> Outcome + Sync,
{
    assert_eq!(tasks.len(), task_metadata.len(), "task metadata mismatch");
    let default_threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .max(1);
    let requested_threads = threads.unwrap_or(default_threads).max(1);

    let mut work_items = Vec::with_capacity(tasks.len() * total_seeds);
    for seed_idx in 0..total_seeds {
        for task_idx in 0..tasks.len() {
            work_items.push((task_idx, seed_idx));
        }
    }
    let threads_used = requested_threads.min(work_items.len()).max(1);
    let slots: Vec<Vec<Mutex<Option<Outcome>>>> = (0..tasks.len())
        .map(|_| (0..total_seeds).map(|_| Mutex::new(None)).collect())
        .collect();
    let next_idx = AtomicUsize::new(0);

    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads_used {
            let next_idx = &next_idx;
            let work_items = &work_items;
            let slots = &slots;
            let run = &run;
            scope.spawn(move || {
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= work_items.len() {
                        break;
                    }
                    let (task_idx, seed_idx) = work_items[idx];
                    let seed = seed_offset.saturating_add(seed_idx as u64);
                    let result = run(&tasks[task_idx], &task_metadata[task_idx], seed);
                    *slots[task_idx][seed_idx]
                        .lock()
                        .expect("paired runner slot lock") = Some(result);
                }
            });
        }
    });
    let wall_clock_seconds = start.elapsed().as_secs_f64();
    let results_by_task = slots
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|slot| {
                    slot.into_inner()
                        .expect("paired runner slot lock")
                        .expect("paired runner seed evaluated")
                })
                .collect()
        })
        .collect();

    BankExecution {
        results_by_task,
        threads_used,
        wall_clock_seconds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_seed_banks_preserve_task_and_seed_order_across_thread_counts() {
        let run = |task: &u8, metadata: &u8, seed| (*task, *metadata, seed);
        let serial = run_task_seed_banks(&[4, 8], &[1, 2], u64::MAX - 1, 3, Some(1), run);
        let parallel = run_task_seed_banks(&[4, 8], &[1, 2], u64::MAX - 1, 3, Some(8), run);

        assert_eq!(serial.threads_used, 1);
        assert_eq!(parallel.threads_used, 6);
        assert_eq!(parallel.results_by_task, serial.results_by_task);
        assert_eq!(
            serial.results_by_task,
            vec![
                vec![(4, 1, u64::MAX - 1), (4, 1, u64::MAX), (4, 1, u64::MAX)],
                vec![(8, 2, u64::MAX - 1), (8, 2, u64::MAX), (8, 2, u64::MAX)],
            ]
        );
    }
}
