//! Output stage: spectral packing -> backward real DFT (2048 points) ->
//! windowing and folding -> overlap-add (block 256) -> PCM16.
//!
//! Reference constants:
//!   block = 256, fft_len = 2048, frame_count = fft_len/2 + 1 = 1025,
//!   fold tail start = 2 * (fft_len / 2) - block when the fold flag is set,
//!   window array has 2 * block used coefficients (first and second halves),
//!   endpoint polarity threshold = f64(pi / 2),
//!   PCM clamp = +/-32765, rounding = trunc(double(x) +/- 0.5) (half away
//!   from zero).

/// Decide endpoint polarity from the marker magnitude (pi/2 threshold, NaN flips).
pub fn endpoint_pair(real: f32, marker: f32) -> (f32, f32) {
    let magnitude = f32::from_bits(marker.to_bits() & 0x7fff_ffff);
    let flip = magnitude.is_nan() || f64::from(magnitude) >= std::f64::consts::FRAC_PI_2;
    let packed_real = if flip {
        f32::from_bits(real.to_bits() ^ 0x8000_0000)
    } else {
        real
    };
    (packed_real, 0.0)
}

/// Reconstruct the packing stage into the half-spectrum complex buffer
/// (2*count floats: re0, im0, re1, im1, ...). Endpoints are written first,
/// then interior bins, so interior bins may overwrite the last endpoint pair
/// in the ordinary branch when no polarity flip happened.
pub fn pack_prepared_arrays(
    re: &[f32],
    im: &[f32],
    transform_extent: usize,
) -> Result<Vec<f32>, &'static str> {
    if re.len() != im.len() || re.is_empty() {
        return Err("mismatched frame arrays");
    }
    let count = re.len();
    let required = transform_extent + 2;
    let mut packed = vec![0f32; required];

    // Select the endpoint source layout.
    let size_dependent = 2usize
        .checked_mul(count - 1)
        .and_then(|x| x.checked_add(1))
        .ok_or("overflow")?
        > transform_extent + 2;
    let last_source = if size_dependent { count } else { count - 1 };
    if last_source >= count {
        // The size-dependent branch would read one past the source arrays.
        return Err("size-dependent branch needs one-past endpoint");
    }

    let first = endpoint_pair(re[0], im[0]);
    let last = endpoint_pair(re[last_source], im[last_source]);
    let last_marker_mag = f32::from_bits(im[last_source].to_bits() & 0x7fff_ffff);
    let last_flips =
        last_marker_mag.is_nan() || f64::from(last_marker_mag) >= std::f64::consts::FRAC_PI_2;

    let doubled_last = 2 * (count - 1);
    let (real_dest, zero_dest) = if size_dependent {
        (count - 1, count)
    } else if last_flips {
        (doubled_last, doubled_last + 1)
    } else {
        (doubled_last - 2, doubled_last + 1)
    };
    if real_dest >= required || zero_dest >= required {
        return Err("endpoint out of packed buffer");
    }

    packed[0] = first.0;
    packed[1] = 0.0;
    packed[real_dest] = last.0;
    packed[zero_dest] = 0.0;

    // Copy interior bins after the endpoints, preserving write order.
    let loop_bound = if size_dependent {
        (count / 2).saturating_sub(1)
    } else {
        count - 1
    };
    for output_bin in 1..loop_bound {
        let source_index = if size_dependent {
            output_bin * 2
        } else {
            output_bin
        };
        let destination_index = output_bin * 2;
        if destination_index + 1 >= required || source_index >= count {
            return Err("interior out of bounds");
        }
        packed[destination_index] = re[source_index];
        packed[destination_index + 1] = im[source_index];
    }
    Ok(packed)
}

