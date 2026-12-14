use super::*;

pub(super) struct PrequentialKtContext {
    k_eff: u8,
    r_tilde: Vec<u64>,
    r_tilde_zero_count: usize,
    log2_rising_half: Vec<f64>,
    kt_denom_prefix: Vec<f64>,
    marg_surprisal: Vec<f64>,
    l_base: f64,
    shift_penalty: f64,
}

impl PrequentialKtContext {
    pub(super) fn new(residuals: &[u64], width: Width, mode: ResidualFeedbackMode) -> Self {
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
        let mut sum_rising = 0.0f64;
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
                    sum_rising += log2_rising_half[c];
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
                sum_rising += log2_rising_half[i - start];
            }
        }
        let l_base = kt_denom_prefix[len] - sum_rising;
        let shift_penalty = (l_base - (len as f64) * f64::from(k_eff)).max(0.0);
        let r_tilde_zero_count = r_tilde.iter().filter(|&&v| v == 0).count();

        Self {
            k_eff,
            r_tilde,
            r_tilde_zero_count,
            log2_rising_half,
            kt_denom_prefix,
            marg_surprisal,
            l_base,
            shift_penalty,
        }
    }

    #[inline]
    fn l_kt_from_small_hist_with_mg(&self, hist: &[u16]) -> (f64, usize) {
        let len = self.r_tilde.len();
        let mut sum_rising = 0.0f64;
        let mut max_count = 0usize;
        for &c_u16 in hist {
            let c = usize::from(c_u16);
            if c > 0 {
                max_count = max_count.max(c);
                sum_rising += self.log2_rising_half[c];
            }
        }
        (
            self.kt_denom_prefix[len] - sum_rising,
            max_count.saturating_sub(self.r_tilde_zero_count),
        )
    }

    fn l_kt_stream_sorted_with_mg(&self, values: &[u64], z_scratch: &mut Vec<u64>) -> (f64, usize) {
        let len = values.len();
        z_scratch.clear();
        z_scratch.extend_from_slice(values);
        z_scratch.sort_unstable();
        let mut i = 0;
        let mut sum_rising = 0.0f64;
        let mut max_count = 0usize;
        while i < len {
            let sym = z_scratch[i];
            let start = i;
            while i < len && z_scratch[i] == sym {
                i += 1;
            }
            let count = i - start;
            max_count = max_count.max(count);
            sum_rising += self.log2_rising_half[count];
        }
        (
            self.kt_denom_prefix[len] - sum_rising,
            max_count.saturating_sub(self.r_tilde_zero_count),
        )
    }

    fn l_kt_stream_with_mg(&self, values: &[u64], z_scratch: &mut Vec<u64>) -> (f64, usize) {
        let len = values.len();
        if len == self.r_tilde.len() && len <= u16::MAX as usize {
            if self.k_eff <= 4 {
                let card = 1usize << self.k_eff;
                let mut small = [0u16; 16];
                for &v in values {
                    small[v as usize] += 1;
                }
                return self.l_kt_from_small_hist_with_mg(&small[..card]);
            }
            if self.k_eff <= 8 {
                let card = 1usize << self.k_eff;
                let mut small = [0u16; 256];
                for &v in values {
                    small[v as usize] += 1;
                }
                return self.l_kt_from_small_hist_with_mg(&small[..card]);
            }
        }
        self.l_kt_stream_sorted_with_mg(values, z_scratch)
    }

    fn eval_small_cond_cells(
        &self,
        ctx_n: &[u16],
        first_t: &[u16],
        cell_marg: &[f64],
        joint: &[u16],
        stride: usize,
        r_card: usize,
    ) -> (f64, usize) {
        if self.r_tilde.is_empty() {
            return (0.0, 0);
        }
        let mut any_repeat = false;
        let mut run_count = 0usize;
        let mut total = 0.0f64;
        let mut cond_mg = 0usize;
        let k_eff_f64 = f64::from(self.k_eff);
        for (xi, ((&n_x_u16, &t_1_u16), &marg_sum)) in
            ctx_n.iter().zip(first_t).zip(cell_marg).enumerate()
        {
            let n_x = usize::from(n_x_u16);
            if n_x == 0 {
                continue;
            }
            run_count += 1;
            let t_1 = usize::from(t_1_u16);
            if n_x == 1 {
                total += self.marg_surprisal[t_1];
            } else {
                let base = xi * stride;
                let zero_cnt = usize::from(joint[base]);
                let mut max_sym = 0usize;
                let mut sum_rising = 0.0f64;
                let mut cell_has_repeat = false;
                for &c_u16 in &joint[base..base + r_card] {
                    let c = usize::from(c_u16);
                    if c > 0 {
                        max_sym = max_sym.max(c);
                        if c >= 2 {
                            cell_has_repeat = true;
                            any_repeat = true;
                        }
                        sum_rising += self.log2_rising_half[c];
                    }
                }
                cond_mg += max_sym.saturating_sub(zero_cnt);
                if !cell_has_repeat {
                    // Every symbol in the cell appeared once (zero within-cell repeats):
                    // charge marginal surprisal sum to extend singleton shattering invariance.
                    total += marg_sum;
                } else {
                    let cell_kt = self.kt_denom_prefix[n_x] - sum_rising;
                    total += self.marg_surprisal[t_1] + (cell_kt - k_eff_f64);
                }
            }
        }
        let l_cond = if !any_repeat || run_count <= 1 {
            self.l_base
        } else {
            total
        };
        (l_cond, cond_mg)
    }

    fn l_cond_from_sorted<K: Eq + Copy>(&self, entries: &[(K, u64, usize)]) -> (f64, usize) {
        let len = entries.len();
        if len == 0 {
            return (0.0, 0);
        }
        let mut any_repeat = false;
        let mut run_count = 0usize;
        let mut total = 0.0f64;
        let mut cond_mg = 0usize;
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
                let mut t_1 = entries[i].2;
                let mut cell_marg_sum = 0.0f64;
                let mut zero_cnt = 0usize;
                let mut max_sym = 0usize;
                let mut sum_rising = 0.0f64;
                let mut cell_has_repeat = false;
                let mut j = i;
                while j < end {
                    let r_sym = entries[j].1;
                    let r_start = j;
                    while j < end && entries[j].1 == r_sym {
                        let t = entries[j].2;
                        t_1 = t_1.min(t);
                        cell_marg_sum += self.marg_surprisal[t];
                        j += 1;
                    }
                    let count = j - r_start;
                    if r_sym == 0 {
                        zero_cnt = count;
                    }
                    max_sym = max_sym.max(count);
                    if count >= 2 {
                        cell_has_repeat = true;
                        any_repeat = true;
                    }
                    sum_rising += self.log2_rising_half[count];
                }
                cond_mg += max_sym.saturating_sub(zero_cnt);
                if !cell_has_repeat {
                    total += cell_marg_sum;
                } else {
                    let cell_kt = self.kt_denom_prefix[n_x] - sum_rising;
                    total += self.marg_surprisal[t_1] + (cell_kt - k_eff_f64);
                }
            }
            i = end;
        }
        let l_cond = if !any_repeat || run_count <= 1 {
            self.l_base
        } else {
            total
        };
        (l_cond, cond_mg)
    }

    fn l_cond_1d_sorted(&self, x: &[u64], kt_1: &mut Vec<(u64, u64, usize)>) -> (f64, usize) {
        kt_1.clear();
        kt_1.reserve(self.r_tilde.len().saturating_sub(kt_1.capacity()));
        for (t, (&xv, &rt)) in x.iter().zip(&self.r_tilde).enumerate() {
            kt_1.push((xv, rt, t));
        }
        kt_1.sort_unstable();
        self.l_cond_from_sorted(kt_1)
    }

    fn l_cond_1d_with_bits(
        &self,
        x: &[u64],
        x_bits: u8,
        kt_1: &mut Vec<(u64, u64, usize)>,
    ) -> (f64, usize) {
        #[allow(clippy::too_many_arguments)]
        fn fill_cells(
            x: &[u64],
            r_tilde: &[u64],
            marg_surprisal: &[f64],
            shift: u32,
            ctx_n: &mut [u16],
            first_t: &mut [u16],
            cell_marg: &mut [f64],
            joint: &mut [u16],
        ) {
            for (t, (&xv, &rt)) in x.iter().zip(r_tilde).enumerate() {
                let xi = xv as usize;
                if ctx_n[xi] == 0 {
                    first_t[xi] = t as u16;
                }
                ctx_n[xi] += 1;
                cell_marg[xi] += marg_surprisal[t];
                joint[(xi << shift) | (rt as usize)] += 1;
            }
        }
        let len = self.r_tilde.len();
        if len <= u16::MAX as usize {
            if x_bits <= 4 && self.k_eff <= 4 {
                let x_card = 1usize << x_bits;
                let mut ctx_n = [0u16; 16];
                let mut first_t = [u16::MAX; 16];
                let mut cell_marg = [0.0f64; 16];
                let mut joint = [0u16; 256];
                fill_cells(
                    x,
                    &self.r_tilde,
                    &self.marg_surprisal,
                    4,
                    &mut ctx_n,
                    &mut first_t,
                    &mut cell_marg,
                    &mut joint,
                );
                return self.eval_small_cond_cells(
                    &ctx_n[..x_card],
                    &first_t[..x_card],
                    &cell_marg[..x_card],
                    &joint,
                    16,
                    1usize << self.k_eff,
                );
            }
            if x_bits == 1 && self.k_eff <= 8 {
                let mut ctx_n = [0u16; 2];
                let mut first_t = [u16::MAX; 2];
                let mut cell_marg = [0.0f64; 2];
                let mut joint = [0u16; 512];
                fill_cells(
                    x,
                    &self.r_tilde,
                    &self.marg_surprisal,
                    8,
                    &mut ctx_n,
                    &mut first_t,
                    &mut cell_marg,
                    &mut joint,
                );
                return self.eval_small_cond_cells(
                    &ctx_n,
                    &first_t,
                    &cell_marg,
                    &joint,
                    256,
                    1usize << self.k_eff,
                );
            }
        }
        self.l_cond_1d_sorted(x, kt_1)
    }

    fn l_cond_2d_sorted(
        &self,
        x0: &[u64],
        x1: &[u64],
        kt_2: &mut Vec<((u64, u64), u64, usize)>,
    ) -> (f64, usize) {
        kt_2.clear();
        kt_2.reserve(self.r_tilde.len().saturating_sub(kt_2.capacity()));
        for (t, ((&v0, &v1), &rt)) in x0.iter().zip(x1).zip(&self.r_tilde).enumerate() {
            kt_2.push(((v0, v1), rt, t));
        }
        kt_2.sort_unstable();
        self.l_cond_from_sorted(kt_2)
    }
}

