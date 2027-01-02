//! Dynamics/level curves and level-to-scale conversion.

use super::*;

/// Level attack envelope for blocks `i = 0..n-1`:
/// `base - amp * pow(sin(((n - i) / n) * pi/2), 2.0)` (f64 math, f32 result).
#[allow(dead_code)]
pub fn level_attack_envelope(i: u32, n: u32, base: f32, amp: f32) -> f32 {
    if n == 0 {
        return base;
    }
    let angle = ((n - i.min(n)) as f64 / n as f64) * std::f64::consts::FRAC_PI_2;
    let s2 = angle.sin().powf(2.0);
    let v = base as f64 - s2 * amp as f64;
    let vf = v as f32;
    if vf < 0.0 {
        0.0
    } else if vf > 1.0 {
        1.0
    } else {
        vf
    }
}

/// Final articulation correction applied to blocks 0..=18.
pub fn level_pass4_value(i: u32, prev: f32) -> f32 {
    if i > 18 {
        return prev;
    }
    let angle = if i < 7 {
        (i as f64 / 7.0) * std::f64::consts::PI * 0.5
    } else {
        ((i - 7) as f64 / 12.0) * std::f64::consts::PI * 0.5 + std::f64::consts::FRAC_PI_2
    };
    let af = angle as f32;
    let s = f64::from(af).sin() as f32;
    (prev + s * (-0.3f32)).clamp(0.0, 1.0)
}

/// Converts timing parameters `p40` (attack) and `p58` (release) from seconds
/// to block counts using the f32-rounded block length.
pub fn level_attack_blocks(p40: f64, p58: f64) -> (usize, usize) {
    const B: f64 = 0.00580498855561018;
    let a = ((p40 / B) as i64).max(0) as usize;
    let r = ((p58 / B) as i64).max(0) as usize;
    (a, r)
}

/// Fills blocks `[start, end)` of the pitch and level curves with the
/// constant pitch/level pair from the neighboring state.
pub fn apply_level_transfer(
    pitch: &mut [f32],
    level: &mut [f32],
    start: usize,
    end: usize,
    src_pitch: f32,
    src_level: f32,
) {
    let e = end.min(pitch.len()).min(level.len());
    for b in start.min(e)..e {
        pitch[b] = src_pitch;
        level[b] = src_level;
    }
}

/// Condition-gated transfer: runs only when the context changed and an
/// alternate state is present; copies its constant pitch/level pair over
/// `[alt.start, alt.end)`.
#[derive(Clone, Copy)]
pub struct AltStateTransfer {
    pub start: usize,
    pub end: usize,
    pub pitch: f32,
    pub level: f32,
}

#[allow(dead_code)]
pub fn apply_state_transfer(
    pitch: &mut [f32],
    level: &mut [f32],
    context_changed: bool,
    alt: Option<AltStateTransfer>,
) {
    if !context_changed {
        return;
    }
    if let Some(a) = alt {
        apply_level_transfer(pitch, level, a.start, a.end, a.pitch, a.level);
    }
}

#[derive(Clone, Copy)]
pub struct LevelTransfer {
    pub start: usize,
    pub end: usize,
    pub pitch: f32,
    pub level: f32,
}

/// Builds the track level curve from notes, then applies the post-pass4
/// constant transfers in export order.
pub fn build_track_level_curve_with_transfers(
    notes: &[(u32, u32, u32)],
    total_blocks: usize,
    transfers: &[LevelTransfer],
) -> (Vec<f32>, Vec<f32>) {
    let mut level = build_track_level_curve(notes, total_blocks);
    let mut pitch = vec![0.0f32; total_blocks];
    for tr in transfers {
        apply_level_transfer(&mut pitch, &mut level, tr.start, tr.end, tr.pitch, tr.level);
    }
    (pitch, level)
}

/// Builds the level curve for one note after passes 1–4: attack (pass 1)
/// over `attack_blocks`, plateau 0.5 (passes 2–3), then pass 4 overwrite
/// over blocks 0..=18.
pub fn build_note_level_curve(len: usize, attack_blocks: usize) -> Vec<f32> {
    let mut v = vec![0.5f32; len];
    let n = attack_blocks.min(len);
    for i in 0..n {
        v[i] = level_attack_envelope(i as u32, n as u32, 0.5, 0.3);
    }
    for i in 0..len.min(19) {
        v[i] = level_pass4_value(i as u32, v[i]);
    }
    v
}

