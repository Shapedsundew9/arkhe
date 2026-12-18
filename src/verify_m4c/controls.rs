//! Shared canonical `G4C.2` embedded controls for `verify-m4c` and `tests/m4c_pilot.rs`.
//!
//! Covers:
//! 1. Archived M4b witness (`m4b_f0f7c250777c612d`) recheck + wake speedup + conservation control.
//! 2. Level-2 cross-family composition, sleep promotion, and re-transfer control.
//! 3. Adversarial zero-mutation rejections (`adv_1`..`adv_6`).
//! 4. `DR #61` `ProvenIsomorphic` tamper-rejection controls (`dr61_tamper_1`..`dr61_tamper_5`).

use serde::{Deserialize, Serialize};

use crate::baselines::PredictorBaseline;
use crate::env::{
    FiniteStateGenerator, FiniteStateSpec, NoiseModel, NoisyEnvironment, SpecExportError,
};
use crate::harness::study::m4c_unbounded_tick_budget;
use crate::metrics::mdl::{AxiomLibrary, HierarchicalMacroBody};
use crate::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use crate::rng::SeedBank;
use crate::structural::egraph::ExplorerConfig;
use crate::structural::growth::GrowthConfig;
use crate::structural::promotion::{PromotionSegmentContext, evaluate_charter_43_promotion};
use crate::structural::proof_checker::{
    ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget, ProofOutcome,
    certify_and_seal_equivalence_with_isomorphism, check_equivalence_certificate,
    compute_latency_spec, extract_reset_registers, verify_axiom_library,
    verify_palette_circuit_disjoint_call_registers,
};
use crate::structural::sleep::{
    FactBuffer, SleepSchedule, run_wake_sleep_episode, verify_epistemic_mdl_conservation,
};
use crate::structural::{ArkheLearner, ConsolidationTelemetry, EconomyConfig, EditableCircuit};
use crate::substrate::{
    Circuit, Edge, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};
use crate::verify_m4b::proof::recheck_promotion_archive;

const M4B_WITNESS_JSON: &str =
    include_str!("../../docs/evidence/m4b/reusable_axiom_m4b_witness.json");

/// Result of one embedded `G4C.2` control check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct M4cControlCheck {
    pub id: String,
    pub description: String,
    pub passed: bool,
    pub detail: String,
}

/// Complete summary of all `G4C.2` embedded controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct M4cControlsSummary {
    pub all_passed: bool,
    pub m4b_witness_control: M4cControlCheck,
    pub level2_composition_control: M4cControlCheck,
    pub adversarial_rejections: Vec<M4cControlCheck>,
    pub dr61_tamper_checks: Vec<M4cControlCheck>,
}

fn editable_matches(before: &EditableCircuit, after: &EditableCircuit) -> bool {
    before.circuit() == after.circuit()
        && before.active_palette() == after.active_palette()
        && before.axiom_library() == after.axiom_library()
        && before.state().registers() == after.state().registers()
        && before.structure_epoch() == after.structure_epoch()
        && before.economy().nodes() == after.economy().nodes()
        && before.economy().comparators().len() == after.economy().comparators().len()
        && before.atomic_vs_expanded_mismatches() == after.atomic_vs_expanded_mismatches()
}

fn learner_matches(before: &ArkheLearner, after: &ArkheLearner) -> bool {
    editable_matches(before.editable(), after.editable())
        && before.promotion_archives() == after.promotion_archives()
        && before.consolidation_telemetry().promotions_committed
            == after.consolidation_telemetry().promotions_committed
        && before.m4c_telemetry().level2_promotions_committed
            == after.m4c_telemetry().level2_promotions_committed
        && (before.cumulative_net_flux() - after.cumulative_net_flux()).abs() <= 1e-12
        && (before.cumulative_energy_endowed() - after.cumulative_energy_endowed()).abs() <= 1e-12
        && (before.cumulative_energy_pruned() - after.cumulative_energy_pruned()).abs() <= 1e-12
        && before.compute_ledger() == after.compute_ledger()
}

