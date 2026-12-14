//! Shared cross-width paired episode runner for Milestone M5 Phase W1 (`docs/milestone_5_plan.md` §3).
//!
//! Enforces the Cross-Width Comparison Contract:
//! - Grounded reconstructed-word lock ($t_{\text{lock}}: \text{Option}\langle u64 \rangle$) with
//!   identical lock window $W_{\text{lock}} = 64$ and right-censored conservative ties;
//! - Strict separation of sample efficiency (`t_lock`, lock rate, `l_data_ext_bits`) from
//!   computational efficiency (`substrate_ticks`, `raw_node_evals`, `bit_ops`);
//! - Comparable external MDL (`l_struct_bits`, `l_data_ext_bits`, `l_total_ext_bits`) scored on
//!   identical observed word streams alongside internal epistemic conservation ($\le 10^{-11}$);
//! - Equal-compute baselines (`RandomSearch`, `CGP`, `CrossChannelCtw`, `ReedsSloane`, `Rnn`);
//! - `k = 8` exact algebraic vs sampled (`8`) sensitivity conservation, variance & runtime audit.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::baselines::{
    CgpBaseline, CrossChannelCtwBaseline, PredictorBaseline, RandomSearchBaseline,
    ReedsSloaneBaseline, RnnBaseline, TickBudget,
};
use crate::config::CliffCountersSummary;
use crate::env::{
    CoupledWordStream, W1NoiseTelemetry, W1Yardstick, build_coupled_w1_stream,
    compute_w1_yardstick, repack_word_frame,
};
use crate::harness::study::m4c_unbounded_tick_budget;
use crate::harness::transfer_runner::AuditStatus;
pub use crate::harness::width_tasks::{CoupledW2Stream, build_coupled_w2_stream};
use crate::harness::width_tasks::{DEFAULT_W1_LOCK_WINDOW, W2TaskSpec, WidthTaskSpec};
use crate::metrics::{
    ComparableExternalMdlBreakdown, ExternalStreamMdlScorer, circuit_code_bits_with_tax,
    elias_gamma_bits, facts_code_bits, palette_circuit_code_bits_with_tax,
};
use crate::rng::SeedBank;
use crate::structural::growth::{DiagnosticLaw, GrowthConfig, ResidualFeedbackMode};
use crate::structural::sensitivity::{
    ComparatorTarget, SensitivityEvaluationMode, counterfactual_sensitivity_with_mode_audited,
};
use crate::structural::sleep::verify_epistemic_mdl_conservation;
use crate::structural::{ArkheLearner, EconomyConfig};
use crate::substrate::{
    Circuit, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Canonical conservation tolerance (`§4.1 G5.1`).
pub const W1_CONSERVATION_TOL: f64 = 1e-11;

/// Paired comparison outcome between Arm A and Arm B (lower `t_lock` / metric wins).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairedOutcomeKind {
    /// Arm A strictly outperformed Arm B (including locked vs never-locked).
    AWins,
    /// Arm B strictly outperformed Arm A (including never-locked vs locked).
    BWins,
    /// Both arms locked at identical value (or metric tie within tolerance).
    Tie,
    /// Both arms never locked: conservative tie per §3.2 / §4.2.
    ConservativeBothNeverLocked,
}

/// Aggregated paired win / tie / loss tally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedWinTieLoss {
    pub a_wins: usize,
    pub b_wins: usize,
    pub ties: usize,
    pub both_never_locked: usize,
    pub total: usize,
}

impl PairedWinTieLoss {
    /// Records one paired outcome.
    pub fn record(&mut self, outcome: PairedOutcomeKind) {
        self.total += 1;
        match outcome {
            PairedOutcomeKind::AWins => self.a_wins += 1,
            PairedOutcomeKind::BWins => self.b_wins += 1,
            PairedOutcomeKind::Tie => self.ties += 1,
            PairedOutcomeKind::ConservativeBothNeverLocked => {
                self.ties += 1;
                self.both_never_locked += 1;
            }
        }
    }
}

/// Compares right-censored lock times (`Option<u64>`): locked beats never-locked;
/// dual never-locks return [`PairedOutcomeKind::ConservativeBothNeverLocked`].
#[must_use]
pub fn compare_paired_locks(a: Option<u64>, b: Option<u64>) -> PairedOutcomeKind {
    match (a, b) {
        (Some(ta), Some(tb)) => {
            if ta < tb {
                PairedOutcomeKind::AWins
            } else if tb < ta {
                PairedOutcomeKind::BWins
            } else {
                PairedOutcomeKind::Tie
            }
        }
        (Some(_), None) => PairedOutcomeKind::AWins,
        (None, Some(_)) => PairedOutcomeKind::BWins,
        (None, None) => PairedOutcomeKind::ConservativeBothNeverLocked,
    }
}

/// Compares scalar costs where smaller is better (`l_total_ext_bits`, `bit_ops`).
#[must_use]
pub fn compare_paired_lower_better(a: f64, b: f64, tol: f64) -> PairedOutcomeKind {
    if a + tol < b {
        PairedOutcomeKind::AWins
    } else if b + tol < a {
        PairedOutcomeKind::BWins
    } else {
        PairedOutcomeKind::Tie
    }
}

/// Full per-arm W1 episode telemetry separating sample, compute, MDL, and accounting metrics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmW1Metrics {
    pub arm_label: String,
    pub width_bits: u8,
    pub channels: u16,
    pub t_lock: Option<u64>,
    pub locked: bool,
    pub post_lock_clean_match_rate: f64,
    pub overall_clean_match_rate: f64,
    pub l_struct_bits: f64,
    pub l_data_ext_bits: f64,
    pub l_total_ext_bits: f64,
    pub substrate_ticks: u64,
    pub raw_node_evals: u64,
    pub bit_ops: u128,
    pub substrate_ticks_to_lock: Option<u64>,
    pub raw_node_evals_to_lock: Option<u64>,
    pub bit_ops_to_lock: Option<u128>,
    pub max_abs_conservation_err: f64,
    pub tick_diff: u64,
    pub final_node_count: usize,
    pub cliff: CliffCountersSummary,
    pub budget_identity_valid: bool,
    pub telemetry_complete: bool,
    pub audit_status: AuditStatus,
}

