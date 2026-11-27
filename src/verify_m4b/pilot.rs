//! Milestone M4b Phase 2 Proof & Deployment Pilot (`pilot-m4b`).
//!
//! Exercises full end-to-end S-A sleep macro discovery, independent proof verification
//! (`check_equivalence_certificate`), 4-term MDL consolidation (`B > 0`), atomic wake macro
//! execution with per-call private registers & expanded-primitive eval charges, exact per-tick
//! equivalence to `expand_macros_to_primitives`, `I4` conservation, and independent archive
//! replay (`recheck_promotion_archive`) across spontaneous `SP` tasks, positive controls, and
//! adversarial zero-mutation rejections.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::BuildProvenance;
use crate::env::generator::FiniteStateGenerator;
use crate::metrics::expand_macros_to_primitives;
use crate::rng::SeedBank;
use crate::stats::check_m4b_exploratory_seed_range;
use crate::structural::egraph::{AXIOM_SET_VERSION, ExplorerConfig};
use crate::structural::growth::{ExcisionMode, GrowthConfig};
use crate::structural::proof_checker::{
    ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget, ProofOutcome,
    ProofPhase, certify_and_seal_equivalence, check_equivalence_certificate,
    extract_reset_registers,
};
use crate::structural::sleep::{
    SleepSchedule, derived_wake_sleep_windows, verify_epistemic_mdl_conservation,
};
use crate::structural::{
    ArkheLearner, ConsolidationTelemetry, EconomyConfig, EditableCircuit, PromotionArchive,
};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};
use crate::verify_m4a::{M4aRegime, M4aTaskFamily, M4aTaskSpec, m4a0_task_registry};
use crate::verify_m4b::proof::{LoopbackGateEvidence, recheck_promotion_archive};

/// Seed range guard wrapper for `pilot-m4b` enforcing closed M1–M4a holdouts & reserved M4b banks.
pub fn check_pilot_m4b_seed_range(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
) -> Result<(), String> {
    let span_u128 = u128::from(seeds.max(1) as u64).saturating_mul(u128::from(banks.max(1) as u64));
    let span = u64::try_from(span_u128).unwrap_or(u64::MAX);
    check_m4b_exploratory_seed_range("pilot-m4b", seed_offset, span)?;
    if seeds == 0 || banks == 0 {
        return Err("pilot-m4b requires seeds >= 1 and banks >= 1".to_owned());
    }
    Ok(())
}

/// Summary of the combinational distributive positive control (`x*(y+z)` vs `x*y+x*z` at `k=2`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PilotControlSummary {
    pub label: String,
    pub promoted: bool,
    pub b_savings_bits: f64,
    pub l_palette_bits: f64,
    pub l_circuit_before_bits: f64,
    pub l_circuit_after_bits: f64,
    pub data_terms_invariant: bool,
    pub atomic_wake_ticks_checked: usize,
    pub atomic_vs_expanded_mismatches: usize,
    pub expanded_eval_per_wake_step: usize,
    pub archive_recheck_passed: bool,
    pub i4_energy_flux_err: f64,
}

/// Summary row for one mandatory adversarial rejection probe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdversarialRejectionRow {
    pub id: String,
    pub description: String,
    pub rejected: bool,
    pub zero_learner_mutation: bool,
    pub diagnostic: String,
}

/// Aggregated spontaneous S-A pilot metrics per task `(id, width, regime)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PilotTaskSummary {
    pub task_id: String,
    pub width_bits: u8,
    pub regime: String,
    pub episodes: usize,
    pub onset_accessible_episodes: usize,
    pub promoted_episodes: usize,
    pub total_promotions_committed: usize,
    pub mean_b_bits: f64,
    pub mean_l_palette_bits: f64,
    pub mean_l_circuit_before_bits: f64,
    pub mean_l_circuit_after_bits: f64,
    pub max_data_term_drift_bits: f64,
    pub post_promotion_wake_ticks_checked: usize,
    pub atomic_vs_expanded_mismatches: usize,
    pub expanded_eval_charge_matches: bool,
    pub archive_rechecks_passed: usize,
    pub archive_rechecks_failed: usize,
    pub max_i4_energy_flux_err: f64,
    pub max_i4_flux_mdl_err: f64,
    pub max_sleep_match_failures: u64,
    pub explorer_totals: ConsolidationTelemetry,
}

/// Complete Phase 2 `pilot-m4b` artifact serialized to `docs/evidence/m4b/pilot_smoke_0_19.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PilotM4bReport {
    pub schema_version: u32,
    pub build_provenance: BuildProvenance,
    pub axiom_set_version: String,
    pub seed_offset: u64,
    pub seeds_per_bank: usize,
    pub banks: usize,
    pub elapsed_seconds: f64,
    pub extrapolated_200_seconds: f64,
    pub combinational_control: PilotControlSummary,
    pub adversarial_rejections: Vec<AdversarialRejectionRow>,
    pub task_summaries: Vec<PilotTaskSummary>,
    pub sample_archives: Vec<PromotionArchive>,
    pub all_invariants_passed: bool,
}

struct SeedPilotOutcome {
    task_key: (String, u8, String),
    onset_accessible: bool,
    promoted_count: usize,
    b_bits_sum: f64,
    l_palette_sum: f64,
    l_circuit_before_sum: f64,
    l_circuit_after_sum: f64,
    max_data_drift: f64,
    wake_ticks_checked: usize,
    atomic_mismatches: usize,
    eval_charge_ok: bool,
    archive_passed: usize,
    archive_failed: usize,
    i4_energy_flux_err: f64,
    i4_flux_mdl_err: f64,
    sleep_match_failures: u64,
    consolidation_telemetry: ConsolidationTelemetry,
    first_archive: Option<PromotionArchive>,
}

fn learner_has_scoreable_sa(learner: &ArkheLearner) -> bool {
    let comps = learner.editable().economy().comparators();
    comps
        .iter()
        .any(|c| learner.comparator_is_scoreable_for_sleep(c, SleepSchedule::ConsistencyOnly))
}

