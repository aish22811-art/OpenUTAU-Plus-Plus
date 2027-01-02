//! Static score model for single-note A4 takes: notes, frame positions,
//! segment tables, and PCM frame bases.
//!
//! Provides the score-side data consumed by the renderer for the standard
//! note set: note records, frame segment lookups, and per-block envelopes.

use crate::dse::note_scale::SegmentTable;

#[derive(Clone, Debug)]
pub struct ScoreNote {
    pub start: u32,
    pub end: u32,
    pub length_offset: i32,
    pub first_id: u32,   // note type field 10
    pub second_id: i32,  // note type field 14
    pub fsrc_pitch: f32, // source frame pitch
    pub fsrc_y: f32,     // source frame vertical position
    pub seg: SegmentTable,
    pub pcm_base: u64, // base offset of the PCM area in the DDB file (bytes)
}

pub const CLEAN_NOTES: [ScoreNote; 3] = [
    ScoreNote {
        start: 0,
        end: 7,
        length_offset: 0,
        first_id: 41,
        second_id: 0,
        fsrc_pitch: 87.685257f32,
        fsrc_y: 0.6f32,
        seg: SegmentTable {
            segment_count: 26,
            entries: Vec::new(), // empty placeholder; see clean_segment_table()
        },
        pcm_base: 0x4b5171a8,
    },
    ScoreNote {
        start: 7,
        end: 83,
        length_offset: 0,
        first_id: 0,
        second_id: -1,
        fsrc_pitch: -232.078995f32,
        fsrc_y: 0.6f32,
        seg: SegmentTable {
            segment_count: 0,
            entries: Vec::new(),
        },
        pcm_base: 0x867d3cd8,
    },
    ScoreNote {
        start: 83,
        end: 88,
        length_offset: 3,
        first_id: 0,
        second_id: 41,
        fsrc_pitch: -254.461929f32,
        fsrc_y: 0.6f32,
        seg: SegmentTable {
            segment_count: 10,
            entries: Vec::new(),
        },
        pcm_base: 0x04029e76,
    },
];

/// Segment tables for the two source-frame objects:
/// note 0 has 26 segments `(0, 2), (2, 26)`; note 2 has 10 segments
/// `(0, 8), (8, 10)`.
pub fn clean_segment_table(note: usize) -> SegmentTable {
    match note {
        0 => SegmentTable {
            segment_count: 26,
            entries: vec![(0, 2), (2, 26)],
        },
        2 => SegmentTable {
            segment_count: 10,
            entries: vec![(0, 8), (8, 10)],
        },
        _ => SegmentTable {
            segment_count: 0,
            entries: Vec::new(),
        },
    }
}

/// Per-block frame position: `(note index, position in frames, reserved zero)`.
pub fn clean_e12(block: u32) -> (usize, f32, u32) {
    if block <= 5 {
        (0, (block + 2) as f32, 0)
    } else if block == 6 {
        // Fractional frame position at the hand-off between the first and second notes.
        (0, f32::from_bits(0x40fe_3c79), 0)
    } else if block <= 82 {
        (1, 0.0, 0)
    } else if block <= 87 {
        (2, (block - 78) as f32, 0)
    } else {
        (2, 10.0, 0)
    }
}

/// Selected note index and frame index for `block`.
pub fn clean_frame_index(block: u32) -> (usize, u32) {
    let (n, _, _) = clean_e12(block);
    let idx = match n {
        0 => block + 2,
        1 => block - 7,
        _ => block - 78,
    };
    (n, idx)
}

/// Per-block pitch ramp: zero through block 70, then a linear downward ramp.
pub fn clean_e40_pitch(block: u32) -> f32 {
    if block <= 70 {
        0.0
    } else {
        -0.7142857313156128f32 * (block - 70) as f32
    }
}

/// Per-block velocity/dynamics envelope for the take.
///
/// The envelope is built in stages:
/// 1. blocks 0..=16: `0.5 - 0.3 * sin^2((17-i)/17 * pi/2)` in f32;
/// 2. blocks 17..=137: constant `0.5`;
/// 3. blocks 0..=18: subtract a half-sine bump of amplitude 0.3, with
///    `angle = i*pi/14` for `i < 7` and `angle = pi/2 + (i-7)*pi/24` otherwise,
///    then clamp to `[0, 1]` in f32.
pub fn clean_e40_dynamics(block: u32) -> f32 {
    let i = block as usize;
    if i > 119 {
        return 0.0;
    }
    let mut v = if i <= 16 {
        let steps_left = (17 - i) as f64;
        let angle = (steps_left / 17.0) * std::f64::consts::FRAC_PI_2;
        let s = angle.sin();
        // Compute the amplitude in double precision with f32 rounding of the
        // input, then convert the result back to f32.
        let amp2 = 2.0f64 * f64::from(0.15f32);
        let x = 0.5f64 - (s * s) * amp2;
        let x32 = x as f32;
        if x32 < 0.0 { 0.0 } else { x32 }
    } else {
        0.5f32
    };
    if i <= 18 {
        let angle = if i < 7 {
            ((i as f64) / 7.0) * std::f64::consts::PI * 0.5
        } else {
            ((i - 7) as f64 / 12.0) * std::f64::consts::PI * 0.5 + std::f64::consts::FRAC_PI_2
        };
        // Round the angle to f32 before computing its sine in f64.
        let af = angle as f32;
        let s = f64::from(af).sin() as f32;
        let prod = s * (-0.3f32);
        let y = v + prod;
        v = y.clamp(0.0, 1.0);
    }
    v
}

