//! Note-length scaling from the frame segment lookup and per-block phoneme
//! category lists.
//!
//! The scale computation requires:
//! * the note source pointer must be present;
//! * the note type must not be -1;
//! * the segment index must not be -1;
//! * the voice lookup by the note's two voice identifiers must succeed.
//!
//! It computes `parity = seg_index % 2`, selects the first id for even and
//! the second id for odd, then looks up the selected id in seven phoneme
//! category lists (in order: VoicedFricatives, UnvoicedFricatives, Whisper,
//! UnvoicedAffricates, VoicedAffricates, VoicedPlosives, UnvoicedPlosives).
//! The first five share one scaling branch, the last two another; no match
//! yields 0.
//!
//! In the reference take the tested id is 0 for all relevant blocks and none
//! of the category lists contain it, so the scale returns 0 everywhere.

#[derive(Clone, Debug, Default)]
pub struct SegmentTable {
    pub segment_count: i32,
    pub entries: Vec<(i32, i32)>,
}

#[derive(Clone, Debug, Default)]
pub struct NoteLengthScale {
    pub start: i32,         // note start block
    pub end: i32,           // note end block
    pub length_offset: i32, // note length offset
    pub first_id: u32,      // first phoneme/table id
    pub second_id: i32,     // second phoneme/table id (-1 when unused)
    pub has_fsrc: bool,
    pub gate_lo: i32, // voice lookup input
    pub gate_hi: i32, // voice lookup input
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    VoicedFricatives,
    UnvoicedFricatives,
    Whisper,
    UnvoicedAffricates,
    VoicedAffricates,
    VoicedPlosives,
    UnvoicedPlosives,
}

/// Find the first segment `(a, b)` containing `e12_pos`.
/// The position is first clamped to `[0, segment_count - 1]` in f32.
pub fn find_segment_index(seg: &SegmentTable, e12_pos: f32) -> i32 {
    let mut pos = e12_pos;
    if pos < 0.0 {
        pos = 0.0;
    } else {
        let count = seg.segment_count;
        let fcount = count as f32;
        if pos >= fcount {
            pos = (count - 1) as f32;
        }
    }
    for (i, &(a, b)) in seg.entries.iter().enumerate() {
        let fa = a as f32;
        let fb = b as f32;
        if pos < fa {
            continue;
        }
        if fb > pos {
            return i as i32;
        }
    }
    -1
}

#[inline]
fn time_expr(block: i32, note: &NoteLengthScale, idx: i32) -> i32 {
    if idx == 1 {
        block - note.length_offset - note.start
    } else {
        (note.end - block) + (note.length_offset - note.end) + note.start
    }
}

/// Plosive branch: `clamp(f32(expr) * 0.25, max = 1) * 0.5`.
fn branch_plosive(block: i32, note: &NoteLengthScale, idx: i32) -> f32 {
    let e = time_expr(block, note, idx) as f32;
    let t = e * 0.25f32;
    if t >= 1.0f32 { 0.5f32 } else { t * 0.5f32 }
}

/// Fricative/affricate/whisper branch:
/// `clamp(f32(expr) / 3.0, max = 1)`.
fn branch_other(block: i32, note: &NoteLengthScale, idx: i32) -> f32 {
    let e = time_expr(block, note, idx) as f32;
    let t = e / 3.0f32;
    if t >= 1.0f32 { 1.0f32 } else { t }
}

/// Apply the note-length scale and return the f32 gain for the block and
/// segment position. `cat_match(category, id)` tests membership in the
/// selected phoneme category.
pub fn apply_note_length_scale(
    block: i32,
    note: &NoteLengthScale,
    e12_pos: f32,
    fsrc: Option<&SegmentTable>,
    voice_found: bool,
    cat_match: &dyn Fn(Category, u32) -> bool,
) -> f32 {
    if !note.has_fsrc {
        return 0.0;
    }
    if note.second_id == -1 {
        return 0.0;
    }
    let Some(seg) = fsrc else {
        return 0.0;
    };
    let idx = find_segment_index(seg, e12_pos);
    if idx == -1 {
        return 0.0;
    }
    let parity = idx.rem_euclid(2);
    let id = if parity == 0 {
        note.first_id
    } else {
        note.second_id as u32
    };
    if !voice_found {
        return 0.0;
    }
    let other = [
        Category::VoicedFricatives,
        Category::UnvoicedFricatives,
        Category::Whisper,
        Category::UnvoicedAffricates,
        Category::VoicedAffricates,
    ]
    .iter()
    .any(|c| cat_match(*c, id));
    if other {
        return branch_other(block, note, idx);
    }
    let plosive = [Category::VoicedPlosives, Category::UnvoicedPlosives]
        .iter()
        .any(|c| cat_match(*c, id));
    if plosive {
        return branch_plosive(block, note, idx);
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_lookup_clean_tables() {
        let s1 = SegmentTable {
            segment_count: 26,
            entries: vec![(0, 2), (2, 26)],
        };
        assert_eq!(find_segment_index(&s1, 2.0), 1);
        assert_eq!(find_segment_index(&s1, 7.94488), 1);
        let s2 = SegmentTable {
            segment_count: 10,
            entries: vec![(0, 8), (8, 10)],
        };
        assert_eq!(find_segment_index(&s2, 5.0), 0);
        assert_eq!(find_segment_index(&s2, 7.0), 0);
        assert_eq!(find_segment_index(&s2, 8.0), 1);
        assert_eq!(find_segment_index(&s2, 9.0), 1);
    }

    #[test]
    fn branches_clamp() {
        let note = NoteLengthScale {
            start: 83,
            end: 88,
            length_offset: 3,
            ..Default::default()
        };
        // block=83, idx=1 -> expr = 83-3-83 = -3 -> -0.375 (no lower clamp)
        assert_eq!(branch_plosive(83, &note, 1), (-3.0f32 * 0.25) * 0.5);
        assert_eq!(branch_other(83, &note, 1), -3.0f32 / 3.0);
        // large positive expr (block=0 -> expr=86) clamps
        assert_eq!(branch_plosive(0, &note, 0), 0.5);
        assert_eq!(branch_other(0, &note, 0), 1.0);
    }
}
