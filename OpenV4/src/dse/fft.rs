//! Four-lane vector helpers and the FFT kernel built on them.
//!
//! Each four-lane operation works independently on its `f32` lanes with
//! ordinary IEEE-754 single rounding, so a `[f32; 4]` value and the helpers
//! below reproduce the kernel's arithmetic without intrinsics.

pub type V4 = [f32; 4];

#[inline]
pub fn addps(a: V4, b: V4) -> V4 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

#[inline]
pub fn subps(a: V4, b: V4) -> V4 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}

#[inline]
pub fn mulps(a: V4, b: V4) -> V4 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

#[inline]
pub fn xorps(a: V4, b: V4) -> V4 {
    let f = |x: f32, y: f32| f32::from_bits(x.to_bits() ^ y.to_bits());
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3])]
}

/// Lane shuffle: lanes 0/1 come from `a`, lanes 2/3 come from `b`, selected
/// by two bits each in `imm`.
#[inline]
pub fn shufps(a: V4, b: V4, imm: u8) -> V4 {
    [
        a[(imm & 3) as usize],
        a[((imm >> 2) & 3) as usize],
        b[((imm >> 4) & 3) as usize],
        b[((imm >> 6) & 3) as usize],
    ]
}

/// Combine the low half of `a` with the low half of `b`.
#[inline]
pub fn movlhps(a: V4, b: V4) -> V4 {
    [a[0], a[1], b[0], b[1]]
}

/// Move the high half of `b` into the low half while keeping the high half
/// of `a`.
#[inline]
pub fn movhlps(a: V4, b: V4) -> V4 {
    [b[2], b[3], a[2], a[3]]
}

/// Alternating sign mask: `[-0.0, 0.0, -0.0, 0.0]`.
pub const SIGN_MASK_40: V4 = [
    f32::from_bits(0x8000_0000),
    0.0,
    f32::from_bits(0x8000_0000),
    0.0,
];

/// Result group of one radix-4 butterfly block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radix4Group {
    pub d0: V4,
    pub d1: V4,
    pub mid0: V4,
    pub mid1: V4,
}

/// Apply one radix-4 butterfly (the first and second half of the loop body).
/// `inv` swaps the `t`/`u` add/sub signs for the inverse transform.
pub fn radix4_sse_group_dir(x0: V4, x1: V4, x2: V4, x3: V4, inv: bool) -> Radix4Group {
    let a = addps(x0, x1);
    let b = subps(x0, x1);
    let c = addps(x2, x3);
    let d = subps(x2, x3);
    let b = shufps(b, b, 0xb1);
    let d = xorps(d, SIGN_MASK_40);
    let o0 = addps(a, c);
    let o1 = subps(a, c);
    let (t, u) = if inv {
        (subps(b, d), addps(b, d))
    } else {
        (addps(b, d), subps(b, d))
    };
    let p = movlhps(o0, t);
    let q = movlhps(o1, u);
    let mid0 = movhlps(t, o0);
    let mid1 = movhlps(u, o1);
    Radix4Group {
        d0: shufps(p, q, 0xcc),
        d1: shufps(p, q, 0x99),
        mid0,
        mid1,
    }
}

pub fn radix4_sse_group(x0: V4, x1: V4, x2: V4, x3: V4) -> Radix4Group {
    radix4_sse_group_dir(x0, x1, x2, x3, false)
}

/// First radix-4 half-block: returns the two direct-output vectors.
pub fn radix4_sse_half(x0: V4, x1: V4, x2: V4, x3: V4) -> (V4, V4) {
    let g = radix4_sse_group(x0, x1, x2, x3);
    (g.d0, g.d1)
}

/// Cross outputs of a radix-4 group, used alongside the direct outputs.
pub fn radix4_sse_cross(g: Radix4Group) -> (V4, V4) {
    (shufps(g.mid0, g.mid1, 0xcc), shufps(g.mid0, g.mid1, 0x99))
}

/// One complete loop-body iteration: two radix-4 groups (offset pattern
/// `0,4,2,6` and `1,5,3,7` times the stage stride), returning the eight
/// 16-byte vectors in output order: four direct outputs followed by the four
/// cross outputs.
pub fn radix4_sse_block_dir(x: [V4; 8], inv: bool) -> [V4; 8] {
    let g1 = radix4_sse_group_dir(x[0], x[1], x[2], x[3], inv);
    let g2 = radix4_sse_group_dir(x[4], x[5], x[6], x[7], inv);
    let (c1a, c1b) = radix4_sse_cross(g1);
    let (c2a, c2b) = radix4_sse_cross(g2);
    [g1.d0, g1.d1, g2.d0, g2.d1, c1a, c1b, c2a, c2b]
}

pub fn radix4_sse_block(x: [V4; 8]) -> [V4; 8] {
    radix4_sse_block_dir(x, false)
}

/// Variant for large stages: both groups use the same four offsets
/// `{0,4,2,6}` times the stage stride, with the second group at `+16` bytes;
/// outputs are stored in direct/cross order at the same offsets.
pub fn radix4_sse_block_large_dir(x: [V4; 8], inv: bool) -> [V4; 8] {
    let g1 = radix4_sse_group_dir(x[0], x[1], x[2], x[3], inv);
    let g2 = radix4_sse_group_dir(x[4], x[5], x[6], x[7], inv);
    let (c1a, c1b) = radix4_sse_cross(g1);
    let (c2a, c2b) = radix4_sse_cross(g2);
    [g1.d0, g1.d1, c1a, c1b, g2.d0, g2.d1, c2a, c2b]
}

pub fn radix4_sse_block_large(x: [V4; 8]) -> [V4; 8] {
    radix4_sse_block_large_dir(x, false)
}

/// Driver variant for large stages: advances the output offset by 32 bytes,
/// takes the next input offset as `entry * 16`, and reads the permutation at
/// indices `4, 8, ...`.
pub fn radix4_sse_driver_large(
    src: &[f32],
    dst: &mut [f32],
    stage_stride_bytes: usize,
    perm: &[u32],
) -> usize {
    radix4_sse_driver_large_dir(src, dst, stage_stride_bytes, perm, false)
}

