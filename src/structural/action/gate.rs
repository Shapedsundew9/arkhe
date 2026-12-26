//! Counterexample exclusion gate (DR #69.6): a candidate is excluded iff it has a refuted
//! signature, or the DR #69.4 law refutes it on one stored entry. Signature and `L(H')` are both
//! taken with every `Split` bypassed (DR #70.17); the replay runs the candidate as it is.

use std::sync::Arc;

use crate::structural::EditableCircuit;
use crate::structural::growth::GrowthEvalAudit;
use crate::structural::interventions::{
    Counterexample, CounterexampleBuffer, RefutationTest, ScoredTick, Verdict, cone_reads,
    span_of_reads,
};
use crate::substrate::{
    Circuit, CompiledCircuit, NodeId, Primitive, ScalarState, SignalSink, SignalSource,
};

use super::query_planner::arm_value;
use super::state::{HypothesisArm, cone_code_bits, port_cones, reads_override, roots_signature};

/// What a reader of `src` behind `hops` registers reads once every `Split` is bypassed, hops added
/// up. The flag marks a loop of only `Split` nodes: it has no source, so it stands for itself.
fn split_origin(
    circuit: &Circuit,
    mut src: SignalSource,
    mut hops: u16,
) -> (SignalSource, u16, bool) {
    let mut passed: Vec<(NodeId, u16)> = Vec::new();
    while let SignalSource::NodeOut { node, .. } = src
        && circuit.nodes()[node.index()] == Primitive::Split
    {
        let split = SignalSource::NodeOut { node, port: 0 };
        if let Some(&(_, at)) = passed.iter().find(|&&(n, _)| n == node) {
            return (split, at, true);
        }
        let input = SignalSink::NodeIn { node, port: 0 };
        let Some(edge) = circuit.edges().iter().find(|e| e.dst == input) else {
            return (split, hops, false);
        };
        passed.push((node, hops));
        src = edge.src;
        hops = hops.saturating_add(edge.hops);
    }
    (src, hops, false)
}

/// `circuit` with every `Split` bypassed. It has fan-out without `Split`: for identity and price
/// only, never to be run.
fn bypass_splits(circuit: &Circuit) -> Circuit {
    let mut bypassed = circuit.clone();
    for edge in circuit.edges() {
        let (mut src, mut hops, looped) = split_origin(circuit, edge.src, edge.hops);
        if looped
            && let SignalSink::NodeIn { node, .. } = edge.dst
            && circuit.nodes()[node.index()] == Primitive::Split
        {
            (src, hops) = (SignalSource::NodeOut { node, port: 0 }, 0);
        }
        bypassed.disconnect(edge.src, edge.dst);
        bypassed.connect_hops(src, edge.dst, hops);
    }
    bypassed
}

fn bypass_roots(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> Vec<(SignalSource, u16)> {
    roots
        .iter()
        .map(|&(src, hops)| {
            let (src, hops, _) = split_origin(circuit, src, hops);
            (src, hops)
        })
        .collect()
}

/// Signature under which the exclusion rule knows the cone rooted at `roots` (DR #70.17).
pub(crate) fn exclusion_signature(circuit: &Circuit, roots: &[(SignalSource, u16)]) -> String {
    roots_signature(&bypass_splits(circuit), &bypass_roots(circuit, roots))
}

/// Raw signature, as the actuator matches it, of the cone of `port` whose identity is `identity`.
pub(crate) fn raw_signature_of_law(
    circuit: &Circuit,
    subs: &[NodeId],
    port: u16,
    identity: &str,
) -> Option<String> {
    port_cones(circuit, subs, port)
        .iter()
        .find(|(_, roots)| exclusion_signature(circuit, roots) == identity)
        .map(|(_, roots)| roots_signature(circuit, roots))
}

/// `(identity, L(H))` of the cone of `port` rooted at `roots`, both with every `Split` bypassed (DR
/// #70.17, #70.20). `bypassed` is [`bypass_splits`] of `circuit`.
fn bare_cone(
    bypassed: &Circuit,
    circuit: &Circuit,
    port: u16,
    roots: &[(SignalSource, u16)],
    split_code_tax: bool,
) -> (String, f64) {
    let bare = bypass_roots(circuit, roots);
    (
        roots_signature(bypassed, &bare),
        cone_code_bits(bypassed, port, &bare, split_code_tax),
    )
}

/// [`bare_cone`] of one cone, for the live test of `H` (DR #70.20).
pub(crate) fn exclusion_identity_and_bits(
    circuit: &Circuit,
    port: u16,
    roots: &[(SignalSource, u16)],
    split_code_tax: bool,
) -> (String, f64) {
    bare_cone(
        &bypass_splits(circuit),
        circuit,
        port,
        roots,
        split_code_tax,
    )
}

/// Exclusion gate of one port, carried by the growth audit that pays for its replays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PortGate {
    port: u16,
    /// An entry still waits for its tail: the port neither grows nor is promoted.
    pending: bool,
    buffer: Arc<CounterexampleBuffer>,
    split_code_tax: bool,
    /// Candidates excluded by signature or law.
    pub(crate) rejections: u64,
}

