//! Single-precision spectral pieces of the synthesis pipeline:
//! source-frame preparation, phase generation, the row table and the
//! on-the-fly harmonic synthesis loop.  Float operations use `f32` unless
//! stated otherwise; double precision is used for `double` intermediates and
//! DFT operations.

use std::f64::consts::PI as PI64;

pub const ENGINE_N: u32 = 2049;
pub const ENGINE_MAX_FREQ: f32 = 22050.0;
pub const ENGINE_STRIDE: i32 = 2;

const F32_PI: f32 = 3.1415927410125732;
const F32_TAU: f32 = 6.2831854820251465;

// ---------------------------------------------------------------------------
// Minimal radix-2 complex FFT (un-normalized, f64)
// ---------------------------------------------------------------------------

pub fn fft_in_place(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!(n.is_power_of_two());
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = 2.0 * PI64 / len as f64 * if inverse { 1.0 } else { -1.0 };
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        for i in (0..n).step_by(len) {
            let mut w_re = 1.0f64;
            let mut w_im = 0.0f64;
            for k in 0..len / 2 {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + len / 2] * w_re - im[i + k + len / 2] * w_im;
                let v_im = re[i + k + len / 2] * w_im + im[i + k + len / 2] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + len / 2] = u_re - v_re;
                im[i + k + len / 2] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                let next_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
                w_im = next_im;
            }
        }
        len <<= 1;
    }
}

/// Forward real FFT of length `n` (negative exponent, un-normalized).
pub fn forward_real(input: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = input.len();
    let mut re = input.to_vec();
    let mut im = vec![0.0f64; n];
    fft_in_place(&mut re, &mut im, false);
    (re, im)
}

/// Un-normalized backward real DFT of length `n` from a half spectrum
/// `0..=n/2`.
pub fn inverse_real_from_half(re_half: &[f64], im_half: &[f64], n: usize) -> Vec<f64> {
    let half = n / 2;
    assert!(re_half.len() > half && im_half.len() > half);
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    re[0] = re_half[0];
    im[0] = im_half[0];
    re[half] = re_half[half];
    im[half] = im_half[half];
    for k in 1..half {
        re[k] = re_half[k];
        im[k] = im_half[k];
        re[n - k] = re_half[k];
        im[n - k] = -im_half[k];
    }
    fft_in_place(&mut re, &mut im, true);
    re
}

// ---------------------------------------------------------------------------
// Source frame preparation
// ---------------------------------------------------------------------------

/// Prepared source spectrum for one analysis frame.
#[derive(Debug, Clone)]
pub struct PreparedSpectrum {
    pub re: Vec<f32>,
    pub im: Vec<f32>,
}

/// Compute the prepared spectrum of a 2048-sample i16 PCM window.
///
/// `y[i] = (float)pcm[i] * wf[i]` placed circularly shifted by `-1024` in a
/// 4096-sample buffer (first half at 3072..4096, second half at 0..1024),
/// then an unnormalized real forward DFT of length 4096.  The caller copies
/// bins `0..=2048` and zeroes the Nyquist bin (bin 2048 comes from `buf[1]`).
pub fn prepare_source_frame(pcm: &[i16], window: &[f32]) -> PreparedSpectrum {
    let nwin = 2048usize;
    assert!(pcm.len() >= nwin);
    assert!(window.len() >= nwin);
    let fft_len = 4096usize;
    let mut buf = vec![0f32; fft_len + 2];
    for i in 0..nwin {
        let v = (pcm[i] as f32) * window[i];
        buf[(i + fft_len - 1024) % fft_len] = v;
    }
    crate::dse::fft::real_forward_dfti(fft_len, &mut buf);
    let bins = fft_len / 2 + 1;
    let mut re = vec![0f32; bins];
    let mut im = vec![0f32; bins];
    re[0] = buf[0];
    im[0] = 0.0;
    for k in 1..bins - 1 {
        re[k] = buf[2 * k];
        im[k] = buf[2 * k + 1];
    }
    // Nyquist: copy buf[1] (zero after the real post-step).
    re[bins - 1] = buf[1];
    im[bins - 1] = 0.0;
    PreparedSpectrum { re, im }
}

// ---------------------------------------------------------------------------
// Random number source and phase generation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MsvcRand {
    state: u32,
}

