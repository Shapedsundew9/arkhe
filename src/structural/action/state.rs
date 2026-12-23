//! Optional interventional state of a learner (absent when [`ActionMode::Disabled`]).

use std::collections::BTreeSet;

use rand_chacha::ChaCha8Rng;

use crate::metrics::circuit_code_bits_with_tax;
use crate::structural::economy::ComparatorSite;
use crate::structural::interventions::{
    EvidenceLock, RefutationTest, ScoredTick, Verdict, cone_reads, span_of_reads,
};
use crate::substrate::{Circuit, NodeId, ScalarState, SignalSink, SignalSource, Width};

use super::source_signature;

/// Who writes the action ports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionMode {
    /// Passive observation: the learner holds no interventional state.
    #[default]
    Disabled,
    /// Queries chosen to separate or falsify the learner's own hypotheses.
    EpistemicGuided,
    /// Uniformly random overrides (ablation).
    RandomExploratory,
}

/// Which part of a port a hypothesis is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HypothesisArm {
    /// The single cone driving the port.
    Cone,
    /// Primary arm of the comparator with this `Sub` node.
    Primary(NodeId),
    /// Alternative arm of the comparator with this `Sub` node.
    Alt(NodeId),
}

/// Test status of one hypothesis, for telemetry and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HypothesisStatus {
    /// Scored port.
    pub port: u16,
    /// Cone signature: the identity of the test epoch.
    pub signature: String,
    /// Index of the test on this port, once it has had a do-tick.
    pub test_index: Option<u32>,
    /// Passive and do-ticks seen since the epoch started.
    pub ticks: (usize, usize),
    /// Verdict, once reached.
    pub verdict: Option<Verdict>,
}

/// One refuting test (DR #69.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refutation {
    /// Scored port.
    pub port: u16,
    /// Signature of the refuted cone.
    pub signature: String,
    /// Index of the test on the port.
    pub test_index: u32,
    /// Observed-tick index of the refuting tick.
    pub tick: u64,
    /// Every tick of the test.
    pub ticks: Vec<ScoredTick>,
}

/// One hypothesis `H` under test on a port.
#[derive(Clone, Debug)]
pub(crate) struct Hypothesis {
    pub(crate) arm: HypothesisArm,
    pub(crate) signature: String,
    /// Source and hops of the edges that root the cone.
    roots: Vec<(SignalSource, u16)>,
    reads: Vec<(u16, u32)>,
    pub(crate) test: RefutationTest,
    pub(crate) test_index: Option<u32>,
    pub(crate) verdict: Option<Verdict>,
    /// `H`'s prediction at the predicted natural input, set by the planner for the next tick.
    pub(crate) natural: Option<u64>,
}

impl Hypothesis {
    /// Whether observed tick `u` reads an overridden sample through this cone.
    /// Lags at which the cone reads `channel`.
    pub(crate) fn lags_of(&self, channel: u16) -> impl Iterator<Item = u32> + '_ {
        let reads = self.reads.iter().filter(move |&&(c, _)| c == channel);
        reads.map(|&(_, lag)| lag)
    }

    /// Longest lag of any boundary read.
    pub(crate) fn reach(&self) -> u32 {
        self.reads.iter().map(|&(_, lag)| lag).max().unwrap_or(0)
    }

    fn reads_override(&self, masks: &[u64], u: usize) -> bool {
        self.reads.iter().any(|&(channel, lag)| {
            channel < 64
                && u.checked_sub(lag as usize)
                    .and_then(|t| masks.get(t))
                    .is_some_and(|m| (m >> channel) & 1 == 1)
        })
    }
}

/// Lock and tests of one scored port.
#[derive(Clone, Debug)]
pub(crate) struct PortLaw {
    pub(crate) lock: EvidenceLock,
    pub(crate) hypotheses: Vec<Hypothesis>,
    tests_started: u32,
    /// Cones already counted as untestable.
    unbounded: BTreeSet<String>,
    /// Indexed tests dropped before a verdict because the cone changed.
    pub(crate) lost: u64,
}

impl PortLaw {
    pub(crate) fn new(width: Width, window: usize) -> Self {
        Self {
            lock: EvidenceLock::new(width, window),
            hypotheses: Vec::new(),
            tests_started: 0,
            unbounded: BTreeSet::new(),
            lost: 0,
        }
    }

    /// `refutation_span_unbounded`.
    pub(crate) fn span_unbounded(&self) -> u64 {
        self.unbounded.len() as u64
    }

