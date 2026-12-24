//! Interactive wake-sleep arm loop, per-port lock tracker and per-seed M6 Phase 1 records
//! (M6 plan §2.1(3), §2.2(1), §3.1, §3.3).
//!
//! [`EpisodeState`] is behaviour-identical to `run_wake_sleep_episode_core`
//! (`structural::sleep`) when every action is `ActionFrame::Passive`, but steps an
//! [`InteractiveNoisyEnvironment`] and is `Clone`, so the `X` control can fork the `P-S(S-A)` twin
//! at its lock tick with byte-identical pre-fork state.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::interactive::{ActionFrame, InteractiveNoisyEnvironment};
use crate::env::interactive_tasks::{M6Generator, M6TaskKind};
use crate::harness::action_tasks::{
    ActionTaskSpec, ConeSignatureTracker, EVAL_CAUSAL_STREAM, FrozenView, LOCK_PROBE_STREAM,
    RolloutOutcome, XSchedule, XTape, eval_tape, frozen_rollout, frozen_rollout_with_env,
    port_is_driven,
};
use crate::harness::m6_eval::{RefutedCone, RolloutEnv, TickAudit, env_fingerprint, replay_cone};
use crate::harness::m6_exclusion::{ExclusionAudit, LivePromotions, price};
use crate::rng::SeedBank;
use crate::structural::growth::effective_diagnostic_window;
use crate::structural::interventions::EvidenceLock;
use crate::structural::interventions::RemovalSiteCounts;
use crate::structural::sleep::{
    SleepSchedule, derived_wake_sleep_windows, verify_epistemic_mdl_conservation,
};
use crate::structural::{ActionMode, ArkheLearner, EconomyConfig, GrowthConfig};
use crate::substrate::WireDelayMode;

/// Streak tracker of one port: `W_diag(k)` consecutive wake ticks on which the port is driven and
/// its prediction equals the **clean** target (observation noise must not break the streak).
///
/// Lifted from `verify_m4c::controls::run_wake_until_lock` (the M4c lock definition, M6 plan
/// §2.1(3)) and made generic over the port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortLockTracker {
    w_diag: usize,
    streak: usize,
    t_lock: Option<u64>,
}

impl PortLockTracker {
    /// Creates a tracker requiring a streak of `w_diag` ticks.
    #[must_use]
    pub const fn new(w_diag: usize) -> Self {
        Self {
            w_diag,
            streak: 0,
            t_lock: None,
        }
    }

    /// Feeds one wake tick; returns `true` on the tick the lock is first established.
    pub fn update(&mut self, tick: u64, port_driven: bool, prediction_matches_clean: bool) -> bool {
        if port_driven && prediction_matches_clean {
            self.streak += 1;
            if self.streak >= self.w_diag && self.t_lock.is_none() {
                self.t_lock = Some(tick);
                return true;
            }
        } else {
            self.streak = 0;
        }
        false
    }

    /// First tick at which the lock was established, if any.
    #[must_use]
    pub const fn t_lock(&self) -> Option<u64> {
        self.t_lock
    }

    /// Whether the current streak is at least `W_diag` (the lock is currently held).
    #[must_use]
    pub const fn holds_lock(&self) -> bool {
        self.streak >= self.w_diag
    }
}

/// Learning arms of the Phase 1 census (plan §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PassiveArm {
    /// `P-W`: wake-only (`SleepSchedule::None`).
    Wake,
    /// `P-S(S-A)`: `ConsistencyOnly` sleep.
    SleepA,
    /// `P-S(S-B)`: `ConsistencyReplay` sleep.
    SleepB,
}

impl PassiveArm {
    /// Sleep schedule of the arm.
    #[must_use]
    pub const fn schedule(self) -> SleepSchedule {
        match self {
            Self::Wake => SleepSchedule::None,
            Self::SleepA => SleepSchedule::ConsistencyOnly,
            Self::SleepB => SleepSchedule::ConsistencyReplay,
        }
    }

    /// Report label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Wake => "P-W",
            Self::SleepA => "P-S(S-A)",
            Self::SleepB => "P-S(S-B)",
        }
    }
}

/// Wake-tick trace captured for equivalence tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WakeTrace {
    /// Predictions per wake tick.
    pub predictions: Vec<Vec<u64>>,
    /// Observed frames per wake tick.
    pub observations: Vec<Vec<u64>>,
    /// Clean frames per wake tick.
    pub clean_frames: Vec<Vec<u64>>,
}

/// Where [`EpisodeState::run`] stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunUntil {
    /// Run the whole episode budget.
    End,
    /// Stop after the iteration in which the evidence trigger (DR #69.2) first locks the target
    /// port (or at the episode end).
    FirstLock,
    /// Stop after the iteration of this wake tick (1-based), sleep segment included.
    Tick(u64),
}

/// Resumable, clonable wake-sleep episode over an interactive environment.
#[derive(Clone)]
pub struct EpisodeState {
    /// The learner under test.
    pub learner: ArkheLearner,
    /// The interactive environment (stepped on wake ticks only).
    pub env: InteractiveNoisyEnvironment<M6Generator>,
    spec: ActionTaskSpec,
    seed: u64,
    budget: TickBudget,
    start_ticks: u64,
    total_ticks: u64,
    w_wake: u64,
    w_sleep: u64,
    schedule: SleepSchedule,
    env_steps: u64,
    wake_in_segment: u64,
    lock: PortLockTracker,
    trigger: EvidenceLock,
    trigger_passive_mismatches: Option<u64>,
    streak_passive_mismatches: Option<u64>,
    signatures: ConeSignatureTracker,
    lock_sensitive: Option<bool>,
    trace: Option<WakeTrace>,
    /// Running hash of every clean and observed frame.
    frames: DefaultHasher,
    /// Wake tick of the first override chosen by the learner's planner.
    first_action_tick: Option<u64>,
    interventional_ticks: u64,
    /// Wake tick at which to take [`Self::state_digest`] besides the first action.
    digest_at: Option<u64>,
    digest: Option<u64>,
    /// Twin's node-eval total, until the planner first spends evals or acts and it replaces the
    /// initial cap for good.
    action_eval_cap: Option<u64>,
    /// First wake tick on which the planner issued a probe or had one refused (DR #71.2).
    first_probe_tick: Option<u64>,
    /// [`Self::state_digest`] on that tick.
    probe_digest: Option<u64>,
    /// Environment and clean frame of each refutation, in the learner's order.
    refuted_states: Vec<(InteractiveNoisyEnvironment<M6Generator>, Vec<u64>)>,
    /// Per-tick telemetry of an audited episode (`None`: nothing is recorded).
    tick_audit: Option<TickAudit>,
}

