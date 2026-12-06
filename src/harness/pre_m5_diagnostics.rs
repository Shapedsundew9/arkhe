//! Frozen pre-M5 diagnostic CLI protocol for the WP2 budget and WP3 noise allocations.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Component, Path};
use std::process::Command;
use std::time::Instant;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::env::{
    FiniteStateGenerator, NoiseModel, NoiseModelIdentity, channel_substitution_entropy_bits,
    compound_reactive_entropy_bits,
};
use crate::harness::oracle::PortLanguageOracle;
use crate::harness::t4_tasks::{
    T4Family, T4GeneratorSpec, T4Regime, T4SubTaskSpec, T4TaskPairSpec, t4_task_registry,
};
use crate::harness::transfer_runner::{
    HoistedSourceEntry, PairedTargetEnvelopeIntervention, PairedTransferCaseOutcome,
    SourceAccountingAudit, SourceCacheKey, TargetEnvelopeFactor, audit_source_accounting,
    run_paired_target_envelope_intervention_from_baseline, run_t4_seed_batch_with_threads,
};
use crate::stats::{
    PRE_M5_DIAGNOSTIC_RANGES, PreM5DiagnosticOwner, check_pre_m5_diagnostic_seed_range,
};

/// Frozen manifest shipped with this diagnostic protocol.
pub const PRE_M5_DIAGNOSTIC_MANIFEST: &str =
    include_str!("../../docs/manifests/pre_m5_diagnostic_manifest.json");

/// Stable owner/allocation selector for the two reserved pre-M5 banks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum PreM5DiagnosticAllocation {
    Budget,
    Noise,
}

impl PreM5DiagnosticAllocation {
    #[must_use]
    pub const fn owner(self) -> PreM5DiagnosticOwner {
        match self {
            Self::Budget => PreM5DiagnosticOwner::Budget,
            Self::Noise => PreM5DiagnosticOwner::Noise,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Budget => "budget",
            Self::Noise => "noise",
        }
    }
}

/// Exact provenance captured before a diagnostic run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticProvenance {
    pub source_commit: String,
    pub git_dirty: bool,
    pub dirty_files: Vec<String>,
    pub argv: Vec<String>,
    pub exact_command: String,
}

/// Inclusive/exclusive seed allocation record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticSeedAllocation {
    pub owner: PreM5DiagnosticAllocation,
    pub seed_offset: u64,
    pub seeds: u64,
    pub first_inclusive: u64,
    pub end_exclusive: u64,
    pub last_inclusive: u64,
}

/// Frozen source/target and effective-noise configuration for one registered task.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticTaskConfiguration {
    pub task_id: String,
    pub family: T4Family,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub source_a: DiagnosticSubtaskConfiguration,
    pub source_b: Option<DiagnosticSubtaskConfiguration>,
    pub target: DiagnosticSubtaskConfiguration,
    pub num_noisy_inputs: usize,
    pub channel_substitution_entropy_bits: f64,
    pub compound_reactive_entropy_bits: f64,
}

/// Effective noise and stable identity for one T4 source or target sub-task.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticSubtaskConfiguration {
    pub id: String,
    pub source_id: String,
    pub channels: u16,
    pub epsilon_symbol: f64,
    pub noise_identity: NoiseModelIdentity,
}

/// One matched q/noise point in the WP3 sweep.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticNoisePoint {
    pub per_bit_flip_probability: f64,
}

/// Configuration retained for each point report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticPointConfiguration {
    pub envelope_factor: u64,
    pub noise_point: Option<DiagnosticNoisePoint>,
    pub tasks: Vec<DiagnosticTaskConfiguration>,
}

/// Canonical case results for one allocation point.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "cases", rename_all = "snake_case")]
pub enum DiagnosticCases {
    Budget(Vec<PairedTargetEnvelopeIntervention>),
    Noise(Vec<PairedTransferCaseOutcome>),
}

/// Complete raw machine-readable output for one factor or q point.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticPointReport {
    pub point_id: String,
    pub configuration: DiagnosticPointConfiguration,
    pub source_cache_keys: Vec<SourceCacheKey>,
    pub cases: DiagnosticCases,
    pub case_errors: Vec<String>,
    pub source_accounting_audit: SourceAccountingAudit,
    pub analysis_allowed: bool,
    pub analysis_refusal: Option<String>,
    pub elapsed_seconds: f64,
}

