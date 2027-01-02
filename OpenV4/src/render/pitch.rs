//! Pitch curve computation for rendered audio blocks.

use crate::render::style::DseStyle;

fn at_f32(x: f64) -> f64 {
    f64::from(x as f32)
}

fn is_legacy_style(st: &DseStyle) -> bool {
    let l = DseStyle::legacy();
    st.accent_field.to_bits() == l.accent_field.to_bits()
        && st.decay_field.to_bits() == l.decay_field.to_bits()
        && st.opening_field.to_bits() == l.opening_field.to_bits()
        && st.bend_dep_field.to_bits() == l.bend_dep_field.to_bits()
        && st.bend_len1_field.to_bits() == l.bend_len1_field.to_bits()
        && st.bend_len2_field.to_bits() == l.bend_len2_field.to_bits()
        && st.reset_bend_len_field.to_bits() == l.reset_bend_len_field.to_bits()
        && st.release_base_len_field.to_bits() == l.release_base_len_field.to_bits()
        && st.reset_offset_field.to_bits() == l.reset_offset_field.to_bits()
        && st.transition_amp_field.to_bits() == l.transition_amp_field.to_bits()
        && st.tail_fall_field.to_bits() == l.tail_fall_field.to_bits()
        && st.rise_port == l.rise_port
        && st.fall_port == l.fall_port
}

/// Bit-exact legacy JP path (no `<nStyle>` / `<pStyle>`): all style event
/// parameters are zero, matching the legacy all-zero style profile.
fn legacy_pitch_curve_seconds(notes: &[(f64, f64, u8)], total_blocks: usize) -> Vec<f32> {
    // Block length in seconds, stored as a double equal to f32(256/44100).
    const B: f64 = 0.00580498855561018;
    // Voice/default parameters are f32 values held in double precision.
    const F01: f64 = 0.10000000149011612; // f32(0.1)
    const F004: f64 = 0.03999999910593033; // f32(0.04)
    const F014: f64 = 0.14000000059604645; // f32(0.14)
    const F005: f64 = 0.05000000074505806; // f32(0.05)
    const F04: f64 = 0.4000000059604645; // f32(0.4)
    const F02: f64 = 0.20000000298023224; // f32(0.2)
    const F07: f64 = 0.699999988079071; // f32(0.7)
    const R0: f64 = 0.040624998509883881; // f32(0.040625)
    let mut out = vec![f32::NAN; total_blocks.max(1)];
    #[derive(Clone, Copy)]
    struct St {
        start_t: f64,
        end_t: f64,
        d_sec: f64,
        p40: f64,
        p48: f64,
        p50: f64,
        p58: f64,
        target: f32,
    }
    fn refresh(ps: St) -> St {
        let d = ps.d_sec;
        let mut p40 = ps.p40;
        let p58 = R0.min(F07 * d);
        if p40 + p58 > d {
            p40 = d - p58;
        }
        let p48 = if ps.p48 > 0.0 {
            let rem = d - p40 - p58;
            let v = F014.min(rem.max(0.0));
            if v < F005 { 0.0 } else { v }
        } else {
            ps.p48
        };
        let p50 = (d - p40 - p58 - p48).max(0.0);
        St {
            p40,
            p48,
            p50,
            p58,
            ..ps
        }
    }
    let mut prev: Option<St> = None;
    let w_lin = |out: &mut Vec<f32>, a: i64, z: i64, va: f64, vz: f64| {
        if z < 0 {
            return;
        }
        let a = a.max(0);
        let z = z.min(out.len() as i64 - 1);
        if z < a {
            return;
        }
        if z == a {
            out[a as usize] = va as f32;
            return;
        }
        let n = (z - a) as f64;
        for i in a..=z {
            let v = va + (vz - va) * (((i - a) as f64) / n);
            out[i as usize] = v as f32;
        }
    };
    let w_const = |out: &mut Vec<f32>, a: i64, z: i64, v: f32| {
        if z < 0 {
            return;
        }
        let a = a.max(0);
        let z = z.min(out.len() as i64 - 1);
        for i in a..=z {
            out[i as usize] = v;
        }
    };
    for &(s_sec, e_sec, midi) in notes {
        let st_ms = (s_sec * 1000.0).round();
        let dur_ms = ((e_sec - s_sec) * 1000.0).round();
        let s_blk = (st_ms / (B * 1000.0) + 0.5).floor() as i64;
        let d_blk = (dur_ms / (B * 1000.0)).floor() as i64;
        if d_blk < 0 {
            continue;
        }
        let end_blk = s_blk + d_blk;
        let start_t = s_blk as f64 * B;
        let end_t = end_blk as f64 * B;
        let d_sec = d_blk as f64 * B;
        let target = ((f32::from(midi)) - 69.0) * 100.0;
        let reset = match prev {
            None => true,
            Some(p) => (start_t - p.end_t) > F04,
        };
        if !reset {
            if let Some(p) = prev {
                prev = Some(refresh(p));
            }
        }
        let a0 = if reset { F01 } else { F004 };
        let mut p58 = R0.min(0.7 * d_sec);
        let mut p40 = a0.min((d_sec - p58).max(0.0));
        let rem = d_sec - p40 - p58;
        let p48;
        if rem < F005 {
            let sum = p40 + p58;
            if sum > 0.0 {
                let sc = d_sec / sum;
                p40 *= sc;
                p58 *= sc;
            }
            p48 = 0.0;
        } else {
            p48 = rem.min(F014);
        }
        let p50 = (d_sec - p40 - p58 - p48).max(0.0);
        let a_s = ((end_t - p58) / B).floor() as i64;
        if reset {
            let n1_f = (start_t - F04) / B + 0.5;
            let n1 = if n1_f <= 0.0 { 0 } else { n1_f.trunc() as i64 };
            if s_blk > n1 {
                let base = f64::from(target) - 150.0;
                let den = (s_blk - n1) as f64;
                for i in n1..s_blk {
                    let val = base + (((i - n1) as f64) / den) * 150.0;
                    if i >= 0 && (i as usize) < out.len() {
                        out[i as usize] = val as f32;
                    }
                }
            }
            if s_blk >= 0 && (s_blk as usize) < out.len() {
                out[s_blk as usize] = target;
            }
            if a_s >= s_blk {
                w_const(&mut out, s_blk, a_s, target);
            }
        } else if let Some(ps) = prev {
            let t0 = ((ps.end_t - ps.p58) / B + 0.5).floor() as i64;
            let t_end = ((start_t + p40) / B + 0.5).floor() as i64;
            if ps.p50 > 0.0 {
                let f0 = ((ps.start_t + ps.p40 + ps.p48) / B + 0.5).floor() as i64;
                if t0 >= f0 {
                    w_const(&mut out, f0, t0, ps.target);
                }
            }
            let n = t_end - t0;
            if n > 0 {
                let p0 = f64::from(ps.target);
                let p1 = f64::from(target);
                let p48f = (p48 / 0.1).clamp(0.0, 1.0);
                let amp = 25.0 * p48f * (0.15 + 0.85 * ((p1 - p0).abs().min(300.0) / 300.0));
                for i in t0..t_end {
                    if i < 0 || (i as usize) >= out.len() {
                        continue;
                    }
                    let u = ((i - t0) as f64) / (n as f64);
                    let t = 2.0 * u - 1.0;
                    let sgn = if t < 0.0 { -1.0 } else { 1.0 };
                    let e = 0.5 * (1.0 + sgn * t.abs().powf(F07));
                    let c = (t * std::f64::consts::FRAC_PI_2).cos();
                    let corr = if t < 0.0 { c.abs().sqrt() } else { c * c };
                    let val = p0 + (p1 - p0) * e - amp * corr;
                    out[i as usize] = val as f32;
                }
            }
            if a_s >= t_end {
                w_const(&mut out, t_end, a_s, target);
            }
        }
        if p50 > 0.15 {
            let x = (0.5 * p50).max(p50 - 0.05);
            let a1 = ((start_t + p40 + p48 + x) / B + 0.5).floor() as i64;
            let e1 = ((start_t + p40 + p48 + x + F02) / B + 0.5).floor() as i64;
            let b1 = ((end_t + 0.5) / B).floor() as i64;
            let base = out
                .get(a1.max(0) as usize)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(target) as f64;
            let n1 = e1 - a1;
            if n1 > 0 {
                w_lin(&mut out, a1, e1, base, base - 25.0);
            } else {
                w_const(&mut out, a1, a1, (base - 25.0) as f32);
            }
            let n2 = b1 - e1;
            if n2 > 0 {
                w_lin(&mut out, e1, b1, base - 25.0, base - 75.0);
            } else {
                w_const(&mut out, e1, e1, (base - 75.0) as f32);
            }
        } else {
            let a_s2 = ((end_t - p58) / B).floor() as i64;
            let b_s = ((end_t + F02) / B).floor() as i64;
            let base = out
                .get(a_s2.max(0) as usize)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(target) as f64;
            let n = b_s - a_s2;
            if n > 0 {
                w_lin(&mut out, a_s2, b_s, base, base - 20.0);
            } else {
                w_const(&mut out, a_s2, a_s2, base as f32);
            }
        }
        prev = Some(St {
            start_t,
            end_t,
            d_sec,
            p40,
            p48,
            p50,
            p58,
            target,
        });
    }
    out
}

