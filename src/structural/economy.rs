//! Metabolic reserves, surprisal rewards, maintenance, and conserved trophic flux.

use serde::{Deserialize, Serialize};

pub use crate::metrics::mdl::channel_independence_weight;
use crate::metrics::{NullModelKind, PointForecastScorer};
use crate::structural::sensitivity::{
    CausalAncestry, ComparatorCausalAncestry, ComparatorTarget, NodeActivity,
};
use crate::substrate::{NodeId, Width};

/// Reward rule used to pay exact-match predictions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RewardMode {
    /// Calibrated sequential point-forecast reward over prequential null model (D2, default).
    #[default]
    CalibratedPointForecast,
    /// Exact-match surprisal minus its pre-observation blind-luck expectation.
    CenteredSurprisal,
    /// Exact-match surprisal without chance-baseline subtraction.
    UncenteredSurprisal,
    /// Exact-match reward centered at the uniform chance accuracy.
    RawAccuracy,
}

/// Scores a single causal `(prediction, fact)` step against `scorer` under `mode`, advancing the
/// underlying null model identically to online [`EconomyState::score_port_single`].
pub fn score_with_reward_mode(
    scorer: &mut PointForecastScorer,
    mode: RewardMode,
    width: Width,
    prediction: u64,
    fact: u64,
) -> f64 {
    match mode {
        RewardMode::CalibratedPointForecast => scorer.observe(prediction, fact),
        RewardMode::CenteredSurprisal => {
            let prediction = width.normalize(prediction);
            let fact = width.normalize(fact);
            let p = scorer.null_model().probability(prediction);
            let surprisal = -p.log2();
            let correct = if prediction == fact { 1.0 } else { 0.0 };
            let r = (correct - p) * surprisal;
            scorer.null_model_mut().observe_and_surprisal(fact);
            r
        }
        RewardMode::UncenteredSurprisal => {
            let prediction = width.normalize(prediction);
            let fact = width.normalize(fact);
            let r = if prediction == fact {
                -scorer.null_model().probability(fact).log2()
            } else {
                0.0
            };
            scorer.null_model_mut().observe_and_surprisal(fact);
            r
        }
        RewardMode::RawAccuracy => {
            let prediction = width.normalize(prediction);
            let fact = width.normalize(fact);
            let correct = if prediction == fact { 1.0 } else { 0.0 };
            let r = correct - 2.0f64.powi(-i32::from(width.bits()));
            scorer.null_model_mut().observe_and_surprisal(fact);
            r
        }
    }
}

const fn default_true() -> bool {
    true
}

/// Numerical floor on `1 - q` in the HorizonDerived mismatch-loss ceiling to prevent `log2(./0)`.
pub const RESERVE_MISMATCH_DENOM_FLOOR: f64 = 1e-12;

/// Policy governing metabolic reserve ceilings on mature nodes (§3.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum ReserveCap {
    /// Grounded horizon-derived reserve ceiling (Option B, Charter §3.1.2).
    /// $E_{\max}(v) = \max(E_{\text{init}}, W_{\text{obs}} \cdot \text{drain\_loss})$.
    #[default]
    HorizonDerived,
    /// Uncapped: reserves accumulate unbounded (exact conservation).
    Uncapped,
    /// Fixed scalar reserve cap in bits.
    Fixed(f64),
}

/// Node-economy settings. The defaults are the preregistered M1 values.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EconomyConfig {
    /// Discount applied to ancestry carried through synchronous registers.
    pub trace_discount: f64,
    /// Initial reserve assigned to each placed node.
    pub initial_energy: f64,
    /// Minimum statistical maturation floor $t_{\text{juv,min}}$ (`128 = 2 * W_diag`; `0` in
    /// conservation tests) protecting new nodes from maintenance and negative payout; actual
    /// Stage-2 / Stage-3 grace extends dynamically up to $2 W_{\text{obs}}$ via per-node debt
    /// amortization (`M2B-B1`).
    pub juvenile_ticks: u32,
    /// Reserve ceiling policy.
    pub reserve_cap: ReserveCap,
    /// Null model used to compute prequential reward.
    pub null_model: NullModelKind,
    /// Exact-match reward rule.
    pub reward_mode: RewardMode,
    /// Whether Split nodes and their second outgoing wire pay description debt / code length.
    #[serde(default = "default_true")]
    pub split_code_tax: bool,
}

impl Default for EconomyConfig {
    fn default() -> Self {
        Self {
            trace_discount: 0.90,
            initial_energy: 4.0,
            juvenile_ticks: 128,
            reserve_cap: ReserveCap::HorizonDerived,
            null_model: NullModelKind::LaplaceFrequency,
            reward_mode: RewardMode::CalibratedPointForecast,
            split_code_tax: true,
        }
    }
}

impl EconomyConfig {
    /// Checks that energy and trace settings are finite and physically meaningful.
    pub fn validate(self) -> Result<(), EconomyError> {
        if !self.trace_discount.is_finite()
            || !(0.0..1.0).contains(&self.trace_discount)
            || !self.initial_energy.is_finite()
            || self.initial_energy <= 0.0
        {
            return Err(EconomyError::InvalidConfig);
        }
        if let ReserveCap::Fixed(cap) = self.reserve_cap
            && (!cap.is_finite() || cap < self.initial_energy)
        {
            return Err(EconomyError::InvalidConfig);
        }
        Ok(())
    }
}

/// Energy and persistent activity state for one node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeEconomy {
    /// Current metabolic reserve in bits.
    pub energy: f64,
    /// Remaining juvenile grace ticks.
    pub juvenile_ticks: u32,
    /// Monotonic ring-identity activity history for this node.
    pub activity: NodeActivity,
    /// Allocated marginal description debt $\Delta L_v$ in bits (D1b.3).
    pub description_debt: f64,
    /// Whether this node has paid its lump-sum maturity debt upon graduation.
    pub debt_paid: bool,
    /// Smoothed effective mismatch drain rate for `ReserveCap::HorizonDerived` reserve stability.
    pub smoothed_drain_rate: f64,
}

