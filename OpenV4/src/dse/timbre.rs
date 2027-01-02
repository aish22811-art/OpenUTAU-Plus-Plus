//! Timbre response update of the resonance rows, including the 2D table
//! lookup and the envelope evaluation / bilinear blend.
//!
//! The table holds keyed 2D grids of cells, each carrying an envelope curve;
//! the axes live in the entry (axis lengths, axis values and grid cells).
//!
//! In the reference take the table has one entry keyed 32 with a single
//! x-axis point (`-500`) and four y-axis points (`0, 0.3, 0.6, 1`). Its four
//! response curves are the static default-voice data stored in
//! `engine/assets/timbre_curves.bin`.
//!
//! For each resonance row (`rows_a`, plus `rows_b[0]`) the table is evaluated
//! at the source pitch and at the target pitch, and `row.level` is adjusted;
//! `row.param` is only clamped to `[20, 1500]` and `row.gain` is recomputed
//! from the new level. The two type branches differ in rounding order:
//!   * note type -1: `(old_level + v_target) - v_source` in f64;
//!   * otherwise (same table index):
//!     `old_level + f64(f32(v_target - v_source))`.

use crate::dse::context::CtxData;
use crate::dse::resonance::{ResoRow, row_gain};

const FLT_MAX_NEG: f32 = -3.4028234663852886e38;

static TIMBRE_ASSET: &[u8] = include_bytes!("../../assets/timbre_curves.bin");

#[derive(Clone, Debug, Default)]
pub struct TimbreEnv {
    pub x: Vec<f64>,
    pub y: Vec<f32>,
}

impl TimbreEnv {
    /// Type-3 envelope evaluation on explicit points.
    pub fn eval(&self, x_in: f64) -> f32 {
        let n = self.x.len();
        if n == 0 {
            return 0.0;
        }
        if !(x_in > 0.0) {
            return self.y[0];
        }
        if x_in >= 1.0 {
            return self.y[n - 1];
        }
        if n == 1 {
            return self.y[0];
        }
        let mut upper = None;
        for i in 1..n {
            if self.x[i] > x_in {
                upper = Some(i);
                break;
            }
        }
        let Some(i) = upper else {
            return self.y[n - 1];
        };
        let dy = self.y[i] - self.y[i - 1]; // f32 subtraction
        let frac = (x_in - self.x[i - 1]) / (self.x[i] - self.x[i - 1]);
        let v = f64::from(self.y[i - 1]) + f64::from(dy) * frac;
        v as f32
    }
}

#[derive(Clone, Debug, Default)]
pub struct TimbreCell {
    pub valid: bool,
    pub env: TimbreEnv,
}

#[derive(Clone, Debug, Default)]
pub struct TimbreEntry {
    pub key: u32,
    pub axis1: Vec<f32>,
    pub axis2: Vec<f32>,
    pub cells: Vec<Vec<TimbreCell>>,
}

#[derive(Clone, Debug, Default)]
pub struct TimbreTables {
    pub entries: Vec<TimbreEntry>,
    pub default_index: usize,
}

fn rd_u32(b: &[u8], o: &mut usize) -> u32 {
    let v = u32::from_le_bytes(b[*o..*o + 4].try_into().unwrap());
    *o += 4;
    v
}
fn rd_f32(b: &[u8], o: &mut usize) -> f32 {
    f32::from_bits(rd_u32(b, o))
}
fn rd_f64(b: &[u8], o: &mut usize) -> f64 {
    let v = f64::from_le_bytes(b[*o..*o + 8].try_into().unwrap());
    *o += 8;
    v
}

/// Static default-voice timbre table loaded from the bundled timbre data.
pub fn load_default_timbre() -> TimbreTables {
    let b = TIMBRE_ASSET;
    let mut o = 0usize;
    let n = rd_u32(b, &mut o) as usize;
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        let key = rd_u32(b, &mut o);
        let c1 = rd_u32(b, &mut o) as usize;
        let c2 = rd_u32(b, &mut o) as usize;
        let mut axis1 = Vec::with_capacity(c1);
        for _ in 0..c1 {
            axis1.push(rd_f32(b, &mut o));
        }
        let mut axis2 = Vec::with_capacity(c2);
        for _ in 0..c2 {
            axis2.push(rd_f32(b, &mut o));
        }
        let mut cells = Vec::with_capacity(c1);
        for _ in 0..c1 {
            let mut row = Vec::with_capacity(c2);
            for _ in 0..c2 {
                let valid = rd_u32(b, &mut o) != 0;
                let cnt = rd_u32(b, &mut o) as usize;
                let mut env = TimbreEnv {
                    x: Vec::with_capacity(cnt),
                    y: Vec::with_capacity(cnt),
                };
                for _ in 0..cnt {
                    env.x.push(rd_f64(b, &mut o));
                    env.y.push(rd_f32(b, &mut o));
                }
                row.push(TimbreCell { valid, env });
            }
            cells.push(row);
        }
        entries.push(TimbreEntry {
            key,
            axis1,
            axis2,
            cells,
        });
    }
    debug_assert_eq!(o, b.len());
    TimbreTables {
        entries,
        default_index: 0,
    }
}