/// Computes the pitch contour for a sequence of notes sorted by start time.
/// `notes` holds `(start_sec, end_sec, midi)`; times are rounded to whole
/// milliseconds the same way the score exporter does.
#[allow(dead_code)]
pub(crate) fn build_native_pitch_curve(notes: &[(f64, f64, u8)], total_blocks: usize) -> Vec<f32> {
    legacy_pitch_curve_seconds(notes, total_blocks)
}

/// Styled variant of [`build_native_pitch_curve`] using per-note [`DseStyle`]
/// fields.
#[allow(dead_code)]
pub(crate) fn build_native_pitch_curve_styled(
    notes: &[(f64, f64, u8, DseStyle)],
    total_blocks: usize,
) -> Vec<f32> {
    build_native_pitch_curve_styled_t(notes, total_blocks, None)
}

/// Styled curve with an optional Portamento Timing step curve sampled at
/// each note start block.
#[allow(dead_code)]
pub(crate) fn build_native_pitch_curve_styled_t(
    notes: &[(f64, f64, u8, DseStyle)],
    total_blocks: usize,
    t_curve: Option<&[f32]>,
) -> Vec<f32> {
    build_native_pitch_curve_styled_t_flags(notes, total_blocks, t_curve, None)
}

pub(crate) fn build_native_pitch_curve_styled_t_flags(
    notes: &[(f64, f64, u8, DseStyle)],
    total_blocks: usize,
    t_curve: Option<&[f32]>,
    double_flags: Option<&[bool]>,
) -> Vec<f32> {
    if notes.iter().all(|n| is_legacy_style(&n.3))
        && !double_flags.map(|f| f.iter().any(|&x| x)).unwrap_or(false)
    {
        let plain: Vec<(f64, f64, u8)> = notes.iter().map(|&(s, e, m, _)| (s, e, m)).collect();
        return legacy_pitch_curve_seconds(&plain, total_blocks);
    }
    // Block length in seconds, stored as a double equal to f32(256/44100).
    const B: f64 = 0.00580498855561018;
    let converted: Vec<(i64, i64, u8, DseStyle)> = notes
        .iter()
        .map(|&(s_sec, e_sec, midi, style)| {
            let st_ms = (s_sec * 1000.0).round();
            let dur_ms = ((e_sec - s_sec) * 1000.0).round();
            let s_blk = (st_ms / (B * 1000.0) + 0.5).floor() as i64;
            let d_blk = (dur_ms / (B * 1000.0)).floor() as i64;
            (s_blk, d_blk, midi, style)
        })
        .collect();
    build_native_pitch_curve_blocks_internal(&converted, total_blocks, t_curve, double_flags)
}

/// Styled block-timed variant (plan/prefix curves use absolute block indices).
pub(crate) fn build_native_pitch_curve_blocks_styled(
    notes: &[(u32, u32, u8, DseStyle)],
    total_blocks: usize,
) -> Vec<f32> {
    build_native_pitch_curve_blocks_styled_t(notes, total_blocks, None)
}