/// Equal-compute baseline metrics evaluated on the identical word stream (`G5.3a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BaselineW1Metrics {
    pub name: String,
    pub t_lock: Option<u64>,
    pub locked: bool,
    pub overall_clean_match_rate: f64,
    pub l_struct_bits: f64,
    pub l_data_ext_bits: f64,
    pub l_total_ext_bits: f64,
    pub budget_consumed: u64,
}

/// `SourceAccountingAudit`-compatible accounting verification summary over W1 arm outcomes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1AccountingAudit {
    pub cases_total: usize,
    pub cases_telemetry_complete: usize,
    pub cases_conservation_ok: usize,
    pub cases_tick_parity_ok: usize,
    pub cases_digest_identical: usize,
    pub cases_excluded: usize,
    pub max_conservation_err: f64,
    pub max_tick_diff: u64,
    pub cliff_totals: CliffCountersSummary,
    pub status: AuditStatus,
    pub stop: bool,
}

/// `(a)` Before/after diagnostic-law comparison outcome on identical streams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BeforeAfterCaseResult {
    pub task_id: String,
    pub family: String,
    pub is_stateful: bool,
    pub width_bits: u8,
    pub q_per_bit: f64,
    pub seed: u64,
    pub common_stream_digest_identical: bool,
    pub noise_telemetry: W1NoiseTelemetry,
    pub legacy: ArmW1Metrics,
    pub prequential: ArmW1Metrics,
}

/// `(b)` Principal W1 native vs bit-sliced $k=1$ factorial case outcome (`G5.3a`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1FactorialCaseResult {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub noise_label: String,
    pub seed: u64,
    pub common_stream_digest_identical: bool,
    pub noise_telemetry: W1NoiseTelemetry,
    pub yardstick: W1Yardstick,
    pub native: ArmW1Metrics,
    pub bitsliced: ArmW1Metrics,
    pub baselines: Vec<BaselineW1Metrics>,
}

/// `(c)` Same-width `G5.3b` graded vs binary match/mismatch residual ablation outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct G53bAblationCaseResult {
    pub task_id: String,
    pub family: String,
    pub width_bits: u8,
    pub noise_label: String,
    pub seed: u64,
    pub common_stream_digest_identical: bool,
    pub noise_telemetry: W1NoiseTelemetry,
    pub graded: ArmW1Metrics,
    pub binary_match_mismatch: ArmW1Metrics,
}

/// `(d)` $k = 8$ exact algebraic vs sampled (`8`) sensitivity & runtime audit outcome (`UMQ-4`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct K8SensitivityAuditResult {
    pub task_id: String,
    pub seed: u64,
    pub learner_t_lock: Option<u64>,
    pub learner_conservation_err: f64,
    pub learner_tick_diff: u64,
    pub exact_node_evals: u64,
    pub sampled_node_evals: u64,
    pub exact_runtime_us: u64,
    pub sampled_runtime_us: u64,
    pub exact_deterministic: bool,
    pub sampled_deterministic: bool,
    pub max_abs_sensitivity_diff: f64,
    pub mean_abs_sensitivity_diff: f64,
    pub max_abs_comparator_eqz_diff: f64,
    pub probe_exact_eqz_diff_from_algebraic: f64,
    pub probe_sampled_eqz_diff_from_algebraic: f64,
    pub cliff: CliffCountersSummary,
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

fn all_target_ports_driven(
    circuit: &Circuit,
    target_ports: &[u16],
    word_width: Width,
    is_bitsliced: bool,
) -> bool {
    if !is_bitsliced {
        return target_ports.iter().all(|&tp| {
            circuit
                .edges()
                .iter()
                .any(|e| e.dst == SignalSink::BoundaryOut(tp))
        });
    }
    let k = u16::from(word_width.bits());
    target_ports.iter().all(|&tp| {
        (0..k).all(|b| {
            let bit_port = tp * k + b;
            circuit
                .edges()
                .iter()
                .any(|e| e.dst == SignalSink::BoundaryOut(bit_port))
        })
    })
}

fn learner_struct_code_bits(learner: &ArkheLearner, split_code_tax: bool) -> f64 {
    let base = if let Some(pc) = learner.editable().active_palette()
        && let Ok((l_pal, l_circ)) = palette_circuit_code_bits_with_tax(pc, split_code_tax)
    {
        l_pal + l_circ
    } else {
        circuit_code_bits_with_tax(learner.editable().circuit(), 0, split_code_tax)
    };
    let width_tag = elias_gamma_bits(usize::from(learner.editable().circuit().width().bits()));
    base + width_tag
}

fn audit_w2_typing_and_proof_errors(learner: &ArkheLearner, expected_out: &[Width]) -> (u64, u64) {
    let c = learner.editable().circuit();
    let mut typing_errors = u64::from(c.compile().is_err() || c.output_widths() != expected_out);
    for comp in learner.editable().economy().comparators() {
        let tw = c.output_width(comp.target_port);
        if c.node_input_width(comp.sub_node) != tw
            || c.node_output_width(comp.sub_node) != tw
            || c.node_input_width(comp.eqz_node) != tw
            || c.node_output_width(comp.eqz_node) != tw
        {
            typing_errors += 1;
        }
    }
    let proof_errors = u64::from(learner.editable().active_palette().is_some_and(|pc| {
        crate::structural::proof_checker::verify_palette_circuit_disjoint_call_registers(pc)
            .is_err()
    }));
    (typing_errors, proof_errors)
}

