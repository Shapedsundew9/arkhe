//! Optional interventional state of a learner (absent when [`ActionMode::Disabled`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rand_chacha::ChaCha8Rng;

use crate::metrics::circuit_code_bits_with_tax;
use crate::structural::economy::ComparatorSite;
use crate::structural::interventions::{
    Counterexample, CounterexampleBuffer, EvidenceLock, RefutationTest, RemovalSiteCounts,
    ScoredTick, Verdict, cone_reads, span_of_reads,
};
use crate::substrate::{Circuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width};

use super::gate::{exclusion_identity_and_bits, replay_reserve_sums};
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
    /// Raw signature of the cone as it stands. A `Split` edit changes it and keeps the test.
    pub signature: String,
    /// Index of the test on this port, once it has had a do-tick.
    pub test_index: Option<u32>,
    /// Passive and do-ticks seen since the test of `H` began.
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
    /// The refuted cone as it stood on the refuting tick (DR #71.1, telemetry).
    pub cone: Circuit,
    /// Registers of `cone` after that tick's prediction.
    pub cone_registers: Vec<u64>,
}

/// One hypothesis `H` under test on a port.
#[derive(Clone, Debug)]
pub(crate) struct Hypothesis {
    pub(crate) arm: HypothesisArm,
    /// Raw signature of the cone, the one the actuator matches.
    pub(crate) signature: String,
    /// What `H` is: the signature with every `Split` bypassed, under which the exclusion gate also
    /// stores the cone (DR #70.17, #70.20).
    identity: String,
    /// The cone as a circuit of its own, kept for the entry of a refutation.
    law: Circuit,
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
    law: Circuit,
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
    /// Indexed tests dropped before a verdict because the law left the port.
    pub(crate) lost: u64,
    /// Guard: the subset of `lost` for which a new test has the same identity. The matching in
    /// [`PortLaw::sync`] makes this 0 by construction (DR #70.20).
    pub(crate) lost_split: u64,
    /// Tests of this port that ended in a verdict: `[refuted, corroborated]` (DR #71.1).
    pub(crate) judged: [u64; 2],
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
            judged: [0; 2],
            min_tested_bits: None,
            buffer: Arc::new(buffer),
        }
    }

    /// Tests that received an index.
    pub(crate) const fn tests_started(&self) -> u32 {
        self.tests_started
    }

    /// `refutation_span_unbounded`.
    pub(crate) fn span_unbounded(&self) -> u64 {
        self.unbounded.len() as u64
    }

    /// Aligns the tests with the cones of `port`. A test survives, with its counts, index, threshold
    /// and verdict, while its law stays on the port: `H` ignores `Split` (DR #70.20). Cones and tests
    /// match one to one, first by raw signature and then, among the rest, by identity.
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
        let mut previous: Vec<Option<Hypothesis>> = std::mem::take(&mut self.hypotheses)
            .into_iter()
            .map(Some)
            .collect();
        let mut cones = Vec::new();
        for (arm, roots) in port_cones(circuit, &subs, port) {
            let signature = roots_signature(circuit, &roots);
            let Some(reads) = cone_reads(circuit, &roots) else {
                self.unbounded.insert(signature);
                continue;
            };
            cones.push((arm, roots, signature, reads));
        }
        // Every raw match comes first: by identity a cone could take the test of a later cone.
        let mut matched: Vec<Option<Hypothesis>> = cones
            .iter()
            .map(|(arm, _, signature, _)| {
                take_test(&mut previous, *arm, |h| h.signature == *signature)
            })
            .collect();
        let mut created = BTreeSet::new();
        for ((arm, roots, signature, reads), kept) in cones.into_iter().zip(&mut matched) {
            let mut h = match kept.take() {
                Some(h) => h,
                None => {
                    let (identity, bits) =
                        exclusion_identity_and_bits(circuit, port, &roots, split_code_tax);
                    take_test(&mut previous, arm, |h| h.identity == identity).unwrap_or_else(|| {
                        created.insert(identity.clone());
                        Hypothesis {
                            arm,
                            signature: String::new(),
                            identity,
                            law: cone_circuit(circuit, port, &roots),
                            roots: Vec::new(),
                            reads: Vec::new(),
                            test: RefutationTest::unindexed(bits, span_of_reads(port, &reads)),
                            test_index: None,
                            verdict: None,
                            natural: None,
                        }
                    })
                }
            };
            (h.arm, h.signature, h.roots, h.reads) = (arm, signature, roots, reads);
            self.hypotheses.push(h);
        }
        for h in previous.iter().flatten() {
            if h.test_index.is_some() && h.verdict.is_none() {
                self.lost += 1;
                self.lost_split += u64::from(created.contains(&h.identity));
            }
        }
    }
}