pub(crate) fn build_native_pitch_curve_blocks_styled_t(
    notes: &[(u32, u32, u8, DseStyle)],
    total_blocks: usize,
    t_curve: Option<&[f32]>,
) -> Vec<f32> {
    build_native_pitch_curve_blocks_styled_t_flags(notes, total_blocks, t_curve, None)
}

pub(crate) fn build_native_pitch_curve_blocks_styled_t_flags(
    notes: &[(u32, u32, u8, DseStyle)],
    total_blocks: usize,
    t_curve: Option<&[f32]>,
    double_flags: Option<&[bool]>,
) -> Vec<f32> {
    if notes.iter().all(|n| is_legacy_style(&n.3))
        && !double_flags.map(|f| f.iter().any(|&x| x)).unwrap_or(false)
    {
        let plain: Vec<(u32, u32, u8)> = notes.iter().map(|&(sb, eb, m, _)| (sb, eb, m)).collect();
        return build_native_pitch_curve_blocks(&plain, total_blocks);
    }
    let converted: Vec<(i64, i64, u8, DseStyle)> = notes
        .iter()
        .map(|&(sb, eb, midi, style)| (sb as i64, eb as i64 - sb as i64, midi, style))
        .collect();
    build_native_pitch_curve_blocks_internal(&converted, total_blocks, t_curve, double_flags)
}

#[derive(Clone, Copy)]
struct PitchNoteState {
    start_t: f64,
    end_t: f64,
    d_sec: f64,
    p40: f64,
    p48: f64,
    p50: f64,
    p58: f64,
    s60: f64,
    s68: f64,
    s70: f64,
    s78: f64,
    target: f32,
}

#[inline]
fn pitch_set(out: &mut [f32], i: i64, v: f32) {
    if i >= 0 && (i as usize) < out.len() {
        out[i as usize] = v;
    }
}

#[inline]
fn pitch_get(out: &[f32], i: i64) -> Option<f32> {
    if i >= 0 && (i as usize) < out.len() {
        Some(out[i as usize])
    } else {
        None
    }
}

fn refresh_previous_pitch_state(p: &mut PitchNoteState, bend_len2: f64, release_len: f32) {
    p.p58 = f64::from(release_len);
    if 0.7 < p.p58 / p.d_sec {
        p.p58 = p.d_sec * 0.699999988079071;
    }
    if p.d_sec < p.p58 + p.p40 {
        p.p40 = p.d_sec - p.p58;
    }
    if p.p48 > 0.0 {
        let d46 = at_f32(bend_len2);
        let mut d43 = (p.d_sec - p.p40) - p.p58;
        if d46 < d43 {
            d43 = d46;
        }
        if d43 <= 0.0 {
            d43 = 0.0;
        }
        p.p48 = d43;
        if d43 < at_f32(0.05) {
            p.p48 = 0.0;
        }
    }
    if p.p48 == 0.0 {
        p.s68 = p.s60;
    }
    p.p50 = (p.d_sec - p.p40 - p.p58 - p.p48).max(0.0);
    if p.p50 == 0.0 {
        p.s70 = p.s68;
    }
}

fn init_pitch_note_state(
    start_t: f64,
    end_t: f64,
    d_sec: f64,
    target: f32,
    bend_dep: f64,
    reset_bend_len: f64,
    bend_len1: f64,
    bend_len2: f64,
    p58_base: f32,
    reset: bool,
) -> PitchNoteState {
    // Initialize the current note state.
    let s60 = -at_f32(bend_dep);
    let mut s68 = 0.0f64;
    let mut s70 = 0.0f64;
    let mut s78 = f64::from((bend_dep as f32) * 0.25f32);
    let p40_style = if reset { reset_bend_len } else { bend_len1 };
    let mut p40 = at_f32(p40_style);
    if p40 <= 0.0 {
        p40 = 0.0;
    }
    let mut p58 = f64::from(p58_base);
    if p58 <= 0.0 {
        p58 = 0.0;
    }
    if 0.7 < p58 / d_sec {
        p58 = d_sec * 0.699999988079071;
    }
    if d_sec < p58 + p40 {
        p40 = (d_sec - p58).max(0.0);
    }
    let p48_pre = at_f32(bend_len2);
    let rem = d_sec - p40 - p58;
    let mut p48 = if p48_pre < rem { p48_pre } else { rem };
    if p48 <= 0.0 {
        p48 = 0.0;
    }
    if p48 > 0.0 && p48 < at_f32(0.05) {
        p48 = 0.0;
        let scale = d_sec / (p58 + p40);
        p40 = p40 * scale;
        p58 = p58 * scale;
    }
    let mut p50 = d_sec - p40 - p58 - p48;
    if p50 <= 0.0 {
        p50 = 0.0;
    }
    if p48 == 0.0 {
        s68 = s60;
    }
    if p50 == 0.0 {
        s70 = s68;
    }
    if p48 > 0.0 && p48 < 0.25 {
        s78 = p48 * 4.0 * s78;
        s68 = (s68 - s60) * p48 * 4.0 + s60;
    }
    if p50 > 0.0 && p50 < 0.15 {
        s70 = ((s70 - s68) * p50) / 0.15 + s68;
    }

    // Keep mutable copies of the current state.
    let cur = PitchNoteState {
        start_t,
        end_t,
        d_sec,
        p40,
        p48,
        p50,
        p58,
        s60,
        s68,
        s70,
        s78,
        target,
    };

    cur
}

