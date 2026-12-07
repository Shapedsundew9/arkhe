use super::*;

pub(super) fn feature_lag(feature: &ResidualFeature) -> u8 {
    match SourceFeature::parse(&feature.name) {
        Some(
            SourceFeature::LagIn { tau, .. }
            | SourceFeature::LagYhat { tau, .. }
            | SourceFeature::LagRes { tau, .. },
        ) => tau,
        _ => 0,
    }
}

/// Computes plug-in information, Miller–Madow bias correction, and match gain for residuals.
pub fn diagnose_residual(
    width: Width,
    residuals: &[u64],
    features: &[ResidualFeature],
    config: GrowthConfig,
) -> Result<ResidualDiagnostics, GrowthError> {
    diagnose_residual_with_band(
        width,
        residuals,
        features,
        config,
        1,
        config.max_reactive_lag,
        0,
    )
}

pub(super) fn diagnose_residual_with_band(
    width: Width,
    residuals: &[u64],
    features: &[ResidualFeature],
    config: GrowthConfig,
    min_tau: u8,
    max_tau: u8,
    out_port: u16,
) -> Result<ResidualDiagnostics, GrowthError> {
    if !config.is_valid() {
        return Err(GrowthError::InvalidConfig);
    }
    if residuals.is_empty() {
        return Err(GrowthError::EmptyTrace);
    }
    if features
        .iter()
        .any(|feature| feature.values.len() != residuals.len())
    {
        return Err(GrowthError::TraceLengthMismatch);
    }
    let residuals: Vec<u64> = residuals
        .iter()
        .map(|&value| width.normalize(value))
        .collect();
    let zero_error = residuals.iter().all(|&value| value == 0);
    let res_ctx = ResidualContext::new_with_config(&residuals, width, config);
    let residual_entropy_bits = res_ctx.entropy_bits;
    let constant_offset = res_ctx.constant_offset;

    let filter_band = min_tau > 1;
    let mut in_band_flags = vec![false; features.len()];
    if filter_band {
        for (idx, feat) in features.iter().enumerate() {
            let lag = feature_lag(feat);
            in_band_flags[idx] = lag >= min_tau
                && lag <= max_tau
                && SourceFeature::parse(&feat.name)
                    .is_some_and(|sf| source_is_cross_channel(&sf, out_port));
        }
    }

    let len = residuals.len();
    let mut norm_pool = vec![0u64; features.len() * len];
    for (idx, feat) in features.iter().enumerate() {
        let dst = &mut norm_pool[idx * len..(idx + 1) * len];
        for (slot, &val) in dst.iter_mut().zip(&feat.values) {
            *slot = width.normalize(val);
        }
    }

    let mut scratch = DiagnosticScratch::default();
    let mut scores = score_feature_pool(
        &res_ctx,
        &residuals,
        features.len(),
        &norm_pool,
        filter_band.then_some(in_band_flags.as_slice()),
        &mut scratch,
    );
    scores.sort_by(|left, right| {
        right
            .corrected_mutual_information_bits
            .total_cmp(&left.corrected_mutual_information_bits)
            .then_with(|| right.match_gain.cmp(&left.match_gain))
            .then_with(|| left.feature_indices.len().cmp(&right.feature_indices.len()))
            .then_with(|| right.direct_matches.cmp(&left.direct_matches))
            .then_with(|| left.feature_indices.cmp(&right.feature_indices))
    });
    let best_feature = scores.first().cloned();
    let secondary_feature = if let Some(ref best) = best_feature {
        if best.feature_indices.len() > 1 {
            Some(FeatureScore {
                feature_indices: vec![best.feature_indices[1]],
                mutual_information_bits: 0.0,
                corrected_mutual_information_bits: 0.0,
                match_gain: 0,
                direct_matches: 0,
            })
        } else {
            let u1_idx = best.feature_indices[0];
            scores
                .iter()
                .find(|s| s.feature_indices.len() == 1 && s.feature_indices[0] != u1_idx)
                .cloned()
        }
    } else {
        None
    };

    let max_lag = usize::from(config.max_reactive_lag);
    let mut lagged_mutual_information_bits = Vec::with_capacity(max_lag);
    for lag in 1..=max_lag {
        let count = residuals.len().saturating_sub(lag);
        if count == 0 {
            lagged_mutual_information_bits.push(0.0);
        } else {
            let sub_ctx = ResidualContext::new_with_config(&residuals[lag..], width, config);
            let sub = score_singleton_with_context(
                &sub_ctx,
                &residuals[lag..],
                0,
                &residuals[..count],
                0.0,
                &mut scratch,
            );
            lagged_mutual_information_bits.push(sub.mutual_information_bits);
        }
    }
    let passing_candidates = scores
        .iter()
        .filter(|s| candidate_passes_diagnostic(s, config));
    let total_passing = passing_candidates.clone().count();
    let candidate_features: Vec<FeatureScore> = passing_candidates
        .take(config.candidate_feature_cap)
        .cloned()
        .collect();
    let candidate_list_truncated = total_passing > config.candidate_feature_cap;

    let growth_criterion_met = !zero_error
        && ((min_tau <= 1 && constant_offset.is_some())
            || best_feature
                .as_ref()
                .is_some_and(|score| candidate_passes_diagnostic(score, config)));

    Ok(ResidualDiagnostics {
        sample_count: residuals.len(),
        residual_entropy_bits,
        constant_offset,
        zero_error,
        lagged_mutual_information_bits,
        best_feature,
        secondary_feature,
        candidate_features,
        candidate_list_truncated,
        growth_criterion_met,
    })
}

