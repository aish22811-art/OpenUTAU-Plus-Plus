//! Continuous vibrato: pitch offset driven by the depth and rate automation
//! curves (curves 3 and 4).
//!
//! The default vibrato template is stored as plain Rust constants in
//! `vibrato_template_data.rs` (no binary asset or external expression DB).

use std::sync::OnceLock;

use crate::dse::context::Type3Env;
use crate::render::style::scale_style_cc;

#[path = "vibrato_template_data.rs"]
mod data;

/// Block duration in seconds at 44.1 kHz with 256-sample blocks.
const BLOCK_SEC: f64 = 256.0 / 44100.0;
/// Per-unit vibrato phase step scale: `f32` block duration widened to `f64`.
const STEP_SCALE: f64 = 0.00580498855561018;

#[derive(Debug)]
struct Template {
    q_ts: Vec<f64>,
    q_pitch: Vec<f32>,
    q_dur: f64,
    q_step: f64,
    q_flag20: u32,
    q_count: usize,
    t_vals: Vec<f32>,
    envs: [Type3Env; 3],
    h_type: u8,
}

static TEMPLATE: OnceLock<Template> = OnceLock::new();

/// Build the default vibrato template from the plain Rust data arrays.
fn template() -> &'static Template {
    TEMPLATE.get_or_init(|| {
        let env = |pts: [(f64, f32); 6]| Type3Env {
            type_byte: 3,
            mode1: 1,
            mode2: 1,
            bound_lo: -20000.0,
            default_value: 0.0,
            bound_hi: 20000.0,
            bound_flag: 0,
            uniform: false,
            points: pts.to_vec(),
        };
        Template {
            q_ts: data::Q_TS.to_vec(),
            q_pitch: data::Q_PITCH.to_vec(),
            q_dur: data::Q_DUR,
            q_step: data::Q_STEP,
            q_flag20: data::Q_FLAG20,
            q_count: data::Q_COUNT,
            t_vals: data::T_VALS.to_vec(),
            envs: [
                env(data::ENV_POINTS[0]),
                env(data::ENV_POINTS[1]),
                env(data::ENV_POINTS[2]),
            ],
            h_type: data::H_TYPE,
        }
    })
}

/// One VSQX note as needed by the vibrato curve builder.
#[derive(Debug, Clone)]
pub struct VibNote {
    pub tick: u32,
    pub dur_ticks: u32,
    #[allow(dead_code)]
    pub sb: u32,
    pub eb: u32,
    /// `vibLen` field (clamped to 0..100 by `DseStyle`).
    pub vib_len: i64,
    /// Whether the note style exposes a `vibType` attribute; vibrato is only
    /// generated when it does.
    pub has_vib_type: bool,
    pub seq_vib_dep: Vec<(i64, i64)>,
    pub seq_vib_rate: Vec<(i64, i64)>,
}

#[derive(Debug, Clone, Copy)]
struct VibState {
    idx: usize,
    dir: u8,
    frac: f32,
    loaded: bool,
    start_time: f64,
}

impl VibState {
    fn new() -> Self {
        Self {
            idx: 1,
            dir: 0,
            frac: 0.0,
            loaded: false,
            start_time: 0.0,
        }
    }
}

fn vib_dep_value(elv: i64) -> f32 {
    scale_style_cc(elv) * 2.0f32
}

fn vib_rate_value(elv: i64) -> f32 {
    let x = scale_style_cc(elv);
    if x == 0.0 {
        0.0
    } else if x >= 0.5 {
        x * 2.0f32
    } else {
        x + 0.5f32
    }
}

struct CurveEvents {
    ev: Vec<(i64, u32, f32)>,
    order: u32,
}