/// Chronologically accumulates per-note level curves: notes are applied in
/// export order and later notes overwrite overlapping blocks.
pub fn build_track_level_curve(notes: &[(u32, u32, u32)], total_blocks: usize) -> Vec<f32> {
    let mut curve = vec![0.5f32; total_blocks];
    for &(sb, eb, attack) in notes {
        if eb <= sb {
            continue;
        }
        let len = (eb - sb) as usize;
        let nv = build_note_level_curve(len, attack as usize);
        for i in 0..len {
            let b = sb as usize + i;
            if b < total_blocks {
                curve[b] = nv[i];
            }
        }
    }
    curve
}

/// Builds the note level curve (basis of passes 1–4) for a sequence of
/// notes. Constants mirror `build_native_pitch_curve`: attack starts 0.3 s
/// before the note start, ends at min(start+0.1 s, midpoint of note), and
/// pass 4 overwrites blocks `S..S+18`; later notes overwrite earlier ones
/// chronologically.
#[allow(dead_code)]
pub fn build_native_level_curve(notes: &[PlanNote], total_blocks: usize) -> Vec<f32> {
    const B: f64 = 0.00580498855561018;
    const OFF: f64 = 0.3;
    const LEAD: f64 = 0.1;
    const K: f64 = 1.0367255756846319; // 0.33*pi
    const TAIL_BLOCKS: usize = 52; // trunc(0.3 / B + 0.5)
    let mut lvl = vec![0.0f32; total_blocks + 8];
    let mut prev: Option<(f64, f64)> = None;
    for nn in notes {
        if nn.eb <= nn.sb {
            continue;
        }
        let s = nn.sb as f64 * B;
        let e = nn.eb as f64 * B;
        let reset = prev
            .map(|(_, pe)| s - pe > 0.4000000059604645)
            .unwrap_or(true);
        let attack_end_t: f64;
        if reset {
            let attack_end = (s + LEAD).min(0.5 * (s + e));
            attack_end_t = attack_end;
            let a0 = ((s - OFF) / B + 0.5).floor() as i64;
            let a1 = (attack_end / B + 0.5).floor() as i64;
            let a0 = a0.max(0) as usize;
            let a1i = a1.max(0) as usize;
            if a1i > a0 {
                let n = (a1i - a0) as f64;
                for i in a0..a1i.min(lvl.len()) {
                    let angle = ((a1i - i) as f64 / n) * std::f64::consts::FRAC_PI_2;
                    let v = 0.5 - 0.3 * angle.sin().powi(2);
                    lvl[i] = (v as f32).max(0.0);
                }
            }
        } else if let Some((ps, pe)) = prev {
            let st_t = (s - OFF).max(0.8 * ps + 0.2 * s);
            let mid_t = (s - LEAD).max(0.5 * (ps + s));
            let end_t = (s + 0.05).min(0.5 * (s + e));
            attack_end_t = end_t;
            let st_i = ((st_t / B + 0.5).floor() as i64).max(0) as usize;
            let mid_i = ((mid_t / B + 0.5).floor() as i64).max(0) as usize;
            let end_i = ((end_t / B + 0.5).floor() as i64).max(0) as usize;
            let amp = (0.3f64).min((end_t - st_t) * 0.15f64 / 0.4f64);
            let _ = pe;
            apply_level_modulation(&mut lvl, st_i, mid_i, end_i, 0.5, amp);
        } else {
            attack_end_t = (s + LEAD).min(0.5 * (s + e));
        }
        // Common post-attack decay ramp and tail pass.
        let decay = nn.style.decay_field;
        let region_end_t = (attack_end_t + 1.2).min(0.8 * e + 0.2 * s);
        let ramp_start = ((attack_end_t / B + 0.5).floor() as i64).max(0) as usize;
        let ramp_end = ((region_end_t / B + 0.5).floor() as i64).max(0) as usize;
        let dur = region_end_t - attack_end_t;
        let decay_amp = decay * (dur / 1.2).min(1.0);
        if ramp_end > ramp_start && ramp_start < lvl.len() {
            let n = (ramp_end - ramp_start) as f64;
            let sin_k = K.sin();
            let norm = sin_k * sin_k;
            let end = ramp_end.min(lvl.len());
            for i in ramp_start..end {
                let u = (i - ramp_start) as f64 / n;
                let sn = (u * K).sin();
                let v = 0.5 - decay_amp * (sn * sn) / norm;
                lvl[i] = if v < 0.0 { 0.0 } else { v as f32 };
            }
        }
        let second_end = (nn.eb as usize).saturating_add(TAIL_BLOCKS);
        if decay > 0.0 && ramp_end < second_end && ramp_end < lvl.len() {
            let sin_k = K.sin();
            let sin2 = sin_k * sin_k;
            let cos2 = 1.0 - sin2;
            let d4 = decay * 0.25;
            let offset = d4 * (sin2 / cos2) - decay_amp;
            let coef = d4 / cos2;
            let len = (second_end - ramp_end).max(1);
            let end = second_end.min(lvl.len());
            for i in ramp_end..end {
                let frac = (i - ramp_end) as f64 / len as f64;
                let ang = (frac * 0.17 + 0.33) * std::f64::consts::PI;
                let sn = ang.sin();
                let v = 0.5 - sn * sn * coef + offset;
                lvl[i] = if v < 0.0 { 0.0 } else { v as f32 };
            }
        }
        let fill_from = if decay > 0.0 { second_end } else { ramp_end };
        // Existing behaviour for legacy decay=0: keep the plateau at 0.5.
        let fill_from = fill_from.min(lvl.len());
        for v in lvl.iter_mut().skip(fill_from) {
            *v = 0.5f32;
        }
        // Pass 4 is applied to every note (reset and continuation).
        apply_dynamic_level_pass4(&mut lvl, s, e, prev, 64, nn.style.accent_field);
        prev = Some((s, e));
    }
    lvl
}

