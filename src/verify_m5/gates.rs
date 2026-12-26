//! Gate evaluators (`G5.1`–`G5.5`) and Option D `tail_metrics` (`DR #67`).

use std::collections::BTreeMap;

use crate::harness::t4_tasks::worst_conservation_err;
use crate::harness::transfer_runner::AuditStatus;
use crate::harness::width_runner::W1_CONSERVATION_TOL;
use crate::stats::{
    BankTailMetricMap, GateRegime, PairedEffectTest, PairedSuperiorityResult,
    PairedSuperioritySpec, PerTaskGateResult, update_max_finite,
};
use crate::verify_m5::controls::M5ControlsSummary;
use crate::verify_m5::eval::{M5BatchDataset, M5CharacterizationRow, M5GateReport, max_cliff_two};
use crate::verify_m5::paired_audit::{
    ALPHA_FWER, CLEAN_REGRET_TOL, CLEAN_TARGET_RATE, GateBankCollector, NOISY_G53A_REGRET_TOL,
    NOISY_G55_MAX_REGRET_TOL, NOISY_NI_REGRET_TOL, NOISY_TARGET_RATE, W2_TRUNC_EXT_NODES_MAX,
    W2_WIDTH_TAG_MAX_BITS, check_stratum_tails, post_lock_err, sorted_percentile, tail_val,
};