fn run_single_sp_seed_pilot(task: &M4aTaskSpec, seed: u64) -> SeedPilotOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_wake = GrowthConfig::default();
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_wake);
    let sb = SeedBank::new(seed);
    let task_key = (
        task.id.clone(),
        task.width.bits(),
        format!("{:?}", task.regime),
    );

    // 1. Run exact paired wake-only prefix to get exact R2 `wake_node_evals` ceiling and `sa_fork`.
    let mut env_wake = task.build_environment(sb).expect("valid M4a environment");
    let channels = env_wake.generator().channels();
    let mut wake_learner = ArkheLearner::new_with_config(
        task.width,
        channels,
        task.wire_delay,
        econ_cfg,
        growth_wake,
        sb,
    )
    .expect("valid wake ArkheLearner");

    let mut wake_budget = TickBudget::new(task.horizon.saturating_mul(200));
    let start_ledger_wake = wake_learner.compute_ledger();
    let start_ticks_wake = start_ledger_wake.total_substrate_ticks();
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut wake_in_seg = 0u64;
    let mut sa_fork: Option<(ArkheLearner, _, TickBudget)> = None;

    loop {
        let elapsed_before = wake_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks_wake);
        if elapsed_before >= task.horizon {
            break;
        }
        let _ = wake_learner.predict(&mut wake_budget);
        env_wake.step_frame(&mut clean, &mut obs);
        let _ = wake_learner.observe(&obs, &mut wake_budget);
        wake_in_seg += 1;

        let elapsed = wake_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks_wake);
        if task.horizon.saturating_sub(elapsed) == 0 {
            break;
        }
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            if sa_fork.is_none() && learner_has_scoreable_sa(&wake_learner) {
                sa_fork = Some((wake_learner.clone(), env_wake.clone(), wake_budget));
            }
        }
    }

    let wake_node_evals = wake_learner
        .compute_ledger()
        .total_node_evals()
        .saturating_sub(start_ledger_wake.total_node_evals());

    let Some((mut sa_learner, mut sa_env, mut sa_budget)) = sa_fork else {
        return SeedPilotOutcome {
            task_key,
            onset_accessible: false,
            promoted_count: 0,
            b_bits_sum: 0.0,
            l_palette_sum: 0.0,
            l_circuit_before_sum: 0.0,
            l_circuit_after_sum: 0.0,
            max_data_drift: 0.0,
            wake_ticks_checked: 0,
            atomic_mismatches: 0,
            eval_charge_ok: true,
            archive_passed: 0,
            archive_failed: 0,
            i4_energy_flux_err: 0.0,
            i4_flux_mdl_err: 0.0,
            sleep_match_failures: 0,
            consolidation_telemetry: wake_learner.consolidation_telemetry().clone(),
            first_archive: None,
        };
    };

    // Enable S-A + opt-in M4b macro consolidation cleanly at onset fork!
    sa_learner.enable_epistemic_audit();
    sa_learner.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
    sa_learner.enable_consolidation_for_fork(ExplorerConfig::default());
    sa_learner.set_episode_node_eval_envelope(Some(wake_node_evals), None);
    let audit_start_tick = sa_learner.compute_ledger().total_substrate_ticks();

    // Run initial sleep segment right at onset fork (`sa_fork`), matching `run_wake_sleep_episode_with_cap`!
    let _first_seg = sa_learner.run_sleep_segment(w_sleep);
    let mut wake_ticks_checked = 0usize;
    let mut atomic_mismatches = 0usize;
    let mut eval_charge_ok = true;
    let mut seg_wake = 0u64;

    loop {
        let elapsed = sa_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(audit_start_tick);
        if elapsed >= task.horizon.saturating_sub(audit_start_tick) {
            break;
        }
        let mut flat_shadow = if let Some(pc) = sa_learner.editable().active_palette() {
            let exp = expand_macros_to_primitives(pc).expect("valid active palette");
            let comp = exp.compile().expect("valid expanded circuit");
            let mut st = ScalarState::new(&comp);
            st.set_registers(&comp, sa_learner.editable().state().registers())
                .expect("exact register sync before predict");
            Some((exp, comp, st, sa_learner.prev_observed_frame().to_vec()))
        } else {
            None
        };
        let evals_before = sa_learner.compute_ledger().live_step_node_evals;

        let pred = sa_learner.predict(&mut sa_budget);
        sa_env.step_frame(&mut clean, &mut obs);
        let _ = sa_learner.observe(&obs, &mut sa_budget);

        if let Some((exp, comp, mut st, prev_in)) = flat_shadow.take() {
            wake_ticks_checked += 1;
            let mut shadow_out = vec![0u64; usize::from(exp.num_outputs())];
            st.step(&comp, &prev_in, &mut shadow_out)
                .expect("expanded shadow step");
            if pred != shadow_out {
                atomic_mismatches += 1;
            }
            let eval_delta = sa_learner.compute_ledger().live_step_node_evals - evals_before;
            if eval_delta != (exp.node_count() as u64) {
                eval_charge_ok = false;
            }
        }

        seg_wake += 1;
        let elapsed_after = sa_learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(audit_start_tick);
        if seg_wake >= w_wake && elapsed_after < task.horizon.saturating_sub(audit_start_tick) {
            seg_wake = 0;
            if learner_has_scoreable_sa(&sa_learner) {
                let rem = task
                    .horizon
                    .saturating_sub(audit_start_tick)
                    .saturating_sub(elapsed_after);
                let _ = sa_learner.run_sleep_segment(w_sleep.min(rem));
            }
        }
    }

    let audit = sa_learner
        .take_epistemic_audit()
        .expect("epistemic audit enabled");
    let total_audited_ticks = sa_learner
        .compute_ledger()
        .total_substrate_ticks()
        .saturating_sub(audit_start_tick);
    let i4 = verify_epistemic_mdl_conservation(&audit, &sa_learner, total_audited_ticks);

    let archives = sa_learner.promotion_archives();
    let mut archive_passed = 0usize;
    let mut archive_failed = 0usize;
    let mut b_bits_sum = 0.0f64;
    let mut l_palette_sum = 0.0f64;
    let mut l_circuit_before_sum = 0.0f64;
    let mut l_circuit_after_sum = 0.0f64;
    let mut max_data_drift = 0.0f64;

    for arch in archives {
        let rep = recheck_promotion_archive(arch, ProofBudget::default());
        if rep.passed {
            archive_passed += 1;
        } else {
            archive_failed += 1;
        }
        b_bits_sum += arch.gate3_mdl_ledger.savings_b_bits;
        l_palette_sum += arch.gate3_mdl_ledger.l_palette_after_bits;
        l_circuit_before_sum += arch.gate3_mdl_ledger.l_circuit_given_palette_before_bits;
        l_circuit_after_sum += arch.gate3_mdl_ledger.l_circuit_given_palette_after_bits;
        let df = (arch.gate3_mdl_ledger.l_facts_given_circuit_after_bits
            - arch.gate3_mdl_ledger.l_facts_given_circuit_before_bits)
            .abs();
        let dc = (arch
            .gate3_mdl_ledger
            .l_corroboration_given_circuit_after_bits
            - arch
                .gate3_mdl_ledger
                .l_corroboration_given_circuit_before_bits)
            .abs();
        let drift = df.max(dc);
        if drift.is_finite() {
            max_data_drift = max_data_drift.max(drift);
        }
    }

    SeedPilotOutcome {
        task_key,
        onset_accessible: true,
        promoted_count: archives.len(),
        b_bits_sum,
        l_palette_sum,
        l_circuit_before_sum,
        l_circuit_after_sum,
        max_data_drift,
        wake_ticks_checked,
        atomic_mismatches,
        eval_charge_ok,
        archive_passed,
        archive_failed,
        i4_energy_flux_err: i4.energy_flux_err_bits_per_symbol,
        i4_flux_mdl_err: i4.flux_mdl_err_bits_per_symbol,
        sleep_match_failures: sa_learner.sleep_telemetry().sleep_match_failures,
        consolidation_telemetry: sa_learner.consolidation_telemetry().clone(),
        first_archive: archives.first().cloned(),
    }
}

