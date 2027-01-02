//! State and allocation helpers used by the score planner (pair simulation
//! and segment-length allocation).

use super::events::find_table;
use super::phonemes::*;
use super::*;

/// Computes raw, total, and difference length values for one list of state
/// records. Returns flat arrays of length `2*n`, with two slots per record
/// (lead at `2*i`, tail at `2*i+1`).
pub(crate) fn state_triples(
    bank: &DdiBank,
    records: &[[i32; 8]],
    first_phoneme: &str,
    opening: f32,
    first_scaled_index: Option<i32>,
    lead_len: f32,
) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let n = records.len();
    let len = 2 * n;
    let mut raw = vec![1i32; len];
    let mut tot = vec![1i32; len];
    let mut dif = vec![0i32; len];
    let p = opening * opening;
    let f = 1.0f32 - (1.0f32 - p) * category_factor(bank, first_phoneme);
    for (i, fa) in records.iter().enumerate() {
        for half in 0..2usize {
            let start = fa[half * 4];
            let end = fa[half * 4 + 1];
            let start2 = fa[half * 4 + 2];
            let end2 = fa[half * 4 + 3];
            let val1 = end2 - start2;
            let val2 = end - start;
            let mut c = val1.min(val2).max(1);
            let mut t = val2.max(1);
            let idx = 2 * i + half;
            let special = idx == 1 || idx == 2;
            if special && (f - 1.0).abs() > 1e-6 {
                let x = (c as f32 * f).max(1.0);
                c = round_scale_val(x);
                t = c;
            }
            raw[idx] = c;
            tot[idx] = t;
            dif[idx] = t - c;
        }
    }
    if let Some(scale_start) = first_scaled_index {
        if scale_start >= 0 {
            let end = len - 1;
            if (scale_start as usize) < end {
                let clamped_lead_len = lead_len.clamp(0.0, 1.0);
                let factor = 2.0f32.powf(1.0 - 2.0 * clamped_lead_len);
                for k in (scale_start as usize)..end {
                    let r = round_scale_val(raw[k] as f32 * factor);
                    let t = round_scale_val(tot[k] as f32 * factor);
                    raw[k] = r;
                    tot[k] = t;
                    dif[k] = t - r;
                }
            }
        }
    }
    (raw, tot, dif)
}

pub(crate) fn selected_fa(bank: &DdiBank, key: &[String], center: f32) -> Option<[i32; 8]> {
    let tab = find_table(bank, key)?;
    pick_nearest(tab, center).map(|v| v.frame_align)
}

pub(crate) fn nearest_variant_idx(tab: &[DdiVariant], target: f32) -> usize {
    let mut best = 0usize;
    let mut bd = (tab[0].pitch - target).abs();
    for (i, v) in tab.iter().enumerate().skip(1) {
        let d = (v.pitch - target).abs();
        if d < bd - 1e-6 {
            bd = d;
            best = i;
        }
    }
    best
}

pub(crate) fn variant_pitch_by_fa(bank: &DdiBank, key: &[String], fa: [i32; 8]) -> Option<f32> {
    let tab = find_table(bank, key)?;
    tab.iter().find(|v| v.frame_align == fa).map(|v| v.pitch)
}

/// Choose the pitch of a variant when several table entries share the same
/// `frame_align` (e.g. `a->i` has both -552.6 and +223.7 on the same fa).
pub(crate) fn variant_pitch_by_fa_near(
    bank: &DdiBank,
    key: &[String],
    fa: [i32; 8],
    center: f32,
) -> Option<f32> {
    let tab = find_table(bank, key)?;
    let mut best: Option<f32> = None;
    for v in tab.iter().filter(|v| v.frame_align == fa) {
        match best {
            None => best = Some(v.pitch),
            Some(b) if (v.pitch - center).abs() < (b - center).abs() => best = Some(v.pitch),
            _ => {}
        }
    }
    best
}

pub(crate) fn selected_fa_range(
    bank: &DdiBank,
    key: &[String],
    pmin: f32,
    pmax: f32,
    center: f32,
) -> Option<[i32; 8]> {
    let tab = find_table(bank, key)?;
    if tab.is_empty() {
        return None;
    }
    let ia = nearest_variant_idx(tab, pmin);
    let ib = nearest_variant_idx(tab, pmax);
    let lo = ia.min(ib);
    let hi = ia.max(ib);
    pick_nearest(&tab[lo..=hi], center).map(|v| v.frame_align)
}

/// Helpers for summing stretchable element lengths over a range.
/// They sum raw lengths, total lengths, and current allocated lengths.
pub fn sum_stretchable_raw(raw: &[i32], flags: &[bool], start: usize, end: usize) -> i32 {
    let mut s = 0i32;
    for j in start..end {
        if flags[j] {
            s += raw[j];
        }
    }
    s
}

pub fn sum_stretchable_tot(tot: &[i32], flags: &[bool], start: usize, end: usize) -> i32 {
    let mut s = 0i32;
    for j in start..end {
        if flags[j] {
            s += tot[j];
        }
    }
    s
}

#[allow(dead_code)]
pub fn sum_stretchable_current(f: &[i32], flags: &[bool], start: usize, end: usize) -> i32 {
    let mut s = 0i32;
    for j in start..end {
        if flags[j] {
            s += f[j];
        }
    }
    s
}