/// Unnormalized backward real DFT of size `fft_len` from a half-spectrum
/// packed as interleaved complex values (with `count = fft_len/2+1` bins).
/// Uses an iterative radix-2 FFT in f32 with precomputed f32 twiddles.
pub fn backward_real_dft_from_packed_f32(packed: &[f32], fft_len: usize) -> Vec<f32> {
    assert!(fft_len.is_power_of_two());
    let half = fft_len / 2;
    assert!(packed.len() >= 2 * half + 1);
    let mut re = vec![0f32; fft_len];
    let mut im = vec![0f32; fft_len];
    for k in 0..half {
        re[k] = packed[2 * k];
        im[k] = packed[2 * k + 1];
    }
    re[half] = packed[2 * half];
    im[half] = 0.0;
    for k in 1..half {
        re[fft_len - k] = re[k];
        im[fft_len - k] = -im[k];
    }
    let mut j = 0usize;
    for i in 1..fft_len {
        let mut bit = fft_len >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= fft_len {
        let n2 = len / 2;
        let angle = 2.0 * std::f64::consts::PI / len as f64;
        let mut wr = vec![0f32; n2];
        let mut wi = vec![0f32; n2];
        for k in 0..n2 {
            let a = angle * k as f64;
            wr[k] = a.cos() as f32;
            wi[k] = a.sin() as f32;
        }
        for i in (0..fft_len).step_by(len) {
            for k in 0..n2 {
                let ur = re[i + k];
                let ui = im[i + k];
                let br = re[i + k + n2];
                let bi = im[i + k + n2];
                let v_re = br * wr[k] - bi * wi[k];
                let v_im = br * wi[k] + bi * wr[k];
                re[i + k] = ur + v_re;
                im[i + k] = ui + v_im;
                re[i + k + n2] = ur - v_re;
                im[i + k + n2] = ui - v_im;
            }
        }
        len <<= 1;
    }
    re
}

/// Unnormalized backward real DFT of size `fft_len` from a half-spectrum
/// packed as interleaved complex values (with `count = fft_len/2+1` bins).
/// Uses an iterative radix-2 FFT in f64 then rounds the time samples to f32,
/// matching the DFTI single-precision boundary closely.
pub fn backward_real_dft_from_packed(packed: &[f32], fft_len: usize) -> Vec<f32> {
    assert!(fft_len.is_power_of_two());
    let half = fft_len / 2;
    assert!(packed.len() >= 2 * half + 1);
    let mut re = vec![0f64; fft_len];
    let mut im = vec![0f64; fft_len];
    for k in 0..half {
        re[k] = f64::from(packed[2 * k]);
        im[k] = f64::from(packed[2 * k + 1]);
    }
    re[half] = f64::from(packed[2 * half]);
    im[half] = 0.0;
    for k in 1..half {
        re[fft_len - k] = re[k];
        im[fft_len - k] = -im[k];
    }

    // Bit reversal.
    let mut j = 0usize;
    for i in 1..fft_len {
        let mut bit = fft_len >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    // Radix-2 Cooley-Tukey, positive exponent (backward, unnormalized).
    let mut len = 2usize;
    while len <= fft_len {
        let angle = 2.0 * std::f64::consts::PI / len as f64;
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        for i in (0..fft_len).step_by(len) {
            let mut w_re = 1.0f64;
            let mut w_im = 0.0f64;
            for k in 0..len / 2 {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + len / 2] * w_re - im[i + k + len / 2] * w_im;
                let v_im = re[i + k + len / 2] * w_im + im[i + k + len / 2] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + len / 2] = u_re - v_re;
                im[i + k + len / 2] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                let next_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
                w_im = next_im;
            }
        }
        len <<= 1;
    }
    re.into_iter().map(|x| x as f32).collect()
}

/// Stateful overlap-add renderer for the output stage.
pub struct OutputPipeline {
    pub block: usize,
    pub fft_len: usize,
    window: Vec<f32>,
    accum: Vec<f32>,
}

impl OutputPipeline {
    pub fn new(block: usize, fft_len: usize, window: Vec<f32>) -> Self {
        assert!(fft_len.is_power_of_two() && fft_len >= 2 * block);
        assert!(window.len() >= 2 * block);
        Self {
            block,
            fft_len,
            window,
            accum: vec![0f32; 2 * block],
        }
    }