pub fn radix4_sse_driver_large_dir(
    src: &[f32],
    dst: &mut [f32],
    stage_stride_bytes: usize,
    perm: &[u32],
    inv: bool,
) -> usize {
    const OFFS: [usize; 4] = [0, 4, 2, 6];
    let mut input_offset_bytes = 0usize;
    let mut output_offset_bytes = 0usize;
    let mut perm_index = 4usize;
    let mut passes = 0usize;
    loop {
        let mut x = [[0f32; 4]; 8];
        for k in 0..4 {
            let off1 = input_offset_bytes + OFFS[k] * stage_stride_bytes;
            let i1 = off1 / 4;
            assert!(i1 + 4 <= src.len());
            x[k].copy_from_slice(&src[i1..i1 + 4]);
            let off2 = off1 + 0x10;
            let i2 = off2 / 4;
            assert!(i2 + 4 <= src.len());
            x[4 + k].copy_from_slice(&src[i2..i2 + 4]);
        }
        let out = radix4_sse_block_large_dir(x, inv);
        let store_offs = [
            0usize,
            0x10,
            4 * stage_stride_bytes,
            4 * stage_stride_bytes + 0x10,
            2 * stage_stride_bytes,
            2 * stage_stride_bytes + 0x10,
            6 * stage_stride_bytes,
            6 * stage_stride_bytes + 0x10,
        ];
        for k in 0..8 {
            let i = (output_offset_bytes + store_offs[k]) / 4;
            assert!(i + 4 <= dst.len());
            dst[i..i + 4].copy_from_slice(&out[k]);
        }
        output_offset_bytes += 0x20;
        passes += 1;
        let entry = *perm.get(perm_index).unwrap_or(&0);
        perm_index += 4;
        input_offset_bytes = entry as usize * 16;
        if input_offset_bytes == 0 {
            break;
        }
    }
    passes
}

/// Split-complex 4-lane vector (SoA: 4 real lanes + 4 imag lanes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C64V4 {
    pub re: V4,
    pub im: V4,
}

#[inline]
fn cmul_dir(a: C64V4, b: C64V4, inv: bool) -> C64V4 {
    // Forward: re = ar*br - ai*bi; im = br*ai + bi*ar.
    // Inverse swaps the add/sub signs, computing a * conj(b).
    if inv {
        C64V4 {
            re: addps(mulps(a.re, b.re), mulps(a.im, b.im)),
            im: subps(mulps(b.re, a.im), mulps(b.im, a.re)),
        }
    } else {
        C64V4 {
            re: subps(mulps(a.re, b.re), mulps(a.im, b.im)),
            im: addps(mulps(b.re, a.im), mulps(b.im, a.re)),
        }
    }
}

/// Twiddle and radix-4 combine for one 128-byte group: inputs A/B/C/D at
/// offsets `0/32/64/96`, twiddles `tc` for C, `tb` for B, `td` for D.
/// Returns the outputs at offsets `0/32/64/96`.
pub fn twiddle_radix4_group(
    a: C64V4,
    b: C64V4,
    c: C64V4,
    d: C64V4,
    tc: C64V4,
    tb: C64V4,
    td: C64V4,
) -> (C64V4, C64V4, C64V4, C64V4) {
    twiddle_radix4_group_dir(a, b, c, d, tc, tb, td, false)
}

pub fn twiddle_radix4_group_dir(
    a: C64V4,
    b: C64V4,
    c: C64V4,
    d: C64V4,
    tc: C64V4,
    tb: C64V4,
    td: C64V4,
    inv: bool,
) -> (C64V4, C64V4, C64V4, C64V4) {
    let p = cmul_dir(c, tc, inv);
    let q = cmul_dir(d, td, inv);
    let r = cmul_dir(b, tb, inv);

    let ar_pr = addps(a.re, r.re);
    let ai_ri = addps(a.im, r.im);
    let pr_qr = addps(p.re, q.re);
    let pi_qi = addps(p.im, q.im);
    let ar_mr = subps(a.re, r.re);
    let ai_mi = subps(a.im, r.im);
    let pr_mqr = subps(p.re, q.re);
    let pi_mqi = subps(p.im, q.im);

    let out0 = C64V4 {
        re: addps(ar_pr, pr_qr),
        im: addps(ai_ri, pi_qi),
    };
    let out64 = C64V4 {
        re: subps(ar_pr, pr_qr),
        im: subps(ai_ri, pi_qi),
    };
    let (out32, out96) = if inv {
        (
            C64V4 {
                re: subps(ar_mr, pi_mqi),
                im: addps(ai_mi, pr_mqr),
            },
            C64V4 {
                re: addps(ar_mr, pi_mqi),
                im: subps(ai_mi, pr_mqr),
            },
        )
    } else {
        (
            C64V4 {
                re: addps(ar_mr, pi_mqi),
                im: subps(ai_mi, pr_mqr),
            },
            C64V4 {
                re: subps(ar_mr, pi_mqi),
                im: addps(ai_mi, pr_mqr),
            },
        )
    };
    (out0, out32, out64, out96)
}

#[inline]
fn read_c64(buf: &[f32], float_off: usize) -> C64V4 {
    let mut re = [0f32; 4];
    let mut im = [0f32; 4];
    re.copy_from_slice(&buf[float_off..float_off + 4]);
    im.copy_from_slice(&buf[float_off + 4..float_off + 8]);
    C64V4 { re, im }
}

#[inline]
fn write_c64(buf: &mut [f32], float_off: usize, v: C64V4) {
    buf[float_off..float_off + 4].copy_from_slice(&v.re);
    buf[float_off + 4..float_off + 8].copy_from_slice(&v.im);
}

/// First-stage loop: in-place twiddle and radix-4 over 256-byte blocks
/// (two 128-byte halves), with one fixed 24-float twiddle set `tw` (tc, tb,
/// td, each as real and imaginary lanes). `len_floats` is the stage span; for
/// N=1024 it is 1024 floats.
pub fn twiddle_stage4_first(
    buf: &mut [f32],
    start_float: usize,
    len_floats: usize,
    tw: &[f32; 24],
) -> usize {
    let tc = C64V4 {
        re: tw[0..4].try_into().unwrap(),
        im: tw[4..8].try_into().unwrap(),
    };
    let tb = C64V4 {
        re: tw[8..12].try_into().unwrap(),
        im: tw[12..16].try_into().unwrap(),
    };
    let td = C64V4 {
        re: tw[16..20].try_into().unwrap(),
        im: tw[20..24].try_into().unwrap(),
    };
    let mut iters = 0usize;
    let mut off = start_float;
    let end = start_float + len_floats;
    while off < end {
        for half in [0usize, 32usize] {
            let h = off + half;
            let a = read_c64(buf, h);
            let b = read_c64(buf, h + 8);
            let c = read_c64(buf, h + 16);
            let d = read_c64(buf, h + 24);
            let (o0, o32, o64, o96) = twiddle_radix4_group(a, b, c, d, tc, tb, td);
            write_c64(buf, h, o0);
            write_c64(buf, h + 8, o32);
            write_c64(buf, h + 16, o64);
            write_c64(buf, h + 24, o96);
        }
        off += 64;
        iters += 1;
    }
    iters
}