/// Allocates interior slot lengths from raw, total, and difference values,
/// preserving the first and last slots for real state records.
pub(crate) fn allocate_interior_lengths(
    raw: &[i32],
    tot: &[i32],
    dif: &[i32],
    flags: &[bool],
    budget: i32,
) -> Vec<i32> {
    allocate_interior_lengths_out(raw, tot, dif, flags, budget).0
}

/// Same as [`allocate_interior_lengths`], also returning the secondary
/// allocation value.
pub fn allocate_interior_lengths_out(
    raw: &[i32],
    tot: &[i32],
    dif: &[i32],
    flags: &[bool],
    budget: i32,
) -> (Vec<i32>, f32) {
    let n = raw.len() / 2;
    if n < 2 {
        return (vec![-1i32; raw.len()], 0.0);
    }
    allocate_interior_lengths_out_range(raw, tot, dif, flags, budget, 1, 2 * n - 1)
}

/// Allocates interior slot lengths over an explicit element range `[start, end)`.
pub(crate) fn allocate_interior_lengths_out_range(
    raw: &[i32],
    tot: &[i32],
    dif: &[i32],
    flags: &[bool],
    budget: i32,
    start: usize,
    end: usize,
) -> (Vec<i32>, f32) {
    let (f, o1, _) = allocate_interior_lengths_out_range_ex(
        raw, tot, dif, flags, budget, start, end, false, false,
    );
    (f, o1)
}

/// Extended allocation that also returns the leftover remainder when
/// applicable.
pub(crate) fn allocate_interior_lengths_out_range_ex(
    raw: &[i32],
    tot: &[i32],
    dif: &[i32],
    flags: &[bool],
    budget: i32,
    start: usize,
    end: usize,
    use_reset_pre: bool,
    return_remainder: bool,
) -> (Vec<i32>, f32, i32) {
    const POWER_NORM_SCALE: f32 = f32::from_bits(0x409735b7);
    let mut f = vec![-1i32; raw.len()];
    let end = end.min(raw.len());
    if start >= end || end <= 1 {
        return (f, 0.0, 0);
    }
    let mut sraw = 0i32;
    let mut stot = 0i32;
    for j in start..end {
        sraw += raw[j];
        stot += tot[j];
    }
    if sraw > budget {
        // Scale raw lengths down. Stretchable elements use
        // `(1/1.25)*ratio`; non-stretchable elements use `ratio` (clamped below).
        let e = sum_stretchable_raw(raw, flags, start, end);
        let c = sraw - e;
        let inv = 1.0f32 / 1.25f32;
        let ef = e as f32;
        let cf = c as f32;
        let denom = inv * ef + cf;
        let ratio = if denom > 0.0f32 {
            budget as f32 / denom
        } else {
            0.0f32
        };
        let mut fac_lo = inv * ratio;
        let mut fac_hi = ratio;
        if ratio >= 1.0f32 && e > 0 {
            fac_lo = (budget - c) as f32 / ef;
            fac_hi = 1.0f32;
        }
        for j in start..end {
            let fac = if flags[j] { fac_lo } else { fac_hi };
            f[j] = round_scale_val(raw[j] as f32 * fac);
        }
        let cur: i32 = f[start..end].iter().sum();
        adjust_remainder_slots(&mut f, flags, start, end, budget - cur);
        let efs = sum_stretchable_current(&f, flags, start, end);
        let res = normalized_power_blend(fac_lo, fac_hi, efs, budget - efs);
        let denom = (1.0f32 - (0.0f64).powf(0.6666666865348816) as f32) * POWER_NORM_SCALE;
        let out1 = (res * 0.8f32) / denom + 0.2f32;
        return (f, out1, 0);
    }

    // Reset-pre path: copy raw lengths and distribute the remaining budget
    // toward the totals.
    if use_reset_pre {
        for j in start..end {
            f[j] = raw[j];
        }
        let leftover = budget - sraw;
        if leftover > 0 {
            distribute_length_budget(&mut f, tot, start, end, leftover);
        }
        let sumf: i32 = f[start..end].iter().sum();
        let out1 = if budget > 0 && budget > sumf {
            0.2f32 * ((budget - sumf) as f32 / budget as f32)
        } else {
            0.0
        };
        return (f, out1, 0);
    }

    // Budget at least covers the raw sum.
    if budget - stot <= 0 {
        // Copy raw, then distribute the remaining budget toward `tot`.
        for j in start..end {
            f[j] = raw[j];
        }
        let leftover = budget - sraw;
        if leftover > 0 {
            distribute_length_budget(&mut f, tot, start, end, leftover);
        }
        return (f, 0.0, 0);
    }

    // `budget > sum_tot`: compare the remainder against threshold 20.
    let mut rem = budget - stot;
    // Record 0's tail and record 1's lead are the special interior slots;
    // for n >= 2 both lie in [start, end).
    if start <= 1 && 1 < end {
        rem += dif[1];
    }
    if start <= 2 && 2 < end {
        rem += dif[2];
    }
    if rem >= 20 {
        // Selective raw copy: the second record takes raw for its lead slot,
        // the first record takes raw for its tail slot, and everything else
        // comes from `tot`.
        for j in start..end {
            let rec = j / 2;
            let odd = j & 1;
            let use_raw = if odd == 0 { rec == 1 } else { rec == 0 };
            f[j] = if use_raw { raw[j] } else { tot[j] };
        }
        let out1 = 0.2f32 * (rem as f32 / budget as f32);
        let out0 = if !use_reset_pre && return_remainder {
            rem
        } else {
            0
        };
        return (f, out1, out0);
    }

    // Scale stretchable `tot` elements to fit the budget.
    let e = sum_stretchable_tot(tot, flags, start, end);
    let mut out1 = 0.2f32;
    if e > 0 {
        let num = e - stot + budget;
        let factor = num as f32 / e as f32;
        let p = ((1.0f32 / factor) as f64).powf(0.6666666865348816) as f32;
        let t = ((1.0f32 - p) * POWER_NORM_SCALE) * 0.8f32;
        let denom = (1.0f32 - (0.0f64).powf(0.6666666865348816) as f32) * POWER_NORM_SCALE;
        out1 = t / denom + 0.2f32;
        for j in start..end {
            if flags[j] {
                f[j] = round_scale_val(tot[j] as f32 * factor);
            } else {
                f[j] = tot[j];
            }
        }
        let cur: i32 = f[start..end].iter().sum();
        adjust_remainder_slots(&mut f, flags, start, end, budget - cur);
    } else {
        // Fallback for ranges without stretchable elements: scale all `tot`
        // elements uniformly to fit the budget.
        let sum_tot: i32 = tot[start..end].iter().sum();
        if sum_tot > 0 {
            let factor = budget as f32 / sum_tot as f32;
            for j in start..end {
                f[j] = round_scale_val(tot[j] as f32 * factor);
            }
            let cur: i32 = f[start..end].iter().sum();
            adjust_remainder_slots(&mut f, flags, start, end, budget - cur);
        } else {
            for j in start..end {
                f[j] = tot[j];
            }
        }
    }
    (f, out1, 0)
}

