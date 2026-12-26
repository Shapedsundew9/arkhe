//! `G6.1`-`G6.4` as locked (`DR #70.24`, `DR #71`), with the tail bounds of 71.12.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::harness::action_runner::{ActiveRecord, ArmRecord, PromotionAudit};
use crate::harness::action_tasks::M6Regime;
use crate::harness::m6_active::{ActiveSeedRecord, hard_checks, promotion_hard_checks};
use crate::harness::m6_eval::percentile_nearest_rank;
use crate::stats::{
    BankSample, GateRegime, PairedNonInferiorityResult, PairedSuperiorityResult,
    StratifiedGateAudit, TaskBankInput, evaluate_stratified_gate_audit,
};

use super::controls::M6ControlCheck;
use super::eval::{M6Cell, M6Dataset};
use super::paired_audit::{
    G63A_COMPARATORS, NonInferiority, Superiority, TWIN, g63a_superiority, g63b_superiority,
    ni_families, ni_id, passive_arm, stratum, ticks_id, twin_diffs,
};
use super::registry::{
    CLEAN_NI, CLEAN_TARGET, CONSERVATION_TOLERANCE, CellRole, NOISY_NI, NOISY_TARGET,
    NOISY_UNDECIDED_LIMITS, g63a_role, g63b_role, g64_role, in_main_family,
};
use super::witness::RefutationClasses;

/// The outcome of a gated cell or gate, ordered from best to worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Verdict {
    /// Every enforced part held.
    #[serde(rename = "passed")]
    Passed,
    /// Nothing was there to judge. Never a pass.
    #[serde(rename = "not exercised")]
    NotExercised,
    /// The Noisy limit is not ruled at this seed count. Never a pass.
    #[serde(rename = "no ruled limit")]
    NoRuledLimit,
    /// The Noisy limit is reached: Level 2. Never a pass.
    #[serde(rename = "undecided")]
    Undecided,
    /// A required key has no data. Never a pass.
    #[serde(rename = "missing item")]
    MissingItem,
    /// A bound or a test failed.
    #[serde(rename = "failed")]
    Failed,
}

/// One cell of one gate.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellReport {
    /// Cell label.
    pub task: String,
    /// What the gate asks of the cell (`None`: every cell of `G6.1` and `G6.2a` is exact).
    pub role: Option<CellRole>,
    /// Verdict; `None` for a characterisation cell.
    pub verdict: Option<Verdict>,
    /// Finite tail metrics.
    pub tail_metrics: BTreeMap<String, f64>,
    /// Enforced bounds and tests that failed.
    pub failures: Vec<String>,
    /// Keys of plan §4.3 without data.
    pub missing_keys: Vec<String>,
    /// Counts and remarks; no thresholds.
    pub notes: Vec<String>,
    /// Statuses other than a failure or a missing key.
    #[serde(skip)]
    other: Vec<Verdict>,
}

impl CellReport {
    fn new(task: String, role: Option<CellRole>) -> Self {
        Self {
            task,
            role,
            ..Self::default()
        }
    }

    /// Records `key`; a missing or non-finite value is a missing key.
    fn key(&mut self, key: &str, value: Option<f64>) -> Option<f64> {
        match value.filter(|v| v.is_finite()) {
            Some(v) => {
                self.tail_metrics.insert(key.to_owned(), v);
                Some(v)
            }
            None => {
                self.missing_keys.push(key.to_owned());
                None
            }
        }
    }

    /// Records `key` and fails unless `held`.
    fn bound(&mut self, key: &str, value: Option<f64>, held: impl Fn(f64) -> bool) {
        if let Some(v) = self.key(key, value)
            && !held(v)
        {
            self.failures.push(format!("{key} = {v}"));
        }
    }

    fn zero(&mut self, key: &str, value: Option<f64>) {
        self.bound(key, value, |v| v == 0.0);
    }

    fn require(&mut self, held: bool, what: &str) {
        if !held {
            self.failures.push(what.to_owned());
        }
    }

    /// Sets the verdict of a cell that gates.
    fn close(mut self) -> Self {
        if self.role != Some(CellRole::Characterisation) {
            let mut worst = self.other.iter().copied().max().unwrap_or(Verdict::Passed);
            if !self.missing_keys.is_empty() {
                worst = worst.max(Verdict::MissingItem);
            }
            if !self.failures.is_empty() {
                worst = Verdict::Failed;
            }
            self.verdict = Some(worst);
        }
        self
    }
}

/// One gate.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GateReport {
    /// `G6.1`, `G6.2a`, `G6.3a`, `G6.3b` or `G6.4`.
    pub hypothesis_id: String,
    /// The worst verdict of its gated cells.
    pub verdict: Verdict,
    /// Whether the verdict is "passed".
    pub passed: bool,
    /// Cells.
    pub cells: Vec<CellReport>,
    /// Stratified rate audit over the gated cells.
    pub rate_audit: Option<StratifiedGateAudit>,
    /// Superiority families.
    pub superiority: Vec<PairedSuperiorityResult>,
    /// Non-inferiority family.
    pub non_inferiority: Vec<PairedNonInferiorityResult>,
    /// Gate-level remarks, wording limits included.
    pub notes: Vec<String>,
}