/// Permutation-gather driver for standard stages.
///
/// Handles both aligned and unaligned input buffers with the same lane
/// arithmetic.
///
/// * `src`, `dst` are f32 buffers viewed as bytes (byte offset `o` reads
///   `src[o/4 .. o/4+4]`); vectors are 16 bytes.
/// * the stage stride is in bytes (`N/2` for N=1024, i.e. 512).
/// * `perm` is the permutation table: the first read is `perm[4]`, then every
///   4th `u32`; `input_offset_bytes = entry * 8`, and `entry == 0` terminates.
///
/// Returns the number of passes executed.
pub fn radix4_sse_driver(
    src: &[f32],
    dst: &mut [f32],
    stage_stride_bytes: usize,
    perm: &[u32],
) -> usize {
    radix4_sse_driver_dir(src, dst, stage_stride_bytes, perm, false)
}

pub fn radix4_sse_driver_dir(
    src: &[f32],
    dst: &mut [f32],
    stage_stride_bytes: usize,
    perm: &[u32],
    inv: bool,
) -> usize {
    const OFFS: [usize; 8] = [0, 4, 2, 6, 1, 5, 3, 7];
    let mut input_offset_bytes = 0usize;
    let mut output_offset_bytes = 0usize;
    let mut perm_index = 4usize;
    let mut passes = 0usize;
    loop {
        let mut x = [[0f32; 4]; 8];
        for k in 0..8 {
            let off = input_offset_bytes + OFFS[k] * stage_stride_bytes;
            let i = off / 4;
            assert!(
                i + 4 <= src.len(),
                "src out of range at pass {passes} k {k}"
            );
            x[k].copy_from_slice(&src[i..i + 4]);
        }
        let out = radix4_sse_block_dir(x, inv);
        for k in 0..4 {
            let i = (output_offset_bytes + 16 * k) / 4;
            assert!(i + 4 <= dst.len());
            dst[i..i + 4].copy_from_slice(&out[k]);
        }
        for k in 0..4 {
            let i = (output_offset_bytes + 4 * stage_stride_bytes + 16 * k) / 4;
            assert!(i + 4 <= dst.len());
            dst[i..i + 4].copy_from_slice(&out[4 + k]);
        }
        output_offset_bytes += 0x40;
        passes += 1;
        let entry = *perm.get(perm_index).unwrap_or(&0);
        perm_index += 4;
        input_offset_bytes = entry as usize * 8;
        if input_offset_bytes == 0 {
            break;
        }
    }
    passes
}

// ---------------------------------------------------------------------------
// DFTI table generation, complex FFT core, real unpack and the forward real
// wrapper.
// ---------------------------------------------------------------------------

/// Alternating sign mask: `[0.0, -0.0, 0.0, -0.0]`.
pub const SIGN_MASK_BD770: V4 = [0.0, -0.0, 0.0, -0.0];

#[inline]
pub fn addsubps(a: V4, b: V4) -> V4 {
    [a[0] - b[0], a[1] + b[1], a[2] - b[2], a[3] + b[3]]
}

#[inline]
pub fn movsldup(a: V4) -> V4 {
    [a[0], a[0], a[2], a[2]]
}

#[inline]
pub fn movshdup(a: V4) -> V4 {
    [a[1], a[1], a[3], a[3]]
}

#[inline]
fn load16(buf: &[f32], float_off: usize) -> V4 {
    [
        buf[float_off],
        buf[float_off + 1],
        buf[float_off + 2],
        buf[float_off + 3],
    ]
}

#[inline]
fn store16(buf: &mut [f32], float_off: usize, v: V4) {
    buf[float_off..float_off + 4].copy_from_slice(&v);
}

/// Load a pair of 64-bit values and swap their order:
/// `[buf[off+2], buf[off+3], buf[off], buf[off+1]]`.
#[inline]
fn load_pair_lo2hi(buf: &[f32], float_off: usize) -> V4 {
    [
        buf[float_off + 2],
        buf[float_off + 3],
        buf[float_off],
        buf[float_off + 1],
    ]
}

/// Store a vector as two swapped pairs of 64-bit values.
#[inline]
fn store_pair_lo2hi(buf: &mut [f32], float_off: usize, v: V4) {
    buf[float_off + 2] = v[0];
    buf[float_off + 3] = v[1];
    buf[float_off] = v[2];
    buf[float_off + 1] = v[3];
}

/// Interleave a split-complex group (4 lanes) into 8 floats:
/// `[re0, im0, re1, im1, re2, im2, re3, im3]`.
#[inline]
fn write_interleaved(buf: &mut [f32], float_off: usize, v: C64V4) {
    let lo = [v.re[0], v.im[0], v.re[1], v.im[1]];
    let hi = [v.re[2], v.im[2], v.re[3], v.im[3]];
    buf[float_off..float_off + 4].copy_from_slice(&lo);
    buf[float_off + 4..float_off + 8].copy_from_slice(&hi);
}

#[inline]
fn snap_zero(x: f32) -> f32 {
    // The plan tables use exact +0.0 for tiny residues like cos(pi/2).
    if x.abs() < 1e-12 { 0.0 } else { x }
}

fn tw_angle(den: usize, k: usize, mult: usize) -> f64 {
    (2.0 * std::f64::consts::PI * ((k * mult) as f64)) / (den as f64)
}

