//! Frozen pre-M5 diagnostic CLI protocol for the WP2 budget and WP3 noise allocations.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::env::{
    FiniteStateGenerator, NoiseModel, NoiseModelIdentity, channel_substitution_entropy_bits,
    compound_reactive_entropy_bits,
};
use crate::harness::oracle::PortLanguageOracle;
use crate::harness::pre_m5_output::PreM5Output;
pub use crate::harness::pre_m5_output::{validate_pre_m5_output_path, write_pre_m5_output};
use crate::harness::t4_tasks::{
    T4Family, T4Regime, T4SubTaskSpec, T4TaskPairSpec, t4_task_registry,
};
use crate::harness::transfer_runner::{
    HoistedSourceEntry, PairedTargetEnvelopeIntervention, PairedTransferCaseOutcome,
    SourceAccountingAudit, SourceCacheKey, TargetEnvelopeFactor, audit_source_accounting,
    run_paired_target_envelope_intervention_from_baseline, run_t4_seed_batch_with_threads,
};
use crate::rng::fnv1a_128_hex;
use crate::stats::{
    PRE_M5_DIAGNOSTIC_RANGES, PreM5DiagnosticOwner, check_pre_m5_diagnostic_seed_range,
};

/// Frozen manifest shipped with this diagnostic protocol.
pub const PRE_M5_DIAGNOSTIC_MANIFEST: &str =
    include_str!("../../docs/manifests/pre_m5_diagnostic_manifest.json");

const PRE_M5_MANIFEST_PATH: &str = "docs/manifests/pre_m5_diagnostic_manifest.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FrozenCapsManifest {
    #[serde(rename = "A1")]
    a1: String,
    #[serde(rename = "B1")]
    b1: String,
    #[serde(rename = "C1")]
    c1: String,
    #[serde(rename = "B2")]
    b2: String,
    #[serde(rename = "C2")]
    c2: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BudgetAllocationManifest {
    owner: String,
    seed_offset: u64,
    seeds: u64,
    first_inclusive: u64,
    last_inclusive: u64,
    factors: Vec<u64>,
    frozen_caps: FrozenCapsManifest,
    canonical_epsilon_symbol: f64,
    noise_model: String,
    channels: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SymbolEpsilonPointManifest {
    q: f64,
    k1: f64,
    k2: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NoiseAllocationManifest {
    owner: String,
    seed_offset: u64,
    seeds: u64,
    first_inclusive: u64,
    last_inclusive: u64,
    factors: Vec<u64>,
    per_bit_flip_probabilities_q: Vec<f64>,
    symbol_mapping: String,
    symbol_epsilon_by_width: Vec<SymbolEpsilonPointManifest>,
    noise_model: String,
    channels: String,
    zero_q_noise_model: String,
    entropy_fields: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AllocationManifest {
    budget: BudgetAllocationManifest,
    noise: NoiseAllocationManifest,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceCacheIdentityManifest {
    fields: Vec<String>,
    noise_identity: String,
    deduplication: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AuditPolicyManifest {
    required_before_analysis: String,
    max_node_binding: String,
    missing_telemetry: String,
    other_bindings: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ExactCommandsManifest {
    budget: String,
    noise: String,
    validation_only: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FrozenDiagnosticManifest {
    schema_version: u32,
    manifest_id: String,
    status: String,
    plan: String,
    task_ids: Vec<String>,
    arms: Vec<String>,
    allocations: AllocationManifest,
    source_cache_identity: SourceCacheIdentityManifest,
    expected_output_fields: Vec<String>,
    audit_policy: AuditPolicyManifest,
    exact_commands: ExactCommandsManifest,
}

/// Parsed manifest identity retained in every diagnostic output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticManifestProvenance {
    pub path: String,
    pub manifest_id: String,
    pub schema_version: u32,
    pub fnv1a128: String,
    pub byte_len: u64,
}

/// Validated manifest values used by the runner, never merely advisory text.
#[derive(Clone, Debug, Serialize)]
pub struct ValidatedPreM5Manifest {
    provenance: DiagnosticManifestProvenance,
    task_ids: Vec<String>,
    arms: Vec<String>,
    source_cache_identity_fields: Vec<String>,
    budget_factors: Vec<u64>,
    budget_seed_offset: u64,
    budget_seeds: u64,
    noise_factors: Vec<u64>,
    noise_seed_offset: u64,
    noise_seeds: u64,
    noise_q_points: Vec<f64>,
}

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
    pub target_port_dependencies: Vec<DiagnosticTargetPortConfiguration>,
    pub target_noisy_driver_channels_union: Vec<u16>,
    pub target_num_noisy_inputs_union: usize,
    pub channel_substitution_entropy_bits: f64,
}

/// Derived noisy-driver cone and entropy proxy for one registered target port.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticTargetPortConfiguration {
    pub target_port: u16,
    pub noisy_driver_channels: Vec<u16>,
    pub num_noisy_inputs: usize,
    pub compound_reactive_entropy_bits_per_port_proxy: f64,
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
    pub manifest: DiagnosticManifestProvenance,
    pub validation_only: bool,
    pub scientific_results: bool,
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

fn expected_task_ids() -> Vec<String> {
    pre_m5_related_noisy_tasks()
        .into_iter()
        .map(|task| task.id)
        .collect()
}

fn require_manifest_eq<T: std::fmt::Debug + PartialEq>(
    field: &str,
    actual: T,
    expected: T,
) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "frozen diagnostic manifest drift in {field}: actual={actual:?}, expected={expected:?}"
        ))
    }
}

fn require_manifest_float(field: &str, actual: f64, expected: f64) -> Result<(), String> {
    if actual.is_finite() && (actual - expected).abs() <= f64::EPSILON * expected.abs().max(1.0) {
        Ok(())
    } else {
        Err(format!(
            "frozen diagnostic manifest drift in {field}: actual={actual:?}, expected={expected:?}"
        ))
    }
}

fn require_float_vector(field: &str, actual: &[f64], expected: &[f64]) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "frozen diagnostic manifest drift in {field}: length={} expected={}",
            actual.len(),
            expected.len()
        ));
    }
    for (index, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
        require_manifest_float(&format!("{field}[{index}]"), actual, expected)?;
    }
    Ok(())
}

