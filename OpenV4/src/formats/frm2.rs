//! Parser for DDB spectral frames (EpR frames).
//!
//! Frame layout (little endian):
//!   - magic bytes
//!   - u32 total frame size (including the 32-byte header)
//!   - u32 kind
//!   - f64 timestamp in seconds (grid step 256/44100)
//!   - u32 flags_lo
//!   - u32 flags_hi
//!   - u32 slot_count (350 for non-empty frames)
//! For non-empty frames the payload is three arrays of `slot_count` f32 values:
//! frequencies (Hz; 0 = empty slot), levels (dB-like; 10000 = empty slot),
//! and phases (radians). The remaining tail is opaque.

#[derive(Debug, Clone, PartialEq)]
pub struct Frm2Header {
    pub size: u32,
    pub kind: u32,
    pub timestamp: f64,
    pub flags_lo: u32,
    pub flags_hi: u32,
    pub slot_count: u32,
}

#[derive(Debug, Clone)]
pub struct Frm2Frame<'a> {
    pub header: Frm2Header,
    pub freqs: Vec<f32>,
    pub levels: Vec<f32>,
    pub phases: Vec<f32>,
    pub tail: &'a [u8],
}

#[derive(Debug, PartialEq)]
pub enum Frm2Error {
    TooShort,
    BadMagic,
    BadSize(u32),
    Truncated,
}

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_f32(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_f64(b: &[u8], o: usize) -> f64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    f64::from_le_bytes(a)
}

pub fn parse_header(b: &[u8]) -> Result<Frm2Header, Frm2Error> {
    if b.len() < 32 {
        return Err(Frm2Error::TooShort);
    }
    if &b[0..4] != b"FRM2" {
        return Err(Frm2Error::BadMagic);
    }
    let size = rd_u32(b, 4);
    if (size as usize) < 32 {
        return Err(Frm2Error::BadSize(size));
    }
    Ok(Frm2Header {
        size,
        kind: rd_u32(b, 8),
        timestamp: rd_f64(b, 0x0c),
        flags_lo: rd_u32(b, 0x14),
        flags_hi: rd_u32(b, 0x18),
        slot_count: rd_u32(b, 0x1c),
    })
}

/// Parse a full spectral frame from the beginning of `b`.
pub fn parse(b: &[u8]) -> Result<Frm2Frame<'_>, Frm2Error> {
    let header = parse_header(b)?;
    let size = header.size as usize;
    if b.len() < size {
        return Err(Frm2Error::Truncated);
    }
    let n = header.slot_count as usize;
    let body = &b[32..size];
    let need = n * 4 * 3;
    if n == 0 || body.len() < need {
        return Ok(Frm2Frame {
            header,
            freqs: vec![],
            levels: vec![],
            phases: vec![],
            tail: body,
        });
    }
    let freqs = (0..n).map(|i| rd_f32(body, i * 4)).collect();
    let levels = (0..n).map(|i| rd_f32(body, (n + i) * 4)).collect();
    let phases = (0..n).map(|i| rd_f32(body, (2 * n + i) * 4)).collect();
    Ok(Frm2Frame {
        header,
        freqs,
        levels,
        phases,
        tail: &body[need..],
    })
}

/// Decode a packed 3-byte slot (frequency, level, phase) into floating-point values.
pub fn unpack_slot(f: u8, l: u8, p: u8) -> (f32, f32, f32) {
    let freq = f as f32 + (f as f32 / 255.0) * 2.0;
    let level = if l == 0xff {
        10000.0
    } else {
        (l as f32 / 254.0) * 200.0 - 100.0
    };
    let phase = (p as f32 / 255.0) * std::f32::consts::TAU;
    (freq, level, phase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(
        size: u32,
        timestamp: f64,
        flags_lo: u32,
        flags_hi: u32,
        count: u32,
        payload: &[f32],
    ) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"FRM2");
        v.extend_from_slice(&size.to_le_bytes());
        v.extend_from_slice(&1u32.to_le_bytes());
        v.extend_from_slice(&timestamp.to_le_bytes());
        v.extend_from_slice(&flags_lo.to_le_bytes());
        v.extend_from_slice(&flags_hi.to_le_bytes());
        v.extend_from_slice(&count.to_le_bytes());
        for x in payload {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    #[test]
    fn parses_empty_frame() {
        // Empty frame: 32-byte header, zero slots, and no payload.
        let b = build(32, 0.0, 0x200, 0, 0, &[]);
        let f = parse(&b).unwrap();
        assert_eq!(f.header.size, 32);
        assert_eq!(f.header.slot_count, 0);
        assert!(f.freqs.is_empty());
        assert!(f.tail.is_empty());
    }

    #[test]
    fn parses_non_empty_frame_layout_and_header() {
        // Representative header for a non-empty frame: kind 1, timestamp 0.0, 350 slots.
        let n = 350usize;
        // Total frame size includes the opaque tail; payload is 350 * 3 f32 values.
        let size = 11448u32;
        let tail_len = size as usize - 32 - n * 12;
        let mut payload = vec![0f32; n * 3];
        for i in 0..n {
            payload[i] = 100.0 + i as f32; // freqs
            payload[n + i] = -10.0; // levels
            payload[2 * n + i] = 0.5; // phases
        }
        let mut b = build(32, 0.0, 0x00e0_0207, 0x20, n as u32, &payload);
        b.extend(std::iter::repeat(0u8).take(tail_len));
        b[4..8].copy_from_slice(&size.to_le_bytes());
        assert_eq!(b.len(), 11448);
        let f = parse(&b).unwrap();
        assert_eq!(f.header.kind, 1);
        assert_eq!(f.header.flags_lo, 0x00e0_0207);
        assert_eq!(f.header.flags_hi, 0x20);
        assert_eq!(f.header.slot_count, 350);
        assert_eq!(f.freqs.len(), 350);
        assert_eq!(f.freqs[0], 100.0);
        assert_eq!(f.freqs[349], 449.0);
        assert_eq!(f.levels[0], -10.0);
        assert_eq!(f.phases[0], 0.5);
        assert_eq!(f.tail.len(), tail_len);
    }

    #[test]
    fn packed_slot_sentinel_and_scaling() {
        let (_, level, _) = unpack_slot(0, 0xff, 0);
        assert_eq!(level, 10000.0);
        let (freq, lvl, ph) = unpack_slot(0, 254, 255);
        assert_eq!(freq, 0.0);
        assert!((lvl - 100.0).abs() < 1e-3);
        assert!((ph - std::f32::consts::TAU).abs() < 1e-4);
    }

    #[test]
    fn rejects_bad_magic_and_short() {
        assert_eq!(parse(&[0u8; 10]).unwrap_err(), Frm2Error::TooShort);
        let mut b = build(32, 0.0, 0, 0, 0, &[]);
        b[0] = b'X';
        assert_eq!(parse(&b).unwrap_err(), Frm2Error::BadMagic);
    }
}
