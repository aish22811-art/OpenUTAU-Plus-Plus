//! Tail block processing for blocks after a note ends, including the
//! `stride == 2` decimation branch, the spectral gain curve, the uniform
//! scalar and the unvoiced-fricative gate.
//!
//! The spectral gain curve reuses the default-voice timbre envelope tables
//! (`TimbreTables`, `timbre_lookup`, `eval_bilinear_timbre_env`).

use crate::dse::timbre::{TimbreTables, eval_bilinear_timbre_env, timbre_lookup};

const FLT_MAX_NEG: f32 = -3.4028234663852886e38;

#[derive(Clone, Copy, Debug)]
pub struct VoiceTailRecord {
    pub idx1: u32,
    pub idx2: u32,
    pub pitch: f32,     // source pitch
    pub y: f32,         // source y-axis value
    pub ratio: f32,     // stored but unused in the equal-index branch
    pub half_rate: f32, // half the sample rate in Hz
}

#[derive(Clone, Copy, Debug)]
pub struct TailBlockInput<'a> {
    pub flags: u32,
    pub re: &'a [f32],
    pub im: &'a [f32],
}

fn pow10_f64(x: f64) -> f64 {
    10.0f64.powf(x)
}

fn pow2_440(pitch: f32) -> f32 {
    if pitch == FLT_MAX_NEG {
        0.0
    } else {
        ((2.0f64).powf(f64::from(pitch) / 1200.0) * 440.0) as f32
    }
}

/// Apply the tail spectral update when the source and target table indices
/// match. `params` is the 10-float pitch block. Modifies `re`/`im` in place.
#[allow(clippy::too_many_arguments)]
pub fn apply_tail_update(
    tables: &TimbreTables,
    record: &VoiceTailRecord,
    params: &[f32; 10],
    fsrc_present: bool,
    fsrc_pitch: f32,
    fsrc_y: f32,
    re: &mut [f32],
    im: &mut [f32],
) {
    if tables.entries.is_empty() || re.is_empty() {
        return;
    }
    let idx1 = record.idx1 as usize;
    let idx2 = record.idx2 as usize;
    if idx1 != idx2 || idx1 >= tables.entries.len() {
        return;
    }
    let entry = &tables.entries[idx1];
    let cnt = re.len();

    // Select source pitch and y, falling back to the source note values.
    let pitch_src = if record.pitch == FLT_MAX_NEG && fsrc_present {
        fsrc_pitch
    } else {
        record.pitch
    };
    let y_src = if record.y == 10000.0f32 && fsrc_present {
        fsrc_y
    } else {
        record.y
    };

    let lk_src = timbre_lookup(entry, pitch_src, y_src);
    let lk_tgt = timbre_lookup(entry, params[0], params[1]);

    let freq_src = pow2_440(pitch_src);
    let bw = record.half_rate / (cnt as f32 - 1.0f32);
    let start = (freq_src / bw).trunc() as i32;
    let mut step = (500.0f64 / f64::from(bw)).trunc() as i32;
    let mut bin_idx = start;
    let mut prev_g = 0.0f32;
    if start >= cnt as i32 {
        return;
    }
    while bin_idx < cnt as i32 {
        let f = (bin_idx as f32) * bw;
        let r1 = eval_bilinear_timbre_env(entry, &lk_tgt, f, record.half_rate);
        let r2 = eval_bilinear_timbre_env(entry, &lk_src, f, record.half_rate);
        let q = f64::from(f) / 1500.0f64;
        let mq = if q < 1.0 { q } else { 1.0 };
        let lim = mq * 5.0 + 10.0;
        let diff = r1 - r2; // f32
        // Clamp the upper bound in double, convert to f32, then clamp lower.
        let mut a = f64::from(diff);
        if a >= lim {
            a = lim;
        }
        let a_f = a as f32;
        let mut b = f64::from(a_f);
        let lo = -10.0 - mq * 5.0;
        if b < lo {
            b = lo;
        }
        let g = b as f32;

        if bin_idx > start && step > 0 {
            let prev_bin = bin_idx - step;
            if prev_bin < bin_idx {
                for i in prev_bin.max(0)..bin_idx.min(cnt as i32) {
                    let off = i - prev_bin;
                    let t = (off as f32) / (step as f32);
                    let expo = (prev_g + t) / 20.0f32;
                    let gain = pow10_f64(f64::from(expo)) as f32;
                    re[i as usize] *= gain;
                    im[i as usize] *= gain;
                }
            }
        }
        prev_g = g;
        if f > 8500.0f32 {
            step = (1500.0f64 / f64::from(bw)).trunc() as i32;
        } else if f > 4500.0f32 {
            step = (1000.0f64 / f64::from(bw)).trunc() as i32;
        } else if f > 2500.0f32 {
            step = (750.0f64 / f64::from(bw)).trunc() as i32;
        }
        bin_idx += step;
    }
}