/// Parses the frozen manifest with strict schema handling and enforces every runtime-critical
/// allocation value against the canonical registry and central reservation ledger.
///
/// # Errors
///
/// Returns an explicit parse, schema, registry, allocation, factor, arm, or noise drift error.
pub fn validate_pre_m5_manifest(manifest_text: &str) -> Result<ValidatedPreM5Manifest, String> {
    let manifest: FrozenDiagnosticManifest = serde_json::from_str(manifest_text)
        .map_err(|error| format!("invalid frozen diagnostic manifest schema: {error}"))?;
    require_manifest_eq("schema_version", manifest.schema_version, 1)?;
    require_manifest_eq(
        "manifest_id",
        manifest.manifest_id.as_str(),
        "PRE_M5_WP0B_DIAGNOSTIC_V1",
    )?;
    require_manifest_eq("status", manifest.status.as_str(), "frozen")?;
    require_manifest_eq(
        "plan",
        manifest.plan.as_str(),
        "docs/pre_m5_noisy_robustness_plan.md",
    )?;
    require_manifest_eq("task_ids", manifest.task_ids.clone(), expected_task_ids())?;
    require_manifest_eq(
        "arms",
        manifest.arms.clone(),
        vec!["A".to_owned(), "B".to_owned(), "C".to_owned()],
    )?;

    let budget_range = PRE_M5_DIAGNOSTIC_RANGES
        .iter()
        .find(|range| range.owner == PreM5DiagnosticOwner::Budget)
        .ok_or_else(|| "central Budget diagnostic reservation is missing".to_owned())?;
    let noise_range = PRE_M5_DIAGNOSTIC_RANGES
        .iter()
        .find(|range| range.owner == PreM5DiagnosticOwner::Noise)
        .ok_or_else(|| "central Noise diagnostic reservation is missing".to_owned())?;
    let budget = &manifest.allocations.budget;
    require_manifest_eq("allocations.budget.owner", budget.owner.as_str(), "Budget")?;
    require_manifest_eq(
        "allocations.budget.seed_offset",
        budget.seed_offset,
        budget_range.start,
    )?;
    require_manifest_eq(
        "allocations.budget.first_inclusive",
        budget.first_inclusive,
        budget_range.start,
    )?;
    require_manifest_eq(
        "allocations.budget.last_inclusive",
        budget.last_inclusive,
        budget_range.end_inclusive,
    )?;
    require_manifest_eq(
        "allocations.budget.seeds",
        budget.seeds,
        budget_range.end_inclusive - budget_range.start + 1,
    )?;
    require_manifest_eq(
        "allocations.budget.factors",
        budget.factors.clone(),
        vec![1, 2],
    )?;
    require_manifest_float(
        "allocations.budget.canonical_epsilon_symbol",
        budget.canonical_epsilon_symbol,
        crate::harness::t4_tasks::DEFAULT_T4_NOISE_EPSILON,
    )?;
    require_manifest_eq(
        "allocations.budget.noise_model",
        budget.noise_model.as_str(),
        "IndependentSubstitution",
    )?;
    require_manifest_eq(
        "allocations.budget.channels",
        budget.channels.as_str(),
        "all",
    )?;

    let noise = &manifest.allocations.noise;
    require_manifest_eq("allocations.noise.owner", noise.owner.as_str(), "Noise")?;
    require_manifest_eq(
        "allocations.noise.seed_offset",
        noise.seed_offset,
        noise_range.start,
    )?;
    require_manifest_eq(
        "allocations.noise.first_inclusive",
        noise.first_inclusive,
        noise_range.start,
    )?;
    require_manifest_eq(
        "allocations.noise.last_inclusive",
        noise.last_inclusive,
        noise_range.end_inclusive,
    )?;
    require_manifest_eq(
        "allocations.noise.seeds",
        noise.seeds,
        noise_range.end_inclusive - noise_range.start + 1,
    )?;
    require_manifest_eq("allocations.noise.factors", noise.factors.clone(), vec![1])?;
    require_float_vector(
        "allocations.noise.per_bit_flip_probabilities_q",
        &noise.per_bit_flip_probabilities_q,
        &PRE_M5_NOISE_Q_POINTS,
    )?;
    if noise.symbol_epsilon_by_width.len() != PRE_M5_NOISE_Q_POINTS.len() {
        return Err(
            "frozen diagnostic manifest drift in allocations.noise.symbol_epsilon_by_width"
                .to_owned(),
        );
    }
    for (index, point) in noise.symbol_epsilon_by_width.iter().enumerate() {
        let q = PRE_M5_NOISE_Q_POINTS[index];
        require_manifest_float(
            &format!("allocations.noise.symbol_epsilon_by_width[{index}].q"),
            point.q,
            q,
        )?;
        require_manifest_float(
            &format!("allocations.noise.symbol_epsilon_by_width[{index}].k1"),
            point.k1,
            symbol_epsilon_for_per_bit_q(q, 1)?,
        )?;
        require_manifest_float(
            &format!("allocations.noise.symbol_epsilon_by_width[{index}].k2"),
            point.k2,
            symbol_epsilon_for_per_bit_q(q, 2)?,
        )?;
    }
    require_manifest_eq(
        "allocations.noise.noise_model",
        noise.noise_model.as_str(),
        "IndependentSubstitution",
    )?;
    require_manifest_eq("allocations.noise.channels", noise.channels.as_str(), "all")?;
    require_manifest_eq(
        "allocations.noise.zero_q_noise_model",
        noise.zero_q_noise_model.as_str(),
        "None",
    )?;
    require_manifest_eq(
        "allocations.noise.entropy_fields",
        noise.entropy_fields.clone(),
        vec![
            "channel_substitution_entropy_bits".to_owned(),
            "compound_reactive_entropy_bits_per_port_proxy".to_owned(),
        ],
    )?;
    require_manifest_eq(
        "allocations.noise.symbol_mapping",
        noise.symbol_mapping.as_str(),
        "epsilon_symbol = q * (2^k - 1) / 2^(k-1)",
    )?;
    require_manifest_eq(
        "source_cache_identity.fields",
        manifest.source_cache_identity.fields.clone(),
        vec![
            "source_id".to_owned(),
            "width_bits".to_owned(),
            "regime".to_owned(),
            "noise".to_owned(),
            "seed".to_owned(),
        ],
    )?;
    require_manifest_eq(
        "source_cache_identity.noise_identity",
        manifest.source_cache_identity.noise_identity.as_str(),
        "NoiseModelIdentity with canonical IEEE-754 epsilon bits and sorted channel sets",
    )?;
    require_manifest_eq(
        "source_cache_identity.deduplication",
        manifest.source_cache_identity.deduplication.as_str(),
        "one retained trajectory per exact key; baseline is retained and never rerun for factor 2",
    )?;
    require_manifest_eq(
        "expected_output_fields",
        manifest.expected_output_fields.clone(),
        vec![
            "schema_version".to_owned(),
            "manifest_path".to_owned(),
            "manifest.path".to_owned(),
            "manifest.manifest_id".to_owned(),
            "manifest.schema_version".to_owned(),
            "manifest.fnv1a128".to_owned(),
            "manifest.byte_len".to_owned(),
            "validation_only".to_owned(),
            "scientific_results".to_owned(),
            "provenance.source_commit".to_owned(),
            "provenance.git_dirty".to_owned(),
            "provenance.dirty_files".to_owned(),
            "provenance.argv".to_owned(),
            "provenance.exact_command".to_owned(),
            "seeds".to_owned(),
            "arms".to_owned(),
            "source_cache_identity_fields".to_owned(),
            "points.configuration".to_owned(),
            "points.configuration.tasks[*].target_port_dependencies".to_owned(),
            "points.configuration.tasks[*].target_port_dependencies[*].target_port".to_owned(),
            "points.configuration.tasks[*].target_port_dependencies[*].noisy_driver_channels"
                .to_owned(),
            "points.configuration.tasks[*].target_port_dependencies[*].num_noisy_inputs".to_owned(),
            "points.configuration.tasks[*].target_port_dependencies[*].compound_reactive_entropy_bits_per_port_proxy"
                .to_owned(),
            "points.configuration.tasks[*].target_noisy_driver_channels_union".to_owned(),
            "points.configuration.tasks[*].target_num_noisy_inputs_union".to_owned(),
            "points.source_cache_keys".to_owned(),
            "points.cases".to_owned(),
            "points.cases[*].baseline.source_a/source_b/arm_b_sources/arm_b_consulted".to_owned(),
            "points.cases[*].baseline.arm_a/arm_b/arm_c.cliff".to_owned(),
            "points.cases[*].baseline.arm_a/arm_b/arm_c.target.ports".to_owned(),
            "points.cases[*].baseline_observation/intervention_observation (caps and work)"
                .to_owned(),
            "points.cases[*].intervention.arm_a/arm_b/arm_c (factor output)".to_owned(),
            "points.case_errors".to_owned(),
            "points.source_accounting_audit".to_owned(),
            "points.analysis_allowed".to_owned(),
            "points.analysis_refusal".to_owned(),
            "points.elapsed_seconds".to_owned(),
            "elapsed_seconds".to_owned(),
            "output_path".to_owned(),
        ],
    )?;
    require_manifest_eq(
        "audit_policy.required_before_analysis",
        manifest.audit_policy.required_before_analysis.as_str(),
        "SourceAccountingAudit::require_complete_for_diagnostics",
    )?;
    require_manifest_eq(
        "audit_policy.max_node_binding",
        manifest.audit_policy.max_node_binding.as_str(),
        "halt_analysis_after_shared_run_and_report; never panic or cancel runners",
    )?;
    require_manifest_eq(
        "audit_policy.missing_telemetry",
        manifest.audit_policy.missing_telemetry.as_str(),
        "halt_analysis_and_report_unknown",
    )?;
    require_manifest_eq(
        "audit_policy.other_bindings",
        manifest.audit_policy.other_bindings.as_str(),
        "retain as failed cases; never exclude",
    )?;
    require_manifest_eq(
        "exact_commands.budget",
        manifest.exact_commands.budget.as_str(),
        "arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 100 --threads 1 --output /tmp/pre_m5_budget_raw.json",
    )?;
    require_manifest_eq(
        "exact_commands.noise",
        manifest.exact_commands.noise.as_str(),
        "arkhe pre-m5-diagnostic --allocation noise --seed-offset 3500 --seeds 20 --threads 1 --output /tmp/pre_m5_noise_raw.json",
    )?;
    require_manifest_eq(
        "exact_commands.validation_only",
        manifest.exact_commands.validation_only.as_str(),
        "arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 100 --validation-only --output /tmp/pre_m5_validation_only.json",
    )?;
    require_manifest_eq(
        "allocations.budget.frozen_caps",
        serde_json::to_value(&budget.frozen_caps).map_err(|e| e.to_string())?,
        serde_json::json!({
            "A1": "raw_A1 (unchanged, reused)",
            "B1": "raw_A1",
            "C1": "max(raw_A1, raw_B1)",
            "B2": "2 * raw_A1",
            "C2": "2 * max(raw_A1, raw_B1)"
        }),
    )?;

    // Force all registered Budget tasks to retain the canonical noisy declaration at runtime.
    for task in pre_m5_related_noisy_tasks() {
        let canonical_noise = |subtask: &T4SubTaskSpec| {
            let channels = subtask
                .build_clean_generator()
                .expect("registered T4 sub-task generator must be valid")
                .channels();
            subtask.epsilon == crate::harness::t4_tasks::DEFAULT_T4_NOISE_EPSILON
                && matches!(
                    &subtask.noise,
                    NoiseModel::IndependentSubstitution { epsilon, channels: actual }
                        if *epsilon == crate::harness::t4_tasks::DEFAULT_T4_NOISE_EPSILON
                            && *actual == (0..channels).collect::<Vec<_>>()
                )
        };
        if task.regime != T4Regime::Noisy
            || !canonical_noise(&task.source_a)
            || !canonical_noise(&task.target)
            || task
                .source_b
                .as_ref()
                .is_some_and(|source| !canonical_noise(source))
        {
            return Err(format!(
                "canonical T4 registry drifted from frozen Budget noise settings for {}",
                task.id
            ));
        }
    }

    Ok(ValidatedPreM5Manifest {
        provenance: DiagnosticManifestProvenance {
            path: PRE_M5_MANIFEST_PATH.to_owned(),
            manifest_id: manifest.manifest_id,
            schema_version: manifest.schema_version,
            fnv1a128: fnv1a_128_hex(manifest_text.as_bytes()),
            byte_len: u64::try_from(manifest_text.len())
                .map_err(|_| "manifest byte length does not fit in u64".to_owned())?,
        },
        task_ids: manifest.task_ids,
        arms: manifest.arms,
        source_cache_identity_fields: manifest.source_cache_identity.fields,
        budget_factors: budget.factors.clone(),
        budget_seed_offset: budget.seed_offset,
        budget_seeds: budget.seeds,
        noise_factors: noise.factors.clone(),
        noise_seed_offset: noise.seed_offset,
        noise_seeds: noise.seeds,
        noise_q_points: noise.per_bit_flip_probabilities_q.clone(),
    })
}

