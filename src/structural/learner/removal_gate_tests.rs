//! One paired fixture per removal site of the exclusion rule on removal edits (DR #70.21).

use super::*;
use crate::structural::ActionMode;
use crate::structural::action::{exclusion_signature, port_cones};
use crate::structural::interventions::{Counterexample, RemovalSiteCounts};
use crate::structural::sleep::SleepSchedule;
use crate::substrate::Circuit;

fn input(channel: u16) -> SignalSource {
    SignalSource::BoundaryIn(channel)
}

fn output(node: NodeId, port: u8) -> SignalSource {
    SignalSource::NodeOut { node, port }
}

fn node(c: &mut Circuit, primitive: Primitive, inputs: &[SignalSource]) -> NodeId {
    let node = c.add_node(primitive);
    for (port, &src) in (0u8..).zip(inputs) {
        c.connect(src, SignalSink::NodeIn { node, port });
    }
    node
}

fn drive(c: &mut Circuit, src: SignalSource, port: u16) {
    c.connect(src, SignalSink::BoundaryOut(port));
}

fn blank() -> Circuit {
    Circuit::new(Width::new(1).unwrap(), 3, 3, WireDelayMode::Combinational)
}

/// The law every entry below holds: port reads channel 0.
fn bare_law(port: u16) -> Circuit {
    let mut c = blank();
    drive(&mut c, input(0), port);
    c
}

fn in0() -> String {
    exclusion_signature(&bare_law(1), &[(input(0), 0)])
}

/// The arm whose removal of its starved (or idle) node leaves `in0`.
#[derive(Clone, Copy, Debug)]
enum Arm {
    /// `Eqz(Eqz(in0))`: a certified passthrough; the inner node is the starved one.
    Passthrough,
    /// `Add(in0, Delay(in1))`: no certificate, so only the prune takes the starved `Delay`.
    Prune,
    /// `Add(in0, D0)` with `D0 = Delay(^0)`: the loop is idle.
    Idle,
}

/// Adds the arm; returns its output and the node to starve.
fn arm(c: &mut Circuit, kind: Arm) -> (SignalSource, NodeId) {
    match kind {
        Arm::Passthrough => {
            let inner = node(c, Primitive::Eqz, &[input(0)]);
            let outer = node(c, Primitive::Eqz, &[output(inner, 0)]);
            (output(outer, 0), inner)
        }
        Arm::Prune => {
            let delay = node(c, Primitive::Delay { init: 0 }, &[input(1)]);
            let add = node(c, Primitive::Add, &[input(0), output(delay, 0)]);
            (output(add, 0), delay)
        }
        Arm::Idle => {
            let delay = c.add_node(Primitive::Delay { init: 0 });
            let fan = node(c, Primitive::Split, &[output(delay, 0)]);
            c.connect(
                output(fan, 0),
                SignalSink::NodeIn {
                    node: delay,
                    port: 0,
                },
            );
            let add = node(c, Primitive::Add, &[input(0), output(fan, 1)]);
            (output(add, 0), delay)
        }
    }
}

/// Port 1 reads the arm; with `shared`, port 2 reads it too through a `Split`.
fn plain(kind: Arm, shared: bool) -> (Circuit, NodeId) {
    let mut c = blank();
    let (src, starve) = arm(&mut c, kind);
    if shared {
        let fan = node(&mut c, Primitive::Split, &[src]);
        drive(&mut c, output(fan, 0), 1);
        drive(&mut c, output(fan, 1), 2);
    } else {
        drive(&mut c, src, 1);
    }
    (c, starve)
}

