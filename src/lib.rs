//! Arkhe: Deterministic variable-width modular circuit simulator, yardstick, and neurogenesis platform.
//!
//! Implements the coordinate-free substrate, metabolic economy, online neurogenesis, cross-channel
//! coupling (`M2a`), and redundant comparator (`M2b`) architecture from the Foundational Research Charter v3:
//! - [`rng`]: Domain-separated portable `ChaCha8Rng` streams and deterministic fingerprinting.
//! - [`substrate`]: Exact $\mathbb{Z}_{2^k}$ arithmetic, Level-0 primitives, §2.5 invariants, and evaluators.
//! - [`structural`]: Coordinate-free graph morphogenesis, metabolic economy, sensitivity credit, and online learner.
//! - [`env`]: Finite-state benchmark tiers (`T1`, `T2`, `T3b`, `T3c`), noise, exact $\varepsilon$-machines, and Reeds–Sloane synthesis.
//! - [`metrics`]: Surprisal null models, Minimum Description Length ($L$), and scorecards.
//! - [`baselines`]: Compute-matched prequential baseline harness (`RandomSearch`, `CGP`, `CTW`, `CrossChannelCtw`, `Rnn`, `ReedsSloane`, `Exhaustive`).
//! - [`config`]: Serializable TOML/JSON `ExperimentConfig` and `RunReport` execution.
//! - [`stats`]: Reusable multi-bank pooled Clopper–Pearson and Cochran $\chi^2$/permutation homogeneity statistics.
//! - [`harness`]: Shared benchmark tasks, oracle instrumentation, and paired episode runners.
//! - [`verify_m2a`], [`verify_m2b`]: Pre-registered Milestone 2a (`G2A.1`–`G2A.5`) and Milestone 2b (`G2B.1`–`G2B.5`) verification batteries.
//! - [`verify_m3`]: Milestone 3 (`H4`) free-rider detour library and verified local excision harness.
//! - [`verify_m4a`]: Milestone 4a (`H5`/`H6`) sleep oracle instrumentation, planted spurious injections, and task registry.
//! - [`verify_m4b`]: Milestone 4b theorem discovery & consolidation census, pilot, paired A/B/C exploration, and registered confirmatory verification (`G4B.1`–`G4B.4b`).

pub mod baselines;
pub mod config;
pub mod env;
pub mod harness;
pub mod metrics;
pub mod rng;
pub mod stats;
pub mod structural;
pub mod substrate;
pub mod verify_m2a;
pub mod verify_m2b;
pub mod verify_m3;
pub mod verify_m4a;
pub mod verify_m4b;
pub mod verify_m4c;
pub mod verify_m5;
pub mod verify_m6;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::config::{ExperimentConfig, compute_ground_truth_yardstick, execute_experiment};
use crate::env::{FiniteStateGenerator, GeneratorConfig, NoiseModel};
use crate::substrate::{Width, WireDelayMode};