fn log_sum_exp_mixture(channels: &[f64]) -> f64 {
    let c = channels.len();
    debug_assert!(c >= 1);
    if c == 1 {
        return channels[0];
    }
    let l_min = channels.iter().copied().fold(f64::INFINITY, f64::min);
    let ln2 = std::f64::consts::LN_2;
    let sum_exp: f64 = channels
        .iter()
        .map(|&l_c| {
            let d = l_c - l_min;
            if d > 55.0 { 0.0 } else { (-d * ln2).exp() }
        })
        .sum();
    l_min + (c as f64).log2() - sum_exp.ln() * std::f64::consts::LOG2_E
}

/// Exact $O(W)$ 2-adic Newton-Hensel modal ring slope estimator over $\mathbb{Z}/2^k\mathbb{Z}$
/// (`DR #66e`, `UMQ-2`, active strictly for $k \ge 3$).
#[must_use]
pub(in crate::structural::growth) fn infer_modal_ring_slope(
    width: Width,
    f0: &[u64],
    r_tilde: &[u64],
) -> Option<u64> {
    let k = width.bits();
    let n = f0.len().min(r_tilde.len());
    if k < 3 || n < 3 {
        return None;
    }
    let mask = width.mask();
    let mut candidates: Vec<(u8, u64)> = Vec::with_capacity(n - 1);
    for t in 1..n {
        let df = width.sub(f0[t], f0[t - 1]);
        if df == 0 {
            continue;
        }
        let v = df.trailing_zeros() as u8;
        if v >= k {
            continue;
        }
        let dr = width.sub(r_tilde[t], r_tilde[t - 1]);
        if v > 0 {
            let v_mask = (1u64 << v) - 1;
            if (dr & v_mask) != 0 {
                continue;
            }
        }
        let u = df >> v;
        let sub_bits = k - v;
        let sub_mask = if sub_bits == 64 {
            u64::MAX
        } else {
            (1u64 << sub_bits) - 1
        };
        let mut inv = 1u64;
        for _ in 0..6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(u.wrapping_mul(inv)));
        }
        inv &= sub_mask;
        let a_t = ((dr >> v).wrapping_mul(inv)) & sub_mask;
        if v == 0 && (a_t == 0 || a_t == 1 || a_t == mask) {
            continue;
        }
        if v > 0 && a_t == 0 {
            continue;
        }
        candidates.push((v, a_t));
    }
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_unstable();
    let mut best_pair: Option<(u8, u64)> = None;
    let mut best_count = 0usize;
    let mut i = 0usize;
    while i < candidates.len() {
        let pair = candidates[i];
        let mut j = i + 1;
        while j < candidates.len() && candidates[j] == pair {
            j += 1;
        }
        let count = j - i;
        if count > best_count {
            best_count = count;
            best_pair = Some(pair);
        }
        i = j;
    }
    if best_count >= 2 {
        best_pair.map(|(_, a_hat)| a_hat)
    } else {
        None
    }
}

