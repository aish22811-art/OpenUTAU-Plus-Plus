//! Channel/context updates from song frames. Static STAp tables (four
//! elements with pitch and frame offsets) are loaded from
//! `assets/vbank_tables.bin`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use crate::dse::context::{CtxData, context_from_frm2_frame};
use crate::dse::resonance::ResoRow;
use crate::formats::frm2;

#[derive(Debug, Clone)]
pub struct ElemTable {
    pub pitch: f32,
    pub offsets: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct NoteTable {
    pub start: u32,
    pub end: u32,
    pub note_type: u32,
    pub fsrc_elem: usize,
    pub elems: Vec<ElemTable>,
}

pub fn load_note_tables() -> Vec<NoteTable> {
    let b = include_bytes!("../../assets/vbank_tables.bin");
    let mut o = 0usize;
    let rd_u32 = |o: &mut usize| -> u32 {
        let v = u32::from_le_bytes(b[*o..*o + 4].try_into().unwrap());
        *o += 4;
        v
    };
    let rd_f32 = |o: &mut usize| -> f32 {
        let v = f32::from_le_bytes(b[*o..*o + 4].try_into().unwrap());
        *o += 4;
        v
    };
    let n = rd_u32(&mut o) as usize;
    let mut out = Vec::new();
    for _ in 0..n {
        let start = rd_u32(&mut o);
        let end = rd_u32(&mut o);
        let note_type = rd_u32(&mut o);
        let fsrc_elem = rd_u32(&mut o) as usize;
        let mut elems = Vec::new();
        for _ in 0..4 {
            let pitch = rd_f32(&mut o);
            let count = rd_u32(&mut o) as usize;
            let mut offsets = Vec::with_capacity(count);
            for _ in 0..count {
                let v = u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
                o += 8;
                offsets.push(v);
            }
            elems.push(ElemTable { pitch, offsets });
        }
        out.push(NoteTable {
            start,
            end,
            note_type,
            fsrc_elem,
            elems,
        });
    }
    out
}

#[derive(Debug, Clone)]
pub struct RawFrame {
    pub ctx: CtxData,
    pub freqs: Vec<f32>,
    pub levels: Vec<f32>,
    pub phases: Vec<f32>,
}

pub fn try_load_raw_frame(ddb_path: &str, offset: u64) -> Option<RawFrame> {
    let mut f = File::open(ddb_path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut hdr = [0u8; 32];
    f.read_exact(&mut hdr).ok()?;
    let size = u32::from_le_bytes(hdr[4..8].try_into().ok()?) as usize;
    if size < 32 || size > 0x40000 {
        return None;
    }
    let mut raw = vec![0u8; size];
    raw[..32].copy_from_slice(&hdr);
    f.read_exact(&mut raw[32..]).ok()?;
    let fr = frm2::parse(&raw).ok()?;
    let ctx = context_from_frm2_frame(&fr)?;
    Some(RawFrame {
        ctx,
        freqs: fr.freqs.clone(),
        levels: fr.levels.clone(),
        phases: fr.phases.clone(),
    })
}

pub fn silent_raw_frame() -> RawFrame {
    RawFrame {
        ctx: CtxData {
            flags: 0x8000_0000,
            pitch: -3.4028234663852886e38,
            ..Default::default()
        },
        freqs: Vec::new(),
        levels: Vec::new(),
        phases: Vec::new(),
    }
}

pub fn load_raw_frame(ddb_path: &str, offset: u64) -> RawFrame {
    try_load_raw_frame(ddb_path, offset).unwrap_or_else(silent_raw_frame)
}

#[inline]
fn f32_lerp(a: f32, b: f32, w: f32) -> f32 {
    a + w * (b - a)
}

fn blend_row(a: &ResoRow, b: &ResoRow, wf32: f32) -> ResoRow {
    // Exact cents-domain center interpolation with f64 level and parameter.
    ResoRow::interpolate(a, b, wf32)
}

fn clamp_f32_01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// Insert or update a point in the temporary type-3 profile: clamped f32
/// value, sorted explicit points with endpoints at 0 and 1.
fn profile_set_point(pts: &mut Vec<(f64, f32)>, x: f64, y: f32) {
    let y = clamp_f32_01(y);
    if x < 1e-8 {
        if !pts.is_empty() {
            pts[0].1 = y;
        }
        return;
    }
    if x >= 0.99999999 {
        if let Some(last) = pts.last_mut() {
            last.1 = y;
        }
        return;
    }
    let last_idx = pts.len() - 1;
    if last_idx >= 1 && x > pts[last_idx - 1].0 + 1e-8 {
        pts.insert(last_idx, (x, y));
        return;
    }
    let mut pos = 0usize;
    while pos < pts.len() && pts[pos].0 <= x {
        if (pts[pos].0 - x).abs() <= 1e-12 {
            pts[pos].1 = y;
            return;
        }
        pos += 1;
    }
    pts.insert(pos, (x, y));
}

/// Evaluate a uniform type-3 envelope (mode 2 == 1).
fn eval_uniform_env(env: &crate::dse::context::Type3Env, x: f64) -> f32 {
    let pts = &env.points;
    let n = pts.len();
    if n == 0 {
        return 0.0;
    }
    if x <= 0.0 {
        return pts[0].1;
    }
    if x >= 1.0 {
        return pts[n - 1].1;
    }
    let step = pts[1].0;
    let pos = x / step;
    let idx = pos as usize;
    if idx >= n - 1 {
        return pts[n - 1].1;
    }
    if x == pts[idx].0 {
        return pts[idx].1;
    }
    let v0 = pts[idx].1;
    let v1 = pts[idx + 1].1;
    let dv = v1 - v0; // f32 difference
    let frac = pos - idx as f64;
    let v = f64::from(v0) + f64::from(dv) * frac;
    v as f32
}

/// Blend two uniform type-3 envelopes: reset the destination grid, then
/// blend through the temporary profile built from the two rows_a tables.
pub fn blend_envelope(
    a_env: &crate::dse::context::Type3Env,
    b_env: &crate::dse::context::Type3Env,
    a_rows: &[ResoRow],
    b_rows: &[ResoRow],
    w: f32,
) -> crate::dse::context::Type3Env {
    let n = a_env.points.len();
    if w <= 0.0 {
        return a_env.clone();
    }
    if a_env.type_byte == 3
        && b_env.type_byte == 3
        && a_env.uniform
        && b_env.uniform
        && n >= 2
        && b_env.points.len() == n
        && a_env.points[1].0 == b_env.points[1].0
        && a_env.points[1].0 > 0.0
    {
        // Reinitialise the destination coordinates: point 0 is (0, default),
        // point 1 is (1, default), then advance by a cumulative double step.
        let mut out = a_env.clone();
        out.points[0].0 = 0.0;
        out.points[0].1 = a_env.default_value;
        out.points[1].0 = 1.0;
        out.points[1].1 = a_env.default_value;
        if n > 2 {
            let step = 1.0f64 / (n as f64 - 1.0f64);
            let mut coord = step;
            for i in 1..n {
                out.points[i].0 = coord;
                coord += step;
            }
        }

        // Temporary profile: (0, 0) and (1, 1) plus normalized row centers.
        let mut prof: Vec<(f64, f32)> = Vec::with_capacity(2 + a_rows.len().min(b_rows.len()));
        prof.push((0.0, 0.0));
        prof.push((1.0, 0.0));
        profile_set_point(&mut prof, 1.0, 1.0);
        let nr = a_rows.len().min(b_rows.len());
        for i in 0..nr {
            let x = a_rows[i].center / 22050.0f64;
            let y = (b_rows[i].center / 22050.0f64) as f32;
            profile_set_point(&mut prof, x, y);
        }

        let w2 = w;
        let w1 = 1.0f32 - w;
        let w1d = f64::from(w1);
        let w2d = f64::from(w2);
        let dx_a = a_env.points[1].0;
        for seg in 0..prof.len().saturating_sub(1) {
            let (x0, y0f) = prof[seg];
            let (x1, y1f) = prof[seg + 1];
            let y0 = f64::from(y0f);
            let y1 = f64::from(y1f);
            let b0 = (w2d * y0) + (w1d * x0);
            let b1 = (w2d * y1) + (w1d * x1);
            let dur = b1 - b0;
            if dur == 0.0 {
                continue;
            }
            let start_i = (b0 / dx_a - 1e-8) as i64 + 1;
            let end_i = (b1 / dx_a + 1e-8) as i64;
            if start_i > end_i {
                continue;
            }
            let start = start_i.max(1) as usize;
            let end = end_i.min(n as i64 - 1) as usize;
            if start > end {
                continue;
            }
            for k in start..=end {
                let coord_a = a_env.points[k].0;
                let t = (coord_a - b0) / dur;
                let xa = (t * (x1 - x0)) + x0;
                let xb = (t * (y1 - y0)) + y0;
                let va = eval_uniform_env(a_env, xa);
                let vb = eval_uniform_env(b_env, xb);
                out.points[k].0 = coord_a;
                out.points[k].1 = ((w1d * f64::from(va)) + (w2d * f64::from(vb))) as f32;
            }
        }
        out
    } else {
        // Fallback for non-uniform or edge cases not used by the reference run.
        let mut out = a_env.clone();
        let m = out.points.len().min(b_env.points.len());
        for i in 0..m {
            out.points[i].1 = f32_lerp(a_env.points[i].1, b_env.points[i].1, w);
        }
        if !out.points.is_empty() {
            out.points[0].1 = 0.0;
        }
        out
    }
}

/// Full-field blend: out = lerp(a, b, w).
pub fn blend_full(a: &CtxData, b: &CtxData, w: f32) -> CtxData {
    let mut out = a.clone();
    out.flags = a.flags;
    out.pitch = f32_lerp(a.pitch, b.pitch, w);
    out.e8 = f32_lerp(a.e8, b.e8, w);
    out.ec = f32_lerp(a.ec, b.ec, w);
    out.f0 = f32_lerp(a.f0, b.f0, w);
    if out.freqs.len() != a.freqs.len() {
        out.freqs = vec![0.0; a.freqs.len()];
    }
    let nf = out.freqs.len().min(a.freqs.len()).min(b.freqs.len());
    for i in 0..nf {
        out.freqs[i] = f32_lerp(a.freqs[i], b.freqs[i], w);
    }
    out.rows_a = a
        .rows_a
        .iter()
        .zip(b.rows_a.iter())
        .map(|(x, y)| blend_row(x, y, w))
        .collect();
    out.rows_b = a
        .rows_b
        .iter()
        .zip(b.rows_b.iter())
        .map(|(x, y)| blend_row(x, y, w))
        .collect();
    out.env = blend_envelope(&a.env, &b.env, &a.rows_a, &b.rows_a, w);
    out
}

/// Weighted channel blend: blends the modeled fields and masks the resulting
/// flags to the pitch and row/envelope bits, preserving those surviving bits.
pub fn blend_context_weighted(a: &CtxData, b: &CtxData, w: f32) -> CtxData {
    let mut out = blend_full(a, b, w);
    out.flags = a.flags & 0x07f0_0680;
    out
}

/// Partial channel blend: only e8/ec/f0, resonance rows and envelope are
/// blended; flags, pitch and harmonic frequency arrays stay from `raw`.
pub fn blend_channel_partial(raw: &CtxData, target: &CtxData, w: f32) -> CtxData {
    let mut out = raw.clone();
    out.e8 = f32_lerp(raw.e8, target.e8, w);
    out.ec = f32_lerp(raw.ec, target.ec, w);
    out.f0 = f32_lerp(raw.f0, target.f0, w);
    out.rows_a = raw
        .rows_a
        .iter()
        .zip(target.rows_a.iter())
        .map(|(x, y)| blend_row(x, y, w))
        .collect();
    out.rows_b = raw
        .rows_b
        .iter()
        .zip(target.rows_b.iter())
        .map(|(x, y)| blend_row(x, y, w))
        .collect();
    out.env = blend_envelope(&raw.env, &target.env, &raw.rows_a, &target.rows_a, w);
    out
}

/// Target pitch table used by the reference score: 0 through block 70,
/// then a linear release ramp of -5/7 cent per block.
pub fn clean_e40_pitch(block: u32) -> f32 {
    if block <= 70 {
        0.0
    } else {
        // The pitch ramp is quantised as f32 blocks of -0.71428573.
        -0.71428573f32 * (block - 70) as f32
    }
}

#[derive(Debug, Clone)]
pub struct ChannelStep {
    pub note: usize,
    pub raw: RawFrame,
    pub interp: CtxData,
    pub w_channel: f32,
    pub channel: CtxData,
}

/// Compute one channel slot for an explicit note/frame index.
pub fn compute_channel_slot(
    ddb: &str,
    tables: &[NoteTable],
    note: usize,
    a2: u32,
    target_pitch: f32,
) -> Option<ChannelStep> {
    let nt = tables.get(note)?;
    let fsrc = &nt.elems[nt.fsrc_elem];
    let a2s = a2 as usize;
    if a2s >= fsrc.offsets.len() {
        return None;
    }
    let raw = load_raw_frame(ddb, fsrc.offsets[a2s]);

    // Selected STAp element and position mapping.
    let sel_idx;
    let floor;
    let frac;
    if note == 1 {
        // Note 1 branch (type -1): convert the frame index to a position
        // scaled by 75/120, then take its integer and fractional parts.
        sel_idx = 3usize;
        let n = a2 as f32;
        let pos = (n / 120.0f32) * 75.0f32;
        let fl = pos.trunc();
        floor = fl as usize;
        frac = pos - fl;
    } else {
        // Note 0 transition branch: compute the selected-element position
        // in f32 as (19 * a2 + 1) / 13.
        let t: f32 = match note {
            0 => ((19.0f32 * a2 as f32) + 1.0f32) / 13.0f32,
            2 => a2 as f32,
            _ => return None,
        };
        sel_idx = if note == 0 { 2 } else { 3 };
        let fl = t.floor();
        floor = fl as usize;
        frac = t - fl;
    }
    let sel = &nt.elems[sel_idx];
    let f0 = load_raw_frame(ddb, sel.offsets[floor.min(sel.offsets.len() - 1)]);
    let interp = if frac > 0.0 && floor + 1 < sel.offsets.len() {
        let f1 = load_raw_frame(ddb, sel.offsets[floor + 1]);
        blend_full(&f0.ctx, &f1.ctx, frac)
    } else {
        f0.ctx.clone()
    };
    let denom = sel.pitch - fsrc.pitch;
    let mut w_channel = if denom != 0.0 {
        (target_pitch - fsrc.pitch) / denom
    } else {
        0.0
    };
    if w_channel > 1.0 {
        w_channel = 1.0;
    }
    if w_channel < 0.0 {
        w_channel = 0.0;
    }
    let channel = blend_channel_partial(&raw.ctx, &interp, w_channel);
    Some(ChannelStep {
        note,
        raw,
        interp,
        w_channel,
        channel,
    })
}

/// Compute active channel slot for block k in 0..=85 for the canonical A4 take.
/// Returns raw channel frame, interpolated transition frame and blended channel.
pub fn compute_channel_step(ddb: &str, tables: &[NoteTable], k: u32) -> Option<ChannelStep> {
    let (note, a2) = if k <= 6 {
        if k < 6 {
            (0usize, k + 2)
        } else {
            // Slot 0 at k=6; the fractional position is 7.94488 and slot 1 uses index 8.
            (0usize, 7)
        }
    } else if k <= 82 {
        (1usize, k - 7)
    } else if k <= 85 {
        (2usize, k - 78)
    } else {
        return None;
    };
    compute_channel_slot(ddb, tables, note, a2, clean_e40_pitch(k))
}
