//! Active synthesis context (`ctx`) state and the template blending logic.
//!
//! The structures here model the fields used by the synthesis context update
//! functions:
//!
//! * context flags
//! * pitch in cents (`f32`)
//! * harmonic frequency array (count and values)
//! * two RESO-row arrays
//! * scalar `e8/ec/f0` (`f32`)
//! * a type-3 ENV curve.
//!
//! `interpolate_context_towards_templates` implements the template blending
//! weights and the early-return paths used during synthesis.

use crate::dse::resonance::{ResoRow, parse_second_env, parse_tail_row_table, row_gain};
use crate::formats::frm2::Frm2Frame;

const FLT_MAX_NEG: f32 = -3.4028234663852886e38f32;

/// A runtime ENV curve (type 3, mode 1).  Points are stored as
/// `(f64 coord, f32 value)` pairs.  `uniform` selects the uniform-grid
/// evaluator path.
#[derive(Clone, Debug, Default)]
pub struct Type3Env {
    pub type_byte: u8,
    pub mode1: u8, // value conversion mode
    pub mode2: u8, // interpolation mode: 1 = linear
    pub bound_lo: f32,
    pub default_value: f32,
    pub bound_hi: f32,
    pub bound_flag: u32,
    pub uniform: bool,
    pub points: Vec<(f64, f32)>,
}

impl Type3Env {
    /// Build a local type-3 ENV with explicit points `(0, 0.0)` and
    /// `(1, 0.0)`.
    pub fn new_local() -> Self {
        Self {
            type_byte: 3,
            mode1: 1,
            mode2: 1,
            bound_lo: 0.0,
            default_value: 0.0,
            bound_hi: 1.0,
            bound_flag: 0,
            uniform: false,
            points: vec![(0.0, 0.0), (1.0, 0.0)],
        }
    }

    /// Insert a point into a type-3 curve in mode 1.  The value is clamped
    /// to `[bound_lo, bound_hi]` and stored as `f32`.
    pub fn set_point(&mut self, x: f64, y: f32) {
        let y = if y < self.bound_lo {
            self.bound_lo
        } else if y > self.bound_hi {
            self.bound_hi
        } else {
            y
        };
        if x < 1e-8f64 {
            if !self.points.is_empty() {
                self.points[0].1 = y;
            }
            return;
        }
        if x >= 0.99999999f64 {
            if let Some(last) = self.points.last_mut() {
                last.1 = y;
            }
            return;
        }
        // Keep the final endpoint at x = 1.0 and insert before it.  This is
        // the fast path for sorted points (as in the context rows and row B
        // sequence).
        if self.points.len() >= 2 {
            let last_idx = self.points.len() - 1;
            if x > self.points[last_idx - 1].0 + 1e-8f64 {
                self.points.insert(last_idx, (x, y));
                return;
            }
        }
        // General sorted insertion/update for unsorted inputs.
        let mut pos = 0usize;
        while pos < self.points.len() && self.points[pos].0 <= x {
            if (self.points[pos].0 - x).abs() <= 1e-12 {
                self.points[pos].1 = y;
                return;
            }
            pos += 1;
        }
        self.points.insert(pos, (x, y));
    }

    /// Evaluate a type-3 curve in mode 1 and return the result as `f32`.
    pub fn eval(&self, x: f64) -> f32 {
        let n = self.points.len();
        if n == 0 {
            return 0.0;
        }
        if self.mode2 != 1 {
            // Non-linear interpolation modes are not used here.
            return 0.0;
        }
        // Both the uniform and explicit paths clamp outside (0, 1) to the
        // first or last point value.
        if !(x > 0.0) {
            return self.points[0].1;
        }
        if x >= 1.0 {
            return self.points[n - 1].1;
        }
        if self.uniform && n >= 2 {
            let step = self.points[1].0;
            let pos = x / step;
            let idx = pos.trunc() as usize;
            if idx >= n - 1 {
                return self.points[n - 1].1;
            }
            if x == self.points[idx].0 {
                return self.points[idx].1;
            }
            let frac = pos - idx as f64;
            let y0 = self.points[idx].1;
            let y1 = self.points[idx + 1].1;
            let dy = y1 - y0;
            let v = f64::from(y0) + f64::from(dy) * frac;
            return v as f32;
        }
        // Explicit sorted points: find first point with coord > x and
        // linearly interpolate from its predecessor.
        if n == 1 {
            return self.points[0].1;
        }
        let mut upper = None;
        for i in 1..n {
            if self.points[i].0 > x {
                upper = Some(i);
                break;
            }
        }
        let Some(i) = upper else {
            return self.points[n - 1].1;
        };
        let (x0, y0) = self.points[i - 1];
        let (x1, y1) = self.points[i];
        let dy = y1 - y0; // single-precision subtraction
        let frac = (x - x0) / (x1 - x0); // double-precision fraction
        let v = f64::from(y0) + f64::from(dy) * frac;
        v as f32
    }
}

