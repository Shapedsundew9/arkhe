//! Opt-in limit-relaxation study instrumentation shared by the retained verifiers (`R-G4`, DR #58).
//!
//! With no study flags every hook below is the identity, so verifier behaviour and report JSON
//! stay bit-identical. Overrides are process-global for the duration of one CLI invocation (the
//! suites build learners on worker threads) and are cleared when the [`StudySession`] drops.

use crate::structural::SiteCounters;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

use crate::baselines::TickBudget;
use crate::config::CliffCountersSummary;
use crate::stats::{CaseOutcome, GateRegime, check_study_seed_range};
use crate::structural::growth::GrowthConfig;

/// Quantities multiplied by `--study-budget-scale`, recorded verbatim in report provenance.
pub const BUDGET_SCALED_QUANTITIES: &[&str] = &[
    "per-case replay TickBudget totals for every arm and comparison baseline \
     (verify-m2a/m2b DEFAULT_M2A/M2B_BUDGET learner, oracle and baseline runs; verify-m2b oracle \
     horizon*10 and G2B.3 fixed 20000 budgets; verify-m3 M3_INJECTION_TICK_BUDGET, \
     M3_SPONTANEOUS_BUDGET_T8000 and the 100000 G3.1 probe budget; verify-m4a/m4b sleep-runner \
     horizon*100 episode budget and PL_SETTLE_BUDGET); unbounded u64::MAX budgets stay unbounded",
    "equal-compute node-eval caps (episode_node_eval_envelope and the GrowthEvalAudit stage-2/\
     stage-3/surgery caps derived from it) are NOT multiplied directly: in every retained suite \
     they are measured from the paired reference (wake / Arm A) run under the scaled TickBudget, \
     so arm pairing is preserved by construction",
];

/// Study overrides recorded in report provenance when any limit is relaxed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudyOverrides {
    /// Override for [`GrowthConfig::candidate_feature_cap`] applied to every learner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_feature_cap: Option<usize>,
    /// Enable iterative deepening of `candidate_feature_cap` when the current batch yields no sprout.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candidate_iterative_deepening: bool,
    /// Integer multiplier applied identically to every arm's per-case `TickBudget` total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_scale: Option<u64>,
    /// Exact description of what `budget_scale` multiplies (empty when unset).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub budget_scaled_quantities: Vec<String>,
}

impl StudyOverrides {
    /// Returns whether no limit is relaxed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.candidate_feature_cap.is_none()
            && !self.candidate_iterative_deepening
            && self.budget_scale.is_none()
    }
}

/// Shared CLI flags for opt-in study instrumentation on the retained verifiers.
#[derive(Clone, Debug, Default, clap::Args)]
pub struct StudyArgs {
    /// STUDY: override `GrowthConfig::candidate_feature_cap` for every learner (non-holdout only).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub study_candidate_feature_cap: Option<u64>,
    /// STUDY: double `candidate_feature_cap` iteratively when a truncated batch yields no sprout.
    #[arg(long)]
    pub study_candidate_iterative_deepening: bool,
    /// STUDY: multiply every arm's per-case replay `TickBudget` total by K >= 1 (non-holdout only).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub study_budget_scale: Option<u64>,
    /// Write one JSON line of binding counters per evaluated case to this path.
    #[arg(long)]
    pub binding_trace: Option<PathBuf>,
}

impl StudyArgs {
    /// Limit overrides requested by these flags (empty when only `--binding-trace` is set).
    #[must_use]
    pub fn overrides(&self) -> StudyOverrides {
        let budget_scale = self.study_budget_scale;
        StudyOverrides {
            candidate_feature_cap: self
                .study_candidate_feature_cap
                .map(|c| usize::try_from(c).unwrap_or(usize::MAX)),
            candidate_iterative_deepening: self.study_candidate_iterative_deepening,
            budget_scale,
            budget_scaled_quantities: if budget_scale.is_some() {
                BUDGET_SCALED_QUANTITIES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect()
            } else {
                Vec::new()
            },
        }
    }