/// Raw run report emitted by `arkhe pre-m5-diagnostic`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreM5DiagnosticReport {
    pub schema_version: u32,
    pub manifest_path: String,
    pub provenance: DiagnosticProvenance,
    pub seeds: DiagnosticSeedAllocation,
    pub arms: Vec<String>,
    pub source_cache_identity_fields: Vec<String>,
    pub source_cache_identity_note: String,
    pub points: Vec<DiagnosticPointReport>,
    pub elapsed_seconds: f64,
    pub output_path: String,
}

/// WP3 q points frozen by the matched-per-bit protocol.
pub const PRE_M5_NOISE_Q_POINTS: [f64; 5] = [0.0, 0.0251, 0.0267, 0.0333, 0.05];

fn diagnostic_range(owner: PreM5DiagnosticOwner) -> Result<(u64, u64), String> {
    PRE_M5_DIAGNOSTIC_RANGES
        .iter()
        .find(|range| range.owner == owner)
        .map(|range| (range.start, range.end_inclusive))
        .ok_or_else(|| format!("missing diagnostic reservation for {owner:?}"))
}

/// Validates an explicit, nonempty seed span as wholly contained in its dedicated reservation.
///
/// The canonical guard is always called first, then this runner-specific ownership/containment
/// check rejects any span outside the exact owner allocation, including arithmetic overflow.
///
/// # Errors
///
/// Returns a refusal for overflow, an empty span, wrong ownership, or incomplete containment.
pub fn validate_pre_m5_diagnostic_seed_range(
    allocation: PreM5DiagnosticAllocation,
    seed_offset: u64,
    seeds: usize,
) -> Result<DiagnosticSeedAllocation, String> {
    let seeds_u64 = u64::try_from(seeds)
        .map_err(|_| "pre-M5 diagnostic seed count does not fit in u64".to_owned())?;
    let owner = allocation.owner();
    check_pre_m5_diagnostic_seed_range(owner, seed_offset, seeds_u64, false)?;
    if seeds == 0 {
        return Err(format!(
            "refusing empty pre-M5 {} diagnostic span",
            allocation.as_str()
        ));
    }
    let last = seed_offset
        .checked_add(seeds_u64 - 1)
        .ok_or_else(|| "pre-M5 diagnostic seed span overflows u64".to_owned())?;
    let end_exclusive = last
        .checked_add(1)
        .ok_or_else(|| "pre-M5 diagnostic end-exclusive seed overflows u64".to_owned())?;
    let (start, range_last) = diagnostic_range(owner)?;
    if seed_offset < start || last > range_last {
        return Err(format!(
            "refusing pre-M5 {} diagnostic span {seed_offset}..={last}: entire nonempty span must be inside {start}..={range_last}",
            allocation.as_str()
        ));
    }
    Ok(DiagnosticSeedAllocation {
        owner: allocation,
        seed_offset,
        seeds: seeds_u64,
        first_inclusive: seed_offset,
        end_exclusive,
        last_inclusive: last,
    })
}

/// Validates that raw diagnostic JSON is written beneath `/tmp/`, never into the source tree.
///
/// # Errors
///
/// Returns an error for a relative path, parent traversal, or non-file path.
pub fn validate_pre_m5_output_path(path: &Path) -> Result<(), String> {
    let relative = path.strip_prefix("/tmp").map_err(|_| {
        format!(
            "pre-M5 diagnostic output must be under /tmp: {}",
            path.display()
        )
    })?;
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!(
            "pre-M5 diagnostic output must be a file path beneath /tmp without traversal: {}",
            path.display()
        ));
    }
    Ok(())
}

/// Returns the eight canonical Noisy related cells in registry order.
#[must_use]
pub fn pre_m5_related_noisy_tasks() -> Vec<T4TaskPairSpec> {
    t4_task_registry()
        .into_iter()
        .filter(|task| {
            task.regime == T4Regime::Noisy && !matches!(task.family, T4Family::UnrelatedControl)
        })
        .collect()
}

fn set_stationary_noise(subtask: &mut T4SubTaskSpec, epsilon_symbol: f64) {
    let channels = subtask
        .build_clean_generator()
        .expect("registered T4 sub-task generator must be valid")
        .channels();
    subtask.epsilon = epsilon_symbol;
    subtask.noise = if epsilon_symbol == 0.0 {
        NoiseModel::None
    } else {
        NoiseModel::IndependentSubstitution {
            epsilon: epsilon_symbol,
            channels: (0..channels).collect(),
        }
    };
    subtask
        .noise
        .validate(channels)
        .expect("matched-per-bit diagnostic noise must be valid");
}

