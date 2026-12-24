//! Milestone 6 interactive task families `C1`-`C4` over $\mathbb{Z}_{2^k}$ (M6 plan §2.1, §3.1).
//!
//! Every family is a deterministic [`InteractiveGenerator`]; `ActionFrame::Passive` reproduces the
//! passive stream bit-for-bit. Periodic latent sequences are the motif class already solved
//! passively in `m2a` (`MultiChannelPeriodicGenerator`, `verify_m2a`): a period
//! `P in [MIN_PATTERN_PERIOD, MAX_PATTERN_PERIOD]` (the default ring search bounds, so the
//! learner's delay-ring proposer covers it, but independent of them, DR #69.7) with a pattern drawn
//! from `StreamDomain::GeneratorInit` that has at least two distinct symbols. Exogenous drivers reuse the M4c witness LFSR ([`step_lfsr`]).
//!
//! - `C1` [`M6TaskKind::SpuriousFork`]: `A(t) = U(t)`, `B(t+1) = U(t)`; spurious `B(t+1) = A(t)`.
//! - `C2` [`M6TaskKind::SpuriousComparatorPair`]: `A(t) = C(t-1)`, `B(t+1) = g(C(t-1))`; spurious
//!   `g(A(t))` (lag 1, support `{A}`) vs true `g(C(t-1))` (lag 2, support `{C}`).
//! - `C3` [`M6TaskKind::TrueCausalChain`]: `A(t+1) = h(C(t))`, `B(t+1) = g(A(t))`; `A -> B` is real.
//! - `C4` [`M6TaskKind::ActiveQueryTransducer`]: `O(t+1) = s(t) + q_t` over a hidden periodic `s`.

use serde::Serialize;

use crate::env::generator::{FiniteStateGenerator, FiniteStateSpec, SpecExportError};
use crate::env::interactive::{ActionFrame, InteractiveGenerator};
use crate::env::noise::uniform_u64_below;
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::growth::SMALL_CONST_CANDIDATE_CAP;
use crate::substrate::Width;

/// Exogenous-driver LFSR length in bits (the M4c witness driver `lfsr0`, `verify_m4c::controls`).
const LFSR_BITS: u32 = 7;
/// Exogenous-driver LFSR feedback tap mask (the M4c witness driver `lfsr0`).
const LFSR_TAP_MASK: u32 = 0b000_0001;
/// Exogenous-driver LFSR initial state (the M4c witness driver `lfsr0`).
const LFSR_INITIAL_STATE: u32 = 0b101_1011;

/// Multiplier of the affine map `g(x) = G_MUL * x + G_ADD` (`C2`, `C3`): the identity slope.
pub const G_MUL: u64 = 1;
/// Offset of the affine map `g`: the smallest nonzero literal, which the learner's motif
/// generator enumerates unconditionally (`b <= SMALL_CONST_CANDIDATE_CAP`), so `g` lies in the
/// passively expressible `AddConst` motif class.
pub const G_ADD: u64 = 1;
/// Multiplier of the `C3` parent map `h(x) = H_MUL * x + H_ADD` (identity).
///
/// With `h` the identity the `C3` passive stream is bit-identical to `C2`'s, so `C2` and `C3`
/// differ only in their response to `do(A)`: the cleanest specificity control.
pub const H_MUL: u64 = 1;
/// Offset of the `C3` parent map `h`.
pub const H_ADD: u64 = 0;

const _: () = assert!(G_ADD <= SMALL_CONST_CANDIDATE_CAP);
const _: () = assert!(
    G_MUL & 1 == 1,
    "g must stay invertible so the laws are distinguishable"
);

/// Applies the affine map `g` of `C2`/`C3` in $\mathbb{Z}_{2^k}$.
#[must_use]
pub const fn law_g(width: Width, x: u64) -> u64 {
    width.add(width.mul(G_MUL, x), G_ADD)
}

/// Applies the affine parent map `h` of `C3` in $\mathbb{Z}_{2^k}$.
#[must_use]
pub const fn law_h(width: Width, x: u64) -> u64 {
    width.add(width.mul(H_MUL, x), H_ADD)
}

