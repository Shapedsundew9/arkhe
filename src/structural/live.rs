//! Live circuit driver executing closed-loop substrate and metabolic steps.

use std::fmt;

use crate::rng::SeedBank;
use crate::structural::economy::{
    ComparatorSite, EconomyConfig, EconomyError, EconomyState, EconomyTick, ExecutionPhase,
};
use crate::structural::sensitivity::{
    ComparatorCausalAncestry, ComparatorTarget, SensitivityError, assemble_causal_ancestry,
    assemble_causal_ancestry_with_comparators, counterfactual_sensitivity,
    counterfactual_sensitivity_with_comparators,
};
use crate::substrate::{
    Circuit, CompiledCircuit, EvalError, InvariantError, NodeId, Primitive, ScalarState,
    SignalSink, SignalSource,
};

/// Result of settling one live tick against observed facts.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveTick {
    /// Clock index of the evaluated tick.
    pub tick: u64,
    /// Predictions emitted across all output ports for this tick.
    pub predictions: Vec<u64>,
    /// Centered surprisal or score paid across all output ports (`0.0` in Sleep).
    pub port_rewards: Vec<f64>,
    /// Centered prequential rewards paid across registered comparators (empty if `M == 0`).
    pub comparator_rewards: Vec<f64>,
    /// Primary wire values observed at each comparator's `sub_node.in(0)`.
    pub comparator_primary: Vec<u64>,
    /// Alternative wire values observed at each comparator's `sub_node.in(1)`.
    pub comparator_alt: Vec<u64>,
    /// Equality detector values observed at each comparator's `eqz_node` output.
    pub comparator_eqz: Vec<u64>,
    /// Metabolic reserve delta and maintenance accounting.
    pub economy: EconomyTick,
}

/// Errors raised during closed-loop live circuit stepping.
#[derive(Debug)]
pub enum LiveError {
    /// Substrate evaluation failure.
    Eval(EvalError),
    /// Counterfactual sensitivity or causal ancestry failure.
    Sensitivity(SensitivityError),
    /// Metabolic accounting, reward scoring, or trace failure.
    Economy(EconomyError),
    /// Circuit lowering or compilation invariant failure.
    Invariant(InvariantError),
    /// Out-of-order execution of the predict/settle cycle.
    Protocol(&'static str),
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Eval(err) => write!(f, "evaluation error: {err}"),
            Self::Sensitivity(err) => write!(f, "sensitivity error: {err}"),
            Self::Economy(err) => write!(f, "economy error: {err}"),
            Self::Invariant(err) => write!(f, "invariant error: {err}"),
            Self::Protocol(msg) => write!(f, "protocol error: {msg}"),
        }
    }
}