/// Evaluates `G5.1`: universal hard accounting, typing, parity, digest, and `k = 8` sensitivity (`exact_mode = true`).
#[must_use]
pub fn evaluate_g51(
    ds: &M5BatchDataset,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> M5GateReport {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;

            for (t_idx, task) in ds.g53a_tasks.iter().enumerate() {
                let c = &ds.g53a_by_task[t_idx][s_idx];
                let cliff = max_cliff_two(&c.native.cliff, &c.bitsliced.cliff);
                let dt = c.native.tick_diff.max(c.bitsliced.tick_diff);
                let cons = c
                    .native
                    .max_abs_conservation_err
                    .max(c.bitsliced.max_abs_conservation_err);
                let d_mis = u64::from(!c.common_stream_digest_identical);
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && dt == 0
                    && cons.is_finite()
                    && cons <= W1_CONSERVATION_TOL
                    && d_mis == 0
                    && c.native.budget_identity_valid
                    && c.bitsliced.budget_identity_valid
                    && c.native.telemetry_complete
                    && c.bitsliced.telemetry_complete;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!("dt={dt}, cons={cons:.2e}, d_mis={d_mis}"),
                    &mut seed_clean_ok,
                );
                record_g51_common_tails(tmap, dt, cons, 0.0, 0, 0, 0.0, d_mis);
            }

            for (t_idx, item) in ds.g53b_tasks.iter().enumerate() {
                let task = &item.spec;
                let c = &ds.g53b_by_task[t_idx][s_idx];
                let cliff = max_cliff_two(&c.graded.cliff, &c.binary_match_mismatch.cliff);
                let dt = c.graded.tick_diff.max(c.binary_match_mismatch.tick_diff);
                let cons = c
                    .graded
                    .max_abs_conservation_err
                    .max(c.binary_match_mismatch.max_abs_conservation_err);
                let d_mis = u64::from(!c.common_stream_digest_identical);
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && dt == 0
                    && cons.is_finite()
                    && cons <= W1_CONSERVATION_TOL
                    && d_mis == 0
                    && c.graded.budget_identity_valid
                    && c.binary_match_mismatch.budget_identity_valid
                    && c.graded.telemetry_complete
                    && c.binary_match_mismatch.telemetry_complete;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!("dt={dt}, cons={cons:.2e}, d_mis={d_mis}"),
                    &mut seed_clean_ok,
                );
                record_g51_common_tails(tmap, dt, cons, 0.0, 0, 0, 0.0, d_mis);
            }

            for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
                let c = &ds.g54_by_task[t_idx][s_idx];
                let cliff = max_cliff_two(
                    &c.source_a.cliff,
                    &max_cliff_two(
                        &c.arm_a.arm.cliff,
                        &max_cliff_two(&c.arm_b.arm.cliff, &c.arm_c.arm.cliff),
                    ),
                );
                let consol = c
                    .source_a
                    .consolidation_budget_exhausted
                    .max(c.arm_a.consolidation_budget_exhausted)
                    .max(c.arm_b.consolidation_budget_exhausted)
                    .max(c.arm_c.consolidation_budget_exhausted);
                let dt = c
                    .arm_a
                    .arm
                    .tick_diff
                    .max(c.arm_b.arm.tick_diff)
                    .max(c.arm_c.arm.tick_diff);
                let cons = worst_conservation_err(
                    c.arm_a
                        .arm
                        .max_abs_conservation_err
                        .max(c.arm_b.arm.max_abs_conservation_err)
                        .max(c.arm_c.arm.max_abs_conservation_err),
                    std::iter::once(&c.source_a)
                        .chain(&c.arm_b_sources)
                        .map(|source| source.conservation_err),
                );
                let max_ab = c.arm_a.arm.raw_node_evals.max(c.arm_b.arm.raw_node_evals);
                let raw_ratio_c = (c.arm_c.arm.raw_node_evals as f64) / (max_ab.max(1) as f64);
                let excess = c.arm_c.arm.raw_node_evals.saturating_sub(max_ab);
                let w_viol = c.arm_a.dag_violations
                    + c.arm_b.dag_violations
                    + c.arm_c.dag_violations
                    + c.arm_a.register_aliasing_violations
                    + c.arm_b.register_aliasing_violations
                    + c.arm_c.register_aliasing_violations;
                let d_mis = u64::from(!c.common_stream_digest_identical);
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && dt == 0
                    && cons.is_finite()
                    && cons <= W1_CONSERVATION_TOL
                    && c.parity_c_le_max_ab
                    && excess == 0
                    && w_viol == 0
                    && d_mis == 0;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    task.regime.to_gate_regime(),
                    c.seed,
                    ok,
                    &cliff,
                    consol,
                    &format!("dt={dt}, cons={cons:.2e}, excess={excess}, ratio={raw_ratio_c:.3}"),
                    &mut seed_clean_ok,
                );
                record_g51_common_tails(tmap, dt, cons, raw_ratio_c, excess, w_viol, 0.0, d_mis);
            }

            for (t_idx, item) in ds.g55_tasks.iter().enumerate() {
                let task = &item.spec;
                let c = &ds.g55_by_task[t_idx][s_idx];
                let cliff = max_cliff_two(&c.het.arm.cliff, &c.hom.arm.cliff);
                let dt = c.het.arm.tick_diff.max(c.hom.arm.tick_diff);
                let cons = c
                    .het
                    .arm
                    .max_abs_conservation_err
                    .max(c.hom.arm.max_abs_conservation_err);
                let w_viol = c.het.typing_errors
                    + c.hom.typing_errors
                    + c.het.proof_errors
                    + c.hom.proof_errors;
                let d_mis = u64::from(!c.common_stream_digest_identical);
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && dt == 0
                    && cons.is_finite()
                    && cons <= W1_CONSERVATION_TOL
                    && w_viol == 0
                    && d_mis == 0;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!("dt={dt}, cons={cons:.2e}, w_viol={w_viol}"),
                    &mut seed_clean_ok,
                );
                record_g51_common_tails(tmap, dt, cons, 0.0, 0, w_viol, 0.0, d_mis);
            }

            for (t_idx, task) in ds.k8_tasks.iter().enumerate() {
                let c = &ds.k8_by_task[t_idx][s_idx];
                let drift = c.probe_exact_eqz_diff_from_algebraic;
                let ok = c.cliff.sprout_blocked_max_nodes == 0
                    && c.learner_tick_diff == 0
                    && c.learner_conservation_err.is_finite()
                    && c.learner_conservation_err <= W1_CONSERVATION_TOL
                    && c.exact_deterministic
                    && drift.is_finite()
                    && drift == 0.0;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &c.cliff,
                    0,
                    &format!(
                        "dt={}, cons={:.2e}, det={}, drift={drift:.2e}",
                        c.learner_tick_diff, c.learner_conservation_err, c.exact_deterministic
                    ),
                    &mut seed_clean_ok,
                );
                record_g51_common_tails(
                    tmap,
                    c.learner_tick_diff,
                    c.learner_conservation_err,
                    0.0,
                    0,
                    0,
                    drift,
                    0,
                );
            }

            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    for task in &ds.g53a_tasks {
        pooled_overrides
            .entry(task.id.clone())
            .or_default()
            .insert("g51_raw_ratio_c_p95".to_owned(), 0.0);
    }
    for item in &ds.g53b_tasks {
        pooled_overrides
            .entry(item.spec.id.clone())
            .or_default()
            .insert("g51_raw_ratio_c_p95".to_owned(), 0.0);
    }
    for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
        let ratios: Vec<f64> = ds.g54_by_task[t_idx]
            .iter()
            .map(|c| {
                let m = c
                    .arm_a
                    .arm
                    .raw_node_evals
                    .max(c.arm_b.arm.raw_node_evals)
                    .max(1);
                (c.arm_c.arm.raw_node_evals as f64) / (m as f64)
            })
            .collect();
        pooled_overrides.entry(task.id.clone()).or_default().insert(
            "g51_raw_ratio_c_p95".to_owned(),
            sorted_percentile(&ratios, 0.95),
        );
    }
    for item in &ds.g55_tasks {
        pooled_overrides
            .entry(item.spec.id.clone())
            .or_default()
            .insert("g51_raw_ratio_c_p95".to_owned(), 0.0);
    }
    for task in &ds.k8_tasks {
        pooled_overrides
            .entry(task.id.clone())
            .or_default()
            .insert("g51_raw_ratio_c_p95".to_owned(), 0.0);
    }

    let stratified = col.evaluate_stratified(Some(&pooled_overrides), 1.0, 1.0, enforce_pooled_cp);
    let tail_check = |t: &PerTaskGateResult| -> Option<String> {
        let checks = [
            ("sprout_blocked_max_nodes", 0.0, true),
            ("g51_max_tick_diff", 0.0, true),
            ("g51_max_conservation_err", W1_CONSERVATION_TOL, false),
            ("g51_raw_ratio_c_max", 1.0, false),
            ("g51_raw_ratio_c_p95", 1.0, false),
            ("g51_excess_over_max_ab_max", 0.0, true),
            ("g51_max_width_type_violations", 0.0, true),
            ("g51_k8_sensitivity_max_drift", 0.0, true),
            ("g51_stream_digest_mismatches", 0.0, true),
            ("consolidation_budget_exhausted", f64::MAX, false),
        ];
        for (key, bound, eq) in checks {
            let Some(v) = tail_val(t, key) else {
                return Some(format!("missing/non-finite tail {key}"));
            };
            if (eq && v != bound) || (!eq && v > bound) {
                return Some(format!("tail {key}={v} violates bound {bound}"));
            }
        }
        None
    };
    let clean_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.1:Clean",
        &mut col.failures,
        tail_check,
    );
    let noisy_ok = check_stratum_tails(
        stratified.noisy.as_ref(),
        "G5.1:Noisy",
        &mut col.failures,
        tail_check,
    );
    let audit_ok = ds.w1_accounting_audit.status == AuditStatus::Clear;
    if !audit_ok {
        col.failures.push(format!(
            "G5.1: W1AccountingAudit status={:?}",
            ds.w1_accounting_audit.status
        ));
    }

    col.into_report(
        "G5.1",
        "DR #67 G5.1: Hard Accounting, Typing, Compute Parity & k=8 Algebraic Sensitivity (exact_mode=true, P_target=1.0)",
        stratified,
        true,
        clean_ok && noisy_ok && audit_ok,
    )
}

#[allow(clippy::too_many_arguments)]
fn record_g51_common_tails(
    tmap: &mut BTreeMap<String, f64>,
    tick_diff: u64,
    cons_err: f64,
    raw_ratio_c: f64,
    excess: u64,
    width_type_viol: u64,
    k8_drift: f64,
    digest_mis: u64,
) {
    update_max_finite(tmap, "g51_max_tick_diff", tick_diff as f64);
    update_max_finite(tmap, "g51_max_conservation_err", cons_err);
    update_max_finite(tmap, "g51_raw_ratio_c_max", raw_ratio_c);
    update_max_finite(tmap, "g51_excess_over_max_ab_max", excess as f64);
    update_max_finite(
        tmap,
        "g51_max_width_type_violations",
        width_type_viol as f64,
    );
    update_max_finite(tmap, "g51_k8_sensitivity_max_drift", k8_drift);
    update_max_finite(tmap, "g51_stream_digest_mismatches", digest_mis as f64);
}

