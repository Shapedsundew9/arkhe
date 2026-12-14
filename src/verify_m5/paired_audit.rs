//! Shared gate collector, Option D tail helpers, and `PairedEffectSuiteAudit` (`DR #67`).

use std::collections::BTreeMap;

use crate::config::CliffCountersSummary;
use crate::stats::{
    BankSample, BankTailMetricMap, BankTaskCountMap, GateRegime, PairedEffectSuiteAudit,
    PairedEffectTest, PairedNonInferiorityResult, PairedSuperiorityResult, PairedSuperioritySpec,
    PerTaskGateResult, RegimeStratumResult, StratifiedGateAudit,
    evaluate_clustered_t_lock_superiority, evaluate_stratified_from_bank_maps,
    hodges_lehmann_estimate_and_lcb, percentile_sorted, update_max_finite,
};
use crate::verify_m5::eval::{M5BatchDataset, M5CliffCounters, M5GateReport};

pub(super) const ALPHA_FWER: f64 = 0.01;
pub(super) const CLEAN_TARGET_RATE: f64 = 0.95;
pub(super) const NOISY_TARGET_RATE: f64 = 0.80;
pub(super) const CLEAN_REGRET_TOL: f64 = 1e-9;
pub(super) const NOISY_G53A_REGRET_TOL: f64 = 0.10;
pub(super) const NOISY_NI_REGRET_TOL: f64 = 0.05;
pub(super) const NOISY_G55_MAX_REGRET_TOL: f64 = 0.10;
pub(super) const CLEAN_NI_PI_MAX: f64 = 0.10;
pub(super) const NOISY_NI_PI_MAX: f64 = 0.15;
pub(super) const W2_WIDTH_TAG_MAX_BITS: f64 = 512.0;
pub(super) const W2_TRUNC_EXT_NODES_MAX: f64 = 16.0;
const MAX_STORED_FAILURES: usize = 64;

pub(super) fn post_lock_err(locked: bool, post_lock_clean_match_rate: f64) -> f64 {
    if locked && post_lock_clean_match_rate.is_finite() {
        (1.0 - post_lock_clean_match_rate).max(0.0)
    } else {
        1.0
    }
}

pub(super) fn sorted_percentile(vals: &[f64], q: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut copy: Vec<f64> = vals.iter().copied().filter(|v| v.is_finite()).collect();
    if copy.is_empty() {
        return 0.0;
    }
    copy.sort_by(f64::total_cmp);
    percentile_sorted(&copy, q)
}

pub(super) fn tail_val(t: &PerTaskGateResult, key: &str) -> Option<f64> {
    t.tail_metrics.get(key).copied().filter(|v| v.is_finite())
}

pub(super) fn check_stratum_tails<F>(
    stratum: Option<&RegimeStratumResult>,
    label: &str,
    failures: &mut Vec<String>,
    pred: F,
) -> bool
where
    F: Fn(&PerTaskGateResult) -> Option<String>,
{
    let Some(st) = stratum else {
        return true;
    };
    let mut ok = true;
    for t in &st.tasks {
        if let Some(msg) = pred(t) {
            ok = false;
            failures.push(format!("{label}:{}: {msg}", t.task_label));
        }
    }
    ok
}

fn record_cliff_tails(tmap: &mut BTreeMap<String, f64>, cliff: &CliffCountersSummary, consol: u64) {
    for (k, v) in [
        ("sprout_blocked_max_nodes", cliff.sprout_blocked_max_nodes),
        ("sprout_budget_exhausted", cliff.sprout_budget_exhausted),
        ("replay_budget_exhausted", cliff.replay_budget_exhausted),
        ("eval_cap_exhausted", cliff.eval_cap_exhausted),
        (
            "episode_envelope_exhausted",
            cliff.episode_envelope_exhausted,
        ),
        ("surgery_cap_exhausted", cliff.surgery_cap_exhausted),
        ("consolidation_budget_exhausted", consol),
    ] {
        update_max_finite(tmap, k, v as f64);
    }
}

pub(super) struct GateBankCollector {
    bank_counts: Vec<BankTaskCountMap>,
    bank_tails: Vec<BankTailMetricMap>,
    clean_conj_banks: Vec<BankSample>,
    passed_cases: usize,
    failed_cases: usize,
    excluded_cases: usize,
    cliff_total: M5CliffCounters,
    pub(super) failures: Vec<String>,
}

