//! Opt-in exclusive phase timer (M7a census C1). Telemetry only.
//!
//! Entering an inner phase stops the outer one, so the per-phase times of one thread never
//! overlap. While the clock is off a guard costs one flag check. Each thread adds into its own
//! atomics; [`snapshot`] sums them over every thread that ever used the clock, so read it after
//! the workers have been joined.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// Timed phases of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Live substrate step of a wake tick.
    LiveStep,
    /// Counterfactual sensitivity snapshot (wake, sleep and replay).
    Sensitivity,
    /// Causal ancestry assembly (wake, sleep and replay).
    Ancestry,
    /// Wake structural search, Stage 1 and Stage 2: what no entry below takes.
    SearchPass1,
    /// Wake structural search, the Stage 3 pass: what no entry below takes.
    SearchPass2,
    /// Replay loops.
    Replay,
    /// Sleep segment.
    Sleep,
    /// E-graph consolidation.
    Egraph,
    /// Evidence lock law.
    Lock,
    /// Action planner.
    Planner,
    /// Rest of the wake call.
    OtherWake,
    /// Stage 1 and 2: idle, ring-identity and pass-through excision.
    SearchExcision,
    /// Stage 1 and 2: sprouting up to the reactive lag.
    SearchShortLag,
    /// Stage 1 and 2: comparator handoff and delay ring.
    SearchRing,
    /// Stage 1 and 2: deeper lag bands and the deeper-lag probe.
    SearchDeepLag,
    /// Stage 1 and 2: macro candidate screen.
    SearchMacro,
    /// Stage 1 and 2: commit of the accepted proposal.
    SearchCommit,
    /// Stage 1 and 2: node evaluation outside the timed replay loops, with its scoring.
    SearchNodeEval,
    /// Stage 3: redundancy proposal.
    SearchStage3,
    /// Stage 3: macro candidate screen.
    SearchStage3Macro,
    /// Stage 3: commit of the accepted proposal.
    SearchStage3Commit,
    /// Stage 3: node evaluation outside the timed replay loops, with its scoring.
    SearchStage3NodeEval,
}

/// A part of the search that has its own entry. It is timed only inside a search pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPart {
    /// Excision (Stage 1 and 2 only).
    Excision,
    /// Short-lag sprouting (Stage 1 and 2 only).
    ShortLag,
    /// Comparator handoff and ring (Stage 1 and 2 only).
    Ring,
    /// Deeper lag bands (Stage 1 and 2 only).
    DeepLag,
    /// Macro search.
    Macro,
    /// Commit.
    Commit,
    /// Node evaluation.
    NodeEval,
}

impl SearchPart {
    /// The entry of this part inside `outer`; `None` if `outer` is not a search phase.
    const fn phase_in(self, outer: Phase) -> Option<Phase> {
        use Phase as P;
        match outer {
            P::SearchPass1
            | P::SearchExcision
            | P::SearchShortLag
            | P::SearchRing
            | P::SearchDeepLag
            | P::SearchMacro
            | P::SearchCommit
            | P::SearchNodeEval => Some(match self {
                Self::Excision => P::SearchExcision,
                Self::ShortLag => P::SearchShortLag,
                Self::Ring => P::SearchRing,
                Self::DeepLag => P::SearchDeepLag,
                Self::Macro => P::SearchMacro,
                Self::Commit => P::SearchCommit,
                Self::NodeEval => P::SearchNodeEval,
            }),
            P::SearchPass2
            | P::SearchStage3
            | P::SearchStage3Macro
            | P::SearchStage3Commit
            | P::SearchStage3NodeEval => match self {
                Self::Macro => Some(P::SearchStage3Macro),
                Self::Commit => Some(P::SearchStage3Commit),
                Self::NodeEval => Some(P::SearchStage3NodeEval),
                Self::Excision | Self::ShortLag | Self::Ring | Self::DeepLag => None,
            },
            _ => None,
        }
    }
}

/// Number of phases.
pub const PHASES: usize = 22;

impl Phase {
    /// Every phase, in slot order.
    pub const ALL: [Self; PHASES] = [
        Self::LiveStep,
        Self::Sensitivity,
        Self::Ancestry,
        Self::SearchPass1,
        Self::SearchPass2,
        Self::Replay,
        Self::Sleep,
        Self::Egraph,
        Self::Lock,
        Self::Planner,
        Self::OtherWake,
        Self::SearchExcision,
        Self::SearchShortLag,
        Self::SearchRing,
        Self::SearchDeepLag,
        Self::SearchMacro,
        Self::SearchCommit,
        Self::SearchNodeEval,
        Self::SearchStage3,
        Self::SearchStage3Macro,
        Self::SearchStage3Commit,
        Self::SearchStage3NodeEval,
    ];

    /// Report key.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LiveStep => "live_step",
            Self::Sensitivity => "sensitivity_snapshot",
            Self::Ancestry => "ancestry",
            Self::SearchPass1 => "search_pass1",
            Self::SearchPass2 => "search_pass2",
            Self::Replay => "replay",
            Self::Sleep => "sleep",
            Self::Egraph => "egraph",
            Self::Lock => "lock",
            Self::Planner => "planner",
            Self::OtherWake => "other_wake",
            Self::SearchExcision => "search_excision",
            Self::SearchShortLag => "search_short_lag",
            Self::SearchRing => "search_ring",
            Self::SearchDeepLag => "search_deep_lag",
            Self::SearchMacro => "search_macro",
            Self::SearchCommit => "search_commit",
            Self::SearchNodeEval => "search_node_eval",
            Self::SearchStage3 => "search_stage3",
            Self::SearchStage3Macro => "search_stage3_macro",
            Self::SearchStage3Commit => "search_stage3_commit",
            Self::SearchStage3NodeEval => "search_stage3_node_eval",
        }
    }
}

