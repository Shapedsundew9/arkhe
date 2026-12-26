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
    /// Wake structural search, Stage 1 and Stage 2.
    SearchPass1,
    /// Wake structural search, Stage 3.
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
}

/// Number of phases.
pub const PHASES: usize = 11;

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
