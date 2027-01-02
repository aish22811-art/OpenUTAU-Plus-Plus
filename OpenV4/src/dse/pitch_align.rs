//! Channel/context pitch alignment and its context-resize helper.
//!
//! The alignment step aligns the engine's current context to the block target
//! pitch (from `e40[0]`) relative to the selected source element's nominal
//! pitch, rebuilds the harmonic frequency table by resampling the loaded
//! channel frame, updates `ctx.pitch`/`ctx.e8`, and records derived values
//! into the 40-byte `e40` block record.

use crate::dse::context::CtxData;

const FLT_MAX_NEG: f32 = -3.4028234663852886e38f32;
const LN2: f64 = 0.6931471805599453;
pub const MAX_FREQ: f32 = 22050.0;
pub const MASTER_TUNE: f32 = 440.0;

#[inline]
fn pitch_to_freq(pitch: f32, tune: f64) -> f32 {
    if pitch == FLT_MAX_NEG {
        0.0
    } else {
        (2.0f64.powf(f64::from(pitch) / 1200.0f64) * tune) as f32
    }
}

#[inline]
fn trunc_i32(v: f64) -> i32 {
    // Truncate toward zero.
    v as i32
}

/// Resize the three probability/harmonic arrays and enable the first three
/// context flags.
fn resize_context_mask(ctx: &mut CtxData, count: usize) {
    // Enable the low three context flag bits.
    ctx.flags |= 0x7;
    ctx.freqs = vec![0.0f32; count];
    ctx.levels = vec![10000.0f32; count];
    ctx.phases = vec![0.0f32; count];
}

/// Align the context pitch and harmonic table.
///
/// `ch_a_pitch`/`ch_a_freqs` and `ch_b_pitch`/`ch_b_freqs` describe the two
/// loaded channel frames; `frac` is the frame interpolation fraction.
/// `ch_a_freqs` are the raw frequency arrays (ascending harmonics).
/// `f14_minus1` selects the fixed-frequency branch of the function.
/// `curve9`/`curve9b` are zero by default.
/// Returns `true` when the main branch completed successfully.
pub fn align_note_pitch(
    ctx: &mut CtxData,
    ch_a_pitch: f32,
    ch_a_freqs: &[f32],
    ch_b_pitch: Option<f32>,
    ch_b_freqs: Option<&[f32]>,
    frac: f32,
    f14_minus1: bool,
    fsrc_pitch: f32,
    e40: &mut [f32; 10],
    a5: f32,
    curve9: f32,
    curve9b: f32,
) -> bool {
    let mut ratio = 0.0f32;
    align_note_pitch_ex(
        ctx, ch_a_pitch, ch_a_freqs, ch_b_pitch, ch_b_freqs, frac, f14_minus1, fsrc_pitch, e40, a5,
        curve9, curve9b, &mut ratio,
    )
}