#[derive(Clone, Debug, Default)]
pub struct CtxData {
    pub flags: u32,
    pub pitch: f32, // pitch in cents
    pub e8: f32,
    pub ec: f32,
    pub f0: f32,
    pub freqs: Vec<f32>,
    pub levels: Vec<f32>,
    pub phases: Vec<f32>,
    pub rows_a: Vec<ResoRow>,
    pub rows_b: Vec<ResoRow>,
    pub env: Type3Env,
}

/// The note fields read by the context interpolation step, plus its two
/// template contexts.
#[derive(Clone, Debug, Default)]
pub struct NoteCtx {
    pub template_a: CtxData, // first template context
    pub template_b: CtxData, // second template context
    pub state_word: u32,     // combined note state word
    pub note_id: u32,        // note identifier searched in the active list
    pub time_scale: u32,     // timing scale
}

impl NoteCtx {
    #[inline]
    pub fn state_low_byte(&self) -> u8 {
        (self.state_word & 0xff) as u8
    }
    #[inline]
    pub fn state_high_byte(&self) -> u8 {
        ((self.state_word >> 8) & 0xff) as u8
    }
}

#[inline]
fn pitch_to_freq(pitch_cents: f32) -> f32 {
    if pitch_cents == FLT_MAX_NEG || pitch_cents.is_nan() {
        0.0
    } else {
        (2.0f64.powf(f64::from(pitch_cents) / 1200.0f64) * 440.0f64) as f32
    }
}

/// Convert a pitch field according to a context's high flag bit (bit 31).
#[inline]
fn context_scale(ctx: &CtxData) -> f32 {
    if (ctx.flags & 0x8000_0000) != 0 {
        if ctx.pitch == FLT_MAX_NEG || ctx.pitch.is_nan() {
            0.0
        } else {
            pitch_to_freq(ctx.pitch)
        }
    } else {
        ctx.pitch
    }
}

#[inline]
fn clamp_param(v: f64) -> f64 {
    if 20.0f64 > v {
        20.0
    } else if v > 1500.0f64 {
        1500.0
    } else {
        v
    }
}

/// Positive-weight branch / negative-weight branch row interpolation.
/// `toward_other`: positive branch uses `dst + w*(src - dst)`; negative branch
/// uses `dst + w*(dst - src)`.
fn update_row(dst: &mut ResoRow, src: &ResoRow, w: f32, w_neg_branch: bool) {
    let wd = f64::from(w);
    let center = if w_neg_branch {
        dst.center + wd * (dst.center - src.center)
    } else {
        dst.center + wd * (src.center - dst.center)
    };
    let center_f32 = center as f32;
    dst.center = f64::from(center_f32);

    let level = if w_neg_branch {
        dst.level + wd * (dst.level - src.level)
    } else {
        dst.level + wd * (src.level - dst.level)
    };
    dst.level = level;

    let param = if w_neg_branch {
        dst.param + wd * (dst.param - src.param)
    } else {
        dst.param + wd * (src.param - dst.param)
    };
    dst.param = clamp_param(param);
    dst.gain = row_gain(level);
}

/// Build the local frequency-warp ENV used before blending the destination
/// ENV toward a template ENV.
fn build_warp_env(
    src: &CtxData,
    dst_rows_b_center: f64,
    dst_rows_a: &[ResoRow],
    min_rows: usize,
    max_f: f32,
) -> Type3Env {
    let mut env = Type3Env::new_local();
    env.set_point(1.0, 1.0);
    let dmax = f64::from(max_f);
    if let Some(sb) = src.rows_b.first() {
        let x = dst_rows_b_center / dmax;
        let y = (sb.center / dmax) as f32;
        env.set_point(x, y);
    }
    for i in 0..min_rows {
        if i >= src.rows_a.len() || i >= dst_rows_a.len() {
            break;
        }
        let x = dst_rows_a[i].center / dmax;
        let y = (src.rows_a[i].center / dmax) as f32;
        env.set_point(x, y);
    }
    env
}

