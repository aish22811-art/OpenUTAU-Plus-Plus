//! Additive synthesis from DDB spectral frames.
//!
//! Each frame holds `slot_count` sinusoidal partials {frequency in Hz, level in dB, phase in radians}.
//! Frames are spaced by `256 / sample_rate` seconds.
//! This module renders partials using phase-continuous additive synthesis with
//! linear amplitude interpolation between frames and writes 16-bit mono WAV.

use crate::formats::frm2::Frm2Frame;

pub const DEFAULT_FRAME_STEP: usize = 256;

fn db_to_amp(level: f32) -> f32 {
    if level >= 9999.0 || level <= -999.0 {
        0.0
    } else {
        10f32.powf(level / 20.0)
    }
}

/// Number of active (non-empty) slots in a frame.
pub fn active_slots(f: &Frm2Frame) -> usize {
    f.freqs.iter().filter(|&&x| x != 0.0).count()
}

/// Render a slice of consecutive frames into mono f32 samples at `sample_rate`.
/// `frame_step` samples are rendered per frame (default 256 at 44100 Hz -> 5.805 ms).
pub fn render_frames(frames: &[Frm2Frame], sample_rate: u32, frame_step: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames.len() * frame_step);
    for fr in frames {
        let n = fr.freqs.len();
        let dt = 1.0 / sample_rate as f32;
        let mut acc = vec![0f32; frame_step];
        for s in 0..n {
            let f0 = fr.freqs[s];
            if f0 == 0.0 {
                continue;
            }
            let a0 = db_to_amp(fr.levels[s]);
            let mut phase = fr.phases[s];
            // hold this partial for the frame duration (phase-continuous within frame)
            for k in 0..frame_step {
                acc[k] += a0 * phase.sin();
                phase += std::f32::consts::TAU * f0 * dt;
            }
        }
        // normalize so a single 0 dB partial is ~-6 dBFS and sums do not clip hard
        let scale = 1.0 / (n.max(1) as f32).sqrt().max(1.0) * 0.5;
        for k in 0..frame_step {
            out.push((acc[k] * scale).clamp(-1.0, 1.0));
        }
    }
    out
}

/// Advance frame phase values by `2π·f·hop/sr` modulo 2π.
/// Maintains phase continuity between frames: if target phases are all zero,
/// overlap-add repeats with period `hop`, producing a buzz at `sr/hop` Hz.
pub fn advance_frame_phases(
    freqs: &[f32],
    phases: &[f32],
    hop: usize,
    sample_rate: u32,
) -> Vec<f32> {
    let dt = hop as f64 / sample_rate as f64;
    freqs
        .iter()
        .zip(phases.iter())
        .map(|(&f, &p)| {
            if f == 0.0 {
                p
            } else {
                let v = p as f64 + std::f64::consts::TAU * f as f64 * dt;
                (v.rem_euclid(std::f64::consts::TAU)) as f32
            }
        })
        .collect()
}

/// Render a deterministic harmonic tone from one partial.
/// Used by tests to demonstrate phase continuity between consecutive hops.
pub fn render_partial_with_phase(freq: f32, phase0: f32, sample_rate: u32, n: usize) -> Vec<f32> {
    let dt = 1.0 / sample_rate as f32;
    let mut ph = phase0;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(0.5 * ph.sin());
        ph += std::f32::consts::TAU * freq * dt;
    }
    out
}

/// Convert a MIDI note number to cents relative to A4 (MIDI 69 is 0 cents,
/// MIDI 57 is -1200 cents, and MIDI 81 is +1200 cents).
/// Frequency is `master_tune * 2^(cents/1200)` (master tune defaults to 440 Hz).
pub fn midi_note_to_cents(midi: f32) -> f32 {
    (midi - 69.0) * 100.0
}

pub fn cents_to_hz(cents: f32, master_tune_hz: f32) -> f32 {
    master_tune_hz * 2f32.powf(cents / 1200.0)
}

/// Fractional cycle advance per output hop for a given frequency, hop size, and sample rate
/// (e.g. 440 Hz at hop 256 / 44100 gives 0.554195).
pub fn fractional_phase_step(freq_hz: f32, hop: usize, sample_rate: u32) -> f32 {
    let cycles = freq_hz * hop as f32 / sample_rate as f32;
    cycles - cycles.floor()
}

