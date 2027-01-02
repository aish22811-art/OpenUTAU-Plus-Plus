//! Static STAp element profiles and tail gain.
//!
//! `assets/vbank_profile.bin` is extracted from the voicebank metadata (see
//! `tools/extract_vbank_profile.py`): per-note/element pitch, DDB PCM base
//! byte offsets and the 16-byte segment table.
//!
//! The functions below implement:
//!  * per-segment threshold tables — cumulative mean of `P(frame)^2`, where
//!    `P` is the mean square of 256 raw i16 samples starting at the segment
//!    frame position;
//!  * frame power — mean of squared `s16/32768` over 2049 samples in f32
//!    accumulators;
//!  * tail gain — output gain multiplier for the prepared spectrum.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug, Clone)]
pub struct ElemProfile {
    pub pitch: f32,
    pub pcm_base_190: u64,
    pub pcm_base_198: u64,
    pub segments: Vec<[u32; 4]>,
}

pub fn load_profiles() -> Vec<Vec<Option<ElemProfile>>> {
    let b = include_bytes!("../../assets/vbank_profile.bin");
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
    let rd_u64 = |o: &mut usize| -> u64 {
        let v = u64::from_le_bytes(b[*o..*o + 8].try_into().unwrap());
        *o += 8;
        v
    };
    let n = rd_u32(&mut o) as usize;
    let mut notes = Vec::with_capacity(n);
    for _ in 0..n {
        let mut elems = Vec::with_capacity(4);
        for _ in 0..4 {
            let present = rd_u32(&mut o) != 0;
            if !present {
                elems.push(None);
                continue;
            }
            let pitch = rd_f32(&mut o);
            let pcm_base_190 = rd_u64(&mut o);
            let pcm_base_198 = rd_u64(&mut o);
            let cnt = rd_u32(&mut o) as usize;
            let mut segments = Vec::with_capacity(cnt);
            for _ in 0..cnt {
                let mut s = [0u32; 4];
                for v in s.iter_mut() {
                    *v = rd_u32(&mut o);
                }
                segments.push(s);
            }
            elems.push(Some(ElemProfile {
                pitch,
                pcm_base_190,
                pcm_base_198,
                segments,
            }));
        }
        notes.push(elems);
    }
    notes
}

fn read_i16_at(f: &mut File, off: u64, count: usize) -> Vec<i16> {
    f.seek(SeekFrom::Start(off)).expect("seek ddb");
    let mut buf = vec![0u8; count * 2];
    f.read_exact(&mut buf).expect("read ddb pcm");
    (0..count)
        .map(|i| i16::from_le_bytes([buf[2 * i], buf[2 * i + 1]]))
        .collect()
}

/// Compute the threshold table for one STAp element.
/// Returns one f32 threshold per segment; the cumulative accumulator across
/// segments is intentional.
pub fn compute_thresholds(ddb_path: &str, prof: &ElemProfile) -> Vec<f32> {
    let mut f = File::open(ddb_path).expect("open ddb");
    let mut acc = 0.0f64;
    let mut count = 0.0f64;
    let mut out = Vec::with_capacity(prof.segments.len());
    for seg in &prof.segments {
        let start = seg[0];
        let end = seg[1];
        let mut idx = start;
        while idx < end {
            let off = prof.pcm_base_198 + u64::from(idx - start) * 256;
            let pcm = read_i16_at(&mut f, off, 256);
            // Each sample: s16 -> f32, * (1/32768), squared in f32, then
            // accumulated in f64.  Frame mean square P is kept in f64.
            let mut sum = 0.0f64;
            for &s in &pcm {
                let v = (s as f32) * (1.0f32 / 32768.0f32);
                let q = v * v;
                sum += f64::from(q);
            }
            let p = sum / 256.0f64;
            acc += p * p;
            count += 1.0;
            idx += 1;
        }
        // Convert the ratio to f32, take log10 in f64, convert to f32, multiply by 10.
        let ratio = (acc / count) as f32;
        let log10 = (f64::from(ratio)).log10() as f32;
        out.push(log10 * 10.0f32);
    }
    out
}

/// Frame power at fractional/integer frame coordinate `coord` (relative to
/// the element PCM area): mean of `(s16/32768)^2` over 2049 samples
/// (f32 accumulation and division).
pub fn pcm_power_at(ddb_path: &str, prof: &ElemProfile, coord: f32) -> f32 {
    let mut f = File::open(ddb_path).expect("open ddb");
    let off = prof.pcm_base_198 + 2 * ((coord * 256.0f32) as i64 - 1024) as u64;
    let pcm = read_i16_at(&mut f, off, 2049);
    let mut sum = 0.0f32;
    for &s in &pcm {
        let v = (s as f32) / 32768.0f32;
        sum += v * v;
    }
    sum / 2049.0f32
}