/// Applies pass 4 of the level curve for the current note.
///
/// The range is dynamic: `end_t = min(start + 0.11, note_end)`,
/// `mid_t = 0.65*start_t + 0.35*end_t`, and when `amp < 0` with a previous
/// state present, `start_t` shifts back by `min(0.05, 0.5*prev_duration)`.
/// For the scores handled here the velocity term is zero and
/// `amp = -1.0 * 0.3`. Angles and sine results are rounded to f32, and
/// `sin*amp + prev` is computed in f32 then clamped to `[0, 1]`.
#[allow(dead_code)]
pub(crate) fn apply_dynamic_level_pass4(
    level: &mut [f32],
    s: f64,
    e: f64,
    prev: Option<(f64, f64)>,
    velocity_field: u32,
    accent_field: f64,
) {
    const B: f64 = 0.00580498855561018;
    let mut x = (f64::from(velocity_field) - 64.0) * 0.015625;
    x *= if velocity_field > 64 { 0.2 } else { 0.6 };
    let mut amp_base = accent_field.clamp(-1.0, 1.0) + x;
    if amp_base >= 1.0 {
        amp_base = 1.0;
    } else if amp_base <= -1.0 {
        amp_base = -1.0;
    }
    let mut start_t = s;
    if amp_base < 0.0 {
        if let Some((ps, pe)) = prev {
            let shift = (0.5 * (pe - ps)).min(0.05);
            start_t = s - shift;
        }
    }
    let end_t = (s + 0.11).min(e);
    let mid_t = start_t * 0.65 + end_t * 0.35;
    let to_idx = |t: f64| -> i64 { (t / B + 0.5) as i64 };
    let start_idx = to_idx(start_t).max(0) as usize;
    let mid_idx = to_idx(mid_t).max(0) as usize;
    let end_idx = to_idx(end_t).max(0) as usize;
    if start_idx >= end_idx || start_idx >= level.len() {
        return;
    }
    let end_idx = end_idx.min(level.len());
    let amp_f = (amp_base * 0.3) as f32;
    for i in start_idx..end_idx {
        let angle = if i < mid_idx {
            ((i - start_idx) as f64 / (mid_idx - start_idx).max(1) as f64)
                * std::f64::consts::PI
                * 0.5
        } else {
            ((i - mid_idx) as f64 / (end_idx - mid_idx).max(1) as f64) * std::f64::consts::PI * 0.5
                + std::f64::consts::FRAC_PI_2
        };
        let af = angle as f32;
        let sn = f64::from(af).sin() as f32;
        let v = level[i] + sn * amp_f;
        level[i] = if v >= 1.0 {
            1.0
        } else if v > 0.0 {
            v
        } else {
            0.0
        };
    }
}

/// Applies a modulation pass to the level curve: linear base from the
/// current level at `start` to `target` over `[start, end)`, minus a
/// triangular `sin^2` bump (peak at `mid`) with amplitude `amp`, clamped
/// at 0. All intermediate arithmetic is f64, stored as f32.
#[allow(dead_code)]
pub fn apply_level_modulation(
    level: &mut [f32],
    start: usize,
    mid: usize,
    end: usize,
    target: f32,
    amp: f64,
) {
    if start >= end || start >= level.len() || mid < start || mid > end {
        return;
    }
    let end = end.min(level.len());
    let l0 = level[start] as f64;
    let delta = f64::from(target) - l0;
    let count = (end - start) as f64;
    for idx in start..end {
        let base = l0 + ((idx - start) as f64) * delta / count;
        let u = if idx < mid {
            ((idx - start) as f64) / ((mid - start).max(1) as f64)
        } else {
            ((end - idx) as f64) / ((end - mid).max(1) as f64)
        };
        let angle = u * std::f64::consts::FRAC_PI_2;
        let mut v = base - angle.sin().powi(2) * amp;
        if v < 0.0 {
            v = 0.0;
        }
        level[idx] = v as f32;
    }
}