#[derive(Default)]
pub(super) struct DiagnosticScratch {
    legacy_1: Vec<(u64, u64)>,
    legacy_2: Vec<(u64, u64, u64)>,
    kt_1: Vec<(u64, u64, usize)>,
    kt_2: Vec<((u64, u64), u64, usize)>,
    z_buf: Vec<u64>,
    z_work: Vec<u64>,
    counts: Vec<usize>,
}

struct PrequentialKtContext {
    k_eff: u8,
    r_tilde: Vec<u64>,
    log2_rising_half: Vec<f64>,
    kt_denom_prefix: Vec<f64>,
    marg_surprisal: Vec<f64>,
    l_base: f64,
}

impl PrequentialKtContext {
    fn new(residuals: &[u64], width: Width, mode: ResidualFeedbackMode) -> Self {
        let len = residuals.len();
        let k_eff = if mode == ResidualFeedbackMode::BinaryMatchMismatch && width.bits() > 1 {
            1
        } else {
            width.bits()
        };
        let r_tilde: Vec<u64> = if k_eff == width.bits() {
            residuals.to_vec()
        } else {
            residuals.iter().map(|&r| u64::from(r != 0)).collect()
        };

        let l0 = f64::from(k_eff - 1);
        let half_m = 2.0f64.powi(i32::from(k_eff) - 1);
        let ln2 = std::f64::consts::LN_2;

        let mut log2_rising_half = Vec::with_capacity(len + 1);
        log2_rising_half.push(0.0);
        let mut kt_denom_prefix = Vec::with_capacity(len + 1);
        kt_denom_prefix.push(0.0);
        for c in 1..=len {
            let prev = c - 1;
            log2_rising_half.push(log2_rising_half[prev] + (prev as f64 + 0.5).log2());
            let step = l0 + ((prev as f64) / half_m).ln_1p() / ln2;
            kt_denom_prefix.push(kt_denom_prefix[prev] + step);
        }

        let mut marg_surprisal = vec![0.0; len];
        let mut nz_counts = Vec::new();
        if k_eff <= 4 {
            let card = 1usize << k_eff;
            let mut counts = [0usize; 16];
            for (t, &rt) in r_tilde.iter().enumerate() {
                let c_prev = counts[rt as usize];
                let step_denom = l0 + ((t as f64) / half_m).ln_1p() / ln2;
                marg_surprisal[t] = step_denom - (c_prev as f64 + 0.5).log2();
                counts[rt as usize] = c_prev + 1;
            }
            for &c in counts.iter().take(card) {
                if c > 0 {
                    nz_counts.push(c);
                }
            }
        } else {
            let mut pairs: Vec<(u64, usize)> =
                r_tilde.iter().enumerate().map(|(t, &rt)| (rt, t)).collect();
            pairs.sort_unstable();
            let mut i = 0;
            while i < len {
                let sym = pairs[i].0;
                let start = i;
                while i < len && pairs[i].0 == sym {
                    let j = i - start;
                    let t = pairs[i].1;
                    let step_denom = l0 + ((t as f64) / half_m).ln_1p() / ln2;
                    marg_surprisal[t] = step_denom - (j as f64 + 0.5).log2();
                    i += 1;
                }
                nz_counts.push(i - start);
            }
        }
        if nz_counts.len() > 1 {
            nz_counts.sort_unstable();
        }
        let l_base =
            kt_denom_prefix[len] - nz_counts.iter().map(|&c| log2_rising_half[c]).sum::<f64>();

        Self {
            k_eff,
            r_tilde,
            log2_rising_half,
            kt_denom_prefix,
            marg_surprisal,
            l_base,
        }
    }

