//! VOCALOID4 note style (`nStyle` / `pStyle`) and CC curve helpers.
//!
//! Maps `<nStyle>` fields (`bendDep`, `bendLen`, `risePort`, `fallPort`,
//! `decay`, `accent`, `opening`, `vibLen`, `vibType`) to style parameters
//! and converts dynamics and other CC curves. A note without `<nStyle>` keeps
//! the legacy all-zero style profile so existing bit-exact JP snapshots remain
//! unchanged.

use crate::formats::vsqx::VsqxCc;

const BLOCK_SEC: f64 = 256.0 / 44100.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DseStyle {
    /// Accent parameter derived from the note style (`accent`).
    pub accent_field: f64,
    /// Decay parameter derived from the note style (`decay`).
    pub decay_field: f64,
    /// Opening parameter derived from the note style (`opening`), in `0..1`.
    pub opening_field: f64,
    /// Bend depth in cents, derived from `bendDep`.
    pub bend_dep_field: f64,
    /// First bend-length segment derived from `bendLen`.
    pub bend_len1_field: f64,
    /// Second bend-length segment derived from `bendLen`.
    pub bend_len2_field: f64,
    /// Fixed reset bend length.
    pub reset_bend_len_field: f64,
    /// Base release length for the pitch contour.
    pub release_base_len_field: f64,
    /// Pitch offset for the reset pre-ramp.
    pub reset_offset_field: f64,
    /// Amplitude of the pitch transition curve.
    pub transition_amp_field: f64,
    /// Tail pitch fall amount in cents.
    pub tail_fall_field: f64,
    pub rise_port: bool,
    pub fall_port: bool,
    /// Legacy V3 vibrato fields (`vibLen`/`vibType`). They are not used
    /// directly as note-event parameters; they only gate continuous vibrato,
    /// which emits control curves 3/4 from the note's `seqAttr`/`seq`
    /// breakpoints (implemented in `render/vibrato.rs`).
    pub vib_len: i64,
    pub vib_type: i64,
}

impl DseStyle {
    /// Legacy profile used when no style tags are present: all style event
    /// values are zero, clamped/scaled the same way as `from_kinds([0; 12])`.
    pub const fn legacy() -> Self {
        const K005: f32 = 0.005;
        // Clamped defaults: bend length 1 -> 8, bend length 2 -> 28,
        // fixed bend length -> 20, release -> 10, and amplitude/tail values -> 5.
        Self {
            accent_field: -1.0,
            decay_field: 0.0,
            opening_field: 0.0,
            bend_dep_field: 0.0,
            bend_len1_field: (8.0f32 * K005) as f64,
            reset_bend_len_field: (20.0f32 * K005) as f64,
            bend_len2_field: (28.0f32 * K005) as f64,
            release_base_len_field: (10.0f32 * K005) as f64,
            reset_offset_field: 0.0,
            transition_amp_field: 25.0,
            tail_fall_field: 25.0,
            rise_port: false,
            fall_port: false,
            vib_len: 0,
            vib_type: 0,
        }
    }

    /// Builds the style fields from the 12 style event values (index 0 is
    /// bend depth through index 11 opening).
    pub(crate) fn from_kinds(k: [u8; 12]) -> Self {
        const K005: f32 = 0.005;
        let bend_dep_byte = k[0].min(0x3c);
        let bend_len1_byte = k[1].clamp(8, 40);
        let kind52_byte = 20u8; // Fixed at 20.
        let bend_len2_byte = k[3].clamp(28, 120);
        let kind54_byte = k[4].clamp(10, 60);
        let kind55_byte = k[5].min(50);
        let kind56_byte = k[6].clamp(5, 30);
        let kind57_byte = k[7].clamp(5, 30);
        let ports = k[8];
        // Port flags only accept values 0..3; other values leave both ports
        // disabled.
        let (rise_port, fall_port) = match ports {
            0 => (false, false),
            1 => (true, false),
            2 => (false, true),
            3 => (true, true),
            _ => (false, false),
        };
        let decay_byte = k[9].min(100);
        let accent_byte = k[10].min(100);
        let opening_byte = k[11].min(127);
        Self {
            accent_field: ((accent_byte as f32) * 0.02f32 - 1.0f32) as f64,
            decay_field: ((decay_byte as f32) * K005) as f64,
            opening_field: ((opening_byte as f32) / 127.0f32) as f64,
            bend_dep_field: ((bend_dep_byte as i32) * 5) as f64,
            bend_len1_field: ((bend_len1_byte as f32) * K005) as f64,
            bend_len2_field: ((bend_len2_byte as f32) * K005) as f64,
            reset_bend_len_field: ((kind52_byte as f32) * K005) as f64,
            release_base_len_field: ((kind54_byte as f32) * K005) as f64,
            reset_offset_field: ((kind55_byte as i32) * 5) as f64,
            transition_amp_field: ((kind56_byte as i32) * 5) as f64,
            tail_fall_field: ((kind57_byte as i32) * 5) as f64,
            rise_port,
            fall_port,
            vib_len: 0,
            vib_type: 0,
        }
    }
}

