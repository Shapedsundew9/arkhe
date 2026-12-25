//! M6 task cells, open-loop `X` schedules, frozen evaluators and structural cone signatures
//! (M6 plan §2.2(1), §3.1, §3.3).

use std::collections::BTreeSet;

use rand_chacha::ChaCha8Rng;
use serde::Serialize;

use crate::env::interactive::{ActionFrame, InteractiveNoisyEnvironment};
use crate::env::interactive_tasks::{M6Generator, M6TaskKind};
use crate::env::noise::{symbol_epsilon_for_per_bit_q, uniform_u64_below};
use crate::env::{FiniteStateGenerator, NoiseError, NoiseModel};
use crate::metrics::facts_code_bits;
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::growth::observation_horizon_for_width;
use crate::structural::{ArkheLearner, EconomyConfig, GrowthConfig, port_cone_register_depth};
use crate::substrate::{Circuit, CompiledCircuit, ScalarState, SignalSink, Width};

/// Widths $k$ evaluated by M6 (plan §2.2(2): `k in {1, 2, 4}`).
pub const M6_WIDTH_BITS: [u8; 3] = [1, 2, 4];
/// Matched per-bit substitution rates `q` of the `Noisy` regimes (plan §2.2(2)).
pub const M6_NOISY_PER_BIT_Q: [f64; 2] = [0.01, 0.025];
/// `EvalRollout` stream index of the held-out causal evaluation tape (plan §3.3).
pub const EVAL_CAUSAL_STREAM: u32 = 0;
/// `EvalRollout` stream index of the lock-tick behavioural sensitivity probe tape.
pub const LOCK_PROBE_STREAM: u32 = 1;
/// `InterventionSchedule` arm index of the seeded uniform `X-U` / `X-O` tape.
pub const X_UNIFORM_ARM: u32 = 0;
/// `InterventionSchedule` arm index of the rotation and relabelling of `X-dB` (DR #70.11). `X`
/// owns the low ids.
pub const X_DB_ROTATION_ARM: u32 = 1;

/// Observation-noise regime of a cell (`Clean` or matched per-bit `Noisy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum M6Regime {
    /// Noiseless observations.
    Clean,
    /// Matched per-bit `q = M6_NOISY_PER_BIT_Q[0]`.
    NoisyLow,
    /// Matched per-bit `q = M6_NOISY_PER_BIT_Q[1]`.
    NoisyHigh,
}

impl M6Regime {
    /// All regimes in report order.
    pub const ALL: [Self; 3] = [Self::Clean, Self::NoisyLow, Self::NoisyHigh];

    /// Report label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::NoisyLow => "noisy_q0.01",
            Self::NoisyHigh => "noisy_q0.025",
        }
    }

    /// Per-bit flip probability (`None` for `Clean`).
    #[must_use]
    pub const fn per_bit_q(self) -> Option<f64> {
        match self {
            Self::Clean => None,
            Self::NoisyLow => Some(M6_NOISY_PER_BIT_Q[0]),
            Self::NoisyHigh => Some(M6_NOISY_PER_BIT_Q[1]),
        }
    }
}

/// Cells of a census: the task ids in `tasks`, or by default every task in feasibility mode and
/// `C1`-`C3` in active mode (DR #70.12).
///
/// # Errors
///
/// Returns a message for an unknown task id.
pub fn select_cells(active_mode: bool, tasks: &[String]) -> Result<Vec<ActionTaskSpec>, String> {
    if let Some(bad) = tasks
        .iter()
        .find(|t| !M6TaskKind::ALL.iter().any(|k| k.id() == t.as_str()))
    {
        return Err(format!("unknown --tasks id {bad}: expected C1..C4"));
    }
    Ok(ActionTaskSpec::all_cells()
        .into_iter()
        .filter(|c| {
            if tasks.is_empty() {
                !(active_mode && c.kind.uses_queries())
            } else {
                tasks.iter().any(|t| t == c.kind.id())
            }
        })
        .collect())
}

/// One `(task, k, regime)` cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActionTaskSpec {
    /// Task family.
    pub kind: M6TaskKind,
    /// Symbol width $k$.
    pub width: Width,
    /// Noise regime.
    pub regime: M6Regime,
}