/// Error returned by invalid economy configuration or incompatible tick data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EconomyError {
    /// One or more economy configuration values violate the documented bounds.
    InvalidConfig,
    /// Reward, ancestry, or maintenance dimensions do not match the state.
    DimensionMismatch,
    /// Energy, maintenance, or ancestry contains a non-finite or invalid value.
    InvalidTickData,
    /// A non-zero reward has no causal ancestry to receive it.
    MissingAncestry { port: usize },
    /// A non-zero comparator reward has no causal ancestry to receive it.
    MissingComparatorAncestry { comparator: usize },
    /// The requested register index is outside the eligibility table.
    InvalidRegister { register: usize },
    /// A node or register remapping contains an out-of-range or duplicate destination.
    InvalidStructureMapping,
}

impl std::fmt::Display for EconomyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig => write!(f, "invalid metabolic economy configuration"),
            Self::DimensionMismatch => write!(f, "economy tick dimensions do not match state"),
            Self::InvalidTickData => write!(f, "economy tick data must be finite and non-negative"),
            Self::MissingAncestry { port } => {
                write!(f, "reward on output port {port} has no causal ancestry")
            }
            Self::MissingComparatorAncestry { comparator } => {
                write!(
                    f,
                    "reward on comparator {comparator} has no causal ancestry"
                )
            }
            Self::InvalidRegister { register } => {
                write!(f, "register {register} is outside the eligibility table")
            }
            Self::InvalidStructureMapping => {
                write!(
                    f,
                    "node or register mapping is not a valid partial bijection"
                )
            }
        }
    }
}

impl std::error::Error for EconomyError {}

/// Execution phase controlling boundary supervision and comparator scoring (Charter DR #40).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionPhase {
    /// Supervised wake phase: boundary ports and comparators score against external ground truth.
    #[default]
    Wake,
    /// Unsupervised sleep/loopback phase: boundary rewards are zero (`0.0`) and comparators score
    /// internal agreement `alt == primary` against each target port's frozen wake null model.
    Sleep,
}

/// Registered internal comparator site `EQZ(SUB(primary, alt))` attached to boundary port `p`.
#[derive(Clone, Debug)]
pub struct ComparatorSite {
    /// Difference node `SUB(primary, alt)` (`in(0)` = primary, `in(1)` = alt).
    pub sub_node: NodeId,
    /// Equality detector `EQZ(sub_node)`.
    pub eqz_node: NodeId,
    /// Target boundary output port $p$ supplying the calibrated wake null model $P_{\text{null}}^{(p)}$.
    pub target_port: u16,
    /// Source-channel bitmask for the primary derivation (`sub_node.in(0)`).
    pub primary_channel_mask: u64,
    /// Source-channel bitmask for the alternative derivation (`sub_node.in(1)`).
    pub alt_channel_mask: u64,
    /// Wake prequential scorer tracking port $p$'s wake null model $P_{\text{null}}^{(p)}$.
    pub scorer: PointForecastScorer,
    /// Sleep-segment scorer operating against a frozen copy of the wake null model $P_{\text{null}}^{(p)}$.
    sleep_scorer: Option<PointForecastScorer>,
}

impl ComparatorSite {
    /// Substrate node pair (`sub_node`, `eqz_node`) used for causal sensitivity and ancestry.
    #[must_use]
    pub const fn target(&self) -> ComparatorTarget {
        ComparatorTarget {
            sub_node: self.sub_node,
            eqz_node: self.eqz_node,
        }
    }

    /// Source-channel independence weight $\iota(a, b) = \frac{1}{|C_a \cap C_b| + 1}$
    /// applied to positive internal agreement in sleep.
    #[must_use]
    pub fn sleep_agreement_weight(&self) -> f64 {
        channel_independence_weight(self.primary_channel_mask, self.alt_channel_mask)
    }

    /// Active sleep-segment scorer when inside [`ExecutionPhase::Sleep`].
    #[must_use]
    pub const fn sleep_scorer(&self) -> Option<&PointForecastScorer> {
        self.sleep_scorer.as_ref()
    }

    /// Active scorer for the current phase (Sleep segment scorer if present, else Wake scorer).
    #[must_use]
    pub fn active_scorer(&self) -> &PointForecastScorer {
        self.sleep_scorer.as_ref().unwrap_or(&self.scorer)
    }
}

/// Output of scoring all registered comparators for a single tick.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparatorObservation {
    /// Net prequential reward for each comparator in bits (zero when empty).
    pub rewards: Vec<f64>,
    /// Count of comparators reporting agreement (`eqz_node == 1`) on this tick.
    pub agreements: u64,
    /// Count of comparators reporting disagreement (`eqz_node == 0`) on this tick.
    pub disagreements: u64,
}

/// Result of applying one tick of metabolic flux and maintenance.
#[derive(Clone, Debug, PartialEq)]
pub struct EconomyTick {
    /// Total net reward across output ports and registered comparators.
    pub net_flux: f64,
    /// Net reward contributed by registered comparators on this tick (`0.0` if none).
    pub comparator_flux: f64,
    /// Number of registered comparators reporting agreement (`eqz_node == 1`) on this tick.
    pub comparator_agreements: u64,
    /// Number of registered comparators reporting disagreement (`eqz_node == 0`) on this tick.
    pub comparator_disagreements: u64,
    /// Total maintenance actually deducted (juveniles are exempt).
    pub maintenance: f64,
    /// Per-node payout from port and comparator rewards before maintenance and clipping.
    pub node_credit: Vec<f64>,
    /// Per-node net energy change after reserve clipping.
    pub node_delta: Vec<f64>,
    /// Nodes whose mature reserves are now depleted.
    pub starved_nodes: Vec<usize>,
    /// Number of nodes whose reserves were clipped by max_energy_reserve on this tick.
    pub clipped_nodes: usize,
    /// Total energy bits clipped by max_energy_reserve on this tick.
    pub clipped_bits: f64,
    /// Number of mature nodes for which `1 - q` hit `RESERVE_MISMATCH_DENOM_FLOOR` on this tick.
    pub mismatch_floored_nodes: usize,
}

