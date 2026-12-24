//! The embedded `G6.2` controls `ADV-ACT-1..6` (`g62_adv_controls_failed`). `1`-`4` are the models
//! of `tests/m6_substrate_conservation.rs`; `5` is `F1` on the run's own records; `6` runs the
//! exclusion audit on one guided episode and shows that it reports a planted law.

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::interactive::ActionFrame;
use crate::env::interactive_tasks::M6TaskKind;
use crate::harness::action_runner::{EpisodeState, RunUntil};
use crate::harness::action_tasks::{ActionTaskSpec, M6Regime};
use crate::harness::m6_exclusion::{ExclusionAudit, cone_circuits, signature, without_splits};
use crate::rng::SeedBank;
use crate::structural::sleep::SleepSchedule;
use crate::structural::{
    ActionMode, ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig, LiveCircuit,
    splice_comparator_onto_port, verify_epistemic_mdl_conservation,
};
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

use super::eval::M6Dataset;
use super::paired_audit::{TWIN, passive_arm};
use super::registry::CONSERVATION_TOLERANCE;

/// One control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M6ControlCheck {
    /// `ADV-ACT-n`.
    pub id: String,
    /// Whether it held.
    pub passed: bool,
    /// What was measured.
    pub detail: String,
}

fn check(id: &str, passed: bool, detail: String) -> M6ControlCheck {
    M6ControlCheck {
        id: id.to_owned(),
        passed,
        detail,
    }
}

/// Two ports, each copying the other channel through a delay, with a comparator on port 1.
fn comparator_learner() -> Option<ArkheLearner> {
    let width = Width::new(2).ok()?;
    let mut c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
    let d0 = c.add_node(Primitive::delay_zero());
    let d1 = c.add_node(Primitive::delay_zero());
    let alt = c.add_node(Primitive::delay_zero());
    let out = |node| SignalSource::NodeOut { node, port: 0 };
    let into = |node| SignalSink::NodeIn { node, port: 0 };
    c.connect(SignalSource::BoundaryIn(1), into(d0));
    c.connect(out(d0), SignalSink::BoundaryOut(0));
    c.connect(SignalSource::BoundaryIn(0), into(d1));
    c.connect(out(d1), SignalSink::BoundaryOut(1));
    c.connect(out(alt), into(alt));
    let spliced = splice_comparator_onto_port(&mut c, 1, out(alt))?;
    let economy = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(c, economy).ok()?;
    editable
        .register_comparator(spliced.sub_node, spliced.eqz_node, 1, 1, 0)
        .ok()?;
    ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0)).ok()
}

fn tick(learner: &mut ArkheLearner, t: u64, masked: u64) -> Vec<u64> {
    let mut budget = TickBudget::new(u64::MAX);
    let prediction = learner.predict(&mut budget);
    learner.mask_intervened_ports(masked);
    let _ = learner.observe(&[t % 3, (t / 2) % 4], &mut budget);
    prediction
}

fn scorers(learner: &ArkheLearner) -> Vec<String> {
    let economy = learner.editable().economy();
    economy.scorers().iter().map(|s| format!("{s:?}")).collect()
}

/// A masked port has no flux and no `L_null` update.
fn adv_act_1() -> Option<bool> {
    let mut learner = comparator_learner()?;
    for t in 0..8 {
        tick(&mut learner, t, 0);
    }
    let mut held = true;
    for (t, masked) in [(8u64, 0b10u64), (9, 0b11), (10, 0b01)] {
        let before = scorers(&learner);
        let flux = learner.cumulative_net_flux();
        tick(&mut learner, t, masked);
        let after = scorers(&learner);
        held &= (0..2).all(|p| (before[p] == after[p]) == (masked >> p & 1 == 1));
        held &= masked != 0b11 || learner.cumulative_net_flux().to_bits() == flux.to_bits();
    }
    Some(held)
}

/// Action ports are never scored or looped back.
fn adv_act_2() -> Option<bool> {
    let run = |action: bool| {
        let width = Width::new(2).ok()?;
        let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational)
            .with_action_outputs(u16::from(action));
        let d = c.add_node(Primitive::delay_zero());
        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: d, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        if action {
            c.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
        }
        let economy = EconomyConfig::default();
        let mut live = LiveCircuit::new(c, &[0.0], economy, SeedBank::new(0), 32).ok()?;
        let scored = live.economy().scorers().len();
        let mut frame = vec![1u64, 3];
        let mut trace = Vec::new();
        for _ in 0..16 {
            let predictions = live.predict(&frame).ok()?;
            live.settle(&[2]).ok()?;
            frame[..predictions.len()].copy_from_slice(&predictions);
            trace.push(predictions);
        }
        let energies: Vec<u64> = live
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy.to_bits())
            .collect();
        Some((scored, trace, energies))
    };
    let (without, with) = (run(false)?, run(true)?);
    Some(without.0 == 1 && without == with)
}