    fn l_kt_stream(
        &self,
        values: &[u64],
        z_scratch: &mut Vec<u64>,
        counts: &mut Vec<usize>,
    ) -> f64 {
        let len = values.len();
        counts.clear();
        if self.k_eff <= 4 {
            let card = 1usize << self.k_eff;
            let mut small = [0usize; 16];
            for &v in values {
                small[v as usize] += 1;
            }
            for &c in small.iter().take(card) {
                if c > 0 {
                    counts.push(c);
                }
            }
        } else {
            z_scratch.clear();
            z_scratch.extend_from_slice(values);
            z_scratch.sort_unstable();
            let mut i = 0;
            while i < len {
                let sym = z_scratch[i];
                let start = i;
                while i < len && z_scratch[i] == sym {
                    i += 1;
                }
                counts.push(i - start);
            }
        }
        if counts.len() > 1 {
            counts.sort_unstable();
        }
        self.kt_denom_prefix[len]
            - counts
                .iter()
                .map(|&c| self.log2_rising_half[c])
                .sum::<f64>()
    }

    fn l_cond_from_sorted<K: Eq + Copy>(
        &self,
        entries: &[(K, u64, usize)],
        counts: &mut Vec<usize>,
    ) -> f64 {
        let len = entries.len();
        if len == 0 {
            return 0.0;
        }
        let mut any_multi = false;
        let mut run_count = 0usize;
        let mut total = 0.0f64;
        let k_eff_f64 = f64::from(self.k_eff);
        let mut i = 0usize;
        while i < len {
            let ctx = entries[i].0;
            let mut end = i + 1;
            while end < len && entries[end].0 == ctx {
                end += 1;
            }
            let n_x = end - i;
            run_count += 1;
            if n_x == 1 {
                total += self.marg_surprisal[entries[i].2];
            } else {
                any_multi = true;
                let mut t_1 = entries[i].2;
                counts.clear();
                let mut j = i;
                while j < end {
                    let r_sym = entries[j].1;
                    let r_start = j;
                    while j < end && entries[j].1 == r_sym {
                        t_1 = t_1.min(entries[j].2);
                        j += 1;
                    }
                    counts.push(j - r_start);
                }
                if counts.len() > 1 {
                    counts.sort_unstable();
                }
                let cell_kt = self.kt_denom_prefix[n_x]
                    - counts
                        .iter()
                        .map(|&c| self.log2_rising_half[c])
                        .sum::<f64>();
                total += self.marg_surprisal[t_1] + (cell_kt - k_eff_f64);
            }
            i = end;
        }
        if !any_multi || run_count <= 1 {
            return self.l_base;
        }
        total
    }

    fn l_cond_1d(
        &self,
        x: &[u64],
        kt_1: &mut Vec<(u64, u64, usize)>,
        counts: &mut Vec<usize>,
    ) -> f64 {
        kt_1.clear();
        kt_1.reserve(self.r_tilde.len().saturating_sub(kt_1.capacity()));
        for (t, (&xv, &rt)) in x.iter().zip(&self.r_tilde).enumerate() {
            kt_1.push((xv, rt, t));
        }
        kt_1.sort_unstable();
        self.l_cond_from_sorted(kt_1, counts)
    }

    fn l_cond_2d(
        &self,
        x0: &[u64],
        x1: &[u64],
        kt_2: &mut Vec<((u64, u64), u64, usize)>,
        counts: &mut Vec<usize>,
    ) -> f64 {
        kt_2.clear();
        kt_2.reserve(self.r_tilde.len().saturating_sub(kt_2.capacity()));
        for (t, ((&v0, &v1), &rt)) in x0.iter().zip(x1).zip(&self.r_tilde).enumerate() {
            kt_2.push(((v0, v1), rt, t));
        }
        kt_2.sort_unstable();
        self.l_cond_from_sorted(kt_2, counts)
    }
}

fn log_sum_exp_mixture(channels: &[f64]) -> f64 {
    let c = channels.len();
    debug_assert!(c >= 1);
    if c == 1 {
        return channels[0];
    }
    let l_min = channels.iter().copied().fold(f64::INFINITY, f64::min);
    let sum_exp: f64 = channels
        .iter()
        .map(|&l_c| 2.0f64.powf(-(l_c - l_min)))
        .sum();
    l_min + (c as f64).log2() - sum_exp.log2()
}