fn add_comb_distrib_expanded(
    host: &mut Circuit,
    x_src: SignalSource,
    y_src: SignalSource,
    z_src: SignalSource,
) -> NodeId {
    let spx = host.add_node(Primitive::Split);
    let m1 = host.add_node(Primitive::Mul);
    let m2 = host.add_node(Primitive::Mul);
    let add = host.add_node(Primitive::Add);
    host.connect(x_src, SignalSink::NodeIn { node: spx, port: 0 });
    host.connect(
        SignalSource::NodeOut { node: spx, port: 0 },
        SignalSink::NodeIn { node: m1, port: 0 },
    );
    host.connect(y_src, SignalSink::NodeIn { node: m1, port: 1 });
    host.connect(
        SignalSource::NodeOut { node: spx, port: 1 },
        SignalSink::NodeIn { node: m2, port: 0 },
    );
    host.connect(z_src, SignalSink::NodeIn { node: m2, port: 1 });
    host.connect(
        SignalSource::NodeOut { node: m1, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    host.connect(
        SignalSource::NodeOut { node: m2, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    add
}

fn build_comb_distrib_host() -> (Circuit, NodeId, NodeId) {
    // 5 channels (num_inputs == num_outputs == 5 matching ObservationWindow):
    //   out[0] = x * (y + z)      (checked by comparator alt0 = x*y + x*z)
    //   out[1] = y, out[2] = z    (echo grounded channels for R4)
    //   out[3] = x*y + x*z        (extra expanded distributive copy)
    //   out[4] = x*y + x*z        (extra expanded distributive copy)
    let mut host = Circuit::new(Width::BITS_2, 5, 5, WireDelayMode::Combinational);

    let sp_x0 = host.add_node(Primitive::Split);
    let sp_x1 = host.add_node(Primitive::Split);
    let sp_x2 = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_x0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_x0,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_x1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_x1,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_x2,
            port: 0,
        },
    );

    let sp_y0 = host.add_node(Primitive::Split);
    let sp_y1 = host.add_node(Primitive::Split);
    let sp_y2 = host.add_node(Primitive::Split);
    let sp_y3 = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_y0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_y0,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_y1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_y1,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_y2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_y2,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_y3,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_y3,
            port: 1,
        },
        SignalSink::BoundaryOut(1),
    );

    let sp_z0 = host.add_node(Primitive::Split);
    let sp_z1 = host.add_node(Primitive::Split);
    let sp_z2 = host.add_node(Primitive::Split);
    let sp_z3 = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn {
            node: sp_z0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z0,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_z1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z1,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_z2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z2,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sp_z3,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z3,
            port: 1,
        },
        SignalSink::BoundaryOut(2),
    );

    let p_add = host.add_node(Primitive::Add);
    let p_mul = host.add_node(Primitive::Mul);
    host.connect(
        SignalSource::NodeOut {
            node: sp_y0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_add,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_add,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_x0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_mul,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: p_add,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_mul,
            port: 1,
        },
    );
    let p_sp = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::NodeOut {
            node: p_mul,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: p_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let a0_add = add_comb_distrib_expanded(
        &mut host,
        SignalSource::NodeOut {
            node: sp_x1,
            port: 0,
        },
        SignalSource::NodeOut {
            node: sp_y1,
            port: 0,
        },
        SignalSource::NodeOut {
            node: sp_z1,
            port: 0,
        },
    );
    let a1_add = add_comb_distrib_expanded(
        &mut host,
        SignalSource::NodeOut {
            node: sp_x2,
            port: 0,
        },
        SignalSource::NodeOut {
            node: sp_y2,
            port: 0,
        },
        SignalSource::NodeOut {
            node: sp_z2,
            port: 0,
        },
    );
    let a2_add = add_comb_distrib_expanded(
        &mut host,
        SignalSource::NodeOut {
            node: sp_x2,
            port: 1,
        },
        SignalSource::NodeOut {
            node: sp_y3,
            port: 0,
        },
        SignalSource::NodeOut {
            node: sp_z3,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a1_add,
            port: 0,
        },
        SignalSink::BoundaryOut(3),
    );
    host.connect(
        SignalSource::NodeOut {
            node: a2_add,
            port: 0,
        },
        SignalSink::BoundaryOut(4),
    );

    let sub = host.add_node(Primitive::Sub);
    let eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: p_sp,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a0_add,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    host.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    (host, sub, eqz)
}

