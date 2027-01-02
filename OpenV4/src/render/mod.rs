//! MIDI/VSQ renderer: lyric/phoneme mapping, event planning,
//! block playback, and the track render loop.

//! MIDI renderer using the synthesis core (`run_synthesis_block`, DFT analysis,
//! overlap-add output pipeline) and voicebank STA/ART phoneme frames.
//!
//! Usage:
//!   render_midi [--test-clean] [--track N] [--max-blocks N] <input.mid> <out.wav>

use crate::dse::channel::{
    RawFrame, blend_channel_partial, blend_context_weighted, blend_full, load_raw_frame,
    try_load_raw_frame,
};
use crate::dse::context::{
    CtxData, NoteCtx, apply_frame_delta_correction, interpolate_context_towards_templates,
};
use crate::dse::note_scale::{Category, NoteLengthScale, SegmentTable, apply_note_length_scale};
use crate::dse::output::OutputPipeline;
use crate::dse::phase_step::{PhaseStepState, advance_phase_step};
use crate::dse::pitch_align::align_note_pitch_ex;
use crate::dse::row_smooth::{RowSmoothState, apply_row_smoothing};
use crate::dse::spectral::prepare_source_frame;
use crate::dse::synth_block::{SynthBlockEngine, SynthBlockInput};
use crate::dse::tail_block::{TailBlockInput, VoiceTailRecord, run_tail_block};
use crate::dse::templates::{TemplateContextState, apply_template_transition};
use crate::dse::timbre::{
    TimbreNote, TimbreSource, TimbreState, apply_note_timbre, load_default_timbre,
};
use crate::dse::window::{analysis_window_2048, output_window_512};
use crate::formats::ddi_vbank::{DdiBank, DdiVariant, pick_nearest};
use crate::formats::midi::MidiNote;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
const FLT_MAX_NEG: f32 = -3.4028234663852886e38f32;
const BLOCK: usize = 256;
const FFT_LEN: usize = 2048;
const BLOCK_SEC: f64 = 256.0 / 44100.0;

pub(crate) mod events;
pub(crate) mod levels;
pub(crate) mod midi_style_tables;
pub(crate) mod phonemes;
pub(crate) mod pitch;
pub(crate) mod playback;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod track;
pub(crate) mod vibrato;
use crate::render::style::DseStyle;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum SegMode {
    Sta,       // steady vowel/nasal 1:1 frames
    LeadCv,    // consonant->vowel ART: whole non-empty transition compressed
    LeadVowel, // Sil->vowel ART: first ~35% of transition
    Tail,      // vowel->Sil ART: last half of transition
}

#[derive(Clone)]
pub(crate) struct SegSpec {
    key: Vec<String>,
    mode: SegMode,
}

#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct EventSeg {
    midi: u8,
    velocity: u8,
    note_sb: u32,
    seg: SegSpec,
    target: f32,
    var_pitch: f32,
    start_blk: u32,
    end_blk: u32,
    gain: f32,
    note_eb: u32,
    vowel_split_len: u16,
    split_len: u16,
    lead_scale: f32,
    tail_scale: f32,
    special_lead: bool,
    special_tail: bool,
    args: [i32; 4],
    clip_start: u32,
    sta_off: u32,
}

#[derive(Clone)]
pub struct PlanNote {
    pub(crate) sb: u32,
    pub(crate) eb: u32,
    pub(crate) midi: u8,
    pub(crate) velocity: u8,
    pub(crate) target: f32,
    pub(crate) rows: Vec<String>,
    pub(crate) gain: f32,
    /// Synthetic reset split for missing continuation ART transitions.
    pub(crate) force_reset: bool,
    /// VSQX nStyle/pStyle parameters (legacy default when absent).
    pub(crate) style: DseStyle,
}

/// Round to nearest (ties to even) in `2v + 0.5`, then halve the result.
/// Computed in f64 to preserve extended-precision rounding.
fn round_scale_val(v: f32) -> i32 {
    let x = 2.0f64 * (v as f64) + 0.5f64;
    let f = x.floor();
    let d = x - f;
    let r = if d > 0.5 {
        (f as i64) + 1
    } else if d < 0.5 {
        f as i64
    } else {
        let fi = f as i64;
        if fi & 1 == 0 { fi } else { fi + 1 }
    };
    (r >> 1) as i32
}

#[doc(hidden)]
#[allow(unused_imports)]
pub mod testing {
    pub use super::events::make_plan_note;
    pub use super::levels::{
        AltStateTransfer, LevelTransfer, apply_level_constant_clamped, apply_level_modulation,
        apply_level_ramp, apply_level_transfer, apply_state_transfer, build_native_level_curve,
        build_note_level_curve, build_track_level_curve, build_track_level_curve_with_transfers,
        level_attack_blocks, level_attack_envelope, level_pass4_value,
    };
    pub use super::state::{
        allocate_interior_lengths_out, allocate_reset_pre_lengths, normalized_power_blend,
        sum_stretchable_current, sum_stretchable_raw, sum_stretchable_tot,
    };
    pub use super::track::voice_gate_open;
}