impl MsvcRand {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }
    /// Advance the linear congruential generator and return a 15-bit value.
    pub fn next(&mut self) -> u16 {
        self.state = self.state.wrapping_mul(214013).wrapping_add(2531011);
        ((self.state >> 16) & 0x7fff) as u16
    }
}

#[derive(Debug, Clone)]
pub struct PhaseGenerator {
    rand: MsvcRand,
    rand_table: Vec<f32>,
    table_ready: bool,
}

impl PhaseGenerator {
    /// Seed the generator with 23, the default seed used before synthesis.
    pub fn new() -> Self {
        Self {
            rand: MsvcRand::new(23),
            rand_table: vec![0.0; 1000],
            table_ready: false,
        }
    }

    pub fn reset(&mut self, seed: u32) {
        self.rand = MsvcRand::new(seed);
        self.table_ready = false;
    }

    fn ensure_table(&mut self) {
        if self.table_ready {
            return;
        }
        for i in 0..1000 {
            let r = self.rand.next() as f32;
            let mut x = r / 32767.0f32;
            x -= 0.5f32;
            x *= 2.0f32;
            x *= F32_PI;
            x *= 0.2f32;
            self.rand_table[i] = x;
        }
        self.table_ready = true;
    }

    /// Generate `ctx.phase` before the later phase-step subtraction.
    ///
    /// `amp` is the phase-modulation amplitude (0 normally).
    pub fn generate(
        &mut self,
        freqs: &[f32],
        levels: &[f32],
        phase_step: f32,
        amp: f32,
    ) -> Vec<f32> {
        self.ensure_table();
        let hcnt = freqs.len();
        let nc = hcnt.min(1024usize);
        // fftlen = 2 * 2^bit_length(nc+1).
        let mut fftlen: u32 = 1;
        let mut c = (nc as u32) + 1;
        while c != 0 {
            fftlen = fftlen.wrapping_shl(1);
            c >>= 1;
        }
        fftlen = fftlen.wrapping_shl(1);
        let n = fftlen as usize;
        let half = n / 2;

        // scale = 0.05f / (float)log10(e_double)
        let log10e = (2.7182817459106445f64).log10();
        let scale = 0.05f32 / (log10e as f32);

        // DFT chain for phase generation:
        // 1) fill the half-spectrum buffer (even floats, odd = 0), zeroed;
        // 2) real backward transform of length N, then scale by 1/N;
        // 3) fold: buf[k] += buf[N-k]; buf[N-k] = 0;
        // 4) unnormalized real forward transform of length N.
        let mut buf = vec![0f32; n + 2];
        if !freqs.is_empty() && freqs[0] > 0.0 {
            let mut lv = levels[0] + 13.0f32;
            if !(lv > -100.0f32) {
                lv = -100.0f32;
            }
            buf[0] = lv * scale;
        }
        for k in 1..=nc {
            let i = k - 1;
            if freqs[i] > 0.0 && levels[i] != 10000.0f32 {
                let mut lv = levels[i];
                if !(lv > -100.0f32) {
                    lv = -100.0f32;
                }
                buf[2 * k] = lv * scale;
            }
        }
        crate::dse::fft::real_backward_dfti(n, &mut buf);
        let norm = 1.0f32 / (n as f32);
        for x in buf[0..n].iter_mut() {
            *x *= norm;
        }
        for j in 1..half {
            buf[j] = buf[j] + buf[n - j];
            buf[n - j] = 0.0f32;
        }
        crate::dse::fft::real_forward_dfti(n, &mut buf);

        let mut phase = vec![0.0f32; hcnt];
        for h in 1..=hcnt {
            let base: f32 = if h <= half {
                // Read the imaginary part at float index 2*h+1 of the forward
                // transform output (the backward pass was scaled by 1/N).
                buf[2 * h + 1]
            } else {
                0.0
            };
            let mut mods = 0.0f32;
            if amp > 0.0 && (5..=999).contains(&h) {
                let mut t = freqs[h - 1] / 2000.0f32;
                if t < 1.0f32 {
                    t = 1.0f32;
                } else if t > 4.0f32 {
                    t = 4.0f32;
                }
                mods = amp * 2.0f32 * self.rand_table[h - 1] * t;
            }
            let total_add = if freqs[h - 1] > 4000.0f32 {
                let r = self.rand.next() as f32;
                let mut x = r / 32767.0f32;
                x -= 0.5f32;
                x *= 2.0f32;
                x *= F32_PI;
                x *= 0.2f32;
                x + mods
            } else {
                mods
            };
            let mut v = phase_step * F32_TAU;
            v *= h as f32;
            v += base;
            v += total_add;
            phase[h - 1] = wrap_phase_0_2pi(v);
        }
        phase
    }
}