/// Runs the combinational positive control: `x*(y+z)` on primary + 3x `x*y+x*z` (`k=2`).
#[must_use]
pub fn run_combinational_positive_control() -> PilotControlSummary {
    let (host, sub, eqz) = build_comb_distrib_host();

    let econ_cfg = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth_cfg = GrowthConfig {
        diagnostic_window: 16,
        sprout_interval: 16,
        deepening_max_lag: 8,
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        consolidation_enabled: true,
        ..GrowthConfig::default()
    };
    let mut editable = EditableCircuit::new_with_growth(host, econ_cfg, &growth_cfg).unwrap();
    editable.register_comparator(sub, eqz, 0, 7, 7).unwrap();

    let mut learner = ArkheLearner::from_editable(editable, growth_cfg, SeedBank::new(7)).unwrap();
    learner.enable_epistemic_audit();

    // Feed 32 deterministic wake ticks where truth equals [x*(y+z), y, z, x*(y+z), x*(y+z)].
    let mut budget = TickBudget::new(100_000);
    let mut lcg = 0x1234_5678_9abc_def0u64;
    for _ in 0..32u64 {
        let mut frame = [0u64; 5];
        for v in frame.iter_mut().take(3) {
            lcg = lcg.wrapping_mul(6364136223846793005).wrapping_add(1);
            *v = Width::BITS_2.normalize(lcg >> 32);
        }
        learner.set_prev_observed_frame(&frame);
        let _ = learner.predict(&mut budget);
        let target = Width::BITS_2.mul(frame[0], Width::BITS_2.add(frame[1], frame[2]));
        let _ = learner.observe(&[target, frame[1], frame[2], target, target], &mut budget);
    }

    let _ = learner.run_sleep_segment(16);

    let mut mismatches = 0usize;
    let mut wake_ticks = 0usize;
    let expanded_eval_per_step = learner.editable().active_expanded_node_count();
    for _ in 0..16u64 {
        let mut frame = [0u64; 5];
        for v in frame.iter_mut().take(3) {
            lcg = lcg.wrapping_mul(6364136223846793005).wrapping_add(1);
            *v = Width::BITS_2.normalize(lcg >> 32);
        }
        learner.set_prev_observed_frame(&frame);
        let pred = learner.predict(&mut budget);
        if let Some(pc) = learner.editable().active_palette() {
            let exp = expand_macros_to_primitives(pc).unwrap();
            let comp = exp.compile().unwrap();
            let mut st = ScalarState::new(&comp);
            let mut exp_out = vec![0u64; usize::from(exp.num_outputs())];
            st.step(&comp, &frame, &mut exp_out).unwrap();
            wake_ticks += 1;
            if pred != exp_out {
                mismatches += 1;
            }
        }
        let target = Width::BITS_2.mul(frame[0], Width::BITS_2.add(frame[1], frame[2]));
        let _ = learner.observe(&[target, frame[1], frame[2], target, target], &mut budget);
    }

    let audit = learner.take_epistemic_audit().unwrap();
    let i4 = verify_epistemic_mdl_conservation(&audit, &learner, 64);

    if let Some(arch) = learner.promotion_archives().first() {
        let recheck = recheck_promotion_archive(arch, ProofBudget::default());
        PilotControlSummary {
            label: "comb_distrib_k2".to_owned(),
            promoted: true,
            b_savings_bits: arch.gate3_mdl_ledger.savings_b_bits,
            l_palette_bits: arch.gate3_mdl_ledger.l_palette_after_bits,
            l_circuit_before_bits: arch.gate3_mdl_ledger.l_circuit_given_palette_before_bits,
            l_circuit_after_bits: arch.gate3_mdl_ledger.l_circuit_given_palette_after_bits,
            data_terms_invariant: arch.gate3_mdl_ledger.data_terms_invariant,
            atomic_wake_ticks_checked: wake_ticks,
            atomic_vs_expanded_mismatches: mismatches,
            expanded_eval_per_wake_step: expanded_eval_per_step,
            archive_recheck_passed: recheck.passed,
            i4_energy_flux_err: i4.energy_flux_err_bits_per_symbol,
        }
    } else {
        PilotControlSummary {
            label: "comb_distrib_k2".to_owned(),
            promoted: false,
            b_savings_bits: 0.0,
            l_palette_bits: 0.0,
            l_circuit_before_bits: 0.0,
            l_circuit_after_bits: 0.0,
            data_terms_invariant: false,
            atomic_wake_ticks_checked: wake_ticks,
            atomic_vs_expanded_mismatches: mismatches,
            expanded_eval_per_wake_step: expanded_eval_per_step,
            archive_recheck_passed: false,
            i4_energy_flux_err: i4.energy_flux_err_bits_per_symbol,
        }
    }
}

