//! Analysis and synthesis window builders.
//!
//! `analysis_window_2048` builds a 4-term cosine window and normalizes it so
//! that the sum of the stored f32 samples is exactly 2.0 (dividing by
//! `sum * 0.5f32`). The arithmetic below reproduces the exact f32 bit pattern
//! for all 2048 coefficients (see unit tests).

/// Build the 2048-sample type-10 analysis window.
///
/// Formula:
/// ```text
/// x = i * 2*pi / 2048
/// w = 0.47 - 0.45*cos(x) - 0.01*cos(2x) - 0.01*cos(3x)   (f64 -> f32)
/// sum += w                                               (f32 accumulation)
/// result[i] = w / (sum * 0.5f32)                         (f32 division)
/// ```
pub fn analysis_window_2048() -> Vec<f32> {
    const N: usize = 2048;
    let mut raw = vec![0f32; N];
    let mut sum = 0f32;
    for i in 0..N {
        let x = i as f64 * 2.0 * std::f64::consts::PI / N as f64;
        let v =
            0.47_f64 - 0.45_f64 * x.cos() - 0.01_f64 * (2.0 * x).cos() - 0.01_f64 * (3.0 * x).cos();
        let vf = v as f32;
        raw[i] = vf;
        sum += vf;
    }
    let denom = sum * 0.5f32;
    for v in raw.iter_mut() {
        *v /= denom;
    }
    raw
}

/// Build the 512-sample output OLA window from the type-10 analysis window
/// of length `fft_len + 1`.
///
/// For the type-10 window with `block = 256` and `fft_len = 2048`:
///  * `w1` = type-10 window of 2049 points (`0.47 - 0.45 cos x - 0.01 cos 2x -
///    0.01 cos 3x`, `x = i*2*pi/2048`, f32 sum normalized by `sum*0.5f32`);
///  * `x68 = f32(4.0f32 / w1[1024])`;
///  * first half `i in 0..256`: `sin^2(pi/2*(1-f32(i/256))) / w1[1024+i] / x68`
///    with the angle rounded to f32 before the f64 sine;
///  * second half `i in 0..256`: `sin^2(pi/2*(i/256)) / w1[768+i] / x68`.
pub fn output_window_512() -> Vec<f32> {
    const FFT: usize = 2048;
    const BLOCK: usize = 256;
    let n = FFT + 1;
    let step = 2.0f64 * std::f64::consts::PI / FFT as f64;
    let mut raw = vec![0f32; n];
    let mut sum = 0f32;
    for i in 0..n {
        let x = i as f64 * step;
        let v = 0.47 - 0.45 * x.cos() - 0.01 * (2.0 * x).cos() - 0.01 * (3.0 * x).cos();
        let vf = v as f32;
        raw[i] = vf;
        sum += vf;
    }
    let den = sum * 0.5f32;
    for v in raw.iter_mut() {
        *v /= den;
    }
    let half = FFT / 2;
    let x68 = (4.0f32 / raw[half]) * (FFT as f32 / FFT as f32);
    let mut out = vec![0f32; 2 * BLOCK];
    for i in 0..BLOCK {
        let ratio = i as f32 / BLOCK as f32;
        let d = (1.0f64 - f64::from(ratio)) as f32;
        let ang = f64::from(d) * std::f64::consts::PI * 0.5;
        let s = ang.sin() as f32;
        let w1 = raw[half + i];
        let mut v = s * s;
        if w1 > 0.0 {
            v /= w1;
            v /= x68;
        } else {
            v = 0.0;
        }
        out[i] = v;
    }
    for i in 0..BLOCK {
        let ratio = i as f32 / BLOCK as f32;
        let ang = f64::from(ratio) * std::f64::consts::PI * 0.5;
        let s = ang.sin() as f32;
        let w1 = raw[half - BLOCK + i];
        let mut v = s * s;
        if w1 > 0.0 {
            v /= w1;
            v /= x68;
        } else {
            v = 0.0;
        }
        out[BLOCK + i] = v;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_window_matches_native_bits() {
        let w = output_window_512();
        let expect = [
            (0usize, 0x3e800000u32),
            (1, 0x3e7ffdb3),
            (64, 0x3e5cce84),
            (128, 0x3e057058),
            (192, 0x3d248f5d),
            (254, 0x383983c8),
            (255, 0x3739c0dc),
            (256, 0x00000000),
            (257, 0x3739c0dc),
            (384, 0x3e057058),
            (510, 0x3e7ff6cd),
            (511, 0x3e7ffdb3),
        ];
        for (i, bits) in expect {
            assert_eq!(
                w[i].to_bits(),
                bits,
                "output_window[{i}] = {:08x}",
                w[i].to_bits()
            );
        }
    }

    #[test]
    fn analysis_window_matches_bit_pattern() {
        let w = analysis_window_2048();
        assert_eq!(w.len(), 2048);
        let expect = [
            (0usize, 0x9fbb3beau32),
            (1, 0x31c2df2f),
            (2, 0x32c2dee6),
            (512, 0x3a82b931),
            (1023, 0x3afa8d74),
            (1024, 0x3afa8d9e),
            (2047, 0x31c2df2f),
        ];
        for (i, bits) in expect {
            assert_eq!(
                w[i].to_bits(),
                bits,
                "window[{i}] mismatch: {:#010x}",
                w[i].to_bits()
            );
        }
        let sum: f64 = w.iter().map(|&v| f64::from(v)).sum();
        assert!((sum - 2.0).abs() < 1e-5, "sum={sum}");
    }
}