/// Generate the forward twiddle table for an `m`-point complex FFT
/// (`m = N/2`). Layout: for each radix-4 stage stride `s` (= 4, 16, 64, ...)
/// one 24-float set per 4 lanes: `C=W_{4s}^k`, `B=W_{4s}^{2k}`, `D=W_{4s}^{3k}`
/// (each complex vector `re(4), im(4)`). For odd `log2(m)` the final radix-2
/// stage stores `W_m^k` for `k = 0..m/2-1` in 16-float iterations.
pub fn gen_twiddle_table(m: usize) -> Vec<f32> {
    let mut tw = Vec::new();
    let mut s = 4usize;
    while s <= m / 4 {
        for kb in (0..s).step_by(4) {
            for mult in [1usize, 2, 3] {
                for k in kb..kb + 4 {
                    let a = tw_angle(4 * s, k, mult);
                    tw.push(snap_zero(a.cos() as f32));
                }
                for k in kb..kb + 4 {
                    let a = tw_angle(4 * s, k, mult);
                    tw.push(snap_zero(-(a.sin() as f32)));
                }
            }
        }
        s *= 4;
    }
    let lg = m.trailing_zeros();
    if (lg & 1) == 1 {
        // m = 2 * 4^k: final radix-2 stage twiddles W_m^k.
        for j in 0..(m / 16) {
            let k0 = 8 * j;
            for kk in [k0, k0 + 4] {
                for k in kk..kk + 4 {
                    let a = 2.0 * std::f64::consts::PI * (k as f64) / (m as f64);
                    tw.push(snap_zero(a.cos() as f32));
                }
                for k in kk..kk + 4 {
                    let a = 2.0 * std::f64::consts::PI * (k as f64) / (m as f64);
                    tw.push(snap_zero(-(a.sin() as f32)));
                }
            }
        }
    }
    tw
}

/// Generate the permutation table: `perm[i] = bitrev_L(i) << 1`
/// for `i < 2^L` (`L = log2(N)-3 = log2(m)-2`), with `perm[2^L] = 0`.
pub fn gen_perm_table(n: usize) -> Vec<u32> {
    let lg = n.trailing_zeros();
    let l = (lg - 3) as u32;
    let cnt = 1usize << l;
    let mut perm = Vec::with_capacity(cnt + 1);
    for i in 0..cnt {
        let mut r = 0u32;
        for b in 0..l {
            if (i >> b) & 1 != 0 {
                r |= 1 << (l - 1 - b);
            }
        }
        perm.push(r << 1);
    }
    perm.push(0);
    perm
}

/// Sequence of k for the real half-spectrum twiddle tables: `2, 1, 4, 3, ...`.
fn real_pair_k(j: usize) -> usize {
    let g = j / 2;
    if j & 1 == 0 {
        2 * (g + 1)
    } else {
        2 * (g + 1) - 1
    }
}

/// Generate the first real-unpack table (`M` floats = `M/2` pairs):
/// `(0.5*cos(2*pi*k/N), 0.5 - 0.5*sin(2*pi*k/N))`, k = 2,1,4,3,...
pub fn gen_real1_table(n: usize) -> Vec<f32> {
    let m = n / 2;
    let mut t = Vec::with_capacity(m);
    for j in 0..m / 2 {
        let k = real_pair_k(j);
        let a = 2.0 * std::f64::consts::PI * (k as f64) / (n as f64);
        let c = a.cos() as f32;
        let s = a.sin() as f32;
        t.push(snap_zero(0.5 * c));
        t.push(0.5 - 0.5 * s);
    }
    t
}

/// Generate the second real-unpack table (`M` floats = `M/2` pairs):
/// `(cos(2*pi*k/N), -sin(2*pi*k/N))`, k = 2,1,4,3,...
pub fn gen_real2_table(n: usize) -> Vec<f32> {
    let m = n / 2;
    let mut t = Vec::with_capacity(m);
    for j in 0..m / 2 {
        let k = real_pair_k(j);
        let a = 2.0 * std::f64::consts::PI * (k as f64) / (n as f64);
        t.push(snap_zero(a.cos() as f32));
        t.push(snap_zero(-(a.sin() as f32)));
    }
    t
}

/// Final radix-4 stage: reads split-complex data from workspace `ws` and
/// writes interleaved complex data to `dst`.
fn final_radix4_stage_dir(
    ws: &[f32],
    dst: &mut [f32],
    s_next: usize,
    tw: &[f32],
    tw_off_floats: usize,
    inv: bool,
) {
    let qb = s_next * 8; // bytes per quarter (= s_next complex)
    let qf = qb / 4;
    let iters = s_next / 4;
    let mut tw_f = tw_off_floats;
    let mut off_f = 0usize;
    for _ in 0..iters {
        let a = read_c64(ws, off_f);
        let b = read_c64(ws, off_f + qf);
        let c = read_c64(ws, off_f + 2 * qf);
        let d = read_c64(ws, off_f + 3 * qf);
        let tc = C64V4 {
            re: tw[tw_f..tw_f + 4].try_into().unwrap(),
            im: tw[tw_f + 4..tw_f + 8].try_into().unwrap(),
        };
        let tb = C64V4 {
            re: tw[tw_f + 8..tw_f + 12].try_into().unwrap(),
            im: tw[tw_f + 12..tw_f + 16].try_into().unwrap(),
        };
        let td = C64V4 {
            re: tw[tw_f + 16..tw_f + 20].try_into().unwrap(),
            im: tw[tw_f + 20..tw_f + 24].try_into().unwrap(),
        };
        let (o0, o32, o64, o96) = twiddle_radix4_group_dir(a, b, c, d, tc, tb, td, inv);
        write_interleaved(dst, off_f, o0);
        write_interleaved(dst, off_f + qf, o32);
        write_interleaved(dst, off_f + 2 * qf, o64);
        write_interleaved(dst, off_f + 3 * qf, o96);
        off_f += 8; // advance 32 bytes
        tw_f += 24; // advance 96 bytes
    }
}