impl EpisodeState {
    /// Builds a fresh episode of `total_ticks` substrate ticks for `spec` at `seed`.
    ///
    /// `node_eval_cap` is the paired `P-W` episode node-eval total (`R2`): sleep arms are capped
    /// at it exactly as in `run_paired_task_seed`.
    ///
    /// # Errors
    ///
    /// Returns a message if the environment or learner cannot be built.
    pub fn new(
        spec: ActionTaskSpec,
        seed: u64,
        schedule: SleepSchedule,
        total_ticks: u64,
        node_eval_cap: Option<u64>,
    ) -> Result<Self, String> {
        Self::with_consolidation(spec, seed, schedule, total_ticks, node_eval_cap, false)
    }

    /// [`Self::new`] with sleep consolidation (default `ExplorerConfig`) on or off: the
    /// promotion-safety units of DR #70.18.
    ///
    /// # Errors
    ///
    /// As [`Self::new`].
    pub fn with_consolidation(
        spec: ActionTaskSpec,
        seed: u64,
        schedule: SleepSchedule,
        total_ticks: u64,
        node_eval_cap: Option<u64>,
        consolidation: bool,
    ) -> Result<Self, String> {
        let env = spec.build_env(seed)?;
        let econ = EconomyConfig::default();
        let growth = GrowthConfig {
            sleep_schedule: schedule,
            consolidation_enabled: consolidation,
            ..GrowthConfig::default()
        };
        let w_diag = effective_diagnostic_window(spec.width, &growth);
        let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ, &growth);
        // `C4`'s query input has no prediction port (DR #70.12), so its circuit is not square.
        let mut learner = ArkheLearner::new_heterogeneous_with_config(
            vec![spec.width; usize::from(spec.kind.channels())],
            vec![spec.width; usize::from(spec.kind.outputs())],
            WireDelayMode::Combinational,
            econ,
            growth,
            SeedBank::new(seed),
        )
        .map_err(|e| format!("{e:?}"))?;
        // Every arm of a task declares the same action ports.
        learner.declare_action_ports(1);
        let start_ticks = learner.compute_ledger().total_substrate_ticks();
        let start_evals = learner.compute_ledger().total_node_evals();
        let cap_evals = node_eval_cap
            .or(learner.max_episode_node_evals())
            .map(|budget| start_evals.saturating_add(budget));
        learner.set_episode_node_eval_envelope(
            cap_evals,
            Some(start_ticks.saturating_add(total_ticks)),
        );
        Ok(Self {
            learner,
            env,
            spec,
            seed,
            budget: TickBudget::new(u64::MAX),
            start_ticks,
            total_ticks,
            w_wake,
            w_sleep,
            schedule,
            env_steps: 0,
            wake_in_segment: 0,
            lock: PortLockTracker::new(w_diag),
            trigger: EvidenceLock::new(spec.width, w_diag),
            trigger_passive_mismatches: None,
            streak_passive_mismatches: None,
            signatures: ConeSignatureTracker::default(),
            lock_sensitive: None,
            trace: None,
            frames: DefaultHasher::new(),
            first_action_tick: None,
            interventional_ticks: 0,
            digest_at: None,
            digest: None,
            action_eval_cap: None,
            first_probe_tick: None,
            probe_digest: None,
            refuted_states: Vec::new(),
            tick_audit: None,
        })
    }

    /// Enables wake-tick trace capture (equivalence tests).
    pub fn enable_trace(&mut self) {
        self.trace = Some(WakeTrace::default());
    }

    /// Captured trace, if enabled.
    #[must_use]
    pub const fn trace(&self) -> Option<&WakeTrace> {
        self.trace.as_ref()
    }

    /// Wake (environment) ticks executed so far.
    #[must_use]
    pub const fn env_steps(&self) -> u64 {
        self.env_steps
    }

    /// Substrate ticks (wake + sleep) elapsed in this episode.
    #[must_use]
    pub fn elapsed_ticks(&self) -> u64 {
        self.learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(self.start_ticks)
    }

    /// Whether the episode budget is exhausted.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.elapsed_ticks() >= self.total_ticks
    }

    /// Lock tick (wake-tick index, 1-based) of the target port under the evidence trigger
    /// (DR #69.2), if established. `X` forks here.
    #[must_use]
    pub const fn t_lock(&self) -> Option<u64> {
        self.trigger.t_lock()
    }

    /// Lock tick under the clean-target streak rule ([`PortLockTracker`], a census label).
    #[must_use]
    pub const fn t_lock_streak(&self) -> Option<u64> {
        self.lock.t_lock()
    }

    /// Runs wake ticks (and sleep segments per the schedule) until `until`.
    ///
    /// `next_action` receives the generator state before each tick and returns that tick's action;
    /// pass `|_| ActionFrame::Passive` for the passive arms.
    pub fn run(
        &mut self,
        until: RunUntil,
        mut next_action: impl FnMut(&M6Generator) -> ActionFrame,
    ) {
        let channels = usize::from(self.spec.kind.channels());
        let width = self.spec.width;
        let target = self.spec.kind.target_port();
        let input = self.spec.kind.actionable_channel();
        let mut clean = vec![0u64; channels];
        let mut obs = vec![0u64; channels];
        while !self.is_finished() {
            let pred = self.learner.predict(&mut self.budget);
            let active = self.learner.action_mode() != ActionMode::Disabled;
            let action = if active {
                let refused = self.learner.refutation_counters()[3];
                let action = self.plan_under_twin_cap();
                let probed = action.is_active() || self.learner.refutation_counters()[3] > refused;
                if probed && self.first_probe_tick.is_none() {
                    self.first_probe_tick = Some(self.env_steps + 1);
                    self.probe_digest = Some(self.state_digest());
                }
                action
            } else {
                next_action(self.env.generator())
            };
            self.note_action_point(&action);
            self.env.step_frame(&action, &mut clean, &mut obs);
            // `X` stays unmasked (plan §2.2(1)); only the learner's own overrides are declared.
            // A query holds the query input's bit: no port to mask, the `FactBuffer` waits.
            if active && action.is_active() {
                let channel = action.overridden_channel().unwrap_or(input);
                self.learner.mask_intervened_ports(1 << channel);
                self.interventional_ticks += 1;
            }
            clean.hash(&mut self.frames);
            obs.hash(&mut self.frames);
            let _ = self.learner.observe(&obs, &mut self.budget);
            self.env_steps += 1;
            self.wake_in_segment += 1;
            if let Some(audit) = &mut self.tick_audit {
                audit.after_observe(&self.learner, self.env_steps - 1);
            }
            while self.refuted_states.len() < self.learner.refutations().len() {
                self.refuted_states.push((self.env.clone(), clean.clone()));
            }
            if let Some(trace) = &mut self.trace {
                trace.predictions.push(pred.clone());
                trace.observations.push(obs.clone());
                trace.clean_frames.push(clean.clone());
            }

            let t = usize::from(target);
            let driven = port_is_driven(self.learner.editable().circuit(), target);
            let matches = width.normalize(pred[t]) == width.normalize(clean[t]);
            let newly_locked = self.lock.update(self.env_steps, driven, matches);
            self.signatures
                .observe(&self.learner, target, input, self.lock.holds_lock());
            if newly_locked {
                self.streak_passive_mismatches = Some(self.passive_mismatches());
            }
            let learner = &self.learner;
            let newly_triggered = self.trigger.observe(self.env_steps, pred[t], obs[t], || {
                learner.lock_growth_guard(target)
            });
            if newly_triggered {
                self.trigger_passive_mismatches = Some(self.passive_mismatches());
                self.record_lock_probe();
            }

            let remaining = self.total_ticks.saturating_sub(self.elapsed_ticks());
            if remaining == 0 {
                break;
            }
            if self.schedule != SleepSchedule::None && self.wake_in_segment >= self.w_wake {
                self.wake_in_segment = 0;
                if let Some(audit) = &mut self.tick_audit {
                    audit.before_sleep = Some(LivePromotions::of(&self.learner));
                }
                if self.learner.has_eligible_consolidation_trigger_for_sleep() {
                    let _ = self.learner.run_sleep_segment(self.w_sleep.min(remaining));
                } else {
                    self.learner.record_skipped_sleep_segment();
                }
            }
            if until == RunUntil::Tick(self.env_steps)
                || (until == RunUntil::FirstLock && newly_triggered)
            {
                return;
            }
        }
    }

    /// Hash of the frames so far, the circuit and the economy (plan §3.1).
    fn state_digest(&self) -> u64 {
        let mut hasher = self.frames.clone();
        let editable = self.learner.editable();
        format!("{:?}{:?}", editable.circuit(), editable.economy()).hash(&mut hasher);
        hasher.finish()
    }

    /// Plans under the twin's node-eval total, so the first probe is paid out of it. A plan that
    /// neither spends nor acts restores the previous cap.
    fn plan_under_twin_cap(&mut self) -> ActionFrame {
        // The `C1`-`C3` planner rolls inputs forward as outputs, so query tasks have their own.
        let plan = if self.spec.kind.uses_queries() {
            ArkheLearner::plan_query
        } else {
            ArkheLearner::plan_action
        };
        let Some(cap) = self.action_eval_cap else {
            return plan(&mut self.learner);
        };
        let previous = self.learner.max_episode_node_evals();
        let spent = self.learner.compute_ledger().action_query_node_evals;
        let end = Some(self.start_ticks.saturating_add(self.total_ticks));
        self.learner.set_episode_node_eval_envelope(Some(cap), end);
        let action = plan(&mut self.learner);
        if !action.is_active() && self.learner.compute_ledger().action_query_node_evals == spent {
            self.learner.set_episode_node_eval_envelope(previous, end);
        } else {
            self.action_eval_cap = None;
        }
        action
    }

    /// Takes the digest at the first action and at `digest_at`.
    /// Called between `predict` and the environment step of wake tick `env_steps + 1`.
    fn note_action_point(&mut self, action: &ActionFrame) {
        let tick = self.env_steps + 1;
        let first = self.first_action_tick.is_none() && action.is_active();
        let active = self.learner.action_mode() != ActionMode::Disabled;
        if (first && active) || self.digest_at == Some(tick) {
            self.digest = Some(self.state_digest());
        }
        if first && active {
            self.first_action_tick = Some(tick);
        }
    }

    /// Makes this episode an active arm with the given query mode.
    pub fn set_action_mode(&mut self, mode: ActionMode) {
        let channel = self.spec.kind.actionable_channel();
        self.learner
            .set_action_mode(mode, &[channel], self.total_ticks);
    }

    /// Target mismatches of the frozen learner on a passive roll-out from the current tick (the
    /// DR #69.3(b) exactness read; meaningful as such on Clean only).
    fn passive_mismatches(&self) -> u64 {
        let horizon = self.spec.eval_horizon();
        frozen_rollout(
            FrozenView::of(&self.learner),
            &self.env,
            self.spec.kind.target_port(),
            None,
            &vec![ActionFrame::Passive; horizon as usize],
        )
        .target_mismatches
    }

    /// Behavioural sensitivity of the target to `A` on the learner snapshot at the lock tick.
    fn record_lock_probe(&mut self) {
        let kind = self.spec.kind;
        if kind.uses_queries() {
            self.lock_sensitive = Some(false);
            return;
        }
        self.lock_sensitive = Some(self.target_sensitive());
    }

    /// Whether the target of the learner as it stands is behaviourally sensitive to `A`.
    fn target_sensitive(&self) -> bool {
        let kind = self.spec.kind;
        let tape = eval_tape(
            kind,
            self.spec.width,
            self.seed,
            LOCK_PROBE_STREAM,
            self.spec.eval_horizon(),
        );
        let outcome = frozen_rollout(
            FrozenView::of(&self.learner),
            &self.env,
            kind.target_port(),
            Some(kind.actionable_channel()),
            &tape,
        );
        outcome.sensitive_to_input
    }

    /// Whether this passive twin already holds the spurious lock on the target (DR #71.2).
    fn holds_spurious_lock(&self) -> bool {
        self.trigger.t_lock().is_some()
            && (self.spec.kind.uses_queries() || self.target_sensitive())
    }

    /// Every refuted cone with the state it was refuted in and its replay (DR #71.1).
    fn refuted_cones(&self) -> Vec<RefutedCone> {
        let kind = self.spec.kind;
        let tape = eval_tape(
            kind,
            self.spec.width,
            self.seed,
            EVAL_CAUSAL_STREAM,
            self.spec.eval_horizon(),
        );
        let refutations = self.learner.refutations().iter();
        refutations
            .zip(&self.refuted_states)
            .map(|(r, (env, clean))| RefutedCone {
                port: r.port,
                tick: r.tick,
                test_index: r.test_index,
                hypothesis_bits: price(&r.cone, r.port),
                cone: format!("{:?}", r.cone),
                registers: r.cone_registers.clone(),
                env_tick: env.tick(),
                env_state: format!("{:?}", env.generator()),
                clean_frame: clean.clone(),
                replay: replay_cone(
                    &r.cone,
                    &r.cone_registers,
                    r.port,
                    kind.actionable_channel(),
                    env,
                    clean,
                    &tape,
                ),
            })
            .collect()
    }

    /// Freezes the learner (growth, pruning, sleep and actions off) and scores it (plan §3.3).
    #[must_use]
    pub fn finalize(&self, label: &str, wall_seconds: f64) -> ArmRecord {
        let kind = self.spec.kind;
        let width = self.spec.width;
        let horizon = self.spec.eval_horizon();
        let view = FrozenView::of(&self.learner);
        let target = kind.target_port();
        let probe = (!kind.uses_queries()).then_some(kind.actionable_channel());
        // DR #71.3: every arm is scored from one common tick, on the same frames and noise.
        let lag = u64::from(GrowthConfig::default().deepening_max_lag);
        let (registers, prev, env) = view.advanced(&self.env, self.total_ticks + lag + 1);
        let view = view.at(&registers, &prev);
        let (passive, passive_env) = frozen_rollout_with_env(
            view,
            &env,
            target,
            None,
            &vec![ActionFrame::Passive; horizon as usize],
        );
        let tape = eval_tape(kind, width, self.seed, EVAL_CAUSAL_STREAM, horizon);
        let (causal, causal_env) = frozen_rollout_with_env(view, &env, target, probe, &tape);
        let rollout_env = RolloutEnv {
            start: env_fingerprint(&env),
            passive_end: env_fingerprint(&passive_env),
            causal_end: env_fingerprint(&causal_env),
            passive_oracle_mismatches: passive.oracle_mismatches,
            causal_oracle_mismatches: causal.oracle_mismatches,
        };
        let recovered = true_mechanism_recovered(kind, &causal);
        let tel = self.learner.telemetry();
        let cliff = CliffCountersSummary::from(&tel);
        let ledger = self.learner.compute_ledger();
        let l_causal = causal.loss_bits_per_symbol(width);
        let l_oracle = causal.oracle_bits_per_symbol(width);
        ArmRecord {
            arm: label.to_owned(),
            t_lock_b: self.lock.t_lock(),
            t_lock_trigger: self.trigger.t_lock(),
            streak_lock_passive_mismatches: self.streak_passive_mismatches,
            trigger_lock_passive_mismatches: self.trigger_passive_mismatches,
            lock_guard_short_buffer: self.trigger.lock_guard_short_buffer(),
            lock_blocked_by_growth_guard: self.trigger.lock_blocked_by_growth_guard(),
            spurious_locked_pre_action: self.trigger.t_lock().is_some()
                && (kind.uses_queries() || self.lock_sensitive.unwrap_or(false)),
            l_eval_passive: passive.loss_bits_per_symbol(width),
            l_eval_causal: l_causal,
            l_oracle_causal: l_oracle,
            l_oracle_passive: passive.oracle_bits_per_symbol(width),
            causal_regret_vs_oracle: l_causal - l_oracle,
            final_sensitive_to_a: causal.sensitive_to_input,
            true_mechanism_recovered: recovered,
            a_dependent_cone_signatures: self.signatures.distinct(),
            sprout_blocked_max_nodes: cliff.sprout_blocked_max_nodes,
            cliff,
            consolidation_budget_exhausted: self
                .learner
                .consolidation_telemetry()
                .consolidation_budget_exhausted,
            refutation_count: self.learner.refutations().len() as u64,
            wake_ticks: self.env_steps,
            total_node_evals: ledger.total_node_evals(),
            sleep_segments_executed: self.learner.sleep_telemetry().sleep_segments_executed,
            wall_seconds,
            rollout_env,
        }
    }
}