#[allow(clippy::too_many_arguments)]
fn run_learner_episode(
    arm_label: &str,
    mut learner: ArkheLearner,
    learner_width_bits: u8,
    learner_channels: u16,
    canonical_widths: &[Width],
    word_width: Width,
    word_channels: u16,
    is_bitsliced: bool,
    target_ports: &[u16],
    clean_words: &[Vec<u64>],
    observed_words: &[Vec<u64>],
    obs_input_frames: &[Vec<u64>],
    split_code_tax: bool,
    score_external_mdl: bool,
) -> (
    ArmW1Metrics,
    Option<ComparableExternalMdlBreakdown>,
    u64,
    u64,
) {
    learner.enable_epistemic_audit();
    let horizon = clean_words.len() as u64;
    let mut budget = m4c_unbounded_tick_budget();
    let mut ext_scorer =
        score_external_mdl.then(|| ExternalStreamMdlScorer::new(canonical_widths.to_vec()));
    let (mut clean_streak, mut t_lock) = (0usize, None);
    let (mut substrate_ticks_to_lock, mut raw_node_evals_to_lock, mut bit_ops_to_lock) =
        (None, None, None);
    let (
        mut total_clean_matches,
        mut post_lock_clean_matches,
        mut post_lock_ticks,
        mut target_obs_mismatches,
    ) = (0u64, 0u64, 0u64, 0u64);
    let k_u128 = u128::from(learner_width_bits);

    for (idx, ((clean_w, obs_w), obs_in)) in clean_words
        .iter()
        .zip(observed_words.iter())
        .zip(obs_input_frames.iter())
        .enumerate()
    {
        let tick = (idx as u64) + 1;
        let raw_pred = learner.predict(&mut budget);
        let _ = learner.observe(obs_in, &mut budget);
        let pred_words = if is_bitsliced {
            repack_word_frame(word_width, word_channels, &raw_pred)
        } else {
            canonical_widths
                .iter()
                .enumerate()
                .map(|(i, w)| w.normalize(raw_pred.get(i).copied().unwrap_or(0)))
                .collect()
        };
        if let Some(scorer) = &mut ext_scorer {
            let obs_canon: Vec<u64> = canonical_widths
                .iter()
                .zip(obs_w)
                .map(|(w, &v)| w.normalize(v))
                .collect();
            let _ = scorer.observe_tick(&pred_words, &obs_canon);
        }
        let mut all_targets_clean = true;
        for &tp in target_ports {
            let p_idx = usize::from(tp);
            let pw = pred_words.get(p_idx).copied().unwrap_or(0);
            if pw != canonical_widths[p_idx].normalize(clean_w[p_idx]) {
                all_targets_clean = false;
            }
            if pw != canonical_widths[p_idx].normalize(obs_w[p_idx]) {
                target_obs_mismatches += 1;
            }
        }
        total_clean_matches += u64::from(all_targets_clean);
        if t_lock.is_some() {
            post_lock_ticks += 1;
            post_lock_clean_matches += u64::from(all_targets_clean);
        }
        let driven = if score_external_mdl {
            target_ports.iter().all(|&tp| {
                crate::structural::surgery::port_uses_boundary_in(learner.editable().circuit(), tp)
            })
        } else {
            all_target_ports_driven(
                learner.editable().circuit(),
                target_ports,
                word_width,
                is_bitsliced,
            )
        };
        if driven && all_targets_clean {
            clean_streak += 1;
            if clean_streak >= DEFAULT_W1_LOCK_WINDOW && t_lock.is_none() {
                let (s_ticks, evals) = (
                    learner.compute_ledger().total_substrate_ticks(),
                    learner.raw_total_node_evals(),
                );
                t_lock = Some(tick);
                substrate_ticks_to_lock = Some(s_ticks);
                raw_node_evals_to_lock = Some(evals);
                bit_ops_to_lock = Some(k_u128.saturating_mul(u128::from(evals)));
            }
        } else {
            clean_streak = 0;
        }
    }

    let tel = learner.telemetry();
    let cliff = CliffCountersSummary::from(&tel);
    let substrate_ticks = learner.compute_ledger().total_substrate_ticks();
    let raw_node_evals = learner.raw_total_node_evals();
    let bit_ops = k_u128.saturating_mul(u128::from(raw_node_evals));
    let tick_diff = substrate_ticks.abs_diff(horizon);
    let max_abs_conservation_err = learner.take_epistemic_audit().map_or(f64::NAN, |audit| {
        let rep = verify_epistemic_mdl_conservation(&audit, &learner, substrate_ticks);
        rep.flux_mdl_err_bits_per_symbol
            .max(rep.energy_flux_err_bits_per_symbol)
    });
    let expected_out = if learner.editable().circuit().is_heterogeneous() {
        canonical_widths.to_vec()
    } else {
        vec![
            learner.editable().circuit().width();
            usize::from(learner.editable().circuit().num_outputs())
        ]
    };
    let (typing_errors, proof_errors) = audit_w2_typing_and_proof_errors(&learner, &expected_out);
    let (ext_bd, l_struct_bits, l_data_ext_bits, l_total_ext_bits) =
        if let Some(scorer) = &ext_scorer {
            let bd = learner
                .editable()
                .active_palette()
                .and_then(|pc| scorer.breakdown_palette(pc, split_code_tax).ok())
                .unwrap_or_else(|| {
                    scorer.breakdown(learner.editable().circuit(), 0.0, 0, split_code_tax)
                });
            (
                Some(bd),
                bd.l_struct_bits,
                bd.l_data_ext_bits,
                bd.l_total_ext_bits,
            )
        } else {
            let ls = learner_struct_code_bits(&learner, split_code_tax);
            let ld = facts_code_bits(
                word_width,
                horizon.saturating_mul(target_ports.len() as u64),
                target_obs_mismatches,
            );
            (None, ls, ld, ls + ld)
        };
    let budget_identity_valid = valid_cliff(&cliff);
    let telemetry_complete = budget_identity_valid
        && max_abs_conservation_err.is_finite()
        && l_struct_bits.is_finite()
        && l_data_ext_bits.is_finite();
    let audit_status = if cliff.guardrail_bound() {
        AuditStatus::Excluded
    } else if !telemetry_complete || max_abs_conservation_err > W1_CONSERVATION_TOL || tick_diff > 0
    {
        AuditStatus::Failed
    } else {
        AuditStatus::Clear
    };
    let arm = ArmW1Metrics {
        arm_label: arm_label.to_owned(),
        width_bits: learner_width_bits,
        channels: learner_channels,
        t_lock,
        locked: t_lock.is_some(),
        post_lock_clean_match_rate: if post_lock_ticks == 0 {
            0.0
        } else {
            (post_lock_clean_matches as f64) / (post_lock_ticks as f64)
        },
        overall_clean_match_rate: if horizon == 0 {
            0.0
        } else {
            (total_clean_matches as f64) / (horizon as f64)
        },
        l_struct_bits,
        l_data_ext_bits,
        l_total_ext_bits,
        substrate_ticks,
        raw_node_evals,
        bit_ops,
        substrate_ticks_to_lock,
        raw_node_evals_to_lock,
        bit_ops_to_lock,
        max_abs_conservation_err,
        tick_diff,
        final_node_count: tel.final_node_count,
        cliff,
        budget_identity_valid,
        telemetry_complete,
        audit_status,
    };
    (arm, ext_bd, typing_errors, proof_errors)
}

