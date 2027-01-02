//! Level synthesis core for the active profile (selector 0, window enabled
//! with radius 2) plus the fallback-frequency helper.
//!
//! The primitives (RESO rows, tables T/U, ENV curve evaluation) live in
//! `crate::dse::resonance`; this module assembles them for the level
//! calculation.

use crate::dse::resonance::{EnvCurve, ResoRow, eval_resonance_level, eval_resonance_upper};

pub const RESONANCE_SUM_BASE: f64 = 3.7699111843077517;
const TAU: f64 = 2.0 * std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct LevelContext<'a> {
    pub flags: u32,
    pub flags_hi: u32,
    pub e8: f32,
    pub ec: f32,
    pub f0: f32,
    pub rows_a: &'a [ResoRow],
    pub rows_b: &'a [ResoRow],
    pub env: Option<&'a EnvCurve>,
}

/// Default 15000.0, replaced by the midpoint of the adjacent RESO rows whose
/// centers straddle 15000.0 (first such gap wins).
pub fn fallback_resonance_level(flags: u32, flags_hi: u32, rows: &[ResoRow]) -> f32 {
    let mask = (flags & 0x0020_0000) | (flags_hi & 0);
    if mask == 0 || rows.len() <= 1 {
        return 15000.0f32;
    }
    const TARGET: f64 = 15000.0;
    for i in 1..rows.len() {
        let cur = rows[i].center;
        let prev = rows[i - 1].center;
        if cur > TARGET && TARGET > prev {
            let v = (prev * 0.5) + (cur * 0.5);
            return v as f32;
        }
    }
    15000.0f32
}