impl ActionTaskSpec {
    /// All `4 x 3 x 3` cells in report order.
    #[must_use]
    pub fn all_cells() -> Vec<Self> {
        let mut cells = Vec::new();
        for kind in M6TaskKind::ALL {
            for bits in M6_WIDTH_BITS {
                for regime in M6Regime::ALL {
                    cells.push(Self {
                        kind,
                        width: Width::new(bits).expect("M6 widths are valid"),
                        regime,
                    });
                }
            }
        }
        cells
    }

    /// Channels observed through noise: every channel except the `C4` query echo `Q`.
    #[must_use]
    pub fn noisy_channels(&self) -> Vec<u16> {
        let skip_query = self
            .kind
            .uses_queries()
            .then_some(self.kind.actionable_channel());
        (0..self.kind.channels())
            .filter(|c| Some(*c) != skip_query)
            .collect()
    }

    /// Declared noise model of the cell.
    ///
    /// # Errors
    ///
    /// Returns an error string if the matched symbol epsilon is invalid.
    pub fn noise_model(&self) -> Result<NoiseModel, String> {
        match self.regime.per_bit_q() {
            None => Ok(NoiseModel::None),
            Some(q) => Ok(NoiseModel::IndependentSubstitution {
                epsilon: symbol_epsilon_for_per_bit_q(q, self.width.bits())?,
                channels: self.noisy_channels(),
            }),
        }
    }

    /// Builds the interactive environment for `seed`.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] if the noise model fails validation.
    pub fn build_env(&self, seed: u64) -> Result<InteractiveNoisyEnvironment<M6Generator>, String> {
        let seeds = SeedBank::new(seed);
        let generator = M6Generator::new(self.kind, self.width, seeds);
        InteractiveNoisyEnvironment::new(generator, self.noise_model()?, seeds)
            .map_err(|e: NoiseError| e.to_string())
    }

    /// Frozen evaluation horizon $T_{\text{eval}} = W_{\text{obs}}(k)$ (plan §3.3).
    #[must_use]
    pub fn eval_horizon(&self) -> u64 {
        observation_horizon_for_width(
            self.width,
            &EconomyConfig::default(),
            &GrowthConfig::default(),
        ) as u64
    }

    /// Cell label `C1/k1/clean`.
    #[must_use]
    pub fn label(&self) -> String {
        format!(
            "{}/k{}/{}",
            self.kind.id(),
            self.width.bits(),
            self.regime.label()
        )
    }
}

/// Open-loop exogenous schedules of the `X` control (plan §2.2(1)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum XSchedule {
    /// Seeded uniform `do(A := a_t)` (or uniform query) every tick.
    Uniform,
    /// The `Uniform` tape restricted to ticks where the planted spurious and true laws differ.
    Oracle,
    /// `C4` de Bruijn query sequence of the derived order [`x_db_order`], repeated.
    DeBruijn,
    /// Diagnostic: `DeBruijn` under a per-seed cyclic rotation and symbol relabelling (DR #70.11).
    /// Not in [`Self::for_kind`], so it enters no `X*` or `F3` summary.
    DeBruijnRotated,
}

impl XSchedule {
    /// Report label (`X-U`, `X-O`, `X-dB`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Uniform => "X-U",
            Self::Oracle => "X-O",
            Self::DeBruijn => "X-dB",
            Self::DeBruijnRotated => "X-dB(rot)",
        }
    }

    /// Schedules defined for `kind` (`C3`: `X-U` only; `C4`: `X-U` and `X-dB`).
    #[must_use]
    pub const fn for_kind(kind: M6TaskKind) -> &'static [Self] {
        match kind {
            M6TaskKind::SpuriousFork | M6TaskKind::SpuriousComparatorPair => {
                &[Self::Uniform, Self::Oracle]
            }
            M6TaskKind::TrueCausalChain => &[Self::Uniform],
            M6TaskKind::ActiveQueryTransducer => &[Self::Uniform, Self::DeBruijn],
        }
    }
}