impl Default for PhaseGenerator {
    fn default() -> Self {
        Self::new()
    }
}

/// Wrap an f32 phase into `[0, 2*pi)` using double-precision truncation
/// toward zero.
pub fn wrap_phase_0_2pi(v: f32) -> f32 {
    let vd = f64::from(v);
    let two = 2.0f64 * PI64;
    if 0.0 > vd {
        let turn_count = (vd / two) as i32; // trunc toward zero
        let d = (turn_count as f64) * two - two;
        (vd - d) as f32
    } else if vd < two {
        v
    } else {
        let turn_count = (vd / two) as i32;
        (vd - (turn_count as f64) * two) as f32
    }
}

/// Phase update after synthesis: subtract `h * (step * 2*pi)` (f32) and wrap
/// into `[0, 2*pi)`.
pub fn advance_phases(phase_pre: &[f32], phase_step: f32) -> Vec<f32> {
    let step_tau = phase_step * F32_TAU;
    phase_pre
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let h = (i + 1) as f32;
            let sub = step_tau * h;
            wrap_phase_0_2pi(p - sub)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Harmonic row table (500 entries)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TableRow {
    pub src: i32,
    pub aligned: i32,
    pub phase_diff: f32,
    pub cos: f32,
    pub sin: f32,
    pub gain: f32,
}

#[derive(Debug, Clone)]
pub struct SynthTable {
    pub rows: Vec<TableRow>,
}

impl Default for SynthTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SynthTable {
    pub fn new() -> Self {
        Self {
            rows: vec![TableRow::default(); 500],
        }
    }

    /// Convert stored pitch cents to Hz when bit 31 of the flags is set.
    pub fn pitch_to_hz(value: f32, flags: u32) -> f32 {
        if flags & 0x8000_0000 != 0 {
            let cents = f64::from(value);
            (((2.0f64).powf(cents / 1200.0)) * 440.0) as f32
        } else {
            value
        }
    }

    /// Rebuild the 500 rows in place. Returns `true` if a NaN gain was
    /// produced, in which case synthesis clears `ctx.re/im` and skips the
    /// output loop.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        ctx_freq: &[f32],
        ctx_level: &[f32],
        ctx_phase: &[f32],
        ctx_hcnt: usize,
        ctx_pitch: f32,
        ctx_flags: u32,
        ch_freq: &[f32],
        ch_level: &[f32],
        ch_phase: &[f32],
        ch_hcnt: usize,
        ch_pitch: f32,
        ch_flags: u32,
        k_gain: f32,
        max_freq: f32,
    ) -> bool {
        let p = Self::pitch_to_hz(ctx_pitch, ctx_flags);
        let s = Self::pitch_to_hz(ch_pitch, ch_flags);
        let _ = s; // S is only used by the output loop
        let last = ch_hcnt as i32 - 1;
        let mut nan_gain = false;
        for r in 0..500usize {
            let row = &mut self.rows[r];
            if r >= ctx_hcnt {
                row.src = -1;
                row.aligned = -1;
                continue;
            }
            row.cos = 1.0f32;
            row.sin = 0.0f32;
            if (r as f32) * p >= max_freq {
                row.src = -1;
                row.aligned = -1;
                continue;
            }
            if r >= ctx_freq.len() {
                row.src = -1;
                row.aligned = -1;
                continue;
            }
            let f = ctx_freq[r];
            if f >= max_freq || 0.0f32 >= f {
                row.src = -1;
                row.aligned = -1;
                continue;
            }

            let ri = r as i32;
            let lower_row = (((ri as f64) - 1.0) + 0.5).trunc() as i32;
            let upper_row = lower_row + 1;
            let delta = ri - upper_row;
            let mut x1 = (2 * upper_row + 1) as f64 - 1.0;
            x1 *= 0.5;
            x1 *= f64::from(k_gain);
            x1 += 0.5;
            let mut aligned = x1.trunc() as i32;
            if lower_row == 0 {
                aligned = upper_row;
            }
            let t = aligned + delta;
            if t < 0 {
                aligned = 0;
            } else {
                if aligned <= 1 {
                    aligned = 1;
                }
                aligned += delta;
            }

            let mut src = aligned - 1;
            if r > 0 {
                if src < last {
                    let s0 = src as usize;
                    if ch_freq[s0] > 0.0 && ch_freq[s0 + 1] > 0.0 {
                        if f64::from(ch_level[s0 + 1]) > f64::from(ch_level[s0]) + 10.0 {
                            src += 1;
                        }
                    }
                }
                if src > 0 && src < last {
                    let s0 = src as usize;
                    if ch_freq[s0] > 0.0 && ch_freq[s0 - 1] > 0.0 {
                        if f64::from(ch_level[s0 - 1]) > f64::from(ch_level[s0]) + 10.0 {
                            src -= 1;
                        }
                    }
                }
                if src < 0 {
                    src = 0;
                }
                if src >= ch_hcnt as i32 {
                    src = last;
                }
                aligned = src + 1;
            }
            if src >= ch_hcnt as i32 || (r as i32 - 1) >= ctx_hcnt as i32 {
                // Skip phase/gain and leave src/aligned untouched.
                continue;
            }
            if src >= 0 {
                let mut s_usize = src as usize;
                if ch_freq[s_usize] <= 0.0 {
                    while src < last && ch_freq[s_usize] <= 0.0 {
                        src += 1;
                        aligned += 1;
                        s_usize = src as usize;
                    }
                }
            }
            row.src = src;
            row.aligned = aligned;
            if src < 0 || r == 0 {
                continue;
            }
            if src < 0 || (r as i32 - 1) < 0 {
                continue;
            }
            let su = src as usize;
            let row_prev = r - 1;
            if su >= ch_phase.len() || row_prev >= ctx_phase.len() {
                continue;
            }
            let mut prev_phase = f64::from(ctx_phase[row_prev]);
            let cur_phase = f64::from(ch_phase[su]);
            let pi = PI64;
            let two = 2.0 * PI64;
            if prev_phase > cur_phase + pi {
                prev_phase -= two;
            } else if cur_phase - pi > prev_phase {
                prev_phase += two;
            }
            let diff = prev_phase - cur_phase;
            let diff32 = diff as f32;
            row.phase_diff = diff32;
            let d64 = f64::from(diff32);
            row.cos = d64.cos() as f32;
            row.sin = d64.sin() as f32;
            let mut dbdiff = ctx_level[row_prev] - ch_level[su];
            dbdiff /= 20.0f32;
            let gain = 10.0f64.powf(f64::from(dbdiff)) as f32;
            row.gain = gain;
            if gain.is_nan() {
                nan_gain = true;
            }
        }
        nan_gain
    }
}