/// Final radix-2 stage: combines halves with `W_m^k` twiddles and writes
/// interleaved complex data to `dst`.
fn final_radix2_stage_dir(
    ws: &[f32],
    dst: &mut [f32],
    s_next: usize,
    tw: &[f32],
    tw_off_floats: usize,
    inv: bool,
) {
    let half_f = (s_next * 8) / 4;
    let iters = s_next / 8;
    let mut tw_f = tw_off_floats;
    let mut off_f = 0usize;
    for _ in 0..iters {
        let a = read_c64(ws, off_f);
        let b = read_c64(ws, off_f + 8);
        let c = read_c64(ws, off_f + half_f);
        let d = read_c64(ws, off_f + half_f + 8);
        let tc = C64V4 {
            re: tw[tw_f..tw_f + 4].try_into().unwrap(),
            im: tw[tw_f + 4..tw_f + 8].try_into().unwrap(),
        };
        let td = C64V4 {
            re: tw[tw_f + 8..tw_f + 12].try_into().unwrap(),
            im: tw[tw_f + 12..tw_f + 16].try_into().unwrap(),
        };
        let cp = cmul_dir(c, tc, inv);
        let dp = cmul_dir(d, td, inv);
        let ap = C64V4 {
            re: addps(a.re, cp.re),
            im: addps(a.im, cp.im),
        };
        let am = C64V4 {
            re: subps(a.re, cp.re),
            im: subps(a.im, cp.im),
        };
        let bp = C64V4 {
            re: addps(b.re, dp.re),
            im: addps(b.im, dp.im),
        };
        let bm = C64V4 {
            re: subps(b.re, dp.re),
            im: subps(b.im, dp.im),
        };
        write_interleaved(dst, off_f, ap);
        write_interleaved(dst, off_f + 8, bp);
        write_interleaved(dst, off_f + half_f, am);
        write_interleaved(dst, off_f + half_f + 8, bm);
        off_f += 16;
        tw_f += 16;
    }
}

/// Full forward complex FFT core for an `m`-point complex transform
/// (`m = N/2`, `m >= 16`): gather stage, radix-4 stages, final stage.
/// `src`/`dst` are interleaved complex f32 buffers of `2*m` floats.
pub fn complex_fft_forward(src: &[f32], dst: &mut [f32], m: usize, tw: &[f32], perm: &[u32]) {
    complex_fft_dir(src, dst, m, tw, perm, false);
}

/// Shared complex core for the forward and inverse transforms (the inverse
/// swaps add/sub in twiddles and butterflies).
pub fn complex_fft_dir(
    src: &[f32],
    dst: &mut [f32],
    m: usize,
    tw: &[f32],
    perm: &[u32],
    inv: bool,
) {
    assert!(m >= 16 && m.is_power_of_two());
    assert!(src.len() >= 2 * m && dst.len() >= 2 * m);
    let mut ws = vec![0f32; 2 * m];
    let stage_stride_bytes = m; // stage stride in bytes
    if m >= 0x800 {
        radix4_sse_driver_large_dir(src, &mut ws, stage_stride_bytes, perm, inv);
    } else {
        radix4_sse_driver_dir(src, &mut ws, stage_stride_bytes, perm, inv);
    }
    let mut s_stage = 4usize;
    let mut cnt = m >> 4;
    let mut tw_off = 0usize; // bytes into tw
    loop {
        let s_bytes = s_stage * 8;
        if s_stage == 4 {
            let end_bytes = cnt * 0x80;
            let tw_f = tw_off / 4;
            let mut off_bytes = 0usize;
            while off_bytes < end_bytes {
                for half_bytes in [0usize, 0x80] {
                    let h = (off_bytes + half_bytes) / 4;
                    let a = read_c64(&ws, h);
                    let b = read_c64(&ws, h + 8);
                    let c = read_c64(&ws, h + 16);
                    let d = read_c64(&ws, h + 24);
                    let tc = C64V4 {
                        re: tw[tw_f..tw_f + 4].try_into().unwrap(),
                        im: tw[tw_f + 4..tw_f + 8].try_into().unwrap(),
                    };
                    let tb = C64V4 {
                        re: tw[tw_f + 8..tw_f + 12].try_into().unwrap(),
                        im: tw[tw_f + 12..tw_f + 16].try_into().unwrap(),
                    };
                    let td = C64V4 {
                        re: tw[tw_f + 16..tw_f + 20].try_into().unwrap(),
                        im: tw[tw_f + 20..tw_f + 24].try_into().unwrap(),
                    };
                    let (o0, o32, o64, o96) = twiddle_radix4_group_dir(a, b, c, d, tc, tb, td, inv);
                    write_c64(&mut ws, h, o0);
                    write_c64(&mut ws, h + 8, o32);
                    write_c64(&mut ws, h + 16, o64);
                    write_c64(&mut ws, h + 24, o96);
                }
                off_bytes += 0x100;
            }
            tw_off += 0x60;
        } else {
            let inner_chunks = s_stage / 8;
            let sf = s_bytes / 4;
            let tw_stage_base_f = tw_off / 4;
            for outer in 0..cnt {
                let mut off_f = outer * (4 * sf);
                let mut tw_f = tw_stage_base_f;
                for _chunk in 0..inner_chunks {
                    for g in 0..2 {
                        let base_f = off_f + g * 8;
                        let a = read_c64(&ws, base_f);
                        let b = read_c64(&ws, base_f + sf);
                        let c = read_c64(&ws, base_f + 2 * sf);
                        let d = read_c64(&ws, base_f + 3 * sf);
                        let tf = tw_f + g * 24;
                        let tc = C64V4 {
                            re: tw[tf..tf + 4].try_into().unwrap(),
                            im: tw[tf + 4..tf + 8].try_into().unwrap(),
                        };
                        let tb = C64V4 {
                            re: tw[tf + 8..tf + 12].try_into().unwrap(),
                            im: tw[tf + 12..tf + 16].try_into().unwrap(),
                        };
                        let td = C64V4 {
                            re: tw[tf + 16..tf + 20].try_into().unwrap(),
                            im: tw[tf + 20..tf + 24].try_into().unwrap(),
                        };
                        let (o0, o32, o64, o96) =
                            twiddle_radix4_group_dir(a, b, c, d, tc, tb, td, inv);
                        write_c64(&mut ws, base_f, o0);
                        write_c64(&mut ws, base_f + sf, o32);
                        write_c64(&mut ws, base_f + 2 * sf, o64);
                        write_c64(&mut ws, base_f + 3 * sf, o96);
                    }
                    tw_f += 48;
                    off_f += 16; // 16 floats = 64 bytes
                }
            }
            tw_off += s_stage * 24;
        }
        let s_next = s_stage * 4;
        let cnt_next = cnt >> 2;
        if cnt_next >= 2 {
            s_stage = s_next;
            cnt = cnt_next;
            continue;
        }
        let tw_f = tw_off / 4;
        if cnt_next == 1 {
            final_radix4_stage_dir(&ws, dst, s_next, tw, tw_f, inv);
        } else {
            final_radix2_stage_dir(&ws, dst, s_next, tw, tw_f, inv);
        }
        break;
    }
}

