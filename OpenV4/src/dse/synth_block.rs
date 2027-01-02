//! Per-block synthesis path used while a note is active.
//!
//! A block is assembled in order:
//! 1. `ctx.level` for all active harmonics plus residual smoothing
//!    (`LevelRuntime`);
//! 2. `ctx.phase` from the current spectrum, using the phase step from the
//!    phase-step state and the vibrato/noise amplitude from note scaling;
//! 3. the 500-row synthesis table from `ctx` and channel A;
//! 4. the output harmonic loop into `ctx.re/im`;
//! 5. the phase advance, leaving the post-step `ctx.phase`.
//!
//! An alternative phase-dependent path is not used by the reference take (its
//! diagnostic WAV has a fixed 256-sample period due to zero destination
//! phases).

use crate::dse::context::{CtxData, Type3Env};
use crate::dse::levels::{F0WeightState, LevelContext, LevelRuntime};
use crate::dse::resonance::EnvCurve;
use crate::dse::spectral::{
    OutputParams, PhaseGenerator, SynthTable, TableRow, advance_phases, compute_output_frame,
};

/// Channel-A input used for per-block synthesis.
#[derive(Clone, Copy, Debug)]
pub struct SynthBlockInput<'a> {
    pub flags: u32,
    pub pitch: f32,
    pub freqs: &'a [f32],
    pub levels: &'a [f32],
    pub phases: &'a [f32],
    pub re: &'a [f32],
    pub im: &'a [f32],
    /// Harmonic count; `re/im` are prepared bins (2049).
    pub harmonic_count: usize,
}

/// Persistent per-slot state used across synthesis blocks.
#[derive(Debug)]
pub struct SynthBlockEngine {
    pub phase_gen: PhaseGenerator,
    pub table: SynthTable,
    pub levels: LevelRuntime,
    pub n_engine: u32,
    pub max_freq: f32,
    pub stride: i32,
    pub k_gain: f32,
    pub output_count: usize,
    /// Tilt parameter applied per harmonic.
    pub tilt_a: f32,
    /// Boost inputs for the next block: `(pitch_a, diff_pitch, gate)`.
    pub boost_in: Option<(f32, f32, bool, f32, f32)>,
    /// F0 weight smoothing state.
    pub f0_weight: F0WeightState,
}

impl SynthBlockEngine {
    pub fn new(k_gain: f32, stride: i32, output_count: usize) -> Self {
        Self {
            phase_gen: PhaseGenerator::new(),
            table: SynthTable::new(),
            levels: LevelRuntime::default(),
            n_engine: 2049,
            max_freq: 22050.0,
            stride,
            k_gain,
            output_count,
            tilt_a: 0.0,
            boost_in: None,
            f0_weight: F0WeightState::default(),
        }
    }
}

fn env_curve_from_type3(env: &Type3Env) -> EnvCurve {
    EnvCurve {
        kind: 0x0096_0002,
        y: env.points.iter().map(|p| p.1).collect(),
        x: env.points.iter().map(|p| p.0).collect(),
        bound_lo: env.bound_lo,
        bound_hi: env.bound_hi,
        default_value: env.default_value,
    }
}

/// Resulting output frame of one synthesis pass plus the synthesis table in
/// `engine.table`.
#[derive(Debug, Clone)]
pub struct SynthBlockFrame {
    pub re: Vec<f32>,
    pub im: Vec<f32>,
    pub nan_gain: bool,
}

/// Execute one synthesis block.
///
/// `phase_step` is the per-block phase step; `amp` is the vibrato/noise
/// amplitude (0 in the reference run); `e40_weight` is the pitch-blend weight
/// (0 in the reference run). `note_start`/`snapshot_after` trigger the
/// residual level recompute/snapshot (blocks 7/83 and 6/82).
#[allow(clippy::too_many_arguments)]
pub fn run_synthesis_block(
    ctx: &mut CtxData,
    ch_a: &SynthBlockInput<'_>,
    eng: &mut SynthBlockEngine,
    phase_step: f32,
    amp: f32,
    e40_weight: f32,
    note_start: bool,
    snapshot_after: bool,
) -> SynthBlockFrame {
    run_synthesis_block_phase(
        ctx,
        ch_a,
        eng,
        phase_step,
        amp,
        e40_weight,
        note_start,
        snapshot_after,
        None,
    )
}

/// Same as [`run_synthesis_block`] with an optional forced `phase_pre` (diagnostics).
#[allow(clippy::too_many_arguments)]
pub fn run_synthesis_block_phase(
    ctx: &mut CtxData,
    ch_a: &SynthBlockInput<'_>,
    eng: &mut SynthBlockEngine,
    phase_step: f32,
    amp: f32,
    e40_weight: f32,
    note_start: bool,
    snapshot_after: bool,
    forced_phase_pre: Option<&[f32]>,
) -> SynthBlockFrame {
    let env_curve = env_curve_from_type3(&ctx.env);
    let lctx = LevelContext {
        flags: ctx.flags,
        flags_hi: 0,
        e8: ctx.e8,
        ec: ctx.ec,
        f0: ctx.f0,
        rows_a: &ctx.rows_a,
        rows_b: &ctx.rows_b,
        env: Some(&env_curve),
    };
    let freqs_in = ctx.freqs.clone();
    let (levels, cur_freqs) = eng.levels.run_step_ext(
        &lctx,
        &freqs_in,
        eng.max_freq,
        eng.k_gain,
        note_start,
        snapshot_after,
        eng.tilt_a,
        eng.boost_in,
    );
    ctx.freqs = cur_freqs;
    ctx.levels = levels;

    let hcnt = ctx.freqs.len();
    let phase_pre = match forced_phase_pre {
        Some(p) => p.to_vec(),
        None => eng
            .phase_gen
            .generate(&ctx.freqs, &ctx.levels, phase_step, amp),
    };
    let nan_gain = eng.table.build(
        &ctx.freqs,
        &ctx.levels,
        &phase_pre,
        hcnt,
        ctx.pitch,
        ctx.flags,
        ch_a.freqs,
        ch_a.levels,
        ch_a.phases,
        ch_a.harmonic_count,
        ch_a.pitch,
        ch_a.flags,
        eng.k_gain,
        eng.max_freq,
    );
    // Advance phases to the post-step `ctx.phase`.
    ctx.phases = advance_phases(&phase_pre, phase_step);

    let mut re = vec![0.0f32; eng.output_count];
    let mut im = vec![0.0f32; eng.output_count];
    if !nan_gain {
        let p = SynthTable::pitch_to_hz(ctx.pitch, ctx.flags);
        let s = SynthTable::pitch_to_hz(ch_a.pitch, ch_a.flags);
        let params = OutputParams {
            p,
            s,
            k_gain: eng.k_gain,
            n_engine: eng.n_engine,
            max_freq: eng.max_freq,
            stride: eng.stride,
            e40_weight,
        };
        compute_output_frame(
            &mut re,
            &mut im,
            &ctx.freqs,
            &ctx.levels,
            hcnt,
            &eng.table,
            ch_a.re,
            ch_a.im,
            ch_a.harmonic_count,
            &params,
        );
    }
    SynthBlockFrame { re, im, nan_gain }
}

/// Current synthesis table rows (for validation).
pub fn table_rows(eng: &SynthBlockEngine) -> &[TableRow] {
    &eng.table.rows
}
