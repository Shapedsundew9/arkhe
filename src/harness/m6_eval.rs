//! M6 evaluation telemetry of DR #71: the environment fingerprint of the common roll-out start
//! (71.3) and the noise-free replay of a refuted cone (71.1).

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::harness::m6_exclusion::LivePromotions;
use crate::structural::ArkheLearner;
use serde::{Deserialize, Serialize};

use crate::env::interactive::{ActionFrame, InteractiveNoisyEnvironment};
use crate::env::interactive_tasks::M6Generator;
use crate::structural::growth::port_cone_register_depth;
use crate::structural::interventions::cone_reads;
use crate::substrate::{Circuit, ScalarState, SignalSink};

/// Passive ticks a fingerprint reads ahead, which exposes the state of the noise streams.
const FINGERPRINT_TICKS: usize = 1_024;

/// Environment states and oracle losses of the two frozen roll-outs of one arm. Equal across the
/// arms of a unit unless queries changed the hidden state (`C4`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolloutEnv {
    /// Common start of both roll-outs.
    pub start: u64,
    /// After the passive roll-out.
    pub passive_end: u64,
    /// After the causal roll-out.
    pub causal_end: u64,
    /// Oracle mismatches of the passive roll-out.
    pub passive_oracle_mismatches: u64,
    /// Oracle mismatches of the causal roll-out.
    pub causal_oracle_mismatches: u64,
}

/// Hash of the generator, the tick and the passive frames that follow, without advancing `env`.
#[must_use]
pub fn env_fingerprint(env: &InteractiveNoisyEnvironment<M6Generator>) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{:?}", env.generator()).hash(&mut hasher);
    env.tick().hash(&mut hasher);
    let mut ahead = env.clone();
    let channels = usize::from(env.generator().kind().channels());
    let (mut clean, mut obs) = (vec![0u64; channels], vec![0u64; channels]);
    for _ in 0..FINGERPRINT_TICKS {
        ahead.step_frame(&ActionFrame::Passive, &mut clean, &mut obs);
        clean.hash(&mut hasher);
        obs.hash(&mut hasher);
    }
    hasher.finish()
}

/// Replay of one refuted cone, passively and under the causal tape, over the same ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConeReplay {
    /// Do-ticks: ticks on which a tap of the cone reads an overridden sample.
    pub do_ticks: u64,
    /// Matches on those ticks of the passive branch.
    pub passive_matches: u64,
    /// Matches on those ticks of the causal branch.
    pub do_matches: u64,
    /// The match rate under do(A) is not lower (a tie is wrongful). `None`: unscorable, the
    /// cone has no scored do-tick.
    pub wrongful: Option<bool>,
}

