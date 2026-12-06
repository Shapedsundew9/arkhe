//! Forward-only Rule-5 accounting. This does not score the retained gates.

use super::*;

/// One Arm B lookup, including candidates for which no source was generated.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceConsultation {
    pub key: SourceCacheKey,
    pub present: bool,
}

/// Binding disposition, independent of functional gate outcomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuditStatus {
    Clear,
    Unknown,
    Failed,
    Excluded,
}

fn status(cliffs: &[&CliffCountersSummary], consolidations: &[u64], unknown: bool) -> AuditStatus {
    if cliffs.iter().any(|c| c.guardrail_bound()) {
        return AuditStatus::Excluded;
    }
    if consolidations.iter().any(|&v| v > 0)
        || cliffs.iter().any(|c| {
            c.reserve_clipped_count > 0
                || c.reserve_clipped_bits > 0.0
                || c.reserve_mismatch_floored > 0
                || c.candidate_undecidable > 0
                || c.candidate_list_truncated > 0
                || c.lag_horizon_bound > 0
                || c.ring_period_bound > 0
                || c.sprout_budget_exhausted > 0
                || c.replay_budget_exhausted > 0
                || c.eval_cap_exhausted > 0
                || c.episode_envelope_exhausted > 0
                || c.surgery_cap_exhausted > 0
        })
    {
        return AuditStatus::Failed;
    }
    if unknown || cliffs.iter().any(|c| !valid_cliff(c)) {
        AuditStatus::Unknown
    } else {
        AuditStatus::Clear
    }
}

fn valid_cliff(c: &CliffCountersSummary) -> bool {
    c.reserve_clipped_bits.is_finite()
        && c.reserve_clipped_bits >= 0.0
        && c.replay_budget_exhausted
            .checked_add(c.eval_cap_exhausted)
            .and_then(|n| n.checked_add(c.episode_envelope_exhausted))
            .and_then(|n| n.checked_add(c.surgery_cap_exhausted))
            == Some(c.sprout_budget_exhausted)
}

fn source_key(source: &T4SourceCensusOutcome) -> Option<SourceCacheKey> {
    source.noise_identity.clone().map(|noise| {
        SourceCacheKey::from_parts(
            source.source_id.clone(),
            source.width_bits,
            source.regime,
            noise,
            source.seed,
        )
    })
}

/// One cache entry; the wake reference is kept separate because its prefix is shared with the fork.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceAuditEntry {
    pub key: SourceCacheKey,
    pub cliff: CliffCountersSummary,
    pub wake_cliff: Option<CliffCountersSummary>,
    pub consolidation_budget_exhausted: u64,
    pub promotions_committed: u64,
    pub source_promotion: Option<crate::harness::t4_tasks::SourcePromotionTelemetry>,
    pub budget_identity_valid: bool,
    pub telemetry_complete: bool,
    pub status: AuditStatus,
}

/// Source references are keys into `sources`, not duplicated counter totals.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaseSourceAudit {
    pub task_id: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    pub related: Vec<SourceCacheKey>,
    pub arm_b_consulted: Option<Vec<SourceConsultation>>,
    pub arm_b_selected: Option<Vec<SourceCacheKey>>,
    pub missing_sources: Vec<SourceCacheKey>,
    pub target_cliffs: [CliffCountersSummary; 3],
    pub target_consolidation_budget_exhausted: [u64; 3],
    pub target_guardrail_flags: [bool; 3],
    pub telemetry_complete: bool,
    pub status: AuditStatus,
}

/// Totals count each cache key once, not once per dependent case.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceAccountingAudit {
    pub sources: Vec<SourceAuditEntry>,
    pub source_totals: CliffCountersSummary,
    pub source_consolidation_budget_exhausted: u64,
    /// Reference trajectories are not added to source totals: their prefixes overlap.
    pub wake_reference_totals: Option<CliffCountersSummary>,
    /// Target totals are unavailable if case coverage or uniqueness is incomplete.
    pub target_totals: Option<CliffCountersSummary>,
    pub target_consolidation_budget_exhausted: Option<u64>,
    pub cases: Vec<CaseSourceAudit>,
    pub coverage_complete: bool,
    pub telemetry_complete: bool,
    pub status: AuditStatus,
    pub stop: bool,
}

impl SourceAccountingAudit {
    /// Require complete telemetry and no max-node stop before diagnostics.
    /// Other bindings remain failures requiring triage, not run stops.
    ///
    /// # Errors
    ///
    /// Returns an error for a max-node stop or an unknown observation.
    pub fn require_complete_for_diagnostics(&self) -> Result<(), String> {
        if self.telemetry_complete && !self.stop {
            Ok(())
        } else {
            Err(format!(
                "source accounting audit: status={:?}, telemetry_complete={}, stop={}",
                self.status, self.telemetry_complete, self.stop
            ))
        }
    }
}