/// Reset-pre allocation branch. When the range's `tot` sum fits the budget,
/// the totals are copied verbatim into `f` and the function reports
/// `0.2 * (budget - sum_tot) / budget`.
pub fn allocate_reset_pre_lengths(
    raw: &[i32],
    tot: &[i32],
    dif: &[i32],
    flags: &[bool],
    budget: i32,
    start: usize,
    end: usize,
) -> (Vec<i32>, f32) {
    let mut f = vec![-1i32; raw.len()];
    let end = end.min(raw.len());
    if start >= end {
        return (f, 0.0);
    }
    let mut stot = 0i32;
    for j in start..end {
        stot += tot[j];
    }
    if stot <= budget {
        for j in start..end {
            f[j] = tot[j];
        }
        let out1 = 0.2f32 * ((budget - stot) as f32 / budget.max(1) as f32);
        return (f, out1);
    }
    allocate_interior_lengths_out_range(raw, tot, dif, flags, budget, start, end)
}

/// Normalized `pow(x, 2/3)` blend used to produce the allocation quality
/// value. `n1`/`n2` are the stretchable/non-stretchable block counts,
/// `a`/`b` the corresponding scale factors.
#[allow(dead_code)]
pub fn normalized_power_blend(a: f32, b: f32, n1: i32, n2: i32) -> f32 {
    const EXP: f64 = 0.6666666865348816;
    const G: f32 = 4.725306987762451; // 1 / (1 - f32(pow(0.7, EXP)))
    let n = n1 + n2;
    if n == 0 {
        let s = (0.0f64).powf(EXP) as f32;
        return (1.0f32 - s) * G;
    }
    let p1 = (a as f64).powf(EXP) as f32;
    let mut r1 = (1.0f32 - p1) * G;
    r1 *= n1 as f32 / n as f32;
    let p2 = (b as f64).powf(EXP) as f32;
    let mut r2 = (1.0f32 - p2) * G;
    r2 *= n2 as f32 / n as f32;
    r2 + r1
}

/// Scans `[start, end)` for an element with
/// `(stretchable || allow_nons) && f[j] + delta >= 0`.
/// Returns `(found, index)`; if not found, index is `end` (or `start` when
/// the range is empty).
pub(crate) fn scan_signed_slot(
    f: &[i32],
    flags: &[bool],
    start: usize,
    end: usize,
    delta: i32,
    allow_nons: bool,
) -> (bool, usize) {
    if start >= end {
        return (false, start);
    }
    for j in start..end.min(f.len()) {
        let st = flags.get(j).copied().unwrap_or(false);
        if (st || allow_nons) && f[j] + delta >= 0 {
            return (true, j);
        }
    }
    (false, end)
}

/// Distributes `diff` one unit at a time with wrapping fallback scans,
/// continuing from the previously selected index.
pub(crate) fn adjust_remainder_slots(
    f: &mut [i32],
    flags: &[bool],
    start: usize,
    end: usize,
    diff: i32,
) {
    if diff == 0 || start >= end {
        return;
    }
    let delta = if diff > 0 { 1 } else { -1 };
    let count = diff.abs();
    let mut pos: isize = start as isize - 1;
    for _ in 0..count {
        let s1 = (pos + 1).max(0) as usize;
        let (found, idx) = scan_signed_slot(f, flags, s1, end, delta, false);
        let sel = if found {
            idx
        } else {
            let e1 = (pos + 1).max(0) as usize;
            let (f1, i1) = scan_signed_slot(f, flags, start, e1, delta, false);
            if f1 {
                i1
            } else {
                let (f2, i2) = scan_signed_slot(f, flags, s1, end, delta, true);
                if f2 {
                    i2
                } else {
                    let (f3, i3) = scan_signed_slot(f, flags, start, e1, delta, true);
                    if f3 { i3 } else { i2 }
                }
            }
        };
        if sel < f.len() {
            f[sel] += delta;
        }
        pos = sel as isize;
    }
}