    /// Aligns the tests with the cones of `port`: a test survives while its cone signature does.
    pub(crate) fn sync(
        &mut self,
        circuit: &Circuit,
        comparators: &[ComparatorSite],
        port: u16,
        split_code_tax: bool,
    ) {
        let mut cones: Vec<(HypothesisArm, Vec<(SignalSource, u16)>)> = Vec::new();
        for comp in comparators.iter().filter(|c| c.target_port == port) {
            for (input, arm) in [
                (0, HypothesisArm::Primary(comp.sub_node)),
                (1, HypothesisArm::Alt(comp.sub_node)),
            ] {
                let roots = circuit.edges().iter().filter_map(|e| match e.dst {
                    SignalSink::NodeIn { node, port } if node == comp.sub_node && port == input => {
                        Some((e.src, e.hops))
                    }
                    _ => None,
                });
                cones.push((arm, roots.collect()));
            }
        }
        if cones.is_empty() {
            let roots = circuit
                .edges()
                .iter()
                .filter(|e| e.dst == SignalSink::BoundaryOut(port))
                .map(|e| (e.src, e.hops));
            cones.push((HypothesisArm::Cone, roots.collect()));
        }

        let mut previous = std::mem::take(&mut self.hypotheses);
        for (arm, roots) in cones {
            if roots.is_empty() {
                continue;
            }
            let mut parts: Vec<String> = roots
                .iter()
                .map(|&(src, hops)| source_signature(circuit, src, hops))
                .collect();
            parts.sort();
            let signature = parts.join("|");
            let Some(reads) = cone_reads(circuit, &roots) else {
                self.unbounded.insert(signature);
                continue;
            };
            if let Some(at) = previous.iter().position(|h| h.signature == signature) {
                let mut kept = previous.swap_remove(at);
                (kept.arm, kept.roots, kept.reads) = (arm, roots, reads);
                self.hypotheses.push(kept);
                continue;
            }
            let bits = cone_code_bits(circuit, port, &roots, split_code_tax);
            let test = RefutationTest::unindexed(bits, span_of_reads(port, &reads));
            self.hypotheses.push(Hypothesis {
                arm,
                signature,
                roots,
                reads,
                test,
                test_index: None,
                verdict: None,
                natural: None,
            });
        }
        self.lost += previous
            .iter()
            .filter(|h| h.test_index.is_some() && h.verdict.is_none())
            .count() as u64;
    }
}

/// `L(H)`: code length of the circuit that holds only the cone and its boundary driver.
fn cone_code_bits(
    circuit: &Circuit,
    port: u16,
    roots: &[(SignalSource, u16)],
    split_code_tax: bool,
) -> f64 {
    let mut members = BTreeSet::new();
    let mut stack: Vec<SignalSource> = roots.iter().map(|&(src, _)| src).collect();
    while let Some(src) = stack.pop() {
        if let SignalSource::NodeOut { node, .. } = src
            && members.insert(node)
        {
            stack.extend(circuit.edges().iter().filter_map(|e| match e.dst {
                SignalSink::NodeIn { node: n, .. } if n == node => Some(e.src),
                _ => None,
            }));
        }
    }
    let mut cone = if circuit.is_heterogeneous() {
        Circuit::new_heterogeneous(
            circuit.input_widths(),
            circuit.output_widths(),
            circuit.wire_delay(),
        )
    } else {
        Circuit::new(
            circuit.width(),
            circuit.num_inputs(),
            circuit.num_outputs(),
            circuit.wire_delay(),
        )
    };
    let ids: Vec<NodeId> = members.iter().copied().collect();
    for &node in &ids {
        cone.add_node_with_width(
            circuit.nodes()[node.index()],
            circuit.node_input_width(node),
        );
    }
    let renamed = |node: NodeId| ids.binary_search(&node).ok().map(|i| NodeId(i as u32));
    let source = |src: SignalSource| match src {
        SignalSource::BoundaryIn(c) => Some(SignalSource::BoundaryIn(c)),
        SignalSource::NodeOut { node, port } => {
            renamed(node).map(|node| SignalSource::NodeOut { node, port })
        }
    };
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node, port } = edge.dst
            && let (Some(node), Some(src)) = (renamed(node), source(edge.src))
        {
            cone.connect_hops(src, SignalSink::NodeIn { node, port }, edge.hops);
        }
    }
    for &(src, hops) in roots {
        if let Some(src) = source(src) {
            cone.connect_hops(src, SignalSink::BoundaryOut(port), hops);
        }
    }
    circuit_code_bits_with_tax(&cone, 0, split_code_tax)
}

/// What the observed tick will be scored against, captured before the learner updates.
pub(crate) struct PendingTick {
    /// Overridden channels on this tick.
    pub(crate) masked: u64,
    /// Per port, per hypothesis: `(prediction, do-tick)`.
    pub(crate) scored: Vec<Vec<(u64, bool)>>,
}

/// Natural-input copy of the circuit state that runs while a probe is in flight: its values are
/// each hypothesis's prediction had the overridden channel carried its own predicted value.
#[derive(Clone, Debug)]
pub(crate) struct Shadow {
    pub(crate) port: u16,
    pub(crate) channel: u16,
    pub(crate) natural: u64,
    pub(crate) state: ScalarState,
    pub(crate) epoch: u64,
    /// Observed-tick index of the probe.
    pub(crate) probe: u64,
    /// Last tick on which the probed sample is read.
    pub(crate) until: u64,
}

