//! Milestone M5 W1 coupled word-level stream generation, bit-slicing, and yardsticks.
//!
//! Enforces the Cross-Width Comparison Contract (`docs/milestone_5_plan.md` §3.1):
//! clean and noisy word streams $w_t, \tilde{w}_t \in \mathbb{Z}_{2^k}^C$ are generated
//! once at word level, bit-sliced deterministically for $k = 1$ comparison arms, and
//! digest-verified via 128-bit FNV-1a (`common_stream_digest_identical`).

use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::env::epsilon_machine::{
    EpsilonMachineSummary, channel_substitution_entropy_bits, compound_reactive_entropy_bits,
    solve_epsilon_machine,
};
use crate::env::generator::FiniteStateGenerator;
use crate::env::noise::{
    NoiseModel, NoisyEnvironment, symbol_epsilon_for_per_bit_q, uniform_f64_01,
};
use crate::env::reeds_sloane::ReedsSloaneSynthesizer;
use crate::rng::{SeedBank, StreamDomain, fnv1a_128_hex};
use crate::substrate::Width;

/// Declared W1 channel noise mode.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum W1NoiseSpec {
    /// Noiseless ground truth ($q = 0, \varepsilon_{\text{sym}} = 0$).
    Clean,
    /// Principal coupled word-level uniform substitution matched to per-bit flip rate $q$.
    CoupledWordSubstitution {
        /// Marginal per-bit flip probability $q \in [0, 0.5]$.
        q_per_bit: f64,
    },
    /// Exploratory sensitivity check: independent per-bit flips at probability $q \in [0, 0.5]$.
    IndependentBitFlip {
        /// Independent per-bit flip probability $q \in [0, 0.5]$.
        q_per_bit: f64,
    },
}

impl W1NoiseSpec {
    /// Marginal per-bit flip probability $q$.
    #[must_use]
    pub const fn q_per_bit(self) -> f64 {
        match self {
            Self::Clean => 0.0,
            Self::CoupledWordSubstitution { q_per_bit }
            | Self::IndependentBitFlip { q_per_bit } => q_per_bit,
        }
    }

    /// Returns `true` when noise is zero.
    #[must_use]
    pub fn is_clean(self) -> bool {
        matches!(self, Self::Clean) || self.q_per_bit() == 0.0
    }

    /// Canonical short label for reports.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Clean => "clean".to_owned(),
            Self::CoupledWordSubstitution { q_per_bit } => {
                if q_per_bit == 0.0 {
                    "clean".to_owned()
                } else {
                    format!("coupled_q={q_per_bit}")
                }
            }
            Self::IndependentBitFlip { q_per_bit } => {
                if q_per_bit == 0.0 {
                    "clean".to_owned()
                } else {
                    format!("indep_bit_q={q_per_bit}")
                }
            }
        }
    }
}

/// Exact noise and reactive-port information telemetry for a W1 cell (§3.1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1NoiseTelemetry {
    /// Marginal per-bit flip probability $q$.
    pub q_per_bit: f64,
    /// Word-level substitution probability $\varepsilon_{\text{sym}}$ (or $1 - (1 - q)^k$ for independent bits).
    pub epsilon_sym: f64,
    /// Conditional channel noise entropy $H_{\text{ch}}$ (bits per word symbol).
    pub h_ch_bits_per_symbol: f64,
    /// Compound reactive target-port entropy $H_{\text{react,port}}$ (bits per word symbol).
    pub h_react_port_bits: f64,
    /// Matched surviving reactive information fraction $1 - H_{\text{react,port}} / k$.
    pub matched_info_fraction: f64,
}

/// Exact W1 ground-truth yardstick summary (handles wide-$k$ state-space export limits cleanly).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct W1Yardstick {
    /// Exact $\varepsilon$-machine summary when $|S| \le \text{DEFAULT\_MAX\_EXPORT\_STATES}$.
    pub epsilon_machine: Option<EpsilonMachineSummary>,
    /// Reason `epsilon_machine` was omitted when $|S|$ exceeded export limits.
    pub epsilon_machine_error: Option<String>,
    /// Minimal monic linear recurrence lengths per channel from Reeds–Sloane synthesis.
    pub reeds_sloane_min_len: Vec<usize>,
    /// Per-cell noise and reactive information telemetry.
    pub noise_telemetry: W1NoiseTelemetry,
}