/// Evaluates `G5.2`: Ring-fragment `TRUNC` soundness & `EQZ`/`EXT` adversarial rejection (`exact_mode = true`).
#[must_use]
pub fn evaluate_g52(
    ds: &M5BatchDataset,
    controls: &M5ControlsSummary,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> M5GateReport {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();
    let total_seeds = banks * seeds_per_bank;

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
                let c = &ds.g54_by_task[t_idx][s_idx];
                let cliff = max_cliff_two(
                    &c.source_a.cliff,
                    &max_cliff_two(
                        &c.arm_a.arm.cliff,
                        &max_cliff_two(&c.arm_b.arm.cliff, &c.arm_c.arm.cliff),
                    ),
                );
                let consol = c
                    .source_a
                    .consolidation_budget_exhausted
                    .max(c.arm_a.consolidation_budget_exhausted)
                    .max(c.arm_b.consolidation_budget_exhausted)
                    .max(c.arm_c.consolidation_budget_exhausted);
                let cert_fail = c.arm_a.cert_failures
                    + c.arm_b.cert_failures
                    + c.arm_c.cert_failures
                    + c.lift_errors;
                let atomic_mm = c.arm_a.atomic_vs_expanded_mismatches
                    + c.arm_b.atomic_vs_expanded_mismatches
                    + c.arm_c.atomic_vs_expanded_mismatches;
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && cert_fail == 0
                    && atomic_mm == 0
                    && c.egraph_resaturation_steps == 0
                    && controls.eqz_ext_rejections_missed == 0;
                let tmap = col.record_case(
                    b,
                    &task.id,
                    GateRegime::Clean,
                    c.seed,
                    ok,
                    &cliff,
                    consol,
                    &format!(
                        "cert_fail={cert_fail}, atomic_mm={atomic_mm}, resat={}, missed={}",
                        c.egraph_resaturation_steps, controls.eqz_ext_rejections_missed
                    ),
                    &mut seed_clean_ok,
                );
                update_max_finite(tmap, "g52_max_cert_failures", cert_fail as f64);
                update_max_finite(tmap, "g52_max_atomic_mismatches", atomic_mm as f64);
                update_max_finite(
                    tmap,
                    "g52_max_resat_steps",
                    c.egraph_resaturation_steps as f64,
                );
                update_max_finite(
                    tmap,
                    "g52_eqz_ext_rejections_missed",
                    controls.eqz_ext_rejections_missed as f64,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
        let verified_sum: u64 = ds.g54_by_task[t_idx]
            .iter()
            .map(|c| c.lift_counters.trunc_lifts_verified)
            .sum();
        pooled_overrides
            .entry(task.id.clone())
            .or_default()
            .insert("g52_lifted_axioms_verified".to_owned(), verified_sum as f64);
    }

    let stratified = col.evaluate_stratified(Some(&pooled_overrides), 1.0, 1.0, enforce_pooled_cp);
    let min_lifted = total_seeds as f64;
    let tail_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.2:Clean",
        &mut col.failures,
        |t| {
            for k in [
                "g52_max_cert_failures",
                "g52_max_atomic_mismatches",
                "g52_max_resat_steps",
                "g52_eqz_ext_rejections_missed",
            ] {
                if tail_val(t, k) != Some(0.0) {
                    return Some(format!("tail {k} != 0"));
                }
            }
            match tail_val(t, "g52_lifted_axioms_verified") {
                Some(v) if v >= min_lifted => None,
                other => Some(format!(
                    "g52_lifted_axioms_verified={other:?} < {min_lifted}"
                )),
            }
        },
    );
    col.into_report(
        "G5.2",
        "DR #67 G5.2: Ring-Fragment TRUNC Soundness & adv_trunc_1..6 / adv_w2_1..4 Rejection (exact_mode=true, P_target=1.0)",
        stratified,
        true,
        tail_ok && controls.all_passed,
    )
}