impl GateReport {
    fn new(id: &str, cells: Vec<CellReport>) -> Self {
        let verdict = cells.iter().filter_map(|c| c.verdict).max();
        // A gate without a gated cell has nothing to judge.
        let verdict = verdict.unwrap_or(Verdict::NotExercised);
        Self {
            hypothesis_id: id.to_owned(),
            verdict,
            passed: verdict == Verdict::Passed,
            cells,
            rate_audit: None,
            superiority: Vec::new(),
            non_inferiority: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn worsen(&mut self, verdict: Verdict, why: &str) {
        if verdict > self.verdict {
            self.verdict = verdict;
            self.passed = false;
        }
        self.notes.push(why.to_owned());
    }
}

fn max_of(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    values.into_iter().fold(None, |best, v| {
        // A NaN is kept, so that it shows as a missing key.
        Some(best.map_or(v, |b: f64| if v.is_nan() || v > b { v } else { b }))
    })
}

fn total(values: impl IntoIterator<Item = u64>) -> f64 {
    values.into_iter().sum::<u64>() as f64
}

fn p95(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| percentile_nearest_rank(values, 0.95))
}

fn share(hits: usize, n: usize) -> Option<f64> {
    (n > 0).then_some(hits as f64 / n as f64)
}

/// `I` and `I-Rand` of the census, then `I` of every consolidating run.
fn active_arms(cell: &M6Cell) -> impl Iterator<Item = &ActiveRecord> {
    let census = cell.active.iter().flat_map(|u| [&u.guided, &u.random]);
    let consolidating = cell.promotion.iter().flat_map(|u| &u.runs);
    census.chain(consolidating.map(|r| &r.guided))
}

/// Every arm that ran with consolidation off.
fn census_arms(cell: &M6Cell) -> impl Iterator<Item = &ArmRecord> {
    let passive = cell.passive.iter().flat_map(|u| {
        let arms = u.passive_arms.iter().chain(&u.x_arms);
        arms.chain(&u.x_db_rotated)
    });
    let active = cell.active.iter();
    passive.chain(active.flat_map(|u| [&u.guided.record, &u.random.record]))
}

fn consolidating_arms(cell: &M6Cell) -> impl Iterator<Item = &ArmRecord> {
    let runs = cell.promotion.iter().flat_map(|u| &u.runs);
    runs.flat_map(|r| [&r.twin, &r.guided.record])
}

fn audits(cell: &M6Cell) -> impl Iterator<Item = &PromotionAudit> {
    let runs = cell.promotion.iter().flat_map(|u| &u.runs);
    runs.flat_map(|r| [&r.twin_audit, &r.guided_audit])
}

/// `(substrate ticks, total node evals, twin substrate ticks, twin node evals)` of each `I`,
/// `I-Rand` against its twin.
fn matched(cell: &M6Cell) -> Vec<(u64, u64, u64, Option<u64>)> {
    let mut out = Vec::new();
    for (at, unit) in cell.active.iter().enumerate() {
        let twin = passive_arm(cell, at, TWIN).map(|a| a.total_node_evals);
        for arm in [&unit.guided, &unit.random] {
            let evals = arm.record.total_node_evals;
            out.push((arm.substrate_ticks, evals, unit.twin_substrate_ticks, twin));
        }
    }
    for run in cell.promotion.iter().flat_map(|u| &u.runs) {
        out.push((
            run.guided.substrate_ticks,
            run.guided.record.total_node_evals,
            run.twin_substrate_ticks,
            Some(run.twin.total_node_evals),
        ));
    }
    out
}

/// Failed hard checks of the cell, `G6.2` ones apart.
fn cell_hard_checks(cell: &M6Cell, horizon: u64) -> Vec<String> {
    let census = cell.passive.iter().zip(&cell.active);
    let census = census.flat_map(|(p, a)| hard_checks(p, a, horizon));
    let consolidating = cell.promotion.iter();
    census
        .chain(consolidating.flat_map(|u| promotion_hard_checks(u, horizon)))
        .filter(|f| !f.ends_with("g6.2_violations"))
        .collect()
}

fn g61_cell(cell: &M6Cell, horizon: u64) -> CellReport {
    let mut r = CellReport::new(cell.label(), None);
    let all = || census_arms(cell).chain(consolidating_arms(cell));
    let excluded = all().filter(|a| a.sprout_blocked_max_nodes > 0).count();
    r.require(excluded == 0, "excluded_cases > 0");
    r.zero(
        "sprout_blocked_max_nodes",
        Some(total(all().map(|a| a.sprout_blocked_max_nodes))),
    );
    // Consolidation off only: under promotion units it is a binding, reported apart (70.24).
    r.zero(
        "consolidation_budget_exhausted",
        Some(total(
            census_arms(cell).map(|a| a.consolidation_budget_exhausted),
        )),
    );
    let units = matched(cell);
    let ticks = units.iter().flat_map(|&(ticks, _, twin, _)| {
        [ticks.abs_diff(horizon), twin.abs_diff(horizon)].map(|d| d as f64)
    });
    r.zero("g61_max_tick_diff", max_of(ticks));
    let twins = cell.promotion.iter().flat_map(|u| &u.runs);
    let errors = active_arms(cell)
        .flat_map(|a| {
            [
                a.flux_mdl_err_bits_per_symbol,
                a.energy_flux_err_bits_per_symbol,
            ]
        })
        .chain(twins.flat_map(|r| {
            [
                r.twin_flux_mdl_err_bits_per_symbol,
                r.twin_energy_flux_err_bits_per_symbol,
            ]
        }));
    r.bound("g61_max_conservation_err", max_of(errors), |v| {
        v <= CONSERVATION_TOLERANCE
    });
    let ratios: Option<Vec<f64>> = units
        .iter()
        .map(|&(_, evals, _, twin)| Some(evals as f64 / twin? as f64))
        .collect();
    let ratios = ratios.unwrap_or_default();
    r.bound("g61_raw_ratio_i_max", max_of(ratios.iter().copied()), |v| {
        v <= 1.0
    });
    r.bound("g61_raw_ratio_i_p95", p95(&ratios), |v| v <= 1.0);
    r.zero(
        "g61_self_intervened_reward_abs_max",
        max_of(active_arms(cell).map(|a| a.self_intervened_reward_abs_max)),
    );
    r.zero(
        "g61_action_port_scored_max",
        max_of(active_arms(cell).map(|a| a.action_port_scored_max as f64)),
    );
    let digests = active_arms(cell).filter(|a| {
        a.pre_action_digest_identical == Some(false) || a.probe_digest_identical == Some(false)
    });
    r.zero(
        "g61_pre_action_digest_mismatches",
        Some(digests.count() as f64),
    );
    // A probe without its port's lock, or an action before the first observation. An arm with an
    // unmeasured probe leaves the key missing.
    let measured = active_arms(cell).all(|a| a.probes_lock_checked == a.interventional_ticks);
    let early = active_arms(cell)
        .map(|a| a.probes_without_lock.len() + usize::from(a.first_action_tick == Some(0)));
    r.zero(
        "g61_observation_first_violations",
        measured.then(|| early.sum::<usize>() as f64),
    );
    if cell.promotes() {
        let has = !cell.promotion.is_empty();
        r.zero(
            "g61_promotion_gate_unaccounted",
            has.then(|| total(audits(cell).map(|a| a.counts.unaccounted()))),
        );
        r.zero(
            "g61_unpaid_promotions_live",
            has.then(|| total(audits(cell).map(|a| a.unpaid_promotions_live))),
        );
    }
    r.failures.extend(cell_hard_checks(cell, horizon));
    r.close()
}

/// `G6.1`: exact on every cell.
#[must_use]
pub fn evaluate_g61(data: &M6Dataset) -> GateReport {
    let cells = data.cells.iter().map(|c| g61_cell(c, data.horizon));
    GateReport::new("G6.1", cells.collect())
}

/// Completed judgements of the consolidating units (`DR #70.24`(5)): gate calls with an entry,
/// minus unpaid and pending.
fn completed_judgements(cell: &M6Cell) -> u64 {
    let sum = |f: fn(&PromotionAudit) -> u64| audits(cell).map(f).sum::<u64>();
    sum(|a| a.counts.gate_calls_with_entry).saturating_sub(
        sum(|a| a.counts.gate_rejected_unpaid) + sum(|a| a.counts.gate_rejected_pending),
    )
}

fn exercise(judged: u64) -> &'static str {
    if judged == 0 {
        "not exercised"
    } else {
        "exercised"
    }
}