/// Node-local reserves, port null models, and synchronous-register eligibility traces.
#[derive(Clone, Debug)]
pub struct EconomyState {
    config: EconomyConfig,
    width: Width,
    observation_horizon: usize,
    nodes: Vec<NodeEconomy>,
    scorers: Vec<PointForecastScorer>,
    register_eligibility: Vec<Vec<f64>>,
    phase: ExecutionPhase,
    pause_juvenile_countdown: bool,
    comparators: Vec<ComparatorSite>,
    comparator_agreement_ticks: u64,
    comparator_disagreement_ticks: u64,
    cumulative_comparator_flux: f64,
    /// Ports whose channel is overridden on the pending wake tick (DR #69.8).
    masked_ports: u64,
}

impl EconomyState {
    /// Creates energy state for `nodes`, `outputs`, `registers`, and unified observation horizon `W_obs`.
    pub fn new(
        config: EconomyConfig,
        width: Width,
        nodes: usize,
        outputs: usize,
        registers: usize,
        observation_horizon: usize,
    ) -> Result<Self, EconomyError> {
        let output_widths = vec![width; outputs];
        Self::new_with_port_widths(
            config,
            width,
            &output_widths,
            nodes,
            registers,
            observation_horizon,
        )
    }

    /// Creates energy state with explicit per-port output [`Width`]s (`W2` heterogeneous circuits).
    pub fn new_with_port_widths(
        config: EconomyConfig,
        width: Width,
        output_widths: &[Width],
        nodes: usize,
        registers: usize,
        observation_horizon: usize,
    ) -> Result<Self, EconomyError> {
        config.validate()?;
        if observation_horizon == 0 {
            return Err(EconomyError::InvalidConfig);
        }
        let node_state = NodeEconomy {
            energy: config.initial_energy,
            juvenile_ticks: config.juvenile_ticks,
            activity: NodeActivity::default(),
            description_debt: 0.0,
            debt_paid: false,
            smoothed_drain_rate: 0.0,
        };
        Ok(Self {
            config,
            width,
            observation_horizon,
            nodes: vec![node_state; nodes],
            scorers: output_widths
                .iter()
                .map(|&port_w| PointForecastScorer::new(port_w, config.null_model))
                .collect(),
            register_eligibility: vec![vec![0.0; nodes]; registers],
            phase: ExecutionPhase::Wake,
            pause_juvenile_countdown: false,
            comparators: Vec::new(),
            comparator_agreement_ticks: 0,
            comparator_disagreement_ticks: 0,
            cumulative_comparator_flux: 0.0,
            masked_ports: 0,
        })
    }

    /// Returns the bit-width configured for output `port`.
    #[must_use]
    pub fn port_width(&self, port: usize) -> Option<Width> {
        self.scorers.get(port).map(PointForecastScorer::width)
    }

    /// Returns all output port bit-widths in port index order.
    #[must_use]
    pub fn output_widths(&self) -> Vec<Width> {
        self.scorers
            .iter()
            .map(PointForecastScorer::width)
            .collect()
    }

    /// Current execution phase (`Wake` or `Sleep`).
    #[must_use]
    pub const fn phase(&self) -> ExecutionPhase {
        self.phase
    }

    /// Whether `juvenile_ticks` countdown is temporarily paused (e.g., during M4a sleep segments).
    #[must_use]
    pub const fn pause_juvenile_countdown(&self) -> bool {
        self.pause_juvenile_countdown
    }

    /// Toggles pausing of `juvenile_ticks` countdown inside tick evaluation.
    pub fn set_pause_juvenile_countdown(&mut self, paused: bool) {
        self.pause_juvenile_countdown = paused;
    }

    /// Transitions execution phase, initializing or clearing per-segment Sleep scorers against
    /// frozen wake null models without mutating Wake state.
    pub fn set_phase(&mut self, phase: ExecutionPhase) {
        if self.phase == phase {
            return;
        }
        match phase {
            ExecutionPhase::Sleep => {
                for comp in &mut self.comparators {
                    let wake_null = self
                        .scorers
                        .get(usize::from(comp.target_port))
                        .map_or_else(|| comp.scorer.null_model(), PointForecastScorer::null_model);
                    let mut sleep_scorer =
                        PointForecastScorer::new(wake_null.width(), wake_null.kind());
                    *sleep_scorer.null_model_mut() = wake_null.clone();
                    comp.sleep_scorer = Some(sleep_scorer);
                }
            }
            ExecutionPhase::Wake => {
                for comp in &mut self.comparators {
                    comp.sleep_scorer = None;
                }
            }
        }
        self.phase = phase;
    }

    /// Registered comparator sites.
    #[must_use]
    pub fn comparators(&self) -> &[ComparatorSite] {
        &self.comparators
    }

    /// Mutable reference to registered comparator sites.
    pub fn comparators_mut(&mut self) -> &mut Vec<ComparatorSite> {
        &mut self.comparators
    }

    /// Cumulative comparator agreement ticks (`eqz_node == 1`).
    #[must_use]
    pub const fn comparator_agreement_ticks(&self) -> u64 {
        self.comparator_agreement_ticks
    }

    /// Cumulative comparator disagreement ticks (`eqz_node == 0`).
    #[must_use]
    pub const fn comparator_disagreement_ticks(&self) -> u64 {
        self.comparator_disagreement_ticks
    }

    /// Cumulative net flux (in bits) credited through registered comparators.
    #[must_use]
    pub const fn cumulative_comparator_flux(&self) -> f64 {
        self.cumulative_comparator_flux
    }