impl GateBankCollector {
    pub(super) fn new(banks: usize) -> Self {
        Self {
            bank_counts: vec![BankTaskCountMap::new(); banks],
            bank_tails: vec![BankTailMetricMap::new(); banks],
            clean_conj_banks: Vec::with_capacity(banks),
            passed_cases: 0,
            failed_cases: 0,
            excluded_cases: 0,
            cliff_total: M5CliffCounters::default(),
            failures: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_case(
        &mut self,
        bank: usize,
        task_id: &str,
        regime: GateRegime,
        seed: u64,
        functional_pass: bool,
        cliff: &CliffCountersSummary,
        consol: u64,
        detail: &str,
        seed_clean_ok: &mut bool,
    ) -> &mut BTreeMap<String, f64> {
        self.cliff_total.accumulate_base(cliff, consol);
        let entry = self.bank_counts[bank]
            .entry((task_id.to_owned(), regime))
            .or_insert((0, 0));
        entry.1 += 1;
        if cliff.guardrail_bound() {
            self.excluded_cases += 1;
            if regime == GateRegime::Clean {
                *seed_clean_ok = false;
            }
            if self.failures.len() < MAX_STORED_FAILURES {
                self.failures.push(format!(
                    "{task_id}:seed={seed}: excluded (sprout_blocked_max_nodes={})",
                    cliff.sprout_blocked_max_nodes
                ));
            }
        } else if functional_pass {
            self.passed_cases += 1;
            entry.0 += 1;
        } else {
            self.failed_cases += 1;
            if regime == GateRegime::Clean {
                *seed_clean_ok = false;
            }
            if self.failures.len() < MAX_STORED_FAILURES {
                self.failures
                    .push(format!("{task_id}:seed={seed}: {detail}"));
            }
        }
        let tmap = self.bank_tails[bank].entry(task_id.to_owned()).or_default();
        record_cliff_tails(tmap, cliff, consol);
        tmap
    }

    pub(super) fn finish_clean_bank(&mut self, succ: usize, trials: usize) {
        self.clean_conj_banks.push(BankSample::new(succ, trials));
    }

    pub(super) fn evaluate_stratified(
        &self,
        pooled_overrides: Option<&BankTailMetricMap>,
        clean_target: f64,
        noisy_target: f64,
        enforce_pooled_cp: bool,
    ) -> StratifiedGateAudit {
        let count_refs: Vec<&BankTaskCountMap> = self.bank_counts.iter().collect();
        let tail_refs: Vec<&BankTailMetricMap> = self.bank_tails.iter().collect();
        let conj_opt =
            (!self.clean_conj_banks.is_empty()).then_some(self.clean_conj_banks.as_slice());
        evaluate_stratified_from_bank_maps(
            &count_refs,
            &tail_refs,
            pooled_overrides,
            conj_opt,
            clean_target,
            noisy_target,
            enforce_pooled_cp,
        )
    }

    pub(super) fn into_report(
        mut self,
        gate: &str,
        description: &str,
        stratified: StratifiedGateAudit,
        exact_required: bool,
        extra_ok: bool,
    ) -> M5GateReport {
        self.failures.truncate(MAX_STORED_FAILURES);
        let total_cases = self.passed_cases + self.failed_cases + self.excluded_cases;
        let empirical_rate = if total_cases == 0 {
            0.0
        } else {
            (self.passed_cases as f64) / (total_cases as f64)
        };
        let exact_ok = !exact_required || self.passed_cases == total_cases;
        let passed = total_cases > 0
            && self.excluded_cases == 0
            && exact_ok
            && stratified.passed
            && extra_ok;
        M5GateReport {
            gate: gate.to_owned(),
            description: description.to_owned(),
            passed,
            excluded_cases: self.excluded_cases,
            passed_cases: self.passed_cases,
            failed_cases: self.failed_cases,
            total_cases,
            empirical_rate,
            cliff_counters: self.cliff_total,
            failures: self.failures,
            stratified,
        }
    }
}

fn t_lock_walsh_deltas(pairs: &[(Option<usize>, Option<usize>)], horizon: usize) -> Vec<f64> {
    pairs
        .iter()
        .map(|&(tr, ct)| match (tr, ct) {
            (Some(a), Some(b)) => (b as f64) - (a as f64),
            (Some(a), None) => (horizon as f64) - (a as f64),
            (None, Some(b)) => -((horizon as f64) - (b as f64)),
            (None, None) => 0.0,
        })
        .collect()
}

/// Evaluates `PairedEffectSuiteAudit` across all `70` superiority (`38` Clean, `32` Noisy) and
/// `44` KT non-inferiority (`24` Clean, `20` Noisy) primary hypotheses, recomputing exact
/// Hodges–Lehmann LCBs at each hypothesis's Holm-adjusted `alpha_adj`.
#[must_use]
pub fn evaluate_m5_paired_suite(
    ds: &M5BatchDataset,
) -> (
    PairedEffectSuiteAudit,
    BTreeMap<String, PairedSuperiorityResult>,
    BTreeMap<String, PairedNonInferiorityResult>,
) {
    let mut sup = Vec::with_capacity(70);
    let mut ni = Vec::with_capacity(44);
    let mut raw_deltas: BTreeMap<String, Vec<f64>> = BTreeMap::new();

    for (idx, task) in ds.g53a_tasks.iter().enumerate() {
        let cases = &ds.g53a_by_task[idx];
        let horizon = task.horizon as usize;
        let t_pairs: Vec<(Option<usize>, Option<usize>)> = cases
            .iter()
            .map(|c| {
                (
                    c.native.t_lock.map(|v| v as usize),
                    c.bitsliced.t_lock.map(|v| v as usize),
                )
            })
            .collect();
        let t_id = format!("G5.3a:t_lock:{}", task.id);
        raw_deltas.insert(t_id.clone(), t_lock_walsh_deltas(&t_pairs, horizon));
        sup.push(PairedEffectTest::evaluate_t_lock(
            &PairedSuperioritySpec {
                hypothesis_id: t_id,
                regime: task.regime,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &t_pairs,
            horizon,
        ));

        let mdl_id = format!("G5.3a:l_total_ext:{}", task.id);
        let mdl_deltas: Vec<f64> = cases
            .iter()
            .map(|c| c.bitsliced.l_total_ext_bits - c.native.l_total_ext_bits)
            .collect();
        raw_deltas.insert(mdl_id.clone(), mdl_deltas.clone());
        sup.push(PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: mdl_id,
                regime: task.regime,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &mdl_deltas,
        ));

        let (delta_ni, pi_max) = match task.regime {
            GateRegime::Clean => (CLEAN_REGRET_TOL, CLEAN_NI_PI_MAX),
            GateRegime::Noisy => (NOISY_NI_REGRET_TOL, NOISY_NI_PI_MAX),
        };
        let diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.native.locked, c.native.post_lock_clean_match_rate)
                    - post_lock_err(c.bitsliced.locked, c.bitsliced.post_lock_clean_match_rate)
            })
            .collect();
        ni.push(PairedEffectTest::evaluate_non_inferiority(
            &format!("G5.3a:kt_ni:{}", task.id),
            task.regime,
            &diffs,
            delta_ni,
            pi_max,
            ALPHA_FWER,
        ));
    }

    for (idx, item) in ds.g53b_tasks.iter().enumerate() {
        if !item.is_primary {
            continue;
        }
        let task = &item.spec;
        let cases = &ds.g53b_by_task[idx];
        let horizon = task.horizon as usize;
        let t_pairs: Vec<(Option<usize>, Option<usize>)> = cases
            .iter()
            .map(|c| {
                (
                    c.graded.t_lock.map(|v| v as usize),
                    c.binary_match_mismatch.t_lock.map(|v| v as usize),
                )
            })
            .collect();
        let t_id = format!("G5.3b:t_lock:{}", task.id);
        raw_deltas.insert(t_id.clone(), t_lock_walsh_deltas(&t_pairs, horizon));
        sup.push(PairedEffectTest::evaluate_t_lock(
            &PairedSuperioritySpec {
                hypothesis_id: t_id,
                regime: task.regime,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &t_pairs,
            horizon,
        ));

        let (delta_ni, pi_max) = match task.regime {
            GateRegime::Clean => (CLEAN_REGRET_TOL, CLEAN_NI_PI_MAX),
            GateRegime::Noisy => (NOISY_NI_REGRET_TOL, NOISY_NI_PI_MAX),
        };
        let diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.graded.locked, c.graded.post_lock_clean_match_rate)
                    - post_lock_err(
                        c.binary_match_mismatch.locked,
                        c.binary_match_mismatch.post_lock_clean_match_rate,
                    )
            })
            .collect();
        ni.push(PairedEffectTest::evaluate_non_inferiority(
            &format!("G5.3b:kt_ni:{}", task.id),
            task.regime,
            &diffs,
            delta_ni,
            pi_max,
            ALPHA_FWER,
        ));
    }

    for (idx, task) in ds.g54_tasks.iter().enumerate() {
        let cases = &ds.g54_by_task[idx];
        let horizon = task.target.horizon as usize;
        let ca_obs: Vec<(u64, Option<usize>, Option<usize>)> = cases
            .iter()
            .map(|c| {
                (
                    c.seed,
                    c.arm_c.arm.t_lock.map(|v| v as usize),
                    c.arm_a.arm.t_lock.map(|v| v as usize),
                )
            })
            .collect();
        let ca_pairs: Vec<(Option<usize>, Option<usize>)> =
            ca_obs.iter().map(|&(_, a, b)| (a, b)).collect();
        let ca_id = format!("G5.4:t_lock_ca:{}", task.id);
        raw_deltas.insert(ca_id.clone(), t_lock_walsh_deltas(&ca_pairs, horizon));
        sup.push(evaluate_clustered_t_lock_superiority(
            &PairedSuperioritySpec {
                hypothesis_id: ca_id,
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &ca_obs,
            horizon,
        ));

        let bc_obs: Vec<(u64, Option<usize>, Option<usize>)> = cases
            .iter()
            .map(|c| {
                (
                    c.seed,
                    c.arm_c.arm.t_lock.map(|v| v as usize),
                    c.arm_b.arm.t_lock.map(|v| v as usize),
                )
            })
            .collect();
        let bc_pairs: Vec<(Option<usize>, Option<usize>)> =
            bc_obs.iter().map(|&(_, a, b)| (a, b)).collect();
        let bc_id = format!("G5.4:t_lock_bc:{}", task.id);
        raw_deltas.insert(bc_id.clone(), t_lock_walsh_deltas(&bc_pairs, horizon));
        sup.push(evaluate_clustered_t_lock_superiority(
            &PairedSuperioritySpec {
                hypothesis_id: bc_id,
                regime: GateRegime::Clean,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &bc_obs,
            horizon,
        ));

        let diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.arm_c.arm.locked, c.arm_c.arm.post_lock_clean_match_rate)
                    - post_lock_err(c.arm_a.arm.locked, c.arm_a.arm.post_lock_clean_match_rate)
            })
            .collect();
        ni.push(PairedEffectTest::evaluate_non_inferiority(
            &format!("G5.4:kt_ni:{}", task.id),
            GateRegime::Clean,
            &diffs,
            CLEAN_REGRET_TOL,
            CLEAN_NI_PI_MAX,
            ALPHA_FWER,
        ));
    }

    for (idx, item) in ds.g55_tasks.iter().enumerate() {
        if !item.is_primary {
            continue;
        }
        let task = &item.spec;
        let cases = &ds.g55_by_task[idx];
        let mdl_id = format!("G5.5:l_total_ext:{}", task.id);
        let mdl_deltas: Vec<f64> = cases.iter().map(|c| -c.delta_l_total_ext_bits).collect();
        raw_deltas.insert(mdl_id.clone(), mdl_deltas.clone());
        sup.push(PairedEffectTest::evaluate_continuous(
            &PairedSuperioritySpec {
                hypothesis_id: mdl_id,
                regime: task.regime,
                delta_0: 0.0,
                alpha_fwer: ALPHA_FWER,
            },
            &mdl_deltas,
        ));

        let (delta_ni, pi_max) = match task.regime {
            GateRegime::Clean => (CLEAN_REGRET_TOL, CLEAN_NI_PI_MAX),
            GateRegime::Noisy => (NOISY_NI_REGRET_TOL, NOISY_NI_PI_MAX),
        };
        let diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.het.arm.locked, c.het.arm.post_lock_clean_match_rate)
                    - post_lock_err(c.hom.arm.locked, c.hom.arm.post_lock_clean_match_rate)
            })
            .collect();
        ni.push(PairedEffectTest::evaluate_non_inferiority(
            &format!("G5.5:kt_ni:{}", task.id),
            task.regime,
            &diffs,
            delta_ni,
            pi_max,
            ALPHA_FWER,
        ));
    }

    let mut suite = PairedEffectTest::evaluate_suite(ALPHA_FWER, sup, ni);
    for audit in [&mut suite.clean, &mut suite.noisy].into_iter().flatten() {
        for r in &mut audit.superiority {
            if let Some(d) = raw_deltas.get(&r.hypothesis_id) {
                let (est, lcb) = hodges_lehmann_estimate_and_lcb(d, r.alpha_adj);
                r.hl_estimate = est;
                r.hl_lcb = lcb;
                r.passed = r.holm_rejected && r.hl_lcb > r.delta_0;
            }
        }
        audit.passed = audit.superiority.iter().all(|r| r.passed)
            && audit.non_inferiority.iter().all(|r| r.passed);
    }
    suite.passed = suite.clean.as_ref().is_none_or(|c| c.passed)
        && suite.noisy.as_ref().is_none_or(|n| n.passed);

    let mut sup_map = BTreeMap::new();
    let mut ni_map = BTreeMap::new();
    for audit in [&suite.clean, &suite.noisy].into_iter().flatten() {
        for r in &audit.superiority {
            sup_map.insert(r.hypothesis_id.clone(), r.clone());
        }
        for r in &audit.non_inferiority {
            ni_map.insert(r.hypothesis_id.clone(), r.clone());
        }
    }
    (suite, sup_map, ni_map)
}