fn removal_judged(cell: &M6Cell) -> u64 {
    active_arms(cell)
        .flat_map(|a| &a.removal_gate)
        .map(|s| s.judged)
        .sum()
}

fn g62_cell(cell: &M6Cell, adv_failed: usize) -> CellReport {
    let mut r = CellReport::new(cell.label(), None);
    let all = census_arms(cell).chain(consolidating_arms(cell));
    r.zero(
        "sprout_blocked_max_nodes",
        Some(total(all.map(|a| a.sprout_blocked_max_nodes))),
    );
    r.zero("g62_adv_controls_failed", Some(adv_failed as f64));
    let passive_sleep = cell.passive.iter().flat_map(|u| &u.passive_arms);
    let passive_sleep = passive_sleep.filter(|a| a.arm.starts_with("P-S"));
    r.key(
        "g62_passive_sleep_false_refutations",
        Some(total(passive_sleep.map(|a| a.refutation_count))),
    );
    let census = cell.active.iter().flat_map(|u| [&u.guided, &u.random]);
    r.zero(
        "g62_refuted_spurious_resprouts",
        Some(census.map(|a| a.violations.len()).sum::<usize>() as f64),
    );
    if cell.promotes() {
        let has = !cell.promotion.is_empty();
        r.zero(
            "g62_refuted_spurious_promotions",
            has.then(|| audits(cell).map(|a| a.violations.len()).sum::<usize>() as f64),
        );
        let judged = completed_judgements(cell);
        let calls: u64 = audits(cell).map(|a| a.counts.gate_calls).sum();
        let units = cell.promotion.len();
        let called = cell
            .promotion
            .iter()
            .filter(|u| {
                let mut runs = u.runs.iter().flat_map(|r| [&r.twin_audit, &r.guided_audit]);
                runs.any(|a| a.counts.gate_calls > 0)
            })
            .count();
        r.notes.push(format!(
            "promotion half: {} (completed judgements {judged}; gate calls {calls}, on {called} of {units} units (seeds))",
            exercise(judged)
        ));
    }
    let evictions = active_arms(cell).map(|a| a.counterexample_buffer_evictions);
    r.zero(
        "g62_counterexample_buffer_evictions",
        Some(total(evictions)),
    );
    r.notes.push(format!(
        "removal half: {} edits judged",
        removal_judged(cell)
    ));
    r.close()
}