/// Real post-processing: combines `Z[k]`/`Z[M-k]` pairs using the first
/// real-unpack table and writes the half-spectrum back into `data` in place.
pub fn real_unpack_forward(data: &mut [f32], m: usize, real1: &[f32]) {
    let mut low_offset_bytes = 8usize; // byte offsets
    let mut high_offset_bytes = m * 8 - 0x20;
    let mut twiddle_offset_bytes = 0usize;
    let mut processed_count = 0usize;
    while processed_count < m {
        let low_pair = load_pair_lo2hi(data, low_offset_bytes / 4);
        processed_count += 8;
        let high_top_quad = load16(data, (high_offset_bytes + 0x10) / 4);
        let low_pair_copy = low_pair;
        let table_even_dup = movsldup(load16(real1, twiddle_offset_bytes / 4));
        let low_pair_conj = xorps(low_pair, SIGN_MASK_BD770);
        let table_odd_dup = movshdup(load16(real1, twiddle_offset_bytes / 4));
        let table_even_dup_conj = xorps(table_even_dup, SIGN_MASK_BD770);
        let combined_pair = addsubps(low_pair_copy, high_top_quad);
        let high_top_conj = xorps(high_top_quad, SIGN_MASK_BD770);
        let odd_twiddle_product = mulps(table_odd_dup, combined_pair);
        let combined_pair_swapped = shufps(combined_pair, combined_pair, 0xb1);
        let even_twiddle_product = mulps(table_even_dup_conj, combined_pair_swapped);
        let high_first_quad = load16(data, high_offset_bytes / 4);
        let twiddle_total = addps(odd_twiddle_product, even_twiddle_product);
        let next_low_pair = load_pair_lo2hi(data, (low_offset_bytes + 0x10) / 4);
        let low_output = addps(high_top_conj, twiddle_total);
        let high_output = addsubps(low_pair_conj, twiddle_total);
        store_pair_lo2hi(data, low_offset_bytes / 4, low_output);
        let next_low_pair_copy = next_low_pair;
        store16(data, (high_offset_bytes + 0x10) / 4, high_output);
        let next_low_pair_conj = xorps(next_low_pair, SIGN_MASK_BD770);
        let next_table_even_dup = movsldup(load16(real1, (twiddle_offset_bytes + 0x10) / 4));
        let next_combined_pair = addsubps(next_low_pair_copy, high_first_quad);
        let next_table_odd_dup = movshdup(load16(real1, (twiddle_offset_bytes + 0x10) / 4));
        let next_table_even_conj = xorps(next_table_even_dup, SIGN_MASK_BD770);
        let next_odd_twiddle_product = mulps(next_table_odd_dup, next_combined_pair);
        let high_first_conj = xorps(high_first_quad, SIGN_MASK_BD770);
        let next_combined_swapped = shufps(next_combined_pair, next_combined_pair, 0xb1);
        twiddle_offset_bytes += 0x20;
        let next_even_twiddle_product = mulps(next_table_even_conj, next_combined_swapped);
        let next_twiddle_total = addps(next_odd_twiddle_product, next_even_twiddle_product);
        let next_low_output = addps(high_first_conj, next_twiddle_total);
        let next_high_output = addsubps(next_low_pair_conj, next_twiddle_total);
        store_pair_lo2hi(data, (low_offset_bytes + 0x10) / 4, next_low_output);
        low_offset_bytes += 0x20;
        store16(data, high_offset_bytes / 4, next_high_output);
        high_offset_bytes -= 0x20;
    }
}

/// Complete real forward real DFT for power-of-two `n >= 64`: `data[0..n]`
/// real input, `data[0..n+2]` half-spectrum output.
pub fn real_forward_dfti(n: usize, data: &mut [f32]) {
    assert!(n >= 64 && n.is_power_of_two());
    assert!(data.len() >= n + 2);
    let m = n / 2;
    let tw = gen_twiddle_table(m);
    let perm = gen_perm_table(n);
    let real1 = gen_real1_table(n);
    let work: Vec<f32> = data[0..n].to_vec();
    let mut out = vec![0f32; n];
    complex_fft_forward(&work, &mut out, m, &tw, &perm);
    data[0..n].copy_from_slice(&out);
    // Scalar DC step: [Z0.re+Z0.im, Z0.re-Z0.im] -> [X0, X_{n/2}]
    let d0 = data[0];
    let d1 = data[1];
    data[0] = d1 + d0;
    data[1] = d0 - d1;
    real_unpack_forward(data, m, &real1);
    // Move X_{n/2} into the last pair and clear imaginary slots.
    let last = data[1];
    data[n] = last;
    data[n + 1] = 0.0;
    data[1] = 0.0;
}