/// Infers the modal affine law `(a_hat, b_hat)` such that `r_tilde[t] == a_hat * f0[t] + b_hat mod 2^k`
/// (`DR #66e`, `k >= 3`).
#[must_use]
pub(in crate::structural::growth) fn infer_modal_ring_affine(
    width: Width,
    f0: &[u64],
    r_tilde: &[u64],
) -> Option<(u64, u64)> {
    let a_hat = infer_modal_ring_slope(width, f0, r_tilde)?;
    let n = f0.len().min(r_tilde.len());
    let mut intercepts: Vec<u64> = (0..n)
        .map(|t| width.sub(r_tilde[t], width.mul(a_hat, f0[t])))
        .collect();
    intercepts.sort_unstable();
    let mut best_b = intercepts[0];
    let mut best_count = 0usize;
    let mut i = 0usize;
    while i < intercepts.len() {
        let b = intercepts[i];
        let mut j = i + 1;
        while j < intercepts.len() && intercepts[j] == b {
            j += 1;
        }
        let count = j - i;
        if count > best_count {
            best_count = count;
            best_b = b;
        }
        i = j;
    }
    Some((a_hat, best_b))
}

fn score_singleton_affine_kt(
    width: Width,
    kt: &PrequentialKtContext,
    f0: &[u64],
    scratch: &mut DiagnosticScratch,
) -> (f64, usize) {
    let Some(a_hat) = infer_modal_ring_slope(width, f0, &kt.r_tilde) else {
        return (f64::INFINITY, 0);
    };
    scratch.z_buf.clear();
    scratch.z_buf.extend(
        kt.r_tilde
            .iter()
            .zip(f0)
            .map(|(&rt, &fv)| width.sub(rt, width.mul(a_hat, fv))),
    );
    let (l_z, mg_z) = kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
    let l_aff = f64::from(width.bits()) + l_z;
    let mg_aff = if l_aff < kt.l_base - kt.shift_penalty {
        mg_z
    } else {
        0
    };
    (l_aff, mg_aff)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn score_singleton_kt_with_context(
    res_ctx: &ResidualContext,
    kt: &PrequentialKtContext,
    residuals: &[u64],
    feature_idx: usize,
    f0: &[u64],
    delta_l_index: f64,
    scratch: &mut DiagnosticScratch,
) -> FeatureScore {
    let direct_matches = f0.iter().zip(residuals).filter(|&(v0, r)| v0 == r).count();
    let bits = res_ctx.width.bits();
    let len = kt.r_tilde.len();
    let (l_mix, match_gain) = if bits == 1 {
        let (l_cond, cond_mg) = kt.l_cond_1d_with_bits(f0, bits, &mut scratch.kt_1);
        scratch.z_buf.clear();
        scratch
            .z_buf
            .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| rt ^ fv));
        let (l_xor, xor_mg) = kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
        (log_sum_exp_mixture(&[l_cond, l_xor]), cond_mg.max(xor_mg))
    } else if res_ctx.mode == ResidualFeedbackMode::Graded {
        let (channels_5, mg_5) = if bits <= 4 && len <= u16::MAX as usize {
            score_singleton_kt_graded_small(kt, bits, f0)
        } else {
            let w = res_ctx.width;
            let (l_cond, cond_mg) = kt.l_cond_1d_with_bits(f0, bits, &mut scratch.kt_1);
            scratch.z_buf.clear();
            scratch
                .z_buf
                .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.sub(rt, fv)));
            let (l_sub, mg_sub) = kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
            scratch.z_buf.clear();
            scratch
                .z_buf
                .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.add(rt, fv)));
            let (l_add, mg_add) = kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
            scratch.z_buf.clear();
            scratch.z_buf.extend(
                kt.r_tilde
                    .iter()
                    .zip(f0)
                    .map(|(&rt, &fv)| w.sub(rt, u64::from(fv == 0))),
            );
            let (l_sub_eqz, mg_sub_eqz) =
                kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
            scratch.z_buf.clear();
            scratch.z_buf.extend(
                kt.r_tilde
                    .iter()
                    .zip(f0)
                    .map(|(&rt, &fv)| w.add(rt, u64::from(fv == 0))),
            );
            let (l_add_eqz, mg_add_eqz) =
                kt.l_kt_stream_with_mg(&scratch.z_buf, &mut scratch.z_work);
            (
                [l_cond, l_sub, l_add, l_sub_eqz, l_add_eqz],
                cond_mg
                    .max(mg_sub)
                    .max(mg_add)
                    .max(mg_sub_eqz)
                    .max(mg_add_eqz),
            )
        };
        if bits >= 3 {
            let (l_affine, mg_affine) = score_singleton_affine_kt(res_ctx.width, kt, f0, scratch);
            (
                log_sum_exp_mixture(&[
                    channels_5[0],
                    channels_5[1],
                    channels_5[2],
                    channels_5[3],
                    channels_5[4],
                    l_affine,
                ]),
                mg_5.max(mg_affine),
            )
        } else {
            (log_sum_exp_mixture(&channels_5), mg_5)
        }
    } else {
        let (l_cond, cond_mg) = kt.l_cond_1d_with_bits(f0, bits, &mut scratch.kt_1);
        scratch.z_buf.clear();
        scratch
            .z_buf
            .extend(f0.iter().map(|&fv| u64::from(fv == 0)));
        let (l_cond_eqz, eqz_mg) = kt.l_cond_1d_with_bits(&scratch.z_buf, 1, &mut scratch.kt_1);
        (
            log_sum_exp_mixture(&[l_cond, l_cond_eqz]),
            cond_mg.max(eqz_mg),
        )
    };
    let l_eff_base = kt.l_base - kt.shift_penalty;
    let raw_gain_bits = (l_eff_base - l_mix).max(0.0);
    let net_gain_bits = (l_eff_base - l_mix) - delta_l_index;
    FeatureScore {
        feature_indices: vec![feature_idx],
        mutual_information_bits: raw_gain_bits / res_ctx.n_f64,
        corrected_mutual_information_bits: net_gain_bits / res_ctx.n_f64,
        match_gain,
        direct_matches,
    }
}