fn apply_reset_pitch_ramp(
    out: &mut [f32],
    s_blk: i64,
    cur: &mut PitchNoteState,
    target: f32,
    reset_offset: f64,
) {
    const B: f64 = 0.00580498855561018;
    const RESET_PRE_RAMP: f64 = 150.0;
    const S_A0: f64 = 0.4;

    // Reset pre-ramp and ramp into the note.
    let reset_floor = target - (RESET_PRE_RAMP as f32);
    let reset_target_ramp = target - (reset_offset as f32);
    let reset_floor_f64 = f64::from(reset_floor);
    let reset_target_f64 = f64::from(reset_target_ramp);
    let mut reset_start_f = (cur.start_t - f64::from(S_A0 as f32)) / B + 0.5;
    if reset_start_f <= 0.0 {
        reset_start_f = 0.0;
    }
    let n1 = reset_start_f as i64;
    if s_blk < n1 {
        for i in s_blk..n1 {
            pitch_set(out, i, reset_floor);
        }
    }
    if n1 < s_blk {
        let n = (s_blk - n1) as f64;
        for i in n1..s_blk {
            let frac = (i - n1) as f64 / n;
            let val = frac * (reset_target_f64 - reset_floor_f64) + reset_floor_f64;
            pitch_set(out, i, val as f32);
        }
    }
    pitch_set(out, s_blk, reset_target_ramp);
    let end_p40 = ((cur.start_t + cur.p40) / B + 0.5) as i64;
    if s_blk < end_p40 {
        let n = (end_p40 - s_blk) as f64;
        let top = f64::from(cur.target) + cur.s60;
        for i in s_blk..end_p40 {
            let frac = (i - s_blk) as f64 / n;
            let val = frac * (top - reset_target_f64) + reset_target_f64;
            pitch_set(out, i, val as f32);
        }
    }
    cur.s78 *= 0.5;
}

fn apply_pitch_continuation(
    out: &mut [f32],
    cur: &mut PitchNoteState,
    mut p: PitchNoteState,
    portamento_scale: f64,
    transition_amp: f64,
) -> PitchNoteState {
    const B: f64 = 0.00580498855561018;

    // Adjust state for a continuation note.
    if portamento_scale > 1e-08 {
        let cap = (cur.d_sec - cur.p40) * 0.7;
        let mut shift = (p.p58 + 0.1) * portamento_scale * 2.0;
        if shift > cap {
            shift = cap;
        }
        let old_d = cur.d_sec;
        cur.start_t += shift;
        let scale = (old_d - shift) / old_d;
        cur.p40 *= scale;
        cur.p48 *= scale;
        cur.p50 *= scale;
        cur.p58 *= scale;
        cur.d_sec = old_d * scale;
        if cur.p48 > 0.0 && cur.p48 < 0.15 {
            cur.s78 = (cur.p48 / 0.15) * cur.s78;
            cur.s68 = ((cur.s68 - cur.s60) * cur.p48) / 0.15 + cur.s60;
        }
        if cur.p50 > 0.0 && cur.p50 < 0.15 {
            cur.s70 = ((cur.s70 - cur.s68) * cur.p50) / 0.15 + cur.s68;
        }
        let new_prev_d = p.d_sec + shift;
        p.d_sec = new_prev_d;
        p.p58 = (0.9 - portamento_scale * 0.35) * shift * portamento_scale
            + (1.0 - portamento_scale) * p.p58;
        let denom = p.p48 + p.p40 + p.p50;
        let scale_p = (new_prev_d - p.p58) / denom;
        p.p48 *= scale_p;
        p.p40 *= scale_p;
        p.p50 *= scale_p;
    }
    if portamento_scale < -1e-08 {
        let max_shift = p.d_sec * 0.8;
        let mut prev_shift = (cur.p40 + 0.1) * portamento_scale * -2.0;
        if max_shift < prev_shift {
            prev_shift = max_shift;
        }
        let cur_duration = cur.d_sec;
        let factor = (prev_shift + cur_duration) / cur_duration;
        cur.start_t -= prev_shift;
        cur.p48 *= factor;
        cur.p40 *= factor;
        cur.p50 *= factor;
        cur.p58 *= factor;
        cur.d_sec = factor * cur_duration;
        let prev_duration = p.d_sec;
        let factor_p = (prev_duration - prev_shift) / prev_duration;
        let old_prev_p50 = p.p50 * factor_p;
        p.p40 *= factor_p;
        let new_p48 = factor_p * p.p48;
        p.d_sec = prev_duration * factor_p;
        p.p48 = new_p48;
        p.p50 = old_prev_p50;
        p.p58 *= factor_p;
        if new_p48 > 0.0 && new_p48 < 0.15 {
            p.s78 = (new_p48 / 0.15) * p.s78;
            p.s68 = ((p.s68 - p.s60) * new_p48) / 0.15 + p.s60;
        }
        if old_prev_p50 > 0.0 && old_prev_p50 < 0.15 {
            p.s70 = ((p.s70 - p.s68) * old_prev_p50) / 0.15 + p.s68;
        }
    }
    // Trim previous note when current note starts before prev ends.
    let p_start = p.start_t;
    let p_d = p.d_sec;
    if cur.start_t < p_start + p_d {
        let factor = ((cur.start_t - (p_start + p_d)) + p_d) / p_d;
        p.p40 *= factor;
        p.d_sec = p_d * factor;
        p.p48 *= factor;
        p.p50 *= factor;
        p.p58 *= factor;
    }
    // Fill previous note's p50 region and transition into current.
    if p.p50 > 0.0 {
        let mut transition_lead_time = 0.0f64;
        if p.p50 > 0.03 {
            transition_lead_time = p.p50 * 0.3;
            if transition_lead_time < 0.03 {
                transition_lead_time = 0.03;
            }
        }
        let lead_end_t = p.start_t + p.p40 + p.p48;
        let a = (lead_end_t / B + 0.5) as i64;
        let t0 = ((p.p50 + lead_end_t) / B + 0.5) as i64;
        let start_pitch = pitch_get(out, a).unwrap_or(0.0) as f64;
        let mid_pitch = f64::from(p.target) + p.s68;
        let mut mid = ((transition_lead_time / B + 0.5) as i64) + a;
        if t0 < mid {
            mid = t0;
        }
        if a < mid {
            let n = (mid - a) as f64;
            for k in 0..(mid - a) {
                let v = ((k as f64) / n) * (mid_pitch - start_pitch) + start_pitch;
                pitch_set(out, a + k, v as f32);
            }
        }
        let end_pitch = f64::from(p.target) + p.s70;
        if mid < t0 {
            let n = (t0 - mid) as f64;
            for k in 0..(t0 - mid) {
                let v = ((k as f64) / n) * (end_pitch - mid_pitch) + mid_pitch;
                pitch_set(out, mid + k, v as f32);
            }
        }
        pitch_set(out, t0, end_pitch as f32);
    }
    // Transition curve from the previous note to the current note.
    let t0 = ((p.start_t + p.d_sec - p.p58) / B + 0.5) as i64;
    let t_end = ((cur.start_t + cur.p40) / B + 0.5) as i64;
    let mut amp = at_f32(transition_amp);
    let diff = (f32::from(cur.target) - f32::from(p.target)).abs();
    if f64::from(diff) < 300.0 {
        amp = (f64::from(diff) / 300.0 * 0.85 + 0.15) * amp;
    }
    if t0 < t_end {
        let n = (t_end - t0) as f64;
        let prev_end_val = (f64::from(p.target) + p.s70) as f32;
        let prev_end_d = f64::from(prev_end_val);
        let cur_top = (f64::from(f32::from(cur.target)) + cur.s60) as f32;
        let cur_top_d = f64::from(cur_top);
        for i in 0..(t_end - t0) {
            let t = ((i as f64) / n) * 2.0 - 1.0;
            let tp = if t < 0.0 {
                -(t.abs().powf(0.7))
            } else {
                t.powf(0.7)
            };
            let mut p48f = cur.p48 / 0.1;
            if p48f >= 1.0 {
                p48f = 1.0;
            }
            let angle = t * std::f64::consts::FRAC_PI_2;
            let corr = if t >= 0.0 {
                p48f * amp * angle.cos().powi(2)
            } else {
                angle.cos().abs().sqrt() * p48f * amp
            };
            let lin = (cur_top_d - prev_end_d) * (tp + 1.0) * 0.5 + prev_end_d;
            let val = lin - corr;
            pitch_set(out, t0 + i, val as f32);
        }
    }

    p
}