/// Takes a test that `fits`: one of the same `arm` first, else the first in order. Counts and
/// verdicts never choose.
fn take_test(
    tests: &mut [Option<Hypothesis>],
    arm: HypothesisArm,
    fits: impl Fn(&Hypothesis) -> bool,
) -> Option<Hypothesis> {
    let fitting = |same_arm: bool| {
        tests.iter().position(|t| {
            t.as_ref()
                .is_some_and(|h| fits(h) && (!same_arm || h.arm == arm))
        })
    };
    let at = fitting(true).or_else(|| fitting(false))?;
    tests[at].take()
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
    circuit_code_bits_with_tax(&cone_circuit(circuit, port, roots), 0, split_code_tax)
}

/// Nodes of the cone rooted at `roots`.
fn cone_members(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> BTreeSet<NodeId> {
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
    members
}

/// Registers of the cone rooted at `roots`, taken from the registers of `circuit`. Under
/// `Combinational` wires only `Delay` nodes hold one, in node order.
fn cone_registers(circuit: &Circuit, registers: &[u64], roots: &[(SignalSource, u16)]) -> Vec<u64> {
    let members = cone_members(circuit, roots);
    let delays = circuit
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p, Primitive::Delay { .. }))
        .map(|(i, _)| NodeId(i as u32));
    delays
        .zip(registers)
        .filter(|(node, _)| members.contains(node))
        .map(|(_, &value)| value)
        .collect()
}

/// The circuit that holds only the cone rooted at `roots` and its boundary driver on `port`.
pub(crate) fn cone_circuit(circuit: &Circuit, port: u16, roots: &[(SignalSource, u16)]) -> Circuit {
    let members = cone_members(circuit, roots);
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
    cone
}