/// One bit of the exogenous LFSR (`verify_m4c` witness driver), advancing `state`.
///
/// Lifted verbatim from `verify_m4c::controls` so every M4c/M6 exogenous driver shares one LFSR.
pub(crate) fn step_lfsr(state: &mut u32, bits: u32, mask: u32) -> u64 {
    let feedback = (*state >> (bits - 1)) & 1;
    let tap = ((*state & mask).count_ones()) & 1;
    *state = ((*state << 1) | (feedback ^ tap)) & ((1u32 << bits) - 1);
    if *state == 0 {
        *state = 1;
    }
    u64::from(*state & 1)
}

/// The four M6 interactive task families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum M6TaskKind {
    /// `C1`: hidden periodic `U` with `A(t) = U(t)`, `B(t+1) = U(t)`.
    SpuriousFork,
    /// `C2`: exogenous `C`, `A(t) = C(t-1)`, `B(t+1) = g(C(t-1))`.
    SpuriousComparatorPair,
    /// `C3`: `A(t+1) = h(C(t))`, `B(t+1) = g(A(t))` (true `A -> B`).
    TrueCausalChain,
    /// `C4`: query-conditioned transducer over a hidden periodic state.
    ActiveQueryTransducer,
}

impl M6TaskKind {
    /// All families in report order.
    pub const ALL: [Self; 4] = [
        Self::SpuriousFork,
        Self::SpuriousComparatorPair,
        Self::TrueCausalChain,
        Self::ActiveQueryTransducer,
    ];

    /// Short report identifier (`C1`..`C4`).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::SpuriousFork => "C1",
            Self::SpuriousComparatorPair => "C2",
            Self::TrueCausalChain => "C3",
            Self::ActiveQueryTransducer => "C4",
        }
    }

    /// Number of boundary channels $K$.
    #[must_use]
    pub const fn channels(self) -> u16 {
        match self {
            Self::SpuriousFork | Self::ActiveQueryTransducer => 2,
            Self::SpuriousComparatorPair | Self::TrueCausalChain => 3,
        }
    }

    /// Prediction ports. `C4` scores only `O`; its query echo `Q` is an input without a port.
    #[must_use]
    pub const fn outputs(self) -> u16 {
        match self {
            Self::ActiveQueryTransducer => 1,
            _ => self.channels(),
        }
    }

    /// Scored target channel `B` (`C4`: the output `O`).
    #[must_use]
    pub const fn target_port(self) -> u16 {
        match self {
            Self::ActiveQueryTransducer => 0,
            Self::SpuriousFork => 1,
            Self::SpuriousComparatorPair | Self::TrueCausalChain => 2,
        }
    }

    /// Actionable channel `A` (`C4`: the query input `Q`, `>= outputs()`, DR #70.12).
    #[must_use]
    pub const fn actionable_channel(self) -> u16 {
        match self {
            Self::SpuriousFork => 0,
            Self::ActiveQueryTransducer | Self::SpuriousComparatorPair | Self::TrueCausalChain => 1,
        }
    }

    /// Whether planted spurious and true laws disagree on `B` at known ticks (`X-O` defined).
    #[must_use]
    pub const fn has_oracle_schedule(self) -> bool {
        matches!(self, Self::SpuriousFork | Self::SpuriousComparatorPair)
    }

    /// Whether the family plants a spurious `A -> B` theory (`F1`/`F2` confounding applies).
    #[must_use]
    pub const fn plants_spurious_theory(self) -> bool {
        matches!(self, Self::SpuriousFork | Self::SpuriousComparatorPair)
    }

    /// Whether actions are `QuerySymbols` (`C4`) rather than `ChannelOverride`.
    #[must_use]
    pub const fn uses_queries(self) -> bool {
        matches!(self, Self::ActiveQueryTransducer)
    }
}

/// Smallest latent pattern period `P`. A generator constant, independent of the learner's ring
/// search bounds (DR #69.7).
pub const MIN_PATTERN_PERIOD: u64 = 2;
/// Largest latent pattern period `P` (DR #69.7).
pub const MAX_PATTERN_PERIOD: u64 = 6;