/// Exact true-mechanism criterion of plan §3.3 on the causal roll-out.
#[must_use]
pub const fn true_mechanism_recovered(kind: M6TaskKind, causal: &RolloutOutcome) -> bool {
    match kind {
        M6TaskKind::SpuriousFork | M6TaskKind::SpuriousComparatorPair => {
            !causal.sensitive_to_input && causal.exact_on_clean_inputs
        }
        M6TaskKind::TrueCausalChain => causal.sensitive_to_input && causal.exact_on_clean_inputs,
        M6TaskKind::ActiveQueryTransducer => causal.exact_on_clean_inputs,
    }
}

/// Per-arm record of one `(task, k, regime, seed)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmRecord {
    /// Arm label (`P-W`, `P-S(S-A)`, `P-S(S-B)`, `X-U`, `X-O`, `X-dB`, `X-dB(rot)`, `I`, `I-Rand`).
    pub arm: String,
    /// First tick the target port locked under the clean-target streak rule (census label).
    pub t_lock_b: Option<u64>,
    /// First tick the target port locked under the evidence trigger (DR #69.2).
    pub t_lock_trigger: Option<u64>,
    /// Frozen passive-roll-out mismatches of the learner as it stood at `t_lock_b`.
    pub streak_lock_passive_mismatches: Option<u64>,
    /// Frozen passive-roll-out mismatches of the learner as it stood at `t_lock_trigger`.
    pub trigger_lock_passive_mismatches: Option<u64>,
    /// `lock_guard_short_buffer` of the target port.
    pub lock_guard_short_buffer: u64,
    /// `lock_blocked_by_growth_guard` of the target port.
    pub lock_blocked_by_growth_guard: u64,
    /// Locked at `t_lock_trigger` and (C1-C3) behaviourally sensitive to `A` at that tick (C4: `O` locked).
    pub spurious_locked_pre_action: bool,
    /// Frozen passive loss in bits per symbol on the target.
    pub l_eval_passive: f64,
    /// Frozen causal-roll-out loss in bits per symbol on the target.
    pub l_eval_causal: f64,
    /// Clean-oracle causal loss (noise floor) in bits per symbol.
    pub l_oracle_causal: f64,
    /// Oracle loss on the passive roll-out.
    pub l_oracle_passive: f64,
    /// `l_eval_causal - l_oracle_causal`.
    pub causal_regret_vs_oracle: f64,
    /// Final frozen circuit is behaviourally sensitive to `A` on the causal roll-out.
    pub final_sensitive_to_a: bool,
    /// Plan §3.3 true-mechanism criterion.
    pub true_mechanism_recovered: bool,
    /// Distinct `A`-dependent cone signatures of the target that held a lock (`F4`).
    pub a_dependent_cone_signatures: usize,
    /// Hard compute guardrail counter (`SproutBlockedMaxNodes`, must be 0).
    pub sprout_blocked_max_nodes: u64,
    /// All binding counters of the arm.
    pub cliff: CliffCountersSummary,
    /// Consolidation attempts stopped by the node-eval budget (not part of `cliff`).
    #[serde(default)]
    pub consolidation_budget_exhausted: u64,
    /// Refutations recorded by the learner; a passive arm should have none.
    #[serde(default)]
    pub refutation_count: u64,
    /// Wake (environment) ticks executed.
    pub wake_ticks: u64,
    /// Total raw node evaluations of the episode.
    pub total_node_evals: u64,
    /// Executed sleep segments.
    pub sleep_segments_executed: u64,
    /// Wall-clock seconds spent on the arm (training plus frozen evaluation).
    pub wall_seconds: f64,
    /// Environment states and oracle losses of the frozen roll-outs (DR #71.3).
    pub rollout_env: RolloutEnv,
}

