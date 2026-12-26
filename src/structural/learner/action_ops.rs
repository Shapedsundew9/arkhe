//! Interventional state on the Wake path (DR #69.2, #69.4): lock law, tests, query planner and
//! actuators.

use rand_core::Rng;

use super::*;
use crate::env::interactive::ActionFrame;
use crate::rng::StreamDomain;
use crate::structural::action::{
    ActionMode, Admission, HypothesisArm, HypothesisStatus, InterventionalState, PortGate, PortLaw,
    Refutation, Shadow, arm_value, prune_refuted_cone, roll_forward, source_signature,
};
use crate::structural::interventions::{Counterexample, CounterexampleBuffer};

/// `InterventionSchedule` arm ids of the two planner streams (`X` owns the low ids).
const GUIDED_STREAM: u32 = 100;
const RANDOM_STREAM: u32 = 101;

/// One chosen probe.
struct Probe {
    port: u16,
    channel: u16,
    value: u64,
    /// Predicted natural value of `channel`, when its port is driven.
    natural: Option<u64>,
    reach: u32,
}

impl ArkheLearner {
    /// Declares `count` action ports on the initial circuit.
    ///
    /// # Panics
    ///
    /// Panics after the first tick, or if the circuit no longer compiles.
    pub fn declare_action_ports(&mut self, count: u16) {
        assert_eq!(
            self.tick, 0,
            "action ports are declared before the first tick"
        );
        self.editable
            .declare_action_ports(count)
            .expect("action ports do not change the circuit graph");
    }

    /// Gives the learner interventional state (or removes it with [`ActionMode::Disabled`]).
    /// `actionable[j]` is the channel that action port `j` sets.
    ///
    /// # Panics
    ///
    /// Panics if `actionable` does not match the action ports, or a circuit edge drives an action
    /// port: circuits learn no action policy.
    pub fn set_action_mode(&mut self, mode: ActionMode, actionable: &[u16], wake_ticks: u64) {
        let circuit = self.editable.circuit();
        let num_outputs = circuit.num_outputs();
        assert_eq!(actionable.len(), usize::from(circuit.action_output_count()));
        assert!(
            circuit
                .edges()
                .iter()
                .all(|e| !matches!(e.dst, SignalSink::BoundaryOut(p) if p >= num_outputs)),
            "no edge may drive an action port"
        );
        let window = self.effective_diag_window();
        self.actions = (mode != ActionMode::Disabled).then(|| {
            let ports = (0..num_outputs)
                .map(|p| {
                    let width = circuit.output_width(p);
                    let buffer = CounterexampleBuffer::new(
                        width,
                        wake_ticks,
                        &self.economy_config,
                        &self.growth_config,
                    );
                    PortLaw::new(width, window, buffer)
                })
                .collect();
            let arm = if mode == ActionMode::RandomExploratory {
                RANDOM_STREAM
            } else {
                GUIDED_STREAM
            };
            let rng = self
                .seed_bank
                .stream(StreamDomain::InterventionSchedule { arm });
            let state = InterventionalState::new(mode, ports, actionable.to_vec(), rng);
            Box::new(state)
        });
    }

    /// Caps the number of probes of the episode (`I-Rand` gets `I`'s count).
    pub fn set_action_budget(&mut self, budget: u64) {
        if let Some(state) = self.actions.as_mut() {
            state.action_budget = Some(budget);
        }
    }

    /// Mode of the interventional state.
    #[must_use]
    pub fn action_mode(&self) -> ActionMode {
        self.actions
            .as_ref()
            .map_or(ActionMode::Disabled, |s| s.mode)
    }

    /// Hypotheses currently under test.
    #[must_use]
    pub fn hypothesis_status(&self) -> Vec<HypothesisStatus> {
        self.actions.as_ref().map_or_else(Vec::new, |s| s.status())
    }

    /// Every refuting test of the episode.
    #[must_use]
    pub fn refutations(&self) -> &[Refutation] {
        self.actions.as_ref().map_or(&[], |s| &s.refutations)
    }

    /// `(port, refuted, corroborated)`: tests of each scored port that ended in a verdict.
    #[must_use]
    pub fn completed_judgements(&self) -> Vec<(u16, u64, u64)> {
        let ports = self.actions.iter().flat_map(|s| s.ports.iter().enumerate());
        ports
            .map(|(p, law)| (p as u16, law.judged[0], law.judged[1]))
            .collect()
    }

