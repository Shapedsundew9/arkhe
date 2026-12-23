//! Optional interventional state of a learner (absent when [`ActionMode::Disabled`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use rand_chacha::ChaCha8Rng;

use crate::metrics::circuit_code_bits_with_tax;
use crate::structural::economy::ComparatorSite;
use crate::structural::interventions::{
    Counterexample, CounterexampleBuffer, EvidenceLock, RefutationTest, ScoredTick, Verdict,
    cone_reads, span_of_reads,
};
use crate::substrate::{Circuit, NodeId, ScalarState, SignalSink, SignalSource, Width};

use super::gate::exclusion_signature;
use super::{PortGate, source_signature};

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
    /// Signature under which the exclusion gate stores this cone (DR #70.17).
    identity: String,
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
        reads_override(&self.reads, masks, u)
    }

    /// Last overridden tick read by a tick of the current test.
    fn last_override_read(&self, masks: &[u64]) -> usize {
        let ticks = self.test.ticks().iter().filter(|t| t.intervened);
        let reads = ticks.flat_map(|t| {
            self.reads.iter().filter_map(move |&read| {
                let u = t.tick as usize;
                reads_override(&[read], masks, u).then(|| u - read.1 as usize)
            })
        });
        reads.max().unwrap_or(0)
    }
}

/// Whether observed tick `u` reads an overridden sample through `reads` (`(channel, lag)`).
pub(crate) fn reads_override(reads: &[(u16, u32)], masks: &[u64], u: usize) -> bool {
    reads.iter().any(|&(channel, lag)| {
        channel < 64
            && u.checked_sub(lag as usize)
                .and_then(|t| masks.get(t))
                .is_some_and(|m| (m >> channel) & 1 == 1)
    })
}

/// One refutation waiting for its tail.
#[derive(Clone, Debug)]
struct PendingEntry {
    port: u16,
    signature: String,
    test_index: u32,
    ticks: Vec<ScoredTick>,
    /// `t`: the last overridden tick the refuting test read.
    last_override: usize,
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
    /// The subset of `lost` whose cone was only re-signed: a new cone has its identity
    /// (DR #70.17).
    pub(crate) lost_split: u64,
    /// Smallest `L(H)` of the tests that received an index.
    pub(crate) min_tested_bits: Option<f64>,
    /// Counterexamples of this port (DR #69.6).
    pub(crate) buffer: Arc<CounterexampleBuffer>,
}