/// `G6.2a`: every exact clause on every cell. Promotion judgements are not required (`G6.2b`);
/// with no removal edit judged anywhere the gate is "not exercised".
#[must_use]
pub fn evaluate_g62(data: &M6Dataset, controls: &[M6ControlCheck]) -> GateReport {
    let failed = controls.iter().filter(|c| !c.passed).count();
    let cells = data.cells.iter().map(|c| g62_cell(c, failed));
    let mut gate = GateReport::new("G6.2a", cells.collect());
    if data.cells.iter().map(removal_judged).sum::<u64>() == 0 {
        gate.worsen(Verdict::NotExercised, "removal half: no edit judged");
    }
    gate
}

/// One promotion cell of `G6.2b`: reported, with no verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionExercise {
    /// Cell label.
    pub task: String,
    /// Completed promotion judgements, twin and `I`.
    pub completed_judgements: u64,
    /// Twin gate calls rejected on an excluded law.
    pub excluded_twin: u64,
    /// `I` gate calls rejected on an excluded law.
    pub excluded_i: u64,
    /// "exercised" or, with no completed judgement, "not exercised".
    pub exercise: String,
}

/// `G6.2b`: one row per promotion cell. It never gates.
#[must_use]
pub fn report_g62b(data: &M6Dataset) -> Vec<PromotionExercise> {
    let row = |cell: &M6Cell| {
        let judged = completed_judgements(cell);
        let runs = || cell.promotion.iter().flat_map(|u| &u.runs);
        PromotionExercise {
            task: cell.label(),
            completed_judgements: judged,
            excluded_twin: runs()
                .map(|r| r.twin_audit.counts.gate_rejected_excluded)
                .sum(),
            excluded_i: runs()
                .map(|r| r.guided_audit.counts.gate_rejected_excluded)
                .sum(),
            exercise: exercise(judged).to_owned(),
        }
    };
    data.cells
        .iter()
        .filter(|c| c.promotes())
        .map(row)
        .collect()
}

/// Per-bank `(successes, trials)` over the seed-ordered outcomes; `None` is no trial.
fn bank_samples(data: &M6Dataset, outcomes: &[Option<bool>]) -> Vec<BankSample> {
    outcomes
        .chunks(data.seeds_per_bank.max(1))
        .map(|bank| {
            let trials = bank.iter().flatten().count();
            let successes = bank.iter().flatten().filter(|&&s| s).count();
            BankSample::new(successes, trials)
        })
        .collect()
}

/// The stratified audit over the gated cells, with the Clean per-seed conjunction.
fn rate_audit(
    data: &M6Dataset,
    gated: &[(&M6Cell, Vec<Option<bool>>)],
) -> Option<StratifiedGateAudit> {
    let tasks: Vec<TaskBankInput> = gated
        .iter()
        .map(|(cell, outcomes)| TaskBankInput {
            task_label: cell.label(),
            regime: stratum(cell),
            banks: bank_samples(data, outcomes),
            tail_metrics: BTreeMap::new(),
        })
        .collect();
    if tasks.is_empty() {
        return None;
    }
    let clean = || gated.iter().filter(|g| stratum(g.0) == GateRegime::Clean);
    let conjunction: Vec<Option<bool>> = (0..data.total_seeds())
        .map(|at| {
            let eligible = clean().filter_map(|g| g.1.get(at).copied().flatten());
            eligible.reduce(|a, b| a && b)
        })
        .collect();
    let conjunction = bank_samples(data, &conjunction);
    Some(evaluate_stratified_gate_audit(
        &tasks,
        Some(&conjunction),
        CLEAN_TARGET,
        NOISY_TARGET,
        data.banks > 1,
    ))
}