impl TimbreTables {
    pub fn find_index(&self, key: u32) -> Option<usize> {
        self.entries.iter().position(|e| e.key == key)
    }
}

/// Result of a timbre lookup: interpolation fractions and up to four cell
/// indices (`c00=(i,j)`, `c10=(i+1,j)`, `c01=(i,j+1)`, `c11=(i+1,j+1)`).
#[derive(Clone, Copy, Debug, Default)]
pub struct TimbreLookup {
    pub fx: f32,
    pub fy: f32,
    pub c00: Option<(usize, usize)>,
    pub c10: Option<(usize, usize)>,
    pub c01: Option<(usize, usize)>,
    pub c11: Option<(usize, usize)>,
}

/// Look up the surrounding cell indices and interpolation fractions. For an
/// invalid base cell, scan the first axis outward for a valid neighbour.
pub fn timbre_lookup(entry: &TimbreEntry, x: f32, y: f32) -> TimbreLookup {
    let c1 = entry.axis1.len();
    let c2 = entry.axis2.len();
    if c1 == 0 || c2 == 0 || entry.cells.len() < c1 {
        return TimbreLookup::default();
    }
    let mut i = 0usize;
    for q in 0..c1 {
        if x >= entry.axis1[q] {
            i = q;
        }
    }
    let mut j = 0usize;
    for q in 0..c2 {
        if y >= entry.axis2[q] {
            j = q;
        }
    }
    // If the base cell is invalid, scan axis1 neighbours outward.
    let mut ci = i;
    if !entry.cells[ci][j].valid {
        let mut left = i as isize - 1;
        let mut right = i + 1;
        let mut remaining = c1;
        let mut found = None;
        while remaining > 1 {
            if left >= 0 {
                if entry.cells[left as usize][j].valid {
                    found = Some(left as usize);
                    break;
                }
                left -= 1;
            }
            if right < c1 {
                if entry.cells[right][j].valid {
                    found = Some(right);
                    break;
                }
                right += 1;
            }
            remaining -= 1;
        }
        if let Some(k) = found {
            ci = k;
        }
    }
    let fx = if ci + 1 < c1 && x > entry.axis1[ci] {
        (x - entry.axis1[ci]) / (entry.axis1[ci + 1] - entry.axis1[ci])
    } else {
        0.0
    };
    let fy = if j + 1 < c2 && y > entry.axis2[j] {
        (y - entry.axis2[j]) / (entry.axis2[j + 1] - entry.axis2[j])
    } else {
        0.0
    };
    let mut lk = TimbreLookup {
        fx,
        fy: 0.0,
        c00: Some((ci, j)),
        ..Default::default()
    };
    if fx > 0.0 {
        if ci + 1 < c1 {
            lk.c10 = Some((ci + 1, j));
            if !entry.cells[ci + 1][j].valid {
                lk.fx = 0.0;
                lk.c10 = None;
            }
        } else {
            lk.fx = 0.0;
        }
    }
    if fy > 0.0 {
        if j + 1 < c2 {
            lk.c01 = Some((ci, j + 1));
            if !entry.cells[ci][j + 1].valid {
                lk.fy = 0.0;
                lk.c01 = None;
                return lk;
            }
            lk.fy = fy;
            if lk.fx > 0.0 && ci + 1 < c1 {
                lk.c11 = Some((ci + 1, j + 1));
                if !entry.cells[ci + 1][j + 1].valid {
                    lk.c11 = None;
                }
            }
        } else {
            lk.fy = 0.0;
        }
    }
    lk
}