/// Runs one [`ArkheLearner`] arm on pre-generated coupled streams and scores comparable external MDL.
///
/// # Errors
///
/// Returns an error if learner construction or frame lengths are invalid.
#[allow(clippy::too_many_arguments)]
pub fn run_learner_arm(
    arm_label: &str,
    learner_width: Width,
    learner_channels: u16,
    word_width: Width,
    word_channels: u16,
    is_bitsliced: bool,
    target_ports: &[u16],
    clean_words: &[Vec<u64>],
    observed_words: &[Vec<u64>],
    obs_input_frames: &[Vec<u64>],
    growth_cfg: GrowthConfig,
    seed_bank: SeedBank,
) -> Result<ArmW1Metrics, String> {
    let econ_cfg = EconomyConfig::default();
    let learner = ArkheLearner::new_with_config(
        learner_width,
        learner_channels,
        WireDelayMode::Combinational,
        econ_cfg,
        growth_cfg,
        seed_bank,
    )
    .map_err(|err| format!("ArkheLearner init failed for {arm_label}: {err:?}"))?;
    let canonical_widths = vec![word_width; usize::from(word_channels)];
    Ok(run_learner_episode(
        arm_label,
        learner,
        learner_width.bits(),
        learner_channels,
        &canonical_widths,
        word_width,
        word_channels,
        is_bitsliced,
        target_ports,
        clean_words,
        observed_words,
        obs_input_frames,
        econ_cfg.split_code_tax,
        false,
    )
    .0)
}

/// Evaluates the five equal-compute baselines (`RandomSearch`, `CGP`, `CrossChannelCtw`,
/// `ReedsSloane`, `Rnn`) on the exact same coupled word stream (`G5.3a`).
#[must_use]
pub fn run_baselines_on_word_stream(
    word_width: Width,
    word_channels: u16,
    target_ports: &[u16],
    clean_words: &[Vec<u64>],
    observed_words: &[Vec<u64>],
    equal_compute_budget: u64,
    seeds: SeedBank,
) -> Vec<BaselineW1Metrics> {
    let mut predictors: Vec<Box<dyn PredictorBaseline>> = vec![
        Box::new(RandomSearchBaseline::new(
            word_width,
            word_channels,
            WireDelayMode::Combinational,
            8,
            128,
            32,
            seeds,
        )),
        Box::new(CgpBaseline::new(
            word_width,
            word_channels,
            WireDelayMode::Combinational,
            4,
            8,
            128,
            seeds,
        )),
        Box::new(CrossChannelCtwBaseline::with_default_depth(
            word_width,
            word_channels,
        )),
        Box::new(ReedsSloaneBaseline::new(word_width, word_channels)),
    ];
    if let Ok(rnn) = RnnBaseline::with_defaults(word_width, word_channels, seeds) {
        predictors.push(Box::new(rnn));
    }

    let horizon = clean_words.len() as u64;
    let target_count = target_ports.len() as u64;
    let width_tag = elias_gamma_bits(usize::from(word_width.bits()));

    predictors
        .into_iter()
        .map(|mut pred_model| {
            let mut budget = TickBudget::new(equal_compute_budget);
            let mut clean_streak = 0usize;
            let mut t_lock: Option<u64> = None;
            let mut total_clean_matches = 0u64;
            let mut target_obs_mismatches = 0u64;

            for (idx, (clean_w, obs_w)) in clean_words.iter().zip(observed_words.iter()).enumerate()
            {
                let tick = (idx as u64) + 1;
                let pred = pred_model.predict(&mut budget);
                let _ = pred_model.observe(obs_w, &mut budget);

                let mut all_targets_clean = true;
                for &tp in target_ports {
                    let p_idx = usize::from(tp);
                    let pw = word_width.normalize(pred.get(p_idx).copied().unwrap_or(0));
                    let cw = word_width.normalize(clean_w[p_idx]);
                    let ow = word_width.normalize(obs_w[p_idx]);
                    if pw != cw {
                        all_targets_clean = false;
                    }
                    if pw != ow {
                        target_obs_mismatches += 1;
                    }
                }
                if all_targets_clean {
                    total_clean_matches += 1;
                }
                let grounded = pred_model
                    .best_circuit()
                    .is_none_or(|c| all_target_ports_driven(c, target_ports, word_width, false));
                if grounded && all_targets_clean {
                    clean_streak += 1;
                    if clean_streak >= DEFAULT_W1_LOCK_WINDOW && t_lock.is_none() {
                        t_lock = Some(tick);
                    }
                } else {
                    clean_streak = 0;
                }
            }

            let l_struct_bits = pred_model
                .best_circuit()
                .map_or(0.0, |c| circuit_code_bits_with_tax(c, 0, true) + width_tag);
            let l_data_ext_bits = facts_code_bits(
                word_width,
                horizon.saturating_mul(target_count),
                target_obs_mismatches,
            );
            BaselineW1Metrics {
                name: pred_model.name().to_owned(),
                t_lock,
                locked: t_lock.is_some(),
                overall_clean_match_rate: if horizon == 0 {
                    0.0
                } else {
                    (total_clean_matches as f64) / (horizon as f64)
                },
                l_struct_bits,
                l_data_ext_bits,
                l_total_ext_bits: l_struct_bits + l_data_ext_bits,
                budget_consumed: budget.consumed(),
            }
        })
        .collect()
}