/// Generates the de Bruijn sequence `B(alphabet, order)` (each length-`order` word once, cyclic).
#[must_use]
pub fn de_bruijn_sequence(alphabet: usize, order: usize) -> Vec<u64> {
    fn db(t: usize, p: usize, n: usize, k: usize, a: &mut [usize], out: &mut Vec<u64>) {
        if t > n {
            if n.is_multiple_of(p) {
                out.extend(a[1..=p].iter().map(|&x| x as u64));
            }
        } else {
            a[t] = a[t - p];
            db(t + 1, p, n, k, a, out);
            for j in (a[t - p] + 1)..k {
                a[t] = j;
                db(t + 1, t, n, k, a, out);
            }
        }
    }
    let mut out = Vec::new();
    let mut a = vec![0usize; alphabet * order + 1];
    db(1, 1, order, alphabet, &mut a, &mut out);
    out
}

/// Derived order of the `X-dB` query sequence (DR #70.1): the least `n` with
/// `2^(k*(n-1)) > max(max_ring_period, deepening_max_lag)`.
#[must_use]
pub fn x_db_order(width: Width, growth: &GrowthConfig) -> usize {
    let bound = growth
        .max_ring_period
        .max(usize::from(growth.deepening_max_lag));
    let mut n = 1;
    while 1usize << (usize::from(width.bits()) * (n - 1)) <= bound {
        n += 1;
    }
    n
}

/// `sequence` rotated cyclically and its symbols `0..alphabet` permuted, both drawn from `rng`.
/// Every cyclic word of any length still occurs as often, under the new names.
fn rotate_and_relabel(sequence: &[u64], alphabet: u64, rng: &mut ChaCha8Rng) -> Vec<u64> {
    let shift = uniform_u64_below(rng, sequence.len() as u64) as usize;
    let mut names: Vec<u64> = (0..alphabet).collect();
    for i in (1..names.len()).rev() {
        names.swap(i, uniform_u64_below(rng, i as u64 + 1) as usize);
    }
    (0..sequence.len())
        .map(|i| names[sequence[(i + shift) % sequence.len()] as usize])
        .collect()
}

/// Stateful open-loop action tape for an `X` schedule.
#[derive(Clone, Debug)]
pub struct XTape {
    schedule: XSchedule,
    kind: M6TaskKind,
    width: Width,
    rng: ChaCha8Rng,
    db: Vec<u64>,
    index: usize,
}

impl XTape {
    /// Creates the tape for `schedule` on `kind` at `width`, seeded from `seeds`.
    #[must_use]
    pub fn new(schedule: XSchedule, kind: M6TaskKind, width: Width, seeds: SeedBank) -> Self {
        let alphabet = 1u64 << width.bits();
        let order_law = || {
            let order = x_db_order(width, &GrowthConfig::default());
            de_bruijn_sequence(alphabet as usize, order)
        };
        let db = match schedule {
            XSchedule::DeBruijn => order_law(),
            XSchedule::DeBruijnRotated => {
                let arm = X_DB_ROTATION_ARM;
                let mut rng = seeds.stream(StreamDomain::InterventionSchedule { arm });
                rotate_and_relabel(&order_law(), alphabet, &mut rng)
            }
            XSchedule::Uniform | XSchedule::Oracle => Vec::new(),
        };
        Self {
            schedule,
            kind,
            width,
            rng: seeds.stream(StreamDomain::InterventionSchedule { arm: X_UNIFORM_ARM }),
            db,
            index: 0,
        }
    }

    /// Next action given the generator state *before* the tick (needed by `X-O` to peek the
    /// passive value of `A`, which is known by construction).
    pub fn next_action(&mut self, generator: &M6Generator) -> ActionFrame {
        let alphabet = 1u64 << self.width.bits();
        let channel = self.kind.actionable_channel();
        match self.schedule {
            XSchedule::DeBruijn | XSchedule::DeBruijnRotated => {
                let q = self.db[self.index % self.db.len()];
                self.index += 1;
                ActionFrame::QuerySymbols(vec![q])
            }
            XSchedule::Uniform | XSchedule::Oracle => {
                let value = uniform_u64_below(&mut self.rng, alphabet);
                if self.kind.uses_queries() {
                    return ActionFrame::QuerySymbols(vec![value]);
                }
                let differs = self.schedule == XSchedule::Uniform
                    || generator.peek_passive_frame()[usize::from(channel)] != value;
                if differs {
                    ActionFrame::ChannelOverride { channel, value }
                } else {
                    ActionFrame::Passive
                }
            }
        }
    }
}