    /// Process one prepared spectral frame and return the next 256-sample PCM
    /// block (16-bit). `scale` is the output gain times the per-note factor.
    pub fn process_frame(&mut self, re: &[f32], im: &[f32], scale: f32) -> Vec<i16> {
        let block = self.block;
        assert_eq!(re.len(), self.fft_len / 2 + 1);
        let packed = pack_prepared_arrays(re, im, self.fft_len).expect("valid packed frame");
        // Real backward DFT with backward scale 1.0 (unnormalized).
        let mut ybuf = vec![0f32; self.fft_len + 2];
        ybuf[..packed.len()].copy_from_slice(&packed);
        crate::dse::fft::real_backward_dfti(self.fft_len, &mut ybuf);
        let y = &ybuf[..self.fft_len];

        // Window the head and second half:
        //   head = y[0..block] * win[0..block],
        //   second half = y[fft_len-block..fft_len] * win[block..2block].
        let tail_start = self.fft_len - block;
        let mut out = vec![0f32; 2 * block];
        for i in 0..block {
            out[i] = y[i] * self.window[i];
            out[block + i] = y[tail_start + i] * self.window[block + i];
        }

        // Shift the upper accumulation half down and clear it.
        self.accum.copy_within(block..2 * block, 0);
        for v in self.accum[block..].iter_mut() {
            *v = 0.0;
        }
        // Fold loop: add tail to current block, head to the next block.
        for i in 0..block {
            self.accum[i] = self.accum[i] + out[block + i] * scale;
            self.accum[block + i] = self.accum[block + i] + out[i] * scale;
        }

        // Clamp to +/-32765 and round half away from zero.
        let mut pcm = Vec::with_capacity(block);
        for &x in &self.accum[..block] {
            let mut v = x;
            let d: f64;
            if v >= 0.0 {
                if v > 32765.0 {
                    v = 32765.0;
                }
                d = f64::from(v) + 0.5;
            } else {
                if v < -32765.0 {
                    v = -32765.0;
                }
                d = f64::from(v) - 0.5;
            }
            let iv = d.trunc() as i32;
            pcm.push(iv as i16);
        }
        pcm
    }
}

/// WAV writer from already-quantized i16 PCM.
pub fn to_wav_i16_samples(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut w = Vec::with_capacity(44 + data_len);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    w.extend_from_slice(b"WAVE");
    w.extend_from_slice(b"fmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&sample_rate.to_le_bytes());
    w.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_polarity_matches_native_threshold() {
        assert_eq!(endpoint_pair(3.0, 0.0), (3.0, 0.0));
        let (r, i) = endpoint_pair(3.0, std::f32::consts::FRAC_PI_2);
        assert_eq!(r.to_bits(), (-3.0f32).to_bits());
        assert_eq!(i, 0.0);
        assert!(endpoint_pair(3.0, f32::NAN).0 < 0.0);
    }

    #[test]
    fn ordinary_pack_matches_observed_endpoint_overwrite() {
        // count = 5, extent = 8 -> 2*(5-1)+1 = 9 <= 10 => ordinary.
        let re = [1.0, 2.0, 3.0, 4.0, 5.0];
        let im = [0.0, 0.5, 0.6, 0.7, 0.1];
        let p = pack_prepared_arrays(&re, &im, 8).unwrap();
        // first endpoint, interior bins 1..3, then last endpoint (no flip):
        // last real goes to 2*(count-1)-2 = 6, zero at 9; interior i=3 writes
        // 6,7 last and overwrites real[3]? -> [6]=re[3]=4, [7]=im[3]=0.7.
        assert_eq!(p[0], 1.0);
        assert_eq!(p[1], 0.0);
        assert_eq!(&p[2..8], &[2.0, 0.5, 3.0, 0.6, 4.0, 0.7]);
        assert_eq!(p[8], 0.0);
        assert_eq!(p[9], 0.0);
    }

    #[test]
    fn inverse_dft_bin1_is_unnormalized_cosine() {
        let fft_len = 8usize;
        let mut packed = vec![0f32; fft_len + 2];
        packed[2] = 1.0; // bin 1 real = 1
        let y = backward_real_dft_from_packed(&packed, fft_len);
        for n in 0..fft_len {
            let expected = 2.0 * (2.0 * std::f64::consts::PI * n as f64 / 8.0).cos();
            assert!(
                (f64::from(y[n]) - expected).abs() < 1e-5,
                "n={} y={}",
                n,
                y[n]
            );
        }
    }

    #[test]
    fn pipeline_silence_and_dc_output() {
        let win = vec![1.0f32; 512];
        let mut pipe = OutputPipeline::new(256, 2048, win);
        let re = vec![0f32; 1025];
        let im = vec![0f32; 1025];
        let pcm = pipe.process_frame(&re, &im, 1.0);
        assert!(pcm.iter().all(|&x| x == 0));
        // DC bin real = 1 => all time samples = 1; with unit scale and block
        // window, output clamps/rounds to 1 (head passes to next block).
        let mut re_dc = vec![0f32; 1025];
        re_dc[0] = 1.0;
        let pcm0 = pipe.process_frame(&re_dc, &im, 1.0);
        // previous frame was zero, tail of DC frame is 1 -> current block = 1
        assert!(pcm0.iter().all(|&x| x == 1));
    }
}
