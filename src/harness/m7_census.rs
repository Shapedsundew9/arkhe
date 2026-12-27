//! M7a census: the C1 phase profile and the `explore-m7` parts C2 (periods) and C3 (cost curves).
//! Measurement only; `explore-m7` is removed in Phase 6.

pub mod curves;
mod paired;
pub mod periods;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use crate::config::BuildProvenance;
use crate::stats::check_milestone_seed_range;
use crate::structural::phase_clock::{self, Phase};

/// Command name, the owner of the `M7a_Exploratory` seed range.
pub const EXPLORE_M7_SUITE_ID: &str = "explore-m7";

/// Time and entries of one phase.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct PhaseRow {
    /// Exclusive nanoseconds, summed over threads.
    pub nanos: u64,
    /// Entries, summed over threads.
    pub entries: u64,
}

/// The `--profile-out` file.
#[derive(Clone, Debug, Serialize)]
pub struct PhaseProfile {
    /// Suite name.
    pub suite: String,
    /// Build.
    pub provenance: BuildProvenance,
    /// First master seed.
    pub seed_offset: u64,
    /// Seeds in the run (`seeds * banks`).
    pub seeds: u64,
    /// Worker threads.
    pub threads: usize,
    /// Wall-clock seconds of the suite call.
    pub wall_seconds: f64,
    /// Phase label to time.
    pub phases: BTreeMap<String, PhaseRow>,
    /// Sum of the ledger node evaluations of the arms in the report; `None` if the report has none.
    pub arm_ledger_node_evals_sum: Option<u64>,
    /// Node evaluations that exact sensitivity reuse did not perform. The ledger charges them.
    pub sensitivity_reuse_saved_node_evals: u64,
}

/// A profile being taken: the clock runs from [`ProfileRun::start`] to [`ProfileRun::write`].
pub struct ProfileRun {
    path: PathBuf,
    start: Instant,
}

impl ProfileRun {
    /// Turns the phase clock on when `path` is given.
    #[must_use]
    pub fn start(path: Option<PathBuf>) -> Option<Self> {
        let path = path?;
        phase_clock::set_enabled(true);
        Some(Self {
            path,
            start: Instant::now(),
        })
    }

    /// Stops the clock and writes the profile.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be written.
    pub fn write(
        self,
        suite: &str,
        seed_offset: u64,
        seeds: u64,
        threads: usize,
        node_evals: Option<u64>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let wall_seconds = self.start.elapsed().as_secs_f64();
        phase_clock::set_enabled(false);
        let totals = phase_clock::snapshot();
        let phases = Phase::ALL
            .iter()
            .map(|&p| {
                let row = PhaseRow {
                    nanos: totals.nanos[p as usize],
                    entries: totals.entries[p as usize],
                };
                (p.label().to_owned(), row)
            })
            .collect();
        write_json(
            &self.path,
            &PhaseProfile {
                suite: suite.to_owned(),
                provenance: BuildProvenance::current(),
                seed_offset,
                seeds,
                threads,
                wall_seconds,
                phases,
                arm_ledger_node_evals_sum: node_evals,
                sensitivity_reuse_saved_node_evals: phase_clock::saved_node_evals(),
            },
        )
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(value)?)?;
    Ok(())
}

/// Census part run by `explore-m7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, Serialize)]
pub enum Part {
    /// Periodic motifs under current and raised ring limits.
    C2,
    /// Cost curves of step, sensitivity snapshot and ancestry.
    C3,
    /// `G7a.3`: event-driven search off and on, paired by seed.
    G7a3,
}

/// Arguments of `explore-m7`. There is no holdout option.
#[derive(Clone, Debug, clap::Args)]
pub struct ExploreM7Args {
    /// Census part.
    #[arg(long, value_enum)]
    pub part: Part,
    /// First master seed.
    #[arg(long)]
    pub seed_offset: u64,
    /// Seeds per cell (C2).
    #[arg(long, default_value_t = 20)]
    pub seeds: u64,
    /// Worker threads of C2 (C3 always runs on one).
    #[arg(long)]
    pub threads: Option<usize>,
    /// JSON output path.
    #[arg(long)]
    pub output: PathBuf,
}

#[derive(Serialize)]
struct Report<C, R, S> {
    suite: &'static str,
    part: Part,
    provenance: BuildProvenance,
    seed_offset: u64,
    seeds: u64,
    threads: usize,
    configuration: C,
    records: R,
    summary: S,
    wall_seconds: f64,
}

/// Refuses a seed range outside the command's reach before any other work.
///
/// # Errors
///
/// Returns the refusal message.
pub fn check_explore_m7_seed_range(seed_offset: u64, seeds: u64) -> Result<(), String> {
    if seeds == 0 {
        return Err("explore-m7 requires --seeds >= 1".to_owned());
    }
    check_milestone_seed_range(EXPLORE_M7_SUITE_ID, seed_offset, seeds, false)
}

/// Runs `explore-m7` and writes its report.
///
/// # Errors
///
/// Returns an error on a refused seed range, a unit that cannot be built or a write failure.
pub fn run_explore_m7(args: &ExploreM7Args) -> Result<(), Box<dyn std::error::Error>> {
    check_explore_m7_seed_range(args.seed_offset, args.seeds)?;
    let start = Instant::now();
    match args.part {
        Part::C2 => {
            let threads = args.threads.unwrap_or_else(|| {
                std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
            });
            let grid = periods::Grid::census(args.seed_offset, args.seeds);
            let records = periods::run(&grid, threads)?;
            let summary = periods::summarise(&records);
            write_json(
                &args.output,
                &Report {
                    suite: EXPLORE_M7_SUITE_ID,
                    part: args.part,
                    provenance: BuildProvenance::current(),
                    seed_offset: args.seed_offset,
                    seeds: args.seeds,
                    threads,
                    configuration: periods::configuration(&grid),
                    records,
                    summary,
                    wall_seconds: start.elapsed().as_secs_f64(),
                },
            )
        }
        Part::G7a3 => {
            let threads = args.threads.unwrap_or_else(|| {
                std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
            });
            let records = paired::run(args.seed_offset, args.seeds, threads)?;
            let summary = paired::summarise(&records);
            write_json(
                &args.output,
                &Report {
                    suite: EXPLORE_M7_SUITE_ID,
                    part: args.part,
                    provenance: BuildProvenance::current(),
                    seed_offset: args.seed_offset,
                    seeds: args.seeds,
                    threads,
                    configuration: paired::configuration(),
                    records,
                    summary,
                    wall_seconds: start.elapsed().as_secs_f64(),
                },
            )
        }
        Part::C3 => {
            let plan = curves::Plan::census(args.seed_offset);
            let records = curves::run(&plan)?;
            let summary = curves::summarise(&records);
            write_json(
                &args.output,
                &Report {
                    suite: EXPLORE_M7_SUITE_ID,
                    part: args.part,
                    provenance: BuildProvenance::current(),
                    seed_offset: args.seed_offset,
                    seeds: args.seeds,
                    threads: 1,
                    configuration: curves::configuration(&plan),
                    records,
                    summary,
                    wall_seconds: start.elapsed().as_secs_f64(),
                },
            )
        }
    }
}