/// Result of one context interpolation call: the success/update boolean plus
/// whether the destination context was modified.
pub struct ApplyResult {
    pub al: bool,
    pub modified: bool,
}

/// Compute the template interpolation weight for a note.
///
/// * `note` is the note whose templates are blended
/// * `k` is the current block counter
/// * `start_block` is the note's starting block
/// * `max_f` is the frequency limit (22050 Hz)
/// * the timing selector switches the note-start branch
/// * `in_active_list` is whether `note.note_id` occurs in the active note-id list; it
///   controls the weight doubling/zeroing branches.
fn template_weight(
    note: &NoteCtx,
    k: u32,
    start_block: u32,
    timing_selector: u32,
    in_active_list: bool,
) -> Option<(f32, bool, bool)> {
    let template_a = &note.template_a;
    let template_b = &note.template_b;
    if (template_a.flags & 0x200) == 0 || (template_b.flags & 0x200) == 0 {
        return None;
    }
    if !(template_a.pitch > FLT_MAX_NEG) || !(template_b.pitch > FLT_MAX_NEG) {
        return None;
    }
    let state_low_byte = note.state_low_byte();
    let state_high_byte = note.state_high_byte();
    let mut window_radius: i32 = 8;
    let mut pre_start_branch = false;
    let mut in_note_branch = false;
    // Branch setup and weight window.
    if timing_selector == 0 && state_low_byte != 0 && state_high_byte == 0 {
        if k < start_block {
            let de8 = template_a.e8 - template_b.e8;
            window_radius = if 15.0f64 > f64::from(de8) { 20 } else { 15 };
            pre_start_branch = true;
        } else {
            window_radius = (2u32.wrapping_mul(note.time_scale)) as i32;
            in_note_branch = true;
        }
    }
    // Triangular window: distance from start, normalized, scaled ±0.5.
    let diff = (k as i64 - start_block as i64).unsigned_abs() as i32;
    if diff > window_radius {
        return None;
    }
    let ratio = (diff as f32) / (window_radius as f32);
    let mut wd = f64::from(1.0f32 - ratio);
    wd *= if k < start_block { 0.5f64 } else { -0.5f64 };
    let mut w = wd as f32;

    // Adjust the weight based on the note-id state and active-list match.
    let saved_low_byte = state_low_byte;
    if state_low_byte == 0 && state_high_byte != 0 && in_active_list {
        if w > 0.0 {
            w = 0.0;
        } else {
            w *= 2.0f32;
        }
    }
    if state_low_byte != 0 && state_high_byte == 0 && in_active_list {
        if timing_selector != 0 {
            if w > 0.0 {
                w *= 2.0f32;
            } else {
                w = 0.0;
            }
        } else {
            w *= 2.0f32;
        }
    }
    if saved_low_byte == 0 && state_high_byte == 0 && in_active_list {
        if w > 0.0 {
            w = 0.0;
        } else {
            w *= 2.0f32;
        }
    }
    Some((w, pre_start_branch, in_note_branch))
}

fn apply_template_pitch_prephase(
    ctx: &mut CtxData,
    template_a: &CtxData,
    template_b: &CtxData,
    w: f32,
    in_note_branch: bool,
) {
    // Before the note-start transition, rescale the harmonic frequencies to
    // track the pitch change.
    if !in_note_branch && (ctx.flags & 0x8000_0000) != 0 {
        let old_pitch = ctx.pitch;
        let old_freq = pitch_to_freq(old_pitch);
        let d = template_b.pitch - template_a.pitch;
        let new_pitch = ctx.pitch + w * d;
        ctx.pitch = new_pitch;
        let new_freq = pitch_to_freq(new_pitch);
        let ordered_neq = !new_freq.is_nan() && !old_freq.is_nan() && new_freq != old_freq;
        if ordered_neq {
            let r = new_freq / old_freq;
            for f in ctx.freqs.iter_mut() {
                if *f > 0.0 {
                    *f = r * *f;
                }
            }
        }
    }
}