    /// Registers a comparator `EQZ(SUB(primary, alt))` targeting output port `target_port`,
    /// initializing its scorer to port `target_port`'s current wake null model $P_{\text{null}}^{(p)}$.
    pub fn register_comparator(
        &mut self,
        sub_node: NodeId,
        eqz_node: NodeId,
        target_port: u16,
        primary_channel_mask: u64,
        alt_channel_mask: u64,
    ) -> Result<usize, EconomyError> {
        if sub_node.index() >= self.nodes.len()
            || eqz_node.index() >= self.nodes.len()
            || usize::from(target_port) >= self.scorers.len()
        {
            return Err(EconomyError::DimensionMismatch);
        }
        if sub_node == eqz_node
            || self
                .comparators
                .iter()
                .any(|c| c.sub_node == sub_node || c.eqz_node == eqz_node)
        {
            return Err(EconomyError::InvalidStructureMapping);
        }
        let wake_null = self.scorers[usize::from(target_port)].null_model().clone();
        let mut scorer = PointForecastScorer::new(wake_null.width(), wake_null.kind());
        *scorer.null_model_mut() = wake_null;
        let sleep_scorer = if self.phase == ExecutionPhase::Sleep {
            Some(scorer.clone())
        } else {
            None
        };
        self.comparators.push(ComparatorSite {
            sub_node,
            eqz_node,
            target_port,
            primary_channel_mask,
            alt_channel_mask,
            scorer,
            sleep_scorer,
        });
        Ok(self.comparators.len() - 1)
    }

    /// Removes comparator `index`, returning it if it existed.
    pub fn remove_comparator(&mut self, index: usize) -> Option<ComparatorSite> {
        if index < self.comparators.len() {
            Some(self.comparators.remove(index))
        } else {
            None
        }
    }

    /// Unified observation horizon $W_{\text{obs}}$ in ticks used by HorizonDerived reserve capping.
    #[must_use]
    pub const fn observation_horizon(&self) -> usize {
        self.observation_horizon
    }

    /// Economy settings.
    #[must_use]
    pub const fn config(&self) -> EconomyConfig {
        self.config
    }

    /// Per-node energy state.
    #[must_use]
    pub fn nodes(&self) -> &[NodeEconomy] {
        &self.nodes
    }

    /// Mutable reference to per-node energy state.
    pub fn nodes_mut(&mut self) -> &mut [NodeEconomy] {
        &mut self.nodes
    }

    /// Returns a reference to the economy state of node `index`.
    #[must_use]
    pub fn node(&self, index: usize) -> Option<&NodeEconomy> {
        self.nodes.get(index)
    }

    /// Returns a mutable reference to the economy state of node `index`.
    pub fn node_mut(&mut self, index: usize) -> Option<&mut NodeEconomy> {
        self.nodes.get_mut(index)
    }

    /// Assigns allocated description debt to nodes after a structural sprout (§2.2).
    pub fn assign_sprout_debts(&mut self, debts: &[f64]) {
        for (i, &debt) in debts.iter().enumerate() {
            if let Some(node) = self.nodes.get_mut(i) {
                node.description_debt = debt;
                node.debt_paid = false;
            }
        }
    }

    /// Output port point-forecast scorers.
    #[must_use]
    pub fn scorers(&self) -> &[PointForecastScorer] {
        &self.scorers
    }

    /// Mutable reference to an output port point-forecast scorer.
    pub fn port_scorer_mut(&mut self, port: usize) -> &mut PointForecastScorer {
        &mut self.scorers[port]
    }

    /// Updates node emission recency weights against outputs emitted on this tick (M1a redesign D4).
    ///
    /// If an output is non-identity, its weight is set to 1.0; otherwise it is decayed by
    /// `trace_discount` ($\gamma$).
    pub fn record_activity(&mut self, outputs: &[u64]) -> Result<(), EconomyError> {
        if outputs.len() != self.nodes.len() {
            return Err(EconomyError::DimensionMismatch);
        }
        let gamma = self.config.trace_discount;
        for (node, &output) in self.nodes.iter_mut().zip(outputs) {
            let norm = self.width.normalize(output);
            if norm != 0 {
                node.activity.nonzero_weight = 1.0;
            } else {
                node.activity.nonzero_weight *= gamma;
            }
            if norm != 1 {
                node.activity.non_one_weight = 1.0;
            } else {
                node.activity.non_one_weight *= gamma;
            }
        }
        Ok(())
    }

    /// Monotonic emission activity history across all nodes.
    #[must_use]
    pub fn activity(&self) -> Vec<NodeActivity> {
        self.nodes.iter().map(|node| node.activity).collect()
    }

    /// Eligibility ancestry for a synchronous register.
    #[must_use]
    pub fn register_eligibility(&self) -> &[Vec<f64>] {
        &self.register_eligibility
    }