/// All records of one `(task, k, regime, seed)` unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeedRecord {
    /// Task id (`C1`..`C4`).
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Master seed.
    pub seed: u64,
    /// `P-W`, `P-S(S-A)` and `P-S(S-B)` records.
    pub passive_arms: Vec<ArmRecord>,
    /// Trigger lock tick of the `P-S(S-A)` twin at which `X` was forked (`None`: `X` not run, `F3` censored).
    pub x_start: Option<u64>,
    /// One record per `X` schedule run from the fork.
    pub x_arms: Vec<ArmRecord>,
    /// Query tasks only: the rotated and relabelled `X-dB` diagnostic (DR #70.11), same fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_db_rotated: Option<ArmRecord>,
    /// Wall-clock seconds of the whole unit.
    pub wall_seconds: f64,
}

/// Runs one Phase 1 unit: `P-W`, `P-S(S-A)` (forked for `X` at its lock tick) and `P-S(S-B)`.
///
/// # Errors
///
/// Returns a message if an environment or learner cannot be built.
pub fn run_seed_unit(spec: ActionTaskSpec, seed: u64, horizon: u64) -> Result<SeedRecord, String> {
    Ok(run_passive_unit(spec, seed, horizon)?.record)
}

/// A passive unit with what the active arms need from its `P-W` and twin runs.
struct PassiveUnit {
    record: SeedRecord,
    wake_evals: u64,
    twin_substrate_ticks: u64,
}