fn score_singleton_kt_graded_small(
    kt: &PrequentialKtContext,
    bits: u8,
    f0: &[u64],
) -> ([f64; 5], usize) {
    let r_card = 1usize << bits;
    let mask = r_card - 1;
    let mut ctx_n = [0u16; 16];
    let mut first_t = [u16::MAX; 16];
    let mut cell_marg = [0.0f64; 16];
    let mut joint = [0u16; 256];
    for (t, (&fv, &rt)) in f0.iter().zip(&kt.r_tilde).enumerate() {
        let xi = fv as usize;
        if ctx_n[xi] == 0 {
            first_t[xi] = t as u16;
        }
        ctx_n[xi] += 1;
        cell_marg[xi] += kt.marg_surprisal[t];
        joint[(xi << 4) | (rt as usize)] += 1;
    }
    let (l_cond, cond_mg) = kt.eval_small_cond_cells(
        &ctx_n[..r_card],
        &first_t[..r_card],
        &cell_marg[..r_card],
        &joint,
        16,
        r_card,
    );
    let mut hist_sub = [0u16; 16];
    let mut hist_add = [0u16; 16];
    let mut hist_sub_eqz = [0u16; 16];
    let mut hist_add_eqz = [0u16; 16];
    for (xi, &n_cell) in ctx_n.iter().enumerate().take(r_card) {
        if n_cell == 0 {
            continue;
        }
        let eqz = usize::from(xi == 0);
        let base = xi << 4;
        for rt in 0..r_card {
            let c = joint[base | rt];
            if c > 0 {
                hist_sub[(rt + r_card - xi) & mask] += c;
                hist_add[(rt + xi) & mask] += c;
                hist_sub_eqz[(rt + r_card - eqz) & mask] += c;
                hist_add_eqz[(rt + eqz) & mask] += c;
            }
        }
    }
    let (l_sub, mg_sub) = kt.l_kt_from_small_hist_with_mg(&hist_sub[..r_card]);
    let (l_add, mg_add) = kt.l_kt_from_small_hist_with_mg(&hist_add[..r_card]);
    let (l_sub_eqz, mg_sub_eqz) = kt.l_kt_from_small_hist_with_mg(&hist_sub_eqz[..r_card]);
    let (l_add_eqz, mg_add_eqz) = kt.l_kt_from_small_hist_with_mg(&hist_add_eqz[..r_card]);
    (
        [l_cond, l_sub, l_add, l_sub_eqz, l_add_eqz],
        cond_mg
            .max(mg_sub)
            .max(mg_add)
            .max(mg_sub_eqz)
            .max(mg_add_eqz),
    )
}