/// Compute the resonance level for the active call profile.
///
/// Returns `(level_delta, aux)` where `level_delta` is added to the output
/// level (which starts at 0 for each call) and `aux` is the auxiliary float
/// written to the fourth argument.
#[allow(clippy::too_many_arguments)]
pub fn calculate_resonance_levels(
    ctx: &LevelContext,
    f: f32,
    max_freq: f32,
    selector: i32,
    use_window: bool,
    window_radius: i32,
) -> (f32, f32) {
    let mut level: f32 = 0.0;

    // With selector 0, use the fallback frequency estimate.
    let local_freq = if selector == 0 {
        fallback_resonance_level(ctx.flags, ctx.flags_hi, ctx.rows_a)
    } else {
        15000.0f32
    };

    let mask58 = (ctx.flags & 0x0040_0000) != 0 || (ctx.flags_hi & 0) != 0;
    let mask60 = (ctx.flags & 0x0020_0000) != 0 || (ctx.flags_hi & 0) != 0;
    let mask68 = (ctx.flags & 0x0080_0000) != 0 || (ctx.flags_hi & 0) != 0;

    // 1) e8 / ec / f0 term.
    if mask58 {
        let mut term_f64 = 0.0f64;
        if mask58 {
            // Compute exp(f * f0), then scale (exp - 1) by ec.
            let prod_f32 = f * ctx.f0;
            let exp_f64 = f64::from(prod_f32).exp();
            let exp_f32 = exp_f64 as f32;
            let m1 = exp_f32 - 1.0f32;
            let scaled = m1 * ctx.ec;
            term_f64 = f64::from(scaled);
        }
        let s = f64::from(ctx.e8) + term_f64;
        level += s as f32;
    }

    // 2) ENV curve evaluation at x = f / max_freq.
    if mask68 {
        if let Some(env) = ctx.env {
            let x = (f / max_freq) as f64;
            let v = env.eval_type3(x);
            level += v;
        }
    }

    // 3) RESO row sums (enabled by the resonance flag, or by the level flag
    // with rows_b present).
    let mut sum_a: f64 = 0.0; // first RESO contribution; aux = f32(sum_a)
    let mut sum_b: f64 = 0.0; // second RESO contribution
    if mask60 || (mask58 && !ctx.rows_b.is_empty()) {
        sum_a = RESONANCE_SUM_BASE;
        sum_b = 0.0;

        if mask60 && !ctx.rows_a.is_empty() {
            let arr = ctx.rows_a;
            let count = arr.len();
            let f64v = f64::from(f);
            let mut lo = 0usize;
            let mut hi = count - 1;
            if hi > 1 {
                while hi > lo + 1 {
                    let mid = (hi + lo) / 2;
                    if arr[mid].center > f64v {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
            }
            let d_lo = (f64v - arr[lo].center).abs();
            let d_hi = (f64v - arr[hi].center).abs();
            let nearest = if d_hi > d_lo { lo } else { hi };

            if use_window {
                let start = nearest.saturating_sub(window_radius as usize);
                let end = (nearest + window_radius as usize).min(count);
                if local_freq > f {
                    // Window sum: add table-T to sum_b and table-U to sum_a.
                    for row in &arr[start..end] {
                        let (out_t, out_u) = eval_resonance_level(row, f64v);
                        sum_b += out_t;
                        sum_a += out_u;
                    }
                    while sum_a < 0.0 {
                        sum_a += TAU;
                    }
                } else {
                    for row in &arr[start..end] {
                        sum_b += eval_resonance_upper(row, f64v);
                    }
                }
            }
        }

        // 4) direct table-T sum over the second RESO rows when enabled and
        // non-empty.
        if mask58 && !ctx.rows_b.is_empty() {
            let f64v = f64::from(f);
            for row in ctx.rows_b {
                sum_b += eval_resonance_upper(row, f64v);
            }
        }
    }

    // 5) final log term from f32(sum_b).
    let sb_f = sum_b as f32;
    let delta: f32 = if sb_f > 0.0 {
        let db = ((f64::from(sb_f) * 0.000030517578125f64).log10() * 20.0) as f32;
        db
    } else {
        -3.4028234663852886e38f32
    };
    level += delta;

    let aux = sum_a as f32;
    (level, aux)
}

/// Frequency-adjustment helper called per harmonic before level synthesis.
/// Examples: `(0.5,440)->352`, `(0.5,100)->100`, `(0,440)->440`,
/// `(-0.2,440)->484`, `(0.5,600)->450`.
pub fn adjust_frequency(a: f32, b: f32) -> f32 {
    if a == 0.0 {
        return b;
    }
    if a <= 0.0 || b > 500.0 {
        let half = a * 0.5f32;
        let one_minus = 1.0f32 - half;
        return one_minus * b;
    }
    if b <= 200.0 {
        return b;
    }
    let x0 = (b - 200.0f32) / 300.0f32;
    let mut x1 = a * 0.5f32;
    x1 *= b;
    x1 *= x0;
    b - x1
}

/// State of the 30-block weight smoothing and its frequency-dependent level
/// correction.
#[derive(Debug, Clone)]
pub struct FreqBoost {
    pub pitch_ref: f32,
    pub weight: f32,
    pub delta: f32,
    pub old: f32,
    pub counter: i32,
}

impl Default for FreqBoost {
    fn default() -> Self {
        Self {
            pitch_ref: f32::from_bits(0xff7f_ffff),
            weight: -1.0,
            delta: 0.0,
            old: -1.0,
            counter: -1,
        }
    }
}

impl FreqBoost {
    /// One block of weight computation.  For the default parameter set
    /// (`p12 = 0`, `p0e = p0f = 0.5`) the parameter base weight is 0 and
    /// only the pitch term
    /// `min(max(pitch_a - target, 0) * 0.000625, 1)` can be nonzero.
    /// `gate` enables the pitch contribution when the note gate is active.
    pub fn step_weight(
        &mut self,
        pitch_a: f32,
        diff_pitch: f32,
        gate: bool,
        clear_val: f32,
        bri_val: f32,
    ) -> f32 {
        // Base weight from the Clearness curve, plus the brightness excess
        // term when it is above 1.
        let base = clear_val.clamp(0.0, 1.0);
        if self.weight < 0.0 {
            self.weight = base;
        }
        let mut w_new = base;
        let fr = f0_weight_factor(bri_val.clamp(0.0, 1.0));
        if fr > 1.0f32 {
            w_new += (fr - 1.0f32) * 0.125f32;
        }
        if gate && diff_pitch > 0.0 {
            w_new += diff_pitch * 0.000625f32;
            if w_new > 1.0f32 {
                w_new = 1.0f32;
            }
        }
        if pitch_a != self.pitch_ref {
            self.old = self.weight;
            self.delta = w_new - self.old;
            self.pitch_ref = pitch_a;
            self.counter = 0;
        }
        if self.counter >= 0 && self.counter < 30 {
            let t = self.counter as f32 / 30.0f32;
            let base = self.old + self.delta * t;
            self.weight = base + t * (w_new - base);
            self.counter += 1;
        } else {
            self.weight = w_new;
        }
        self.weight
    }
}

/// Apply the frequency-dependent level correction with weight `w`.
/// `freqs` is the current harmonic frequency array and `max_freq` is the
/// frequency limit (22050).  Only indices below `len - 1` are touched.
pub fn apply_frequency_boost(levels: &mut [f32], freqs: &[f32], max_freq: f32, w: f32) {
    if !(w > 0.0) || freqs.len() < 2 {
        return;
    }
    let mut sum = 0.0f32;
    let mut i = 0usize;
    while i + 1 < freqs.len() {
        let f0 = freqs[i];
        let mut df = freqs[i + 1] - f0;
        if !(df >= 0.0) {
            df = 0.0;
        }
        if f0 <= 0.0 {
            i += 1;
            continue;
        }
        if f0 >= max_freq {
            break;
        }
        let wi = if f0 >= 10000.0 {
            1.0f32
        } else {
            let u = (f0 - 10000.0f32) / 5000.0f32;
            let e = (-2.3025851249694824f32 * u * u) as f64;
            e.exp() as f32
        };
        let add = (wi * 30.0f32) * w;
        if let Some(lv) = levels.get_mut(i) {
            *lv += add;
        }
        sum += add * df;
        i += 1;
    }
    let offset = (sum / max_freq) * 0.08f32;
    let mut i = 0usize;
    while i + 1 < freqs.len() {
        let f0 = freqs[i];
        if f0 <= 0.0 {
            i += 1;
            continue;
        }
        if f0 >= max_freq {
            break;
        }
        if let Some(lv) = levels.get_mut(i) {
            *lv -= offset;
        }
        i += 1;
    }
}

/// State for the level residual smoothing: frequency/level snapshots and the
/// residual buffer with its per-harmonic deltas.
#[derive(Debug, Clone, Default)]
pub struct LevelRuntime {
    pub snapshot_freqs: Vec<f32>,
    pub snapshot_levels: Vec<f32>,
    pub resid_freqs: Vec<f32>,
    pub resid_levels: Vec<f32>,
    pub boost: FreqBoost,
}

/// Base level assembly for all active harmonics: adjust each frequency and
/// compute its resonance level, with an extra call at `freq[0] / u` for
/// `i == 0` when `u > 1.0` taking the maximum.  Frequencies above `max_freq`
/// stop the scan and zero the remaining frequency array.
pub fn compute_base_levels(
    ctx: &LevelContext,
    freqs_in: &[f32],
    max_freq: f32,
    u: f32,
    tilt_a: f32,
) -> (Vec<f32>, Vec<f32>) {
    let n = freqs_in.len();
    let mut levels = vec![0.0f32; n];
    let mut freqs = freqs_in.to_vec();
    for i in 0..n {
        let f = freqs[i];
        if f <= 0.0 {
            continue;
        }
        if f > max_freq {
            for x in &mut freqs[i..] {
                *x = 0.0;
            }
            break;
        }
        let adjusted = adjust_frequency(tilt_a, f);
        let (mut lv, _aux) = calculate_resonance_levels(ctx, adjusted, max_freq, 0, true, 2);
        if i == 0 && u > 1.0f32 {
            let f2 = f / u;
            let (lv2, _) = calculate_resonance_levels(ctx, f2, max_freq, 0, true, 2);
            if lv2 > lv {
                lv = lv2;
            }
        }
        levels[i] = lv;
    }
    (levels, freqs)
}

impl LevelRuntime {
    /// One level pass: base resonance levels, optional residual
    /// recomputation at a note start (`note_start`), application of the
    /// existing residual, its `0.85` decay / `0.1` dead-zone, and optional
    /// snapshot for the next note boundary (`snapshot_after`).
    pub fn run_step(
        &mut self,
        ctx: &LevelContext,
        freqs_in: &[f32],
        max_freq: f32,
        u: f32,
        note_start: bool,
        snapshot_after: bool,
        tilt_a: f32,
    ) -> (Vec<f32>, Vec<f32>) {
        self.run_step_ext(
            ctx,
            freqs_in,
            max_freq,
            u,
            note_start,
            snapshot_after,
            tilt_a,
            None,
        )
    }

    /// Same as [`LevelRuntime::run_step`] plus the optional frequency boost
    /// input `(pitch_a, diff_pitch, gate, clear_val, bri_val)`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_step_ext(
        &mut self,
        ctx: &LevelContext,
        freqs_in: &[f32],
        max_freq: f32,
        u: f32,
        note_start: bool,
        snapshot_after: bool,
        tilt_a: f32,
        boost_in: Option<(f32, f32, bool, f32, f32)>,
    ) -> (Vec<f32>, Vec<f32>) {
        let (mut levels, cur_freqs) = compute_base_levels(ctx, freqs_in, max_freq, u, tilt_a);
        if let Some((pitch_a, diff_pitch, gate, clear_val, bri_val)) = boost_in {
            let w = self
                .boost
                .step_weight(pitch_a, diff_pitch, gate, clear_val, bri_val);
            if !crate::config::flag("V4_NOBOOST") {
                apply_frequency_boost(&mut levels, &cur_freqs, max_freq, w);
            }
        }
        if note_start {
            self.resid_freqs = cur_freqs.clone();
            self.resid_levels = vec![0.0f32; levels.len()];
            for i in 0..levels.len() {
                let cf = cur_freqs[i];
                let sf = self.snapshot_freqs.get(i).copied().unwrap_or(0.0);
                if cf > 0.0 && i < self.snapshot_freqs.len() && sf > 0.0 && levels[i].is_finite() {
                    let mut d = self.snapshot_levels.get(i).copied().unwrap_or(0.0) - levels[i];
                    if d > 15.0 {
                        d = 15.0;
                    }
                    if d < -15.0 {
                        d = -15.0;
                    }
                    self.resid_levels[i] = d;
                }
            }
        }
        if !self.resid_levels.is_empty() {
            let n = self.resid_levels.len().min(levels.len());
            for i in 0..n {
                let cf = cur_freqs[i];
                let rf = self.resid_freqs.get(i).copied().unwrap_or(0.0);
                if cf > max_freq || rf > max_freq {
                    break;
                }
                if cf > 0.0 {
                    levels[i] += self.resid_levels[i];
                }
            }
            for v in &mut self.resid_levels {
                *v *= 0.85f32;
                if v.abs() < 0.1f32 {
                    *v = 0.0;
                }
            }
        }
        if snapshot_after {
            self.snapshot_freqs = cur_freqs.clone();
            self.snapshot_levels = levels.clone();
        }
        (levels, cur_freqs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dse::resonance::ResoRow;

    fn row(center: f64, level: f64, param: f64) -> ResoRow {
        ResoRow::from_raw(center, level, param)
    }

    #[test]
    fn fallback_midpoint_around_15000() {
        let rows = vec![row(10000.0, 0.0, 200.0), row(16000.0, 0.0, 200.0)];
        assert_eq!(fallback_resonance_level(0x0020_0000, 0, &rows), 13000.0);
        assert_eq!(fallback_resonance_level(0, 0, &rows), 15000.0);
    }

    #[test]
    fn mask_branches_accumulate() {
        let env_y: Vec<f32> = (0..11).map(|i| i as f32).collect();
        let mut env_x = Vec::new();
        for i in 0..11 {
            env_x.push(f64::from(i as f32 / 10.0));
        }
        let env = EnvCurve {
            kind: 0x0096_0002,
            y: env_y,
            x: env_x,
            bound_lo: -100.0,
            bound_hi: 10.0,
            default_value: 0.0,
        };
        let rows_a = vec![row(1000.0, 0.0, 200.0), row(2000.0, 0.0, 200.0)];
        let rows_b: Vec<ResoRow> = vec![];
        let ctx = LevelContext {
            flags: 0x00c0_0000, // e8/ec/f0 + ENV terms only, no RESO row sum
            flags_hi: 0,
            e8: -1.0,
            ec: 0.0,
            f0: 0.0,
            rows_a: &rows_a,
            rows_b: &rows_b,
            env: Some(&env),
        };
        let (lv, aux) = calculate_resonance_levels(&ctx, 5.0, 10.0, 0, true, 2);
        // e8 term = -1.0; ENV at x=0.5 -> 5.0; no sums branch -> log(0) = -FLT_MAX
        assert_eq!(aux, 0.0);
        assert_eq!(lv, -1.0 + 5.0 - 3.4028234663852886e38f32);
    }

    #[test]
    fn residual_clamps_and_decays() {
        let rows_a = vec![row(440.0, 0.0, 20.0)];
        let rows_b: Vec<ResoRow> = Vec::new();
        let ctx = LevelContext {
            flags: 0x0020_0000,
            flags_hi: 0,
            e8: 0.0,
            ec: 0.0,
            f0: 0.0,
            rows_a: &rows_a,
            rows_b: &rows_b,
            env: None,
        };
        let mut rt = LevelRuntime::default();
        let (lv0, _fq0) = rt.run_step(&ctx, &[440.0, 0.0], 22050.0, 1.0, false, true, 0.0);
        let base0 = lv0[0];
        assert!(base0.abs() < 1e-5);
        rt.snapshot_levels[0] = base0 + 10.0;
        // Next step at note start: delta +10 is applied, then decayed by 0.85.
        let (lv1, _) = rt.run_step(&ctx, &[440.0, 0.0], 22050.0, 1.0, true, false, 0.0);
        assert_eq!(lv1[0], base0 + 10.0);
        assert_eq!(rt.resid_levels[0], 10.0f32 * 0.85f32);
        // Subsequent steps apply the decayed residual and decay it again.
        let (lv2, _) = rt.run_step(&ctx, &[440.0, 0.0], 22050.0, 1.0, false, false, 0.0);
        assert_eq!(lv2[0], base0 + 10.0f32 * 0.85f32);
        assert_eq!(rt.resid_levels[0], 10.0f32 * 0.85f32 * 0.85f32);
        // Values below 0.1 after decay are zeroed.
        rt.resid_levels[0] = 0.1f32;
        let (_lv3, _) = rt.run_step(&ctx, &[440.0, 0.0], 22050.0, 1.0, false, false, 0.0);
        assert_eq!(rt.resid_levels[0], 0.0);
        // Clamp to +15 at note start.
        let mut rt2 = LevelRuntime::default();
        let (lv0, _) = rt2.run_step(&ctx, &[440.0], 22050.0, 1.0, false, true, 0.0);
        let b = lv0[0];
        rt2.snapshot_levels[0] = b + 50.0;
        let (lv1, _) = rt2.run_step(&ctx, &[440.0], 22050.0, 1.0, true, false, 0.0);
        assert_eq!(lv1[0], b + 15.0);
    }

    #[test]
    fn freq_adjust_matches_reference() {
        assert_eq!(adjust_frequency(0.5, 440.0), 352.0);
        assert_eq!(adjust_frequency(0.5, 100.0), 100.0);
        assert_eq!(adjust_frequency(0.0, 440.0), 440.0);
        assert_eq!(adjust_frequency(-0.2, 440.0), 484.0);
        assert_eq!(adjust_frequency(0.5, 600.0), 450.0);
    }
}

/// Exponent-style accent/weight response used for `ctx.f0` scaling.
/// Branches (single precision with double `log2`/`exp2`):
/// - `x == 0.5` -> `1.0`
/// - `x < 0.5`  -> `4^(1 - 2x)`
/// - `x > 0.5`  -> `0.85 * (20/17)^(2(1 - x))`
pub fn f0_weight_factor(x: f32) -> f32 {
    if x > 0.5f32 {
        let base = f64::from(20.0f32 / 17.0f32);
        let lg = base.log2() as f32;
        let e = (1.0f32 - x) * 2.0f32;
        let m = lg * e;
        let r = f64::from(m).exp2() as f32;
        r * 0.85f32
    } else if x < 0.5f32 {
        let e = (1.0f32 - x) * 2.0f32 - 1.0f32;
        let m = 2.0f32 * e;
        f64::from(m).exp2() as f32
    } else if x == 0.5f32 {
        1.0f32
    } else {
        f32::NAN
    }
}

/// State of the 30-block smoothing of the f0 weight, applied as
/// `ctx.f0 *= f0_weight_factor(weight)` during level synthesis.
#[derive(Debug, Clone)]
pub struct F0WeightState {
    pub pitch_ref: f32,
    pub weight: f32,
    pub delta: f32,
    pub old: f32,
    pub counter: i32,
}

impl Default for F0WeightState {
    fn default() -> Self {
        Self {
            pitch_ref: f32::from_bits(0xff7f_ffff),
            weight: -1.0,
            delta: 0.0,
            old: -1.0,
            counter: -1,
        }
    }
}

impl F0WeightState {
    /// One weight-update step with default base weight `0.5`.
    /// `pitch_a` is the selected pitch variant, `pitch_b` the table's minimum
    /// (variant 0) pitch, and `target` the block target pitch.
    pub fn step(&mut self, pitch_a: f32, pitch_b: f32, target: f32, bri_val: f32) -> f32 {
        // Base weight from the Brightness curve.
        let base = bri_val.clamp(0.0, 1.0);
        if self.weight < 0.0 {
            self.weight = base;
        }
        // Second sector: base weight and pitch-bonus subtraction.
        let mut next_weight = base;
        let diff = pitch_b - target;
        if diff > 0.0 {
            next_weight -= diff * 0.000525f32;
            if next_weight < 0.0 {
                next_weight = 0.0;
            }
        }
        // Pitch change resets the 30-block ease.
        if !(pitch_a == self.pitch_ref) {
            let prev = self.weight;
            self.old = prev;
            self.delta = next_weight - prev;
            self.pitch_ref = pitch_a;
            self.counter = 0;
        }
        let c = self.counter;
        if c >= 0 && c < 30 {
            let t = (c as f32) / 30.0f32;
            let base = self.old + self.delta * t;
            next_weight = base + (next_weight - base) * t;
            self.counter = c + 1;
        }
        self.weight = next_weight;
        next_weight
    }
}