// ---------------------------------------------------------------------------
// Output synthesis loop
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct OutputParams {
    pub p: f32, // context pitch converted to Hz when bit 31 of its flags is set
    pub s: f32, // channel pitch converted to Hz when bit 31 of its flags is set
    pub k_gain: f32,
    pub n_engine: u32,
    pub max_freq: f32,
    pub stride: i32,
    pub e40_weight: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_output_frame(
    ctx_re: &mut [f32],
    ctx_im: &mut [f32],
    ctx_freq: &[f32],
    ctx_level: &[f32],
    ctx_hcnt: usize,
    table: &SynthTable,
    ch_re: &[f32],
    ch_im: &[f32],
    ch_hcnt: usize,
    params: &OutputParams,
) {
    let n = params.n_engine;
    let k = params.k_gain;
    let maxf_d = f64::from(params.max_freq);
    let step_a = (f64::from(n) - 1.0) / maxf_d; // (N-1)/maxF
    let step_b = 1.0 / step_a; // maxF/(N-1)
    let p_d = f64::from(params.p);
    let s_d = f64::from(params.s);
    let mut half_k = k * 0.5f32;
    if !(half_k < 0.5f32) {
        half_k = 0.5f32;
    }
    let a = half_k / k;
    let b = 1.0f32 - a;
    let n_minus_1 = f64::from(n) - 1.0;
    let e40 = params.e40_weight;
    let cnt = ctx_re.len();
    for bin_idx in 0..cnt {
        let prod = params.stride.wrapping_mul(bin_idx as i32);
        let mut coord = f64::from(prod) * step_b / p_d;
        let trunc_coord = coord.trunc();
        let frac = (coord - trunc_coord) as f32;
        let _ = &mut coord;
        let x4 = if a > frac {
            k * frac
        } else if frac < b {
            continue;
        } else {
            1.0f32 - (1.0f32 - frac) * k
        };
        if frac == 0.5f32 {
            continue;
        }
        let x1 = if 0.5f32 > frac {
            let t = frac * 2.0f32;
            let mut p = t * t;
            p *= t;
            p *= frac;
            let d = frac - x4;
            let q = p * d;
            x4 + q
        } else {
            let t = 1.0f32 - frac;
            let u = t * 2.0f32;
            let mut p = u * t;
            p *= u;
            p *= u;
            let f = 1.0f32 - p;
            let d = x4 - frac;
            frac + d * f
        };
        if x1 == 0.5f32 {
            continue;
        }
        let row_i = (coord + 0.5).trunc() as i32;
        if row_i >= 500 {
            break;
        }
        if row_i < 0 {
            continue;
        }
        let row = &table.rows[row_i as usize];
        let src = row.src;
        let aligned = row.aligned;
        if src < 0 {
            continue;
        }
        if src >= ch_hcnt as i32 {
            continue;
        }
        let row_prev = row_i - 1;
        if row_prev >= ctx_hcnt as i32 {
            continue;
        }
        if row_prev < 0 {
            continue;
        }
        let rp = row_prev as usize;
        if rp >= ctx_freq.len() || !(ctx_freq[rp] > 0.0f32) {
            continue;
        }
        if rp < ctx_level.len() && ctx_level[rp] == 10000.0f32 {
            continue;
        }
        let freq32 = (aligned as f32) * params.s;
        let freq_d = f64::from(freq32);
        if freq_d > maxf_d {
            break;
        }
        let x1d = f64::from(x1);
        let w = if x1d > 0.5f64 { x1d - 1.0 } else { x1d };
        let x_d = (freq_d + s_d * w) * step_a;
        let x = x_d as f32;
        if 0.0f32 > x {
            continue;
        }
        if x > n_minus_1 as f32 {
            continue;
        }
        let idx = x.trunc() as i32;
        if idx < 0 {
            continue;
        }
        let iu = idx as usize;
        let frac_x = x - (idx as f32);
        let fade = 1.0f32 - e40;
        let gain = row.gain;
        let one_minus_frac = 1.0f32 - frac_x;
        let re_next = ch_re.get(iu + 1).copied().unwrap_or(0.0);
        let im_next = ch_im.get(iu + 1).copied().unwrap_or(0.0);
        let re_cur = ch_re.get(iu).copied().unwrap_or(0.0);
        let im_cur = ch_im.get(iu).copied().unwrap_or(0.0);
        let re_lerp = re_next * frac_x + re_cur * one_minus_frac;
        let im_lerp = im_next * frac_x + im_cur * one_minus_frac;
        let re_v = re_lerp * gain * fade;
        let im_v = im_lerp * gain * fade;
        let c = row.cos;
        let s = row.sin;
        let re_rot = (re_v * c) - (im_v * s);
        let im_rot = (re_v * s) + (im_v * c);
        ctx_re[bin_idx] += re_rot;
        ctx_im[bin_idx] += im_rot;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_rand_sequence_from_seed_23() {
        let mut r = MsvcRand::new(23);
        for _ in 0..1000 {
            r.next();
        }
        assert_eq!(r.next(), 27018);
        assert_eq!(r.next(), 4378);
    }

    #[test]
    fn wrap_and_advance_are_stable() {
        let v = wrap_phase_0_2pi(-0.5f32);
        assert!(
            (v - (-0.5 + 2.0 * F32_TAU as f64).rem_euclid(std::f64::consts::TAU) as f32).abs()
                < 1e-5
        );
        let p = advance_phases(&[4.9, 5.4, 0.1], 0.5);
        assert_eq!(p.len(), 3);
        for &x in &p {
            assert!((0.0..std::f32::consts::TAU).contains(&x));
        }
    }

    #[test]
    fn prep_silence_is_zero() {
        let w = crate::dse::window::analysis_window_2048();
        let pcm = vec![0i16; 2048];
        let p = prepare_source_frame(&pcm, &w);
        assert_eq!(p.re.len(), 2049);
        assert_eq!(p.im.len(), 2049);
        assert!(p.re.iter().all(|&x| x == 0.0));
        assert!(p.im.iter().all(|&x| x == 0.0));
    }
}