fn build_stream_for_task(task: &WidthTaskSpec, seed: u64) -> Result<CoupledWordStream, String> {
    let generator = task
        .generator
        .build(task.width)
        .map_err(|err| format!("generator build failed for {}: {err}", task.id))?;
    build_coupled_w1_stream(
        &generator,
        task.noise,
        task.reactive_noisy_inputs,
        task.horizon,
        SeedBank::new(seed),
    )
}

/// Runs `(a)` Before/After diagnostic-law comparison (`LegacyFixedScaffolding` vs `PrequentialKt`)
/// on the identical coupled stream.
///
/// # Errors
///
/// Returns an error if stream construction or learner execution fails.
pub fn run_before_after_case(
    task: &WidthTaskSpec,
    seed: u64,
) -> Result<BeforeAfterCaseResult, String> {
    let stream = build_stream_for_task(task, seed)?;
    let sb = SeedBank::new(seed);
    let legacy_cfg = GrowthConfig {
        diagnostic_law: DiagnosticLaw::LegacyFixedScaffolding,
        ..GrowthConfig::default()
    };
    let preq_cfg = GrowthConfig {
        diagnostic_law: DiagnosticLaw::PrequentialKt,
        ..GrowthConfig::default()
    };
    let legacy = run_learner_arm(
        "legacy_fixed_scaffolding",
        stream.width,
        stream.word_channels,
        stream.width,
        stream.word_channels,
        false,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_words,
        legacy_cfg,
        sb,
    )?;
    let prequential = run_learner_arm(
        "prequential_kt",
        stream.width,
        stream.word_channels,
        stream.width,
        stream.word_channels,
        false,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_words,
        preq_cfg,
        sb,
    )?;

    Ok(BeforeAfterCaseResult {
        task_id: task.id.clone(),
        family: task.family.as_str().to_owned(),
        is_stateful: task.is_stateful,
        width_bits: task.width.bits(),
        q_per_bit: task.noise.q_per_bit(),
        seed,
        common_stream_digest_identical: stream.common_stream_digest_identical,
        noise_telemetry: stream.noise_telemetry,
        legacy,
        prequential,
    })
}

/// Runs `(b)` principal W1 native vs bit-sliced $k = 1$ factorial case (`G5.3a`) + baselines.
///
/// # Errors
///
/// Returns an error if stream construction, yardstick, or learner execution fails.
pub fn run_w1_factorial_case(
    task: &WidthTaskSpec,
    seed: u64,
) -> Result<W1FactorialCaseResult, String> {
    run_w1_factorial_case_impl(task, seed, task.include_baselines, true)
}

/// Runs `(b)` principal W1 native vs bit-sliced $k = 1$ factorial case (`G5.3a`) without
/// executing the 5 equal-compute baselines or heavy yardstick synthesis (for `verify-m5` `G5.3a` only).
///
/// # Errors
///
/// Returns an error if stream construction or learner execution fails.
pub fn run_w1_factorial_case_no_baselines(
    task: &WidthTaskSpec,
    seed: u64,
) -> Result<W1FactorialCaseResult, String> {
    run_w1_factorial_case_impl(task, seed, false, false)
}

fn run_w1_factorial_case_impl(
    task: &WidthTaskSpec,
    seed: u64,
    include_baselines: bool,
    include_yardstick: bool,
) -> Result<W1FactorialCaseResult, String> {
    let generator = task
        .generator
        .build(task.width)
        .map_err(|err| format!("generator build failed for {}: {err}", task.id))?;
    let stream = build_coupled_w1_stream(
        &generator,
        task.noise,
        task.reactive_noisy_inputs,
        task.horizon,
        SeedBank::new(seed),
    )?;
    let yardstick = if include_yardstick {
        compute_w1_yardstick(
            &generator,
            task.noise,
            task.reactive_noisy_inputs,
            usize::try_from(task.horizon.min(512)).unwrap_or(512),
        )?
    } else {
        W1Yardstick {
            epsilon_machine: None,
            epsilon_machine_error: None,
            reeds_sloane_min_len: Vec::new(),
            noise_telemetry: stream.noise_telemetry,
        }
    };
    let sb = SeedBank::new(seed);
    let growth_cfg = GrowthConfig::default();

    let native = run_learner_arm(
        "native_k",
        stream.width,
        stream.word_channels,
        stream.width,
        stream.word_channels,
        false,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_words,
        growth_cfg,
        sb,
    )?;
    let bitsliced = run_learner_arm(
        "bitsliced_k1",
        Width::BITS_1,
        stream.bit_channels,
        stream.width,
        stream.word_channels,
        true,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_bits,
        growth_cfg,
        sb,
    )?;

    let baselines = if include_baselines {
        run_baselines_on_word_stream(
            stream.width,
            stream.word_channels,
            &task.target_ports,
            &stream.clean_words,
            &stream.observed_words,
            native.raw_node_evals.max(1),
            sb,
        )
    } else {
        Vec::new()
    };

    Ok(W1FactorialCaseResult {
        task_id: task.id.clone(),
        family: task.family.as_str().to_owned(),
        width_bits: task.width.bits(),
        noise_label: task.noise.label(),
        seed,
        common_stream_digest_identical: stream.common_stream_digest_identical,
        noise_telemetry: stream.noise_telemetry,
        yardstick,
        native,
        bitsliced,
        baselines,
    })
}