/// Outcome of the gate for one candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    Admit,
    Exclude,
    /// The replay did not fit under the audit's cap: never admitted unchecked.
    Unpaid,
}

/// What a removal edit leaves on one port (DR #70.21).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RemovalJudgement {
    /// The edit leaves a law the port did not hold before.
    pub(crate) new_law: bool,
    /// Identities of the new laws that are excluded.
    pub(crate) excluded: Vec<String>,
    /// An entry waits for its tail, so a new law cannot be judged yet.
    pub(crate) pending: bool,
    /// A replay could not be paid.
    pub(crate) unpaid: bool,
}

/// One hypothesis of a candidate.
struct Candidate<'a> {
    compiled: &'a CompiledCircuit,
    port: u16,
    arm: HypothesisArm,
    reads: Vec<(u16, u32)>,
}

impl Candidate<'_> {
    /// Replays one entry: registers warm on the context, test and tail ticks are scored. `visit`
    /// takes each scored tick with the predicted symbol and returns `true` to stop. `None` when a
    /// step cannot be paid for.
    fn scan(
        &self,
        circuit: &Circuit,
        entry: &Counterexample,
        reserve: &mut dyn FnMut(u64) -> bool,
        visit: &mut dyn FnMut(ScoredTick, u64) -> bool,
    ) -> Option<()> {
        let width = circuit.output_width(self.port);
        let mut state = ScalarState::new(self.compiled);
        let mut input = vec![0u64; usize::from(self.compiled.num_inputs())];
        let mut outputs = vec![0u64; usize::from(self.compiled.num_outputs())];
        let frames = entry
            .context
            .iter()
            .chain(&entry.test_frames)
            .chain(&entry.after_last_probe);
        for (i, frame) in frames.enumerate() {
            if !reserve(circuit.node_count() as u64) {
                return None;
            }
            state
                .step(self.compiled, &input, &mut outputs)
                .expect("gate replay step");
            let masked = entry.masks[i] >> self.port & 1 == 1;
            if i >= entry.context.len() && !masked {
                let predicted = arm_value(self.compiled, &state, &outputs, self.port, self.arm);
                let predicted = width.normalize(predicted);
                let tick = ScoredTick {
                    tick: i as u64,
                    intervened: reads_override(&self.reads, &entry.masks, i),
                    changes_prediction: false,
                    matched: predicted == width.normalize(frame[usize::from(self.port)]),
                };
                if visit(tick, predicted) {
                    break;
                }
            }
            for (slot, &value) in input.iter_mut().zip(frame) {
                *slot = value;
            }
        }
        Some(())
    }

    /// Whether the law refutes on one entry, or `None` when a step cannot be paid for.
    #[cfg(test)]
    fn replay(
        &self,
        circuit: &Circuit,
        entry: &Counterexample,
        test: &mut RefutationTest,
        reserve: &mut dyn FnMut(u64) -> bool,
    ) -> Option<bool> {
        let mut refuted = false;
        self.scan(circuit, entry, reserve, &mut |tick, _| {
            refuted = test.observe(tick) == Some(Verdict::Refuted);
            refuted
        })?;
        Some(refuted)
    }

    /// Whether the DR #69.4 law excludes this candidate on `entry`. A candidate that predicts the
    /// refuted law's symbol on every scored tick is judged at the refuted law's price `refuted.1`
    /// if that is smaller than its own `bits` (DR #70.21(4)).
    fn excluded_on(
        &self,
        circuit: &Circuit,
        entry: &Counterexample,
        bits: f64,
        refuted: (&Circuit, f64),
        span: u32,
        reserve: &mut dyn FnMut(u64) -> bool,
    ) -> Option<bool> {
        let (law, law_bits) = refuted;
        let mut own = RefutationTest::new(bits, entry.test_index, span);
        let mut cheap =
            (law_bits < bits).then(|| RefutationTest::new(law_bits, entry.test_index, span));
        let (mut at_own, mut at_law) = (false, false);
        let mut symbols = Vec::new();
        self.scan(circuit, entry, reserve, &mut |tick, symbol| {
            symbols.push(symbol);
            if let Some(test) = cheap.as_mut() {
                at_law |= test.observe(tick) == Some(Verdict::Refuted);
            }
            at_own = own.observe(tick) == Some(Verdict::Refuted);
            at_own
        })?;
        if at_own || !at_law {
            return Some(at_own);
        }
        let compiled = law.compile().expect("a refuted cone compiles");
        let other = Candidate {
            compiled: &compiled,
            port: self.port,
            arm: HypothesisArm::Cone,
            reads: Vec::new(),
        };
        let mut theirs = Vec::with_capacity(symbols.len());
        other.scan(law, entry, reserve, &mut |_, symbol| {
            theirs.push(symbol);
            false
        })?;
        Some(symbols == theirs)
    }
}