    /// Rebuilds node and register state after graph compaction or growth.
    ///
    /// Existing entries are copied through partial one-to-one maps; unmapped nodes receive the
    /// configured initial reserve and unmapped registers receive zero eligibility.
    pub fn remap_structure(
        &self,
        old_to_new_nodes: &[Option<usize>],
        new_node_count: usize,
        old_to_new_registers: &[Option<usize>],
        new_register_count: usize,
    ) -> Result<Self, EconomyError> {
        if old_to_new_nodes.len() != self.nodes.len()
            || old_to_new_registers.len() != self.register_eligibility.len()
        {
            return Err(EconomyError::DimensionMismatch);
        }
        let mut occupied_nodes = vec![false; new_node_count];
        for &mapped in old_to_new_nodes.iter().flatten() {
            let Some(occupied) = occupied_nodes.get_mut(mapped) else {
                return Err(EconomyError::InvalidStructureMapping);
            };
            if *occupied {
                return Err(EconomyError::InvalidStructureMapping);
            }
            *occupied = true;
        }
        let mut occupied_registers = vec![false; new_register_count];
        for &mapped in old_to_new_registers.iter().flatten() {
            let Some(occupied) = occupied_registers.get_mut(mapped) else {
                return Err(EconomyError::InvalidStructureMapping);
            };
            if *occupied {
                return Err(EconomyError::InvalidStructureMapping);
            }
            *occupied = true;
        }

        let output_widths = self.output_widths();
        let mut remapped = Self::new_with_port_widths(
            self.config,
            self.width,
            &output_widths,
            new_node_count,
            new_register_count,
            self.observation_horizon,
        )?;
        remapped.scorers.clone_from(&self.scorers);
        remapped.phase = self.phase;
        remapped.pause_juvenile_countdown = self.pause_juvenile_countdown;
        remapped.comparator_agreement_ticks = self.comparator_agreement_ticks;
        remapped.comparator_disagreement_ticks = self.comparator_disagreement_ticks;
        remapped.cumulative_comparator_flux = self.cumulative_comparator_flux;
        for (old, mapped) in old_to_new_nodes.iter().enumerate() {
            if let Some(new) = mapped {
                remapped.nodes[*new] = self.nodes[old];
            }
        }
        for (old_register, mapped_register) in old_to_new_registers.iter().enumerate() {
            let Some(new_register) = mapped_register else {
                continue;
            };
            for (old_node, mapped_node) in old_to_new_nodes.iter().enumerate() {
                if let Some(new_node) = mapped_node {
                    remapped.register_eligibility[*new_register][*new_node] =
                        self.register_eligibility[old_register][old_node];
                }
            }
        }
        for comp in &self.comparators {
            let Some(mapped_sub) = old_to_new_nodes.get(comp.sub_node.index()).copied() else {
                return Err(EconomyError::InvalidStructureMapping);
            };
            let Some(mapped_eqz) = old_to_new_nodes.get(comp.eqz_node.index()).copied() else {
                return Err(EconomyError::InvalidStructureMapping);
            };
            if let (Some(new_sub), Some(new_eqz)) = (mapped_sub, mapped_eqz) {
                let Ok(sub_u32) = u32::try_from(new_sub) else {
                    return Err(EconomyError::InvalidStructureMapping);
                };
                let Ok(eqz_u32) = u32::try_from(new_eqz) else {
                    return Err(EconomyError::InvalidStructureMapping);
                };
                let mut cloned = comp.clone();
                cloned.sub_node = NodeId(sub_u32);
                cloned.eqz_node = NodeId(eqz_u32);
                remapped.comparators.push(cloned);
            }
        }
        Ok(remapped)
    }

    /// Prequential reward on each output port, updating its null model after scoring the fact.
    ///
    /// In [`ExecutionPhase::Sleep`], returns zero reward per port without mutating wake null models.
    pub fn observe_predictions(
        &mut self,
        predictions: &[u64],
        facts: &[u64],
    ) -> Result<Vec<f64>, EconomyError> {
        if predictions.len() != self.scorers.len() || facts.len() != predictions.len() {
            return Err(EconomyError::DimensionMismatch);
        }
        if self.phase == ExecutionPhase::Sleep {
            return Ok(vec![0.0; predictions.len()]);
        }
        let mut rewards = Vec::with_capacity(predictions.len());
        for (i, (&prediction, &fact)) in predictions.iter().zip(facts).enumerate() {
            rewards.push(self.score_port_single(i, prediction, fact)?);
        }
        Ok(rewards)
    }

    /// Sets the ports with no reward, null-model update or comparator score until reset to `0`.
    pub(crate) fn set_masked_ports(&mut self, masked_ports: u64) {
        self.masked_ports = masked_ports;
    }

    /// Bitmask set by [`Self::set_masked_ports`].
    pub(crate) const fn masked_ports(&self) -> u64 {
        self.masked_ports
    }

    /// Whether `port` is masked on the pending tick.
    pub(crate) const fn is_port_masked(&self, port: usize) -> bool {
        port < 64 && (self.masked_ports >> port) & 1 == 1
    }

    /// Computes reward for a single output port against its observation.
    ///
    /// Returns `0.0` without mutating the port's wake null model in [`ExecutionPhase::Sleep`].
    pub fn score_port_single(
        &mut self,
        port: usize,
        prediction: u64,
        fact: u64,
    ) -> Result<f64, EconomyError> {
        if port >= self.scorers.len() {
            return Err(EconomyError::DimensionMismatch);
        }
        if self.phase == ExecutionPhase::Sleep || self.is_port_masked(port) {
            return Ok(0.0);
        }
        let scorer = &mut self.scorers[port];
        let port_width = scorer.width();
        Ok(score_with_reward_mode(
            scorer,
            self.config.reward_mode,
            port_width,
            prediction,
            fact,
        ))
    }

    /// Advances null-model statistics for an unconnected output port without scoring or requiring ancestry.
    ///
    /// No-op in [`ExecutionPhase::Sleep`] so wake null models remain frozen.
    pub fn observe_unconnected_port(
        &mut self,
        port: usize,
        raw_fact: u64,
    ) -> Result<(), EconomyError> {
        if port >= self.scorers.len() {
            return Err(EconomyError::DimensionMismatch);
        }
        if self.phase == ExecutionPhase::Sleep || self.is_port_masked(port) {
            return Ok(());
        }
        self.scorers[port]
            .null_model_mut()
            .observe_and_surprisal(raw_fact);
        Ok(())
    }

    /// Scores all registered comparators for one tick (Wake against ground truth `facts[target_port]`,
    /// Sleep against `primary` under each port's frozen wake null model with agreement weight $\iota$).
    pub fn observe_comparators(
        &mut self,
        primary_values: &[u64],
        alt_values: &[u64],
        eqz_values: &[u64],
        facts: Option<&[u64]>,
    ) -> Result<ComparatorObservation, EconomyError> {
        self.observe_comparators_with_suspension(
            primary_values,
            alt_values,
            eqz_values,
            facts,
            None,
        )
    }