pub(super) fn pool_index_code_bits(f1: usize, f2: usize) -> (f64, f64) {
    if f1 > 0 && f2 > 0 {
        (1.0 + (f1 as f64).log2(), 1.0 + (f2 as f64).log2())
    } else if f1 > 0 {
        ((f1 as f64).log2(), 0.0)
    } else if f2 > 0 {
        (0.0, (f2 as f64).log2())
    } else {
        (0.0, 0.0)
    }
}

pub(super) fn candidate_passes_diagnostic(score: &FeatureScore, config: GrowthConfig) -> bool {
    match config.diagnostic_law {
        DiagnosticLaw::PrequentialKt => score.corrected_mutual_information_bits > 0.0,
        DiagnosticLaw::LegacyFixedScaffolding => {
            score.corrected_mutual_information_bits > config.mi_threshold_bits
                && score.match_gain >= config.min_match_gain
        }
    }
}

pub(super) fn score_feature_pool(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    num_features: usize,
    norm_pool: &[u64],
    in_band_flags: Option<&[bool]>,
    scratch: &mut DiagnosticScratch,
) -> Vec<FeatureScore> {
    let len = residuals.len();
    let (f1_count, f2_count) = match in_band_flags {
        Some(flags) => {
            let k_band = flags.iter().filter(|&&b| b).count();
            let out_band = num_features - k_band;
            (
                k_band,
                k_band.saturating_mul(k_band.saturating_sub(1)) / 2 + k_band * out_band,
            )
        }
        None => (
            num_features,
            num_features.saturating_mul(num_features.saturating_sub(1)) / 2,
        ),
    };
    let (delta_l_single, delta_l_pair) = pool_index_code_bits(f1_count, f2_count);

    let mut scores = Vec::with_capacity(f1_count + f2_count);
    for first in 0..num_features {
        let first_slice = &norm_pool[first * len..(first + 1) * len];
        let first_in_band = in_band_flags.is_none_or(|flags| flags[first]);
        if first_in_band {
            scores.push(score_singleton_with_context(
                res_ctx,
                residuals,
                first,
                first_slice,
                delta_l_single,
                scratch,
            ));
        }
        for second in (first + 1)..num_features {
            let second_in_band = in_band_flags.is_none_or(|flags| flags[second]);
            if first_in_band || second_in_band {
                let second_slice = &norm_pool[second * len..(second + 1) * len];
                scores.push(score_pair_with_context(
                    res_ctx,
                    residuals,
                    first,
                    second,
                    first_slice,
                    second_slice,
                    delta_l_pair,
                    scratch,
                ));
            }
        }
    }
    scores
}

pub(super) struct ResidualContext {
    width: Width,
    len: usize,
    n_f64: f64,
    alphabet_size: usize,
    pub(super) entropy_bits: f64,
    pub(super) constant_offset: Option<(u64, usize)>,
    small_p_res: [f64; 16],
    sorted_counts: Vec<(u64, usize)>,
    mode: ResidualFeedbackMode,
    kt: Option<PrequentialKtContext>,
}