impl PortLaw {
    pub(crate) fn new(width: Width, window: usize, buffer: CounterexampleBuffer) -> Self {
        Self {
            lock: EvidenceLock::new(width, window),
            hypotheses: Vec::new(),
            tests_started: 0,
            unbounded: BTreeSet::new(),
            lost: 0,
            lost_split: 0,
            min_tested_bits: None,
            buffer: Arc::new(buffer),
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
        let subs: Vec<NodeId> = comparators
            .iter()
            .filter(|c| c.target_port == port)
            .map(|c| c.sub_node)
            .collect();
        let mut previous = std::mem::take(&mut self.hypotheses);
        let mut created = BTreeSet::new();
        for (arm, roots) in port_cones(circuit, &subs, port) {
            let signature = roots_signature(circuit, &roots);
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
            let identity = exclusion_signature(circuit, &roots);
            created.insert(identity.clone());
            self.hypotheses.push(Hypothesis {
                arm,
                identity,
                signature,
                roots,
                reads,
                test,
                test_index: None,
                verdict: None,
                natural: None,
            });
        }
        for h in &previous {
            if h.test_index.is_some() && h.verdict.is_none() {
                self.lost += 1;
                self.lost_split += u64::from(created.contains(&h.identity));
            }
        }
    }
}

/// Each hypothesis cone of `port`: both arms of every comparator on it (`subs` are their `Sub`
/// nodes), or else its driver. A cone is the source and hops of the edges that root it.
pub(crate) fn port_cones(
    circuit: &Circuit,
    subs: &[NodeId],
    port: u16,
) -> Vec<(HypothesisArm, Vec<(SignalSource, u16)>)> {
    let mut cones: Vec<(HypothesisArm, Vec<(SignalSource, u16)>)> = Vec::new();
    for &sub in subs {
        for (input, arm) in [
            (0, HypothesisArm::Primary(sub)),
            (1, HypothesisArm::Alt(sub)),
        ] {
            let roots = circuit.edges().iter().filter_map(|e| match e.dst {
                SignalSink::NodeIn { node, port } if node == sub && port == input => {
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
    cones.retain(|(_, roots)| !roots.is_empty());
    cones
}

/// Signature of the cone rooted at `roots`.
pub(crate) fn roots_signature(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> String {
    let mut parts: Vec<String> = roots
        .iter()
        .map(|&(src, hops)| source_signature(circuit, src, hops))
        .collect();
    parts.sort();
    parts.join("|")
}

/// `L(H)`: code length of the circuit that holds only the cone and its boundary driver.
pub(crate) fn cone_code_bits(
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
    /// Every observed frame.
    frames: Vec<Vec<u64>>,
    /// Refutations whose tail is not complete yet (DR #70.16).
    pending: Vec<PendingEntry>,
    /// `counterexample_rejections`: candidates the exclusion gate refused.
    pub(crate) rejections: u64,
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
            frames: Vec::new(),
            pending: Vec::new(),
            rejections: 0,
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
        self.frames.push(observed.to_vec());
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
                    let bits = h.test.hypothesis_bits();
                    law.min_tested_bits = Some(law.min_tested_bits.map_or(bits, |m| m.min(bits)));
                }
                h.verdict = h.test.observe(ScoredTick {
                    tick,
                    intervened,
                    changes_prediction: intervened
                        && natural.is_some_and(|n| w.normalize(n) != w.normalize(predicted)),
                    matched: w.normalize(predicted) == w.normalize(observed[p]),
                });
                if h.verdict == Some(Verdict::Refuted) {
                    self.pending.push(PendingEntry {
                        port,
                        signature: h.identity.clone(),
                        test_index: h.test_index.unwrap_or(0),
                        ticks: h.test.ticks().to_vec(),
                        last_override: h.last_override_read(&self.masks),
                    });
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

    /// Stores every pending entry whose tail `t+1..=t+L+1` has been observed. Entries still
    /// pending at the episode end are dropped: nothing grows any more.
    pub(crate) fn store_complete_entries(&mut self) {
        let (frames, masks, ports) = (&self.frames, &self.masks, &mut self.ports);
        self.pending.retain(|entry| {
            let law = &mut ports[usize::from(entry.port)];
            let tail = law.buffer.tail_frames();
            let after = entry.last_override + 1;
            if frames.len() < after + tail {
                return true;
            }
            let first = entry.ticks.first().map_or(after, |t| t.tick as usize);
            let start = first.min(entry.last_override);
            let context = start.saturating_sub(law.buffer.context_frames());
            Arc::make_mut(&mut law.buffer).push(Counterexample {
                signature: entry.signature.clone(),
                test_index: entry.test_index,
                ticks: entry.ticks.clone(),
                context: frames[context..start].to_vec(),
                test_frames: frames[start..after].to_vec(),
                after_last_probe: frames[after..after + tail].to_vec(),
                masks: masks[context..after + tail].to_vec(),
            });
            false
        });
    }

    /// Whether an entry of `port` still waits for its tail.
    pub(crate) fn is_pending(&self, port: u16) -> bool {
        self.pending.iter().any(|e| e.port == port)
    }

    /// The exclusion gate of `port`: `None` while it has neither an entry nor a pending one.
    pub(crate) fn gate(&self, port: u16, split_code_tax: bool) -> Option<PortGate> {
        let law = self.ports.get(usize::from(port))?;
        let pending = self.is_pending(port);
        (pending || !law.buffer.entries().is_empty())
            .then(|| PortGate::new(port, pending, Arc::clone(&law.buffer), split_code_tax))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural::economy::EconomyConfig;
    use crate::structural::growth::GrowthConfig;
    use crate::substrate::{Primitive, WireDelayMode};

    /// Port 1 driven by channel 0 through `primitives`, in series.
    fn chain(primitives: &[Primitive]) -> Circuit {
        let width = Width::new(4).unwrap();
        let mut circuit = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
        let mut src = SignalSource::BoundaryIn(0);
        for &primitive in primitives {
            let node = circuit.add_node(primitive);
            circuit.connect(src, SignalSink::NodeIn { node, port: 0 });
            src = SignalSource::NodeOut { node, port: 0 };
        }
        circuit.connect(src, SignalSink::BoundaryOut(1));
        circuit
    }

    /// `(lost, lost_split)` after a test of `before` is under way and the circuit becomes `after`.
    fn lost_counts(before: &[Primitive], after: &[Primitive]) -> (u64, u64) {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let buffer = CounterexampleBuffer::new(width, 100, &econ, &GrowthConfig::default());
        let mut law = PortLaw::new(width, 16, buffer);
        law.sync(&chain(before), &[], 1, true);
        law.hypotheses[0].test_index = Some(1);
        law.sync(&chain(after), &[], 1, true);
        (law.lost, law.lost_split)
    }

    #[test]
    fn a_split_in_a_live_cone_under_test_is_counted_and_a_real_change_is_not() {
        let base = [Primitive::Eqz];
        assert_eq!(lost_counts(&base, &base), (0, 0));
        assert_eq!(
            lost_counts(&base, &[Primitive::Eqz, Primitive::Split]),
            (1, 1)
        );
        assert_eq!(
            lost_counts(&base, &[Primitive::Eqz, Primitive::Eqz]),
            (1, 0)
        );
    }
}
