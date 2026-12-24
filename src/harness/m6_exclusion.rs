//! `G6.2` exclusion checker (DR #69.6, #70.17, #70.18): does a refuted law come back, promoted
//! or re-sprouted? It reads the learner's state and calls no function of the exclusion gate.

use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::mdl::{MacroNode, circuit_code_bits_with_tax};
use crate::structural::action::cone_signature;
use crate::structural::interventions::{
    Counterexample, RefutationTest, ScoredTick, Verdict, cone_reads, span_of_reads,
};
use crate::structural::{ArkheLearner, EconomyConfig, EditableCircuit};
use crate::substrate::{Circuit, Edge, NodeId, Primitive, ScalarState, SignalSink, SignalSource};

/// The cones of `port` as circuits of their own, each driving `port`: both arms of every
/// comparator on it, or else its driver. Macro calls are expanded first (DR #70.18).
#[must_use]
pub fn cone_circuits(editable: &EditableCircuit, port: u16) -> Vec<Circuit> {
    let circuit = &editable.expand_macros_to_primitives().unwrap();
    // Comparator `Sub` ids index the live nodes, so the expansion must keep them in place.
    assert_eq!(circuit.nodes(), editable.circuit().nodes());
    let comparators = editable.economy().comparators().iter();
    let mut sinks: Vec<SignalSink> = comparators
        .filter(|c| c.target_port == port)
        .flat_map(|c| {
            [0, 1].map(|input| SignalSink::NodeIn {
                node: c.sub_node,
                port: input,
            })
        })
        .collect();
    if sinks.is_empty() {
        sinks.push(SignalSink::BoundaryOut(port));
    }
    sinks
        .into_iter()
        .filter_map(|sink| cone_into(circuit, sink, port))
        .collect()
}

/// The cone feeding `sink` as a circuit of its own driving `port`.
#[must_use]
pub fn cone_into(circuit: &Circuit, sink: SignalSink, port: u16) -> Option<Circuit> {
    let roots: Vec<&Edge> = circuit.edges().iter().filter(|e| e.dst == sink).collect();
    let mut members = BTreeSet::new();
    let mut stack: Vec<SignalSource> = roots.iter().map(|e| e.src).collect();
    while let Some(src) = stack.pop() {
        if let SignalSource::NodeOut { node, .. } = src
            && members.insert(node)
        {
            let inputs = circuit
                .edges()
                .iter()
                .filter(|e| matches!(e.dst, SignalSink::NodeIn { node: n, .. } if n == node));
            stack.extend(inputs.map(|e| e.src));
        }
    }
    let ids: Vec<NodeId> = members.into_iter().collect();
    let mut cone = Circuit::new(
        circuit.width(),
        circuit.num_inputs(),
        circuit.num_outputs(),
        circuit.wire_delay(),
    );
    for &node in &ids {
        cone.add_node_with_width(
            circuit.nodes()[node.index()],
            circuit.node_input_width(node),
        );
    }
    let id = |node: NodeId| NodeId(u32::try_from(ids.binary_search(&node).unwrap()).unwrap());
    let source = |src: SignalSource| match src {
        SignalSource::NodeOut { node, port } => SignalSource::NodeOut {
            node: id(node),
            port,
        },
        boundary @ SignalSource::BoundaryIn(_) => boundary,
    };
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node, port } = edge.dst
            && ids.binary_search(&node).is_ok()
        {
            let sink = SignalSink::NodeIn {
                node: id(node),
                port,
            };
            cone.connect_hops(source(edge.src), sink, edge.hops);
        }
    }
    for edge in &roots {
        cone.connect_hops(source(edge.src), SignalSink::BoundaryOut(port), edge.hops);
    }
    (!roots.is_empty()).then_some(cone)
}

/// The test's own reading of DR #70.17: every reader of a `Split` reads that `Split`'s source, hops
/// added up. M6 circuits hold no loop of only `Split` nodes, so one fails the test.
#[must_use]
pub fn without_splits(cone: &Circuit, port: u16) -> Circuit {
    let mut bare = cone.clone();
    for edge in cone.edges() {
        let (mut src, mut hops) = (edge.src, edge.hops);
        let mut passed = BTreeSet::new();
        while let SignalSource::NodeOut { node, .. } = src
            && cone.nodes()[node.index()] == Primitive::Split
        {
            assert!(passed.insert(node), "loop of only Split nodes");
            let input = SignalSink::NodeIn { node, port: 0 };
            let feed = cone.edges().iter().find(|e| e.dst == input).unwrap();
            (src, hops) = (feed.src, hops + feed.hops);
        }
        bare.disconnect(edge.src, edge.dst);
        bare.connect_hops(src, edge.dst, hops);
    }
    cone_into(&bare, SignalSink::BoundaryOut(port), port).unwrap()
}