fn frozen_pre_m5_manifest() -> Result<ValidatedPreM5Manifest, String> {
    validate_pre_m5_manifest(PRE_M5_DIAGNOSTIC_MANIFEST)
}

fn diagnostic_range(owner: PreM5DiagnosticOwner) -> Result<(u64, u64), String> {
    PRE_M5_DIAGNOSTIC_RANGES
        .iter()
        .find(|range| range.owner == owner)
        .map(|range| (range.start, range.end_inclusive))
        .ok_or_else(|| format!("missing diagnostic reservation for {owner:?}"))
}

/// Validates an explicit, nonempty seed span as a permitted diagnostic smoke or full allocation.
///
/// The canonical guard is always called first, then this runner-specific ownership/containment
/// check rejects any span outside the exact owner allocation, including arithmetic overflow.
/// Partial spans are limited to 20 seeds; the exact full allocation remains valid.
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
    let is_full_allocation = seed_offset == start && last == range_last;
    if !is_full_allocation && seeds_u64 > 20 {
        return Err(format!(
            "refusing pre-M5 {} partial diagnostic span {seed_offset}..={last}: partial spans are limited to 20 seeds",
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
            let target_port_dependencies = task
                .target
                .target_port_driver_dependencies()
                .expect("registered diagnostic target ports must have driver dependencies")
                .into_iter()
                .map(|dependency| {
                    let num_noisy_inputs = dependency.driver_channels.len();
                    DiagnosticTargetPortConfiguration {
                        target_port: dependency.target_port,
                        noisy_driver_channels: dependency.driver_channels,
                        num_noisy_inputs,
                        compound_reactive_entropy_bits_per_port_proxy:
                            compound_reactive_entropy_bits(
                                task.target.epsilon,
                                num_noisy_inputs,
                                task.width.bits(),
                            ),
                    }
                })
                .collect::<Vec<_>>();
            let target_noisy_driver_channels_union = task
                .target
                .target_driver_dependency_union()
                .expect("registered diagnostic target union must be derivable");
            DiagnosticTaskConfiguration {
                task_id: task.id.clone(),
                family: task.family,
                width_bits: task.width.bits(),
                regime: task.regime,
                source_a: subtask_configuration(&task.source_a),
                source_b: task.source_b.as_ref().map(subtask_configuration),
                target: subtask_configuration(&task.target),
                target_port_dependencies,
                target_num_noisy_inputs_union: target_noisy_driver_channels_union.len(),
                target_noisy_driver_channels_union,
                channel_substitution_entropy_bits: channel_substitution_entropy_bits(
                    task.target.epsilon,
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
    factors: &[u64],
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
    for &factor in factors {
        let target_factor = match factor {
            1 => TargetEnvelopeFactor::Identity,
            2 => TargetEnvelopeFactor::Double,
            _ => return Err(format!("unrecognized frozen Budget factor {factor}")),
        };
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
    q_points: &[f64],
    envelope_factor: u64,
) -> Result<Vec<DiagnosticPointReport>, String> {
    let mut points = Vec::with_capacity(q_points.len());
    for &q in q_points {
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
                envelope_factor,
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
pub(crate) fn run_pre_m5_diagnostic(
    allocation: PreM5DiagnosticAllocation,
    seed_offset: u64,
    seeds: usize,
    threads: Option<usize>,
    output_path: &Path,
    argv: &[OsString],
    validation_only: bool,
) -> Result<PreM5DiagnosticReport, String> {
    let manifest = frozen_pre_m5_manifest()?;
    let seeds = validate_pre_m5_diagnostic_seed_range(allocation, seed_offset, seeds)?;
    let requested_span = match allocation {
        PreM5DiagnosticAllocation::Budget => (manifest.budget_seed_offset, manifest.budget_seeds),
        PreM5DiagnosticAllocation::Noise => (manifest.noise_seed_offset, manifest.noise_seeds),
    };
    let requested_last = requested_span
        .0
        .checked_add(requested_span.1 - 1)
        .ok_or_else(|| "frozen pre-M5 diagnostic allocation overflows u64".to_owned())?;
    if seed_offset < requested_span.0 || seeds.last_inclusive > requested_last {
        return Err(format!(
            "manifest allocation drift: requested {} span seed_offset={} seeds={} is outside frozen allocation seed_offset={} seeds={}",
            allocation.as_str(),
            seed_offset,
            seeds.seeds,
            requested_span.0,
            requested_span.1
        ));
    }
    require_manifest_eq("runtime task_ids", expected_task_ids(), manifest.task_ids)?;
    let arms = manifest.arms.clone();
    let source_provenance = provenance(argv)?;
    let output = PreM5Output::prepare(output_path)?;
    let started = Instant::now();
    let points = if validation_only {
        Vec::new()
    } else {
        match allocation {
            PreM5DiagnosticAllocation::Budget => {
                run_budget(&seeds, threads, &manifest.budget_factors)?
            }
            PreM5DiagnosticAllocation::Noise => run_noise(
                &seeds,
                threads,
                &manifest.noise_q_points,
                manifest.noise_factors[0],
            )?,
        }
    };
    let report = PreM5DiagnosticReport {
        schema_version: 1,
        manifest_path: manifest.provenance.path.clone(),
        manifest: manifest.provenance,
        validation_only,
        scientific_results: !validation_only,
        provenance: source_provenance,
        seeds,
        arms,
        source_cache_identity_fields: manifest.source_cache_identity_fields,
        source_cache_identity_note:
            "noise is the canonical NoiseModelIdentity (IEEE-754 epsilon bits and sorted channels)"
                .to_owned(),
        points,
        elapsed_seconds: started.elapsed().as_secs_f64(),
        output_path: output_path.display().to_string(),
    };
    let json = serde_json::to_vec_pretty(&report)
        .map_err(|error| format!("failed to serialize pre-M5 diagnostic report: {error}"))?;
    output.publish(&json)?;
    Ok(report)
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
            assert!(validate_pre_m5_diagnostic_seed_range(allocation, start, 20).is_ok());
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
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3_400, 100)
                .is_ok()
        );
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Noise, 3_500, 20)
                .is_ok()
        );
        assert!(
            validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3_400, 21)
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
        assert!(configs.iter().all(|task| {
            task.source_a.epsilon_symbol == 0.05
                && task.target.epsilon_symbol == 0.05
                && task
                    .target_port_dependencies
                    .iter()
                    .all(|port| port.num_noisy_inputs == 2)
        }));
        for task in &configs {
            let expected_union = if task.family == T4Family::Level2Composite {
                vec![0, 1, 2]
            } else {
                vec![0, 1]
            };
            assert_eq!(task.target_noisy_driver_channels_union, expected_union);
            assert_eq!(
                task.target_num_noisy_inputs_union,
                task.target_noisy_driver_channels_union.len()
            );
            for port in &task.target_port_dependencies {
                assert!(
                    (port.compound_reactive_entropy_bits_per_port_proxy
                        - compound_reactive_entropy_bits(
                            task.target.epsilon_symbol,
                            port.num_noisy_inputs,
                            task.width_bits,
                        ))
                    .abs()
                        < f64::EPSILON
                );
            }
        }
    }
}