fn run_passive_unit(spec: ActionTaskSpec, seed: u64, horizon: u64) -> Result<PassiveUnit, String> {
    let unit_start = Instant::now();

    let arm_start = Instant::now();
    let mut wake = EpisodeState::new(spec, seed, SleepSchedule::None, horizon, None)?;
    wake.run(RunUntil::End, |_| ActionFrame::Passive);
    let wake_evals = wake.learner.compute_ledger().total_node_evals();
    let wake_record = wake.finalize(PassiveArm::Wake.label(), arm_start.elapsed().as_secs_f64());

    let arm_start = Instant::now();
    let mut sa = EpisodeState::new(
        spec,
        seed,
        SleepSchedule::ConsistencyOnly,
        horizon,
        Some(wake_evals),
    )?;
    sa.run(RunUntil::FirstLock, |_| ActionFrame::Passive);
    let mut sa_seconds = arm_start.elapsed().as_secs_f64();
    let mut x_arms = Vec::new();
    let mut x_db_rotated = None;
    let x_start = sa.t_lock();
    if x_start.is_some() && !sa.is_finished() {
        let x_arm = |schedule: XSchedule| {
            let start = Instant::now();
            let mut fork = sa.clone();
            let mut tape = XTape::new(schedule, spec.kind, spec.width, SeedBank::new(seed));
            fork.run(RunUntil::End, |g| tape.next_action(g));
            fork.finalize(schedule.label(), start.elapsed().as_secs_f64())
        };
        x_arms.extend(XSchedule::for_kind(spec.kind).iter().map(|&s| x_arm(s)));
        if spec.kind.uses_queries() {
            x_db_rotated = Some(x_arm(XSchedule::DeBruijnRotated));
        }
    }
    let resume = Instant::now();
    sa.run(RunUntil::End, |_| ActionFrame::Passive);
    sa_seconds += resume.elapsed().as_secs_f64();
    let sa_record = sa.finalize(PassiveArm::SleepA.label(), sa_seconds);

    let arm_start = Instant::now();
    let mut sb = EpisodeState::new(
        spec,
        seed,
        SleepSchedule::ConsistencyReplay,
        horizon,
        Some(wake_evals),
    )?;
    sb.run(RunUntil::End, |_| ActionFrame::Passive);
    let sb_record = sb.finalize(
        PassiveArm::SleepB.label(),
        arm_start.elapsed().as_secs_f64(),
    );

    let unit = PassiveUnit {
        record: SeedRecord {
            task: spec.kind.id().to_owned(),
            width_bits: spec.width.bits(),
            regime: spec.regime.label().to_owned(),
            seed,
            passive_arms: vec![wake_record, sa_record, sb_record],
            x_start,
            x_arms,
            x_db_rotated,
            wall_seconds: unit_start.elapsed().as_secs_f64(),
        },
        wake_evals,
        twin_substrate_ticks: sa.elapsed_ticks(),
    };
    // Queries may change the hidden state (`C4`), so only the other families must agree.
    let mismatched = rollout_mismatches(&unit.record, &[]);
    if !spec.kind.uses_queries() && !mismatched.is_empty() {
        return Err(format!(
            "{} seed={seed}: roll-out environment differs on arms {mismatched:?}",
            spec.kind.id()
        ));
    }
    Ok(unit)
}

/// Arms of one unit (passive, `X`, diagnostic and `others`) whose roll-out environment or oracle
/// loss differs from the first arm's (DR #71.3).
#[must_use]
pub fn rollout_mismatches<'a>(unit: &'a SeedRecord, others: &[&'a ArmRecord]) -> Vec<&'a str> {
    let arms = unit.passive_arms.iter().chain(&unit.x_arms);
    let mut arms = arms.chain(&unit.x_db_rotated).chain(others.iter().copied());
    let Some(first) = arms.next() else {
        return Vec::new();
    };
    arms.filter(|a| a.rollout_env != first.rollout_env)
        .map(|a| a.arm.as_str())
        .collect()
}

/// One active arm (`I` or `I-Rand`) of a `(task, k, regime, seed)` unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveRecord {
    /// Frozen evaluation and binding counters.
    pub record: ArmRecord,
    /// Substrate ticks used (wake and sleep); must equal `T`.
    pub substrate_ticks: u64,
    /// Wake tick of the first override or query.
    pub first_action_tick: Option<u64>,
    /// Overridden or queried wake ticks.
    pub interventional_ticks: u64,
    /// Frames, circuit and economy equal the twin's at the first override (`G6.1`).
    pub pre_action_digest_identical: Option<bool>,
    /// `(port, observed tick)` of every refutation.
    pub refutations: Vec<(u16, u64)>,
    /// `refutation_span_unbounded`.
    pub refutation_span_unbounded: u64,
    /// Tests dropped before a verdict because the cone changed.
    pub refutation_cones_lost: u64,
    /// Refuted structures no actuator could remove.
    pub refutation_actuation_failed: u64,
    /// Planner and shadow node evaluations.
    pub action_query_node_evals: u64,
    /// Probes withheld by the paired node-eval cap.
    pub action_query_budget_exhausted: u64,
    /// Counterexample entries stored over all ports (DR #69.6).
    pub counterexamples_stored: u64,
    /// Candidates the exclusion gate refused.
    pub counterexample_rejections: u64,
    /// Entries evicted from a full buffer (must be 0).
    pub counterexample_buffer_evictions: u64,
    /// The subset of `refutation_cones_lost` that only a `Split` edit re-signed.
    pub refutation_cones_lost_split: u64,
    /// `(port, smallest L(H))` over the tests that received an index (DR #69.4).
    pub min_tested_hypothesis_bits: Vec<(u16, f64)>,
    /// Whether any port held the evidence lock.
    pub port_locked: bool,
    /// `I4` error of the MDL flux, bits per symbol (`<= 1e-11`).
    pub flux_mdl_err_bits_per_symbol: f64,
    /// `I4` error of the energy flux, bits per symbol (`<= 1e-11`).
    pub energy_flux_err_bits_per_symbol: f64,
    /// Largest reward given for a masked port or comparator (`G6.1`).
    pub self_intervened_reward_abs_max: f64,
    /// Largest number of live scorers beyond the predicting ports (`G6.1`).
    pub action_port_scored_max: u64,
    /// `(port, observed tick)` of each corroborating verdict.
    pub corroborations: Vec<(u16, u64)>,
    /// Query tasks only: `(port, tests that received an index)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query_tests_started: Vec<(u16, u32)>,
    /// `G6.2` violations of a census arm (promotion units keep theirs in their audit).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub violations: Vec<String>,
    /// Ticks of a census arm at which a port gained structure or a law while an entry waited.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grew_while_waiting: Vec<String>,
    /// Removal edits under the exclusion rule, per site (DR #70.21).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removal_gate: Vec<RemovalSiteCounts>,
    /// First wake tick on which the arm issued a probe or had one refused (DR #71.2).
    pub first_probe_tick: Option<u64>,
    /// Frames, circuit and economy equal the twin's on that tick.
    pub probe_digest_identical: Option<bool>,
    /// The twin already held the spurious lock on the target on that tick (`false`: no tick).
    pub eligible: bool,
    /// `(port, refuted, corroborated)` tests that ended in a verdict.
    pub judgements: Vec<(u16, u64, u64)>,
    /// Every refuted cone, in refutation order.
    pub refuted_cones: Vec<RefutedCone>,
}