/// Evaluates `G5.3a`: Native vs Bit-Sliced W1 Factorial (`12` Clean + `12` Noisy primary cells).
#[must_use]
pub fn evaluate_g53a(
    ds: &M5BatchDataset,
    sup_map: &BTreeMap<String, PairedSuperiorityResult>,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> M5GateReport {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ds.g53a_tasks.iter().enumerate() {
                let c = &ds.g53a_by_task[t_idx][s_idx];
                let reg = post_lock_err(c.native.locked, c.native.post_lock_clean_match_rate);
                let tol = if task.regime == GateRegime::Clean {
                    CLEAN_REGRET_TOL
                } else {
                    NOISY_G53A_REGRET_TOL
                };
                let ok =
                    c.native.cliff.sprout_blocked_max_nodes == 0 && c.native.locked && reg <= tol;
                let cliff = max_cliff_two(&c.native.cliff, &c.bitsliced.cliff);
                col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!("locked={}, reg={reg:.4}", c.native.locked),
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    let mut paired_ok = true;
    for (t_idx, task) in ds.g53a_tasks.iter().enumerate() {
        let cases = &ds.g53a_by_task[t_idx];
        let n = cases.len().max(1) as f64;
        let lock_nat = (cases.iter().filter(|c| c.native.locked).count() as f64) / n;
        let lock_bit = (cases.iter().filter(|c| c.bitsliced.locked).count() as f64) / n;
        let regrets: Vec<f64> = cases
            .iter()
            .map(|c| post_lock_err(c.native.locked, c.native.post_lock_clean_match_rate))
            .collect();
        let bitops_ratios: Vec<f64> = cases
            .iter()
            .map(|c| (c.native.bit_ops as f64) / (c.bitsliced.bit_ops.max(1) as f64))
            .collect();
        let d_struct: Vec<f64> = cases
            .iter()
            .map(|c| c.bitsliced.l_struct_bits - c.native.l_struct_bits)
            .collect();
        let d_data: Vec<f64> = cases
            .iter()
            .map(|c| c.bitsliced.l_data_ext_bits - c.native.l_data_ext_bits)
            .collect();
        let t_sup = &sup_map[&format!("G5.3a:t_lock:{}", task.id)];
        let m_sup = &sup_map[&format!("G5.3a:l_total_ext:{}", task.id)];
        if enforce_pooled_cp && (!t_sup.passed || !m_sup.passed) {
            paired_ok = false;
            col.failures.push(format!(
                "G5.3a:{} paired superiority failed (t_lock={}, l_total={})",
                task.id, t_sup.passed, m_sup.passed
            ));
        }

        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert("g53a_lock_rate_native".to_owned(), lock_nat);
        map.insert("g53a_lock_rate_k1_sliced".to_owned(), lock_bit);
        map.insert("g53a_speedup_frames_hl_lcb".to_owned(), t_sup.hl_lcb);
        map.insert("g53a_delta_l_total_ext_hl_lcb".to_owned(), m_sup.hl_lcb);
        map.insert(
            "g53a_regret_vs_oracle_p95".to_owned(),
            sorted_percentile(&regrets, 0.95),
        );
        map.insert(
            "g53a_wins_ties_losses_rate".to_owned(),
            (t_sup.wins as f64) / n,
        );
        map.insert(
            "g53a_bitops_ratio_median".to_owned(),
            sorted_percentile(&bitops_ratios, 0.50),
        );
        map.insert(
            "g53a_delta_l_struct_median".to_owned(),
            sorted_percentile(&d_struct, 0.50),
        );
        map.insert(
            "g53a_delta_l_data_ext_median".to_owned(),
            sorted_percentile(&d_data, 0.50),
        );
        map.insert(
            "g53a_h_ch_bits".to_owned(),
            cases[0].noise_telemetry.h_ch_bits_per_symbol,
        );
        map.insert(
            "g53a_h_react_port_bits".to_owned(),
            cases[0].noise_telemetry.h_react_port_bits,
        );
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        CLEAN_TARGET_RATE,
        NOISY_TARGET_RATE,
        enforce_pooled_cp,
    );
    let check_fn = |regime: GateRegime| {
        move |t: &PerTaskGateResult| -> Option<String> {
            let (lock_min, reg_max) = match regime {
                GateRegime::Clean => (0.95, CLEAN_REGRET_TOL),
                GateRegime::Noisy => (0.90, NOISY_G53A_REGRET_TOL),
            };
            if tail_val(t, "g53a_lock_rate_native").is_none_or(|v| v < lock_min) {
                return Some(format!("g53a_lock_rate_native < {lock_min}"));
            }
            if tail_val(t, "g53a_regret_vs_oracle_p95").is_none_or(|v| v > reg_max) {
                return Some(format!("g53a_regret_vs_oracle_p95 > {reg_max}"));
            }
            if enforce_pooled_cp {
                if tail_val(t, "g53a_speedup_frames_hl_lcb").is_none_or(|v| v <= 0.0) {
                    return Some("g53a_speedup_frames_hl_lcb <= 0.0".to_owned());
                }
                if tail_val(t, "g53a_delta_l_total_ext_hl_lcb").is_none_or(|v| v <= 0.0) {
                    return Some("g53a_delta_l_total_ext_hl_lcb <= 0.0".to_owned());
                }
            }
            for k in [
                "g53a_lock_rate_k1_sliced",
                "g53a_wins_ties_losses_rate",
                "g53a_bitops_ratio_median",
                "g53a_delta_l_struct_median",
                "g53a_delta_l_data_ext_median",
                "g53a_h_ch_bits",
                "g53a_h_react_port_bits",
            ] {
                if tail_val(t, k).is_none() {
                    return Some(format!("missing/non-finite tail {k}"));
                }
            }
            None
        }
    };
    let clean_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.3a:Clean",
        &mut col.failures,
        check_fn(GateRegime::Clean),
    );
    let noisy_ok = check_stratum_tails(
        stratified.noisy.as_ref(),
        "G5.3a:Noisy",
        &mut col.failures,
        check_fn(GateRegime::Noisy),
    );

    col.into_report(
        "G5.3a",
        "DR #67 G5.3a: Native vs Bit-Sliced W1 Factorial (12 Clean, 12 Noisy primary)",
        stratified,
        false,
        clean_ok && noisy_ok && paired_ok,
    )
}

/// Evaluates `G5.3b`: Graded vs Binary Residual ablation (`7` Clean + `7` Noisy primary + `2` char).
#[must_use]
pub fn evaluate_g53b(
    ds: &M5BatchDataset,
    sup_map: &BTreeMap<String, PairedSuperiorityResult>,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> (M5GateReport, Vec<M5CharacterizationRow>) {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();
    let mut char_rows = Vec::new();

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, item) in ds.g53b_tasks.iter().enumerate() {
                if !item.is_primary {
                    continue;
                }
                let task = &item.spec;
                let c = &ds.g53b_by_task[t_idx][s_idx];
                let reg_diff = post_lock_err(c.graded.locked, c.graded.post_lock_clean_match_rate)
                    - post_lock_err(
                        c.binary_match_mismatch.locked,
                        c.binary_match_mismatch.post_lock_clean_match_rate,
                    );
                let tol = if task.regime == GateRegime::Clean {
                    CLEAN_REGRET_TOL
                } else {
                    NOISY_NI_REGRET_TOL
                };
                let ok = c.graded.cliff.sprout_blocked_max_nodes == 0
                    && c.graded.locked
                    && reg_diff <= tol;
                let cliff = max_cliff_two(&c.graded.cliff, &c.binary_match_mismatch.cliff);
                col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!("locked={}, reg_diff={reg_diff:.4}", c.graded.locked),
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    let mut paired_ok = true;
    for (t_idx, item) in ds.g53b_tasks.iter().enumerate() {
        let task = &item.spec;
        let cases = &ds.g53b_by_task[t_idx];
        let n = cases.len().max(1) as f64;
        let lock_gr = (cases.iter().filter(|c| c.graded.locked).count() as f64) / n;
        let lock_bin = (cases
            .iter()
            .filter(|c| c.binary_match_mismatch.locked)
            .count() as f64)
            / n;
        let reg_diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.graded.locked, c.graded.post_lock_clean_match_rate)
                    - post_lock_err(
                        c.binary_match_mismatch.locked,
                        c.binary_match_mismatch.post_lock_clean_match_rate,
                    )
            })
            .collect();
        let d_total: Vec<f64> = cases
            .iter()
            .map(|c| c.binary_match_mismatch.l_total_ext_bits - c.graded.l_total_ext_bits)
            .collect();

        if item.is_primary {
            let t_sup = &sup_map[&format!("G5.3b:t_lock:{}", task.id)];
            if enforce_pooled_cp && !t_sup.passed {
                paired_ok = false;
                col.failures
                    .push(format!("G5.3b:{} paired superiority failed", task.id));
            }
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert("g53b_lock_rate_graded".to_owned(), lock_gr);
            map.insert("g53b_lock_rate_binary_res".to_owned(), lock_bin);
            map.insert("g53b_speedup_frames_hl_lcb".to_owned(), t_sup.hl_lcb);
            map.insert(
                "g53b_regret_diff_p95".to_owned(),
                sorted_percentile(&reg_diffs, 0.95),
            );
            map.insert("g53b_paired_p_value".to_owned(), t_sup.sign_test_p_value);
            map.insert(
                "g53b_wins_ties_losses_rate".to_owned(),
                (t_sup.wins as f64) / n,
            );
            map.insert(
                "g53b_delta_l_total_ext_median".to_owned(),
                sorted_percentile(&d_total, 0.50),
            );
        } else {
            let t_pairs: Vec<(Option<usize>, Option<usize>)> = cases
                .iter()
                .map(|c| {
                    (
                        c.graded.t_lock.map(|v| v as usize),
                        c.binary_match_mismatch.t_lock.map(|v| v as usize),
                    )
                })
                .collect();
            let t_sup = PairedEffectTest::evaluate_t_lock(
                &PairedSuperioritySpec {
                    hypothesis_id: format!("G5.3b:char:{}", task.id),
                    regime: task.regime,
                    delta_0: 0.0,
                    alpha_fwer: ALPHA_FWER,
                },
                &t_pairs,
                task.horizon as usize,
            );
            let mut tmap = BTreeMap::new();
            tmap.insert("g53b_lock_rate_graded".to_owned(), lock_gr);
            tmap.insert("g53b_lock_rate_binary_res".to_owned(), lock_bin);
            tmap.insert("g53b_speedup_frames_hl_lcb".to_owned(), t_sup.hl_lcb);
            tmap.insert(
                "g53b_regret_diff_p95".to_owned(),
                sorted_percentile(&reg_diffs, 0.95),
            );
            tmap.insert("g53b_paired_p_value".to_owned(), t_sup.sign_test_p_value);
            tmap.insert(
                "g53b_wins_ties_losses_rate".to_owned(),
                (t_sup.wins as f64) / n,
            );
            tmap.insert(
                "g53b_delta_l_total_ext_median".to_owned(),
                sorted_percentile(&d_total, 0.50),
            );
            let finite_ok = tmap.values().all(|v| v.is_finite());
            char_rows.push(M5CharacterizationRow {
                task_id: task.id.clone(),
                gate: "G5.3b".to_owned(),
                regime: task.regime,
                seeds: cases.len(),
                passed: finite_ok,
                failures: if finite_ok {
                    Vec::new()
                } else {
                    vec!["non-finite G5.3b char tail metric".to_owned()]
                },
                tail_metrics: tmap,
                paired_superiority: Some(t_sup),
                paired_non_inferiority: None,
            });
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        CLEAN_TARGET_RATE,
        NOISY_TARGET_RATE,
        enforce_pooled_cp,
    );
    let check_fn = |regime: GateRegime| {
        move |t: &PerTaskGateResult| -> Option<String> {
            let (lock_min, reg_max) = match regime {
                GateRegime::Clean => (0.95, CLEAN_REGRET_TOL),
                GateRegime::Noisy => (0.90, NOISY_NI_REGRET_TOL),
            };
            if tail_val(t, "g53b_lock_rate_graded").is_none_or(|v| v < lock_min) {
                return Some(format!("g53b_lock_rate_graded < {lock_min}"));
            }
            if tail_val(t, "g53b_regret_diff_p95").is_none_or(|v| v > reg_max) {
                return Some(format!("g53b_regret_diff_p95 > {reg_max}"));
            }
            if enforce_pooled_cp
                && tail_val(t, "g53b_speedup_frames_hl_lcb").is_none_or(|v| v <= 0.0)
            {
                return Some("g53b_speedup_frames_hl_lcb <= 0.0".to_owned());
            }
            for k in [
                "g53b_lock_rate_binary_res",
                "g53b_paired_p_value",
                "g53b_wins_ties_losses_rate",
                "g53b_delta_l_total_ext_median",
            ] {
                if tail_val(t, k).is_none() {
                    return Some(format!("missing/non-finite tail {k}"));
                }
            }
            None
        }
    };
    let clean_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.3b:Clean",
        &mut col.failures,
        check_fn(GateRegime::Clean),
    );
    let noisy_ok = check_stratum_tails(
        stratified.noisy.as_ref(),
        "G5.3b:Noisy",
        &mut col.failures,
        check_fn(GateRegime::Noisy),
    );
    let char_ok = char_rows.iter().all(|r| r.passed);
    let report = col.into_report(
        "G5.3b",
        "DR #67 G5.3b: Same-Width Graded vs Binary Residual (7 Clean, 7 Noisy primary; 2 char)",
        stratified,
        false,
        clean_ok && noisy_ok && paired_ok && char_ok,
    );
    (report, char_rows)
}