    /// Lock tick (1-based observed tick) of `port` under the evidence law.
    #[must_use]
    pub fn port_lock_tick(&self, port: u16) -> Option<u64> {
        let state = self.actions.as_ref()?;
        state.ports.get(usize::from(port))?.lock.t_lock()
    }

    /// Port tested by the probe that the latest [`Self::plan_action`] issued. Harness telemetry:
    /// the learner never reads it.
    #[must_use]
    pub fn last_probe_port(&self) -> Option<u16> {
        self.actions.as_ref()?.last_probe_port
    }

    /// `[refutation_span_unbounded, cones lost before a verdict, refutation_actuation_failed,
    /// action_query_budget_exhausted]`.
    #[must_use]
    pub fn refutation_counters(&self) -> [u64; 4] {
        self.actions.as_ref().map_or([0; 4], |state| {
            let unbounded = state.ports.iter().map(PortLaw::span_unbounded).sum();
            let lost = state.ports.iter().map(|law| law.lost).sum();
            [
                unbounded,
                lost,
                state.actuation_failed,
                state.query_budget_exhausted,
            ]
        })
    }

    /// Guard: cones lost before a verdict whose law a new test on the port still holds. 0 by
    /// construction (DR #70.20).
    #[must_use]
    pub fn refutation_cones_lost_split(&self) -> u64 {
        self.actions
            .as_ref()
            .map_or(0, |s| s.ports.iter().map(|law| law.lost_split).sum())
    }

    /// `(port, smallest L(H))` over the tests of the port that received an index.
    #[must_use]
    pub fn min_tested_hypothesis_bits(&self) -> Vec<(u16, f64)> {
        let ports = self.actions.iter().flat_map(|s| s.ports.iter().enumerate());
        ports
            .filter_map(|(p, law)| law.min_tested_bits.map(|bits| (p as u16, bits)))
            .collect()
    }

    /// Stored counterexamples of `port`, oldest first.
    #[must_use]
    pub fn counterexamples(&self, port: u16) -> Vec<Counterexample> {
        self.actions
            .as_ref()
            .and_then(|s| s.ports.get(usize::from(port)))
            .map_or_else(Vec::new, |law| {
                law.buffer.entries().iter().cloned().collect()
            })
    }

    /// `[counterexamples_stored, counterexample_rejections, counterexample_buffer_evictions]`.
    #[must_use]
    pub fn counterexample_counters(&self) -> [u64; 3] {
        self.actions.as_ref().map_or([0; 3], |state| {
            let buffers = state.ports.iter().map(|law| &law.buffer);
            let evictions: u64 = buffers
                .clone()
                .map(|b| b.counterexample_buffer_evictions())
                .sum();
            let kept: u64 = buffers.map(|b| b.entries().len() as u64).sum();
            [kept + evictions, state.rejections, evictions]
        })
    }

    /// Exclusion gate of `port`; `None` without interventional state or counterexamples.
    pub(super) fn exclusion_gate(&self, port: u16) -> Option<PortGate> {
        let split_tax = self.economy_config.split_code_tax;
        self.actions.as_ref()?.gate(port, split_tax)
    }

    /// Growth audit of port `p`, gated by its counterexamples.
    pub(super) fn port_growth_audit(&self, p: usize, cap: Option<u64>) -> GrowthEvalAudit {
        GrowthEvalAudit {
            max_additional_node_evals: cap,
            gate: self.exclusion_gate(p as u16),
            ..GrowthEvalAudit::default()
        }
    }

    pub(super) fn absorb_gate_rejections(&mut self, audit: &GrowthEvalAudit) {
        if let (Some(state), Some(gate)) = (self.actions.as_mut(), audit.gate.as_ref()) {
            state.rejections += gate.rejections;
        }
    }

    /// Whether an entry of `port` waits for its tail: the port neither grows nor is promoted.
    pub(super) fn port_growth_pending(&self, port: u16) -> bool {
        self.actions.as_ref().is_some_and(|s| s.is_pending(port))
    }

