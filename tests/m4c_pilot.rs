use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::env::{
    FiniteStateGenerator, FiniteStateSpec, GeneratorConfig, MultiChannelProductGenerator,
    NoiseModel, NoisyEnvironment, SpecExportError,
};
use arkhe::metrics::mdl::{AxiomLibrary, HierarchicalMacroBody};
use arkhe::metrics::{MacroDef, MacroNode, PaletteCircuit, expand_macros_to_primitives};
use arkhe::rng::SeedBank;
use arkhe::structural::egraph::ExplorerConfig;
use arkhe::structural::growth::GrowthConfig;
use arkhe::structural::promotion::{PromotionSegmentContext, evaluate_charter_43_promotion};
use arkhe::structural::proof_checker::{
    ProofBudget, verify_axiom_library, verify_palette_circuit_disjoint_call_registers,
};
use arkhe::structural::sleep::{
    FactBuffer, SleepSchedule, run_wake_sleep_episode, verify_epistemic_mdl_conservation,
};
use arkhe::structural::{ArkheLearner, ConsolidationTelemetry, EconomyConfig, EditableCircuit};
use arkhe::substrate::{Circuit, Edge, Primitive, SignalSink, SignalSource, Width, WireDelayMode};
use arkhe::verify_m4b::proof::recheck_promotion_archive;

fn assert_editable_unmutated(before: &EditableCircuit, after: &EditableCircuit) {
    assert_eq!(before.circuit(), after.circuit());
    assert_eq!(before.active_palette(), after.active_palette());
    assert_eq!(before.axiom_library(), after.axiom_library());
    assert_eq!(before.state().registers(), after.state().registers());
    assert_eq!(before.structure_epoch(), after.structure_epoch());
    assert_eq!(before.economy().nodes(), after.economy().nodes());
    assert_eq!(
        before.economy().comparators().len(),
        after.economy().comparators().len()
    );
    assert_eq!(
        before.atomic_vs_expanded_mismatches(),
        after.atomic_vs_expanded_mismatches()
    );
}

fn assert_learner_unmutated(before: &ArkheLearner, after: &ArkheLearner) {
    assert_editable_unmutated(before.editable(), after.editable());
    assert_eq!(before.promotion_archives(), after.promotion_archives());
    assert_eq!(
        before.consolidation_telemetry().promotions_committed,
        after.consolidation_telemetry().promotions_committed
    );
    assert_eq!(
        before.m4c_telemetry().level2_promotions_committed,
        after.m4c_telemetry().level2_promotions_committed
    );
    assert!((before.cumulative_net_flux() - after.cumulative_net_flux()).abs() <= 1e-12);
    assert!(
        (before.cumulative_energy_endowed() - after.cumulative_energy_endowed()).abs() <= 1e-12
    );
    assert!((before.cumulative_energy_pruned() - after.cumulative_energy_pruned()).abs() <= 1e-12);
    assert_eq!(before.compute_ledger(), after.compute_ledger());
}