/// Upper bound of what [`PortGate::judge`] charges on the port of `buffer` for a candidate of `N`
/// nodes: `N * cone_frames + law_node_frames`. A port has at most `max(1, 2m)` cones for `m`
/// comparators, and each cone replays every stored entry once on the candidate and at most once on
/// the refuted law, one node evaluation per node and frame.
pub(crate) fn replay_reserve_sums(buffer: &CounterexampleBuffer, comparators: usize) -> (u64, u64) {
    let cones = (comparators as u64).saturating_mul(2).max(1);
    buffer.entries().iter().fold((0, 0), |(frames, law), e| {
        let f = (e.context.len() + e.test_frames.len() + e.after_last_probe.len()) as u64;
        let f = cones.saturating_mul(f);
        let n = e.law.node_count() as u64;
        (
            frames.saturating_add(f),
            law.saturating_add(f.saturating_mul(n)),
        )
    })
}

impl PortGate {
    pub(crate) const fn new(
        port: u16,
        pending: bool,
        buffer: Arc<CounterexampleBuffer>,
        split_code_tax: bool,
    ) -> Self {
        Self {
            port,
            pending,
            buffer,
            split_code_tax,
            rejections: 0,
        }
    }

    /// Judges the cones of `candidate` on this port. `current` holds the circuit and `Sub` nodes
    /// whose cones are already live and so not judged again; `None` judges every cone.
    pub(crate) fn judge(
        &mut self,
        current: Option<(&Circuit, &[NodeId])>,
        candidate: &Circuit,
        subs: &[NodeId],
        reserve: &mut dyn FnMut(u64) -> bool,
    ) -> Admission {
        if self.pending {
            return Admission::Exclude;
        }
        let live: Vec<String> = current.map_or_else(Vec::new, |(circuit, subs)| {
            port_cones(circuit, subs, self.port)
                .iter()
                .map(|(_, roots)| exclusion_signature(circuit, roots))
                .collect()
        });
        let bypassed = bypass_splits(candidate);
        let mut compiled = None;
        for (arm, roots) in port_cones(candidate, subs, self.port) {
            let (signature, bits) =
                bare_cone(&bypassed, candidate, self.port, &roots, self.split_code_tax);
            if self.holds(&signature) {
                self.rejections += 1;
                return Admission::Exclude;
            }
            if live.contains(&signature) {
                continue;
            }
            match self.judge_law(candidate, &mut compiled, (arm, &roots), bits, reserve) {
                Admission::Admit => {}
                refused => return refused,
            }
        }
        Admission::Admit
    }