/// Nanoseconds and entry counts per phase, indexed like [`Phase::ALL`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseTotals {
    /// Exclusive nanoseconds.
    pub nanos: [u64; PHASES],
    /// Times the phase was entered.
    pub entries: [u64; PHASES],
}

#[derive(Default)]
struct Slots {
    nanos: [AtomicU64; PHASES],
    entries: [AtomicU64; PHASES],
}

impl Slots {
    fn add_to(&self, totals: &mut PhaseTotals) {
        for i in 0..PHASES {
            totals.nanos[i] += self.nanos[i].load(Ordering::Relaxed);
            totals.entries[i] += self.entries[i].load(Ordering::Relaxed);
        }
    }
}

struct Local {
    slots: Arc<Slots>,
    stack: Vec<Phase>,
    last: Instant,
}

impl Local {
    fn charge(&mut self) {
        let now = Instant::now();
        if let Some(&top) = self.stack.last() {
            let ns = u64::try_from((now - self.last).as_nanos()).unwrap_or(u64::MAX);
            self.slots.nanos[top as usize].fetch_add(ns, Ordering::Relaxed);
        }
        self.last = now;
    }
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static THREADS: Mutex<Vec<Arc<Slots>>> = Mutex::new(Vec::new());

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

/// Turns the clock on or off for the whole process.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Leaves the phase it entered when dropped.
#[must_use = "the phase ends when the guard is dropped"]
pub struct Guard(bool);

/// Enters `phase` on this thread.
#[inline]
pub fn enter(phase: Phase) -> Guard {
    if !ENABLED.load(Ordering::Relaxed) {
        return Guard(false);
    }
    push(phase);
    Guard(true)
}

/// Enters the entry of `part` that belongs to the current search pass. Outside a search pass, for
/// example in a replay loop or in sleep, nothing changes.
#[inline]
pub fn enter_search(part: SearchPart) -> Guard {
    if !ENABLED.load(Ordering::Relaxed) {
        return Guard(false);
    }
    let outer = LOCAL.with_borrow(|slot| slot.as_ref().and_then(|l| l.stack.last().copied()));
    match outer.and_then(|outer| part.phase_in(outer)) {
        Some(phase) => {
            push(phase);
            Guard(true)
        }
        None => Guard(false),
    }
}

/// Runs `f` inside the entry of `part`, as [`enter_search`] chooses it.
#[inline]
pub fn in_search<T>(part: SearchPart, f: impl FnOnce() -> T) -> T {
    let _guard = enter_search(part);
    f()
}

/// [`enter_search`] for node evaluation that is outside the timed replay loops.
#[inline]
pub(crate) fn enter_node_eval() -> Guard {
    enter_search(SearchPart::NodeEval)
}

static REUSE_SAVED: AtomicU64 = AtomicU64::new(0);

/// Counts node evaluations that exact sensitivity reuse saved, while the clock is on.
#[inline]
pub(crate) fn count_saved(node_evals: u64) {
    if ENABLED.load(Ordering::Relaxed) {
        REUSE_SAVED.fetch_add(node_evals, Ordering::Relaxed);
    }
}

/// Total of [`count_saved`] since the process started.
#[must_use]
pub fn saved_node_evals() -> u64 {
    REUSE_SAVED.load(Ordering::Relaxed)
}

static CALL_SKIPPED: AtomicU64 = AtomicU64::new(0);

/// Counts node evaluations of macro call members that sensitivity charged and skipped, on live and
/// simulated ticks, while the clock is on.
#[inline]
pub(crate) fn count_skipped(node_evals: u64) {
    if ENABLED.load(Ordering::Relaxed) {
        CALL_SKIPPED.fetch_add(node_evals, Ordering::Relaxed);
    }
}

/// Total of [`count_skipped`] since the process started.
#[must_use]
pub fn skipped_node_evals() -> u64 {
    CALL_SKIPPED.load(Ordering::Relaxed)
}

/// Runs `f` inside `phase`.
#[inline]
pub fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
    let _guard = enter(phase);
    f()
}

fn push(phase: Phase) {
    LOCAL.with_borrow_mut(|slot| {
        let local = slot.get_or_insert_with(|| {
            let slots = Arc::new(Slots::default());
            THREADS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Arc::clone(&slots));
            Local {
                slots,
                stack: Vec::with_capacity(8),
                last: Instant::now(),
            }
        });
        local.charge();
        local.stack.push(phase);
        local.slots.entries[phase as usize].fetch_add(1, Ordering::Relaxed);
    });
}

impl Drop for Guard {
    #[inline]
    fn drop(&mut self) {
        if self.0 {
            LOCAL.with_borrow_mut(|slot| {
                if let Some(local) = slot {
                    local.charge();
                    local.stack.pop();
                }
            });
        }
    }
}

/// Totals over every thread since the process started.
#[must_use]
pub fn snapshot() -> PhaseTotals {
    let mut totals = PhaseTotals::default();
    for slots in THREADS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
    {
        slots.add_to(&mut totals);
    }
    totals
}