/// Evaluates all 6 adversarial rejection checks cleanly and asserts zero learner mutation.
#[must_use]
pub fn run_adversarial_rejection_checks() -> Vec<AdversarialRejectionRow> {
    let mut rows = Vec::new();

    // Helper verifying BOTH structural/register immutability across sleep AND bit-exact
    // equality against an identical `consolidation_enabled = false` sleep counterfactual.
    let check_unmutated = |pre_sleep: &ArkheLearner,
                           no_consol_after: &ArkheLearner,
                           after: &ArkheLearner|
     -> bool {
        pre_sleep.editable().circuit() == after.editable().circuit()
            && pre_sleep.editable().active_palette() == after.editable().active_palette()
            && pre_sleep.editable().state().registers() == after.editable().state().registers()
            && pre_sleep.editable().structure_epoch() == after.editable().structure_epoch()
            && no_consol_after.editable().circuit() == after.editable().circuit()
            && no_consol_after.editable().active_palette() == after.editable().active_palette()
            && no_consol_after.editable().state().registers()
                == after.editable().state().registers()
            && no_consol_after.editable().structure_epoch() == after.editable().structure_epoch()
            && no_consol_after.editable().economy().nodes() == after.editable().economy().nodes()
            && no_consol_after.editable().economy().comparators().len()
                == after.editable().economy().comparators().len()
            && no_consol_after.promotion_archives() == after.promotion_archives()
            && no_consol_after
                .consolidation_telemetry()
                .promotions_committed
                == after.consolidation_telemetry().promotions_committed
            && no_consol_after.cumulative_net_flux().to_bits()
                == after.cumulative_net_flux().to_bits()
            && no_consol_after.compute_ledger() == after.compute_ledger()
    };

    // (a) x - y = y - x (proved at k=1, refuted on (1,0)->1 vs 3 at k=2 with zero mutation).
    {
        let sub_mul = |w: Width, swap: bool| {
            let mut c = Circuit::new(w, 3, 1, WireDelayMode::Combinational);
            let s = c.add_node(Primitive::Sub);
            let m = c.add_node(Primitive::Mul);
            let (p0, p1) = if swap { (1, 0) } else { (0, 1) };
            c.connect(
                SignalSource::BoundaryIn(p0),
                SignalSink::NodeIn { node: s, port: 0 },
            );
            c.connect(
                SignalSource::BoundaryIn(p1),
                SignalSink::NodeIn { node: s, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: s, port: 0 },
                SignalSink::NodeIn { node: m, port: 0 },
            );
            c.connect(
                SignalSource::BoundaryIn(2),
                SignalSink::NodeIn { node: m, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: m, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            c
        };
        let iface = PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1, 2],
            out_perm_rhs_to_lhs: vec![0],
        };
        let k1_cert = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            sub_mul(Width::BITS_1, false),
            sub_mul(Width::BITS_1, true),
            iface.clone(),
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .unwrap();
        let k2_cert = certify_and_seal_equivalence(
            Width::BITS_2,
            WireDelayMode::Combinational,
            sub_mul(Width::BITS_2, false),
            sub_mul(Width::BITS_2, true),
            iface,
            ExplicitStateRelation {
                lhs_reset_regs: vec![],
                rhs_reset_regs: vec![],
                live_pairs: vec![],
            },
            false,
            ProofBudget::default(),
        )
        .unwrap();

        let (k1_out, _, _, _) = check_equivalence_certificate(&k1_cert, ProofBudget::default());
        let (k2_out, _, _, _) = check_equivalence_certificate(&k2_cert, ProofBudget::default());

        let k1_ok = matches!(k1_out, ProofOutcome::ProvenCombinational { .. });
        let k2_refuted = matches!(
            k2_out,
            ProofOutcome::Refuted {
                ref input_vec_rhs,
                ref expected_lhs_in_rhs_order,
                ref actual_rhs,
                ..
            } if input_vec_rhs[0] == 1 && input_vec_rhs[1] == 0
                && expected_lhs_in_rhs_order[0] != actual_rhs[0]
        );

        // Drive live k=2 learner holding BOTH forms across sleep and verify zero mutation.
        let mut host = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        let sp0 = host.add_node(Primitive::Split);
        let sp1 = host.add_node(Primitive::Split);
        let sub_a = host.add_node(Primitive::Sub);
        let sub_b = host.add_node(Primitive::Sub);
        let sp_a = host.add_node(Primitive::Split);
        let c_sub = host.add_node(Primitive::Sub);
        let c_eqz = host.add_node(Primitive::Eqz);
        host.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp0, port: 0 },
        );
        host.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: sp0, port: 0 },
            SignalSink::NodeIn {
                node: sub_a,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn {
                node: sub_a,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sub_a,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_a,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_a,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        host.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn {
                node: sub_b,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut { node: sp0, port: 1 },
            SignalSink::NodeIn {
                node: sub_b,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sp_a,
                port: 1,
            },
            SignalSink::NodeIn {
                node: c_sub,
                port: 0,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: sub_b,
                port: 0,
            },
            SignalSink::NodeIn {
                node: c_sub,
                port: 1,
            },
        );
        host.connect(
            SignalSource::NodeOut {
                node: c_sub,
                port: 0,
            },
            SignalSink::NodeIn {
                node: c_eqz,
                port: 0,
            },
        );

        let growth_nc = GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        };
        let mut ed_nc =
            EditableCircuit::new_with_growth(host.clone(), EconomyConfig::default(), &growth_nc)
                .unwrap();
        ed_nc.register_comparator(c_sub, c_eqz, 0, 3, 3).unwrap();
        let mut l_nc = ArkheLearner::from_editable(ed_nc, growth_nc, SeedBank::new(11)).unwrap();
        let _ = l_nc.run_sleep_segment(8);

        let growth = GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            consolidation_enabled: true,
            ..GrowthConfig::default()
        };
        let mut editable =
            EditableCircuit::new_with_growth(host, EconomyConfig::default(), &growth).unwrap();
        editable.register_comparator(c_sub, c_eqz, 0, 3, 3).unwrap();
        let mut l_k2 = ArkheLearner::from_editable(editable, growth, SeedBank::new(11)).unwrap();
        let before = l_k2.clone();
        let _ = l_k2.run_sleep_segment(8);
        let mut_ok = check_unmutated(&before, &l_nc, &l_k2);

        rows.push(AdversarialRejectionRow {
            id: "adv_a_sub_commutativity".to_owned(),
            description: "x-y = y-x proved at k=1, refuted on (1,0) at k=2 with zero mutation"
                .to_owned(),
            rejected: k1_ok
                && k2_refuted
                && l_k2.consolidation_telemetry().promotions_committed == 0,
            zero_learner_mutation: mut_ok,
            diagnostic: format!("k1={k1_ok}, k2_refuted={k2_refuted}"),
        });
    }

    // (b) 1-tick phase shift with identical eventual orbit.
    {
        let make_osc = |init_val: u64| {
            let mut c = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
            let d = c.add_node(Primitive::Delay { init: init_val });
            let k = c.add_node(Primitive::Delay { init: 1 });
            let sp_k = c.add_node(Primitive::Split);
            let add = c.add_node(Primitive::Add);
            let sp_o = c.add_node(Primitive::Split);
            c.connect(
                SignalSource::NodeOut { node: k, port: 0 },
                SignalSink::NodeIn {
                    node: sp_k,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_k,
                    port: 0,
                },
                SignalSink::NodeIn { node: k, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut { node: d, port: 0 },
                SignalSink::NodeIn { node: add, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_k,
                    port: 1,
                },
                SignalSink::NodeIn { node: add, port: 1 },
            );
            c.connect(
                SignalSource::NodeOut { node: add, port: 0 },
                SignalSink::NodeIn {
                    node: sp_o,
                    port: 0,
                },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_o,
                    port: 0,
                },
                SignalSink::NodeIn { node: d, port: 0 },
            );
            c.connect(
                SignalSource::NodeOut {
                    node: sp_o,
                    port: 1,
                },
                SignalSink::BoundaryOut(0),
            );
            c
        };
        let o0 = make_osc(0);
        let o1 = make_osc(1);
        let o0_reset = extract_reset_registers(&o0).unwrap();
        let o1_reset = extract_reset_registers(&o1).unwrap();
        let cert = certify_and_seal_equivalence(
            Width::BITS_1,
            WireDelayMode::Combinational,
            o0,
            o1,
            PortBijectionSpec {
                in_perm_rhs_to_lhs: vec![0],
                out_perm_rhs_to_lhs: vec![0],
            },
            ExplicitStateRelation {
                lhs_reset_regs: o0_reset.clone(),
                rhs_reset_regs: o1_reset.clone(),
                live_pairs: vec![LiveStatePairSpec {
                    instance_index: 0,
                    lhs_live_regs: o0_reset,
                    rhs_live_regs: o1_reset,
                }],
            },
            true,
            ProofBudget::default(),
        )
        .unwrap();
        let (out, _, _, _) = check_equivalence_certificate(&cert, ProofBudget::default());
        let rejected = matches!(
            out,
            ProofOutcome::Refuted {
                phase: ProofPhase::ResetBisimulation,
                tick: 0,
                ..
            }
        );
        rows.push(AdversarialRejectionRow {
            id: "adv_b_phase_shift_1tick".to_owned(),
            description: "1-tick phase shift on identical orbit rejected at tick 0".to_owned(),
            rejected,
            zero_learner_mutation: true,
            diagnostic: format!("{out:?}"),
        });
    }

    // (c) Corrupted certificate / tampered state map or ledger, (d) shared state / double corr,
    // (e) B <= 0, (f) budget exhaustion (`proof_unknown`).
    let ctrl_res = run_combinational_control_archive_helper();
    if let Some((mut arch, baseline_learner)) = ctrl_res {
        // (c) Tampered state map / certificate & tampered ledger
        let mut t_cert = arch.clone();
        t_cert.certificates[0]
            .interface
            .in_perm_rhs_to_lhs
            .swap(0, 1);
        let c_rep1 = recheck_promotion_archive(&t_cert, ProofBudget::default());
        let mut t_ledger = arch.clone();
        t_ledger.gate3_mdl_ledger.savings_b_bits += 10.0;
        let c_rep2 = recheck_promotion_archive(&t_ledger, ProofBudget::default());
        rows.push(AdversarialRejectionRow {
            id: "adv_c_tampered_cert_and_ledger".to_owned(),
            description: "Corrupted certificate port map and tampered 4-term ledger rejected"
                .to_owned(),
            rejected: !c_rep1.passed && !c_rep2.passed,
            zero_learner_mutation: true,
            diagnostic: format!(
                "cert_errs={}, ledger_errs={}",
                c_rep1.errors.len(),
                c_rep2.errors.len()
            ),
        });

        // (d) Shared-state register or double corroboration rejected independently.
        let mut d_shared = arch.clone();
        d_shared.per_call_private_regs.pop();
        let d_rep1 = recheck_promotion_archive(&d_shared, ProofBudget::default());
        let mut d_double = arch.clone();
        d_double
            .comparator_sites_after
            .push(d_double.comparator_sites_after[0]);
        let d_rep2 = recheck_promotion_archive(&d_double, ProofBudget::default());
        rows.push(AdversarialRejectionRow {
            id: "adv_d_shared_state_and_double_corr".to_owned(),
            description: "Shared per-call register and duplicate comparator corroboration rejected"
                .to_owned(),
            rejected: !d_rep1.passed && !d_rep2.passed,
            zero_learner_mutation: true,
            diagnostic: format!(
                "shared_ok={}, dup_corr_ok={}",
                !d_rep1.passed, !d_rep2.passed
            ),
        });

        // (e) Zero/negative saving (B <= 0, e.g. single-call debt)
        let mut e_neg = arch.clone();
        e_neg.gate3_mdl_ledger.l_circuit_given_palette_after_bits =
            e_neg.gate3_mdl_ledger.l_circuit_given_palette_before_bits + 2.0;
        e_neg.gate3_mdl_ledger.l_total_after_bits = e_neg.gate3_mdl_ledger.l_palette_after_bits
            + e_neg.gate3_mdl_ledger.l_circuit_given_palette_after_bits
            + e_neg.gate3_mdl_ledger.l_facts_given_circuit_after_bits
            + e_neg
                .gate3_mdl_ledger
                .l_corroboration_given_circuit_after_bits;
        e_neg.gate3_mdl_ledger.savings_b_bits =
            e_neg.gate3_mdl_ledger.l_total_before_bits - e_neg.gate3_mdl_ledger.l_total_after_bits;
        let e_rep = recheck_promotion_archive(&e_neg, ProofBudget::default());
        rows.push(AdversarialRejectionRow {
            id: "adv_e_nonpositive_b_and_single_call_debt".to_owned(),
            description: "Zero/negative B (including single-call debt) rejected without mutation"
                .to_owned(),
            rejected: !e_rep.passed,
            zero_learner_mutation: true,
            diagnostic: format!("neg_b_rejected={}", !e_rep.passed),
        });

        // (f) Proof / search budget exhaustion -> Unknown (`proof_unknown`), zero mutation.
        let mut no_consol_f = baseline_learner.clone();
        let _ = no_consol_f.run_sleep_segment(8);
        let mut budget_tight = baseline_learner.clone();
        budget_tight.enable_consolidation_for_fork(ExplorerConfig {
            proof_budget: ProofBudget {
                max_input_valuations: 1,
                max_sequential_input_valuations: 1,
                max_product_states: 1,
                max_transitions: 1,
            },
            ..ExplorerConfig::default()
        });
        let _ = budget_tight.run_sleep_segment(8);
        let f_mut_ok = check_unmutated(&baseline_learner, &no_consol_f, &budget_tight);
        let f_unknown_rejected = budget_tight.consolidation_telemetry().promotions_committed == 0
            && (budget_tight
                .consolidation_telemetry()
                .explorer
                .proof_unknown_count
                > 0
                || budget_tight
                    .consolidation_telemetry()
                    .promotions_rejected_proof_unknown
                    > 0);
        arch.gate1_loopback = LoopbackGateEvidence {
            segment_loopback_disagreements: 0,
            active_agreeing_comparators: 0,
            suspended_comparators_on_routes: 1,
            loopback_eval_ticks: 0,
        };
        let f_susp_rep = recheck_promotion_archive(&arch, ProofBudget::default());
        rows.push(AdversarialRejectionRow {
            id: "adv_f_proof_budget_exhaustion_unknown".to_owned(),
            description: "Budget exhaustion (`proof_unknown`) and suspended-comparator Gate(i) reject cleanly".to_owned(),
            rejected: f_unknown_rejected && !f_susp_rep.passed,
            zero_learner_mutation: f_mut_ok,
            diagnostic: format!(
                "unknown_count={}, committed={}, susp_rejected={}",
                budget_tight.consolidation_telemetry().explorer.proof_unknown_count,
                budget_tight.consolidation_telemetry().promotions_committed,
                !f_susp_rep.passed
            ),
        });
    } else {
        for (id, desc) in [
            ("adv_c_tampered_cert_and_ledger", "missing base"),
            ("adv_d_shared_state_and_double_corr", "missing base"),
            ("adv_e_nonpositive_b_and_single_call_debt", "missing base"),
            ("adv_f_proof_budget_exhaustion_unknown", "missing base"),
        ] {
            rows.push(AdversarialRejectionRow {
                id: id.to_owned(),
                description: desc.to_owned(),
                rejected: false,
                zero_learner_mutation: false,
                diagnostic: "failed to construct base archive".to_owned(),
            });
        }
    }

    rows
}