fn apply_template_frequency_update(
    ctx: &mut CtxData,
    template_a: &CtxData,
    template_b: &CtxData,
    w: f32,
) {
    // Update the harmonic frequency array from both templates and their
    // normalized pitch scales.
    let min_ph = template_b
        .freqs
        .len()
        .min(template_a.freqs.len())
        .min(ctx.freqs.len());
    let scale_a = context_scale(template_a);
    let scale_b = context_scale(template_b);
    let sd = context_scale(ctx);
    for i in 0..min_ph {
        let freq_ctx = ctx.freqs[i];
        if !(freq_ctx > 0.0) {
            continue;
        }
        let freq_b = template_b.freqs[i];
        if !(freq_b > 0.0) {
            continue;
        }
        let freq_a = template_a.freqs[i];
        if !(freq_a > 0.0) {
            continue;
        }
        let a = freq_b / scale_b;
        let b = freq_a / scale_a;
        let c = freq_ctx / sd;
        ctx.freqs[i] = ((a - b) * w + c) * sd;
    }
}

fn blend_context_toward_template(
    ctx: &mut CtxData,
    template_a: &CtxData,
    template_b: &CtxData,
    w: f32,
    pre_start_branch: bool,
    min_rows: usize,
    max_f: f32,
) {
    // Positive weight: interpolate the context toward the second template.
    let ctx_e8 = ctx.e8;
    let new_e8 = if pre_start_branch && template_b.e8 > template_a.e8 {
        ctx_e8
    } else {
        ctx_e8 + w * (template_b.e8 - ctx_e8)
    };
    let ctx_f0 = ctx.f0;
    let ratio_f = template_b.f0 / ctx_f0;
    let new_f0 = ctx_f0 * (1.0f32 + w * (ratio_f - 1.0f32));
    let ctx_ec = ctx.ec;
    let new_ec = ctx_ec + w * (template_b.ec - ctx_ec);
    if let (Some(db), Some(sb)) = (ctx.rows_b.first_mut(), template_b.rows_b.first()) {
        update_row(db, sb, w, false);
    }
    for i in 0..min_rows {
        update_row(&mut ctx.rows_a[i], &template_b.rows_a[i], w, false);
    }
    let dst_b_center = ctx.rows_b.first().map(|r| r.center).unwrap_or(0.0);
    let warp = build_warp_env(template_b, dst_b_center, &ctx.rows_a, min_rows, max_f);
    let n = ctx.env.points.len();
    for i in 0..n {
        let coord = ctx.env.points[i].0;
        let x = f64::from(coord as f32);
        let mapped = warp.eval(x);
        let y_tc = template_b.env.eval(f64::from(mapped));
        let old = ctx.env.points[i].1;
        ctx.env.points[i].1 = old + w * (y_tc - old);
    }
    ctx.e8 = new_e8;
    ctx.f0 = new_f0;
    ctx.ec = new_ec;
}

fn blend_context_away_from_template(
    ctx: &mut CtxData,
    template_a: &CtxData,
    w: f32,
    min_rows: usize,
    max_f: f32,
) {
    // Negative weight: interpolate away from the first template using
    // `dst + w*(dst - src)`.
    let ctx_e8 = ctx.e8;
    let new_e8 = ctx_e8 + w * (ctx_e8 - template_a.e8);
    let ctx_f0 = ctx.f0;
    let ratio_f = template_a.f0 / ctx_f0;
    let new_f0 = ctx_f0 * (1.0f32 - w * (ratio_f - 1.0f32));
    let ctx_ec = ctx.ec;
    let new_ec = ctx_ec + w * (ctx_ec - template_a.ec);
    if let (Some(db), Some(sb)) = (ctx.rows_b.first_mut(), template_a.rows_b.first()) {
        update_row(db, sb, w, true);
    }
    for i in 0..min_rows {
        update_row(&mut ctx.rows_a[i], &template_a.rows_a[i], w, true);
    }
    let dst_b_center = ctx.rows_b.first().map(|r| r.center).unwrap_or(0.0);
    let warp = build_warp_env(template_a, dst_b_center, &ctx.rows_a, min_rows, max_f);
    let n = ctx.env.points.len();
    for i in 0..n {
        let coord = ctx.env.points[i].0;
        let x = f64::from(coord as f32);
        let mapped = warp.eval(x);
        let y_t = template_a.env.eval(f64::from(mapped));
        let old = ctx.env.points[i].1;
        ctx.env.points[i].1 = old + w * (old - y_t);
    }
    ctx.e8 = new_e8;
    ctx.f0 = new_f0;
    ctx.ec = new_ec;
}