/// Puts the audit's per-task and stratum results on a gated cell.
fn apply_rate(r: &mut CellReport, audit: Option<&StratifiedGateAudit>, cell: &M6Cell) {
    let regime = stratum(cell);
    let found = audit.and_then(|a| match regime {
        GateRegime::Clean => a.clean.as_ref(),
        GateRegime::Noisy => a.noisy.as_ref(),
    });
    let Some(stratum) = found else {
        r.failures.push("rate audit missing".to_owned());
        return;
    };
    let task = stratum.tasks.iter().find(|t| t.task_label == r.task);
    match task {
        Some(t) if t.total_trials == 0 => r.other.push(Verdict::NotExercised),
        Some(t) => {
            r.require(t.passed, "rate below target (per task)");
            r.require(stratum.passed, "rate audit of the stratum");
            if t.total_successes == t.total_trials {
                r.notes
                    .push(format!("{0}/{0}: does not show 99% power", t.total_trials));
            }
        }
        None => r.failures.push("rate audit missing".to_owned()),
    }
}

fn apply_superiority(r: &mut CellReport, result: Option<&PairedSuperiorityResult>, what: &str) {
    match result {
        Some(s) => r.require(s.passed, &format!("superiority {what}")),
        None => r.missing_keys.push(format!("superiority {what}")),
    }
}

/// `spurious_refuted` over eligible seeds.
fn refuted_outcomes(cell: &M6Cell) -> Vec<Option<bool>> {
    cell.active
        .iter()
        .map(|u| {
            let g = &u.guided;
            g.eligible.then_some(g.record.true_mechanism_recovered)
        })
        .collect()
}

fn eligible(cell: &M6Cell) -> impl Iterator<Item = (usize, &ActiveSeedRecord)> {
    cell.active
        .iter()
        .enumerate()
        .filter(|(_, u)| u.guided.eligible)
}

fn g63a_cell(
    data: &M6Dataset,
    cell: &M6Cell,
    superiority: &Superiority,
    passive_ni: &NonInferiority,
    audit: Option<&StratifiedGateAudit>,
) -> CellReport {
    let role = g63a_role(cell.spec);
    let mut r = CellReport::new(cell.label(), Some(role));
    let gated = role != CellRole::Characterisation;
    let n = cell.active.len();
    let n_eligible = eligible(cell).count();
    r.key(
        "sprout_blocked_max_nodes",
        Some(total(census_arms(cell).map(|a| a.sprout_blocked_max_nodes))),
    );
    r.key("g63a_spurious_locked_pre_action_rate", share(n_eligible, n));
    let hits = eligible(cell)
        .filter(|(_, u)| u.guided.record.true_mechanism_recovered)
        .count();
    let rate_i = r.key("g63a_refutation_rate_i", share(hits, n_eligible));
    let twin_hits = eligible(cell)
        .filter(|&(at, _)| passive_arm(cell, at, TWIN).is_some_and(|a| a.true_mechanism_recovered))
        .count();
    r.key("g63a_refutation_rate_ps", share(twin_hits, n_eligible));
    let summary = cell.summary();
    let star = summary.versus_x.iter().find(|x| x.is_x_star);
    let gap = star.and_then(|x| {
        let runs: Vec<&ArmRecord> = eligible(cell)
            .filter_map(|(at, _)| {
                cell.passive[at]
                    .x_arms
                    .iter()
                    .find(|a| a.arm == x.comparator)
            })
            .collect();
        let recovered = runs.iter().filter(|a| a.true_mechanism_recovered).count();
        Some(share(recovered, runs.len())? - rate_i?)
    });
    r.key("g63a_refutation_gap_vs_xstar", gap);
    for (comparator, key) in [
        (TWIN, "g63a_causal_kt_advantage_vs_ps_hl_lcb"),
        ("P-W", "g63a_causal_kt_advantage_vs_pw_hl_lcb"),
    ] {
        let id = format!("{} vs {comparator}", r.task);
        let lcb = superiority.get(&id).map(|s| s.hl_lcb);
        if gated {
            r.bound(key, lcb, |v| v > 0.0);
        } else {
            r.key(key, lcb);
        }
    }
    let regret: Vec<f64> = cell
        .active
        .iter()
        .map(|u| u.guided.record.l_eval_passive - u.guided.record.l_oracle_passive)
        .collect();
    r.key("g63a_passive_regret_vs_oracle_p95", p95(&regret));
    let latency: Vec<f64> = eligible(cell)
        .map(|(_, u)| u.guided_latency.unwrap_or(data.horizon) as f64)
        .collect();
    r.key("g63a_ticks_to_refutation_p95", p95(&latency));
    let fraction = cell
        .active
        .iter()
        .map(|u| u.guided.interventional_ticks as f64 / u.guided.record.wake_ticks as f64);
    r.key("g63a_interventional_fraction_max", max_of(fraction));
    r.notes.push(format!("eligible {n_eligible} of {n} seeds"));
    if let Some(diffs) = twin_diffs(cell, false) {
        let (delta, _) = if stratum(cell) == GateRegime::Clean {
            CLEAN_NI
        } else {
            NOISY_NI
        };
        let losses = diffs.iter().filter(|&&d| d > delta).count();
        r.notes
            .push(format!("passive losses vs twin: {losses} of {n} seeds"));
    }
    let ni = passive_ni.get(&ni_id(cell, false));
    if let Some(ni) = ni {
        let outcome = if ni.passed { "held" } else { "did not hold" };
        r.notes.push(format!("passive non-inferiority {outcome}"));
    }
    if gated {
        for comparator in G63A_COMPARATORS {
            let id = format!("{} vs {comparator}", r.task);
            apply_superiority(&mut r, superiority.get(&id), &format!("vs {comparator}"));
        }
    }
    match role {
        CellRole::Gated => {
            apply_rate(&mut r, audit, cell);
            match ni {
                Some(ni) => r.require(ni.passed, "passive non-inferiority"),
                None => r.missing_keys.push("passive non-inferiority".to_owned()),
            }
        }
        CellRole::CausalSuperiorityOnly => r.notes.push(
            "causal superiority only: the rate and passive parts are not gated here".to_owned(),
        ),
        CellRole::Characterisation => {}
    }
    r.close()
}