    /// Validates the seed range and activates the overrides and trace sink for one suite run.
    ///
    /// # Errors
    ///
    /// Returns a refusal when a limit override is combined with `--holdout` or a holdout range.
    pub fn begin(
        &self,
        suite_id: &str,
        seed_offset: u64,
        total_seeds: u64,
        holdout: bool,
    ) -> Result<StudySession, String> {
        let overrides = self.overrides();
        if !overrides.is_empty() {
            check_study_seed_range(suite_id, seed_offset, total_seeds, holdout)?;
            eprintln!(
                "=== STUDY RUN ({suite_id}): non-confirmatory limit overrides active: {} ===",
                serde_json::to_string(&overrides).unwrap_or_default()
            );
            *STUDY.write().unwrap_or_else(PoisonError::into_inner) = Some(overrides);
        }
        if self.binding_trace.is_some() {
            *TRACE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Vec::new());
        }
        Ok(StudySession {
            trace_path: self.binding_trace.clone(),
        })
    }
}

/// Active study scope; clears the process-global overrides and trace buffer on drop.
#[derive(Debug)]
pub struct StudySession {
    trace_path: Option<PathBuf>,
}

impl StudySession {
    /// Writes the buffered binding trace (sorted for determinism) and ends the session.
    ///
    /// # Errors
    ///
    /// Returns an error when the trace file cannot be written.
    pub fn finish(self) -> std::io::Result<()> {
        let Some(path) = self.trace_path.as_ref() else {
            return Ok(());
        };
        let mut records = TRACE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_default();
        records.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
        for rec in &records {
            serde_json::to_writer(&mut out, rec)?;
            out.write_all(b"\n")?;
        }
        out.flush()
    }
}

impl Drop for StudySession {
    fn drop(&mut self) {
        *STUDY.write().unwrap_or_else(PoisonError::into_inner) = None;
        *TRACE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

static STUDY: RwLock<Option<StudyOverrides>> = RwLock::new(None);
static TRACE: Mutex<Option<Vec<BindingTraceRecord>>> = Mutex::new(None);

/// Active study overrides, if any limit is relaxed (recorded in `BuildProvenance`).
#[must_use]
pub fn active_overrides() -> Option<StudyOverrides> {
    STUDY.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Applies the active `candidate_feature_cap` override (identity when no study is active).
#[must_use]
pub fn apply_growth_overrides(mut growth: GrowthConfig) -> GrowthConfig {
    if let Some(cap) = STUDY
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|o| o.candidate_feature_cap)
    {
        growth.candidate_feature_cap = cap;
    }
    growth
}

/// Returns whether iterative deepening of `candidate_feature_cap` is active for this study run.
#[must_use]
pub fn candidate_iterative_deepening_active() -> bool {
    STUDY
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|o| o.candidate_iterative_deepening)
}

/// Scales a per-case replay `TickBudget` total by the active budget scale (saturating).
#[must_use]
pub fn scaled_tick_total(total: u64) -> u64 {
    STUDY
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|o| o.budget_scale)
        .map_or(total, |k| scale_tick_total(total, k))
}

const fn scale_tick_total(total: u64, factor: u64) -> u64 {
    total.saturating_mul(factor)
}

/// Constructs the intentionally unbounded replay budget used by the M4c source/target loops.
///
/// M4c's loops are horizon-controlled, so study budget scaling is deliberately not consulted:
/// both factor 1 and factor 2 remain the literal unbounded budget.
#[must_use]
pub const fn m4c_unbounded_tick_budget() -> TickBudget {
    TickBudget::new(u64::MAX)
}

/// Binding counters recorded per case and per arm in the trace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BindingCounters {
    pub sprout_blocked_max_nodes: u64,
    pub sprout_budget_exhausted: u64,
    pub replay_budget_exhausted: u64,
    pub eval_cap_exhausted: u64,
    pub episode_envelope_exhausted: u64,
    pub surgery_cap_exhausted: u64,
    pub candidate_list_truncated: u64,
    pub candidate_undecidable: u64,
    pub lag_horizon_bound: u64,
    pub ring_period_bound: u64,
    pub lag_deepening_steps: u64,
    /// Per-site lag split and masked `max_nodes` blocks.
    #[serde(flatten)]
    pub sites: SiteCounters,
    /// Sleep consolidation budget refusals (`None` when the suite does not consolidate).
    pub consolidation_budget_exhausted: Option<u64>,
}