#[inline]
fn proj_add_eqz0(w: Width, a: u64, b: u64) -> u64 {
    w.add(a, u64::from(b == 0))
}

#[inline]
fn proj_add_eqz1(w: Width, a: u64, b: u64) -> u64 {
    w.add(b, u64::from(a == 0))
}

#[inline]
fn proj_mul_eqz0(_w: Width, a: u64, b: u64) -> u64 {
    if b == 0 { a } else { 0 }
}

#[inline]
fn proj_mul_eqz1(_w: Width, a: u64, b: u64) -> u64 {
    if a == 0 { b } else { 0 }
}

const PAIR_PROJECTIONS: [fn(Width, u64, u64) -> u64; 7] = [
    Width::add,
    Width::sub,
    Width::mul,
    proj_add_eqz0,
    proj_add_eqz1,
    proj_mul_eqz0,
    proj_mul_eqz1,
];

fn score_pair_kt_k1(kt: &PrequentialKtContext, f0: &[u64], f1: &[u64]) -> (f64, usize) {
    let mut ctx_n = [0u16; 4];
    let mut first_t = [u16::MAX; 4];
    let mut cell_marg = [0.0f64; 4];
    let mut joint = [0u16; 8];
    for (t, ((&v0, &v1), &rt)) in f0.iter().zip(f1).zip(&kt.r_tilde).enumerate() {
        let fk = ((v0 as usize) << 1) | (v1 as usize);
        if ctx_n[fk] == 0 {
            first_t[fk] = t as u16;
        }
        ctx_n[fk] += 1;
        cell_marg[fk] += kt.marg_surprisal[t];
        joint[(fk << 1) | (rt as usize)] += 1;
    }
    let (l_cond_pair, cond_mg) =
        kt.eval_small_cond_cells(&ctx_n, &first_t, &cell_marg, &joint, 2, 2);
    let mut hist_add = [0u16; 2];
    let mut hist_mul = [0u16; 2];
    for (fk, &n_cell) in ctx_n.iter().enumerate() {
        if n_cell == 0 {
            continue;
        }
        let v0 = fk >> 1;
        let v1 = fk & 1;
        let add_bit = v0 ^ v1;
        let mul_bit = v0 & v1;
        let base = fk << 1;
        for rt in 0..2usize {
            let c = joint[base | rt];
            if c > 0 {
                hist_add[rt ^ add_bit] += c;
                hist_mul[rt ^ mul_bit] += c;
            }
        }
    }
    let (l_add, mg_add) = kt.l_kt_from_small_hist_with_mg(&hist_add);
    let (l_mul, mg_mul) = kt.l_kt_from_small_hist_with_mg(&hist_mul);
    (
        log_sum_exp_mixture(&[l_cond_pair, l_add, l_mul]),
        cond_mg.max(mg_add).max(mg_mul),
    )
}

#[inline]
fn k2_projs(v0: usize, v1: usize) -> [usize; 7] {
    [
        (v0 + v1) & 3,
        (v0 + 4 - v1) & 3,
        (v0 * v1) & 3,
        (v0 + usize::from(v1 == 0)) & 3,
        (v1 + usize::from(v0 == 0)) & 3,
        if v1 == 0 { v0 } else { 0 },
        if v0 == 0 { v1 } else { 0 },
    ]
}