fn style_value(
    id: &str,
    note: &[(String, String)],
    part: &[(String, String)],
    default: i64,
) -> i64 {
    let find = |src: &[(String, String)]| -> Option<i64> {
        src.iter()
            .find(|(k, _)| k == id)
            .and_then(|(_, v)| v.parse::<i64>().ok())
    };
    find(note).or_else(|| find(part)).unwrap_or(default)
}

/// Validates a 0..100 style value, falling back to 0 when out of range
/// (accent and decay use a fallback of 50 instead).
fn valid_0_100_or_zero(v: i64) -> i64 {
    if (0..=100).contains(&v) { v } else { 0 }
}

fn valid_0_100_or_50(v: i64) -> i64 {
    if (0..=100).contains(&v) { v } else { 50 }
}

/// Builds style fields from VSQX `<nStyle>` with `<pStyle>` fallback.
/// Returns `None` when neither part nor note carries style tags (legacy path).
pub fn from_vsqx_style(
    note_style: &[(String, String)],
    part_style: &[(String, String)],
) -> Option<DseStyle> {
    if note_style.is_empty() && part_style.is_empty() {
        return None;
    }
    // VSQX4 default nStyle values (`vsqx::Style` default).
    let accent = valid_0_100_or_50(style_value("accent", note_style, part_style, 50));
    let bend_dep = valid_0_100_or_zero(style_value("bendDep", note_style, part_style, 8));
    let bend_len = valid_0_100_or_zero(style_value("bendLen", note_style, part_style, 0));
    let decay = valid_0_100_or_50(style_value("decay", note_style, part_style, 50));
    let rise_port = style_value("risePort", note_style, part_style, 0) != 0;
    let fall_port = style_value("fallPort", note_style, part_style, 0) != 0;
    let opening = style_value("opening", note_style, part_style, 127).clamp(0, 127);
    let vib_len = style_value("vibLen", note_style, part_style, 0).clamp(0, 100);
    let vib_type = style_value("vibType", note_style, part_style, 0);

    // Convert the VSQX style values into the 12 style event parameters.
    let bend_dep_b = ((bend_dep as f32) * 0.6f32) as i64 as u8;
    let bend_len_b1 = (8 + ((bend_len as f32) * 0.32f32) as i64) as u8;
    let bend_len_b2 = (28 + ((bend_len as f32) * 0.92f32) as i64) as u8;
    // Fixed values for the remaining style parameters.
    let kind52_b = 20u8;
    let kind54_b = (0.12f64 / 0.004999999888241291f64) as u8; // 24
    let kind55_b = (50.0f64 / 5.0f64) as u8; // 10
    let kind56_b = (60.0f64 / 5.0f64) as u8; // 12
    let kind57_b = (60.0f64 / 5.0f64) as u8; // 12
    let ports_b = (if rise_port { 1u8 } else { 0 }) | (if fall_port { 2u8 } else { 0 });
    let kinds = [
        bend_dep_b,
        bend_len_b1,
        kind52_b,
        bend_len_b2,
        kind54_b,
        kind55_b,
        kind56_b,
        kind57_b,
        ports_b,
        decay as u8,
        accent as u8,
        opening as u8,
    ];
    let mut st = DseStyle::from_kinds(kinds);
    st.vib_len = vib_len;
    st.vib_type = vib_type;
    Some(st)
}

/// Converts a 0..127 style value to a 0..1 float using round-to-nearest-even
/// quantization. This equals `b/128` for `0..=126` and `1.0` for `127`
/// (64 -> neutral 0.5).
pub fn scale_style_cc(v: i64) -> f32 {
    let b = v.clamp(0, 127) as u8;
    let x = f64::from(b) / 127.0 * 127.5;
    let q = ((2.0 * x + 0.5).round_ties_even() as i32) >> 1;
    (q as f32) * 0.0078125f32
}