/// Symmetric real pre-processing for the backward real transform using the
/// second real-unpack table (`real2`). Operates in place on `data` (`2*m`
/// floats).
pub fn real_prep_backward(data: &mut [f32], m: usize, real2: &[f32]) {
    let mut low_read_offset = 2usize;
    let mut low_write_offset = 2usize;
    let mut high_read_offset = m * 2 - 8;
    let mut high_write_offset = m * 2 - 8;
    let mut twiddle_offset = 0usize;
    let mut processed_count = 0usize;
    while processed_count < m {
        let low_pair = load_pair_lo2hi(data, low_read_offset);
        processed_count += 8;
        let high_top_quad = load16(data, high_read_offset + 4);
        let low_pair_copy = low_pair;
        let table_odd_dup = movshdup(load16(real2, twiddle_offset));
        let combined_pair = addsubps(low_pair_copy, high_top_quad);
        let table_even_dup = movsldup(load16(real2, twiddle_offset));
        let high_top_conj = xorps(high_top_quad, SIGN_MASK_BD770);
        let odd_twiddle_product = mulps(table_odd_dup, combined_pair);
        let low_plus_high = addps(low_pair, high_top_conj);
        let combined_pair_swapped = shufps(combined_pair, combined_pair, 0xb1);
        let low_plus_high_copy = low_plus_high;
        let even_twiddle_product = mulps(table_even_dup, combined_pair_swapped);
        let low_plus_high_conj = xorps(low_plus_high, SIGN_MASK_BD770);
        let next_low_pair = load_pair_lo2hi(data, low_read_offset + 4);
        let twiddle_total = addsubps(odd_twiddle_product, even_twiddle_product);
        low_read_offset += 8;
        let high_first_quad = load16(data, high_read_offset);
        high_read_offset -= 8;
        let low_output = addps(low_plus_high_copy, twiddle_total);
        let high_output = addsubps(low_plus_high_conj, twiddle_total);
        store_pair_lo2hi(data, low_write_offset, low_output);
        store16(data, high_write_offset + 4, high_output);
        let next_low_pair_copy = next_low_pair;
        let next_table_odd_dup = movshdup(load16(real2, twiddle_offset + 4));
        let next_combined_pair = addsubps(next_low_pair_copy, high_first_quad);
        let next_table_even_dup = movsldup(load16(real2, twiddle_offset + 4));
        let high_first_conj = xorps(high_first_quad, SIGN_MASK_BD770);
        let next_odd_twiddle_product = mulps(next_table_odd_dup, next_combined_pair);
        let next_low_plus_high = addps(next_low_pair, high_first_conj);
        let next_combined_swapped = shufps(next_combined_pair, next_combined_pair, 0xb1);
        twiddle_offset += 8;
        let next_even_twiddle_product = mulps(next_table_even_dup, next_combined_swapped);
        let next_low_plus_high_copy = next_low_plus_high;
        let next_low_plus_high_conj = xorps(next_low_plus_high, SIGN_MASK_BD770);
        let next_twiddle_total = addsubps(next_odd_twiddle_product, next_even_twiddle_product);
        let next_low_output = addps(next_low_plus_high_copy, next_twiddle_total);
        let next_high_output = addsubps(next_low_plus_high_conj, next_twiddle_total);
        store_pair_lo2hi(data, low_write_offset + 4, next_low_output);
        low_write_offset += 8;
        store16(data, high_write_offset, next_high_output);
        high_write_offset -= 8;
    }
}