impl ResidualContext {
    pub(super) fn new_with_config(residuals: &[u64], width: Width, config: GrowthConfig) -> Self {
        let len = residuals.len();
        let n_f64 = len as f64;
        let bits = width.bits();
        let mut small_p_res = [0.0f64; 16];
        let mut sorted_counts: Vec<(u64, usize)>;
        let mut entropy_bits = 0.0f64;
        let mut alphabet_size = 0usize;
        let zero_count;
        let mut best_const: Option<(u64, usize)> = None;

        if bits <= 4 {
            let mut counts = [0usize; 16];
            let card = 1usize << bits;
            for &r in residuals {
                counts[r as usize] += 1;
            }
            zero_count = counts[0];
            sorted_counts = Vec::new();
            for (sym, &count) in counts.iter().enumerate().take(card) {
                if count > 0 {
                    alphabet_size += 1;
                    let prob = count as f64 / n_f64;
                    small_p_res[sym] = prob;
                    entropy_bits += -prob * prob.log2();
                    if sym != 0 && best_const.is_none_or(|(_, prev_cnt)| count > prev_cnt) {
                        best_const = Some((sym as u64, count));
                    }
                }
            }
        } else {
            let mut tmp = residuals.to_vec();
            tmp.sort_unstable();
            sorted_counts = Vec::with_capacity(tmp.len().min(64));
            let mut i = 0;
            let mut zc = 0usize;
            while i < tmp.len() {
                let sym = tmp[i];
                let start = i;
                while i < tmp.len() && tmp[i] == sym {
                    i += 1;
                }
                let count = i - start;
                sorted_counts.push((sym, count));
                alphabet_size += 1;
                let prob = count as f64 / n_f64;
                entropy_bits += -prob * prob.log2();
                if sym == 0 {
                    zc = count;
                } else if best_const.is_none_or(|(_, prev_cnt)| count > prev_cnt) {
                    best_const = Some((sym, count));
                }
            }
            zero_count = zc;
        }

        let constant_offset = match config.diagnostic_law {
            DiagnosticLaw::LegacyFixedScaffolding => best_const.and_then(|(symbol, count)| {
                let gain = count.saturating_sub(zero_count);
                (gain >= config.min_match_gain).then_some((symbol, gain))
            }),
            DiagnosticLaw::PrequentialKt => {
                if config.residual_feedback_mode == ResidualFeedbackMode::BinaryMatchMismatch
                    && width.bits() > 1
                {
                    None
                } else {
                    best_const.and_then(|(symbol, count)| {
                        let gain = count.saturating_sub(zero_count);
                        if gain == 0 {
                            return None;
                        }
                        let const_cost = f64::from(width.bits())
                            + (crate::substrate::Primitive::PALETTE_SIZE as f64).log2();
                        let zero_facts = crate::metrics::facts_code_bits(
                            width,
                            len as u64,
                            (len - zero_count) as u64,
                        );
                        let const_facts = crate::metrics::facts_code_bits(
                            width,
                            len as u64,
                            (len - count) as u64,
                        );
                        (zero_facts > const_facts + const_cost).then_some((symbol, gain))
                    })
                }
            }
        };

        let kt = match config.diagnostic_law {
            DiagnosticLaw::LegacyFixedScaffolding => None,
            DiagnosticLaw::PrequentialKt => Some(PrequentialKtContext::new(
                residuals,
                width,
                config.residual_feedback_mode,
            )),
        };

        Self {
            width,
            len,
            n_f64,
            alphabet_size,
            entropy_bits,
            constant_offset,
            small_p_res,
            sorted_counts,
            mode: config.residual_feedback_mode,
            kt,
        }
    }

    #[inline]
    fn res_p(&self, r: u64) -> f64 {
        if self.width.bits() <= 4 {
            self.small_p_res[r as usize]
        } else {
            let idx = self
                .sorted_counts
                .binary_search_by_key(&r, |(s, _)| *s)
                .expect("residual present in context");
            self.sorted_counts[idx].1 as f64 / self.n_f64
        }
    }
}

pub(super) fn score_singleton_with_context(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    feature_idx: usize,
    f0: &[u64],
    delta_l_index: f64,
    scratch: &mut DiagnosticScratch,
) -> FeatureScore {
    if let Some(kt) = res_ctx.kt.as_ref() {
        let direct_matches = f0.iter().zip(residuals).filter(|&(v0, r)| v0 == r).count();
        let l_cond = kt.l_cond_1d(f0, &mut scratch.kt_1, &mut scratch.counts);
        let bits = res_ctx.width.bits();
        let l_mix = if res_ctx.mode == ResidualFeedbackMode::Graded || bits == 1 {
            if bits == 1 {
                scratch.z_buf.clear();
                scratch
                    .z_buf
                    .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| rt ^ fv));
                let l_xor =
                    kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                log_sum_exp_mixture(&[l_cond, l_xor])
            } else {
                let w = res_ctx.width;
                scratch.z_buf.clear();
                scratch
                    .z_buf
                    .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.sub(rt, fv)));
                let l_sub =
                    kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                scratch.z_buf.clear();
                scratch
                    .z_buf
                    .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.add(rt, fv)));
                let l_add =
                    kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                log_sum_exp_mixture(&[l_cond, l_sub, l_add])
            }
        } else {
            l_cond
        };
        let raw_gain_bits = (kt.l_base - l_mix).max(0.0);
        let net_gain_bits = (kt.l_base - l_mix) - delta_l_index;
        return FeatureScore {
            feature_indices: vec![feature_idx],
            mutual_information_bits: raw_gain_bits / res_ctx.n_f64,
            corrected_mutual_information_bits: net_gain_bits / res_ctx.n_f64,
            match_gain: 0,
            direct_matches,
        };
    }

    score_singleton_legacy(res_ctx, residuals, feature_idx, f0, &mut scratch.legacy_1)
}