/// Distributes `diff` units from `f` toward `tot` across `[start, end)` in
/// water-filling rounds (`per = max(1, diff / count)`).
pub(crate) fn distribute_length_budget(
    f: &mut [i32],
    tot: &[i32],
    start: usize,
    end: usize,
    diff: i32,
) {
    let mut rem = diff;
    while rem > 0 {
        let mut count = 0i32;
        for j in start..end {
            if tot[j] - f[j] > 0 {
                count += 1;
            }
        }
        if count == 0 {
            break;
        }
        let per = (rem / count).max(1);
        for j in start..end {
            if rem == 0 {
                break;
            }
            let deficit = tot[j] - f[j];
            if deficit > 0 {
                let give = per.min(deficit);
                f[j] += give;
                rem -= give;
            }
        }
    }
}

/// Splits allocation for `UnvoicedFricatives` when `L1 >= L2`.
/// All arithmetic uses f32 precision, with the square root computed via f64.
pub(crate) fn split_unvoiced_fricative_lengths(a2: i32, b: i32, c: i32) -> (i32, i32) {
    if b <= c || c <= 0 {
        return (0, 0);
    }
    let quarter = 0.25f32;
    let three_quarters = 0.75f32;
    let half = 0.5f32;
    let two = 2.0f32;
    let one = 1.0f32;
    let zero = 0.0f32;
    let c_f = c as f32;
    let mut v_value = b as f32;
    v_value = v_value / c_f;
    v_value = v_value * c_f;
    let mut u_value = c_f - one;
    v_value = v_value - one;
    u_value = u_value * half;
    v_value = v_value * half;
    let u = u_value;
    let v = v_value;
    let mut u_scaled = u * quarter;
    let quarter_u = u * quarter;
    let v_minus_u = v - u;
    let v_minus_quarter_u = v - u_scaled;
    u_scaled = u * three_quarters;
    let mut q_term = v_minus_u / v_minus_quarter_u;
    let q = q_term;
    let mut neg_q_slope = q;
    q_term = one - q;
    neg_q_slope = neg_q_slope / u_scaled;
    u_scaled = u_scaled * q;
    let mut neg_complement_slope = q_term / v_minus_u;
    neg_q_slope = -neg_q_slope;
    neg_complement_slope = -neg_complement_slope;
    let scaled_span = u_scaled;
    u_scaled = u_scaled * half;
    let saved_q_slope = neg_q_slope;
    let mut complement_slope = neg_complement_slope;
    let branch_threshold = u - u_scaled;
    let mut flag = false;
    let mut split_value = (a2 as f32) - half;
    if split_value > u {
        let d = split_value - u;
        split_value = u;
        flag = true;
        split_value = split_value - d;
    }
    if !(quarter_u >= split_value) {
        if !(branch_threshold >= split_value) {
            // Branch B: near the L1/L2 boundary.
            if u < split_value {
                split_value = u;
            } else {
                let mut slope_product = neg_complement_slope * u;
                let mut quad_term = u;
                let q_offset = q_term - slope_product;
                let q_offset_copy = q_offset;
                // Square of quad_term.
                let u_squared = quad_term * quad_term;
                slope_product = complement_slope;
                quad_term = slope_product * half;
                let doubled_slope = slope_product * two;
                quad_term = quad_term * u_squared;
                let q_u_product = q * u;
                let mut discriminant = q_offset * q_offset;
                quad_term = quad_term + q_u_product;
                let half_scaled_span = scaled_span * half;
                quad_term = quad_term - half_scaled_span;
                quad_term = quad_term - split_value;
                quad_term = quad_term * doubled_slope;
                discriminant = discriminant - quad_term;
                if discriminant > zero {
                    let sqrt_disc = (discriminant as f64).sqrt() as f32;
                    split_value = sqrt_disc - q_offset_copy;
                    split_value = split_value / complement_slope;
                } else {
                    split_value = u;
                }
            }
        } else {
            // Branch A.
            let mut slope_product = neg_q_slope * quarter_u;
            let intercept = one - slope_product;
            complement_slope = intercept;
            // Square the quarter-width value.
            let quarter_u_squared = quarter_u * quarter_u;
            let u_squared = quarter_u_squared;
            let mut discriminant = intercept * intercept;
            let mut quad_term = neg_q_slope * half;
            slope_product = neg_q_slope * two;
            quad_term = quad_term * u_squared;
            quad_term = quad_term - split_value;
            quad_term = quad_term * slope_product;
            discriminant = discriminant - quad_term;
            if discriminant > zero {
                let sqrt_disc = (discriminant as f64).sqrt() as f32;
                split_value = sqrt_disc - complement_slope;
                split_value = split_value / saved_q_slope;
            } else {
                split_value = branch_threshold;
            }
        }
    }
    if flag {
        let reflected_value = v - split_value;
        split_value = reflected_value + v;
    }
    let ceil_part = (split_value as f64).ceil() as f32;
    if !(ceil_part > ((a2 - 1) as f32)) {
        return (0, 0);
    }
    if (b as f32) < ceil_part {
        return (0, 0);
    }
    let ceil_part_i32 = ceil_part as i32;
    (ceil_part_i32, b - ceil_part_i32)
}