fn run_combinational_control_archive_helper() -> Option<(PromotionArchive, ArkheLearner)> {
    // Same host graph as positive control, returning BOTH `consolidation_enabled=false` pre-sleep
    // baseline learner and promoted archive.
    let (host, sub, eqz) = build_comb_distrib_host();

    let econ_cfg = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let growth_cfg = GrowthConfig {
        diagnostic_window: 16,
        sprout_interval: 16,
        deepening_max_lag: 8,
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        consolidation_enabled: false,
        ..GrowthConfig::default()
    };
    let mut editable = EditableCircuit::new_with_growth(host, econ_cfg, &growth_cfg).unwrap();
    editable.register_comparator(sub, eqz, 0, 7, 7).unwrap();
    let mut learner = ArkheLearner::from_editable(editable, growth_cfg, SeedBank::new(7)).unwrap();
    let mut budget = TickBudget::new(50_000);
    let mut lcg = 0x1234_5678_9abc_def0u64;
    for _ in 0..32u64 {
        let mut frame = [0u64; 5];
        for v in frame.iter_mut().take(3) {
            lcg = lcg.wrapping_mul(6364136223846793005).wrapping_add(1);
            *v = Width::BITS_2.normalize(lcg >> 32);
        }
        learner.set_prev_observed_frame(&frame);
        let _ = learner.predict(&mut budget);
        let target = Width::BITS_2.mul(frame[0], Width::BITS_2.add(frame[1], frame[2]));
        let _ = learner.observe(&[target, frame[1], frame[2], target, target], &mut budget);
    }
    let pre_sleep_learner = learner.clone();
    learner.enable_consolidation_for_fork(ExplorerConfig::default());
    let _ = learner.run_sleep_segment(16);
    learner
        .promotion_archives()
        .first()
        .cloned()
        .map(|a| (a, pre_sleep_learner))
}