impl CurveEvents {
    fn new() -> Self {
        Self {
            ev: Vec::new(),
            order: 0,
        }
    }
    fn push(&mut self, blk: i64, val: f32) {
        self.ev.push((blk, self.order, val));
        self.order += 1;
    }
    fn into_curve(self, total: usize) -> Vec<f32> {
        let mut ev = self.ev;
        ev.sort_by_key(|&(blk, ord, _)| (blk, ord));
        let mut out = vec![0.0f32; total];
        let mut i = 0usize;
        let mut cur = 0.0f32;
        for (b, slot) in out.iter_mut().enumerate() {
            let bi = b as i64;
            while i < ev.len() && ev[i].0 <= bi {
                cur = ev[i].2;
                i += 1;
            }
            *slot = cur;
        }
        out
    }
}

/// Build the per-block pitch offset curve (cents) for one track.
/// Returns `None` when the track has no active vibrato contribution.
pub fn build_vibrato_curve(
    notes: &[VibNote],
    tick_to_sec: impl Fn(f64) -> f64,
    pitch_curve: &[f32],
    total_blocks: usize,
) -> Option<Vec<f32>> {
    let total = total_blocks.max(1);
    let mut c3 = CurveEvents::new();
    let mut c4 = CurveEvents::new();
    let mut any_vib = false;

    for n in notes {
        let dur = n.dur_ticks;
        if n.has_vib_type
            && n.vib_len > 0
            && (!n.seq_vib_dep.is_empty() || !n.seq_vib_rate.is_empty())
        {
            let vib_len = n.vib_len.min(100) as u64;
            // Vibrato length in ticks: integer `dur * vibLen / 100`, rounded
            // to nearest.
            let vib_len_ticks = ((u64::from(dur) * vib_len) / 100) as i64;
            let vib_start_tick = i64::from(n.tick) + i64::from(dur) - vib_len_ticks;
            let threshold = (1.0f32 - (vib_len as f32) / 100.0f32) as f64;
            for (is_rate, pts) in [(false, &n.seq_vib_dep), (true, &n.seq_vib_rate)] {
                if pts.is_empty() {
                    continue;
                }
                any_vib = true;
                for &(pos, elv) in pts {
                    let pos_norm = pos as f64 * (1.0 / 65536.0);
                    let tick = if threshold > pos_norm {
                        vib_start_tick
                    } else {
                        let f = (pos_norm * f64::from(dur)) as f32;
                        let off = (f + 0.5f32) as i64;
                        i64::from(n.tick) + off
                    };
                    let sec = tick_to_sec(tick as f64);
                    let blk = ((sec / BLOCK_SEC + 0.5).floor()) as i64;
                    let blk = blk.max(0);
                    if is_rate {
                        c4.push(blk, vib_rate_value(elv));
                    } else {
                        c3.push(blk, vib_dep_value(elv));
                    }
                }
            }
        }
        // Reset vibrato depth and rate (curves 3 and 4) to defaults at the end
        // of every note.
        c3.push(i64::from(n.eb), 0.0);
        c4.push(i64::from(n.eb), 0.0);
    }
    if !any_vib {
        return None;
    }
    let curve3 = c3.into_curve(total);
    let curve4 = c4.into_curve(total);

    let tmpl = template();
    let mut state = VibState::new();
    let mut out = vec![0.0f32; total];
    let mut any_nonzero = false;
    for b in 0..total {
        let now = b as f64 * BLOCK_SEC;
        let c3v = curve3[b];
        let c4v = curve4[b];
        let pitch_ok = pitch_curve.get(b).map(|v| v.is_finite()).unwrap_or(false);
        let active = pitch_ok && c3v > 0.0 && c4v > 0.0;
        if !active {
            // While vibrato is inactive, restart the ramp clock from the
            // current time and keep phase/template state.
            state.start_time = now;
            continue;
        }
        if !state.loaded {
            state.loaded = true;
            state.idx = 1;
            state.dir = 0;
            state.frac = 0.0;
        }
        let dt = now - state.start_time;
        let ramp = if dt >= 0.35 {
            1.0f32
        } else {
            (dt / 0.35) as f32
        };
        let depth = ramp * c3v;
        let rate = if c4v > 0.001f32 { c4v } else { 0.001f32 };
        let step_d = STEP_SCALE * f64::from(rate);

        // Advance the phase through the ping-pong breakpoint table.
        let mut idx = state.idx.min(tmpl.t_vals.len().saturating_sub(2)).max(1);
        let mut dir = state.dir;
        let frac = state.frac;
        let t0 = tmpl.t_vals[idx];
        let t1 = tmpl.t_vals[idx + 1];
        let base_f = frac * (t1 - t0) + t0;
        let mut ph = if dir == 0 {
            f64::from(base_f) + step_d
        } else {
            f64::from(base_f) - step_d
        };
        let last = f64::from(*tmpl.t_vals.last().unwrap());
        let first = f64::from(tmpl.t_vals[1]);
        let count = tmpl.t_vals.len();
        if tmpl.h_type == 1 {
            if last < ph {
                ph -= step_d;
                dir = 1;
                idx = count - 2;
            }
            if ph < first {
                ph += step_d;
                dir = 0;
                idx = 1;
            }
            if f64::from(tmpl.t_vals[1 + idx]) < ph {
                idx += 1;
                if idx > count - 2 {
                    idx = 1;
                }
            }
        } else {
            if last < ph {
                // Upper-bound hold flag does not affect pitch offset.
            }
            if ph < first {
                idx = 1;
            }
            if f64::from(tmpl.t_vals[1 + idx]) < ph {
                idx += 1;
                if idx > count - 2 {
                    idx = 1;
                }
            }
        }

        // Find the template frames bracketing the current phase (in seconds).
        let mut qi: usize = 0;
        let mut qfrac = 0.0f32;
        let mut qvalid = true;
        let last_ts = *tmpl.q_ts.last().unwrap();
        if ph <= -1e-8 {
            qvalid = false;
        } else if ph >= 1e-8 && ph < last_ts - 1e-8 {
            if tmpl.q_flag20 != 0 && tmpl.q_count >= 2 {
                let iq = ((ph + 1e-8) / tmpl.q_step) as i64;
                let iq = if iq < 0 {
                    0
                } else if iq as usize >= tmpl.q_count {
                    tmpl.q_count - 1
                } else {
                    iq as usize
                };
                qi = iq;
                let fd = (ph - tmpl.q_ts[qi]) / tmpl.q_step;
                if fd < 1.0 {
                    qfrac = if fd <= 0.0 { 0.0 } else { fd as f32 };
                } else {
                    qfrac = 1.0;
                }
            } else {
                // Slow path: scan timestamps (q is sorted, uniform in practice).
                let mut i = 0usize;
                while i + 1 < tmpl.q_count && ph > tmpl.q_ts[i + 1] {
                    i += 1;
                }
                qi = i;
                let fd = if tmpl.q_flag20 != 0 && tmpl.q_step != -1.0 {
                    (ph - tmpl.q_ts[qi]) / tmpl.q_step
                } else {
                    (ph - tmpl.q_ts[qi]) / (tmpl.q_ts.get(1).copied().unwrap_or(1.0))
                };
                if fd < 1.0 {
                    qfrac = if fd <= 0.0 { 0.0 } else { fd as f32 };
                } else {
                    qfrac = 1.0;
                }
            }
        } else if ph >= last_ts - 1e-8 {
            qi = tmpl.q_count.saturating_sub(1);
            qfrac = 0.0;
        } else {
            qi = 0;
            qfrac = 0.0;
        }
        if !qvalid {
            qi = 0;
            qfrac = 0.0;
        }

        // Update the saved interpolation fraction within the current phase segment.
        let mut new_frac = frac;
        if ph < first || last < ph {
            new_frac = 0.0;
        } else {
            for i in 1..(count - 1) {
                let a = f64::from(tmpl.t_vals[i]);
                let z = f64::from(tmpl.t_vals[i + 1]);
                if a < ph && ph < z {
                    new_frac = ((ph - a) / (z - a)) as f32;
                    break;
                }
            }
        }
        state.idx = idx;
        state.dir = dir;
        state.frac = new_frac;

        let ph_norm = ph / tmpl.q_dur;
        let wave = tmpl.envs[0].eval(ph_norm);

        let p0 = tmpl.q_pitch[qi];
        let feat = if qfrac > 0.0 && qi + 1 < tmpl.q_count {
            p0 + (tmpl.q_pitch[qi + 1] - p0) * qfrac
        } else {
            p0
        };
        let a5 = (feat - wave) * depth;
        out[b] = a5;
        if a5 != 0.0 {
            any_nonzero = true;
        }
    }
    if any_nonzero { Some(out) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        let t = template();
        assert_eq!(t.q_count, 174);
        assert_eq!(t.t_vals.len(), 6);
        assert_eq!(t.h_type, 1);
        assert!((t.q_dur - 1.010068).abs() < 1e-5);
        assert!((t.q_pitch[0] + 1433.2228).abs() < 0.01);
        assert_eq!(t.envs[0].points.len(), 6);
    }

    fn const_note(total: usize) -> (Vec<VibNote>, Vec<f32>) {
        // Note 1.0 s .. 5.0 s with vibLen=100 and constant vibDep=64 (1.0),
        // vibRate=50 (0.890625), matching the reference vibrato behavior.
        let note = VibNote {
            tick: 0,
            dur_ticks: 4000,
            sb: 172,
            eb: 861,
            vib_len: 100,
            has_vib_type: true,
            seq_vib_dep: vec![(0, 64), (65535, 64)],
            seq_vib_rate: vec![(0, 50), (65535, 50)],
        };
        let pitch = vec![0.0f32; total];
        (vec![note], pitch)
    }

    #[test]
    fn const_curve_matches_native_trace() {
        let total = 900usize;
        let (notes, pitch) = const_note(total);
        let tts = |t: f64| 1.0 + t / 1000.0;
        let out = build_vibrato_curve(&notes, tts, &pitch, total).unwrap();
        let expect = [
            (172, 0.432013f32),
            (173, 0.813460),
            (174, 1.148384),
            (190, -10.874299),
            (210, 19.929543),
            (230, -34.936882),
            (860, 19.785889),
        ];
        for &(b, v) in &expect {
            assert!(
                (out[b] - v).abs() < 0.01,
                "blk {b}: got {} want {v}",
                out[b]
            );
        }
        // Curves reset at the note end (block 861).
        assert_eq!(out[171], 0.0);
        assert_eq!(out[861], 0.0);
        assert_eq!(out[862], 0.0);
    }

    #[test]
    fn seq_threshold_maps_pre_vibrato_points_to_vib_start() {
        // 1000..5000 ms note, vibLen=30 -> vibrato starts at 3800 ms
        // (block 655).  Points before the 0.7 threshold collapse to that
        // same timestamp; the event after the threshold keeps its own time.
        let note = VibNote {
            tick: 0,
            dur_ticks: 4000,
            sb: 172,
            eb: 861,
            vib_len: 30,
            has_vib_type: true,
            seq_vib_dep: vec![(0, 32), (46000, 64)],
            seq_vib_rate: vec![(0, 50)],
        };
        let total = 900usize;
        let pitch = vec![0.0f32; total];
        let tts = |t: f64| 1.0 + t / 1000.0;
        // Inspect the curve arrays indirectly: vibrato must stay inactive
        // until the vibrato start block, then start on block 655.
        let out = build_vibrato_curve(&[note], tts, &pitch, total).unwrap();
        assert_eq!(out[654], 0.0);
        assert!(out[655].abs() > 0.0, "vibrato must start at vibStart block");
        // 46000/65536*4s = 2807.6ms -> block round((1+2.8076)/B)=655 too.
        assert!(out[656].abs() > 0.0);
    }
}