/// Periodic latent pattern with period `P in [MIN_PATTERN_PERIOD, MAX_PATTERN_PERIOD]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicPattern {
    symbols: Vec<u64>,
}

impl PeriodicPattern {
    /// Draws the period and pattern from `StreamDomain::GeneratorInit` with `>= 2` distinct symbols.
    #[must_use]
    pub fn draw(width: Width, seeds: SeedBank) -> Self {
        let (lo, hi) = (MIN_PATTERN_PERIOD, MAX_PATTERN_PERIOD);
        let mut rng = seeds.stream(StreamDomain::GeneratorInit);
        let period = lo + uniform_u64_below(&mut rng, hi - lo + 1);
        let mut symbols: Vec<u64> = (0..period)
            .map(|_| {
                width.normalize(uniform_u64_below(
                    &mut rng,
                    width.mask().saturating_add(1).max(1),
                ))
            })
            .collect();
        if symbols.iter().all(|&s| s == symbols[0]) {
            let last = symbols.len() - 1;
            symbols[last] = width.add(symbols[0], 1);
        }
        Self { symbols }
    }

    /// Nominal period `P`.
    #[must_use]
    pub fn period(&self) -> usize {
        self.symbols.len()
    }

    /// Symbols of one period.
    #[must_use]
    pub fn symbols(&self) -> &[u64] {
        &self.symbols
    }

    /// Symbol at tick `t` (`pattern[t mod P]`).
    #[must_use]
    pub fn at(&self, t: u64) -> u64 {
        self.symbols[(t % self.symbols.len() as u64) as usize]
    }

    /// Smallest period of the cyclic pattern (`>= 2` because the pattern has `>= 2` distinct symbols).
    #[must_use]
    pub fn minimal_period(&self) -> usize {
        let p = self.symbols.len();
        (1..=p)
            .find(|&d| {
                p.is_multiple_of(d) && (0..p).all(|i| self.symbols[i] == self.symbols[(i + d) % p])
            })
            .unwrap_or(p)
    }
}

/// `k`-bit exogenous word driver built from the shared LFSR.
#[derive(Clone, Copy, Debug)]
struct LfsrWordDriver {
    state: u32,
}

impl LfsrWordDriver {
    const fn new() -> Self {
        Self {
            state: LFSR_INITIAL_STATE,
        }
    }

    fn next_word(&mut self, width: Width) -> u64 {
        (0..u32::from(width.bits())).fold(0u64, |word, j| {
            word | (step_lfsr(&mut self.state, LFSR_BITS, LFSR_TAP_MASK) << j)
        })
    }
}

/// Applies an optional `ChannelOverride` to `out` and returns the (normalised) emitted value.
fn apply_override(width: Width, action: &ActionFrame, channel: u16, natural: u64) -> u64 {
    match action {
        ActionFrame::ChannelOverride { channel: c, value } if *c == channel => {
            width.normalize(*value)
        }
        _ => natural,
    }
}

fn check_action(action: &ActionFrame, channels: u16, name: &str, queries: bool) {
    match action {
        ActionFrame::Passive => {}
        ActionFrame::ChannelOverride { channel, .. } => {
            assert!(
                !queries,
                "{name}: ChannelOverride is not defined (query task)"
            );
            assert!(
                *channel < channels,
                "{name}: override channel {channel} out of range"
            );
        }
        ActionFrame::QuerySymbols(q) => {
            assert!(
                queries && q.len() == 1,
                "{name}: expects exactly one query symbol"
            );
        }
    }
}

fn unexported(estimated_states: u128) -> Result<FiniteStateSpec, SpecExportError> {
    Err(SpecExportError::StateSpaceTooLarge {
        estimated_states,
        limit: 0,
    })
}

/// `C1`: hidden periodic `U`; `A(t) = U(t)`, `B(t) = U(t-1)` (so `B(t+1) = U(t)`).
#[derive(Clone, Debug)]
pub struct SpuriousForkGenerator {
    width: Width,
    pattern: PeriodicPattern,
    tick: u64,
}