/// The `P-S(S-A)` twin with its `I` and `I-Rand` arms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveUnit {
    /// `P-S(S-A)`.
    pub twin: ArmRecord,
    /// Substrate ticks used by the twin; must equal `T`.
    pub twin_substrate_ticks: u64,
    /// `I`.
    pub guided: ActiveRecord,
    /// `I-Rand`, budgeted at `I`'s override count.
    pub random: ActiveRecord,
}

/// Runs the twin and both active arms under equal compute (plan §3.1, §3.2).
///
/// # Errors
///
/// Returns a message if an environment or learner cannot be built.
pub fn run_active_unit(
    spec: ActionTaskSpec,
    seed: u64,
    horizon: u64,
) -> Result<ActiveUnit, String> {
    let mut wake = EpisodeState::new(spec, seed, SleepSchedule::None, horizon, None)?;
    wake.run(RunUntil::End, |_| ActionFrame::Passive);
    let wake_evals = wake.learner.compute_ledger().total_node_evals();
    let schedule = SleepSchedule::ConsistencyOnly;
    let mut twin = EpisodeState::new(spec, seed, schedule, horizon, Some(wake_evals))?;
    twin.run(RunUntil::End, |_| ActionFrame::Passive);
    let twin_record = twin.finalize(PassiveArm::SleepA.label(), 0.0);
    let evals = twin_record.total_node_evals;
    let [guided, random] = run_active_arms(spec, seed, horizon, wake_evals, evals)?;
    Ok(ActiveUnit {
        twin: twin_record,
        twin_substrate_ticks: twin.elapsed_ticks(),
        guided,
        random,
    })
}

/// [`run_seed_unit`] and [`run_active_unit`] of one unit, sharing `P-W` and the twin.
///
/// # Errors
///
/// As [`run_active_unit`].
pub fn run_seed_and_active_unit(
    spec: ActionTaskSpec,
    seed: u64,
    horizon: u64,
    promotion_safety: bool,
) -> Result<(SeedRecord, ActiveUnit, Vec<PromotionRun>), String> {
    let start = Instant::now();
    let PassiveUnit {
        mut record,
        wake_evals,
        twin_substrate_ticks,
    } = run_passive_unit(spec, seed, horizon)?;
    let twin = record
        .passive_arms
        .iter()
        .find(|a| a.arm == PassiveArm::SleepA.label())
        .cloned()
        .ok_or("twin record missing")?;
    let evals = twin.total_node_evals;
    let [guided, random] = run_active_arms(spec, seed, horizon, wake_evals, evals)?;
    // DR #70.18: `C1` and `C2` only.
    let promotes = matches!(
        spec.kind,
        M6TaskKind::SpuriousFork | M6TaskKind::SpuriousComparatorPair
    );
    let promotion = if promotion_safety && promotes {
        run_promotion_unit(spec, seed, horizon, wake_evals)?
    } else {
        Vec::new()
    };
    record.wall_seconds = start.elapsed().as_secs_f64();
    let unit = ActiveUnit {
        twin,
        twin_substrate_ticks,
        guided,
        random,
    };
    Ok((record, unit, promotion))
}

/// `I` and `I-Rand`, capped at the twin's `twin_evals` node evals.
fn run_active_arms(
    spec: ActionTaskSpec,
    seed: u64,
    horizon: u64,
    wake_evals: u64,
    twin_evals: u64,
) -> Result<[ActiveRecord; 2], String> {
    let schedule = SleepSchedule::ConsistencyOnly;
    let fresh = || EpisodeState::new(spec, seed, schedule, horizon, Some(wake_evals));
    let guided = run_active_arm(
        &fresh,
        "I",
        ActionMode::EpistemicGuided,
        None,
        twin_evals,
        None,
    )?;
    let random = run_active_arm(
        &fresh,
        "I-Rand",
        ActionMode::RandomExploratory,
        Some(guided.interventional_ticks),
        twin_evals,
        None,
    )?;
    Ok([guided, random])
}

/// Runs to the horizon, showing `audit` the learner after every wake tick.
fn run_audited(episode: &mut EpisodeState, audit: Option<&mut ExclusionAudit>) {
    let Some(audit) = audit else {
        episode.run(RunUntil::End, |_| ActionFrame::Passive);
        return;
    };
    while !episode.is_finished() {
        let tick = episode.env_steps() + 1;
        episode.run(RunUntil::Tick(tick), |_| ActionFrame::Passive);
        audit.observe(&episode.learner, tick);
        let before_sleep = episode.tick_audit.as_mut();
        let before_sleep = before_sleep.and_then(|a| a.before_sleep.take());
        audit.observe_promotions(before_sleep, &episode.learner);
    }
}