/// Replays `cone` (which drives `port`) noise-free from the state `(registers, env, prev_clean)`:
/// a shared passive warm-up, then one branch passive and one under `tape`, which sets `channel`.
///
/// # Panics
///
/// Panics if `cone` does not compile or `registers` does not fit it.
#[must_use]
pub fn replay_cone(
    cone: &Circuit,
    registers: &[u64],
    port: u16,
    channel: u16,
    env: &InteractiveNoisyEnvironment<M6Generator>,
    prev_clean: &[u64],
    tape: &[ActionFrame],
) -> ConeReplay {
    let roots: Vec<_> = cone
        .edges()
        .iter()
        .filter(|e| e.dst == SignalSink::BoundaryOut(port))
        .map(|e| (e.src, e.hops))
        .collect();
    // A port that the tape sets itself is masked, so it has no scored do-tick.
    let first_lag = cone_reads(cone, &roots)
        .into_iter()
        .flatten()
        .filter(|&(c, _)| c == channel && port != channel)
        .map(|(_, lag)| lag as usize)
        .min();
    let Some(first_lag) = first_lag else {
        return ConeReplay::default();
    };

    let compiled = cone.compile().expect("a refuted cone compiles");
    let mut state = ScalarState::new(&compiled);
    state
        .set_registers(&compiled, registers)
        .expect("registers of the cone");
    let mut env = env.clone();
    let channels = usize::from(env.generator().kind().channels());
    let (mut clean, mut obs) = (vec![0u64; channels], vec![0u64; channels]);
    let mut input = prev_clean.to_vec();
    input.resize(usize::from(compiled.num_inputs()), 0);
    let mut pred = vec![0u64; usize::from(compiled.num_outputs())];
    let width = cone.output_width(port);
    let p = usize::from(port);
    // One tick: whether the cone predicts the clean symbol of the frame `action` produces.
    let mut step = |state: &mut ScalarState,
                    env: &mut InteractiveNoisyEnvironment<M6Generator>,
                    input: &mut Vec<u64>,
                    action: &ActionFrame| {
        state
            .step(&compiled, input, &mut pred)
            .expect("cone replay step");
        env.step_frame(action, &mut clean, &mut obs);
        for (slot, &value) in input.iter_mut().zip(&clean) {
            *slot = value;
        }
        width.normalize(pred[p]) == width.normalize(clean[p])
    };
    for _ in 0..=port_cone_register_depth(cone, port) {
        step(&mut state, &mut env, &mut input, &ActionFrame::Passive);
    }
    let (mut do_state, mut do_env, mut do_input) = (state.clone(), env.clone(), input.clone());
    let mut out = ConeReplay::default();
    for (t, action) in tape.iter().enumerate() {
        let passive = step(&mut state, &mut env, &mut input, &ActionFrame::Passive);
        let causal = step(&mut do_state, &mut do_env, &mut do_input, action);
        if t >= first_lag {
            out.do_ticks += 1;
            out.passive_matches += u64::from(passive);
            out.do_matches += u64::from(causal);
        }
    }
    out.wrongful = (out.do_ticks > 0).then_some(out.do_matches >= out.passive_matches);
    out
}

/// One refuted cone with the state it was refuted in (DR #71.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefutedCone {
    /// Scored port.
    pub port: u16,
    /// Observed tick of the refutation.
    pub tick: u64,
    /// Index of the test on the port.
    pub test_index: u32,
    /// `L(H)` of the refuted law.
    pub hypothesis_bits: f64,
    /// The cone circuit.
    pub cone: String,
    /// Its registers.
    pub registers: Vec<u64>,
    /// Environment tick.
    pub env_tick: u64,
    /// Generator state.
    pub env_state: String,
    /// Clean frame of the refuting tick.
    pub clean_frame: Vec<u64>,
    /// The wrongful-refutation replay.
    pub replay: ConeReplay,
}

/// Nearest-rank percentile `p in (0, 1]` of `xs` (`0.0` when empty).
#[must_use]
pub fn percentile_nearest_rank(xs: &[f64], p: f64) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut sorted = xs.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

/// Per-tick telemetry of an audited episode. It only reads the learner.
#[derive(Clone, Debug, Default)]
pub struct TickAudit {
    /// Largest number of live scorers beyond the predicting ports.
    pub action_port_scored_max: u64,
    /// `(port, observed tick)` of each corroborating verdict.
    pub corroborations: Vec<(u16, u64)>,
    /// Live promotions just before the last sleep segment, until the audit takes them.
    pub before_sleep: Option<LivePromotions>,
    /// Corroborations of each port so far.
    corroborated: Vec<(u16, u64)>,
}

impl TickAudit {
    /// Records the wake tick `tick` that `learner` has just observed.
    pub fn after_observe(&mut self, learner: &ArkheLearner, tick: u64) {
        let editable = learner.editable();
        let predicting = usize::from(editable.circuit().num_outputs());
        let beyond = editable
            .economy()
            .scorers()
            .len()
            .saturating_sub(predicting);
        self.action_port_scored_max = self.action_port_scored_max.max(beyond as u64);
        for (port, _, total) in learner.completed_judgements() {
            let at = self.corroborated.iter().position(|&(p, _)| p == port);
            let at = at.unwrap_or_else(|| {
                self.corroborated.push((port, 0));
                self.corroborated.len() - 1
            });
            for _ in self.corroborated[at].1..total {
                self.corroborations.push((port, tick));
            }
            self.corroborated[at].1 = total;
        }
    }
}