/// Interpolate the active context toward the note's templates.
///
/// * `ctx` is the destination context
/// * `note` holds the source note and its two templates
/// * `k` is the current block counter
/// * `start_block` is the note's starting block
/// * `max_f` is the frequency limit (22050 Hz)
/// * the timing selector switches the note-start branch
/// * `in_active_list` is whether `note.note_id` occurs in the active note-id list; it
///   controls the weight doubling/zeroing branches.
pub fn interpolate_context_towards_templates(
    ctx: &mut CtxData,
    note: &NoteCtx,
    k: u32,
    start_block: u32,
    max_f: f32,
    timing_selector: u32,
    in_active_list: bool,
) -> ApplyResult {
    let template_a = &note.template_a;
    let template_b = &note.template_b;
    let Some((w, pre_start_branch, in_note_branch)) =
        template_weight(note, k, start_block, timing_selector, in_active_list)
    else {
        return ApplyResult {
            al: false,
            modified: false,
        };
    };
    let state_low_byte = note.state_low_byte();
    let state_high_byte = note.state_high_byte();
    let both_bytes_set = state_low_byte != 0 && state_high_byte != 0;
    let high_byte_only = state_low_byte == 0 && state_high_byte != 0;

    apply_template_pitch_prephase(ctx, template_a, template_b, w, in_note_branch);

    // Templates and destination must have the active flag and at least one
    // row in the first RESO table.
    if (template_b.flags & 0x200) == 0
        || (template_a.flags & 0x200) == 0
        || template_b.rows_a.is_empty()
        || template_a.rows_a.is_empty()
        || ctx.rows_a.is_empty()
    {
        return ApplyResult {
            al: true,
            modified: false,
        };
    }

    let mut modified = false;
    if !in_note_branch {
        apply_template_frequency_update(ctx, template_a, template_b, w);
        modified = true;
    }

    // Early return when either note-state flag selects the partial update.
    if both_bytes_set || high_byte_only {
        return ApplyResult { al: true, modified };
    }
    if in_note_branch {
        // The active branch adjusts `ctx.e8` only, clamped so it never
        // increases.
        let base = if template_b.e8 <= template_a.e8 {
            template_b.e8
        } else {
            template_a.e8
        };
        let new_e8 = ctx.e8 + w * (ctx.e8 - base);
        if new_e8 < ctx.e8 {
            ctx.e8 = new_e8;
            modified = true;
        }
        return ApplyResult { al: true, modified };
    }

    let min_rows = template_b
        .rows_a
        .len()
        .min(template_a.rows_a.len())
        .min(ctx.rows_a.len());
    // Zero weight returns without changes; negative weight interpolates away
    // from the first template.
    if w > 0.0 {
        blend_context_toward_template(
            ctx,
            template_a,
            template_b,
            w,
            pre_start_branch,
            min_rows,
            max_f,
        );
        return ApplyResult {
            al: true,
            modified: true,
        };
    }
    if w == 0.0 {
        return ApplyResult { al: true, modified };
    }
    blend_context_away_from_template(ctx, template_a, w, min_rows, max_f);
    ApplyResult {
        al: true,
        modified: true,
    }
}

/// Clamp a single-precision difference to `[-lim, +lim]`.
#[inline]
fn clamp_abs(v: f32, lim: f32) -> f32 {
    if v > lim {
        lim
    } else if v < -lim {
        -lim
    } else {
        v
    }
}

/// Scalar delta: `(a - b)` as f32, clamped, multiplied by 1.2.
#[inline]
fn delta_12(a: f64, b: f64, lim: f32) -> f32 {
    let d = (a - b) as f32;
    clamp_abs(d, lim) * 1.2000000476837158f32
}