fn score_singleton_legacy(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    feature_idx: usize,
    f0: &[u64],
    scratch: &mut Vec<(u64, u64)>,
) -> FeatureScore {
    let bits = res_ctx.width.bits();
    let n = res_ctx.n_f64;
    let mut information = 0.0f64;
    let mut alphabet_size = 0usize;
    let mut gain = 0usize;
    let mut direct_matches = 0usize;

    if bits <= 3 {
        let m = 1usize << bits;
        let mut feat = [0u32; 8];
        let mut joint = [0u32; 64];
        for (&v0, &r) in f0.iter().zip(residuals) {
            let vi = v0 as usize;
            let ri = r as usize;
            feat[vi] += 1;
            joint[(vi << bits) | ri] += 1;
            direct_matches += usize::from(v0 == r);
        }
        for (fv, &f_cnt) in feat.iter().enumerate().take(m) {
            if f_cnt == 0 {
                continue;
            }
            alphabet_size += 1;
            let p_feature = f64::from(f_cnt) / n;
            let base = fv << bits;
            let zero_cnt = joint[base];
            let mut max_sym = 0u32;
            for (rv, &p_res) in res_ctx.small_p_res.iter().enumerate().take(m) {
                let cnt = joint[base | rv];
                if cnt > 0 {
                    if cnt > max_sym {
                        max_sym = cnt;
                    }
                    let p_joint = f64::from(cnt) / n;
                    information += p_joint * (p_joint / (p_feature * p_res)).log2();
                }
            }
            gain += max_sym.saturating_sub(zero_cnt) as usize;
        }
    } else {
        scratch.clear();
        scratch.reserve(res_ctx.len.saturating_sub(scratch.capacity()));
        for (&v0, &r) in f0.iter().zip(residuals) {
            direct_matches += usize::from(v0 == r);
            scratch.push((v0, r));
        }
        scratch.sort_unstable();
        let len = scratch.len();
        let mut i = 0;
        while i < len {
            let fv = scratch[i].0;
            let mut f_end = i + 1;
            while f_end < len && scratch[f_end].0 == fv {
                f_end += 1;
            }
            let f_cnt = f_end - i;
            alphabet_size += 1;
            let p_feature = f_cnt as f64 / n;
            let mut max_sym = 0usize;
            let mut zero_cnt = 0usize;
            let mut j = i;
            while j < f_end {
                let rv = scratch[j].1;
                let r_start = j;
                while j < f_end && scratch[j].1 == rv {
                    j += 1;
                }
                let cnt = j - r_start;
                if cnt > max_sym {
                    max_sym = cnt;
                }
                if rv == 0 {
                    zero_cnt = cnt;
                }
                let p_joint = cnt as f64 / n;
                let p_res = res_ctx.res_p(rv);
                information += p_joint * (p_joint / (p_feature * p_res)).log2();
            }
            gain += max_sym.saturating_sub(zero_cnt);
            i = f_end;
        }
    }

    finalize_feature_score(
        res_ctx,
        vec![feature_idx],
        information,
        alphabet_size,
        gain,
        direct_matches,
    )
}