fn target_num_noisy_inputs(task: &T4TaskPairSpec) -> usize {
    match &task.target.generator {
        T4GeneratorSpec::ComposedTarget { .. } => 2,
        T4GeneratorSpec::SharedRingComposedTarget { drivers, .. } if drivers.len() >= 2 => 2,
        _ => panic!("registered related T4 target lacks a declared two-driver output cone"),
    }
}

/// Converts a per-bit flip probability to the existing symbol-substitution channel parameter.
///
/// The implementation's declared symmetric substitution channel gives
/// `q = epsilon_symbol * 2^(k-1) / (2^k-1)`.
///
/// # Errors
///
/// Returns an error for an invalid q or an unsupported width.
pub fn symbol_epsilon_for_per_bit_q(q: f64, width_bits: u8) -> Result<f64, String> {
    if !q.is_finite() || !(0.0..=0.5).contains(&q) {
        return Err(format!(
            "per-bit flip probability q={q} is outside [0, 0.5]"
        ));
    }
    if !(1..=63).contains(&width_bits) {
        return Err(format!("width k={width_bits} is unsupported for q mapping"));
    }
    let cardinality = (1u128 << width_bits) as f64;
    let symbol_epsilon = q * (cardinality - 1.0) / (cardinality / 2.0);
    if !symbol_epsilon.is_finite() || symbol_epsilon >= 1.0 {
        return Err(format!(
            "mapped symbol epsilon {symbol_epsilon} is invalid for q={q}, k={width_bits}"
        ));
    }
    Ok(symbol_epsilon)
}

/// Applies one frozen matched-q point to all eight source and target sub-tasks.
///
/// # Errors
///
/// Returns an error if the q-to-symbol mapping is invalid for a registered width.
pub fn pre_m5_tasks_at_noise_q(q: f64) -> Result<Vec<T4TaskPairSpec>, String> {
    let mut tasks = pre_m5_related_noisy_tasks();
    for task in &mut tasks {
        let epsilon_symbol = symbol_epsilon_for_per_bit_q(q, task.width.bits())?;
        set_stationary_noise(&mut task.source_a, epsilon_symbol);
        if let Some(source_b) = &mut task.source_b {
            set_stationary_noise(source_b, epsilon_symbol);
        }
        set_stationary_noise(&mut task.target, epsilon_symbol);
    }
    Ok(tasks)
}

fn subtask_configuration(subtask: &T4SubTaskSpec) -> DiagnosticSubtaskConfiguration {
    DiagnosticSubtaskConfiguration {
        id: subtask.id.clone(),
        source_id: subtask.source_id.clone(),
        channels: subtask
            .build_clean_generator()
            .expect("registered T4 sub-task generator must be valid")
            .channels(),
        epsilon_symbol: subtask.epsilon,
        noise_identity: subtask.noise_identity(),
    }
}

fn point_tasks_configuration(
    tasks: &[T4TaskPairSpec],
    _q: Option<f64>,
) -> Vec<DiagnosticTaskConfiguration> {
    tasks
        .iter()
        .map(|task| {
            let num_noisy_inputs = target_num_noisy_inputs(task);
            DiagnosticTaskConfiguration {
                task_id: task.id.clone(),
                family: task.family,
                width_bits: task.width.bits(),
                regime: task.regime,
                source_a: subtask_configuration(&task.source_a),
                source_b: task.source_b.as_ref().map(subtask_configuration),
                target: subtask_configuration(&task.target),
                num_noisy_inputs,
                channel_substitution_entropy_bits: channel_substitution_entropy_bits(
                    task.target.epsilon,
                    task.width.bits(),
                ),
                compound_reactive_entropy_bits: compound_reactive_entropy_bits(
                    task.target.epsilon,
                    num_noisy_inputs,
                    task.width.bits(),
                ),
            }
        })
        .collect()
}