/// What the observed tick will be scored against, captured before the learner updates.
pub(crate) struct PendingTick {
    /// Overridden channels on this tick.
    pub(crate) masked: u64,
    /// Per port, per hypothesis: `(prediction, do-tick)`.
    pub(crate) scored: Vec<Vec<(u64, bool)>>,
    /// The circuit the hypotheses were synced with, and its registers (telemetry only).
    circuit: Circuit,
    pub(crate) registers: Vec<u64>,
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
    /// Removal edits under the exclusion rule, per site.
    pub(crate) removals: BTreeMap<&'static str, RemovalSiteCounts>,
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
    /// Port tested by the probe of the latest `plan_action`, if it issued one. Telemetry only.
    pub(crate) last_probe_port: Option<u16>,
    /// `refutation_actuation_failed`: refuted structures no actuator could remove.
    pub(crate) actuation_failed: u64,
    /// `action_query_budget_exhausted`: probes withheld because the paired node-eval cap, less the
    /// reserve for the remaining wake ticks, could not pay for them.
    pub(crate) query_budget_exhausted: u64,
    /// Queries issued per symbol (`C4`, DR #70.12); empty until the first query.
    pub(crate) query_counts: Vec<u64>,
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
            last_probe_port: None,
            actuation_failed: 0,
            removals: BTreeMap::new(),
            query_budget_exhausted: 0,
            query_counts: Vec::new(),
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
        PendingTick {
            masked,
            scored,
            circuit: circuit.clone(),
            registers: Vec::new(),
        }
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
                match h.verdict {
                    Some(Verdict::Refuted) => law.judged[0] += 1,
                    Some(Verdict::Corroborated) => law.judged[1] += 1,
                    None => {}
                }
                if h.verdict == Some(Verdict::Refuted) {
                    self.pending.push(PendingEntry {
                        port,
                        signature: h.identity.clone(),
                        law: h.law.clone(),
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
                        cone: cone_circuit(&pending.circuit, port, &h.roots),
                        cone_registers: cone_registers(
                            &pending.circuit,
                            &pending.registers,
                            &h.roots,
                        ),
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
                law: entry.law.clone(),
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

    /// Holds an entry of `port` pending (its tail never completes), or drops every pending one.
    #[cfg(test)]
    pub(crate) fn set_pending_for_test(&mut self, port: Option<u16>, law: &Circuit) {
        self.pending.clear();
        self.pending.extend(port.map(|port| PendingEntry {
            port,
            signature: String::new(),
            law: law.clone(),
            test_index: 1,
            ticks: Vec::new(),
            last_override: 1 << 40,
        }));
    }

    /// Whether an entry of `port` still waits for its tail.
    pub(crate) fn is_pending(&self, port: u16) -> bool {
        self.pending.iter().any(|e| e.port == port)
    }

    /// [`replay_reserve_sums`] over every port, `comparators` naming each comparator's port.
    pub(crate) fn replay_reserve(&self, comparators: &[ComparatorSite]) -> (u64, u64) {
        self.ports.iter().enumerate().fold((0, 0), |acc, (p, law)| {
            let m = comparators
                .iter()
                .filter(|c| usize::from(c.target_port) == p)
                .count();
            let (frames, law_frames) = replay_reserve_sums(&law.buffer, m);
            (
                acc.0.saturating_add(frames),
                acc.1.saturating_add(law_frames),
            )
        })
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
    use crate::env::interactive::ActionFrame;
    use crate::env::interactive_tasks::M6TaskKind;
    use crate::harness::action_runner::{EpisodeState, RunUntil};
    use crate::harness::action_tasks::{ActionTaskSpec, M6Regime};
    use crate::structural::action::arm_value;
    use crate::structural::action::gate::exclusion_signature;
    use crate::structural::economy::EconomyConfig;
    use crate::structural::growth::GrowthConfig;
    use crate::structural::sleep::SleepSchedule;
    use crate::structural::{EditableCircuit, interventions::refutation_threshold_bits};
    use crate::substrate::WireDelayMode;
    use rand_core::SeedableRng;

    /// DR #71.4: `L_min = 4 + log2(inputs * outputs)`, a one-wire law.
    #[test]
    fn the_cheapest_testable_law_costs_four_bits_plus_the_port_pair() {
        let width = Width::new(2).unwrap();
        for (inputs, outputs, bits) in [(2, 2, 6.0), (3, 3, 7.17), (2, 1, 5.0)] {
            let circuit = Circuit::new(width, inputs, outputs, WireDelayMode::Combinational);
            let roots = [(SignalSource::BoundaryIn(1), 0)];
            let found = cone_code_bits(&circuit, 0, &roots, true);
            assert!((found - bits).abs() < 5e-3, "{inputs}x{outputs}: {found}");
        }
    }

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
    fn a_split_in_a_live_cone_under_test_keeps_it_and_a_real_change_is_counted() {
        let base = [Primitive::Eqz];
        assert_eq!(lost_counts(&base, &base), (0, 0));
        assert_eq!(
            lost_counts(&base, &[Primitive::Eqz, Primitive::Split]),
            (0, 0)
        );
        assert_eq!(
            lost_counts(&base, &[Primitive::Eqz, Primitive::Eqz]),
            (1, 0)
        );
    }

    fn port_law() -> PortLaw {
        let width = Width::new(4).unwrap();
        let econ = EconomyConfig::default();
        let buffer = CounterexampleBuffer::new(width, 100, &econ, &GrowthConfig::default());
        PortLaw::new(width, 16, buffer)
    }

    /// One port-1 test fed through `begin_tick` and `finish_tick`: channel 0 is overridden on
    /// every other sample when `probe`, and the law always predicts the observation.
    fn run(state: &mut InterventionalState, circuit: &Circuit, ticks: u32, probe: bool) {
        let width = Width::new(4).unwrap();
        for _ in 0..ticks {
            let masked = u64::from(probe && state.ticks().is_multiple_of(2));
            let pending = state.begin_tick(circuit, &[], true, masked, |_, _| 0);
            if let Some(h) = state.ports[1].hypotheses.first_mut() {
                h.natural = Some(1);
            }
            state.finish_tick(&pending, &[0, 0], |_| width);
        }
    }

    /// DR #71.4: `j` never restarts within a unit.
    #[test]
    fn a_second_refutation_on_a_port_takes_the_next_index() {
        let mut state = live_state();
        for circuit in [chain(&[]), chain(&[Primitive::Eqz])] {
            let before = state.refutations.len();
            while state.refutations.len() == before {
                let u = state.ticks();
                let masked = u64::from(u >= 64 && u.is_multiple_of(2));
                let pending = state.begin_tick(&circuit, &[], true, masked, |_, _| 0);
                // The law predicts 0 and misses on the ticks after an override.
                let miss = u64::from(u > 64 && u % 2 == 1);
                state.finish_tick(&pending, &[0, miss], |_| Width::new(4).unwrap());
                assert!(state.ticks() < 400, "no refutation");
            }
        }
        let refutations = state.refutations.iter();
        let indices: Vec<_> = refutations.map(|r| (r.port, r.test_index)).collect();
        assert_eq!(indices, [(1, 1), (1, 2)]);
    }

    fn live_state() -> InterventionalState {
        InterventionalState::new(
            ActionMode::EpistemicGuided,
            vec![port_law(), port_law()],
            Vec::new(),
            ChaCha8Rng::seed_from_u64(0),
        )
    }

    /// Everything the test of `H` holds.
    fn test_of(
        state: &InterventionalState,
    ) -> (Option<u32>, Option<Verdict>, Vec<ScoredTick>, f64) {
        let h = &state.ports[1].hypotheses[0];
        let bits = h.test.hypothesis_bits();
        (h.test_index, h.verdict, h.test.ticks().to_vec(), bits)
    }

    fn threshold(state: &InterventionalState) -> Option<f64> {
        let h = &state.ports[1].hypotheses[0];
        h.test_index
            .map(|j| refutation_threshold_bits(h.test.hypothesis_bits(), j))
    }

    fn assert_re_signed(state: &InterventionalState, after: &Circuit) {
        let h = &state.ports[1].hypotheses[0];
        let cones = port_cones(after, &[], 1);
        assert_eq!(h.roots, cones[0].1);
        assert_eq!(h.signature, roots_signature(after, &cones[0].1));
        assert_eq!(h.reads, cone_reads(after, &cones[0].1).unwrap());
    }

    const BARE: [Primitive; 1] = [Primitive::Eqz];
    const FANNED: [Primitive; 2] = [Primitive::Eqz, Primitive::Split];

    #[test]
    fn a_split_added_or_removed_keeps_the_test() {
        // `(ticks, probe)`: before the first do-tick, under way, and after corroboration.
        let stages = [
            &[(20, false)][..],
            &[(64, false), (2, true)],
            &[(64, false), (80, true)],
        ];
        for (stage, (from, to)) in stages.iter().flat_map(|s| {
            [(&BARE[..], &FANNED[..]), (&FANNED[..], &BARE[..])].map(|edit| (s, edit))
        }) {
            let (before, after) = (chain(from), chain(to));
            let mut state = live_state();
            for &(ticks, probe) in *stage {
                run(&mut state, &before, ticks, probe);
            }
            let (kept, law) = (test_of(&state), threshold(&state));
            let old = state.ports[1].hypotheses[0].signature.clone();
            state.ports[1].sync(&after, &[], 1, true);
            assert_eq!(test_of(&state), kept);
            assert_eq!(threshold(&state), law);
            assert_ne!(state.ports[1].hypotheses[0].signature, old);
            assert_re_signed(&state, &after);
            assert_eq!((state.ports[1].lost, state.ports[1].lost_split), (0, 0));
            match stage.last() {
                Some(&(_, false)) => assert!(kept.0.is_none() && !kept.2.is_empty()),
                Some(&(2, true)) => assert!(kept.0 == Some(1) && kept.1.is_none()),
                _ => assert_eq!(kept.1, Some(Verdict::Corroborated)),
            }
        }
    }

    #[test]
    fn a_real_change_restarts_the_test() {
        let mut state = live_state();
        run(&mut state, &chain(&BARE), 64, false);
        run(&mut state, &chain(&BARE), 2, true);
        assert_eq!(state.ports[1].hypotheses[0].test_index, Some(1));
        let other = chain(&[Primitive::Eqz, Primitive::Eqz]);
        state.ports[1].sync(&other, &[], 1, true);
        let (index, verdict, ticks, _) = test_of(&state);
        assert_eq!((index, verdict, ticks.len()), (None, None, 0));
        run(&mut state, &other, 2, true);
        assert_eq!(state.ports[1].hypotheses[0].test_index, Some(2));
    }

    #[test]
    fn a_cone_first_tested_with_a_split_is_priced_without_it() {
        let bits = |primitives: &[Primitive]| {
            let mut law = port_law();
            law.sync(&chain(primitives), &[], 1, true);
            law.hypotheses[0].test.hypothesis_bits()
        };
        assert_eq!(bits(&FANNED), bits(&BARE));
    }

    /// Comparator on port 1 whose arms are `Eqz(in0)`, each behind `splits` `Split` nodes.
    fn arms(splits: [usize; 2]) -> EditableCircuit {
        let width = Width::new(4).unwrap();
        let mut circuit = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
        // A boundary source fans out through a `Split` too, which the identity also bypasses.
        let shared = circuit.add_node(Primitive::Split);
        let sink = SignalSink::NodeIn {
            node: shared,
            port: 0,
        };
        circuit.connect(SignalSource::BoundaryIn(0), sink);
        let arm = [0, 1].map(|port| {
            let count = splits[usize::from(port)];
            let mut src = SignalSource::NodeOut { node: shared, port };
            for primitive in [Primitive::Eqz]
                .into_iter()
                .chain(std::iter::repeat_n(Primitive::Split, count))
            {
                let node = circuit.add_node(primitive);
                circuit.connect(src, SignalSink::NodeIn { node, port: 0 });
                src = SignalSource::NodeOut { node, port: 0 };
            }
            src
        });
        let sub = circuit.add_node(Primitive::Sub);
        for (port, src) in (0u8..).zip(arm) {
            circuit.connect(src, SignalSink::NodeIn { node: sub, port });
        }
        let eqz = circuit.add_node(Primitive::Eqz);
        let diff = SignalSource::NodeOut { node: sub, port: 0 };
        circuit.connect(diff, SignalSink::NodeIn { node: eqz, port: 0 });
        let mut editable = EditableCircuit::new(circuit, EconomyConfig::default()).unwrap();
        editable.register_comparator(sub, eqz, 1, 1, 1).unwrap();
        editable
    }

    #[test]
    fn two_arms_of_one_identity_each_keep_their_own_test() {
        let sync = |law: &mut PortLaw, splits| {
            let editable = arms(splits);
            let comparators = editable.economy().comparators();
            law.sync(editable.circuit(), comparators, 1, true);
        };
        // One arm is re-signed, the other keeps its raw signature: primary first, then alt.
        for after in [[2, 1], [0, 2]] {
            let mut law = port_law();
            sync(&mut law, [0, 1]);
            assert_eq!(law.hypotheses[0].identity, law.hypotheses[1].identity);
            assert_ne!(law.hypotheses[0].signature, law.hypotheses[1].signature);
            for (j, h) in (1..).zip(&mut law.hypotheses) {
                h.test_index = Some(j);
            }
            sync(&mut law, after);
            let indices: Vec<_> = law.hypotheses.iter().map(|h| h.test_index).collect();
            assert_eq!(indices, [Some(1), Some(2)], "{after:?}");
            assert_eq!(law.lost, 0);
        }
    }

    /// Splits feeding the cone rooted at `roots`, and whether it holds a `Delay`.
    fn splits_and_delay(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> (usize, bool) {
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
        let count = |wanted: fn(&Primitive) -> bool| {
            members
                .iter()
                .filter(|n| wanted(&circuit.nodes()[n.index()]))
                .count()
        };
        (
            count(|p| *p == Primitive::Split),
            count(|p| matches!(p, Primitive::Delay { .. })) > 0,
        )
    }

    /// Every cone of `port` of a live learner: identity, raw signature, arm and roots.
    type Cone = (String, String, HypothesisArm, Vec<(SignalSource, u16)>);

    fn live_cones(editable: &EditableCircuit, port: u16) -> Vec<Cone> {
        let circuit = editable.circuit();
        let comparators = editable.economy().comparators().iter();
        let subs: Vec<NodeId> = comparators
            .filter(|c| c.target_port == port)
            .map(|c| c.sub_node)
            .collect();
        port_cones(circuit, &subs, port)
            .into_iter()
            .map(|(arm, roots)| {
                let identity = exclusion_signature(circuit, &roots);
                (identity, roots_signature(circuit, &roots), arm, roots)
            })
            .collect()
    }

    /// The arm's prediction after one step on `frame`.
    fn step_arm(
        editable: &EditableCircuit,
        state: &mut ScalarState,
        port: u16,
        arm: HypothesisArm,
        frame: &[u64],
    ) -> u64 {
        let compiled = editable.compiled();
        let mut outputs = vec![0u64; usize::from(compiled.num_outputs())];
        state.step(compiled, frame, &mut outputs).unwrap();
        arm_value(compiled, state, &outputs, port, arm)
    }

    /// DR #70.20: a test continues across a `Split` edit, so its predictions must be those of the
    /// unedited circuit, tick by tick. The edits are the learner's own.
    #[test]
    fn predictions_through_a_delay_continue_across_split_edits() {
        // Cones compared after an added `Split` and after a removed one.
        let (mut added, mut removed) = (0u32, 0u32);
        let kinds = [
            M6TaskKind::SpuriousFork,
            M6TaskKind::SpuriousComparatorPair,
            M6TaskKind::TrueCausalChain,
        ];
        let units = kinds.into_iter().flat_map(|kind| {
            [1, 2].into_iter().flat_map(move |bits| {
                [M6Regime::Clean, M6Regime::NoisyLow].map(|regime| (kind, bits, regime))
            })
        });
        for (kind, bits, regime) in units {
            let width = Width::new(bits).unwrap();
            let spec = ActionTaskSpec {
                kind,
                width,
                regime,
            };
            // No sleep: between two wake ticks the registers only step once and follow the edit.
            let mut episode = EpisodeState::new(spec, 0, SleepSchedule::None, 2_000, None).unwrap();
            episode.set_action_mode(ActionMode::EpistemicGuided);
            episode.enable_trace();
            let channels = usize::from(episode.learner.editable().circuit().num_inputs());
            let ports = episode.learner.editable().circuit().num_outputs();
            let mut before = episode.learner.editable().clone();
            for tick in 1usize.. {
                episode.run(RunUntil::Tick(tick as u64), |_| ActionFrame::Passive);
                let after = episode.learner.editable();
                if before.circuit() != after.circuit() {
                    // The input of this tick is the frame observed on the one before.
                    let observed = &episode.trace().unwrap().observations;
                    let input = tick
                        .checked_sub(2)
                        .map_or_else(|| vec![0; channels], |i| observed[i].clone());
                    let mut unedited = before.state().clone();
                    let mut outputs = vec![0u64; usize::from(before.compiled().num_outputs())];
                    unedited
                        .step(before.compiled(), &input, &mut outputs)
                        .unwrap();
                    for port in 0..ports {
                        let old = live_cones(&before, port);
                        for (identity, raw, arm, roots) in live_cones(after, port) {
                            if old.iter().any(|(_, r, ..)| *r == raw) {
                                continue;
                            }
                            let Some((_, was_raw, was_arm, was_roots)) =
                                old.iter().find(|(i, ..)| *i == identity)
                            else {
                                continue;
                            };
                            let (splits, delay) = splits_and_delay(after.circuit(), &roots);
                            let (had, _) = splits_and_delay(before.circuit(), was_roots);
                            if !delay {
                                continue;
                            }
                            let reads = cone_reads(after.circuit(), &roots).unwrap();
                            let lag = reads.iter().map(|&(_, lag)| lag).max().unwrap_or(0);
                            let (mut a, mut b) = (unedited.clone(), after.state().clone());
                            for i in 0..u64::from(lag) + 4 {
                                let frame: Vec<u64> = (0..channels as u64)
                                    .map(|c| (i * 5 + c * 3 + (i >> c)) & width.mask())
                                    .collect();
                                assert_eq!(
                                    step_arm(&before, &mut a, port, *was_arm, &frame),
                                    step_arm(after, &mut b, port, arm, &frame),
                                    "{spec:?} tick {tick} port {port}: {was_raw} -> {raw} at {i}"
                                );
                            }
                            added += u32::from(splits > had);
                            removed += u32::from(splits < had);
                        }
                    }
                }
                before = after.clone();
                if episode.is_finished() {
                    break;
                }
            }
        }
        println!("Delay cones compared: {added} with an added Split, {removed} with a removed one");
        assert!(added > 0, "no added Split");
        assert!(removed > 0, "no removed Split");
    }
}