/// Runs `(c)` same-width `G5.3b` graded vs binary match/mismatch residual ablation case.
///
/// # Errors
///
/// Returns an error if stream construction or learner execution fails.
pub fn run_g53b_ablation_case(
    task: &WidthTaskSpec,
    seed: u64,
) -> Result<G53bAblationCaseResult, String> {
    let stream = build_stream_for_task(task, seed)?;
    let sb = SeedBank::new(seed);
    let graded_cfg = GrowthConfig {
        residual_feedback_mode: ResidualFeedbackMode::Graded,
        ..GrowthConfig::default()
    };
    let binary_cfg = GrowthConfig {
        residual_feedback_mode: ResidualFeedbackMode::BinaryMatchMismatch,
        ..GrowthConfig::default()
    };

    let graded = run_learner_arm(
        "graded_residual",
        stream.width,
        stream.word_channels,
        stream.width,
        stream.word_channels,
        false,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_words,
        graded_cfg,
        sb,
    )?;
    let binary_match_mismatch = run_learner_arm(
        "binary_match_mismatch",
        stream.width,
        stream.word_channels,
        stream.width,
        stream.word_channels,
        false,
        &task.target_ports,
        &stream.clean_words,
        &stream.observed_words,
        &stream.observed_words,
        binary_cfg,
        sb,
    )?;

    Ok(G53bAblationCaseResult {
        task_id: task.id.clone(),
        family: task.family.as_str().to_owned(),
        width_bits: task.width.bits(),
        noise_label: task.noise.label(),
        seed,
        common_stream_digest_identical: stream.common_stream_digest_identical,
        noise_telemetry: stream.noise_telemetry,
        graded,
        binary_match_mismatch,
    })
}

/// Metrics for one arm in a paired Phase W2 heterogeneous vs homogeneous `k_hi`-only run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W2ArmMetrics {
    pub arm: ArmW1Metrics,
    pub width_tag_and_conv_bits: f64,
    pub trunc_ext_nodes: usize,
    pub typing_errors: u64,
    pub proof_errors: u64,
}

/// Paired result comparing Heterogeneous W2 vs Homogeneous `k_hi`-only on identical canonical stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W2HeterogeneousCaseResult {
    pub task_id: String,
    pub family: String,
    pub k_lo_bits: u8,
    pub k_hi_bits: u8,
    pub noise_label: String,
    pub q_per_bit: f64,
    pub epsilon_lo: f64,
    pub epsilon_hi: f64,
    pub seed: u64,
    pub common_stream_digest_identical: bool,
    pub het: W2ArmMetrics,
    pub hom: W2ArmMetrics,
    pub delta_l_struct_bits: f64,
    pub delta_l_data_ext_bits: f64,
    pub delta_l_total_ext_bits: f64,
    pub kt_regret_het_vs_hom: f64,
}

/// Runs paired Heterogeneous W2 vs Homogeneous `k_hi`-only on identical mixed-width canonical streams.
///
/// # Errors
///
/// Returns an error if stream construction or learner construction fails.
pub fn run_w2_heterogeneous_case(
    task: &W2TaskSpec,
    seed: u64,
) -> Result<W2HeterogeneousCaseResult, String> {
    let stream = build_coupled_w2_stream(task, seed)?;
    let (sb, econ_cfg) = (SeedBank::new(seed), EconomyConfig::default());
    let ch = u16::try_from(stream.channel_widths.len())
        .map_err(|_| format!("too many W2 channels in {}", task.id))?;
    let run_arm = |label: &str, het_flag: bool| -> Result<W2ArmMetrics, String> {
        let gcfg = GrowthConfig {
            heterogeneous_width_enabled: het_flag,
            ..GrowthConfig::default()
        };
        let learner = if het_flag {
            ArkheLearner::new_heterogeneous_with_config(
                stream.channel_widths.clone(),
                stream.channel_widths.clone(),
                WireDelayMode::Combinational,
                econ_cfg,
                gcfg,
                sb,
            )
        } else {
            ArkheLearner::new_with_config(
                task.k_hi,
                ch,
                WireDelayMode::Combinational,
                econ_cfg,
                gcfg,
                sb,
            )
        }
        .map_err(|e| format!("{label} init failed for {}: {e:?}", task.id))?;
        let (arm, bd, typing_errors, proof_errors) = run_learner_episode(
            label,
            learner,
            task.k_hi.bits(),
            ch,
            &stream.channel_widths,
            task.k_hi,
            ch,
            false,
            &task.target_ports,
            &stream.clean_words,
            &stream.observed_words,
            &stream.observed_words,
            econ_cfg.split_code_tax,
            true,
        );
        let bd = bd.expect("external MDL breakdown enabled");
        Ok(W2ArmMetrics {
            arm,
            width_tag_and_conv_bits: bd.width_tag_and_conv_bits,
            trunc_ext_nodes: bd.trunc_ext_nodes,
            typing_errors,
            proof_errors,
        })
    };
    let (het, hom) = (
        run_arm("heterogeneous_w2", true)?,
        run_arm("homogeneous_k_hi", false)?,
    );
    let delta_l_struct_bits = het.arm.l_struct_bits - hom.arm.l_struct_bits;
    let delta_l_data_ext_bits = het.arm.l_data_ext_bits - hom.arm.l_data_ext_bits;
    let delta_l_total_ext_bits = het.arm.l_total_ext_bits - hom.arm.l_total_ext_bits;
    Ok(W2HeterogeneousCaseResult {
        task_id: task.id.clone(),
        family: task.family.as_str().to_owned(),
        k_lo_bits: task.k_lo.bits(),
        k_hi_bits: task.k_hi.bits(),
        noise_label: task.noise.label(),
        q_per_bit: task.noise.q_per_bit(),
        epsilon_lo: stream.epsilon_lo,
        epsilon_hi: stream.epsilon_hi,
        seed,
        common_stream_digest_identical: stream.common_stream_digest_identical,
        het,
        hom,
        delta_l_struct_bits,
        delta_l_data_ext_bits,
        delta_l_total_ext_bits,
        kt_regret_het_vs_hom: delta_l_data_ext_bits,
    })
}