fn write_post_transition_pitch(out: &mut [f32], cur: &PitchNoteState, tail_fall: f64) {
    const B: f64 = 0.00580498855561018;
    const S_D0: f64 = 0.2;
    const S_D8: f64 = 50.0;
    const S_E0: f64 = 0.5;
    // Common post-transition pitch writes.
    let end_p40 = ((cur.start_t + cur.p40) / B + 0.5) as i64;
    pitch_set(
        out,
        end_p40,
        ((f64::from(cur.target) + cur.s60) as f32) as f32,
    );
    if cur.p48 > 0.0 {
        let a = end_p40;
        let b = ((cur.start_t + cur.p40 + cur.p48) / B + 0.5) as i64;
        if a < b {
            let n = (b - a) as f64;
            for i in 0..(b - a) {
                let frac = (i as f64) / n;
                let theta = (frac * 2.0 - 1.0) * std::f64::consts::FRAC_PI_2;
                let c2 = theta.cos().powi(2);
                let val = f64::from(f32::from(cur.target)) + cur.s60 + (cur.s68 - cur.s60) * frac
                    - cur.s78 * c2;
                pitch_set(out, a + i, val as f32);
            }
        }
        pitch_set(out, b, (f64::from(cur.target) + cur.s68) as f32);
    }
    if cur.p50 > 0.0 {
        let base_t = cur.start_t + cur.p40 + cur.p48;
        let start_v = f64::from(cur.target) + cur.s68;
        let end_v = f64::from(cur.target) + cur.s70;
        let mut a = (base_t / B + 0.5) as i64;
        let b = ((cur.p50 + base_t) / B + 0.5) as i64;
        if cur.p50 >= 0.3 {
            let chunks = (cur.p50 / 0.2) as i64;
            let mut local_time = 0.2f64;
            let a0 = (base_t / B + 0.5) as i64;
            let mut last_v = start_v;
            let mut cur_a = a;
            if chunks > 0 {
                let base_a_d = a0 as f64;
                for k in 0..chunks {
                    let mut chunk_end_t = local_time / B + base_a_d;
                    let mut target_v = f64::from(cur.target);
                    if k == chunks - 1 {
                        local_time = cur.p50;
                        target_v = end_v;
                        chunk_end_t = (base_t + cur.p50) / B;
                    }
                    let c8 = (chunk_end_t + 0.5) as i64;
                    if cur_a <= c8 {
                        let n = (c8 - cur_a) as i64;
                        for i in 0..=n {
                            if n > 0 {
                                let v = ((i as f64) / (n as f64)) * (target_v - last_v) + last_v;
                                pitch_set(out, cur_a + i, v as f32);
                            } else {
                                pitch_set(out, cur_a + i, target_v as f32);
                            }
                        }
                    }
                    local_time += 0.2;
                    last_v = target_v;
                    cur_a = c8;
                }
            }
            let _ = &mut a;
        } else {
            if a < b {
                let n = (b - a) as f64;
                for i in 0..(b - a) {
                    let v = ((i as f64) / n) * (end_v - start_v) + start_v;
                    pitch_set(out, a + i, v as f32);
                }
            }
            pitch_set(out, b, end_v as f32);
        }
    }
    // Tail: always short ramp base -> base-20 over end_t+0.2.
    let a_tail = ((cur.start_t + cur.p40 + cur.p48 + cur.p50) / B) as i64;
    let b_short = ((cur.end_t + S_D0) / B) as i64;
    if let Some(base) = pitch_get(out, a_tail) {
        let base_d = f64::from(base);
        if a_tail <= b_short {
            let n = (b_short - a_tail) as f64;
            for i in 0..=(b_short - a_tail) {
                let v = if n > 0.0 {
                    (i as f64 / n) * ((base_d - 20.0) - base_d) + base_d
                } else {
                    base_d
                };
                pitch_set(out, a_tail + i, v as f32);
            }
        }
    }
    if cur.p50 > 0.15 {
        let x = (cur.p50 * 0.5).max(cur.p50 - 0.05);
        let a1 = ((cur.start_t + cur.p40 + cur.p48 + x) / B + 0.5) as i64;
        let base = pitch_get(out, a1).unwrap_or(cur.target);
        let base_d = f64::from(base);
        let v1 = base - (tail_fall as f32);
        let v1_d = f64::from(v1);
        let e1 = ((cur.start_t + cur.p40 + cur.p48 + x + S_D0) / B + 0.5) as i64;
        if a1 < e1 {
            let n = (e1 - a1) as f64;
            for i in 0..(e1 - a1) {
                let val = ((i as f64) / n) * (v1_d - base_d) + base_d;
                pitch_set(out, a1 + i, val as f32);
            }
        }
        pitch_set(out, e1, v1);
        let b1 = ((cur.end_t + S_E0) / B) as i64;
        if e1 <= b1 {
            let n = (b1 - e1) as f64;
            for i in 0..=(b1 - e1) {
                let val = if n > 0.0 {
                    (i as f64 / n) * ((v1_d - S_D8) - v1_d) + v1_d
                } else {
                    v1_d
                };
                pitch_set(out, e1 + i, val as f32);
            }
        }
    }
}