impl std::error::Error for LiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Eval(err) => Some(err),
            Self::Sensitivity(err) => Some(err),
            Self::Economy(err) => Some(err),
            Self::Invariant(err) => Some(err),
            Self::Protocol(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Pending {
    predictions: Vec<u64>,
    ancestry: ComparatorCausalAncestry,
    comparator_primary: Vec<u64>,
    comparator_alt: Vec<u64>,
    comparator_eqz: Vec<u64>,
}

/// Closed-loop driver running a fixed circuit through metabolic accounting.
pub struct LiveCircuit {
    circuit: Circuit,
    compiled: CompiledCircuit,
    state: ScalarState,
    economy: EconomyState,
    seed_bank: SeedBank,
    sample_count: usize,
    tick: u64,
    pending: Option<Pending>,
}

impl LiveCircuit {
    /// Initializes a live execution harness for `circuit` with description debts.
    pub fn new(
        circuit: Circuit,
        description_debts: &[f64],
        config: EconomyConfig,
        seed_bank: SeedBank,
        sample_count: usize,
    ) -> Result<Self, LiveError> {
        if description_debts.len() != circuit.node_count() {
            return Err(LiveError::Economy(EconomyError::DimensionMismatch));
        }
        let compiled = circuit.compile().map_err(LiveError::Invariant)?;
        let state = ScalarState::new(&compiled);
        let obs_horizon = crate::structural::growth::observation_horizon(
            &config,
            &crate::structural::growth::GrowthConfig::default(),
        );
        let output_widths = circuit.output_widths();
        let mut economy = EconomyState::new_with_port_widths(
            config,
            circuit.width(),
            &output_widths,
            circuit.node_count(),
            compiled.total_registers(),
            obs_horizon,
        )
        .map_err(LiveError::Economy)?;
        economy.assign_sprout_debts(description_debts);

        Ok(Self {
            circuit,
            compiled,
            state,
            economy,
            seed_bank,
            sample_count,
            tick: 0,
            pending: None,
        })
    }

    /// Current execution phase (`Wake` or `Sleep`).
    #[must_use]
    pub const fn phase(&self) -> ExecutionPhase {
        self.economy.phase()
    }

    /// Switches execution phase between `Wake` and `Sleep` (freezes wake null models in `Sleep`).
    pub fn set_phase(&mut self, phase: ExecutionPhase) -> Result<(), LiveError> {
        if self.pending.is_some() {
            return Err(LiveError::Protocol(
                "set_phase called with pending prediction",
            ));
        }
        self.economy.set_phase(phase);
        Ok(())
    }

    /// Registers an internal comparator `EQZ(SUB(primary, alt))` attached to `target_port`.
    pub fn register_comparator(
        &mut self,
        sub_node: NodeId,
        eqz_node: NodeId,
        target_port: u16,
        primary_channel_mask: u64,
        alt_channel_mask: u64,
    ) -> Result<usize, LiveError> {
        if self.pending.is_some() {
            return Err(LiveError::Protocol(
                "register_comparator called with pending prediction",
            ));
        }
        let valid_nodes = matches!(
            self.circuit.nodes().get(sub_node.index()),
            Some(Primitive::Sub)
        ) && matches!(
            self.circuit.nodes().get(eqz_node.index()),
            Some(Primitive::Eqz)
        ) && self
            .compiled
            .node_input_wires()
            .get(sub_node.index())
            .is_some_and(|wires| wires.len() == 2)
            && usize::from(target_port) < usize::from(self.circuit.num_outputs())
            && self.circuit.node_input_width(sub_node) == self.circuit.output_width(target_port)
            && self.circuit.node_input_width(eqz_node) == self.circuit.output_width(target_port);
        if !valid_nodes {
            return Err(LiveError::Economy(EconomyError::DimensionMismatch));
        }
        self.economy
            .register_comparator(
                sub_node,
                eqz_node,
                target_port,
                primary_channel_mask,
                alt_channel_mask,
            )
            .map_err(LiveError::Economy)
    }

    /// Steps the substrate with `inputs`, records activity, computes sensitivity and
    /// ancestry, caches them, and returns the predictions. Errors if called twice without `settle`.
    pub fn predict(&mut self, inputs: &[u64]) -> Result<Vec<u64>, LiveError> {
        if self.pending.is_some() {
            return Err(LiveError::Protocol(
                "predict called with pending prediction",
            ));
        }
        let mut predictions = vec![0u64; usize::from(self.circuit.num_outputs())];
        self.state
            .step(&self.compiled, inputs, &mut predictions)
            .map_err(LiveError::Eval)?;
        let node_outputs = node_output_values(&self.circuit, &self.state);
        self.economy
            .record_activity(&node_outputs)
            .map_err(LiveError::Economy)?;

        let comparators = self.economy.comparators();
        let is_sleep = self.economy.phase() == ExecutionPhase::Sleep;
        let (ancestry, comparator_primary, comparator_alt, comparator_eqz) =
            if comparators.is_empty() && !is_sleep {
                let snapshot = counterfactual_sensitivity(
                    &self.circuit,
                    &self.compiled,
                    &self.state,
                    self.seed_bank,
                    self.tick,
                    self.sample_count,
                )
                .map_err(LiveError::Sensitivity)?;
                let activity = self.economy.activity();
                let base = assemble_causal_ancestry(
                    &self.circuit,
                    &self.compiled,
                    &self.state,
                    &snapshot,
                    &activity,
                    self.economy.register_eligibility(),
                    self.economy.config().trace_discount,
                )
                .map_err(LiveError::Sensitivity)?;
                (
                    ComparatorCausalAncestry {
                        base,
                        comparator_shares: Vec::new(),
                    },
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                )
            } else {
                let targets: Vec<ComparatorTarget> =
                    comparators.iter().map(ComparatorSite::target).collect();
                let wires = self.state.wire_values();
                let mut pri_vals = Vec::with_capacity(comparators.len());
                let mut alt_vals = Vec::with_capacity(comparators.len());
                let mut eqz_vals = Vec::with_capacity(comparators.len());
                for comp in comparators {
                    let sub_inputs = &self.compiled.node_input_wires()[comp.sub_node.index()];
                    pri_vals.push(wires[sub_inputs[0]]);
                    alt_vals.push(wires[sub_inputs[1]]);
                    eqz_vals.push(node_outputs[comp.eqz_node.index()]);
                }
                let snapshot = counterfactual_sensitivity_with_comparators(
                    &self.circuit,
                    &self.compiled,
                    &self.state,
                    self.seed_bank,
                    self.tick,
                    self.sample_count,
                    &targets,
                )
                .map_err(LiveError::Sensitivity)?;
                let activity = self.economy.activity();
                let comp_ancestry = assemble_causal_ancestry_with_comparators(
                    &self.circuit,
                    &self.compiled,
                    &self.state,
                    &snapshot,
                    &activity,
                    self.economy.register_eligibility(),
                    self.economy.config().trace_discount,
                    &targets,
                    is_sleep,
                )
                .map_err(LiveError::Sensitivity)?;
                (comp_ancestry, pri_vals, alt_vals, eqz_vals)
            };

        self.pending = Some(Pending {
            predictions: predictions.clone(),
            ancestry,
            comparator_primary,
            comparator_alt,
            comparator_eqz,
        });
        Ok(predictions)
    }

    /// Scores the cached predictions against `facts`, applies the conserved payout and
    /// maintenance via `apply_causal_tick`, increments `tick`. Errors if no prediction is pending.
    pub fn settle(&mut self, facts: &[u64]) -> Result<LiveTick, LiveError> {
        self.settle_core(Some(facts))
    }

    /// Settles one pending prediction during [`ExecutionPhase::Sleep`] with no external observations.
    pub fn settle_sleep(&mut self) -> Result<LiveTick, LiveError> {
        if self.economy.phase() != ExecutionPhase::Sleep {
            return Err(LiveError::Protocol(
                "settle_sleep called outside ExecutionPhase::Sleep",
            ));
        }
        self.settle_core(None)
    }

    fn settle_core(&mut self, facts: Option<&[u64]>) -> Result<LiveTick, LiveError> {
        let Some(pending) = self.pending.take() else {
            return Err(LiveError::Protocol(
                "settle called without pending prediction",
            ));
        };
        let is_sleep = self.economy.phase() == ExecutionPhase::Sleep;
        let has_comparators = !self.economy.comparators().is_empty();

        let port_rewards = if is_sleep {
            if let Some(f) = facts
                && f.len() != self.economy.scorers().len()
            {
                return Err(LiveError::Economy(EconomyError::DimensionMismatch));
            }
            vec![0.0; self.economy.scorers().len()]
        } else {
            let Some(f) = facts else {
                return Err(LiveError::Protocol("settle called without wake facts"));
            };
            self.economy
                .observe_predictions(&pending.predictions, f)
                .map_err(LiveError::Economy)?
        };

        let mut maintenance = vec![0.0; self.circuit.node_count()];
        for (index, node) in self.economy.nodes_mut().iter_mut().enumerate() {
            if !node.debt_paid && node.juvenile_ticks == 0 {
                maintenance[index] = node.description_debt;
                node.debt_paid = true;
            }
        }

        let (comparator_rewards, economy_tick) = if !has_comparators && !is_sleep {
            let econ_tick = self
                .economy
                .apply_causal_tick(&port_rewards, &pending.ancestry.base, &maintenance)
                .map_err(LiveError::Economy)?;
            (Vec::new(), econ_tick)
        } else {
            let comp_obs = self
                .economy
                .observe_comparators(
                    &pending.comparator_primary,
                    &pending.comparator_alt,
                    &pending.comparator_eqz,
                    facts,
                )
                .map_err(LiveError::Economy)?;
            let econ_tick = self
                .economy
                .apply_causal_tick_with_comparators(
                    &port_rewards,
                    &comp_obs.rewards,
                    comp_obs.agreements,
                    comp_obs.disagreements,
                    &pending.ancestry,
                    &maintenance,
                )
                .map_err(LiveError::Economy)?;
            (comp_obs.rewards, econ_tick)
        };

        let live_tick = LiveTick {
            tick: self.tick,
            predictions: pending.predictions,
            port_rewards,
            comparator_rewards,
            comparator_primary: pending.comparator_primary,
            comparator_alt: pending.comparator_alt,
            comparator_eqz: pending.comparator_eqz,
            economy: economy_tick,
        };
        self.tick += 1;
        Ok(live_tick)
    }

    /// Abstract circuit topology.
    #[must_use]
    pub const fn circuit(&self) -> &Circuit {
        &self.circuit
    }

    /// Metabolic economy state.
    #[must_use]
    pub const fn economy(&self) -> &EconomyState {
        &self.economy
    }

    /// Mutable metabolic economy state.
    pub fn economy_mut(&mut self) -> &mut EconomyState {
        &mut self.economy
    }

    /// Live substrate register and wire state.
    #[must_use]
    pub const fn state(&self) -> &ScalarState {
        &self.state
    }

    /// Current tick index.
    #[must_use]
    pub const fn tick(&self) -> u64 {
        self.tick
    }
}

/// Description debts for a circuit (Level-0 palette).
#[must_use]
pub fn well_mixed_description_debts(circuit: &Circuit) -> Vec<f64> {
    crate::metrics::circuit_node_description_debts(circuit, 0)
}

/// WellMixed wire steps: 1 per incoming NodeIn edge + 1 per BoundaryOut edge driven by the node.
#[must_use]
pub fn well_mixed_wire_steps(circuit: &Circuit) -> Vec<u32> {
    let mut steps = vec![0u32; circuit.node_count()];
    for edge in circuit.edges() {
        let charged_node = match (edge.src, edge.dst) {
            (_, SignalSink::NodeIn { node, .. }) => Some(node),
            (SignalSource::NodeOut { node, .. }, SignalSink::BoundaryOut(_)) => Some(node),
            _ => None,
        };
        if let Some(total) = charged_node.and_then(|node| steps.get_mut(node.index())) {
            *total = total.saturating_add(1);
        }
    }
    steps
}

/// Value of output port 0 of every node on the current tick (from `state.wire_values()`).
#[must_use]
pub fn node_output_values(circuit: &Circuit, state: &ScalarState) -> Vec<u64> {
    let mut node_out_base = Vec::with_capacity(circuit.node_count());
    let mut next_wire = usize::from(circuit.num_inputs());
    for primitive in circuit.nodes() {
        node_out_base.push(next_wire);
        next_wire += usize::from(primitive.output_arity());
    }
    node_out_base
        .into_iter()
        .map(|wire| state.wire_values()[wire])
        .collect()
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