fn learner(circuit: Circuit, comparator: Option<(NodeId, NodeId)>) -> ArkheLearner {
    let mut editable = EditableCircuit::new(circuit, EconomyConfig::default()).expect("editable");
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

/// Rich and mature everywhere, except that `starve` is out of energy.
fn feed(learner: &mut ArkheLearner, starve: Option<NodeId>) {
    let nodes = learner.editable.economy_mut().nodes_mut();
    for (i, n) in nodes.iter_mut().enumerate() {
        n.juvenile_ticks = 0;
        n.energy = if starve.is_some_and(|s| s.index() == i) {
            -1e6
        } else {
            1e6
        };
    }
}

/// A stored entry; `frames` zero test frames make its replay as long as wanted.
fn store(learner: &mut ArkheLearner, port: u16, signature: String, frames: usize) {
    let state = learner.actions.as_mut().expect("state");
    let buffer = std::sync::Arc::make_mut(&mut state.ports[usize::from(port)].buffer);
    buffer.push(Counterexample {
        signature,
        law: bare_law(port),
        test_index: 1,
        ticks: Vec::new(),
        context: Vec::new(),
        test_frames: vec![vec![0; 3]; frames],
        after_last_probe: Vec::new(),
        masks: vec![0; frames],
    });
}

fn hold_pending(learner: &mut ArkheLearner, port: Option<u16>) {
    let state = learner.actions.as_mut().expect("state");
    state.set_pending_for_test(port, &bare_law(1));
}

/// One Wake tick on which channel 0 reads `x`.
fn tick(learner: &mut ArkheLearner, x: u64, previous: u64) {
    let mut budget = TickBudget::new(1_000_000);
    let _ = learner.predict(&mut budget);
    let _ = learner.observe(&[x, previous, previous], &mut budget);
}

fn channel(t: u64) -> u64 {
    (t.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 61) & 1
}

/// Committed removals of any kind.
fn removals(learner: &ArkheLearner) -> u64 {
    learner.starvation_prune_events
        + learner.idle_prune_events
        + learner.local_excision_events as u64
}

/// Ticks until a removal commits or the gate judges one; `false` if neither happens.
fn run_until_edit(learner: &mut ArkheLearner, ticks: u64) -> bool {
    let before = removals(learner);
    for t in 0..ticks {
        let previous = if t == 0 { 0 } else { channel(t - 1) };
        tick(learner, channel(t), previous);
        if removals(learner) > before || !learner.removal_gate_counts().is_empty() {
            return true;
        }
    }
    false
}

/// Exclusion identities (every `Split` bypassed) of the laws on `port`, with `in0` named.
fn laws(learner: &ArkheLearner, port: u16) -> Vec<String> {
    let circuit = learner.editable.circuit();
    let comparators = learner.editable.economy().comparators();
    let of_port = comparators.iter().filter(|c| c.target_port == port);
    let subs: Vec<NodeId> = of_port.map(|c| c.sub_node).collect();
    port_cones(circuit, &subs, port)
        .iter()
        .map(|(_, roots)| exclusion_signature(circuit, roots))
        .map(|s| if s == in0() { "in0".to_owned() } else { s })
        .collect()
}

fn counts(site: &str, judged: u64, removed: u64, pending: u64, unpaid: u64) -> RemovalSiteCounts {
    RemovalSiteCounts {
        site: site.to_owned(),
        judged,
        remnants_removed: removed,
        deferred_pending: pending,
        removal_gate_unpaid: unpaid,
    }
}

/// Lock evidence, tests started and stored entries of `port`.
fn kept(learner: &ArkheLearner, port: u16) -> (String, u32, usize) {
    let law = &learner.actions.as_ref().expect("state").ports[usize::from(port)];
    let lock = format!("{:?}", law.lock);
    (lock, law.tests_started(), law.buffer.entries().len())
}

/// The wake sites: `(site, arm, whether its node is starved)`.
const WAKE_SITES: [(&str, Arm, bool); 4] = [
    ("wake_starved_passthrough", Arm::Passthrough, true),
    ("wake_starvation_prune", Arm::Prune, true),
    ("wake_idle_prune", Arm::Idle, false),
    ("wake_passthrough", Arm::Passthrough, false),
];

fn wake(kind: Arm, starved: bool, shared: bool) -> ArkheLearner {
    let (circuit, node) = plain(kind, shared);
    let mut learner = learner(circuit, None);
    feed(&mut learner, starved.then_some(node));
    learner
}

#[test]
fn each_wake_site_removes_the_excluded_remnant_on_the_tick_of_the_edit() {
    for (site, kind, starved) in WAKE_SITES {
        let mut free = wake(kind, starved, false);
        let mut held = wake(kind, starved, false);
        store(&mut held, 1, in0(), 0);
        assert!(run_until_edit(&mut free, 600), "{site}: no edit");
        assert!(run_until_edit(&mut held, 600), "{site}: no edit");
        assert_eq!(held.tick, free.tick, "{site}");
        assert_eq!(laws(&free, 1), ["in0"], "{site}");
        assert!(free.removal_gate_counts().is_empty(), "{site}");
        assert_eq!(held.removal_gate_counts(), [counts(site, 1, 1, 0, 0)]);
        assert!(laws(&held, 1).is_empty(), "{site}: {:?}", laws(&held, 1));
        let (lock, tests, entries) = kept(&held, 1);
        assert_eq!(
            (lock, tests),
            (kept(&free, 1).0, kept(&free, 1).1),
            "{site}"
        );
        assert_eq!(entries, 1, "{site}");
    }
}

#[test]
fn a_shared_node_stays_for_the_port_without_an_entry() {
    for (site, kind, starved) in WAKE_SITES {
        let mut one = wake(kind, starved, true);
        store(&mut one, 1, in0(), 0);
        assert!(run_until_edit(&mut one, 600), "{site}: no edit");
        assert!(laws(&one, 1).is_empty(), "{site}: {:?}", laws(&one, 1));
        assert_eq!(laws(&one, 2), ["in0"], "{site}");
        assert_eq!(one.removal_gate_counts(), [counts(site, 1, 1, 0, 0)]);
        let mut both = wake(kind, starved, true);
        store(&mut both, 1, in0(), 0);
        store(&mut both, 2, in0(), 0);
        assert!(run_until_edit(&mut both, 600), "{site}: no edit");
        assert!(laws(&both, 1).is_empty(), "{site}");
        assert!(laws(&both, 2).is_empty(), "{site}: {:?}", laws(&both, 2));
    }
}

#[test]
fn a_pending_entry_defers_each_wake_edit_until_its_tail() {
    for (site, kind, starved) in WAKE_SITES {
        let mut learner = wake(kind, starved, true);
        store(&mut learner, 1, in0(), 0);
        hold_pending(&mut learner, Some(2));
        let before = [laws(&learner, 1), laws(&learner, 2)];
        assert!(run_until_edit(&mut learner, 600), "{site}: not judged");
        assert_eq!([laws(&learner, 1), laws(&learner, 2)], before, "{site}");
        assert_eq!(removals(&learner), 0, "{site}");
        // Every port whose turn tries the edit counts its own deferral.
        let deferred = learner.removal_gate_counts();
        let tries = deferred[0].judged;
        assert!(tries > 0, "{site}");
        assert_eq!(deferred, [counts(site, tries, 0, tries, 0)]);
        hold_pending(&mut learner, None);
        // The next tick tries again.
        tick(&mut learner, 1, 0);
        assert!(removals(&learner) > 0, "{site}");
        assert!(laws(&learner, 1).is_empty(), "{site}");
    }
}

#[test]
fn an_unpaid_replay_defers_each_wake_edit_and_is_counted() {
    for (site, kind, starved) in WAKE_SITES {
        let mut free = wake(kind, starved, true);
        assert!(run_until_edit(&mut free, 600), "{site}: no edit");
        let mut learner = wake(kind, starved, true);
        for t in 0..free.tick - 1 {
            let previous = if t == 0 { 0 } else { channel(t - 1) };
            tick(&mut learner, channel(t), previous);
        }
        // Not a signature match, and a replay longer than what the envelope has left.
        store(&mut learner, 1, "other".to_owned(), 5_000);
        let cap = learner.raw_total_node_evals() + 3_000;
        learner.episode_node_eval_envelope = Some((cap, None));
        let before = [laws(&learner, 1), laws(&learner, 2)];
        let removed = removals(&learner);
        let last = free.tick - 1;
        let previous = if last == 0 { 0 } else { channel(last - 1) };
        tick(&mut learner, channel(last), previous);
        assert_eq!([laws(&learner, 1), laws(&learner, 2)], before, "{site}");
        assert_eq!(removals(&learner), removed, "{site}");
        let counted = learner.removal_gate_counts();
        let tries = counted[0].judged;
        assert!(tries > 0, "{site}");
        assert_eq!(counted, [counts(site, tries, 0, 0, tries)]);
    }
}

/// A comparator on port 1 over the arm and `Eqz(in1)`; the arm's node starves.
fn compared(kind: Arm) -> ArkheLearner {
    let mut c = blank();
    let (primary, starve) = arm(&mut c, kind);
    let fan = node(&mut c, Primitive::Split, &[primary]);
    drive(&mut c, output(fan, 0), 1);
    let alt = node(&mut c, Primitive::Eqz, &[input(2)]);
    let sub = node(&mut c, Primitive::Sub, &[output(fan, 1), output(alt, 0)]);
    let eqz = node(&mut c, Primitive::Eqz, &[output(sub, 0)]);
    let mut learner = learner(c, Some((sub, eqz)));
    feed(&mut learner, Some(starve));
    learner
}

/// One sleep starvation pass with the primary arm at fault.
fn sleep_pass(learner: &mut ArkheLearner) {
    let grounded = vec![true; 3];
    let mut composed: Vec<Option<NodeId>> = (0..learner.editable.circuit().node_count())
        .map(|i| Some(NodeId(i as u32)))
        .collect();
    let (mut edited, mut minority, mut excisions, mut voided) = (false, 0, 0, 0.0);
    let (mut suspended, mut at_fault) = (vec![false], vec![true]);
    let (mut segment, mut escrowed, mut dropped) = (vec![0], vec![Vec::new()], Vec::new());
    learner.process_sleep_starvation_excisions(&mut SleepLoopState {
        grounded_channels: &grounded,
        schedule: SleepSchedule::ConsistencyOnly,
        consensus_thr: 1,
        composed_old_to_new: &mut composed,
        sleep_edited: &mut edited,
        minority_routes_pruned: &mut minority,
        starvation_excisions: &mut excisions,
        is_suspended: &mut suspended,
        r5a_primary_at_fault: &mut at_fault,
        segment_loopback_disagreements: &mut segment,
        escrowed_by_comp: &mut escrowed,
        dropped_escrow_ids: &mut dropped,
        voided_agreement_flux_bits: &mut voided,
    });
}

const SLEEP_SITES: [(&str, Arm); 2] = [
    ("sleep_starved_passthrough", Arm::Passthrough),
    ("sleep_starved_prune", Arm::Prune),
];

#[test]
fn each_sleep_site_removes_the_excluded_comparator_arm() {
    for (site, kind) in SLEEP_SITES {
        let mut free = compared(kind);
        sleep_pass(&mut free);
        assert_eq!(laws(&free, 1).len(), 2, "{site}: {:?}", laws(&free, 1));
        assert!(laws(&free, 1).iter().any(|l| l == "in0"), "{site}");
        assert!(free.removal_gate_counts().is_empty(), "{site}");
        let mut held = compared(kind);
        store(&mut held, 1, in0(), 0);
        let before = kept(&held, 1);
        sleep_pass(&mut held);
        assert_eq!(held.removal_gate_counts(), [counts(site, 1, 1, 0, 0)]);
        assert!(!laws(&held, 1).iter().any(|l| l == "in0"), "{site}");
        assert_eq!(laws(&held, 1).len(), 1, "{site}");
        assert_eq!(kept(&held, 1), before, "{site}");
    }
}

#[test]
fn a_pending_entry_or_an_unpaid_replay_defers_each_sleep_edit_once() {
    for (site, kind) in SLEEP_SITES {
        let mut waiting = compared(kind);
        store(&mut waiting, 1, in0(), 0);
        hold_pending(&mut waiting, Some(1));
        let before = waiting.editable.circuit().clone();
        sleep_pass(&mut waiting);
        assert_eq!(waiting.editable.circuit(), &before, "{site}");
        assert_eq!(waiting.removal_gate_counts(), [counts(site, 1, 0, 1, 0)]);
        hold_pending(&mut waiting, None);
        sleep_pass(&mut waiting);
        assert!(!laws(&waiting, 1).iter().any(|l| l == "in0"), "{site}");
        let mut poor = compared(kind);
        store(&mut poor, 1, "other".to_owned(), 5_000);
        poor.episode_node_eval_envelope = Some((3_000, None));
        sleep_pass(&mut poor);
        assert_eq!(poor.editable.circuit(), &before, "{site}");
        assert_eq!(poor.removal_gate_counts(), [counts(site, 1, 0, 0, 1)]);
    }
}

/// The two split-preserving sites cannot produce a remnant: the bypass rewires the kept sinks to
/// the `Split`'s own source, which no identity sees, and every reader of a removed node is removed
/// with it. So a surviving cone is a cone the port held before, and the gate judges nothing.
#[test]
fn the_split_preserving_sites_leave_no_new_law() {
    let build = || {
        let mut c = blank();
        let fan = node(&mut c, Primitive::Split, &[input(0)]);
        drive(&mut c, output(fan, 0), 1);
        let reader = node(&mut c, Primitive::Eqz, &[output(fan, 1)]);
        drive(&mut c, output(reader, 0), 2);
        (c, fan, reader)
    };
    let (circuit, fan, reader) = build();
    let mut learner = learner(circuit, None);
    feed(&mut learner, None);
    let nodes = learner.editable.economy_mut().nodes_mut();
    nodes[fan.index()].energy = -1e6;
    nodes[reader.index()].energy = -1e6;
    store(&mut learner, 1, in0(), 0);
    store(&mut learner, 2, in0(), 0);
    assert!(run_until_edit(&mut learner, 1));
    assert_eq!(learner.editable.circuit().node_count(), 0);
    assert_eq!(laws(&learner, 1), ["in0"]);
    assert!(laws(&learner, 2).is_empty());
    assert!(learner.removal_gate_counts().is_empty());
}

// DR #70.21 A5: these edits need no gate because they leave no law the port did not hold.

/// A comparator on port 1 over two different arms; ports 0 and 2 read the inner node and the
/// alternative arm.
fn tapped() -> ArkheLearner {
    let mut c = blank();
    let inner = node(&mut c, Primitive::Eqz, &[input(0)]);
    let shared = node(&mut c, Primitive::Split, &[output(inner, 0)]);
    let delay = node(&mut c, Primitive::Delay { init: 0 }, &[output(shared, 0)]);
    let fan = node(&mut c, Primitive::Split, &[output(delay, 0)]);
    drive(&mut c, output(fan, 0), 1);
    let alt = node(&mut c, Primitive::Eqz, &[output(shared, 1)]);
    let tap = node(&mut c, Primitive::Split, &[output(alt, 0)]);
    drive(&mut c, output(tap, 0), 2);
    let sub = node(&mut c, Primitive::Sub, &[output(fan, 1), output(tap, 1)]);
    let eqz = node(&mut c, Primitive::Eqz, &[output(sub, 0)]);
    let mut learner = learner(c, Some((sub, eqz)));
    feed(&mut learner, None);
    learner
}

fn all_laws(learner: &ArkheLearner) -> Vec<Vec<String>> {
    (0..3).map(|port| laws(learner, port)).collect()
}

fn assert_no_new_law(before: &[Vec<String>], learner: &ArkheLearner, what: &str) {
    for (port, (old, new)) in before.iter().zip(all_laws(learner)).enumerate() {
        for law in new {
            assert!(old.contains(&law), "{what}: port {port} gained {law}");
        }
    }
}

#[test]
fn a_comparator_excision_leaves_a_subset_of_the_laws() {
    for prune_primary in [false, true] {
        let mut learner = tapped();
        let before = all_laws(&learner);
        assert_eq!(before[1].len(), 2);
        assert!(
            learner
                .excise_port_comparator_with_map(0, prune_primary)
                .is_some()
        );
        assert_eq!(laws(&learner, 1).len(), 1, "{prune_primary}");
        assert_no_new_law(&before, &learner, "excision");
    }
}

#[test]
fn a_handoff_leaves_a_subset_of_the_laws() {
    let mut learner = tapped();
    let before = all_laws(&learner);
    assert!(learner.perform_comparator_handoff(0));
    assert_no_new_law(&before, &learner, "handoff");
}

#[test]
fn the_refutation_actuator_leaves_a_subset_of_the_laws() {
    for port in [1, 2] {
        let count = laws(&tapped(), port).len();
        assert!(count > 0);
        for arm in 0..count {
            let mut learner = tapped();
            let before = all_laws(&learner);
            let mut law = learner.actions.as_ref().expect("state").ports[usize::from(port)].clone();
            let circuit = learner.editable.circuit();
            law.sync(
                circuit,
                learner.editable.economy().comparators(),
                port,
                true,
            );
            let signature = law.hypotheses[arm].signature.clone();
            assert!(
                learner
                    .actuate_refutation_with_map(port, &signature)
                    .is_some()
            );
            assert!(laws(&learner, port).len() < count, "port {port} arm {arm}");
            assert_no_new_law(&before, &learner, "actuator");
        }
    }
}

#[test]
fn a_sprout_changes_no_law_on_another_port() {
    let mut seen = 0;
    for seed in 0..4 {
        let circuit = Circuit::new(Width::new(2).unwrap(), 3, 3, WireDelayMode::Combinational);
        let editable = EditableCircuit::new(circuit, EconomyConfig::default()).expect("editable");
        let mut learner =
            ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(seed))
                .expect("learner");
        learner.set_action_mode(ActionMode::EpistemicGuided, &[], 2_000);
        let mut frames = vec![[0u64; 3]; 2];
        for t in 2..2_000u64 {
            let x = (t
                .wrapping_add(seed * 7919)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                >> 40)
                & 3;
            let last = frames[frames.len() - 1][0];
            let older = frames[frames.len() - 2][0];
            let frame = [x, (last + 1) & 3, (last + older) & 3];
            frames.push(frame);
            let before = all_laws(&learner);
            let (sprouts, removed) = (learner.sprout_events, removals(&learner));
            let other = |l: &ArkheLearner| (l.driver_handoff_events, l.disagreement_prune_events);
            let others = other(&learner);
            let mut budget = TickBudget::new(1_000_000);
            let _ = learner.predict(&mut budget);
            let _ = learner.observe(&frame, &mut budget);
            let grown = learner.sprout_events - sprouts;
            // A sprout that splices a comparator is one of them: it judges its own port too.
            let quiet = removals(&learner) == removed && other(&learner) == others;
            if grown == 0 || !quiet {
                continue;
            }
            let after = all_laws(&learner);
            let changed = (0..3).filter(|&p| before[p] != after[p]).count() as u64;
            assert!(
                changed <= grown,
                "seed {seed} tick {t}: {before:?} -> {after:?}"
            );
            seen += grown;
        }
    }
    println!("sprouts checked: {seen}");
    assert!(seen >= 10, "{seen}");
}