fn build_native_pitch_curve_blocks_internal(
    notes: &[(i64, i64, u8, DseStyle)],
    total_blocks: usize,
    t_curve: Option<&[f32]>,
    double_flags: Option<&[bool]>,
) -> Vec<f32> {
    // Block length in seconds, stored as a double equal to f32(256/44100).
    const B: f64 = 0.00580498855561018;
    // Fixed default style fields not set by the note style parameters.
    const S_A0: f64 = 0.4; // Reset gap threshold.

    let mut out = vec![f32::NAN; total_blocks.max(1)];
    let mut prev: Option<PitchNoteState> = None;
    // The pitch pass can run twice for the same note when a phrase break
    // enters the short-gap branch and the onset interior exceeds the available
    // length.
    let mut work: Vec<(i64, i64, u8, DseStyle)> = Vec::with_capacity(notes.len() * 2);
    for (ni, &n) in notes.iter().enumerate() {
        work.push(n);
        if double_flags
            .and_then(|f| f.get(ni))
            .copied()
            .unwrap_or(false)
        {
            work.push(n);
        }
    }
    for &(s_blk, d_blk, midi, style) in &work {
        if d_blk < 0 {
            continue;
        }
        let end_blk = s_blk + d_blk;
        let start_t = s_blk as f64 * B;
        let end_t = end_blk as f64 * B;
        let d_sec = d_blk as f64 * B;
        let target = ((f32::from(midi)) - 69.0) * 100.0;

        // Style-derived fields (exact f32 values stored in f64).
        let bend_dep = style.bend_dep_field;
        let reset_bend_len = style.reset_bend_len_field;
        let bend_len1 = style.bend_len1_field;
        let bend_len2 = style.bend_len2_field;
        let release_base_len = style.release_base_len_field;
        let reset_offset = style.reset_offset_field;
        let transition_amp = style.transition_amp_field;
        let tail_fall = style.tail_fall_field;
        let p58_base = ((f64::from(release_base_len as f32)) * 0.8125) as f32; // p58 base f32
        let mut release_len: f32 = p58_base;
        // Sample the Portamento Timing curve at the note start block; a
        // neutral value of 0.5 gives portamento_scale = 0.
        let mut portamento_scale: f64 = 0.0;
        if let Some(tc) = t_curve {
            let v = if s_blk >= 0 {
                tc.get(s_blk as usize).copied().unwrap_or(0.5)
            } else {
                0.5
            };
            let d = f64::from(v) * 2.0 - 1.0;
            portamento_scale = d * d;
            if d <= 0.0 {
                portamento_scale = -portamento_scale;
            }
        }

        let reset = match prev {
            None => true,
            Some(p) => {
                let mut gap_th = f64::from(S_A0 as f32);
                if gap_th < 0.3 {
                    gap_th = 0.3;
                }
                start_t - (p.start_t + p.d_sec) > gap_th
            }
        };

        // Portamento / risePort / fallPort branch.
        if (style.rise_port || style.fall_port) && !reset {
            if let Some(p) = prev {
                let delta = f64::from(f32::from(target) - f32::from(p.target));
                if delta > 50.0 && style.rise_port {
                    if d_sec / p.d_sec <= 1.6 {
                        let d42 = p.d_sec * 0.1;
                        let local_98 = if d42 <= 0.08 { d42 } else { 0.08 };
                        if portamento_scale > -0.1 && portamento_scale < 0.1 {
                            portamento_scale = f64::from(0.8f32) * local_98 * 2.5;
                            if portamento_scale >= 0.65 {
                                portamento_scale = 0.65;
                            }
                        }
                    } else {
                        if portamento_scale > -0.1 && portamento_scale < 0.1 {
                            portamento_scale = f64::from(0.3f32);
                        }
                        let d42 = d_sec * 0.5;
                        let mut d46 = if d42 > 0.25 { 0.25 } else { d42 };
                        if delta > 500.0 {
                            let mut d43 = (delta - 500.0) / 500.0;
                            let d49 = if d43 < 1.0 { d43 } else { 1.0 };
                            d46 = d42;
                            if 0.25 - d49 * 0.1 < d42 {
                                if d43 > 1.0 {
                                    d43 = 1.0;
                                }
                                d46 = 0.25 - d43 * 0.1;
                            }
                        }
                        if f64::from(p58_base) <= d46 {
                            release_len = d46 as f32;
                        }
                    }
                    if d_sec < 0.4 {
                        portamento_scale = (d_sec / 0.4) * portamento_scale;
                    }
                }
                if delta < -50.0 && style.fall_port && d_sec / p.d_sec > 1.8 {
                    if portamento_scale > -0.1 && portamento_scale < 0.1 {
                        portamento_scale = -f64::from(0.8f32);
                    }
                    let mut d42 = p.d_sec;
                    if d42 < 0.4 {
                        portamento_scale = portamento_scale * (d42 / 0.4);
                    }
                    if portamento_scale <= -1.0 {
                        portamento_scale = -1.0;
                    }
                    d42 *= 0.2;
                    let mut d46 = if d42 > 0.25 { 0.25 } else { d42 };
                    if delta < -500.0 {
                        let mut d43 = (delta + 500.0) / 500.0;
                        let d49 = if d43 < 1.0 { d43 } else { 1.0 };
                        d46 = d42;
                        if 0.25 - d49 * 0.1 < d42 {
                            if d43 > 1.0 {
                                d43 = 1.0;
                            }
                            d46 = 0.25 - d43 * 0.1;
                        }
                        let mut d42b = (delta - 500.0) / 500.0;
                        if d42b > 1.0 {
                            d42b = 1.0;
                        }
                        portamento_scale = (1.0 - d42b * 0.3) * portamento_scale;
                    }
                    if f64::from(release_len) <= d46 {
                        release_len = d46 as f32;
                    }
                }
            }
        }

        // Refresh the previous state before the new note (continuation).
        if !reset {
            if let Some(mut p) = prev {
                refresh_previous_pitch_state(&mut p, bend_len2, release_len);
                prev = Some(p);
            }
        }
        // Initialize the current note state.
        let mut cur = init_pitch_note_state(
            start_t,
            end_t,
            d_sec,
            target,
            bend_dep,
            reset_bend_len,
            bend_len1,
            bend_len2,
            p58_base,
            reset,
        );
        if reset {
            apply_reset_pitch_ramp(&mut out, s_blk, &mut cur, target, reset_offset);
        } else if let Some(p) = prev {
            let _ =
                apply_pitch_continuation(&mut out, &mut cur, p, portamento_scale, transition_amp);
        }
        // Common post-transition pitch writes.
        write_post_transition_pitch(&mut out, &cur, tail_fall);
        prev = Some(PitchNoteState {
            start_t: cur.start_t,
            end_t,
            d_sec: cur.d_sec,
            p40: cur.p40,
            p48: cur.p48,
            p50: cur.p50,
            p58: cur.p58,
            s60: cur.s60,
            s68: cur.s68,
            s70: cur.s70,
            s78: cur.s78,
            target: cur.target,
        });
    }
    out
}