#[must_use]
pub fn signature(cone: &Circuit, port: u16) -> String {
    cone_signature(cone, port, 0).unwrap().0
}

/// Price of `cone` with every `Split` bypassed.
pub(crate) fn price(cone: &Circuit, port: u16) -> f64 {
    let tax = EconomyConfig::default().split_code_tax;
    circuit_code_bits_with_tax(&without_splits(cone, port), 0, tax)
}

fn roots_of(cone: &Circuit, port: u16) -> Vec<(SignalSource, u16)> {
    cone.edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
        .map(|e| (e.src, e.hops))
        .collect()
}

/// The symbol `cone` predicts for `port` on every unmasked test and tail tick of `entry`, with the
/// tick's index.
fn predictions(cone: &Circuit, port: u16, entry: &Counterexample) -> Vec<(usize, u64)> {
    let compiled = cone.compile().unwrap();
    let width = cone.output_width(port);
    let mut state = ScalarState::new(&compiled);
    let mut input = vec![0u64; usize::from(compiled.num_inputs())];
    let mut outputs = vec![0u64; usize::from(compiled.num_outputs())];
    let frames = entry.context.iter().chain(&entry.test_frames);
    let mut predicted = Vec::new();
    for (i, frame) in frames.chain(&entry.after_last_probe).enumerate() {
        state.step(&compiled, &input, &mut outputs).unwrap();
        let channels = input.len();
        input.copy_from_slice(&frame[..channels]);
        if i >= entry.context.len() && entry.masks[i] >> port & 1 == 0 {
            predicted.push((i, width.normalize(outputs[usize::from(port)])));
        }
    }
    predicted
}

/// DR #69.6 read independently of the learner's gate: the signature of a `refuted` cone, or the DR
/// #69.4 law on one stored entry, with signature and `L(H')` blind to `Split` (DR #70.17). `entries`
/// pairs each entry with its refuted cone: a `cone` that predicts the same symbols on the entry is
/// judged at that cone's price if it is smaller (DR #70.21(4)).
#[must_use]
pub fn excluded(
    cone: &Circuit,
    port: u16,
    refuted: &[String],
    entries: &[(Counterexample, Circuit)],
) -> bool {
    if refuted.contains(&signature(&without_splits(cone, port), port)) {
        return true;
    }
    let roots = roots_of(cone, port);
    let Some(reads) = cone_reads(cone, &roots).filter(|r| !r.is_empty()) else {
        return false;
    };
    let own = price(cone, port);
    let width = cone.output_width(port);
    entries.iter().any(|(entry, law)| {
        let predicted = predictions(cone, port, entry);
        let theirs = price(law, port);
        let bits = if theirs < own && predicted == predictions(law, port, entry) {
            theirs
        } else {
            own
        };
        let mut test = RefutationTest::new(bits, entry.test_index, span_of_reads(port, &reads));
        let frames = entry.context.iter().chain(&entry.test_frames);
        let frames: Vec<_> = frames.chain(&entry.after_last_probe).collect();
        predicted.iter().any(|&(i, symbol)| {
            let intervened = reads.iter().any(|&(channel, lag)| {
                i.checked_sub(lag as usize)
                    .is_some_and(|t| entry.masks[t] >> channel & 1 == 1)
            });
            let verdict = test.observe(ScoredTick {
                tick: i as u64,
                intervened,
                changes_prediction: false,
                matched: symbol == width.normalize(frames[i][usize::from(port)]),
            });
            verdict == Some(Verdict::Refuted)
        })
    })
}

/// The `Split`-free identity of a cone.
fn identity(cone: &Circuit, port: u16) -> String {
    signature(&without_splits(cone, port), port)
}

/// Promotion state of the live learner: the call sites of each macro body, the installed
/// promotions and two counters.
///
/// Known limit: an install that skips the apply branch (no promotion archive) and also nets to
/// zero call sites is not seen. No such caller exists in M6.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePromotions {
    calls: BTreeMap<String, usize>,
    /// Entries of the append-only promotion archive: one per installed promotion.
    applied: u64,
    committed: u64,
    unpaid: u64,
}