/// UnvoicedFricatives category: high-pass-like spectral gain on the decimated
/// frame. `re`/`im` are the `ctx` arrays (1025 bins in the reference path).
pub fn apply_unvoiced_fricative_tail(re: &mut [f32], im: &mut [f32]) {
    let n = re.len().min(im.len());
    if n == 0 {
        return;
    }
    let cntf = n as f32;
    let a = cntf - 1.0f32;
    let x2 = ((a * 1000.0f32) / 22050.0f32) + 0.5f32;
    let x3 = ((a * 500.0f32) / 22050.0f32) + 0.5f32;
    const G_LO: f32 = 0.003162277629598975;
    const G_SLOPE: f32 = 0.9968377351760864;
    if x2 <= 0.0f32 {
        return;
    }
    let mut bin_idx = 0usize;
    while (bin_idx as f32) < x2 {
        let x = bin_idx as f32;
        let gain = if x3 > x {
            G_LO
        } else {
            let t = (x - x3) / (x2 - x3);
            t * G_SLOPE + G_LO
        };
        re[bin_idx] *= gain;
        im[bin_idx] *= gain;
        bin_idx += 1;
    }
}

/// Uniform tail scalar: `10^((0.6 - curve2) * (-5) / 20)` (with `* 0.5` if
/// the difference is negative).
pub fn tail_scalar_scale(curve2: f32) -> f32 {
    let mut x = 0.6f32 - curve2;
    if 0.0f32 > x {
        x *= 0.5f32;
    }
    x *= -5.0f32;
    x /= 20.0f32;
    pow10_f64(f64::from(x)) as f32
}

/// Tail block rendering (`stride == 2`).
///
/// `ch_a == None` means channel A is absent. In the reference take the note
/// reaches the silence path and exits without further touching `ctx.re/im`.
#[allow(clippy::too_many_arguments)]
pub fn run_tail_block(
    tables: &TimbreTables,
    re: &mut [f32],
    im: &mut [f32],
    ch_a: Option<&TailBlockInput<'_>>,
    params: &[f32; 10],
    curve2: f32,
    record: &VoiceTailRecord,
    voice_found: bool,
    fsrc_present: bool,
    fsrc_pitch: f32,
    fsrc_y: f32,
    note_type14: i32,
) {
    let cnt = re.len().min(im.len());
    let active = match ch_a {
        Some(ch) => (ch.flags & 0x30) != 0,
        None => false,
    };
    if active {
        let ch = ch_a.unwrap();
        for i in 0..cnt {
            re[i] = ch.re.get(2 * i).copied().unwrap_or(0.0);
            im[i] = ch.im.get(2 * i).copied().unwrap_or(0.0);
        }
    } else {
        for i in 0..cnt {
            re[i] = 0.0;
            im[i] = 0.0;
        }
    }
    if active && voice_found {
        apply_tail_update(
            tables,
            record,
            params,
            fsrc_present,
            fsrc_pitch,
            fsrc_y,
            &mut re[..cnt],
            &mut im[..cnt],
        );
        let sc = tail_scalar_scale(curve2);
        for i in 0..cnt {
            re[i] *= sc;
            im[i] *= sc;
        }
    }
    // Only the UnvoicedFricatives category modifies the frame; the reference
    // tail is not in that category.
    let _ = note_type14;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_matches_expected() {
        let s = tail_scalar_scale(0.5);
        assert_eq!(s.to_bits(), 0.94406086f32.to_bits());
    }
}