/// Evaluates `G5.4`: Cross-width ring-fragment `TRUNC` transfer (`2` Clean primary cells).
#[must_use]
pub fn evaluate_g54(
    ds: &M5BatchDataset,
    sup_map: &BTreeMap<String, PairedSuperiorityResult>,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> M5GateReport {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();
    let n_s = banks * seeds_per_bank;

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
                let c = &ds.g54_by_task[t_idx][s_idx];
                let horizon = task.target.horizon;
                let tc = c.arm_c.arm.t_lock;
                let ta = c.arm_a.arm.t_lock.unwrap_or(horizon);
                let tb = c.arm_b.arm.t_lock.unwrap_or(horizon);
                let strict_beat = tc.is_some_and(|v| v < ta && v < tb);
                let reg_ca =
                    post_lock_err(c.arm_c.arm.locked, c.arm_c.arm.post_lock_clean_match_rate)
                        - post_lock_err(c.arm_a.arm.locked, c.arm_a.arm.post_lock_clean_match_rate);
                let cliff = max_cliff_two(
                    &c.source_a.cliff,
                    &max_cliff_two(
                        &c.arm_a.arm.cliff,
                        &max_cliff_two(&c.arm_b.arm.cliff, &c.arm_c.arm.cliff),
                    ),
                );
                let consol = c
                    .source_a
                    .consolidation_budget_exhausted
                    .max(c.arm_a.consolidation_budget_exhausted)
                    .max(c.arm_b.consolidation_budget_exhausted)
                    .max(c.arm_c.consolidation_budget_exhausted);
                let ok = cliff.sprout_blocked_max_nodes == 0
                    && strict_beat
                    && c.arm_b.unrelated_entries_retired
                    && c.source_a.promotions_committed >= 1
                    && c.lift_counters.trunc_lifts_verified >= 1
                    && reg_ca <= CLEAN_REGRET_TOL;
                col.record_case(
                    b,
                    &task.id,
                    GateRegime::Clean,
                    c.seed,
                    ok,
                    &cliff,
                    consol,
                    &format!(
                        "beat={strict_beat}, ret_b={}, prom={}, lifts={}, reg_ca={reg_ca:.4}",
                        c.arm_b.unrelated_entries_retired,
                        c.source_a.promotions_committed,
                        c.lift_counters.trunc_lifts_verified
                    ),
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    let mut paired_ok = true;
    for (t_idx, task) in ds.g54_tasks.iter().enumerate() {
        let cases = &ds.g54_by_task[t_idx];
        let src_prom = cases
            .iter()
            .filter(|c| c.source_a.promotions_committed >= 1)
            .count();
        let lifted_calls = cases
            .iter()
            .filter(|c| {
                c.lift_counters.trunc_lifts_verified >= 1
                    && c.lift_errors == 0
                    && c.arm_c.initial_palette_size >= 1
                    && c.arm_c.arm.locked
            })
            .count();
        let retired_b = cases
            .iter()
            .filter(|c| c.arm_b.unrelated_entries_retired)
            .count();
        let beat_ab = cases
            .iter()
            .filter(|c| {
                let h = task.target.horizon;
                c.arm_c.arm.t_lock.is_some_and(|v| {
                    v < c.arm_a.arm.t_lock.unwrap_or(h) && v < c.arm_b.arm.t_lock.unwrap_or(h)
                })
            })
            .count();
        let reg_ca: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.arm_c.arm.locked, c.arm_c.arm.post_lock_clean_match_rate)
                    - post_lock_err(c.arm_a.arm.locked, c.arm_a.arm.post_lock_clean_match_rate)
            })
            .collect();
        let ca_sup = &sup_map[&format!("G5.4:t_lock_ca:{}", task.id)];
        let bc_sup = &sup_map[&format!("G5.4:t_lock_bc:{}", task.id)];
        if enforce_pooled_cp && (!ca_sup.passed || !bc_sup.passed) {
            paired_ok = false;
            col.failures.push(format!(
                "G5.4:{} clustered superiority failed (ca={}, bc={})",
                task.id, ca_sup.passed, bc_sup.passed
            ));
        }

        let map = pooled_overrides.entry(task.id.clone()).or_default();
        map.insert(
            "g54_source_ring_promoted_episodes".to_owned(),
            src_prom as f64,
        );
        map.insert(
            "g54_trunc_lifted_calls_episodes".to_owned(),
            lifted_calls as f64,
        );
        map.insert("g54_beat_ab_clusters".to_owned(), beat_ab as f64);
        map.insert("g54_speedup_ac_hl_lcb".to_owned(), ca_sup.hl_lcb);
        map.insert("g54_speedup_bc_hl_lcb".to_owned(), bc_sup.hl_lcb);
        map.insert(
            "g54_regret_ca_p95".to_owned(),
            sorted_percentile(&reg_ca, 0.95),
        );
        map.insert(
            "g54_unrelated_retired_episodes".to_owned(),
            retired_b as f64,
        );
    }

    // Rule 5 / L1-A ruling: enforce completeness + zero max-node stops; status stays serialized for attribution.
    let audit = &ds.source_accounting_audit;
    let audit_ok = audit.coverage_complete
        && audit.telemetry_complete
        && !audit.stop
        && audit.source_totals.sprout_blocked_max_nodes == 0
        && audit
            .target_totals
            .is_some_and(|t| t.sprout_blocked_max_nodes == 0)
        && audit.require_complete_for_diagnostics().is_ok();
    if !audit_ok {
        col.failures.push(format!(
            "G5.4: SourceAccountingAudit incomplete (cov={}, tel={}, stop={})",
            audit.coverage_complete, audit.telemetry_complete, audit.stop
        ));
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        CLEAN_TARGET_RATE,
        NOISY_TARGET_RATE,
        enforce_pooled_cp,
    );
    let min_95 = 0.95 * (n_s as f64);
    let tail_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.4:Clean",
        &mut col.failures,
        |t| {
            if tail_val(t, "g54_source_ring_promoted_episodes").is_none_or(|v| v < min_95) {
                return Some(format!("g54_source_ring_promoted_episodes < {min_95}"));
            }
            if tail_val(t, "g54_trunc_lifted_calls_episodes").is_none_or(|v| v < min_95) {
                return Some(format!("g54_trunc_lifted_calls_episodes < {min_95}"));
            }
            if tail_val(t, "g54_unrelated_retired_episodes")
                .is_none_or(|v| (v - (n_s as f64)).abs() > 0.5)
            {
                return Some(format!("g54_unrelated_retired_episodes != {n_s}"));
            }
            if tail_val(t, "g54_regret_ca_p95").is_none_or(|v| v > CLEAN_REGRET_TOL) {
                return Some("g54_regret_ca_p95 > 1e-9".to_owned());
            }
            if enforce_pooled_cp {
                if n_s == 100 && tail_val(t, "g54_beat_ab_clusters").is_none_or(|v| v < 68.0) {
                    return Some("g54_beat_ab_clusters < 68".to_owned());
                }
                if tail_val(t, "g54_speedup_ac_hl_lcb").is_none_or(|v| v <= 0.0) {
                    return Some("g54_speedup_ac_hl_lcb <= 0.0".to_owned());
                }
                if tail_val(t, "g54_speedup_bc_hl_lcb").is_none_or(|v| v <= 0.0) {
                    return Some("g54_speedup_bc_hl_lcb <= 0.0".to_owned());
                }
            }
            if tail_val(t, "g54_beat_ab_clusters").is_none() {
                return Some("missing g54_beat_ab_clusters".to_owned());
            }
            None
        },
    );

    col.into_report(
        "G5.4",
        "DR #67 G5.4: Cross-Width Ring-Fragment TRUNC Transfer (RhythmRecombination k4->k1, k8->k1 Clean)",
        stratified,
        false,
        tail_ok && paired_ok && audit_ok,
    )
}