fn macro_two_tap_delay_sum(width: Width) -> MacroDef {
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::delay_zero());
    let s1 = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::delay_zero());
    let add = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "m4c_two_tap_sum".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn macro_lag1_plus_eqz_lag3(width: Width, use_sub: bool) -> MacroDef {
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let s1 = body.add_node(Primitive::Split);
    let d1 = body.add_node(Primitive::delay_zero());
    let d2 = body.add_node(Primitive::delay_zero());
    let eqz = body.add_node(Primitive::Eqz);
    let op = body.add_node(if use_sub {
        Primitive::Sub
    } else {
        Primitive::Add
    });
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: op, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::NodeIn { node: op, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: op, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: if use_sub {
            "m4c_lag1_sub_eqz_lag3".to_owned()
        } else {
            "m4c_lag1_add_eqz_lag3".to_owned()
        },
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn macro_two_tap_eqz_delay_sum(width: Width) -> MacroDef {
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::delay_zero());
    let s1 = body.add_node(Primitive::Split);
    let d2 = body.add_node(Primitive::delay_zero());
    let eqz = body.add_node(Primitive::Eqz);
    let add = body.add_node(Primitive::Add);
    body.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "m4c_two_tap_eqz_sum".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn step_lfsr(state: &mut u32, bits: u32, mask: u32) -> u64 {
    let feedback = (*state >> (bits - 1)) & 1;
    let tap = ((*state & mask).count_ones()) & 1;
    *state = ((*state << 1) | (feedback ^ tap)) & ((1u32 << bits) - 1);
    if *state == 0 {
        *state = 1;
    }
    u64::from(*state & 1)
}

#[derive(Clone, Debug)]
struct WitnessParityTargetGen {
    lfsr0: u32,
    lfsr1: u32,
    ch0_hist: [u64; 4],
}

impl WitnessParityTargetGen {
    fn new() -> Self {
        Self {
            lfsr0: 0b101_1011,
            lfsr1: 0b1_0101,
            ch0_hist: [0; 4],
        }
    }
}

impl FiniteStateGenerator for WitnessParityTargetGen {
    fn name(&self) -> &str {
        "m4b_witness_parity_target"
    }

    fn width(&self) -> Width {
        Width::BITS_1
    }

    fn channels(&self) -> u16 {
        3
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        let y = self.ch0_hist[3] ^ u64::from(self.lfsr1 & 1);
        let d0 = step_lfsr(&mut self.lfsr0, 7, 0b000_0001);
        let d1 = step_lfsr(&mut self.lfsr1, 5, 0b00100);
        out[0] = d0;
        out[1] = d1;
        out[2] = y;
        self.ch0_hist = [d0, self.ch0_hist[0], self.ch0_hist[1], self.ch0_hist[2]];
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        Err(SpecExportError::StateSpaceTooLarge {
            estimated_states: 1u128 << 16,
            limit: 1024,
        })
    }
}

fn run_wake_until_lock(
    learner: &mut ArkheLearner,
    generator: &mut WitnessParityTargetGen,
    horizon: u64,
    w_diag: usize,
) -> Option<u64> {
    let mut budget = m4c_unbounded_tick_budget();
    let mut frame = vec![0u64; 3];
    let mut clean_streak = 0usize;
    let mut t_lock = None;
    for t in 1..=horizon {
        let pred = learner.predict(&mut budget);
        generator.next_clean_frame(&mut frame);
        let _ = learner.observe(&frame, &mut budget);
        let port_driven = learner
            .editable()
            .circuit()
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(2));
        if port_driven && pred[2] == frame[2] {
            clean_streak += 1;
            if clean_streak >= w_diag && t_lock.is_none() {
                t_lock = Some(t);
            }
        } else {
            clean_streak = 0;
        }
    }
    t_lock
}

/// Canonical M4b witness (`m4b_f0f7c250777c612d`) archive recheck + wake-speedup control.
#[must_use]
pub fn run_m4b_witness_control() -> M4cControlCheck {
    let archive: crate::structural::PromotionArchive = match serde_json::from_str(M4B_WITNESS_JSON)
    {
        Ok(a) => a,
        Err(err) => {
            return M4cControlCheck {
                id: "m4b_witness_m4b_f0f7c250777c612d".to_owned(),
                description: "Archived M4b witness recheck and wake speedup control".to_owned(),
                passed: false,
                detail: format!("witness parse error: {err}"),
            };
        }
    };
    if archive.macro_def.name != "m4b_f0f7c250777c612d" {
        return M4cControlCheck {
            id: "m4b_witness_m4b_f0f7c250777c612d".to_owned(),
            description: "Archived M4b witness recheck and wake speedup control".to_owned(),
            passed: false,
            detail: format!("unexpected macro name {}", archive.macro_def.name),
        };
    }
    let recheck = recheck_promotion_archive(&archive, ProofBudget::default());
    if !recheck.passed || !recheck.errors.is_empty() {
        return M4cControlCheck {
            id: "m4b_witness_m4b_f0f7c250777c612d".to_owned(),
            description: "Archived M4b witness recheck and wake speedup control".to_owned(),
            passed: false,
            detail: format!("archive recheck failed: {:?}", recheck.errors),
        };
    }

    let expanded_node_count = archive.macro_def.body.node_count() as u64;
    let econ = EconomyConfig {
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let w_diag = 32usize;
    let growth_transfer = GrowthConfig {
        diagnostic_window: w_diag,
        sprout_interval: 8,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let growth_scratch = GrowthConfig {
        diagnostic_window: w_diag,
        sprout_interval: 8,
        palette_transfer_enabled: false,
        ..GrowthConfig::default()
    };

    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    if let Err(err) =
        lib.push_verified_level1(archive.macro_def.clone(), Some("m4b_witness".to_owned()), 0)
    {
        return M4cControlCheck {
            id: "m4b_witness_m4b_f0f7c250777c612d".to_owned(),
            description: "Archived M4b witness recheck and wake speedup control".to_owned(),
            passed: false,
            detail: format!("push_verified_level1 failed: {err}"),
        };
    }

    let mut transfer = ArkheLearner::new_with_transferred_palette(
        Width::BITS_1,
        3,
        WireDelayMode::Combinational,
        econ,
        growth_transfer,
        SeedBank::new(41),
        lib,
    )
    .expect("transfer learner initializes cleanly");
    transfer.enable_epistemic_audit();

    let mut scratch = ArkheLearner::new_with_config(
        Width::BITS_1,
        3,
        WireDelayMode::Combinational,
        econ,
        growth_scratch,
        SeedBank::new(41),
    )
    .expect("scratch learner initializes cleanly");
    scratch.enable_epistemic_audit();

    let horizon = 256u64;
    let mut gen_t = WitnessParityTargetGen::new();
    let mut gen_s = WitnessParityTargetGen::new();
    let t_lock_transfer = run_wake_until_lock(&mut transfer, &mut gen_t, horizon, w_diag);
    let t_lock_scratch = run_wake_until_lock(&mut scratch, &mut gen_s, horizon, w_diag);

    let tel = transfer.m4c_telemetry();
    let audit_t = transfer.take_epistemic_audit().expect("transfer audit");
    let report_t = verify_epistemic_mdl_conservation(&audit_t, &transfer, horizon);
    let audit_s = scratch.take_epistemic_audit().expect("scratch audit");
    let report_s = verify_epistemic_mdl_conservation(&audit_s, &scratch, horizon);

    let speedup_ok =
        t_lock_transfer.is_some_and(|t_tr| t_lock_scratch.is_none_or(|t_sc| t_tr < t_sc));
    let cons_ok = report_t.flux_mdl_err_bits_per_symbol <= 1e-11
        && report_t.energy_flux_err_bits_per_symbol <= 1e-11
        && report_s.flux_mdl_err_bits_per_symbol <= 1e-11
        && report_s.energy_flux_err_bits_per_symbol <= 1e-11;
    let passed = tel.macro_sprout_accepted >= 1
        && tel.target_wake_macro_calls >= 1
        && tel.macro_candidate_evals >= expanded_node_count
        && speedup_ok
        && transfer.editable().atomic_vs_expanded_mismatches() == 0
        && transfer.telemetry().sprout_blocked_max_nodes == 0
        && scratch.telemetry().sprout_blocked_max_nodes == 0
        && cons_ok;

    M4cControlCheck {
        id: "m4b_witness_m4b_f0f7c250777c612d".to_owned(),
        description: "Archived M4b witness recheck and wake speedup control".to_owned(),
        passed,
        detail: format!(
            "recheck=true, t_tr={t_lock_transfer:?}, t_sc={t_lock_scratch:?}, sprout={}, calls={}, cand_evals={}/{}, atom_mis={}",
            tel.macro_sprout_accepted,
            tel.target_wake_macro_calls,
            tel.macro_candidate_evals,
            expanded_node_count,
            transfer.editable().atomic_vs_expanded_mismatches(),
        ),
    }
}

#[derive(Clone, Debug)]
struct Level2CompositeGen {
    width: Width,
    rng: u64,
    hist: [[u64; 3]; 6],
}

impl Level2CompositeGen {
    fn new(width: Width) -> Self {
        Self {
            width,
            rng: 0x9E37_79B9_7F4A_7C15,
            hist: [[0; 3]; 6],
        }
    }

    fn next_step_val(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        self.width.normalize(x)
    }
}

impl FiniteStateGenerator for Level2CompositeGen {
    fn name(&self) -> &str {
        "m4c_level2_composite_control"
    }

    fn width(&self) -> Width {
        self.width
    }

    fn channels(&self) -> u16 {
        9
    }

    fn reset(&mut self) {
        *self = Self::new(self.width);
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        let m1_a = self
            .width
            .add(self.hist[0][0], self.width.eqz(self.hist[0][2]));
        let m2_a = self
            .width
            .sub(self.hist[1][0], self.width.eqz(self.hist[1][2]));
        let m1_b = self
            .width
            .add(self.hist[2][0], self.width.eqz(self.hist[2][2]));
        let m2_b = self
            .width
            .sub(self.hist[3][0], self.width.eqz(self.hist[3][2]));
        let m1_c = self
            .width
            .add(self.hist[4][0], self.width.eqz(self.hist[4][2]));
        let m2_c = self
            .width
            .sub(self.hist[5][0], self.width.eqz(self.hist[5][2]));
        out[6] = self.width.add(m1_a, m2_a);
        out[7] = self.width.add(m1_b, m2_b);
        out[8] = self.width.add(m1_c, m2_c);

        for (ch, out_slot) in out.iter_mut().enumerate().take(6) {
            let v = self.next_step_val();
            *out_slot = v;
            self.hist[ch] = [v, self.hist[ch][0], self.hist[ch][1]];
        }
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        Err(SpecExportError::StateSpaceTooLarge {
            estimated_states: 1u128 << 64,
            limit: 1024,
        })
    }
}

/// Canonical Level-2 cross-family composition, sleep promotion, and third-learner re-transfer control.
#[must_use]
pub fn run_level2_composition_control() -> M4cControlCheck {
    let width = Width::BITS_2;
    let econ = EconomyConfig {
        juvenile_ticks: 32,
        ..EconomyConfig::default()
    };
    let growth = GrowthConfig {
        diagnostic_window: 32,
        sprout_interval: 8,
        sleep_schedule: SleepSchedule::ConsistencyOnly,
        consolidation_enabled: true,
        palette_transfer_enabled: true,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        ..GrowthConfig::default()
    };

    let m1 = macro_lag1_plus_eqz_lag3(width, false);
    let m2 = macro_lag1_plus_eqz_lag3(width, true);
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(m1, Some("source_a".to_owned()), 0)
        .expect("source_a Level-1 macro validates");
    lib.push_verified_level1(m2, Some("source_b".to_owned()), 0)
        .expect("source_b Level-1 macro validates");

    let mut learner = ArkheLearner::new_with_transferred_palette(
        width,
        9,
        WireDelayMode::Combinational,
        econ,
        growth,
        SeedBank::new(93),
        lib,
    )
    .expect("composite learner initializes");
    learner.enable_epistemic_audit();

    let mut env = NoisyEnvironment::new(
        Level2CompositeGen::new(width),
        NoiseModel::None,
        SeedBank::new(94),
    )
    .expect("Level-2 composite env");

    let horizon = 1_024u64;
    let report = run_wake_sleep_episode(&mut learner, &mut env, horizon, 0, u64::MAX);
    let m4c = learner.m4c_telemetry();
    let fams = learner
        .editable()
        .axiom_library()
        .active_distinct_source_families();
    let lib_ok = learner
        .editable()
        .axiom_library()
        .validate_acyclic()
        .is_ok()
        && verify_axiom_library(learner.editable().axiom_library(), ProofBudget::default()).is_ok();
    let pc_ok = learner
        .editable()
        .active_palette()
        .is_some_and(|pc| verify_palette_circuit_disjoint_call_registers(pc).is_ok());
    let arch_ok = learner.promotion_archives().last().is_some_and(|a| {
        a.gate3_mdl_ledger.savings_b_bits > 0.0 && a.gate3_mdl_ledger.data_terms_invariant
    });

    let audit = learner.take_epistemic_audit().expect("Level-2 audit");
    let i4 = verify_epistemic_mdl_conservation(
        &audit,
        &learner,
        learner.compute_ledger().total_substrate_ticks(),
    );
    let cons_ok =
        i4.flux_mdl_err_bits_per_symbol <= 1e-11 && i4.energy_flux_err_bits_per_symbol <= 1e-11;

    let exported = learner.export_verified_axiom_library(None);
    let reimport_ok = exported.max_reuse_depth() >= 2
        && verify_axiom_library(&exported, ProofBudget::default()).is_ok()
        && ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig {
                palette_transfer_enabled: true,
                ..GrowthConfig::default()
            },
            SeedBank::new(95),
            exported,
        )
        .is_ok_and(|third| {
            verify_axiom_library(third.editable().axiom_library(), ProofBudget::default()).is_ok()
                && third.editable().axiom_library().max_reuse_depth() >= 2
        });

    let passed = report.sleep_telemetry.sleep_segments_executed >= 1
        && fams >= 2
        && m4c.target_wake_macro_calls >= 2
        && m4c.level2_promotions_committed >= 1
        && m4c.max_reuse_depth >= 2
        && learner.editable().axiom_library().max_reuse_depth() >= 2
        && lib_ok
        && pc_ok
        && learner.editable().atomic_vs_expanded_mismatches() == 0
        && learner.telemetry().sprout_blocked_max_nodes == 0
        && arch_ok
        && cons_ok
        && reimport_ok;

    M4cControlCheck {
        id: "level2_cross_family_composition".to_owned(),
        description: "Level-2 cross-family composition, sleep promotion, and re-transfer control"
            .to_owned(),
        passed,
        detail: format!(
            "sleep_segs={}, fams={fams}, calls={}, l2_prom={}, depth={}, lib_ok={lib_ok}, pc_ok={pc_ok}, reimport_ok={reimport_ok}",
            report.sleep_telemetry.sleep_segments_executed,
            m4c.target_wake_macro_calls,
            m4c.level2_promotions_committed,
            m4c.max_reuse_depth,
        ),
    }
}

#[path = "controls_adversarial.rs"]
mod controls_adversarial;

pub use controls_adversarial::run_adversarial_adv1_through_adv6;

fn build_sub_delay_pair(width: Width, wire_delay: WireDelayMode) -> (Circuit, Circuit) {
    let mut lhs = Circuit::new(width, 2, 1, wire_delay);
    let l_sub = lhs.add_node(Primitive::Sub);
    let l_dly = lhs.add_node(Primitive::Delay { init: 1 });
    lhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: l_dly,
            port: 0,
        },
    );
    lhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: l_sub,
            port: 0,
        },
    );
    lhs.connect(
        SignalSource::NodeOut {
            node: l_dly,
            port: 0,
        },
        SignalSink::NodeIn {
            node: l_sub,
            port: 1,
        },
    );
    lhs.connect(
        SignalSource::NodeOut {
            node: l_sub,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let mut rhs = Circuit::new(width, 2, 1, wire_delay);
    let r_sub = rhs.add_node(Primitive::Sub);
    let r_dly = rhs.add_node(Primitive::Delay { init: 1 });
    rhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: r_dly,
            port: 0,
        },
    );
    rhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: r_sub,
            port: 0,
        },
    );
    rhs.connect(
        SignalSource::NodeOut {
            node: r_dly,
            port: 0,
        },
        SignalSink::NodeIn {
            node: r_sub,
            port: 1,
        },
    );
    rhs.connect(
        SignalSource::NodeOut {
            node: r_sub,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    (lhs, rhs)
}

fn build_two_delay_permuted_pair(width: Width) -> (Circuit, Circuit, PortBijectionSpec) {
    let mut lhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let ld0 = lhs.add_node(Primitive::Delay { init: 1 });
    let ld1 = lhs.add_node(Primitive::Delay { init: 3 });
    let ladd = lhs.add_node(Primitive::Add);
    lhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: ld0, port: 0 },
    );
    lhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: ld1, port: 0 },
    );
    lhs.connect(
        SignalSource::NodeOut { node: ld0, port: 0 },
        SignalSink::NodeIn {
            node: ladd,
            port: 0,
        },
    );
    lhs.connect(
        SignalSource::NodeOut { node: ld1, port: 0 },
        SignalSink::NodeIn {
            node: ladd,
            port: 1,
        },
    );
    lhs.connect(
        SignalSource::NodeOut {
            node: ladd,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let mut rhs = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let rd1 = rhs.add_node(Primitive::Delay { init: 3 });
    let rd0 = rhs.add_node(Primitive::Delay { init: 1 });
    let radd = rhs.add_node(Primitive::Add);
    rhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: rd1, port: 0 },
    );
    rhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: rd0, port: 0 },
    );
    rhs.connect(
        SignalSource::NodeOut { node: rd0, port: 0 },
        SignalSink::NodeIn {
            node: radd,
            port: 0,
        },
    );
    rhs.connect(
        SignalSource::NodeOut { node: rd1, port: 0 },
        SignalSink::NodeIn {
            node: radd,
            port: 1,
        },
    );
    rhs.connect(
        SignalSource::NodeOut {
            node: radd,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let iface = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![1, 0],
        out_perm_rhs_to_lhs: vec![0],
    };
    (lhs, rhs, iface)
}