fn provenance(argv: &[OsString]) -> Result<DiagnosticProvenance, String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let output = Command::new("git")
            .args(args)
            .output()
            .map_err(|error| format!("failed to inspect git provenance: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "git provenance command failed ({}): {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let argv = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let dirty_text = git(&["status", "--porcelain", "--untracked-files=normal"])?;
    let dirty_files: Vec<String> = dirty_text
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(DiagnosticProvenance {
        source_commit: git(&["rev-parse", "HEAD"])?,
        git_dirty: !dirty_files.is_empty(),
        dirty_files,
        exact_command: argv
            .iter()
            .map(|arg| {
                if arg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./:=+".contains(&b))
                {
                    arg.clone()
                } else {
                    format!("'{}'", arg.replace('\'', "'\"'\"'"))
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        argv,
    })
}

fn oracles(tasks: &[T4TaskPairSpec]) -> Vec<(crate::env::FiniteStateSpec, PortLanguageOracle)> {
    tasks
        .iter()
        .map(|task| {
            let spec = task
                .target
                .to_clean_finite_state_spec()
                .expect("registered T4 target exports to a clean finite-state spec");
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            (spec, oracle)
        })
        .collect()
}

fn source_cache_keys(cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>) -> Vec<SourceCacheKey> {
    cache.keys().cloned().collect()
}

fn finalize_audit(
    tasks: &[T4TaskPairSpec],
    cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    outcomes: &[PairedTransferCaseOutcome],
) -> (SourceAccountingAudit, bool, Option<String>) {
    let audit = audit_source_accounting(tasks, cache, outcomes);
    let refusal = audit.require_complete_for_diagnostics().err();
    (audit, refusal.is_none(), refusal)
}

fn run_budget(
    seeds: &DiagnosticSeedAllocation,
    threads: Option<usize>,
) -> Result<Vec<DiagnosticPointReport>, String> {
    let tasks = pre_m5_related_noisy_tasks();
    let (cache, canonical, _workers, _baseline_seconds) =
        run_t4_seed_batch_with_threads(&tasks, seeds.seed_offset, seeds.seeds as usize, threads);
    let oracle_specs = oracles(&tasks);
    let task_indices = tasks
        .iter()
        .enumerate()
        .map(|(i, task)| (task.id.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut points = Vec::with_capacity(2);
    for (factor, target_factor) in [
        (1_u64, TargetEnvelopeFactor::Identity),
        (2_u64, TargetEnvelopeFactor::Double),
    ] {
        let started = Instant::now();
        let mut paired = Vec::with_capacity(canonical.len());
        let mut errors = Vec::new();
        for baseline in &canonical {
            let task_index = *task_indices
                .get(baseline.task_id.as_str())
                .ok_or_else(|| format!("unknown baseline task {}", baseline.task_id))?;
            let (spec, oracle) = &oracle_specs[task_index];
            match run_paired_target_envelope_intervention_from_baseline(
                &tasks[task_index],
                spec,
                oracle,
                baseline.clone(),
                &cache,
                target_factor,
            ) {
                Ok(case) => paired.push(case),
                Err(error) => errors.push(format!(
                    "task={} seed={}: {error}",
                    baseline.task_id, baseline.seed
                )),
            }
        }
        let outcomes = paired
            .iter()
            .map(|case| case.intervention.clone())
            .collect::<Vec<_>>();
        let (audit, mut analysis_allowed, mut refusal) = finalize_audit(&tasks, &cache, &outcomes);
        if !errors.is_empty() {
            analysis_allowed = false;
            refusal = Some(match refusal {
                Some(message) => format!("{message}; {} paired cap case error(s)", errors.len()),
                None => format!("{} paired cap case error(s)", errors.len()),
            });
        }
        points.push(DiagnosticPointReport {
            point_id: format!("budget_factor_{factor}"),
            configuration: DiagnosticPointConfiguration {
                envelope_factor: factor,
                noise_point: None,
                tasks: point_tasks_configuration(&tasks, None),
            },
            source_cache_keys: source_cache_keys(&cache),
            cases: DiagnosticCases::Budget(paired),
            case_errors: errors,
            source_accounting_audit: audit,
            analysis_allowed,
            analysis_refusal: refusal,
            elapsed_seconds: started.elapsed().as_secs_f64(),
        });
    }
    Ok(points)
}

fn run_noise(
    seeds: &DiagnosticSeedAllocation,
    threads: Option<usize>,
) -> Result<Vec<DiagnosticPointReport>, String> {
    let mut points = Vec::with_capacity(PRE_M5_NOISE_Q_POINTS.len());
    for &q in &PRE_M5_NOISE_Q_POINTS {
        let started = Instant::now();
        let tasks = pre_m5_tasks_at_noise_q(q)?;
        let (cache, outcomes, _, _) = run_t4_seed_batch_with_threads(
            &tasks,
            seeds.seed_offset,
            seeds.seeds as usize,
            threads,
        );
        let (audit, analysis_allowed, refusal) = finalize_audit(&tasks, &cache, &outcomes);
        points.push(DiagnosticPointReport {
            point_id: format!("noise_q_{q}"),
            configuration: DiagnosticPointConfiguration {
                envelope_factor: 1,
                noise_point: Some(DiagnosticNoisePoint {
                    per_bit_flip_probability: q,
                }),
                tasks: point_tasks_configuration(&tasks, Some(q)),
            },
            source_cache_keys: source_cache_keys(&cache),
            cases: DiagnosticCases::Noise(outcomes),
            case_errors: Vec::new(),
            source_accounting_audit: audit,
            analysis_allowed,
            analysis_refusal: refusal,
            elapsed_seconds: started.elapsed().as_secs_f64(),
        });
    }
    Ok(points)
}

/// Runs one frozen diagnostic allocation after applying its reservation and ownership checks.
///
/// A max-node or incomplete audit is retained in the raw report and refuses analysis only after
/// the shared runners have completed. This function never cancels or panics inside those runners.
///
/// # Errors
///
/// Returns an error for an invalid allocation, git provenance failure, or paired-run setup error.
pub fn run_pre_m5_diagnostic(
    allocation: PreM5DiagnosticAllocation,
    seed_offset: u64,
    seeds: usize,
    threads: Option<usize>,
    output_path: &Path,
    argv: &[OsString],
) -> Result<PreM5DiagnosticReport, String> {
    let seeds = validate_pre_m5_diagnostic_seed_range(allocation, seed_offset, seeds)?;
    validate_pre_m5_output_path(output_path)?;
    let source_provenance = provenance(argv)?;
    let started = Instant::now();
    let points = match allocation {
        PreM5DiagnosticAllocation::Budget => run_budget(&seeds, threads)?,
        PreM5DiagnosticAllocation::Noise => run_noise(&seeds, threads)?,
    };
    Ok(PreM5DiagnosticReport {
        schema_version: 1,
        manifest_path: "docs/manifests/pre_m5_diagnostic_manifest.json".to_owned(),
        provenance: source_provenance,
        seeds,
        arms: vec!["A".to_owned(), "B".to_owned(), "C".to_owned()],
        source_cache_identity_fields: vec![
            "source_id".to_owned(),
            "width_bits".to_owned(),
            "regime".to_owned(),
            "noise".to_owned(),
            "seed".to_owned(),
        ],
        source_cache_identity_note:
            "noise is the canonical NoiseModelIdentity (IEEE-754 epsilon bits and sorted channels)"
                .to_owned(),
        points,
        elapsed_seconds: started.elapsed().as_secs_f64(),
        output_path: output_path.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_seed_spans_are_nonempty_owned_contained_and_overflow_checked() {
        for (allocation, start, last) in [
            (PreM5DiagnosticAllocation::Budget, 3_400, 3_499),
            (PreM5DiagnosticAllocation::Noise, 3_500, 3_519),
        ] {
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, start, 1).is_ok());
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, last, 1).is_ok());
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, start, 0).is_err());
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, start - 1, 1).is_err());
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, last, 2).is_err());
        }
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3_500, 1)
                .is_err()
        );
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Noise, 3_400, 1)
                .is_err()
        );
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, u64::MAX, 2)
                .is_err()
        );
    }

    #[test]
    fn matched_q_mapping_matches_the_declared_symbol_channel_equation() {
        for q in PRE_M5_NOISE_Q_POINTS {
            for k in [1_u8, 2] {
                let epsilon = symbol_epsilon_for_per_bit_q(q, k).unwrap();
                let card = (1u128 << k) as f64;
                let realized_q = epsilon * (card / 2.0) / (card - 1.0);
                assert!((realized_q - q).abs() < 1e-12, "q={q}, k={k}");
            }
        }
        assert!((symbol_epsilon_for_per_bit_q(0.0333, 2).unwrap() - 0.04995).abs() < 1e-12);
        assert!(symbol_epsilon_for_per_bit_q(-0.1, 1).is_err());
        assert!(symbol_epsilon_for_per_bit_q(f64::NAN, 1).is_err());
    }

    #[test]
    fn budget_tasks_and_factor_one_configuration_preserve_canonical_defaults() {
        let canonical = pre_m5_related_noisy_tasks();
        let registry_noisy = t4_task_registry()
            .into_iter()
            .filter(|task| {
                task.regime == T4Regime::Noisy && task.family != T4Family::UnrelatedControl
            })
            .collect::<Vec<_>>();
        assert_eq!(canonical, registry_noisy);
        let configs = point_tasks_configuration(&canonical, None);
        assert_eq!(configs.len(), 8);
        assert!(
            configs
                .iter()
                .all(|task| task.source_a.epsilon_symbol == 0.05
                    && task.target.epsilon_symbol == 0.05
                    && task.num_noisy_inputs == 2)
        );
    }
}