    /// `(pending, stored, evicted)` of a port with a stored or a pending entry, else `None`.
    /// Entries are immutable and append-only, so the two counts identify the stored content.
    pub(super) fn port_counterexamples(&self, port: u16) -> Option<(bool, u64, u64)> {
        let state = self.actions.as_ref()?;
        let buffer = &state.ports.get(usize::from(port))?.buffer;
        let pending = state.is_pending(port);
        let stored = buffer.entries().len() as u64;
        (pending || stored > 0).then(|| (pending, stored, buffer.counterexample_buffer_evictions()))
    }

    /// The exclusion gate of a promotion: every cone of every port of `circuit`, into which
    /// `old_to_new` maps the live nodes. Replays are charged under the episode envelope.
    /// `circuit` must compile, as the promotion evaluator's winners do, so that
    /// [`Admission::Exclude`] on a port without a pending entry means an excluded law.
    pub(super) fn admits_promotion(
        &mut self,
        circuit: &Circuit,
        old_to_new: &[Option<NodeId>],
    ) -> bool {
        let mut audit = GrowthEvalAudit {
            max_additional_node_evals: self.remaining_candidate_node_eval_budget(),
            ..GrowthEvalAudit::default()
        };
        let mut admitted = true;
        let ports = self.editable.circuit().num_outputs();
        self.consolidation_telemetry.promotion_gate_calls += 1;
        if (0..ports).any(|p| self.port_counterexamples(p).is_some()) {
            self.consolidation_telemetry.promotion_gate_calls_with_entry += 1;
        }
        for port in 0..ports {
            if self.port_growth_pending(port) {
                self.consolidation_telemetry.promotion_gate_rejected_pending += 1;
                admitted = false;
                break;
            }
            let Some(mut gate) = self.exclusion_gate(port) else {
                continue;
            };
            let subs: Vec<NodeId> = self
                .editable
                .economy()
                .comparators()
                .iter()
                .filter(|c| c.target_port == port)
                .filter_map(|c| old_to_new[c.sub_node.index()])
                .collect();
            let admission = gate.judge(None, circuit, &subs, &mut |evals| {
                audit.try_reserve_replay(evals)
            });
            audit.gate = Some(gate);
            self.absorb_gate_rejections(&audit);
            let cause = match admission {
                Admission::Admit => continue,
                Admission::Exclude => {
                    &mut self
                        .consolidation_telemetry
                        .promotion_gate_rejected_excluded
                }
                Admission::Unpaid => {
                    &mut self.consolidation_telemetry.promotion_gate_rejected_unpaid
                }
            };
            *cause += 1;
            admitted = false;
            break;
        }
        if audit.budget_cap_hit {
            self.consolidation_telemetry.consolidation_budget_exhausted += 1;
        }
        self.compute_ledger.candidate_replay_node_evals = self
            .compute_ledger
            .candidate_replay_node_evals
            .saturating_add(audit.candidate_replay_node_evals);
        admitted
    }