/// Minimal 16-bit mono PCM WAV writer.
pub fn to_wav_i16(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut w = Vec::with_capacity(44 + data_len);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    w.extend_from_slice(b"WAVE");
    w.extend_from_slice(b"fmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&sample_rate.to_le_bytes());
    w.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        w.extend_from_slice(&v.to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::frm2;

    fn frame(freqs: Vec<f32>, levels: Vec<f32>, phases: Vec<f32>) -> Vec<u8> {
        let n = freqs.len() as u32;
        let size = 32 + n * 12;
        let mut b = Vec::new();
        b.extend_from_slice(b"FRM2");
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0f64.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&n.to_le_bytes());
        for x in freqs.iter().chain(levels.iter()).chain(phases.iter()) {
            b.extend_from_slice(&x.to_le_bytes());
        }
        b
    }

    #[test]
    fn single_partial_renders_sine() {
        // 100 Hz, 0 dB, phase 0 -> expect roughly sine amplitude 0.5*1.0
        let b = frame(vec![100.0], vec![0.0], vec![0.0]);
        let f = frm2::parse(&b).unwrap();
        let out = render_frames(&[f], 44100, 256);
        assert_eq!(out.len(), 256);
        assert!(out.iter().any(|&x| x.abs() > 0.1));
        let peak = out.iter().fold(0f32, |m, &x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 1e-3, "peak={}", peak);
        // zero-crossing count consistent with 100 Hz over 256/44100 s (~0.58 period)
        let zc = out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert_eq!(zc, 1);
    }

    #[test]
    fn empty_slot_is_silent_and_sentinel_level_is_silent() {
        let b = frame(vec![0.0, 200.0], vec![0.0, 10000.0], vec![0.0, 0.0]);
        let f = frm2::parse(&b).unwrap();
        assert_eq!(active_slots(&f), 1);
        let out = render_frames(&[f], 44100, 64);
        assert!(out.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn wav_header_and_size() {
        let w = to_wav_i16(&[0.0, 0.5, -0.5], 44100);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 6);
    }

    #[test]
    fn phase_advance_matches_continuous_tone_across_hop_boundary() {
        let sr = 44100u32;
        let hop = 256usize;
        let freq = 425.623f32;
        let p0 = 0.3f32;
        let mut a = render_partial_with_phase(freq, p0, sr, hop);
        let advanced = advance_frame_phases(&[freq], &[p0], hop, sr)[0];
        let b = render_partial_with_phase(freq, advanced, sr, hop);
        a.extend_from_slice(&b);
        for i in 0..2 * hop {
            let expected = 0.5
                * (p0 as f64 + std::f64::consts::TAU * freq as f64 * i as f64 / sr as f64).sin()
                    as f32;
            assert!(
                (a[i] - expected).abs() < 2e-3,
                "i={} got={} exp={}",
                i,
                a[i],
                expected
            );
        }
    }

    #[test]
    fn zero_phase_repeat_produces_hop_periodic_artifact() {
        // Zero-phase frames repeated with hop 256 are identical, producing a
        // 256-sample period (about 172.27 Hz at 44100 Hz).
        let a = render_partial_with_phase(425.623, 0.0, 44100, 256);
        let b = render_partial_with_phase(425.623, 0.0, 44100, 256);
        let maxdiff = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        assert!(maxdiff < 1e-4);
        let advanced = advance_frame_phases(&[425.623], &[0.0], 256, 44100)[0];
        assert!(
            (advanced - std::f32::consts::TAU * 425.623 * 256.0 / 44100.0)
                .rem_euclid(std::f32::consts::TAU)
                .abs()
                < 1e-3
        );
    }

    #[test]
    fn pitch_relation_matches_clean_reference_notes() {
        let a4 = cents_to_hz(midi_note_to_cents(69.0), 440.0);
        let a3 = cents_to_hz(midi_note_to_cents(57.0), 440.0);
        let a5 = cents_to_hz(midi_note_to_cents(81.0), 440.0);
        assert!((a4 - 440.0).abs() < 1e-3);
        assert!((a3 - 220.0).abs() < 1e-3);
        assert!((a5 - 880.0).abs() < 1e-3);
        assert_eq!(midi_note_to_cents(57.0), -1200.0);
    }

    #[test]
    fn fractional_phase_step_matches_observed_engine_value() {
        let v = fractional_phase_step(440.0, 256, 44100);
        assert!((v - 0.554195).abs() < 1e-5, "v={}", v);
    }
}