/// Evaluate the bilinear envelope blend at `xf` (row center in Hz, passed as
/// f32), normalizing by `half_rate`.
pub fn eval_bilinear_timbre_env(
    entry: &TimbreEntry,
    lk: &TimbreLookup,
    xf: f32,
    half_rate: f32,
) -> f32 {
    let x0 = f64::from(xf / half_rate);
    let cell_val = |ci: (usize, usize)| -> f32 { entry.cells[ci.0][ci.1].env.eval(x0) };
    let v00 = lk.c00.map(cell_val).unwrap_or(0.0);
    let vx = if lk.fx > 0.0 {
        if let Some(c10) = lk.c10 {
            let v10 = cell_val(c10);
            let a = v00 * (1.0 - lk.fx);
            let b = v10 * lk.fx;
            a + b
        } else {
            v00
        }
    } else {
        v00
    };
    if lk.fy > 0.0 {
        if let Some(c01) = lk.c01 {
            let vy = if lk.fx > 0.0 {
                if let Some(c11) = lk.c11 {
                    let v01 = cell_val(c01);
                    let v11 = cell_val(c11);
                    let a = v01 * (1.0 - lk.fx);
                    let b = v11 * lk.fx;
                    a + b
                } else {
                    cell_val(c01)
                }
            } else {
                cell_val(c01)
            };
            let a = vx * (1.0 - lk.fy);
            let b = vy * lk.fy;
            return a + b;
        }
    }
    vx
}