fn macro_two_tap_delay_sum(width: Width) -> MacroDef {
    // y(t) = x(t-2) + x(t-3)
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
    // y(t) = x(t-1) +/- Eqz(x(t-3)) relative to wake prediction frame (BoundaryIn(0) = x(t-1)).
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

fn macro_triple_delayed(width: Width) -> MacroDef {
    // y(t) = 3 * x(t-2)
    let mut body = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let d1 = body.add_node(Primitive::delay_zero());
    let s1 = body.add_node(Primitive::Split);
    let s2 = body.add_node(Primitive::Split);
    let a1 = body.add_node(Primitive::Add);
    let a2 = body.add_node(Primitive::Add);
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
        SignalSink::NodeIn { node: s2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s2, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s2, port: 1 },
        SignalSink::NodeIn { node: a1, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    body.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    body.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    MacroDef {
        name: "m4c_triple_delayed".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body,
    }
}

fn macro_two_tap_eqz_delay_sum(width: Width) -> MacroDef {
    // y(t) = x(t-2) + Eqz(x(t-3))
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
        // out[2](t) = ch0(t-4) ^ ch1(t-1), matching m4b_f0f7c250777c612d(ch0).out[0] + ch1.
        let y = self.ch0_hist[3] ^ u64::from(self.lfsr1 & 1);
        let d0 = step_lfsr(&mut self.lfsr0, 7, 0b010_0001);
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
    let mut budget = TickBudget::new(u64::MAX);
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

#[test]
fn m4c_pilot_m4b_witness_wake_speedup_control() {
    let raw = include_str!("../docs/evidence/m4b/reusable_axiom_m4b_witness.json");
    let archive: arkhe::structural::PromotionArchive =
        serde_json::from_str(raw).expect("valid archived reusable M4b PromotionArchive");
    assert_eq!(archive.macro_def.name, "m4b_f0f7c250777c612d");
    let recheck = recheck_promotion_archive(&archive, ProofBudget::default());
    assert!(
        recheck.passed && recheck.errors.is_empty(),
        "archived witness failed recheck: {:?}",
        recheck.errors
    );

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
    lib.push_verified_level1(archive.macro_def.clone(), Some("m4b_witness".to_owned()), 0)
        .expect("witness macro validates cleanly");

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
    assert!(tel.macro_sprout_accepted >= 1, "tel={tel:?}");
    assert!(tel.target_wake_macro_calls >= 1, "tel={tel:?}");
    assert!(
        tel.macro_candidate_evals >= expanded_node_count,
        "1:1 macro candidate eval metering failed: {} < {}",
        tel.macro_candidate_evals,
        expanded_node_count
    );
    let t_tr = t_lock_transfer.expect("transferred witness must lock target");
    assert!(
        t_lock_scratch.is_none_or(|t_sc| t_tr < t_sc),
        "expected wake speedup: t_lock_transfer={t_tr}, t_lock_scratch={t_lock_scratch:?}"
    );
    assert_eq!(transfer.editable().atomic_vs_expanded_mismatches(), 0);
    assert_eq!(transfer.telemetry().sprout_blocked_max_nodes, 0);
    assert_eq!(scratch.telemetry().sprout_blocked_max_nodes, 0);

    let audit_t = transfer.take_epistemic_audit().unwrap();
    let report_t = verify_epistemic_mdl_conservation(&audit_t, &transfer, horizon);
    assert!(
        report_t.flux_mdl_err_bits_per_symbol <= 1e-11
            && report_t.energy_flux_err_bits_per_symbol <= 1e-11,
        "conservation drift on transfer: {report_t:?}"
    );
    let audit_s = scratch.take_epistemic_audit().unwrap();
    let report_s = verify_epistemic_mdl_conservation(&audit_s, &scratch, horizon);
    assert!(
        report_s.flux_mdl_err_bits_per_symbol <= 1e-11
            && report_s.energy_flux_err_bits_per_symbol <= 1e-11,
        "conservation drift on scratch: {report_s:?}"
    );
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
        // 3 disjoint instances of M1 + M2 composition across ch6, ch7, ch8 from disjoint i.i.d.
        // drivers ch0..5: M1(x) = x(t-1) + Eqz(x(t-3)), M2(x) = x(t-1) - Eqz(x(t-3)).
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

#[test]
fn m4c_pilot_level2_composition_and_sleep_promotion_control() {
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
        .unwrap();
    lib.push_verified_level1(m2, Some("source_b".to_owned()), 0)
        .unwrap();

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
    .unwrap();

    let horizon = 1_024u64;
    let report = run_wake_sleep_episode(&mut learner, &mut env, horizon, 0, u64::MAX);
    assert!(report.sleep_telemetry.sleep_segments_executed >= 1);

    let m4c = learner.m4c_telemetry();
    assert!(
        learner
            .editable()
            .axiom_library()
            .active_distinct_source_families()
            >= 2,
        "expected >=2 active distinct source families, entries={:?}",
        learner.editable().axiom_library().entries
    );
    assert!(m4c.target_wake_macro_calls >= 2, "m4c={m4c:?}");
    assert!(
        m4c.level2_promotions_committed >= 1,
        "expected Level-2 sleep promotion, m4c={m4c:?}, consol={:?}",
        learner.consolidation_telemetry()
    );
    assert!(m4c.max_reuse_depth >= 2, "m4c={m4c:?}");
    assert!(learner.editable().axiom_library().max_reuse_depth() >= 2);
    assert!(
        learner
            .editable()
            .axiom_library()
            .validate_acyclic()
            .is_ok()
    );
    assert!(
        verify_axiom_library(learner.editable().axiom_library(), ProofBudget::default()).is_ok(),
        "exported/live library failed independent Level-0 proof verification"
    );

    let active_pc = learner
        .editable()
        .active_palette()
        .expect("active palette present after Level-2 promotion");
    assert!(verify_palette_circuit_disjoint_call_registers(active_pc).is_ok());
    assert_eq!(learner.editable().atomic_vs_expanded_mismatches(), 0);
    assert_eq!(learner.telemetry().sprout_blocked_max_nodes, 0);

    let last_archive = learner
        .promotion_archives()
        .last()
        .expect("promotion archive recorded");
    assert!(last_archive.gate3_mdl_ledger.savings_b_bits > 0.0);
    assert!(last_archive.gate3_mdl_ledger.data_terms_invariant);

    let audit = learner.take_epistemic_audit().unwrap();
    let i4 = verify_epistemic_mdl_conservation(
        &audit,
        &learner,
        learner.compute_ledger().total_substrate_ticks(),
    );
    assert!(
        i4.flux_mdl_err_bits_per_symbol <= 1e-11 && i4.energy_flux_err_bits_per_symbol <= 1e-11,
        "conservation error after Level-2 promotion: {i4:?}"
    );

    // Export the verified Level-2 library and transfer cleanly into a third fresh learner.
    let exported = learner.export_verified_axiom_library(None);
    assert!(exported.max_reuse_depth() >= 2);
    assert!(verify_axiom_library(&exported, ProofBudget::default()).is_ok());

    let third = ArkheLearner::new_with_transferred_palette(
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
    .expect("third learner must accept exported Level-2 AxiomLibrary");
    assert!(verify_axiom_library(third.editable().axiom_library(), ProofBudget::default()).is_ok());
    assert!(third.editable().axiom_library().max_reuse_depth() >= 2);
}

#[test]
fn m4c_pilot_w_obs_usage_retirement_control() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig::default();
    let unused_macro = macro_triple_delayed(width);
    let mut lib = AxiomLibrary::new(econ.split_code_tax);
    lib.push_verified_level1(unused_macro, Some("unrelated_src".to_owned()), 0)
        .unwrap();
    let expected_bits = lib.description_bits_with_tax(econ.split_code_tax).unwrap();
    assert!(expected_bits > 0.0);

    let g0 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![1, 4, 2, 7, 11],
    }
    .build(width)
    .unwrap();
    let g1 = GeneratorConfig::T1_PeriodicMotif {
        motif: vec![3, 5, 8, 1, 12],
    }
    .build(width)
    .unwrap();
    let mut env = NoisyEnvironment::new(
        MultiChannelProductGenerator::new(vec![g0, g1]).unwrap(),
        NoiseModel::None,
        SeedBank::new(109),
    )
    .unwrap();

    let mut target = ArkheLearner::new_with_transferred_palette(
        width,
        2,
        WireDelayMode::Combinational,
        econ,
        GrowthConfig {
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
        SeedBank::new(110),
        lib,
    )
    .unwrap();
    target.enable_epistemic_audit();

    let horizon = 1_024u64;
    let report = run_wake_sleep_episode(&mut target, &mut env, horizon, 0, u64::MAX);
    assert!(report.sleep_telemetry.sleep_segments_executed >= 1);

    let m4c = target.m4c_telemetry();
    assert!(m4c.palette_entries_retired >= 1, "m4c={m4c:?}");
    assert!(m4c.palette_bits_reclaimed > 0.0);
    assert!((m4c.palette_bits_reclaimed - expected_bits).abs() <= 1e-11);
    assert!(target.editable().axiom_library().is_empty());
    assert!((target.editable().palette_bits() - 0.0).abs() <= 1e-12);

    let audit = target.take_epistemic_audit().unwrap();
    let i4 = verify_epistemic_mdl_conservation(
        &audit,
        &target,
        target.compute_ledger().total_substrate_ticks(),
    );
    assert!(
        i4.flux_mdl_err_bits_per_symbol <= 1e-11 && i4.energy_flux_err_bits_per_symbol <= 1e-11,
        "conservation error after W_obs retirement: {i4:?}"
    );
}

fn build_three_copy_4node_comb_circuit(width: Width) -> Circuit {
    // 3 identical 4-node cones (m=1, p=1 => m+p=2 < 4 nodes), computing y_c = 4*x_c.
    let mut c = Circuit::new(width, 3, 3, WireDelayMode::Combinational);
    for ch in 0..3u16 {
        let sp1 = c.add_node(Primitive::Split);
        let sp2 = c.add_node(Primitive::Split);
        let a1 = c.add_node(Primitive::Add);
        let a2 = c.add_node(Primitive::Add);
        c.connect(
            SignalSource::BoundaryIn(ch),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn { node: a1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn { node: a1, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: a1, port: 0 },
            SignalSink::NodeIn { node: a2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn { node: a2, port: 1 },
        );
        c.connect(
            SignalSource::NodeOut { node: a2, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    c
}

#[test]
fn m4c_pilot_adversarial_adv1_through_adv6_zero_mutation() {
    let width = Width::new(4).unwrap();
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };

    // Prepare a grounded Level-1 learner with a verified macro for adv_1..adv_3.
    let m1 = macro_two_tap_delay_sum(width);
    let mut base_lib = AxiomLibrary::new(econ.split_code_tax);
    base_lib
        .push_verified_level1(m1.clone(), Some("src_a".to_owned()), 0)
        .unwrap();

    let mut base_host_pc = PaletteCircuit {
        width,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: base_lib.level0_palette_defs(),
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
        ],
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(1),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(1),
                hops: 0,
            },
        ],
    };
    let base_expanded = expand_macros_to_primitives(&base_host_pc).unwrap();
    let mut ed = EditableCircuit::new_with_growth(
        base_expanded.clone(),
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    ed.install_transferred_axiom_library(base_lib.clone())
        .unwrap();
    let init_regs = vec![0u64; base_expanded.compile().unwrap().total_registers()];
    let identity_map: Vec<Option<arkhe::substrate::NodeId>> = (0..base_expanded.node_count())
        .map(|i| Some(arkhe::substrate::NodeId(i as u32)))
        .collect();
    ed.apply_macro_promotion(base_host_pc.clone(), &identity_map, &init_regs)
        .unwrap();

    // --- adv_1: Cyclic DAG (`callee_id >= caller_id` / mutual cycle) rejected with zero mutation ---
    let ed_before_adv1 = ed.clone();
    let cyclic_hb = HierarchicalMacroBody {
        nodes: vec![MacroNode::Call { macro_id: 1 }], // callee_id == caller_id (1)
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ],
    };
    assert!(
        ed.apply_hierarchical_macro_promotion(
            base_host_pc.clone(),
            &m1,
            &cyclic_hb,
            &identity_map,
            &init_regs,
        )
        .is_err(),
        "adv_1: self-cyclic callee_id == caller_id must be rejected"
    );
    assert_editable_unmutated(&ed_before_adv1, &ed);

    let mut mutual_cycle_lib = AxiomLibrary::new(econ.split_code_tax);
    mutual_cycle_lib
        .push_verified_level1(m1.clone(), None, 0)
        .unwrap();
    mutual_cycle_lib
        .push_verified_hierarchical(
            "m_cycle_1",
            width,
            1,
            1,
            WireDelayMode::Combinational,
            vec![MacroNode::Call { macro_id: 0 }],
            cyclic_hb.edges.clone(),
            None,
            0,
        )
        .unwrap();
    // Corrupt entry 0 to call entry 1 -> mutual cycle 0 <-> 1.
    mutual_cycle_lib.entries[0].hierarchical_body = Some(cyclic_hb);
    assert!(verify_axiom_library(&mutual_cycle_lib, ProofBudget::default()).is_err());
    assert!(
        ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig::default(),
            SeedBank::new(1),
            mutual_cycle_lib,
        )
        .is_err(),
        "adv_1: mutual cyclic AxiomLibrary must be rejected"
    );

    // --- adv_2: Corrupted / non-equivalent Level-0 expansion certificate rejected with zero mutation ---
    let ed_before_adv2 = ed.clone();
    let valid_hb = HierarchicalMacroBody {
        nodes: vec![MacroNode::Call { macro_id: 0 }],
        edges: vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: arkhe::substrate::NodeId(0),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ],
    };
    let wrong_def = macro_two_tap_eqz_delay_sum(width);
    base_host_pc.palette.push(wrong_def.clone());
    assert!(
        ed.apply_hierarchical_macro_promotion(
            base_host_pc.clone(),
            &wrong_def,
            &valid_hb,
            &identity_map,
            &init_regs,
        )
        .is_err(),
        "adv_2: Level-2 def disagreeing with hierarchical expansion must be rejected"
    );
    assert_editable_unmutated(&ed_before_adv2, &ed);

    let mut bad_cert_lib = base_lib.clone();
    bad_cert_lib
        .push_verified_hierarchical(
            "m_l2_valid",
            width,
            1,
            1,
            WireDelayMode::Combinational,
            valid_hb.nodes.clone(),
            valid_hb.edges.clone(),
            None,
            0,
        )
        .unwrap();
    // Corrupt cached Level-0 expansion on entry 1 to disagree with its hierarchical_body.
    bad_cert_lib.entries[1].def.body = wrong_def.body.clone();
    assert!(verify_axiom_library(&bad_cert_lib, ProofBudget::default()).is_err());
    assert!(
        ArkheLearner::new_with_transferred_palette(
            width,
            2,
            WireDelayMode::Combinational,
            econ,
            GrowthConfig::default(),
            SeedBank::new(2),
            bad_cert_lib,
        )
        .is_err(),
        "adv_2: corrupted Level-0 expansion in AxiomLibrary must be rejected"
    );

    // --- adv_3: Cross-call private register aliasing / invalid register mapping rejected with zero mutation ---
    let ed_before_adv3 = ed.clone();
    let mut aliased_map = identity_map.clone();
    // Force two distinct expanded Delay nodes onto the same target NodeId -> aliasing violation.
    aliased_map[1] = aliased_map[0];
    let mut l2_with_add_pc = PaletteCircuit {
        width,
        num_inputs: 2,
        num_outputs: 2,
        wire_delay: WireDelayMode::Combinational,
        palette: vec![m1.clone()],
        nodes: vec![
            MacroNode::Call { macro_id: 0 },
            MacroNode::Call { macro_id: 0 },
        ],
        edges: base_host_pc.edges.clone(),
    };
    l2_with_add_pc.palette.push({
        let mut l2_lib = base_lib.clone();
        l2_lib
            .push_verified_hierarchical(
                "m_l2_copy",
                width,
                1,
                1,
                WireDelayMode::Combinational,
                valid_hb.nodes.clone(),
                valid_hb.edges.clone(),
                None,
                0,
            )
            .unwrap();
        l2_lib.entries[1].def.clone()
    });
    l2_with_add_pc.nodes = vec![
        MacroNode::Call { macro_id: 1 },
        MacroNode::Call { macro_id: 1 },
    ];
    let l2_def = l2_with_add_pc.palette[1].clone();
    assert!(
        ed.apply_hierarchical_macro_promotion(
            l2_with_add_pc.clone(),
            &l2_def,
            &valid_hb,
            &aliased_map,
            &init_regs,
        )
        .is_err(),
        "adv_3: aliased node/register mapping must be rejected"
    );
    assert_editable_unmutated(&ed_before_adv3, &ed);

    // Also test register length mismatch / aliasing rejection + valid disjoint isolation check.
    let mut bad_regs = init_regs.clone();
    bad_regs.pop();
    assert!(
        ed.apply_hierarchical_macro_promotion(
            l2_with_add_pc,
            &l2_def,
            &valid_hb,
            &identity_map,
            &bad_regs,
        )
        .is_err(),
        "adv_3: truncated register vector causing call aliasing must be rejected"
    );
    assert_editable_unmutated(&ed_before_adv3, &ed);

    // --- adv_4: Markov-blanket violation (`m + p >= node_count`) rejected with zero mutation ---
    // Build a 2-channel grounded circuit whose repeating cones have 2 nodes (Add + Eqz, m=2, p=1 => m+p=3 >= 2).
    let mut mb_circ = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let in0_sp = mb_circ.add_node(Primitive::Split);
    let in1_sp = mb_circ.add_node(Primitive::Split);
    mb_circ.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: in0_sp,
            port: 0,
        },
    );
    mb_circ.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: in1_sp,
            port: 0,
        },
    );
    for ch in 0..2u16 {
        let add = mb_circ.add_node(Primitive::Add);
        let eqz = mb_circ.add_node(Primitive::Eqz);
        mb_circ.connect(
            SignalSource::NodeOut {
                node: in0_sp,
                port: ch as u8,
            },
            SignalSink::NodeIn { node: add, port: 0 },
        );
        mb_circ.connect(
            SignalSource::NodeOut {
                node: in1_sp,
                port: ch as u8,
            },
            SignalSink::NodeIn { node: add, port: 1 },
        );
        mb_circ.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::NodeIn { node: eqz, port: 0 },
        );
        mb_circ.connect(
            SignalSource::NodeOut { node: eqz, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    let mb_ed = EditableCircuit::new_with_growth(
        mb_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            consolidation_enabled: true,
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    let mb_learner = ArkheLearner::from_editable(
        mb_ed,
        GrowthConfig {
            palette_transfer_enabled: true,
            consolidation_enabled: true,
            sleep_schedule: SleepSchedule::ConsistencyOnly,
            explorer_config: ExplorerConfig {
                palette_transfer_enabled: true,
                ..ExplorerConfig::default()
            },
            ..GrowthConfig::default()
        },
        SeedBank::new(40),
    )
    .unwrap();
    let mut mb_fb = FactBuffer::new(2, 16);
    for step in 0..8u64 {
        let a = step % 16;
        let b = (step + 1) % 16;
        let y = width.eqz(width.add(a, b));
        mb_fb.push_frame_with_state_and_consistency(
            &[a, b],
            mb_learner.editable().structure_epoch(),
            mb_learner.editable().state().registers(),
            0b11,
        );
        let _ = y;
    }
    let mb_before = mb_learner.clone();
    let mut mb_tel = ConsolidationTelemetry::default();
    let mb_ctx = PromotionSegmentContext {
        provenance_label: "adv_4",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &mb_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true],
    };
    let mb_promo = evaluate_charter_43_promotion(mb_learner.editable(), &mb_ctx, &mut mb_tel);
    assert!(
        mb_promo.is_none(),
        "adv_4: m+p>=node_count cone must be rejected"
    );
    assert!(
        mb_tel.cones_rejected_markov_blanket >= 1,
        "adv_4: expected cones_rejected_markov_blanket >= 1, got {mb_tel:?}"
    );
    assert_learner_unmutated(&mb_before, &mb_learner);

    // --- adv_5: Ungrounded / voided-port / detached cone (§3.1.7 Grounded-Cone Guard) rejected ---
    let grounded_3node = build_three_copy_4node_comb_circuit(width);
    let g_ed = EditableCircuit::new_with_growth(
        grounded_3node.clone(),
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    let mut g_fb = FactBuffer::new(3, 16);
    for step in 1..=8u64 {
        let v = width.normalize(step * 4);
        g_fb.push_frame_with_state_and_consistency(
            &[v, v, v],
            g_ed.structure_epoch(),
            g_ed.state().registers(),
            0b111,
        );
    }
    let g_before = g_ed.clone();
    // 5a: ungrounded port (one output port not grounded).
    let mut tel_ungrounded = ConsolidationTelemetry::default();
    let ctx_ungrounded = PromotionSegmentContext {
        provenance_label: "adv_5_ungrounded",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &g_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, false],
    };
    assert!(evaluate_charter_43_promotion(&g_ed, &ctx_ungrounded, &mut tel_ungrounded).is_none());
    assert!(tel_ungrounded.promotions_rejected_gate1_loopback >= 1);
    assert_editable_unmutated(&g_before, &g_ed);

    // 5b: voided port.
    let mut tel_voided = ConsolidationTelemetry::default();
    let ctx_voided = PromotionSegmentContext {
        voided_ports: &[false, false, true],
        grounded_ports: vec![true, true, true],
        provenance_label: "adv_5_voided",
        ..ctx_ungrounded
    };
    assert!(evaluate_charter_43_promotion(&g_ed, &ctx_voided, &mut tel_voided).is_none());
    assert!(tel_voided.promotions_rejected_gate1_loopback >= 1);
    assert_editable_unmutated(&g_before, &g_ed);

    // 5c: detached cone (second copy does not reach any grounded BoundaryOut).
    let mut det_circ = Circuit::new(width, 5, 2, WireDelayMode::Combinational);
    for ch in 0..2u16 {
        det_circ.connect(SignalSource::BoundaryIn(ch), SignalSink::BoundaryOut(ch));
    }
    for copy_idx in 0..3u16 {
        let d_sp1 = det_circ.add_node(Primitive::Split);
        let d_a1 = det_circ.add_node(Primitive::Add);
        let d_sp2 = det_circ.add_node(Primitive::Split);
        let d_a2 = det_circ.add_node(Primitive::Add);
        let dead_eqz = det_circ.add_node(Primitive::Eqz);
        det_circ.connect(
            SignalSource::BoundaryIn(2 + copy_idx),
            SignalSink::NodeIn {
                node: d_sp1,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_a1,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp1,
                port: 1,
            },
            SignalSink::NodeIn {
                node: d_a1,
                port: 1,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_a1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_sp2,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: d_a2,
                port: 0,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_sp2,
                port: 1,
            },
            SignalSink::NodeIn {
                node: d_a2,
                port: 1,
            },
        );
        det_circ.connect(
            SignalSource::NodeOut {
                node: d_a2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: dead_eqz,
                port: 0,
            },
        );
    }
    let det_ed = EditableCircuit::new_with_growth(
        det_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    let det_before = det_ed.clone();
    let mut det_fb = FactBuffer::new(5, 16);
    for step in 1..=6u64 {
        let inp = [
            step % 16,
            (step + 1) % 16,
            (step + 2) % 16,
            (step + 3) % 16,
            (step + 4) % 16,
        ];
        det_fb.push_frame_with_state_and_consistency(
            &inp,
            det_ed.structure_epoch(),
            det_ed.state().registers(),
            0b11,
        );
    }
    let mut det_tel = ConsolidationTelemetry::default();
    let det_ctx = PromotionSegmentContext {
        provenance_label: "adv_5_detached",
        promotion_tick: 16,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &det_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true],
    };
    assert!(evaluate_charter_43_promotion(&det_ed, &det_ctx, &mut det_tel).is_none());
    assert_editable_unmutated(&det_before, &det_ed);

    // --- adv_6: Negative-savings (`B <= 0`) & suspended-comparator promotion rejected with zero mutation ---
    // 6a: single-copy composite has only 1 instance => B <= 0 (never promotes).
    let mut single_copy = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let s1 = single_copy.add_node(Primitive::Split);
    let s2 = single_copy.add_node(Primitive::Split);
    let a1 = single_copy.add_node(Primitive::Add);
    let a2 = single_copy.add_node(Primitive::Add);
    single_copy.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s1, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: s2, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s2, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s2, port: 1 },
        SignalSink::NodeIn { node: a1, port: 1 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    single_copy.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let sc_ed = EditableCircuit::new_with_growth(
        single_copy,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    let sc_before = sc_ed.clone();
    let mut sc_fb = FactBuffer::new(2, 8);
    for step in 1..=6u64 {
        sc_fb.push_frame_with_state_and_consistency(
            &[step % 16, 0],
            sc_ed.structure_epoch(),
            sc_ed.state().registers(),
            1,
        );
    }
    let mut sc_tel = ConsolidationTelemetry::default();
    let sc_ctx = PromotionSegmentContext {
        provenance_label: "adv_6_neg_b",
        promotion_tick: 12,
        segment_loopback_disagreements: &[],
        comp_active_eval_ticks: &[],
        comp_suspended_ticks: &[],
        voided_ports: &[false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &sc_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true],
    };
    assert!(evaluate_charter_43_promotion(&sc_ed, &sc_ctx, &mut sc_tel).is_none());
    assert_editable_unmutated(&sc_before, &sc_ed);

    // 6b: suspended comparator on the 3-copy circuit blocks promotion under Gate (i).
    let mut susp_circ = Circuit::new(width, 5, 3, WireDelayMode::Combinational);
    for ch in 0..3u16 {
        let sp1 = susp_circ.add_node(Primitive::Split);
        let sp2 = susp_circ.add_node(Primitive::Split);
        let a1 = susp_circ.add_node(Primitive::Add);
        let a2 = susp_circ.add_node(Primitive::Add);
        susp_circ.connect(
            SignalSource::BoundaryIn(ch),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn { node: a1, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn { node: a1, port: 1 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: a1, port: 0 },
            SignalSink::NodeIn { node: a2, port: 0 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn { node: a2, port: 1 },
        );
        susp_circ.connect(
            SignalSource::NodeOut { node: a2, port: 0 },
            SignalSink::BoundaryOut(ch),
        );
    }
    let cmp_sub = susp_circ.add_node(Primitive::Sub);
    let cmp_eqz = susp_circ.add_node(Primitive::Eqz);
    susp_circ.connect(
        SignalSource::BoundaryIn(3),
        SignalSink::NodeIn {
            node: cmp_sub,
            port: 0,
        },
    );
    susp_circ.connect(
        SignalSource::BoundaryIn(4),
        SignalSink::NodeIn {
            node: cmp_sub,
            port: 1,
        },
    );
    susp_circ.connect(
        SignalSource::NodeOut {
            node: cmp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: cmp_eqz,
            port: 0,
        },
    );
    let mut susp_ed = EditableCircuit::new_with_growth(
        susp_circ,
        econ,
        &GrowthConfig {
            palette_transfer_enabled: true,
            ..GrowthConfig::default()
        },
    )
    .unwrap();
    susp_ed
        .register_comparator(cmp_sub, cmp_eqz, 0, 0b1000, 0b10000)
        .unwrap();
    let susp_before = susp_ed.clone();
    let mut susp_fb = FactBuffer::new(5, 16);
    for step in 1..=8u64 {
        let v = width.normalize(step * 4);
        susp_fb.push_frame_with_state_and_consistency(
            &[v, v, v, v, v],
            susp_ed.structure_epoch(),
            susp_ed.state().registers(),
            0b111,
        );
    }
    let mut susp_tel = ConsolidationTelemetry::default();
    let susp_ctx = PromotionSegmentContext {
        provenance_label: "adv_6_suspended_comp",
        promotion_tick: 16,
        segment_loopback_disagreements: &[0],
        comp_active_eval_ticks: &[0],
        comp_suspended_ticks: &[16],
        voided_ports: &[false, false, false],
        sb_kt_match_required_any: false,
        sb_kt_match_passed_any: None,
        free_run_preds: &[],
        fact_buffer: &susp_fb,
        reward_mode: econ.reward_mode,
        split_code_tax: econ.split_code_tax,
        explorer_config: ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        },
        palette_transfer_enabled: true,
        grounded_ports: vec![true, true, true],
    };
    assert!(evaluate_charter_43_promotion(&susp_ed, &susp_ctx, &mut susp_tel).is_none());
    assert!(susp_tel.promotions_rejected_gate1_loopback >= 1);
    assert_editable_unmutated(&susp_before, &susp_ed);
}