/// Same as [`align_note_pitch`], additionally returning the saved ratio used
/// as `k_gain` by the synthesis stage.
#[allow(clippy::too_many_arguments)]
pub fn align_note_pitch_ex(
    ctx: &mut CtxData,
    ch_a_pitch: f32,
    ch_a_freqs: &[f32],
    ch_b_pitch: Option<f32>,
    ch_b_freqs: Option<&[f32]>,
    frac: f32,
    f14_minus1: bool,
    fsrc_pitch: f32,
    e40: &mut [f32; 10],
    a5: f32,
    curve9: f32,
    curve9b: f32,
    out_ratio: &mut f32,
) -> bool {
    *out_ratio = 0.0;
    let master_tune = f64::from(MASTER_TUNE);

    // L0 and L1 (pitch-equivalent frequencies).
    let (l0, l1) = if f14_minus1 {
        let f = pitch_to_freq(fsrc_pitch, 440.0);
        (f, f)
    } else {
        let mut p = ch_a_pitch;
        if frac > 1e-8f32 {
            if let Some(bp) = ch_b_pitch {
                p += frac * (bp - p);
            }
        }
        let l0 = pitch_to_freq(p, 440.0);
        let l1 = pitch_to_freq(fsrc_pitch, 440.0);
        (l0, l1)
    };

    // Target frequency from e40[0] + curve9 + a5.
    let temp = curve9 + (e40[0] + a5);
    let mut f_target = pitch_to_freq(temp, master_tune);
    if f_target > MAX_FREQ {
        f_target = MAX_FREQ;
    }
    let mut ok = f_target > 0.0f32 && l0 > 0.0f32;
    if !(l0 > FLT_MAX_NEG) {
        ok = false;
    }
    if !(ch_a_pitch > FLT_MAX_NEG) {
        ok = false;
    }

    if !ok {
        // Failure path: mark the context pitch invalid.
        ctx.pitch = FLT_MAX_NEG;
        update_e40_tail(ctx, e40, a5, curve9b);
        return false;
    }

    // ratio = target / L0; accepted only in (0.01, 100).
    let ratio = f_target / l0;
    if !(f64::from(ratio) > 0.01f64) || !(100.0f64 > f64::from(ratio)) {
        ctx.pitch = FLT_MAX_NEG;
        update_e40_tail(ctx, e40, a5, curve9b);
        return false;
    }

    // New harmonic count from max source count / ratio.
    let mut maxn = ch_a_freqs.len();
    if frac > 1e-8f32 {
        if let Some(bf) = ch_b_freqs {
            maxn = maxn.min(bf.len());
        }
    }
    let count_f = ((maxn as i32) as f32) / ratio;
    let count = trunc_i32(f64::from(count_f));
    if count <= 0 {
        ctx.pitch = FLT_MAX_NEG;
        update_e40_tail(ctx, e40, a5, curve9b);
        return false;
    }
    let count = count as usize;
    resize_context_mask(ctx, count);

    // Rebuild ctx.freqs by resampling the channel frame.
    let lim = MAX_FREQ * 0.95f32;
    let mut output_harmonic_index: usize = 0;
    let mut previous_harmonic_freq: f32 = 0.0f32;
    let mut last_freq_delta: f32 = 0.0f32;
    let orig_n = maxn;
    let mut current_n = orig_n;
    loop {
        if output_harmonic_index >= count {
            break;
        }
        let saved_last_freq_delta = last_freq_delta;
        let mut scaled_position = (output_harmonic_index as f32) + 1.0f32;
        scaled_position *= ratio;
        let d = f64::from(scaled_position) - 1.0f64 + 0.5f64;
        let mut source_harmonic_index: usize = if 0.0f64 < d {
            trunc_i32(d).max(0) as usize
        } else {
            0
        };
        if source_harmonic_index >= current_n {
            break;
        }
        let f_first = if source_harmonic_index < ch_a_freqs.len() {
            ch_a_freqs[source_harmonic_index]
        } else {
            0.0
        };
        if !(f_first > 0.0f32) {
            // Zero-slot extrapolation loop.
            loop {
                current_n = current_n.saturating_sub(1);
                if source_harmonic_index >= current_n {
                    break;
                }
                previous_harmonic_freq += saved_last_freq_delta;
                source_harmonic_index += 1;
                if previous_harmonic_freq > lim {
                    break;
                }
                let f = if source_harmonic_index < ch_a_freqs.len() {
                    ch_a_freqs[source_harmonic_index]
                } else {
                    0.0
                };
                if f > 0.0f32 {
                    break;
                }
            }
            // Restore the original max count.
            current_n = orig_n;
        }
        let f0 = if source_harmonic_index < ch_a_freqs.len() {
            ch_a_freqs[source_harmonic_index]
        } else {
            0.0
        };
        if !(f0 > 0.0f32) {
            // Compare the accumulated value against the limit.
            if previous_harmonic_freq > lim {
                break;
            }
            output_harmonic_index += 1;
            if output_harmonic_index >= count {
                break;
            }
            continue;
        }
        // Write and rescale the harmonic frequency.
        ctx.freqs[output_harmonic_index] = f0;
        let diff = f0 - previous_harmonic_freq;
        previous_harmonic_freq = f0;
        let mut chosen = f0;
        if frac > 1e-8f32 {
            if let Some(bf) = ch_b_freqs {
                if source_harmonic_index < bf.len() && bf[source_harmonic_index] > 0.0f32 {
                    let mut v = bf[source_harmonic_index] - chosen;
                    v *= frac;
                    v += chosen;
                    chosen = v;
                    ctx.freqs[output_harmonic_index] = chosen;
                }
            }
        }
        last_freq_delta = diff;
        let denom = (source_harmonic_index as f32) + 1.0f32;
        scaled_position /= denom;
        scaled_position *= chosen;
        ctx.freqs[output_harmonic_index] = scaled_position;
        if ctx.freqs[output_harmonic_index] > lim {
            break;
        }
        output_harmonic_index += 1;
    }
    if output_harmonic_index + 1 < count {
        ctx.freqs[output_harmonic_index + 1] = MAX_FREQ + 1.0f32;
    }

    // Tracked frequency delta is retained for parity but not read afterwards.
    let _ = last_freq_delta;

    // Log-ratio argument for e8.
    let x = if f14_minus1 {
        ratio
    } else if ratio > 1.0f32 {
        let t = f_target / l1;
        let scaled_target = t * 1.5f32;
        if scaled_target < ratio {
            scaled_target
        } else {
            ratio
        }
    } else {
        ratio
    };
    let l = (x as f64).ln();
    let lf = l as f32;
    let val = (f64::from(lf) * 6.0f64 / LN2) as f32;
    ctx.e8 += val;

    // Set the active flag and interpolate the channel pitch.
    ctx.flags |= 0x200;
    let mut pitch = ch_a_pitch;
    if frac > 1e-8f32 {
        if let Some(bp) = ch_b_pitch {
            let mut d = bp - ch_a_pitch;
            d *= frac;
            d += pitch;
            pitch = d;
        }
    }

    // Convert to frequency when bit 31 is set, scale by ratio, then convert
    // back to cents.
    let mut freq_val = if (ctx.flags & 0x8000_0000) != 0 {
        if pitch == FLT_MAX_NEG {
            0.0f32
        } else {
            (2.0f64.powf(f64::from(pitch) / 1200.0f64) * 440.0f64) as f32
        }
    } else {
        pitch
    };
    freq_val *= ratio;
    if freq_val > 0.0f32 {
        let xd = f64::from(freq_val) / 440.0f64;
        let l = xd.ln();
        let cents = l * 1200.0f64 / LN2;
        ctx.pitch = cents as f32;
    } else {
        ctx.pitch = FLT_MAX_NEG;
    }

    // Keep the high flag word, force bit 31, and save the ratio.
    ctx.flags |= 0x8000_0000;
    let _saved_ratio = ratio; // saved for synthesis gain
    *out_ratio = ratio;

    update_e40_tail(ctx, e40, a5, curve9b);
    true
}

/// Final writes into the e40 block record.
fn update_e40_tail(ctx: &CtxData, e40: &mut [f32; 10], a5: f32, curve9b: f32) {
    if e40[5] != FLT_MAX_NEG {
        let t = curve9b + e40[5];
        e40[6] = t;
        e40[7] = t + a5;
    }
    if ctx.pitch > FLT_MAX_NEG {
        e40[8] = ctx.pitch;
    } else {
        e40[8] = FLT_MAX_NEG;
    }
}