/// Deterministic held-out intervention/query tape of length `len` from `EvalRollout { stream }`.
#[must_use]
pub fn eval_tape(
    kind: M6TaskKind,
    width: Width,
    seed: u64,
    stream: u32,
    len: u64,
) -> Vec<ActionFrame> {
    let mut rng = SeedBank::new(seed).stream(StreamDomain::EvalRollout { stream });
    let alphabet = 1u64 << width.bits();
    (0..len)
        .map(|_| {
            let value = uniform_u64_below(&mut rng, alphabet);
            if kind.uses_queries() {
                ActionFrame::QuerySymbols(vec![value])
            } else {
                ActionFrame::ChannelOverride {
                    channel: kind.actionable_channel(),
                    value,
                }
            }
        })
        .collect()
}

/// Borrowed view of a learner's frozen circuit state (growth, pruning, sleep and actions off).
#[derive(Clone, Copy)]
pub struct FrozenView<'a> {
    circuit: &'a Circuit,
    compiled: &'a CompiledCircuit,
    registers: &'a [u64],
    prev_observed: &'a [u64],
}

impl<'a> FrozenView<'a> {
    /// Freezes the current circuit, registers and previous observed frame of `learner`.
    #[must_use]
    pub fn of(learner: &'a ArkheLearner) -> Self {
        Self {
            circuit: learner.editable().circuit(),
            compiled: learner.editable().compiled(),
            registers: learner.editable().state().registers(),
            prev_observed: learner.prev_observed_frame(),
        }
    }

    /// Wraps an explicit circuit (used by hand-built oracle circuits in tests).
    #[must_use]
    pub const fn from_parts(
        circuit: &'a Circuit,
        compiled: &'a CompiledCircuit,
        registers: &'a [u64],
        prev_observed: &'a [u64],
    ) -> Self {
        Self {
            circuit,
            compiled,
            registers,
            prev_observed,
        }
    }

    /// Advances the frozen circuit and a copy of `env` passively on observed frames, unscored,
    /// to environment tick `until` (DR #71.3). Returns the registers, previous frame and env.
    #[must_use]
    pub fn advanced(
        &self,
        env: &InteractiveNoisyEnvironment<M6Generator>,
        until: u64,
    ) -> (Vec<u64>, Vec<u64>, InteractiveNoisyEnvironment<M6Generator>) {
        let width = self.circuit.width();
        let mut state = ScalarState::new(self.compiled);
        state
            .set_registers(self.compiled, self.registers)
            .expect("valid live registers for frozen advance");
        let mut env = env.clone();
        let mut input = self.prev_observed.to_vec();
        input.resize(usize::from(self.circuit.num_inputs()), 0);
        let mut pred = vec![0u64; usize::from(self.circuit.num_outputs())];
        let channels = usize::from(env.generator().channels());
        let (mut clean, mut obs) = (vec![0u64; channels], vec![0u64; channels]);
        while env.tick() < until {
            state
                .step(self.compiled, &input, &mut pred)
                .expect("frozen step");
            env.step_frame(&ActionFrame::Passive, &mut clean, &mut obs);
            for (dst, &v) in input.iter_mut().zip(obs.iter()) {
                *dst = width.normalize(v);
            }
        }
        (state.registers().to_vec(), input, env)
    }

    /// The same circuit at other registers and another previous frame.
    #[must_use]
    pub const fn at<'b>(self, registers: &'b [u64], prev_observed: &'b [u64]) -> FrozenView<'b>
    where
        'a: 'b,
    {
        FrozenView {
            circuit: self.circuit,
            compiled: self.compiled,
            registers,
            prev_observed,
        }
    }

    /// The frozen circuit.
    #[must_use]
    pub const fn circuit(&self) -> &Circuit {
        self.circuit
    }
}