/// One active arm of the episodes `fresh` builds, capped at `twin_evals` node evals. `fresh` also
/// builds the pre-action digest rerun.
fn run_active_arm(
    fresh: &impl Fn() -> Result<EpisodeState, String>,
    label: &str,
    mode: ActionMode,
    budget: Option<u64>,
    twin_evals: u64,
    audit: Option<&mut PromotionAudit>,
) -> Result<ActiveRecord, String> {
    let start = Instant::now();
    let mut arm = fresh()?;
    let spec = arm.spec;
    arm.set_action_mode(mode);
    if let Some(budget) = budget {
        arm.learner.set_action_budget(budget);
    }
    arm.action_eval_cap = Some(twin_evals);
    arm.learner.enable_epistemic_audit();
    arm.tick_audit = Some(TickAudit::default());
    // A census arm is audited too (DR #70.21(7)); the audit only reads the learner.
    let mut census = PromotionAudit::default();
    audit.unwrap_or(&mut census).run(&mut arm);
    let audit = arm
        .learner
        .take_epistemic_audit()
        .ok_or("epistemic audit missing")?;
    let conservation = verify_epistemic_mdl_conservation(&audit, &arm.learner, arm.elapsed_ticks());
    // The twin rerun, for every arm that had a probe tick (refused-only ones included).
    let (mut identical, mut probe_identical, mut eligible) = (None, None, false);
    if let Some(probe_tick) = arm.first_probe_tick {
        let mut again = fresh()?;
        if probe_tick > 1 {
            again.run(RunUntil::Tick(probe_tick - 1), |_| ActionFrame::Passive);
            eligible = again.holds_spurious_lock();
        }
        again.digest_at = Some(probe_tick);
        again.run(RunUntil::Tick(probe_tick), |_| ActionFrame::Passive);
        probe_identical = Some(again.digest == arm.probe_digest);
        if let Some(tick) = arm.first_action_tick {
            if tick != probe_tick {
                again.digest_at = Some(tick);
                again.run(RunUntil::End, |_| ActionFrame::Passive);
            }
            identical = Some(again.digest == arm.digest);
        }
    }
    let [unbounded, lost, failed, withheld] = arm.learner.refutation_counters();
    let [stored, rejected, evicted] = arm.learner.counterexample_counters();
    let removal_gate = arm.learner.removal_gate_counts();
    let tick_audit = arm.tick_audit.take().ok_or("tick audit missing")?;
    let ports = 0..spec.kind.channels();
    let port_locked = ports
        .into_iter()
        .any(|p| arm.learner.port_lock_tick(p).is_some());
    Ok(ActiveRecord {
        record: arm.finalize(label, start.elapsed().as_secs_f64()),
        substrate_ticks: arm.elapsed_ticks(),
        first_action_tick: arm.first_action_tick,
        interventional_ticks: arm.interventional_ticks,
        pre_action_digest_identical: identical,
        refutations: arm
            .learner
            .refutations()
            .iter()
            .map(|r| (r.port, r.tick))
            .collect(),
        refutation_span_unbounded: unbounded,
        refutation_cones_lost: lost,
        refutation_actuation_failed: failed,
        action_query_node_evals: arm.learner.compute_ledger().action_query_node_evals,
        action_query_budget_exhausted: withheld,
        counterexamples_stored: stored,
        counterexample_rejections: rejected,
        counterexample_buffer_evictions: evicted,
        refutation_cones_lost_split: arm.learner.refutation_cones_lost_split(),
        min_tested_hypothesis_bits: arm.learner.min_tested_hypothesis_bits(),
        port_locked,
        flux_mdl_err_bits_per_symbol: conservation.flux_mdl_err_bits_per_symbol,
        energy_flux_err_bits_per_symbol: conservation.energy_flux_err_bits_per_symbol,
        self_intervened_reward_abs_max: conservation.masked_reward_abs_max,
        action_port_scored_max: tick_audit.action_port_scored_max,
        corroborations: tick_audit.corroborations,
        query_tests_started: if spec.kind.uses_queries() {
            arm.learner.tests_started()
        } else {
            Vec::new()
        },
        first_probe_tick: arm.first_probe_tick,
        probe_digest_identical: probe_identical,
        eligible,
        judgements: arm.learner.completed_judgements(),
        refuted_cones: arm.refuted_cones(),
        violations: census.violations,
        grew_while_waiting: census.grew_while_waiting,
        removal_gate,
    })
}

/// Promotion counts of one consolidating arm, with the gate's evaluations and refusals
/// (DR #70.18).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionCounts {
    /// Calls of the promotion evaluator.
    pub promotion_evaluations: u64,
    /// Evaluations with a gate-passing winner.
    pub promotion_evaluations_accepted: u64,
    /// Promotions applied.
    pub promotions_committed: u64,
    /// Calls of the exclusion gate (`0`: not exercised).
    pub gate_calls: u64,
    /// Gate calls with a stored or pending entry on some port.
    pub gate_calls_with_entry: u64,
    /// Gate calls rejected on an excluded law.
    pub gate_rejected_excluded: u64,
    /// Gate calls rejected on a pending entry.
    pub gate_rejected_pending: u64,
    /// Gate calls rejected on an unpaid replay.
    pub gate_rejected_unpaid: u64,
    /// Admitted promotions that did not fit under the node-eval cap.
    pub apply_budget_rejected: u64,
    /// Admitted promotions whose edit failed.
    pub apply_failed: u64,
    /// Consolidation attempts stopped by the node-eval budget.
    pub consolidation_budget_exhausted: u64,
}

impl PromotionCounts {
    fn of(learner: &ArkheLearner) -> Self {
        let t = learner.consolidation_telemetry();
        Self {
            promotion_evaluations: t.promotion_evaluations,
            promotion_evaluations_accepted: t.promotion_evaluations_accepted,
            promotions_committed: t.promotions_committed,
            gate_calls: t.promotion_gate_calls,
            gate_calls_with_entry: t.promotion_gate_calls_with_entry,
            gate_rejected_excluded: t.promotion_gate_rejected_excluded,
            gate_rejected_pending: t.promotion_gate_rejected_pending,
            gate_rejected_unpaid: t.promotion_gate_rejected_unpaid,
            apply_budget_rejected: t.promotion_apply_budget_rejected,
            apply_failed: t.promotion_apply_failed,
            consolidation_budget_exhausted: t.consolidation_budget_exhausted,
        }
    }

    /// `|gate_calls - (committed + excluded + pending + unpaid + refused + failed at apply)|`
    /// (`DR #70.24`(4)). Every term is a counter of its own.
    #[must_use]
    pub const fn unaccounted(&self) -> u64 {
        self.gate_calls.abs_diff(
            self.promotions_committed
                + self.gate_rejected_excluded
                + self.gate_rejected_pending
                + self.gate_rejected_unpaid
                + self.apply_budget_rejected
                + self.apply_failed,
        )
    }
}

/// What the audit of one consolidating arm found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromotionAudit {
    /// Promotion and gate counts.
    pub counts: PromotionCounts,
    /// `G6.2` violations: excluded laws that came back.
    pub violations: Vec<String>,
    /// Ticks at which a port gained structure while an entry waited for its tail.
    pub grew_while_waiting: Vec<String>,
    /// Ticks on which a promotion went live in the circuit.
    pub promotions_seen_live: u64,
    /// Promotions installed, from the learner's append-only archive.
    pub promotions_applied: u64,
    /// Those of them that no committed, paid gate admission covers (`G6.1`).
    pub unpaid_promotions_live: u64,
}