    /// Whether an entry holds the refuted signature `signature`.
    fn holds(&self, signature: &str) -> bool {
        self.buffer
            .entries()
            .iter()
            .any(|e| e.signature == signature)
    }

    /// The DR #69.4 law of one new cone of `candidate` on every stored entry.
    fn judge_law(
        &mut self,
        candidate: &Circuit,
        compiled: &mut Option<CompiledCircuit>,
        (arm, roots): (HypothesisArm, &[(SignalSource, u16)]),
        bits: f64,
        reserve: &mut dyn FnMut(u64) -> bool,
    ) -> Admission {
        // A cone without finite span has no test; a cone that reads no channel no do-tick.
        let Some(reads) = cone_reads(candidate, roots).filter(|r| !r.is_empty()) else {
            return Admission::Admit;
        };
        if compiled.is_none() {
            let Ok(built) = candidate.compile() else {
                return Admission::Exclude;
            };
            *compiled = Some(built);
        }
        let span = span_of_reads(self.port, &reads);
        let hypothesis = Candidate {
            compiled: compiled.as_ref().expect("compiled above"),
            port: self.port,
            arm,
            reads,
        };
        for entry in self.buffer.entries() {
            let law = &entry.law;
            let law_roots = port_cones(law, &[], self.port).remove(0).1;
            let (_, law_bits) = bare_cone(
                &bypass_splits(law),
                law,
                self.port,
                &law_roots,
                self.split_code_tax,
            );
            match hypothesis.excluded_on(candidate, entry, bits, (law, law_bits), span, reserve) {
                None => return Admission::Unpaid,
                Some(true) => {
                    self.rejections += 1;
                    return Admission::Exclude;
                }
                Some(false) => {}
            }
        }
        Admission::Admit
    }

    /// Judges a removal edit on this port (DR #70.21): only laws that `after` holds and `before`
    /// did not, the live test first.
    pub(crate) fn judge_removal(
        &mut self,
        before: (&Circuit, &[NodeId]),
        after: &Circuit,
        subs: &[NodeId],
        reserve: &mut dyn FnMut(u64) -> bool,
    ) -> RemovalJudgement {
        let live: Vec<String> = port_cones(before.0, before.1, self.port)
            .iter()
            .map(|(_, roots)| exclusion_signature(before.0, roots))
            .collect();
        let bypassed = bypass_splits(after);
        let mut compiled = None;
        let mut judgement = RemovalJudgement::default();
        for (arm, roots) in port_cones(after, subs, self.port) {
            let (signature, bits) =
                bare_cone(&bypassed, after, self.port, &roots, self.split_code_tax);
            if live.contains(&signature) {
                continue;
            }
            judgement.new_law = true;
            if self.pending {
                judgement.pending = true;
                continue;
            }
            let admission = if self.holds(&signature) {
                Admission::Exclude
            } else {
                self.judge_law(after, &mut compiled, (arm, &roots), bits, reserve)
            };
            match admission {
                Admission::Admit => {}
                Admission::Exclude => judgement.excluded.push(signature),
                Admission::Unpaid => judgement.unpaid = true,
            }
        }
        judgement
    }
}