/// Paired word-level and deterministically bit-sliced streams built from one underlying trajectory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoupledWordStream {
    /// Native word bit-width $k$.
    pub width: Width,
    /// Number of word channels $C$.
    pub word_channels: u16,
    /// Number of bit-sliced channels $C \cdot k$.
    pub bit_channels: u16,
    /// Noise specification used to generate `observed_words`.
    pub noise: W1NoiseSpec,
    /// Clean word frames $w_t \in \mathbb{Z}_{2^k}^C$.
    pub clean_words: Vec<Vec<u64>>,
    /// Noisy observed word frames $\tilde{w}_t \in \mathbb{Z}_{2^k}^C$.
    pub observed_words: Vec<Vec<u64>>,
    /// Bit-sliced clean frames $b_t \in \mathbb{Z}_2^{C \cdot k}$.
    pub clean_bits: Vec<Vec<u64>>,
    /// Bit-sliced observed frames $\tilde{b}_t \in \mathbb{Z}_2^{C \cdot k}$.
    pub observed_bits: Vec<Vec<u64>>,
    /// 128-bit FNV-1a digest of native `(clean_words, observed_words)`.
    pub native_stream_digest: String,
    /// 128-bit FNV-1a digest of repacked bit-sliced `(clean_bits, observed_bits)`.
    pub bitsliced_reconstructed_digest: String,
    /// Machine-checked equivalence invariant (`native_stream_digest == bitsliced_reconstructed_digest`).
    pub common_stream_digest_identical: bool,
    /// Per-cell noise and reactive-port telemetry.
    pub noise_telemetry: W1NoiseTelemetry,
}

/// Deterministically bit-slices a word frame `[w_0, ..., w_{C-1}]` at width $k$ into
/// `C * k` binary values `(bit_0(w_0), ..., bit_{k-1}(w_0), bit_0(w_1), ...)`.
#[must_use]
pub fn slice_word_frame(width: Width, words: &[u64]) -> Vec<u64> {
    let k = usize::from(width.bits());
    let mut out = Vec::with_capacity(words.len().saturating_mul(k));
    for &word in words {
        let norm = width.normalize(word);
        for bit in 0..k {
            out.push((norm >> bit) & 1);
        }
    }
    out
}

/// Repacks `word_channels * k` bit values into `word_channels` words modulo $2^k$.
#[must_use]
pub fn repack_word_frame(width: Width, word_channels: u16, bits: &[u64]) -> Vec<u64> {
    let k = usize::from(width.bits());
    let c = usize::from(word_channels);
    let mut words = Vec::with_capacity(c);
    for ch in 0..c {
        let base = ch * k;
        let mut word = 0u64;
        for bit in 0..k {
            let b = bits.get(base + bit).copied().unwrap_or(0) & 1;
            word |= b << bit;
        }
        words.push(width.normalize(word));
    }
    words
}