/// Complete real backward transform for power-of-two `n >= 64`:
/// `data[0..n+2]` half-spectrum input, `data[0..n]` real output.
pub fn real_backward_dfti(n: usize, data: &mut [f32]) {
    assert!(n >= 64 && n.is_power_of_two());
    assert!(data.len() >= n + 2);
    let m = n / 2;
    let tw = gen_twiddle_table(m);
    let perm = gen_perm_table(n);
    let real2 = gen_real2_table(n);
    // Rearrangement for even N:
    // out[0]=in[0], out[1]=in[N], out[2..N-1]=in[2..N-1].
    let mut buf = vec![0f32; n];
    buf[0] = data[0];
    buf[1] = data[n];
    buf[2..n].copy_from_slice(&data[2..n]);
    // Scalar DC step.
    let d0 = buf[0];
    let d1 = buf[1];
    buf[0] = d0 + d1;
    buf[1] = d0 - d1;
    real_prep_backward(&mut buf, m, &real2);
    let mut out = vec![0f32; n];
    complex_fft_dir(&buf, &mut out, m, &tw, &perm, true);
    data[0..n].copy_from_slice(&out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix4_sse_half_matches_assembly_lanes() {
        let z = [0.0f32; 4];
        let (d0, d1) = radix4_sse_half([1.0, 2.0, 3.0, 4.0], z, z, z);
        assert_eq!(d0, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(d1, [2.0, 2.0, 2.0, 2.0]);
        let (e0, e1) = radix4_sse_half([1.0, 0.0, 0.0, 0.0], z, [0.0, 1.0, 0.0, 0.0], z);
        assert_eq!(e0, [1.0, 2.0, 1.0, 0.0]);
        assert_eq!(e1, [1.0, 0.0, -1.0, 0.0]);
        let g = radix4_sse_group([1.0, 2.0, 3.0, 4.0], z, z, z);
        assert_eq!(g.mid0, [3.0, 4.0, 4.0, 3.0]);
        assert_eq!(g.mid1, [3.0, 4.0, 4.0, 3.0]);
        let (c0, c1) = radix4_sse_cross(g);
        assert_eq!(c0, [3.0, 3.0, 3.0, 3.0]);
        assert_eq!(c1, [4.0, 4.0, 4.0, 4.0]);
        let out = radix4_sse_block([[1.0, 2.0, 3.0, 4.0], z, z, z, z, z, z, z]);
        assert_eq!(out[0], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(out[1], [2.0, 2.0, 2.0, 2.0]);
        assert_eq!(out[2], z);
        assert_eq!(out[3], z);
        assert_eq!(out[4], [3.0, 3.0, 3.0, 3.0]);
        assert_eq!(out[5], [4.0, 4.0, 4.0, 4.0]);
        assert_eq!(out[6], z);
        assert_eq!(out[7], z);
        let mut src = vec![0f32; 1024];
        src[0..4].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]);
        let mut dst = vec![0f32; 1024];
        let perm = [0u32; 5];
        let passes = radix4_sse_driver(&src, &mut dst, 512, &perm);
        assert_eq!(passes, 1);
        assert_eq!(&dst[0..4], &[1.0, 1.0, 1.0, 1.0]);
        assert_eq!(&dst[4..8], &[2.0, 2.0, 2.0, 2.0]);
        assert_eq!(&dst[512..516], &[3.0, 3.0, 3.0, 3.0]);
        assert_eq!(&dst[516..520], &[4.0, 4.0, 4.0, 4.0]);
        let mut srcl = vec![0f32; 4096];
        srcl[0..4].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]);
        let mut dstl = vec![0f32; 4096];
        let pl = radix4_sse_driver_large(&srcl, &mut dstl, 0x800, &perm);
        assert_eq!(pl, 1);
        assert_eq!(&dstl[0..4], &[1.0, 1.0, 1.0, 1.0]);
        assert_eq!(&dstl[4..8], &[2.0, 2.0, 2.0, 2.0]);
        assert_eq!(&dstl[2048..2052], &[3.0, 3.0, 3.0, 3.0]);
        assert_eq!(&dstl[2052..2056], &[4.0, 4.0, 4.0, 4.0]);
    }

    #[test]
    fn twiddle_radix4_group_matches_trace() {
        let one = C64V4 {
            re: [1.0, 1.0, 1.0, 1.0],
            im: [0.0; 4],
        };
        let zero = C64V4 {
            re: [0.0; 4],
            im: [0.0; 4],
        };
        let a = C64V4 {
            re: [1.0, 0.0, 0.0, 0.0],
            im: [0.0; 4],
        };
        let b = C64V4 {
            re: [2.0, 0.0, 0.0, 0.0],
            im: [0.0; 4],
        };
        let c = C64V4 {
            re: [3.0, 0.0, 0.0, 0.0],
            im: [0.0; 4],
        };
        let d = C64V4 {
            re: [4.0, 0.0, 0.0, 0.0],
            im: [0.0; 4],
        };
        let (o0, o32, o64, o96) = twiddle_radix4_group(a, b, c, d, one, one, one);
        assert_eq!(o0.re[0], 10.0);
        assert_eq!(o0.im[0], 0.0);
        assert_eq!(o32.re[0], -1.0);
        assert_eq!(o32.im[0], 1.0);
        assert_eq!(o64.re[0], -4.0);
        assert_eq!(o64.im[0], 0.0);
        assert_eq!(o96.re[0], -1.0);
        assert_eq!(o96.im[0], -1.0);
        let (z0, z32, z64, z96) = twiddle_radix4_group(zero, zero, zero, zero, one, one, one);
        assert_eq!(z0, zero);
        assert_eq!(z32, zero);
        assert_eq!(z64, zero);
        assert_eq!(z96, zero);
    }

    #[test]
    fn twiddle_stage4_first_matches_block_trace() {
        let mut tw = [0f32; 24];
        for g in 0..3 {
            for j in 0..4 {
                tw[g * 8 + j] = 1.0;
            }
        }
        let mut buf = vec![0f32; 64];
        buf[0] = 1.0;
        buf[8] = 2.0;
        buf[16] = 3.0;
        buf[24] = 4.0;
        let iters = twiddle_stage4_first(&mut buf, 0, 64, &tw);
        assert_eq!(iters, 1);
        assert_eq!(buf[0], 10.0);
        assert_eq!(buf[4], 0.0);
        assert_eq!(buf[8], -1.0);
        assert_eq!(buf[12], 1.0);
        assert_eq!(buf[16], -4.0);
        assert_eq!(buf[20], 0.0);
        assert_eq!(buf[24], -1.0);
        assert_eq!(buf[28], -1.0);
        for &v in &buf[32..64] {
            assert_eq!(v, 0.0);
        }
    }

    #[test]
    fn sse_ops_match_native_lane_semantics() {
        let a = [1.0f32, 2.0, 3.0, 4.0];
        let b = [10.0f32, 20.0, 30.0, 40.0];
        assert_eq!(addps(a, b), [11.0, 22.0, 33.0, 44.0]);
        assert_eq!(subps(a, b), [-9.0, -18.0, -27.0, -36.0]);
        assert_eq!(mulps(a, b), [10.0, 40.0, 90.0, 160.0]);
        // The swap pattern exchanges both pairs within each half.
        assert_eq!(shufps(a, b, 0xb1), [2.0, 1.0, 40.0, 30.0]);
        // The first pattern takes a[0], a[3], b[0], b[3].
        assert_eq!(shufps(a, b, 0xcc), [1.0, 4.0, 10.0, 40.0]);
        // The second pattern takes a[1], a[2], b[1], b[2].
        assert_eq!(shufps(a, b, 0x99), [2.0, 3.0, 20.0, 30.0]);
        assert_eq!(movlhps(a, b), [1.0, 2.0, 10.0, 20.0]);
        assert_eq!(movhlps(a, b), [30.0, 40.0, 3.0, 4.0]);
        // Flipping the sign bit behaves as lane-wise negation.
        let sign = [
            f32::from_bits(0x8000_0000),
            0.0,
            f32::from_bits(0x8000_0000),
            0.0,
        ];
        assert_eq!(xorps(a, sign), [-1.0, 2.0, -3.0, 4.0]);
    }
    #[test]
    fn mkl_tables_have_expected_shape_and_known_bits() {
        let perm = gen_perm_table(1024);
        assert_eq!(perm.len(), 129);
        assert_eq!(&perm[..8], &[0, 0x80, 0x40, 0xc0, 0x20, 0xa0, 0x60, 0xe0]);
        assert_eq!(*perm.last().unwrap(), 0);
        // M = 512: (1+4+16) stage sets * 24 floats + 512 final = 1016.
        let tw = gen_twiddle_table(512);
        assert_eq!(tw.len(), 1016);
        assert_eq!(tw[0], 1.0);
        assert_eq!(tw[4].to_bits(), 0); // -sin(0) snapped to +0.0
        let r1 = gen_real1_table(1024);
        assert_eq!(r1.len(), 512);
        assert_eq!(r1.len(), gen_real2_table(1024).len());
    }

    #[test]
    fn real_forward_backward_roundtrip_n64() {
        let n = 64usize;
        let mut x = vec![0f32; n];
        for i in 0..n {
            x[i] = ((i * 7 + 3) % 29) as f32 - 14.0;
        }
        let mut fwd = vec![0f32; n + 2];
        fwd[..n].copy_from_slice(&x);
        real_forward_dfti(n, &mut fwd);
        let mut bwd = vec![0f32; n + 2];
        bwd[..n + 2].copy_from_slice(&fwd);
        real_backward_dfti(n, &mut bwd);
        for i in 0..n {
            let exp = (n as f32) * x[i];
            assert!(
                (bwd[i] - exp).abs() <= 2e-3 * exp.abs().max(1.0),
                "i={i} got {} expected {}",
                bwd[i],
                exp
            );
        }
        // Impulse: forward is all 1.0 (half-spectrum), inverse peaks at n=0.
        let mut d = vec![0f32; n + 2];
        d[0] = 1.0;
        real_forward_dfti(n, &mut d);
        assert!((d[0] - 1.0).abs() < 1e-6);
        for k in 1..=n / 2 {
            assert!((d[2 * k] - 1.0).abs() < 1e-5, "k={k} re={}", d[2 * k]);
            assert!(d[2 * k + 1].abs() < 1e-5);
        }
        let mut b = vec![0f32; n + 2];
        b[..n + 2].copy_from_slice(&d);
        real_backward_dfti(n, &mut b);
        assert!((b[0] - (n as f32)).abs() < 1e-4);
        for i in 1..n {
            assert!(b[i].abs() < 1e-4, "i={i} b={}", b[i]);
        }
    }
}