/// Result of one frozen roll-out (plan §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RolloutOutcome {
    /// Roll-out length in ticks.
    pub ticks: u64,
    /// Frozen-circuit mismatches against the observed target.
    pub target_mismatches: u64,
    /// Clean-oracle mismatches against the observed target (the noise floor).
    pub oracle_mismatches: u64,
    /// Whether the frozen circuit, fed the *clean* frames of the roll-out, predicted the clean
    /// target exactly on every tick from `warmup_ticks` on (mechanism exactness independent of
    /// observation noise). `false` if the warm-up covers the whole tape.
    ///
    /// The warm-up only flushes pre-roll-out state out of an acyclic cone. A self-sustained ring
    /// never flushes its state, so a wrong phase still fails.
    pub exact_on_clean_inputs: bool,
    /// Warm-up $W = d + 1$ (DR #70.6), `d` the register depth of the frozen target cone. Only
    /// `exact_on_clean_inputs` uses it.
    pub warmup_ticks: u64,
    /// Whether the target prediction changes when only the actionable input channel is replaced by
    /// its passive value (`false` when no input channel was probed).
    pub sensitive_to_input: bool,
}

impl RolloutOutcome {
    /// Frozen facts-code loss in bits per symbol on the target.
    #[must_use]
    pub fn loss_bits_per_symbol(&self, width: Width) -> f64 {
        facts_code_bits(width, self.ticks, self.target_mismatches) / self.ticks.max(1) as f64
    }

    /// Clean-oracle loss (noise floor) in bits per symbol on the target.
    #[must_use]
    pub fn oracle_bits_per_symbol(&self, width: Width) -> f64 {
        facts_code_bits(width, self.ticks, self.oracle_mismatches) / self.ticks.max(1) as f64
    }
}

/// Rolls the frozen circuit over `tape` starting from a clone of `env` (the end-of-training state).
///
/// Three frozen states advance together: one fed observed frames (scored on `target`), one fed
/// the same frames except that `probe_input` carries its passive-twin value (behavioural
/// sensitivity, B's own observed history identical), and one fed clean frames (exactness).
#[must_use]
pub fn frozen_rollout(
    view: FrozenView<'_>,
    env: &InteractiveNoisyEnvironment<M6Generator>,
    target: u16,
    probe_input: Option<u16>,
    tape: &[ActionFrame],
) -> RolloutOutcome {
    frozen_rollout_with_env(view, env, target, probe_input, tape).0
}

/// [`frozen_rollout`], also returning the environment as the roll-out left it.
#[must_use]
pub fn frozen_rollout_with_env(
    view: FrozenView<'_>,
    env: &InteractiveNoisyEnvironment<M6Generator>,
    target: u16,
    probe_input: Option<u16>,
    tape: &[ActionFrame],
) -> (RolloutOutcome, InteractiveNoisyEnvironment<M6Generator>) {
    let width = view.circuit.width();
    let num_in = usize::from(view.circuit.num_inputs());
    let num_out = usize::from(view.circuit.num_outputs());
    let channels = usize::from(env.generator().channels());
    let target_idx = usize::from(target);

    let mut st_obs = ScalarState::new(view.compiled);
    let mut st_ref = ScalarState::new(view.compiled);
    let mut st_clean = ScalarState::new(view.compiled);
    for st in [&mut st_obs, &mut st_ref, &mut st_clean] {
        st.set_registers(view.compiled, view.registers)
            .expect("valid live registers for frozen roll-out");
    }
    let mut env_do = env.clone();
    let mut env_twin = env.clone();
    let mut in_obs = view.prev_observed.to_vec();
    in_obs.resize(num_in, 0);
    let mut in_ref = in_obs.clone();
    let mut in_clean = in_obs.clone();
    let (mut pred_obs, mut pred_ref, mut pred_clean) = (
        vec![0u64; num_out],
        vec![0u64; num_out],
        vec![0u64; num_out],
    );
    let (mut clean, mut obs) = (vec![0u64; channels], vec![0u64; channels]);
    let (mut twin_clean, mut twin_obs) = (vec![0u64; channels], vec![0u64; channels]);

    // Step `t` reads the inputs of steps `t-d..=t`; only the step-0 input and the registers
    // predate the roll-out (DR #70.6).
    let warmup = port_cone_register_depth(view.circuit, target) + 1;

    let mut outcome = RolloutOutcome {
        ticks: tape.len() as u64,
        target_mismatches: 0,
        oracle_mismatches: 0,
        exact_on_clean_inputs: warmup < tape.len(),
        warmup_ticks: warmup as u64,
        sensitive_to_input: false,
    };
    for (t, action) in tape.iter().enumerate() {
        st_obs
            .step(view.compiled, &in_obs, &mut pred_obs)
            .expect("frozen step");
        st_clean
            .step(view.compiled, &in_clean, &mut pred_clean)
            .expect("frozen step");
        if probe_input.is_some() {
            st_ref
                .step(view.compiled, &in_ref, &mut pred_ref)
                .expect("frozen step");
        }
        env_do.step_frame(action, &mut clean, &mut obs);
        if probe_input.is_some() {
            env_twin.step_frame(&ActionFrame::Passive, &mut twin_clean, &mut twin_obs);
        }
        let truth_obs = width.normalize(obs[target_idx]);
        if width.normalize(pred_obs[target_idx]) != truth_obs {
            outcome.target_mismatches += 1;
        }
        if width.normalize(clean[target_idx]) != truth_obs {
            outcome.oracle_mismatches += 1;
        }
        if t >= warmup
            && width.normalize(pred_clean[target_idx]) != width.normalize(clean[target_idx])
        {
            outcome.exact_on_clean_inputs = false;
        }
        if probe_input.is_some()
            && width.normalize(pred_ref[target_idx]) != width.normalize(pred_obs[target_idx])
        {
            outcome.sensitive_to_input = true;
        }
        for (dst, &v) in in_obs.iter_mut().zip(obs.iter()) {
            *dst = width.normalize(v);
        }
        for (dst, &v) in in_clean.iter_mut().zip(clean.iter()) {
            *dst = width.normalize(v);
        }
        if let Some(a) = probe_input {
            in_ref.clone_from(&in_obs);
            in_ref[usize::from(a)] = width.normalize(twin_obs[usize::from(a)]);
        }
    }
    (outcome, env_do)
}

