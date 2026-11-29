//! M4b positive and adversarial proof and deployment controls.
//!
//! Exercises full end-to-end S-A sleep macro discovery, independent proof verification
//! (`check_equivalence_certificate`), 4-term MDL consolidation (`B > 0`), atomic wake macro
//! execution with per-call private registers & expanded-primitive eval charges, exact per-tick
//! equivalence to `expand_macros_to_primitives`, `I4` conservation, and independent archive
//! replay (`recheck_promotion_archive`) and adversarial zero-mutation rejections.

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::metrics::expand_macros_to_primitives;
use crate::rng::SeedBank;
use crate::structural::egraph::ExplorerConfig;
use crate::structural::growth::GrowthConfig;
use crate::structural::proof_checker::{
    ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget, ProofOutcome,
    ProofPhase, certify_and_seal_equivalence, check_equivalence_certificate,
    extract_reset_registers,
};
use crate::structural::sleep::{SleepSchedule, verify_epistemic_mdl_conservation};
use crate::structural::{ArkheLearner, EconomyConfig, EditableCircuit, PromotionArchive};
use crate::substrate::{
    Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};
use crate::verify_m4b::proof::{LoopbackGateEvidence, recheck_promotion_archive};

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