/// DDB PCM bases of the selected source frames for the take.
pub const CLEAN_PCM_BASES: [u64; 3] = [0x4b51_71a8, 0x867d_3cd8, 0x0402_9e76];

/// `(pcm_base, frame_index)` of the source frame for `block`.
pub fn clean_pcm_frame(block: u32) -> (u64, u32) {
    if block <= 6 {
        (CLEAN_PCM_BASES[0], block + 2)
    } else if block <= 82 {
        (CLEAN_PCM_BASES[1], block - 7)
    } else {
        (CLEAN_PCM_BASES[2], block - 78)
    }
}

/// Per-block output gain `scale` derived from the dynamics envelope:
/// the gain combines a logarithmic loudness term with a factor based on the
/// envelope value, using single-precision intermediate rounding.
pub fn clean_scale(block: u32) -> f32 {
    let e = clean_e40_dynamics(block);
    let t = (e - 0.5f32) * 0.8f32;
    let factor = (f64::from(t) + 0.5) as f32;
    let x9 = 0.5f32 * 9.0f32;
    let lg = f64::from(x9 + 1.0f32).log10() as f32;
    factor * lg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e40_dynamics_bits_match_native() {
        // Expected bit patterns for the dynamics envelope over blocks 0..=18.
        let exp: [(u32, u32); 23] = [
            (0, 0x3e4ccccc),
            (1, 0x3e0b0e90),
            (2, 0x3da3c42e),
            (3, 0x3d111510),
            (4, 0x3b96b4c0),
            (5, 0x00000000),
            (6, 0x00000000),
            (7, 0x3c12a540),
            (8, 0x3d1e9f70),
            (9, 0x3d97ae14),
            (10, 0x3de93cd4),
            (11, 0x3e20d28a),
            (12, 0x3e4f3f1d),
            (13, 0x3e7eb046),
            (14, 0x3e96fdac),
            (15, 0x3eae038c),
            (16, 0x3ec3e983),
            (17, 0x3ed83ed1),
            (18, 0x3eebf381),
            (19, 0x3f000000),
            (20, 0x3f000000),
            (21, 0x3f000000),
            (22, 0x3f000000),
        ];
        for (k, bits) in exp {
            let got = clean_e40_dynamics(k);
            assert_eq!(
                got.to_bits(),
                bits,
                "k={k}: got {:08x} ({got})",
                got.to_bits()
            );
        }
        assert_eq!(clean_e40_dynamics(119).to_bits(), 0x3f000000);
    }

    #[test]
    fn clean_scale_and_pcm_frames() {
        let exp: [(u32, u32); 12] = [
            (0, 0x3e451d3a),
            (1, 0x3e1e2cd8),
            (2, 0x3df89f9b),
            (3, 0x3dc29777),
            (4, 0x3d9d3482),
            (5, 0x3d97a053),
            (6, 0x3d97a053),
            (7, 0x3da27bbd),
            (18, 0x3eb1a87c),
            (19, 0x3ebd8869),
            (86, 0x3ebd8869),
            (99, 0x3ebd8869),
        ];
        for (k, bits) in exp {
            assert_eq!(clean_scale(k).to_bits(), bits, "k={k}");
        }
        assert_eq!(clean_pcm_frame(0), (CLEAN_PCM_BASES[0], 2));
        assert_eq!(clean_pcm_frame(6), (CLEAN_PCM_BASES[0], 8));
        assert_eq!(clean_pcm_frame(7), (CLEAN_PCM_BASES[1], 0));
        assert_eq!(clean_pcm_frame(82), (CLEAN_PCM_BASES[1], 75));
        assert_eq!(clean_pcm_frame(83), (CLEAN_PCM_BASES[2], 5));
        assert_eq!(clean_pcm_frame(85), (CLEAN_PCM_BASES[2], 7));
    }

    #[test]
    fn e12_positions_match_trace_bits() {
        assert_eq!(clean_e12(0), (0, 2.0, 0));
        assert_eq!(clean_e12(6).1.to_bits(), 0x40fe_3c79);
        assert_eq!(clean_e12(7), (1, 0.0, 0));
        assert_eq!(clean_e12(83), (2, 5.0, 0));
        assert_eq!(clean_e12(85), (2, 7.0, 0));
        assert_eq!(clean_frame_index(86), (2, 8));
    }
}