/// Evaluates `G5.5`: W2 Heterogeneous Widths (`3` Clean + `1` Noisy primary; `7` characterization).
#[must_use]
pub fn evaluate_g55(
    ds: &M5BatchDataset,
    sup_map: &BTreeMap<String, PairedSuperiorityResult>,
    banks: usize,
    seeds_per_bank: usize,
    enforce_pooled_cp: bool,
) -> (M5GateReport, Vec<M5CharacterizationRow>) {
    let mut col = GateBankCollector::new(banks);
    let mut pooled_overrides = BankTailMetricMap::new();
    let mut char_rows = Vec::new();

    for b in 0..banks {
        let mut clean_succ = 0usize;
        for s_off in 0..seeds_per_bank {
            let s_idx = b * seeds_per_bank + s_off;
            let mut seed_clean_ok = true;
            for (t_idx, item) in ds.g55_tasks.iter().enumerate() {
                if !item.is_primary {
                    continue;
                }
                let task = &item.spec;
                let c = &ds.g55_by_task[t_idx][s_idx];
                let reg_diff =
                    post_lock_err(c.het.arm.locked, c.het.arm.post_lock_clean_match_rate)
                        - post_lock_err(c.hom.arm.locked, c.hom.arm.post_lock_clean_match_rate);
                let reg_tol = if task.regime == GateRegime::Clean {
                    CLEAN_REGRET_TOL
                } else {
                    NOISY_G55_MAX_REGRET_TOL
                };
                let ok = c.het.arm.cliff.sprout_blocked_max_nodes == 0
                    && c.het.typing_errors == 0
                    && c.het.proof_errors == 0
                    && c.het.width_tag_and_conv_bits <= W2_WIDTH_TAG_MAX_BITS
                    && (c.het.trunc_ext_nodes as f64) <= W2_TRUNC_EXT_NODES_MAX
                    && c.delta_l_total_ext_bits < 0.0
                    && reg_diff <= reg_tol;
                let cliff = max_cliff_two(&c.het.arm.cliff, &c.hom.arm.cliff);
                col.record_case(
                    b,
                    &task.id,
                    task.regime,
                    c.seed,
                    ok,
                    &cliff,
                    0,
                    &format!(
                        "dL_tot={:.2}, reg_diff={reg_diff:.4}, wtag={:.1}, conv={}",
                        c.delta_l_total_ext_bits,
                        c.het.width_tag_and_conv_bits,
                        c.het.trunc_ext_nodes
                    ),
                    &mut seed_clean_ok,
                );
            }
            if seed_clean_ok {
                clean_succ += 1;
            }
        }
        col.finish_clean_bank(clean_succ, seeds_per_bank);
    }

    let mut paired_ok = true;
    for (t_idx, item) in ds.g55_tasks.iter().enumerate() {
        let task = &item.spec;
        let cases = &ds.g55_by_task[t_idx];
        let reg_diffs: Vec<f64> = cases
            .iter()
            .map(|c| {
                post_lock_err(c.het.arm.locked, c.het.arm.post_lock_clean_match_rate)
                    - post_lock_err(c.hom.arm.locked, c.hom.arm.post_lock_clean_match_rate)
            })
            .collect();
        let wtags_max = cases
            .iter()
            .map(|c| c.het.width_tag_and_conv_bits)
            .fold(0.0f64, f64::max);
        let nodes_max = cases
            .iter()
            .map(|c| c.het.trunc_ext_nodes as f64)
            .fold(0.0f64, f64::max);
        let d_struct: Vec<f64> = cases.iter().map(|c| c.delta_l_struct_bits).collect();
        let d_data: Vec<f64> = cases.iter().map(|c| c.delta_l_data_ext_bits).collect();

        if item.is_primary {
            let m_sup = &sup_map[&format!("G5.5:l_total_ext:{}", task.id)];
            if enforce_pooled_cp && !m_sup.passed {
                paired_ok = false;
                col.failures
                    .push(format!("G5.5:{} paired MDL superiority failed", task.id));
            }
            let map = pooled_overrides.entry(task.id.clone()).or_default();
            map.insert("g55_delta_l_total_ext_hl_lcb".to_owned(), m_sup.hl_lcb);
            map.insert(
                "g55_kt_regret_het_vs_hom_p95".to_owned(),
                sorted_percentile(&reg_diffs, 0.95),
            );
            map.insert(
                "g55_kt_regret_het_vs_hom_max".to_owned(),
                sorted_percentile(&reg_diffs, 1.0),
            );
            map.insert("g55_width_tag_and_conv_bits_max".to_owned(), wtags_max);
            map.insert("g55_trunc_ext_nodes_max".to_owned(), nodes_max);
            map.insert(
                "g55_delta_l_struct_het_vs_hom_median".to_owned(),
                sorted_percentile(&d_struct, 0.50),
            );
            map.insert(
                "g55_delta_l_data_ext_het_vs_hom_median".to_owned(),
                sorted_percentile(&d_data, 0.50),
            );
        } else {
            let mdl_deltas: Vec<f64> = cases.iter().map(|c| -c.delta_l_total_ext_bits).collect();
            let m_sup = PairedEffectTest::evaluate_continuous(
                &PairedSuperioritySpec {
                    hypothesis_id: format!("G5.5:char:{}", task.id),
                    regime: task.regime,
                    delta_0: 0.0,
                    alpha_fwer: ALPHA_FWER,
                },
                &mdl_deltas,
            );
            let clean_post_lock_err = cases
                .iter()
                .map(|c| post_lock_err(c.het.arm.locked, c.het.arm.post_lock_clean_match_rate))
                .fold(0.0f64, f64::max);
            let mut tmap = BTreeMap::new();
            tmap.insert("g55_delta_l_total_ext_hl_lcb".to_owned(), m_sup.hl_lcb);
            tmap.insert(
                "g55_kt_regret_het_vs_hom_p95".to_owned(),
                sorted_percentile(&reg_diffs, 0.95),
            );
            tmap.insert(
                "g55_kt_regret_het_vs_hom_max".to_owned(),
                sorted_percentile(&reg_diffs, 1.0),
            );
            tmap.insert("g55_width_tag_and_conv_bits_max".to_owned(), wtags_max);
            tmap.insert("g55_trunc_ext_nodes_max".to_owned(), nodes_max);
            tmap.insert(
                "g55_delta_l_struct_het_vs_hom_median".to_owned(),
                sorted_percentile(&d_struct, 0.50),
            );
            tmap.insert(
                "g55_delta_l_data_ext_het_vs_hom_median".to_owned(),
                sorted_percentile(&d_data, 0.50),
            );
            tmap.insert(
                "g55_het_post_lock_kt_err_max".to_owned(),
                clean_post_lock_err,
            );

            let mut row_fails = Vec::new();
            if !tmap.values().all(|v| v.is_finite()) {
                row_fails.push("non-finite G5.5 char tail metric".to_owned());
            }
            if wtags_max > W2_WIDTH_TAG_MAX_BITS {
                row_fails.push(format!(
                    "width_tag_and_conv_bits_max {wtags_max} > {W2_WIDTH_TAG_MAX_BITS}"
                ));
            }
            if nodes_max > W2_TRUNC_EXT_NODES_MAX {
                row_fails.push(format!(
                    "trunc_ext_nodes_max {nodes_max} > {W2_TRUNC_EXT_NODES_MAX}"
                ));
            }
            if task.regime == GateRegime::Clean && clean_post_lock_err > CLEAN_REGRET_TOL {
                row_fails.push(format!(
                    "Clean post-lock KT error {clean_post_lock_err} > {CLEAN_REGRET_TOL}"
                ));
            }
            char_rows.push(M5CharacterizationRow {
                task_id: task.id.clone(),
                gate: "G5.5".to_owned(),
                regime: task.regime,
                seeds: cases.len(),
                passed: row_fails.is_empty(),
                failures: row_fails,
                tail_metrics: tmap,
                paired_superiority: Some(m_sup),
                paired_non_inferiority: None,
            });
        }
    }

    let stratified = col.evaluate_stratified(
        Some(&pooled_overrides),
        CLEAN_TARGET_RATE,
        NOISY_TARGET_RATE,
        enforce_pooled_cp,
    );
    let check_fn = |regime: GateRegime| {
        move |t: &PerTaskGateResult| -> Option<String> {
            let (p95_max, max_max) = match regime {
                GateRegime::Clean => (CLEAN_REGRET_TOL, CLEAN_REGRET_TOL),
                GateRegime::Noisy => (NOISY_NI_REGRET_TOL, NOISY_G55_MAX_REGRET_TOL),
            };
            if enforce_pooled_cp
                && tail_val(t, "g55_delta_l_total_ext_hl_lcb").is_none_or(|v| v <= 0.0)
            {
                return Some("g55_delta_l_total_ext_hl_lcb <= 0.0".to_owned());
            }
            if tail_val(t, "g55_kt_regret_het_vs_hom_p95").is_none_or(|v| v > p95_max) {
                return Some(format!("g55_kt_regret_het_vs_hom_p95 > {p95_max}"));
            }
            if tail_val(t, "g55_kt_regret_het_vs_hom_max").is_none_or(|v| v > max_max) {
                return Some(format!("g55_kt_regret_het_vs_hom_max > {max_max}"));
            }
            if tail_val(t, "g55_width_tag_and_conv_bits_max")
                .is_none_or(|v| v > W2_WIDTH_TAG_MAX_BITS)
            {
                return Some("g55_width_tag_and_conv_bits_max > 512.0".to_owned());
            }
            if tail_val(t, "g55_trunc_ext_nodes_max").is_none_or(|v| v > W2_TRUNC_EXT_NODES_MAX) {
                return Some("g55_trunc_ext_nodes_max > 16.0".to_owned());
            }
            for k in [
                "g55_delta_l_struct_het_vs_hom_median",
                "g55_delta_l_data_ext_het_vs_hom_median",
            ] {
                if tail_val(t, k).is_none() {
                    return Some(format!("missing/non-finite tail {k}"));
                }
            }
            None
        }
    };
    let clean_ok = check_stratum_tails(
        stratified.clean.as_ref(),
        "G5.5:Clean",
        &mut col.failures,
        check_fn(GateRegime::Clean),
    );
    let noisy_ok = check_stratum_tails(
        stratified.noisy.as_ref(),
        "G5.5:Noisy",
        &mut col.failures,
        check_fn(GateRegime::Noisy),
    );
    let char_ok = char_rows.iter().all(|r| r.passed);
    let report = col.into_report(
        "G5.5",
        "DR #67 G5.5: W2 Heterogeneous vs Homogeneous k_hi-only (3 Clean, 1 Noisy primary; 7 char)",
        stratified,
        false,
        clean_ok && noisy_ok && paired_ok && char_ok,
    );
    (report, char_rows)
}