fn score_pair_kt_k2(
    kt: &PrequentialKtContext,
    mode: ResidualFeedbackMode,
    f0: &[u64],
    f1: &[u64],
) -> (f64, usize) {
    let mut ctx_n = [0u16; 16];
    let mut first_t = [u16::MAX; 16];
    let mut cell_marg = [0.0f64; 16];
    let mut joint = [0u16; 64];
    for (t, ((&v0, &v1), &rt)) in f0.iter().zip(f1).zip(&kt.r_tilde).enumerate() {
        let fk = ((v0 as usize) << 2) | (v1 as usize);
        if ctx_n[fk] == 0 {
            first_t[fk] = t as u16;
        }
        ctx_n[fk] += 1;
        cell_marg[fk] += kt.marg_surprisal[t];
        joint[(fk << 2) | (rt as usize)] += 1;
    }
    let r_card = 1usize << kt.k_eff;
    let (l_cond_pair, cond_mg) =
        kt.eval_small_cond_cells(&ctx_n, &first_t, &cell_marg, &joint, 4, r_card);
    let mut eq_n = [0u16; 2];
    let mut eq_first = [u16::MAX; 2];
    let mut eq_marg = [0.0f64; 2];
    let mut eq_joint = [0u16; 8];

    if mode == ResidualFeedbackMode::Graded {
        let mut hist_minus = [[0u16; 4]; 7];
        let mut hist_plus = [[0u16; 4]; 7];
        for (fk, &n_cell) in ctx_n.iter().enumerate() {
            if n_cell == 0 {
                continue;
            }
            let (v0, v1) = (fk >> 2, fk & 3);
            let zi = usize::from(v0 == v1);
            eq_n[zi] += n_cell;
            eq_first[zi] = eq_first[zi].min(first_t[fk]);
            eq_marg[zi] += cell_marg[fk];
            let projs = k2_projs(v0, v1);
            let base = fk << 2;
            for rt in 0..4usize {
                let c = joint[base | rt];
                if c > 0 {
                    eq_joint[(zi << 2) | rt] += c;
                    for (p_idx, &p) in projs.iter().enumerate() {
                        hist_minus[p_idx][(rt + 4 - p) & 3] += c;
                        hist_plus[p_idx][(rt + p) & 3] += c;
                    }
                }
            }
        }
        let mut channels = [0.0f64; 16];
        channels[0] = l_cond_pair;
        let mut best_mg = cond_mg;
        for p_idx in 0..7 {
            let (l_m, mg_m) = kt.l_kt_from_small_hist_with_mg(&hist_minus[p_idx]);
            let (l_p, mg_p) = kt.l_kt_from_small_hist_with_mg(&hist_plus[p_idx]);
            channels[1 + 2 * p_idx] = l_m;
            channels[2 + 2 * p_idx] = l_p;
            best_mg = best_mg.max(mg_m).max(mg_p);
        }
        let (l_eq, mg_eq) = kt.eval_small_cond_cells(&eq_n, &eq_first, &eq_marg, &eq_joint, 4, 4);
        channels[15] = l_eq;
        (log_sum_exp_mixture(&channels), best_mg.max(mg_eq))
    } else {
        let mut proj_n = [[0u16; 4]; 7];
        let mut proj_first = [[u16::MAX; 4]; 7];
        let mut proj_marg = [[0.0f64; 4]; 7];
        let mut proj_joint = [[0u16; 8]; 7];
        for (fk, &n_cell) in ctx_n.iter().enumerate() {
            if n_cell == 0 {
                continue;
            }
            let (v0, v1) = (fk >> 2, fk & 3);
            let zi = usize::from(v0 == v1);
            eq_n[zi] += n_cell;
            eq_first[zi] = eq_first[zi].min(first_t[fk]);
            eq_marg[zi] += cell_marg[fk];
            let base = fk << 2;
            let (c0, c1) = (joint[base], joint[base | 1]);
            eq_joint[zi << 2] += c0;
            eq_joint[(zi << 2) | 1] += c1;
            for (p_idx, &p) in k2_projs(v0, v1).iter().enumerate() {
                proj_n[p_idx][p] += n_cell;
                proj_first[p_idx][p] = proj_first[p_idx][p].min(first_t[fk]);
                proj_marg[p_idx][p] += cell_marg[fk];
                proj_joint[p_idx][p << 1] += c0;
                proj_joint[p_idx][(p << 1) | 1] += c1;
            }
        }
        let mut channels = [0.0f64; 9];
        channels[0] = l_cond_pair;
        let mut best_mg = cond_mg;
        for p_idx in 0..7 {
            let (l_proj, mg_proj) = kt.eval_small_cond_cells(
                &proj_n[p_idx],
                &proj_first[p_idx],
                &proj_marg[p_idx],
                &proj_joint[p_idx],
                2,
                2,
            );
            channels[1 + p_idx] = l_proj;
            best_mg = best_mg.max(mg_proj);
        }
        let (l_eq, mg_eq) = kt.eval_small_cond_cells(&eq_n, &eq_first, &eq_marg, &eq_joint, 4, 2);
        channels[8] = l_eq;
        (log_sum_exp_mixture(&channels), best_mg.max(mg_eq))
    }
}