    /// Scores all non-suspended registered comparators for one tick (`R4`, `I7`).
    ///
    /// Comparators marked `true` in `suspended` emit exact `0.0` reward, record `0` agreements
    /// and `0` disagreements, and leave their sleep scorers untouched.
    pub fn observe_comparators_with_suspension(
        &mut self,
        primary_values: &[u64],
        alt_values: &[u64],
        eqz_values: &[u64],
        facts: Option<&[u64]>,
        suspended: Option<&[bool]>,
    ) -> Result<ComparatorObservation, EconomyError> {
        let count = self.comparators.len();
        if primary_values.len() != count
            || alt_values.len() != count
            || eqz_values.len() != count
            || suspended.is_some_and(|s| s.len() != count)
        {
            return Err(EconomyError::DimensionMismatch);
        }
        if self.phase == ExecutionPhase::Wake {
            let Some(facts) = facts else {
                return Err(EconomyError::DimensionMismatch);
            };
            if facts.len() != self.scorers.len() {
                return Err(EconomyError::DimensionMismatch);
            }
        }

        let mut rewards = Vec::with_capacity(count);
        let mut agreements = 0u64;
        let mut disagreements = 0u64;
        let mode = self.config.reward_mode;

        for m in 0..count {
            let target = usize::from(self.comparators[m].target_port);
            if suspended.is_some_and(|s| s[m]) || self.is_port_masked(target) {
                rewards.push(0.0);
                continue;
            }
            let comp_width = self.comparators[m].scorer.width();
            let eqz_active = comp_width.normalize(eqz_values[m]) != 0;
            if eqz_active {
                agreements += 1;
            } else {
                disagreements += 1;
            }
            let reward = match self.phase {
                ExecutionPhase::Wake => {
                    let target_port = usize::from(self.comparators[m].target_port);
                    let fact = facts.expect("Wake phase checked non-empty facts")[target_port];
                    score_with_reward_mode(
                        &mut self.comparators[m].scorer,
                        mode,
                        comp_width,
                        alt_values[m],
                        fact,
                    )
                }
                ExecutionPhase::Sleep => {
                    let comp = &mut self.comparators[m];
                    let iota = comp.sleep_agreement_weight();
                    let sleep_scorer = comp.sleep_scorer.get_or_insert_with(|| {
                        let frozen = comp.scorer.null_model();
                        let mut fresh = PointForecastScorer::new(comp_width, frozen.kind());
                        *fresh.null_model_mut() = frozen.clone();
                        fresh
                    });
                    let frozen_null = sleep_scorer.null_model().clone();
                    let raw_r = score_with_reward_mode(
                        sleep_scorer,
                        mode,
                        comp_width,
                        alt_values[m],
                        primary_values[m],
                    );
                    *sleep_scorer.null_model_mut() = frozen_null;
                    if comp_width.normalize(alt_values[m])
                        == comp_width.normalize(primary_values[m])
                    {
                        raw_r * iota
                    } else {
                        raw_r
                    }
                }
            };
            rewards.push(reward);
        }

        Ok(ComparatorObservation {
            rewards,
            agreements,
            disagreements,
        })
    }

    /// Releases escrowed non-negative (`S-A` / `S-B`, `R5(b)` / `R5(c)`) comparator agreement
    /// payouts through the conserved reserve ceiling path without double-advancing `juvenile_ticks`
    /// or `smoothed_drain_rate` (`I4`).
    pub fn apply_escrowed_comparator_flux(
        &mut self,
        node_credits: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        if node_credits.len() != self.nodes.len() {
            return Err(EconomyError::DimensionMismatch);
        }
        if node_credits.iter().any(|v| !v.is_finite() || *v < 0.0)
            || !node_credits.iter().sum::<f64>().is_finite()
        {
            return Err(EconomyError::InvalidTickData);
        }

        let total_flux: f64 = node_credits.iter().sum();
        if total_flux == 0.0 {
            return Ok(EconomyTick {
                net_flux: 0.0,
                comparator_flux: 0.0,
                comparator_agreements: 0,
                comparator_disagreements: 0,
                maintenance: 0.0,
                node_credit: vec![0.0; self.nodes.len()],
                node_delta: vec![0.0; self.nodes.len()],
                starved_nodes: Vec::new(),
                clipped_nodes: 0,
                clipped_bits: 0.0,
                mismatch_floored_nodes: 0,
            });
        }

        let w_obs = self.observation_horizon as f64;
        let mut node_delta = Vec::with_capacity(self.nodes.len());
        let mut clipped_nodes = 0usize;
        let mut clipped_bits = 0.0f64;

        for (node, &credit) in self.nodes.iter_mut().zip(node_credits) {
            let previous_energy = node.energy;
            let unclipped = previous_energy + credit;
            if !unclipped.is_finite() {
                return Err(EconomyError::InvalidTickData);
            }
            let maybe_cap = if node.juvenile_ticks > 0 {
                None
            } else {
                match self.config.reserve_cap {
                    ReserveCap::Uncapped => None,
                    ReserveCap::Fixed(cap) => Some(cap),
                    ReserveCap::HorizonDerived => {
                        Some((w_obs * node.smoothed_drain_rate).max(self.config.initial_energy))
                    }
                }
            };
            let (next_energy, clipped) = match maybe_cap {
                Some(cap) if unclipped > cap => (cap, unclipped - cap),
                _ => (unclipped, 0.0),
            };
            if clipped > 0.0 {
                clipped_nodes += 1;
                clipped_bits += clipped;
            }
            node.energy = next_energy;
            node_delta.push(next_energy - previous_energy);
        }

        self.cumulative_comparator_flux += total_flux;

        Ok(EconomyTick {
            net_flux: total_flux,
            comparator_flux: total_flux,
            comparator_agreements: 0,
            comparator_disagreements: 0,
            maintenance: 0.0,
            node_credit: node_credits.to_vec(),
            node_delta,
            starved_nodes: Vec::new(),
            clipped_nodes,
            clipped_bits,
            mismatch_floored_nodes: 0,
        })
    }

    /// Applies conserved port rewards and per-node maintenance for one tick.
    ///
    /// Each ancestry vector is normalised independently per output port before payout.
    pub fn apply_tick(
        &mut self,
        port_rewards: &[f64],
        port_ancestry: &[Vec<f64>],
        maintenance_costs: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        self.apply_tick_core(
            port_rewards,
            port_ancestry,
            &[],
            &[],
            0,
            0,
            maintenance_costs,
        )
    }