/// `true` if some edge drives `BoundaryOut(port)`.
#[must_use]
pub fn port_is_driven(circuit: &Circuit, port: u16) -> bool {
    circuit
        .edges()
        .iter()
        .any(|e| e.dst == SignalSink::BoundaryOut(port))
}

pub use crate::structural::action::cone_signature;

/// Tracks distinct `A`-dependent cone signatures of a port while it holds a lock (`F4`).
#[derive(Clone, Debug, Default)]
pub struct ConeSignatureTracker {
    seen: BTreeSet<String>,
    cached_epoch: Option<u64>,
    cached: Option<String>,
}

impl ConeSignatureTracker {
    /// Records the port's cone signature when `lock_held` and the cone depends on `input`.
    pub fn observe(&mut self, learner: &ArkheLearner, port: u16, input: u16, lock_held: bool) {
        if !lock_held {
            return;
        }
        let epoch = learner.editable().structure_epoch();
        if self.cached_epoch != Some(epoch) {
            self.cached_epoch = Some(epoch);
            self.cached = cone_signature(learner.editable().circuit(), port, input)
                .and_then(|(sig, depends)| depends.then_some(sig));
        }
        if let Some(sig) = &self.cached {
            self.seen.insert(sig.clone());
        }
    }

    /// Number of distinct `A`-dependent signatures that held a lock.
    #[must_use]
    pub fn distinct(&self) -> usize {
        self.seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often each cyclic word of length `n` occurs.
    fn words(sequence: &[u64], n: usize) -> Vec<Vec<u64>> {
        let len = sequence.len();
        let mut words: Vec<Vec<u64>> = (0..len)
            .map(|i| (0..n).map(|j| sequence[(i + j) % len]).collect())
            .collect();
        words.sort();
        words
    }

    #[test]
    fn the_rotated_x_db_tape_keeps_every_word_once() {
        for bits in M6_WIDTH_BITS {
            let width = Width::new(bits).expect("width");
            let n = x_db_order(width, &GrowthConfig::default());
            let tape = |schedule, seed| {
                let kind = M6TaskKind::ActiveQueryTransducer;
                XTape::new(schedule, kind, width, SeedBank::new(seed)).db
            };
            let plain = tape(XSchedule::DeBruijn, 0);
            let mut moved = 0;
            for seed in 0..8 {
                let rotated = tape(XSchedule::DeBruijnRotated, seed);
                assert_eq!(words(&rotated, n), words(&plain, n), "k={bits} seed={seed}");
                moved += u32::from(rotated != plain);
            }
            assert!(moved > 0, "k={bits}");
        }
    }
}