/// Build the raw frame-context `E1` from a parsed frame.  Layout:
/// * `rowsA` = 22x3 table from the frame tail (`ResoRow::from_raw`),
/// * after the table: `f32 e8, ec, f0`, `u32 nB`, then `nB`x3 f64 rowB,
/// * ENV: 736 points, coord from the second ENV chunk's coords, value =
///   chunk value shifted by one (value[i] = y[i+1], last = 0),
/// * pitch = `f32(1200 * log2(freqs[0]/440))` (raw frame slot-0 frequency),
/// * frequency array: for slots whose raw frequency is positive,
///   `(i+1) * f32(440*2^(pitch/1200))`.
/// * flags = the default context flag bits, nPh = slot_count.
pub fn context_from_frm2_frame(frame: &Frm2Frame) -> Option<CtxData> {
    let tail = frame.tail;
    let rows_raw = parse_tail_row_table(tail)?;
    let rows_a: Vec<ResoRow> = rows_raw
        .iter()
        .map(|r| ResoRow::from_raw(r[0], r[1], r[2]))
        .collect();

    // Locate the 40-byte gap after the 22-row table.
    if tail.len() < 12 {
        return None;
    }
    let total1 = u32::from_le_bytes(tail[8..12].try_into().ok()?) as usize;
    let end = 4usize.checked_add(total1)?;
    if end + 4 > tail.len() {
        return None;
    }
    let row_count = u32::from_le_bytes(tail[end..end + 4].try_into().ok()?) as usize;
    let gap = end + 4 + row_count * 24;
    if row_count != 22 || gap + 40 > tail.len() {
        return None;
    }
    let rd_f32 = |o: usize| f32::from_le_bytes(tail[o..o + 4].try_into().unwrap());
    let rd_f64 = |o: usize| f64::from_le_bytes(tail[o..o + 8].try_into().unwrap());
    let e8 = rd_f32(gap);
    let ec = rd_f32(gap + 4);
    let f0 = rd_f32(gap + 8);
    let nb = u32::from_le_bytes(tail[gap + 12..gap + 16].try_into().unwrap()) as usize;
    if nb > 64 {
        return None;
    }
    let mut rows_b = Vec::with_capacity(nb);
    for i in 0..nb {
        let o = gap + 16 + 24 * i;
        if o + 24 > tail.len() {
            return None;
        }
        rows_b.push(ResoRow::from_raw(rd_f64(o), rd_f64(o + 8), rd_f64(o + 16)));
    }

    let env2 = parse_second_env(tail)?;
    let mut env = Type3Env {
        type_byte: 3,
        mode1: 1,
        mode2: 1,
        bound_lo: -100.0,
        default_value: env2.default_value,
        bound_hi: 10.0,
        bound_flag: 0,
        uniform: true,
        points: Vec::with_capacity(env2.y.len()),
    };
    for i in 0..env2.y.len() {
        let coord = *env2.x.get(i).unwrap_or(&0.0);
        let val = *env2.y.get(i).unwrap_or(&0.0);
        env.points.push((coord, val));
    }

    // The E1 pitch uses the tail's leading f32 frequency, which can differ
    // slightly from the harmonic table's `freqs[0]` (notably in some V3
    // banks).
    let freq0 = if frame.tail.len() >= 4 {
        f32::from_le_bytes(frame.tail[0..4].try_into().unwrap())
    } else {
        0.0
    };
    let freq0 = if freq0 > 0.0 {
        freq0
    } else {
        *frame.freqs.first().unwrap_or(&0.0)
    };
    let pitch = if freq0 > 0.0 {
        (1200.0f64 * (f64::from(freq0) / 440.0f64).log2()) as f32
    } else {
        FLT_MAX_NEG
    };
    let p0 = (2.0f64.powf(f64::from(pitch) / 1200.0f64) * 440.0f64) as f32;
    let nph = frame.freqs.len();
    let mut freqs = vec![0.0f32; nph];
    for i in 0..nph {
        if frame.freqs[i] > 0.0 {
            freqs[i] = ((i as f32) + 1.0f32) * p0;
        }
    }

    Some(CtxData {
        flags: 0x80e0_0237,
        pitch,
        e8,
        ec,
        f0,
        freqs,
        levels: Vec::new(),
        phases: Vec::new(),
        rows_a,
        rows_b,
        env,
    })
}

fn copy_frame_context(src: &CtxData, dst: &mut CtxData) {
    dst.e8 = src.e8;
    dst.ec = src.ec;
    dst.f0 = src.f0;
    dst.rows_a = src.rows_a.clone();
    dst.rows_b = src.rows_b.clone();
    dst.env = src.env.clone();
}

fn apply_reso_row_delta(dst: &mut ResoRow, src: &ResoRow, prev: &ResoRow, lim: f32) {
    let c = dst.center + f64::from(delta_12(src.center, prev.center, lim));
    let l = dst.level + f64::from(delta_12(src.level, prev.level, lim));
    let p = dst.param + f64::from(delta_12(src.param, prev.param, lim));
    *dst = ResoRow::from_raw(c, l, p);
}