impl PromotionAudit {
    fn run(&mut self, episode: &mut EpisodeState) {
        let mut exclusion = ExclusionAudit::new(&episode.learner);
        episode.tick_audit.get_or_insert_default();
        run_audited(episode, Some(&mut exclusion));
        self.counts = PromotionCounts::of(&episode.learner);
        self.violations = exclusion.violations().to_vec();
        self.grew_while_waiting = exclusion.grew_while_waiting().to_vec();
        (self.promotions_seen_live, self.unpaid_promotions_live) = exclusion.live_promotions();
        self.promotions_applied = exclusion.applied_promotions();
    }
}

/// The consolidating `P-S` twin and `I` arm of one sleep schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromotionRun {
    /// `S-A` or `S-B`.
    pub schedule: String,
    /// The twin.
    pub twin: ArmRecord,
    /// Substrate ticks used by the twin; must equal `T`.
    pub twin_substrate_ticks: u64,
    /// The twin's audit.
    pub twin_audit: PromotionAudit,
    /// `I`.
    pub guided: ActiveRecord,
    /// `I`'s audit.
    pub guided_audit: PromotionAudit,
}

/// Promotion-safety units of one `(task, k, regime, seed)` (DR #70.18): consolidation on in `I`
/// and its twin, under `S-A` and `S-B`, capped at `P-W`'s `wake_evals` as the census twin is.
///
/// # Errors
///
/// Returns a message if an environment or learner cannot be built.
pub fn run_promotion_unit(
    spec: ActionTaskSpec,
    seed: u64,
    horizon: u64,
    wake_evals: u64,
) -> Result<Vec<PromotionRun>, String> {
    let schedules = [
        ("S-A", SleepSchedule::ConsistencyOnly, PassiveArm::SleepA),
        ("S-B", SleepSchedule::ConsistencyReplay, PassiveArm::SleepB),
    ];
    let run = |(name, schedule, twin_arm): (&str, SleepSchedule, PassiveArm)| {
        let cap = Some(wake_evals);
        let fresh = || EpisodeState::with_consolidation(spec, seed, schedule, horizon, cap, true);
        let start = Instant::now();
        let mut twin = fresh()?;
        let mut twin_audit = PromotionAudit::default();
        twin_audit.run(&mut twin);
        let twin_record = twin.finalize(twin_arm.label(), start.elapsed().as_secs_f64());
        let mut guided_audit = PromotionAudit::default();
        let guided = run_active_arm(
            &fresh,
            "I",
            ActionMode::EpistemicGuided,
            None,
            twin_record.total_node_evals,
            Some(&mut guided_audit),
        )?;
        Ok(PromotionRun {
            schedule: name.to_owned(),
            twin: twin_record,
            twin_substrate_ticks: twin.elapsed_ticks(),
            twin_audit,
            guided,
            guided_audit,
        })
    };
    schedules.into_iter().map(run).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::action_tasks::M6Regime;
    use crate::substrate::Width;

    const HORIZON: u64 = 2_000;

    #[test]
    fn a_corroboration_gets_the_tick_of_its_verdict() {
        let spec = ActionTaskSpec {
            kind: M6TaskKind::TrueCausalChain,
            width: Width::new(1).unwrap(),
            regime: M6Regime::Clean,
        };
        let arm = run_active_unit(spec, 0, HORIZON).unwrap().guided;
        assert!(!arm.corroborations.is_empty());
        let total: u64 = arm.judgements.iter().map(|j| j.2).sum();
        assert_eq!(arm.corroborations.len() as u64, total);
        assert!(
            arm.corroborations
                .iter()
                .all(|c| c.1 < arm.record.wake_ticks)
        );
    }

    /// DR #70.21(7): the census audit only reads the learner.
    #[test]
    fn an_active_record_with_the_audit_equals_one_without() {
        let spec = ActionTaskSpec {
            kind: M6TaskKind::SpuriousFork,
            width: Width::new(1).unwrap(),
            regime: M6Regime::Clean,
        };
        let unit = run_active_unit(spec, 0, HORIZON).unwrap();
        let mut wake = EpisodeState::new(spec, 0, SleepSchedule::None, HORIZON, None).unwrap();
        wake.run(RunUntil::End, |_| ActionFrame::Passive);
        let cap = Some(wake.learner.compute_ledger().total_node_evals());
        let arms = [
            (&unit.guided, ActionMode::EpistemicGuided, None),
            (
                &unit.random,
                ActionMode::RandomExploratory,
                Some(unit.guided.interventional_ticks),
            ),
        ];
        for arm in [&unit.guided, &unit.random] {
            assert_eq!(arm.self_intervened_reward_abs_max, 0.0);
            assert_eq!(arm.action_port_scored_max, 0);
            for &(port, _, corroborated) in &arm.judgements {
                let ticks = arm.corroborations.iter().filter(|c| c.0 == port);
                assert_eq!(ticks.count() as u64, corroborated);
            }
            for cone in &arm.refuted_cones {
                let tested = arm.min_tested_hypothesis_bits.iter();
                let (_, least) = tested.clone().find(|b| b.0 == cone.port).unwrap();
                assert!(cone.hypothesis_bits >= *least);
            }
        }
        for (audited, mode, budget) in arms {
            let schedule = SleepSchedule::ConsistencyOnly;
            let mut arm = EpisodeState::new(spec, 0, schedule, HORIZON, cap).unwrap();
            arm.set_action_mode(mode);
            if let Some(budget) = budget {
                arm.learner.set_action_budget(budget);
            }
            arm.action_eval_cap = Some(unit.twin.total_node_evals);
            arm.learner.enable_epistemic_audit();
            run_audited(&mut arm, None);

            let label = audited.record.arm.as_str();
            assert!(!audited.refutations.is_empty(), "{label}");
            let mut record = audited.record.clone();
            record.wall_seconds = 0.0;
            assert_eq!(record, arm.finalize(label, 0.0));
            let refutations: Vec<_> = arm
                .learner
                .refutations()
                .iter()
                .map(|r| (r.port, r.tick))
                .collect();
            assert_eq!(audited.refutations, refutations, "{label}");
            assert_eq!(audited.substrate_ticks, arm.elapsed_ticks(), "{label}");
            assert_eq!(audited.first_action_tick, arm.first_action_tick, "{label}");
            assert_eq!(audited.interventional_ticks, arm.interventional_ticks);
            assert_eq!(
                [
                    audited.counterexamples_stored,
                    audited.counterexample_rejections,
                    audited.counterexample_buffer_evictions,
                ],
                arm.learner.counterexample_counters(),
                "{label}"
            );
            assert_eq!(audited.removal_gate, arm.learner.removal_gate_counts());
        }
    }
}
