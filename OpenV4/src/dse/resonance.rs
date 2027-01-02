//! Resonance rows (the 22-row resonance table in the frame tail) and their
//! evaluation helpers.
//!
//! Components:
//! * `parse_tail_row_table` — frame tail layout: a leading envelope chunk,
//!   then `u32 22`, then 22 rows of three f64 values.
//! * `ResoRow::from_raw` / `row_gain` — row setup: center column, level
//!   column, parameter `clamp(col2, 20, 1500)`, and gain
//!   `f32(exp(f64(f32(col1)) * ln(10)/20) * 32768)`.
//! * `ResoRow::interpolate` — center frequency interpolated in cents (f32),
//!   level and parameter linearly in f64, gain recomputed.
//! * `eval_resonance_level` — bilinear lookup in the two 149x1601 f64 tables
//!   (row stride 1601, x clamp 1599, y clamp 147).

static TABLE_T: &[u8] = include_bytes!("../../assets/reso_table_t.bin");
static TABLE_U: &[u8] = include_bytes!("../../assets/reso_table_u.bin");

const ROWS: usize = 149;
const COLS: usize = 1601;

#[inline]
fn table_f64(bytes: &[u8], idx: usize) -> f64 {
    let o = idx * 8;
    debug_assert!(ROWS * COLS * 8 == bytes.len());
    f64::from_le_bytes([
        bytes[o],
        bytes[o + 1],
        bytes[o + 2],
        bytes[o + 3],
        bytes[o + 4],
        bytes[o + 5],
        bytes[o + 6],
        bytes[o + 7],
    ])
}