impl LivePromotions {
    /// Reads the live palette circuit and the promotion records of `learner`.
    #[must_use]
    pub fn of(learner: &ArkheLearner) -> Self {
        let mut calls = BTreeMap::new();
        if let Some(live) = learner.editable().active_palette() {
            for node in &live.nodes {
                if let MacroNode::Call { macro_id } = node {
                    let body = format!("{:?}", live.palette[*macro_id].body);
                    *calls.entry(body).or_default() += 1;
                }
            }
        }
        let telemetry = learner.consolidation_telemetry();
        Self {
            calls,
            applied: learner.promotion_archives().len() as u64,
            committed: telemetry.promotions_committed,
            unpaid: telemetry.promotion_gate_rejected_unpaid,
        }
    }

    /// A state for a planted failure.
    #[cfg(test)]
    pub(crate) fn planted(calls: usize, applied: u64, committed: u64, unpaid: u64) -> Self {
        Self {
            calls: BTreeMap::from([("law".to_owned(), calls)]),
            applied,
            committed,
            unpaid,
        }
    }

    /// Whether some macro body has more call sites in `after`.
    #[must_use]
    pub fn call_added(&self, after: &Self) -> bool {
        let before = |body| self.calls.get(body).copied().unwrap_or(0);
        after.calls.iter().any(|(body, &n)| n > before(body))
    }

    /// Whether the step ending in `after` holds a promotion that no committed, paid gate
    /// admission covers. Counter changes are taken since `self`, the previous observation; call
    /// sites since `calls_before`, the state before the step's sleep segment. A step holds at
    /// most one consolidation, so a refusal as unpaid in the same step is that promotion's.
    #[must_use]
    pub fn unpaid_live(&self, calls_before: &Self, after: &Self) -> bool {
        let applied = after.applied - self.applied;
        // The commit count is reduced when an apply fails, so compare with sign.
        let committed = i128::from(after.committed) - i128::from(self.committed);
        i128::from(applied) != committed
            || (applied > 0 && after.unpaid > self.unpaid)
            || (applied == 0 && calls_before.call_added(after))
    }
}

/// Tick-by-tick audit of one episode. Feed it the learner after every wake tick.
#[derive(Clone, Debug)]
pub struct ExclusionAudit {
    /// `Split`-free identities of the live cones.
    live: Vec<BTreeSet<String>>,
    /// Each stored entry with its refuted cone.
    entries: Vec<Vec<(Counterexample, Circuit)>>,
    /// Every raw cone seen while live.
    seen: Vec<BTreeMap<String, Circuit>>,
    /// The refuted cones of each port with `Split` bypassed.
    banned: Vec<Vec<String>>,
    /// Cone count and node total of each port.
    size: Vec<(usize, usize)>,
    /// Whether an entry still waits for its tail.
    waited: Vec<bool>,
    violations: Vec<String>,
    grew_while_waiting: Vec<String>,
    promotions: LivePromotions,
    /// Steps on which a promotion went live.
    seen_live: u64,
    /// Those of them with no committed, paid admission.
    unpaid_live: u64,
}

impl ExclusionAudit {
    /// Audit of an episode of `learner` that has not run yet.
    #[must_use]
    pub fn new(learner: &ArkheLearner) -> Self {
        let ports = usize::from(learner.editable().circuit().num_outputs());
        Self {
            live: vec![BTreeSet::new(); ports],
            entries: vec![Vec::new(); ports],
            seen: vec![BTreeMap::new(); ports],
            banned: vec![Vec::new(); ports],
            size: vec![(0, 0); ports],
            waited: vec![false; ports],
            violations: Vec::new(),
            grew_while_waiting: Vec::new(),
            promotions: LivePromotions::of(learner),
            seen_live: 0,
            unpaid_live: 0,
        }
    }

    /// Compares the live promotions after a step with those before its sleep segment
    /// (`before_sleep`), or else with those after the previous step.
    pub fn observe_promotions(
        &mut self,
        before_sleep: Option<LivePromotions>,
        learner: &ArkheLearner,
    ) {
        self.observe_state(before_sleep, LivePromotions::of(learner));
    }

    pub(crate) fn observe_state(
        &mut self,
        before_sleep: Option<LivePromotions>,
        after: LivePromotions,
    ) {
        let previous = std::mem::take(&mut self.promotions);
        let calls_before = before_sleep.as_ref().unwrap_or(&previous);
        self.seen_live += u64::from(calls_before.call_added(&after));
        self.unpaid_live += u64::from(previous.unpaid_live(calls_before, &after));
        self.promotions = after;
    }

