//! Row-level smoothing across note transitions.
//!
//! Only `rows_a[i].level` (plus gain and parameter clamp) is modified. The
//! engine keeps persistent template contexts for the current, previous and
//! residual row states.

use crate::dse::context::CtxData;
use crate::dse::resonance::{ResoRow, row_gain};
use crate::dse::templates::{TemplateContextState, copy_template_fields};

#[derive(Clone, Debug, Default)]
pub struct RowSmoothState {
    pub residual_ctx: CtxData,
    pub transition_ctx: CtxData,
    pub saved_ctx: CtxData,
    pub residual_counter: i32,
    pub transition_counter: i32,
    pub transition_limit: i32,
}

#[inline]
fn clamp_row_param(p: f64) -> f64 {
    if 20.0 > p {
        20.0
    } else if p > 1500.0 {
        1500.0
    } else {
        p
    }
}

#[inline]
fn set_row_level(row: &mut ResoRow, level: f64) {
    row.level = level;
    row.param = clamp_row_param(row.param);
    row.gain = row_gain(level);
}

/// Note span in blocks for notes with type other than -1, or the cached
/// value `note_cc` for type -1.
pub fn note_span(note_type: i32, note_start: u32, note_end: u32, note_cc: u32) -> i32 {
    if note_type == -1 {
        note_cc as i32
    } else {
        note_end as i32 - note_start as i32
    }
}

/// Apply row-level smoothing for the current block using the shared engine
/// template state.
pub fn apply_row_smoothing(
    state: &mut RowSmoothState,
    tmax: &TemplateContextState,
    ctx: &mut CtxData,
    block: u32,
    note_type: i32,
    note_fsrc_nonzero: bool,
    note_start: u32,
    note_end: u32,
    prev_note_type: Option<i32>,
    prev_note_fsrc_nonzero: bool,
) {
    if !note_fsrc_nonzero {
        if note_type == -1 {
            return;
        }
        state.transition_counter = 0;
        return;
    }

    if note_type == -1 {
        if block == 0 || !prev_note_fsrc_nonzero {
            state.transition_counter = 0;
            return;
        }
        if block == note_start {
            if prev_note_type != Some(-1) {
                // First block: build the residual template from the active
                // template unless the previous note was also type -1.
                state.residual_counter = 1;
                copy_template_fields(&mut state.residual_ctx, ctx);
                let n = ctx
                    .rows_a
                    .len()
                    .min(tmax.active_template.rows_a.len())
                    .min(state.residual_ctx.rows_a.len());
                for i in 0..n {
                    let row_ctx = &ctx.rows_a[i];
                    let row_src = &tmax.previous_template.rows_a[i];
                    let row_tmp = &tmax.active_template.rows_a[i];
                    let min_lv = if row_ctx.level - row_src.level > 6.0 {
                        row_src.level + 6.0
                    } else {
                        row_ctx.level
                    };
                    let mut diff = row_tmp.level - min_lv;
                    if diff > 6.0 {
                        diff = 6.0;
                    }
                    state.residual_ctx.rows_a[i].level = diff;
                }
            } else {
                // Previous note was also type -1: compute the residual array
                // from the saved, current and previous templates, capped at 6.0.
                state.residual_counter = 1;
                let n = ctx
                    .rows_a
                    .len()
                    .min(state.saved_ctx.rows_a.len())
                    .min(tmax.previous_template.rows_a.len())
                    .min(state.residual_ctx.rows_a.len());
                for i in 0..n {
                    let row_ctx = ctx.rows_a[i].level;
                    let row_src = tmax.previous_template.rows_a[i].level;
                    let min_lv = if row_ctx - row_src > 6.0 {
                        row_src + 6.0
                    } else {
                        row_ctx
                    };
                    let mut diff = state.saved_ctx.rows_a[i].level - min_lv;
                    if diff > 6.0 {
                        diff = 6.0;
                    }
                    state.residual_ctx.rows_a[i].level = diff;
                }
            }
        }
        // Apply residual decay to rows_a levels.
        let c = f64::from(state.residual_counter);
        let mut decay = 1.0f64 - (c / 15.0f64);
        if decay < 0.0 {
            decay = 0.0;
        }
        let n = ctx
            .rows_a
            .len()
            .min(tmax.previous_template.rows_a.len())
            .min(state.residual_ctx.rows_a.len());
        for i in 0..n {
            let row_src = &tmax.previous_template.rows_a[i];
            let row_res = &state.residual_ctx.rows_a[i];
            let row_ctx = &mut ctx.rows_a[i];
            let min_lv = if row_ctx.level - row_src.level > 6.0 {
                row_src.level + 6.0
            } else {
                row_ctx.level
            };
            let new_level = row_res.level * decay + min_lv;
            set_row_level(row_ctx, new_level);
        }
        // Snapshot the context rows and advance the residual counter.
        let snapshot = ctx.clone();
        copy_template_fields(&mut state.saved_ctx, &snapshot);
        state.residual_counter = state.residual_counter.wrapping_add(1);
        return;
    }

    // Non -1 note path: f0[0] blocks 0..6 and f0[2] blocks 83..88.
    if block == 0 {
        state.transition_counter = 0;
        return;
    }
    let prev_ok = prev_note_fsrc_nonzero;
    if !prev_ok {
        state.transition_counter = 0;
        return;
    }
    if block != note_start {
        // Continue to the apply/advance path.
    } else if prev_note_type != Some(-1) {
        state.transition_counter = 0;
        // Falls through with counter 0 and returns immediately.
    } else {
        // Note transition from f0[1] to f0[2]: build the residual template.
        let snap = ctx.clone();
        copy_template_fields(&mut state.transition_ctx, &snap);
        let n = ctx
            .rows_a
            .len()
            .min(state.saved_ctx.rows_a.len())
            .min(state.transition_ctx.rows_a.len());
        for i in 0..n {
            let row_prev = &state.saved_ctx.rows_a[i];
            let row_ctx = &ctx.rows_a[i];
            let mut diff = row_prev.level - row_ctx.level;
            if diff > 6.0 {
                diff = 6.0;
            }
            state.transition_ctx.rows_a[i].level = diff;
        }
        state.transition_counter = 1;
        let span = note_span(note_type, note_start, note_end, 0);
        let half = ((span as f32) * 0.5f32) as i32; // truncate to i32
        let limit = if half > 15 { 15 } else { half };
        state.transition_limit = if limit >= 1 { limit } else { 1 };
    }

    // Apply residual if 0 < counter <= limit.
    if state.transition_counter <= 0 || state.transition_counter > state.transition_limit {
        return;
    }
    let c = f64::from(state.transition_counter);
    let lim = f64::from(state.transition_limit);
    let progress = c / lim;
    let mut factor = 1.0f64 - progress;
    if factor < 0.0 {
        factor = 0.0;
    }
    let n = ctx.rows_a.len().min(state.transition_ctx.rows_a.len());
    for i in 0..n {
        let row_res = &state.transition_ctx.rows_a[i];
        let row_ctx = &mut ctx.rows_a[i];
        let new_level = row_res.level * factor + row_ctx.level;
        set_row_level(row_ctx, new_level);
    }
    state.transition_counter = state.transition_counter.wrapping_add(1);
}