#[allow(clippy::too_many_arguments)]
fn score_pair_with_context(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    first: usize,
    second: usize,
    f0: &[u64],
    f1: &[u64],
    delta_l_index: f64,
    scratch: &mut DiagnosticScratch,
) -> FeatureScore {
    if let Some(kt) = res_ctx.kt.as_ref() {
        let l_cond_pair = kt.l_cond_2d(f0, f1, &mut scratch.kt_2, &mut scratch.counts);
        let w = res_ctx.width;
        let bits = w.bits();
        let l_mix = if res_ctx.mode == ResidualFeedbackMode::Graded || bits == 1 {
            if bits == 1 {
                scratch.z_buf.clear();
                scratch.z_buf.extend(
                    kt.r_tilde
                        .iter()
                        .zip(f0.iter().zip(f1))
                        .map(|(&rt, (&a, &b))| rt ^ w.add(a, b)),
                );
                let l_add =
                    kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                scratch.z_buf.clear();
                scratch.z_buf.extend(
                    kt.r_tilde
                        .iter()
                        .zip(f0.iter().zip(f1))
                        .map(|(&rt, (&a, &b))| rt ^ w.mul(a, b)),
                );
                let l_mul =
                    kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                log_sum_exp_mixture(&[l_cond_pair, l_add, l_mul])
            } else {
                let mut score_proj = |proj: fn(Width, u64, u64) -> u64| -> (f64, f64) {
                    scratch.z_buf.clear();
                    scratch.z_buf.extend(
                        kt.r_tilde
                            .iter()
                            .zip(f0.iter().zip(f1))
                            .map(|(&rt, (&a, &b))| w.sub(rt, proj(w, a, b))),
                    );
                    let l_minus =
                        kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                    scratch.z_buf.clear();
                    scratch.z_buf.extend(
                        kt.r_tilde
                            .iter()
                            .zip(f0.iter().zip(f1))
                            .map(|(&rt, (&a, &b))| w.add(rt, proj(w, a, b))),
                    );
                    let l_plus =
                        kt.l_kt_stream(&scratch.z_buf, &mut scratch.z_work, &mut scratch.counts);
                    (l_minus, l_plus)
                };
                let (l_sub_add, l_add_add) = score_proj(Width::add);
                let (l_sub_sub, l_add_sub) = score_proj(Width::sub);
                let (l_sub_mul, l_add_mul) = score_proj(Width::mul);
                scratch.z_buf.clear();
                scratch
                    .z_buf
                    .extend(f0.iter().zip(f1).map(|(&a, &b)| u64::from(a == b)));
                let l_cond_eq =
                    kt.l_cond_1d(&scratch.z_buf, &mut scratch.kt_1, &mut scratch.counts);
                log_sum_exp_mixture(&[
                    l_cond_pair,
                    l_sub_add,
                    l_add_add,
                    l_sub_sub,
                    l_add_sub,
                    l_sub_mul,
                    l_add_mul,
                    l_cond_eq,
                ])
            }
        } else {
            let mut cond_proj = |proj: fn(Width, u64, u64) -> u64| -> f64 {
                scratch.z_buf.clear();
                scratch
                    .z_buf
                    .extend(f0.iter().zip(f1).map(|(&a, &b)| proj(w, a, b)));
                kt.l_cond_1d(&scratch.z_buf, &mut scratch.kt_1, &mut scratch.counts)
            };
            let l_cond_add = cond_proj(Width::add);
            let l_cond_sub = cond_proj(Width::sub);
            let l_cond_mul = cond_proj(Width::mul);
            scratch.z_buf.clear();
            scratch
                .z_buf
                .extend(f0.iter().zip(f1).map(|(&a, &b)| u64::from(a == b)));
            let l_cond_eq = kt.l_cond_1d(&scratch.z_buf, &mut scratch.kt_1, &mut scratch.counts);
            log_sum_exp_mixture(&[l_cond_pair, l_cond_add, l_cond_sub, l_cond_mul, l_cond_eq])
        };
        let raw_gain_bits = (kt.l_base - l_mix).max(0.0);
        let net_gain_bits = (kt.l_base - l_mix) - delta_l_index;
        return FeatureScore {
            feature_indices: vec![first, second],
            mutual_information_bits: raw_gain_bits / res_ctx.n_f64,
            corrected_mutual_information_bits: net_gain_bits / res_ctx.n_f64,
            match_gain: 0,
            direct_matches: 0,
        };
    }

    score_pair_legacy(
        res_ctx,
        residuals,
        first,
        second,
        f0,
        f1,
        &mut scratch.legacy_2,
    )
}