impl BindingCounters {
    /// Extracts binding counters from a cliff summary.
    #[must_use]
    pub const fn from_cliff(
        cliff: &CliffCountersSummary,
        consolidation_budget_exhausted: Option<u64>,
    ) -> Self {
        Self {
            sprout_blocked_max_nodes: cliff.sprout_blocked_max_nodes,
            sprout_budget_exhausted: cliff.sprout_budget_exhausted,
            replay_budget_exhausted: cliff.replay_budget_exhausted,
            eval_cap_exhausted: cliff.eval_cap_exhausted,
            episode_envelope_exhausted: cliff.episode_envelope_exhausted,
            surgery_cap_exhausted: cliff.surgery_cap_exhausted,
            candidate_list_truncated: cliff.candidate_list_truncated,
            candidate_undecidable: cliff.candidate_undecidable,
            lag_horizon_bound: cliff.lag_horizon_bound,
            ring_period_bound: cliff.ring_period_bound,
            lag_deepening_steps: cliff.lag_deepening_steps,
            sites: cliff.sites,
            consolidation_budget_exhausted,
        }
    }
}

/// Per-arm binding counters for paired suites (`verify-m4a`, `verify-m4b`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArmBindingRecord {
    pub arm: &'static str,
    pub counters: BindingCounters,
}

/// One binding-trace JSON line for an evaluated case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BindingTraceRecord {
    pub suite: &'static str,
    pub gate: String,
    pub task: String,
    pub regime: Option<GateRegime>,
    pub seed: Option<u64>,
    /// Arm whose counters are reported; `max(...)` means per-counter max over the listed arms.
    pub arm: Option<String>,
    /// `pass`, `fail`, or `excluded` (Rule 3: only `sprout_blocked_max_nodes` excludes).
    pub outcome: &'static str,
    /// Functional pass before guardrail exclusion.
    pub solved: bool,
    pub counters: BindingCounters,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arms: Vec<ArmBindingRecord>,
}

impl BindingTraceRecord {
    fn sort_key(&self) -> (&str, &str, &str, Option<u64>, Option<&str>, &str) {
        (
            self.suite,
            &self.gate,
            &self.task,
            self.seed,
            self.arm.as_deref(),
            self.outcome,
        )
    }
}

/// Returns whether a binding trace is being collected (callers may skip building records).
#[must_use]
pub fn trace_enabled() -> bool {
    TRACE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Buffers one trace record when a binding trace is active (no-op otherwise).
pub fn emit(record: BindingTraceRecord) {
    if let Some(buf) = TRACE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        buf.push(record);
    }
}

/// Case-level trace inputs shared by the per-suite recording hooks.
pub struct CaseTrace<'a> {
    pub suite: &'static str,
    pub gate: &'a str,
    pub task: &'a str,
    pub regime: Option<GateRegime>,
    pub seed: Option<u64>,
    pub arm: Option<&'a str>,
    pub solved: bool,
    pub outcome: CaseOutcome,
    pub cliff: &'a CliffCountersSummary,
    pub consolidation_budget_exhausted: Option<u64>,
    pub arms: &'a [(&'static str, &'a CliffCountersSummary, Option<u64>)],
}

/// Emits a case record when a binding trace is active.
pub fn emit_case(case: &CaseTrace<'_>) {
    if !trace_enabled() {
        return;
    }
    emit(BindingTraceRecord {
        suite: case.suite,
        gate: case.gate.to_owned(),
        task: case.task.to_owned(),
        regime: case.regime,
        seed: case.seed,
        arm: case.arm.map(str::to_owned),
        outcome: match case.outcome {
            CaseOutcome::Passed => "pass",
            CaseOutcome::Failed => "fail",
            CaseOutcome::Excluded => "excluded",
        },
        solved: case.solved,
        counters: BindingCounters::from_cliff(case.cliff, case.consolidation_budget_exhausted),
        arms: case
            .arms
            .iter()
            .map(|(arm, cliff, consol)| ArmBindingRecord {
                arm,
                counters: BindingCounters::from_cliff(cliff, *consol),
            })
            .collect(),
    });
}

/// Emits a tally-style case whose label is `"<gate>:<task...>[:seed=<N>]"` (`verify-m2b`/`m3`).
pub fn emit_labelled_case(
    suite: &'static str,
    label: &str,
    regime: GateRegime,
    solved: bool,
    outcome: CaseOutcome,
    cliff: &CliffCountersSummary,
) {
    if !trace_enabled() {
        return;
    }
    let task = crate::stats::strip_seed_suffix(label);
    let seed = label
        .rsplit_once(":seed=")
        .and_then(|(_, s)| s.parse::<u64>().ok());
    let gate = task.split_once(':').map_or(task, |(g, _)| g);
    emit_case(&CaseTrace {
        suite,
        gate,
        task,
        regime: Some(regime),
        seed,
        arm: None,
        solved,
        outcome,
        cliff,
        consolidation_budget_exhausted: None,
        arms: &[],
    });
}