impl SpuriousForkGenerator {
    fn step(&mut self, action: &ActionFrame, out: &mut [u64]) {
        check_action(action, 2, "m6_c1_spurious_fork", false);
        let p = self.pattern.period() as u64;
        let a = apply_override(self.width, action, 0, self.pattern.at(self.tick));
        let b = apply_override(self.width, action, 1, self.pattern.at(self.tick + p - 1));
        out[0] = a;
        out[1] = b;
        self.tick += 1;
    }
}

/// `C2`: exogenous `C`; `A(t) = C(t-1)`, `B(t) = g(C(t-2))` (so `B(t+1) = g(C(t-1))`).
#[derive(Clone, Debug)]
pub struct ComparatorPairGenerator {
    width: Width,
    lfsr: LfsrWordDriver,
    /// `[C(t-1), C(t-2)]` as emitted.
    c_hist: [u64; 2],
}

impl ComparatorPairGenerator {
    fn step(&mut self, action: &ActionFrame, out: &mut [u64]) {
        check_action(action, 3, "m6_c2_comparator_pair", false);
        let natural_c = self.lfsr.next_word(self.width);
        let c = apply_override(self.width, action, 0, natural_c);
        out[0] = c;
        out[1] = apply_override(self.width, action, 1, self.c_hist[0]);
        out[2] = apply_override(self.width, action, 2, law_g(self.width, self.c_hist[1]));
        self.c_hist = [c, self.c_hist[0]];
    }
}

/// `C3`: exogenous `C`; `A(t) = h(C(t-1))`, `B(t) = g(A(t-1))` with the *emitted* `A` feeding `B`.
#[derive(Clone, Debug)]
pub struct CausalChainGenerator {
    width: Width,
    lfsr: LfsrWordDriver,
    c_prev: u64,
    a_prev: u64,
}

impl CausalChainGenerator {
    fn step(&mut self, action: &ActionFrame, out: &mut [u64]) {
        check_action(action, 3, "m6_c3_causal_chain", false);
        let natural_c = self.lfsr.next_word(self.width);
        let c = apply_override(self.width, action, 0, natural_c);
        let a = apply_override(self.width, action, 1, law_h(self.width, self.c_prev));
        let b = apply_override(self.width, action, 2, law_g(self.width, self.a_prev));
        out[0] = c;
        out[1] = a;
        out[2] = b;
        self.c_prev = c;
        self.a_prev = a;
    }
}

/// `C4`: emits `[O, Q]`; `Q` echoes the realised query, `O(t) = s(t-1) + q_{t-1}` over hidden
/// periodic `s`.
#[derive(Clone, Debug)]
pub struct QueryTransducerGenerator {
    width: Width,
    pattern: PeriodicPattern,
    tick: u64,
    q_prev: u64,
}

impl QueryTransducerGenerator {
    fn step(&mut self, action: &ActionFrame, out: &mut [u64]) {
        check_action(action, 2, "m6_c4_query_transducer", true);
        let q = match action {
            ActionFrame::QuerySymbols(v) => self.width.normalize(v[0]),
            _ => 0,
        };
        let p = self.pattern.period() as u64;
        out[0] = self
            .width
            .add(self.pattern.at(self.tick + p - 1), self.q_prev);
        out[1] = q;
        self.q_prev = q;
        self.tick += 1;
    }
}

/// Any of the four M6 families behind one concrete, clonable type.
#[derive(Clone, Debug)]
pub enum M6Generator {
    /// `C1`.
    C1(SpuriousForkGenerator),
    /// `C2`.
    C2(ComparatorPairGenerator),
    /// `C3`.
    C3(CausalChainGenerator),
    /// `C4`.
    C4(QueryTransducerGenerator),
}