fn score_pair_legacy(
    res_ctx: &ResidualContext,
    residuals: &[u64],
    first: usize,
    second: usize,
    f0: &[u64],
    f1: &[u64],
    scratch: &mut Vec<(u64, u64, u64)>,
) -> FeatureScore {
    let bits = res_ctx.width.bits();
    let n = res_ctx.n_f64;
    let mut information = 0.0f64;
    let mut alphabet_size = 0usize;
    let mut gain = 0usize;

    if bits == 1 {
        let mut feat = [0u32; 4];
        let mut joint = [0u32; 8];
        for ((&v0, &v1), &r) in f0.iter().zip(f1).zip(residuals) {
            let fk = ((v0 as usize) << 1) | (v1 as usize);
            feat[fk] += 1;
            joint[(fk << 1) | (r as usize)] += 1;
        }
        for (fk, &f_cnt) in feat.iter().enumerate() {
            if f_cnt == 0 {
                continue;
            }
            alphabet_size += 1;
            let p_feature = f64::from(f_cnt) / n;
            let base = fk << 1;
            let c0 = joint[base];
            let c1 = joint[base | 1];
            if c0 > 0 {
                let p_joint = f64::from(c0) / n;
                information += p_joint * (p_joint / (p_feature * res_ctx.small_p_res[0])).log2();
            }
            if c1 > 0 {
                let p_joint = f64::from(c1) / n;
                information += p_joint * (p_joint / (p_feature * res_ctx.small_p_res[1])).log2();
            }
            gain += c0.max(c1).saturating_sub(c0) as usize;
        }
    } else if bits == 2 {
        let mut feat = [0u32; 16];
        let mut joint = [0u32; 64];
        for ((&v0, &v1), &r) in f0.iter().zip(f1).zip(residuals) {
            let fk = ((v0 as usize) << 2) | (v1 as usize);
            feat[fk] += 1;
            joint[(fk << 2) | (r as usize)] += 1;
        }
        for (fk, &f_cnt) in feat.iter().enumerate() {
            if f_cnt == 0 {
                continue;
            }
            alphabet_size += 1;
            let p_feature = f64::from(f_cnt) / n;
            let base = fk << 2;
            let zero_cnt = joint[base];
            let mut max_sym = 0u32;
            for (rv, &p_res) in res_ctx.small_p_res.iter().enumerate().take(4) {
                let cnt = joint[base | rv];
                if cnt > 0 {
                    if cnt > max_sym {
                        max_sym = cnt;
                    }
                    let p_joint = f64::from(cnt) / n;
                    information += p_joint * (p_joint / (p_feature * p_res)).log2();
                }
            }
            gain += max_sym.saturating_sub(zero_cnt) as usize;
        }
    } else {
        scratch.clear();
        scratch.reserve(res_ctx.len.saturating_sub(scratch.capacity()));
        for ((&v0, &v1), &r) in f0.iter().zip(f1).zip(residuals) {
            scratch.push((v0, v1, r));
        }
        scratch.sort_unstable();
        let len = scratch.len();
        let mut i = 0;
        while i < len {
            let (v0, v1, _) = scratch[i];
            let mut f_end = i + 1;
            while f_end < len && scratch[f_end].0 == v0 && scratch[f_end].1 == v1 {
                f_end += 1;
            }
            let f_cnt = f_end - i;
            alphabet_size += 1;
            let p_feature = f_cnt as f64 / n;
            let mut max_sym = 0usize;
            let mut zero_cnt = 0usize;
            let mut j = i;
            while j < f_end {
                let rv = scratch[j].2;
                let r_start = j;
                while j < f_end && scratch[j].2 == rv {
                    j += 1;
                }
                let cnt = j - r_start;
                if cnt > max_sym {
                    max_sym = cnt;
                }
                if rv == 0 {
                    zero_cnt = cnt;
                }
                let p_joint = cnt as f64 / n;
                let p_res = res_ctx.res_p(rv);
                information += p_joint * (p_joint / (p_feature * p_res)).log2();
            }
            gain += max_sym.saturating_sub(zero_cnt);
            i = f_end;
        }
    }

    finalize_feature_score(
        res_ctx,
        vec![first, second],
        information,
        alphabet_size,
        gain,
        0,
    )
}

fn finalize_feature_score(
    res_ctx: &ResidualContext,
    feature_indices: Vec<usize>,
    information: f64,
    alphabet_size: usize,
    match_gain: usize,
    direct_matches: usize,
) -> FeatureScore {
    let mutual_information_bits = information.max(0.0);
    let correction = (alphabet_size.saturating_sub(1) as f64)
        * (res_ctx.alphabet_size.saturating_sub(1) as f64)
        / (2.0 * std::f64::consts::LN_2 * res_ctx.n_f64);
    FeatureScore {
        feature_indices,
        mutual_information_bits,
        corrected_mutual_information_bits: mutual_information_bits - correction,
        match_gain,
        direct_matches,
    }
}

pub(super) fn frequencies(values: impl IntoIterator<Item = u64>) -> BTreeMap<u64, usize> {
    let mut counts = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    counts
}

#[cfg(test)]
impl ResidualContext {
    pub(super) fn kt_base_and_cond_1d(&self, x: &[u64]) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_1 = Vec::new();
        let mut counts = Vec::new();
        let l_cond = kt.l_cond_1d(x, &mut kt_1, &mut counts);
        (kt.l_base, l_cond)
    }

    pub(super) fn kt_base_and_cond_2d(&self, x0: &[u64], x1: &[u64]) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_2 = Vec::new();
        let mut counts = Vec::new();
        let l_cond = kt.l_cond_2d(x0, x1, &mut kt_2, &mut counts);
        (kt.l_base, l_cond)
    }
}