/// `G6.3a` on `C1` and `C2`.
#[must_use]
pub fn evaluate_g63a(data: &M6Dataset) -> GateReport {
    let cells: Vec<&M6Cell> = data.cells.iter().filter(|c| c.promotes()).collect();
    let main: Vec<&M6Cell> = cells
        .iter()
        .copied()
        .filter(|c| in_main_family(c.spec))
        .collect();
    // `k4` is characterisation: its own family, so the main families keep their size.
    let rest: Vec<&M6Cell> = cells
        .iter()
        .copied()
        .filter(|c| !in_main_family(c.spec))
        .collect();
    let mut superiority = g63a_superiority(&main);
    superiority.extend(g63a_superiority(&rest));
    let (passive_ni, _) = ni_families(data);
    let gated: Vec<_> = main
        .iter()
        .filter(|c| g63a_role(c.spec) == CellRole::Gated)
        .map(|&c| (c, refuted_outcomes(c)))
        .collect();
    let audit = rate_audit(data, &gated);
    let reports = cells
        .iter()
        .map(|c| g63a_cell(data, c, &superiority, &passive_ni, audit.as_ref()))
        .collect();
    let mut gate = GateReport::new("G6.3a", reports);
    gate.rate_audit = audit;
    gate.superiority = superiority.into_values().collect();
    gate.non_inferiority = passive_ni.into_values().collect();
    gate.notes.extend([
        "The Clean rate claim rests on C2 alone.".to_owned(),
        "A \"causal superiority only\" cell is never \"G6.3a passed\".".to_owned(),
        "M6 has no whole Noisy G6.3a gate; H10 is not claimed under noise.".to_owned(),
    ]);
    gate
}

fn g63b_cell(cell: &M6Cell, all: &Superiority, without_early: &Superiority) -> CellReport {
    let role = g63b_role(cell.spec);
    let mut r = CellReport::new(cell.label(), Some(role));
    let n_eligible = eligible(cell).count();
    r.key(
        "sprout_blocked_max_nodes",
        Some(total(census_arms(cell).map(|a| a.sprout_blocked_max_nodes))),
    );
    let guided = eligible(cell).filter(|(_, u)| u.guided_latency.is_some());
    r.key(
        "g63b_refutation_rate_guided",
        share(guided.count(), n_eligible),
    );
    let random = eligible(cell).filter(|(_, u)| u.random_latency.is_some());
    r.key(
        "g63b_refutation_rate_random",
        share(random.count(), n_eligible),
    );
    let test = all.get(&ticks_id(cell));
    let lcb = test.map(|t| t.hl_lcb);
    let p = test.map(|t| t.sign_test_p_value);
    if role == CellRole::Gated {
        let alpha = test.map_or(0.0, |t| t.alpha_adj);
        r.bound("g63b_speedup_refutation_hl_lcb", lcb, |v| v > 0.0);
        r.bound("g63b_paired_p_value", p, |v| v <= alpha);
        apply_superiority(&mut r, test, "on ticks_to_refutation");
    } else {
        r.key("g63b_speedup_refutation_hl_lcb", lcb);
        r.key("g63b_paired_p_value", p);
    }
    let mut saved: Vec<f64> = cell
        .active
        .iter()
        .map(|u| u.random.interventional_ticks as f64 - u.guided.interventional_ticks as f64)
        .collect();
    saved.sort_by(f64::total_cmp);
    let n = saved.len();
    let median = (n > 0).then(|| f64::midpoint(saved[(n - 1) / 2], saved[n / 2]));
    r.key("g63b_action_ticks_saved_median", median);
    let early = cell.summary().rand_early_seeds.len();
    let other = without_early.get(&ticks_id(cell));
    if let (Some(a), Some(b)) = (test, other) {
        r.notes.push(format!(
            "without the {early} early I-Rand seeds: passed {} (all seeds: {})",
            b.passed, a.passed
        ));
        if a.passed != b.passed {
            r.notes
                .push("the two verdicts differ: report to Level 2".to_owned());
        }
    }
    r.close()
}