/// Rebalances shared boundary lengths between contiguous phoneme runs.
pub(crate) fn rebalance_boundary_lengths(bank: &DdiBank, f: &mut [i32], recs: &[NRec]) {
    let n = recs.len();
    if n < 2 {
        return;
    }
    for i in 1..n {
        let Some(prev_dst) = recs[i - 1].key.get(1) else {
            continue;
        };
        let Some(cur_src) = recs[i].key.get(0) else {
            continue;
        };
        let prev_src = recs[i - 1].key.get(0).map(|s| s.as_str()).unwrap_or("");
        if prev_dst != cur_src {
            continue;
        }
        let a5_idx = 2 * i - 1;
        let a4_idx = 2 * i;
        let sum = f[a5_idx] + f[a4_idx];
        let fa_prev = recs[i - 1].fa;
        let fa_cur = recs[i].fa;
        let l2 = (fa_prev[5] - fa_prev[4]).max(0);
        let l1 = (fa_cur[1] - fa_cur[0]).max(0);
        if sum <= l1 + l2 {
            continue;
        }
        match phoneme_cat(bank, prev_dst) {
            1 => {
                f[a5_idx] = l2;
                f[a4_idx] = sum - l2;
            }
            2 => {
                f[a5_idx] = sum - l1;
                f[a4_idx] = l1;
            }
            3 => {
                if l1 < l2 {
                    f[a5_idx] = l2;
                    f[a4_idx] = sum - l2;
                } else {
                    let (o0, o1) = split_unvoiced_fricative_lengths(l2, sum, l1 + l2);
                    if o0 > 0 && o1 > 0 {
                        f[a5_idx] = o0;
                        f[a4_idx] = o1;
                    }
                }
            }
            4 => {
                // Selects the boundary split width. Boundaries into `w`
                // normally use `l1`, except after `o`, which uses the smaller
                // of the two widths (`l2` when `l1 > l2`).
                let use_l1 = if prev_dst == "w" {
                    l1 != l2 && !(prev_src == "o" && l1 > l2)
                } else {
                    false
                };
                if use_l1 {
                    f[a5_idx] = sum - l1;
                    f[a4_idx] = l1;
                } else {
                    f[a5_idx] = l2;
                    f[a4_idx] = sum - l2;
                }
            }
            _ => {}
        }
    }
}

/// Checks adjacency between two state records. Two records are adjacent
/// when they represent consecutive slots from the same source. Transition
/// records in the planner almost always have distinct sources.
pub(crate) fn records_are_adjacent(a: &NRec, b: &NRec) -> bool {
    // The frame-source identity is not stored explicitly; identical
    // transition keys with the same frame alignment and pitch are treated as
    // the same source.
    a.key == b.key && a.fa == b.fa && (a.pitch - b.pitch).abs() < 1e-4
}

/// Counts non-adjacent boundary penalties (`+10.0` each) for a state range.
pub(crate) fn adjacency_penalty(
    recs: &[NRec],
    range_start: usize,
    range_end: usize,
    prev_neighbor_count: Option<usize>,
    next_neighbor_count: Option<usize>,
) -> f32 {
    let n = recs.len();
    let start = range_start / 2;
    let end = (range_end + 1) / 2;
    let mut pen = 0i32;
    for i in start..end {
        // Check boundary before record i.
        if i >= 1 && i < n {
            if !records_are_adjacent(&recs[i - 1], &recs[i]) {
                pen += 10;
            }
        } else if i == 0 {
            if let Some(c) = prev_neighbor_count {
                if c >= 2 {
                    pen += 10;
                }
            }
        }
        // Check boundary after record i.
        if i < n && i + 1 < n {
            if !records_are_adjacent(&recs[i], &recs[i + 1]) {
                pen += 10;
            }
        } else if i + 1 >= n {
            if let Some(c) = next_neighbor_count {
                if c >= 2 {
                    pen += 10;
                }
            }
        }
    }
    pen as f32
}