/// Computes the canonical 128-bit FNV-1a digest over `(clean_words, observed_words)`.
#[must_use]
pub fn digest_word_stream(clean_words: &[Vec<u64>], observed_words: &[Vec<u64>]) -> String {
    let mut bytes = Vec::with_capacity(clean_words.len().saturating_mul(16));
    for (clean, obs) in clean_words.iter().zip(observed_words.iter()) {
        for &w in clean {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        for &o in obs {
            bytes.extend_from_slice(&o.to_le_bytes());
        }
    }
    fnv1a_128_hex(&bytes)
}

fn binary_entropy_bits(q: f64) -> f64 {
    if q <= 0.0 || q >= 1.0 {
        0.0
    } else {
        -q * q.log2() - (1.0 - q) * (1.0 - q).log2()
    }
}

/// Computes exact $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$ and
/// matched $1 - H_{\text{react,port}} / k$ telemetry for a W1 cell.
///
/// # Errors
///
/// Returns an error if `q_per_bit` or `width` is out of valid bounds.
pub fn compute_w1_noise_telemetry(
    width: Width,
    noise: W1NoiseSpec,
    reactive_noisy_inputs: usize,
) -> Result<W1NoiseTelemetry, String> {
    let k = width.bits();
    let k_f = f64::from(k);
    if noise.is_clean() {
        return Ok(W1NoiseTelemetry {
            q_per_bit: 0.0,
            epsilon_sym: 0.0,
            h_ch_bits_per_symbol: 0.0,
            h_react_port_bits: 0.0,
            matched_info_fraction: 1.0,
        });
    }
    match noise {
        W1NoiseSpec::Clean => unreachable!(),
        W1NoiseSpec::CoupledWordSubstitution { q_per_bit } => {
            let epsilon_sym = symbol_epsilon_for_per_bit_q(q_per_bit, k)?;
            let h_ch = channel_substitution_entropy_bits(epsilon_sym, k);
            let h_react = if reactive_noisy_inputs == 0 {
                0.0
            } else {
                compound_reactive_entropy_bits(epsilon_sym, reactive_noisy_inputs, k)
            };
            Ok(W1NoiseTelemetry {
                q_per_bit,
                epsilon_sym,
                h_ch_bits_per_symbol: h_ch,
                h_react_port_bits: h_react,
                matched_info_fraction: 1.0 - (h_react / k_f),
            })
        }
        W1NoiseSpec::IndependentBitFlip { q_per_bit } => {
            if !q_per_bit.is_finite() || !(0.0..=0.5).contains(&q_per_bit) {
                return Err(format!(
                    "per-bit flip probability q={q_per_bit} is outside [0, 0.5]"
                ));
            }
            if !(1..=63).contains(&k) {
                return Err(format!("width k={k} is unsupported for W1 noise telemetry"));
            }
            let epsilon_sym = 1.0 - (1.0 - q_per_bit).powi(i32::from(k));
            let h_ch = k_f * binary_entropy_bits(q_per_bit);
            let h_react = if reactive_noisy_inputs == 0 {
                0.0
            } else {
                compound_reactive_entropy_bits(epsilon_sym, reactive_noisy_inputs, k)
            };
            Ok(W1NoiseTelemetry {
                q_per_bit,
                epsilon_sym,
                h_ch_bits_per_symbol: h_ch,
                h_react_port_bits: h_react,
                matched_info_fraction: 1.0 - (h_react / k_f),
            })
        }
    }
}

/// Converts a [`W1NoiseSpec`] to the corresponding [`NoiseModel`] when word-level
/// `IndependentSubstitution` applies (`Clean` or `CoupledWordSubstitution`).
///
/// # Errors
///
/// Returns an error if `epsilon_sym` mapping fails or if called for `IndependentBitFlip`.
pub fn to_word_noise_model(
    width: Width,
    channels: u16,
    noise: W1NoiseSpec,
) -> Result<NoiseModel, String> {
    if noise.is_clean() {
        return Ok(NoiseModel::None);
    }
    match noise {
        W1NoiseSpec::Clean => Ok(NoiseModel::None),
        W1NoiseSpec::CoupledWordSubstitution { q_per_bit } => {
            let epsilon = symbol_epsilon_for_per_bit_q(q_per_bit, width.bits())?;
            Ok(NoiseModel::IndependentSubstitution {
                epsilon,
                channels: (0..channels).collect(),
            })
        }
        W1NoiseSpec::IndependentBitFlip { .. } => Err(
            "IndependentBitFlip uses per-bit RNG streams rather than word NoiseModel".to_owned(),
        ),
    }
}

/// Generates clean and observed word streams **once** at word level and deterministically
/// bit-slices them into $k = 1$ streams, verifying `common_stream_digest_identical`.
///
/// # Errors
///
/// Returns an error if channel dimensions, noise parameters, or stream invariants fail.
pub fn build_coupled_w1_stream<G: FiniteStateGenerator + Clone>(
    generator: &G,
    noise: W1NoiseSpec,
    reactive_noisy_inputs: usize,
    horizon: u64,
    seeds: SeedBank,
) -> Result<CoupledWordStream, String> {
    let width = generator.width();
    let word_channels = generator.channels();
    let k = u16::from(width.bits());
    let bit_channels = word_channels
        .checked_mul(k)
        .ok_or_else(|| "bit_channels overflow u16".to_owned())?;
    let noise_telemetry = compute_w1_noise_telemetry(width, noise, reactive_noisy_inputs)?;
    let horizon_usize = usize::try_from(horizon).map_err(|_| "horizon overflows usize")?;

    let mut clean_words = Vec::with_capacity(horizon_usize);
    let mut observed_words = Vec::with_capacity(horizon_usize);

    match noise {
        W1NoiseSpec::Clean | W1NoiseSpec::CoupledWordSubstitution { .. } => {
            let model = to_word_noise_model(width, word_channels, noise)?;
            let mut env = NoisyEnvironment::new(generator.clone(), model, seeds)
                .map_err(|err| format!("noisy environment error: {err}"))?;
            let c = usize::from(word_channels);
            let mut clean = vec![0u64; c];
            let mut obs = vec![0u64; c];
            for _ in 0..horizon {
                env.step_frame(&mut clean, &mut obs);
                clean_words.push(clean.clone());
                observed_words.push(obs.clone());
            }
        }
        W1NoiseSpec::IndependentBitFlip { q_per_bit } => {
            let mut gen_run = generator.clone();
            gen_run.reset();
            let c = usize::from(word_channels);
            let k_usize = usize::from(k);
            let mut bit_rngs: Vec<ChaCha8Rng> = (0..usize::from(bit_channels))
                .map(|idx| {
                    let ch = u16::try_from(idx).expect("bit channel index fits u16");
                    seeds.stream(StreamDomain::ChannelNoise { channel: ch })
                })
                .collect();
            let mut clean = vec![0u64; c];
            for _ in 0..horizon {
                gen_run.next_clean_frame(&mut clean);
                let mut obs = clean.clone();
                if q_per_bit > 0.0 {
                    for (ch, slot) in obs.iter_mut().enumerate() {
                        let mut word = width.normalize(*slot);
                        for bit in 0..k_usize {
                            let rng = &mut bit_rngs[ch * k_usize + bit];
                            if uniform_f64_01(rng) < q_per_bit {
                                word ^= 1u64 << bit;
                            }
                        }
                        *slot = width.normalize(word);
                    }
                }
                clean_words.push(clean.iter().map(|&w| width.normalize(w)).collect());
                observed_words.push(obs);
            }
        }
    }

    let mut clean_bits = Vec::with_capacity(horizon_usize);
    let mut observed_bits = Vec::with_capacity(horizon_usize);
    let mut repacked_clean = Vec::with_capacity(horizon_usize);
    let mut repacked_observed = Vec::with_capacity(horizon_usize);

    for (cw, ow) in clean_words.iter().zip(observed_words.iter()) {
        let cb = slice_word_frame(width, cw);
        let ob = slice_word_frame(width, ow);
        repacked_clean.push(repack_word_frame(width, word_channels, &cb));
        repacked_observed.push(repack_word_frame(width, word_channels, &ob));
        clean_bits.push(cb);
        observed_bits.push(ob);
    }

    let native_stream_digest = digest_word_stream(&clean_words, &observed_words);
    let bitsliced_reconstructed_digest = digest_word_stream(&repacked_clean, &repacked_observed);
    let common_stream_digest_identical = native_stream_digest == bitsliced_reconstructed_digest;

    Ok(CoupledWordStream {
        width,
        word_channels,
        bit_channels,
        noise,
        clean_words,
        observed_words,
        clean_bits,
        observed_bits,
        native_stream_digest,
        bitsliced_reconstructed_digest,
        common_stream_digest_identical,
        noise_telemetry,
    })
}

/// Computes exact W1 yardsticks ($\varepsilon$-machine when exportable + Reeds–Sloane + noise telemetry).
///
/// # Errors
///
/// Returns an error if noise telemetry validation fails.
pub fn compute_w1_yardstick<G: FiniteStateGenerator + Clone>(
    generator: &G,
    noise: W1NoiseSpec,
    reactive_noisy_inputs: usize,
    prefix_ticks: usize,
) -> Result<W1Yardstick, String> {
    let width = generator.width();
    let channels = generator.channels();
    let noise_telemetry = compute_w1_noise_telemetry(width, noise, reactive_noisy_inputs)?;
    let (epsilon_machine, epsilon_machine_error) = match generator.to_finite_state_spec() {
        Ok(spec) => {
            let model = match noise {
                W1NoiseSpec::Clean | W1NoiseSpec::CoupledWordSubstitution { .. } => {
                    to_word_noise_model(width, channels, noise)?
                }
                W1NoiseSpec::IndependentBitFlip { .. } => NoiseModel::IndependentSubstitution {
                    epsilon: noise_telemetry.epsilon_sym,
                    channels: (0..channels).collect(),
                },
            };
            (Some(solve_epsilon_machine(&spec, &model)), None)
        }
        Err(err) => (None, Some(err.to_string())),
    };

    let mut clean_gen = generator.clone();
    clean_gen.reset();
    let mut synths: Vec<ReedsSloaneSynthesizer> = (0..channels)
        .map(|_| ReedsSloaneSynthesizer::new(width))
        .collect();
    let mut frame = vec![0u64; usize::from(channels)];
    for _ in 0..prefix_ticks.max(1) {
        clean_gen.next_clean_frame(&mut frame);
        for (ch, &sym) in frame.iter().enumerate() {
            synths[ch].push_symbol(sym);
        }
    }
    let reeds_sloane_min_len = synths
        .iter()
        .map(ReedsSloaneSynthesizer::minimal_length)
        .collect();

    Ok(W1Yardstick {
        epsilon_machine,
        epsilon_machine_error,
        reeds_sloane_min_len,
        noise_telemetry,
    })
}