impl M6Generator {
    /// Builds the family `kind` at `width`, drawing periodic latents from `seeds`.
    #[must_use]
    pub fn new(kind: M6TaskKind, width: Width, seeds: SeedBank) -> Self {
        match kind {
            M6TaskKind::SpuriousFork => Self::C1(SpuriousForkGenerator {
                width,
                pattern: PeriodicPattern::draw(width, seeds),
                tick: 0,
            }),
            M6TaskKind::SpuriousComparatorPair => Self::C2(ComparatorPairGenerator {
                width,
                lfsr: LfsrWordDriver::new(),
                c_hist: [0; 2],
            }),
            M6TaskKind::TrueCausalChain => Self::C3(CausalChainGenerator {
                width,
                lfsr: LfsrWordDriver::new(),
                c_prev: 0,
                a_prev: 0,
            }),
            M6TaskKind::ActiveQueryTransducer => Self::C4(QueryTransducerGenerator {
                width,
                pattern: PeriodicPattern::draw(width, seeds),
                tick: 0,
                q_prev: 0,
            }),
        }
    }

    /// Task family of this generator.
    #[must_use]
    pub const fn kind(&self) -> M6TaskKind {
        match self {
            Self::C1(_) => M6TaskKind::SpuriousFork,
            Self::C2(_) => M6TaskKind::SpuriousComparatorPair,
            Self::C3(_) => M6TaskKind::TrueCausalChain,
            Self::C4(_) => M6TaskKind::ActiveQueryTransducer,
        }
    }

    /// Periodic latent pattern (`C1`, `C4`), if the family has one.
    #[must_use]
    pub fn pattern(&self) -> Option<&PeriodicPattern> {
        match self {
            Self::C1(g) => Some(&g.pattern),
            Self::C4(g) => Some(&g.pattern),
            Self::C2(_) | Self::C3(_) => None,
        }
    }

    /// Clean frame the next *passive* tick would emit, without advancing `self`.
    #[must_use]
    pub fn peek_passive_frame(&self) -> Vec<u64> {
        let mut twin = self.clone();
        let mut out = vec![0u64; usize::from(self.kind().channels())];
        twin.next_clean_frame(&mut out);
        out
    }

    fn state_bound(&self) -> u128 {
        match self {
            Self::C1(g) => g.pattern.period() as u128,
            Self::C4(g) => (g.pattern.period() as u128) << u32::from(g.width.bits()),
            Self::C2(_) | Self::C3(_) => 1u128 << LFSR_BITS,
        }
    }
}

impl FiniteStateGenerator for M6Generator {
    fn name(&self) -> &str {
        match self {
            Self::C1(_) => "m6_c1_spurious_fork",
            Self::C2(_) => "m6_c2_comparator_pair",
            Self::C3(_) => "m6_c3_causal_chain",
            Self::C4(_) => "m6_c4_query_transducer",
        }
    }

    fn width(&self) -> Width {
        match self {
            Self::C1(g) => g.width,
            Self::C2(g) => g.width,
            Self::C3(g) => g.width,
            Self::C4(g) => g.width,
        }
    }

    fn channels(&self) -> u16 {
        self.kind().channels()
    }

    fn reset(&mut self) {
        match self {
            Self::C1(g) => g.tick = 0,
            Self::C2(g) => {
                g.lfsr = LfsrWordDriver::new();
                g.c_hist = [0; 2];
            }
            Self::C3(g) => {
                g.lfsr = LfsrWordDriver::new();
                g.c_prev = 0;
                g.a_prev = 0;
            }
            Self::C4(g) => {
                g.tick = 0;
                g.q_prev = 0;
            }
        }
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        self.next_frame_with_action(&ActionFrame::Passive, out);
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        // Interactive tasks are scored against the generator itself (clean oracle), not an exported
        // passive table, so no explicit spec is provided (`limit: 0`).
        unexported(self.state_bound())
    }
}

impl InteractiveGenerator for M6Generator {
    fn next_frame_with_action(&mut self, action: &ActionFrame, out: &mut [u64]) {
        match self {
            Self::C1(g) => g.step(action, out),
            Self::C2(g) => g.step(action, out),
            Self::C3(g) => g.step(action, out),
            Self::C4(g) => g.step(action, out),
        }
    }
}