/// Command-line interface for the Arkhe simulator, yardstick, and verification platform.
#[derive(Debug, Parser)]
#[command(
    name = "arkhe",
    version,
    about = "Deterministic variable-width modular circuit simulator and yardstick"
)]
pub struct Cli {
    /// Subcommand to execute (defaults to printing banner when omitted).
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Supported CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Execute a single reproducible experiment from a TOML configuration file.
    Run {
        /// Path to the input `ExperimentConfig` TOML file.
        #[arg(long)]
        config: PathBuf,
        /// Optional path to write the JSON `RunReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Compute and print exact analytical ground-truth yardstick metrics for a generator.
    Yardstick {
        /// Inline TOML or JSON `GeneratorConfig` table (e.g. `kind = "T1_PeriodicMotif", motif = [0, 1, 3]`).
        #[arg(long)]
        generator: String,
        /// Uniform bit-width $k \in 1..=64$.
        #[arg(long, default_value_t = 1)]
        width: u8,
        /// Optional independent symbol substitution noise rate $\varepsilon \in [0, 1)$ across all channels.
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        epsilon: f64,
    },
    /// Run Milestone 2a cross-channel predictive coupling verification gates (`G2A.1`–`G2A.5`).
    VerifyM2a {
        /// Starting master seed offset (`seed_offset .. seed_offset + seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u32,
        /// Number of master seeds evaluated (per bank when `--banks` is set).
        #[arg(long, default_value_t = 20)]
        seeds: u32,
        /// Simulation horizon T in ticks.
        #[arg(long, default_value_t = verify_m2a::DEFAULT_M2A_HORIZON)]
        horizon: u64,
        /// Number of consecutive seed banks to score (when set, activates multi-bank mode).
        #[arg(long)]
        banks: Option<u32>,
        /// Pre-registered M2a holdout range (30000..=30019 consumed at aa6fb6d and permanently closed).
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags (non-confirmatory; refused on holdout banks).
        #[command(flatten)]
        study: harness::study::StudyArgs,
    },
    /// Run Milestone 2b epistemic comparator economics, loopback & fault-survival verification gates (`G2B.1`–`G2B.5`).
    VerifyM2b {
        /// Starting master seed offset (`seed_offset .. seed_offset + seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u32,
        /// Number of master seeds evaluated (per bank when `--banks` is set).
        #[arg(long, default_value_t = 20)]
        seeds: u32,
        /// Simulation horizon T in ticks.
        #[arg(long, default_value_t = verify_m2b::DEFAULT_M2B_HORIZON)]
        horizon: u64,
        /// Number of consecutive seed banks to score (when set, activates multi-bank mode).
        #[arg(long)]
        banks: Option<u32>,
        /// Pre-registered M2b holdout range (40000..=40019 consumed at b211afa and permanently closed).
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags (non-confirmatory; refused on holdout banks).
        #[command(flatten)]
        study: harness::study::StudyArgs,
    },
    /// Run Milestone 4a confirmatory wake-sleep verification gates (`G4A.1`–`G4A.7`).
    VerifyM4a {
        /// Starting master seed offset (`seed_offset .. seed_offset + banks * seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u64,
        /// Number of master seeds evaluated per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of consecutive seed banks to score.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Pre-registered M4a holdout range (`60000..=60099` consumed once at 0f62e2f under S3 #65 and permanently closed alongside prior holdouts).
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags (non-confirmatory; refused on holdout banks).
        #[command(flatten)]
        study: harness::study::StudyArgs,
        /// Optional worker thread count (defaults to `std::thread::available_parallelism()`).
        #[arg(long)]
        threads: Option<usize>,
        /// Optional path to write the JSON `M4aVerificationReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run Milestone 4b Phase 4 confirmatory verification gates (`G4B.1`–`G4B.4b`, `DR #53`).
    VerifyM4b {
        /// Starting master seed offset (`seed_offset .. seed_offset + banks * seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u64,
        /// Number of master seeds evaluated per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of consecutive seed banks to score.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Reserved holdout override flag; consumed M1–M4b holdout and confirmation banks (`60100..=60199`, `20500..=20599`, etc.) are permanently closed.
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags (non-confirmatory; refused on holdout banks).
        #[command(flatten)]
        study: harness::study::StudyArgs,
        /// Optional worker thread count (defaults to `std::thread::available_parallelism()`).
        #[arg(long)]
        threads: Option<usize>,
        /// Optional path to write the JSON `M4bVerificationReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run Milestone M6 confirmatory verification (`G6.1`-`G6.4`, `DR #71`).
    VerifyM6 {
        /// First master seed.
        #[arg(long)]
        seed_offset: u64,
        /// Seeds per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of banks.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Open the single-shot M6 holdout bank.
        #[arg(long)]
        holdout: bool,
        /// Worker threads.
        #[arg(long)]
        threads: Option<usize>,
        /// Write one binding-trace line per unit and arm.
        #[arg(long)]
        binding_trace: Option<PathBuf>,
        /// Export one causal witness (a correct refutation followed by recovery).
        #[arg(long)]
        witness_out: Option<PathBuf>,
        /// Write the JSON report here instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run Milestone 5 confirmatory variable-width & `TRUNC` verification gates (`G5.1`–`G5.5`, `DR #67`).
    VerifyM5 {
        /// Starting master seed offset (`seed_offset .. seed_offset + banks * seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u64,
        /// Number of master seeds evaluated per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of consecutive seed banks to score.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Single-shot M5 holdout override (`60_300..=60_399`, `5 x 20`, `DR #67` S3-gated).
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags and `--binding-trace <PATH>`.
        #[command(flatten)]
        study: harness::study::StudyArgs,
        /// Optional worker thread count (defaults to `std::thread::available_parallelism()`).
        #[arg(long)]
        threads: Option<usize>,
        /// Optional path to export a self-contained replayable verified `TRUNC` witness JSON.
        #[arg(long)]
        witness_out: Option<PathBuf>,
        /// Optional path to write the JSON `M5VerificationReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run the non-gating Milestone 6 censuses (`F1`-`F4`, active arms; owner-scoped seeds `5_000..=5_199`).
    ExploreM6 {
        /// Starting master seed offset (`seed_offset .. seed_offset + banks * seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u64,
        /// Number of master seeds evaluated per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of consecutive seed banks to score.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Census mode: `feasibility` or `active` (all plan arms).
        #[arg(long, default_value = "feasibility")]
        mode: String,
        /// Task ids, comma separated; default: all (`feasibility`) or `C1`-`C3` (`active`).
        #[arg(long, value_delimiter = ',')]
        tasks: Vec<String>,
        /// Add the consolidating promotion-safety units on `C1`/`C2` (`--mode active` only).
        #[arg(long, default_value_t = false)]
        promotion_safety: bool,
        /// Optional worker thread count (defaults to `std::thread::available_parallelism()`).
        #[arg(long)]
        threads: Option<usize>,
        /// Validate the seed span and exit without running the census.
        #[arg(long, default_value_t = false)]
        dry_run: bool,
        /// Write one binding-counter JSON line per unit and arm (`--mode active` only).
        #[arg(long)]
        binding_trace: Option<PathBuf>,
        /// Optional path to write the JSON `M6ExploreReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run Milestone 4c Phase 4 confirmatory transfer verification gates (`G4C.1`–`G4C.5`, `DR #62`).
    VerifyM4c {
        /// Starting master seed offset (`seed_offset .. seed_offset + banks * seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u64,
        /// Number of master seeds evaluated per bank.
        #[arg(long, default_value_t = 20)]
        seeds: usize,
        /// Number of consecutive seed banks to score.
        #[arg(long, default_value_t = 1)]
        banks: usize,
        /// Reserved holdout override flag; consumed M1–M4c holdout and confirmation banks (`60200..=60299`, `20600..=20699`, etc.) are permanently closed.
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags and `--binding-trace <PATH>`.
        #[command(flatten)]
        study: harness::study::StudyArgs,
        /// Optional worker thread count (defaults to `std::thread::available_parallelism()`).
        #[arg(long)]
        threads: Option<usize>,
        /// Optional path to export a self-contained replayable verified Level-2 witness JSON.
        #[arg(long)]
        witness_out: Option<PathBuf>,
        /// Optional path to write the JSON `M4cVerificationReport` (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run Milestone 3 free-rider resistance and verified local excision verification gates (`G3.1`–`G3.5`).
    VerifyM3 {
        /// Starting master seed offset (`seed_offset .. seed_offset + seeds`).
        #[arg(long, default_value_t = 0)]
        seed_offset: u32,
        /// Number of master seeds evaluated (per bank when `--banks` is set).
        #[arg(long, default_value_t = 20)]
        seeds: u32,
        /// Number of consecutive seed banks to score (when set, activates multi-bank mode).
        #[arg(long)]
        banks: Option<u32>,
        /// Reserved holdout override flag; consumed M3 banks are closed and the M4a bank remains blocked.
        #[arg(long, alias = "allow-holdout", default_value_t = false)]
        holdout: bool,
        /// Opt-in `R-G4` study flags (non-confirmatory; refused on holdout banks).
        #[command(flatten)]
        study: harness::study::StudyArgs,
        /// Optional path to write the JSON verification report (prints to stdout when omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

/// Returns the crate banner string.
#[must_use]
pub fn greeting() -> &'static str {
    "arkhe m0"
}

/// Parses CLI arguments and executes the requested command.
///
/// # Errors
///
/// Returns an error if file I/O, configuration parsing, or verification gates fail.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    run_with_args(std::env::args_os())
}

/// Testable entry point accepting an explicit iterator of OS arguments.
///
/// # Errors
///
/// Returns an error if CLI parsing, configuration execution, or verification gates fail.
pub fn run_with_args<I, T>(args: I) -> Result<(), Box<dyn std::error::Error>>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let raw_args = args
        .into_iter()
        .map(Into::<OsString>::into)
        .collect::<Vec<_>>();
    let cli = Cli::try_parse_from(raw_args.clone())?;
    match cli.command {
        None => {
            println!("{}", greeting());
            Ok(())
        }
        Some(Commands::Run { config, output }) => {
            let text = fs::read_to_string(&config)?;
            let cfg: ExperimentConfig = toml::from_str(&text)?;
            let report = execute_experiment(&cfg)?;
            let json = serde_json::to_string_pretty(&report)?;
            if let Some(out_path) = output {
                fs::write(out_path, json)?;
            } else {
                println!("{json}");
            }
            Ok(())
        }
        Some(Commands::Yardstick {
            generator,
            width,
            epsilon,
        }) => {
            let w = Width::new(width)?;
            let gen_cfg: GeneratorConfig = if generator.trim_start().starts_with('{') {
                serde_json::from_str(&generator)?
            } else {
                toml::from_str(&generator)?
            };
            let clean_preview = gen_cfg.build(w)?;
            let num_ch = clean_preview.channels();
            let noise = if epsilon == 0.0 {
                NoiseModel::None
            } else {
                NoiseModel::IndependentSubstitution {
                    epsilon,
                    channels: (0..num_ch).collect(),
                }
            };
            let gt = compute_ground_truth_yardstick(
                &gen_cfg,
                w,
                WireDelayMode::Combinational,
                &noise,
                256,
                Some(3),
            )?;
            println!("{}", serde_json::to_string_pretty(&gt)?);
            Ok(())
        }
        Some(Commands::VerifyM2a {
            seed_offset,
            seeds,
            horizon,
            banks,
            holdout,
            study,
        }) => with_study(
            &study,
            "verify-m2a",
            u64::from(seed_offset),
            u64::from(seeds) * u64::from(banks.unwrap_or(1)),
            holdout,
            || {
                if let Some(num_banks) = banks {
                    let report = verify_m2a::run_m2a_bank_evaluation(
                        seed_offset,
                        seeds,
                        num_banks,
                        horizon,
                        holdout,
                    )?;
                    println!("{}", serde_json::to_string_pretty(&report)?);
                    if report.all_passed() {
                        Ok(())
                    } else {
                        Err("Milestone 2a bank evaluation failed one or more gates".into())
                    }
                } else {
                    let summary = verify_m2a::run_m2a_verification_suite(
                        seed_offset,
                        seeds,
                        horizon,
                        holdout,
                    )?;
                    println!("{}", serde_json::to_string_pretty(&summary)?);
                    if summary.all_passed {
                        Ok(())
                    } else {
                        Err("Milestone 2a verification failed one or more acceptance gates".into())
                    }
                }
            },
        ),
        Some(Commands::VerifyM2b {
            seed_offset,
            seeds,
            horizon,
            banks,
            holdout,
            study,
        }) => with_study(
            &study,
            "verify-m2b",
            u64::from(seed_offset),
            u64::from(seeds) * u64::from(banks.unwrap_or(1)),
            holdout,
            || {
                if let Some(num_banks) = banks {
                    let report = verify_m2b::run_m2b_bank_evaluation(
                        seed_offset,
                        seeds,
                        num_banks,
                        horizon,
                        holdout,
                    )?;
                    println!("{}", serde_json::to_string_pretty(&report)?);
                    if report.all_passed {
                        Ok(())
                    } else {
                        Err("Milestone 2b bank evaluation failed one or more gates".into())
                    }
                } else {
                    let summary = verify_m2b::run_m2b_verification_suite(
                        seed_offset,
                        seeds,
                        horizon,
                        holdout,
                    )?;
                    println!("{}", serde_json::to_string_pretty(&summary)?);
                    if summary.all_passed {
                        Ok(())
                    } else {
                        Err("Milestone 2b verification failed one or more acceptance gates".into())
                    }
                }
            },
        ),
        Some(Commands::VerifyM4a {
            seed_offset,
            seeds,
            banks,
            holdout,
            study,
            threads,
            output,
        }) => with_study(
            &study,
            "verify-m4a",
            seed_offset,
            (seeds as u64) * (banks as u64),
            holdout,
            || {
                let report =
                    verify_m4a::run_m4a_verification(seed_offset, seeds, banks, holdout, threads)?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(out_path) = output {
                    fs::write(out_path, json)?;
                } else {
                    println!("{json}");
                }
                if report.overall_passed {
                    Ok(())
                } else {
                    Err("Milestone 4a verification failed one or more gates".into())
                }
            },
        ),
        Some(Commands::VerifyM4b {
            seed_offset,
            seeds,
            banks,
            holdout,
            study,
            threads,
            output,
        }) => with_study(
            &study,
            "verify-m4b",
            seed_offset,
            (seeds as u64) * (banks as u64),
            holdout,
            || {
                let report =
                    verify_m4b::run_verify_m4b(seed_offset, seeds, banks, holdout, threads)?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(out_path) = output {
                    if let Some(parent) = out_path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(out_path, json)?;
                } else {
                    println!("{json}");
                }
                if report.overall_passed {
                    Ok(())
                } else {
                    Err("Milestone 4b verification failed one or more gates".into())
                }
            },
        ),
        Some(Commands::VerifyM5 {
            seed_offset,
            seeds,
            banks,
            holdout,
            study,
            threads,
            witness_out,
            output,
        }) => with_study(
            &study,
            "verify-m5",
            seed_offset,
            (seeds as u64).saturating_mul(banks as u64),
            holdout,
            || {
                let report = verify_m5::run_verify_m5_with_options(
                    seed_offset,
                    seeds,
                    banks,
                    holdout,
                    threads,
                    witness_out.as_deref(),
                    None,
                )?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(out_path) = output {
                    if let Some(parent) = out_path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(out_path, json)?;
                } else {
                    println!("{json}");
                }
                if report.overall_passed {
                    Ok(())
                } else {
                    Err("Milestone 5 verification failed one or more gates".into())
                }
            },
        ),
        Some(Commands::VerifyM6 {
            seed_offset,
            seeds,
            banks,
            holdout,
            threads,
            binding_trace,
            witness_out,
            output,
        }) => {
            let report = verify_m6::run_verify_m6(seed_offset, seeds, banks, holdout, threads)?;
            if let Some(path) = binding_trace {
                verify_m6::write_binding_trace(&report, &path)?;
            }
            if let Some(path) = witness_out {
                verify_m6::witness::export_causal_witness(&report.active_records, &path)?;
            }
            let json = serde_json::to_string_pretty(&report)?;
            if let Some(out_path) = output {
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)?;
                }
                fs::write(out_path, json)?;
            } else {
                println!("{json}");
            }
            if report.passed {
                Ok(())
            } else {
                Err("Milestone 6 verification did not pass every gate".into())
            }
        }
        Some(Commands::ExploreM6 {
            seed_offset,
            seeds,
            banks,
            mode,
            tasks,
            promotion_safety,
            threads,
            dry_run,
            binding_trace,
            output,
        }) => {
            if binding_trace.is_some() && mode != harness::m6_explore::EXPLORE_M6_MODE_ACTIVE {
                return Err("--binding-trace requires --mode active".into());
            }
            // Non-gating: findings are data, so a completed census always exits 0.
            let report = harness::m6_explore::run_explore_m6(
                seed_offset,
                seeds,
                banks,
                &mode,
                threads,
                dry_run,
                harness::m6_explore::M6Selection {
                    tasks: &tasks,
                    promotion_safety,
                },
            )?;
            if let Some(path) = binding_trace {
                harness::m6_active::write_binding_trace(&report, &path)?;
            }
            let json = serde_json::to_string_pretty(&report)?;
            if let Some(out_path) = output {
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)?;
                }
                fs::write(out_path, json)?;
            } else {
                println!("{json}");
            }
            Ok(())
        }
        Some(Commands::VerifyM4c {
            seed_offset,
            seeds,
            banks,
            holdout,
            study,
            threads,
            witness_out,
            output,
        }) => with_study(
            &study,
            "verify-m4c",
            seed_offset,
            (seeds as u64) * (banks as u64),
            holdout,
            || {
                let report = verify_m4c::run_verify_m4c_with_witness(
                    seed_offset,
                    seeds,
                    banks,
                    holdout,
                    threads,
                    witness_out.as_deref(),
                )?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(out_path) = output {
                    if let Some(parent) = out_path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(out_path, json)?;
                } else {
                    println!("{json}");
                }
                if report.overall_passed {
                    Ok(())
                } else {
                    Err("Milestone 4c verification failed one or more gates".into())
                }
            },
        ),
        Some(Commands::VerifyM3 {
            seed_offset,
            seeds,
            banks,
            holdout,
            study,
            output,
        }) => with_study(
            &study,
            "verify-m3",
            u64::from(seed_offset),
            u64::from(seeds) * u64::from(banks.unwrap_or(1)),
            holdout,
            || {
                if let Some(num_banks) = banks {
                    let report =
                        verify_m3::run_m3_bank_evaluation(seed_offset, seeds, num_banks, holdout)?;
                    let json = serde_json::to_string_pretty(&report)?;
                    if let Some(out_path) = output {
                        fs::write(out_path, json)?;
                    } else {
                        println!("{json}");
                    }
                    if report.all_passed {
                        Ok(())
                    } else {
                        Err("Milestone 3 bank evaluation failed one or more gates".into())
                    }
                } else {
                    let summary =
                        verify_m3::run_m3_verification_suite(seed_offset, seeds, holdout)?;
                    let json = serde_json::to_string_pretty(&summary)?;
                    if let Some(out_path) = output {
                        fs::write(out_path, json)?;
                    } else {
                        println!("{json}");
                    }
                    if summary.all_passed {
                        Ok(())
                    } else {
                        Err("Milestone 3 verification failed one or more acceptance gates".into())
                    }
                }
            },
        ),
    }
}

/// Runs one verifier invocation inside an `R-G4` study session (identity when no study flag is set).
///
/// The binding trace is written before the verifier's pass/fail result is returned so failing
/// study runs still yield attribution data.
fn with_study<F>(
    study: &harness::study::StudyArgs,
    suite_id: &str,
    seed_offset: u64,
    total_seeds: u64,
    holdout: bool,
    run: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: FnOnce() -> Result<(), Box<dyn std::error::Error>>,
{
    let session = study.begin(suite_id, seed_offset, total_seeds, holdout)?;
    let result = run();
    session.finish()?;
    result
}