pub(crate) fn build_native_pitch_curve_blocks(
    notes: &[(u32, u32, u8)],
    total_blocks: usize,
) -> Vec<f32> {
    // Block length in seconds, stored as a double equal to f32(256/44100).
    const B: f64 = 0.00580498855561018;
    // Voice/default parameters are f32 values held in double precision.
    const F01: f64 = 0.10000000149011612; // f32(0.1)
    const F004: f64 = 0.03999999910593033; // f32(0.04)
    const F014: f64 = 0.14000000059604645; // f32(0.14)
    const F005: f64 = 0.05000000074505806; // f32(0.05)
    const F04: f64 = 0.4000000059604645; // f32(0.4)
    const F02: f64 = 0.20000000298023224; // f32(0.2)
    const F07: f64 = 0.699999988079071; // f32(0.7)
    const R0: f64 = 0.040624998509883881; // f32(0.040625)
    let mut out = vec![f32::NAN; total_blocks.max(1)];
    #[derive(Clone, Copy)]
    struct St {
        start_t: f64,
        end_t: f64,
        d_sec: f64,
        p40: f64,
        p48: f64,
        p50: f64,
        p58: f64,
        target: f32,
    }
    fn refresh(ps: St) -> St {
        let d = ps.d_sec;
        let mut p40 = ps.p40;
        let p58 = R0.min(F07 * d);
        if p40 + p58 > d {
            p40 = d - p58;
        }
        let p48 = if ps.p48 > 0.0 {
            let rem = d - p40 - p58;
            let v = F014.min(rem.max(0.0));
            if v < F005 { 0.0 } else { v }
        } else {
            ps.p48
        };
        let p50 = (d - p40 - p58 - p48).max(0.0);
        St {
            p40,
            p48,
            p50,
            p58,
            ..ps
        }
    }
    let mut prev: Option<St> = None;
    let w_lin = |out: &mut Vec<f32>, a: i64, z: i64, va: f64, vz: f64| {
        if z < 0 {
            return;
        }
        let a = a.max(0);
        let z = z.min(out.len() as i64 - 1);
        if z < a {
            return;
        }
        if z == a {
            out[a as usize] = va as f32;
            return;
        }
        let n = (z - a) as f64;
        for i in a..=z {
            let v = va + (vz - va) * (((i - a) as f64) / n);
            out[i as usize] = v as f32;
        }
    };
    let w_const = |out: &mut Vec<f32>, a: i64, z: i64, v: f32| {
        if z < 0 {
            return;
        }
        let a = a.max(0);
        let z = z.min(out.len() as i64 - 1);
        for i in a..=z {
            out[i as usize] = v;
        }
    };
    for &(sb_b, eb_b, midi) in notes {
        let s_blk = sb_b as i64;
        let d_blk = (eb_b as i64 - sb_b as i64).max(0);
        if d_blk < 0 {
            continue;
        }
        let end_blk = s_blk + d_blk;
        let start_t = s_blk as f64 * B;
        let end_t = end_blk as f64 * B;
        let d_sec = d_blk as f64 * B;
        let target = ((f32::from(midi)) - 69.0) * 100.0;
        let reset = match prev {
            None => true,
            Some(p) => (start_t - p.end_t) > F04,
        };
        if !reset {
            if let Some(p) = prev {
                prev = Some(refresh(p));
            }
        }
        let a0 = if reset { F01 } else { F004 };
        let mut p58 = R0.min(0.7 * d_sec);
        let mut p40 = a0.min((d_sec - p58).max(0.0));
        let rem = d_sec - p40 - p58;
        let p48;
        if rem < F005 {
            let sum = p40 + p58;
            if sum > 0.0 {
                let sc = d_sec / sum;
                p40 *= sc;
                p58 *= sc;
            }
            p48 = 0.0;
        } else {
            p48 = rem.min(F014);
        }
        let p50 = (d_sec - p40 - p58 - p48).max(0.0);
        let a_s = ((end_t - p58) / B).floor() as i64;
        if reset {
            let n1_f = (start_t - F04) / B + 0.5;
            let n1 = if n1_f <= 0.0 { 0 } else { n1_f.trunc() as i64 };
            if s_blk > n1 {
                let base = f64::from(target) - 150.0;
                let den = (s_blk - n1) as f64;
                for i in n1..s_blk {
                    let val = base + (((i - n1) as f64) / den) * 150.0;
                    if i >= 0 && (i as usize) < out.len() {
                        out[i as usize] = val as f32;
                    }
                }
            }
            if s_blk >= 0 && (s_blk as usize) < out.len() {
                out[s_blk as usize] = target;
            }
            if a_s >= s_blk {
                w_const(&mut out, s_blk, a_s, target);
            }
        } else if let Some(ps) = prev {
            let t0 = ((ps.end_t - ps.p58) / B + 0.5).floor() as i64;
            let t_end = ((start_t + p40) / B + 0.5).floor() as i64;
            if ps.p50 > 0.0 {
                let f0 = ((ps.start_t + ps.p40 + ps.p48) / B + 0.5).floor() as i64;
                if t0 >= f0 {
                    w_const(&mut out, f0, t0, ps.target);
                }
            }
            let n = t_end - t0;
            if n > 0 {
                let p0 = f64::from(ps.target);
                let p1 = f64::from(target);
                let p48f = (p48 / 0.1).clamp(0.0, 1.0);
                let amp = 25.0 * p48f * (0.15 + 0.85 * ((p1 - p0).abs().min(300.0) / 300.0));
                for i in t0..t_end {
                    if i < 0 || (i as usize) >= out.len() {
                        continue;
                    }
                    let u = ((i - t0) as f64) / (n as f64);
                    let t = 2.0 * u - 1.0;
                    let sgn = if t < 0.0 { -1.0 } else { 1.0 };
                    let e = 0.5 * (1.0 + sgn * t.abs().powf(F07));
                    let c = (t * std::f64::consts::FRAC_PI_2).cos();
                    let corr = if t < 0.0 { c.abs().sqrt() } else { c * c };
                    let val = p0 + (p1 - p0) * e - amp * corr;
                    out[i as usize] = val as f32;
                }
            }
            if a_s >= t_end {
                w_const(&mut out, t_end, a_s, target);
            }
        }
        if p50 > 0.15 {
            let x = (0.5 * p50).max(p50 - 0.05);
            let a1 = ((start_t + p40 + p48 + x) / B + 0.5).floor() as i64;
            let e1 = ((start_t + p40 + p48 + x + F02) / B + 0.5).floor() as i64;
            let b1 = ((end_t + 0.5) / B).floor() as i64;
            let base = out
                .get(a1.max(0) as usize)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(target) as f64;
            let n1 = e1 - a1;
            if n1 > 0 {
                w_lin(&mut out, a1, e1, base, base - 25.0);
            } else {
                w_const(&mut out, a1, a1, (base - 25.0) as f32);
            }
            let n2 = b1 - e1;
            if n2 > 0 {
                w_lin(&mut out, e1, b1, base - 25.0, base - 75.0);
            } else {
                w_const(&mut out, e1, e1, (base - 75.0) as f32);
            }
        } else {
            let a_s2 = ((end_t - p58) / B).floor() as i64;
            let b_s = ((end_t + F02) / B).floor() as i64;
            let base = out
                .get(a_s2.max(0) as usize)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(target) as f64;
            let n = b_s - a_s2;
            if n > 0 {
                w_lin(&mut out, a_s2, b_s, base, base - 20.0);
            } else {
                w_const(&mut out, a_s2, a_s2, base as f32);
            }
        }
        prev = Some(St {
            start_t,
            end_t,
            d_sec,
            p40,
            p48,
            p50,
            p58,
            target,
        });
    }
    out
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    fn styled_curve(notes: &[(f64, f64, u8)], kinds: [u8; 12]) -> Vec<f32> {
        let st = DseStyle::from_kinds(kinds);
        let ns: Vec<(f64, f64, u8, DseStyle)> =
            notes.iter().map(|&(s, e, m)| (s, e, m, st)).collect();
        build_native_pitch_curve_styled(&ns, 520)
    }

    fn assert_points(out: &[f32], pts: &[(usize, f32)]) {
        for &(b, exp) in pts {
            let got = out[b];
            assert!(
                (got - exp).abs() < 1e-3,
                "block {b}: got {got:.5} expected {exp:.5}"
            );
        }
    }

    #[test]
    fn single_note_default_style_matches_native() {
        let out = styled_curve(
            &[(1.0, 1.5, 69)],
            [4, 8, 20, 28, 24, 10, 12, 12, 0, 50, 50, 127],
        );
        assert_points(
            &out,
            &[
                (103, -150.0),
                (120, -125.36232),
                (150, -81.88406),
                (171, -51.44928),
                (172, -50.0),
                (180, -35.88235),
                (189, -20.0),
                (200, -16.24282),
                (213, -8.8),
                (230, -3.45714),
                (250, -32.51429),
                (265, -58.98487),
                (300, -83.94286),
                (344, -112.51428),
            ],
        );
    }

    #[test]
    fn single_note_legacy_style_matches_native() {
        let out = styled_curve(&[(1.0, 1.5, 69)], [0; 12]);
        assert_points(
            &out,
            &[
                (103, -150.0),
                (120, -113.04348),
                (150, -47.82609),
                (171, -2.17391),
                (172, 0.0),
                (230, 0.0),
                (250, -5.71429),
                (265, -16.42857),
                (300, -42.16418),
                (344, -75.0),
            ],
        );
    }

    #[test]
    fn rise_port_matches_native() {
        let out = styled_curve(
            &[(1.0, 1.5, 69), (1.5, 2.0, 76)],
            [4, 8, 20, 28, 24, 10, 12, 12, 1, 50, 50, 127],
        );
        assert_points(
            &out,
            &[
                (172, -50.0),
                (230, -7.6),
                (255, 92.05305),
                (260, 280.0),
                (267, 570.24609),
                (280, 681.72272),
                (300, 691.64441),
                (340, 662.11273),
                (362, 632.14368),
                (430, 587.40686),
            ],
        );
    }

    #[test]
    fn legacy_dispatch_is_bit_exact_with_plain_wrapper() {
        let cases: Vec<Vec<(f64, f64, u8)>> = vec![
            vec![(1.0, 1.5, 69)],
            vec![(1.0, 1.5, 69), (1.5, 2.0, 69)],
            vec![(1.0, 1.5, 69), (1.6, 2.1, 72)],
            vec![(1.0, 2.7, 60), (2.7, 3.5, 70)],
            vec![(1.0, 1.7, 69), (1.3, 1.8, 72)],
        ];
        for c in cases {
            let old = build_native_pitch_curve(&c, 800);
            let st = DseStyle::legacy();
            let ns: Vec<(f64, f64, u8, DseStyle)> =
                c.iter().map(|&(s, e, m)| (s, e, m, st)).collect();
            let new = build_native_pitch_curve_styled(&ns, 800);
            for i in 0..800 {
                if old[i].is_nan() && new[i].is_nan() {
                    continue;
                }
                assert_eq!(old[i].to_bits(), new[i].to_bits(), "block {i}");
            }
        }
    }
}