    /// Applies conserved port + comparator rewards and per-node maintenance for one tick.
    #[expect(
        clippy::too_many_arguments,
        reason = "Preserves exact conservation across port and comparator flux alongside telemetry counts"
    )]
    pub fn apply_tick_with_comparators(
        &mut self,
        port_rewards: &[f64],
        port_ancestry: &[Vec<f64>],
        comparator_rewards: &[f64],
        comparator_ancestry: &[Vec<f64>],
        comparator_agreements: u64,
        comparator_disagreements: u64,
        maintenance_costs: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        self.apply_tick_core(
            port_rewards,
            port_ancestry,
            comparator_rewards,
            comparator_ancestry,
            comparator_agreements,
            comparator_disagreements,
            maintenance_costs,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Shared core guarantees bit-identical M2a path when comparators are empty"
    )]
    fn apply_tick_core(
        &mut self,
        port_rewards: &[f64],
        port_ancestry: &[Vec<f64>],
        comparator_rewards: &[f64],
        comparator_ancestry: &[Vec<f64>],
        comparator_agreements: u64,
        comparator_disagreements: u64,
        maintenance_costs: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        if port_rewards.len() != self.scorers.len()
            || port_ancestry.len() != port_rewards.len()
            || comparator_rewards.len() != self.comparators.len()
            || comparator_ancestry.len() != comparator_rewards.len()
            || maintenance_costs.len() != self.nodes.len()
        {
            return Err(EconomyError::DimensionMismatch);
        }
        if port_rewards.iter().any(|v| !v.is_finite())
            || comparator_rewards.iter().any(|v| !v.is_finite())
            || maintenance_costs.iter().any(|v| !v.is_finite() || *v < 0.0)
            || !port_rewards.iter().sum::<f64>().is_finite()
            || !comparator_rewards.iter().sum::<f64>().is_finite()
            || !maintenance_costs.iter().sum::<f64>().is_finite()
            || port_ancestry
                .iter()
                .chain(comparator_ancestry)
                .any(|ancestry| {
                    ancestry.len() != self.nodes.len()
                        || ancestry.iter().any(|v| !v.is_finite() || *v < 0.0)
                        || !ancestry.iter().sum::<f64>().is_finite()
                })
        {
            return Err(EconomyError::InvalidTickData);
        }

        let mut delta = vec![0.0; self.nodes.len()];
        for (port, (&reward, ancestry)) in port_rewards.iter().zip(port_ancestry).enumerate() {
            let total_ancestry: f64 = ancestry.iter().sum();
            if total_ancestry == 0.0 {
                if reward != 0.0 {
                    return Err(EconomyError::MissingAncestry { port });
                }
                continue;
            }
            for (index, (&share, node)) in ancestry.iter().zip(&self.nodes).enumerate() {
                let credit = reward * (share / total_ancestry);
                if credit >= 0.0 || node.juvenile_ticks == 0 {
                    delta[index] += credit;
                }
            }
        }
        let mut comparator_flux = 0.0;
        for (comp_idx, (&reward, ancestry)) in comparator_rewards
            .iter()
            .zip(comparator_ancestry)
            .enumerate()
        {
            comparator_flux += reward;
            let total_ancestry: f64 = ancestry.iter().sum();
            if total_ancestry == 0.0 {
                if reward != 0.0 {
                    return Err(EconomyError::MissingComparatorAncestry {
                        comparator: comp_idx,
                    });
                }
                continue;
            }
            for (index, (&share, node)) in ancestry.iter().zip(&self.nodes).enumerate() {
                let credit = reward * (share / total_ancestry);
                if credit >= 0.0 || node.juvenile_ticks == 0 {
                    delta[index] += credit;
                }
            }
        }
        let node_credit = delta.clone();

        let mut maintenance = 0.0;
        for (index, node) in self.nodes.iter().enumerate() {
            if node.juvenile_ticks == 0 {
                delta[index] -= maintenance_costs[index];
                maintenance += maintenance_costs[index];
            }
        }
        if delta.iter().any(|value| !value.is_finite()) || !maintenance.is_finite() {
            return Err(EconomyError::InvalidTickData);
        }

        let mut starved_nodes = Vec::new();
        let mut next_energies = Vec::with_capacity(self.nodes.len());
        let mut next_smoothed_drains = Vec::with_capacity(self.nodes.len());
        let mut clipped_nodes = 0usize;
        let mut clipped_bits = 0.0f64;
        let mut mismatch_floored_nodes = 0usize;
        for (index, node) in self.nodes.iter().enumerate() {
            let unclipped = node.energy + delta[index];
            if !unclipped.is_finite() {
                return Err(EconomyError::InvalidTickData);
            }
            let mut node_floored = false;
            let (next_energy, clipped, next_smoothed_drain) = if node.juvenile_ticks > 0 {
                (unclipped, 0.0, node.smoothed_drain_rate)
            } else {
                let (maybe_cap, next_smoothed_drain) = match self.config.reserve_cap {
                    ReserveCap::Uncapped => (None, node.smoothed_drain_rate),
                    ReserveCap::Fixed(cap) => (Some(cap), node.smoothed_drain_rate),
                    ReserveCap::HorizonDerived => {
                        let w_obs = self.observation_horizon as f64;
                        if self.pause_juvenile_countdown {
                            // I6 corollary (`DR #50`): sleep comparator losses never mutate wake reserve ceilings.
                            (
                                Some(
                                    (w_obs * node.smoothed_drain_rate)
                                        .max(self.config.initial_energy),
                                ),
                                node.smoothed_drain_rate,
                            )
                        } else {
                            let mut drain_rate = 0.0;
                            for (port, ancestry) in port_ancestry.iter().enumerate() {
                                let total_ancestry: f64 = ancestry.iter().sum();
                                if total_ancestry > 0.0 {
                                    let share = ancestry[index] / total_ancestry;
                                    if share > 0.0 && port < self.scorers.len() {
                                        let port_width = self.scorers[port].width();
                                        drain_rate += share
                                            * reserve_drain_loss(
                                                &self.scorers[port],
                                                port_width,
                                                &mut node_floored,
                                            );
                                    }
                                }
                            }
                            for (comp_idx, ancestry) in comparator_ancestry.iter().enumerate() {
                                let total_ancestry: f64 = ancestry.iter().sum();
                                if total_ancestry > 0.0 {
                                    let share = ancestry[index] / total_ancestry;
                                    if share > 0.0 && comp_idx < self.comparators.len() {
                                        let active_scorer =
                                            self.comparators[comp_idx].active_scorer();
                                        drain_rate += share
                                            * reserve_drain_loss(
                                                active_scorer,
                                                active_scorer.width(),
                                                &mut node_floored,
                                            );
                                    }
                                }
                            }
                            let effective_drain = drain_rate
                                .max(self.config.trace_discount * node.smoothed_drain_rate);
                            (
                                Some((w_obs * effective_drain).max(self.config.initial_energy)),
                                effective_drain,
                            )
                        }
                    }
                };
                if let Some(cap) = maybe_cap {
                    if unclipped > cap {
                        (cap, unclipped - cap, next_smoothed_drain)
                    } else {
                        (unclipped, 0.0, next_smoothed_drain)
                    }
                } else {
                    (unclipped, 0.0, next_smoothed_drain)
                }
            };
            if node_floored {
                mismatch_floored_nodes += 1;
            }
            if clipped > 0.0 {
                clipped_nodes += 1;
                clipped_bits += clipped;
            }
            next_energies.push(next_energy);
            next_smoothed_drains.push(next_smoothed_drain);
        }
        for (index, ((node, next_energy), next_smoothed_drain)) in self
            .nodes
            .iter_mut()
            .zip(next_energies)
            .zip(next_smoothed_drains)
            .enumerate()
        {
            let previous_energy = node.energy;
            node.energy = next_energy;
            node.smoothed_drain_rate = next_smoothed_drain;
            if node.juvenile_ticks > 0 {
                if !self.pause_juvenile_countdown {
                    node.juvenile_ticks -= 1;
                }
            } else if node.energy <= 0.0 {
                starved_nodes.push(index);
            }
            delta[index] = node.energy - previous_energy;
        }

        self.comparator_agreement_ticks = self
            .comparator_agreement_ticks
            .saturating_add(comparator_agreements);
        self.comparator_disagreement_ticks = self
            .comparator_disagreement_ticks
            .saturating_add(comparator_disagreements);
        self.cumulative_comparator_flux += comparator_flux;

        let net_flux = if comparator_rewards.is_empty() {
            port_rewards.iter().sum()
        } else {
            port_rewards.iter().sum::<f64>() + comparator_flux
        };

        Ok(EconomyTick {
            net_flux,
            comparator_flux,
            comparator_agreements,
            comparator_disagreements,
            maintenance,
            node_credit,
            node_delta: delta,
            starved_nodes,
            clipped_nodes,
            clipped_bits,
            mismatch_floored_nodes,
        })
    }

    /// Applies a sensitivity-assembled tick and latches its register ancestry traces.
    pub fn apply_causal_tick(
        &mut self,
        port_rewards: &[f64],
        ancestry: &CausalAncestry,
        maintenance_costs: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        if ancestry.next_register_eligibility.len() != self.register_eligibility.len()
            || ancestry.next_register_eligibility.iter().any(|trace| {
                trace.len() != self.nodes.len()
                    || trace.iter().any(|value| !value.is_finite() || *value < 0.0)
            })
        {
            return Err(EconomyError::DimensionMismatch);
        }
        let tick = self.apply_tick(port_rewards, &ancestry.port_shares, maintenance_costs)?;
        for (register, trace) in ancestry.next_register_eligibility.iter().enumerate() {
            self.register_eligibility[register].copy_from_slice(trace);
        }
        Ok(tick)
    }

    /// Applies a sensitivity-assembled tick with comparator shares and latches register eligibility.
    pub fn apply_causal_tick_with_comparators(
        &mut self,
        port_rewards: &[f64],
        comparator_rewards: &[f64],
        comparator_agreements: u64,
        comparator_disagreements: u64,
        ancestry: &ComparatorCausalAncestry,
        maintenance_costs: &[f64],
    ) -> Result<EconomyTick, EconomyError> {
        if ancestry.base.next_register_eligibility.len() != self.register_eligibility.len()
            || ancestry.base.next_register_eligibility.iter().any(|trace| {
                trace.len() != self.nodes.len()
                    || trace.iter().any(|value| !value.is_finite() || *value < 0.0)
            })
        {
            return Err(EconomyError::DimensionMismatch);
        }
        let tick = self.apply_tick_with_comparators(
            port_rewards,
            &ancestry.base.port_shares,
            comparator_rewards,
            &ancestry.comparator_shares,
            comparator_agreements,
            comparator_disagreements,
            maintenance_costs,
        )?;
        for (register, trace) in ancestry.base.next_register_eligibility.iter().enumerate() {
            self.register_eligibility[register].copy_from_slice(trace);
        }
        Ok(tick)
    }

    /// Stores ancestry for the next tick of a synchronous register.
    pub fn set_register_eligibility(
        &mut self,
        register: usize,
        ancestry: &[f64],
    ) -> Result<(), EconomyError> {
        if ancestry.len() != self.nodes.len()
            || ancestry
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err(EconomyError::InvalidTickData);
        }
        let Some(trace) = self.register_eligibility.get_mut(register) else {
            return Err(EconomyError::InvalidRegister { register });
        };
        trace.copy_from_slice(ancestry);
        Ok(())
    }
}

fn reserve_drain_loss(scorer: &PointForecastScorer, width: Width, node_floored: &mut bool) -> f64 {
    let q = scorer.q_hat();
    let p_null = 1.0 / (2.0f64.powi(i32::from(width.bits())));
    if q > p_null {
        let one_minus_q = 1.0 - q;
        let denom = if one_minus_q < RESERVE_MISMATCH_DENOM_FLOOR {
            *node_floored = true;
            RESERVE_MISMATCH_DENOM_FLOOR
        } else {
            one_minus_q
        };
        ((1.0 - p_null) / denom).log2().max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "economy_tests.rs"]
mod tests;