/// Parse the 22x3 f64 resonance table from a frame tail.
pub fn parse_tail_row_table(tail: &[u8]) -> Option<Vec<[f64; 3]>> {
    if tail.len() < 12 || &tail[4..8] != b"ENV " {
        return None;
    }
    let u32_at = |o: usize| -> Option<usize> {
        if o + 4 <= tail.len() {
            Some(u32::from_le_bytes([tail[o], tail[o + 1], tail[o + 2], tail[o + 3]]) as usize)
        } else {
            None
        }
    };
    let total = u32_at(8)?;
    let data_size = u32_at(16)?;
    if total != data_size + 28 || data_size % 8 != 0 {
        return None;
    }
    let end = 4usize.checked_add(total)?;
    let count = u32_at(end)?;
    if count != 22 {
        return None;
    }
    let mut rows = Vec::with_capacity(22);
    let mut o = end + 4;
    for _ in 0..22 {
        if o + 24 > tail.len() {
            return None;
        }
        let rd = |off: usize| -> f64 {
            f64::from_le_bytes([
                tail[off],
                tail[off + 1],
                tail[off + 2],
                tail[off + 3],
                tail[off + 4],
                tail[off + 5],
                tail[off + 6],
                tail[off + 7],
            ])
        };
        rows.push([rd(o), rd(o + 8), rd(o + 16)]);
        o += 24;
    }
    Some(rows)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResoRow {
    pub center: f64, // center frequency in Hz
    pub level: f64,  // level in dB
    pub param: f64,  // parameter clamped to [20, 1500]
    pub gain: f64,   // linear gain derived from level
}

/// Recompute the linear gain from the row level.
pub fn row_gain(level: f64) -> f64 {
    let lf32 = level as f32;
    let lf64 = f64::from(lf32);
    if lf64 > -3.4028234663852886e38f64 {
        let e = (lf64 * 0.1151292546497f64).exp() * 32768.0f64;
        f64::from(e as f32)
    } else {
        0.0
    }
}

fn clamp_param(v: f64) -> f64 {
    if 20.0f64 > v {
        20.0
    } else if v > 1500.0f64 {
        1500.0
    } else {
        v
    }
}

impl ResoRow {
    /// Build a row from one raw tail row (center, level, parameter).
    pub fn from_raw(col0: f64, col1: f64, col2: f64) -> Self {
        Self {
            center: col0,
            level: col1,
            param: clamp_param(col2),
            gain: row_gain(col1),
        }
    }

    /// Interpolate two resonance rows by `t` (f32 weight).
    pub fn interpolate(a: &ResoRow, b: &ResoRow, t: f32) -> Self {
        fn center_to_cents(center: f64) -> f32 {
            let f = center as f32;
            if f > 0.0f32 {
                let d = (f64::from(f) / 440.0f64).ln() * 1200.0f64 / std::f64::consts::LN_2;
                d as f32
            } else {
                -f32::MAX
            }
        }
        let cents_a = center_to_cents(a.center);
        let cents_b = center_to_cents(b.center);
        let cents_a2 = center_to_cents(a.center);
        let mut cents = cents_b - cents_a2;
        cents *= t;
        cents += cents_a;
        let center_out_f32: f32 = if cents == -f32::MAX {
            0.0
        } else {
            let hz = 2.0f64.powf(f64::from(cents) / 1200.0) * 440.0f64;
            hz as f32
        };
        let center = f64::from(center_out_f32);

        let td = f64::from(t);
        let level = a.level + (b.level - a.level) * td;
        let param_raw = a.param + (b.param - a.param) * td;
        let param = clamp_param(param_raw);
        let gain = row_gain(level);
        Self {
            center,
            level,
            param,
            gain,
        }
    }
}

/// Evaluate both 149x1601 tables at `(freq, row)`.
/// Returns `(table_t * gain, table_u if freq >= center else 0)`.
pub fn eval_resonance_level(row: &ResoRow, freq: f64) -> (f64, f64) {
    let mut x = (freq - row.center).abs() / 5.0f64;
    if x >= 1599.0f64 {
        x = 1599.0f64;
    }
    let ix = x.trunc() as usize;
    let fx = x - ix as f64;
    let mut y = (row.param - 20.0f64) / 10.0f64;
    if y >= 147.0f64 {
        y = 147.0f64;
    }
    let iy = y.trunc() as usize;
    let fy = y - iy as f64;
    let idx = iy * COLS + ix;

    let bilin = |bytes: &[u8]| -> f64 {
        let v00 = table_f64(bytes, idx);
        let v01 = table_f64(bytes, idx + 1);
        let v10 = table_f64(bytes, idx + COLS);
        let v11 = table_f64(bytes, idx + COLS + 1);
        let a = v00 + (v01 - v00) * fx;
        let b = v10 + (v11 - v10) * fx;
        a + (b - a) * fy
    };
    let t_val = bilin(TABLE_T) * row.gain;
    let u_val = if freq >= row.center {
        bilin(TABLE_U)
    } else {
        0.0
    };
    (t_val, u_val)
}

/// Single-table evaluation with the resonance gain.
pub fn eval_resonance_upper(row: &ResoRow, freq: f64) -> f64 {
    let mut x = (freq - row.center).abs() / 5.0f64;
    if x >= 1599.0f64 {
        x = 1599.0f64;
    }
    let ix = x.trunc() as usize;
    let fx = x - ix as f64;
    let mut y = (row.param - 20.0f64) / 10.0f64;
    if y >= 147.0f64 {
        y = 147.0f64;
    }
    let iy = y.trunc() as usize;
    let fy = y - iy as f64;
    let idx = iy * COLS + ix;
    let v00 = table_f64(TABLE_T, idx);
    let v01 = table_f64(TABLE_T, idx + 1);
    let v10 = table_f64(TABLE_T, idx + COLS);
    let v11 = table_f64(TABLE_T, idx + COLS + 1);
    let a = v00 + (v01 - v00) * fx;
    let b = v10 + (v11 - v10) * fx;
    (a + (b - a) * fy) * row.gain
}

/// Second (large) envelope chunk in a frame tail.
///
/// Layout: tag `ENV `, u32 total_size (= data_size + 28), u32 kind,
/// u32 data_size, f32 low_bound, f32 high_bound, u32 extra/default (0),
/// then `data_size/8` pairs `(coord f32, value f32)`. The stored curve keeps
/// each point as `(f64 coord, f32 value)` on a uniform grid.
#[derive(Debug, Clone, Default)]
pub struct EnvCurve {
    pub kind: u32,
    pub y: Vec<f32>,
    pub x: Vec<f64>,
    pub bound_lo: f32,
    pub bound_hi: f32,
    pub default_value: f32,
}

pub fn parse_second_env(tail: &[u8]) -> Option<EnvCurve> {
    // The first ENV chunk starts at tail+4; locate the next "ENV " tag after it.
    if tail.len() < 12 || &tail[4..8] != b"ENV " {
        return None;
    }
    let total = u32::from_le_bytes(tail[8..12].try_into().unwrap()) as usize;
    let first_end = 4usize.checked_add(total)?;
    let mut s = first_end;
    while s + 32 <= tail.len() {
        if &tail[s..s + 4] == b"ENV " {
            let total2 = u32::from_le_bytes(tail[s + 4..s + 8].try_into().unwrap()) as usize;
            let kind = u32::from_le_bytes(tail[s + 8..s + 12].try_into().unwrap());
            let data_size = u32::from_le_bytes(tail[s + 12..s + 16].try_into().unwrap()) as usize;
            if total2 != data_size + 28 || data_size % 8 != 0 || s + 28 + data_size > tail.len() {
                return None;
            }
            let bound_lo = f32::from_le_bytes(tail[s + 16..s + 20].try_into().unwrap());
            let bound_hi = f32::from_le_bytes(tail[s + 20..s + 24].try_into().unwrap());
            let default_value = if s + 28 <= tail.len() {
                f32::from_le_bytes(tail[s + 24..s + 28].try_into().unwrap())
            } else {
                0.0
            };
            let n = data_size / 8;
            let mut y = Vec::with_capacity(n);
            let mut x = Vec::with_capacity(n);
            for i in 0..n {
                let o = s + 28 + 8 * i;
                let c = f32::from_le_bytes(tail[o..o + 4].try_into().unwrap());
                let v = f32::from_le_bytes(tail[o + 4..o + 8].try_into().unwrap());
                x.push(f64::from(c));
                y.push(v);
            }
            return Some(EnvCurve {
                kind,
                y,
                x,
                bound_lo,
                bound_hi,
                default_value,
            });
        }
        s += 1;
    }
    None
}

impl EnvCurve {
    /// Type-3 envelope evaluation using uniform linear interpolation for
    /// `0 < x < 1`.
    pub fn eval_type3(&self, x_in: f64) -> f32 {
        let count = self.y.len();
        if count == 0 {
            return 0.0;
        }
        // The table entry[1].x is the uniform step; with fewer than 2 points
        // fall back to entry 0.
        if count == 1 {
            return self.y[0];
        }
        let step = self.x[1];
        let pos = x_in / step;
        let idx = pos.trunc() as usize;
        if idx >= count - 1 {
            return self.y[count - 1];
        }
        if x_in == self.x[idx] {
            return self.y[idx];
        }
        let frac = pos - idx as f64;
        let y0 = self.y[idx];
        let y1 = self.y[idx + 1];
        let dy = y1 - y0; // f32 subtraction
        let v = f64::from(y0) + f64::from(dy) * frac;
        v as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tail(rows: &[[f64; 3]]) -> Vec<u8> {
        let mut t = vec![0u8; 4 + 28];
        t[4..8].copy_from_slice(b"ENV ");
        let data_size = 16u32;
        let total = data_size + 28;
        t[8..12].copy_from_slice(&total.to_le_bytes());
        t[12..16].copy_from_slice(&0x0182_0002u32.to_le_bytes());
        t[16..20].copy_from_slice(&data_size.to_le_bytes());
        t.extend_from_slice(&[0u8; 16]); // ENV data (data_size bytes)
        t.extend_from_slice(&22u32.to_le_bytes());
        for r in rows {
            for v in r {
                t.extend_from_slice(&v.to_le_bytes());
            }
        }
        t
    }

    #[test]
    fn tail_table_roundtrip_and_bounds() {
        let mut rows = [[0f64; 3]; 22];
        for (i, r) in rows.iter_mut().enumerate() {
            *r = [100.0 + i as f64, 1.0 + i as f64, 200.0 + i as f64];
        }
        let tail = make_tail(&rows);
        let got = parse_tail_row_table(&tail).unwrap();
        assert_eq!(got, rows);
        assert!(parse_tail_row_table(&tail[..tail.len() - 1]).is_none());
    }

    #[test]
    fn raw_row_fields_follow_layout() {
        // Real row 0 of a Miku EVEC frame (index 13, step 20).
        let r = ResoRow::from_raw(1006.5583973747713, 8.450394802255467, 476.82571367713746);
        assert_eq!(r.center, 1006.5583973747713);
        assert_eq!(r.level, 8.450394802255467);
        assert_eq!(r.param, 476.82571367713746);
        // gain = f32(exp(f32(level) * ln10/20) * 32768)
        let expect = (((f64::from(8.450394802255467f32) * 0.1151292546497).exp()) * 32768.0) as f32;
        assert_eq!(r.gain, f64::from(expect));
        // clamps
        assert_eq!(ResoRow::from_raw(1.0, 0.0, 5.0).param, 20.0);
        assert_eq!(ResoRow::from_raw(1.0, 0.0, 9999.0).param, 1500.0);
    }

    #[test]
    fn interpolation_identities() {
        let a = ResoRow::from_raw(1006.5583973747713, 8.450394802255467, 476.82571367713746);
        let b = ResoRow::from_raw(1010.0039482396628, 8.511496136579382, 477.4745348630619);
        let at0 = ResoRow::interpolate(&a, &b, 0.0);
        let at1 = ResoRow::interpolate(&a, &b, 1.0);
        assert!((at0.center - a.center).abs() < 0.01);
        assert!((at1.center - b.center).abs() < 0.01);
        assert_eq!(at0.level, a.level);
        assert_eq!(at1.level, b.level);
        assert_eq!(at0.param, a.param);
        assert_eq!(at1.param, b.param);
        let mid = ResoRow::interpolate(&a, &b, 0.5);
        assert!(mid.center > a.center && mid.center < b.center);
        assert_eq!(mid.level, a.level + (b.level - a.level) * 0.5);
    }

    #[test]
    fn table_eval_known_corners() {
        // At center frequency and param=20, x=0, y=0: table T[0]=1.00000007...
        let r = ResoRow::from_raw(440.0, 0.0, 20.0);
        let (tv, uv) = eval_resonance_level(&r, 440.0);
        let expect_t = table_f64(TABLE_T, 0) * r.gain;
        assert_eq!(tv, expect_t);
        assert_eq!(uv, table_f64(TABLE_U, 0));
        // Below center, U contribution is zero.
        let (_, uv2) = eval_resonance_level(&r, 439.0);
        assert_eq!(uv2, 0.0);
        assert_eq!(eval_resonance_upper(&r, 440.0), expect_t);
    }

    #[test]
    fn second_env_parse_and_eval() {
        // Minimal synthetic second ENV with 3 points (step 0.5).
        let mut tail = vec![0u8; 4 + 28];
        tail[4..8].copy_from_slice(b"ENV ");
        let total1 = 28u32;
        tail[8..12].copy_from_slice(&total1.to_le_bytes());
        tail[16..20].copy_from_slice(&0u32.to_le_bytes());
        // second ENV at offset 32
        tail.extend_from_slice(b"ENV ");
        let data_size = 24u32; // 3 pairs
        tail.extend_from_slice(&(data_size + 28).to_le_bytes());
        tail.extend_from_slice(&0x0096_0002u32.to_le_bytes());
        tail.extend_from_slice(&data_size.to_le_bytes());
        tail.extend_from_slice(&(-100.0f32).to_le_bytes());
        tail.extend_from_slice(&10.0f32.to_le_bytes());
        tail.extend_from_slice(&0u32.to_le_bytes()); // extra header dword (default/unused)
        for (c, v) in [(0.0f32, 0.0f32), (0.5, 10.0), (1.0, 2.0)] {
            tail.extend_from_slice(&c.to_le_bytes());
            tail.extend_from_slice(&v.to_le_bytes());
        }
        let env = parse_second_env(&tail).unwrap();
        assert_eq!(env.kind, 0x0096_0002);
        assert_eq!(env.y, vec![0.0, 10.0, 2.0]);
        assert_eq!(env.eval_type3(0.25), 5.0);
        assert_eq!(env.eval_type3(0.5), 10.0);
        assert_eq!(env.eval_type3(0.75), 6.0);
        assert!((env.eval_type3(0.99) - 2.16).abs() < 1e-5);
        assert_eq!(env.eval_type3(1.0), 2.0);
    }
}