/// Post-modulation ramp pass: `target - amp * sin(u*K)^2 / sin(K)^2`,
/// where `K = f32(0.33*pi)` as double, `u = (i - start)/(end - start)`,
/// clamped at 0.
#[allow(dead_code)]
pub fn apply_level_ramp(level: &mut [f32], start: usize, end: usize, target: f32, amp: f64) {
    const K: f64 = 1.0367255756846319; // 0.33*pi
    if start >= end || start >= level.len() {
        return;
    }
    let end = end.min(level.len());
    let count = (end - start) as f64;
    let norm = K.sin().powi(2);
    for i in start..end {
        let u = ((i - start) as f64) / count;
        let a = u * K;
        let s = a.sin();
        let mut v = f64::from(target) - (s * s / norm) * amp;
        if v < 0.0 {
            v = 0.0;
        }
        level[i] = v as f32;
    }
}

/// Writes `max(0, value)` to every block in `[start, end)`.
#[allow(dead_code)]
pub fn apply_level_constant_clamped(level: &mut [f32], start: usize, end: usize, value: f32) {
    if start >= level.len() {
        return;
    }
    let end = end.min(level.len());
    let v = value.max(0.0);
    for x in &mut level[start..end] {
        *x = v;
    }
}

#[allow(dead_code)]
pub(crate) fn scale_from_level(level: f32) -> f32 {
    let t = (level - 0.5f32) * 0.8f32;
    let factor = (f64::from(t) + 0.5) as f32;
    let lg = f64::from(0.5f32 * 9.0f32 + 1.0f32).log10() as f32;
    factor * lg
}

#[cfg(test)]
mod style_level_tests {
    use super::*;
    use crate::render::events::make_plan_note;
    use crate::render::style::from_vsqx_style;

    fn style_list() -> Vec<(String, String)> {
        [
            ("accent", "50"),
            ("bendDep", "8"),
            ("bendLen", "0"),
            ("decay", "50"),
            ("fallPort", "0"),
            ("opening", "127"),
            ("risePort", "0"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    fn style_with(accent: &str, decay: &str) -> Vec<(String, String)> {
        let mut v = style_list();
        for (k, val) in v.iter_mut() {
            if k == "accent" {
                *val = accent.to_string();
            }
            if k == "decay" {
                *val = decay.to_string();
            }
        }
        v
    }

    #[test]
    fn native_accent_decay_levels() {
        let cases: [(&str, &str, &[(usize, f32)]); 3] = [
            (
                "0",
                "50",
                &[
                    (173, 0.39517),
                    (179, 0.18472),
                    (188, 0.38504),
                    (189, 0.42235),
                    (190, 0.46081),
                    (200, 0.4960155),
                    (250, 0.4235152),
                ],
            ),
            (
                "100",
                "50",
                &[
                    (185, 0.7096513),
                    (189, 0.5776457),
                    (190, 0.5391244),
                    (191, 0.4998662),
                    (200, 0.4960155),
                ],
            ),
            (
                "50",
                "100",
                &[
                    (189, 0.5),
                    (190, 0.4999331),
                    (200, 0.492031),
                    (250, 0.34703),
                    (300, 0.253141),
                    (309, 0.250286),
                ],
            ),
        ];
        for (acc, dec, pts) in cases {
            let mut n = make_plan_note(172, 258, 60, 64, -900.0, vec!["Q".into()]);
            n.style = from_vsqx_style(&style_with(acc, dec), &[]).unwrap();
            let lvl = build_native_level_curve(&[n], 400);
            for &(blk, exp) in pts {
                let got = lvl[blk];
                assert!(
                    (got - exp).abs() < 2e-3,
                    "acc={acc} dec={dec} blk={blk}: got {got} exp {exp}"
                );
            }
        }
    }

    #[test]
    fn native_default_style_level_curve() {
        let mut n = make_plan_note(172, 258, 60, 64, -900.0, vec!["Q".into()]);
        n.style = from_vsqx_style(&style_list(), &[]).unwrap();
        let lvl = build_native_level_curve(&[n], 400);
        // Reference values for the default style.
        for (blk, exp) in [
            (189usize, 0.5f32),
            (200, 0.4960155),
            (220, 0.471734),
            (250, 0.4235152),
            (300, 0.3765706),
            (309, 0.375143),
        ] {
            let got = lvl[blk];
            assert!((got - exp).abs() < 2e-3, "blk {blk}: got {got} exp {exp}");
        }
    }
}
