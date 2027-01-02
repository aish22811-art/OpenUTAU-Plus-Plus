//! Template and context copies for note transitions.
//!
//! `copy_template_fields(dst, src)` copies the template flag bits,
//! `e8/ec/f0`, resonance rows and envelope, leaving pitch, frequencies and
//! sample arrays untouched.

use crate::dse::context::CtxData;

#[derive(Clone, Debug, Default)]
pub struct TemplateContextState {
    pub active_template: CtxData,   // active template
    pub saved_context: CtxData,     // saved context scratch
    pub previous_template: CtxData, // previous template
}

/// Copy the template fields: flags mask, e8/ec/f0, rows and envelope.
pub fn copy_template_fields(dst: &mut CtxData, src: &CtxData) {
    dst.flags = (dst.flags & !0x00e0_0000) | (src.flags & 0x00e0_0000);
    dst.e8 = src.e8;
    dst.ec = src.ec;
    dst.f0 = src.f0;
    dst.rows_a = src.rows_a.clone();
    dst.rows_b = src.rows_b.clone();
    dst.env = src.env.clone();
}

/// Apply a template transition for one block.
/// * `note_type`: note type (-1 for the sustained note segment)
/// * `note_fsrc_nonzero`: whether the note has a valid source
/// * `note_start`: first block of the note
/// * `prev_note_type`: previous block's note type at `block == note_start`;
///   ignored otherwise.
/// * `ch_a`: optional engine channel-A slot, updated with the active template.
pub fn apply_template_transition(
    state: &mut TemplateContextState,
    ctx: &mut CtxData,
    ch_a: Option<&mut CtxData>,
    block: u32,
    note_type: i32,
    note_fsrc_nonzero: bool,
    note_start: u32,
    prev_note_type: Option<i32>,
) {
    if note_type == -1 && note_fsrc_nonzero {
        if block == note_start {
            // At note start, copy the previous template into the active template.
            if prev_note_type != Some(-1) {
                let src = state.previous_template.clone();
                copy_template_fields(&mut state.active_template, &src);
            }
            // The template-build branch is inactive in the reference path.
        }
        // Save the current context.
        let saved = ctx.clone();
        copy_template_fields(&mut state.saved_context, &saved);
        // Apply the active template to ctx.
        let tpl = state.active_template.clone();
        copy_template_fields(ctx, &tpl);
        // Apply the active template to channel A.
        if let Some(ch) = ch_a {
            copy_template_fields(ch, &tpl);
        }
        // Save the active template as the previous template.
        let saved = state.saved_context.clone();
        copy_template_fields(&mut state.previous_template, &saved);
    } else if note_fsrc_nonzero {
        // Copy ctx into the previous template for non-sustained notes.
        copy_template_fields(&mut state.previous_template, ctx);
    }
}
