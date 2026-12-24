//! M6 Phase 2: action ports, override masking, the refutation law and the counterexample buffer.

use arkhe::baselines::{PredictorBaseline, TickBudget};
use arkhe::metrics::circuit_code_bits;
use arkhe::rng::{SeedBank, StreamDomain};
use arkhe::stats::clopper_pearson_lower_bound;
use arkhe::structural::interventions::{
    Counterexample, CounterexampleBuffer, PortTests, RefutationTest, ScoredTick, Verdict,
    hypothesis_span, refutation_lambda, refutation_threshold_bits,
};
use arkhe::structural::{
    ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig, LiveCircuit, SleepSchedule,
    splice_comparator_onto_port, verify_epistemic_mdl_conservation,
};
use arkhe::substrate::{
    Circuit, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};
use rand::{Rng, SeedableRng};

use rand_chacha::ChaCha8Rng;

fn width(k: u8) -> Width {
    Width::new(k).unwrap()
}

fn input(channel: u16) -> SignalSource {
    SignalSource::BoundaryIn(channel)
}

fn output(node: arkhe::substrate::NodeId) -> SignalSource {
    SignalSource::NodeOut { node, port: 0 }
}

/// Two ports, each copying the other channel through a delay, with a comparator on port 1.
fn comparator_learner() -> ArkheLearner {
    let mut c = Circuit::new(width(2), 2, 2, WireDelayMode::Combinational);
    let d0 = c.add_node(Primitive::delay_zero());
    let d1 = c.add_node(Primitive::delay_zero());
    let alt = c.add_node(Primitive::delay_zero());
    c.connect(input(1), SignalSink::NodeIn { node: d0, port: 0 });
    c.connect(output(d0), SignalSink::BoundaryOut(0));
    c.connect(input(0), SignalSink::NodeIn { node: d1, port: 0 });
    c.connect(output(d1), SignalSink::BoundaryOut(1));
    c.connect(output(alt), SignalSink::NodeIn { node: alt, port: 0 });
    let spliced = splice_comparator_onto_port(&mut c, 1, output(alt)).unwrap();
    let econ = EconomyConfig {
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut editable = EditableCircuit::new(c, econ).unwrap();
    editable
        .register_comparator(spliced.sub_node, spliced.eqz_node, 1, 1, 0)
        .unwrap();
    ArkheLearner::from_editable(editable, GrowthConfig::default(), SeedBank::new(0)).unwrap()
}

/// One wake tick with `masked` ports declared overridden.
fn tick(learner: &mut ArkheLearner, t: u64, masked: u64) -> Vec<u64> {
    let mut budget = TickBudget::new(u64::MAX);
    let prediction = learner.predict(&mut budget);
    learner.mask_intervened_ports(masked);
    let frame = [t % 3, (t / 2) % 4];
    let _ = learner.observe(&frame, &mut budget);
    prediction
}

fn scorers(learner: &ArkheLearner) -> Vec<String> {
    let economy = learner.editable().economy();
    economy.scorers().iter().map(|s| format!("{s:?}")).collect()
}

#[test]
fn adv_act_1_a_masked_port_has_no_flux_and_no_null_update() {
    let mut learner = comparator_learner();
    for t in 0..8 {
        tick(&mut learner, t, 0);
    }
    for (t, masked) in [(8u64, 0b10u64), (9, 0b11), (10, 0b01)] {
        let before = scorers(&learner);
        let flux = learner.cumulative_net_flux();
        tick(&mut learner, t, masked);
        let after = scorers(&learner);
        for port in 0..2 {
            assert_eq!(
                before[port] == after[port],
                masked >> port & 1 == 1,
                "tick {t} port {port}"
            );
        }
        if masked == 0b11 {
            assert_eq!(learner.cumulative_net_flux().to_bits(), flux.to_bits());
        }
    }
    // The mask lasts one tick.
    let before = scorers(&learner);
    tick(&mut learner, 11, 0);
    assert!(before.iter().zip(scorers(&learner)).all(|(a, b)| *a != b));
}

/// `out0 = delay(in0)`, plus an action port fed by `in1` when `action`.
fn action_circuit(action: bool) -> Circuit {
    let mut c = Circuit::new(width(2), 2, 1, WireDelayMode::Combinational)
        .with_action_outputs(u16::from(action));
    let d = c.add_node(Primitive::delay_zero());
    c.connect(input(0), SignalSink::NodeIn { node: d, port: 0 });
    c.connect(output(d), SignalSink::BoundaryOut(0));
    if action {
        c.connect(input(1), SignalSink::BoundaryOut(1));
    }
    c
}

#[test]
fn adv_act_2_action_ports_are_never_scored_or_looped_back() {
    let run = |action: bool| {
        let circuit = action_circuit(action);
        let econ = EconomyConfig::default();
        let mut live = LiveCircuit::new(circuit, &[0.0], econ, SeedBank::new(0), 32).unwrap();
        assert_eq!(
            live.economy().scorers().len(),
            1,
            "no scorer for an action port"
        );
        let mut frame = vec![1u64, 3];
        let mut trace = Vec::new();
        for _ in 0..16 {
            let predictions = live.predict(&frame).unwrap();
            assert_eq!(predictions.len(), 1, "predicting ports only");
            live.settle(&[2]).unwrap();
            // Closed loop: predictions drive the inputs they predict.
            frame[..predictions.len()].copy_from_slice(&predictions);
            trace.push(predictions);
        }
        let energies: Vec<u64> = live
            .economy()
            .nodes()
            .iter()
            .map(|n| n.energy.to_bits())
            .collect();
        (trace, energies)
    };
    assert_eq!(run(false), run(true));

    let compiled = action_circuit(true).compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    let mut predictions = [0u64];
    state.step(&compiled, &[1, 3], &mut predictions).unwrap();
    assert_eq!(state.action_values(&compiled), vec![3]);

    let mut beyond = action_circuit(true);
    beyond.connect(input(0), SignalSink::BoundaryOut(2));
    assert!(
        beyond.compile().is_err(),
        "port K_obs + K_act is out of range"
    );
}

#[test]
fn adv_act_3_no_actions_is_the_passive_path_and_old_circuits_load() {
    let (mut plain, mut declared) = (comparator_learner(), comparator_learner());
    let mut budget = TickBudget::new(u64::MAX);
    for t in 0..200 {
        let a = plain.predict(&mut budget);
        let _ = plain.observe(&[t % 3, (t / 2) % 4], &mut budget);
        let b = tick(&mut declared, t, 0);
        assert_eq!(a, b, "tick {t}");
    }
    assert_eq!(plain.editable().circuit(), declared.editable().circuit());
    assert_eq!(scorers(&plain), scorers(&declared));
    assert_eq!(
        plain.cumulative_net_flux().to_bits(),
        declared.cumulative_net_flux().to_bits()
    );

    let old = serde_json::to_string(&action_circuit(false)).unwrap();
    assert!(!old.contains("action_output_count"));
    let loaded: Circuit = serde_json::from_str(&old).unwrap();
    assert_eq!(loaded.action_output_count(), 0);
    let with = serde_json::to_string(&action_circuit(true)).unwrap();
    let loaded: Circuit = serde_json::from_str(&with).unwrap();
    assert_eq!(loaded, action_circuit(true));
}

#[test]
fn adv_act_4_conservation_holds_over_mixed_passive_and_override_ticks() {
    // Ports 1 (the comparator's) and 0 are masked in turn. Replay is checked at every length.
    let mask = |t: u64| [0, 0b10, 0, 0b01, 0b11][(t % 5) as usize];
    for length in 1..=40 {
        let mut learner = comparator_learner();
        learner.enable_epistemic_audit();
        let start = learner.compute_ledger().total_substrate_ticks();
        for t in 0..length {
            tick(&mut learner, t, mask(t));
        }
        assert!(!learner.editable().economy().comparators().is_empty());
        let ticks = learner.compute_ledger().total_substrate_ticks() - start;
        let audit = learner.take_epistemic_audit().unwrap();
        let report = verify_epistemic_mdl_conservation(&audit, &learner, ticks);
        assert!(
            report.flux_mdl_err_bits_per_symbol <= 1e-11
                && report.energy_flux_err_bits_per_symbol <= 1e-11,
            "length {length}: {report:?}"
        );
    }
}

fn bernoulli(rng: &mut ChaCha8Rng, p: f64) -> bool {
    ((rng.next_u64() >> 11) as f64) < p * (1u64 << 53) as f64
}

fn one_wire_cone() -> Circuit {
    let mut c = Circuit::new(width(1), 1, 1, WireDelayMode::Combinational);
    c.connect(input(0), SignalSink::BoundaryOut(0));
    c
}

/// `L(H)` of a one-wire cone in a three-port boundary (7.17 bits): the largest M6 task boundary,
/// hence the strictest false-refutation bound.
fn task_cone_bits() -> f64 {
    let mut c = Circuit::new(width(1), 3, 3, WireDelayMode::Combinational);
    c.connect(input(0), SignalSink::BoundaryOut(2));
    circuit_code_bits(&c, 0)
}

#[test]
fn span_counts_the_lag_between_reads_of_one_channel() {
    // Another channel only: every channel is read once.
    let mut c = Circuit::new(width(1), 2, 2, WireDelayMode::Combinational);
    c.connect(input(0), SignalSink::BoundaryOut(1));
    assert_eq!(hypothesis_span(&c, 1), Some(1));
    // A wire from the target's own channel reads lags 0 and 1.
    assert_eq!(hypothesis_span(&one_wire_cone(), 0), Some(2));
    // Five delays: lags 0 and 6.
    let mut c = Circuit::new(width(1), 1, 1, WireDelayMode::Combinational);
    let mut src = input(0);
    for _ in 0..5 {
        let d = c.add_node(Primitive::delay_zero());
        c.connect(src, SignalSink::NodeIn { node: d, port: 0 });
        src = output(d);
    }
    c.connect(src, SignalSink::BoundaryOut(0));
    assert_eq!(hypothesis_span(&c, 0), Some(7));
    // An autonomous ring reads no channel.
    let mut ring = Circuit::new(width(1), 1, 1, WireDelayMode::Combinational);
    let d = ring.add_node(Primitive::delay_zero());
    ring.connect(output(d), SignalSink::NodeIn { node: d, port: 0 });
    ring.connect(output(d), SignalSink::BoundaryOut(0));
    assert_eq!(hypothesis_span(&ring, 0), Some(1));
    // A loop through a channel read has no finite span, and counts.
    let mut acc = Circuit::new(width(1), 1, 1, WireDelayMode::Combinational);
    let add = acc.add_node(Primitive::Add);
    let d = acc.add_node(Primitive::delay_zero());
    acc.connect(input(0), SignalSink::NodeIn { node: add, port: 0 });
    acc.connect(output(d), SignalSink::NodeIn { node: add, port: 1 });
    acc.connect(output(add), SignalSink::NodeIn { node: d, port: 0 });
    acc.connect(output(add), SignalSink::BoundaryOut(0));
    let mut tests = PortTests::default();
    assert!(tests.start(&acc, 0, 7.0).is_none());
    assert_eq!(tests.refutation_span_unbounded(), 1);
    let first = tests.start(&ring, 0, 7.0).unwrap();
    assert!((first.threshold_bits() - 8.0).abs() < 1e-12, "j = 1");
    let second = tests.start(&ring, 0, 7.0).unwrap();
    assert!((second.threshold_bits() - refutation_threshold_bits(7.0, 2)).abs() < 1e-12);
}

fn scored(tick: u64, intervened: bool, matched: bool) -> ScoredTick {
    ScoredTick {
        tick,
        intervened,
        changes_prediction: intervened,
        matched,
    }
}

#[test]
fn counted_ticks_are_spaced_whatever_their_outcome() {
    let mut test = RefutationTest::new(2.0, 1, 4);
    // Misses between counted ticks are recorded but never counted.
    for t in 0..400 {
        let tick = ScoredTick {
            changes_prediction: false,
            ..scored(t, t % 8 == 4, t % 4 == 0)
        };
        assert_eq!(test.observe(tick), None);
    }
    assert_eq!(test.ticks().len(), 400);
}

#[test]
fn a_law_that_misses_every_probe_is_refuted_after_two_or_three_probes() {
    let l_h = task_cone_bits();
    assert!((l_h - 7.17).abs() < 0.005, "{l_h}");
    for n in [1u16, 2, 3] {
        let mut c = Circuit::new(width(1), n, n, WireDelayMode::Combinational);
        c.connect(input(0), SignalSink::BoundaryOut(n - 1));
        let bits = circuit_code_bits(&c, 0);
        eprintln!("L(H) of a one-wire cone, {n} ports: {bits} bits");
    }
    let threshold = refutation_threshold_bits(l_h, 1);
    for passive in [64u32, 128, 1024] {
        let probes = (1..)
            .find(|&n| refutation_lambda((passive, passive), (0, n)) >= threshold)
            .unwrap();
        assert!((2..=3).contains(&probes), "N_p={passive}: {probes}");
    }
    // Intervention raising the match rate never refutes.
    assert!(refutation_lambda((10, 64), (64, 64)) < 0.0);
    // Exact laws whose changed predictions hold are corroborated, not refuted.
    let mut test = RefutationTest::new(l_h, 1, 1);
    let verdicts: Vec<_> = (0..80)
        .map(|t| test.observe(scored(t, t >= 64, true)))
        .collect();
    assert!(!verdicts.contains(&Some(Verdict::Refuted)));
    assert_eq!(verdicts[79], Some(Verdict::Corroborated));
}

/// Law `y_t = sum_{l=1..reads} x_{t-l}` on one noisy channel: the observation matches iff the noise
/// of the `reads` sampled symbols cancels the noise of the target. The match rate is constant and
/// ticks `reads + 1` apart are independent. Do-ticks are drawn independently of outcomes.
#[test]
fn false_refutation_rate_stays_below_two_to_the_minus_l_h() {
    let l_h = task_cone_bits();
    let bound = (-l_h).exp2();
    let mut rng =
        ChaCha8Rng::from_rng(&mut SeedBank::new(0).stream(StreamDomain::EvalRollout { stream: 0 }));
    let (trials, counted) = (1000usize, 96u64);
    for reads in [1usize, 2, 6] {
        for q in [0.0f64, 0.025, 0.2] {
            let span = reads as u64 + 1;
            let mut false_refutations = 0;
            for _ in 0..trials {
                let mut test = RefutationTest::new(l_h, 1, span as u32);
                let mut noise = vec![false; reads + 1];
                let mut intervened = false;
                for t in 0..counted * span {
                    noise.rotate_right(1);
                    noise[0] = bernoulli(&mut rng, q);
                    if t % span == 0 {
                        intervened = bernoulli(&mut rng, 0.3);
                    }
                    let matched = !noise.iter().fold(false, |a, &b| a ^ b);
                    // Test at every tick.
                    if test.observe(scored(t, intervened, matched)) == Some(Verdict::Refuted) {
                        false_refutations += 1;
                        break;
                    }
                }
            }
            eprintln!("reads={reads} q={q}: {false_refutations}/{trials}");
            if q == 0.0 {
                assert_eq!(false_refutations, 0, "Clean, reads={reads}");
            }
            assert!(
                clopper_pearson_lower_bound(false_refutations, trials, 0.99) <= bound,
                "reads={reads} q={q}: {false_refutations}/{trials} against {bound}"
            );
        }
    }
}

#[test]
fn counterexample_buffer_has_the_derived_capacity_and_bounded_entries() {
    let (economy, growth) = (EconomyConfig::default(), GrowthConfig::default());
    for (k, capacity, w_obs) in [(1u8, 20, 256), (2, 20, 256), (4, 10, 384)] {
        let mut buffer = CounterexampleBuffer::new(width(k), 1280, &economy, &growth);
        assert_eq!(buffer.capacity(), capacity, "k={k}");
        let frames = |n: u64| (0..n).map(|v| vec![v]).collect::<Vec<_>>();
        let entry = Counterexample {
            signature: "in0".to_owned(),
            law: Circuit::new(width(k), 1, 1, WireDelayMode::Combinational),
            test_index: 1,
            ticks: vec![scored(1, false, true), scored(2, true, false)],
            context: frames(1000),
            test_frames: frames(3),
            after_last_probe: frames(1000),
            masks: (0..2003).collect(),
        };
        buffer.push(entry.clone());
        let stored = &buffer.entries()[0];
        assert_eq!(stored.ticks, entry.ticks, "matches and misses");
        assert_eq!(stored.context.len(), w_obs, "k={k}");
        assert_eq!(
            stored.context.last(),
            Some(&vec![999]),
            "newest context kept"
        );
        assert_eq!(stored.after_last_probe, frames(13));
        assert_eq!(stored.masks.len(), w_obs + 3 + 13, "one mask per frame");
        assert_eq!(
            stored.masks[0],
            (1000 - w_obs) as u64,
            "masks trimmed alike"
        );
        for _ in 1..capacity {
            buffer.push(entry.clone());
        }
        assert_eq!(buffer.counterexample_buffer_evictions(), 0);
        buffer.push(entry);
        assert_eq!(buffer.entries().len(), capacity);
        assert_eq!(buffer.counterexample_buffer_evictions(), 1);
    }
}

/// Three ports: a fair random channel 0 and its copies delayed by 2 and 3. Ports 1 and 2 can grow.
struct Chain {
    learner: ArkheLearner,
    history: Vec<[u64; 3]>,
    state: u64,
}

impl Chain {
    fn new() -> Self {
        let learner = ArkheLearner::new(
            width(1),
            3,
            WireDelayMode::Combinational,
            GrowthConfig::default(),
            SeedBank::new(1),
        )
        .unwrap();
        Self {
            learner,
            history: Vec::new(),
            state: 0x2545_F491_4F6C_DD1D,
        }
    }

    fn tick(&mut self, masked: u64) {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        let x = (self.state >> 20) & 1;
        let past = |d: usize| {
            let h = &self.history;
            h.len().checked_sub(d).map_or(0, |i| h[i][0])
        };
        let frame = [x, past(2), past(3)];
        self.history.push(frame);
        let mut budget = TickBudget::new(u64::MAX);
        let _ = self.learner.predict(&mut budget);
        self.learner.mask_intervened_ports(masked);
        let _ = self.learner.observe(&frame, &mut budget);
    }

    fn lag(&self) -> u64 {
        u64::from(GrowthConfig::default().deepening_max_lag)
    }

    fn suspended_ticks(&self) -> Vec<u64> {
        let ports = self.learner.port_states().iter();
        ports
            .map(|p| p.growth_telemetry.masked_port_growth_suspended_ticks)
            .collect()
    }

    fn has_comparator(&self, port: u16) -> bool {
        let comps = self.learner.editable().economy().comparators();
        comps.iter().any(|c| c.target_port == port)
    }
}

#[test]
fn a_masked_port_restarts_its_diagnostics_from_later_ticks() {
    let mut chain = Chain::new();
    for _ in 0..40 {
        chain.tick(0);
    }
    assert!(
        chain
            .learner
            .port_states()
            .iter()
            .any(|p| !p.diagnostic_buffer.truth.is_empty())
    );
    chain.tick(0b010);
    assert!(
        chain.learner.port_states()[1]
            .diagnostic_buffer
            .truth
            .is_empty()
    );
    let unmasked_len = chain.learner.port_states()[2].diagnostic_buffer.truth.len();
    assert!(unmasked_len > 0);
    for later in 1..=20 {
        chain.tick(0);
        let diag = &chain.learner.port_states()[1].diagnostic_buffer;
        assert!(!diag.truth.is_empty() && diag.truth.len() <= later);
        // Buffered ticks are the newest ticks of the true history, so lags index it exactly.
        let start = chain.history.len() - diag.truth.len();
        for (i, (truth, inputs)) in diag.truth.iter().zip(&diag.inputs).enumerate() {
            assert_eq!(truth[..], chain.history[start + i][..]);
            assert_eq!(inputs[..], chain.history[start + i - 1][..]);
        }
    }
}

#[test]
fn a_masked_port_waits_for_the_window_and_the_other_port_completes_growth() {
    let run = |period: Option<u64>| {
        let mut chain = Chain::new();
        let mut first = [None; 3];
        for t in 0..1500 {
            let masked = period.is_some_and(|p| t % p == 0);
            chain.tick(u64::from(masked) << 1);
            for (p, slot) in first.iter_mut().enumerate() {
                if slot.is_none() && chain.learner.port_states()[p].port_sprout_events > 0 {
                    *slot = Some(t);
                }
            }
        }
        (chain, first)
    };
    let horizon = |chain: &Chain| 2 * chain.learner.fact_buffer().capacity() as u64;

    let (free, free_first) = run(None);
    assert!(free_first[1].unwrap() < horizon(&free));
    assert_eq!(free.suspended_ticks(), [0, 0, 0]);
    let telemetry = free.learner.sleep_telemetry();
    assert_eq!(telemetry.fact_buffer_held_ticks, 0);
    assert_eq!(telemetry.fact_buffer_restarts, 0);

    // One mask at tick 0: port 1 grows only once that tick has left `obs_window`.
    let (once, once_first) = run(Some(u64::MAX));
    assert!(once_first[1].unwrap() >= horizon(&once));
    assert!(once.suspended_ticks()[1] >= horizon(&once));

    // Masked often enough to stay suspended: port 2 still completes stages 2 and 3.
    let (often, often_first) = run(Some(100));
    assert_eq!(often_first[1], None);
    assert_eq!(often.suspended_ticks(), [0, 1500, 0]);
    let ports = often.learner.port_states();
    assert_eq!(ports[1].stage2_checks_completed, 0);
    assert!(!ports[1].stage2_exhausted && !ports[1].stage3_exhausted);
    assert!(ports[2].stage2_checks_completed > 0 && often_first[2].is_some());
    assert!(often.has_comparator(2));
}

#[test]
fn no_stored_frame_can_read_an_overridden_sample() {
    let mut chain = Chain::new();
    let lag = chain.lag();
    // The second probe extends the first hold; the third comes after a restart.
    let probes = [200u64, 210, 400];
    let mut held_until = None;
    for t in 0..600u64 {
        chain.tick(u64::from(probes.contains(&t)) << 1);
        if probes.contains(&t) {
            held_until = Some(t + lag + 1);
        }
        let held = held_until.is_some_and(|u| t <= u);
        let buffer = chain.learner.fact_buffer();
        assert_eq!(buffer.is_held(), held, "tick {t}");
        assert_eq!(buffer.has_consistent_tail(0, 1), !held, "tick {t}");
        let start = buffer.start_tick();
        for i in 0..buffer.len() {
            let u = start + i as u64;
            // Tap `tau <= lag` at tick `u` reads frame `u - 1 - tau`.
            assert!(
                probes.iter().all(|&p| u < p || u > p + lag + 1),
                "tick {t}: frame {u}"
            );
            assert_eq!(buffer.frame_at(i).unwrap(), chain.history[u as usize]);
        }
        if start > 0 {
            let before = &chain.history[start as usize - 1];
            assert_eq!(buffer.input_for_frame(0).unwrap(), before);
        }
    }
    let telemetry = chain.learner.sleep_telemetry();
    assert_eq!(telemetry.fact_buffer_restarts, 2);
    assert_eq!(telemetry.fact_buffer_held_ticks, 10 + 2 * (lag + 2));
    eprintln!(
        "3 probes: held {} restarts {} suspended {:?}",
        telemetry.fact_buffer_held_ticks,
        telemetry.fact_buffer_restarts,
        chain.suspended_ticks()
    );
}

#[test]
fn sleep_during_a_hold_and_after_a_restart_conserves_bits() {
    for wake_after_probe in [1u64, 8, 15, 60] {
        let mut learner = comparator_learner();
        learner.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyReplay);
        learner.enable_epistemic_audit();
        let start = learner.compute_ledger().total_substrate_ticks();
        for t in 0..64 {
            tick(&mut learner, t, 0);
        }
        tick(&mut learner, 64, 0b10);
        for t in 0..wake_after_probe {
            tick(&mut learner, 65 + t, 0);
        }
        let restarted = wake_after_probe > 14;
        assert_eq!(learner.fact_buffer().is_held(), !restarted);
        let report = learner.run_sleep_segment(32);
        assert!(report.replay_ticks > 0);
        let ticks = learner.compute_ledger().total_substrate_ticks() - start;
        let audit = learner.take_epistemic_audit().unwrap();
        let report = verify_epistemic_mdl_conservation(&audit, &learner, ticks);
        assert!(
            report.flux_mdl_err_bits_per_symbol <= 1e-11
                && report.energy_flux_err_bits_per_symbol <= 1e-11,
            "{wake_after_probe}: {report:?}"
        );
    }
}