/// Computes the score of a trial state.
/// `f` is the flat length array (2 elements per record), `pitches` holds the
/// variant pitch for each record, and `[start, end)` is the element range.
/// `block_start..block_end` is the block range.
pub(crate) fn trial_state_score(
    f: &[i32],
    pitches: &[f32],
    range_start: usize,
    range_end: usize,
    block_start: i64,
    block_end: i64,
    pc: &[f32],
    lc: &[f32],
    adj_pen: f32,
) -> f32 {
    let n = pitches.len();
    let span = (block_end - block_start).max(0);
    let mut sum_range = 0i64;
    for j in range_start..range_end.min(f.len()) {
        if f[j] > 0 {
            sum_range += f[j] as i64;
        }
    }
    let gap = (span - sum_range).max(0);
    let mut cursor = block_start;
    let mut pitch_sum = 0.0f64;
    let mut level_sum = 0.0f64;
    for j in range_start..range_end {
        if j == 2 {
            cursor += gap;
        }
        let len = if j < f.len() { f[j].max(0) as i64 } else { 0 };
        if len <= 0 {
            continue;
        }
        let rec_idx = j / 2;
        let vp = pitches.get(rec_idx).copied().unwrap_or(0.0) as f64;
        let a = cursor.max(0) as usize;
        let b = (cursor + len).max(0) as usize;
        let mut sum = 0.0f64;
        let mut cnt = 0i64;
        for bb in a..b.min(pc.len()) {
            let x = pc[bb];
            if x.is_finite() {
                sum += x as f64;
                cnt += 1;
            }
        }
        if cnt > 0 {
            let avg = (sum / cnt as f64) as f32 as f64;
            if vp <= -1.0e30 {
                pitch_sum += 10000.0;
            } else {
                let perr = if avg < vp {
                    vp - avg
                } else {
                    (avg - vp) * 0.85
                };
                pitch_sum += perr * len as f64;
            }
        } else {
            pitch_sum += 10000.0;
        }
        if !lc.is_empty() {
            let mut lsum = 0.0f64;
            let mut lcnt = 0i64;
            for bb in a..b.min(lc.len()) {
                let x = lc[bb];
                if x.is_finite() {
                    lsum += x as f64;
                    lcnt += 1;
                }
            }
            if lcnt > 0 {
                let lavg = (lsum / lcnt as f64) as f32 as f64;
                level_sum += (lavg - 0.6).abs() * len as f64;
            }
        }
        cursor += len;
    }
    let denom = span - gap;
    let mut f0 = if denom > 0 {
        0.0025 * (pitch_sum / denom as f64)
    } else {
        0.0
    };
    // Boundary pitch term: boundaries between adjacent records in the range.
    let start_rec = range_start / 2;
    let end_rec = (range_end + 1) / 2;
    let mut bsum = 0.0f64;
    let mut bw = 0.0f64;
    for i in start_rec..end_rec {
        if i == 0 || i >= n {
            continue;
        }
        let w0 = if 2 * i - 1 < f.len() {
            f[2 * i - 1].max(0)
        } else {
            0
        };
        let w1 = if 2 * i < f.len() { f[2 * i].max(0) } else { 0 };
        let w = (w0 + w1) as f64;
        if w <= 0.0 {
            continue;
        }
        let p0 = pitches[i - 1] as f64;
        let p1 = pitches[i] as f64;
        let d = if p0 <= -1.0e30 || p1 <= -1.0e30 {
            10000.0
        } else {
            (p0 - p1).abs()
        };
        bsum += d * w;
        bw += w;
    }
    if bw > 0.0 {
        f0 += 0.0025 * (bsum / bw) * (1.0 / 6.0);
    }
    if denom > 0 {
        f0 += (1.0 / 6.0) * (level_sum / denom as f64);
    }
    f0 += adj_pen as f64;
    f0 as f32
}

/// Computes the score for reset trials: the cursor is anchored to the end
/// when requested, the gap is added at the special index, and the denominator
/// is `span - gap`.
pub(crate) fn trial_reset_state_score(
    f: &[i32],
    pitches: &[f32],
    range_start: usize,
    range_end: usize,
    block_start: i64,
    block_end: i64,
    pc: &[f32],
    lc: &[f32],
    adj_pen: f32,
    anchor_end: bool,
    gap: i32,
    gap_idx: usize,
) -> f32 {
    let n = pitches.len();
    let span = (block_end - block_start).max(0);
    let mut sum_range = 0i64;
    for j in range_start..range_end.min(f.len()) {
        if f[j] > 0 {
            sum_range += f[j] as i64;
        }
    }
    let mut cursor = if anchor_end {
        block_start + (span - sum_range).max(0)
    } else {
        block_start
    };
    let mut pitch_sum = 0.0f64;
    let mut level_sum = 0.0f64;
    for j in range_start..range_end {
        if j == gap_idx {
            cursor += gap as i64;
        }
        let len = if j < f.len() { f[j].max(0) as i64 } else { 0 };
        if len <= 0 {
            continue;
        }
        let rec_idx = j / 2;
        let vp = pitches.get(rec_idx).copied().unwrap_or(0.0) as f64;
        let a = cursor.max(0) as usize;
        let b = (cursor + len).max(0) as usize;
        let mut sum = 0.0f64;
        let mut cnt = 0i64;
        for bb in a..b.min(pc.len()) {
            let x = pc[bb];
            if x.is_finite() {
                sum += x as f64;
                cnt += 1;
            }
        }
        if cnt > 0 {
            let avg = (sum / cnt as f64) as f32 as f64;
            if vp <= -1.0e30 {
                pitch_sum += 10000.0;
            } else {
                let perr = if avg < vp {
                    vp - avg
                } else {
                    (avg - vp) * 0.85
                };
                pitch_sum += perr * len as f64;
            }
        } else {
            pitch_sum += 10000.0;
        }
        if !lc.is_empty() {
            let mut lsum = 0.0f64;
            let mut lcnt = 0i64;
            for bb in a..b.min(lc.len()) {
                let x = lc[bb];
                if x.is_finite() {
                    lsum += x as f64;
                    lcnt += 1;
                }
            }
            if lcnt > 0 {
                let lavg = (lsum / lcnt as f64) as f32 as f64;
                level_sum += (lavg - 0.6).abs() * len as f64;
            }
        }
        cursor += len;
    }
    let denom = span - gap as i64;
    let mut f0 = if denom > 0 {
        0.0025 * (pitch_sum / denom as f64)
    } else {
        0.0
    };
    let start_rec = range_start / 2;
    let end_rec = (range_end + 1) / 2;
    let mut bsum = 0.0f64;
    let mut bw = 0.0f64;
    for i in start_rec..end_rec {
        if i == 0 || i >= n {
            continue;
        }
        let w0 = if 2 * i - 1 < f.len() {
            f[2 * i - 1].max(0)
        } else {
            0
        };
        let w1 = if 2 * i < f.len() { f[2 * i].max(0) } else { 0 };
        let w = (w0 + w1) as f64;
        if w <= 0.0 {
            continue;
        }
        let p0 = pitches[i - 1] as f64;
        let p1 = pitches[i] as f64;
        let d = if p0 <= -1.0e30 || p1 <= -1.0e30 {
            10000.0
        } else {
            (p0 - p1).abs()
        };
        bsum += d * w;
        bw += w;
    }
    if bw > 0.0 {
        f0 += 0.0025 * (bsum / bw) * (1.0 / 6.0);
    }
    if denom > 0 {
        f0 += (1.0 / 6.0) * (level_sum / denom as f64);
    }
    f0 += adj_pen as f64;
    f0 as f32
}