/// `G6.3b` on `C1` and `C2`.
#[must_use]
pub fn evaluate_g63b(data: &M6Dataset) -> GateReport {
    let cells: Vec<&M6Cell> = data.cells.iter().filter(|c| c.promotes()).collect();
    let families = |drop_early| {
        let of = |main: bool| {
            let family: Vec<&M6Cell> = cells
                .iter()
                .copied()
                .filter(|c| in_main_family(c.spec) == main)
                .collect();
            g63b_superiority(&family, data.horizon, drop_early)
        };
        let mut all = of(true);
        all.extend(of(false));
        all
    };
    let (all, without_early) = (families(false), families(true));
    let reports = cells
        .iter()
        .map(|c| g63b_cell(c, &all, &without_early))
        .collect();
    let mut gate = GateReport::new("G6.3b", reports);
    gate.superiority = all.into_values().collect();
    gate
}

/// `true_invariant_preserved` over the eligible seeds in which `I` acted.
fn preserved_outcomes(cell: &M6Cell) -> Vec<Option<bool>> {
    cell.active
        .iter()
        .map(|u| {
            let g = &u.guided;
            let trial = g.eligible && g.first_action_tick.is_some();
            trial.then_some(g.record.true_mechanism_recovered)
        })
        .collect()
}

/// Whether `I` has a completed judgement on the target port.
fn judged_on_target(arm: &ActiveRecord, target: u16) -> bool {
    let mut judgements = arm.judgements.iter();
    judgements.any(|&(port, refuted, corroborated)| port == target && refuted + corroborated > 0)
}

/// The Noisy "undecided" rule of 71.10, keyed by the total seed count.
fn noisy_limit(r: &mut CellReport, seeds: usize, counted: usize) {
    let limit = NOISY_UNDECIDED_LIMITS.iter().find(|l| l.0 == seeds);
    r.notes.push(format!(
        "seeds with a wrongful or unscorable live refutation: {counted} of {seeds}"
    ));
    match limit {
        Some(&(_, limit)) if counted >= limit => r.other.push(Verdict::Undecided),
        Some(_) => {}
        None => {
            r.notes.push(format!("no ruled limit at {seeds} seeds"));
            r.other.push(Verdict::NoRuledLimit);
        }
    }
}

fn g64_cell(
    data: &M6Dataset,
    cell: &M6Cell,
    ni: &NonInferiority,
    audit: Option<&StratifiedGateAudit>,
) -> CellReport {
    let role = g64_role(cell.spec);
    let mut r = CellReport::new(cell.label(), Some(role));
    let gated = role == CellRole::Gated;
    let clean = cell.spec.regime == M6Regime::Clean;
    let target = cell.spec.kind.target_port();
    let outcomes = preserved_outcomes(cell);
    let trials = outcomes.iter().flatten().count();
    let hits = outcomes.iter().flatten().filter(|&&s| s).count();
    r.key(
        "sprout_blocked_max_nodes",
        Some(total(census_arms(cell).map(|a| a.sprout_blocked_max_nodes))),
    );
    r.key("g64_invariant_preserved_rate", share(hits, trials));
    let mut classes = RefutationClasses::default();
    let mut counted = 0;
    for unit in &cell.active {
        let seed = RefutationClasses::of(&unit.guided);
        counted += usize::from(seed.counts_towards_undecided());
        classes.add(seed);
    }
    let wrongful = Some(if clean {
        classes.wrongful_exact
    } else {
        classes.wrongful()
    } as f64);
    if gated && clean {
        r.zero("g64_wrongful_refutations_total", wrongful);
    } else {
        r.key("g64_wrongful_refutations_total", wrongful);
    }
    r.notes.push(format!(
        "live refutations: wrongful exact {}, wrongful inexact {}, unscorable {}, correct {}",
        classes.wrongful_exact, classes.wrongful_inexact, classes.unscorable, classes.correct
    ));
    if clean && classes.wrongful_inexact > 0 {
        r.notes
            .push("a wrongful refutation of an inexact law returns to Level 2".to_owned());
    }
    let (delta, _) = if clean { CLEAN_NI } else { NOISY_NI };
    for (causal, key) in [
        (false, "g64_passive_regret_diff_p95"),
        (true, "g64_causal_regret_diff_p95"),
    ] {
        let value = twin_diffs(cell, causal).and_then(|d| p95(&d));
        if gated {
            r.bound(key, value, |v| v <= delta);
        } else {
            r.key(key, value);
        }
    }
    let early: Vec<f64> = cell
        .active
        .iter()
        .filter_map(|u| {
            let mut ticks = u.guided.corroborations.iter().filter(|c| c.0 == target);
            ticks.next().map(|c| c.1 as f64)
        })
        .collect();
    r.key("g64_early_corroboration_ticks_p95", p95(&early));
    let channels = f64::from(cell.spec.kind.channels());
    let least = 4.0 + (channels * channels).log2();
    let bits = cell
        .active
        .iter()
        .flat_map(|u| &u.guided.refuted_cones)
        .map(|c| c.hypothesis_bits)
        .min_by(f64::total_cmp);
    match bits {
        // `L(H)` of a cone is a sum of logs; allow for its rounding.
        Some(v) if gated => r.bound("g64_min_refuted_hypothesis_bits", Some(v), |v| {
            v >= least - 1e-9
        }),
        Some(v) => {
            r.key("g64_min_refuted_hypothesis_bits", Some(v));
        }
        None => r
            .notes
            .push("g64_min_refuted_hypothesis_bits: no refutation".to_owned()),
    }
    let count = |f: &dyn Fn(usize, &ActiveSeedRecord) -> bool| {
        cell.active
            .iter()
            .enumerate()
            .filter(|&(at, u)| f(at, u))
            .count()
    };
    let acted = |u: &ActiveSeedRecord| u.guided.first_action_tick.is_some();
    let n_eligible = count(&|_, u| u.guided.eligible);
    let judged = count(&|_, u| u.guided.eligible && judged_on_target(&u.guided, target));
    let unjudged = count(&|_, u| {
        u.guided.eligible
            && u.guided.record.true_mechanism_recovered
            && !judged_on_target(&u.guided, target)
    });
    let lost = count(&|at, u| {
        let twin = passive_arm(cell, at, TWIN);
        twin.is_some_and(|t| t.true_mechanism_recovered)
            && !u.guided.record.true_mechanism_recovered
    });
    r.notes.push(format!(
        "eligible {n_eligible}, acted {trials}, never acted {}, with a completed port-{target} judgement {judged}, preserved without one {unjudged}, twin keeps the true law and I does not {lost}",
        n_eligible - count(&|_, u| u.guided.eligible && acted(u))
    ));
    if gated {
        if judged == 0 {
            r.other.push(Verdict::NotExercised);
        }
        apply_rate(&mut r, audit, cell);
        for causal in [false, true] {
            let id = ni_id(cell, causal);
            match ni.get(&id) {
                Some(n) => r.require(n.passed, &id),
                None => r.missing_keys.push(id),
            }
        }
        if !clean {
            noisy_limit(&mut r, data.total_seeds(), counted);
        }
    }
    r.close()
}