/// Builds a step curve from VSQX `<cc id="...">` points: each point is
/// converted to an integer block, and the curve holds the last point with
/// block <= the current block (no interpolation). Before the first point the
/// `default` value is returned.
pub fn build_step_curve(
    ccs: &[VsqxCc],
    id: &str,
    tick_to_sec: impl Fn(f64) -> f64,
    total_blocks: usize,
    default: f32,
) -> Option<Vec<f32>> {
    let mut pts: Vec<(i64, f32)> = Vec::new();
    for c in ccs.iter().filter(|c| c.id == id) {
        let sec = tick_to_sec(f64::from(c.tick));
        let ms_i = (sec * 1000.0) as i64;
        let x = (ms_i as f32) * 0.001f32 * 44100.0f32 / 256.0f32;
        // Round to the nearest block with ties to even.
        let q = (2.0f32 * x + 0.5f32).round_ties_even() as i64;
        let blk = (q >> 1).max(0);
        pts.push((blk, scale_style_cc(c.value)));
    }
    if pts.is_empty() {
        return None;
    }
    pts.sort_by_key(|p| p.0);
    // Deduplicate the same block: the last point wins.
    let mut uniq: Vec<(i64, f32)> = Vec::with_capacity(pts.len());
    for (b, v) in pts {
        if let Some(last) = uniq.last_mut() {
            if last.0 == b {
                last.1 = v;
                continue;
            }
        }
        uniq.push((b, v));
    }
    let mut out = vec![default; total_blocks];
    let mut pi = 0usize;
    let mut cur = default;
    for (b, slot) in out.iter_mut().enumerate() {
        while pi < uniq.len() && uniq[pi].0 <= b as i64 {
            cur = uniq[pi].1;
            pi += 1;
        }
        *slot = cur;
    }
    Some(out)
}

/// Builds a per-block curve-2 (`Dynamics`) value curve from VSQX `<cc id="D">`
/// points. Values are scaled to `0..1` (64 -> neutral 0.5); interpolation
/// between points is linear and endpoint values are held outside the point
/// range.
#[allow(dead_code)]
pub fn build_dynamics_curve(
    ccs: &[VsqxCc],
    tick_to_sec: impl Fn(f64) -> f64,
    total_blocks: usize,
) -> Option<Vec<f32>> {
    let pts: Vec<(f64, f32)> = ccs
        .iter()
        .filter(|c| c.id == "D")
        .map(|c| {
            let sec = tick_to_sec(f64::from(c.tick));
            (sec / BLOCK_SEC, scale_style_cc(c.value))
        })
        .collect();
    build_dynamics_curve_points(&pts, total_blocks)
}