pub(crate) struct PhraseEvent {
    pub(crate) key: Vec<String>,
    pub(crate) mode: SegMode,
    pub(crate) start: i64,
    pub(crate) end: i64,
    pub(crate) note_idx: usize,
    pub(crate) split_len: i32,
    pub(crate) lead_scale: f32,
    pub(crate) tail_scale: f32,
    pub(crate) special_lead: bool,
    pub(crate) special_tail: bool,
    pub(crate) args: [i32; 4],
    pub(crate) var_pitch: f32,
    pub(crate) sta_off: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct PairInfo {
    pub(crate) lead_len: i32,
    pub(crate) tail_len: i32,
    pub(crate) lead_scale: f32,
    pub(crate) tail_scale: f32,
    pub(crate) special_lead: bool,
    pub(crate) special_tail: bool,
    pub(crate) args: [i32; 4],
}

pub(crate) fn fa_g0_span(fa: [i32; 8]) -> i32 {
    fa[1] - fa[0]
}

pub(crate) fn fa_g1_span(fa: [i32; 8]) -> i32 {
    fa[5] - fa[4]
}

pub(crate) fn calc_boundary_flags(recs: &[NRec], f: &[i32], idx: usize) -> [i32; 4] {
    let mut a10 = -1i32;
    let mut a12 = -1i32;
    let mut a11 = -1i32;
    let mut a13 = -1i32;
    let cur_fa = recs[idx].fa;
    if idx > 0 {
        let cur_a4 = f.get(2 * idx).copied().unwrap_or(0);
        let prev_a5 = f.get(2 * idx - 1).copied().unwrap_or(-1);
        a10 = fa_g1_span(recs[idx - 1].fa) + fa_g0_span(cur_fa);
        a12 = prev_a5 + cur_a4;
    } else if f.get(2 * idx).copied().unwrap_or(0) > 0 {
        // first record: previous boundary starts from the state's initial half
        let cur_a4 = f[2 * idx];
        a10 = fa_g0_span(cur_fa);
        a12 = cur_a4;
    }
    if idx + 1 < recs.len() {
        let cur_a5 = f.get(2 * idx + 1).copied().unwrap_or(-1);
        let next_a4 = f.get(2 * idx + 2).copied().unwrap_or(0);
        a11 = fa_g1_span(cur_fa) + fa_g0_span(recs[idx + 1].fa);
        a13 = cur_a5 + next_a4;
    }
    [a10, a11, a12, a13]
}

pub(crate) fn state_factor_pair(
    bank: &DdiBank,
    first_phoneme: &str,
    idx: usize,
    scaled: bool,
) -> (f32, f32) {
    let f = if scaled {
        1.0
    } else {
        1.0 - category_factor(bank, first_phoneme)
    };
    let lead_scale = if idx == 1 { f } else { 1.0 };
    let tail_scale = if idx == 0 { f } else { 1.0 };
    (lead_scale, tail_scale)
}

/// State half factors use the same opening-dependent factor `F` as
/// `state_triples` (`1 - (1 - opening^2) * category_factor`).
pub(crate) fn state_factor_pair_opening(
    bank: &DdiBank,
    first_phoneme: &str,
    idx: usize,
    opening: f32,
) -> (f32, f32) {
    let p = opening * opening;
    let f = 1.0 - (1.0 - p) * category_factor(bank, first_phoneme);
    let lead_scale = if idx == 1 { f } else { 1.0 };
    let tail_scale = if idx == 0 { f } else { 1.0 };
    (lead_scale, tail_scale)
}

pub(crate) fn pair_info(
    lead_len: i32,
    tail_len: i32,
    lead_scale: f32,
    tail_scale: f32,
    args: [i32; 4],
) -> PairInfo {
    let special_lead = args[0] > 0 && args[0] < args[2];
    let special_tail = args[1] > 0 && args[1] < args[3];
    PairInfo {
        lead_len,
        tail_len,
        lead_scale,
        tail_scale,
        special_lead,
        special_tail,
        args,
    }
}

#[derive(Clone)]
pub(crate) struct NRec {
    pub(crate) tid: usize,
    pub(crate) key: Vec<String>,
    pub(crate) fa: [i32; 8],
    pub(crate) pitch: f32,
}

pub(crate) struct StateSim {
    pub(crate) recs: Vec<NRec>,
    pub(crate) f: Vec<i32>,
    pub(crate) lead_len_0: i32,
}

pub(crate) fn flags_for_recs(bank: &DdiBank, recs: &[NRec]) -> Vec<bool> {
    let mut flags = vec![false; 2 * recs.len()];
    for (i, r) in recs.iter().enumerate() {
        let src = r.key.get(0).map(|s| s.as_str()).unwrap_or("");
        let dst = r.key.get(1).map(|s| s.as_str()).unwrap_or("");
        flags[2 * i] = stretch_flag0(bank, src);
        flags[2 * i + 1] = stretch_flag0(bank, dst);
    }
    flags
}

pub(crate) fn simulate_cont_pairs(
    bank: &DdiBank,
    prev: &StateSim,
    prev_sb: u32,
    note: &PlanNote,
    appended: &[(Vec<String>, [i32; 8], f32)],
    tail_key: &[String],
    tail_fa: [i32; 8],
    tail_pitch: f32,
    keep_prev_full: bool,
    trial_scale: bool,
) -> (Vec<(i32, i32)>, f32, f32, (i32, i32), Vec<i32>, Vec<f32>) {
    let mut p_recs: Vec<NRec> = if keep_prev_full {
        prev.recs.clone()
    } else {
        prev.recs[..prev.recs.len() - 1].to_vec()
    };
    let base = p_recs.len();
    for (i, (key, fa, pitch)) in appended.iter().enumerate() {
        p_recs.push(NRec {
            tid: i,
            key: key.clone(),
            fa: *fa,
            pitch: *pitch,
        });
    }
    let np = p_recs.len();
    let p_fas: Vec<[i32; 8]> = p_recs.iter().map(|r| r.fa).collect();
    let p_first = p_recs[0].key[0].clone();
    let first_scaled_index = if np >= 3 {
        Some((2 * np - 3) as i32)
    } else {
        None
    };
    let lead_len = if np >= 3 { 1.0 } else { 0.5 };
    let (raw, tot, dif) = state_triples(
        bank,
        &p_fas,
        &p_first,
        if trial_scale { 1.0 } else { 0.0 },
        if trial_scale {
            None
        } else {
            first_scaled_index
        },
        if trial_scale { 0.5 } else { lead_len },
    );
    let flags = flags_for_recs(bank, &p_recs);
    let budget_p = (note.sb as i64 - prev_sb as i64).max(0) as i32;
    let (mut pf, pf_out1) = if trial_scale {
        let st = if 2 * np - 1 > 2 { 2 } else { 2 * base };
        let (mut v, o1) =
            allocate_interior_lengths_out_range(&raw, &tot, &dif, &flags, budget_p, st, 2 * np - 1);
        // Trial states inherit prior length entries outside the allocated range.
        for k in 0..st.min(v.len()) {
            if k < prev.f.len() {
                v[k] = prev.f[k];
            }
        }
        (v, o1)
    } else {
        let (mut v, o1) = allocate_interior_lengths_out(&raw, &tot, &dif, &flags, budget_p);
        rebalance_boundary_lengths(bank, &mut v, &p_recs);
        (v, o1)
    };
    pf[0] = prev.lead_len_0;
    let mut res = vec![(0i32, 0i32); appended.len()];
    for a in 0..appended.len().saturating_sub(1) {
        let idx = base + a;
        res[a] = (pf[2 * idx], pf[2 * idx + 1]);
    }
    let (last_key, last_fa, _last_pitch0) = appended.last().unwrap().clone();
    let last_pitch = appended.last().unwrap().2;
    let c_recs = vec![
        NRec {
            tid: 0,
            key: last_key.clone(),
            fa: last_fa,
            pitch: last_pitch,
        },
        NRec {
            tid: 1,
            key: tail_key.to_vec(),
            fa: tail_fa,
            pitch: tail_pitch,
        },
    ];
    let c_fas: Vec<[i32; 8]> = c_recs.iter().map(|r| r.fa).collect();
    let c_first = last_key[0].clone();
    let (craw, ctot, cdif) = state_triples(
        bank,
        &c_fas,
        &c_first,
        if trial_scale { 1.0 } else { 0.0 },
        None,
        0.5,
    );
    let cflags = flags_for_recs(bank, &c_recs);
    let budget_c = note.eb.saturating_sub(note.sb) as i32;
    let (mut cf, cf_out1) = allocate_interior_lengths_out(&craw, &ctot, &cdif, &cflags, budget_c);
    if !trial_scale {
        rebalance_boundary_lengths(bank, &mut cf, &c_recs);
    }
    let c_a4_0 = pf[2 * (np - 1)];
    let cn = c_recs.len();
    cf[0] = c_a4_0;
    cf[2 * cn - 1] = craw[2 * cn - 1];
    res[appended.len() - 1] = (cf[0], cf[1]);
    let tail_pair = (cf[2], cf[3]);
    let p_pitches: Vec<f32> = p_recs.iter().map(|r| r.pitch).collect();
    (res, pf_out1, cf_out1, tail_pair, pf, p_pitches)
}