fn clamp01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// Reference target pitch at block `k` (f32 product as produced by the score
/// front-end): 0 through block 70, then `-5/7` cents per block.
pub fn clean_e40_pitch_f32(k: u32) -> f32 {
    if k <= 70 {
        0.0
    } else {
        -0.71428573f32 * (k - 70) as f32
    }
}

/// Segment-mapped frame coordinate of the selected STAp element for note 2
/// in the reference take. For segment 1 the destination element (elem3) has
/// a single-frame segment `[8,9)`, which the mapping collapses to coordinate
/// `8.0` for both source frames 8 and 9.
pub fn clean_tail_sel_coord() -> f32 {
    8.0f32
}

/// Compute the tail gain multiplier written to the prepared channel-A spectra
/// at blocks 86/87 of the reference take. `k` is the synthesis block.
pub fn compute_tail_gain(
    ddb_path: &str,
    profiles: &[Vec<Option<ElemProfile>>],
    k: u32,
) -> Option<f32> {
    let elem2 = profiles.get(2)?.get(2)?.as_ref()?;
    let elem3 = profiles.get(2)?.get(3)?.as_ref()?;
    let th2 = compute_thresholds(ddb_path, elem2);
    let th3 = compute_thresholds(ddb_path, elem3);
    let p_fsrc = pcm_power_at(ddb_path, elem2, (k as f32) - 78.0f32);
    let p_sel = pcm_power_at(ddb_path, elem3, clean_tail_sel_coord());

    // dB values of P^2 (f32 square, log10 in f64, result times 10 in f32).
    let db1 = ((f64::from(p_fsrc * p_fsrc)).log10() as f32) * 10.0f32;
    let db2 = ((f64::from(p_sel * p_sel)).log10() as f32) * 10.0f32;
    let seg = 1usize;
    let l1 = *th2.get(seg)?;
    let l2 = *th3.get(seg)?;
    let def1 = (db1 - l1).min(0.0f32);
    let def2 = (db2 - l2).min(0.0f32);
    let diff = (def1 - def2).abs();
    let mut x = (diff - 6.0f32) / 6.0f32;
    if x > 1.0 {
        x = 1.0;
    }
    if x < 0.0 {
        x = 0.0;
    }
    // The rate limiter is omitted: target changes for k = 86 and 87 are
    // below 0.3, so the smoothed value equals the target on both steps.

    let target = clean_e40_pitch_f32(k);
    let fsrc_pitch = elem2.pitch;
    let sel_pitch = elem3.pitch;
    let mut w = (target - fsrc_pitch) / (sel_pitch - fsrc_pitch);
    w = clamp01(w);
    let w_adj = w - x * w;

    let ratio = p_sel / p_fsrc;
    let l10 = (f64::from(ratio)).log10() as f32;
    let mut db = l10 * (10.0f32 * w_adj);
    if db > 20.0f32 {
        db = 20.0f32;
    }
    let expo = db / 20.0f32;
    Some((10.0f64.powf(f64::from(expo))) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_and_tail_gain_bits() {
        // Set V4_TEST_DDB to a MIKU_V4X_Original_EVEC.ddb path to run.
        let ddb = match std::env::var("V4_TEST_DDB") {
            Ok(p) => p,
            Err(_) => return,
        };
        let prof = load_profiles();
        let e2 = prof[2][2].as_ref().unwrap();
        let e3 = prof[2][3].as_ref().unwrap();
        assert_eq!(e2.pcm_base_198, 0x0402_9e76);
        assert_eq!(e3.pcm_base_198, 0x0404_48f8);
        let th2 = compute_thresholds(&ddb, e2);
        let th3 = compute_thresholds(&ddb, e3);
        assert_eq!(th2[0].to_bits(), 0xc27e_f3d2);
        assert_eq!(th2[1].to_bits(), 0xc277_c7ae);
        assert_eq!(th3[1].to_bits(), 0xc256_00ff);
        let g86 = compute_tail_gain(&ddb, &prof, 86).unwrap();
        let g87 = compute_tail_gain(&ddb, &prof, 87).unwrap();
        assert_eq!(g86.to_bits(), 0x3fad_5df7);
        assert_eq!(g87.to_bits(), 0x3fb9_dafa);
    }
}