/// Blend a small finite-difference correction from the current raw frame
/// context `E1` minus the previous one `E2` into `ctx`, then copy `E1 -> E2`
/// (only the fields read here are needed by the caller).
///
/// Returns `true` if the main correction branch ran.
pub fn apply_frame_delta_correction(
    ctx: &mut CtxData,
    e1: &CtxData,
    e2: &mut CtxData,
    block: u32,
    note_start: u32,
    note_ok: bool,
    slot_active: bool,
) -> bool {
    // Early returns.
    if !note_ok || !slot_active || (ctx.flags & 0x00e0_0000) == 0 || e2.rows_a.is_empty() {
        return false;
    }

    if block == note_start {
        // Note-start branch: clamp `ctx.f0` to the upper bound.  In the
        // normal path the value is already below the bound, so the check is
        // equivalent.
        let bound = f32::from_bits(0xb80c_0181);
        if ctx.f0 > bound {
            ctx.f0 = bound;
        }
        copy_frame_context(e1, e2);
        return false;
    }

    // Main correction branch.
    const LIM: f32 = 3.0;
    const F0_LIM: f32 = 0.002;
    let de8 = delta_12(f64::from(e1.e8), f64::from(e2.e8), LIM);
    let dec = delta_12(f64::from(e1.ec), f64::from(e2.ec), LIM);
    let df0 = delta_12(f64::from(e1.f0), f64::from(e2.f0), F0_LIM);
    ctx.e8 += de8;
    ctx.ec += dec;
    ctx.f0 += df0;
    let f0_bound = f32::from_bits(0xb80c_0181);
    if ctx.f0 > f0_bound {
        ctx.f0 = f0_bound;
    }

    // Row B[0].
    if let (Some(dst), Some(sb), Some(eb)) =
        (ctx.rows_b.first_mut(), e1.rows_b.first(), e2.rows_b.first())
    {
        apply_reso_row_delta(dst, sb, eb, LIM);
    }

    // Rows A: the loop runs floor(min(count_e1, count_e2, count_ctx) / 3)
    // times.
    let count = e1.rows_a.len().min(e2.rows_a.len()).min(ctx.rows_a.len()) / 3;
    for i in 0..count {
        apply_reso_row_delta(&mut ctx.rows_a[i], &e1.rows_a[i], &e2.rows_a[i], LIM);
    }

    // Same count: first `count` ENV values.
    let env_n = count
        .min(e1.env.points.len())
        .min(e2.env.points.len())
        .min(ctx.env.points.len());
    for i in 0..env_n {
        let diff = e1.env.points[i].1 - e2.env.points[i].1;
        let d = clamp_abs(diff, LIM) * 1.2000000476837158f32;
        ctx.env.points[i].1 += d;
    }

    copy_frame_context(e1, e2);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_env_warp_matches_linear_interp() {
        let mut e = Type3Env::new_local();
        e.set_point(1.0, 1.0);
        e.set_point(0.25, 0.5);
        assert_eq!(e.points.len(), 3);
        assert!((e.eval(0.0) - 0.0).abs() < 1e-7);
        assert!((e.eval(0.125) - 0.25).abs() < 1e-6);
        assert!((e.eval(0.25) - 0.5).abs() < 1e-7);
        assert!((e.eval(1.0) - 1.0).abs() < 1e-7);
        assert!((e.eval(2.0) - 1.0).abs() < 1e-7);
    }

    #[test]
    fn uniform_env_eval_matches_native_formula() {
        let mut e = Type3Env {
            type_byte: 3,
            mode1: 1,
            mode2: 1,
            uniform: true,
            ..Default::default()
        };
        for i in 0..736 {
            e.points.push((i as f64 / 735.0, (i as f32) * 0.5));
        }
        let got = e.eval(0.5);
        let pos = 0.5f64 / (1.0f64 / 735.0f64);
        let idx = pos.trunc() as usize;
        let frac = pos - idx as f64;
        let dy = e.points[idx + 1].1 - e.points[idx].1;
        let expect = (f64::from(e.points[idx].1) + f64::from(dy) * frac) as f32;
        assert_eq!(got, expect);
    }

    #[test]
    fn clamp_delta_uses_f32_1_2() {
        // 3.0f * 1.2f rounds to 3.6000001430511475f32 (not the literal 3.6f).
        let d = delta_12(3.304105, 0.0, 3.0);
        assert_eq!(d.to_bits(), 0x4066_6667);
    }
}
