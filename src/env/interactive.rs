//! Interactive (interventional) environments for Milestone 6 (`H10`; M6 plan §2.1(1)).
//!
//! An [`InteractiveGenerator`] extends a [`FiniteStateGenerator`] with an [`ActionFrame`] so a
//! harness can apply Pearl `do(X_c := v)` interventions and `L*` query symbols tick by tick.
//! [`InteractiveNoisyEnvironment`] reproduces [`crate::env::NoisyEnvironment`] noise semantics
//! exactly for passive ticks and keeps an intervened channel *exact* while leaving every noise
//! stream tick-aligned with its passive twin.

use rand_chacha::ChaCha8Rng;

use crate::env::generator::FiniteStateGenerator;
use crate::env::noise::{NoiseError, NoiseModel, sample_distinct_symbol, uniform_f64_01};
use crate::rng::{SeedBank, StreamDomain};

/// One tick's action applied to an [`InteractiveGenerator`] (M6 plan §2.1(1)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionFrame {
    /// Advance identically to [`FiniteStateGenerator::next_clean_frame`].
    Passive,
    /// Pearl `do(X_channel := value)`: the generator emits `value` on `channel` for this tick and
    /// propagates it to every downstream dependence on that channel inside the generator, without
    /// perturbing latent drivers or independent causal parents.
    ChannelOverride {
        /// Zero-based boundary channel index being set.
        channel: u16,
        /// Exact value in $\mathbb{Z}_{2^k}$ the channel takes this tick.
        value: u64,
    },
    /// Angluin `L*` / Mealy query input $q_t$ (passive observation corresponds to all-zero `q_t`).
    QuerySymbols(Vec<u64>),
}

impl ActionFrame {
    /// Channel set by a [`Self::ChannelOverride`] action, if any.
    #[must_use]
    pub const fn overridden_channel(&self) -> Option<u16> {
        match self {
            Self::ChannelOverride { channel, .. } => Some(*channel),
            Self::Passive | Self::QuerySymbols(_) => None,
        }
    }

    /// Whether this tick is anything other than [`Self::Passive`].
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self, Self::Passive)
    }
}

/// Deterministic generator that additionally accepts per-tick [`ActionFrame`]s.
pub trait InteractiveGenerator: FiniteStateGenerator {
    /// Emits the clean frame for the current tick under `action` into `out` and advances one tick.
    ///
    /// `ActionFrame::Passive` must be bit-identical to [`FiniteStateGenerator::next_clean_frame`].
    /// Actions the generator does not define (e.g. queries on a generator without query inputs)
    /// are a harness programming error and panic with a descriptive message.
    fn next_frame_with_action(&mut self, action: &ActionFrame, out: &mut [u64]);
}

/// Paired clean/observed environment runner accepting an [`ActionFrame`] per tick.
///
/// Noise streams are seeded exactly as [`crate::env::NoisyEnvironment::new`]
/// (`StreamDomain::ChannelNoise`). On an intervened channel the identical RNG draw sequence is
/// performed (keeping the stream tick-aligned with the passive twin) and the observed value is
/// then overwritten with the exact intervened value (M6 plan §2.1(1), noise semantics).
#[derive(Clone, Debug)]
pub struct InteractiveNoisyEnvironment<G> {
    generator: G,
    noise: NoiseModel,
    channel_rngs: Vec<Option<ChaCha8Rng>>,
    tick: u64,
}

impl<G: InteractiveGenerator> InteractiveNoisyEnvironment<G> {
    /// Wraps `generator` with `noise`, seeding per-channel streams from `seeds`.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] if `noise` fails validation against `generator.channels()`.
    pub fn new(generator: G, noise: NoiseModel, seeds: SeedBank) -> Result<Self, NoiseError> {
        let num_channels = generator.channels();
        noise.validate(num_channels)?;
        let mut channel_rngs = vec![None; usize::from(num_channels)];
        let mut init = |channels: &[u16]| {
            for &ch in channels {
                let slot = &mut channel_rngs[usize::from(ch)];
                if slot.is_none() {
                    *slot = Some(seeds.stream(StreamDomain::ChannelNoise { channel: ch }));
                }
            }
        };
        match &noise {
            NoiseModel::None => {}
            NoiseModel::IndependentSubstitution { epsilon, channels } => {
                if *epsilon > 0.0 {
                    init(channels);
                }
            }
            NoiseModel::ChannelFaultSchedule {
                base_epsilon,
                base_channels,
                fault_epsilon,
                fault_channels,
                ..
            } => {
                if *base_epsilon > 0.0 {
                    init(base_channels);
                }
                if *fault_epsilon > 0.0 {
                    init(fault_channels);
                }
            }
        }
        Ok(Self {
            generator,
            noise,
            channel_rngs,
            tick: 0,
        })
    }

    /// Reference to the underlying clean generator.
    #[must_use]
    pub const fn generator(&self) -> &G {
        &self.generator
    }

    /// Active [`NoiseModel`].
    #[must_use]
    pub const fn noise(&self) -> &NoiseModel {
        &self.noise
    }

    /// Zero-based tick counter incremented after each [`Self::step_frame`] call.
    #[must_use]
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    /// Advances one tick under `action`, writing clean symbols to `clean_out` and observed symbols
    /// to `observed_out`.
    pub fn step_frame(
        &mut self,
        action: &ActionFrame,
        clean_out: &mut [u64],
        observed_out: &mut [u64],
    ) {
        let n = usize::from(self.generator.channels());
        assert_eq!(clean_out.len(), n);
        assert_eq!(observed_out.len(), n);

        self.generator.next_frame_with_action(action, clean_out);
        observed_out.copy_from_slice(clean_out);

        let tick = self.tick;
        self.tick = self.tick.saturating_add(1);
        let width = self.generator.width();
        // Intervened channels run the full noise draw sequence, then keep the exact clean value.
        let exact = action.overridden_channel().map(usize::from);
        for (ch, slot) in observed_out.iter_mut().enumerate() {
            let eps = match &self.noise {
                NoiseModel::None => 0.0,
                NoiseModel::IndependentSubstitution { epsilon, .. } => *epsilon,
                NoiseModel::ChannelFaultSchedule { .. } => {
                    let ch_u16 = u16::try_from(ch).expect("channel index fits in u16");
                    self.noise.channel_epsilon_at(ch_u16, tick)
                }
            };
            if eps > 0.0
                && let Some(rng) = &mut self.channel_rngs[ch]
                && uniform_f64_01(rng) < eps
            {
                let noisy = sample_distinct_symbol(rng, width, *slot);
                if exact != Some(ch) {
                    *slot = noisy;
                }
            }
        }
    }
}