fn build_k8_comparator_probe() -> (Circuit, Vec<ComparatorTarget>) {
    let w8 = Width::new(8).expect("valid width k=8");
    let mut c = Circuit::new(w8, 2, 1, WireDelayMode::Combinational);
    let d_pri = c.add_node(Primitive::Delay { init: 13 });
    let sp = c.add_node(Primitive::Split);
    let d_alt = c.add_node(Primitive::Delay { init: 42 });
    let sub = c.add_node(Primitive::Sub);
    let eqz = c.add_node(Primitive::Eqz);
    let ni = |node, port| SignalSink::NodeIn { node, port };
    let no = |node, port| SignalSource::NodeOut { node, port };
    c.connect(SignalSource::BoundaryIn(0), ni(d_pri, 0))
        .connect(SignalSource::BoundaryIn(1), ni(d_alt, 0))
        .connect(no(d_pri, 0), ni(sp, 0))
        .connect(no(sp, 0), SignalSink::BoundaryOut(0))
        .connect(no(sp, 1), ni(sub, 0))
        .connect(no(d_alt, 0), ni(sub, 1))
        .connect(no(sub, 0), ni(eqz, 0));
    (
        c,
        vec![ComparatorTarget {
            sub_node: sub,
            eqz_node: eqz,
        }],
    )
}