/// No actions is the passive path, bit for bit.
fn adv_act_3() -> Option<bool> {
    let (mut plain, mut declared) = (comparator_learner()?, comparator_learner()?);
    let mut budget = TickBudget::new(u64::MAX);
    let mut held = true;
    for t in 0..200 {
        let a = plain.predict(&mut budget);
        let _ = plain.observe(&[t % 3, (t / 2) % 4], &mut budget);
        held &= a == tick(&mut declared, t, 0);
    }
    held &= plain.editable().circuit() == declared.editable().circuit();
    held &= scorers(&plain) == scorers(&declared);
    held &= plain.cumulative_net_flux().to_bits() == declared.cumulative_net_flux().to_bits();
    Some(held)
}

/// Conservation over mixed passive and override ticks, at every length.
fn adv_act_4() -> Option<bool> {
    let mask = |t: u64| [0, 0b10, 0, 0b01, 0b11][(t % 5) as usize];
    let mut held = true;
    for length in 1..=40 {
        let mut learner = comparator_learner()?;
        learner.enable_epistemic_audit();
        let start = learner.compute_ledger().total_substrate_ticks();
        for t in 0..length {
            tick(&mut learner, t, mask(t));
        }
        let ticks = learner.compute_ledger().total_substrate_ticks() - start;
        let audit = learner.take_epistemic_audit()?;
        let report = verify_epistemic_mdl_conservation(&audit, &learner, ticks);
        held &= report.flux_mdl_err_bits_per_symbol <= CONSERVATION_TOLERANCE
            && report.energy_flux_err_bits_per_symbol <= CONSERVATION_TOLERANCE;
    }
    Some(held)
}

/// `F1`: on every Clean `C1`/`C2` cell of the run some passive twin holds the spurious lock.
pub(super) fn adv_act_5(data: &M6Dataset) -> M6ControlCheck {
    let clean = data
        .cells
        .iter()
        .filter(|c| c.promotes() && c.spec.regime == M6Regime::Clean);
    let locked: Vec<(String, usize, usize)> = clean
        .map(|cell| {
            let twins = (0..cell.passive.len()).filter_map(|at| passive_arm(cell, at, TWIN));
            let held = twins.filter(|a| a.spurious_locked_pre_action).count();
            (cell.label(), held, cell.passive.len())
        })
        .collect();
    let passed = !locked.is_empty() && locked.iter().all(|c| c.1 > 0);
    let detail: Vec<String> = locked
        .iter()
        .map(|(cell, held, n)| format!("{cell} {held}/{n}"))
        .collect();
    check("ADV-ACT-5", passed, detail.join(", "))
}

/// No excluded hypothesis returns, and the audit reports a planted one.
fn adv_act_6() -> Option<bool> {
    let spec = ActionTaskSpec {
        kind: M6TaskKind::SpuriousFork,
        width: Width::new(1).ok()?,
        regime: M6Regime::Clean,
    };
    let schedule = SleepSchedule::ConsistencyOnly;
    let horizon = crate::harness::tasks::DEFAULT_M4A_PL_HORIZON;
    let mut episode = EpisodeState::new(spec, 0, schedule, horizon, None).ok()?;
    episode.set_action_mode(ActionMode::EpistemicGuided);
    let mut audit = ExclusionAudit::new(&episode.learner);
    let mut planted = None;
    for t in 1.. {
        episode.run(RunUntil::Tick(t), |_| ActionFrame::Passive);
        audit.observe(&episode.learner, t);
        if t == 100 {
            let editable = episode.learner.editable();
            let mut ports = 0..editable.circuit().num_outputs();
            let (port, cone) = ports.find_map(|p| {
                let cone = cone_circuits(editable, p).into_iter().next()?;
                Some((p, cone))
            })?;
            let mut own = ExclusionAudit::new(&episode.learner);
            own.ban(port, signature(&without_splits(&cone, port), port));
            own.observe(&episode.learner, t);
            planted = Some(!own.violations().is_empty());
        }
        if episode.is_finished() {
            break;
        }
    }
    let held = audit.violations().is_empty() && audit.grew_while_waiting().is_empty();
    Some(held && planted? && !episode.learner.refutations().is_empty())
}

/// Every control. A control that cannot be built has failed.
#[must_use]
pub fn run_m6_controls(data: &M6Dataset) -> Vec<M6ControlCheck> {
    let fixed = |id: &str, result: Option<bool>| {
        let detail = result.map_or("could not be built", |_| "exact model");
        check(id, result == Some(true), detail.to_owned())
    };
    vec![
        fixed("ADV-ACT-1", adv_act_1()),
        fixed("ADV-ACT-2", adv_act_2()),
        fixed("ADV-ACT-3", adv_act_3()),
        fixed("ADV-ACT-4", adv_act_4()),
        adv_act_5(data),
        fixed("ADV-ACT-6", adv_act_6()),
    ]
}