/// `G6.4` on `C3`.
#[must_use]
pub fn evaluate_g64(data: &M6Dataset) -> GateReport {
    let cells: Vec<&M6Cell> = data.cells.iter().filter(|c| !c.promotes()).collect();
    let (_, ni) = ni_families(data);
    let gated: Vec<_> = cells
        .iter()
        .filter(|c| g64_role(c.spec) == CellRole::Gated)
        .map(|&c| (c, preserved_outcomes(c)))
        .collect();
    let audit = rate_audit(data, &gated);
    let reports = cells
        .iter()
        .map(|c| g64_cell(data, c, &ni, audit.as_ref()))
        .collect();
    let mut gate = GateReport::new("G6.4", reports);
    gate.rate_audit = audit;
    gate.non_inferiority = ni.into_values().collect();
    gate.notes.extend([
        "C3 does not show that the test would refute a wrong port-2 law; that rests on G6.3a, so the claim needs both gates and only their gated cells.".to_owned(),
        "\"Corroborated\" is not \"true\" (9 to 19 of 100 seeds per range, all ineligible, in the two Noisy cells).".to_owned(),
        "The rate covers eligible seeds in which I acted: a law already held is kept, not learned under noise.".to_owned(),
    ]);
    gate
}

/// Failing Clean seeds of `C2` (`G6.3a` cells) and `C3` (`G6.4` cells): the stop rule of 71.14
/// and 71.18.
#[must_use]
pub fn stop_rule_failures(data: &M6Dataset) -> Vec<String> {
    let mut failing = Vec::new();
    for cell in data
        .cells
        .iter()
        .filter(|c| c.spec.regime == M6Regime::Clean)
    {
        let outcomes = if g63a_role(cell.spec) == CellRole::Gated {
            refuted_outcomes(cell)
        } else if g64_role(cell.spec) == CellRole::Gated {
            preserved_outcomes(cell)
        } else {
            continue;
        };
        for (at, outcome) in outcomes.into_iter().enumerate() {
            let wrongful = !cell.promotes()
                && RefutationClasses::of(&cell.active[at].guided).wrongful_exact > 0;
            if outcome == Some(false) || wrongful {
                failing.push(format!("{} seed={}", cell.label(), cell.active[at].seed));
            }
        }
    }
    failing
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 71.10: seven counted seeds of 100 are "undecided"; no other count has a ruled limit.
    #[test]
    fn the_noisy_limit_is_keyed_by_the_total_seed_count() {
        let verdict = |seeds, counted| {
            let mut r = CellReport::new("cell".to_owned(), Some(CellRole::Gated));
            noisy_limit(&mut r, seeds, counted);
            r.close().verdict
        };
        assert_eq!(verdict(100, 6), Some(Verdict::Passed));
        assert_eq!(verdict(100, 7), Some(Verdict::Undecided));
        for seeds in [20, 200] {
            assert_eq!(verdict(seeds, 0), Some(Verdict::NoRuledLimit), "{seeds}");
        }
    }
}