/// Runs `(d)` $k = 8$ exact algebraic vs sampled (`8`) sensitivity & runtime audit (`UMQ-4`).
///
/// # Errors
///
/// Returns an error if learner execution or sensitivity evaluation fails.
pub fn run_k8_audit_case(
    task: &WidthTaskSpec,
    seed: u64,
) -> Result<K8SensitivityAuditResult, String> {
    let stream = build_stream_for_task(task, seed)?;
    let sb = SeedBank::new(seed);
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig::default();
    let mut learner = ArkheLearner::new_with_config(
        stream.width,
        stream.word_channels,
        WireDelayMode::Combinational,
        econ_cfg,
        growth_cfg,
        sb,
    )
    .map_err(|err| format!("ArkheLearner init failed for {}: {err:?}", task.id))?;
    learner.enable_epistemic_audit();

    let mut budget = m4c_unbounded_tick_budget();
    let mut clean_streak = 0usize;
    let mut learner_t_lock = None;
    for (idx, (cw, ow)) in stream
        .clean_words
        .iter()
        .zip(stream.observed_words.iter())
        .enumerate()
    {
        let tick = (idx as u64) + 1;
        let pred = learner.predict(&mut budget);
        let _ = learner.observe(ow, &mut budget);
        let ok = task
            .target_ports
            .iter()
            .all(|&tp| stream.width.normalize(pred[usize::from(tp)]) == cw[usize::from(tp)]);
        let driven = all_target_ports_driven(
            learner.editable().circuit(),
            &task.target_ports,
            stream.width,
            false,
        );
        if driven && ok {
            clean_streak += 1;
            if clean_streak >= DEFAULT_W1_LOCK_WINDOW && learner_t_lock.is_none() {
                learner_t_lock = Some(tick);
            }
        } else {
            clean_streak = 0;
        }
    }

    let ledger = learner.compute_ledger();
    let substrate_ticks = ledger.total_substrate_ticks();
    let learner_tick_diff = substrate_ticks.abs_diff(task.horizon);
    let learner_conservation_err = if let Some(audit) = learner.take_epistemic_audit() {
        let rep = verify_epistemic_mdl_conservation(&audit, &learner, substrate_ticks);
        rep.flux_mdl_err_bits_per_symbol
            .max(rep.energy_flux_err_bits_per_symbol)
    } else {
        f64::NAN
    };

    let circuit = learner.editable().circuit();
    let compiled = learner.editable().compiled();
    let state = learner.editable().state();
    let targets = learner.editable().comparator_targets();
    let sample_count = growth_cfg.sensitivity_sample_count;

    let mut exact_evals = 0u64;
    let t_exact_start = Instant::now();
    let exact_1 = counterfactual_sensitivity_with_mode_audited(
        circuit,
        compiled,
        state,
        sb,
        task.horizon,
        sample_count,
        &targets,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        &mut exact_evals,
    )
    .map_err(|err| format!("exact sensitivity error: {err}"))?;
    let exact_runtime_us = u64::try_from(t_exact_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    let exact_2 = counterfactual_sensitivity_with_mode_audited(
        circuit,
        compiled,
        state,
        sb,
        task.horizon,
        sample_count,
        &targets,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        &mut 0,
    )
    .map_err(|err| format!("exact repeat sensitivity error: {err}"))?;

    let mut sampled_evals = 0u64;
    let t_samp_start = Instant::now();
    let sampled_1 = counterfactual_sensitivity_with_mode_audited(
        circuit,
        compiled,
        state,
        sb,
        task.horizon,
        sample_count,
        &targets,
        SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
        &mut sampled_evals,
    )
    .map_err(|err| format!("sampled sensitivity error: {err}"))?;
    let sampled_runtime_us = u64::try_from(t_samp_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    let sampled_2 = counterfactual_sensitivity_with_mode_audited(
        circuit,
        compiled,
        state,
        sb,
        task.horizon,
        sample_count,
        &targets,
        SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
        &mut 0,
    )
    .map_err(|err| format!("sampled repeat sensitivity error: {err}"))?;

    let mut max_diff = 0.0f64;
    let mut sum_diff = 0.0f64;
    let mut count = 0usize;
    for (row_e, row_s) in exact_1
        .base
        .output_by_node
        .iter()
        .zip(sampled_1.base.output_by_node.iter())
    {
        for (&ve, &vs) in row_e.iter().zip(row_s.iter()) {
            let d = (ve - vs).abs();
            max_diff = max_diff.max(d);
            sum_diff += d;
            count += 1;
        }
    }
    let mut max_eqz_diff = 0.0f64;
    for (row_e, row_s) in exact_1
        .comparator_eqz_by_node
        .iter()
        .zip(sampled_1.comparator_eqz_by_node.iter())
    {
        for (&ve, &vs) in row_e.iter().zip(row_s.iter()) {
            max_eqz_diff = max_eqz_diff.max((ve - vs).abs());
        }
    }

    // Also audit the canonical k = 8 comparator-bearing EQZ(SUB(a, b)) probe (analytic = 1/255).
    let (probe_c, probe_targets) = build_k8_comparator_probe();
    let probe_comp = probe_c.compile().expect("valid k=8 probe circuit");
    let mut probe_state = ScalarState::new(&probe_comp);
    let mut dummy_out = [0u64; 1];
    probe_state
        .step(&probe_comp, &[1, 2], &mut dummy_out)
        .expect("probe step");
    let probe_exact = counterfactual_sensitivity_with_mode_audited(
        &probe_c,
        &probe_comp,
        &probe_state,
        sb,
        seed,
        sample_count,
        &probe_targets,
        SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8,
        &mut 0,
    )
    .map_err(|err| format!("probe exact sensitivity error: {err}"))?;
    let probe_sampled = counterfactual_sensitivity_with_mode_audited(
        &probe_c,
        &probe_comp,
        &probe_state,
        sb,
        seed,
        sample_count,
        &probe_targets,
        SensitivityEvaluationMode::SampledAboveMaxBitsOverride,
        &mut 0,
    )
    .map_err(|err| format!("probe sampled sensitivity error: {err}"))?;

    let expected_eqz = 1.0 / 255.0;
    let probe_exact_eqz_diff_from_algebraic = probe_exact
        .comparator_eqz_by_node
        .iter()
        .take(3)
        .filter_map(|row| row.first().copied())
        .map(|v| (v - expected_eqz).abs())
        .fold(0.0f64, f64::max);
    let probe_sampled_eqz_diff_from_algebraic = probe_sampled
        .comparator_eqz_by_node
        .iter()
        .take(3)
        .filter_map(|row| row.first().copied())
        .map(|v| (v - expected_eqz).abs())
        .fold(0.0f64, f64::max);

    let tel = learner.telemetry();
    Ok(K8SensitivityAuditResult {
        task_id: task.id.clone(),
        seed,
        learner_t_lock,
        learner_conservation_err,
        learner_tick_diff,
        exact_node_evals: exact_evals,
        sampled_node_evals: sampled_evals,
        exact_runtime_us,
        sampled_runtime_us,
        exact_deterministic: exact_1 == exact_2,
        sampled_deterministic: sampled_1 == sampled_2,
        max_abs_sensitivity_diff: max_diff,
        mean_abs_sensitivity_diff: if count == 0 {
            0.0
        } else {
            sum_diff / (count as f64)
        },
        max_abs_comparator_eqz_diff: max_eqz_diff,
        probe_exact_eqz_diff_from_algebraic,
        probe_sampled_eqz_diff_from_algebraic,
        cliff: CliffCountersSummary::from(&tel),
    })
}

/// Computes a `SourceAccountingAudit`-compatible summary across all W1 arm outcomes.
#[must_use]
pub fn audit_w1_arms(arms: &[&ArmW1Metrics], all_digests_ok: bool) -> W1AccountingAudit {
    let mut cliff_totals = CliffCountersSummary::default();
    let mut cases_telemetry_complete = 0usize;
    let mut cases_conservation_ok = 0usize;
    let mut cases_tick_parity_ok = 0usize;
    let mut cases_excluded = 0usize;
    let mut max_conservation_err = 0.0f64;
    let mut max_tick_diff = 0u64;

    for arm in arms {
        cliff_totals.accumulate(&arm.cliff);
        if arm.telemetry_complete {
            cases_telemetry_complete += 1;
        }
        if arm.max_abs_conservation_err.is_finite()
            && arm.max_abs_conservation_err <= W1_CONSERVATION_TOL
        {
            cases_conservation_ok += 1;
            max_conservation_err = max_conservation_err.max(arm.max_abs_conservation_err);
        } else {
            max_conservation_err = f64::INFINITY;
        }
        if arm.tick_diff == 0 {
            cases_tick_parity_ok += 1;
        }
        max_tick_diff = max_tick_diff.max(arm.tick_diff);
        if arm.cliff.guardrail_bound() || arm.audit_status == AuditStatus::Excluded {
            cases_excluded += 1;
        }
    }

    let cases_total = arms.len();
    let cases_digest_identical = if all_digests_ok { cases_total } else { 0 };
    let status = if cases_excluded > 0 {
        AuditStatus::Excluded
    } else if cases_total == 0
        || cases_telemetry_complete < cases_total
        || cases_conservation_ok < cases_total
        || cases_tick_parity_ok < cases_total
        || !all_digests_ok
    {
        AuditStatus::Failed
    } else {
        AuditStatus::Clear
    };

    W1AccountingAudit {
        cases_total,
        cases_telemetry_complete,
        cases_conservation_ok,
        cases_tick_parity_ok,
        cases_digest_identical,
        cases_excluded,
        max_conservation_err,
        max_tick_diff,
        cliff_totals,
        status,
        stop: status == AuditStatus::Excluded,
    }
}