/// Interventional state of one learner.
#[derive(Clone, Debug)]
pub(crate) struct InterventionalState {
    pub(crate) mode: ActionMode,
    pub(crate) ports: Vec<PortLaw>,
    /// Overridden-channel mask of every observed tick.
    masks: Vec<u64>,
    /// Ports on whose current tick a tested cone reads an overridden sample.
    pub(crate) do_ports: u64,
    pub(crate) refutations: Vec<Refutation>,
    /// Channels wired to the action ports.
    pub(crate) actionable: Vec<u16>,
    pub(crate) rng: ChaCha8Rng,
    /// No new probe before this observed tick.
    pub(crate) next_probe: u64,
    /// Probes issued.
    pub(crate) actions_taken: u64,
    pub(crate) action_budget: Option<u64>,
    pub(crate) shadow: Option<Shadow>,
    /// `refutation_actuation_failed`: refuted structures no actuator could remove.
    pub(crate) actuation_failed: u64,
    /// `action_query_budget_exhausted`: probes withheld because the paired node-eval cap, less the
    /// reserve for the remaining wake ticks, could not pay for them.
    pub(crate) query_budget_exhausted: u64,
}

impl InterventionalState {
    pub(crate) fn new(
        mode: ActionMode,
        ports: Vec<PortLaw>,
        actionable: Vec<u16>,
        rng: ChaCha8Rng,
    ) -> Self {
        Self {
            mode,
            ports,
            masks: Vec::new(),
            do_ports: 0,
            refutations: Vec::new(),
            actionable,
            rng,
            next_probe: 0,
            actions_taken: 0,
            action_budget: None,
            shadow: None,
            actuation_failed: 0,
            query_budget_exhausted: 0,
        }
    }

    /// Observed ticks so far, which is the index of the next one.
    pub(crate) fn ticks(&self) -> u64 {
        self.masks.len() as u64
    }

    /// Syncs the tests with the circuit and records what this tick's hypotheses predicted.
    /// `value` reads the pre-update prediction of one arm.
    pub(crate) fn begin_tick(
        &mut self,
        circuit: &Circuit,
        comparators: &[ComparatorSite],
        split_code_tax: bool,
        masked: u64,
        value: impl Fn(u16, HypothesisArm) -> u64,
    ) -> PendingTick {
        let u = self.masks.len();
        self.masks.push(masked);
        self.do_ports = 0;
        let mut scored = Vec::with_capacity(self.ports.len());
        for (p, law) in self.ports.iter_mut().enumerate() {
            let port = p as u16;
            law.sync(circuit, comparators, port, split_code_tax);
            let row = law.hypotheses.iter().map(|h| {
                let intervened = h.reads_override(&self.masks, u);
                if intervened && p < 64 {
                    self.do_ports |= 1 << p;
                }
                (value(port, h.arm), intervened)
            });
            scored.push(row.collect());
        }
        PendingTick { masked, scored }
    }

    /// Scores the observed frame. A masked port's tick is neither a match nor an error.
    pub(crate) fn finish_tick(
        &mut self,
        pending: &PendingTick,
        observed: &[u64],
        width: impl Fn(u16) -> Width,
    ) {
        let tick = self.masks.len() as u64 - 1;
        for (p, (law, row)) in self.ports.iter_mut().zip(&pending.scored).enumerate() {
            if p < 64 && (pending.masked >> p) & 1 == 1 {
                continue;
            }
            let port = p as u16;
            let w = width(port);
            for (h, &(predicted, intervened)) in law.hypotheses.iter_mut().zip(row) {
                let natural = h.natural.take();
                if h.verdict.is_some() {
                    continue;
                }
                if intervened && h.test_index.is_none() {
                    law.tests_started += 1;
                    h.test_index = Some(law.tests_started);
                    h.test.set_index(law.tests_started);
                }
                h.verdict = h.test.observe(ScoredTick {
                    tick,
                    intervened,
                    changes_prediction: intervened
                        && natural.is_some_and(|n| w.normalize(n) != w.normalize(predicted)),
                    matched: w.normalize(predicted) == w.normalize(observed[p]),
                });
                if h.verdict == Some(Verdict::Refuted) {
                    self.refutations.push(Refutation {
                        port,
                        signature: h.signature.clone(),
                        test_index: h.test_index.unwrap_or(0),
                        tick,
                        ticks: h.test.ticks().to_vec(),
                    });
                }
            }
        }
    }

    pub(crate) fn status(&self) -> Vec<HypothesisStatus> {
        let per_port = self.ports.iter().enumerate();
        per_port
            .flat_map(|(p, law)| {
                law.hypotheses.iter().map(move |h| {
                    let done = h.test.ticks().iter().filter(|t| t.intervened).count();
                    HypothesisStatus {
                        port: p as u16,
                        signature: h.signature.clone(),
                        test_index: h.test_index,
                        ticks: (h.test.ticks().len() - done, done),
                        verdict: h.verdict,
                    }
                })
            })
            .collect()
    }
}