impl GrowthEvalAudit {
    /// Gate of a sprout candidate, which may add the comparator `new_sub` to the port.
    /// `old_to_new` maps the live comparator nodes into the candidate.
    pub(crate) fn admit(
        &mut self,
        editable: &EditableCircuit,
        candidate: &Circuit,
        old_to_new: Option<&[Option<NodeId>]>,
        new_sub: Option<NodeId>,
    ) -> Admission {
        let Some(mut gate) = self.gate.take() else {
            return Admission::Admit;
        };
        let live: Vec<NodeId> = editable
            .economy()
            .comparators()
            .iter()
            .filter(|c| c.target_port == gate.port)
            .map(|c| c.sub_node)
            .collect();
        let mut subs: Vec<NodeId> = live
            .iter()
            .filter_map(|&sub| old_to_new.map_or(Some(sub), |map| map[sub.index()]))
            .collect();
        subs.extend(new_sub);
        let admission = gate.judge(
            Some((editable.circuit(), &live)),
            candidate,
            &subs,
            &mut |evals| self.try_reserve_replay(evals),
        );
        self.gate = Some(gate);
        admission
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural::{EconomyConfig, GrowthConfig};
    use crate::substrate::{Width, WireDelayMode};

    const LAG: usize = 12;

    fn circuit(nodes: &[Primitive]) -> Circuit {
        let width = Width::new(1).unwrap();
        let mut circuit = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
        let mut src = SignalSource::BoundaryIn(0);
        for &primitive in nodes {
            let node = circuit.add_node(primitive);
            circuit.connect(src, SignalSink::NodeIn { node, port: 0 });
            src = SignalSource::NodeOut { node, port: 0 };
        }
        circuit.connect(src, SignalSink::BoundaryOut(1));
        circuit
    }

    fn bit(t: usize) -> u64 {
        ((t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 61) & 1
    }

    /// Channel 1 repeats channel 0 one tick late, except that it ignores overridden samples when
    /// `follows_override` is false.
    fn entry(overridden: &[usize], total: usize, follows_override: bool) -> Counterexample {
        let context = 40;
        let t = *overridden.last().unwrap();
        let frames: Vec<Vec<u64>> = (0..total)
            .map(|i| {
                let ignored = i > 0 && overridden.contains(&(i - 1)) && !follows_override;
                let previous = if i == 0 { 0 } else { bit(i - 1) };
                vec![bit(i), previous ^ u64::from(ignored)]
            })
            .collect();
        Counterexample {
            law: circuit(&[]),
            signature: "refuted".to_owned(),
            test_index: 1,
            ticks: Vec::new(),
            context: frames[..context].to_vec(),
            test_frames: frames[context..=t].to_vec(),
            after_last_probe: frames[t + 1..].to_vec(),
            masks: (0..total)
                .map(|i| u64::from(overridden.contains(&i)))
                .collect(),
        }
    }

    fn gate(entry: Counterexample) -> PortGate {
        let mut buffer = CounterexampleBuffer::new(
            Width::new(1).unwrap(),
            2_000,
            &EconomyConfig::default(),
            &GrowthConfig::default(),
        );
        buffer.push(entry);
        PortGate::new(1, false, Arc::new(buffer), false)
    }

    fn judge(gate: &mut PortGate, candidate: &Circuit) -> Admission {
        gate.judge(None, candidate, &[], &mut |_| true)
    }

    #[test]
    fn a_lag_l_variant_meets_the_override_only_on_the_last_tail_tick() {
        let t = 100;
        let entry = entry(&[t], t + LAG + 2, true);
        let delay = Primitive::Delay { init: 0 };
        let candidate = circuit(&[delay; LAG]);
        let compiled = candidate.compile().unwrap();
        let hypothesis = Candidate {
            compiled: &compiled,
            port: 1,
            arm: HypothesisArm::Cone,
            reads: cone_reads(&candidate, &port_cones(&candidate, &[], 1)[0].1).unwrap(),
        };
        let mut test = RefutationTest::new(1e9, 1, 1);
        let refuted = hypothesis.replay(&candidate, &entry, &mut test, &mut |_| true);
        assert_eq!(refuted, Some(false));
        let do_ticks: Vec<u64> = test
            .ticks()
            .iter()
            .filter(|tick| tick.intervened)
            .map(|tick| tick.tick)
            .collect();
        assert_eq!(do_ticks, [(t + LAG + 1) as u64]);
    }

    #[test]
    fn the_law_rejects_another_signature_and_admits_an_unrefuted_one() {
        let overridden: Vec<usize> = (100..160).collect();
        let longer = circuit(&[Primitive::Eqz, Primitive::Eqz]);
        let total = 160 + LAG + 1;
        let mut refuting = gate(entry(&overridden, total, false));
        assert_eq!(judge(&mut refuting, &longer), Admission::Exclude);
        assert_eq!(refuting.rejections, 1);
        let mut silent = gate(entry(&overridden, total, true));
        assert_eq!(judge(&mut silent, &longer), Admission::Admit);
        assert_eq!(silent.rejections, 0);
        let unpaid = refuting.judge(None, &longer, &[], &mut |_| false);
        assert_eq!(unpaid, Admission::Unpaid);
    }

    /// The port's six `Eqz`, which predict as the refuted law of two does but at a higher price, beside `m` comparators `Sub(Delay, Eqz)` fed from `in0` through `Split`s.
    fn compared(m: usize) -> (Circuit, Vec<NodeId>) {
        let width = Width::new(1).unwrap();
        let mut c = Circuit::new(width, 2, 2, WireDelayMode::Combinational);
        let mut src = SignalSource::BoundaryIn(0);
        let split = |c: &mut Circuit, src| {
            let node = c.add_node(Primitive::Split);
            c.connect(src, pin(node, 0));
            (out(node), SignalSource::NodeOut { node, port: 1 })
        };
        let subs = (0..m)
            .map(|k| {
                let (tap, rest) = split(&mut c, src);
                src = rest;
                let (left, right) = split(&mut c, tap);
                let delay = c.add_node(Primitive::Delay { init: k as u64 & 1 });
                let eqz = c.add_node(Primitive::Eqz);
                let sub = c.add_node(Primitive::Sub);
                c.connect(left, pin(delay, 0));
                c.connect(right, pin(eqz, 0));
                c.connect(out(delay), pin(sub, 0));
                c.connect(out(eqz), pin(sub, 1));
                sub
            })
            .collect();
        for _ in 0..6 {
            let node = c.add_node(Primitive::Eqz);
            c.connect(src, pin(node, 0));
            src = out(node);
        }
        c.connect(src, SignalSink::BoundaryOut(1));
        (c, subs)
    }

    #[test]
    fn the_replay_reserve_covers_every_charge() {
        let law = circuit(&[Primitive::Eqz; 2]);
        let economy = EconomyConfig::default();
        let growth = GrowthConfig::default();
        let (mut law_replayed, mut admitted) = (false, [false; 3]);
        for seed in 0..=19_usize {
            let width = Width::new(1).unwrap();
            let mut buffer = CounterexampleBuffer::new(width, 2_000, &economy, &growth);
            for k in 0..3 {
                let from = 100 + seed + k;
                let overridden: Vec<usize> = (from..from + 1 + 3 * seed + k).collect();
                let total = overridden.last().unwrap() + LAG + 2;
                let mut stored = entry(&overridden, total, (seed + k) % 2 == 0);
                stored.law = law.clone();
                buffer.push(stored);
            }
            assert_eq!(buffer.entries().len(), 3);
            let buffer = Arc::new(buffer);
            for (m, admitted) in admitted.iter_mut().enumerate() {
                let (candidate, subs) = compared(m);
                let nodes = candidate.node_count() as u64;
                let mut gate = PortGate::new(1, false, Arc::clone(&buffer), true);
                let mut charged = 0;
                let admission = gate.judge(None, &candidate, &subs, &mut |evals| {
                    law_replayed |= evals == law.node_count() as u64;
                    charged += evals;
                    true
                });
                *admitted |= admission == Admission::Admit;
                let (frames, law_frames) = replay_reserve_sums(&buffer, m);
                assert!(charged > 0);
                assert!(
                    charged <= nodes * frames + law_frames,
                    "seed {seed} m {m}: {charged}"
                );
            }
        }
        assert!(law_replayed);
        assert_eq!(admitted, [true; 3]);
    }

    #[test]
    fn a_refuted_signature_and_a_pending_entry_exclude() {
        let live = circuit(&[]);
        let mut stored = entry(&[100], 100 + LAG + 2, true);
        stored.signature = identity(&live).0;
        let mut by_signature = gate(stored);
        assert_eq!(judge(&mut by_signature, &live), Admission::Exclude);
        let mut waiting = PortGate::new(1, true, Arc::clone(&by_signature.buffer), false);
        assert_eq!(
            judge(&mut waiting, &circuit(&[Primitive::Eqz])),
            Admission::Exclude
        );
        assert_eq!(waiting.rejections, 0);
    }

    /// Exclusion signature and `L(H')` of port 1.
    fn identity(circuit: &Circuit) -> (String, f64) {
        let roots = port_cones(circuit, &[], 1).remove(0).1;
        let bits = cone_code_bits(
            &bypass_splits(circuit),
            1,
            &bypass_roots(circuit, &roots),
            true,
        );
        (exclusion_signature(circuit, &roots), bits)
    }

    fn out(node: NodeId) -> SignalSource {
        SignalSource::NodeOut { node, port: 0 }
    }

    fn pin(node: NodeId, port: u8) -> SignalSink {
        SignalSink::NodeIn { node, port }
    }

    /// Source node, sink pin and hops of one edge.
    type Wire = (Option<u32>, Option<(u32, u8)>, u16);

    /// Nodes `primitives` of a circuit whose edges cost hops, wired by `(src, dst, hops)`; node
    /// `n` is `Some(n)` as a source and channel 0 is `None`.
    fn wired(primitives: &[Primitive], wires: &[Wire]) -> Circuit {
        let width = Width::new(1).unwrap();
        let mut circuit = Circuit::new(width, 2, 2, WireDelayMode::TicksPerHop);
        for &primitive in primitives {
            circuit.add_node(primitive);
        }
        for &(src, dst, hops) in wires {
            let src = src.map_or(SignalSource::BoundaryIn(0), |n| out(NodeId(n)));
            let dst = dst.map_or(SignalSink::BoundaryOut(1), |(n, p)| pin(NodeId(n), p));
            circuit.connect_hops(src, dst, hops);
        }
        circuit
    }

    /// `circuit` with a `Split` on wire `at`: its reader takes output `port` of the `Split`, and the
    /// wire's hops are shared out as `first` before it and the rest after it.
    fn split_on(circuit: &Circuit, at: usize, port: u8, first: u16) -> Circuit {
        let edge = circuit.edges()[at];
        let mut split = circuit.clone();
        let node = split.add_node(Primitive::Split);
        split.disconnect(edge.src, edge.dst);
        split.connect_hops(edge.src, pin(node, 0), first);
        let reader = SignalSource::NodeOut { node, port };
        split.connect_hops(reader, edge.dst, edge.hops - first);
        split
    }

    /// `in0` and a `Delay` of the `Add` feed the `Add`, which drives the port.
    fn looped(tap: u16, delays: usize) -> Circuit {
        let mut primitives = vec![Primitive::Add];
        primitives.extend(vec![Primitive::Delay { init: 0 }; delays]);
        let last = delays as u32;
        let mut wires = vec![(None, Some((0, 0)), tap)];
        wires.extend((0..last).map(|n| (Some(n), Some((n + 1, 0)), 2)));
        wires.push((Some(last), Some((0, 1)), 3));
        wires.push((Some(0), None, 4));
        wired(&primitives, &wires)
    }

    #[test]
    fn a_split_on_any_wire_changes_neither_signature_nor_code_length() {
        let base = looped(2, 1);
        let expected = identity(&base);
        for at in 0..base.edges().len() {
            for port in [0, 1] {
                for first in 0..=base.edges()[at].hops {
                    let once = split_on(&base, at, port, first);
                    assert_eq!(identity(&once), expected, "wire {at} port {port} {first}");
                    for again in 0..once.edges().len() {
                        let hops = once.edges()[again].hops;
                        let twice = split_on(&once, again, 1 - port, hops / 2);
                        let thrice = split_on(&twice, again, port, 0);
                        assert_eq!(identity(&twice), expected, "wires {at}, {again}");
                        assert_eq!(identity(&thrice), expected, "wires {at}, {again}");
                    }
                }
            }
        }
    }

    #[test]
    fn delay_taps_and_loop_targets_still_differ() {
        assert_ne!(identity(&looped(2, 1)).0, identity(&looped(1, 1)).0);
        assert_ne!(identity(&looped(2, 1)).0, identity(&looped(2, 2)).0);
        // The last `Eqz` closes the loop on the `Add` or on the first `Eqz`.
        let closing = |on_add: bool| {
            let mut wires = vec![
                (None, Some((0, 0)), 1),
                (Some(0), Some((1, 0)), 1),
                (Some(2), Some((0, 1)), 1),
                (Some(2), None, 1),
            ];
            wires.push((Some(if on_add { 0 } else { 1 }), Some((2, 0)), 1));
            wired(&[Primitive::Add, Primitive::Eqz, Primitive::Eqz], &wires)
        };
        let self_loop = |node: u32| {
            let wires = [
                (None, Some((0, 0)), 1),
                (Some(node), Some((0, 1)), 1),
                (Some(0), Some((1, 0)), 1),
                (Some(1), None, 1),
            ];
            wired(&[Primitive::Add, Primitive::Eqz], &wires)
        };
        assert_ne!(identity(&closing(true)).0, identity(&closing(false)).0);
        assert_ne!(identity(&self_loop(0)).0, identity(&self_loop(1)).0);
    }

    #[test]
    fn loops_through_and_of_splits() {
        // `Add -> Split -> Add` is the `Add` reading itself, hops added up.
        let through = wired(
            &[Primitive::Add, Primitive::Split],
            &[
                (None, Some((0, 0)), 1),
                (Some(0), Some((1, 0)), 1),
                (Some(1), Some((0, 1)), 2),
                (Some(1), None, 1),
            ],
        );
        let direct = wired(
            &[Primitive::Add],
            &[
                (None, Some((0, 0)), 1),
                (Some(0), Some((0, 1)), 3),
                (Some(0), None, 2),
            ],
        );
        assert_eq!(identity(&through), identity(&direct));

        let one = wired(
            &[Primitive::Split],
            &[(Some(0), Some((0, 0)), 1), (Some(0), None, 2)],
        );
        let two = wired(
            &[Primitive::Split, Primitive::Split],
            &[
                (Some(1), Some((0, 0)), 1),
                (Some(0), Some((1, 0)), 1),
                (Some(0), None, 2),
            ],
        );
        assert_eq!(identity(&one), identity(&two));
        for at in 0..two.edges().len() {
            let split = split_on(&two, at, 1, 1);
            assert_eq!(identity(&split), identity(&two), "wire {at}");
        }
    }

    #[test]
    fn a_refuted_law_behind_extra_splits_is_rejected_also_when_live() {
        let refuted = circuit(&[Primitive::Eqz]);
        let hidden = split_on(&split_on(&refuted, 0, 0, 0), 1, 1, 0);
        let mut stored = entry(&[100], 100 + LAG + 2, true);
        stored.signature = identity(&refuted).0;
        let mut by_signature = gate(stored);
        assert_eq!(judge(&mut by_signature, &hidden), Admission::Exclude);
        let live = by_signature.judge(Some((&hidden, &[])), &hidden, &[], &mut |_| true);
        assert_eq!(live, Admission::Exclude);
        assert_eq!(by_signature.rejections, 2);
        // A live cone behind a new `Split` is not judged again.
        let other = circuit(&[Primitive::Eqz, Primitive::Eqz]);
        let mut refuting = gate(entry(&(105..165).collect::<Vec<_>>(), 165 + LAG, false));
        let split = split_on(&other, 0, 0, 0);
        assert_eq!(judge(&mut refuting, &split), Admission::Exclude);
        let kept = refuting.judge(Some((&other, &[])), &split, &[], &mut |_| true);
        assert_eq!(kept, Admission::Admit);
    }
}

#[cfg(test)]
#[path = "gate_removal_tests.rs"]
mod removal_tests;