    /// Promotions installed in the learner at the last observation.
    #[must_use]
    pub const fn applied_promotions(&self) -> u64 {
        self.promotions.applied
    }

    /// `(steps with a promotion going live, those not paid for)`.
    #[must_use]
    pub const fn live_promotions(&self) -> (u64, u64) {
        (self.seen_live, self.unpaid_live)
    }

    /// Checks every cone that appeared by wake tick `tick` against the entries stored before it.
    pub fn observe(&mut self, learner: &ArkheLearner, tick: u64) {
        let ports = learner.editable().circuit().num_outputs();
        for port in 0..ports {
            let p = usize::from(port);
            let cones = cone_circuits(learner.editable(), port);
            let refuted = learner.refutations().iter();
            let stored = learner.counterexamples(port);
            let waiting = refuted.filter(|r| r.port == port).count() > stored.len();
            let now = (
                cones.len(),
                cones.iter().map(Circuit::node_count).sum::<usize>(),
            );
            // Excision may rewrite a cone while the port waits; nothing may be added to it, and no
            // new law may appear (DR #70.21(3)).
            let held = waiting && self.waited[p];
            if held && (now.0 > self.size[p].0 || now.1 > self.size[p].1) {
                self.grew_while_waiting
                    .push(format!("port {port} grew while waiting, tick {tick}"));
            }
            (self.size[p], self.waited[p]) = (now, waiting);
            let identities: BTreeSet<String> =
                cones.iter().map(|cone| identity(cone, port)).collect();
            for cone in &cones {
                let law = identity(cone, port);
                if self.live[p].contains(&law) {
                    continue;
                }
                if held {
                    self.grew_while_waiting.push(format!(
                        "port {port} gained a law while waiting, tick {tick}: {law}"
                    ));
                }
                if excluded(cone, port, &self.banned[p], &self.entries[p]) {
                    self.violations.push(format!(
                        "port {port} regrew an excluded law at tick {tick}: {}",
                        signature(cone, port)
                    ));
                }
            }
            self.live[p] = identities;
            for cone in &cones {
                self.seen[p].insert(signature(cone, port), cone.clone());
            }
            let refuted_cones: Vec<Circuit> = stored
                .iter()
                .map(|entry| {
                    let raw = &learner
                        .refutations()
                        .iter()
                        .find(|r| r.port == port && r.test_index == entry.test_index)
                        .expect("an entry without a refutation")
                        .signature;
                    let cone = self.seen[p].get(raw);
                    cone.expect("a refuted cone never seen live").clone()
                })
                .collect();
            self.banned[p] = refuted_cones
                .iter()
                .map(|cone| identity(cone, port))
                .collect();
            self.entries[p] = stored.into_iter().zip(refuted_cones).collect();
        }
    }

    /// Bans a `Split`-free signature of `port`: how a test plants a violation.
    pub fn ban(&mut self, port: u16, signature: String) {
        self.banned[usize::from(port)].push(signature);
    }

    /// Excluded laws that came back (`G6.2` violations).
    #[must_use]
    pub fn violations(&self) -> &[String] {
        &self.violations
    }

    /// Ticks at which a port gained structure or a new law while an entry still waited.
    #[must_use]
    pub fn grew_while_waiting(&self) -> &[String] {
        &self.grew_while_waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(calls: usize, applied: u64, committed: u64, unpaid: u64) -> LivePromotions {
        LivePromotions::planted(calls, applied, committed, unpaid)
    }

    #[test]
    fn an_unpaid_live_promotion_is_seen_from_the_learner() {
        let before = live(0, 0, 0, 0);
        let seen = |after: &LivePromotions| before.unpaid_live(&before, after);
        assert!(!seen(&live(2, 1, 1, 0)), "committed and paid");
        assert!(!seen(&live(0, 0, 0, 1)), "refused: not live");
        assert!(seen(&live(1, 1, 0, 0)), "applied without a commit");
        assert!(seen(&live(1, 1, 1, 1)), "admitted although unpaid");
        assert!(seen(&live(1, 0, 0, 0)), "call site without an install");
        assert!(seen(&live(0, 1, 1, 1)), "net-zero call sites, unpaid");
        assert!(seen(&live(0, 0, 1, 0)), "committed but not installed");
    }
}