/// Audit live cache entries and the dependencies of each case without changing gate predicates.
#[must_use]
pub fn audit_source_accounting(
    tasks: &[T4TaskPairSpec],
    cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    outcomes: &[PairedTransferCaseOutcome],
) -> SourceAccountingAudit {
    let mut totals = CliffCountersSummary::default();
    let mut wake_totals = Some(CliffCountersSummary::default());
    let mut consolidation_total = 0u64;
    let mut sources = Vec::with_capacity(cache.len());
    for (key, entry) in cache {
        let outcome = &entry.outcome;
        totals.accumulate(&outcome.cliff);
        consolidation_total = consolidation_total
            .checked_add(outcome.consolidation_budget_exhausted)
            .expect("source consolidation accounting overflow");
        if let (Some(total), Some(wake)) = (&mut wake_totals, &entry.wake_cliff) {
            total.accumulate(wake);
        } else {
            wake_totals = None;
        }
        let mut cliffs = vec![&outcome.cliff];
        if let Some(wake) = &entry.wake_cliff {
            cliffs.push(wake);
        }
        let complete = entry.wake_cliff.is_some()
            && outcome
                .source_promotion
                .as_ref()
                .is_some_and(|p| p.committed_net_mdl_gain_bits.is_some_and(f64::is_finite))
            && source_key(outcome).as_ref() == Some(key)
            && cliffs.iter().all(|c| valid_cliff(c));
        sources.push(SourceAuditEntry {
            key: key.clone(),
            cliff: outcome.cliff,
            wake_cliff: entry.wake_cliff,
            consolidation_budget_exhausted: outcome.consolidation_budget_exhausted,
            promotions_committed: outcome.promotions_committed,
            source_promotion: outcome.source_promotion.clone(),
            budget_identity_valid: valid_cliff(&outcome.cliff)
                && entry.wake_cliff.as_ref().is_some_and(valid_cliff),
            telemetry_complete: complete,
            status: status(
                &cliffs,
                &[outcome.consolidation_budget_exhausted],
                !complete,
            ),
        });
    }
    let source_index: BTreeMap<_, _> = sources.iter().map(|s| (&s.key, s)).collect();
    let task_index: BTreeMap<_, _> = tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    let seeds: BTreeSet<_> = outcomes.iter().map(|ep| ep.seed).collect();
    let expected: BTreeSet<_> = tasks
        .iter()
        .flat_map(|task| {
            seeds
                .iter()
                .map(move |seed| (task.id.as_str(), task.width.bits(), task.regime, *seed))
        })
        .collect();
    let observed: BTreeSet<_> = outcomes
        .iter()
        .map(|ep| (ep.task_id.as_str(), ep.width_bits, ep.regime, ep.seed))
        .collect();
    let coverage_complete = !tasks.is_empty()
        && !seeds.is_empty()
        && !sources.is_empty()
        && task_index.len() == tasks.len()
        && observed.len() == outcomes.len()
        && observed == expected;
    let mut cases = Vec::with_capacity(outcomes.len());
    for ep in outcomes {
        let task = task_index.get(ep.task_id.as_str());
        let mut related = Vec::new();
        if let Some(task) = task {
            related.push(SourceCacheKey::from_subtask(&task.source_a, ep.seed));
            if let Some(source) = &task.source_b {
                related.push(SourceCacheKey::from_subtask(source, ep.seed));
            }
        }
        related.sort();
        related.dedup();
        let consulted = ep.arm_b_consulted.as_ref().map(|keys| {
            let mut keys = keys.clone();
            keys.sort();
            keys.dedup();
            keys
        });
        let mut selected_missing_identity = false;
        let selected = ep.arm_b_sources.as_ref().map(|sources| {
            let keys: Vec<_> = sources.iter().map(source_key).collect();
            selected_missing_identity = keys.iter().any(Option::is_none);
            let mut keys: Vec<_> = keys.into_iter().flatten().collect();
            keys.sort();
            keys.dedup();
            keys
        });
        let mut refs: BTreeSet<_> = related.iter().cloned().collect();
        refs.extend(
            consulted
                .iter()
                .flatten()
                .filter(|item| item.present)
                .map(|item| item.key.clone()),
        );
        refs.extend(selected.iter().flatten().cloned());
        let missing: Vec<_> = refs
            .iter()
            .filter(|k| !source_index.contains_key(*k))
            .cloned()
            .collect();
        let arms = [&ep.arm_a, &ep.arm_b, &ep.arm_c];
        let target_cliffs = arms.map(|arm| arm.cliff);
        let target_consolidation = arms.map(|arm| arm.consolidation_budget_exhausted);
        let target_guardrail_flags = arms.map(|arm| arm.guardrail_bound);
        let mut cliffs: Vec<_> = target_cliffs.iter().collect();
        let mut consolidations = target_consolidation.to_vec();
        let mut unknown = task.is_none()
            || consulted.is_none()
            || selected.is_none()
            || selected_missing_identity
            || !missing.is_empty();
        if let Some(task) = task {
            unknown |= task.width.bits() != ep.width_bits || task.regime != ep.regime;
            unknown |= source_key(&ep.source_a).as_ref()
                != Some(&SourceCacheKey::from_subtask(&task.source_a, ep.seed));
            unknown |= match (&task.source_b, &ep.source_b) {
                (Some(expected), Some(actual)) => {
                    source_key(actual).as_ref()
                        != Some(&SourceCacheKey::from_subtask(expected, ep.seed))
                }
                (None, None) => false,
                _ => true,
            };
        }
        if let (Some(selected), Some(consulted)) = (&selected, &consulted) {
            unknown |= selected
                .iter()
                .any(|key| !consulted.iter().any(|c| c.present && &c.key == key));
        }
        if let Some(consulted) = &consulted {
            unknown |= consulted.iter().any(|c| {
                let expected_noise_key = task.and_then(|task| {
                    super::unrelated_candidate_cache_key(task, &c.key.source_id, ep.seed)
                });
                (c.key.width_bits, c.key.regime, c.key.seed) != (ep.width_bits, ep.regime, ep.seed)
                    || (!c.present && source_index.contains_key(&c.key))
                    || expected_noise_key.is_some_and(|expected| c.key != expected)
            });
        }
        for key in &refs {
            unknown |=
                (key.width_bits, key.regime, key.seed) != (ep.width_bits, ep.regime, ep.seed);
            if let Some(source) = source_index.get(key) {
                cliffs.push(&source.cliff);
                if let Some(wake) = &source.wake_cliff {
                    cliffs.push(wake);
                }
                consolidations.push(source.consolidation_budget_exhausted);
                unknown |= !source.telemetry_complete;
            }
        }
        let telemetry_complete = !unknown && cliffs.iter().all(|c| valid_cliff(c));
        cases.push(CaseSourceAudit {
            task_id: ep.task_id.clone(),
            width_bits: ep.width_bits,
            regime: ep.regime,
            seed: ep.seed,
            related,
            arm_b_consulted: consulted,
            arm_b_selected: selected,
            missing_sources: missing,
            target_cliffs,
            target_consolidation_budget_exhausted: target_consolidation,
            status: if target_guardrail_flags.iter().any(|bound| *bound) {
                AuditStatus::Excluded
            } else {
                status(&cliffs, &consolidations, !telemetry_complete)
            },
            target_guardrail_flags,
            telemetry_complete,
        });
    }
    cases.sort_by(|a, b| {
        (&a.task_id, a.width_bits, a.regime, a.seed).cmp(&(
            &b.task_id,
            b.width_bits,
            b.regime,
            b.seed,
        ))
    });
    let mut all_cliffs: Vec<_> = sources.iter().map(|s| &s.cliff).collect();
    all_cliffs.extend(sources.iter().filter_map(|s| s.wake_cliff.as_ref()));
    all_cliffs.extend(cases.iter().flat_map(|c| c.target_cliffs.iter()));
    let mut all_consolidations: Vec<_> = sources
        .iter()
        .map(|s| s.consolidation_budget_exhausted)
        .collect();
    all_consolidations.extend(
        cases
            .iter()
            .flat_map(|c| c.target_consolidation_budget_exhausted),
    );
    let telemetry_complete = coverage_complete
        && sources.iter().all(|s| s.telemetry_complete)
        && cases.iter().all(|c| c.telemetry_complete);
    let run_status = if cases.iter().any(|c| c.status == AuditStatus::Excluded) {
        AuditStatus::Excluded
    } else {
        status(&all_cliffs, &all_consolidations, !telemetry_complete)
    };
    let mut target_totals = coverage_complete.then(CliffCountersSummary::default);
    let mut target_consolidation_total = coverage_complete.then_some(0u64);
    for case in &cases {
        if let Some(totals) = &mut target_totals {
            for cliff in &case.target_cliffs {
                totals.accumulate(cliff);
            }
        }
        if let Some(total) = &mut target_consolidation_total {
            for value in case.target_consolidation_budget_exhausted {
                *total = total
                    .checked_add(value)
                    .expect("target consolidation accounting overflow");
            }
        }
    }
    SourceAccountingAudit {
        sources,
        source_totals: totals,
        source_consolidation_budget_exhausted: consolidation_total,
        wake_reference_totals: wake_totals,
        target_totals,
        target_consolidation_budget_exhausted: target_consolidation_total,
        cases,
        coverage_complete,
        telemetry_complete,
        status: run_status,
        stop: run_status == AuditStatus::Excluded,
    }
}