fn score_pair_kt_general(
    kt: &PrequentialKtContext,
    w: Width,
    mode: ResidualFeedbackMode,
    f0: &[u64],
    f1: &[u64],
    scratch: &mut DiagnosticScratch,
    sorted_only: bool,
) -> (f64, usize) {
    let bits = w.bits();
    let (l_cond_pair, cond_mg) = kt.l_cond_2d_sorted(f0, f1, &mut scratch.kt_2);
    let eval_stream =
        |buf: &mut Vec<u64>, work: &mut Vec<u64>, it: &mut dyn Iterator<Item = u64>| {
            buf.clear();
            buf.extend(it);
            if sorted_only {
                kt.l_kt_stream_sorted_with_mg(buf, work)
            } else {
                kt.l_kt_stream_with_mg(buf, work)
            }
        };
    let eval_cond1d = |buf: &mut Vec<u64>,
                       x_bits: u8,
                       kt_1: &mut Vec<(u64, u64, usize)>,
                       it: &mut dyn Iterator<Item = u64>| {
        buf.clear();
        buf.extend(it);
        if sorted_only {
            kt.l_cond_1d_sorted(buf, kt_1)
        } else {
            kt.l_cond_1d_with_bits(buf, x_bits, kt_1)
        }
    };

    if bits == 1 {
        let mut add_it = kt
            .r_tilde
            .iter()
            .zip(f0.iter().zip(f1))
            .map(|(&rt, (&a, &b))| rt ^ w.add(a, b));
        let (l_add, mg_add) = eval_stream(&mut scratch.z_buf, &mut scratch.z_work, &mut add_it);
        let mut mul_it = kt
            .r_tilde
            .iter()
            .zip(f0.iter().zip(f1))
            .map(|(&rt, (&a, &b))| rt ^ w.mul(a, b));
        let (l_mul, mg_mul) = eval_stream(&mut scratch.z_buf, &mut scratch.z_work, &mut mul_it);
        return (
            log_sum_exp_mixture(&[l_cond_pair, l_add, l_mul]),
            cond_mg.max(mg_add).max(mg_mul),
        );
    }

    let mut eq_it = f0.iter().zip(f1).map(|(&a, &b)| u64::from(a == b));
    let (l_cond_eq, mg_eq) = eval_cond1d(&mut scratch.z_buf, 1, &mut scratch.kt_1, &mut eq_it);
    if mode == ResidualFeedbackMode::Graded {
        let mut channels = [0.0f64; 16];
        channels[0] = l_cond_pair;
        let mut best_mg = cond_mg.max(mg_eq);
        for (idx, &proj) in PAIR_PROJECTIONS.iter().enumerate() {
            let mut sub_it = kt
                .r_tilde
                .iter()
                .zip(f0.iter().zip(f1))
                .map(|(&rt, (&a, &b))| w.sub(rt, proj(w, a, b)));
            let (l_sub, mg_sub) = eval_stream(&mut scratch.z_buf, &mut scratch.z_work, &mut sub_it);
            channels[1 + 2 * idx] = l_sub;
            let mut add_it = kt
                .r_tilde
                .iter()
                .zip(f0.iter().zip(f1))
                .map(|(&rt, (&a, &b))| w.add(rt, proj(w, a, b)));
            let (l_add, mg_add) = eval_stream(&mut scratch.z_buf, &mut scratch.z_work, &mut add_it);
            channels[2 + 2 * idx] = l_add;
            best_mg = best_mg.max(mg_sub).max(mg_add);
        }
        channels[15] = l_cond_eq;
        (log_sum_exp_mixture(&channels), best_mg)
    } else {
        let mut channels = [0.0f64; 9];
        channels[0] = l_cond_pair;
        let mut best_mg = cond_mg.max(mg_eq);
        for (idx, &proj) in PAIR_PROJECTIONS.iter().enumerate() {
            let mut p_it = f0.iter().zip(f1).map(|(&a, &b)| proj(w, a, b));
            let (l_proj, mg_proj) =
                eval_cond1d(&mut scratch.z_buf, bits, &mut scratch.kt_1, &mut p_it);
            channels[1 + idx] = l_proj;
            best_mg = best_mg.max(mg_proj);
        }
        channels[8] = l_cond_eq;
        (log_sum_exp_mixture(&channels), best_mg)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn score_pair_kt_with_context(
    res_ctx: &ResidualContext,
    kt: &PrequentialKtContext,
    first: usize,
    second: usize,
    f0: &[u64],
    f1: &[u64],
    delta_l_index: f64,
    scratch: &mut DiagnosticScratch,
) -> FeatureScore {
    let w = res_ctx.width;
    let bits = w.bits();
    let len = kt.r_tilde.len();
    let (l_mix, match_gain) = if bits == 1 && len <= u16::MAX as usize {
        score_pair_kt_k1(kt, f0, f1)
    } else if bits == 2 && len <= u16::MAX as usize {
        score_pair_kt_k2(kt, res_ctx.mode, f0, f1)
    } else {
        score_pair_kt_general(kt, w, res_ctx.mode, f0, f1, scratch, false)
    };
    let l_eff_base = kt.l_base - kt.shift_penalty;
    let raw_gain_bits = (l_eff_base - l_mix).max(0.0);
    let net_gain_bits = (l_eff_base - l_mix) - delta_l_index;
    FeatureScore {
        feature_indices: vec![first, second],
        mutual_information_bits: raw_gain_bits / res_ctx.n_f64,
        corrected_mutual_information_bits: net_gain_bits / res_ctx.n_f64,
        match_gain,
        direct_matches: 0,
    }
}

#[cfg(test)]
impl ResidualContext {
    pub(in crate::structural::growth) fn kt_base_and_cond_1d(&self, x: &[u64]) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_1 = Vec::new();
        let (l_cond, _) = kt.l_cond_1d_with_bits(x, self.width.bits(), &mut kt_1);
        (kt.l_base, l_cond)
    }

    pub(in crate::structural::growth) fn kt_cond_1d_with_mg(
        &self,
        x: &[u64],
        x_bits: u8,
    ) -> (f64, usize) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_1 = Vec::new();
        kt.l_cond_1d_with_bits(x, x_bits, &mut kt_1)
    }

    pub(in crate::structural::growth) fn kt_base_and_cond_2d(
        &self,
        x0: &[u64],
        x1: &[u64],
    ) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_2 = Vec::new();
        let (l_cond, _) = kt.l_cond_2d_sorted(x0, x1, &mut kt_2);
        (kt.l_base, l_cond)
    }

    pub(in crate::structural::growth) fn kt_shift_penalty(&self) -> f64 {
        self.kt
            .as_ref()
            .expect("PrequentialKt context required")
            .shift_penalty
    }

    pub(in crate::structural::growth) fn kt_stream_fast_vs_sorted(
        &self,
        values: &[u64],
    ) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut z0 = Vec::new();
        let mut z1 = Vec::new();
        (
            kt.l_kt_stream_with_mg(values, &mut z0).0,
            kt.l_kt_stream_sorted_with_mg(values, &mut z1).0,
        )
    }

    pub(in crate::structural::growth) fn kt_cond_1d_fast_vs_sorted(
        &self,
        x: &[u64],
        x_bits: u8,
    ) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut kt_a = Vec::new();
        let mut kt_b = Vec::new();
        (
            kt.l_cond_1d_with_bits(x, x_bits, &mut kt_a).0,
            kt.l_cond_1d_sorted(x, &mut kt_b).0,
        )
    }

    pub(in crate::structural::growth) fn kt_pair_fast_vs_sorted(
        &self,
        f0: &[u64],
        f1: &[u64],
    ) -> (f64, f64) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let mut s_fast = DiagnosticScratch::default();
        let mut s_ref = DiagnosticScratch::default();
        let (fast, mg_fast) = match self.width.bits() {
            1 => score_pair_kt_k1(kt, f0, f1),
            2 => score_pair_kt_k2(kt, self.mode, f0, f1),
            _ => score_pair_kt_general(kt, self.width, self.mode, f0, f1, &mut s_fast, false),
        };
        let (reference, mg_ref) =
            score_pair_kt_general(kt, self.width, self.mode, f0, f1, &mut s_ref, true);
        assert_eq!(mg_fast, mg_ref, "fast vs sorted pair match_gain mismatch");
        (fast, reference)
    }

    pub(in crate::structural::growth) fn kt_singleton_fast_vs_general(
        &self,
        f0: &[u64],
    ) -> ((f64, usize), (f64, usize)) {
        let kt = self.kt.as_ref().expect("PrequentialKt context required");
        let bits = self.width.bits();
        let w = self.width;
        let (fast_ch, fast_mg) = score_singleton_kt_graded_small(kt, bits, f0);
        let fast = (log_sum_exp_mixture(&fast_ch), fast_mg);
        let mut scratch = DiagnosticScratch::default();
        let (l_cond, cond_mg) = kt.l_cond_1d_sorted(f0, &mut scratch.kt_1);
        scratch.z_buf.clear();
        scratch
            .z_buf
            .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.sub(rt, fv)));
        let (l_sub, mg_sub) = kt.l_kt_stream_sorted_with_mg(&scratch.z_buf, &mut scratch.z_work);
        scratch.z_buf.clear();
        scratch
            .z_buf
            .extend(kt.r_tilde.iter().zip(f0).map(|(&rt, &fv)| w.add(rt, fv)));
        let (l_add, mg_add) = kt.l_kt_stream_sorted_with_mg(&scratch.z_buf, &mut scratch.z_work);
        scratch.z_buf.clear();
        scratch.z_buf.extend(
            kt.r_tilde
                .iter()
                .zip(f0)
                .map(|(&rt, &fv)| w.sub(rt, u64::from(fv == 0))),
        );
        let (l_sub_eqz, mg_sub_eqz) =
            kt.l_kt_stream_sorted_with_mg(&scratch.z_buf, &mut scratch.z_work);
        scratch.z_buf.clear();
        scratch.z_buf.extend(
            kt.r_tilde
                .iter()
                .zip(f0)
                .map(|(&rt, &fv)| w.add(rt, u64::from(fv == 0))),
        );
        let (l_add_eqz, mg_add_eqz) =
            kt.l_kt_stream_sorted_with_mg(&scratch.z_buf, &mut scratch.z_work);
        let general = (
            log_sum_exp_mixture(&[l_cond, l_sub, l_add, l_sub_eqz, l_add_eqz]),
            cond_mg
                .max(mg_sub)
                .max(mg_add)
                .max(mg_sub_eqz)
                .max(mg_add_eqz),
        );
        (fast, general)
    }
}
