//! DDI EpR index blocks: lists of absolute offsets into the paired DDB file.
//!
//! Supported layouts:
//!   normal:   "EpR", u32 count, count * u64 offsets
//!   sentinel: "EpR", u32 all-ones marker, u32 count, count * u64 offsets
//! Offsets point to spectral frames inside the paired DDB file.

#[derive(Debug, Clone, PartialEq)]
pub struct EprBlock {
    pub sentinel: bool,
    pub offsets: Vec<u64>,
}

pub fn parse_epr_at(data: &[u8], pos: usize) -> Option<(EprBlock, usize)> {
    if pos + 7 > data.len() || &data[pos..pos + 3] != b"EpR".as_slice() {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    let a = u32_at(pos + 3);
    let (sentinel, count, hdr) = if a == 0xffff_ffff {
        if pos + 11 > data.len() {
            return None;
        }
        (true, u32_at(pos + 7), 11usize)
    } else {
        (false, a, 7usize)
    };
    let count = count as usize;
    let bytes = count.checked_mul(8)?;
    let end = pos.checked_add(hdr)?.checked_add(bytes)?;
    if end > data.len() {
        return None;
    }
    let mut offsets = Vec::with_capacity(count);
    let mut o = pos + hdr;
    for _ in 0..count {
        let mut a = [0u8; 8];
        a.copy_from_slice(&data[o..o + 8]);
        offsets.push(u64::from_le_bytes(a));
        o += 8;
    }
    Some((EprBlock { sentinel, offsets }, end))
}

/// Scan the whole DDI file for valid EpR blocks; offsets are returned in file order.
pub fn scan_epr(data: &[u8]) -> Vec<(usize, EprBlock)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 8 <= data.len() {
        if &data[i..i + 3] == b"EpR".as_slice() {
            if let Some((blk, end)) = parse_epr_at(data, i) {
                if !blk.offsets.is_empty() || blk.sentinel {
                    out.push((i, blk));
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sentinel_epr_like_in_miku_ddi() {
        // Sentinel EpR block with two offsets.
        let mut b = Vec::new();
        b.extend_from_slice(b"EpR");
        b.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&0x8652c89au64.to_le_bytes());
        b.extend_from_slice(&0x8652f55au64.to_le_bytes());
        let _ = &b;
        let (blk, end) = parse_epr_at(&b, 0).unwrap();
        assert!(blk.sentinel);
        assert_eq!(blk.offsets, vec![0x8652c89a, 0x8652f55a]);
        assert_eq!(end, b.len());
    }

    #[test]
    fn parses_normal_epr_and_scans() {
        let mut b = vec![0u8; 5];
        let at = b.len();
        b.extend_from_slice(b"EpR");
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&10u64.to_le_bytes());
        b.extend_from_slice(&20u64.to_le_bytes());
        let all = scan_epr(&b);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, at);
        assert!(!all[0].1.sentinel);
        assert_eq!(all[0].1.offsets, vec![10, 20]);
    }

    #[test]
    fn rejects_truncated() {
        let mut b = Vec::new();
        b.extend_from_slice(b"EpR");
        b.extend_from_slice(&5u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        assert!(parse_epr_at(&b, 0).is_none());
    }
}