/// Same as [`build_dynamics_curve`] from pre-converted (block, value) points.
#[allow(dead_code)]
pub fn build_dynamics_curve_points(pts: &[(f64, f32)], total_blocks: usize) -> Option<Vec<f32>> {
    if pts.is_empty() {
        return None;
    }
    let mut pts = pts.to_vec();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![0.5f32; total_blocks];
    for (b, slot) in out.iter_mut().enumerate() {
        let t = b as f64;
        if t <= pts[0].0 {
            *slot = pts[0].1;
            continue;
        }
        if t >= pts[pts.len() - 1].0 {
            *slot = pts[pts.len() - 1].1;
            continue;
        }
        for w in pts.windows(2) {
            if t >= w[0].0 && t <= w[1].0 {
                let d = (w[1].0 - w[0].0).max(1e-9);
                let u = ((t - w[0].0) / d) as f32;
                *slot = w[0].1 + (w[1].1 - w[0].1) * u;
                break;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn editor_default_maps_to_native_fields() {
        let st = s(&[
            ("accent", "50"),
            ("bendDep", "8"),
            ("bendLen", "0"),
            ("decay", "50"),
            ("fallPort", "0"),
            ("opening", "127"),
            ("risePort", "0"),
        ]);
        let d = from_vsqx_style(&st, &[]).unwrap();
        assert_eq!(d.accent_field, 0.0);
        assert_eq!(d.decay_field, f64::from(0.25f32));
        assert_eq!(d.opening_field, 1.0);
        assert!((d.bend_dep_field - 20.0).abs() < 1e-9);
        assert_eq!(d.bend_len1_field, f64::from((8.0f32 * 0.005f32) as f32));
        assert_eq!(
            d.reset_bend_len_field,
            f64::from((20.0f32 * 0.005f32) as f32)
        );
        assert_eq!(d.bend_len2_field, f64::from((28.0f32 * 0.005f32) as f32));
        assert_eq!(
            d.release_base_len_field,
            f64::from((24.0f32 * 0.005f32) as f32)
        );
        assert_eq!(d.reset_offset_field, 50.0);
        assert_eq!(d.transition_amp_field, 60.0);
        assert_eq!(d.tail_fall_field, 60.0);
        assert!(!d.rise_port && !d.fall_port);
        // Matches the default style event values exactly.
        let raw = DseStyle::from_kinds([4, 8, 20, 28, 24, 10, 12, 12, 0, 50, 50, 127]);
        assert_eq!(d.accent_field.to_bits(), raw.accent_field.to_bits());
        assert_eq!(d.decay_field.to_bits(), raw.decay_field.to_bits());
        assert_eq!(d.opening_field.to_bits(), raw.opening_field.to_bits());
        assert_eq!(d.bend_dep_field.to_bits(), raw.bend_dep_field.to_bits());
        assert_eq!(d.bend_len1_field.to_bits(), raw.bend_len1_field.to_bits());
        assert_eq!(d.bend_len2_field.to_bits(), raw.bend_len2_field.to_bits());
        assert_eq!(
            d.reset_bend_len_field.to_bits(),
            raw.reset_bend_len_field.to_bits()
        );
        assert_eq!(
            d.release_base_len_field.to_bits(),
            raw.release_base_len_field.to_bits()
        );
        assert_eq!(
            d.reset_offset_field.to_bits(),
            raw.reset_offset_field.to_bits()
        );
        assert_eq!(
            d.transition_amp_field.to_bits(),
            raw.transition_amp_field.to_bits()
        );
        assert_eq!(d.tail_fall_field.to_bits(), raw.tail_fall_field.to_bits());
    }

    #[test]
    fn legacy_profile_matches_zero_kinds_and_clamps() {
        let z = DseStyle::from_kinds([0; 12]);
        let l = DseStyle::legacy();
        assert_eq!(l.accent_field, -1.0);
        assert_eq!(l.decay_field, 0.0);
        assert_eq!(l.opening_field, 0.0);
        assert_eq!(l.bend_dep_field, 0.0);
        assert_eq!(l.bend_len1_field, f64::from((8.0f32 * 0.005f32) as f32));
        assert_eq!(
            l.reset_bend_len_field,
            f64::from((20.0f32 * 0.005f32) as f32)
        );
        assert_eq!(l.bend_len2_field, f64::from((28.0f32 * 0.005f32) as f32));
        assert_eq!(
            l.release_base_len_field,
            f64::from((10.0f32 * 0.005f32) as f32)
        );
        assert_eq!(l.reset_offset_field, 0.0);
        assert_eq!(l.transition_amp_field, 25.0);
        assert_eq!(l.tail_fall_field, 25.0);
        assert_eq!(l.accent_field.to_bits(), z.accent_field.to_bits());
        assert_eq!(l.decay_field.to_bits(), z.decay_field.to_bits());
        assert_eq!(l.opening_field.to_bits(), z.opening_field.to_bits());
        assert_eq!(l.bend_dep_field.to_bits(), z.bend_dep_field.to_bits());
        assert_eq!(l.bend_len1_field.to_bits(), z.bend_len1_field.to_bits());
        assert_eq!(l.bend_len2_field.to_bits(), z.bend_len2_field.to_bits());
        assert_eq!(
            l.reset_bend_len_field.to_bits(),
            z.reset_bend_len_field.to_bits()
        );
        assert_eq!(
            l.release_base_len_field.to_bits(),
            z.release_base_len_field.to_bits()
        );
        assert_eq!(
            l.reset_offset_field.to_bits(),
            z.reset_offset_field.to_bits()
        );
        assert_eq!(
            l.transition_amp_field.to_bits(),
            z.transition_amp_field.to_bits()
        );
        assert_eq!(l.tail_fall_field.to_bits(), z.tail_fall_field.to_bits());

        let hi = DseStyle::from_kinds([255; 12]);
        assert_eq!(hi.bend_dep_field, 300.0);
        assert_eq!(hi.bend_len1_field, f64::from((40.0f32 * 0.005f32) as f32));
        assert_eq!(
            hi.reset_bend_len_field,
            f64::from((20.0f32 * 0.005f32) as f32)
        );
        assert_eq!(hi.bend_len2_field, f64::from((120.0f32 * 0.005f32) as f32));
        assert_eq!(
            hi.release_base_len_field,
            f64::from((60.0f32 * 0.005f32) as f32)
        );
        assert_eq!(hi.reset_offset_field, 250.0);
        assert_eq!(hi.transition_amp_field, 150.0);
        assert_eq!(hi.tail_fall_field, 150.0);
        assert!(!hi.rise_port && !hi.fall_port);
        assert_eq!(hi.decay_field, f64::from((100.0f32 * 0.005f32) as f32));
        assert_eq!(
            hi.accent_field,
            f64::from((100.0f32 * 0.02f32 - 1.0f32) as f32)
        );
        assert_eq!(hi.opening_field, 1.0);
    }

    #[test]
    fn ports_and_bendlen_scale() {
        let st = s(&[
            ("accent", "100"),
            ("bendDep", "100"),
            ("bendLen", "100"),
            ("decay", "100"),
            ("fallPort", "1"),
            ("opening", "0"),
            ("risePort", "1"),
        ]);
        let d = from_vsqx_style(&st, &[]).unwrap();
        assert_eq!(d.accent_field, 1.0);
        assert_eq!(d.decay_field, f64::from(0.5f32));
        assert_eq!(d.opening_field, 0.0);
        assert!((d.bend_dep_field - 300.0).abs() < 1e-9);
        assert!((d.bend_len1_field - f64::from(40f32 * 0.005f32)).abs() < 1e-12);
        assert!((d.bend_len2_field - f64::from(120f32 * 0.005f32)).abs() < 1e-12);
        assert_eq!(d.reset_offset_field, 50.0);
        assert_eq!(d.transition_amp_field, 60.0);
        assert_eq!(d.tail_fall_field, 60.0);
        assert!(d.rise_port && d.fall_port);
    }

    #[test]
    fn vsqx_style_matches_native_dscl4_kind_bytes() {
        let st = s(&[
            ("accent", "100"),
            ("bendDep", "100"),
            ("bendLen", "100"),
            ("decay", "100"),
            ("fallPort", "1"),
            ("opening", "0"),
            ("risePort", "1"),
        ]);
        let d = from_vsqx_style(&st, &[]).unwrap();
        let raw = DseStyle::from_kinds([60, 40, 20, 120, 24, 10, 12, 12, 3, 100, 100, 0]);
        assert_eq!(d.accent_field.to_bits(), raw.accent_field.to_bits());
        assert_eq!(d.bend_dep_field.to_bits(), raw.bend_dep_field.to_bits());
        assert_eq!(d.bend_len1_field.to_bits(), raw.bend_len1_field.to_bits());
        assert_eq!(d.bend_len2_field.to_bits(), raw.bend_len2_field.to_bits());
        assert_eq!(
            d.release_base_len_field.to_bits(),
            raw.release_base_len_field.to_bits()
        );
        assert_eq!(
            d.reset_offset_field.to_bits(),
            raw.reset_offset_field.to_bits()
        );
        assert_eq!(
            d.transition_amp_field.to_bits(),
            raw.transition_amp_field.to_bits()
        );
        assert_eq!(d.tail_fall_field.to_bits(), raw.tail_fall_field.to_bits());
        assert_eq!(d.decay_field.to_bits(), raw.decay_field.to_bits());
        assert_eq!(d.opening_field.to_bits(), raw.opening_field.to_bits());
        assert_eq!((d.rise_port, d.fall_port), (true, true));
    }

    #[test]
    fn scale_style_cc_matches_native() {
        assert_eq!(scale_style_cc(0), 0.0);
        assert_eq!(scale_style_cc(64), 0.5);
        assert_eq!(scale_style_cc(126), 126.0 / 128.0);
        assert_eq!(scale_style_cc(127), 1.0);
    }

    #[test]
    fn dynamics_curve_scales_and_interpolates() {
        let ccs = vec![
            VsqxCc {
                tick: 0,
                id: "D".into(),
                value: 64,
            },
            VsqxCc {
                tick: 480,
                id: "D".into(),
                value: 127,
            },
            VsqxCc {
                tick: 480,
                id: "C".into(),
                value: 15,
            },
        ];
        // 128 BPM, 480 ticks = 0.46875 s ≈ 80.75 blocks
        let curve = build_dynamics_curve(&ccs, |t| t * 60.0 / 120.0 / 480.0, 100).unwrap();
        assert_eq!(curve[0], 0.5);
        // 0.5 s / (256/44100 s) = 86.13 blocks
        assert!((curve[86] - 0.9992).abs() < 2e-3);
        assert_eq!(curve[99], 1.0);
    }
}
