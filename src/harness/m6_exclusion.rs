//! `G6.2` exclusion checker (DR #69.6, #70.17, #70.18): does a refuted law come back, promoted
//! or re-sprouted? It reads the learner's state and calls no function of the exclusion gate.

use std::collections::{BTreeMap, BTreeSet};

use crate::metrics::mdl::circuit_code_bits_with_tax;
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
fn price(cone: &Circuit, port: u16) -> f64 {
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
        }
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