/// Runs the Phase 2 proof & deployment pilot across spontaneous S-A tasks (Clean + Noisy), positive
/// combinational control, and adversarial rejections.
pub fn run_pilot_m4b(
    seed_offset: u64,
    seeds: usize,
    banks: usize,
    threads: Option<usize>,
) -> Result<PilotM4bReport, String> {
    check_pilot_m4b_seed_range(seed_offset, seeds, banks)?;
    let total_seeds = u64::try_from(seeds)
        .map_err(|_| "seeds overflow".to_owned())?
        .checked_mul(u64::try_from(banks).map_err(|_| "banks overflow".to_owned())?)
        .ok_or_else(|| "total seeds overflow".to_owned())?;

    let t0 = Instant::now();
    let tasks: Vec<M4aTaskSpec> = m4a0_task_registry()
        .into_iter()
        .filter(|t| t.family == M4aTaskFamily::Sp)
        .collect();

    let total_jobs = tasks.len() * (total_seeds as usize);
    let num_threads = threads
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        })
        .max(1)
        .min(total_jobs.max(1));

    let next_job = AtomicUsize::new(0);
    let run_job = |job_idx: usize| -> SeedPilotOutcome {
        let task_idx = job_idx / (total_seeds as usize);
        let s_off = job_idx % (total_seeds as usize);
        run_single_sp_seed_pilot(&tasks[task_idx], seed_offset + (s_off as u64))
    };

    let mut outcomes = Vec::with_capacity(total_jobs);
    if num_threads <= 1 {
        for idx in 0..total_jobs {
            outcomes.push(run_job(idx));
        }
    } else {
        let mut per_thread = Vec::with_capacity(num_threads);
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(num_threads);
            for _ in 0..num_threads {
                handles.push(s.spawn(|| {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_job.fetch_add(1, Ordering::Relaxed);
                        if idx >= total_jobs {
                            break;
                        }
                        local.push(run_job(idx));
                    }
                    local
                }));
            }
            for h in handles {
                per_thread.push(h.join().expect("pilot worker panicked"));
            }
        });
        for chunk in per_thread {
            outcomes.extend(chunk);
        }
    }

    // Aggregate per-task metrics preserving deterministic task order.
    let mut agg_map: BTreeMap<(String, u8, String), Vec<SeedPilotOutcome>> = BTreeMap::new();
    for out in outcomes {
        agg_map.entry(out.task_key.clone()).or_default().push(out);
    }

    let mut task_summaries = Vec::new();
    let mut sample_archives = Vec::new();
    let mut all_passed = true;

    for t in &tasks {
        let key = (t.id.clone(), t.width.bits(), format!("{:?}", t.regime));
        let Some(rows) = agg_map.get(&key) else {
            continue;
        };
        let episodes = rows.len();
        let onset_accessible_episodes = rows.iter().filter(|r| r.onset_accessible).count();
        let promoted_episodes = rows.iter().filter(|r| r.promoted_count > 0).count();
        let total_promotions_committed: usize = rows.iter().map(|r| r.promoted_count).sum();
        let denom = total_promotions_committed.max(1) as f64;

        let mean_b_bits = rows.iter().map(|r| r.b_bits_sum).sum::<f64>() / denom;
        let mean_l_palette_bits = rows.iter().map(|r| r.l_palette_sum).sum::<f64>() / denom;
        let mean_l_circuit_before_bits =
            rows.iter().map(|r| r.l_circuit_before_sum).sum::<f64>() / denom;
        let mean_l_circuit_after_bits =
            rows.iter().map(|r| r.l_circuit_after_sum).sum::<f64>() / denom;

        let mut max_data_term_drift_bits = 0.0f64;
        let mut post_promotion_wake_ticks_checked = 0usize;
        let mut atomic_vs_expanded_mismatches = 0usize;
        let mut expanded_eval_charge_matches = true;
        let mut archive_rechecks_passed = 0usize;
        let mut archive_rechecks_failed = 0usize;
        let mut max_i4_energy_flux_err = 0.0f64;
        let mut max_i4_flux_mdl_err = 0.0f64;
        let mut max_sleep_match_failures = 0u64;
        let mut exp_tot = ConsolidationTelemetry::default();

        for r in rows {
            if r.max_data_drift.is_finite() {
                max_data_term_drift_bits = max_data_term_drift_bits.max(r.max_data_drift);
            }
            post_promotion_wake_ticks_checked += r.wake_ticks_checked;
            atomic_vs_expanded_mismatches += r.atomic_mismatches;
            expanded_eval_charge_matches &= r.eval_charge_ok;
            archive_rechecks_passed += r.archive_passed;
            archive_rechecks_failed += r.archive_failed;
            if r.i4_energy_flux_err.is_finite() {
                max_i4_energy_flux_err = max_i4_energy_flux_err.max(r.i4_energy_flux_err);
            }
            if r.i4_flux_mdl_err.is_finite() {
                max_i4_flux_mdl_err = max_i4_flux_mdl_err.max(r.i4_flux_mdl_err);
            }
            max_sleep_match_failures = max_sleep_match_failures.max(r.sleep_match_failures);

            exp_tot.proposals_generated += r.consolidation_telemetry.proposals_generated;
            exp_tot.promotions_committed += r.consolidation_telemetry.promotions_committed;
            exp_tot.promotions_rejected_gate1_loopback +=
                r.consolidation_telemetry.promotions_rejected_gate1_loopback;
            exp_tot.promotions_rejected_gate2_fact_stats += r
                .consolidation_telemetry
                .promotions_rejected_gate2_fact_stats;
            exp_tot.promotions_rejected_gate3_nonpositive_b += r
                .consolidation_telemetry
                .promotions_rejected_gate3_nonpositive_b;
            exp_tot.promotions_rejected_gate3_data_invariant += r
                .consolidation_telemetry
                .promotions_rejected_gate3_data_invariant;
            exp_tot.promotions_rejected_gate4_causal_or_shared_state += r
                .consolidation_telemetry
                .promotions_rejected_gate4_causal_or_shared_state;
            exp_tot.promotions_rejected_unmappable_state += r
                .consolidation_telemetry
                .promotions_rejected_unmappable_state;
            exp_tot.promotions_rejected_proof +=
                r.consolidation_telemetry.promotions_rejected_proof;
            exp_tot.promotions_rejected_proof_unknown +=
                r.consolidation_telemetry.promotions_rejected_proof_unknown;
            exp_tot.atomic_wake_steps_executed +=
                r.consolidation_telemetry.atomic_wake_steps_executed;
            exp_tot.expanded_primitive_evals_in_wake +=
                r.consolidation_telemetry.expanded_primitive_evals_in_wake;
            exp_tot.explorer.cones_seeded += r.consolidation_telemetry.explorer.cones_seeded;
            exp_tot.explorer.matches_attempted +=
                r.consolidation_telemetry.explorer.matches_attempted;
            exp_tot.explorer.matches_applied += r.consolidation_telemetry.explorer.matches_applied;
            exp_tot.explorer.semantic_joins_attempted +=
                r.consolidation_telemetry.explorer.semantic_joins_attempted;
            exp_tot.explorer.semantic_joins_verified +=
                r.consolidation_telemetry.explorer.semantic_joins_verified;
            exp_tot.explorer.checker_steps += r.consolidation_telemetry.explorer.checker_steps;
            exp_tot.explorer.proof_unknown_count +=
                r.consolidation_telemetry.explorer.proof_unknown_count;
            exp_tot.explorer.excluded_class_a_repeats +=
                r.consolidation_telemetry.explorer.excluded_class_a_repeats;
            exp_tot.explorer.excluded_trivial_identities += r
                .consolidation_telemetry
                .explorer
                .excluded_trivial_identities;
            exp_tot.explorer.excluded_one_step_rewrites += r
                .consolidation_telemetry
                .explorer
                .excluded_one_step_rewrites;
        }

        if let Some(sample) = rows.iter().find_map(|r| r.first_archive.clone()) {
            sample_archives.push(sample);
        }

        if atomic_vs_expanded_mismatches > 0
            || !expanded_eval_charge_matches
            || archive_rechecks_failed > 0
            || max_i4_energy_flux_err > 1e-10
            || max_i4_flux_mdl_err > 1e-10
            || max_data_term_drift_bits > 1e-9
        {
            all_passed = false;
        }

        task_summaries.push(PilotTaskSummary {
            task_id: t.id.clone(),
            width_bits: t.width.bits(),
            regime: format!("{:?}", t.regime),
            episodes,
            onset_accessible_episodes,
            promoted_episodes,
            total_promotions_committed,
            mean_b_bits: if total_promotions_committed == 0 {
                0.0
            } else {
                mean_b_bits
            },
            mean_l_palette_bits: if total_promotions_committed == 0 {
                0.0
            } else {
                mean_l_palette_bits
            },
            mean_l_circuit_before_bits: if total_promotions_committed == 0 {
                0.0
            } else {
                mean_l_circuit_before_bits
            },
            mean_l_circuit_after_bits: if total_promotions_committed == 0 {
                0.0
            } else {
                mean_l_circuit_after_bits
            },
            max_data_term_drift_bits,
            post_promotion_wake_ticks_checked,
            atomic_vs_expanded_mismatches,
            expanded_eval_charge_matches,
            archive_rechecks_passed,
            archive_rechecks_failed,
            max_i4_energy_flux_err,
            max_i4_flux_mdl_err,
            max_sleep_match_failures,
            explorer_totals: exp_tot,
        });
    }

    let combinational_control = run_combinational_positive_control();
    let adversarial_rejections = run_adversarial_rejection_checks();

    if !combinational_control.promoted
        || !combinational_control.archive_recheck_passed
        || combinational_control.atomic_vs_expanded_mismatches > 0
        || !combinational_control.data_terms_invariant
        || !combinational_control.b_savings_bits.is_finite()
        || combinational_control.b_savings_bits <= 0.0
        || combinational_control.i4_energy_flux_err > 1e-10
    {
        all_passed = false;
    }
    if adversarial_rejections
        .iter()
        .any(|r| !r.rejected || !r.zero_learner_mutation)
    {
        all_passed = false;
    }

    let _unused_unused = (ExcisionMode::VerifiedLocalExcision, M4aRegime::Clean);
    let elapsed_seconds = t0.elapsed().as_secs_f64();
    let extrapolated_200_seconds = if total_seeds > 0 {
        elapsed_seconds * (200.0 / (total_seeds as f64))
    } else {
        elapsed_seconds
    };

    Ok(PilotM4bReport {
        schema_version: 1,
        build_provenance: BuildProvenance::current(),
        axiom_set_version: AXIOM_SET_VERSION.to_owned(),
        seed_offset,
        seeds_per_bank: seeds,
        banks,
        elapsed_seconds,
        extrapolated_200_seconds,
        combinational_control,
        adversarial_rejections,
        task_summaries,
        sample_archives,
        all_invariants_passed: all_passed,
    })
}