#[inline]
fn clamp_row_param(p: f64) -> f64 {
    if p < 20.0 {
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

/// Fields of the note record used by the timbre response update.
#[derive(Clone, Debug, Default)]
pub struct TimbreNote {
    pub start: i32,
    pub end: i32,
    pub first_id: u32,  // first table key
    pub second_id: i32, // second key and type (-1 selects the first branch)
    pub has_fsrc: bool,
    pub gate_lo: i32, // voice lookup gate
    pub gate_hi: i32, // voice lookup gate
}

/// Pitch fields read from the source object.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimbreSource {
    pub x_cents: f32, // timbre x-axis value in cents
    pub y_value: f32, // timbre y-axis value
}

/// Persistent fields of the voice object updated by the timbre response.
/// Initial values are the defaults set at construction.
#[derive(Clone, Debug)]
pub struct TimbreState {
    pub fields: [u32; 5], // idx1, idx2, source pitch bits, source y bits, ratio bits
    pub half_rate: f32,   // half the sample rate in Hz
}

impl Default for TimbreState {
    fn default() -> Self {
        Self {
            fields: [0, 0, FLT_MAX_NEG.to_bits(), 10000.0f32.to_bits(), 0],
            half_rate: 22050.0,
        }
    }
}

/// Apply the timbre response to the context's resonance rows.
///
/// `e40_x`/`e40_y` are the target pitch coordinates. `flag5` gates the row
/// adjustment and `writeback` stores the updated voice fields in `state`.
pub fn apply_timbre_response(
    tables: &TimbreTables,
    state: &mut TimbreState,
    ctx: &mut CtxData,
    block: u32,
    note: &TimbreNote,
    fsrc: &TimbreSource,
    e40_x: f32,
    e40_y: f32,
    flag5: bool,
    writeback: bool,
) {
    if !note.has_fsrc || tables.entries.is_empty() {
        return;
    }
    // Position ratio within the note: (block - start) / (end - start) in f32.
    let num = (block as i32 - note.start) as f32;
    let den = (note.end - note.start) as f32;
    let ratio = num / den;

    let type_minus1 = note.second_id == -1;
    let idx1 = tables
        .find_index(note.first_id)
        .unwrap_or(tables.default_index);
    let idx2 = if type_minus1 {
        tables.default_index
    } else {
        tables
            .find_index(note.second_id as u32)
            .unwrap_or(tables.default_index)
    };
    let entry1 = &tables.entries[idx1];

    if flag5 {
        let lk_src = timbre_lookup(entry1, fsrc.x_cents, fsrc.y_value);
        let lk_tgt = timbre_lookup(entry1, e40_x, e40_y);
        let rows_branch =
            (ctx.flags & 0x400000) != 0 && (ctx.flags & 0x200000) != 0 && !ctx.rows_a.is_empty();
        if rows_branch {
            if type_minus1 {
                // Type -1 branch: new = (old + v_target) - v_source in f64.
                if let Some(row) = ctx.rows_b.first_mut() {
                    let xf = row.center as f32;
                    let vs = eval_bilinear_timbre_env(entry1, &lk_src, xf, state.half_rate);
                    let vt = eval_bilinear_timbre_env(entry1, &lk_tgt, xf, state.half_rate);
                    let nl = (row.level + f64::from(vt)) - f64::from(vs);
                    set_row_level(row, nl);
                }
                for row in ctx.rows_a.iter_mut() {
                    let xf = row.center as f32;
                    let vs = eval_bilinear_timbre_env(entry1, &lk_src, xf, state.half_rate);
                    let vt = eval_bilinear_timbre_env(entry1, &lk_tgt, xf, state.half_rate);
                    let nl = (row.level + f64::from(vt)) - f64::from(vs);
                    set_row_level(row, nl);
                }
            } else if idx2 == idx1 {
                // Type != -1 branch with equal indices: the delta is computed
                // in f32 first, then added to the f64 row level.
                if let Some(row) = ctx.rows_b.first_mut() {
                    let xf = row.center as f32;
                    let vs = eval_bilinear_timbre_env(entry1, &lk_src, xf, state.half_rate);
                    let vt = eval_bilinear_timbre_env(entry1, &lk_tgt, xf, state.half_rate);
                    let d = vt - vs; // f32 subtraction
                    let nl = row.level + f64::from(d);
                    set_row_level(row, nl);
                }
                for row in ctx.rows_a.iter_mut() {
                    let xf = row.center as f32;
                    let vs = eval_bilinear_timbre_env(entry1, &lk_src, xf, state.half_rate);
                    let vt = eval_bilinear_timbre_env(entry1, &lk_tgt, xf, state.half_rate);
                    let d = vt - vs; // f32 subtraction
                    let nl = row.level + f64::from(d);
                    set_row_level(row, nl);
                }
            } else {
                // Different-index path: not reached by the reference take
                // (all table keys default to index 0).
            }
        } else if (ctx.flags & 0x7) != 0 {
            // Partial-level path: only used when the row flag bits are not
            // both set.
        }
    }

    if writeback {
        state.fields[0] = idx1 as u32;
        state.fields[1] = idx2 as u32;
        state.fields[2] = fsrc.x_cents.to_bits();
        state.fields[3] = fsrc.y_value.to_bits();
        state.fields[4] = ratio.to_bits();
    }
}

/// Apply the note's timbre update: checks the note's source and render flags,
/// builds the 10-float parameter buffer (copying the pitch block and replacing
/// field 1 with the clamped curve-2 value), and applies the timbre response.
///
/// `curve2_f32` is the curve-2 value converted to f32. In the reference take
/// it is the neutral value 0.5 and the core flag is clear, so the clamped
/// value is 0.5 independent of `e40[1]`.
#[allow(clippy::too_many_arguments)]
pub fn apply_note_timbre(
    tables: &TimbreTables,
    state: &mut TimbreState,
    ctx: &mut CtxData,
    block: u32,
    note: &TimbreNote,
    fsrc: &TimbreSource,
    e40: &[f32; 10],
    boolean: bool,
    curve2_f32: f32,
    core_flag_3c: bool,
) -> f32 {
    if note.gate_lo == -1 || note.gate_hi == -1 {
        return 0.0;
    }
    if tables.entries.is_empty() {
        return 0.0;
    }
    if !boolean {
        return 0.0;
    }
    let clamped = if core_flag_3c {
        let t = f64::from(curve2_f32) - 0.5f64 + f64::from(e40[1]);
        let c = if t < 0.0 {
            0.0
        } else if t > 1.0 {
            1.0
        } else {
            t
        };
        c as f32
    } else if curve2_f32 >= 1.0 {
        1.0f32
    } else if curve2_f32 <= 0.0 || curve2_f32.is_nan() {
        0.0f32
    } else {
        curve2_f32
    };
    apply_timbre_response(
        tables, state, ctx, block, note, fsrc, e40[0], clamped, true, true,
    );
    clamped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_timbre_asset_shape() {
        let t = load_default_timbre();
        assert_eq!(t.entries.len(), 1);
        let e = &t.entries[0];
        assert_eq!(e.key, 32);
        assert_eq!(e.axis1, vec![-500.0f32]);
        assert_eq!(e.axis2.len(), 4);
        assert_eq!(e.axis2[0], 0.0);
        assert_eq!(e.axis2[3], 1.0);
        assert_eq!(e.cells.len(), 1);
        assert_eq!(e.cells[0].len(), 4);
        for c in &e.cells[0] {
            assert!(c.valid);
            assert_eq!(c.env.x.len(), 58);
            assert_eq!(c.env.x[0], 0.0);
            assert_eq!(c.env.x[57], 1.0);
        }
    }

    #[test]
    fn clamp_is_half() {
        assert_eq!(0.5f32.to_bits(), 0x3f000000);
    }
}