/// Runs the 5 `DR #61` `ProvenIsomorphic` tamper-rejection checks (`dr61_tamper_1..5`).
#[must_use]
pub fn run_dr61_tamper_checks() -> Vec<M4cControlCheck> {
    // 1. Mutated Primitive + mutated Delay.init.
    let (lhs1, rhs1) = build_sub_delay_pair(Width::BITS_2, WireDelayMode::Combinational);
    let iface1 = PortBijectionSpec {
        in_perm_rhs_to_lhs: vec![1, 0],
        out_perm_rhs_to_lhs: vec![0],
    };
    let cert1 = certify_and_seal_equivalence_with_isomorphism(
        Width::BITS_2,
        WireDelayMode::Combinational,
        lhs1,
        rhs1,
        iface1,
        ExplicitStateRelation {
            lhs_reset_regs: vec![1],
            rhs_reset_regs: vec![1],
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![2],
                rhs_live_regs: vec![2],
            }],
        },
        true,
        ProofBudget::default(),
        true,
        None,
    )
    .expect("cert1");

    let mut tampered_prim = cert1.clone();
    let mut mutated_rhs = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let r_add = mutated_rhs.add_node(Primitive::Add);
    let r_dly = mutated_rhs.add_node(Primitive::Delay { init: 1 });
    mutated_rhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: r_dly,
            port: 0,
        },
    );
    mutated_rhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: r_add,
            port: 0,
        },
    );
    mutated_rhs.connect(
        SignalSource::NodeOut {
            node: r_dly,
            port: 0,
        },
        SignalSink::NodeIn {
            node: r_add,
            port: 1,
        },
    );
    mutated_rhs.connect(
        SignalSource::NodeOut {
            node: r_add,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    tampered_prim.rhs_body = mutated_rhs;
    let t1_prim = matches!(
        check_equivalence_certificate(&tampered_prim, ProofBudget::default()).0,
        ProofOutcome::Incompatible { .. }
    );

    let mut tampered_init = cert1.clone();
    let set_ok = tampered_init.rhs_body.set_delay_init(NodeId(1), 3);
    tampered_init.state_relation.rhs_reset_regs = vec![3];
    let t1_init = set_ok
        && matches!(
            check_equivalence_certificate(&tampered_init, ProofBudget::default()).0,
            ProofOutcome::Incompatible { .. }
        );
    let c1 = M4cControlCheck {
        id: "dr61_tamper_1".to_owned(),
        description: "Rejects mutated Primitive and mutated Delay.init".to_owned(),
        passed: cert1.outcome.is_proven() && t1_prim && t1_init,
        detail: format!("prim={t1_prim}, init={t1_init}"),
    };

    // 2. Swapped Sub input ports.
    let mut swapped = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
    let s_sub = swapped.add_node(Primitive::Sub);
    let s_dly = swapped.add_node(Primitive::Delay { init: 1 });
    swapped.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: s_dly,
            port: 0,
        },
    );
    swapped.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: s_sub,
            port: 1,
        },
    );
    swapped.connect(
        SignalSource::NodeOut {
            node: s_dly,
            port: 0,
        },
        SignalSink::NodeIn {
            node: s_sub,
            port: 0,
        },
    );
    swapped.connect(
        SignalSource::NodeOut {
            node: s_sub,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    let mut tampered_swap = cert1;
    tampered_swap.rhs_body = swapped;
    let t2 = matches!(
        check_equivalence_certificate(&tampered_swap, ProofBudget::default()).0,
        ProofOutcome::Incompatible { .. }
    );
    let c2 = M4cControlCheck {
        id: "dr61_tamper_2".to_owned(),
        description: "Rejects swapped Sub input ports".to_owned(),
        passed: t2,
        detail: format!("swapped_sub={t2}"),
    };

    // 3. Mutated TicksPerHop edge.hops.
    let mut lhs3 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
    let l3_eqz = lhs3.add_node(Primitive::Eqz);
    lhs3.connect_hops(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: l3_eqz,
            port: 0,
        },
        2,
    );
    lhs3.connect_hops(
        SignalSource::NodeOut {
            node: l3_eqz,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
        1,
    );
    let mut rhs3 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
    let r3_eqz = rhs3.add_node(Primitive::Eqz);
    rhs3.connect_hops(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: r3_eqz,
            port: 0,
        },
        2,
    );
    rhs3.connect_hops(
        SignalSource::NodeOut {
            node: r3_eqz,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
        1,
    );
    let cert3 = certify_and_seal_equivalence_with_isomorphism(
        Width::BITS_2,
        WireDelayMode::TicksPerHop,
        lhs3.clone(),
        rhs3,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: extract_reset_registers(&lhs3).expect("lhs3 reset"),
            rhs_reset_regs: extract_reset_registers(&lhs3).expect("rhs3 reset"),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![1, 0, 2],
                rhs_live_regs: vec![1, 0, 2],
            }],
        },
        true,
        ProofBudget::default(),
        true,
        None,
    )
    .expect("cert3");
    let mut tampered_rhs3 = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
    let tr_eqz = tampered_rhs3.add_node(Primitive::Eqz);
    tampered_rhs3.connect_hops(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: tr_eqz,
            port: 0,
        },
        3,
    );
    tampered_rhs3.connect_hops(
        SignalSource::NodeOut {
            node: tr_eqz,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
        1,
    );
    let mut tampered3 = cert3.clone();
    tampered3.latency = compute_latency_spec(&lhs3, &tampered_rhs3).expect("latency");
    tampered3.state_relation.rhs_reset_regs =
        extract_reset_registers(&tampered_rhs3).expect("tampered reset");
    tampered3.state_relation.live_pairs[0].rhs_live_regs = vec![1, 0, 0, 2];
    tampered3.rhs_body = tampered_rhs3;
    let t3 = matches!(cert3.outcome, ProofOutcome::ProvenIsomorphic { .. })
        && matches!(
            check_equivalence_certificate(&tampered3, ProofBudget::default()).0,
            ProofOutcome::Incompatible { .. }
        );
    let c3 = M4cControlCheck {
        id: "dr61_tamper_3".to_owned(),
        description: "Rejects mutated TicksPerHop edge.hops".to_owned(),
        passed: t3,
        detail: format!("ticks_per_hop={t3}"),
    };

    // 4 & 5. Tampered node_perm_rhs_to_lhs / PortBijectionSpec and mismatched live_pairs under pi_R.
    let (lhs4, rhs4, iface4) = build_two_delay_permuted_pair(Width::BITS_2);
    let cert4 = certify_and_seal_equivalence_with_isomorphism(
        Width::BITS_2,
        WireDelayMode::Combinational,
        lhs4.clone(),
        rhs4.clone(),
        iface4,
        ExplicitStateRelation {
            lhs_reset_regs: extract_reset_registers(&lhs4).expect("lhs4 reset"),
            rhs_reset_regs: extract_reset_registers(&rhs4).expect("rhs4 reset"),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![1, 3],
                rhs_live_regs: vec![3, 1],
            }],
        },
        true,
        ProofBudget::default(),
        true,
        None,
    )
    .expect("cert4");

    let mut missing_perm = cert4.clone();
    missing_perm.node_perm_rhs_to_lhs = None;
    let mut dup_perm = cert4.clone();
    dup_perm.node_perm_rhs_to_lhs = Some(vec![0, 0, 2]);
    let mut swapped_perm = cert4.clone();
    swapped_perm.node_perm_rhs_to_lhs = Some(vec![0, 1, 2]);
    let mut bad_iface = cert4.clone();
    bad_iface.interface.in_perm_rhs_to_lhs = vec![0, 1];

    let t4 = !check_equivalence_certificate(&missing_perm, ProofBudget::default())
        .0
        .is_proven()
        && !check_equivalence_certificate(&dup_perm, ProofBudget::default())
            .0
            .is_proven()
        && !check_equivalence_certificate(&swapped_perm, ProofBudget::default())
            .0
            .is_proven()
        && !check_equivalence_certificate(&bad_iface, ProofBudget::default())
            .0
            .is_proven();
    let c4 = M4cControlCheck {
        id: "dr61_tamper_4".to_owned(),
        description: "Rejects tampered node_perm_rhs_to_lhs and PortBijectionSpec".to_owned(),
        passed: t4,
        detail: format!("perm_and_iface={t4}"),
    };

    let mut bad_live = cert4.clone();
    bad_live.state_relation.live_pairs[0].lhs_live_regs = vec![3, 1];
    let mut empty_live = cert4;
    empty_live.state_relation.live_pairs.clear();
    let t5 = matches!(
        check_equivalence_certificate(&bad_live, ProofBudget::default()).0,
        ProofOutcome::Incompatible { .. }
    ) && matches!(
        check_equivalence_certificate(&empty_live, ProofBudget::default()).0,
        ProofOutcome::Incompatible { .. }
    );
    let c5 = M4cControlCheck {
        id: "dr61_tamper_5".to_owned(),
        description: "Rejects mismatched or empty live_pairs under pi_R".to_owned(),
        passed: t5,
        detail: format!("live_pairs={t5}"),
    };

    vec![c1, c2, c3, c4, c5]
}

/// Runs all embedded `G4C.2` controls.
#[must_use]
pub fn run_m4c_embedded_controls() -> M4cControlsSummary {
    let m4b_witness_control = run_m4b_witness_control();
    let level2_composition_control = run_level2_composition_control();
    let adversarial_rejections = run_adversarial_adv1_through_adv6();
    let dr61_tamper_checks = run_dr61_tamper_checks();

    let all_passed = m4b_witness_control.passed
        && level2_composition_control.passed
        && adversarial_rejections.iter().all(|c| c.passed)
        && dr61_tamper_checks.iter().all(|c| c.passed);

    M4cControlsSummary {
        all_passed,
        m4b_witness_control,
        level2_composition_control,
        adversarial_rejections,
        dr61_tamper_checks,
    }
}