    /// Chooses the override of the tick just predicted. The caller applies it to the environment
    /// and declares it with [`Self::mask_intervened_ports`] before observing.
    ///
    /// # Panics
    ///
    /// Panics if no prediction is pending.
    pub fn plan_action(&mut self) -> ActionFrame {
        let _clock =
            crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Planner);
        let Some(mut state) = self.actions.take() else {
            return ActionFrame::Passive;
        };
        state.last_probe_port = None;
        let probe = self.choose_probe(&mut state);
        let action = probe.map_or(ActionFrame::Passive, |probe| {
            let tick = state.ticks();
            state.actions_taken += 1;
            state.last_probe_port = Some(probe.port);
            // The next probe waits until the last tick that reads this sample has passed.
            state.next_probe = tick + u64::from(probe.reach) + 1;
            state.shadow = probe.natural.map(|natural| Shadow {
                port: probe.port,
                channel: probe.channel,
                natural,
                state: self.editable.state().clone(),
                epoch: self.editable.structure_epoch(),
                probe: tick,
                until: tick + u64::from(probe.reach),
            });
            ActionFrame::ChannelOverride {
                channel: probe.channel,
                value: probe.value,
            }
        });
        self.actions = Some(state);
        action
    }

    fn choose_probe(&mut self, state: &mut InterventionalState) -> Option<Probe> {
        if state.ticks() < state.next_probe
            || state
                .action_budget
                .is_some_and(|b| state.actions_taken >= b)
        {
            return None;
        }
        let predictions = self
            .pending_prediction
            .as_ref()
            .expect("plan_action follows predict")
            .0
            .clone();
        let split_tax = self.economy_config.split_code_tax;
        let locked: Vec<u16> = (0..state.ports.len() as u16)
            .filter(|&p| state.ports[usize::from(p)].lock.t_lock().is_some())
            .collect();
        for &port in &locked {
            state.ports[usize::from(port)].sync(
                self.editable.circuit(),
                self.editable.economy().comparators(),
                port,
                split_tax,
            );
        }
        for &port in &locked {
            // `p != c`: the plan always scores a port it does not set.
            let channels: Vec<u16> = state
                .actionable
                .iter()
                .copied()
                .filter(|&c| c != port)
                .collect();
            if state.mode == ActionMode::RandomExploratory {
                if channels.is_empty() {
                    continue;
                }
                let channel = channels[state.rng.next_u64() as usize % channels.len()];
                let width = self.editable.circuit().input_width(channel);
                let hypotheses = &state.ports[usize::from(port)].hypotheses;
                let reach = hypotheses.iter().map(|h| h.reach()).max().unwrap_or(0);
                if !self.affords_action_evals(state, u64::from(reach)) {
                    return None;
                }
                return Some(Probe {
                    port,
                    channel,
                    value: width.normalize(state.rng.next_u64()),
                    natural: self.port_prediction(channel, &predictions),
                    reach,
                });
            }
            for channel in channels {
                if let Some(probe) = self.guided_probe(state, port, channel, &predictions) {
                    return Some(probe);
                }
            }
        }
        None
    }

    /// `x̂_c`: the port's own prediction of channel `c`, if it has a driver.
    fn port_prediction(&self, channel: u16, predictions: &[u64]) -> Option<u64> {
        self.is_port_driven(channel)
            .then(|| predictions[usize::from(channel)])
    }

    fn guided_probe(
        &mut self,
        state: &mut InterventionalState,
        port: u16,
        channel: u16,
        predictions: &[u64],
    ) -> Option<Probe> {
        let open: Vec<(HypothesisArm, Vec<u32>, u32)> = state.ports[usize::from(port)]
            .hypotheses
            .iter()
            .filter(|h| h.verdict.is_none())
            .map(|h| (h.arm, h.lags_of(channel).collect(), h.reach()))
            .collect();
        let steps = open.iter().flat_map(|(_, lags, _)| lags).copied().max()?;
        let reach = open.iter().map(|&(.., reach)| reach).max().unwrap_or(0);
        let width = self.editable.circuit().input_width(channel);
        // Every candidate and the reference roll-out, then the shadow.
        let rolls = (1u64 << width.bits()) + 1;
        if !self.affords_action_evals(state, rolls * u64::from(steps) + u64::from(reach)) {
            return None;
        }
        let arms: Vec<HypothesisArm> = open.iter().map(|&(arm, ..)| arm).collect();
        let natural = self.port_prediction(channel, predictions);
        let evals = u64::from(steps) * self.editable.active_expanded_node_count() as u64;
        let mut frame = predictions.to_vec();
        let mut rolls = 0;
        let mut roll = |value: u64| {
            rolls += 1;
            frame[usize::from(channel)] = value;
            roll_forward(
                self.editable.compiled(),
                self.editable.state(),
                frame.clone(),
                steps,
                port,
                &arms,
            )
        };
        let comparator = !matches!(arms[0], HypothesisArm::Cone);
        let reference = natural.filter(|_| !comparator).map(&mut roll);
        let mut found = Vec::new();
        for value in 0..1u64 << width.bits() {
            if !comparator && natural == Some(value) {
                continue;
            }
            // Without a predicted natural value any override falsifies.
            let separates = if comparator {
                let values = roll(value);
                open.iter().flat_map(|(_, lags, _)| lags).any(|&lag| {
                    let step = &values[lag as usize - 1];
                    step.windows(2).any(|pair| pair[0] != pair[1])
                })
            } else if let Some(reference) = &reference {
                let values = roll(value);
                open[0]
                    .1
                    .iter()
                    .any(|&lag| values[lag as usize - 1][0] != reference[lag as usize - 1][0])
            } else {
                true
            };
            if separates {
                found.push(value);
            }
        }
        self.meter_action_evals(rolls * evals);
        if found.is_empty() {
            return None;
        }
        Some(Probe {
            port,
            channel,
            value: found[state.rng.next_u64() as usize % found.len()],
            natural,
            reach,
        })
    }

    /// Whether `steps` expanded circuit steps fit under the paired cap after the reserve for the
    /// remaining wake ticks; a refusal is counted.
    fn affords_action_evals(&self, state: &mut InterventionalState, steps: u64) -> bool {
        let needed = steps.saturating_mul(self.editable.active_expanded_node_count() as u64);
        let fits = self
            .remaining_candidate_node_eval_budget()
            .is_none_or(|left| needed <= left);
        state.query_budget_exhausted += u64::from(!fits);
        fits
    }

    fn meter_action_evals(&mut self, evals: u64) {
        let ledger = &mut self.compute_ledger;
        ledger.action_query_node_evals = ledger.action_query_node_evals.saturating_add(evals);
    }

    /// Steps the natural-input shadow past the observed tick and hands each hypothesis of the
    /// probed port its value for the next tick. A structural change ends the shadow.
    fn advance_shadow(&mut self, state: &mut InterventionalState, observed: &[u64]) {
        let tick = state.ticks() - 1;
        let Some(shadow) = state.shadow.as_mut() else {
            return;
        };
        if tick >= shadow.until || shadow.epoch != self.editable.structure_epoch() {
            state.shadow = None;
            return;
        }
        let mut input = observed.to_vec();
        if tick == shadow.probe {
            input[usize::from(shadow.channel)] = shadow.natural;
        }
        let compiled = self.editable.compiled();
        let mut outputs = vec![0u64; usize::from(compiled.num_outputs())];
        shadow
            .state
            .step(compiled, &input, &mut outputs)
            .expect("shadow step");
        let port = shadow.port;
        for h in &mut state.ports[usize::from(port)].hypotheses {
            h.natural = Some(arm_value(compiled, &shadow.state, &outputs, port, h.arm));
        }
        let evals = self.editable.active_expanded_node_count() as u64;
        self.meter_action_evals(evals);
    }

    /// Signature of the cone that drives `port` outside any comparator.
    fn driver_signature(&self, port: u16) -> String {
        let circuit = self.editable.circuit();
        let mut parts: Vec<String> = circuit
            .edges()
            .iter()
            .filter(|e| e.dst == SignalSink::BoundaryOut(port))
            .map(|e| source_signature(circuit, e.src, e.hops))
            .collect();
        parts.sort();
        parts.join("|")
    }

    /// Actuates the refutations of this tick, those from index `from` on. A `Split` edit, of this
    /// tick or of an earlier actuation, re-signs a cone without ending its test, so each actuator
    /// gets the signature the cone has now (DR #70.20).
    fn actuate_refutations(&mut self, state: &mut InterventionalState, from: usize) {
        let split_tax = self.economy_config.split_code_tax;
        for r in &state.refutations[from..] {
            let law = &mut state.ports[usize::from(r.port)];
            law.sync(
                self.editable.circuit(),
                self.editable.economy().comparators(),
                r.port,
                split_tax,
            );
            // No test with this index: the refuted cone is already gone.
            let tested = law
                .hypotheses
                .iter()
                .position(|h| h.test_index == Some(r.test_index));
            if let Some(at) = tested {
                let signature = law.hypotheses[at].signature.clone();
                if self.actuate_refutation(r.port, &signature) {
                    // No surviving cone may inherit the verdict.
                    law.hypotheses.remove(at);
                } else {
                    state.actuation_failed += 1;
                }
            }
            // A refutation discards the evidence behind the lock (DR #69.2).
            law.lock.reset();
            self.reset_event_lock(usize::from(r.port));
        }
    }

    /// Removes the refuted structure: the losing comparator arm, or the single cone.
    fn actuate_refutation(&mut self, port: u16, signature: &str) -> bool {
        self.actuate_refutation_with_map(port, signature).is_some()
    }

    /// [`Self::actuate_refutation`]: `None` when it fails, else the node map and the promoted port
    /// of the edit, if one was needed.
    #[allow(clippy::option_option, clippy::type_complexity)]
    pub(super) fn actuate_refutation_with_map(
        &mut self,
        port: u16,
        signature: &str,
    ) -> Option<Option<(Vec<Option<NodeId>>, Option<u16>)>> {
        let circuit = self.editable.circuit();
        let arm = self
            .editable
            .economy()
            .comparators()
            .iter()
            .enumerate()
            .filter(|(_, comp)| comp.target_port == port)
            .find_map(|(idx, comp)| {
                circuit.edges().iter().find_map(|e| match e.dst {
                    SignalSink::NodeIn { node, port: input }
                        if node == comp.sub_node
                            && source_signature(circuit, e.src, e.hops) == signature =>
                    {
                        Some((idx, input == 0))
                    }
                    _ => None,
                })
            });
        if let Some((idx, prune_primary)) = arm {
            let map = self.excise_port_comparator_with_map(idx, prune_primary)?;
            return Some(Some((map, prune_primary.then_some(port))));
        }
        if self.driver_signature(port) != signature {
            // The refuted cone is already gone.
            return Some(None);
        }
        let comparators = self.editable.economy().comparators().to_vec();
        let pre_circuit = self.editable.circuit().clone();
        let (pruned, old_to_new) = prune_refuted_cone(&pre_circuit, port, &comparators)?;
        let pre_energies: Vec<f64> = self
            .editable
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy)
            .collect();
        let pre_sub_nodes: Vec<NodeId> = comparators.iter().map(|c| c.sub_node).collect();
        if self
            .editable
            .recompile_preserving_state(pruned, &old_to_new)
            .is_err()
        {
            return None;
        }
        self.record_structure_energy_delta(&pre_energies, &old_to_new);
        self.remap_comp_audit_ids(&pre_sub_nodes, &old_to_new);
        self.ledger.on_prune(
            self.editable.circuit(),
            self.economy_config.split_code_tax,
            &old_to_new,
        );
        self.apply_node_remap_to_windows(&old_to_new);
        self.reset_changed_ports(&pre_circuit, &old_to_new);
        Some(Some((old_to_new, None)))
    }

    /// Whether a tested cone of `port` reads an overridden sample on the current tick.
    pub(super) fn port_on_do_tick(&self, port: u16) -> bool {
        self.actions
            .as_ref()
            .is_some_and(|s| port < 64 && (s.do_ports >> port) & 1 == 1)
    }

    /// [`Self::observe_wake`] followed by the lock law, the refutation tests and their actuators.
    pub(super) fn observe_with_actions(
        &mut self,
        truth: &[u64],
        budget: &mut TickBudget,
    ) -> Option<f64> {
        let watched = self.growth_config.event_driven_search.then(|| {
            let predictions = self.pending_prediction.as_ref().map(|p| p.0.clone());
            (predictions, self.editable.economy().masked_ports())
        });
        let Some(mut state) = self.actions.take() else {
            let flux = self.observe_wake(truth, budget);
            if let Some((Some(predictions), masked)) = watched {
                self.feed_event_search(&predictions, truth, masked);
            }
            return flux;
        };
        let predictions = self
            .pending_prediction
            .as_ref()
            .expect("observe called with pending prediction")
            .0
            .clone();
        let editable = &self.editable;
        let mut pending = state.begin_tick(
            editable.circuit(),
            editable.economy().comparators(),
            self.economy_config.split_code_tax,
            editable.economy().masked_ports(),
            |port, arm| {
                arm_value(
                    editable.compiled(),
                    editable.state(),
                    &predictions,
                    port,
                    arm,
                )
            },
        );
        pending.registers = editable.state().registers().to_vec();
        // `observe_wake` reads `do_ports` while it updates the comparator windows.
        self.actions = Some(state);
        let flux = self.observe_wake(truth, budget);
        let mut state = self.actions.take().expect("interventional state");
        let before = state.refutations.len();
        let circuit = self.editable.circuit();
        state.finish_tick(&pending, truth, |port| circuit.output_width(port));
        self.advance_shadow(&mut state, truth);
        state.store_complete_entries();
        for (p, law) in state.ports.iter_mut().enumerate() {
            if p < 64 && (pending.masked >> p) & 1 == 1 {
                continue;
            }
            let port = p as u16;
            let tick = self.tick;
            let window = law.lock.window();
            law.lock.observe(tick, predictions[p], truth[p], || {
                self.lock_growth_guard(port, window)
            });
        }
        if self.growth_config.event_driven_search {
            self.feed_event_search(&predictions, truth, pending.masked);
        }
        self.actuate_refutations(&mut state, before);
        self.actions = Some(state);
        flux
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::substrate::Circuit;

    fn width() -> Width {
        Width::new(4).unwrap()
    }

    fn input(channel: u16) -> SignalSource {
        SignalSource::BoundaryIn(channel)
    }

    fn output(node: NodeId, port: u8) -> SignalSource {
        SignalSource::NodeOut { node, port }
    }

    fn node(circuit: &mut Circuit, primitive: Primitive, inputs: &[SignalSource]) -> NodeId {
        let node = circuit.add_node(primitive);
        for (port, &src) in (0u8..).zip(inputs) {
            circuit.connect(src, SignalSink::NodeIn { node, port });
        }
        node
    }

    fn drive(circuit: &mut Circuit, src: SignalSource, port: u16) {
        circuit.connect(src, SignalSink::BoundaryOut(port));
    }

    /// Channel 0 is overridden; ports 1 and 2 are scored.
    fn blank() -> Circuit {
        Circuit::new(width(), 3, 3, WireDelayMode::Combinational)
    }

    fn learner(circuit: Circuit, comparator: Option<(NodeId, NodeId)>) -> ArkheLearner {
        let mut editable =
            EditableCircuit::new(circuit, EconomyConfig::default()).expect("editable");
        if let Some((sub, eqz)) = comparator {
            editable
                .register_comparator(sub, eqz, 1, 1, 1)
                .expect("comparator");
        }
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0))
                .expect("learner");
        learner.set_action_mode(ActionMode::EpistemicGuided, &[], 2_000);
        learner
    }

    /// One tick of the live tests: every law predicts 0 and misses exactly on its do-ticks.
    fn tick(learner: &mut ArkheLearner, state: &mut InterventionalState, edit: Option<&Circuit>) {
        let u = state.ticks();
        // The first 64 ticks are passive; later every other sample of channel 0 is an override.
        let masked = u64::from(u >= 64 && u.is_multiple_of(2));
        let pending = state.begin_tick(
            learner.editable.circuit(),
            learner.editable.economy().comparators(),
            true,
            masked,
            |_, _| 0,
        );
        if let Some(after) = edit {
            apply(learner, after);
        }
        let miss = u64::from(u > 64 && u % 2 == 1);
        state.finish_tick(&pending, &[0, miss, miss], |_| width());
    }

    /// Recompiles to `after`, which only appends nodes to the live circuit or rewires it.
    fn apply(learner: &mut ArkheLearner, after: &Circuit) {
        let map: Vec<Option<NodeId>> = (0..learner.editable.circuit().node_count())
            .map(|i| Some(NodeId(i as u32)))
            .collect();
        learner
            .editable
            .recompile_preserving_state(after.clone(), &map)
            .expect("edit");
    }

    /// Cones left on `port` of the live circuit.
    fn laws(learner: &ArkheLearner, port: u16) -> Vec<String> {
        let mut law = learner.actions.as_ref().expect("state").ports[usize::from(port)].clone();
        law.sync(
            learner.editable.circuit(),
            learner.editable.economy().comparators(),
            port,
            true,
        );
        law.hypotheses.into_iter().map(|h| h.signature).collect()
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Edit {
        Never,
        EarlierTick,
        RefutingTick,
    }

    /// Runs the tests until a refutation, editing the circuit to `after` as `when` says, and
    /// actuates. Returns the ports refuted on that tick.
    fn refute(learner: &mut ArkheLearner, after: Option<&Circuit>, when: Edit) -> Vec<u16> {
        let mut state = *learner.actions.take().expect("state");
        // A dry run on a copy finds the refuting tick.
        let refuting = {
            let (mut copy, mut dry) = (learner.clone(), state.clone());
            while dry.refutations.is_empty() {
                tick(&mut copy, &mut dry, None);
                assert!(dry.ticks() < 200, "no refutation");
            }
            dry.ticks() - 1
        };
        while state.ticks() <= refuting {
            let u = state.ticks();
            let now = match when {
                Edit::EarlierTick => u == 66,
                Edit::RefutingTick => u == refuting,
                Edit::Never => false,
            };
            if now && when == Edit::EarlierTick {
                apply(learner, after.expect("edit"));
            }
            tick(
                learner,
                &mut state,
                after.filter(|_| now && when == Edit::RefutingTick),
            );
        }
        if let Some(after) = after {
            assert_eq!(learner.editable.circuit(), after, "the edit never happened");
        }
        let ports = state.refutations.iter().map(|r| r.port).collect();
        learner.actuate_refutations(&mut state, 0);
        assert_eq!(state.actuation_failed, 0);
        learner.actions = Some(Box::new(state));
        ports
    }

    /// Port 1 reads `Eqz(in0)`; with `split`, port 2 reads the same node behind a `Split`.
    fn single(split: bool) -> Circuit {
        let mut c = blank();
        let law = node(&mut c, Primitive::Eqz, &[input(0)]);
        if split {
            let fan = node(&mut c, Primitive::Split, &[output(law, 0)]);
            drive(&mut c, output(fan, 0), 1);
            drive(&mut c, output(fan, 1), 2);
        } else {
            drive(&mut c, output(law, 0), 1);
        }
        c
    }

    #[test]
    fn a_single_cone_refuted_after_a_split_edit_is_removed() {
        for when in [Edit::EarlierTick, Edit::RefutingTick] {
            let mut bare = blank();
            let law = node(&mut bare, Primitive::Eqz, &[input(0)]);
            drive(&mut bare, output(law, 0), 1);
            let mut fanned = blank();
            let law = node(&mut fanned, Primitive::Eqz, &[input(0)]);
            let fan = node(&mut fanned, Primitive::Split, &[output(law, 0)]);
            let other = node(&mut fanned, Primitive::Eqz, &[output(fan, 1)]);
            drive(&mut fanned, output(fan, 0), 1);
            drive(&mut fanned, output(other, 0), 0);
            let mut learner = learner(bare, None);
            assert_eq!(refute(&mut learner, Some(&fanned), when), [1]);
            assert!(laws(&learner, 1).is_empty(), "{:?}", laws(&learner, 1));
        }
    }

    #[test]
    fn a_second_refutation_of_the_tick_is_removed_after_the_first_re_signs_it() {
        let mut learner = learner(single(true), None);
        assert_eq!(refute(&mut learner, None, Edit::Never), [1, 2]);
        assert!(laws(&learner, 1).is_empty());
        assert!(laws(&learner, 2).is_empty(), "{:?}", laws(&learner, 2));
    }

    /// Comparator of port 1 over two `Eqz(Eqz(in0))` arms that share the inner node through a
    /// `Split`; with `tap`, port 2 also reads the primary arm.
    fn comparator(tap: bool) -> (Circuit, (NodeId, NodeId)) {
        let mut c = blank();
        let inner = node(&mut c, Primitive::Eqz, &[input(0)]);
        let shared = node(&mut c, Primitive::Split, &[output(inner, 0)]);
        let primary = node(&mut c, Primitive::Eqz, &[output(shared, 0)]);
        let alt = node(&mut c, Primitive::Eqz, &[output(shared, 1)]);
        let fan = node(&mut c, Primitive::Split, &[output(primary, 0)]);
        drive(&mut c, output(fan, 0), 1);
        let sub = node(&mut c, Primitive::Sub, &[output(fan, 1), output(alt, 0)]);
        let eqz = node(&mut c, Primitive::Eqz, &[output(sub, 0)]);
        if tap {
            let more = node(&mut c, Primitive::Split, &[output(alt, 0)]);
            c.disconnect(output(alt, 0), SignalSink::NodeIn { node: sub, port: 1 });
            c.connect(output(more, 0), SignalSink::NodeIn { node: sub, port: 1 });
            drive(&mut c, output(more, 1), 2);
        }
        (c, (sub, eqz))
    }

    #[test]
    fn both_comparator_arms_refuted_on_one_tick_are_removed() {
        let (circuit, sites) = comparator(false);
        let mut learner = learner(circuit, Some(sites));
        assert_eq!(refute(&mut learner, None, Edit::Never), [1, 1]);
        assert!(laws(&learner, 1).is_empty(), "{:?}", laws(&learner, 1));
    }

    #[test]
    fn a_comparator_arm_refuted_after_a_split_edit_is_removed() {
        for when in [Edit::EarlierTick, Edit::RefutingTick] {
            let (circuit, sites) = comparator(false);
            let (tapped, _) = comparator(true);
            let mut learner = learner(circuit, Some(sites));
            assert_eq!(refute(&mut learner, Some(&tapped), when), [1, 1]);
            assert!(laws(&learner, 1).is_empty(), "{:?}", laws(&learner, 1));
        }
    }
}
