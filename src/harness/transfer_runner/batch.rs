use super::*;
use crate::harness::event_table::EventTable;

/// Runs all unique hoisted sources once and executes all paired `(task, seed)` episodes across
/// `[seed_offset..seed_offset + seeds]` in deterministic task/seed order.
#[must_use]
pub fn run_t4_seed_batch(
    tasks: &[T4TaskPairSpec],
    seed_offset: u64,
    seeds: usize,
    parallel: bool,
) -> (
    BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    Vec<PairedTransferCaseOutcome>,
) {
    let threads = if parallel { None } else { Some(1) };
    let (source_cache, outcomes, _, _) =
        run_t4_seed_batch_with_threads(tasks, seed_offset, seeds, threads);
    (source_cache, outcomes)
}

/// Runs all unique hoisted sources once and executes all paired `(task, seed)` episodes across
/// `[seed_offset..seed_offset + seeds]` with explicit worker thread count, returning
/// `(source_cache, ordered_outcomes, threads_used, wall_clock_seconds)`.
#[must_use]
pub fn run_t4_seed_batch_with_threads(
    tasks: &[T4TaskPairSpec],
    seed_offset: u64,
    seeds: usize,
    threads: Option<usize>,
) -> (
    BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    Vec<PairedTransferCaseOutcome>,
    usize,
    f64,
) {
    let start = std::time::Instant::now();
    let mut unique_sources: BTreeMap<SourceCacheKey, T4SubTaskSpec> = BTreeMap::new();
    for task in tasks {
        unique_sources
            .entry(SourceCacheKey::from_subtask(&task.source_a, 0))
            .or_insert_with(|| task.source_a.clone());
        if let Some(ref sb) = task.source_b {
            unique_sources
                .entry(SourceCacheKey::from_subtask(sb, 0))
                .or_insert_with(|| sb.clone());
        }
        if task.family == T4Family::Level2Composite {
            let mut rhythm = rhythm_kernel_source_subtask(task.width, task.regime);
            retarget_source_noise(task, &mut rhythm);
            unique_sources
                .entry(SourceCacheKey::from_subtask(&rhythm, 0))
                .or_insert(rhythm);
            let mut modular = modular_eqz_delay_source_subtask(task.width, task.regime);
            retarget_source_noise(task, &mut modular);
            unique_sources
                .entry(SourceCacheKey::from_subtask(&modular, 0))
                .or_insert(modular);
        }
    }

    let mut source_jobs: Vec<(SourceCacheKey, T4SubTaskSpec)> = Vec::new();
    for (identity, sub) in &unique_sources {
        for i in 0..seeds {
            let seed = seed_offset + (i as u64);
            source_jobs.push((identity.at_seed(seed), sub.clone()));
        }
    }

    let workers = threads
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(std::num::NonZeroUsize::get)
                .unwrap_or(1)
        })
        .max(1);

    let source_cache: BTreeMap<SourceCacheKey, HoistedSourceEntry> = if workers <= 1 {
        source_jobs
            .into_iter()
            .map(|(k, sub)| {
                let seed = k.seed;
                (k, run_hoisted_source(&sub, seed))
            })
            .collect()
    } else {
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let results = std::sync::Mutex::new(Vec::with_capacity(source_jobs.len()));
        std::thread::scope(|s| {
            for _ in 0..workers.min(source_jobs.len().max(1)) {
                s.spawn(|| {
                    loop {
                        let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if idx >= source_jobs.len() {
                            break;
                        }
                        let (ref k, ref sub) = source_jobs[idx];
                        let res = run_hoisted_source(sub, k.seed);
                        results.lock().expect("source mutex").push((k.clone(), res));
                    }
                });
            }
        });
        results
            .into_inner()
            .expect("source mutex")
            .into_iter()
            .collect()
    };

    let task_oracles: Vec<(FiniteStateSpec, PortLanguageOracle)> = tasks
        .iter()
        .map(|t| {
            let spec = t
                .target
                .to_clean_finite_state_spec()
                .expect("valid clean FiniteStateSpec for T4 target");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            (spec, oracle)
        })
        .collect();

    let mut pair_jobs: Vec<(usize, u64)> = Vec::with_capacity(tasks.len() * seeds);
    for ti in 0..tasks.len() {
        for i in 0..seeds {
            pair_jobs.push((ti, seed_offset + (i as u64)));
        }
    }

    let mut outcomes: Vec<((usize, u64), PairedTransferCaseOutcome)> = if workers <= 1 {
        pair_jobs
            .into_iter()
            .map(|(ti, seed)| {
                let (ref spec, ref oracle) = task_oracles[ti];
                let res =
                    run_paired_transfer_case(&tasks[ti], spec, oracle, seed, &source_cache, None);
                ((ti, seed), res)
            })
            .collect()
    } else {
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let results = std::sync::Mutex::new(Vec::with_capacity(pair_jobs.len()));
        std::thread::scope(|s| {
            for _ in 0..workers.min(pair_jobs.len().max(1)) {
                s.spawn(|| {
                    loop {
                        let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if idx >= pair_jobs.len() {
                            break;
                        }
                        let (ti, seed) = pair_jobs[idx];
                        let (ref spec, ref oracle) = task_oracles[ti];
                        let res = run_paired_transfer_case(
                            &tasks[ti],
                            spec,
                            oracle,
                            seed,
                            &source_cache,
                            None,
                        );
                        results.lock().expect("pair mutex").push(((ti, seed), res));
                    }
                });
            }
        });
        results
            .into_inner()
            .expect("pair mutex")
            .into_iter()
            .collect()
    };

    outcomes.sort_by_key(|(k, _)| *k);
    let ordered = outcomes.into_iter().map(|(_, v)| v).collect();
    let wall_clock_seconds = start.elapsed().as_secs_f64();
    (source_cache, ordered, workers, wall_clock_seconds)
}

/// The per-task table of event-driven search over what `verify-m4c` reports: every cached source,
/// once, and the three target arms of every episode.
#[must_use]
pub fn event_table(
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    outcomes: &[PairedTransferCaseOutcome],
) -> EventTable {
    let mut table = EventTable::default();
    for (key, entry) in source_cache {
        let regime = format!("{:?}", key.regime);
        record_source(&mut table, &key.source_id, &regime, entry);
    }
    for ep in outcomes {
        let regime = format!("{:?}", ep.regime);
        for (arm, run) in [("A", &ep.arm_a), ("B", &ep.arm_b), ("C", &ep.arm_c)] {
            table.record("target", arm, &ep.task_id, &regime, &run.events);
        }
    }
    table
}

/// One cache entry's two learner runs, once.
pub(crate) fn record_source(
    table: &mut EventTable,
    source_id: &str,
    regime: &str,
    entry: &HoistedSourceEntry,
) {
    for (arm, run) in ["source", "wake_reference"].iter().zip(&entry.events) {
        table.record("source", arm, source_id, regime, run);
    }
}
